#!/usr/bin/env bash
# push 전 게이트 — 한 명령으로 순차 실행하고 요약만 출력한다(docs/15 §4 · docs/16 §4).
#   scripts/gate.sh [quick|full]
#   quick(기본): fmt → 호스트 clippy → 교차 clippy(core 계열 · Windows · Linux) → test → smoke
#   full       : quick + 실제 ssh 실기 + 릴레이 구성 시험 + 릴리스 빌드 · 크기 보고 + 예산 판정(scripts/measure.sh)
# 판정은 마지막 줄 "★ GATE OK(<수준>)" / "★ GATE 실패(<수준>): <단계>" 로만 한다.
# 원 로그 = target/gate/<시각>/NN-<단계>.log (실패한 단계 것만 연다).
set -u
LEVEL="${1:-quick}"
FLOW_NAME=gate
# shellcheck source=scripts/lib/flow.sh
. "$(dirname "$0")/lib/flow.sh"

# 외부 C 의존이 없는 크레이트만 교차 clippy 한다 — 전송 어댑터(외부 암호 라이브러리의 빌드 스크립트가
# 대상 OS용 C 컴파일러를 요구)는 호스트 clippy + CI(3-OS 실행)가 본다.
CROSS_PKGS="-p nlink-core -p nlink-agent -p nlink-plat"
cross_clippy() {
  local target="$1"
  rustup target list --installed 2>/dev/null | grep -qx "${target}" || { echo "target ${target} 미설치"; return 99; }
  # shellcheck disable=SC2086
  cargo clippy ${CROSS_PKGS} --target "${target}" --all-targets -- -D warnings
}
# 이 PC에 시험용 릴레이를 띄워 "릴레이로 만나 직접 경로로 옮겨 가는" 흐름을 본다. 서버 쪽 의존이
# 딸린 기능(relay-test)이라 빌드 폴더를 따로 쓴다 — 평소 빌드 캐시를 뒤집지 않게.
relay_test() {
  CARGO_TARGET_DIR=target/relay cargo clippy -p nlink-iroh --features relay-test --all-targets -- -D warnings || return 1
  CARGO_TARGET_DIR=target/relay cargo test -p nlink-iroh --features relay-test --test relay --quiet || return 1
  # 실제 실행 파일 둘 + 평문 loopback 릴레이(T-52) — 실행 파일은 평소 빌드 폴더의 것을 쓴다.
  cargo build --quiet -p nexa-link || return 1
  # 이름이 바뀌거나 #[ignore]가 빠지면 0개를 돌리고도 통과하므로 "1 passed"를 확인한다.
  local out
  out="$(NLINK_BIN="$PWD/target/debug/nexa-link" CARGO_TARGET_DIR=target/relay \
    cargo test -p nlink-iroh --features relay-test --test relay --quiet -- --ignored two_real_programs 2>&1)"
  local rc=$?
  printf '%s\n' "$out"
  [ "$rc" -eq 0 ] && printf '%s\n' "$out" | grep -q 'test result: ok. 1 passed'
}
# UI(창) 크레이트 — 작업 공간 밖이라 따로 돈다(crates/nlink-ui · 형제 저장소 ../nexa-ui가 있어야 한다).
# 창은 띄우지 않는다: 형식 · 정적 분석 · 시험(화면 밖 그리기 포함) + 실제 에이전트의 상태를 `--dump`로 읽는 시험.
ui_check() {
  [ -d ../nexa-ui/crates/nexa-gfx ] || { echo "nexa-ui not found beside this repository (../nexa-ui)"; return 1; }
  cargo build --quiet -p nexa-link || return 1
  local bin; bin="$PWD/target/debug/nexa-link"
  (
    cd crates/nlink-ui || exit 1
    cargo fmt --check || exit 1
    cargo clippy --all-targets -- -D warnings || exit 1
    # 창의 OS별 코드(cfg(windows) · Linux)는 이 맥의 clippy가 보지 않는다 — 교차로도 본다(설치된 대상만).
    for target in x86_64-pc-windows-msvc x86_64-unknown-linux-gnu; do
      rustup target list --installed 2>/dev/null | grep -qx "${target}" || { echo "target ${target} 미설치 — 창 교차 clippy 건너뜀"; continue; }
      cargo clippy --all-targets --target "${target}" -- -D warnings || exit 1
    done
    cargo test --quiet || exit 1
    # 이름이 바뀌거나 #[ignore]가 빠지면 0개를 돌리고도 통과하므로 "1 passed"를 확인한다.
    out="$(NLINK_BIN="${bin}" cargo test --quiet --test dump -- --ignored 2>&1)"; rc=$?
    printf '%s\n' "${out}"
    [ "${rc}" -eq 0 ] && printf '%s\n' "${out}" | grep -q 'test result: ok. 1 passed' || exit 1
    # 실제 `nexa-link`를 거치는 창의 두 길: 릴레이 고르기(`config`) · 기기 더하기(`allow` → `alias`). 격리 폴더의
    # 파일만 고친다.
    out="$(NLINK_BIN="${bin}" cargo test --quiet --bin nexa-link-ui -- --ignored 2>&1)"; rc=$?
    printf '%s\n' "${out}"
    [ "${rc}" -eq 0 ] && printf '%s\n' "${out}" | grep -q 'test result: ok. 2 passed'
  )
}
# 이 OS의 설치본을 만든다(도구가 없으면 SKIP). 설치는 하지 않는다 — 실제 설치 검증은 CI 러너의 몫.
package_host() {
  case "$(uname -s)" in
    Darwin) bash packaging/macos/build-pkg.sh && bash packaging/portable/build-portable.sh ;;
    Linux) bash packaging/linux/build-deb.sh && bash packaging/portable/build-portable.sh ;;
    MINGW*|MSYS*) bash packaging/windows/build-zip.sh && bash packaging/portable/build-portable.sh ;;
    *) return 99 ;;
  esac
}
# 의존 crate의 공개 보안 권고(RustSec) 대조(DR-21 · deny.toml). 도구가 없으면 넘기지 않고 실패한다 —
# "점검했다"와 "점검하지 못했다"가 같은 초록으로 보이면 안 된다.
advisories_check() {
  command -v cargo-deny >/dev/null 2>&1 || { echo "cargo-deny is not installed (cargo install cargo-deny)"; return 1; }
  cargo deny check advisories
}
# UI 크레이트의 Cargo.lock은 루트와 따로다 — 권고 대조도 따로 한다(crates/nlink-ui/deny.toml).
ui_advisories() {
  command -v cargo-deny >/dev/null 2>&1 || { echo "cargo-deny is not installed (cargo install cargo-deny)"; return 1; }
  (cd crates/nlink-ui && cargo deny check advisories)
}
release_size() {
  bash scripts/release-build.sh || return 1
  local f="target/release/nexa-link"
  [ -f "${f}" ] || f="target/release/nexa-link.exe"
  printf 'size %s %s bytes\n' "${f}" "$(wc -c < "${f}" | tr -d ' ')"
}

flow_begin "${LEVEL}"
flow_step fmt            cargo fmt --all --check
flow_step clippy-host    cargo clippy --workspace --all-targets -- -D warnings
flow_step clippy-windows cross_clippy x86_64-pc-windows-msvc
flow_step clippy-linux   cross_clippy x86_64-unknown-linux-gnu
flow_step test           cargo test --workspace --quiet
flow_step smoke          cargo run -q -p nexa-link -- --smoke
flow_step ui             ui_check
if [ "${LEVEL}" = full ]; then
  flow_step e2e-ssh bash scripts/e2e-ssh.sh
  flow_step relay relay_test
  flow_step release-size release_size
  flow_step budget bash scripts/measure.sh
  flow_step package package_host
  flow_step advisories advisories_check
  flow_step ui-advisories ui_advisories
  grep -h '^size ' "${FLOW_OUT}"/*-release-size.log >> "${FLOW_SUMMARY}" 2>/dev/null
fi
flow_end "${LEVEL}"
