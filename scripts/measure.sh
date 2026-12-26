#!/usr/bin/env bash
# 측정 흐름 — 터널이 더하는 지연과 처리량 손실 · 상주 메모리 · 크기를 수치로 낸다(DR-3 · DR-10 · docs/00 §6).
#
#   scripts/measure.sh [--mib N] [--pings N]      판정 줄: "★ MEASURE OK" / "★ MEASURE 실패: <까닭>"
#   결과: target/measure/<시각>/summary.txt (+ latest 링크) · 표준 출력에는 요약만
#
# 재는 것(전부 이 PC의 loopback — 망 지연이 0에 가까워 터널 자신의 비용만 보인다):
#   direct  = 측정 도구 ↔ 메아리 서버 직접
#   tunnel  = 측정 도구 ↔ connect(접속 측) ↔ QUIC ↔ expose(제공 측) ↔ 메아리 서버
# 예산 판정: scripts/budget.conf의 값을 넘으면 실패한다(각 항목은 "budget ..." 줄로 남는다).
#   구획은 `[all]`과 이 환경의 `[<triple>]`(rustc의 host · NLINK_MEASURE_TRIPLE로 바꿀 수 있다)만 본다.
#   NLINK_MEASURE_NO_BUDGET=1 이면 판정하지 않는다(빌드 옵션 · 설정값 비교처럼 일부러 벗어나 볼 때).
#   NLINK_MEASURE_BUDGET_ONLY=<정규식> 이면 이름이 맞는 항목만 판정한다(CI 러너 — 크기 · 메모리만).
# 격리 홈 · 내가 띄운 프로세스만 끝낸다 · 산출물은 target/measure/ 한 폴더.
set -u
cd "$(dirname "$0")/.."
if [ -x "${HOME}/.cargo/bin/rustup" ]; then PATH="${HOME}/.cargo/bin:${PATH}"; export PATH; fi
# Windows(Git Bash)에는 python3이라는 이름이 없을 수 있다 — python으로 대신한다.
if ! command -v python3 >/dev/null 2>&1; then
  if command -v python >/dev/null 2>&1; then python3() { python "$@"; }; else echo "SKIP: python3 not found"; exit 99; fi
fi
# Windows인가(Git Bash · MSYS). 프로세스 수치는 PowerShell로 읽는다 — `$!`는 MSYS 번호라 Windows 번호로 바꾼다.
case "$(uname -s)" in MINGW*|MSYS*|CYGWIN*) WIN=1 ;; *) WIN=0 ;; esac
# win_proc <pid> <항목>: ws = 작업 집합 · private = 이 프로세스만의 확정 메모리(private bytes) · cpu = CPU 시간(ms).
win_proc() {
  local wp; wp="$(cat "/proc/$1/winpid" 2>/dev/null)" || return 1
  case "$2" in
    ws) powershell -NoProfile -Command "[int]((Get-Process -Id ${wp}).WorkingSet64 / 1KB)" ;;
    private) powershell -NoProfile -Command "[int]((Get-Process -Id ${wp}).PrivateMemorySize64 / 1KB)" ;;
    cpu) powershell -NoProfile -Command "[int]((Get-Process -Id ${wp}).TotalProcessorTime.TotalMilliseconds)" ;;
  esac 2>/dev/null | tr -d '\r '
}

BENCH_ARGS=("$@")
OUT="$(pwd)/target/measure/$(date +%Y%m%d-%H%M%S)-$$"
mkdir -p "${OUT}"
ln -sfn "${OUT}" "$(pwd)/target/measure/latest"
SUM="${OUT}/summary.txt"
PIDS=""
cleanup() {
  for pid in ${PIDS}; do kill "${pid}" 2>/dev/null; done
  for pid in ${PIDS}; do wait "${pid}" 2>/dev/null; done
  rm -rf "${OUT}/home-a" "${OUT}/home-b"
}
trap cleanup EXIT
fail() { echo "★ MEASURE 실패: $*" | tee -a "${SUM}"; exit 1; }
wait_for() { local n=$(( $1 * 10 )); shift; while [ "${n}" -gt 0 ]; do "$@" >/dev/null 2>&1 && return 0; sleep 0.1; n=$((n-1)); done; return 1; }
rss_kb() { if [ "${WIN}" = 1 ]; then win_proc "$1" ws; else ps -o rss= -p "$1" 2>/dev/null | tr -d ' '; fi; }
# 실제 점유 — OS가 이 프로세스 몫으로 치는 메모리. macOS의 ps RSS는 할당기가 "다시 써도 된다"고 돌려준
# 쪽까지 세므로(반납해도 줄지 않는다) physical footprint를 읽는다. Linux의 RSS는 실행 파일 · libc의 파일
# 쪽까지 세고(반납은 힙만 돌려준다) 값도 어림이라, 파일에 기대지 않는 쪽(smaps_rollup의 Anonymous)을 읽는다 —
# 두 OS에서 같은 뜻("이 프로세스가 스스로 잡은 메모리")이 되게. Windows는 같은 뜻으로 private bytes를 읽는다 —
# 작업 집합 쪽 값은 쓰지 않는다: 반납이 작업 집합을 통째로 비워서(SetProcessWorkingSetSize) 잡아 둔 메모리가
# 줄었는지와 무관하게 늘 작게 나온다(b165f8b의 첫 측정). 그 밖의 OS는 RSS로 대신한다.
mem_kb() {
  if [ "${WIN}" = 1 ]; then
    win_proc "$1" private
  elif [ "$(uname -s)" = Darwin ] && command -v vmmap >/dev/null 2>&1; then
    vmmap --summary "$1" 2>/dev/null | awk '/^Physical footprint:/ { v=$3; u=substr(v,length(v)); n=substr(v,1,length(v)-1);
      if (u=="M") n*=1024; else if (u=="G") n*=1048576; printf "%d\n", n; exit }'
  elif [ -r "/proc/$1/smaps_rollup" ]; then
    awk '/^Anonymous:/ { print $2; exit }' "/proc/$1/smaps_rollup"
  else
    rss_kb "$1"
  fi
}
cpu_time() { if [ "${WIN}" = 1 ]; then echo "$(win_proc "$1" cpu)ms"; else ps -o time= -p "$1" 2>/dev/null | tr -d ' '; fi; }
# 프로세스가 지금까지 쓴 CPU 시간(밀리초). Linux는 /proc(10ms 눈금), 그 밖은 ps의 [시:]분:초.백분초.
cpu_ms() {
  if [ "${WIN}" = 1 ]; then win_proc "$1" cpu
  elif [ -r "/proc/$1/stat" ]; then awk '{ print ($14 + $15) * 10 }' "/proc/$1/stat"
  else ps -o time= -p "$1" 2>/dev/null | awk -F: '{ s = 0; for (i = 1; i <= NF; i++) s = s * 60 + $i; printf "%d\n", s * 1000 }'
  fi
}

# NLINK_MEASURE_BIN을 주면 그 실행 파일을 잰다(빌드 옵션 비교용). 없으면 릴리스를 빌드해 잰다.
if [ -n "${NLINK_MEASURE_BIN:-}" ]; then
  BIN="${NLINK_MEASURE_BIN}"; [ -x "${BIN}" ] || fail "NLINK_MEASURE_BIN is not executable: ${BIN}"
else
  bash scripts/release-build.sh -q || fail "release build"
  BIN="$(pwd)/target/release/nexa-link"
fi
if [ -f "${BIN}.exe" ]; then BIN="${BIN}.exe"; fi
unset NLINK_HOME
{
  echo "# measure  commit=$(git rev-parse --short HEAD 2>/dev/null)  $(uname -sm)  $(date '+%Y-%m-%d %H:%M')"
  echo "bin=${BIN#"$(pwd)/"}"
  echo "size_bytes=$(wc -c < "${BIN}" | tr -d ' ')"
} > "${SUM}"

python3 scripts/lib/netbench.py serve > "${OUT}/echo.port" &
PIDS="${PIDS} $!"
wait_for 10 test -s "${OUT}/echo.port" || fail "echo server"
PORT="$(cat "${OUT}/echo.port")"

ID_A="$("${BIN}" id --home "${OUT}/home-a")" || fail "id a"
ID_B="$("${BIN}" id --home "${OUT}/home-b")" || fail "id b"
python3 scripts/lib/netbench.py serve-udp > "${OUT}/echo-udp.port" &
PIDS="${PIDS} $!"
wait_for 10 test -s "${OUT}/echo-udp.port" || fail "udp echo server"
UPORT="$(cat "${OUT}/echo-udp.port")"
"${BIN}" allow "${ID_A}" "tcp:${PORT},udp:${UPORT}" --home "${OUT}/home-b" >/dev/null || fail "allow"
# NLINK_MEASURE_SETTINGS="키=값;키=값" — 양쪽 설정 파일에 적어 설정값별로 비교한다.
if [ -n "${NLINK_MEASURE_SETTINGS:-}" ]; then
  for home in "${OUT}/home-a" "${OUT}/home-b"; do printf '%s\n' "${NLINK_MEASURE_SETTINGS}" | tr ';' '\n' > "${home}/settings.conf"; done
  echo "settings=${NLINK_MEASURE_SETTINGS}" >> "${SUM}"
fi
"${BIN}" expose --home "${OUT}/home-b" --bind 127.0.0.1:0 > "${OUT}/expose.out" 2> "${OUT}/expose.err" &
EXPOSE=$!; PIDS="${PIDS} ${EXPOSE}"
wait_for 20 grep -q '^ready$' "${OUT}/expose.out" || fail "expose did not get ready"
ADDR="$(sed -n 's/^listen //p' "${OUT}/expose.out" | head -1)"
sleep 2
echo "idle_expose_rss_kb=$(rss_kb "${EXPOSE}")" >> "${SUM}"
echo "idle_expose_mem_kb=$(mem_kb "${EXPOSE}")" >> "${SUM}"
if [ "${NLINK_MEASURE_VMMAP:-0}" = 1 ] && command -v vmmap >/dev/null 2>&1; then
  vmmap --summary "${EXPOSE}" > "${OUT}/vmmap-idle.txt" 2>&1 || true
fi

"${BIN}" connect "${ID_B}" "tcp:${PORT}" --port 0 --addr "${ADDR}" --home "${OUT}/home-a" --bind 127.0.0.1:0 \
  > "${OUT}/connect.out" 2> "${OUT}/connect.err" &
CONNECT=$!; PIDS="${PIDS} ${CONNECT}"
wait_for 20 grep -q '^forward ' "${OUT}/connect.out" || fail "connect did not start forwarding"
LOCAL_PORT="$(sed -n 's/^forward 127\.0\.0\.1:\([0-9]*\) .*/\1/p' "${OUT}/connect.out" | head -1)"
[ -n "${LOCAL_PORT}" ] || fail "no local port"

python3 scripts/lib/netbench.py bench "${PORT}" direct ${BENCH_ARGS[@]+"${BENCH_ARGS[@]}"} >> "${SUM}" || fail "direct bench"
python3 scripts/lib/netbench.py bench "${LOCAL_PORT}" tunnel ${BENCH_ARGS[@]+"${BENCH_ARGS[@]}"} >> "${SUM}" || fail "tunnel bench"
# 부하 중의 작은 왕복 — 같은 터널(연결 하나)에서 대량 전송이 도는 동안 입력 크기의 왕복이 얼마나
# 밀리는가(DR-13 · 흐름 우선순위의 근거). 부하는 내가 띄워서 끝나면 내가 끝낸다.
busy() {
  # shellcheck disable=SC2086
  python3 scripts/lib/netbench.py flood "$1" 60 ${3:-} &
  local flood=$!
  sleep 0.5
  python3 scripts/lib/netbench.py ping "$1" "$2" --pings 1000 >> "${SUM}"
  local rc=$?
  kill "${flood}" 2>/dev/null; wait "${flood}" 2>/dev/null
  return "${rc}"
}
busy "${PORT}" direct_busy || fail "direct busy ping"
busy "${LOCAL_PORT}" tunnel_busy || fail "tunnel busy ping"
# 화면 전송에 가까운 부하(20 Mbps 고른 흐름) — 포화가 아닐 때의 값.
busy "${PORT}" direct_load20 20 || fail "direct load ping"
busy "${LOCAL_PORT}" tunnel_load20 20 || fail "tunnel load ping"
# 동시 세션 — 연결 8개가 한 터널(QUIC 연결 하나의 스트림 8개)을 함께 쓸 때의 작은 왕복.
python3 scripts/lib/netbench.py multi "${PORT}" direct_multi8 >> "${SUM}" || fail "direct multi"
python3 scripts/lib/netbench.py multi "${LOCAL_PORT}" tunnel_multi8 >> "${SUM}" || fail "tunnel multi"
{
  echo "loaded_expose_rss_kb=$(rss_kb "${EXPOSE}") cpu_time=$(cpu_time "${EXPOSE}")"
  echo "loaded_connect_rss_kb=$(rss_kb "${CONNECT}") cpu_time=$(cpu_time "${CONNECT}")"
  echo "loaded_expose_mem_kb=$(mem_kb "${EXPOSE}")"
} >> "${SUM}"
grep -q '^path direct ' "${OUT}/connect.out" || fail "tunnel did not report a direct path"
# 유휴 CPU — 터널이 이어진 채 아무것도 오가지 않는 10초 동안 양쪽 에이전트가 쓴 CPU 시간(DR-3).
# 연결 유지 신호 · 타이머가 전부다. 계속 도는 고리가 생기면 여기서 드러난다.
C0=$(( $(cpu_ms "${EXPOSE}") + $(cpu_ms "${CONNECT}") ))
sleep 10
echo "idle_connected_cpu_ms=$(( $(cpu_ms "${EXPOSE}") + $(cpu_ms "${CONNECT}") - C0 ))" >> "${SUM}"
# 부하가 지나간 뒤의 상주 — 동작 중에 늘어난 메모리가 유휴에서 되돌아오는가(사용자 2026-12-24).
#  loaded = 부하 직후 / settled = 조용해지고 12초(터널은 이어진 채) / released = 상대가 끊고 11초(세션 없음).
#  반납은 조용해진 뒤 `mem.reclaim_idle_secs`(기본 5초)의 한두 주기 안에 일어난다 — 그보다 길게 기다린다.
sleep 2
{
  echo "settled_expose_rss_kb=$(rss_kb "${EXPOSE}")"
  echo "settled_expose_mem_kb=$(mem_kb "${EXPOSE}")"
  echo "settled_connect_mem_kb=$(mem_kb "${CONNECT}")"
} >> "${SUM}"
kill "${CONNECT}" 2>/dev/null; wait "${CONNECT}" 2>/dev/null
sleep 13
echo "released_expose_mem_kb=$(mem_kb "${EXPOSE}")" >> "${SUM}"
# 한꺼번에 몰리는 UDP — 1,200바이트 40개를 40ms마다(약 9.6 Mbps · 화면 한 장이 여러 데이터그램으로 나가는 모양)
# 150번 보내고 메아리로 돌아오지 않은 비율. 송신 대기열(`udp.send_buffer_bytes`)이 작으면 여기서 크게 버린다
# (12-26 실측: 64 KiB 0.4~2.3% · 16 KiB 37~52% — 기본값을 줄였다가 이 측정이 없어 놓쳤다 · T-63).
# 메모리 측정이 다 끝난 뒤에 따로 접속해서 잰다(앞의 수치를 흔들지 않게).
# 같은 기기의 접속을 하나 더 살려 둔 채로 잰다 — 전송은 선택 경로를 상대 기기마다 하나만 두어서, 둘째 접속의
# UDP가 직접 경로 보호(`udp.direct_guard=selected`)에 전부 막힌 적이 있다(12-26 · Windows 러너에서 100% 손실로
# 드러났다 · 앞 접속이 닫는 말 없이 죽은 뒤에도 같다).
"${BIN}" connect "${ID_B}" "tcp:${PORT}" --port 0 --addr "${ADDR}" --home "${OUT}/home-a" --bind 127.0.0.1:0 \
  > "${OUT}/connect-2.out" 2> "${OUT}/connect-2.err" &
CONNECT2=$!; PIDS="${PIDS} ${CONNECT2}"
wait_for 20 grep -q '^path direct ' "${OUT}/connect-2.out" || fail "the second connect did not get a direct path"
"${BIN}" connect "${ID_B}" "udp:${UPORT}" --port 0 --addr "${ADDR}" --home "${OUT}/home-a" --bind 127.0.0.1:0 \
  > "${OUT}/connect-udp.out" 2> "${OUT}/connect-udp.err" &
CONNECT_UDP=$!; PIDS="${PIDS} ${CONNECT_UDP}"
wait_for 20 grep -q '^forward-udp ' "${OUT}/connect-udp.out" || fail "udp connect did not start forwarding"
UDP_LOCAL="$(sed -n 's/^forward-udp 127\.0\.0\.1:\([0-9]*\) .*/\1/p' "${OUT}/connect-udp.out" | head -1)"
[ -n "${UDP_LOCAL}" ] || fail "no local udp port"
# 먼저 조금 보내 연결과 경로를 덥힌다. 본 측정은 새 소켓 = 새 흐름이라, 흐름이 허용되기 전에 온 첫 묶음 40개 가운데
# 붙잡아 두는 16개(udp.rs PENDING_MAX)를 넘는 24개는 버려진다 — 그래서 손실의 바닥값이 24/6000 = 0.40%다.
# 덥히기의 결과도 남긴다(판정하지 않는다) — 본 측정이 하나도 못 받았을 때 처음부터 안 됐는지를 가른다.
python3 scripts/lib/netbench.py uping "${UDP_LOCAL}" udp_warmup --pings 40 --ping-bytes 1200 --gap-ms 20 2>> "${OUT}/udp-bench.err" \
  | sed 's/^udp_warmup /# udp_warmup /' >> "${SUM}"
# 같은 묶음을 터널 없이 메아리 서버에 바로 — 여기서도 잃으면 측정 도구나 그 기기 탓이다(판정하지 않는다 · T-66).
python3 scripts/lib/netbench.py uping "${UPORT}" udp_burst_direct --pings 6000 --ping-bytes 1200 --gap-ms 40 --burst 40 2>> "${OUT}/udp-bench.err" \
  | sed 's/^udp_burst_direct /# udp_burst_direct /' >> "${SUM}"
python3 scripts/lib/netbench.py uping "${UDP_LOCAL}" udp_burst --pings 6000 --ping-bytes 1200 --gap-ms 40 --burst 40 \
  >> "${SUM}" 2>> "${OUT}/udp-bench.err" || fail "udp burst"
sed -n 's/^udp_burst .*lost_pct=\([0-9.]*\).*/udp_burst_lost_pct=\1/p' "${SUM}" >> "${SUM}"
# 하나도 돌아오지 않았으면 손실이 많은 것이 아니라 길이 막힌 것이다 — 어느 쪽에서 막혔는지 볼 것을 남긴다
# (`udp sending` · `udp held` · 거절 줄 · 측정 도구의 소켓 오류).
if grep -q '^udp_burst_lost_pct=100' "${SUM}"; then
  {
    echo "# udp_burst: nothing came back — tails follow"
    for f in connect-udp.out connect-udp.err expose.err udp-bench.err; do
      echo "# --- ${f}"
      tail -n 12 "${OUT}/${f}" 2>/dev/null | sed 's/^/#   /'
    done
  } >> "${SUM}"
  # 손실률 예산을 판정하지 않는 곳(CI 러너)에서도 실패다 — 길이 막힌 것은 흔들림이 아니다.
  cat "${SUM}"
  fail "udp burst: nothing came back"
fi
kill "${CONNECT_UDP}" "${CONNECT2}" 2>/dev/null; wait "${CONNECT_UDP}" "${CONNECT2}" 2>/dev/null
# 어디서 잃었는지 가르는 자료(판정하지 않는다 · T-66): 제공 측이 흐름을 닫으며 남기는 수 —
# 6000 - 24 - received = 가는 길 · received - sent = 메아리 서버까지 · sent - 돌아온 수 = 오는 길.
wait_for 5 sh -c "[ \"\$(grep -c '^flow peer=' '${OUT}/expose.err')\" -ge 2 ]" || true
grep '^flow peer=' "${OUT}/expose.err" | sed 's/^flow peer=[^ ]* /# udp_flow_expose /' >> "${SUM}"
# 무엇이 메모리를 붙들고 있는지(선택 · macOS) — NLINK_MEASURE_VMMAP=1이면 영역별 요약을 남긴다.
if [ "${NLINK_MEASURE_VMMAP:-0}" = 1 ] && command -v vmmap >/dev/null 2>&1; then
  vmmap --summary "${EXPOSE}" > "${OUT}/vmmap-released.txt" 2>&1 || true
fi

# 비교 줄 — 더해진 지연(마이크로초)과 처리량 비율.
python3 - "${SUM}" >> "${SUM}" <<'PY'
import re, sys
rows = {}
for line in open(sys.argv[1], encoding='utf-8'):
    m = re.match(r'(direct|tunnel|direct_busy|tunnel_busy|direct_load20|tunnel_load20|direct_multi8|tunnel_multi8) (.*)', line)
    if m:
        rows[m.group(1)] = dict(kv.split('=') for kv in m.group(2).split())
d, t = rows['direct'], rows['tunnel']
db, tb = rows['direct_busy'], rows['tunnel_busy']
print('added_busy rtt_p50_us=%d rtt_p99_us=%d' % (
    int(tb['rtt_p50_us']) - int(db['rtt_p50_us']),
    int(tb['rtt_p99_us']) - int(db['rtt_p99_us'])))
dm, tm = rows['direct_multi8'], rows['tunnel_multi8']
print('added_multi8 rtt_p50_us=%d rtt_p99_us=%d' % (
    int(tm['rtt_p50_us']) - int(dm['rtt_p50_us']),
    int(tm['rtt_p99_us']) - int(dm['rtt_p99_us'])))
dl, tl = rows['direct_load20'], rows['tunnel_load20']
print('added_load20 rtt_p50_us=%d rtt_p99_us=%d' % (
    int(tl['rtt_p50_us']) - int(dl['rtt_p50_us']),
    int(tl['rtt_p99_us']) - int(dl['rtt_p99_us'])))
print('added rtt_p50_us=%d rtt_p99_us=%d throughput_ratio=%.3f' % (
    int(t['rtt_p50_us']) - int(d['rtt_p50_us']),
    int(t['rtt_p99_us']) - int(d['rtt_p99_us']),
    float(t['mbps']) / float(d['mbps'])))
PY
[ $? -eq 0 ] || fail "compare"

# 예산 판정 — 넘은 항목 이름을 모아 한 줄로 실패시킨다.
if [ -z "${NLINK_MEASURE_NO_BUDGET:-}" ]; then
  TRIPLE="${NLINK_MEASURE_TRIPLE:-$(rustc -vV 2>/dev/null | sed -n 's/^host: //p')}"
  [ -n "${TRIPLE}" ] || fail "budget: cannot tell the target (set NLINK_MEASURE_TRIPLE)"
  echo "budget_target=${TRIPLE}${NLINK_MEASURE_BUDGET_ONLY:+ only=${NLINK_MEASURE_BUDGET_ONLY}}" >> "${SUM}"
  OVER="$(python3 - "${SUM}" scripts/budget.conf "${TRIPLE}" "${NLINK_MEASURE_BUDGET_ONLY:-}" <<'PY'
import re, sys
vals = {}
for line in open(sys.argv[1], encoding='utf-8'):
    line = line.strip()
    m = re.match(r'(direct|tunnel|added|direct_busy|tunnel_busy|added_busy|direct_load20|tunnel_load20|added_load20|direct_multi8|tunnel_multi8|added_multi8) (.*)', line)
    if m:
        for kv in m.group(2).split():
            k, v = kv.split('=')
            vals[m.group(1) + '_' + k] = float(v)
        continue
    for kv in line.split():
        if '=' in kv and not line.startswith('#'):
            k, v = kv.split('=', 1)
            try:
                vals.setdefault(k, float(v))
            except ValueError:
                pass
over = []
num = lambda v: '%d' % v if v == int(v) else '%.3f' % v
out = open(sys.argv[1], 'a', encoding='utf-8')
# 구획: [all]과 이 환경의 [<triple>]만 본다. 이 환경의 구획이 아예 없으면 실패한다 — 예산 없이 통과로 보이지 않게.
triple, only = sys.argv[3], sys.argv[4]
section, seen, judged = 'all', False, 0
for line in open(sys.argv[2], encoding='utf-8'):
    parts = line.split('#')[0].split()
    if not parts:
        continue
    if len(parts) == 1 and parts[0].startswith('[') and parts[0].endswith(']'):
        section = parts[0][1:-1]
        seen = seen or section == triple
        continue
    if section not in ('all', triple):
        continue
    name, op, limit = parts[0], parts[1], float(parts[2])
    # NLINK_MEASURE_BUDGET_ONLY = 판정할 이름의 정규식(러너에서 흔들리는 항목을 빼려고).
    if only and not re.search(only, name):
        continue
    judged += 1
    if name not in vals:
        out.write('budget %s MISSING\n' % name)
        over.append(name)
        continue
    ok = vals[name] <= limit if op == 'max' else vals[name] >= limit
    out.write('budget %s %s %s %s %s\n' % (name, num(vals[name]), op, num(limit), 'ok' if ok else 'OVER'))
    if not ok:
        over.append(name)
if not seen:
    out.write('budget section [%s] MISSING\n' % triple)
    over.append('no-section-for-' + triple)
# 고르는 식이 아무 항목과도 맞지 않으면 0개를 판정하고 통과로 보인다 — 실패로 한다.
if judged == 0:
    out.write('budget judged 0 items\n')
    over.append('nothing-judged')
print(' '.join(over))
PY
)" || fail "budget check"
  [ -z "${OVER}" ] || { cat "${SUM}"; fail "budget ${OVER}"; }
fi
echo "★ MEASURE OK" >> "${SUM}"
cat "${SUM}"
