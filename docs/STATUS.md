# STATUS — 현황 한 장

> 현황의 원본(CLAUDE.md 현 단계는 여기를 가리킨다). 최신 위 · 같은 날 여러 건이면 "N차"로 쌓는다. 상세는 [journal](journal/), 요약은 [DEVLOG](DEVLOG.md), 결정은 [10](10-decision-record.md).

## ▶ 다음 세션 시작점(12-27 · 최신 = [journal 12-27](journal/2026-12-27.md) §6~§9 창의 새 기능과 결정 DR-27~DR-31 · [journal 12-26](journal/2026-12-26.md) = OS별 예산 확정과 CI 판정 · Windows 힙 반납 · UI 첫 조각 · 앞 기록 [journal 12-24](journal/2026-12-24.md) · 새벽 묶음 요약 = §70 · 최신 = §71 `proxy` 원인 안내 · §72 포터블(Intel Mac 포함) · §73 실행 파일의 빌드 경로 제거 · §74 `net.external_addr` · §75 양쪽 원인 안내 · §76 릴레이 실제 기동 · §77 경로 MTU · §78 `net.relay_quic_port` · §79 실행 파일 둘의 릴레이 시험을 게이트에 · §80 Linux 첫 측정 · §81 유휴 반납이 Apple Silicon에서 듣지 않음 · §82 그 원인 실험 둘 · §83 Linux 크기는 그대로 · 반납 탐침 · §84 러너에서는 탐침도 줄지 않음 · §85 Windows 측정과 다섯 환경 표 · §86 Windows 반납의 실제 효과와 OS별 예산 초안)

**12-25 한 장 그림**
- **끝난 것**: 보안 검토 지적 처리 — 높음 H-1 · H-2 / 중간 M-1(등록 명령 쪽) · M-3 · M-4 · M-5 · M-2는 문서화 / 낮음 L-1~L-8(L-1의 읽기 쪽 등은 까닭을 적고 고치지 않음 · L-6은 라이브러리 한계라 문서화) · macOS 서비스는 root가 아니라 전용 계정(DR-22 · macOS CI에서 설치 확인) · Windows ARM64 실험 작업(CI에서 빌드 · 시험 · 설치 성공) · 포터블(설치 없이 실행 파일 + 옆 폴더 · 3-OS 묶음 · T-50 · CI에서 묶음 실행 확인) · 직접 경로를 못 뚫었을 때의 원인 안내가 `connect` · `proxy` · `expose` 모두에(T-43) · 개발 · 협업 두 세션 분담([15 §7](15-dev-methodology.md)).
- **UI(M8 시작 · 12-26)**: 에이전트의 상태를 보여 주고 끝내기 · 허용 거두기 버튼이 있는 창 `nexa-link-ui`(`76129d6` · `00ad3f3` · 작업 공간 밖 `crates/nlink-ui` · 3-OS CI에서 빌드와 시험 통과(`76129d6`)) — CI 러너에서 창을 띄워 **세 OS 모두 그려진 모습을 봤다**("not running" 화면 · `0f025fc`) · 떠 있는 에이전트의 화면과 버튼도 세 OS에서 봤다(`1f652cb` · [journal 12-26 §12](journal/2026-12-26.md)) · 창보다 긴 내용은 휠로 굴린다(`58230a3`) · 검토 의견은 모두 닫혔다(`08550e7` · [journal 12-26 §8](journal/2026-12-26.md)) · 트레이 아이콘을 넣었다(Windows · macOS · `3f55adb` · macOS 러너의 그림에서 메뉴 막대의 점을 확인 · Windows 러너는 셸이 받아들인 것까지 · [journal 12-26 §20](journal/2026-12-26.md)) · **12-27 사용자가 실제 화면에서 써 본 것으로 보인다**(버튼 의견으로 추정 · Intel Mac) → Stop · Revoke는 3초 안에 다시 눌러야 하는 타임아웃 버튼(`6ee91e1`) · 꺼진 에이전트를 띄우는 Start(`405ae6a` · `9454d12`) · 창의 설정 파일 `ui.conf`(지금은 확인 대기 시간만 · `4ac6790`) · 트레이 아이콘은 두 마디를 잇는 N(`b5b6be9` · 실제 메뉴 막대에서는 미확인) · 글은 영어와 한국어(`6a55f7a` · 한국어 화면은 아직 눈으로 못 봄) · 테마 · 설정 화면 · 로그인할 때 자동 시작(창과 에이전트 따로 · 명령줄 `autostart --enable`)도 넣었다(실제 로그인으로는 미확인 · T-68 · [journal 12-27 §14 · §15](journal/2026-12-27.md)) · 이 묶음까지 full 게이트 통과(`c008b77` · 첫 릴리스 준비를 더한 `619b3a3` · 자동 시작까지 더한 `bd94b71` · 그 뒤의 `e2b4e6b` · `9c831ce` · `0aeb61d` · `711cab2`도 통과 · CI 아홉 작업은 `c9f428f`에서 모두 통과).
- **첫 공개 릴리스(12-27)**: 시험판 `v0.1.0`(`c50eaae`) — 3-OS 설치본과 포터블 일곱 개 · 서명 없음 · 창은 빠짐 · 해시와 제3자 고지 확인 · 다른 PC에 설치해 본 적은 아직 없다(T-70 · [journal 12-27 §13](journal/2026-12-27.md)).
- ★ **릴레이로 만나는 접속의 결함을 고쳤다**(12-26 · `e7f1fc1` · T-57): 그 전 판은 릴레이로 상대를 찾은 `proxy` · `connect`가 직접 경로까지 간 뒤 서비스를 열지 못하고 멈췄다(`--addr`로 바로 붙는 접속은 정상) · 이제 이 PC의 loopback 릴레이에서 정상. **알려진 한계**(T-58): 같은 홈으로 `connect` · `proxy`를 켜 둔 동안에는 다른 기기가 그 PC의 `expose`를 릴레이로 새로 찾지 못한다 — 경고만 낸다([journal 12-26 §13](journal/2026-12-26.md)). 고정한 직접 경로가 중간에 닫히면 멈출 수 있던 틈도 막았다(T-59 · `d8c2470` · 틈을 벌린 비교에서 54/54 멈춤 → 0/58 · [§15](journal/2026-12-26.md)). 릴레이 시험은 CI에 없어 이 PC의 게이트로만 확인한다.
- **미확인**: 서로 다른 NAT 뒤 2대 · 실제 원격 프로그램(R-1~R-8) · 재부팅 뒤 로그인 전 접속 · macOS 서비스의 실제 LAN 접속과 앞 판에서 올리기 · Windows ARM64 실제 기기 · 실제 Apple Silicon Mac에서 유휴 메모리 반납이 듣는지(T-54 · R-9) · 포터블을 실제 USB와 빌린 PC에서 쓰기.
- **남은 것**(사용자 결정 없이 할 수 있는 것): 같은 신원 두 접속의 근본 해결(T-58 · T-34의 나머지와 한 묶음 · 설계 때 지킬 것은 [journal 12-26 §13](journal/2026-12-26.md)) · 서버를 거치지 않는 우회 수단의 나머지(T-44 · `net.external_addr` · `net.relay_quic_port`는 됨 · 실제 공유기로는 미확인) · 서비스를 열지 못한 연결 닫기(T-47 · 우선순위 낮춤).
- **사용자 결정 대기**: 창의 클립보드 읽기 · Windows 작업 표시줄 교착 우회 · Windows 홈 검사 · 진짜 Windows 서비스의 `unsafe` 예외 · 불안정 진단 API 예외 · 기술 스택 · 자체 화면 프로토콜 · 공용 릴레이의 접근 제한과 서버 로그 보관 기간(지금은 누구나 쓸 수 있다 · 켜는 스위치 `net.public_relay`는 토큰을 보내지 않으므로 스위치를 릴리스하면 토큰으로 닫아 둘 수 없다 · T-69) · 서명과 태그 정책([10 §2](10-decision-record.md) · [TODO](TODO.md)).

**자세히**

- **지금 되는 것**(전부 시험 · 실행 파일로 확인): `expose` ↔ `connect`로 TCP 서비스(rdp · vnc · ssh · tcp:N)와 UDP 흐름(rdp · vnc · udp:N) 터널 · `proxy`로 실제 `ssh`가 ProxyCommand 접속 · 허용 목록(`allow [--for 2h]` · `revoke` · `allowed`) — 실행 중인 `expose`에 바로 반영 · 회수 · 만료되면 열린 세션도 5초 안에 끊김 · 설정 파일(`config` · 키 33개) · 도우미(`ssh-config` · `--rdp-file` · `autostart` · `relay-id`) · `status`(떠 있는 `expose`의 열린 세션 · 릴레이 상태) · `stop`(정상 종료) · `doctor`(이쪽 망 점검) · `connect` 실패 때 까닭 한 줄(`cause:`) · 한 홈에 에이전트 하나(`agent.lock` · 3-OS) · direct-only 강제 · 끊긴 터널 자동 재연결(로컬 포트 유지).
- **시스템 서비스**(12-24 저녁 · T-33 첫 조각): `autostart --system`이 부팅 때 `expose`를 띄우는 정의를 출력(Linux = systemd 시스템 유닛 · 권한 없는 계정 + 샌드박스 / macOS = LaunchDaemon · 전용 역할 계정 `_nexalink`(DR-22 · CI 러너에서 설치 · 기동 확인) / Windows = 부팅 작업 · SYSTEM + 방화벽 규칙) · 기기 공용 폴더는 `--system`(`sudo nexa-link --system allow …`). **세 OS 모두 CI 러너에 실제 등록해 확인**(`scripts/system-service-{linux,macos,windows}.sh` · 터널 왕복까지 · [journal §46~§47](journal/2026-12-24.md)) — 확인하지 못한 것은 재부팅 뒤 로그인 전 접속(러너는 재부팅 불가).
- **제어 통로**(T-34 · T-46): 읽기 `status` · `stop`에 쓰기 요청 `allow` · `revoke` · `allowed`를 더했다 — 명령줄은 에이전트가 떠 있으면 통로로, 없으면 파일을 직접 고친다([journal §55](journal/2026-12-24.md)). Windows는 이름 있는 파이프(DR-20 · 권한 = 시스템 · 관리자 · 만든 계정 · [journal §56](journal/2026-12-24.md)) — CI의 Windows 작업에서 시험 통과 · **다른 일반 사용자가 실제로 거절되는지는 미확인**(계정 둘 필요).
- **망 진단**(T-43 · DR-19 0단): `doctor` · `cause:` 줄은 안정 API만 쓴다 — UDP가 나가는지와 NAT 유형은 **재지 않고** 그렇다고 적는다([journal §53~§54](journal/2026-12-24.md)). 직접 경로를 못 뚫으면 어느 쪽이 먼저 포기하든 양쪽에 `cause:` 줄이 나온다(실제 실행 파일 44/44 · 한 PC · [§75](journal/2026-12-24.md)).
- **보안**(DR-21 · 12-25 독립 검토 = 높음 2 · 중간 5 · 낮음 8 · 소스 읽기 기준 · [journal §57~§70](journal/2026-12-24.md)):
  - 고침 — 인증 없는 패킷으로 `expose`가 끝나던 것(H-1) · 허용되지 않은 기기의 자원 상한(스트림 · 수신 창 · 연결 수 = 기기당 16 · 모르는 기기 합계 4 · H-2) · 공용 DNS 폴백 차단(M-3) · Windows 공용 폴더 선점(M-1)과 임시 폴더의 등록 스크립트(M-5) · 로그 속도 제한(M-4) · 평문 릴레이는 loopback만(L-7) · `ssh-config`의 인용(L-3) · Windows 통로의 답을 받은 뒤 생존 재확인(L-2) · 허용 목록 수정 잠금(L-5) · 홈 폴더 파일의 권한 검사(L-4 · 유닉스) · 잠금 파일 자리에 심어 둔 것 · 소유권은 연 파일로만(L-1) · macOS 데몬을 root에서 전용 계정으로(L-8).
  - 남음 — 등록 없이 `--system`을 쓸 때의 폴더 검사(`unsafe` 예외 결정 필요) · 서비스를 한 번도 열지 못한 연결 닫기(H-2 · 우선순위 낮춤) · 홈 폴더 권한 검사의 Windows 쪽 · 인터페이스 주소 노출(M-2)은 라이브러리 한계라 문서로만 안내([01 §7-4](01-architecture.md)).
  - 의존 crate 공개 권고 대조 = 게이트 full의 `advisories`(12-24 첫 결과 취약점 0건) · 개인정보 안내문 = [PRIVACY.md](../PRIVACY.md)(영어 원본 · [한국어](../PRIVACY.ko.md)).
- **보호 옵션**(DR-15 · 전부 기본 끔 · 기본선 위에 더하는 것만): 인증 전 무응답 `acl.silent_deny` · 기한부 허가 `allow --for` · 감사 기록 파일 `audit.file` · 릴레이 접근 토큰 `net.relay_token` · 안전번호 대조 `verify`도 구현. 접속 시간대 제한 `acl.hours`도 구현 · 남은 것 = 리스너 접근 제한(OS별) · 접속 승인(UI).
- **릴레이**: 운영 문서 = [19](19-relay-operations.md)(실제 서버에서 기동 확인 12-27 · §7 체크리스트) · 붙으면 `relay ready <url>` · 거절 · 10초 미연결은 경고. 토큰 접근 제어는 이 PC의 시험용 릴레이로만 봤다.
- **실측**(loopback · [18 §7](18-build-and-test.md)): 릴리스 4.11 MB(4,113,760바이트 · 12-25 · 예산 4.5 MB) · 유휴 RSS 3.7 MB · 부하 뒤 11.5 MB(RSS · 12-24) — **조용해지면 실제 점유 1.7 MB로 되돌아온다**(유휴 1.2 MB · 부하 직후 8.0 MB(수신 창 상한을 넣기 전 10.6) · `mem.reclaim_idle_secs` · DR-17 · macOS 실측 · Intel · Linux도 CI 러너에서 3.3 → 1.8 MB로 되돌아온다 · **Apple Silicon CI 러너는 5.0~5.8 MB 그대로** — 제품과 무관한 탐침도 줄지 않아 우리 코드 탓은 아니다 · 실제 기기는 미확인(T-54 · R-9 · [journal §84](journal/2026-12-24.md)) · Windows도 CI 러너에서 쟀다: 유휴 2.7~3.0 MB(private bytes) · 조용해지면 다섯 번 모두 3.0~3.1 MB로 줄었다(`620b08f` 뒤 · 끄면 3.8~4.7 MB 그대로 · [12-26 §7](journal/2026-12-26.md)) · 다섯 환경 표 = [journal §85](journal/2026-12-24.md)) · 더해진 왕복 지연 p50 약 170µs(20 Mbps 부하 중에도 같음 · 포화 전송 중 2~5ms) · 처리량 약 450 Mbps · 릴레이 구성에서 전송 중 릴레이 경유 0~4.3 KB(탐침 추정 · 세션 데이터 아님) — 예산 게이트(`scripts/budget.conf`)가 지킨다.
- **망 흉내 실측**(왕복 50ms · 50 Mbps · `scripts/netem.sh`): 처리량 35 Mbps · 대량 전송 중 작은 왕복 초과분 +1.5ms(기본 BBR — CUBIC이면 46 Mbps · +38ms) · 손실에 민감하다: 0.1% 23 · 0.3% 9 · 1% 4~5 Mbps(원인 = 전송의 BBRv3 고정 문턱 · 설정으로 못 푼다 · A-18 미채택 · [journal §31](journal/2026-12-24.md)).
- **남은 한계**: **릴레이 구성**에서 같은 기기의 둘째 접속(또는 갑자기 죽은 뒤의 재접속)은 UDP가 20~30초 막혔다가 풀린다 — 그동안 RDP · 화면 공유는 TCP로 돈다. 조용한 TCP가 45초에 끊기던 것은 고쳤다(`c8384ba` · 접속을 받는 PC가 새 판이어야 한다 · T-64 · [journal 12-26 §24](journal/2026-12-26.md)). 릴레이 없는 구성에는 없다(`5726922`).
- **가장 큰 미해결** = ① 서로 다른 NAT 뒤 2대 실측(R-1~R-8 · 실제 릴레이 서버는 12-27에 띄워 같은 PC의 프로그램 둘이 만나는 것까지 확인 — T-69) — 코드로 더 줄일 수 없는 불확실성이 여기 몰려 있다 ② 시스템 서비스의 재부팅 뒤 로그인 전 접속 확인(실제 PC 필요 · 등록과 기동은 3-OS CI로 확인).
- **구조**: `nlink-core` · `nlink-agent` · `nlink-iroh` · **`nlink-plat`**(12-24 분리 — OS 결합: 홈 폴더 · 권한 · 제어 통로 · 신호 · 자동 시작) · `nexa-link`(bin). **OS 분기는 `nlink-plat`에만 둔다** — 게이트가 Windows · Linux 대상으로 교차 분석하는 범위가 거기까지다([journal §38~§39](journal/2026-12-24.md)).
- **설치본**(T-40 · 첫 조각): `.deb` · `.pkg` · zip + `install.cmd` — 설치하면 시스템 서비스가 등록 · 기동된다. 3-OS 모두 CI 러너에 실제 설치해 확인(Linux · Windows `9a4e02a` · macOS `066cefa`) · 서명 없음. macOS 자리는 `/opt/nexa-link`로 옮겼다(`275864d` · CI 러너에서 설치 · 기동 확인). 포터블 묶음(`tar.gz` · Windows `zip`)은 설치본과 따로 만든다([journal §72](journal/2026-12-24.md)).
- **다음 후보**([TODO](TODO.md)): 서버를 거치지 않는 우회 수단의 나머지(T-44) → 실제 PC에서 재부팅 뒤 접속 확인(R-2와 함께) → GUI의 다음 조각(T-41 — 창을 띄워 확인 · 배포 묶음 · 허용 더하기 · 트레이를 실제 화면에서 확인) → 손실 복구(실제 망 실측 뒤).
- **CI**(작업별 결론으로 본다): 3-OS + Windows ARM64(실험)가 모두 초록인 최신 커밋 = `4712a55` · 커밋별 표 = [journal §70](journal/2026-12-24.md). macOS 러너는 자주 배정받지 못해 취소된다 — 취소된 커밋은 뒤 커밋의 성공이 대신한다. 심어 둔 Windows 공용 폴더가 치워지는 것은 `3616722` 로그 원문으로 확인(`nexa-link.untrusted-…`).
- 확정 대기(기술 스택 · 자체 화면 프로토콜)는 [10 §2](10-decision-record.md) — 권장안으로 진행 중([15 §9](15-dev-methodology.md)). 권한 설정 제안본은 사용자 적용 대기.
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
