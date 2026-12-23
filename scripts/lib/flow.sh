#!/usr/bin/env bash
# 흐름 공용 함수 — 단계를 순차로 돌리고 짧은 요약만 남긴다(docs/15 §4 · DR-6).
# 규칙: 실패해도 끝까지 간다 · 원 로그는 단계별 파일 · 요약은 단계가 끝날 때마다 덧붙인다.
# 단계 종료 코드: 0 = PASS · 99 = SKIP · 그 밖 = FAIL.

FLOW_NAME="${FLOW_NAME:-flow}"
# rustup이 있으면 그쪽 cargo를 앞에 둔다 — 교차 타깃은 rustup 도구 체인에만 설치돼 있다
# (Homebrew 등 다른 cargo가 PATH 앞에 있으면 교차 clippy가 "can't find crate for std"로 실패한다).
if [ -x "${HOME}/.cargo/bin/rustup" ]; then PATH="${HOME}/.cargo/bin:${PATH}"; export PATH; fi
FLOW_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
FLOW_OUT="${FLOW_OUT:-${FLOW_ROOT}/target/${FLOW_NAME}/$(date +%Y%m%d-%H%M%S)}"
FLOW_SUMMARY="${FLOW_OUT}/summary.txt"
FLOW_FAILED=""
FLOW_N=0

flow_begin() {
  mkdir -p "${FLOW_OUT}"
  : > "${FLOW_SUMMARY}"
  ln -sfn "${FLOW_OUT}" "${FLOW_ROOT}/target/${FLOW_NAME}/latest"
  printf '# %s %s  commit=%s\n' "${FLOW_NAME}" "$*" "$(git -C "${FLOW_ROOT}" rev-parse --short HEAD 2>/dev/null || echo none)" >> "${FLOW_SUMMARY}"
}

# flow_step <이름> <명령...>
flow_step() {
  local name="$1"; shift
  FLOW_N=$((FLOW_N + 1))
  local log="${FLOW_OUT}/$(printf '%02d' "${FLOW_N}")-${name}.log"
  local t0 rc verdict
  t0=$(date +%s)
  ( cd "${FLOW_ROOT}" && "$@" ) > "${log}" 2>&1
  rc=$?
  case "${rc}" in
    0) verdict=PASS ;;
    99) verdict=SKIP ;;
    *) verdict=FAIL; FLOW_FAILED="${FLOW_FAILED} ${name}" ;;
  esac
  printf '%-4s %-22s %4ss\n' "${verdict}" "${name}" "$(( $(date +%s) - t0 ))" >> "${FLOW_SUMMARY}"
  if [ "${verdict}" = FAIL ]; then
    # 첫 오류 몇 줄만 요약에 싣는다 — 전문은 로그 파일.
    grep -n -m 6 -E 'error(\[|:)|FAILED|panicked|^Diff in|warning: unused' "${log}" | cut -c1-200 | sed 's/^/     | /' >> "${FLOW_SUMMARY}"
    printf '     | log: %s\n' "${log#"${FLOW_ROOT}/"}" >> "${FLOW_SUMMARY}"
  fi
  return 0
}

# flow_end <수준> — 고정 판정 줄 하나를 쓰고 그 값으로 끝낸다. 판정은 이 줄로만 한다.
flow_end() {
  local level="$1"
  if [ -z "${FLOW_FAILED}" ]; then
    printf '★ %s OK(%s)\n' "$(printf '%s' "${FLOW_NAME}" | tr '[:lower:]' '[:upper:]')" "${level}" >> "${FLOW_SUMMARY}"
    cat "${FLOW_SUMMARY}"
    return 0
  fi
  printf '★ %s 실패(%s):%s\n' "$(printf '%s' "${FLOW_NAME}" | tr '[:lower:]' '[:upper:]')" "${level}" "${FLOW_FAILED}" >> "${FLOW_SUMMARY}"
  cat "${FLOW_SUMMARY}"
  return 1
}
