#!/usr/bin/env bash
# 패키지 매니저 정의 생성 — Homebrew · winget · Chocolatey.
#
#   render-manifests.sh <VERSION> <릴리스 자산 폴더> <출력 폴더>
#
# 틀(packaging/homebrew · winget · choco)의 @자리@를 채운다. 체크섬은 자산에서 직접 계산한다
# (손으로 적은 해시는 언젠가 틀린다). 출처 = ../nexa-beep/packaging/render-manifests-beepd.sh.
#
# 어느 자산을 쓰는가:
# - Homebrew = 포터블 tar.gz에서 실행 파일만 꺼내 놓는다(표지 폴더 `nexa-link-data`는 놓지 않는다 —
#   설정 폴더는 사용자 폴더가 된다. 패키지 폴더에 신원을 두면 판을 올릴 때 사라진다).
# - winget · Chocolatey = 설치 zip(`…-windows-x64.zip`)의 실행 파일만 쓴다. 포터블 zip은 쓰지 않는다
#   (표지 폴더가 함께 풀려 신원이 패키지 폴더에 놓인다). 서비스는 등록하지 않는다 — 명령줄만.
# 판정 줄: `★ MANIFESTS OK <출력 폴더>`.
set -euo pipefail

VERSION="${1:?usage: render-manifests.sh <VERSION> <assets dir> <out dir>}"
ASSETS="${2:?assets dir}"
OUT="${3:?out dir}"
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

sha() {
  local f="${ASSETS}/$1"
  [ -f "${f}" ] || { echo "::error::missing asset: $1" >&2; exit 1; }
  if command -v sha256sum >/dev/null 2>&1; then sha256sum "${f}" | cut -d' ' -f1
  else shasum -a 256 "${f}" | cut -d' ' -f1; fi
}

V="${VERSION}"
SHA_MAC_ARM64="$(sha "nexa-link-${V}-macos-arm64-portable.tar.gz")"
SHA_MAC_X64="$(sha "nexa-link-${V}-macos-x64-portable.tar.gz")"
SHA_LINUX_X64="$(sha "nexa-link-${V}-linux-x64-portable.tar.gz")"
SHA_WIN_X64="$(sha "nexa-link-${V}-windows-x64.zip")"
DATE="$(date -u +%Y-%m-%d)"

fill() {
  sed -e "s/@VERSION@/${V}/g" \
      -e "s/@DATE@/${DATE}/g" \
      -e "s/@SHA_MAC_ARM64@/${SHA_MAC_ARM64}/g" \
      -e "s/@SHA_MAC_X64@/${SHA_MAC_X64}/g" \
      -e "s/@SHA_LINUX_X64@/${SHA_LINUX_X64}/g" \
      -e "s/@SHA_WIN_X64@/${SHA_WIN_X64}/g" \
      "$1" > "$2"
  # 채우지 못한 자리가 남은 채로 내보내지 않는다.
  if grep -n '@[A-Z0-9_]*@' "$2"; then echo "::error::unfilled placeholder in $2" >&2; exit 1; fi
}

mkdir -p "${OUT}/homebrew/Formula"
fill "${here}/homebrew/nexa-link.rb" "${OUT}/homebrew/Formula/nexa-link.rb"

# winget — microsoft/winget-pkgs의 경로 규약(첫 글자 소문자 폴더 · 점마다 폴더).
dir="${OUT}/winget/manifests/s/SosomLab/NexaLink/${V}"
mkdir -p "${dir}"
fill "${here}/winget/version.yaml"   "${dir}/SosomLab.NexaLink.yaml"
fill "${here}/winget/locale.yaml"    "${dir}/SosomLab.NexaLink.locale.en-US.yaml"
fill "${here}/winget/installer.yaml" "${dir}/SosomLab.NexaLink.installer.yaml"

# Chocolatey — 그대로 `choco pack` 할 수 있는 꼴.
mkdir -p "${OUT}/choco/nexa-link/tools"
fill "${here}/choco/nexa-link.nuspec"                "${OUT}/choco/nexa-link/nexa-link.nuspec"
fill "${here}/choco/tools/chocolateyinstall.ps1"     "${OUT}/choco/nexa-link/tools/chocolateyinstall.ps1"
fill "${here}/choco/tools/chocolateyuninstall.ps1"   "${OUT}/choco/nexa-link/tools/chocolateyuninstall.ps1"

echo "★ MANIFESTS OK ${OUT}"
