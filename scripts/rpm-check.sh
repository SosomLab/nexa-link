#!/usr/bin/env bash
# .rpm을 Fedora 계열 컨테이너에 실제로 설치해 본다(Docker). 이 기기에는 아무것도 설치하지 않는다.
#
#   scripts/rpm-check.sh <rpm 파일> [이미지 ...]      (기본 이미지 = fedora:45 rockylinux:9)
#
# 이미지마다 두 가지를 본다:
#  1) 보통 컨테이너(systemd 없음): dnf로 설치 → 판 번호 → 파일 → 제거 → 남은 프로그램 파일 없음.
#  2) systemd가 도는 컨테이너(--privileged): 설치하면 서비스가 켜지고 뜬다 · root가 아닌 계정으로 돈다 ·
#     제어 통로가 답한다 · 지우면 꺼지고 유닛이 사라진다 · 신원은 남아 다시 깔면 같은 기기다.
# 컨테이너는 이 스크립트가 띄운 것만 지운다(이름 = nlink-rpm-<pid>-…). 판정 줄: `★ RPM-CHECK OK`.
set -u
RPM="${1:?usage: rpm-check.sh <rpm> [image ...]}"; shift
[ -f "${RPM}" ] || { echo "★ RPM-CHECK 실패: no such file: ${RPM}"; exit 1; }
command -v docker >/dev/null 2>&1 || { echo "SKIP: docker not found"; exit 99; }
[ $# -gt 0 ] || set -- fedora:45 rockylinux:9
DIR="$(cd "$(dirname "${RPM}")" && pwd)"; FILE="$(basename "${RPM}")"
VERSION="$(printf '%s' "${FILE}" | sed -n 's/^nexa-link-\(.*\)-1\.[a-z0-9_]*\.rpm$/\1/p')"
[ -n "${VERSION}" ] || { echo "★ RPM-CHECK 실패: unexpected file name: ${FILE}"; exit 1; }
BOX=""
cleanup() { [ -n "${BOX}" ] && docker rm -f "${BOX}" >/dev/null 2>&1; BOX=""; }
trap cleanup EXIT
fail() { echo "★ RPM-CHECK 실패: $*"; [ -n "${BOX}" ] && docker exec "${BOX}" sh -c 'systemctl status nexa-link --no-pager -l 2>&1 | tail -15; journalctl -u nexa-link --no-pager 2>&1 | tail -15'; exit 1; }

for IMAGE in "$@"; do
  echo "== ${IMAGE}"
  # 1) systemd 없는 컨테이너.
  docker run --rm -v "${DIR}:/pkg:ro" "${IMAGE}" sh -c '
    set -e
    dnf install -y -q "/pkg/'"${FILE}"'" >/tmp/dnf.log 2>&1 || { tail -15 /tmp/dnf.log; exit 1; }
    test "$(nexa-link --version)" = "nexa-link '"${VERSION}"'"
    rpm -ql nexa-link | grep -qx /usr/lib/systemd/system/nexa-link.service
    # 문서를 빼고 설치하는 이미지에서도 라이선스와 고지문은 놓인다(%license).
    test -f /usr/share/doc/nexa-link/LICENSE.md && test -f /usr/share/doc/nexa-link/THIRD-PARTY.txt
    dnf remove -y -q nexa-link >/dev/null 2>&1
    test ! -e /usr/bin/nexa-link && test ! -e /usr/lib/systemd/system/nexa-link.service
  ' || fail "${IMAGE}: install, run or remove without systemd"
  echo "  OK   install · version · files · remove (no systemd)"

  # 2) systemd가 도는 컨테이너.
  BOX="nlink-rpm-$$-$(printf '%s' "${IMAGE}" | tr -c 'a-z0-9' '-')"
  docker run -d --name "${BOX}" --privileged --cgroupns=host -v /sys/fs/cgroup:/sys/fs/cgroup:rw \
    -v "${DIR}:/pkg:ro" --tmpfs /run --tmpfs /tmp "${IMAGE}" \
    sh -c 'dnf install -y -q systemd procps-ng >/dev/null 2>&1; exec /usr/sbin/init' >/dev/null || fail "${IMAGE}: start the container"
  up=""
  for _ in $(seq 120); do
    state="$(docker exec "${BOX}" systemctl is-system-running 2>/dev/null)"
    case "${state}" in running|degraded) up=1; break ;; esac
    sleep 1
  done
  [ -n "${up}" ] || fail "${IMAGE}: systemd did not come up in the container (${state:-no answer})"
  in_box() { docker exec "${BOX}" sh -c "$1"; }
  in_box "dnf install -y -q /pkg/${FILE} >/dev/null 2>&1" || fail "${IMAGE}: dnf install"
  [ "$(in_box 'systemctl is-enabled nexa-link')" = enabled ] || fail "${IMAGE}: the package did not enable the service"
  ok=""; for _ in $(seq 75); do in_box 'nexa-link --system status >/dev/null 2>&1' && { ok=1; break; }; sleep 0.2; done
  [ -n "${ok}" ] || fail "${IMAGE}: status never answered"
  ID="$(in_box "nexa-link --system status | sed -n 's/^id //p'")"
  [ -n "${ID}" ] || fail "${IMAGE}: no id line"
  in_box "nexa-link --system status | grep -qx 'version ${VERSION}'" || fail "${IMAGE}: version line"
  UID_RUN="$(in_box 'ps -o uid= -p "$(systemctl show -p MainPID --value nexa-link)"' | tr -d ' ')"
  [ -n "${UID_RUN}" ] && [ "${UID_RUN}" != 0 ] || fail "${IMAGE}: the service runs as uid '${UID_RUN}'"
  echo "  OK   service enabled and answering · uid ${UID_RUN} · id ${ID%"${ID#????????}"}…"
  in_box 'dnf remove -y -q nexa-link >/dev/null 2>&1' || fail "${IMAGE}: dnf remove"
  [ "$(in_box 'systemctl is-active nexa-link 2>/dev/null')" != active ] || fail "${IMAGE}: still active after remove"
  in_box 'systemctl cat nexa-link >/dev/null 2>&1' && fail "${IMAGE}: the unit is still known to systemd"
  in_box 'test ! -e /usr/bin/nexa-link' || fail "${IMAGE}: program left behind"
  in_box 'test -e /var/lib/private/nexa-link/identity.key || test -e /var/lib/nexa-link/identity.key' || fail "${IMAGE}: the identity was not kept"
  in_box "dnf install -y -q /pkg/${FILE} >/dev/null 2>&1" || fail "${IMAGE}: reinstall"
  ok=""; for _ in $(seq 75); do in_box 'nexa-link --system status >/dev/null 2>&1' && { ok=1; break; }; sleep 0.2; done
  [ -n "${ok}" ] || fail "${IMAGE}: no answer after reinstall"
  [ "$(in_box "nexa-link --system status | sed -n 's/^id //p'")" = "${ID}" ] || fail "${IMAGE}: device ID changed across remove and reinstall"
  echo "  OK   remove stops and unregisters · reinstall is the same device"
  cleanup
done
echo "★ RPM-CHECK OK"
