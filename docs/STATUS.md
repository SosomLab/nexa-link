# STATUS — 현황 한 장

> 현황의 원본(CLAUDE.md 현 단계는 여기를 가리킨다). 최신 위 · 같은 날 여러 건이면 "N차"로 쌓는다. 상세는 [journal](journal/), 요약은 [DEVLOG](DEVLOG.md), 결정은 [10](10-decision-record.md).

## ▶ 다음 세션 시작점(12-24 3차 · [journal 12-24](journal/2026-12-24.md))

- **끝난 것** = M0 스캐폴딩 커밋 · push(`dfe1e54`) · M1 core 도메인 다섯 모듈(`81f679a`~`657842c` · 시험 28개 · gate quick 통과) · M2 첫 조각 전송 포트 trait(`82d1cfb` · [TODO](TODO.md) T-13).
- **지금 할 일** = M2 — T-14 `nlink-iroh` 어댑터 → T-15 TCP 중계기(+ 시험용 가짜 전송) → T-16 `expose` · `connect` → T-17 한 PC 두 에이전트 왕복 시험 → T-18 릴레이 경유 0 확인 → T-19 첫 크기 · 메모리 실측(R-6). 기능 하나 = 게이트 통과 + 시험 + commit · push(DR-5 · DR-16).
- **확인 남음** = CI 3-OS green(T-07 · 12-24 01:15 기준 대기열).
- 선행 솔루션 조사(docs/03)가 도착하면 [01 §8](01-architecture.md) 알고리즘 원장에 후보를 더한다.
- 확정 대기(기술 스택 · 0단계 시제품 · 자체 화면 프로토콜)는 [10 §2](10-decision-record.md) — 답이 없는 동안은 권장안으로 진행한다([15 §9](15-dev-methodology.md)). 권한 설정 제안본은 사용자 적용 대기.
- 커밋 제목의 T 번호: 초기 여섯 커밋은 임시 번호 · 정본은 TODO 표([TODO](TODO.md) M0 머리 주석).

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
