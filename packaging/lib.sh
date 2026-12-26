#!/usr/bin/env bash
# 패키징 공용 함수 — 버전의 원천은 Cargo.toml 하나 · 산출물은 target/packaging/ 한 곳.
# (형제 저장소 nexa-sql · nexa-dir3 · nexa-beep의 packaging/lib.sh 골격을 따른다.)
# 패키지에 박히는 글(설명 · 안내)은 영어다(docs/16 §5).

PKG_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
if [ -x "${HOME}/.cargo/bin/rustup" ]; then PATH="${HOME}/.cargo/bin:${PATH}"; export PATH; fi
PKG_OUT="${PKG_OUT:-${PKG_ROOT}/target/packaging}"
PKG_NAME=nexa-link
PKG_SUMMARY="Peer-to-peer tunnel for RDP, Screen Sharing, SSH, and PowerShell"
PKG_MAINTAINER="SosomLab <noreply@sosomlab.com>"
PKG_HOMEPAGE="https://github.com/SosomLab/nexa-link"

# 버전: 환경 변수 NLINK_VERSION이 있으면 그것, 없으면 작업 공간 Cargo.toml의 [workspace.package] version.
pkg_version() {
  if [ -n "${NLINK_VERSION:-}" ]; then
    printf '%s\n' "${NLINK_VERSION}"
  else
    sed -n '/^\[workspace\.package\]/,/^\[/s/^version *= *"\(.*\)"/\1/p' "${PKG_ROOT}/Cargo.toml" | head -1
  fi
}

# 릴리스 실행 파일을 만든다(이미 있으면 cargo가 건너뛴다). 경로를 표준 출력으로.
# NLINK_TARGET=<대상>이면 그 대상으로 교차 빌드한 것(scripts/release-build.sh).
pkg_build_release() {
  local exe="nexa-link"
  case "$(uname -s)" in MINGW*|MSYS*) exe="nexa-link.exe" ;; esac
  # 릴리스 빌드는 한 스크립트로(빌드한 PC의 경로를 실행 파일에 남기지 않는 플래그가 거기 있다).
  bash "${PKG_ROOT}/scripts/release-build.sh" -q >&2 || return 1
  printf '%s\n' "${PKG_ROOT}/target/${NLINK_TARGET:+${NLINK_TARGET}/}release/${exe}"
}

# 문서 · 라이선스 · 제3자 고지문을 한 폴더에 모은다(모든 설치본이 같은 파일을 싣는다).
pkg_stage_docs() {
  local dir="$1"
  mkdir -p "${dir}"
  cp "${PKG_ROOT}/LICENSE.md" "${PKG_ROOT}/LICENSE.ko.md" "${PKG_ROOT}/README.md" \
    "${PKG_ROOT}/PRIVACY.md" "${PKG_ROOT}/PRIVACY.ko.md" "${dir}/"
  # 들어간 외부 crate의 라이선스 고지문(MIT · BSD · ISC · Apache-2.0은 배포할 때 함께 주라고 요구한다).
  # 다섯 대상의 것을 한 파일로 만든다 — 어느 설치본이든 같은 파일이다.
  local py=python3
  command -v python3 >/dev/null 2>&1 || py=python
  (cd "${PKG_ROOT}" && "${py}" scripts/third-party.py "${dir}/THIRD-PARTY.txt" >&2) \
    || pkg_fail "third-party notices"
}

pkg_fail() { echo "★ PACKAGE 실패: $*"; exit 1; }
