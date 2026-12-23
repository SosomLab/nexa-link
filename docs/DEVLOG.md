# DEVLOG — 날짜별 요약

> 시간 역순. 항목당 1~2줄. 상세는 journal.

## 2026-12-24

- 12-24 12차 — **릴레이 구성 재현**: 이 PC에 시험용 릴레이를 띄워 "ID + 릴레이 주소만으로 만나 직접 경로로"를 시험(연결 1.05초 · 직접 경로 +6ms) · UDP 한계의 선택지 `udp.direct_guard`(기본 strict · selected면 릴레이 구성에서도 1236바이트 왕복) · 기본값 변경은 사용자 결정 대기([journal §13](journal/2026-12-24.md)).
- 12-24 11차 — **허용 목록을 실행 중에 따른다**: 판정 포트 `Access` · `expose`가 요청마다 파일을 다시 읽음 · 회수하면 열린 세션도 `acl.recheck_secs`(5초) 안에 끊김 · 깨진 파일은 전부 거절([journal §12](journal/2026-12-24.md)).
- 12-24 10차 — **처음 MTU 1280**(`net.initial_mtu` · A-14): 연결 직후 데이터그램 최대 1162 → 1242바이트 · RDP UDP 패킷이 처음부터 실린다 · 최소 MTU는 건드리지 않음(복구 가능한 쪽만 — [journal §11](journal/2026-12-24.md)).
- 12-24 9차 — **UDP 데이터그램 중계**(A-13 · DR-12): `rdp` · `vnc` · `udp:<포트>`의 UDP를 QUIC 데이터그램으로 · 쌓지 않고 버림 · 허용 목록 공유. 한계 = direct-only + 릴레이 구성에서는 데이터그램을 버린다(전송에 경로 지정 API 없음 — [journal §10](journal/2026-12-24.md)).
- 12-24 8차 — M4 측정 흐름 `scripts/measure.sh`: 터널이 더하는 왕복 지연 p50 약 170µs · p99 약 290µs · 처리량 약 450 Mbps · 부하 뒤 상주 16 MB(loopback). 최적화 수준 z/s/3 · 버퍼 4K~256K를 비교해 z · 16K 유지(지연은 같고 크기 · 메모리만 는다).
- 12-24 7차 — **M3 끝 조건 통과**: 실제 `ssh`가 ProxyCommand로 터널에 붙는다(`scripts/e2e-ssh.sh` · gate full 단계). 실기에서 결함 셋 수정 — 표준 출력 flush 누락(ssh 멈춤) · 종료 신호 때 정상 닫기 · finish 뒤 꼬리 잘림 방지. 설정 파일 · 허용 목록 명령 · 포트 이동 · ssh 설정 도우미 추가.
- 12-24 6차 — M3 첫 조각: 표준 입출력 프록시 `nexa-link proxy`(SSH `ProxyCommand`용 · T-20). 리스너 없이 스트림 하나 · 표준 출력에는 서비스 바이트만 · 허용 목록 · direct-only 그대로. 시험 합계 70.
- 12-24 5차 — **M2 동작**: iroh 어댑터(`2fc4c80`) + 터널 흐름(`56747d6`) + `id` · `expose` · `connect` 명령. 실행 파일 2개 왕복 8 MiB 통과 · 릴리스 3.85 MB · 유휴 RSS 3.8 MB(예산 8 MB · 30 MB 안). 남은 것 = 릴레이를 둔 구성의 경유 0 계측(R-4).
- 12-24 4차 — 선행 솔루션 조사 [03](03-competitive-landscape.md) 도착: RDP · Chrome 원격은 손실 허용 UDP · 채널 분리를 이미 갖고 있다 → 터널은 그 UDP 경로를 살리는 것이 핵심. 알고리즘 원장 A-13~17 추가(UDP 데이터그램 중계 = M4 필수). TCP 중계기 + 메모리 전송(`b161a2f` · 시험 9개).
- 12-24 3차 — M0 커밋 · push · M1 core 다섯 모듈(기기 ID · 서비스 표 · 허용 목록 · 경로 정책 · 요청 머리말 · 시험 28개) · M2 전송 포트 trait(`82d1cfb`) · 기록 문서(MILESTONES · TODO · 18) 추가. 초기 커밋 제목의 T 번호는 임시 번호(정본 = TODO).
- **설계 · M0 스캐폴딩**: 설계 문서 00 · 01 · 결정 DR-13~16 · 전송 = `iroh` 권장안(확정 대기) · 작업공간 · `scripts/gate.sh` quick 6단계 PASS(교차 clippy는 rustup `PATH` 처방 뒤) · MILESTONES · TODO · 18 · 미커밋 → [12-24 §5 · §6](journal/2026-12-24.md)
- **저장소 초기화 · 규칙 차용 · 제품 정의**: nexa-sql · nexa-dir3 · nexa-beep 공통 규칙 → `CLAUDE.md` · docs/15 · docs/16(원천 대조 검토 지적 반영) · 라이선스 = nexa-sql 사본 · 결정 DR-1~7 확정 · 조사 위임 6건(완료 3 · 진행 중 3) · 다음 = 설계 문서(00 · 01 · 18) → [12-24 §1~§4](journal/2026-12-24.md)
