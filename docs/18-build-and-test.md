# 18 · 빌드 · 테스트 · 점검 하네스 (SSOT)

> 빌드 · 시험 · 게이트 · CI · 임시물 정리 절차의 **단일 원천**. 절차(스크립트 · 워크플로)를 바꾼 그 커밋에서 이 문서도 같이 고친다([16 §2](16-doc-git-conventions.md) 규칙 4). 검증 시점 · 흐름 원칙 = [15 §4](15-dev-methodology.md) · 결정 = DR-5 · DR-6([10](10-decision-record.md)).
> 작성 2026-12-24(M0 스캐폴딩 시점 · 미커밋). 경과 = [journal 12-24 §6](journal/2026-12-24.md).

## 1. 도구

| 항목 | 내용 | 자리 |
| --- | --- | --- |
| 도구 체인 | Rust **stable** 고정 · 구성 요소 `rustfmt` · `clippy` | `rust-toolchain.toml` |
| 교차 타깃 | `x86_64-pc-windows-msvc` · `aarch64-pc-windows-msvc` · `x86_64-apple-darwin` · `aarch64-apple-darwin` · `x86_64-unknown-linux-gnu`(rustup이 설치 · 표준 라이브러리만) | `rust-toolchain.toml` |
| 최소 판 | `rust-version = "1.91"` | 루트 `Cargo.toml` `[workspace.package]` |
| Windows 정적 CRT | MSVC 두 타깃에 `+crt-static`(외부 런타임 의존 0) · `RUSTFLAGS` 환경 변수가 있으면 이 설정이 통째로 무시되므로 워크플로에 두지 않는다 | `.cargo/config.toml` |
| 공통 린트 | `unsafe_code = deny` · `unreachable_pub` · `missing_debug_implementations` · clippy `unwrap_used` 등 — 크레이트는 `[lints] workspace = true`로 상속 · 시험 코드의 `unwrap` · `expect`는 허용 | 루트 `Cargo.toml` · `clippy.toml` |

**rustup의 cargo를 쓴다(실측 12-24)**: 교차 타깃은 rustup 도구 체인에만 설치돼 있다. Homebrew 등 다른 cargo가 `PATH` 앞에 있으면 교차 clippy가 ``error[E0463]: can't find crate for `std` ``로 실패한다. 그래서 흐름 공용 함수(`scripts/lib/flow.sh`)가 `~/.cargo/bin/rustup`이 있으면 `~/.cargo/bin`을 `PATH` 앞에 둔다 — 스크립트를 거치지 않고 손으로 교차 clippy를 돌릴 때도 같은 조건을 맞춘다. 경위 = [journal 12-24 §6](journal/2026-12-24.md).

## 2. 빌드

```bash
cargo build --workspace                  # Debug(기본 — 15 §4)
bash scripts/release-build.sh            # 릴리스 — 빌드한 PC의 경로를 지우고 검사까지(남에게 줄 파일은 이것으로)
cargo run -q -p nexa-link -- --version   # 버전 = 루트 Cargo.toml [workspace.package] 한 곳
cargo run -q -p nexa-link -- --smoke     # 스모크(실행 파일이 뜨고 core에 닿는지만) → "smoke ok <버전>"
```

- 릴리스 프로필(루트 `Cargo.toml`): `opt-level = "z"`(크기 우선) · `lto = "fat"` · `codegen-units = 1` · `panic = "abort"` · `strip = true`. 데이터 경로 속도(DR-10)에 영향이 측정되면 해당 크레이트만 올린다(측정으로 결정).
- 작업공간 멤버(M0) = `nlink-core`(core · 의존 0) · `nexa-link`(bin · wrapper). 크레이트는 그 기능을 만들 때 늘린다([01 §2](01-architecture.md)).
- Release 빌드는 사용자 요청 · 성능 측정 · 릴리스 작업 때만([15 §4](15-dev-methodology.md)).

## 3. 한 명령 게이트 — `scripts/gate.sh [quick|full]`

push 전에 돌린다. 빨강이면 push하지 않는다(DR-5). 단계를 순차로 돌리고 **실패해도 끝까지** 간 뒤 요약만 출력한다.

| # | 단계 이름 | 명령 | quick | full |
| --- | --- | --- | --- | --- |
| 1 | `fmt` | `cargo fmt --all --check` | ● | ● |
| 2 | `clippy-host` | `cargo clippy --workspace --all-targets -- -D warnings` | ● | ● |
| 3 | `clippy-windows` | `cargo clippy -p nlink-core --target x86_64-pc-windows-msvc --all-targets -- -D warnings` | ● | ● |
| 4 | `clippy-linux` | `cargo clippy -p nlink-core --target x86_64-unknown-linux-gnu --all-targets -- -D warnings` | ● | ● |
| 5 | `test` | `cargo test --workspace --quiet` | ● | ● |
| 6 | `smoke` | `cargo run -q -p nexa-link -- --smoke` | ● | ● |
| 6-1 | `ui` | `crates/nlink-ui`에서 `cargo fmt --check` · clippy · 시험 + 실제 `expose`를 띄워 `--dump`로 읽는 시험(`NLINK_BIN` · `1 passed` 확인) — 창은 띄우지 않는다 · 형제 `../nexa-ui`가 없으면 실패 · 빌드 폴더 `target/ui`(12-26 · `76129d6`) · 창 크레이트의 Windows · Linux 교차 clippy(12-30 · `3b28486` · 대상이 없으면 그 줄만 건너뛴다) | ● | ● |
| 6-2 | `relay` | `cargo test -p nlink-iroh --features relay-test --test relay`(+ 같은 기능으로 clippy) — 이 PC에 시험용 릴레이를 띄워 릴레이로 만나 직접 경로로 옮겨 가는 흐름 · 빌드 폴더 `target/relay` · 이어서 실제 실행 파일 둘(`NLINK_BIN`)로 ① 릴레이만 되는 망에서 양쪽의 `cause:` 줄 ② 되는 길 — 릴레이로 만난 `proxy`가 서비스까지 닿고 코드 0으로 끝나는지(12-26 `b8ebc5c`)(`-- --ignored two_real_programs` · `1 passed` 확인 · IPv6 loopback 필요) | | ● |
| 7 | `release-size` | `scripts/release-build.sh`(홈 경로가 남거나 Windows 정적 CRT가 풀리면 실패) → `size <파일> <바이트> bytes` 한 줄 | | ● |
| 8 | `budget` | `scripts/measure.sh` — 측정 뒤 `scripts/budget.conf`의 이 환경 구획과 대조(넘으면 실패 · 항목별 `budget …` 줄) | | ● |

- 인자를 생략하면 `quick`. `full`이 아닌 값은 모두 `quick` 단계만 돈다(값을 검사하지 않고 요약 머리와 판정 줄에 그대로 찍힌다).
- 교차 clippy(3 · 4)는 그 타깃이 설치돼 있지 않으면 `target <타깃> 미설치`를 남기고 **SKIP**(종료 코드 99)한다.
- `full`의 `release-size`는 크기를 **보고만** 한다(`size …` 줄을 요약에 덧붙인다) — 한도 판정은 아직 없다(§8).
- 판정은 요약 **마지막 줄 하나로만** 한다(출력 중간의 `test result: ok`를 성공으로 읽지 않는다 — [15 §4](15-dev-methodology.md)):

  ```
  ★ GATE OK(quick)
  ★ GATE 실패(quick): fmt clippy-windows      ← 실패한 단계 이름이 공백으로 이어진다
  ```

  스크립트 종료 코드도 같다(OK = 0 · 실패 = 1).

### 3-1. 요약과 로그

| 무엇 | 자리 |
| --- | --- |
| 실행 폴더 | `target/gate/<YYYYMMDD-HHMMSS>/` (환경 변수 `FLOW_OUT`으로 바꿀 수 있다) |
| 요약 | `target/gate/<시각>/summary.txt` — 끝나면 화면에도 그대로 출력 |
| 마지막 실행 | `target/gate/latest` → 마지막 실행 폴더(심볼릭 링크) |
| 단계 원 로그 | `target/gate/<시각>/NN-<단계>.log`(예 `03-clippy-windows.log`) — **실패한 단계 것만 연다** |

요약 형식:

```
# gate quick  commit=<짧은 해시>
PASS fmt                       0s
FAIL clippy-windows            0s
     | 2:error[E0463]: can't find crate for `std`     ← 첫 오류 최대 6줄(줄당 200자)
     | log: target/gate/<시각>/03-clippy-windows.log
...
★ GATE 실패(quick): clippy-windows
```

FAIL 단계 아래의 발췌는 로그에서 `error[` · `error:` · `FAILED` · `panicked` · `^Diff in` · `warning: unused`에 맞는 줄이다.

### 3-2. 단계 종료 코드 규약

| 종료 코드 | 판정 | 게이트 |
| --- | --- | --- |
| 0 | PASS | 통과 |
| 99 | SKIP | 통과(실패 목록에 넣지 않는다) — 전제가 없어 돌릴 수 없을 때만 쓴다 |
| 그 밖 | FAIL | 실패 목록에 이름을 더하고 다음 단계로 계속 |

### 3-3. 교차 정적 분석이 C 의존 없는 크레이트만인 이유

`scripts/gate.sh`의 주석 그대로:

> 외부 C 의존이 없는 크레이트만 교차 clippy 한다 — 전송 어댑터(외부 암호 라이브러리의 빌드 스크립트가 대상 OS용 C 컴파일러를 요구)는 호스트 clippy + CI(3-OS 실행)가 본다.

교차 대상은 변수 `CROSS_PKGS`(현재 `-p nlink-core -p nlink-agent -p nlink-plat`) 한 곳에서 정한다. **OS 분기가 있는 코드는 `nlink-plat`에 둔다** — 실행 파일 크레이트에 두면 로컬 게이트가 Windows 분기를 못 봐 CI에서야 깨진다(12-24 실제로 네 커밋이 빨강 · [journal §38~§39](journal/2026-12-24.md)). 그 밖의 크레이트(`nexa-link` 등)는 호스트 clippy(2단계)와 **CI의 3-OS 실행**(§4)이 본다. macOS(x86_64)는 이 PC가 호스트라 2단계가 맡는다(12-24 기준).

### 3-4. 소스 글을 읽는 시험은 줄 끝을 맞추고 읽는다

`include_str!`로 `.rs` 파일을 읽어 확인하는 시험은 Windows 러너에서 줄 끝이 CRLF인 글을 받는다(`.gitattributes`가 LF로 묶는 것은 `.sh`와 `.py`뿐). `"\n    }\n"`처럼 줄바꿈이 든 글을 찾는다면 먼저 `.replace("\r\n", "\n")`로 맞춘다. macOS의 로컬 게이트에서는 드러나지 않고 CI의 Windows 작업에서만 실패한다(실제로 겪음 · `96c9fa3` · [journal 12-31 §3](journal/2026-12-31.md)).

## 4. CI — `.github/workflows/ci.yml`

| 항목 | 내용 |
| --- | --- |
| 계기 | `main`에 push · pull request |
| 행렬 | `windows-latest` · `macos-latest` · `ubuntu-latest` · `fail-fast: false`(한 OS가 실패해도 나머지를 끝까지) |
| 준비 | `actions/checkout@v4` · `dtolnay/rust-toolchain@stable`(`rustfmt` · `clippy`) · `Swatinem/rust-cache@v2` |
| 단계 | `cargo fmt --all --check` → `cargo clippy --workspace --all-targets -- -D warnings` → `cargo test --workspace` → `cargo run -q -p nexa-link -- --smoke` |
| 환경 | `CARGO_TERM_COLOR: always` · `RUSTFLAGS`를 두지 않는다(§1 정적 CRT) |

- **시스템 서비스 실기**(`scripts/system-service-{linux,macos,windows}.sh` · 판정 줄 `★ SYSTEM-SERVICE OK`): CI의 각 OS 작업이 돌린다 — 관리자 권한으로 러너에 서비스를 실제 등록 · 기동 · 터널 왕복 · 정지한 뒤 치운다. 개인 PC에서 돌리지 않도록 `NLINK_CI_SYSTEM=1` 없이는 거절한다.
- **측정**(12-25 · `b1084c9` · Windows는 `b165f8b`): 네 작업 모두 package 뒤에 `bash scripts/measure.sh`를 돌려 수치를 로그에 남기고 **크기 · 메모리 예산만 판정한다**(12-26 `e2d5b09` · DR-23 · `NLINK_MEASURE_BUDGET_ONLY` · 지연 · 처리량 · CPU는 수치만) · 넘거나 측정이 돌지 못하면 작업이 실패한다 · Windows는 Git Bash에서 돌고 프로세스 수치만 PowerShell로 읽는다. 이어서 `mem.reclaim_idle_secs=0`으로 한 번 더 재 유휴 반납이 듣는지 견준다 · macOS는 상대가 끊은 뒤의 `vmmap` 영역 표도 남긴다. **macOS 러너의 메모리 줄은 참고만 한다** — 그 러너에서는 제품과 무관한 탐침(`scripts/lib/reclaim_probe.c`)이 전부 해제해도 줄지 않는다(12-25 · T-54 · [journal §84](journal/2026-12-24.md)) · 반납 효과는 실제 기기에서 본다. `*_mem_kb`는 macOS = physical footprint · Linux = `smaps_rollup`의 `Anonymous`(12-25 `c6edbc0` · 그 전은 RSS) · Windows = private bytes(12-25 `9eb1d8b` · 그 전은 남과 나누지 않는 작업 집합 — 반납이 통째로 비우는 값이라 쓰지 않는다) · 그 밖 = RSS — OS끼리 견주지 않는다([journal §81 · §85 · §86](journal/2026-12-24.md)).
- **`ui` 작업**(12-26 · `76129d6` · 3-OS): 형제 저장소 `nexa-ui`를 나란히 체크아웃해 `crates/nlink-ui`의 형식 · clippy · 시험 · `--dump` 시험을 돌리고, **러너에서 창을 실제로 띄워**(`--frames` · debug 빌드에만 · Linux는 Xvfb) 오류 없이 그려 올리는지 본 뒤 화면을 찍어 artifact `ui-window-<os>`로 남기고(그림은 사람이 본다 · 12-26 `a053de8` · `0b4e488` · [journal 12-26 §9](journal/2026-12-26.md)), 릴리스 크기를 로그에 남긴다(판정 없음 · 첫 값 `76129d6` = Windows x64 658,944 · macOS arm64 610,256 · Linux x64 2,070,672바이트). `nexa-ui`는 고정한 해시가 아니라 **최신 기본 브랜치**를 받으므로, 이 저장소에 변경이 없어도 그쪽 변경으로 빨개질 수 있다.
- **공개 권고 대조는 둘로 나뉜다**(게이트 full · CI에는 없다): `advisories` = 루트 `Cargo.lock` · `ui-advisories` = `crates/nlink-ui/Cargo.lock`(12-26 `ee9e1c6` · 예외는 그 폴더의 `deny.toml` — `ttf-parser` 관리 중단 1건은 사용자 확정으로 유지 · [DR-24](10-decision-record.md)).
- 로컬 게이트 통과는 CI 통과가 아니다(도구 체인 판 차이 · 로컬 교차 분석은 `nlink-core` · `nlink-agent` · `nlink-plat`과 창 크레이트만 — 실행 파일 · 전송 어댑터는 CI가 본다) — push 뒤 CI 결과를 확인해 journal에 적는다([15 §4](15-dev-methodology.md)).
- M0 시점 CI는 아직 한 번도 돌지 않았다(미커밋 · 첫 push 대기 — [TODO](TODO.md) T-07).

### 4-1. push 뒤와 릴리스 — 감시 · 준비 스크립트(12-30 · `3b28486`)

| 스크립트 | 언제 | 하는 일 | 판정 줄 |
| --- | --- | --- | --- |
| `scripts/ci-watch.sh [<커밋>] [--grep '<정규식>']` | push 뒤(뒤에서 돌린다) | CI가 끝날 때까지 기다린다 · 취소된 작업만 있으면(러너 미배정) 다시 돌린다(기본 3번) · 실패한 작업은 다시 돌리지 않고 첫 오류 몇 줄을 적는다 · `--grep`은 통과한 작업의 로그에서 그 줄을 뽑는다 | `★ CI OK(<통과>/<전체>) <커밋>` / `★ CI 실패: …` |
| `scripts/release-prep.sh <판>` | 릴리스 준비 | 판 번호 세 곳과 두 `Cargo.lock` · 릴리스 글의 첫 줄을 올린다 · 새 판의 절이 없으면 알린다(글은 사람이 쓴다) | `★ RELEASE PREP OK <판>` / `★ RELEASE PREP 실패: …` |
| `scripts/release-watch.sh <태그>` | 태그 뒤 | 릴리스 작업을 `ci-watch.sh`로 기다리고 정식 여부 · 자산 수 · 최신 표시를 적는다 | `★ RELEASE OK <태그> assets=<수>` / `★ RELEASE 실패: …` |

- 그 밖의 옵션: `ci-watch.sh`의 `--workflow`(기본 `ci`) · `--reruns`(3) · `--timeout-min`(90).
- **같은 커밋을 두 세션이 함께 감시하지 않는다** — 다시 돌리기가 겹친다. 커밋을 올린 세션이 돌리고 판정 줄을 알린다.
- 기록은 `target/ci-watch/<커밋>.log`에 남는다. `scripts/tmp-clean.sh`는 아직 이 폴더를 치우지 않는다.
- `[skip ci]` 커밋은 실행이 없어 약 5분 뒤 실패로 끝난다 — 돌리지 않는다.
- `release-watch.sh`의 판정은 작업의 성공과 초안이 아닌 것까지다. 정식 여부 · 최신 표시 · 자산 수는 적기만 하므로 그 줄을 함께 읽는다.
- 태그는 어느 스크립트도 올리지 않는다(DR-5).

## 5. 임시물 정리 — `scripts/tmp-clean.sh`

```bash
scripts/tmp-clean.sh           # 지울 후보와 크기만 보인다
scripts/tmp-clean.sh --apply   # 실제로 지운다
```

- 대상(나이 가드 = 마지막 수정이 `NLINK_TMP_AGE_DAYS`일(기본 7) 넘은 것만):
  - OS 임시 폴더(`TMPDIR`, 없으면 `/tmp`) 바로 아래의 `nlink-*`
  - `target/gate` · `target/verify` · `target/perf` 바로 아래의 실행 폴더(지금 있는 것은 `target/gate`뿐 — 나머지는 흐름이 생기면 쓰인다)
- 다른 프로젝트의 임시물은 건드리지 않는다(접두 화이트리스트). 빌드 캐시 본체(`target/` 자체)는 대상이 아니다 — `cargo clean`은 사용자 지시 때만([15 §5](15-dev-methodology.md)).
- 판정 줄: `★ TMP-CLEAN 후보 <n>(삭제하려면 --apply)` / `★ TMP-CLEAN OK(삭제 <n>)`.
- 직접 `rm`은 권한상 확인 창이 뜨므로 정리는 이 스크립트로 한다([15 §9-3](15-dev-methodology.md)).

## 6. 새 스크립트를 더할 때

1. **흐름 공용 함수를 쓴다** — `FLOW_NAME=<흐름>`을 정한 뒤 `scripts/lib/flow.sh`를 source하고 `flow_begin <수준>` → `flow_step <이름> <명령…>` 반복 → `flow_end <수준>`. 산출은 `target/<흐름>/<시각>/` · `target/<흐름>/latest`로 자동 정리되고 rustup `PATH` 처방도 함께 적용된다.
2. **요약은 짧게** — 단계별 PASS/FAIL/SKIP · 소요 초 · 첫 오류 몇 줄 · 원 로그 경로만. 긴 출력은 단계 로그 파일에만 둔다(DR-6 입출력 토큰 최소).
3. **실패해도 끝까지** — `flow_step`은 단계가 실패해도 0을 돌려주고 다음으로 간다. 싼 단계를 앞에 둔다. 판정은 `flow_end`가 쓰는 고정 판정 줄 `★ <흐름 대문자> OK(<수준>)` / `★ <흐름 대문자> 실패(<수준>): <단계…>` 하나로만.
4. 단계 함수는 §3-2 종료 코드 규약(0 / 99 / 그 밖)을 지킨다.
5. 새 흐름이 산출 폴더를 만들면 `scripts/tmp-clean.sh`의 정리 대상에 들어 있는지 확인한다.
6. 스크립트를 더하거나 바꾼 **그 커밋에서** 이 문서를 고친다. 같은 종류의 수작업을 두 번째 만나면 스크립트로 올린다([15 §4](15-dev-methodology.md)).

## 7. 실측 이력

| 날짜 | 무엇 | 결과 | 근거 |
| --- | --- | --- | --- |
| 12-24 | `scripts/gate.sh` quick 첫 실행 | `★ GATE 실패(quick): fmt clippy-windows clippy-linux` — 교차 clippy `E0463 can't find crate for std` | [journal §6](journal/2026-12-24.md) |
| 12-24 | 처방(rustup `PATH` 앞 · 형식 정리) 뒤 재실행 | `★ GATE OK(quick)` — 6단계 PASS(단계당 0~1초) | [journal §6](journal/2026-12-24.md) |
| 12-24 | `scripts/gate.sh full` — iroh 어댑터 · 명령 3개 포함 | `★ GATE OK(full)` — 시험 66개(core 28 · agent 21 · iroh 3 · 실행 파일 단위 11 · 통합 3) · test 11초 · release-size 144초(첫 릴리스 빌드) | `target/gate/latest/summary.txt` |
| 12-24 | 릴리스 실행 파일 크기(macOS x86_64 · opt-level z · LTO · strip) | **3,845,024바이트(3.67 MiB)** — 예산 제안 8 MB의 절반 아래([00 §6](00-product-scope.md)) | gate full `size` 줄 |
| 12-24 | 유휴 상주 메모리 · CPU(`expose` · 연결 0 · loopback 묶음 · 릴레이 없음 · 10초 뒤 `ps`) | **RSS 3.8 MB · CPU 0.0% · 누적 CPU 0.02초** — 예산 제안 30 MB 안. 연결이 붙은 상태 · 릴레이를 켠 상태는 미측정(M4) | 수동 1회 — 측정 흐름 스크립트는 T-28 |
| 12-24 | 실행 파일 2개 왕복(`tests/e2e.rs`) | 8 MiB 왕복 일치 · 미허용 기기 · 미허용 서비스 0바이트 · 4회 반복 통과(회당 2.8~2.9초) | `cargo test -p nexa-link --test e2e` |
| 12-24 | `scripts/e2e-ssh.sh` — 실제 ssh가 터널로 | `★ E2E-SSH OK` · 3초 · gate full 단계 | [journal §8](journal/2026-12-24.md) |
| 12-24 | `scripts/measure.sh` 첫 측정(loopback · macOS x86_64 · 릴리스 z · 왕복 64바이트 3000회 · 128 MiB 양방향) | 직접: 왕복 p50 32µs · p99 56µs / 터널: p50 188~211µs · p99 349~404µs → **더해진 왕복 지연 p50 약 160~180µs · p99 약 290µs** · 터널 처리량 **445~458 Mbps**(양방향 동시) · 부하 뒤 상주 15.7~16.2 MB · 유휴 3.8 MB | [journal §9](journal/2026-12-24.md) |
| 12-24 | 최적화 수준 비교(같은 흐름 2회씩) | `z` 3.92 MB · 457 Mbps / `s` 4.44 MB · 519~542 Mbps / `3` 6.10 MB · 541~562 Mbps · **왕복 지연은 셋이 같다**(p50 190~210µs) → `z` 유지 | [journal §9](journal/2026-12-24.md) |
| 12-24 | 중계 버퍼 비교 `relay.buf_bytes` 4K · 16K · 64K · 256K | 처리량 409 · 453 · 432 · 461 Mbps(차이는 잡음 수준) · 상주 16.0 → 20.7 MB · 256K에서 최대 지연 23ms 튐 → **16K 유지** | [journal §9](journal/2026-12-24.md) |
| 12-24 | 릴레이 구성(시험용 릴레이 · loopback) — `tests/relay.rs` | 릴레이 주소만으로 연결 1.05초(같은 프로세스 두 번째 35~40ms) · 직접 경로까지 +6ms · 양방향 8 MiB 전송 중 릴레이 경로 0~4.3 KB(1452바이트 단위 탐침 추정 · 12-24 정정 · journal §25) · 연결 준비 11~16 KB · 유휴 5초에 30바이트 · UDP는 `strict`에서 막히고 `selected`에서 1236바이트 왕복 | [journal §13 · §14](journal/2026-12-24.md) |
| 12-24 | 부하 중의 작은 왕복(같은 터널 · 64바이트) | 20 Mbps 부하 중 203~216µs(유휴와 같음) · 포화 중 23~25ms(스트림 창 1.25 MB) → 512 KiB 11.8~12.8ms · 256 KiB 8.7ms · 64 KiB 4.6ms · 우선순위 효과 없음 · 부하 뒤 상주 18~20.6 → 11.5 MB(512 KiB) → **기본 512 KiB** | [journal §16](journal/2026-12-24.md) |
| 12-24 | 망 흉내 `scripts/netem.sh`(왕복 50ms · 50 Mbps) — 혼잡 제어 비교 | CUBIC 46 Mbps · 대량 전송 중 작은 왕복 초과분 +38ms / NewReno 46 · +27ms / BBR 35 · +1.5ms · 손실 1%: 2 · 2 · 7 Mbps · 스트림 창 128 KiB는 +1.3ms지만 18 Mbps → **기본 BBR** | [journal §17](journal/2026-12-24.md) |
| 12-24 | 망 흉내(왕복 50ms) — 스트림 vs 데이터그램 · 10ms 간격 64바이트 | 손실 0%: 같음(중앙값 51.7 · 90분위 52.2ms) · 손실 1%: 스트림 90분위 65.9 · 99분위 115ms / 데이터그램 52.4 · 82ms · 손실 3%: 스트림 104.9 · 176ms / 데이터그램 52.3 · 68ms(왕복 6.6% 잃음) | [journal §18](journal/2026-12-24.md) |
| 12-24 | 망 흉내(왕복 50ms · 50 Mbps) — 손실률별 처리량 · 창 크기 영향 | BBR(기본): 손실 0% 35 · 0.1% 23 · 0.3% 9 · 1% 4~5 Mbps / CUBIC: 0.1% 11 · 0.3% 6 · 1% 3 Mbps · 손실 1%에서 스트림 창 512 KiB · 1.25 MB · 4 MB 모두 4 Mbps(창은 원인이 아님) · 대량 전송 중 작은 왕복 초과분은 BBR 2~8ms · CUBIC 15~20ms | `NLINK_MEASURE_SETTINGS=… scripts/netem.sh --loss-pct 0.1\|0.3\|1 --mib 16` · [journal §31](journal/2026-12-24.md) |
| 12-24 | 동시 세션 · 유휴 CPU(`scripts/measure.sh` 추가 항목 · 2회) | 연결 8개가 한 터널을 함께 쓸 때 더해지는 왕복 중앙값 104~110µs(직접 205~211 → 터널 315µs · 99분위 +31~36µs) · 터널이 이어진 채 유휴 10초 동안 양쪽 에이전트 CPU 0ms(10ms 눈금 미만 = 0.1% 미만) → 예산 `added_multi8_rtt_p50_us` 500 · `idle_connected_cpu_ms` 100 | `scripts/measure.sh` · [journal §32](journal/2026-12-24.md) |
| 12-25 | 다섯 환경의 크기 · 메모리 · 지연(이 Mac · CI 러너 넷) | 실행 파일 3.32(macOS arm64) ~ 5.37 MB(Linux) · 유휴 `mem` 1.2~2.3 MB · 더해진 p50 64~315µs(러너는 흔들림이 크다) — 표와 지금 예산을 넘는 항목 | [journal §85](journal/2026-12-24.md) |

## 8. 측정 흐름 — `scripts/measure.sh` · `scripts/netem.sh`

둘 다 격리 홈 · loopback · 내가 띄운 프로세스만 끝낸다. 판정 줄 하나로만 판정한다. 설정값 비교는 `NLINK_MEASURE_SETTINGS="키=값;키=값"`, 다른 실행 파일은 `NLINK_MEASURE_BIN`.

| 스크립트 | 재는 것 | 판정 줄 | 산출물 |
| --- | --- | --- | --- |
| `scripts/measure.sh` | 망 지연이 없는 loopback — 터널 **자신의** 비용(더해진 왕복 지연 · 처리량 · 상주 · 크기 · 부하 중의 작은 왕복 · **동시 8세션의 왕복** · **연결된 채 유휴 10초의 CPU** · **한꺼번에 몰리는 UDP의 손실**[1,200바이트 40개를 40ms마다 150번 · `udp_burst_lost_pct` 상한 10% · 12-26 `4200bcb`]) → `scripts/budget.conf` 예산과 대조 | `★ MEASURE OK` | `target/measure/<시각>/summary.txt` |
| `scripts/netem.sh [--delay-ms N] [--mbps F] [--loss-pct F] …` | 지연 · 손실 · 대역 제한이 있는 경로 — 유휴 왕복 · 대량 처리량 · **대량 전송 중의 작은 왕복** · 일정 간격 흐름의 스트림(TCP 서비스) vs 데이터그램(UDP 서비스) | `★ NETEM OK` | `target/netem/<시각>/summary.txt` |

**예산**(`scripts/budget.conf` · 형식 `<이름> <max|min> <값>` · 구획 `[all]` = 모든 환경 · `[<triple>]` = 그 환경만): `rustc`의 host(다른 대상의 실행 파일을 재면 `NLINK_MEASURE_TRIPLE`로 지정) 구획을 판정하고 구획이 없으면 실패한다. 일부 항목만 판정하려면 `NLINK_MEASURE_BUDGET_ONLY=<정규식>`. 넘으면 `★ MEASURE 실패: budget <이름들>`. 항목마다 `budget <이름> <값> <max|min> <한도> ok|OVER` 줄이 남는다. 일부러 벗어나 볼 때(빌드 옵션 · 설정값 비교)는 `NLINK_MEASURE_NO_BUDGET=1`. 예산을 늘릴 때는 까닭을 journal에 남긴다.

### 8-1. OS별 예산(12-26 사용자 확정 · DR-23)

값의 원본은 `scripts/budget.conf`이고(`e2d5b09`), 여기는 근거다. 아래 표의 "지금(공통)" 열은 나누기 전의 값이다. **macOS arm64의 메모리 상한은 아직 정하지 않았다.**

**실측 범위**(12-25 · 최소~최대 · 메모리 KB · 괄호 = 측정 횟수). 반납을 켠 기본 설정만 모았다.

| 항목 | macOS Intel(이 PC · 26) | macOS arm64 러너(13) | Linux x64 러너(18) | Windows x64 러너(3) | Windows ARM64 러너(3) |
| --- | --- | --- | --- | --- | --- |
| 실행 파일(바이트 · 지금) | 4,121,976 | 3,324,144 | 5,365,592 | 4,152,320 | 3,655,168 |
| 유휴 `expose` rss | 3,672~3,984 | 8,432~8,608 | 7,520~7,776 | 13,888~13,920 | 15,392~15,592 |
| 유휴 `expose` mem | 1,152~1,440 | 2,289~2,385 | 1,648~1,708(16) | 2,724~2,816(5)‡ | 2,976~3,004(5)‡ |
| 부하 직후 rss(`expose` · `connect`) | 9,996~15,704 | 10,864~12,432 | 9,088~9,964 | 16,104~16,672 | 2,780~3,356 · 반납을 끄면 16,564(1) |
| 조용해진 뒤 `expose` mem | 1,664~2,112 | 5,041~5,841 | 1,472~1,948(16) | 3,040~3,088(5)‡ | 3,164~3,272(5)‡ |
| 조용해진 뒤 `connect` mem | 1,608~2,740 | 4,305~5,025 | 1,404~1,852(16) | 2,960~3,040(5)‡ | 3,160~3,272(5)‡ |
| 끊은 뒤 `expose` mem | 1,520~2,028 | 5,057~5,841 | 1,472~1,948(16) | 3,008~3,064(5)‡ | 2,940~3,032(5)‡ |
| 이어진 채 유휴 10초의 CPU(ms) | 0~30 | 0~10 | 0 | 0 | 15~62 |
| 더해진 왕복 p50(µs) | 153~260 | 131~340 | 64~201 | 153~207 | 310~319 |
| 동시 8연결 더해진 p50(µs) | 88~495 | 182~617 | 38~305 | 347~483 | 619~657 |
| 처리량(Mbps) | 279~515 | 304~832 | 312~1,558 | 660~978 | 521~557 |

`mem` = macOS physical footprint · Linux `Anonymous` · Windows private bytes. OS끼리 견주지 않는다. ‡ = 힙 반납을 고친 `620b08f`(12-26) 뒤의 값만 — 그 전 다섯 번(x64 조용해진 뒤 3,972~5,204)은 동작이 달라 섞지 않는다([journal 12-26 §2](journal/2026-12-26.md)).

**상한** — 실측 최댓값에 메모리는 약 20~25%, 크기는 지금 값에 약 10%를 더해 올림했다.

| 항목 | 지금(공통) | macOS Intel | macOS arm64 | Linux x64 | Windows x64 | Windows ARM64 |
| --- | --- | --- | --- | --- | --- | --- |
| 실행 파일(바이트) | 4,500,000 | 4,500,000 | 3,700,000 | 5,900,000 | 4,600,000 | 4,000,000 |
| 유휴 `expose` mem(rss 6,000 대신) | — | 1,800 | R-9 뒤 | 2,100 | 3,400 | 3,700 |
| 조용해진 뒤 `expose` mem | 4,000 | 2,600 | R-9 뒤 | 2,400 | 3,700 | 4,000 |
| 조용해진 뒤 `connect` mem | 4,000 | 3,400 | R-9 뒤 | 2,400 | 3,700 | 4,000 |
| 끊은 뒤 `expose` mem | 3,000 | 2,500 | R-9 뒤 | 2,400 | 3,700 | 3,700 |
| 부하 직후 rss | 20,000 | 그대로 | 그대로 | 그대로 | 그대로 | 그대로 |
| 유휴 CPU(ms) | 100 | 그대로 | 그대로 | 그대로 | 그대로 | 그대로 |
| 지연 · 처리량 | 지금 값 | 그대로 | 판정 안 함 | 판정 안 함 | 판정 안 함 | 판정 안 함 |

**근거**
- **유휴는 rss 대신 mem**: rss에는 실행 파일 · 시스템 라이브러리에서 읽은 쪽이 섞인다(Linux 7.7 MB 가운데 약 6 MB). 우리가 줄일 수 있는 것은 mem 쪽이다.
- **이 PC의 메모리 상한은 지금보다 조인다**: 26번 측정이 모두 새 상한 안에 든다.
- **macOS arm64 메모리는 정하지 않는다**: 그 러너에서는 제품과 무관한 탐침도 메모리가 줄지 않는다. 실제 기기(R-9) 값으로 정한다.
- **지연 · 처리량은 러너에서 판정하지 않는다**: 같은 실행 파일이 Linux 러너에서 312~1,558 Mbps로 흔들린다. 판정하면 코드와 무관하게 빨강이 된다. 이 PC에서도 동시 8연결 p50이 한 번 495µs로 상한 500에 붙었다(나머지 25번은 329 이하) — 게이트가 여기서 한 번 빨강이면 다시 재 본다.
- **Windows 메모리는 `620b08f` 뒤의 측정 5번으로 정했다**([journal 12-26 §7](journal/2026-12-26.md) · [§18](journal/2026-12-26.md)): x64의 3,700은 반납을 끈 다섯 번(3,788~4,696)이 모두 걸리는 값이라 반납이 듣지 않게 되면 빨강이 된다. ARM64는 켜나 끄나 비슷해(끔 3,172~3,256) 반납은 지키지 못하고 전체 증가만 잡는다.

**확정한 것**(사용자 · 12-26 · [10 DR-23](10-decision-record.md)): 예산을 OS별로 나눈다 · 유휴는 mem으로 판정한다 · 위 표의 상한(크기 다섯 환경 · Intel Mac · Linux · Windows의 메모리) · CI 러너는 크기와 메모리만 판정한다.

**남은 것**
1. macOS arm64 메모리 상한 — 실제 기기(R-9)에서 잰 뒤.

**망 흉내**(`scripts/lib/netem.py`): 두 끝점 사이에 끼는 UDP 중계 — 한 방향 지연 · 흔들림 · 무작위 손실 · 대역(병목 + 대기열 길이). 관리자 권한이나 OS 설정 변경 없이 돈다. 끝점이 이 도구를 건너뛰어 직접 붙지 못하게 **접속 측은 IPv4(127.0.0.1), 제공 측은 IPv6(::1)에만 묶는다**(서로의 주소로는 보낼 수 없다). 한계: 인터프리터 속도 때문에 수십 Mbps 이하에서만 쓴다(그 이상은 도구가 병목) · 유휴 왕복에 도구 자신의 몫 약 2ms가 얹힌다 · 실제 NAT · 무선 구간의 몰아치는 손실은 흉내 내지 못한다(실제 망 = R-3 · R-7).

## 9. 예정

- 망 흉내 결과를 게이트에 넣을지 — 값이 실행마다 흔들려(특히 99분위) 지금은 비교 도구로만 쓴다.
- 전송 어댑터 크레이트는 교차 clippy에 넣지 않는다(§3-3) — CI 3-OS 실행이 맡는다.
