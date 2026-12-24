# STATUS — 현황 한 장

> 현황의 원본(CLAUDE.md 현 단계는 여기를 가리킨다). 최신 위 · 같은 날 여러 건이면 "N차"로 쌓는다. 상세는 [journal](journal/), 요약은 [DEVLOG](DEVLOG.md), 결정은 [10](10-decision-record.md).

## ▶ 다음 세션 시작점(12-24 저녁 · [journal 12-24 §23~§46](journal/2026-12-24.md) · 최신 구간 = §46~§47 시스템 서비스)

- **지금 되는 것**(전부 시험 · 실행 파일로 확인): `expose` ↔ `connect`로 TCP 서비스(rdp · vnc · ssh · tcp:N)와 UDP 흐름(rdp · vnc · udp:N) 터널 · `proxy`로 실제 `ssh`가 ProxyCommand 접속 · 허용 목록(`allow [--for 2h]` · `revoke` · `allowed`) — 실행 중인 `expose`에 바로 반영 · 회수 · 만료되면 열린 세션도 5초 안에 끊김 · 설정 파일(`config` · 키 25개) · 도우미(`ssh-config` · `--rdp-file` · `autostart` · `relay-id`) · `status`(떠 있는 `expose`의 열린 세션 · 릴레이 상태) · `stop`(정상 종료 — 둘 다 macOS · Linux) · 한 홈에 에이전트 하나(`agent.lock` · 3-OS) · direct-only 강제 · 끊긴 터널 자동 재연결(로컬 포트 유지).
- **시스템 서비스**(12-24 저녁 · T-33 첫 조각): `autostart --system`이 부팅 때 `expose`를 띄우는 정의를 출력(Linux = systemd 시스템 유닛 · 권한 없는 계정 + 샌드박스 / macOS = LaunchDaemon · root / Windows = 부팅 작업 · SYSTEM + 방화벽 규칙) · 기기 공용 폴더는 `--system`(`sudo nexa-link --system allow …`). **세 OS 모두 CI 러너에 실제 등록해 확인**(`scripts/system-service-{linux,macos,windows}.sh` · 터널 왕복까지 · [journal §46~§47](journal/2026-12-24.md)) — 확인하지 못한 것은 재부팅 뒤 로그인 전 접속(러너는 재부팅 불가).
- **보호 옵션**(DR-15 · 전부 기본 끔 · 기본선 위에 더하는 것만): 인증 전 무응답 `acl.silent_deny` · 기한부 허가 `allow --for` · 감사 기록 파일 `audit.file` · 릴레이 접근 토큰 `net.relay_token` · 안전번호 대조 `verify`도 구현. 접속 시간대 제한 `acl.hours`도 구현 · 남은 것 = 리스너 접근 제한(OS별) · 접속 승인(UI).
- **릴레이**: 운영 문서 = [19](19-relay-operations.md)(실제 기동은 **미확인** · §7 체크리스트) · 붙으면 `relay ready <url>` · 거절 · 10초 미연결은 경고. 시험은 이 PC의 시험용 릴레이(토큰 접근 제어 포함)로만 했다.
- **실측**(loopback · [18 §7](18-build-and-test.md)): 릴리스 4.08 MB(4,076,312바이트 · 예산 4.5 MB) · 유휴 RSS 3.7 MB · 부하 뒤 11.5 MB(RSS) — **조용해지면 실제 점유 1.7 MB로 되돌아온다**(유휴 1.2 MB · 부하 직후 10.6 MB · `mem.reclaim_idle_secs` · DR-17 · macOS 실측) · 더해진 왕복 지연 p50 약 170µs(20 Mbps 부하 중에도 같음 · 포화 전송 중 2~5ms) · 처리량 약 450 Mbps · 릴레이 구성에서 전송 중 릴레이 경유 0~4.3 KB(탐침 추정 · 세션 데이터 아님) — 예산 게이트(`scripts/budget.conf`)가 지킨다.
- **망 흉내 실측**(왕복 50ms · 50 Mbps · `scripts/netem.sh`): 처리량 35 Mbps · 대량 전송 중 작은 왕복 초과분 +1.5ms(기본 BBR — CUBIC이면 46 Mbps · +38ms) · 손실에 민감하다: 0.1% 23 · 0.3% 9 · 1% 4~5 Mbps(원인 = 전송의 BBRv3 고정 문턱 · 설정으로 못 푼다 · A-18 미채택 · [journal §31](journal/2026-12-24.md)).
- **가장 큰 미해결** = ① 실제 릴레이 서버(운영 주체 · 주소 · 공인 인증서)와 서로 다른 NAT 뒤 2대 실측(R-1~R-8) — 코드로 더 줄일 수 없는 불확실성이 여기 몰려 있다 ② **사용자 결정 대기** — 릴레이 구성에서 UDP를 살릴지(`udp.direct_guard` 기본 `strict` → `selected` · [10 §2](10-decision-record.md)) ③ 시스템 서비스의 재부팅 뒤 로그인 전 접속 확인(실제 PC 필요 · 등록과 기동은 3-OS CI로 확인) · Windows 제어 통로(T-34 — 이름 있는 파이프의 권한을 `unsafe` 없이 정할 수 없어 설계 결정 필요).
- **구조**: `nlink-core` · `nlink-agent` · `nlink-iroh` · **`nlink-plat`**(12-24 분리 — OS 결합: 홈 폴더 · 권한 · 제어 통로 · 신호 · 자동 시작) · `nexa-link`(bin). **OS 분기는 `nlink-plat`에만 둔다** — 게이트가 Windows · Linux 대상으로 교차 분석하는 범위가 거기까지다([journal §38~§39](journal/2026-12-24.md)).
- **설치본**(T-40 · 첫 조각): `.deb` · `.pkg` · zip + `install.cmd` — 설치하면 시스템 서비스가 등록 · 기동된다. 3-OS 모두 CI 러너에 실제 설치해 확인(Linux · Windows `9a4e02a` · macOS `066cefa`) · 서명 없음.
- **다음 후보**([TODO](TODO.md)): 네트워크 제한 대응 0단 — 감지 · 설명(T-43 · DR-19) → GUI의 전제를 CLI로(T-46 · DR-18) → 실제 PC에서 재부팅 뒤 접속 확인(R-2와 함께) → 제어 통로의 Windows 이름 있는 파이프(권한을 `unsafe` 없이 정할 수 없어 설계 결정 필요 — [journal §45](journal/2026-12-24.md)) → 손실 복구(실제 망 실측 뒤).
- **확인 남음**: CI는 **작업별 결론**으로 본다(12-24 새벽 Windows가 네 커밋 동안 빨강이었다 — `1b6d1ae`에서 3-OS 초록 복구 · macOS 러너는 대기/취소가 잦다) · systemd 유닛 · `schtasks` 줄의 실제 등록(문법만 확인).
- 확정 대기(기술 스택 · 자체 화면 프로토콜 · 예산 수치)는 [10 §2](10-decision-record.md) — 권장안으로 진행 중([15 §9](15-dev-methodology.md)). 권한 설정 제안본은 사용자 적용 대기.
- 커밋 제목의 T 번호: 초기 여섯 커밋은 임시 번호 · 정본은 TODO 표.

## 12-24 2차 — 설계 문서 00 · 01 · 결정 DR-13~16 · M0 스캐폴딩

- **설계 문서**: [00 제품·범위](00-product-scope.md)(서비스 범위 · 한계 · 범위 밖 · M0~M8 · 품질 예산 제안 · 실측 필요 R-1~R-8) · [01 아키텍처](01-architecture.md)(core · wrapper · UI 크레이트 · 경로 정책 · 데이터 경로 · 보안 모델 · 알고리즘 원장). 이유 = [journal §5](journal/2026-12-24.md).
- **결정 DR-13~16** 확정(DR-13 최소 정보 · 화면과 묶지 않음 · DR-14 알고리즘 원장 · DR-15 기법 · 보호 기법을 옵션으로 · DR-16 점증 확장 — 원문 = [10](10-decision-record.md)).
- **기술 스택**: 권장안(전송 = `iroh` · 포트 뒤 별도 어댑터 크레이트)으로 진행 · **사용자 확정 대기**([10 §2](10-decision-record.md)).
- **M0 스캐폴딩**: 작업공간 · `scripts/gate.sh` · `scripts/tmp-clean.sh` · CI 파일 · 기록 문서([MILESTONES](MILESTONES.md) · [TODO](TODO.md) · [18](18-build-and-test.md)) — **gate quick 6단계 PASS**(fmt · 호스트/Windows/Linux clippy · test · smoke) · 첫 실행의 교차 clippy 실패는 rustup `PATH` 처방으로 해결 → [journal §6](journal/2026-12-24.md). 이 기록 시점 미커밋 · CI 미실행.
- **조사**: 완료 3건 추가(④ 전송 기술 · ⑤ 원격 프로그램 · OS 제약 · ⑥ 자동 진행 규칙) · ⑦ 선행 솔루션 조사(docs/03) 진행 중 → [journal §3](journal/2026-12-24.md).
- **사용자 적용 대기**: 권한 설정 제안본(스크래치패드 `nlink-settings.proposed.json`) — [15 §9-3](15-dev-methodology.md) 절차대로 사용자가 복사 · 확인한다(세션은 자기 권한 파일을 고칠 수 없다).

## 12-24 1차 — 저장소 초기화 · 규칙 차용 · 제품 정의 · 결정 DR-1~12

- **저장소**: `SosomLab/nexa-link` · 커밋 0(이 기록 시점) · 브랜치 main.
- **규칙 차용**: `nexa-sql` · `nexa-dir3` · `nexa-beep`의 공통분 → `CLAUDE.md` · [15](15-dev-methodology.md) · [16](16-doc-git-conventions.md). 제품 고유 규칙은 뺌 · 세 저장소가 다른 값은 [15 §6](15-dev-methodology.md) · 원천 대조 검토 지적을 같은 날 반영 → [journal §1](journal/2026-12-24.md).
- **제품 정의**(DR-1): 포트포워딩·VPN 없이 RDP · 화면 공유 · SSH · PowerShell을 내 PC에 직접 연결하는 P2P 터널 · 3-OS · 양쪽 PC 에이전트 + localhost 접속.
- **라이선스**(DR-2): PolyForm Noncommercial 1.0.0 — `LICENSE.md` · `LICENSE.ko.md`(nexa-sql 사본 · 제품명·저장소 주소만 바꿈).
- **결정 DR-1~12** 확정(DR-8 core·wrapper·UI 분리 · DR-9 UI는 nexa-ui · DR-10 원격 세션 속도 기본 · DR-11 전송·압축 최적화 · DR-12 밀리면 최신 우선)(사용자 원문 = [10](10-decision-record.md) · 시간순 원장 = [journal §2](journal/2026-12-24.md)).
- **지금 걸려 있는 것**: 설계 문서 작성 중 → 스캐폴딩 → `direct-only` 기능 개발(DR-4).
- **확정 대기**: 기술 스택(Rust + `iroh` 제안 · 미확정) · 0단계 시제품 착수([10 §2](10-decision-record.md)).
- **조사 위임 6건**: 완료 3 · 진행 중 3 → [journal §3](journal/2026-12-24.md).
- **로컬 환경(실측)**: macOS(x86_64) · rustc/cargo 1.100.1 · 교차 타깃 설치됨 · `gh` 인증됨.
