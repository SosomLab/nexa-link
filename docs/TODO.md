# TODO — 순차 백로그

> 목표순. 열 = ID · 우선(P0~P2) · 규모(소/중/대) · 의존 · 내용 · 상태. 번호는 한 줄로 늘어난다(최댓값 + 1 · [16 §2](16-doc-git-conventions.md) 규칙 9).
> **상태 칸은 머리 줄 하나**(기호 · 날짜 · 남은 것 · 근거) — 조각을 끝내면 그 줄을 고쳐 쓴다(덧붙이지 않는다 · 16 §2 규칙 10). 기호 = ☐ 미착수 / 🚧 진행 / ✅ 완료.
> 단계 = [00 §5](00-product-scope.md) · 기능 현황 = [MILESTONES](MILESTONES.md). M0~M3은 한 행 = 커밋 하나로 끝낼 수 있는 수직 슬라이스, M4~M8은 굵은 행(착수할 때 쪼갠다).

## M0 기반

> 번호 주의: 12-24 초기 커밋 제목의 `T-01`~`T-06`은 이 표가 생기기 전의 임시 번호다(스캐폴딩 = T-01 · 기기 ID = T-02 … 머리말 = T-06). 이 표의 번호가 정본이고, `82d1cfb`부터 커밋 제목은 이 표의 번호를 쓴다.

| ID | 우선 | 규모 | 의존 | 내용 | 상태 |
| --- | --- | --- | --- | --- | --- |
| T-01 | P0 | 소 | — | 작업공간 — `Cargo.toml`(멤버 `nlink-core` · `nexa-link` · 공통 린트 · 릴리스 프로필) · `rust-toolchain.toml` · `.cargo/config.toml` · `clippy.toml` · `nexa-link` 뼈대(`--version` · `--smoke`) | ✅ 12-24 `dfe1e54` |
| T-02 | P0 | 소 | T-01 | 한 명령 게이트 `scripts/gate.sh [quick\|full]` + `scripts/lib/flow.sh`(단계 · 요약 · 고정 판정 줄) · 절차 = [18](18-build-and-test.md) | ✅ 12-24 `dfe1e54` · quick 6단계 PASS |
| T-03 | P1 | 소 | T-02 | 임시물 정리 `scripts/tmp-clean.sh`(접두 `nlink-` · 나이 가드 7일 · 기본은 후보만 보임) | ✅ 12-24 `dfe1e54` |
| T-04 | P0 | 소 | T-01 | CI 3-OS `.github/workflows/ci.yml`(fmt · clippy · test · smoke) | ✅ 12-24 `dfe1e54` · 3-OS 초록 확인(예: `275864d`) |
| T-05 | P0 | 중 | — | 설계 문서 [00 제품·범위](00-product-scope.md) · [01 아키텍처](01-architecture.md) | ✅ 12-24 `f71ec3a` · 전송 기술 사용자 확정 대기는 [10 §2](10-decision-record.md) |
| T-06 | P0 | 소 | T-05 | 기록 체계 — [MILESTONES](MILESTONES.md) · TODO(이 문서) · [18](18-build-and-test.md) · STATUS · DEVLOG · journal · README 색인 | ✅ 12-24 이 커밋 |
| T-07 | P0 | 소 | T-01~T-06 | M0 커밋 + push + CI 3-OS green 확인(끝 조건 — [00 §5](00-product-scope.md)) · 결과를 journal에 | ✅ 3-OS 초록 확인(예: `275864d`) |

## M1 core 도메인

모두 `nlink-core` 안 — 외부 의존 0 · 입출력 없음([01 §2](01-architecture.md)).

| ID | 우선 | 규모 | 의존 | 내용 | 상태 |
| --- | --- | --- | --- | --- | --- |
| T-08 | P0 | 소 | T-07 | 기기 ID 표기(부호화 · 검사합 · 파싱) — 공개키 → 고정 길이 문자열 + 검사합 · 잘못된 입력 거부 시험([01 §4-1](01-architecture.md)) | ✅ 12-24 `81f679a`(커밋 제목의 T-02) |
| T-09 | P0 | 소 | T-07 | 서비스 표(이름 · 대상 포트 · 기본 로컬 포트 · 성격) — RDP 13389 · 화면 공유 15900 · SSH는 로컬 포트 없음([00 §3-1](00-product-scope.md) · [01 §5-3](01-architecture.md)) | ✅ 12-24 `63038f5`(커밋 제목의 T-03) |
| T-10 | P0 | 소 | T-08 · T-09 | 허용 목록 판정(기기 × 서비스 · MC/DC) — 기본값 "아무도 · 아무것도" · 요청은 서비스 이름만 고른다([01 §4-2](01-architecture.md) · §7-1) | ✅ 12-24 `c3f4e94`(커밋 제목의 T-04) |
| T-11 | P0 | 중 | T-07 | 경로 정책 판정(direct-only · limited 값 · 유예 · MC/DC) — `(정책, 경로 상태, 경과 시간)` → 보냄 / 기다림 / 끊음([01 §4-3](01-architecture.md)) | ✅ 12-24 `9ced730`(커밋 제목의 T-05) |
| T-12 | P0 | 중 | T-09 | 터널 요청 · 응답 형식(부호화 · 복호화 · 골든 시험) — 형식 판 · 종류(TCP 스트림 / UDP 흐름) · 서비스 이름 / 허용 · 거절 사유 코드 · 모르는 선택 항목은 건너뜀([01 §4-4](01-architecture.md)) | ✅ 12-24 `657842c`(커밋 제목의 T-06) |

## M2 전송과 TCP 중계

전송 기술 = 권장안(`iroh`)으로 진행 · 사용자 확정 대기([10 §2](10-decision-record.md)). 외부 crate는 추가하는 커밋에서 [10 §3](10-decision-record.md) 원장에 한 줄.

| ID | 우선 | 규모 | 의존 | 내용 | 상태 |
| --- | --- | --- | --- | --- | --- |
| T-13 | P0 | 소 | T-08 | 전송 포트(trait) 정의 — core에 둔다 · 런타임 · 외부 타입을 시그니처에 내지 않는다 · 시험용 가짜 구현([01 §2](01-architecture.md)) | ✅ 12-24 `82d1cfb` trait · 시험용 가짜 = `nlink-agent::mem`(T-15 커밋) |
| T-14 | P0 | 대 | T-13 | `nlink-iroh` 어댑터(끝점 · 연결 · 스트림 · 경로 관찰 · 직접 경로 고정) — 판 고정 · 데이터그램 크기 상한 확인([01 §3-1](01-architecture.md)) | ✅ 12-24 `2fc4c80` · 시험 3개 · 남은 것(릴레이 환경의 Block 동작)은 R-4 |
| T-15 | P0 | 중 | T-13 | TCP 중계기(반닫힘 · 오류 종료) — `nlink-agent` · 작은 쓰기 즉시 전송(A-1) · 작은 버퍼 + 백프레셔(A-2) · 바이트를 버리지 않는다([01 §5-1](01-architecture.md)) | ✅ 12-24 중계기 + 메모리 전송 · 시험 9개 |
| T-16 | P0 | 중 | T-10 · T-11 · T-12 · T-14 · T-15 | `expose` · `connect` 명령 — 경로 정책 판정 실행(direct-only 강제) · 접속 측 리스너 loopback 한정 · 전경 실행([01 §4-2](01-architecture.md) · §6) | ✅ 12-24 `id` · `expose` · `connect` · 격리 홈 · 신원 파일(0600 · 덮어쓰지 않음) |
| T-17 | P0 | 중 | T-16 | 한 PC 두 에이전트 왕복 시험(M2 끝 조건) | ✅ 12-24 실행 파일 2개 · loopback · 8 MiB 왕복 · 미허용 기기/서비스 0바이트(`tests/e2e.rs`) |
| T-18 | P0 | 소 | T-17 | 릴레이 경유 데이터 0 확인(M2 끝 조건 · 자체 릴레이 계측은 R-4) | 🚧 12-24 릴레이를 끈 구성에서 왕복 확인(경유할 릴레이 자체가 없음) · 남은 것 = 자체 릴레이를 둔 구성에서 계측(R-4) |
| T-19 | P1 | 소 | T-16 | 첫 크기 · 메모리 실측(R-6) — 릴리스 빌드 · [00 §6](00-product-scope.md) 제안 예산과 비교 · 넘으면 기능 축소 → 대안 검토 | ✅ 12-24 macOS x86_64 릴리스 3,845,024바이트 · 유휴 RSS 3.8 MB · 유휴 CPU 0.0%([18 §7](18-build-and-test.md)) — 예산(8 MB · 30 MB) 안 |

## M3 쓰기 편하게

| ID | 우선 | 규모 | 의존 | 내용 | 상태 |
| --- | --- | --- | --- | --- | --- |
| T-20 | P0 | 중 | T-16 | 표준 입출력 프록시(SSH `ProxyCommand`) — 서비스 없이 혼자 끝점을 띄우는 길부터(서비스에 붙는 길은 T-34 · [01 §6](01-architecture.md)) | ✅ 12-24 `nexa-link proxy <ID> <서비스>` · 표준 출력에는 서비스 바이트만 · 시험(메모리 3 · 실행 파일 2) · 남은 것 = 실제 `ssh -o ProxyCommand` 실기(R-3과 함께) |
| T-21 | P0 | 중 | T-16 | 설정 파일 — `NLINK_HOME` → 사용자 설정 폴더 · 설정 키 레지스트리 한 곳 · `path.direct_wait_secs` · `path.repunch_grace_secs` · 저장은 형제 `nexa-conf` 후보([01 §3-2](01-architecture.md)) | ✅ 12-24 `settings.conf`(key=value · nexa-conf와 같은 글 형식) · 키 8개 레지스트리 `nlink-agent::settings` · `nexa-link config` · 틀린 값은 멈춤 · 모르는 키는 경고. `nexa-conf` 크레이트 직접 의존은 UI 단계에서(형제 path 의존은 CI에 형제 저장소가 있어야 한다) |
| T-22 | P0 | 중 | T-21 | 짝짓기 — 기기 ID 문자열을 대역 외로 주고받아 허용 목록 파일에 올린다 · 기기별 허용 서비스([01 §4-1](01-architecture.md)) | ✅ 12-24 `allow` · `revoke` · `allowed` · 파일 `allow.conf`(원자적 쓰기 · 깨지면 통째 거부) · expose = 파일 ∪ `--allow` · 남은 것 = 실행 중 반영(지금은 expose를 다시 띄워야 한다 — T-34 제어 통로에서) |
| T-23 | P1 | 소 | T-21 | 로컬 포트가 쓰는 중이면 다음 빈 포트로 옮기고 알림([00 §3-1](00-product-scope.md)) | ✅ 12-24 기본 포트만 옮긴다(직접 고른 `--port`는 옮기지 않고 실패) · `local.port_tries`(기본 10) · 옮기면 표준 오류에 알림 |
| T-24 | P1 | 소 | T-22 | 실행 도우미 — RDP `.rdp`(로컬 포트 13389 · 3389 회피) | ✅ 12-24 접속 안내 한 줄 + `--rdp-file <경로>`([journal §22](journal/2026-12-24.md)) · 실제 프로그램 확인 = R-2 |
| T-25 | P1 | 소 | T-22 | 실행 도우미 — 화면 공유 `vnc://127.0.0.1:15900` | 🚧 12-24 접속 안내 한 줄(`hint: open vnc://127.0.0.1:15900`) · 남은 것 = 실기 확인(R-2) |
| T-26 | P0 | 소 | T-20 | 실행 도우미 — ssh 설정(별칭 · `ProxyCommand` · 기기별 `HostKeyAlias`) | ✅ 12-24 `nexa-link ssh-config <ID> [--name 별칭]` — 블록을 출력만 한다(사용자 파일은 고치지 않는다) · `HostKeyAlias nexa-link-<ID>` · 경로 따옴표 처리 |
| T-27 | P0 | 소 | T-26 | `ssh <별칭>`이 터널로 붙는다(M3 끝 조건 시험) | ✅ 12-24 `scripts/e2e-ssh.sh` — 임시 sshd(loopback) + 실제 `ssh`가 ProxyCommand로 접속 2회 · 호스트 키가 기기 ID 별칭으로 기억됨 · 허용 회수 뒤 거부 · gate full 단계 |

## M4~M8 (굵은 행)

| ID | 우선 | 규모 | 의존 | 내용 | 상태 |
| --- | --- | --- | --- | --- | --- |
| T-28 | P0 | 대 | T-17 | M4 측정 흐름 — 추가 지연(p50 · p99) · 처리량 · 메모리 · 크기를 스크립트 흐름으로([00 §6](00-product-scope.md)) | ✅ 12-26 · 12-24 `scripts/measure.sh`(왕복 지연 p50/p90/p99 · 처리량 · 상주 · 크기 · 설정/빌드 비교 스위치) · 첫 수치 [18 §7](18-build-and-test.md) · 12-24 동시 8세션 · 유휴 CPU 추가([journal §32](journal/2026-12-24.md)) · 12-25 CI 러너에서 측정(`b1084c9` · Linux 1회 성공 · [journal §80](journal/2026-12-24.md)) · macOS arm64 러너도 성공([§81](journal/2026-12-24.md)) · Windows x64 · ARM64 러너도 성공(`b165f8b` · 다섯 환경 표 = [§85](journal/2026-12-24.md)) · 예산은 12-26 OS별로 확정(DR-23 · 나머지 상한 = T-53) |
| T-29 | P0 | 대 | T-28 | M4 UDP 흐름 중계 — 최신 우선(A-3 · DR-12 ①) · TCP와 UDP 로컬 포트 번호 맞춤([01 §5-2](01-architecture.md)) | ☑ 12-24(한계 = [journal §10](journal/2026-12-24.md)) |
| T-30 | P1 | 중 | T-28 | M4 흐름 우선순위(A-4 · DR-13) | ✅ 12-24 구현 · 기본 끔(실측 효과 없음 — 원인은 창 크기 · 창을 512 KiB로 줄여 해결 · [journal §16](journal/2026-12-24.md)) · 실제 망 재측정 = R-7 |
| T-31 | P1 | 대 | T-28 | M4 알고리즘 원장 실측 채택 — A-5 혼잡 제어 · A-6 경로 MTU · A-7 적응형 압축(기본 끔)([01 §8](01-architecture.md)) | 🚧 12-24 A-5 채택(기본 BBR · [journal §17](journal/2026-12-24.md)) · A-6 일부(처음 MTU 1280) · 남은 것 = A-7 적응형 압축 |
| T-32 | P0 | 중 | T-28 | M4 예산 수치 확정 + 예산 게이트(측정 요약을 `scripts/gate.sh`에 · [18](18-build-and-test.md)) | ✅ 12-24 잠정 예산 + 게이트([journal §15](journal/2026-12-24.md)) · ✅ 12-26 OS별로 확정 · CI에서도 크기 · 메모리 판정(DR-23 · `e2d5b09` · [journal 12-26 §1](journal/2026-12-26.md)) · Windows · macOS arm64 메모리는 T-53 |
| T-33 | P0 | 대 | T-21 | M5 3-OS 서비스 등록 · 방화벽 규칙 · 기기 공용 설정 폴더([01 §6](01-architecture.md)) | 🚧 12-24 `autostart`(로그인 때 띄우는 정의 출력 · [journal §23](journal/2026-12-24.md)) · 12-24 저녁 시스템 서비스 정의 `autostart --system` · 기기 공용 폴더 `--system` · 3-OS 모두 CI 러너에 실제 등록해 확인([journal §46~§47](journal/2026-12-24.md)) · 남은 것 = 재부팅 뒤 접속 실기 · 진짜 Windows 서비스(결정 대기) |
| T-34 | P0 | 대 | T-33 | M5 제어 통로(명령줄 · UI ↔ 서비스) · 표준 입출력 프록시가 서비스에 붙어 스트림을 빌림 | 🚧 12-24 첫 조각 = `status`(형식 `nlink_core::control` 판 1 · 유닉스 소켓 · [journal §34](journal/2026-12-24.md)) · 둘째 조각 = `stop`(정상 종료 · [journal §40](journal/2026-12-24.md)) · 한 홈에 에이전트 하나(`agent.lock`) · 통로 견고화 · `version` 줄([journal §41~§43](journal/2026-12-24.md)) · 쓰기 요청 · Windows 이름 있는 파이프는 T-46에서 됨 · 남은 것 = 프록시가 스트림을 빌리기(12-26 **측정 대기** — loopback에서 줄일 수 있는 것은 약 15ms · 구현 때 지킬 것 = [journal 12-26 §13](journal/2026-12-26.md) · 릴레이 구성에서는 T-58의 해결책이기도 하다) |
| T-35 | P1 | 대 | T-33 | M5 네트워크 변화 감지와 재연결 — A-9 적응형 유지 신호 · A-10 빠른 재펀칭 | 🚧 12-24 `connect` 자동 재연결(로컬 포트 유지 · [journal §19](journal/2026-12-24.md)) · 남은 것 = 변화 감지 · A-9 · A-10 · 실제 기기(R-5) |
| T-36 | P1 | 대 | T-22 | M6 보호 옵션([01 §7-3](01-architecture.md)의 M6 행 · 기법 하나 = 설정 키 하나 · DR-15) | 🚧 12-24 인증 전 무응답 `acl.silent_deny`([journal §27](journal/2026-12-24.md)) · 기한부 허가 `allow --for`([journal §28](journal/2026-12-24.md)) · 감사 기록 `audit.file`([journal §29](journal/2026-12-24.md)) · 안전번호 `verify`(v2 = 기기별 지문 둘 · [journal §37 · §41](journal/2026-12-24.md)) · 시간대 제한 `acl.hours`([journal §44](journal/2026-12-24.md)) · 남은 것 = 리스너 접근 제한 · 접속 승인(UI) |
| T-37 | P2 | 대 | T-11 · T-14 | M6 `limited` 모드(속도 제한 릴레이) · 릴레이 전용 경로 옵션(DR-4) | ☐ |
| T-38 | P0 | 소 | T-36 | M6 보호의 기본선은 끌 수 없음을 시험으로 고정 | ✅ 12-24 `nlink-agent/tests/baseline.rs` 4개([journal §20](journal/2026-12-24.md)) · M6 옵션이 늘 때마다 목록 검토 |
| T-39 | P1 | 중 | T-18 | M7 릴레이 운영 문서 · 릴레이 접근 토큰 · 터널 전용 안내 | 🚧 12-24 문서 = [19](19-relay-operations.md) · 토큰 = `net.relay_token`([journal §25](journal/2026-12-24.md)) · 릴레이 표기 = `relay-id` · 12-25 실제 `iroh-relay` 1.7.0을 loopback에서 기동해 설정 · 토큰 · 허용 목록 · 재시작을 확인([journal §76](journal/2026-12-24.md)) · 공인 주소와 인증서 발급 = 12-27 확인(T-69) · 남은 것 = 서로 다른 망(19 §7 · R-3 · R-4) |
| T-40 | P1 | 대 | T-33 | M7 패키징(설치본) · 릴리스 파이프라인(태그 · 공개 릴리스는 별도 승인) | 🚧 12-24 설치본 첫 조각 — `.deb` · `.pkg` · zip + `install.cmd`가 시스템 서비스 등록까지(`packaging/`) · **3-OS 모두 CI 러너에 실제 설치해 확인**(Linux · Windows `9a4e02a` · macOS `066cefa`). 남은 것 = 서명 · 공증 · rpm · 릴리스 워크플로(태그 정책 결정 대기) |
| T-41 | P2 | 대 | — | M8 UI(nexa-ui 트레이) · 관리 서버 · 자체 화면 기능(확정 대기 — [10 §2](10-decision-record.md)) — 별도 계획 · 12-26 UI 첫 조각 = 상태를 보여 주는 창(`76129d6` · [journal 12-26 §3](journal/2026-12-26.md)) · 검토 지적 반영(`ee9e1c6` · [journal 12-26 §4](journal/2026-12-26.md)) · 끝내기 · 회수 버튼(`00ad3f3` · [journal 12-26 §5](journal/2026-12-26.md)) · 버튼 검토 의견 반영 · 휠로 굴리기(`57f252b` · `58230a3` · [journal 12-26 §6](journal/2026-12-26.md)) · 굴리기 의견 반영(`08550e7` · [journal 12-26 §8](journal/2026-12-26.md)) · 12-27 실제 화면에서 써 봄(버튼 의견으로 추정) · 타임아웃 버튼(`6ee91e1` · [journal 12-27 §6](journal/2026-12-27.md)) · Start 버튼(`405ae6a` · 검토 반영 `9454d12` · 남은 것 = 옵션이 이어지지 않는다는 안내 · 곧바로 끝난 까닭 보이기 · [journal 12-27 §7 · §8](journal/2026-12-27.md)) · 남은 것 = 기본 기능(T-68) · 그 뒤 배포 묶음에 넣기(DR-28) · 허용 더하기(클립보드) · Windows 작업 표시줄 교착 우회(둘 다 [10 §2](10-decision-record.md) 결정 대기) · 트레이(T-62) · 관리 서버 | 🚧 |
| T-42 | P1 | 중 | — | 게이트의 틈 — 실행 파일 크레이트의 Windows 분기를 로컬에서 못 본다: OS 결합 층(`platform` · `autostart` · 홈 경로)을 `iroh` 없는 크레이트로 떼어 교차 clippy 대상에 넣기 | ✅ 12-24 `nlink-plat` 분리 · `CROSS_PKGS`에 추가([journal §39](journal/2026-12-24.md)) |
| T-43 | P1 | 중 | — | 네트워크 제한 대응 **0단 감지 · 설명**([01 §4-5](01-architecture.md) · DR-19): 어댑터의 묶기 오류 까닭 보존 → core에 관측값(`NetFacts`) + 판정 순수 함수(MC/DC 시험) → `nexa-link doctor` · `connect` 실패 때 원인 한 줄 + 켤 키 이름. iroh `net_report()`는 불안정 기능 뒤 — 예외 여부는 결정 대기([10 §2](10-decision-record.md)) · 그 전에는 안정 API(릴레이 상태 · 주소 · 경로)만으로 | 🚧 12-24 첫 조각 — `nlink_core::diag`(관측값 4개 → 원인 8가지 · 순수 함수) · `connect`가 실패하면 `cause:` 줄로 원인 + 해 볼 설정 키 · 묶기 오류 까닭 보존. `nexa-link doctor`(이쪽 망 점검 · 문제면 1로 끝남). `proxy`도 같은 안내 ✅ 12-25 `9f24c37`([journal §71](journal/2026-12-24.md)). `expose` 쪽 안내 · 한 PC에서 "릴레이만 되는 망" 시험 ✅ 12-25 `d0ab81a`([journal §75](journal/2026-12-24.md)). 남은 것 = UDP 차단과 NAT 유형 가르기(진단 보고 필요 — 결정 대기) |
| T-44 | P2 | 중 | T-43 | 같은 사다리 **1단 서버를 안 거치는 수단**: `net.external_addr`(소) · `net.port_mapping`(기본 끔 · 크기 · 메모리 실측 포함) · `net.relay_quic_port` · `path.punch_rounds` — 수단 하나 = 커밋 하나 | 🚧 12-25 첫 조각 `net.external_addr` ✅ `8064662`([journal §74](journal/2026-12-24.md)) — 그 주소로 실제 직접 경로가 맺어지는지는 미확인(포트를 연 공유기 + PC 2대 · R-3과 함께) · 둘째 `net.relay_quic_port` ✅ 12-25 `5eaeeed`([journal §78](journal/2026-12-24.md)). 남은 것 = `net.port_mapping`(의존이 늘어 결정 기록 필요 · 실제 공유기 필요) · `path.punch_rounds`(한 PC로 잴 수 없음 · R-3과 함께) |
| T-45 | P2 | 대 | T-37 · T-44 | 같은 사다리 **3단 HTTPS · 프록시 위**(`net.proxy` · `net.relay_ca`) — 2단(`limited` = T-37) 없이는 데이터가 못 흐르므로 그 뒤 · **4단 QoS 적응**(`quic.max_send_bytes_per_sec` · `net.max_mtu` + netem에 MTU · 차단 흉내 · `net.metered`)은 항목별로 앞당길 수 있다 | 🚧 12-25 netem에 경로 MTU 흉내(`--mtu` · `d60ed1e`)를 더해 쟀다 — **`net.max_mtu`는 측정 결과 불필요 — 닫음**: 느려지는 것은 처음 패킷 크기 때문이고 이미 있는 `net.initial_mtu=1200`으로 돌아온다(README에 안내 · [journal §77](journal/2026-12-24.md)). 재지 않은 것 = 1200에서 RDP 크기 데이터그램 · IPv4 경로. 남은 것 = 나머지 항목 |
| T-46 | P1 | 중 | — | GUI의 전제를 CLI로 먼저(DR-18): 제어 통로의 쓰기 요청 — **✅ 12-24** `allow` · `revoke` · `allowed` 요청(판 1에 추가 · [journal §55](journal/2026-12-24.md)) · **✅ 12-24** Windows 제어 통로(이름 있는 파이프 · DR-20 · [journal §56](journal/2026-12-24.md)) · 남은 것 = GUI wrapper 자체(T-41) — 그 뒤 `nexa-ui` 기반 GUI wrapper(T-41 · 창 = `winit` + `softbuffer` · 트레이 코드를 어디에 둘지는 결정 대기) · 12-26 GUI 착수로 남은 것은 T-41에서 이어 간다 | ✅ 12-26 |
| T-47 | P1 | 중 | — | 보안 검토 지적(12-25 · [journal §58](journal/2026-12-24.md) · DR-21) **높음** — 남은 것: H-2의 서비스를 한 번도 열지 못한 연결을 일정 시간 뒤 닫기(우선순위 낮춤 — 접속 측이 쉬는 연결을 들고 있어 허용된 기기는 빼야 하고, 모르는 기기 몫은 이미 4개로 묶임) | 🚧 12-25 H-1 · H-2의 스트림 · 창 · 연결 수 상한은 끝([journal §58 · §61](journal/2026-12-24.md)) · 연결 수 상한을 실제 전송으로 넘겨 보는 시험 ✅ `55c201f`(모르는 기기 몫 · 기기별 상한은 단위 시험만) |
| T-48 | P1 | 중 | — | 같은 검토 **중간** — 남은 것: M-1 등록 없이 `--system`을 쓸 때 프로그램이 스스로 하는 **Windows 홈 검사**(OS 호출 필요 — `unsafe` 예외를 사용자가 결정한 뒤) | 🚧 12-25 결정 대기 · M-1의 등록 명령 쪽 · M-3 · M-4 · M-5는 끝 · M-2는 라이브러리 한계라 문서화([01 §7-4](01-architecture.md))([journal §59 · §60](journal/2026-12-24.md)) |
| T-49 | P1 | 중 | — | 같은 검토 **낮음** L-1~L-8 — L-6(경로 위 관찰자가 대상 기기 ID · 프로토콜 이름을 본다)은 전송 라이브러리 구조상 한계라 문서화 ✅([01 §7-4](01-architecture.md) · [PRIVACY](../PRIVACY.md)) · L-1의 읽기 쪽 · 소켓 경로 · 감사 기록은 고치지 않음(까닭 = [journal §68](journal/2026-12-24.md) 덧붙임) · 확인하지 못한 것 = macOS 실제 LAN 접속 · root로 돌던 앞 판에서 올리기(L-8) · Windows의 권한 검사(L-4 · T-48과 같은 결정) | ✅ 12-25 [journal §62~§64 · §66~§69](journal/2026-12-24.md) |
| T-50 | P1 | 중 | — | **포터블** — 설치 · 서비스 등록 없이 실행 파일만으로(빌려 쓰는 PC에서 내 PC로 접속 · 사용자 요청 12-25): 실행 파일 옆 `nexa-link-data`가 설정 폴더 · 3-OS 묶음 `packaging/portable/` | ✅ 12-25 `4712a55`([journal §72](journal/2026-12-24.md)) · 네 작업 CI에서 묶음 만들기와 실행 확인 · 확인하지 못한 것 = 실제 USB · 브라우저 내려받기(macOS) · Windows 방화벽 · 후속 ✅ Intel Mac용 묶음도 CI가 낸다(`a2ae700` · 이 Intel Mac에서 실행 확인 · `.pkg`는 Apple Silicon용만) |
| T-51 | P2 | 소 | — | 릴리스 실행 파일에 빌드한 PC의 경로(계정 이름)를 남기지 않는다 — `scripts/release-build.sh`(경로 바꾸기 + 빌드 뒤 검사) | ✅ 12-25 `31398d4`([journal §73](journal/2026-12-24.md)) |
| T-52 | P2 | 소 | T-43 | **실행 파일 둘 + 평문 loopback 릴레이** 실험([journal §75](journal/2026-12-24.md))을 게이트에 — 단위 시험이 못 본 결함 둘을 잡았던 실험 | ✅ 12-25 `993f9e9`([journal §79](journal/2026-12-24.md)) · 게이트 full의 `relay` 단계 · CI에는 없다 |
| T-53 | P2 | 중 | T-28 | **Linux의 크기 · 상주 조사**([journal §80](journal/2026-12-24.md)) — ① 실행 파일이 이 PC의 것보다 1.24 MB 크다: 되감기 표(+676 KB) · 재배치 표(+196 KB)를 줄일 수 있는지 ② 유휴 RSS ③ 조용해진 뒤 유휴로 돌아오는지 · 그 뒤 OS별 예산 | 🚧 12-25 ② ③ 끝(`c6edbc0` · RSS 가운데 약 6 MB는 파일 쪽 · 반납은 듣는다 · [journal §81](journal/2026-12-24.md)) · ① 끝: `-Cforce-unwind-tables=no`는 효과가 없어 되돌림(`51325b7` → `cec6836` · [§83](journal/2026-12-24.md)) — 크기는 그대로 둔다 · OS별 예산 초안 = [18 §8-1](18-build-and-test.md) · Windows의 반납은 작업 집합만 비운다(`9eb1d8b` · [§86](journal/2026-12-24.md)) · OS별 예산 확정 · 반영(DR-23 · `e2d5b09`) · Windows 힙 반납 `HeapOptimizeResources`(`620b08f`) — 첫 측정에서 4,312 → 3,044 KB(그 전 다섯 번은 56 KB 이하 · [12-26 §2](journal/2026-12-26.md)) · 두 번째도 4,832 → 3,076 KB([journal 12-26 §4](journal/2026-12-26.md)) · 측정 5번이 모여 Windows 상한을 제안([journal 12-26 §7](journal/2026-12-26.md)) · Windows 상한 확정 · 반영(`33212c7` · `c04afde`) · 남은 것 = macOS arm64 메모리 상한(R-9 뒤) |
| T-54 | P1 | 중 | T-53 | **Apple Silicon CI 러너에서 유휴 반납이 듣지 않는다**(DR-17 · [journal §81](journal/2026-12-24.md)) — `mem.reclaim_idle_secs`를 켜나 끄나 부하 뒤 5.0~5.8 MB 그대로(예산 4 MB 초과) · 이 PC는 Intel이라 CI 러너나 실제 기기가 필요 | 🚧 12-25 영역 표(`7f9df61`) · Rosetta 비교(`c5942c9`) — 누수 아님 · `MALLOC_SMALL`의 빈 자리가 남는다 · 원인은 못 가림([journal §82](journal/2026-12-24.md)) · 탐침 `scripts/lib/reclaim_probe.c`(`8094deb` · Intel 기준값 · 반환값은 늘 0이라 못 쓴다 · [§83](journal/2026-12-24.md)) · 러너에서는 탐침도 줄지 않는다 → 우리 할당 모양 탓이 아님(`95a8c5f` · [§84](journal/2026-12-24.md)) · 러너 탓인지 Apple Silicon 공통인지 미확인 · 남은 것 = 실제 기기(R-9) |
| T-55 | P2 | 소 | T-41 | Windows에서 창 프로그램이 실패로 끝날 때 까닭이 보이지 않는다(콘솔이 없어 오류 글이 버려진다 — 사용자는 "눌러도 안 뜬다"로 겪는다) — 까닭을 볼 수 있는 자리가 필요([journal 12-26 §5](journal/2026-12-26.md)) | ✅ 12-26 `32331b8` — 설정 폴더의 `nexa-link-ui-error.txt` · 한계 = 설정 폴더가 없으면 여전히 안 보인다([journal 12-26 §13](journal/2026-12-26.md)) |
| T-56 | P2 | 소 | T-41 | Windows에서 창에 그린 경로의 역슬래시가 `₩`로 보인다 — 형제 `nexa-ui/crates/nexa-font/src/lib.rs`의 Windows 글꼴 차례가 맑은 고딕 → Segoe UI라 영문 Windows에서도 맑은 고딕이 골라진다. 차례를 바꾸면 한글이 안 나오므로 글자별 대체와 함께 봐야 하고 형제 앱에도 걸린다([journal 12-26 §11](journal/2026-12-26.md)) | ☐ |
| T-57 | P0 | 소 | T-14 | 릴레이로 만난 직후에 연 스트림이 직접 경로가 생긴 뒤에도 나가지 않아 `proxy` · `connect`가 멈춘다([journal 12-26 §13](journal/2026-12-26.md)) | ✅ 12-26 고침 `e7f1fc1` · 게이트의 실제 실행 파일 시험에 성공 경로 `b8ebc5c` · 서로 다른 망은 R-3 · R-4 |
| T-58 | P1 | 중 | T-34 | **같은 신원 두 접속** — 같은 홈의 `connect` · `proxy`가 떠 있는 동안 다른 기기가 `expose`를 릴레이로 찾지 못한다(릴레이가 신원 하나에 활성 접속 하나만 둔다) · 후보 = 떠 있는 에이전트의 끝점을 함께 쓰기(T-34)([journal 12-26 §13](journal/2026-12-26.md)) | 🚧 12-26 경고 한 줄 `21a8743` · 남은 것 = 근본 해결 · `connect`가 먼저 뜬 경우의 경고 · `status`가 밀려난 릴레이를 "connected"로 보이는 것 |
| T-59 | P2 | 중 | T-57 | 버퍼에 담긴 뒤 고정한 직접 경로가 닫히고 다음 쓰기가 없으면 스트림이 묶일 수 있다 — 고정을 쓰기와 별개로 지켜야 완전하다([journal 12-26 §14](journal/2026-12-26.md)) | ✅ 12-26 `d8c2470` — 기다리는 동안에도 고정을 지킨다 · 앞뒤 비교 54/54 멈춤 → 0/58([journal 12-26 §15](journal/2026-12-26.md)) · 시험이 고치기 전 코드를 거의 매번 잡는다 `6c6f0cf` |
| T-60 | P2 | 소 | T-41 | 창 보안 검토의 남은 정보 항목: Linux Wayland에서 창틀 라이브러리가 `dbus-send` · `gsettings` · `fc-match`를 PATH에서 찾아 실행한다(끄면 GNOME에서 창틀이 사라진다 — 결정 필요) · CI의 ui 작업이 `nexa-ui`를 해시 고정 없이 받는다 · UI 의존 권고 대조가 CI에는 없다([journal 12-26 §13](journal/2026-12-26.md)) | ☐ |
| T-61 | P2 | 중 | DR-24 | 창의 글꼴 해석기 `ttf-parser`(관리 중단 · `RUSTSEC-2026-0192`)를 벗어나기 — 형제 `nexa-ui`의 글자 그리기(`nexa-gfx` → `ab_glyph`)를 옮기는 일이라 형제 앱 모두에 걸린다(권고의 대안 = `skrifa`). Linux는 `winit` → `sctk-adwaita` 길도 따로 남는다. 둘 다 없어지면 `crates/nlink-ui/deny.toml`의 예외를 지운다 · 취약점 권고가 나오면 바로 다시 본다([journal 12-26 §16](journal/2026-12-26.md)) | ☐ |
| T-62 | P2 | 대 | DR-25 · T-41 | 트레이 아이콘 — ① 형제 `nexa-ui`에 컨트롤로 추가(3-OS · OS 호출과 `unsafe`는 그쪽에만 · 수정 전 `pull --ff-only` · 공개 API는 추가만) ② `crates/nlink-ui`에서 소비(제어 통로로만 · DR-18대로 트레이에만 있는 기능 금지) · 확인은 CI 러너에서([journal 12-26 §17](journal/2026-12-26.md)) · 12-26 ① `nexa-tray`(`nexa-ui` `0cefc2e` · Windows · macOS) ② 소비(`3f55adb`) 구현 · 검토 의견 둘 반영(`eea8ee9` · `nexa-ui` `a457de8`) · CI 러너에서 아이콘이 오르는 것 확인([journal 12-26 §20](journal/2026-12-26.md)) · 남은 것 = 손으로 눌러 보기(메뉴 · 숨기기 · 다시 열기) · ~~두 번 켜면 아이콘이 둘~~ → 설정 폴더마다 하나(DR-27 · `ea01d1f` · `f18bea5` · [journal 12-27 §2](journal/2026-12-27.md)) · Linux 트레이는 당분간 두지 않음(DR-28) · 아이콘 그림 = 두 마디를 잇는 N(DR-31 · `b5b6be9` · 실제 메뉴 막대에서는 미확인) | 🚧 |
| T-63 | P2 | 소 | DR-10 · DR-26 | UDP 손실을 측정 스크립트에 넣기 — `scripts/measure.sh`에 UDP가 없어 대기열을 16 KiB로 줄인 회귀(40개 묶음에서 37~52% 손실)를 게이트가 잡지 못했다. 묶음으로 보내고 손실률을 재는 단계 + 예산([journal 12-26 §19](journal/2026-12-26.md)) · 12-26 넣음(`4200bcb` · 이 PC와 Linux 러너 0.40%) · Windows x64 러너의 100%는 제품 결함이었다 → T-64 · 앞 접속을 살려 둔 채 재기와 "하나도 안 돌아옴"을 러너에서도 실패로 = `e5a9572` | ✅ |
| T-64 | P1 | 중 | DR-26 | **같은 기기의 접속이 둘일 때의 UDP**(DR-26의 회귀) — ① 릴레이 없는 구성: 고침(`5726922` · 시험 · `measure.sh`가 잡음 `e5a9572` · [journal 12-26 §22 · §23](journal/2026-12-26.md)) ② **릴레이 구성: 둘째 접속의 UDP가 막히고, 조용한 TCP 세션이 45초에 끊긴다** — 끊김은 고침(`c8384ba` · 제공 측이 새 판이어야 함) · 둘째 접속의 UDP가 20~30초 막혔다 풀리는 것은 남은 한계로 둔다([§24](journal/2026-12-26.md)) | ✅ |
| T-65 | P2 | 소 | T-59 | **Windows 러너에서 릴레이 시험이 가끔 실패**(3번 중 1번 · `a_stream_survives_its_pinned_direct_path_closing` 0회차 10초 초과) — 느려서인지 정말 멈춘 것인지 가린다: 실패 때 경로 상태와 걸린 시간을 찍고 여러 회 돌리기([journal 12-26 §24](journal/2026-12-26.md)) · 진단 출력과 CI 12회 = `66c2b6d` · 시험 갈고리의 대기가 Windows에서 약 8초로 늘어난 탓으로 추론 → 시각으로 끊음(`b6f7476`) · Windows 러너 12회 통과 두 번([§25](journal/2026-12-26.md)) | ✅ |
| T-66 | P2 | 소 | DR-10 · DR-26 | **macOS arm64 러너의 UDP 묶음 손실 27~36%** — 다른 러너와 Intel Mac은 0.3~4%. 어디서 버려지는지 모른다: `flow` 줄(보냄 · 받음 · 버림)을 측정 요약에 싣고, 터널 없는 메아리를 함께 재서 가른다 · 대기열 크기 결정의 근거([journal 12-26 §24](journal/2026-12-26.md)) · 두 줄을 넣음 = `8ad9ed8` · 손실은 접속 측 → 제공 측 구간(터널 없이는 0%) · **송신 대기열에서 버린다**(256 KiB면 30.17 → 0.40% · 한 쌍 · [§25](journal/2026-12-26.md)) · **측정 도구가 밀린 묶음을 몰아 보낸 탓으로 확인**(`7666fdc`) → 도구를 고치고 임시 CI 단계 삭제(`2523807`) · 고친 도구로 네 러너 모두 0.40% | ✅ |
| T-67 | P2 | 소 | — | **`loopback_datagrams` 시험이 가끔 실패**(이 시험만 돌리면 100회 중 2회) — 최대 크기를 읽고 보내는 사이에 경로 MTU 탐색이 크기를 키운다 · 보낸 뒤 다시 읽어 그대로일 때만 단언([journal 12-27 §4](journal/2026-12-27.md)) · 고침 = `af7ed9d` | ✅ |
| T-68 | P1 | 대 | T-41 · DR-9 · DR-18 | **창의 기본 기능**(사용자 요청 2026-12-27) — 테마 · 다국어 · 설정 · 시스템 시작 때 자동 시작 등 · 확인 시간은 `ui.conf`의 `ui.confirm_ms`로 됨(`4ac6790`) · 다국어 = 영어 + 한국어(`6a55f7a` · 한국어 화면은 아직 눈으로 못 봄) · 남은 것 = 테마 · 설정 화면(틀린 값 알리기) · 자동 시작 스위치 둘과 명령줄(DR-30)([journal 12-27 §6 · §8](journal/2026-12-27.md)) | 🚧 |
| T-69 | P1 | 대 | DR-29 · T-39 | **공용 릴레이 운영과 서버 배포** — 12-27 실제 서버에 띄움 · 공인 인증서 · 실제 프로그램 둘이 만남([journal 12-27 §11](journal/2026-12-27.md)) · 남은 것 = ① **접근 제한**(지금은 모두 허용 + 속도 제한뿐 · 스위치를 넣기 전까지 닫아 둘지 사용자 결정) ② `PRIVACY.md`와 유출 목록 · 로그 보존 기간 ③ 켜는 스위치 · 공용 주소 · 직접 설치한 릴레이로 바꾸기(창 · 명령줄 · ② 뒤에) ④ 각자 운영할 배포물(설정 본보기 · 단위 · 점검 스크립트 · 영어 안내) ⑤ 서로 다른 망의 PC 2대(R-3 · R-4) ⑥ 인증서 갱신 · 판 올리기 | 🚧 |

## 실측

원본 = [00 §7](00-product-scope.md). 이 PC 한 대(macOS)에서는 R-6만 가능하다(Linux 1차 값은 CI 러너로).

| ID | 단계 | 내용 | 필요한 환경 | 상태 |
| --- | --- | --- | --- | --- |
| R-1 | M3 | macOS 화면 공유.app이 `vnc://127.0.0.1:15900`(다른 Mac으로 가는 터널)을 받아 주는가 · 안 되면 `127.0.0.2` · hosts 별칭 — 1순위 | Mac 2대 | ☐ |
| R-2 | M3 | Windows 11 `mstsc /v:127.0.0.1:13389` 정상 동작 · 인증서 경고 · NLA | Windows 2대(대상은 Pro 이상) | ☐ |
| R-3 | M3 | 실제 NAT 조합별 직접 연결 성립 여부와 걸리는 시간 | 서로 다른 망의 PC 2대 + 공인 주소 릴레이 | ☐ |
| R-4 | M2 | direct-only에서 릴레이를 지나는 바이트 수(연결당 · 유휴) | 자체 릴레이 + 계측 | 🚧 12-24 이 PC(시험용 릴레이 · loopback): 전송 중 0바이트 · 준비 11~16 KB · 유휴 초당 6바이트([journal §14](journal/2026-12-24.md)) · 남은 것 = 실제 릴레이 + 서로 다른 망 |
| R-5 | M5 | 네트워크 전환(Wi-Fi ↔ 휴대망) 때 세션 유지 · 끊긴 동안 로컬 TCP를 얼마나 붙들 것인가 | 실제 기기 | ☐ |
| R-6 | M2 · M4 | 유휴 상주 메모리 · 실행 파일 크기(3-OS) | 릴리스 빌드 — 이 PC(macOS) · CI 러너(Linux · Windows · macOS arm64) | 🚧 macOS = T-19 · 12-25 Linux 러너 1회: 5,365,592바이트 · 유휴 RSS 7,628 KB([journal §80](journal/2026-12-24.md)) · macOS arm64 러너: 3,324,144바이트 · 유휴 RSS 8.5 MB([§81](journal/2026-12-24.md)) · Windows x64 4,152,320 · 13.9 MB / ARM64 3,655,168 · 15.5 MB(DLL 등 나눠 쓰는 쪽 포함 · [§85](journal/2026-12-24.md)) · 남은 것 = 러너가 아닌 실제 기기 |
| R-7 | M4 | 터널 추가 지연 · 처리량 · UDP 중계 효과(RDP · 고성능 화면 공유의 체감) | 실제 기기 + 손실 · 지연을 넣은 망 | 🚧 12-24 이 PC의 망 흉내(`scripts/netem.sh`)로 1차 — 창 크기 · 혼잡 제어 비교([journal §16 · §17](journal/2026-12-24.md)) · 남은 것 = 실제 기기 · 실제 원격 프로그램의 체감 |
| R-8 | M2 | Windows ARM64 빌드 · 동작(전송 기술의 공식 지원 여부 미확인) | CI · 실제 기기 | 🚧 12-25 CI 러너(`windows-11-arm`)에서 빌드 · 시험 · 설치 확인(`699e556` · [journal §65](journal/2026-12-24.md)) · 남은 것 = 실제 기기 |
| R-9 | M4 | 실제 Apple Silicon Mac에서 유휴 메모리 반납이 듣는지(DR-17 · T-54) | 실제 기기 — 탐침 5번 + `scripts/measure.sh` 1번(명령 = [journal §84](journal/2026-12-24.md)) | ☐ |
