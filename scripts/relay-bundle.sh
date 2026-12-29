#!/usr/bin/env bash
# relay-bundle.sh — 릴레이를 직접 운영하는 사람을 위한 묶음(packaging/relay)을 압축 파일 하나로 만든다.
# 클라이언트 릴리스(v*)와 따로 낸다(사용자 확정 2026-12-29) — 릴레이 프로그램은 이 저장소가 짓지 않으므로
# (iroh 공식 배포본) 묶음에는 설정 본보기 · 서비스 정의 · 점검 스크립트 · 안내문만 들어간다.
#
#   bash scripts/relay-bundle.sh relay-v1.7.0-1 dist
#
# 태그 = relay-v<iroh 판>-<묶음 차수>. iroh 판이 이 저장소가 고정한 판이나 안내문에 적힌 판과 다르면 멈춘다
# (운영자가 클라이언트와 맞지 않는 릴레이를 깔지 않게). 판정 줄 = `★ RELAY BUNDLE OK <파일>`.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
TAG="${1:-}"
OUT="${2:-}"
if [[ ! "${TAG}" =~ ^relay-v([0-9]+\.[0-9]+\.[0-9]+)-([1-9][0-9]*)$ ]] || [[ -z "${OUT}" ]]; then
  echo "usage: bash scripts/relay-bundle.sh relay-v<iroh version>-<revision> <out dir>" >&2
  exit 2
fi
IROH="${BASH_REMATCH[1]}"
SRC="${ROOT}/packaging/relay"
fail() { echo "FAIL $*" >&2; exit 1; }

grep -Eq "^iroh = \{ version = \"=${IROH//./\\.}\"" "${ROOT}/crates/nlink-iroh/Cargo.toml" \
  || fail "the tag says iroh ${IROH} but crates/nlink-iroh/Cargo.toml pins another version"
grep -Fq "version **${IROH}**" "${SRC}/README.md" \
  || fail "packaging/relay/README.md does not name iroh ${IROH}"
grep -Fq "iroh-relay-v${IROH}-" "${SRC}/README.md" \
  || fail "packaging/relay/README.md does not point at the iroh ${IROH} download"
head -1 "${SRC}/RELEASE-NOTES.md" | grep -Fxq "# Nexa Link relay kit ${TAG#relay-v}" \
  || fail "packaging/relay/RELEASE-NOTES.md does not start with this version"

NAME="nexa-link-relay-kit-${TAG#relay-v}"
WORK="$(mktemp -d "${TMPDIR:-/tmp}/nlink-relay-XXXXXX")"
trap 'rm -rf "${WORK}"' EXIT
mkdir -p "${WORK}/${NAME}" "${OUT}"
FILES=(README.md config.toml.example iroh-relay.service check.sh)
for f in "${FILES[@]}"; do
  [[ -f "${SRC}/${f}" ]] || fail "packaging/relay/${f} is missing"
  cp "${SRC}/${f}" "${WORK}/${NAME}/${f}"
done
cp "${ROOT}/LICENSE.md" "${WORK}/${NAME}/LICENSE.md"
chmod 0644 "${WORK}/${NAME}"/*
chmod 0755 "${WORK}/${NAME}/check.sh"
# 저장소 파일에는 실제 주소를 쓰지 않는다 — 묶음에 본보기 이름만 있는지 본다.
if grep -rEn '([0-9]{1,3}\.){3}[0-9]{1,3}' "${WORK}/${NAME}" | grep -Ev '127\.0\.0\.1|0\.0\.0\.0|192\.0\.2\.' ; then
  fail "an address that is not an example is in the bundle"
fi
bash -n "${WORK}/${NAME}/check.sh" || fail "check.sh does not parse"
# 같은 내용이면 같은 파일이 나오게: 이름순 · 소유자 0 · 시각은 커밋 시각.
STAMP="$(git -C "${ROOT}" log -1 --format=%ct -- packaging/relay LICENSE.md)"
TAR="${OUT}/${NAME}.tar.gz"
python3 - "${WORK}" "${NAME}" "${TAR}" "${STAMP}" <<'PY'
import gzip, io, os, sys, tarfile
work, name, out, stamp = sys.argv[1], sys.argv[2], sys.argv[3], int(sys.argv[4])
buf = io.BytesIO()
with tarfile.open(fileobj=buf, mode="w", format=tarfile.USTAR_FORMAT) as tar:
    for f in sorted(os.listdir(os.path.join(work, name))):
        path = os.path.join(work, name, f)
        info = tar.gettarinfo(path, arcname=f"{name}/{f}")
        info.uid = info.gid = 0
        info.uname = info.gname = "root"
        info.mtime = stamp
        with open(path, "rb") as fh:
            tar.addfile(info, fh)
with open(out, "wb") as raw:
    with gzip.GzipFile(filename="", fileobj=raw, mode="wb", mtime=stamp) as gz:
        gz.write(buf.getvalue())
PY
COUNT="$(tar -tzf "${TAR}" | wc -l | tr -d ' ')"
[[ "${COUNT}" -eq 5 ]] || fail "the bundle holds ${COUNT} files, not 5"
echo "★ RELAY BUNDLE OK ${TAR}"
