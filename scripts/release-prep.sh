#!/usr/bin/env bash
# 릴리스 준비의 기계적인 부분 — 판 번호 올리기와 릴리스 글의 틀 검사(docs/16 §4 · 태그는 올리지 않는다).
#
#   scripts/release-prep.sh <새 판>        예: scripts/release-prep.sh 0.2.6
#
# 하는 일: 판 번호 세 곳(Cargo.toml · crates/nlink-iroh/Cargo.toml · crates/nlink-ui/Cargo.toml)을 올린다 →
# 두 Cargo.lock을 맞춘다(오프라인) → packaging/RELEASE-NOTES.md의 첫 줄을 "# Nexa Link <새 판>"으로 바꾼다 →
# "## New in <새 판>" 절이 있는지 본다(글은 사람이 쓴다 — 없으면 그렇다고 알린다).
# 판정은 마지막 줄 "★ RELEASE PREP OK <새 판>" / "★ RELEASE PREP 실패: <까닭>" 로만 한다.
# 그 뒤 순서: 글 쓰기 → scripts/gate.sh quick → commit · push → full 게이트 → scripts/ci-watch.sh → (승인 뒤) 태그 →
# scripts/release-watch.sh v<새 판>.
set -u
cd "$(dirname "$0")/.."
if [ -x "${HOME}/.cargo/bin/rustup" ]; then PATH="${HOME}/.cargo/bin:${PATH}"; export PATH; fi
NEW="${1:-}"
fail() { echo "★ RELEASE PREP 실패: $*"; exit 1; }
printf '%s' "$NEW" | grep -qE '^[0-9]+\.[0-9]+\.[0-9]+$' || fail "usage: scripts/release-prep.sh <x.y.z>"
OLD="$(awk -F'"' '/^version = "/ { print $2; exit }' Cargo.toml)"
[ -n "$OLD" ] || fail "no version in Cargo.toml"
[ "$OLD" != "$NEW" ] || fail "already at ${NEW}"
git rev-parse -q --verify "refs/tags/v${NEW}" >/dev/null && fail "tag v${NEW} already exists"
for f in Cargo.toml crates/nlink-iroh/Cargo.toml crates/nlink-ui/Cargo.toml; do
  [ "$(grep -c "^version = \"${OLD}\"\$" "$f")" = 1 ] || fail "${f}: expected exactly one 'version = \"${OLD}\"'"
done
# 검사는 고치기 전에 모두 한다 — 반만 고친 채 끝나면 다시 돌릴 때 "already at"에 막힌다.
NOTES=packaging/RELEASE-NOTES.md
[ "$(head -1 "$NOTES")" = "# Nexa Link ${OLD}" ] || fail "${NOTES}: first line is not '# Nexa Link ${OLD}'"
for f in Cargo.toml crates/nlink-iroh/Cargo.toml crates/nlink-ui/Cargo.toml; do
  sed -i.bak "s/^version = \"${OLD}\"\$/version = \"${NEW}\"/" "$f" && rm -f "$f.bak"
done
cargo update -q -w --offline || fail "cargo update (workspace)"
( cd crates/nlink-ui && cargo update -q -w --offline ) || fail "cargo update (crates/nlink-ui)"
sed -i.bak "1s/.*/# Nexa Link ${NEW}/" "$NOTES" && rm -f "$NOTES.bak"
echo "version ${OLD} -> ${NEW}: Cargo.toml · crates/nlink-iroh/Cargo.toml · crates/nlink-ui/Cargo.toml · two Cargo.lock"
if grep -q "^## New in ${NEW}\$" "$NOTES"; then
  echo "release notes: '## New in ${NEW}' is there"
else
  echo "release notes: WRITE '## New in ${NEW}' above '## New in ${OLD}' and bring 'What has been checked' up to date"
fi
grep -n "${OLD}" "$NOTES" | grep -iE 'only been through|have only' | cut -c1-160 | sed 's/^/  still names the old version: /'
git status --short | sed 's/^/  /'
echo "★ RELEASE PREP OK ${NEW}"
