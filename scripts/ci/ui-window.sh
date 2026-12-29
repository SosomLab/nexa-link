#!/usr/bin/env bash
# CI 러너(일회용)에서 창을 실제로 띄워 그리게 하고 화면을 찍는다 — 개인 PC에서 돌리는 것이 아니다
# (개인 PC에서는 창을 띄우지 않는다 · docs/15 §4). 쓰는 곳: .github/workflows/ci.yml의 ui 작업.
#
#   bash scripts/ci/ui-window.sh <이름> <nexa-link-ui 경로> <홈 폴더> [창에 더 줄 인자...]
#
# 더 줄 인자의 예 = `--settings`(설정 화면을 연 채로 — 구역이 창 안에 다 보이는지 그림으로 본다).
#
# 창은 에이전트의 첫 답 뒤 3장을 그리고 "frames presented"를 찍은 채 떠 있다가, 홈 폴더에 ui-hold-done
# 파일이 생기면 끝난다(시간으로 맞추지 않는다). 판정 = 창 프로그램의 종료 코드(창 · 그릴 면 · 화면에 올리기
# 가운데 하나라도 안 되면 0이 아니다) + Windows · macOS에서는 "tray shown" 줄. 그림(window-<이름>-<os>.png)은 사람이 본다 — 찍기가 안 되는 러너는
# 그림 없이 넘어간다. Linux는 DISPLAY가 잡혀 있어야 한다(부르는 쪽이 Xvfb를 띄운다).
set -u
NAME="$1"; UI="$2"; HOME_DIR="$3"; shift 3
OS="${RUNNER_OS:-$(uname -s)}"
LOG="window-$NAME.log"
# 창 제목 — debug 빌드는 "(Debug)"가 붙는다(crates/nlink-ui/src/view.rs의 TITLE). 다르게 찍으려면 UI_TITLE로.
case "$UI" in
  */debug/*) TITLE="${UI_TITLE:-Nexa Link (Debug)}" ;;
  *) TITLE="${UI_TITLE:-Nexa Link}" ;;
esac
SHOT_LOST=0
rm -f "$HOME_DIR/ui-hold-done"

"$UI" --frames 3 --hold-secs 120 --home "$HOME_DIR" "$@" > "$LOG" 2>&1 &
PID=$!
for _ in $(seq 1 60); do
  grep -q 'frames presented' "$LOG" && break
  kill -0 "$PID" 2>/dev/null || break
  sleep 1
done
if grep -q 'frames presented' "$LOG"; then
  sleep 1
  case "$OS" in
    Linux) xwd -root -silent | convert xwd:- "window-$NAME-linux.png" ;;
    macOS) screencapture -x "window-$NAME-macos.png" ;;
    # 화면 전체를 찍으면 러너의 터미널 창에 가려진다 — 우리 창만 찾아 찍는다.
    # 제목이 똑같아야 찾는다(FindWindowW) — 찍는 빌드의 제목을 넘긴다. 창은 떠 있는데("frames presented") 그
    # 제목으로 찾지 못했으면 제목이 어긋난 것이다: 그림이 조용히 빠지지 않게 실패로 센다(찾았는데 찍기만 안 된
    # 것은 러너 사정이라 넘어간다).
    Windows)
      powershell -NoProfile -ExecutionPolicy Bypass -File "$(dirname "$0")/shot-window.ps1" -Title "$TITLE" -Out "window-$NAME-windows.png" | tee "shot-$NAME.log"
      grep -q ": not found" "shot-$NAME.log" && SHOT_LOST=1 ;;
  esac
  ls -l "window-$NAME"-*.png 2>/dev/null || echo "no screenshot on this runner"
  # 찍는 동안 창이 떠 있었는지 적는다(닫힌 뒤에 찍은 그림은 증거가 아니다).
  if kill -0 "$PID" 2>/dev/null; then
    echo "the window was still open after the screenshot"
  else
    echo "the window had already closed before the screenshot finished"
  fi
  touch "$HOME_DIR/ui-hold-done"
fi
for _ in $(seq 1 30); do kill -0 "$PID" 2>/dev/null || break; sleep 1; done
if kill -0 "$PID" 2>/dev/null; then
  kill "$PID"
  echo "the window did not finish in time"
  cat "$LOG"
  exit 1
fi
wait "$PID"; CODE=$?
rm -f "$HOME_DIR/ui-hold-done"
cat "$LOG"
echo "window '$NAME' exit code: $CODE"
[ "$CODE" = 0 ] || exit 1
if [ "$SHOT_LOST" = 1 ]; then
  echo "the window was open but no window titled '$TITLE' was found for the screenshot"
  exit 1
fi
# 트레이 아이콘이 있는 OS에서는 OS가 아이콘을 받아들였는지도 본다(창 프로그램이 스스로 적은 줄 — Windows = 셸이
# 등록을 받음 · macOS = 메뉴 막대 항목이 만들어짐). 눈에 보이는지는 그림에서 사람이 본다. Linux에는 아이콘이 없다.
case "$OS" in
  Windows|macOS)
    grep -q '^tray shown$' "$LOG" || { echo "the tray icon was not accepted by the OS"; exit 1; } ;;
esac
# 설정 화면을 연 채 띄웠으면(--settings) 마지막 그림에서 그것이 창 안에 다 들어갔어야 한다 — 낮게 띄운 창
# (--height)은 스스로 커져야 한다. 창 프로그램이 끝날 때 적는 줄로 본다.
if grep -q '^settings pane cut' "$LOG"; then
  echo "the settings pane did not fit in the window"
  exit 1
fi
# 그 줄이 아예 없어도 통과로 보지 않는다(문구가 바뀌었거나 설정 화면이 그려지지 않았다).
case " $* " in
  *" --settings "*)
    grep -q '^settings pane fits' "$LOG" || { echo "the window did not say whether the settings pane fits"; exit 1; } ;;
esac
exit 0
