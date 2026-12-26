# docs — 문서 홈

> 색인. 추천 읽기 순서 + 전 문서 표 + 문서 번호 배정. 문서 번호(`NN-`)는 불변 · 신규는 뒤에 append([16 §2](16-doc-git-conventions.md) 규칙 8). "예정" 문서는 아직 없다 — 만들면 이 표에서 링크로 바꾼다.

추천 읽기 순서: [../CLAUDE.md](../CLAUDE.md) → [STATUS](STATUS.md) → [10 결정 기록](10-decision-record.md) → [15 개발 방법론](15-dev-methodology.md) → [16 문서·git 규약](16-doc-git-conventions.md) → [DEVLOG](DEVLOG.md) 최상단 + 최신 [journal](journal/) → [00 제품·범위](00-product-scope.md) → [01 아키텍처](01-architecture.md) → [18 빌드·테스트](18-build-and-test.md) → [MILESTONES](MILESTONES.md) → [TODO](TODO.md).

## 전 문서

| 층 | 문서 | 상태 |
| --- | --- | --- |
| 진입 | [../CLAUDE.md](../CLAUDE.md) — 이식용 프로젝트 메모리(정체성 · DR 요약 · 규약 요지) | 있음 |
| 현황 | [STATUS](STATUS.md) — 현황 한 장(최신 위) | 있음 |
| | [MILESTONES](MILESTONES.md) — 기능·목표 현황(M0~M8 · 세부 기능 · 실측 연결) | 있음 |
| | [TODO](TODO.md) — 순차 백로그(T-n · 실측 R-n) | 있음 |
| 경과 | [DEVLOG](DEVLOG.md) — 날짜별 요약(역순) | 있음 |
| | [journal/](journal/) — 날짜별 상세(기록 원본 · 역순) | 있음 |
| | [BRANCHES](BRANCHES.md) — 브랜치 이력(역순) | 있음 |
| 지식 — 제품·설계 | [00 제품·범위](00-product-scope.md) — 서비스 범위 · 한계 · 개발 범위(M0~M8) · 품질 예산 · 실측 필요 | 있음 |
| | [01 아키텍처](01-architecture.md) — 크레이트 경계 · 적용 기술 · 경로 정책(direct-only · limited 확장 지점) · 데이터 경로 · 보안 모델 · 알고리즘 원장 | 있음 |
| | [03 경쟁·선행 기술](03-competitive-landscape.md) — 선행 솔루션의 장단점 · 기술 구조 · 시사점 | 12-24 |
| 지식 — 규약 | [10 결정 기록](10-decision-record.md) — DR 표 + 확정 대기 | 있음 |
| | [15 개발 방법론](15-dev-methodology.md) — 개발 방법론·작업 규칙 | 있음 |
| | [16 문서·git 규약](16-doc-git-conventions.md) — 문서 체계 · 커밋/푸시 | 있음 |
| | [18 빌드·테스트](18-build-and-test.md) — 빌드·테스트·게이트·CI·임시물 정리 SSOT | 있음 |
| | [19 릴레이 운영](19-relay-operations.md) — 릴레이(랑데부) 서버 띄우는 법 · 접근 제한 · 보안 관점(실제 서버에서 기동 확인 12-27) | 있음 |
| 저장소 첫 화면 | [../README.md](../README.md)(영어 원본) · [../README.ko.md](../README.ko.md)(한국어) | 있음 |
| 라이선스 | [../LICENSE.md](../LICENSE.md)(영문 정본) · [../LICENSE.ko.md](../LICENSE.ko.md)(비공식 한글본) | 있음 |

## 문서 번호 배정

번호는 한 번 정하면 바꾸지 않는다. 비어 있는 번호는 뒤에 append할 때 쓴다(재번호 금지).

| 번호 | 주제 | 상태 |
| --- | --- | --- |
| 00 | 제품·범위 | 있음 |
| 01 | 아키텍처 | 있음 |
| [03](03-competitive-landscape.md) | 경쟁·선행 기술 | 12-24 |
| 10 | 결정 기록(DR) | 있음 |
| 15 | 개발 방법론 | 있음 |
| 16 | 문서·git 규약 | 있음 |
| 18 | 빌드·테스트·점검 하네스 | 있음 |
| `NN-adr-000N-*` | ADR(대안 비교가 필요한 큰 결정) — 10에서 링크 | 아직 없음 |
