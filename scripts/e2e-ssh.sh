#!/usr/bin/env bash
# 실기: 진짜 ssh가 터널(ProxyCommand)로 붙는다 — M3 끝 조건(docs/00 §5).
#
#   scripts/e2e-ssh.sh            판정 줄: "★ E2E-SSH OK" / "★ E2E-SSH 실패: <까닭>"
#   종료 코드: 0 = 통과 · 99 = 건너뜀(sshd · ssh · ssh-keygen이 없는 PC) · 그 밖 = 실패
#
# 사용자 자원을 건드리지 않는다:
# - 임시 sshd를 이 사용자 권한으로 loopback의 빈 포트에만 띄운다(임시 호스트 키 · 임시 로그인 키 · 암호 로그인 끔).
# - ~/.ssh 의 설정 · known_hosts · 키 · 에이전트를 쓰지 않는다(-F 로 임시 설정만 · IdentityAgent none).
# - 산출물은 target/e2e-ssh/<시각>/ 한 폴더 · 끝나면 키를 지운다 · 내가 띄운 프로세스만 끝낸다.
set -u
cd "$(dirname "$0")/.."
if [ -x "${HOME}/.cargo/bin/rustup" ]; then PATH="${HOME}/.cargo/bin:${PATH}"; export PATH; fi

SSHD="$(command -v sshd || true)"; [ -n "${SSHD}" ] || { [ -x /usr/sbin/sshd ] && SSHD=/usr/sbin/sshd; }
for tool in ssh ssh-keygen python3; do
  command -v "${tool}" >/dev/null 2>&1 || { echo "SKIP: ${tool} not found"; exit 99; }
done
[ -n "${SSHD}" ] || { echo "SKIP: sshd not found"; exit 99; }

WORK="$(pwd)/target/e2e-ssh/$(date +%Y%m%d-%H%M%S)-$$"
mkdir -p "${WORK}" && chmod 700 "${WORK}"
PIDS=""
cleanup() {
  for pid in ${PIDS}; do kill "${pid}" 2>/dev/null; done
  for pid in ${PIDS}; do wait "${pid}" 2>/dev/null; done
  rm -f "${WORK}"/host_key* "${WORK}"/login_key* "${WORK}"/authorized_keys
  rm -rf "${WORK}/home-a" "${WORK}/home-b"
}
trap cleanup EXIT
fail() { echo "★ E2E-SSH 실패: $*"; exit 1; }
# wait_for <초> <조건 명령...>
wait_for() { local n=$(( $1 * 10 )); shift; while [ "${n}" -gt 0 ]; do "$@" >/dev/null 2>&1 && return 0; sleep 0.1; n=$((n-1)); done; return 1; }

cargo build -q -p nexa-link || fail "build"
BIN="$(pwd)/target/debug/nexa-link"
unset NLINK_HOME

# ── 임시 sshd ──
PORT="$(python3 -c 'import socket;s=socket.socket();s.bind(("127.0.0.1",0));print(s.getsockname()[1])')"
ssh-keygen -q -t ed25519 -N '' -f "${WORK}/host_key" || fail "host key"
ssh-keygen -q -t ed25519 -N '' -f "${WORK}/login_key" || fail "login key"
cp "${WORK}/login_key.pub" "${WORK}/authorized_keys" && chmod 600 "${WORK}/authorized_keys"
cat > "${WORK}/sshd_config" <<CFG
Port ${PORT}
ListenAddress 127.0.0.1
HostKey ${WORK}/host_key
PidFile ${WORK}/sshd.pid
AuthorizedKeysFile ${WORK}/authorized_keys
StrictModes no
UsePAM no
PasswordAuthentication no
KbdInteractiveAuthentication no
PubkeyAuthentication yes
CFG
"${SSHD}" -D -e -f "${WORK}/sshd_config" > "${WORK}/sshd.log" 2>&1 &
PIDS="${PIDS} $!"
port_open() { python3 -c 'import socket,sys;socket.create_connection(("127.0.0.1",int(sys.argv[1])),0.3)' "$1"; }
if ! wait_for 10 port_open "${PORT}"; then
  # 권한 없이 sshd를 띄울 수 없는 PC — 실패가 아니라 건너뜀.
  echo "SKIP: cannot start a user-level sshd here ($(tail -1 "${WORK}/sshd.log" 2>/dev/null))"; exit 99
fi

# ── 에이전트 둘 ──
ID_A="$("${BIN}" id --home "${WORK}/home-a")" || fail "id a"
ID_B="$("${BIN}" id --home "${WORK}/home-b")" || fail "id b"
"${BIN}" allow "${ID_A}" "tcp:${PORT}" --home "${WORK}/home-b" >/dev/null || fail "allow"
"${BIN}" expose --home "${WORK}/home-b" --bind 127.0.0.1:0 > "${WORK}/expose.out" 2> "${WORK}/expose.err" &
PIDS="${PIDS} $!"
wait_for 20 grep -q '^ready$' "${WORK}/expose.out" || fail "expose did not get ready"
ADDR="$(sed -n 's/^listen //p' "${WORK}/expose.out" | head -1)"
[ -n "${ADDR}" ] || fail "no listen address"

# ── ssh 설정(도우미 출력 + 이 시험용 옵션) ──
"${BIN}" ssh-config "${ID_B}" "tcp:${PORT}" --name nltest --home "${WORK}/home-a" \
  --addr "${ADDR}" --bind 127.0.0.1:0 > "${WORK}/ssh_config" || fail "ssh-config"
cat >> "${WORK}/ssh_config" <<CFG
    User $(id -un)
    IdentityFile ${WORK}/login_key
    IdentitiesOnly yes
    IdentityAgent none
    UserKnownHostsFile ${WORK}/known_hosts
    GlobalKnownHostsFile /dev/null
    BatchMode yes
    ConnectTimeout 30
CFG

run_ssh() { ssh -F "${WORK}/ssh_config" -o "StrictHostKeyChecking=$1" nltest 'echo nlink-ssh-ok' 2> "${WORK}/ssh-$1.err"; }

# 1) 처음: 호스트 키를 기기 ID 별칭으로 기억하며 붙는다.
OUT="$(run_ssh accept-new)" || fail "ssh over the tunnel failed: $(tail -2 "${WORK}/ssh-accept-new.err" | tr '\n' ' ')"
[ "${OUT}" = "nlink-ssh-ok" ] || fail "unexpected output: ${OUT}"
grep -q "^nexa-link-${ID_B} " "${WORK}/known_hosts" || fail "host key was not stored under the device alias"
# 2) 다시: 기억한 키로 엄격 검사를 통과한다.
OUT="$(run_ssh yes)" || fail "second ssh (strict host key) failed: $(tail -2 "${WORK}/ssh-yes.err" | tr '\n' ' ')"
[ "${OUT}" = "nlink-ssh-ok" ] || fail "unexpected output: ${OUT}"
# 3) 제공 측 기록에 스트림 두 개가 정상 종료로 남았다.
wait_for 5 sh -c "[ \"\$(grep -c 'reply=Ok' '${WORK}/expose.err')\" -ge 2 ]" || fail "expose log has no two served streams"
# 4) 허용을 거두면(다시 띄운 뒤) ssh는 붙지 못한다.
"${BIN}" revoke "${ID_A}" --home "${WORK}/home-b" >/dev/null || fail "revoke"
kill ${PIDS##* } 2>/dev/null; wait ${PIDS##* } 2>/dev/null
"${BIN}" expose --home "${WORK}/home-b" --bind "${ADDR}" > "${WORK}/expose2.out" 2> "${WORK}/expose2.err" &
PIDS="${PIDS} $!"
wait_for 20 grep -q '^ready$' "${WORK}/expose2.out" || fail "second expose did not get ready"
if run_ssh yes >/dev/null; then fail "ssh must not connect after revoke"; fi

echo "ssh over tunnel: ok x2 · host key alias: ok · revoke: refused · sshd port ${PORT}"
echo "★ E2E-SSH OK"
