#!/usr/bin/env bash
# 망 흉내 측정 — 지연 · 손실 · 대역 제한이 있는 경로에서 터널의 지연과 처리량을 잰다(DR-10 · R-7의 이 PC 가능 부분).
#
#   scripts/netem.sh [--delay-ms N] [--mbps F] [--loss-pct F] [--jitter-ms N] [--queue-ms N] [--mtu N] [--mib N] [--pings N]
#       기본: 한 방향 25ms(왕복 50ms) · 50 Mbps · 손실 0 · 대량 16 MiB · 왕복 300회
#       --mtu N = 경로 MTU(IP 패킷 크기 · 0 = 제한 없음): 그보다 큰 패킷이 조용히 사라지는 구간을 흉내 낸다.
#   판정 줄: "★ NETEM OK" / "★ NETEM 실패: <까닭>"     결과: target/netem/<시각>/summary.txt
#   NLINK_MEASURE_SETTINGS="키=값;키=값" — 양쪽 설정 파일에 적어 설정값별로 비교한다.
#   NLINK_MEASURE_BIN — 잴 실행 파일(없으면 릴리스를 빌드).
#
# 구성: 측정 도구 ↔ connect(127.0.0.1) ↔ [망 흉내 scripts/lib/netem.py] ↔ expose(::1) ↔ 메아리 서버
#   접속 측은 IPv4, 제공 측은 IPv6에만 묶는다 — 서로의 주소로 직접 보낼 수 없어 망 흉내를 건너뛰지 못한다.
# 재는 것:
#   idle  = 다른 흐름이 없을 때의 작은 왕복 / bulk = 대량 전송 처리량
#   busy  = 대량 전송이 도는 동안의 작은 왕복(같은 터널 · 연결 하나) — 입력이 화면에 밀리는 정도
#   paced = 10ms 간격으로 기다리지 않고 보내는 작은 메시지의 왕복 — 스트림(TCP 서비스)과 데이터그램(UDP 서비스).
#           손실이 있을 때 스트림은 재전송을 기다리느라 뒤 메시지까지 늦고, 데이터그램은 잃고 지나간다(DR-12).
# 격리 홈 · 내가 띄운 프로세스만 끝낸다 · 산출물은 target/netem/ 한 폴더.
set -u
cd "$(dirname "$0")/.."
if [ -x "${HOME}/.cargo/bin/rustup" ]; then PATH="${HOME}/.cargo/bin:${PATH}"; export PATH; fi
command -v python3 >/dev/null 2>&1 || { echo "SKIP: python3 not found"; exit 99; }

DELAY=25; MBPS=50; LOSS=0; JITTER=0; QUEUE=50; MTU=0; MIB=16; PINGS=300
while [ $# -ge 2 ]; do
  case "$1" in
    --delay-ms) DELAY="$2" ;; --mbps) MBPS="$2" ;; --loss-pct) LOSS="$2" ;; --jitter-ms) JITTER="$2" ;;
    --queue-ms) QUEUE="$2" ;; --mtu) MTU="$2" ;; --mib) MIB="$2" ;; --pings) PINGS="$2" ;;
    *) echo "unknown option: $1"; exit 2 ;;
  esac
  shift 2
done
[ $# -eq 0 ] || { echo "unknown argument: $1"; exit 2; }

OUT="$(pwd)/target/netem/$(date +%Y%m%d-%H%M%S)-$$"
mkdir -p "${OUT}"
ln -sfn "${OUT}" "$(pwd)/target/netem/latest"
SUM="${OUT}/summary.txt"
PIDS=""
cleanup() {
  for pid in ${PIDS}; do kill "${pid}" 2>/dev/null; done
  for pid in ${PIDS}; do wait "${pid}" 2>/dev/null; done
  rm -rf "${OUT}/home-a" "${OUT}/home-b"
}
trap cleanup EXIT
fail() { echo "★ NETEM 실패: $*" | tee -a "${SUM}"; exit 1; }
wait_for() { local n=$(( $1 * 10 )); shift; while [ "${n}" -gt 0 ]; do "$@" >/dev/null 2>&1 && return 0; sleep 0.1; n=$((n-1)); done; return 1; }

if [ -n "${NLINK_MEASURE_BIN:-}" ]; then
  BIN="${NLINK_MEASURE_BIN}"; [ -x "${BIN}" ] || fail "NLINK_MEASURE_BIN is not executable: ${BIN}"
else
  bash scripts/release-build.sh -q || fail "release build"
  BIN="$(pwd)/target/release/nexa-link"
fi
unset NLINK_HOME
{
  echo "# netem  commit=$(git rev-parse --short HEAD 2>/dev/null)  $(uname -sm)  $(date '+%Y-%m-%d %H:%M')"
  echo "path delay_ms=${DELAY} (rtt $((DELAY * 2))ms) mbps=${MBPS} loss_pct=${LOSS} jitter_ms=${JITTER} queue_ms=${QUEUE} mtu=${MTU}"
} > "${SUM}"

python3 scripts/lib/netbench.py serve > "${OUT}/echo.port" &
PIDS="${PIDS} $!"
wait_for 10 test -s "${OUT}/echo.port" || fail "echo server"
PORT="$(cat "${OUT}/echo.port")"
python3 scripts/lib/netbench.py serve-udp > "${OUT}/echo-udp.port" &
PIDS="${PIDS} $!"
wait_for 10 test -s "${OUT}/echo-udp.port" || fail "udp echo server"
UPORT="$(cat "${OUT}/echo-udp.port")"

ID_A="$("${BIN}" id --home "${OUT}/home-a")" || fail "id a"
ID_B="$("${BIN}" id --home "${OUT}/home-b")" || fail "id b"
"${BIN}" allow "${ID_A}" "tcp:${PORT},udp:${UPORT}" --home "${OUT}/home-b" >/dev/null || fail "allow"
if [ -n "${NLINK_MEASURE_SETTINGS:-}" ]; then
  for home in "${OUT}/home-a" "${OUT}/home-b"; do printf '%s\n' "${NLINK_MEASURE_SETTINGS}" | tr ';' '\n' > "${home}/settings.conf"; done
  echo "settings=${NLINK_MEASURE_SETTINGS}" >> "${SUM}"
fi
"${BIN}" expose --home "${OUT}/home-b" --bind '[::1]:0' > "${OUT}/expose.out" 2> "${OUT}/expose.err" &
PIDS="${PIDS} $!"
wait_for 20 grep -q '^ready$' "${OUT}/expose.out" || fail "expose did not get ready"
ADDR="$(sed -n 's/^listen //p' "${OUT}/expose.out" | head -1)"
[ -n "${ADDR}" ] || fail "no listen address"

python3 scripts/lib/netem.py "${ADDR}" --delay-ms "${DELAY}" --mbps "${MBPS}" --loss-pct "${LOSS}" \
  --jitter-ms "${JITTER}" --queue-ms "${QUEUE}" --mtu "${MTU}" > "${OUT}/netem.port" 2> "${OUT}/netem.err" &
NETEM=$!; PIDS="${PIDS} ${NETEM}"
wait_for 10 test -s "${OUT}/netem.port" || fail "netem did not start"
FRONT="$(cat "${OUT}/netem.port")"

"${BIN}" connect "${ID_B}" "tcp:${PORT}" --port 0 --addr "127.0.0.1:${FRONT}" --home "${OUT}/home-a" --bind 127.0.0.1:0 \
  > "${OUT}/connect.out" 2> "${OUT}/connect.err" &
PIDS="${PIDS} $!"
wait_for 30 grep -q '^forward ' "${OUT}/connect.out" || fail "connect did not start forwarding"
LOCAL_PORT="$(sed -n 's/^forward 127\.0\.0\.1:\([0-9]*\) .*/\1/p' "${OUT}/connect.out" | head -1)"
[ -n "${LOCAL_PORT}" ] || fail "no local port"

# UDP 서비스용 두 번째 접속(망 흉내도 따로 하나 — 같은 조건).
python3 scripts/lib/netem.py "${ADDR}" --delay-ms "${DELAY}" --mbps "${MBPS}" --loss-pct "${LOSS}" \
  --jitter-ms "${JITTER}" --queue-ms "${QUEUE}" --mtu "${MTU}" --seed 2 > "${OUT}/netem2.port" 2> "${OUT}/netem2.err" &
PIDS="${PIDS} $!"
wait_for 10 test -s "${OUT}/netem2.port" || fail "second netem did not start"
"${BIN}" connect "${ID_B}" "udp:${UPORT}" --port 0 --addr "127.0.0.1:$(cat "${OUT}/netem2.port")" --home "${OUT}/home-a" \
  --bind 127.0.0.1:0 > "${OUT}/connect-udp.out" 2> "${OUT}/connect-udp.err" &
PIDS="${PIDS} $!"
wait_for 30 grep -q '^forward-udp ' "${OUT}/connect-udp.out" || fail "udp connect did not start forwarding"
UDP_LOCAL="$(sed -n 's/^forward-udp 127\.0\.0\.1:\([0-9]*\) .*/\1/p' "${OUT}/connect-udp.out" | head -1)"
[ -n "${UDP_LOCAL}" ] || fail "no local udp port"

python3 scripts/lib/netbench.py tping "${LOCAL_PORT}" stream_paced --pings 1000 --gap-ms 10 >> "${SUM}" || fail "stream paced"
python3 scripts/lib/netbench.py uping "${UDP_LOCAL}" dgram_paced --pings 1000 --gap-ms 10 >> "${SUM}" || fail "datagram paced"
python3 scripts/lib/netbench.py bench "${LOCAL_PORT}" tunnel --pings "${PINGS}" --mib "${MIB}" >> "${SUM}" || fail "bench"
python3 scripts/lib/netbench.py flood "${LOCAL_PORT}" 600 &
FLOOD=$!; PIDS="${PIDS} ${FLOOD}"
sleep 2
python3 scripts/lib/netbench.py ping "${LOCAL_PORT}" tunnel_busy --pings "${PINGS}" >> "${SUM}" || fail "busy ping"
kill "${FLOOD}" 2>/dev/null; wait "${FLOOD}" 2>/dev/null
grep -q '^path direct ' "${OUT}/connect.out" || fail "tunnel did not report a direct path"
kill "${NETEM}" 2>/dev/null; wait "${NETEM}" 2>/dev/null
cat "${OUT}/netem.err" >> "${SUM}"

# 한 줄 요약 — 경로 왕복(지연 × 2)을 뺀, 터널이 더한 몫.
python3 - "${SUM}" "$((DELAY * 2000))" >> "${SUM}" <<'PY'
import re, sys
rows = {}
for line in open(sys.argv[1], encoding='utf-8'):
    m = re.match(r'(tunnel|tunnel_busy) (.*)', line)
    if m:
        rows[m.group(1)] = dict(kv.split('=') for kv in m.group(2).split())
base = int(sys.argv[2])
t, b = rows['tunnel'], rows['tunnel_busy']
print('result idle_over_path_us=%d busy_over_path_us=%d busy_p99_over_path_us=%d mbps=%s' % (
    int(t['rtt_p50_us']) - base, int(b['rtt_p50_us']) - base, int(b['rtt_p99_us']) - base, t['mbps']))
PY
[ $? -eq 0 ] || fail "summary"
echo "★ NETEM OK" >> "${SUM}"
cat "${SUM}"
