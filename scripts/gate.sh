#!/usr/bin/env bash
# push 전 게이트 — 한 명령으로 순차 실행하고 요약만 출력한다(docs/15 §4 · docs/16 §4).
#   scripts/gate.sh [quick|full]
#   quick(기본): fmt → 호스트 clippy → 교차 clippy(core 계열 · Windows · Linux) → test → smoke
#   full       : quick + 릴리스 빌드 + 크기 보고
# 판정은 마지막 줄 "★ GATE OK(<수준>)" / "★ GATE 실패(<수준>): <단계>" 로만 한다.
# 원 로그 = target/gate/<시각>/NN-<단계>.log (실패한 단계 것만 연다).
set -u
LEVEL="${1:-quick}"
FLOW_NAME=gate
# shellcheck source=scripts/lib/flow.sh
. "$(dirname "$0")/lib/flow.sh"

# 외부 C 의존이 없는 크레이트만 교차 clippy 한다 — 전송 어댑터(외부 암호 라이브러리의 빌드 스크립트가
# 대상 OS용 C 컴파일러를 요구)는 호스트 clippy + CI(3-OS 실행)가 본다.
CROSS_PKGS="-p nlink-core -p nlink-agent"
cross_clippy() {
  local target="$1"
  rustup target list --installed 2>/dev/null | grep -qx "${target}" || { echo "target ${target} 미설치"; return 99; }
  # shellcheck disable=SC2086
  cargo clippy ${CROSS_PKGS} --target "${target}" --all-targets -- -D warnings
}
release_size() {
  cargo build --release -p nexa-link || return 1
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
if [ "${LEVEL}" = full ]; then
  flow_step e2e-ssh bash scripts/e2e-ssh.sh
  flow_step release-size release_size
  grep -h '^size ' "${FLOW_OUT}"/*-release-size.log >> "${FLOW_SUMMARY}" 2>/dev/null
fi
flow_end "${LEVEL}"
