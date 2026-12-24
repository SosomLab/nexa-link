#!/usr/bin/env bash
# 포터블 묶음 — 풀어서 그 자리에서 바로 돌린다: 설치 · 서비스 등록 · 관리자 권한이 없다.
# macOS · Linux는 tar.gz, Windows는 zip(Git Bash에서 돌린다).
# 묶음 안의 `nexa-link-data/` 폴더가 표지다 — 실행 파일 옆에 이 폴더가 있으면 그것이 설정 폴더가 되어
# (신원 · 허용 목록 · 설정) 빌려 쓰는 PC의 사용자 폴더에 아무것도 남기지 않는다.
# 설치본(deb · pkg · 설치 zip)과 따로 둔다 — 설치하려던 사람의 설정 폴더가 바뀌지 않게.
# 판정 줄: `★ PACKAGE OK <경로>`.
set -u
. "$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)/lib.sh"
EXE=nexa-link
case "$(uname -s)" in
  Darwin) OS=macos ;;
  Linux) OS=linux ;;
  MINGW*|MSYS*) OS=windows; EXE=nexa-link.exe ;;
  *) echo "SKIP: unsupported OS"; exit 99 ;;
esac
# 산출물의 아키텍처 = 만드는 대상(NLINK_TARGET이 없으면 이 기기의 Rust가 만드는 대상 — Windows의 셸은
# 에뮬레이션으로 돌 수 있어 uname으로는 알 수 없다). 예: Apple Silicon Mac에서 Intel Mac용 묶음 =
# NLINK_TARGET=x86_64-apple-darwin.
case "${NLINK_TARGET:-$(rustc -vV | sed -n 's/^host: //p')}" in aarch64-*) ARCH=arm64 ;; *) ARCH=x64 ;; esac

VERSION="$(pkg_version)"
BIN="$(pkg_build_release)" || pkg_fail build
NAME="${PKG_NAME}-${VERSION}-${OS}-${ARCH}-portable"
WORK="${PKG_OUT}/portable-stage"
STAGE="${WORK}/${NAME}"
rm -rf "${WORK}"
mkdir -p "${STAGE}"
install -m 755 "${BIN}" "${STAGE}/${EXE}"
# 표지 폴더는 본인만 쓰게(0700) — 신원 키가 놓이는 자리다. 안내 파일 하나를 넣어 둔다
# (빈 폴더를 빼먹는 압축 도구가 있어도 표지가 사라지지 않게 · 폴더의 쓰임도 알린다).
install -d -m 700 "${STAGE}/nexa-link-data"
install -m 600 "${PKG_ROOT}/packaging/portable/data-README.txt" "${STAGE}/nexa-link-data/README.txt"
pkg_stage_docs "${STAGE}"
install -m 644 "${PKG_ROOT}/packaging/portable/PORTABLE.txt" "${STAGE}/"

CHECK="${WORK}/check"
mkdir -p "${CHECK}/userhome" "${PKG_OUT}"
if [ "${OS}" = windows ]; then
  OUT="${PKG_OUT}/${NAME}.zip"
  rm -f "${OUT}"
  powershell -NoProfile -Command "Compress-Archive -Path '$(cygpath -w "${STAGE}")' -DestinationPath '$(cygpath -w "${OUT}")'" \
    || pkg_fail "Compress-Archive"
  powershell -NoProfile -Command "Expand-Archive -Path '$(cygpath -w "${OUT}")' -DestinationPath '$(cygpath -w "${CHECK}")'" \
    || pkg_fail "Expand-Archive"
  USERHOME="$(cygpath -w "${CHECK}/userhome")"
else
  OUT="${PKG_OUT}/${NAME}.tar.gz"
  rm -f "${OUT}"
  # 확장 속성이 `._이름` 파일로 딸려 들어가지 않게 한다(macOS).
  xattr -cr "${STAGE}" 2>/dev/null
  export COPYFILE_DISABLE=1
  # 만든 사람의 계정 이름 · 번호를 묶음에 남기지 않는다(주인 칸을 root/0으로).
  if [ "${OS}" = macos ]; then OWNER="--uid 0 --gid 0 --uname root --gname root"
  else OWNER="--owner=0 --group=0 --numeric-owner"; fi
  # shellcheck disable=SC2086
  tar ${OWNER} -czf "${OUT}" -C "${WORK}" "${NAME}" || pkg_fail tar
  tar -tvzf "${OUT}" | grep -q "$(id -un)" && pkg_fail "the bundle names the builder's account"
  tar -xzf "${OUT}" -C "${CHECK}" || pkg_fail untar
  USERHOME="${CHECK}/userhome"
fi

# 묶음을 풀어 실제로 돌려 본다: 신원이 옆 폴더에 생기고, 사용자 폴더(여기서는 가짜)에는 아무것도 안 생긴다.
# 교차 빌드한 것은 이 기기에서 돌지 않을 수 있다(예: Intel Mac에서 arm64) — 그때는 돌려 보지 못했다고
# 적고 넘어간다. NLINK_REQUIRE_RUN=1이면 넘어가지 않고 실패한다(CI: 돌려 보지 않은 것을 초록으로 두지 않는다).
# 돌리지 못해도 묶음 속 실행 파일이 그 아키텍처인지는 본다(macOS — 옛 빌드를 집어 든 것을 잡는다).
if [ "${OS}" = macos ]; then
  case "${ARCH}" in arm64) WANT=arm64 ;; *) WANT=x86_64 ;; esac
  file "${CHECK}/${NAME}/${EXE}" | grep -q "${WANT}" || pkg_fail "the bundled program is not ${WANT}"
fi
if ! "${CHECK}/${NAME}/${EXE}" --version >/dev/null 2>&1; then
  [ -n "${NLINK_TARGET:-}" ] && [ "${NLINK_REQUIRE_RUN:-0}" != 1 ] || pkg_fail "the bundled program does not run here"
  rm -rf "${WORK}"
  echo "NOT RUN: this machine cannot execute ${NLINK_TARGET} — the bundle was built but not tried"
  echo "$(du -k "${OUT}" | cut -f1) KB"
  echo "★ PACKAGE OK ${OUT}"
  exit 0
fi
ID="$(env -u NLINK_HOME HOME="${USERHOME}" APPDATA="${USERHOME}" XDG_CONFIG_HOME="${USERHOME}" \
  "${CHECK}/${NAME}/${EXE}" id 2>"${WORK}/id.err")" || { cat "${WORK}/id.err"; pkg_fail "portable run"; }
test -n "${ID}" || pkg_fail "no device id"
grep -q "using the portable folder" "${WORK}/id.err" || pkg_fail "the portable folder was not announced"
test -f "${CHECK}/${NAME}/nexa-link-data/identity.key" || pkg_fail "identity is not beside the program"
test -z "$(find "${CHECK}/userhome" -type f)" || pkg_fail "something was written to the user's folder"
rm -rf "${WORK}"
echo "$(du -k "${OUT}" | cut -f1) KB"
echo "★ PACKAGE OK ${OUT}"
