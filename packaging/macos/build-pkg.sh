#!/usr/bin/env bash
# macOS 설치본(.pkg) — 실행 파일 + LaunchDaemon. 설치하면 서비스가 등록 · 기동된다.
# 도구: pkgbuild(OS 기본). plist는 프로그램이 직접 낸다(`autostart --system --program …`).
# 서명 · 공증은 하지 않는다(개발자 인증서가 필요 — 미서명 설치본은 Gatekeeper 경고가 뜬다).
# 판정 줄: `★ PACKAGE OK <경로>`.
set -u
. "$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)/lib.sh"
command -v pkgbuild >/dev/null 2>&1 || { echo "SKIP: pkgbuild not found"; exit 99; }

VERSION="$(pkg_version)"
case "$(uname -m)" in arm64) ARCH=arm64 ;; *) ARCH=x64 ;; esac
LABEL=com.sosomlab.nexa-link.system
BIN="$(pkg_build_release)" || pkg_fail build
STAGE="${PKG_OUT}/pkg-stage"
rm -rf "${STAGE}"
# 설치 자리 = /opt/nexa-link (root만 쓴다). /usr/local/bin은 Homebrew를 쓰는 Mac에서 일반 사용자의 폴더라
# 서비스가 도는 실행 파일을 두지 않는다 — 거기에는 명령줄용 연결만 건다(postinstall).
DEST=/opt/nexa-link
mkdir -p "${STAGE}/root${DEST}/bin" "${STAGE}/root/Library/LaunchDaemons" "${STAGE}/scripts"

install -m 755 "${BIN}" "${STAGE}/root${DEST}/bin/nexa-link"
"${BIN}" autostart --system --program "${DEST}/bin/nexa-link" > "${STAGE}/root/Library/LaunchDaemons/${LABEL}.plist" \
  || pkg_fail "plist"
plutil -lint "${STAGE}/root/Library/LaunchDaemons/${LABEL}.plist" >/dev/null || pkg_fail "plist lint"
chmod 644 "${STAGE}/root/Library/LaunchDaemons/${LABEL}.plist"
pkg_stage_docs "${STAGE}/root${DEST}"
install -m 755 "${PKG_ROOT}/packaging/macos/uninstall.sh" "${PKG_ROOT}/packaging/macos/scripts/account.sh" "${STAGE}/root${DEST}/"
install -m 755 "${PKG_ROOT}/packaging/macos/scripts/preinstall" "${PKG_ROOT}/packaging/macos/scripts/postinstall" \
  "${PKG_ROOT}/packaging/macos/scripts/account.sh" "${STAGE}/scripts/"

# 확장 속성이 `._이름` 파일로 딸려 들어가지 않게 한다.
xattr -cr "${STAGE}/root" 2>/dev/null
export COPYFILE_DISABLE=1
mkdir -p "${PKG_OUT}"
OUT="${PKG_OUT}/${PKG_NAME}-${VERSION}-macos-${ARCH}.pkg"
# --ownership recommended: 설치될 때 root:wheel이 된다(LaunchDaemon의 요구 조건).
pkgbuild --quiet --root "${STAGE}/root" --scripts "${STAGE}/scripts" \
  --identifier com.sosomlab.nexa-link --version "${VERSION}" \
  --ownership recommended --install-location / "${OUT}" || pkg_fail "pkgbuild"
rm -rf "${STAGE}"
if pkgutil --payload-files "${OUT}" | grep -q '/\._'; then pkg_fail "stray ._ files in the payload"; fi
echo "$(du -k "${OUT}" | cut -f1) KB"
echo "★ PACKAGE OK ${OUT}"
