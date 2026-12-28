#!/usr/bin/env bash
# Linux 설치본(.deb) — 실행 파일 + systemd 시스템 유닛. 설치하면 서비스가 등록 · 기동된다.
# 도구: dpkg-deb(외부 crate · cargo 플러그인 없음). `/usr` 아래의 내용은 .rpm과 같다(lib.sh의 pkg_stage_linux).
# 판정 줄: `★ PACKAGE OK <경로>`.
set -u
. "$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)/lib.sh"
command -v dpkg-deb >/dev/null 2>&1 || { echo "SKIP: dpkg-deb not found"; exit 99; }

VERSION="$(pkg_version)"
ARCH="$(dpkg --print-architecture)"
BIN="$(pkg_build_release)" || pkg_fail build
STAGE="${PKG_OUT}/deb-stage"
rm -rf "${STAGE}"
mkdir -p "${STAGE}/DEBIAN"
pkg_stage_linux "${STAGE}" "${BIN}"

# glibc 하한은 실행 파일에서 잰다(빌드한 기계의 glibc가 곧 하한이 된다 — 추측해 적지 않는다).
GLIBC="$(objdump -T "${BIN}" 2>/dev/null | grep -o 'GLIBC_[0-9][0-9.]*' | sed 's/GLIBC_//' | sort -V | tail -1)"
[ -n "${GLIBC}" ] || pkg_fail "cannot measure the glibc floor"
pkg_glibc_cap "${GLIBC}"
SIZE_KB="$(du -sk "${STAGE}/usr" | cut -f1)"
cat > "${STAGE}/DEBIAN/control" <<CONTROL
Package: ${PKG_NAME}
Version: ${VERSION}
Section: net
Priority: optional
Architecture: ${ARCH}
Depends: libc6 (>= ${GLIBC}), systemd
Installed-Size: ${SIZE_KB}
Maintainer: ${PKG_MAINTAINER}
Homepage: ${PKG_HOMEPAGE}
Description: ${PKG_SUMMARY}
 No port forwarding or VPN required. An agent on each PC punches a direct
 path between them; you connect your usual remote-desktop or SSH client to
 a local port.
 .
 Installing this package registers and starts a system service (expose)
 that runs as an unprivileged account. Nobody can connect until you allow a
 device:  sudo nexa-link --system allow <peer-id> <service>
 .
 Free for personal and noncommercial use (PolyForm Noncommercial 1.0.0).
CONTROL

install -m 755 "${PKG_ROOT}/packaging/linux/postinst" "${PKG_ROOT}/packaging/linux/prerm" \
  "${PKG_ROOT}/packaging/linux/postrm" "${STAGE}/DEBIAN/"

mkdir -p "${PKG_OUT}"
OUT="${PKG_OUT}/${PKG_NAME}_${VERSION}_${ARCH}.deb"
dpkg-deb --root-owner-group -Zxz --build "${STAGE}" "${OUT}" >/dev/null || pkg_fail "dpkg-deb"
rm -rf "${STAGE}"
echo "glibc floor ${GLIBC} · $(du -k "${OUT}" | cut -f1) KB"
echo "★ PACKAGE OK ${OUT}"
