#!/usr/bin/env bash
# 시스템 서비스 실기 검증(Linux · systemd) — `autostart --system`이 낸 정의를 **실제로 등록**해
# 부팅 서비스로 띄우고, 권한 없는 계정 · 샌드박스 안에서 터널이 도는지 끝까지 확인한다.
#
# ★ 일회용 CI 러너에서만 돌린다. sudo로 /usr/local/bin · /etc/systemd/system · /var/lib 를 고친다
#   (개인 PC에서 돌리지 않는다 — docs/15 §1: 프로젝트 밖 자원). 그래서 NLINK_CI_SYSTEM=1 이 없으면 거절한다.
#
# 판정 줄: `★ SYSTEM-SERVICE OK` / `★ SYSTEM-SERVICE 실패: <단계>`. 끝나면 등록한 것을 모두 치운다.
set -u

if [ "${NLINK_CI_SYSTEM:-}" != "1" ]; then
  echo "refusing: this installs a system service with sudo; run it only on a disposable CI runner (NLINK_CI_SYSTEM=1)"
  exit 2
fi
if [ "$(uname -s)" != "Linux" ] || ! command -v systemctl >/dev/null 2>&1; then
  echo "SKIP: needs Linux with systemd"
  exit 0
fi

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${ROOT}" || exit 1
# NLINK_PKG=<.deb 경로>이면 손으로 등록하는 대신 **설치본을 설치**해 같은 것을 확인하고,
# 끝에 제거(purge)한 뒤 흔적이 남지 않았는지 본다.
PKG="${NLINK_PKG:-}"
if [ -n "${PKG}" ]; then
  UNIT=/usr/lib/systemd/system/nexa-link.service
  BIN=/usr/bin/nexa-link
else
  UNIT=/etc/systemd/system/nexa-link.service
  BIN=/usr/local/bin/nexa-link
fi
STATE=/var/lib/nexa-link
WORK="$(mktemp -d -t nlink-sys-XXXXXX)"
CONNECT_PID=""
ECHO_PID=""

cleanup() {
  [ -n "${CONNECT_PID}" ] && kill "${CONNECT_PID}" 2>/dev/null
  [ -n "${ECHO_PID}" ] && kill "${ECHO_PID}" 2>/dev/null
  if [ -n "${PKG}" ]; then
    sudo dpkg --purge nexa-link >/dev/null 2>&1
  else
    sudo systemctl disable --now nexa-link >/dev/null 2>&1
    sudo rm -f "${UNIT}" "${BIN}"
    sudo systemctl daemon-reload
    sudo rm -rf "${STATE}" /var/lib/private/nexa-link
  fi
  rm -rf "${WORK}"
}

fail() {
  echo "--- systemctl status"
  sudo systemctl status nexa-link --no-pager -l 2>&1 | tail -20
  echo "--- journal"
  sudo journalctl -u nexa-link --no-pager 2>&1 | tail -30
  echo "--- connect log"
  cat "${WORK}/connect.log" 2>/dev/null | tail -10
  cleanup
  echo "★ SYSTEM-SERVICE 실패: $*"
  exit 1
}

# wait_for <초> <명령...> — 명령이 성공할 때까지 0.2초 간격으로 기다린다.
wait_for() {
  local tries=$(( $1 * 5 )); shift
  while [ "${tries}" -gt 0 ]; do
    "$@" >/dev/null 2>&1 && return 0
    sleep 0.2
    tries=$((tries - 1))
  done
  return 1
}

if [ -n "${PKG}" ]; then
  # 1) 설치본을 설치한다 — 등록과 기동은 설치본의 몫이다(여기서 systemctl을 부르지 않는다).
  sudo dpkg -i "${PKG}" || fail "dpkg -i"
  dpkg -s nexa-link | grep -E "^(Version|Depends):"
  [ "$(systemctl is-enabled nexa-link)" = "enabled" ] || fail "the package did not enable the service"
else
  cargo build -q -p nexa-link || { echo "★ SYSTEM-SERVICE 실패: build"; exit 1; }
  sudo install -m 755 target/debug/nexa-link "${BIN}" || fail install

  # 1) 정의를 그대로 등록한다(프로그램이 낸 글을 고치지 않는다).
  "${BIN}" autostart --system --bind 127.0.0.1:0 | sudo tee "${UNIT}" >/dev/null || fail "write unit"
  grep -q '^# WARNING' "${UNIT}" && fail "unit warns about the program path"
  echo "--- systemd-analyze verify (참고 — 다른 유닛의 경고가 섞일 수 있어 판정에 쓰지 않는다)"
  sudo systemd-analyze verify "${UNIT}" 2>&1 | grep -i "nexa-link" | head -10
  sudo systemctl daemon-reload
  sudo systemctl enable --now nexa-link >/dev/null 2>&1 || fail "enable --now"
fi

# 2) 떠서 제어 통로에 답한다(관리자 → 서비스 계정의 소켓).
wait_for 15 sudo "${BIN}" --system status || fail "status never answered"
STATUS="$(sudo "${BIN}" --system status)"
echo "${STATUS}" | grep -q '^id ' || fail "status has no id line"
SERVICE_ID="$(echo "${STATUS}" | sed -n 's/^id //p')"

# 3) root가 아닌 계정으로 돈다 · 홈은 본인만(0700).
PID="$(systemctl show -p MainPID --value nexa-link)"
RUN_UID="$(ps -o uid= -p "${PID}" | tr -d ' ')"
[ -n "${RUN_UID}" ] && [ "${RUN_UID}" != "0" ] || fail "service runs as uid '${RUN_UID}' (expected an unprivileged account)"
[ "$(sudo stat -L -c %a "${STATE}")" = "700" ] || fail "state folder mode is $(sudo stat -L -c %a "${STATE}")"
# 디스크에 보이는 소유자는 프로세스 UID와 다를 수 있다(새 systemd는 서비스 폴더를 ID 매핑으로 붙인다).
# 기준은 "서비스가 직접 만든 파일(신원)의 소유자" — 관리자가 만든 파일도 그와 같아야 서비스가 읽는다.
SERVICE_OWNER="$(sudo stat -c %u:%g "${STATE}/identity.key")"
echo "service uid=${RUN_UID} · on-disk owner of its files=${SERVICE_OWNER} · folder=$(sudo stat -L -c %u:%g "${STATE}")"

# 4) 관리자가 허용을 더하면 파일이 서비스 계정의 것이 된다(root 소유 0600이면 서비스가 못 읽는다).
python3 -c '
import socket, sys, threading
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
[ "$(sudo stat -c %u:%g "${STATE}/allow.conf")" = "${SERVICE_OWNER}" ] || fail "allow.conf is owned by $(sudo stat -c %u:%g "${STATE}/allow.conf"), not like the service's own files (${SERVICE_OWNER})"
sudo "${BIN}" --system allowed | grep -q "${CLIENT_ID}" || fail "allowed does not list the client"

# 5) 샌드박스 안의 서비스로 실제 터널이 열린다(일반 사용자 쪽 connect → 서비스 → echo).
# 서비스가 듣는 IPv4 주소 하나(설치본은 주소를 정하지 않으므로 모든 주소에서 듣는다 — 그때는 loopback으로 간다).
ADDR="$(sudo journalctl -u nexa-link --no-pager -o cat | sed -n 's/^listen \([0-9.]*:[0-9]*\)$/\1/p' | tail -1)"
[ -n "${ADDR}" ] || fail "no IPv4 listen line in the journal"
case "${ADDR}" in 0.0.0.0:*) ADDR="127.0.0.1:${ADDR##*:}" ;; esac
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
sudo "${BIN}" --system status | grep -q '^sessions ' || fail "status lost its sessions line"
kill "${CONNECT_PID}" 2>/dev/null; CONNECT_PID=""

# 6) 관리자(root)가 손으로 쓴 설정 파일이 있어도 다시 뜬다. ID 매핑으로 붙은 폴더 안에서는 root의 파일이
#    "다른 번호의 주인"으로 보일 수 있다 — 권한 검사가 그것을 남의 파일로 보고 기동을 막으면 여기서 걸린다.
printf 'acl.recheck_secs=7\n' | sudo tee "${STATE}/settings.conf" >/dev/null || fail "write settings.conf"
sudo chmod 644 "${STATE}/settings.conf" || fail "chmod settings.conf"
echo "settings.conf on-disk owner=$(sudo stat -c '%u:%g %a' "${STATE}/settings.conf")"
OLD_PID="${PID}"
sudo systemctl restart nexa-link || fail "restart with a settings file written by root"
wait_for 15 sudo "${BIN}" --system status || fail "no answer after a restart with a settings file written by root"
PID="$(systemctl show -p MainPID --value nexa-link)"
[ "${PID}" != "0" ] && [ "${PID}" != "${OLD_PID}" ] || fail "the service was not restarted (pid ${PID})"
[ "$(sudo "${BIN}" --system status | sed -n 's/^id //p')" = "${SERVICE_ID}" ] || fail "device ID changed after the settings file was added"

# 7) 죽으면 다시 뜬다(Restart=on-failure).
sudo kill -9 "${PID}"
restarted() { local p; p="$(systemctl show -p MainPID --value nexa-link)"; [ "${p}" != "0" ] && [ "${p}" != "${PID}" ] && sudo "${BIN}" --system status; }
wait_for 20 restarted || fail "not restarted after being killed"
[ "$(sudo "${BIN}" --system status | sed -n 's/^id //p')" = "${SERVICE_ID}" ] || fail "device ID changed across a restart"

# 8) `stop`으로 내리면 다시 뜨지 않는다.
[ "$(sudo "${BIN}" --system stop)" = "stopped" ] || fail "stop"
sleep 8
[ "$(systemctl is-active nexa-link)" != "active" ] || fail "restarted after 'nexa-link stop'"

# 8-b) 프로그램이 스스로 등록 · 해제한다(`autostart --system --enable` · `--disable` · `--state`).
#      손으로 등록한 것을 해제하면 유닛 파일까지 사라지고, 다시 등록하면 같은 기기로 뜬다.
#      권한 없이는 등록하지 못하고(아무것도 바뀌지 않는다), 상태는 권한 없이도 읽는다.
if [ -z "${PKG}" ]; then
  [ "$("${BIN}" autostart --system --state)" = "on" ] || fail "state is not 'on' for a registered service"
  sudo "${BIN}" autostart --system --disable || fail "autostart --system --disable"
  [ "$("${BIN}" autostart --system --state)" = "off" ] || fail "state is not 'off' after --disable"
  sudo test ! -e "${UNIT}" || fail "--disable left the unit file"
  if "${BIN}" autostart --system --enable --bind 127.0.0.1:0 >/dev/null 2>&1; then fail "--enable worked without root"; fi
  sudo test ! -e "${UNIT}" || fail "--enable without root wrote the unit"
  # 등록할 프로그램은 root만 바꿀 수 있는 자리에 둔다 — 러너의 /usr/local/bin은 누구나 쓸 수 있게 풀려 있어
  # (러너 이미지의 설정) 거기의 프로그램은 거절된다. 그 거절도 함께 본다.
  STRICT=/usr/lib/nlink-ci
  sudo install -d -m 755 -o root -g root "${STRICT}" && sudo install -m 755 -o root -g root "${BIN}" "${STRICT}/nexa-link" || fail "strict program folder"
  if [ -n "$(find "$(dirname "${BIN}")" -maxdepth 0 -perm -002)" ]; then
    if sudo "${BIN}" autostart --system --enable >/dev/null 2>&1; then fail "--enable took a program in a world-writable folder"; fi
    echo "refused: $(dirname "${BIN}") is world-writable on this runner"
  fi
  sudo "${STRICT}/nexa-link" autostart --system --enable --bind 127.0.0.1:0 || fail "autostart --system --enable"
  [ "$("${BIN}" autostart --system --state)" = "on" ] || fail "state is not 'on' after --enable"
  wait_for 15 sudo "${BIN}" --system status || fail "no answer after --enable"
  [ "$(sudo "${BIN}" --system status | sed -n 's/^id //p')" = "${SERVICE_ID}" ] || fail "device ID changed across --disable and --enable"
  # 떠 있는 채로 다시 등록하면 새 정의로 다시 뜬다(같은 기기).
  PID_BEFORE="$(systemctl show -p MainPID --value nexa-link)"
  sudo "${STRICT}/nexa-link" autostart --system --enable --bind 127.0.0.1:0 >/dev/null || fail "--enable over a running service"
  wait_for 15 sudo "${BIN}" --system status || fail "no answer after the second --enable"
  [ "$(systemctl show -p MainPID --value nexa-link)" != "${PID_BEFORE}" ] || fail "a second --enable did not restart the service"
  # 일반 사용자가 바꿀 수 있는 자리의 프로그램은 등록하지 않는다(그 프로그램이 서비스로 돌게 된다).
  LOOSE="$(sudo mktemp -d /opt/nlink-loose.XXXXXX)"
  sudo chown "$(id -u)" "${LOOSE}" && cp "${BIN}" "${LOOSE}/nexa-link"
  if sudo "${LOOSE}/nexa-link" autostart --system --enable >/dev/null 2>&1; then sudo rm -rf "${LOOSE}"; fail "--enable took a program a user can replace"; fi
  sudo rm -rf "${LOOSE}"
  grep "^ExecStart=" "${UNIT}" | grep -q "${STRICT}/nexa-link" || fail "the refused --enable changed the unit: $(grep '^ExecStart=' "${UNIT}")"
  # 남이 둔 유닛은 덮어쓰지 않는다.
  sudo "${BIN}" autostart --system --disable || fail "second --disable"
  echo "[Unit]" | sudo tee "${UNIT}" >/dev/null
  if sudo "${STRICT}/nexa-link" autostart --system --enable >/dev/null 2>&1; then fail "--enable overwrote a unit it did not write"; fi
  sudo rm -f "${UNIT}"
  sudo rm -rf "${STRICT}"
  echo "autostart --system: enable · disable · state (same device · restart on re-enable · user-writable program refused · foreign unit kept · no root = refused)"
fi

# 9) 설치본: 지웠다가(remove — 신원은 남는다) 다시 깔면 켜져 있던 서비스는 다시 켜지고 같은 기기다.
#    관리자가 꺼 둔 서비스는 다시 깔아도 꺼진 채다(T-77 — dpkg는 remove 뒤의 설치를 새 설치로 보지 않는다).
if [ -n "${PKG}" ]; then
  sudo dpkg -r nexa-link >/dev/null || fail "dpkg -r"
  sudo test -e /var/lib/nexa-link.enabled-before-remove || fail "remove left no marker for an enabled service"
  sudo dpkg -i "${PKG}" >/dev/null || fail "dpkg -i after remove"
  [ "$(systemctl is-enabled nexa-link)" = "enabled" ] || fail "reinstall after remove did not enable the service"
  wait_for 15 sudo "${BIN}" --system status || fail "no answer after reinstall"
  [ "$(sudo "${BIN}" --system status | sed -n 's/^id //p')" = "${SERVICE_ID}" ] || fail "device ID changed across remove and reinstall"
  sudo test ! -e /var/lib/nexa-link.enabled-before-remove || fail "the marker was not cleared"
  sudo systemctl disable --now nexa-link >/dev/null 2>&1 || fail "disable"
  sudo dpkg -r nexa-link >/dev/null || fail "dpkg -r (disabled)"
  sudo dpkg -i "${PKG}" >/dev/null || fail "dpkg -i after remove (disabled)"
  [ "$(systemctl is-enabled nexa-link 2>/dev/null)" != "enabled" ] || fail "reinstall enabled a service the administrator had disabled"
  [ "$(systemctl is-active nexa-link 2>/dev/null)" != "active" ] || fail "reinstall started a service the administrator had disabled"
  echo "reinstall after remove: enabled stays enabled (same device) · disabled stays disabled"
fi

cleanup
if [ -n "${PKG}" ]; then
  # 제거(purge) 뒤에는 아무것도 남지 않는다.
  for left in /usr/bin/nexa-link /usr/lib/systemd/system/nexa-link.service /usr/share/doc/nexa-link /var/lib/nexa-link /var/lib/private/nexa-link /var/lib/nexa-link.enabled-before-remove; do
    if sudo test -e "${left}"; then echo "★ SYSTEM-SERVICE 실패: left behind after purge: ${left}"; exit 1; fi
  done
  if systemctl cat nexa-link >/dev/null 2>&1; then echo "★ SYSTEM-SERVICE 실패: the unit is still known to systemd"; exit 1; fi
fi
echo "★ SYSTEM-SERVICE OK"
