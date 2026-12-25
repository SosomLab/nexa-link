#!/usr/bin/env bash
# proxy-time.sh [횟수] — `proxy` 한 번(= ssh 한 번)이 첫 바이트를 돌려받기까지 걸리는 시간을 잰다(TODO T-34).
#
#   id        = 프로세스 시작 + 설정 · 신원 읽기(`id` 명령 한 번)
#   proxy     = 시작부터 에코 서비스의 첫 바이트가 돌아오기까지(loopback 직접 경로)
#   connected = 이미 떠 있는 `connect`의 로컬 포트로 붙어 첫 바이트가 돌아오기까지(끝점을 빌릴 때의 하한)
#
# proxy - id = 끝점 묶기 + 상대 연결 + 첫 왕복. proxy - connected = 끝점을 빌리면 줄일 수 있는 상한.
# loopback 값이다 — 실제 망의 왕복 시간은 들어 있지 않다(연결 수립은 왕복 몇 번이 더 든다).
# 격리 홈 · loopback · 창 없음. 산출물 = target/proxy-time/<시각>/summary.txt(판정 줄 `★ PROXY-TIME OK`).
set -u
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
N="${1:-20}"
BIN="${NLINK_BIN:-$(pwd)/target/release/nexa-link}"
[ -x "${BIN}" ] || { echo "SKIP: ${BIN} 없음 — cargo build --release -p nexa-link 먼저"; exit 99; }
if ! command -v python3 >/dev/null 2>&1; then
  if command -v python >/dev/null 2>&1; then python3() { python "$@"; }; else echo "SKIP: python3 not found"; exit 99; fi
fi
OUT="$(pwd)/target/proxy-time/$(date +%Y%m%d-%H%M%S)-$$"
mkdir -p "${OUT}"
SUM="${OUT}/summary.txt"
PIDS=""
cleanup() {
  for pid in ${PIDS}; do kill "${pid}" 2>/dev/null; done
  for pid in ${PIDS}; do wait "${pid}" 2>/dev/null; done
  rm -rf "${OUT}/home-a" "${OUT}/home-b"
}
trap cleanup EXIT
fail() { echo "★ PROXY-TIME 실패: $*" | tee -a "${SUM}"; exit 1; }
wait_for() { local n=$(( $1 * 10 )); shift; while [ "${n}" -gt 0 ]; do "$@" >/dev/null 2>&1 && return 0; sleep 0.1; n=$((n-1)); done; return 1; }
unset NLINK_HOME
echo "# proxy-time  commit=$(git rev-parse --short HEAD 2>/dev/null)  $(uname -sm)  $(date '+%Y-%m-%d %H:%M')  n=${N}" > "${SUM}"

python3 scripts/lib/netbench.py serve > "${OUT}/echo.port" &
PIDS="${PIDS} $!"
wait_for 10 test -s "${OUT}/echo.port" || fail "echo server"
PORT="$(cat "${OUT}/echo.port")"
ID_A="$("${BIN}" id --home "${OUT}/home-a")" || fail "id a"
ID_B="$("${BIN}" id --home "${OUT}/home-b")" || fail "id b"
"${BIN}" allow "${ID_A}" "tcp:${PORT}" --home "${OUT}/home-b" >/dev/null || fail "allow"
"${BIN}" expose --home "${OUT}/home-b" --bind 127.0.0.1:0 > "${OUT}/expose.out" 2> "${OUT}/expose.err" &
PIDS="${PIDS} $!"
wait_for 20 grep -q '^ready$' "${OUT}/expose.out" || fail "expose did not get ready"
ADDR="$(sed -n 's/^listen //p' "${OUT}/expose.out" | head -1)"
[ -n "${ADDR}" ] || fail "no listen address"
# 비교용: 이미 떠 있는 connect(다른 홈을 쓸 수 없으니 같은 신원 — proxy 측정과 번갈아 돌지 않게 따로 잰다).
"${BIN}" connect "${ID_B}" "tcp:${PORT}" --port 0 --addr "${ADDR}" --home "${OUT}/home-a" --bind 127.0.0.1:0 \
  > "${OUT}/connect.out" 2> "${OUT}/connect.err" &
CONNECT=$!; PIDS="${PIDS} ${CONNECT}"
wait_for 20 grep -q '^forward ' "${OUT}/connect.out" || fail "connect did not start forwarding"
LOCAL_PORT="$(sed -n 's/^forward 127\.0\.0\.1:\([0-9]*\) .*/\1/p' "${OUT}/connect.out" | head -1)"
[ -n "${LOCAL_PORT}" ] || fail "no local port"

python3 - "${BIN}" "${OUT}" "${ID_B}" "${PORT}" "${ADDR}" "${LOCAL_PORT}" "${N}" "connected" >> "${SUM}" <<'PY' || fail "connected"
import socket, sys, time
port, n = int(sys.argv[6]), int(sys.argv[7])
ms = []
for _ in range(n):
    t = time.perf_counter()
    with socket.create_connection(("127.0.0.1", port), timeout=10) as s:
        s.sendall(b"x")
        if s.recv(1) != b"x":
            sys.exit("no echo")
    ms.append((time.perf_counter() - t) * 1000)
ms.sort()
print("connected_ms min=%.1f median=%.1f max=%.1f" % (ms[0], ms[len(ms) // 2], ms[-1]))
PY
kill "${CONNECT}" 2>/dev/null; wait "${CONNECT}" 2>/dev/null

python3 - "${BIN}" "${OUT}" "${ID_B}" "${PORT}" "${ADDR}" "${LOCAL_PORT}" "${N}" >> "${SUM}" <<'PY' || fail "proxy"
import subprocess, sys, time
exe, out, peer, port, addr, _, n = sys.argv[1:8]
n = int(n)
home = out + "/home-a"

def stats(name, ms):
    ms.sort()
    print("%s_ms min=%.1f median=%.1f max=%.1f" % (name, ms[0], ms[len(ms) // 2], ms[-1]))

ms = []
for _ in range(n):
    t = time.perf_counter()
    subprocess.run([exe, "id", "--home", home], stdout=subprocess.DEVNULL, check=True)
    ms.append((time.perf_counter() - t) * 1000)
stats("id", ms)

ms = []
for _ in range(n):
    t = time.perf_counter()
    p = subprocess.Popen(
        [exe, "proxy", peer, "tcp:" + port, "--addr", addr, "--home", home, "--bind", "127.0.0.1:0"],
        stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, bufsize=0)
    p.stdin.write(b"x")
    got = p.stdout.read(1)
    ms.append((time.perf_counter() - t) * 1000)
    p.stdin.close()
    try:
        p.wait(timeout=10)
    except subprocess.TimeoutExpired:
        p.kill()
    if got != b"x":
        sys.exit("no echo through proxy")
stats("proxy", ms)
PY

grep -E '_ms ' "${SUM}"
echo "★ PROXY-TIME OK" | tee -a "${SUM}"
