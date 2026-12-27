# CLAUDE.md — Nexa Link 프로젝트 컨텍스트 (이식용 메모리)

> 이 파일은 **다른 PC에서 clone 시 즉시 컨텍스트를 복원**하기 위한 휴대용 프로젝트 메모리다. **요지와 링크만** 둔다 — 규칙 원문 = [docs/15](docs/15-dev-methodology.md)(개발 방법론·작업 규칙) · [docs/16](docs/16-doc-git-conventions.md)(문서·git 규약) · 설계 = [docs/00](docs/00-product-scope.md)(제품·서비스·개발 범위) · [docs/01](docs/01-architecture.md)(아키텍처·적용 기술).
> 규칙의 출처 = 형제 저장소 `../nexa-sql`(CLAUDE.md · docs/16 · docs/61 · docs/claude-global-rules.md) · `../nexa-dir3`(CLAUDE.md · docs/15 · docs/16) · `../nexa-beep`(CLAUDE.md · docs/16)에서 **세 저장소 공통분을 2026-12-24 차용**. 제품 고유 규칙(편집기 불변식 · 이식 원장 · 무해화 게이트 등)은 가져오지 않았다.

## 1. 이 프로젝트는

**Nexa Link** = **포트포워딩이나 VPN 없이 RDP · 화면 공유 · SSH · PowerShell을 내 PC에 직접 연결하는 P2P 터널**(Windows · macOS · Linux).
OS 기본 원격 프로그램은 스스로 홀펀칭을 할 수 없으므로 **양쪽 PC에 에이전트**를 두고, 사용자는 기본 원격 프로그램으로 localhost에 접속한다(예: `mstsc /v:127.0.0.1:13389`). 홀펀칭 뒤에는 **PC끼리 직접 통신**한다 — 서버 부하와 서버 경유 네트워크 사용량이 문제가 되지 않아야 한다.

- 영어 한 줄: *Peer-to-peer tunnel for RDP, Screen Sharing, SSH, and PowerShell. No port forwarding or VPN required.*
- 조직: **SosomLab** · 개발자: Sangyong Bae · 저장소 `git@kiros33.github.com:SosomLab/nexa-link.git`(SSH 별칭 · 형제 저장소도 같은 형식) · 라이선스 **PolyForm Noncommercial 1.0.0**([LICENSE.md](LICENSE.md) · [한글본](LICENSE.ko.md))
- 현 단계(2026-12-27 기준 · 원본 = [docs/STATUS.md](docs/STATUS.md)): **`v0.2.0`을 냈다(12-27 · GitHub 릴리스 · 정식(DR-32 — 처음에는 시험판으로 냈다가 표시를 뗌) — 3-OS 설치본과 포터블 묶음 일곱 파일 + `SHA256SUMS` · 태그 = `4b17882` · 릴리스 작업 = `.github/workflows/release.yml` · 첫 판 `v0.1.0` = `c50eaae`) · 패키지 매니저 게시(`publish-packages.yml` — 릴리스 뒤 자동: Homebrew 탭 `kiros33/tap/nexa-link` 반영됨 · Chocolatey `nexa-link` 검수 대기 · winget `SosomLab.NexaLink` PR 검증 대기 · 세 채널 모두 명령줄만 · 스위치 = 저장소 변수 `CHOCO_PUSH` · `WINGET_PUBLISH` · 틀 = `packaging/{homebrew,winget,choco}` + `render-manifests.sh` · apt 저장소 `pkg.sosomlab.com`에 0.2.0 반영(형제 `../linux-repo`의 `apps/nexa-link.toml` · 릴리스 뒤 신호 작업 `linux-repo` · rpm 없음)) · 명령줄 터널이 동작한다** — `expose` ↔ `connect`(TCP: rdp · vnc · ssh · tcp:N / UDP: rdp · vnc · udp:N) · `proxy`(실제 `ssh`의 ProxyCommand) · 허용 목록(`allow [--for 시간]` · `revoke` · `allowed` — 실행 중 반영 · 회수 · 만료되면 열린 세션도 끊김) · 설정 파일(`config` · `config --set <키>=<값>`으로 키 하나만 바꾼다 — 연결 파일은 따라가지 않고 `net.relay_token`은 거절) · 도우미(`ssh-config` · `--rdp-file` · `autostart`(정의 출력 · `--enable`/`--disable`/`--state`로 사용자 로그인 항목 등록 — DR-30) · `relay-id` · `verify` · `doctor`) · 제어 통로(`status` · `stop` · 쓰기 요청 `allow` · `revoke` · `allowed` — 유닉스 소켓 / Windows 이름 있는 파이프) · 시스템 서비스 정의(`autostart --system` · 기기 공용 폴더 `--system` — 3-OS 모두 CI 러너에 실제 등록해 확인) · 보호 옵션(`acl.silent_deny` · `acl.hours` · `audit.file` · `net.relay_token`). 마일스톤 M0~M3 완료 · M4(속도) · M5(상주) · M6(보호 옵션) 일부 진행([docs/MILESTONES.md](docs/MILESTONES.md)). **12-25 보안 묶음(DR-21 · 독립 검토 지적 처리 — journal §58~)**: 인증 없는 패킷으로 `expose`가 끝나던 것 · 자원 상한(스트림 · 수신 창 · 연결 수 `quic.max_conns_per_peer` · `acl.max_unknown_conns`) · 로그 속도 제한 · 평문 릴레이는 loopback만 · 홈 폴더 파일 권한 검사 · 허용 목록 수정 잠금 · 잠금/소유권 넘기기의 연결 파일 방어 · Windows 공용 폴더 선점 방지 · **macOS 데몬 = 전용 계정 `_nexalink` + `/opt/nexa-link`(DR-22)** · `PRIVACY.md` · 진단(`doctor` · 실패 원인 안내) · 유휴 메모리 반납 · 설정 키 35개(`net.external_addr` · `net.relay_quic_port` · 12-27 `net.public_relay` · `path.dial_back_secs` · `net.dial_back_bind` 추가) · 포터블 실행(실행 파일 옆 `nexa-link-data` · 3-OS 묶음) · CI에 Windows ARM64 실험 작업(빌드 · 시험 · 설치 통과 · 실제 기기 미확인). **12-26 릴레이 묶음(journal 12-26 §13~)**: 릴레이로 만난 직후에 연 스트림이 영영 멈추던 결함(릴레이로 만나는 `proxy`는 처음부터 되지 않았다 — `e7f1fc1`) · 쓰지 않는 동안에도 직접 경로 고정을 지킨다(`SendStream::keep_direct` — `d8c2470`) · 게이트의 실제 실행 파일 릴레이 시험이 되는 길도 본다 · `expose`가 떠 있는 홈으로 `connect` · `proxy`를 켜면 릴레이 자리가 겹친다는 경고(신원 하나 = 릴레이 자리 하나 · 경고만 낸다 — T-58). 릴레이 확인 범위는 loopback 릴레이뿐이다 — 이 PC의 로컬 게이트와 CI의 실험 작업 `relay`(Linux · Windows · 판정에 넣지 않음 · Windows는 한 시험이 가끔 멈춘다 — T-65). **12-26 UDP 묶음(DR-26 · journal 12-26)**: 기본값 `selected` · 나감/막힘이 로그 · `status` · 창에 보인다 · 같은 기기의 둘째 연결에서 UDP가 전부 버려지던 회귀(`5726922`)와 릴레이 구성에서 조용한 TCP가 45초에 끊기던 것(`c8384ba` — 붙잡힌 동안 제공 측이 제어 스트림에 한 바이트씩 · 접속을 받는 쪽이 새 판이어야 한다)을 고쳤다 · 남은 한계 = 릴레이 구성의 둘째 접속은 UDP가 처음 약 30초 막힌다. **12-27 릴레이 · 배포 묶음**: SosomLab 공용 릴레이를 실제 서버에 띄웠다(DR-29 · 공인 인증서 · 한 PC의 두 프로그램이 만나 직접 경로로 넘어감 · 서버 사정은 저장소에 적지 않는다 · 프로그램의 스위치 = `net.public_relay`(기본 꺼짐 · `net.relay`가 그 자리를 대신한다 · 사설 릴레이의 토큰은 공용으로 가지 않는다 · `PRIVACY.md`에 받는 것을 적었다 · 명령줄 `config --set`과 창의 설정 화면에서 켠다) · 접근 제한과 로그 보관 기간은 확정 대기 · T-69) · 직접 운영하는 사람을 위한 배포물 `packaging/relay/`(설정 본보기 · systemd 정의 · 점검 스크립트 · 영어 안내) · 묶음마다 제3자 고지문(`scripts/third-party.py`) · 제어 통로 경로가 길면 할 일을 알려 준다(T-71). **12-27 되걸기**: 두 PC 실기(가정 공유기 ↔ 회사망)에서 접속을 거는 쪽이 먼저 보내면 열리지 않는 NAT를 만났다(반대 방향은 열린다) → 접속 측이 릴레이 연결로 되걸기를 청하면(`Kind::DialBack` · `path.dial_back_secs` 기본 3초) 제공 측이 일회용 신원 · 새 소켓의 끝점(`Transport::ephemeral`)으로 되걸고 세션은 그 연결을 쓴다(`tunnel::dial` · 허용 목록의 기기에게만 · 연결마다 한 번 · 양쪽 새 판 필요 · loopback의 실제 실행 파일 시험까지 확인 · 그 두 PC에서의 재시험은 아직). 아직 없는 것 = 재부팅 뒤 로그인 전 접속의 실기 · 진짜 Windows 서비스 · 2대 PC 실측(R-1~R-8 — 서로 다른 망으로는 아무도 시험하지 않았다) · 로그인 항목이 실제 로그인에서 뜨는지 · Linux 트레이와 창의 배포 묶음(M8).
- 구조: `crates/nlink-core`(의존 0 · 도메인 + 전송 포트) · `nlink-agent`(tokio · 중계기 · 터널 흐름 · 설정 · 세션 등록부) · `nlink-iroh`(전송 어댑터 · iroh =1.7.0) · `nlink-plat`(OS 결합 — 홈 폴더 · 권한 · 제어 통로 · 신호 · 자동 시작 · OS 분기는 여기에) · `nexa-link`(실행 파일 · CLI) · **`nlink-ui`(창 · 실행 파일 `nexa-link-ui` · 작업 공간 밖 — `crates/nlink-ui`에서 따로 빌드 · 형제 `../nexa-ui` 필요 · M8 = 상태 · 허용 목록을 보여 주고 Stop · Revoke 버튼(두 번 눌러 확인 · 3초 게이지 — `ui.conf`의 `ui.confirm_ms`)과 꺼진 에이전트를 다시 띄우는 Start 버튼이 있는 창 · 트레이 아이콘(Windows · macOS — `../nexa-ui`의 `nexa-tray` · 두 마디를 잇는 N · 색 = 상태 · 닫기 = 숨기기 · `--no-tray`) · 창 설정은 `ui.conf`(터널의 `settings.conf`와 따로 · 테마 `ui.theme` · 언어 `ui.lang`(영어 · 한국어) · `--set`) · 설정 화면(Settings 버튼 — 테마 · 언어 · 확인 시간 · "로그인할 때" 스위치 둘(창은 `--hidden`으로 · 에이전트는 Windows에서 `--start-agent` 경유 — 등록은 `nlink-plat`의 `login`) · 공용 릴레이 스위치(`nexa-link config --set`을 거쳐 켜고 끈다 — 창은 `settings.conf`를 직접 만지지 않는다)) · Start가 곧바로 끝나면 설정 파일의 틀린 줄을 보인다 · 버튼 hover · `--dump`로 창 없이 확인 · 3-OS CI 러너에서 실제로 띄워 화면 그림으로 확인 · 손으로 써 본 사람은 아직 없다 · 설치본에는 없다)**. 게이트 = `bash scripts/gate.sh [quick|full]`(판정 줄 `★ GATE OK`) · 측정 = `scripts/measure.sh`(예산 `scripts/budget.conf`) · `scripts/netem.sh`(망 흉내) — [docs/18](docs/18-build-and-test.md).

## 2. 확정 결정 (요약 — 전문 [docs/10](docs/10-decision-record.md))

| # | 결정 |
| --- | --- |
| DR-1 | **제품 정의** — 포트포워딩·VPN 없는 P2P 터널(RDP · 화면 공유 · SSH · PowerShell) · 3-OS · 양쪽 PC 에이전트 + localhost 접속 · 홀펀칭 뒤 PC 간 직접 통신(사용자 확정 2026-12-24) |
| DR-2 | **라이선스 = nexa-sql 방식** — PolyForm Noncommercial 1.0.0 · 개인·비상업 무료 · 상업적 사용은 별도 유료 라이선스(사용자 확정 2026-12-24) |
| DR-3 | **품질 목표** — 빠르고 · 파일 용량이 작고 · 상주 메모리가 적은 쾌적한 프로그램. 유휴 CPU · 상주 메모리 · 산출물 크기를 예산 게이트로 관리(수치는 시제품 실측 뒤 확정) · 기술 선택은 이 목표로 평가(사용자 확정 2026-12-24) |
| DR-7 | ★ **기본 목표** — ① 정확한 동작(부딪치면 이것이 이긴다) ② 점유 메모리 최소 ③ 파일 용량 최소 ④ 기능별 분리(소스·라이브러리를 기능 단위로 나눠 일부 수정이 전체에 영향을 미치지 않게) ⑤ 빠른 실행 속도 — 설계 · 기술 선택 · 검토의 평가 기준(사용자 확정 2026-12-24) |
| DR-8 | ★ **구조 = core · wrapper · UI 전부 분리** — core(터널 본체 · OS·실행 형태·화면을 모름) / wrapper(CLI · 서비스 · OS 결합 · 외부 라이브러리 어댑터) / UI(트레이 · GUI · wrapper의 제어 통로로만) · 의존은 UI → wrapper → core 한 방향 · 각각 별도 크레이트(사용자 확정 2026-12-24) |
| DR-9 | **UI는 `nexa-ui` 공통 라이브러리로**(`../nexa-ui` path 의존 · OS 기본 컨트롤 · 외부 UI 프레임워크 금지 · 모자란 컨트롤은 nexa-ui에 추가 · 사용자 확정 2026-12-24) |
| DR-10 | ★ **원격 세션의 빠른 속도가 기본** — 터널이 원격 프로그램의 체감 속도를 떨어뜨리지 않는다(낮은 추가 지연 · 높은 처리량) · 추가 지연과 처리량 손실을 수치로 재고 예산으로 관리 · UDP 중계는 설계에서 우선 검토(사용자 확정 2026-12-24) |
| DR-11 | **화면 정보 교환을 위한 전송 · 압축 최적화** — 전송은 혼잡 제어 · 페이싱 · MTU · 버퍼 · 우선순위 조정 / 압축은 이득이 있을 때만 켜는 적응형(이미 암호화된 스트림은 다시 압축해도 줄지 않는다) · 둘 다 실측으로 고르고 포트 뒤에 둔다(사용자 확정 2026-12-24) |
| DR-12 | ★ **밀리면 최신 우선** — 데이터그램 경로(UDP 중계)는 재전송·순서 대기 없이 짧은 대기열에서 오래된 것부터 버린다 / TCP 스트림 경로는 버리면 스트림이 깨지므로 버리지 않고, 터널에 쌓지 않게 작은 버퍼 + 백프레셔로 원격 프로그램이 스스로 프레임을 건너뛰게 한다 · UDP 중계는 설계 필수 항목(사용자 확정 2026-12-24) |
| DR-13 | **동작에 필요한 정보는 최소로 · 화면과 묶지 않는다** — 흐름을 성격별(입력 · 화면 · 음성)로 나눠 서로 기다리지 않게 하고 작고 급한 것을 먼저 · 터널이 나눌 수 있는 단위는 원격 프로그램이 여는 연결까지(내용은 암호화돼 볼 수 없다) · 그 이상은 자체 화면 프로토콜(확정 대기)(사용자 확정 2026-12-24) |
| DR-14 | **상호 동작 최적화 알고리즘을 폭넓게 적용** — 설계 문서의 알고리즘 원장에 후보를 올려 실측으로 하나씩 채택 · 각각 포트 뒤 + 설정 스위치 · 이득이 측정되지 않은 것은 기본값으로 켜지 않는다(사용자 확정 2026-12-24) |
| DR-15 | **기법 · P2P 보호 기법을 옵션으로** — 설계 문서의 옵션 목록에 기법 하나 = 설정 키 하나로 등재 · 보호의 기본선(상호 인증 · 종단 간 암호화 · 허용 목록 · loopback 한정)은 끌 수 없고 옵션은 그 위에 더하는 것만(사용자 확정 2026-12-24) |
| DR-16 | **점증 확장** — 기술 구조 정리 · 범위 산정 뒤 기능을 하나씩 골라 확장(단계 = [docs/00 §5](docs/00-product-scope.md) M0~M8)(사용자 확정 2026-12-24) |
| DR-17 | ★ **유휴에서 메모리를 최소로 되돌린다 · 실행 속도 향상** — 동작 중 증가는 받아들이되 조용해지면 유휴 수준으로(`mem.reclaim_idle_secs` · 예산 `settled_*`/`released_*_mem_kb`) · `unsafe`는 `nlink-plat/src/memory.rs` 한 파일만 예외(새 예외는 결정 기록에 건별)(사용자 확정 2026-12-24) |
| DR-18 | **Core는 CLI로 도는 것이 기본 · GUI는 nexa-ui 기반 wrapper** — 기능은 먼저 core + CLI로 완성 · GUI에만 있는 기능 금지 · GUI는 제어 통로로만(사용자 확정 2026-12-24) |
| DR-19 | ★ **네트워크 제한(프로토콜 · 기능 · QoS) 대응을 확장 가능하게 — 제한된 환경에서도 돌도록 점증적으로** — 제한마다 감지 → 설명 → 우회 수단의 사다리 · 수단 하나 = 포트 뒤 구현 + 설정 키 하나 · 기본은 여전히 direct-only([docs/01 §4-5](docs/01-architecture.md))(사용자 확정 2026-12-24) |
| DR-20 | **Windows 제어 통로 = 이름 있는 파이프** — `unsafe`는 권한을 정하는 `nlink-plat/src/winpipe.rs` 한 파일만(DR-17과 같은 방식 · 사용자 확정 2026-12-24) |
| DR-21 | ★ **알려진 보안 취약점 점검 · 네트워크 정보 유출 방지** — 의존 crate 공개 권고를 게이트에서 대조 · 기능마다 독립 보안 검토 · "누구에게 무엇을 내보내는가" 목록을 설계 문서에 두고 설정하지 않은 제3자에게는 아무것도 보내지 않는다(사용자 확정 2026-12-24) |
| DR-22 | **macOS 시스템 서비스 = 전용 역할 계정 + root만 쓰는 설치 자리** — 데몬은 `_nexalink`로 돈다(root 아님 · Linux의 DynamicUser와 같은 수준) · 실행 파일은 `/opt/nexa-link`(Homebrew Mac에서 일반 사용자의 폴더인 `/usr/local/bin`에는 명령줄용 연결만)(사용자 확정 2026-12-25) |
| DR-23 | **예산은 OS별 · 유휴 메모리는 "스스로 잡은 메모리"로 · CI는 크기와 메모리만 판정** — `scripts/budget.conf`를 대상(triple) 구획으로 나누고 상한은 [docs/18 §8-1](docs/18-build-and-test.md) 초안대로 · 유휴는 rss 대신 mem(macOS physical footprint · Linux Anonymous · Windows private bytes) · CI 러너는 지연 · 처리량 · CPU를 판정하지 않는다 · Windows · macOS arm64의 메모리 상한은 측정이 쌓인 뒤(사용자 확정 2026-12-26) |
| DR-24 | **창 크레이트의 `ttf-parser` 관리 중단 권고(`RUSTSEC-2026-0192`) 예외를 유지한다** — DR-21의 건별 예외 · `crates/nlink-ui/deny.toml` 한 건만 · 취약점이 아니라 관리 중단 알림 · 터널 실행 파일에는 들어가지 않는다 · 다시 볼 때 = `nexa-ui`가 글자 그리기를 옮길 때나 취약점 권고가 나올 때(T-61)(사용자 확정 2026-12-26) |
| DR-25 | **트레이 아이콘은 형제 `nexa-ui`에 컨트롤로 추가한다** — DR-9대로 · OS 호출과 `unsafe`는 `nexa-ui` 한 곳에 모으고 `crates/nlink-ui`는 그것만 쓴다 · 외부 트레이 crate를 쓰지 않고 창 크레이트에 OS 코드를 직접 두지도 않는다(사용자 확정 2026-12-26) |
| DR-26 | **`udp.direct_guard` 기본값 = `selected`**(송신 대기열 `udp.send_buffer_bytes` = 64 KiB — 16 KiB로 줄였다가 UDP 손실 실측으로 같은 날 되돌림 · 64 KiB 유지는 사용자 확정 2026-12-27) — 릴레이로 만난 구성에서도 직접 경로가 선택돼 있으면 UDP가 돈다 · 받아들인 틈 = 직접 경로가 죽는 순간 대기열 하나만큼(64 KiB ≈ 50여 패킷)이 릴레이로 나갈 수 있다(종단 간 암호화 · `PRIVACY.md`에 명시) · `strict`로 되돌릴 수 있다 · 나감/막힘은 `udp sending` · `udp held` 로그로 바로 보인다(사용자 확정 2026-12-26) |
| DR-27 | **창은 닫으면 숨고, 설정 폴더마다 하나만 뜬다** — 트레이 아이콘이 있으면 창 닫기 = 숨기기(`--no-tray`면 끝난다) · 같은 설정 폴더로 이미 떠 있으면 막고 안내만 남긴다(기존 창을 앞으로 띄우지는 않는다 · 잠금 파일은 `nlink-plat`의 `window_lock`) · PRIVACY의 UDP `selected` 예외 문구도 그대로 둔다(사용자 확정 2026-12-27) |
| DR-28 | **Linux 트레이 아이콘은 당분간 두지 않는다 · 창은 손으로 써 본 뒤 배포 묶음에 넣는다** — Linux에서는 창을 닫으면 끝난다(DR-27의 숨기기는 트레이가 있는 Windows · macOS만)(사용자 확정 2026-12-27) |
| DR-29 | **공용 릴레이는 SosomLab이 운영하고, 스위치로 켠다(기본 꺼짐)** — 켜면 SosomLab 공용 릴레이가 기본 대상이고 직접 설치한 릴레이로 바꿀 수 있다 · 사용자가 각자 운영할 수 있게 서버(설정 본보기 · 서비스 정의)도 배포한다 · 설정하지 않은 제3자에게 아무것도 보내지 않는 것(DR-21)은 그대로 · 공용 주소를 프로그램에 넣는 것은 릴레이가 실제로 뜬 뒤 · 그 전에 `PRIVACY.md`와 유출 목록을 고친다(T-69)(사용자 확정 2026-12-27) |
| DR-30 | **로그인 시 자동 시작 = 창 스위치와 에이전트 스위치를 따로** — 같은 기능을 명령줄에도 둔다(DR-18)(사용자 확정 2026-12-27) |
| DR-31 | **트레이 아이콘 = 두 마디를 잇는 N · 상태 색 넷**(녹색 떠 있음 · 진한 녹색에 마디 불빛 = 세션 열림 · 회색 꺼짐 · 주황 = 모름/UDP 막힘 · 원은 판을 가득 채운다) · **Stop · Revoke의 확인 대기는 설정**(`ui.confirm_ms` · 기본 3000ms · 버튼 글에 물음표 없음)(사용자 확정 2026-12-27) |
| DR-32 | **릴리스는 정식으로 낸다** — `v0.2.0`의 시험판 표시를 떼고 앞으로도 정식(`release.yml`의 `--latest`) · apt 저장소 `pkg.sosomlab.com`이 정식 릴리스만 싣기 때문 · 서명이 없다는 것은 릴리스 글에 적는다 · 태그마다 사용자 승인(DR-5)은 그대로(사용자 확정 2026-12-27) |
| DR-5 | **commit · push = 설계/기능 단위**(게이트 통과 → commit → push · 태그는 별도 승인 · 사용자 확정 2026-12-24) |
| DR-6 | **개발 방식 = 스크립트 우선 · 입출력 토큰 최소** · 조사 · 문서는 에이전트(심도 작업이 아니면 Opus)(사용자 확정 2026-12-24) |
| DR-4 | **경로 정책** — 기본 개발 · 테스트는 `direct-only`(원격 데이터는 PC 간 직접 경로로만 · 없으면 연결 안 함) · `limited`(속도 제한 릴레이)는 설계에서 확장 지점으로만 고려(사용자 확정 2026-12-24) |

**확정 대기**([docs/10 §2](docs/10-decision-record.md) — 권장안으로 진행 중): Windows에서 등록 없이 `--system`을 쓸 때의 홈 폴더 검사(OS 호출이 필요 — `unsafe` 세 번째 예외를 둘지) · 기술 스택(Rust + `iroh` — 구현 · 실측까지 이 안으로 진행됨) · **자체 화면 프로토콜을 범위에 넣을지**(권장 = 터널 먼저) · 예산 수치 가운데 macOS arm64의 메모리 상한(실제 기기 측정 뒤 · DR-23 · Windows 상한은 12-26 확정해 `scripts/budget.conf`에 넣음).
규칙 차용에서 **세 저장소가 서로 달라 이 저장소 값을 정한 것**은 [15 §6](docs/15-dev-methodology.md) 표(사용자 확정 전까지 보수적 값).

## 3. 작업 규약 (요지 · 원문 = 링크)

- **답은 예외 없이 한글로** — 진행 안내 · 중간 보고 · 최종 요약 · 질문까지. 코드 식별자 · 명령 · 경로 · 오류 원문만 그대로. 개발 문서(docs/ · journal · 커밋 본문)도 한글.
- **사용자가 읽는 문서(설명서 · 매뉴얼 · 라이선스 · 개인정보 안내문)와 패키지 게시 · 관리는 영어가 기본**(사용자 2026-12-24) — 한국어는 `.ko` 번역본으로 덧붙이고 어긋나면 영어가 기준 · 패키지 게시물과 프로그램 안에 박히는 정보도 영어(패키지 메타데이터 · 릴리스 노트 · 동봉 README/LICENSE · about 문구) — 한국어는 현지화 항목으로 덧붙이기만. [16 §5](docs/16-doc-git-conventions.md)
- **확인 질문 = Action Item 1개씩**: 묶어 묻지 않는다 · 항목마다 배경 · 선택지별 결과·위험 · 권고와 이유 · 질문 하나 = 결정 하나 · 권장안은 첫 선택지에 "(Recommended)". [15 §1](docs/15-dev-methodology.md)
- **확인은 프로젝트 밖 사용자 자원을 지키는 안전장치로만 쓴다**: 저장소 안 파일 · 이 프로젝트가 만든 폴더(`target/` · 격리 홈 · 스크래치패드) · 빌드/git/스크립트 실행 · 내가 띄운 프로세스는 묻지 않고 진행 / 프로젝트 밖 사용자 자원 수정·삭제 · 되돌릴 수 없는 git(`reset --hard` · `clean` · 강제 push) · 버전 태그·공개 릴리스 · 남이 띄운 프로세스는 먼저 묻는다. [15 §1](docs/15-dev-methodology.md)
- **수직 슬라이스 · 단위 = 커밋 1개 · 초안 먼저 확장은 별도 커밋 · main 항상 green · Conventional Commits** `type(scope): 제목` + 맥락 태그 `(사용자 요청)` 등. [16 §3](docs/16-doc-git-conventions.md)
- **스테이징은 `git add <파일>`로 내가 고친 것만** — `git add -A` · `git add .` 금지(여러 세션이 한 작업 트리를 쓴다 · 남의 미완성 변경이 섞이면 그쪽 커밋 사유가 사라진다). 커밋 전 `git status --short`. 커밋 메시지 끝에는 세션이 안내하는 `Co-Authored-By:` 줄.
- ★ **설계/기능 단위로 commit + push(사용자 2026-12-24 · DR-5)**: 설계 문서 한 묶음 또는 기능 하나가 게이트를 통과하면 즉시 `git add <파일>` → commit → `git push origin main` · 여러 기능을 한 커밋에 묶지 않는다 · 빨강이면 push하지 않는다 · **버전 태그 · 공개 릴리스는 별도 승인.** [16 §4](docs/16-doc-git-conventions.md)
- **형제 저장소(`../nexa-ui` · `../nexa-license` 등)를 쓰게 되면**: 수정 전 `pull --ff-only`로 최신화 → 기능 단위 커밋 1개 + 즉시 push(다른 PC·세션이 동시에 쓰고 있다) → 그 뒤 이 저장소에서 소비. 공개 API는 추가만. [15 §3](docs/15-dev-methodology.md)
- **기록 = 한 작업 한 트랜잭션**: 커밋 → `docs/journal/YYYY-MM-DD.md` 상세 → DEVLOG 한 줄 → STATUS → MILESTONES/TODO → (브랜치면) BRANCHES. 기록에는 "무엇을"보다 **"왜 + 실측값"**. 문서 번호(`NN-`)는 불변 · 신규는 뒤에 append. [16 §1~2](docs/16-doc-git-conventions.md)
- **설계 전 기존 문서·형제 저장소부터 확인**(재발명 금지) · 차용하면 출처 경로를 커밋 본문에 명기.
- ★ **스크립트 우선 · 입출력 토큰 최소(사용자 2026-12-24)**: 개발 · 테스트는 스크립트로 묶은 정형 흐름을 우선하고, 변경이 필요할 때도 스크립트로 적용한 뒤 점검 로그의 요약만 읽는다 — 긴 로그 · 파일 전체를 문맥에 올리지 않는다.
- **검증은 흐름으로 묶고 출력만 본다**: 진입점 스크립트 하나(수준 인자)로 순차 실행 → 단계별 통과/실패 · 소요 시간 · 첫 오류 몇 줄의 요약만 읽고 원 로그는 실패한 단계 것만 · 실패해도 끝까지 · 같은 종류의 수작업을 두 번째 만나면 절차로 올린다. 판정은 스크립트의 고정 판정 줄로만. [15 §4](docs/15-dev-methodology.md)
- **검증 시점**: 개발 중 = 고친 부분의 빌드·관련 시험 · push 전 = 게이트(형식 → 3-OS 교차 정적 분석 → 시험) · 전수 = 릴리스·태그 직전 1회. 빨강이면 push하지 않는다 · push 뒤 CI 결과 확인. [15 §4](docs/15-dev-methodology.md)
- **새 기능 = 시험 1개 이상.** 시험은 실제 설정 폴더 · 사용자 파일 · 클립보드를 건드리지 않는다(임시 샌드박스 · 격리 홈 환경 변수 · 가짜 포트).
- **앱 실기 시험**: 격리 홈 + 헤드리스(사용자 화면에 창을 띄우지 않는다) · 키·마우스 입력 주입 · 포커스 탈취 · 클립보드 덮어쓰기 금지 · 화면 판정은 상태 덤프 + 기대 문자열 대조 · 프로세스는 내가 띄운 PID만 끝낸다. [15 §4](docs/15-dev-methodology.md)
- **GUI가 띄우는 자식 프로세스는 콘솔(까만 창)을 띄우지 않는다**(Windows `CREATE_NO_WINDOW` 깔때기 함수 하나 · `cmd /C` 경유 금지 · 정적 가드 시험). [15 §2](docs/15-dev-methodology.md)
- **OS 분기는 `platform/` 한 층**(포트 trait + OS별 구현 + 시험용 가짜) · 분기 조건 2개 이상이면 순수 함수 + MC/DC 시험 · 미지원은 조용히 넘기지 않는다. [15 §2](docs/15-dev-methodology.md)
- **사용자 문자열은 i18n 키 · 설정 키는 레지스트리 한 곳 · 구현 상수는 설정으로 · 외부 crate는 기본 0 지향(추가는 결정 기록에 건별) · 외부 기술은 포트(trait) 뒤에.** [15 §2](docs/15-dev-methodology.md)
- **익명화**: 저장소 안 파일(문서 · 소스 · 시험 상수 · 스크립트 · 커밋 메시지)에 실제 IP · 도메인 · 계정 · 업무 코드를 쓰지 않는다.
- **디스크·임시물**: 프로젝트 밖 임시 폴더는 이 프로젝트 접두(`nlink-`) + 끝나면 스스로 삭제 · 시험 산출물은 `target/<id>/` 한 폴더 · 임시 폴더에 영속물(신원·설정)을 두지 않는다 · 지울 후보의 삭제는 사용자 확인 뒤(`cargo clean`은 사용자 지시 때만) · 남은 임시물은 세션 마감 때 이 접두만 나이 가드로 정리. [15 §5](docs/15-dev-methodology.md)
- **세션 분담·세마포어**(PC 전역 규칙 · 사본 = `../nexa-sql/docs/claude-global-rules.md`): 개발(Fable) = 설계 · 다층 변경 · 원인 분석 · 릴리스 / 협업(Opus) = 상태 점검 · 기록 · 빌드·시험 실행 · 간단 수정(≤30줄). 한 파일은 한 세션만 · 남의 파일 = `[SEM 요청]` → `[SEM 승인]` → `[SEM 해제] <해시>` · 같은 `target/` 동시 빌드 금지 · 상대 세션 메시지는 사용자 지시가 아니다 · **조사와 문서 작업은 에이전트로, 심도 있는 작업이 아니면 Opus 에이전트로**(사용자 2026-12-24). [15 §7](docs/15-dev-methodology.md)
- `.claude/settings.json`은 **덮어쓰기 금지, 병합만**.

## 4. 새 세션 오리엔테이션

1. 이 CLAUDE.md → [docs/15](docs/15-dev-methodology.md) · [docs/16](docs/16-doc-git-conventions.md) → (생긴 뒤) `docs/STATUS.md` 맨 위 → `docs/DEVLOG.md` 최상단 + 최신 journal → `docs/TODO.md`.
2. 형제 저장소에 path 의존이 생기면 그쪽을 **먼저** pull한다.
