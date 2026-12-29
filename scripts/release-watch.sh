#!/usr/bin/env bash
# 태그를 올린 뒤 릴리스 작업을 끝까지 지켜보고 게시 상태를 한 번에 적는다(태그는 이 스크립트가 올리지 않는다).
#
#   scripts/release-watch.sh <태그>        예: scripts/release-watch.sh v0.2.6 · relay-v1.7.0-2
#
# 하는 일: 그 태그의 작업(v* = release · relay-v* = relay-kit)을 scripts/ci-watch.sh로 기다린다 →
# 릴리스의 정식 여부 · 게시 시각 · 자산 수 · 최신 표시를 적는다.
# 클라이언트 태그(v*)는 정식(prerelease 아님 · DR-32)이어야 하고, 서버 묶음(relay-v*)은 최신 표시를 가져가면
# 안 된다. 최신 표시 = v* 가운데 가장 새 판 — 지난 판의 태그를 다시 볼 때는 최신이 아니어도 된다(적기만 한다).
# 판정은 마지막 줄 "★ RELEASE OK <태그> assets=<수>" / "★ RELEASE 실패: <까닭>" 로만 한다.
set -u
cd "$(dirname "$0")/.."
TAG="${1:-}"
[ -n "$TAG" ] || { echo "★ RELEASE 실패: usage: scripts/release-watch.sh <tag>"; exit 2; }
git rev-parse -q --verify "refs/tags/${TAG}" >/dev/null || { echo "★ RELEASE 실패: no local tag ${TAG}"; exit 2; }
case "$TAG" in relay-v*) WF=relay-kit ;; *) WF=release ;; esac
# 러너 미배정으로 취소된 작업은 다시 돌린다 — 이미 게시된 자산을 다시 올리지는 않는다(작업이 스스로 막는다).
bash scripts/ci-watch.sh "${TAG}^{commit}" --workflow "$WF" --timeout-min 120 | grep -v '^★ CI OK' ; RC=${PIPESTATUS[0]}
[ "$RC" = 0 ] || { echo "★ RELEASE 실패: ${WF} did not pass for ${TAG}"; exit 1; }
INFO="$(gh release view "$TAG" --json isDraft,isPrerelease,publishedAt,assets -q '[.isDraft, .isPrerelease, .publishedAt, (.assets | length)] | @tsv' 2>/dev/null)" \
  || { echo "★ RELEASE 실패: no release for ${TAG}"; exit 1; }
IFS="$(printf '\t')" read -r DRAFT PRE AT N <<EOF2
$INFO
EOF2
LATEST="$(gh release list --limit 20 --json tagName,isLatest -q '.[] | select(.isLatest) | .tagName' 2>/dev/null)"
echo "release ${TAG}: draft=${DRAFT} prerelease=${PRE} published=${AT} assets=${N} latest=${LATEST}"
[ "$DRAFT" = false ] || { echo "★ RELEASE 실패: ${TAG} is still a draft"; exit 1; }
case "$TAG" in
  relay-v*) [ "$LATEST" != "$TAG" ] || { echo "★ RELEASE 실패: ${TAG} took the latest mark (it belongs to the client)"; exit 1; } ;;
  *) [ "$PRE" = false ] || { echo "★ RELEASE 실패: ${TAG} is a prerelease (DR-32)"; exit 1; }
     NEWEST="$(git tag --list 'v[0-9]*' --sort=-v:refname | head -1)"
     if [ "$TAG" = "$NEWEST" ] && [ "$LATEST" != "$TAG" ]; then echo "★ RELEASE 실패: ${TAG} is the newest tag but latest=${LATEST}"; exit 1; fi ;;
esac
echo "★ RELEASE OK ${TAG} assets=${N}"
