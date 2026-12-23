#!/usr/bin/env bash
# 임시 산출물 정리 — 이 프로젝트 접두(nlink-)와 target/<흐름>/ 산출 폴더 가운데 보존 기간이 지난 것만 지운다(docs/15 §5).
#   scripts/tmp-clean.sh            # 지울 후보와 크기만 보인다
#   scripts/tmp-clean.sh --apply    # 실제로 지운다
# 다른 프로젝트의 임시물은 건드리지 않는다(접두 화이트리스트).
set -u
DAYS="${NLINK_TMP_AGE_DAYS:-7}"
APPLY=0; [ "${1:-}" = "--apply" ] && APPLY=1
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
TMP="${TMPDIR:-/tmp}"
n=0
while IFS= read -r p; do
  [ -n "${p}" ] || continue
  n=$((n + 1))
  printf '%s\t%s\n' "$(du -sh "${p}" 2>/dev/null | cut -f1)" "${p}"
  [ "${APPLY}" = 1 ] && rm -rf -- "${p}"
done <<LIST
$(find "${TMP%/}" -maxdepth 1 -name 'nlink-*' -mtime "+${DAYS}" 2>/dev/null)
$(find "${ROOT}/target/gate" "${ROOT}/target/verify" "${ROOT}/target/perf" -mindepth 1 -maxdepth 1 -type d -mtime "+${DAYS}" 2>/dev/null)
LIST
if [ "${APPLY}" = 1 ]; then echo "★ TMP-CLEAN OK(삭제 ${n})"; else echo "★ TMP-CLEAN 후보 ${n}(삭제하려면 --apply)"; fi
