#!/usr/bin/env bash
# 릴리스 실행 파일을 만든다 — 릴리스 빌드는 모두 이 스크립트로(게이트 · 측정 · 설치본 · 포터블 묶음).
# 빌드한 PC의 경로(홈 폴더 = 계정 이름)가 실행 파일에 문자열로 남지 않게 경로 앞부분을 바꿔 넣는다
# (TODO T-51 · DR-21 — 로컬에서 만든 묶음을 남에게 줄 때 계정 이름이 딸려 간다).
# 플래그가 자리마다 다르면 그때마다 전체를 다시 빌드하므로 한 곳에 둔다.
# RUSTFLAGS 환경 변수는 쓰지 않는다 — .cargo/config.toml의 대상별 플래그(Windows 정적 CRT)를 통째로 가린다.
# `--config`의 배열은 설정 파일의 것에 덧붙는다.
# 만든 뒤 스스로 검사한다(게이트 · 설치본 · 포터블 · CI가 모두 여기를 지난다): 홈 경로가 남았으면 실패 ·
# Windows는 정적 CRT가 풀려 vcruntime140.dll에 기대게 됐으면 실패(러너에는 그 DLL이 깔려 있어 실행으로는 못 잡는다).
# 쓰기: bash scripts/release-build.sh [cargo build에 줄 인자…]   (예: -q)
#       bash scripts/release-build.sh --check <실행 파일>        (검사만)
# NLINK_TARGET=<대상>을 주면 그 대상으로 교차 빌드한다(산출물 = target/<대상>/release/ · 예: Apple Silicon
# Mac에서 Intel Mac용 `x86_64-apple-darwin`). 없으면 이 기기의 대상.
set -u
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
if [ -x "${HOME}/.cargo/bin/rustup" ]; then PATH="${HOME}/.cargo/bin:${PATH}"; export PATH; fi
check() {
  local f="$1" home
  home="$(native "${HOME}")"
  [ -f "${f}" ] || { echo "release-build: no such file: ${f}"; return 1; }
  if grep -aqF "${home}" "${f}"; then
    echo "release-build: the binary contains this PC's home path (${f})"; return 1
  fi
  case "${f}" in *.exe)
    if grep -aqiF vcruntime140 "${f}"; then
      echo "release-build: the binary depends on vcruntime140.dll (static CRT lost)"; return 1
    fi ;;
  esac
}
native() { if command -v cygpath >/dev/null 2>&1; then cygpath -w "$1"; else printf '%s\n' "$1"; fi; }
if [ "${1:-}" = "--check" ]; then check "${2:?file}"; exit $?; fi
TRIPLE="${NLINK_TARGET:-$(rustc -vV | sed -n 's/^host: //p')}"
OUT_DIR="target/release"
CROSS=""
if [ -n "${NLINK_TARGET:-}" ]; then OUT_DIR="target/${NLINK_TARGET}/release"; CROSS="--target ${NLINK_TARGET}"; fi
CARGO_DIR="$(native "${CARGO_HOME:-${HOME}/.cargo}")"
RUSTUP_DIR="$(native "${RUSTUP_HOME:-${HOME}/.rustup}")"
SRC_DIR="$(native "${ROOT}")"
# TOML의 작은따옴표 문자열은 글자 그대로다(Windows 경로의 `\`를 그대로 넘긴다).
EXTRA=""
# Linux: 되감기 표(.eh_frame)를 만들지 않는다 — 릴리스는 panic = "abort"라 되감지 않는데 ELF는 표를 그대로
# 실어 macOS보다 0.68 MB 컸다(T-53 · 구역별 비교). 표준 라이브러리 몫은 이미 지어진 것이라 남는다.
case "${TRIPLE}" in *-linux-*) EXTRA=",'-Cforce-unwind-tables=no'" ;; esac
FLAGS="['--remap-path-prefix=${CARGO_DIR}=/cargo','--remap-path-prefix=${RUSTUP_DIR}=/rustup','--remap-path-prefix=${SRC_DIR}=/nexa-link'${EXTRA}]"
cd "${ROOT}" || exit 1
# shellcheck disable=SC2086
cargo build --release -p nexa-link ${CROSS} --config "target.${TRIPLE}.rustflags=${FLAGS}" "$@" || exit 1
EXE="${OUT_DIR}/nexa-link"
[ -f "${EXE}" ] || EXE="${OUT_DIR}/nexa-link.exe"
check "${EXE}"
