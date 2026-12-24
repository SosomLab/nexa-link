#!/usr/bin/env bash
# Windows 설치본(zip + install.cmd) — 풀어서 install.cmd를 관리자로 실행하면 프로그램을
# Program Files에 두고 부팅 작업 · 방화벽 규칙 · 공용 폴더 권한을 등록한다.
# 설치기 제작 도구(NSIS · WiX)를 쓰지 않는다 — 등록 명령은 프로그램이 직접 낸 줄(`autostart --system`)이다.
# 판정 줄: `★ PACKAGE OK <경로>`. Git Bash에서 돌린다.
set -u
. "$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)/lib.sh"
case "$(uname -s)" in MINGW*|MSYS*) ;; *) echo "SKIP: needs Windows (Git Bash)"; exit 99 ;; esac

VERSION="$(pkg_version)"
# 산출물의 아키텍처 = 이 러너의 Rust가 만드는 대상(셸은 에뮬레이션으로 돌 수 있어 환경 변수로는 알 수 없다).
case "$(rustc -vV | sed -n 's/^host: //p')" in aarch64-*) ARCH=arm64 ;; *) ARCH=x64 ;; esac
BIN="$(pkg_build_release)" || pkg_fail build
STAGE="${PKG_OUT}/zip-stage/${PKG_NAME}-${VERSION}-windows-${ARCH}"
rm -rf "${PKG_OUT}/zip-stage"
mkdir -p "${STAGE}"
cp "${BIN}" "${STAGE}/nexa-link.exe"
cp "${PKG_ROOT}/packaging/windows/install.cmd" "${PKG_ROOT}/packaging/windows/uninstall.cmd" "${STAGE}/"
pkg_stage_docs "${STAGE}"

OUT="${PKG_OUT}/${PKG_NAME}-${VERSION}-windows-${ARCH}.zip"
rm -f "${OUT}"
powershell -NoProfile -Command "Compress-Archive -Path '$(cygpath -w "${STAGE}")' -DestinationPath '$(cygpath -w "${OUT}")'" \
  || pkg_fail "Compress-Archive"
rm -rf "${PKG_OUT}/zip-stage"
echo "$(du -k "${OUT}" | cut -f1) KB"
echo "★ PACKAGE OK ${OUT}"
