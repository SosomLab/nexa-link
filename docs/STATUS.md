# STATUS — 현황 한 장

> 현황의 원본(CLAUDE.md 현 단계는 여기를 가리킨다). 최신 위 · 같은 날 여러 건이면 "N차"로 쌓는다. 상세는 [journal](journal/), 요약은 [DEVLOG](DEVLOG.md), 결정은 [10](10-decision-record.md).

## ▶ 다음 세션 시작점(12-24 1차 · [journal 12-24](journal/2026-12-24.md))

- **지금 할 일** = 설계 문서 작성(00 제품·범위 → 01 아키텍처 → 18 빌드·테스트). 개발 범위 · 적용 기술 · 서비스 범위를 먼저 정리한다(사용자 지시) → 그 뒤 스캐폴딩 · 첫 push.
- 진행 중인 조사(④ `iroh`·대안 기술 · ⑤ 원격 프로토콜·OS 제약 · ⑥ 자동 진행 범위·권한 설정)의 도착분을 [journal 12-24 §3](journal/2026-12-24.md)에 반영한 뒤 설계에 쓴다.
- 확정 대기 2건(기술 스택 · 0단계 시제품)은 Action Item 1개씩 사용자에게 묻는다([15 §1](15-dev-methodology.md)).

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
