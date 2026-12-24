#!/usr/bin/env bash
# 시스템 서비스 실기 검증(macOS · LaunchDaemon) — `autostart --system`이 낸 plist를 **실제로 등록**해
# 부팅 서비스로 띄우고 터널이 도는지 끝까지 확인한다.
#
# ★ 일회용 CI 러너에서만 돌린다. sudo로 /usr/local/bin · /Library/LaunchDaemons ·
#   /Library/Application Support 를 고친다(개인 PC에서 돌리지 않는다 — docs/15 §1).
#   그래서 NLINK_CI_SYSTEM=1 이 없으면 거절한다.
#
# 판정 줄: `★ SYSTEM-SERVICE OK` / `★ SYSTEM-SERVICE 실패: <단계>`. 끝나면 등록한 것을 모두 치운다.
set -u

if [ "${NLINK_CI_SYSTEM:-}" != "1" ]; then
  echo "refusing: this installs a system service with sudo; run it only on a disposable CI runner (NLINK_CI_SYSTEM=1)"
  exit 2
fi
if [ "$(uname -s)" != "Darwin" ]; then
  echo "SKIP: needs macOS"
  exit 0
fi

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${ROOT}" || exit 1
LABEL=com.sosomlab.nexa-link.system
PLIST="/Library/LaunchDaemons/${LABEL}.plist"
BIN=/usr/local/bin/nexa-link
STATE="/Library/Application Support/nexa-link"
# 서비스의 표준 출력은 어디에도 남지 않으므로(주소를 읽을 수 없다) 포트를 정해 둔다.
ADDR=127.0.0.1:47123
WORK="$(mktemp -d -t nlink-sys)"
CONNECT_PID=""
ECHO_PID=""
# NLINK_PKG=<.pkg 경로>이면 손으로 등록하는 대신 **설치본을 설치**해 같은 것을 확인하고,
# 끝에 제거 스크립트(--purge)를 돌린 뒤 흔적이 남지 않았는지 본다.
PKG="${NLINK_PKG:-}"

cleanup() {
  [ -n "${CONNECT_PID}" ] && kill "${CONNECT_PID}" 2>/dev/null
  [ -n "${ECHO_PID}" ] && kill "${ECHO_PID}" 2>/dev/null
  if [ -n "${PKG}" ] && [ -x /usr/local/share/nexa-link/uninstall.sh ]; then
    sudo /usr/local/share/nexa-link/uninstall.sh --purge >/dev/null 2>&1
  else
    sudo launchctl bootout "system/${LABEL}" >/dev/null 2>&1
    sudo rm -f "${PLIST}" "${BIN}"
    sudo rm -rf "${STATE}"
  fi
  rm -rf "${WORK}"
}

fail() {
  echo "--- launchctl print"
  sudo launchctl print "system/${LABEL}" 2>&1 | grep -E "state|pid|last exit|program|runs" | head -12
  echo "--- state folder"
  sudo ls -la "${STATE}" 2>&1 | head -12
  echo "--- connect log"
  tail -10 "${WORK}/connect.log" 2>/dev/null
  cleanup
  echo "★ SYSTEM-SERVICE 실패: $*"
  exit 1
}

wait_for() {
  local tries=$(( $1 * 5 )); shift
  while [ "${tries}" -gt 0 ]; do
    "$@" >/dev/null 2>&1 && return 0
    sleep 0.2
    tries=$((tries - 1))
  done
  return 1
}

service_pid() { sudo launchctl print "system/${LABEL}" 2>/dev/null | sed -n 's/^[[:space:]]*pid = \([0-9]*\).*/\1/p' | head -1; }

if [ -n "${PKG}" ]; then
  # 1) 설치본을 설치한다 — 등록과 기동은 설치본의 몫이다. 설치본은 듣는 주소를 정하지 않으므로
  #    (서비스의 출력은 읽을 수 없다) 설정 파일로 미리 정해 둔다.
  sudo install -d -m 700 "${STATE}" || fail "state folder"
  printf 'net.bind=%s\n' "${ADDR}" | sudo tee "${STATE}/settings.conf" >/dev/null
  sudo installer -pkg "${PKG}" -target / || fail "installer -pkg"
  [ "$(stat -f '%Su:%Sg %Lp' "${PLIST}")" = "root:wheel 644" ] || fail "plist is $(stat -f '%Su:%Sg %Lp' "${PLIST}")"
else
  cargo build -q -p nexa-link || { echo "★ SYSTEM-SERVICE 실패: build"; exit 1; }
  sudo mkdir -p /usr/local/bin
  sudo install -m 755 target/debug/nexa-link "${BIN}" || fail install

  # 1) 정의를 그대로 등록한다(프로그램이 낸 글을 고치지 않는다 · 안내 글대로 root:wheel 644).
  "${BIN}" autostart --system --bind "${ADDR}" > "${WORK}/def.plist" || fail "print definition"
  plutil -lint "${WORK}/def.plist" >/dev/null || fail "plist lint"
  sudo install -o root -g wheel -m 644 "${WORK}/def.plist" "${PLIST}" || fail "install plist"
  sudo launchctl bootstrap system "${PLIST}" || fail "launchctl bootstrap"
fi

# 2) 떠서 제어 통로에 답한다.
wait_for 20 sudo "${BIN}" --system status || fail "status never answered"
SERVICE_ID="$(sudo "${BIN}" --system status | sed -n 's/^id //p')"
[ -n "${SERVICE_ID}" ] || fail "status has no id line"
PID="$(service_pid)"
[ -n "${PID}" ] || fail "launchd shows no pid"
echo "service pid=${PID} user=$(ps -o user= -p "${PID}" | tr -d ' ') · state folder $(sudo stat -f '%Su:%Sg %Lp' "${STATE}")"
[ "$(sudo stat -f '%Lp' "${STATE}")" = "700" ] || fail "state folder mode is $(sudo stat -f '%Lp' "${STATE}")"

# 3) 관리자가 허용을 더하고, 일반 사용자 쪽 connect가 서비스를 거쳐 왕복한다.
python3 -c '
import socket, threading
srv = socket.socket(); srv.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
srv.bind(("127.0.0.1", 0)); srv.listen(8)
print(srv.getsockname()[1], flush=True)
def serve(c):
    while True:
        d = c.recv(4096)
        if not d: break
        c.sendall(d)
while True:
    c, _ = srv.accept()
    threading.Thread(target=serve, args=(c,), daemon=True).start()
' > "${WORK}/echo.port" &
ECHO_PID=$!
wait_for 5 test -s "${WORK}/echo.port" || fail "echo server"
ECHO_PORT="$(cat "${WORK}/echo.port")"
CLIENT_ID="$("${BIN}" id --home "${WORK}/client")" || fail "client id"
sudo "${BIN}" --system allow "${CLIENT_ID}" "tcp:${ECHO_PORT}" >/dev/null || fail "allow"
sudo "${BIN}" --system allowed | grep -q "${CLIENT_ID}" || fail "allowed does not list the client"
"${BIN}" connect "${SERVICE_ID}" "tcp:${ECHO_PORT}" --port 0 --addr "${ADDR}" \
  --home "${WORK}/client" --bind 127.0.0.1:0 > "${WORK}/connect.log" 2>&1 &
CONNECT_PID=$!
wait_for 20 grep -q '^forward ' "${WORK}/connect.log" || fail "connect never forwarded"
LOCAL="$(sed -n 's/^forward \([^ ]*\).*/\1/p' "${WORK}/connect.log" | head -1)"
python3 -c '
import socket, sys
host, port = sys.argv[1].rsplit(":", 1)
s = socket.create_connection((host, int(port)), timeout=10)
s.settimeout(10); s.sendall(b"ping-through-the-service")
got = b""
while len(got) < 24:
    d = s.recv(64)
    if not d: break
    got += d
sys.exit(0 if got == b"ping-through-the-service" else 1)
' "${LOCAL}" || fail "round trip through the service"
kill "${CONNECT_PID}" 2>/dev/null; CONNECT_PID=""

# 4) 죽으면 다시 뜬다(KeepAlive · SuccessfulExit=false) — launchd는 되살리기 전에 10초쯤 쉰다.
sudo kill -9 "${PID}"
restarted() { local p; p="$(service_pid)"; [ -n "${p}" ] && [ "${p}" != "${PID}" ] && sudo "${BIN}" --system status; }
wait_for 40 restarted || fail "not restarted after being killed"
[ "$(sudo "${BIN}" --system status | sed -n 's/^id //p')" = "${SERVICE_ID}" ] || fail "device ID changed across a restart"

# 5) `stop`으로 내리면 다시 뜨지 않는다.
[ "$(sudo "${BIN}" --system stop)" = "stopped" ] || fail "stop"
sleep 15
[ -z "$(service_pid)" ] || fail "restarted after 'nexa-link stop'"

cleanup
if [ -n "${PKG}" ]; then
  for left in "${BIN}" "${PLIST}" /usr/local/share/nexa-link "${STATE}"; do
    if sudo test -e "${left}"; then echo "★ SYSTEM-SERVICE 실패: left behind after uninstall: ${left}"; exit 1; fi
  done
  if pkgutil --pkg-info com.sosomlab.nexa-link >/dev/null 2>&1; then echo "★ SYSTEM-SERVICE 실패: the package receipt is still there"; exit 1; fi
fi
echo "★ SYSTEM-SERVICE OK"
