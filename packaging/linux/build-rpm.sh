#!/usr/bin/env bash
# Linux 설치본(.rpm · Fedora · RHEL 계열) — .deb와 같은 내용을 rpmbuild로 포장한다. 설치하면 서비스가 등록 · 기동된다.
# 도구: rpmbuild(Debian · Ubuntu에서는 `apt-get install rpm`, Fedora에서는 `dnf install rpm-build`).
# 출처 = ../nexa-beep/packaging/linux/build-rpm.sh. 자산 이름 = `nexa-link-<version>-1.x86_64.rpm`
# (형제 ../linux-repo의 `apps/nexa-link.toml`과 같아야 한다 — 바꾸면 두 곳을 함께).
# 판정 줄: `★ PACKAGE OK <경로>`.
set -u
. "$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)/lib.sh"
command -v rpmbuild >/dev/null 2>&1 || { echo "SKIP: rpmbuild not found"; exit 99; }

VERSION="$(pkg_version)"
case "$(uname -m)" in aarch64|arm64) ARCH=aarch64 ;; *) ARCH=x86_64 ;; esac
BIN="$(pkg_build_release)" || pkg_fail build
WORK="${PKG_OUT}/rpm-stage"
rm -rf "${WORK}"
mkdir -p "${WORK}/stage" "${WORK}/top"/{BUILD,RPMS,SOURCES,SPECS,SRPMS}
pkg_stage_linux "${WORK}/stage" "${BIN}"

# RPM의 Version에는 '-'를 쓸 수 없다 — 붙은 꼬리(0.3.0-rc1)는 '~'로 바꾼다(그 판보다 앞선 것으로 정렬된다).
RPM_VERSION="${VERSION//-/\~}"
rpmbuild -bb "${PKG_ROOT}/packaging/linux/nexa-link.spec" \
  --define "_topdir ${WORK}/top" \
  --define "_version ${RPM_VERSION}" \
  --define "_stagedir ${WORK}/stage" \
  --define "_build_id_links none" \
  --target "${ARCH}" > "${WORK}/rpmbuild.log" 2>&1 || { tail -20 "${WORK}/rpmbuild.log"; pkg_fail rpmbuild; }
BUILT="$(find "${WORK}/top/RPMS" -name '*.rpm' | head -1)"
[ -n "${BUILT}" ] || pkg_fail "no rpm was produced"
mkdir -p "${PKG_OUT}"
OUT="${PKG_OUT}/${PKG_NAME}-${RPM_VERSION}-1.${ARCH}.rpm"
mv "${BUILT}" "${OUT}" || pkg_fail move

# 설치하지 않고 볼 수 있는 것: 이름 · 판 · 담긴 파일 · 의존(glibc 하한은 rpm이 실행 파일에서 읽은 것).
rpm -qp --queryformat '%{NAME} %{VERSION}-%{RELEASE} %{ARCH}\n' "${OUT}" 2>/dev/null \
  | grep -qx "${PKG_NAME} ${RPM_VERSION}-1 ${ARCH}" || pkg_fail "package header"
for want in /usr/bin/nexa-link /usr/lib/systemd/system/nexa-link.service /usr/share/doc/nexa-link/THIRD-PARTY.txt; do
  rpm -qpl "${OUT}" 2>/dev/null | grep -qx "${want}" || pkg_fail "missing ${want}"
done
GLIBC="$(rpm -qpR "${OUT}" 2>/dev/null | grep -o 'GLIBC_[0-9][0-9.]*' | sed 's/GLIBC_//' | sort -V | tail -1)"
rm -rf "${WORK}"
[ -n "${GLIBC}" ] || pkg_fail "cannot measure the glibc floor"
pkg_glibc_cap "${GLIBC}"
echo "glibc floor ${GLIBC:-?} · $(du -k "${OUT}" | cut -f1) KB"
echo "★ PACKAGE OK ${OUT}"
