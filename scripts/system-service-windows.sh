#!/usr/bin/env bash
# 시스템 서비스 실기 검증(Windows · 부팅 작업) — `autostart --system`이 낸 명령 줄을 **그대로 실행**해
# 작업 스케줄러에 등록하고, SYSTEM으로 도는 에이전트를 거쳐 터널이 도는지 확인한다.
#
# ★ 일회용 CI 러너에서만 돌린다(Git Bash · 관리자). 작업 스케줄러 · 방화벽 규칙 · %ProgramData% 를 고친다
#   (개인 PC에서 돌리지 않는다 — docs/15 §1). 그래서 NLINK_CI_SYSTEM=1 이 없으면 거절한다.
#
# 판정 줄: `★ SYSTEM-SERVICE OK` / `★ SYSTEM-SERVICE 실패: <단계>`. 끝나면 등록한 것을 모두 치운다.
set -u

if [ "${NLINK_CI_SYSTEM:-}" != "1" ]; then
  echo "refusing: this registers a boot-time task and a firewall rule; run it only on a disposable CI runner (NLINK_CI_SYSTEM=1)"
  exit 2
fi
case "$(uname -s)" in
  MINGW*|MSYS*) ;;
  *) echo "SKIP: needs Windows (Git Bash)"; exit 0 ;;
esac
# Git Bash가 `/Create` 같은 인자를 경로로 바꾸지 않게 한다.
export MSYS_NO_PATHCONV=1
export MSYS2_ARG_CONV_EXCL='*'

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${ROOT}" || exit 1
TASK="Nexa Link (system)"
DIR=/c/nlink-ci
# NLINK_PKG=<zip 경로>이면 손으로 등록하는 대신 **설치본(zip의 install.cmd)을 실행**해 같은 것을 확인하고,
# 끝에 uninstall.cmd /purge 를 돌린 뒤 흔적이 남지 않았는지 본다.
PKG="${NLINK_PKG:-}"
INSTALLED="$(cygpath -u "$(cmd /c "echo %ProgramFiles%" | tr -d '\r\n')")/Nexa Link"
if [ -n "${PKG}" ]; then BIN="${INSTALLED}/nexa-link.exe"; else BIN="${DIR}/nexa-link.exe"; fi
# Git Bash에서는 이 환경 변수의 이름이 대소문자를 가린다(ProgramData) — 명령 프롬프트에 물어 정한다.
PD="$(cmd /c "echo %ProgramData%" | tr -d '\r\n')"
[ -n "${PD}" ] && [ "${PD}" != "%ProgramData%" ] || { echo "★ SYSTEM-SERVICE 실패: cannot resolve ProgramData"; exit 1; }
STATE="$(cygpath -u "${PD}")/nexa-link"
# 작업의 표준 출력은 어디에도 남지 않으므로(주소를 읽을 수 없다) 포트를 정해 둔다.
ADDR=127.0.0.1:47123
CONNECT_PID=""
ECHO_PID=""

cleanup() {
  [ -n "${CONNECT_PID}" ] && kill "${CONNECT_PID}" 2>/dev/null
  [ -n "${ECHO_PID}" ] && kill "${ECHO_PID}" 2>/dev/null
  if [ -n "${PKG}" ] && [ -f "${INSTALLED}/uninstall.cmd" ]; then
    cmd /c "$(cygpath -w "${INSTALLED}/uninstall.cmd")" /purge
    sleep 6
  else
    schtasks /End /TN "${TASK}" >/dev/null 2>&1
    schtasks /Delete /TN "${TASK}" /F >/dev/null 2>&1
    netsh advfirewall firewall delete rule name="Nexa Link" >/dev/null 2>&1
    taskkill /F /IM nexa-link.exe >/dev/null 2>&1
    sleep 1
    rm -rf "${STATE}"
  fi
  rm -rf "${DIR}"
}

fail() {
  echo "--- task"
  schtasks /Query /TN "${TASK}" /V /FO LIST 2>&1 | grep -iE "status|last run|last result|run as|task to run" | head -8
  echo "--- processes"
  tasklist /V /FO CSV /FI "IMAGENAME eq nexa-link.exe" 2>&1 | cut -c1-200 | head -5
  echo "--- state folder"
  ls -la "${STATE}" 2>&1 | head -8
  echo "--- connect log"
  tail -10 "${DIR}/connect.log" 2>/dev/null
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

mkdir -p "${DIR}" || fail workdir
if [ -n "${PKG}" ]; then
  # 1) 설치본: zip을 풀어 install.cmd를 실행한다 — 등록과 기동은 설치본의 몫이다.
  #    설치 전에 누가 공용 폴더를 먼저 만들어 둔 상황을 흉내 낸다(권한을 좁히지 않은 폴더 + 심어 둔 파일):
  #    설치본은 그 폴더를 쓰지 않고 옆으로 치워야 한다.
  mkdir -p "${STATE}" && echo planted > "${STATE}/planted" || fail "plant a folder"
  powershell -NoProfile -Command "Expand-Archive -Path '$(cygpath -w "${PKG}")' -DestinationPath '$(cygpath -w "${DIR}/unzipped")'" || fail unzip
  INSTALL_CMD="$(ls "${DIR}"/unzipped/*/install.cmd | head -1)"
  [ -n "${INSTALL_CMD}" ] || fail "no install.cmd in the zip"
  cmd /c "$(cygpath -w "${INSTALL_CMD}")" || fail "install.cmd"
  [ -f "${BIN}" ] || fail "the program was not installed to Program Files"
  [ ! -e "${STATE}/planted" ] || fail "the installer used a settings folder it did not make"
  ls -d "$(cygpath -u "${PD}")"/nexa-link.untrusted-* >/dev/null 2>&1 || fail "the planted folder was not set aside"
  rm -rf "$(cygpath -u "${PD}")"/nexa-link.untrusted-*
  [ ! -e "${INSTALLED}/register.cmd" ] || fail "the registration script was left behind"
  # 설치본은 듣는 주소를 정하지 않으므로(작업의 출력은 읽을 수 없다) 설정 파일로 정하고 다시 띄운다.
  wait_for 20 test -s "${STATE}/identity.key" || fail "the installed task never created its identity"
  schtasks /End /TN "${TASK}" >/dev/null 2>&1
  taskkill /F /IM nexa-link.exe >/dev/null 2>&1
  sleep 1
  printf 'net.bind=%s\n' "${ADDR}" > "${STATE}/settings.conf" || fail "write settings"
  schtasks /Run /TN "${TASK}" >/dev/null || fail "restart the task"
else
  cargo build -q -p nexa-link || { echo "★ SYSTEM-SERVICE 실패: build"; exit 1; }
  cp target/debug/nexa-link.exe "${BIN}" || fail install

  # 1) 프로그램이 낸 명령 줄을 고치지 않고 명령 프롬프트로 그대로 실행한다(폴더 권한 → 작업 → 방화벽).
  "${BIN}" autostart --system --bind "${ADDR}" > "${DIR}/install.cmd" || fail "print definition"
  grep -q "schtasks /Create" "${DIR}/install.cmd" || fail "no schtasks line (unsafe path?)"
  cmd /c "$(cygpath -w "${DIR}/install.cmd")" > "${DIR}/install.log" 2>&1
  # 같은 명령을 한 번 더 돌린다 — 이번에는 폴더가 이미 있고 안전하므로 그대로 쓰여야 한다(치우지 않는다).
  cmd /c "$(cygpath -w "${DIR}/install.cmd")" >> "${DIR}/install.log" 2>&1
  ls -d "$(cygpath -u "${PD}")"/nexa-link.untrusted-* >/dev/null 2>&1 && fail "a folder this program made was set aside"
  cat "${DIR}/install.log" | grep -viE "^$|^C:.*>REM|^REM" | cut -c1-200 | head -20
fi
schtasks /Query /TN "${TASK}" >/dev/null 2>&1 || fail "task was not created"
netsh advfirewall firewall show rule name="Nexa Link" >/dev/null 2>&1 || fail "firewall rule was not created"

# 2) 신원 키가 든 폴더를 일반 사용자가 읽지 못한다(SYSTEM · 관리자만 · 물려받은 권한 없음).
ACL="$(icacls "$(cygpath -w "${STATE}")")"
echo "${ACL}" | head -5
echo "${ACL}" | grep -qiE "BUILTIN\\\\Users|Everyone|Authenticated Users" && fail "state folder is readable by ordinary users"
echo "${ACL}" | grep -q "NT AUTHORITY\\\\SYSTEM" || fail "state folder does not grant SYSTEM"

# 3) 작업을 띄운다(부팅 대신 지금 실행) — SYSTEM으로 돌며 신원을 만든다.
[ -n "${PKG}" ] || schtasks /Run /TN "${TASK}" >/dev/null || fail "schtasks /Run"
wait_for 20 test -s "${STATE}/identity.key" || fail "the task never created its identity"
tasklist /V /FO CSV /FI "IMAGENAME eq nexa-link.exe" | grep -qi "NT AUTHORITY\\\\SYSTEM" || fail "the agent does not run as SYSTEM"
SERVICE_ID="$("${BIN}" --system id)" || fail "admin cannot read the service id"

# 3-1) 제어 통로(이름 있는 파이프 · 권한 = 만든 계정 · SYSTEM · 관리자): 관리자가 SYSTEM으로 도는 서비스에 묻는다.
wait_for 15 "${BIN}" --system status || fail "status never answered over the control pipe: $("${BIN}" --system status 2>&1 | head -2)"
[ "$("${BIN}" --system status | tr -d '\r' | sed -n 's/^id //p')" = "$(echo "${SERVICE_ID}" | tr -d '\r')" ] || fail "status reports another device id"
[ -f "${STATE}/control.pipe" ] || fail "the service left no control pipe note"

# 4) 한 홈에 에이전트 하나: 같은 공용 폴더로 하나 더 띄우면 거절된다(잠금이 계정을 넘어 걸린다).
"${BIN}" --system expose --bind 127.0.0.1:0 > "${DIR}/second.log" 2>&1
grep -q "already running" "${DIR}/second.log" || fail "a second agent on the device-wide folder was not refused: $(head -2 "${DIR}/second.log")"

# 5) 관리자가 허용을 더하고, 사용자 쪽 connect가 서비스를 거쳐 왕복한다.
python -c '
import socket, threading
srv = socket.socket(); srv.bind(("127.0.0.1", 0)); srv.listen(8)
print(srv.getsockname()[1], flush=True)
def serve(c):
    while True:
        d = c.recv(4096)
        if not d: break
        c.sendall(d)
while True:
    c, _ = srv.accept()
    threading.Thread(target=serve, args=(c,), daemon=True).start()
' > "${DIR}/echo.port" &
ECHO_PID=$!
wait_for 10 test -s "${DIR}/echo.port" || fail "echo server"
ECHO_PORT="$(tr -d '\r\n' < "${DIR}/echo.port")"
CLIENT_HOME="$(cygpath -w "${DIR}/client")"
CLIENT_ID="$("${BIN}" id --home "${CLIENT_HOME}" | tr -d '\r')" || fail "client id"
SERVICE_ID="$(echo "${SERVICE_ID}" | tr -d '\r')"
"${BIN}" --system allow "${CLIENT_ID}" "tcp:${ECHO_PORT}" >/dev/null || fail "allow"
"${BIN}" --system allowed | grep -q "${CLIENT_ID}" || fail "allowed does not list the client"
"${BIN}" connect "${SERVICE_ID}" "tcp:${ECHO_PORT}" --port 0 --addr "${ADDR}" \
  --home "${CLIENT_HOME}" --bind 127.0.0.1:0 > "${DIR}/connect.log" 2>&1 &
CONNECT_PID=$!
wait_for 30 grep -q '^forward ' "${DIR}/connect.log" || fail "connect never forwarded"
LOCAL="$(sed -n 's/^forward \([^ ]*\).*/\1/p' "${DIR}/connect.log" | head -1 | tr -d '\r')"
python -c '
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

# 6) 프로그램이 스스로 등록 · 해제한다(`autostart --system --enable` · `--disable` · `--state` — 관리자 셸).
#    해제하면 작업이 사라지고, 다시 등록하면 같은 기기로 뜬다(설정 폴더는 그대로 둔다).
if [ -z "${PKG}" ]; then
  [ "$("${BIN}" autostart --system --state | tr -d '\r')" = "on" ] || fail "state is not 'on' for a registered task"
  "${BIN}" autostart --system --disable || fail "autostart --system --disable"
  [ "$("${BIN}" autostart --system --state | tr -d '\r')" = "off" ] || fail "state is not 'off' after --disable"
  if schtasks /Query /TN "${TASK}" >/dev/null 2>&1; then fail "--disable left the task"; fi
  "${BIN}" autostart --system --enable --bind 127.0.0.1:0 || fail "autostart --system --enable"
  [ "$("${BIN}" autostart --system --state | tr -d '\r')" = "on" ] || fail "state is not 'on' after --enable"
  wait_for 15 "${BIN}" --system status || fail "no answer after --enable: $("${BIN}" --system status 2>&1 | head -2)"
  [ "$("${BIN}" --system id | tr -d '\r')" = "${SERVICE_ID}" ] || fail "device ID changed across --disable and --enable"
  # 작업은 있던 자리의 프로그램이 아니라 Program Files의 사본을 띄운다(사용자가 바꿀 수 있는 자리의 것을
  # SYSTEM으로 돌리지 않는다).
  COPY="$(cmd /c "echo %ProgramFiles%" | tr -d '\r\n')\\Nexa Link\\nexa-link.exe"
  [ -f "$(cygpath -u "${COPY}")" ] || fail "no program copy under Program Files: ${COPY}"
  schtasks /Query /TN "${TASK}" /V /FO LIST | grep -i "task to run" | grep -qi "Program Files" || fail "the task does not run the copy under Program Files: $(schtasks /Query /TN "${TASK}" /V /FO LIST | grep -i 'task to run')"
  # 떠 있는 채로 다시 등록해도 된다(끝내고 새 정의로 다시 띄운다).
  "${BIN}" autostart --system --enable --bind 127.0.0.1:0 || fail "--enable over a running task"
  wait_for 15 "${BIN}" --system status || fail "no answer after the second --enable"
  "${BIN}" autostart --system --disable || fail "final --disable"
  rm -rf "$(dirname "$(cygpath -u "${COPY}")")"
  echo "autostart --system: enable · disable · state (same device · copy under Program Files · re-enable)"
fi

cleanup
if [ -n "${PKG}" ]; then
  for left in "${INSTALLED}" "${STATE}"; do
    if [ -e "${left}" ]; then echo "★ SYSTEM-SERVICE 실패: left behind after uninstall: ${left}"; exit 1; fi
  done
  if schtasks /Query /TN "${TASK}" >/dev/null 2>&1; then echo "★ SYSTEM-SERVICE 실패: the task is still registered"; exit 1; fi
  if netsh advfirewall firewall show rule name="Nexa Link" >/dev/null 2>&1; then echo "★ SYSTEM-SERVICE 실패: the firewall rule is still there"; exit 1; fi
fi
echo "★ SYSTEM-SERVICE OK"
