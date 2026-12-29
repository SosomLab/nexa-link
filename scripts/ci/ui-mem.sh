#!/usr/bin/env bash
# CI 러너(일회용)에서 창 프로그램(배포 빌드)이 스스로 잡은 메모리를 잰다 — 보이는 창과 숨겨서 뜬 창(`--hidden`).
# 개인 PC에서 돌리는 것이 아니다(창을 띄운다 · docs/15 §4). 쓰는 곳: .github/workflows/ci.yml의 ui 작업.
#
#   bash scripts/ci/ui-mem.sh <nexa-link-ui 경로(release)> <홈 폴더> [<nexa-link-ui 경로(debug)>]
#
# 판정하지 않는다(늘 0으로 끝난다) — 수치만 남긴다: `ui_mem_shown_kb=` · `ui_mem_hidden_kb=`.
# 두 값의 차이가 "숨길 때 그릴 면을 놓으면 얻을 수 있는 최대치"다(T-92 ⑤ — 줄일지는 이 수치를 보고 정한다).
# 재는 값은 scripts/measure.sh의 mem과 같은 뜻이다(macOS physical footprint · Linux Anonymous · Windows private
# bytes). Linux에는 트레이 아이콘이 없어 `--hidden`도 창을 연다 — 두 값이 같게 나오는 것이 맞다.
#
# debug 빌드를 주면 "그린 뒤 숨긴 창"도 잰다(`--then-hide`는 debug 빌드에만 있다):
# `ui_mem_debug_drawn_kb=`(다 그리고 떠 있는 창) · `ui_mem_debug_then_hidden_kb=`(다 그린 뒤 숨긴 창).
# 숨길 때 그릴 면의 픽셀을 놓으므로 뒤의 값이 작아야 한다 — 이것도 판정하지 않는다. `--then-hide`는 숨기기
# 전에 여닫기를 20번 되풀이한다(여닫을 때마다 쌓이는 것이 있으면 뒤의 값이 오히려 커진다 · 로그의
# "window hidden after N of 20 rounds drawn"도 함께 찍는다).
set -u
UI="$1"; HOME_DIR="$2"; DEBUG_UI="${3:-}"
SETTLE="${NLINK_UI_MEM_SETTLE_SECS:-10}"
mem_kb() {
  case "$(uname -s)" in
    MINGW*|MSYS*|CYGWIN*)
      local wp; wp="$(cat "/proc/$1/winpid" 2>/dev/null)" || return 1
      powershell -NoProfile -Command "[int]((Get-Process -Id ${wp}).PrivateMemorySize64 / 1KB)" 2>/dev/null | tr -d '\r ' ;;
    Darwin)
      vmmap --summary "$1" 2>/dev/null | awk '/^Physical footprint:/ { v=$3; u=substr(v,length(v)); n=substr(v,1,length(v)-1);
        if (u=="M") n*=1024; else if (u=="G") n*=1048576; printf "%d\n", n; exit }' ;;
    *) awk '/^Anonymous:/ { print $2; exit }' "/proc/$1/smaps_rollup" 2>/dev/null ;;
  esac
}
one() {
  local name="$1"; shift
  "$UI" --home "$HOME_DIR" "$@" > "ui-mem-$name.log" 2>&1 &
  local pid=$!
  sleep "$SETTLE"
  if kill -0 "$pid" 2>/dev/null; then
    echo "ui_mem_${name}_kb=$(mem_kb "$pid")"
    kill "$pid" 2>/dev/null
  else
    echo "ui_mem_${name}_kb=  (the window ended early)"; cat "ui-mem-$name.log"
  fi
  wait "$pid" 2>/dev/null
}
one shown
one hidden --hidden
# 다 그린 뒤(와 숨긴 뒤) 잰다 — 창은 "frames presented"를 찍고 홈 폴더의 ui-hold-done을 기다린다.
drawn() {
  local name="$1"; shift
  rm -f "$HOME_DIR/ui-hold-done"
  "$DEBUG_UI" --frames 3 --hold-secs 120 --home "$HOME_DIR" "$@" > "ui-mem-$name.log" 2>&1 &
  local pid=$!
  for _ in $(seq 1 60); do
    grep -q 'frames presented' "ui-mem-$name.log" && break
    kill -0 "$pid" 2>/dev/null || break
    sleep 1
  done
  sleep "$SETTLE"
  if kill -0 "$pid" 2>/dev/null && grep -q 'frames presented' "ui-mem-$name.log"; then
    echo "ui_mem_debug_${name}_kb=$(mem_kb "$pid")"
    grep 'window hidden' "ui-mem-$name.log" || true
  else
    echo "ui_mem_debug_${name}_kb=  (the window did not get that far)"; cat "ui-mem-$name.log"
  fi
  touch "$HOME_DIR/ui-hold-done"
  for _ in $(seq 1 30); do kill -0 "$pid" 2>/dev/null || break; sleep 1; done
  kill "$pid" 2>/dev/null
  wait "$pid" 2>/dev/null
  rm -f "$HOME_DIR/ui-hold-done"
}
if [ -n "$DEBUG_UI" ]; then
  drawn drawn
  drawn then_hidden --then-hide
fi
exit 0
