#!/usr/bin/env bash
# push 뒤 CI를 끝까지 지켜보고 요약만 낸다 — 손으로 `gh run view`를 되풀이하지 않는다(docs/15 §4 · DR-6).
#
#   scripts/ci-watch.sh [<커밋>] [--workflow ci] [--reruns 3] [--grep '<정규식>'] [--timeout-min 90]
#
# 하는 일: 그 커밋의 실행을 찾는다 → 끝날 때까지 기다린다 → 러너를 받지 못해 취소된 작업(cancelled)은
# 실패한 것만 다시 돌린다(--reruns 번까지 · macOS 러너 미배정이 잦다) → 작업별 결과와, --grep을 주면
# 통과한 작업 로그에서 그 줄들(예: 'ui_mem_|ui_size_bytes=[0-9]')을 뽑아 적는다.
# 취소된 까닭은 가리지 못한다 — 사람이 일부러 취소한 실행도 다시 돌린다(그럴 때는 --reruns 0).
# 실패(failure)한 작업은 다시 돌리지 않고 그 로그의 첫 오류 몇 줄을 적는다.
# 판정은 마지막 줄 "★ CI OK(<통과>/<전체>) <커밋>" / "★ CI 실패: <작업들>" 로만 한다.
# 전체 기록 = target/ci-watch/<커밋>.log (요약은 표준 출력). 오래 걸리므로 뒤에서 돌리고 판정 줄만 읽는다.
set -u
cd "$(dirname "$0")/.."
SHA=HEAD; WORKFLOW=ci; RERUNS=3; GREP=""; TIMEOUT_MIN=90
while [ $# -gt 0 ]; do
  case "$1" in
    --workflow) WORKFLOW="$2"; shift 2 ;;
    --reruns) RERUNS="$2"; shift 2 ;;
    --grep) GREP="$2"; shift 2 ;;
    --timeout-min) TIMEOUT_MIN="$2"; shift 2 ;;
    -*) echo "unknown option: $1"; exit 2 ;;
    *) SHA="$1"; shift ;;
  esac
done
FULL="$(git rev-parse "${SHA}^{commit}" 2>/dev/null)" || { echo "★ CI 실패: no such commit ${SHA}"; exit 2; }
SHORT="$(git rev-parse --short "$FULL")"
REPO="$(gh repo view --json nameWithOwner -q .nameWithOwner)" || { echo "★ CI 실패: gh cannot see the repository"; exit 2; }
mkdir -p target/ci-watch
LOG="target/ci-watch/${SHORT}.log"
: > "$LOG"
say() { printf '%s\n' "$*" | tee -a "$LOG"; }
note() { printf '%s %s\n' "$(date +%H:%M:%S)" "$*" >> "$LOG"; }
DEADLINE=$(( $(date +%s) + TIMEOUT_MIN * 60 ))
late() { [ "$(date +%s)" -ge "$DEADLINE" ]; }

# 실행이 생길 때까지(push 직후에는 아직 없다).
ID=""
for _ in $(seq 1 30); do
  ID="$(gh run list --commit "$FULL" --workflow "$WORKFLOW" --json databaseId -q '.[0].databaseId' 2>/dev/null)"
  [ -n "$ID" ] && break
  sleep 10
done
[ -n "$ID" ] || { say "★ CI 실패: no ${WORKFLOW} run for ${SHORT} ([skip ci]?)"; exit 1; }
note "run ${ID}"

jobs() { gh run view "$ID" --json jobs -q '.jobs[] | [.databaseId, .conclusion, .name] | @tsv' 2>/dev/null; }
ROUND=0
while :; do
  until [ "$(gh run view "$ID" --json status -q .status 2>/dev/null)" = completed ]; do
    late && { say "★ CI 실패: ${SHORT} still running after ${TIMEOUT_MIN} min (run ${ID})"; exit 1; }
    sleep 60
  done
  J="$(jobs)"
  note "round ${ROUND}: $(printf '%s' "$J" | awk -F'\t' '{print $3"="$2}' | paste -sd' ' -)"
  # 실패가 있으면 다시 돌리지 않는다 — 취소만 있을 때 다시 돌린다.
  printf '%s\n' "$J" | awk -F'\t' '$2=="failure"' | grep -q . && break
  printf '%s\n' "$J" | awk -F'\t' '$2=="cancelled"' | grep -q . || break
  [ "$ROUND" -ge "$RERUNS" ] && break
  ROUND=$((ROUND + 1))
  gh run rerun "$ID" --failed >> "$LOG" 2>&1 || break
  sleep 30
done

J="$(jobs)"
TOTAL="$(printf '%s\n' "$J" | grep -c .)"
PASSED="$(printf '%s\n' "$J" | awk -F'\t' '$2=="success"' | grep -c .)"
BAD="$(printf '%s\n' "$J" | awk -F'\t' '$2!="success" {printf " %s(%s)", $3, $2}')"
say "# ${WORKFLOW} ${SHORT} run=${ID} reruns=${ROUND}"
printf '%s\n' "$J" | while IFS="$(printf '\t')" read -r jid concl name; do
  [ -n "$jid" ] || continue
  say "$(printf '%-10s %s' "$concl" "$name")"
  if [ "$concl" = failure ]; then
    gh api --allow-escape-sequences "repos/${REPO}/actions/jobs/${jid}/logs" 2>/dev/null \
      | grep -m 8 -E 'error(\[|:)|FAILED|panicked|##\[error\]' | cut -c1-220 | sed -E 's/^[0-9TZ:.-]+ /     | /' | tee -a "$LOG"
  elif [ -n "$GREP" ] && [ "$concl" = success ]; then
    gh api --allow-escape-sequences "repos/${REPO}/actions/jobs/${jid}/logs" 2>/dev/null \
      | grep -E "$GREP" | grep -v -E 'echo |grep ' | cut -c1-220 | sed -E 's/^[0-9TZ:.-]+ /     | /' | tee -a "$LOG"
  fi
done
if [ -z "$BAD" ] && [ "$TOTAL" -gt 0 ]; then
  say "★ CI OK(${PASSED}/${TOTAL}) ${SHORT}"
  exit 0
fi
say "★ CI 실패:${BAD} — ${SHORT} (log: ${LOG})"
exit 1
