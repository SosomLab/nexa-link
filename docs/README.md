# docs — 문서 홈

> 색인. 추천 읽기 순서 + 전 문서 표 + 문서 번호 배정. 문서 번호(`NN-`)는 불변 · 신규는 뒤에 append([16 §2](16-doc-git-conventions.md) 규칙 8). "예정" 문서는 아직 없다 — 만들면 이 표에서 링크로 바꾼다.

추천 읽기 순서: [../CLAUDE.md](../CLAUDE.md) → [STATUS](STATUS.md) → [10 결정 기록](10-decision-record.md) → [15 개발 방법론](15-dev-methodology.md) → [16 문서·git 규약](16-doc-git-conventions.md) → [DEVLOG](DEVLOG.md) 최상단 + 최신 [journal](journal/) → (생기면) 00 제품·범위 → 01 아키텍처 → 18 빌드·테스트 → TODO.

## 전 문서

| 층 | 문서 | 상태 |
| --- | --- | --- |
| 진입 | [../CLAUDE.md](../CLAUDE.md) — 이식용 프로젝트 메모리(정체성 · DR 요약 · 규약 요지) | 있음 |
| 현황 | [STATUS](STATUS.md) — 현황 한 장(최신 위) | 있음 |
| | MILESTONES — 기능·목표 현황 | 예정 |
| | TODO — 순차 백로그 | 예정 |
| 경과 | [DEVLOG](DEVLOG.md) — 날짜별 요약(역순) | 있음 |
| | [journal/](journal/) — 날짜별 상세(기록 원본 · 역순) | 있음 |
| | [BRANCHES](BRANCHES.md) — 브랜치 이력(역순) | 있음 |
| 지식 — 제품·설계 | 00 제품·범위 — 개발 범위 · 서비스 범위 · 적용 기술 | 예정 |
| | 01 아키텍처 — 에이전트 구성 · 크레이트 경계 · 경로 정책(direct-only · limited 확장 지점) | 예정 |
| 지식 — 규약 | [10 결정 기록](10-decision-record.md) — DR 표 + 확정 대기 | 있음 |
| | [15 개발 방법론](15-dev-methodology.md) — 개발 방법론·작업 규칙 | 있음 |
| | [16 문서·git 규약](16-doc-git-conventions.md) — 문서 체계 · 커밋/푸시 | 있음 |
| | 18 빌드·테스트 — 빌드·테스트·점검 하네스 SSOT | 예정 |
| 저장소 첫 화면 | [../README.md](../README.md)(영어 원본) · [../README.ko.md](../README.ko.md)(한국어) | 있음 |
| 라이선스 | [../LICENSE.md](../LICENSE.md)(영문 정본) · [../LICENSE.ko.md](../LICENSE.ko.md)(비공식 한글본) | 있음 |

## 문서 번호 배정

번호는 한 번 정하면 바꾸지 않는다. 비어 있는 번호는 뒤에 append할 때 쓴다(재번호 금지).

| 번호 | 주제 | 상태 |
| --- | --- | --- |
| 00 | 제품·범위 | 예정 |
| 01 | 아키텍처 | 예정 |
| 10 | 결정 기록(DR) | 있음 |
| 15 | 개발 방법론 | 있음 |
| 16 | 문서·git 규약 | 있음 |
| 18 | 빌드·테스트·점검 하네스 | 예정 |
| `NN-adr-000N-*` | ADR(대안 비교가 필요한 큰 결정) — 10에서 링크 | 아직 없음 |
