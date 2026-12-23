# 03 · 선행 기술 조사 — 원격 화면 · P2P 터널 제품의 기술 구조 · 지연 기법 · 시사점

> **역할**: 원격 화면 제품(Chrome Remote Desktop · RustDesk · RDP 등)과 터널/오버레이 제품(Tailscale · iroh 등)의 **구조 · 전송 · 화면 · 입력 분리 · NAT 통과 · 보안 · 라이선스**를 1차 자료로 정리한다. [01 아키텍처](01-architecture.md)의 전송 설계와 [10 §2](10-decision-record.md) 확정 대기 항목 "**자체 화면 프로토콜을 범위에 넣을지**"의 판단 근거로 쓴다(DR-10~14 · 재발명 금지).
> **조사일: 2026-12-24**(각 제품의 이날 공개 최신 판 기준). 사용자 지시 원문 = "최근 크롬 원격 등 최신 솔루션의 장단점과 기술 구조등을 깊게 학습".
>
> **근거 표기**: **[확인]** = 1차 자료(공식 문서 · 공식 블로그 · 소스 · 표준)를 직접 열람 · **[확인·요약]** = 1차 자료이나 검색 도구의 요약으로만 확인(원문 미열람 · 착수 전 재확인) · **[2차]** = 커뮤니티 · 기사 · 제3자 · **[추정]** = 자료에서 끌어낸 판단(사실 아님). 출처는 `[키]` 형식 — 주소는 [§8](#8-출처)에 모았다. 비공개 제품은 공개된 범위만 적는다. 출처 없는 수치는 쓰지 않는다.

---

## 0. 요약 (결론 먼저)

1. **업계 최상위 원격 프로그램은 이미 DR-11~13이 원하는 기법을 내장하고 있다.** RDP는 신뢰/손실 허용 두 UDP 모드 + FEC + 그래픽 · 입력 · 음성의 채널 분리 + 커서 별도 전송을 갖고 [rdp-udp][rdp-mt][rdp-aud][rdp-ptr], Chrome Remote Desktop은 WebRTC 위에서 "밀리면 최신 프레임으로 교체" · 입력 전용 채널 · 커서 모양 별도 전송을 한다 [crd-enc][crd-evt][crd-ctl]. **터널이 할 일은 이 기법들을 망치지 않는 것**이다 — 특히 UDP를 TCP로 바꿔 싣지 않는 것(Microsoft가 직접 "TCP 기반 VPN은 RDP를 느리게 한다"고 적는다 [rdp-sp]).
2. **터널 모델의 핵심 레버는 5개**: ① UDP 흐름을 QUIC 데이터그램으로 중계 + 짧은 대기열에서 오래된 것부터 버림 ② 데이터그램 크기(RDP-UDP 최대 1232바이트 + 헤더)와 경로 MTU 맞추기 ③ TCP 연결 = 스트림 1개 + 작은 창 + 백프레셔 ④ 흐름 우선순위 ⑤ 혼잡 제어(Cubic ↔ BBRv3) · 페이싱 선택. 후보 스택 `iroh`/`noq`는 ①③④⑤를 API로 이미 갖고 있다 [noq-dg][noq-cfg][noq-cc] — 단 **기본값이 처리량 지향**(데이터그램 송신 버퍼 1 MiB · 스트림 창 1.25 MB)이라 대화형 용도에 맞게 줄여야 한다(§4-C).
3. **직접 연결 비율의 공개 수치**: Tailscale "9할 이상"(2025-10) [ts-nat25] · iroh "10개 중 9개 네트워크 구성"[iroh-hp] · Parsec NAT 통과 97% [ps-tech] · TeamViewer 직접 70% [tv-sec] · libp2p 대규모 실측 70% ± 7.1% [p2p-meas]. DR §2의 "약 70~90%"는 이 범위와 맞는다(제품마다 기법 · 표본이 다르다).
4. **자체 화면 프로토콜은 별도 제품 규모다.** 선례 RustDesk는 번역 파일을 빼고도 Rust 약 5.8 MB(약 14만 줄 [추정]) + Flutter UI 2.6 MB, Chrome의 `remoting/`은 시험 제외 C++ 약 7.2 MB(약 20만 줄 [추정] · libwebrtc 별도)다 [gh-api]. 권고 = **터널을 먼저 완성하고 UDP 데이터그램 경로를 1급으로** · 자체 화면은 그 뒤 별도 단계(§4-C 권고 · **결정은 사용자가 한다**).

---

## 1. 조사 범위와 분류

| 계열 | 정의 | 대상 | 우리와의 관계 |
| --- | --- | --- | --- |
| **A. 자체 화면** | 캡처 · 인코딩 · 입력 주입을 스스로 한다 | Chrome Remote Desktop · RustDesk · Parsec · Sunshine/Moonlight · AnyDesk · TeamViewer · Splashtop · NoMachine · Jump Desktop · Amazon DCV · HP Anyware | 자체 화면 프로토콜을 만든다면 선례 |
| **B. OS 기본 원격** | OS가 제공하는 원격 프로토콜 | Microsoft RDP · Apple 화면 공유(고성능 모드) | ★ 우리가 실어 나를 대상 — 그 전송 특성이 터널 설계를 정한다 |
| **C. 터널/오버레이** | 내용을 모르고 연결이나 패킷을 나른다 | Tailscale · iroh(dumbpipe) · ZeroTier · Cloudflare Tunnel/WARP · ngrok · frp · rathole · bore | ★ 현재 모델(DR-1)과 같은 쪽 |
| **D. 접근 게이트웨이** | 서버가 원격 프로토콜을 끝내고 다시 만든다 | Teleport · Boundary · Apache Guacamole | 구조 대조용(직접 경로 없음) |

---

## 2. 원격 화면 · OS 기본 원격 (계열 A · B)

### 2.1 Chrome Remote Desktop (Chromoting) — Chromium `remoting/` 소스로 확인

| 항목 | 내용 | 근거 |
| --- | --- | --- |
| ① 구조 | 호스트(상주 서비스) ↔ 클라이언트(브라우저/앱). 신호는 Google 서비스(`instantmessaging-pa.googleapis.com` · `remotedesktop-pa.googleapis.com`) 경유 · 연결은 ICE 3단(직접 → STUN → TURN). 기업 정책으로 STUN(`RemoteAccessHostFirewallTraversal`) · 릴레이(`RemoteAccessHostAllowRelayedConnection`) · UDP 포트 범위(`RemoteAccessHostUdpPortRange`)를 끌 수 있다 | [확인] [crd-net] |
| ② 전송 | **WebRTC**(BUNDLE max-bundle · RTCP mux 필수 · Unified Plan). TURN은 UDP 우선, 막히면 TCP. 최대 비트레이트 상수 100 Mbps · **릴레이 경유면 TURN 한도로 상한** · 주기적 ALR 대역 탐침 켬. 혼잡 제어 알고리즘은 이 파일에서 따로 고르지 않음(= libwebrtc 기본) | [확인] [crd-tr] [crd-net] |
| ③ 화면 | 코덱 **VP8 · VP9 · AV1**(소프트웨어) + H.264(GPU 인코더가 1080p30을 지원할 때만). VP9/AV1 프로파일 1 = **무손실 4:4:4 색**. 양자화 10~50 · 큰 갱신은 VP8에서 품질을 낮춤 · **"top-off"**: 화면이 멈추면 같은 프레임을 다시 부호화해 화질을 끌어올림. 프레임 간격 15~120 Hz로 묶음. 캡처는 고정 주기 스케줄러(최대 1000 fps 상한 · 입력 시 **BoostCaptureRate**로 일시 가속) | [확인] [crd-enc] [crd-encf] [crd-fs] [crd-vs] |
| ③-밀리면 최신 | **인코더가 바쁘면 새 프레임이 대기 프레임을 대체하고 옛 프레임은 버린다**(`NotifyFrameDropped`) · 버린 프레임의 변경 영역은 누적해 다음 부호화에 포함 · 캡처가 늦으면 밀린 주기는 쌓지 않고 건너뜀 | [확인] [crd-enc] [crd-fs] |
| ④ 입력 · 커서 · 음성 · 클립보드 | **event 채널**(클라이언트가 여는 데이터 채널 · 키 · 텍스트 · 마우스 · 터치) / **control 채널**(클립보드 · **커서 모양 `SetCursorShape`** · 호스트 커서 위치 · 키보드 배열 · 해상도 · 화면 배치) / 영상 통계 채널 / 음성 = WebRTC 미디어 트랙(Opus stereo · `maxaveragebitrate=163840`). 데이터 채널은 재전송 제한을 두지 않아 **신뢰 채널**. 커서를 받는 쪽이 그리는지(로컬 렌더)는 인터페이스로만 확인(모양과 위치가 별도 사건) | [확인] [crd-c2c] [crd-evt] [crd-ctl] [crd-cur] [crd-tr] |
| ⑤ NAT · 릴레이 | ICE · Google TURN(UDP/TCP 3478 · 443). 직접 연결 비율 공개 수치 **확인 못 함** | [확인] [crd-net] |
| ⑥ 보안 | 인증기 = SPAKE2(PIN) · 페어링 · 세션 인가 등(`spake2_authenticator` · `pairing_*` · `session_authz_authenticator` 파일). 매체 암호화는 WebRTC 표준(DTLS-SRTP)으로 [추정]. TURN은 암호문만 본다 [추정] | [확인: 파일 구성] [crd-src] |
| ⑦ 크기 · 메모리 | 공개 수치 확인 못 함. `remoting/` 소스 = 시험 제외 1,454파일 · 약 7.2 MB | [확인] [gh-api] |
| ⑧ 라이선스 | Chromium = **BSD-3-Clause** → 구조 · 코드 참고 가능(퍼미시브) | [확인] [crd-lic] |
| ⑨ 장단점 | 장: 표준 WebRTC로 혼잡 제어 · 지터 처리 · NAT 통과를 통째로 얻음 · 무손실 4:4:4 · 입력 시 캡처 가속 / 단: 신호가 Google 계정 · 서비스에 묶임 · 고프레임 게임 용도는 대상 아님 [추정] | — |

### 2.2 RustDesk — 오픈 소스 · 자체 서버 가능

| 항목 | 내용 | 근거 |
| --- | --- | --- |
| ① 구조 | **hbbs** = ID/랑데부(TCP 21115 NAT 유형 시험 · TCP/UDP 21116 등록 · 홀펀칭 · 21118 WebSocket) / **hbbr** = 릴레이(TCP 21117 · 21119 WebSocket). 클라이언트는 hbbs에 주기적으로 알려 현재 주소를 등록 · 연결 요청 시 hbbs가 홀펀칭을 중개 · 실패하면 hbbr. TCP 443만 여는 배치는 WSS 릴레이 전용(직접 경로 없음) | [확인] [rd-self] |
| ② 전송 | 직접 경로 후보 = **UDP 홀펀칭(그 위 KCP 스트림)** · **TCP 홀펀칭** · **WebRTC(ICE)** — 1.5.0부터 WebRTC 직접 연결 추가, 여러 전송을 **경주시켜 먼저 성공한 것**을 쓴다(`race_transports_prefer_webrtc`). 릴레이는 TCP | [확인] [rd-cli] [rd-rz] [rd-blog] |
| ③ 화면 | VP8 · VP9 · AV1(소프트웨어) + H.264 · H.265(하드웨어 · FFmpeg 기반 `hwcodec`). **QoS**: 화면 스트림과 같은 길로 지연 탐침(`TestDelay`)을 보내 **대기열 지연**을 재고 — 초과 지연 150 ms 미만이면 fps · 비트레이트 증가 / 3회 연속 나쁘면 정체 확정 → **비트레이트를 먼저 낮추고** fps는 최대 1/5씩(1초 초과면 즉시 절반) · fps 초기 15 · 자동 하한 5 · 최대 120 · 품질 비율은 3초 주기 조정 | [확인] [rd-qos] [rd-blog] [rd-hw] |
| ④ 입력 · 커서 등 | 커서 모양 · 위치를 별도 메시지(`CursorData` · `CursorPosition`)로 보냄 · 보는 쪽 커서 표시 옵션. 입력 · 클립보드 · 파일 · 음성은 한 연결 위의 protobuf 메시지 종류로 다중화 [확인: 메시지 이름] / 채널 우선순위 분리 여부 **확인 못 함** | [확인] [rd-conn] |
| ⑤ NAT · 릴레이 | NAT 유형 시험 후 홀펀칭 · 문서상 "대부분 성공해 릴레이는 보통 쓰지 않는다" — **수치 공개 없음** | [확인] [rd-self] |
| ⑥ 보안 | ID 경유 세션은 직접 · 릴레이 모두 **종단 간 암호화**(서버 공개키를 맞게 설정했을 때) · NaCl(`sodiumoxide`) 사용 · 서버 서명된 X25519 키 교환 판(`KeyExchange.version`) / **Direct IP Access 모드는 암호화 없음**(VPN 권고) | [확인] [rd-blog] [rd-proto] [rd-cli] |
| ⑦ 크기 | Windows 설치본 25 MiB(1.5.5) · Rust 9.3 MB 중 번역(`src/lang`) 3.5 MB · Flutter UI 2.6 MB · 서버 Rust 167 KB | [확인] [gh-api] |
| ⑧ 라이선스 | 클라이언트 · 서버 OSS = **AGPL-3.0** · Server Pro는 상용 · `hwcodec`은 라이선스 파일 없음 → **코드 차용 불가**(구조 · 상수 참고만) | [확인] [gh-api] [rd-blog] |
| ⑨ 장단점 | 장: 자체 서버 · 다중 전송 경주 · 정교한 QoS · 3-OS + 모바일 / 단: 규모가 큼(위 ⑦) · Direct IP 모드 평문 · 공개 사례에서 사칭 사기에 악용(공식 블로그가 안전성 해설을 별도로 둠) [2차] | — |

### 2.3 Microsoft RDP 자체 — Open Specifications로 확인

| 항목 | 내용 | 근거 |
| --- | --- | --- |
| ① 구조 | 기본 = TCP 3389 + UDP 3389. 주 연결(TCP)로 인증 · 협상 뒤 서버가 **Initiate Multitransport Request**(요청 ID · 쿠키)를 보내고 클라이언트가 UDP 위에 터널을 만들어 쿠키로 짝을 맞춘다(**MS-RDPEMT**). Azure/Windows 365는 ICE(STUN · TURN) · 역방향 연결 · **Multipath**(세션당 UDP 최대 3 · TCP 최대 2 경로 유지 · 끊기면 전환) | [확인] [rdp-mt] [rdp-sp] [rdp-mp] [확인·요약] [rdp-ports] |
| ② 전송 | **MS-RDPEUDP**: **RDP-UDP-R**(신뢰 · 재전송) / **RDP-UDP-L**(손실 허용 · 재전송 없음 · 적시성 우선) 두 모드 · 블록마다 FEC 패킷(소스 패킷 1개 복원 · FEC는 ACK·재전송 없음 · 블록 ≤ 255) · MTU 협상 범위 **[1132, 1232]바이트**(그보다 작은 쪽까지 0으로 채움). 버전 3부터 데이터 전송은 **MS-RDPEUDP2**. Azure 경로의 혼잡 제어 = **URCP**(Microsoft Research). 보안: 신뢰 UDP = TLS · 손실 UDP = DTLS | [확인] [rdp-udp] [rdp-udpdt] [rdp-mtu] [rdp-udp2] [rdp-sp] [rdp-mt] |
| ③ 화면 | **MS-RDPEGFX** 그래픽 파이프라인 · 코덱 ID: ClearCodec 0x0008 · Progressive(RemoteFX) 0x0009 · Planar 0x000A · AVC420 0x000B · Alpha 0x000C · **AVC444 0x000E · AVC444v2 0x000F**(H.264로 4:4:4) / **프레임 ACK**: 클라이언트가 프레임마다 `queueDepth`(미처리 그래픽 바이트)를 돌려줘 서버가 보낼 양을 조절 · `SUSPEND_FRAME_ACKNOWLEDGEMENT`(0xFFFFFFFF)로 ACK 중지 가능 | [확인] [rdp-gfx] [rdp-gfxw] [rdp-ack] |
| ④ 입력 · 커서 · 음성 | 입력 = **fast-path 입력 PDU**(`TS_FP_POINTER_EVENT` 등) / 커서 = 화면과 별개의 **포인터 갱신 PDU**(새 포인터 · 캐시 포인터 · 위치 · 큰 포인터) / 음성 = DVC `AUDIO_PLAYBACK_DVC`(신뢰) 또는 **`AUDIO_PLAYBACK_LOSSY_DVC`(손실 허용 UDP)** / UDP가 서면 **그래픽 · 입력 · 장치 리디렉션을 포함한 DVC 전부가 UDP로 옮겨간다** | [확인] [rdp-fpin] [rdp-ptr] [rdp-aud] [rdp-sp] |
| ⑤ NAT · 릴레이 | 일반 Windows ↔ mstsc는 홀펀칭 없음(그래서 우리 제품이 있다). Azure는 STUN 직접 → TURN(UDP 3478) → TCP 역방향 순 · 대칭 NAT면 TURN · CGNAT · 이중 NAT · **TCP 기반 VPN을 피하라**고 명시("TCP 혼잡 제어의 중첩 부담이 RDP를 느리게 한다") · 직접 비율 공개 수치 **확인 못 함** | [확인] [rdp-sp] |
| ⑥ 보안 | TLS(주 연결) · TLS/DTLS(UDP) · 서버 인증서는 기본 자가 생성 | [확인] [rdp-sp] [rdp-mt] |
| ⑧ 라이선스 · 특허 | 명세 문서는 구현 목적 사용 허락 · **특허 라이선스는 별도**(Open Specifications Promise 해당 여부는 문서별) | [확인] [rdp-gfx] |
| ⑨ 장단점 | 장: 업계에서 가장 완성된 채널 분리 · 손실 허용 UDP · FEC · 4:4:4 / 단: 홀펀칭이 없어 공인망 직접 접속에 포트 개방이나 게이트웨이가 필요 · **UDP가 막히면 조용히 TCP로 떨어져 체감이 나빠진다**(사용자 불만이 주로 이것) [2차] | — |

> **터널 설계에 직접 걸리는 사실 3개**: (a) RDP의 고속 경로는 **UDP**이고 UDP가 막히면 TCP로 떨어진다 → 터널이 UDP를 안 실으면 RDP는 늘 느린 길을 쓴다 (b) RDP-UDP 데이터그램은 최대 **1232바이트**(+ACK 헤더)다 → 터널 데이터그램이 이 크기를 못 담으면 깨진다 (c) 클라이언트는 UDP 터널을 **주 연결과 같은 서버 주소**로 연다 [추정 — localhost 포트에서 UDP도 받아야 하는지 실측 필요].

### 2.4 Apple 화면 공유 — 고성능(High Performance) 모드

| 항목 | 내용 | 근거 |
| --- | --- | --- |
| 모드 | **표준** = "네트워크 상황에 맞춰 해상도 · 프레임률 조정" / **고성능** = 스테레오 음성 · HDR 레퍼런스 · **4:4:4** · 30/60 fps · 저지연 · 가상 디스플레이(최대 4K) | [확인] [mac-hp] |
| 조건 | 양쪽 **Apple silicon + macOS Sonoma 14 이상** · 서로 **UDP 5900 · 5901 · 5902** 통신 · 4K 1화면 **75 Mbps 권장** · 유선 권장 · Mac당 고성능 세션 1개 | [확인] [mac-hp] [mac-ard] |
| 코덱 · 입력 분리 · 보안 | 공개 문서에 없음 — **확인 못 함** | — |
| 시사점 | 고성능 모드는 **UDP 전용 요구**가 있다 → 터널이 UDP 5900~5902를 실어야 쓸 수 있다 · 받는 Mac이 자기 화면 공유를 켜 두면 로컬 5900과 겹칠 수 있다 [추정 — 실측 필요] | — |

### 2.5 Parsec (비공개 · Unity 소유)

| 항목 | 내용 | 근거 |
| --- | --- | --- |
| 전송 | 자체 프로토콜 **BUD**(Better User Datagrams) = UDP 위 신뢰성 + **DTLS 1.2(OpenSSL) · AES-256** · 자체 혼잡 제어("영상은 버퍼가 없으므로 정체가 시작되기 전에 감지" · 대역 "끝까지 채우되 손실 · 지연을 더하지 않게") · 인코더와 양방향 정보 교환 · 우선순위 = **지연 > 프레임률 > 화질** · 손실이 크면 비트레이트를 낮춤 · 끊김 60초 안 복구 시 세션 유지 | [확인] [ps-bud] [ps-tech] |
| 화면 | H.264 · GPU 제로 카피 파이프라인 · 가능하면 하드웨어 복호 · 60 fps 타이밍 조정 · LAN에서 **추가 지연 7 ms**(자사 측정) | [확인] [ps-tech] |
| NAT | **NAT 통과 97%** · 함께 플레이 P2P 95%(자사 수치) · STUN UDP 3478 · 호스트 포트 8000~8010 권장(포트 1개 = 접속자 1명) · 엔터프라이즈 전용 자체 릴레이(UDP 중계) | [확인] [ps-tech] [ps-conn] [ps-relay] |
| 라이선스 | 비공개 · 내부 구조 그 이상은 **확인 못 함** | — |

### 2.6 Sunshine / Moonlight (GameStream 호환 · 오픈 소스)

| 항목 | 내용 | 근거 |
| --- | --- | --- |
| 구조 | Sunshine = 호스트(기본 포트 47989 기준 상대 포트) · Moonlight = 클라이언트. 공통 클라이언트 라이브러리 `moonlight-common-c` = RTSP · SDP · RTP 영상/음성 큐 · **ENet(수정판)** 제어/입력 스트림 · 간이 STUN | [확인] [ss-cfg] [ml-c] |
| 화면 | 캡처 nvfbc · wlr · kms · kwin · x11 · ddx · wgc · 인코더 nvenc · quicksync · amdvce · vaapi · vulkan · software(+macOS VideoToolbox) · 기본값이 저지연 쪽(`nvenc_preset` P1 · `sw_tune=zerolatency` · `amd_usage=ultralowlatency`) | [확인] [ss-cfg] |
| FEC · 복구 | **`fec_percentage` 기본 20%**(프레임마다 데이터 패킷 대비 오류 정정 패킷) · Reed-Solomon(`nanors`, MIT) · 손실 시 **참조 프레임 무효화(RFI)** 를 먼저 요청하고 안 되면 IDR 요청 · 패킷 크기 제한(`packetsize`)으로 단편화 회피 | [확인] [ss-cfg] [ml-ctl] [ml-vq] [nanors] |
| 입력 | 입력은 영상과 다른 **ENet 신뢰 채널**(`CTRL_CHANNEL_MOUSE` · `GENERIC` 등 종류별) · 마우스 이동은 **1 ms 단위로 묶음** — 원문: "batching wait paradoxically _decreases_ effective input latency by avoiding packet queuing in ENet" · 누름/뗌은 묶지 않음 | [확인] [ml-in] |
| 라이선스 | Sunshine · moonlight-qt · moonlight-common-c = **GPL-3.0** → 차용 불가 · `nanors`(MIT)는 가능 | [확인] [gh-api] [nanors] |

### 2.7 비공개 상용 — AnyDesk · TeamViewer · Splashtop (공개 범위만)

| 제품 | 공개된 것 | 근거 |
| --- | --- | --- |
| **AnyDesk** | 자체 코덱 **DeskRT** · 60 fps · LAN 지연 16 ms 미만 · 100 kB/s 저대역 지원(자사 수치) · 필요 포트 TCP 80/443/6568 중 하나 · 직접 연결 TCP 7070 · TLS 1.3 + AES-256(공식 보안 페이지 · 과거 문서는 TLS 1.2) · 코덱 내부는 **확인 못 함** | [확인·요약] [ad-perf] [ad-fw] [2차] |
| **TeamViewer** | 마스터 서버 핸드셰이크 뒤 **직접 UDP/TCP 연결이 "전체의 70%"** · 나머지는 라우터망(TCP · HTTP 터널) 경유 · 라우터는 복호 불가 · 15.73부터 상호 인증 TLS 1.3 + AES-256-GCM(이전 RSA 4096 + AES-256) · 2026-05-29 갱신 | [확인] [tv-sec] |
| **Splashtop** | 양 끝이 릴레이에 TLS로 붙고 릴레이가 터널을 중개 · 종단끼리 TLS · AES-256 키 협상 · 4K 60 fps · 4:4:4(자사 자료) · P2P 전환 조건 **확인 못 함** | [확인·요약] [sp-sec] |

### 2.8 그 밖의 자체 화면 제품 (간단)

| 제품 | 전송 · 직접 경로 | 화면 · 기타 | 근거 |
| --- | --- | --- | --- |
| **NoMachine (NX)** | TCP 4000 필수 · v8부터 멀티미디어(영상 · 음성)만 **UDP 4000**(이전 4011~4999) · UDP 불가 시 TCP · 그 밖의 트래픽은 TCP · SSH 모드에선 UDP 없음 | VP8 · H.264 · MJPEG · 비공개 | [확인·요약] [nx-kb] |
| **Jump Desktop (Fluid)** | UDP 또는 TCP 직접 · 실패 시 가장 가까운 릴레이(Relay UDP/TCP/TCP-TLS) · 같은 LAN이면 LAN 경로 · DTLS | Fluid 2.0 "화질 최대 50% 향상 · 대역 감소"(자사) · 비공개 | [확인·요약] [jd-fluid] |
| **Amazon DCV** | 2024.0부터 **QUIC(UDP 8443) 기본 · 없으면 WebSocket(TCP 8443)** · 직접 접속형(홀펀칭 없음) | 비공개 | [확인·요약] [dcv-quic] |
| **HP Anyware (PCoIP)** | UDP 4172 세션 데이터 · TCP 4172 수립 · TCP 443/60443 | build-to-lossless(기본 꺼짐 · 켜면 60 fps 상한) · PCoIP Ultra CPU 오프로드는 양쪽 AVX2 · GPU 오프로드는 하드웨어 인코더 | [확인·요약] [pcoip-ports] [pcoip-ultra] |

---

## 3. 터널/오버레이 · 접근 게이트웨이 (계열 C · D)

### 3.1 Tailscale — WireGuard 메시 · NAT 통과의 공개 교과서

| 항목 | 내용 | 근거 |
| --- | --- | --- |
| ① 구조 | 조정 서버(키 · 정책 배포) + 각 기기 에이전트 + **DERP**(공개키 기준으로 암호 패킷을 중계 · NAT 통과 신호 측 채널 겸 최후 릴레이) + **peer relay**(사용자 기기를 릴레이로 — DERP보다 먼저 시도) | [확인] [ts-nat] [ts-derp] [ts-conn] |
| ② 전송 | **L3(IP 패킷) 터널** = WireGuard over UDP · DERP는 **HTTP(S)** 위(엄격한 방화벽 통과용) · 안쪽 TCP의 혼잡 제어는 종단 간 그대로 [추정 — L3 터널의 성질] | [확인] [ts-nat] [ts-conn] |
| ③ 경로 선택 | **모든 연결은 DERP로 즉시 시작 → 병렬로 경로 탐색 → 수 초 안에 끊김 없이 직접 경로로 승격** · v0.100.0부터 고정 우선순위 대신 **왕복 지연 기준** 경로 선택 · 여러 후보 경로를 경주시켜 가장 빠른 것 유지 | [확인] [ts-nat] [ts-nat25] |
| ⑤ NAT 기법 | STUN(같은 소켓으로) · 동시 송신 · **생일 역설 포트 탐침**(한쪽만 hard NAT: 256포트 열고 무작위 탐침 — 174회 50% · 256회 64% · 1024회 98% · 2048회 99.9% · 100 pps면 절반이 2초 안) · 양쪽 hard NAT는 99.9%에 약 17만 탐침(약 28분)이라 비현실적 · UPnP IGD · NAT-PMP · PCP · IPv6 · NAT64 탐지 · 라우터 세션 표 고갈 위험(예: 64,000 세션 한도) / 2024~25 개선: FreeBSD PF 엔드포인트 독립 NAT 패치 후원 · PAN-OS "Persistent NAT" · PCP 매핑 epoch 감시 | [확인] [ts-nat] [ts-nat25] |
| ⑤ 직접 비율 | **"9할 이상의 연결이 직접 P2P"**(내부 지표 · "well north of 90% in typical conditions" · 2025-10-15) / DERP 경유는 "느리고 최대 처리량이 낮을 수 있으며 QoS가 제한적" · 직접 가능한데 릴레이를 쓰는 것이 "가장 흔한 성능 문제 원인" | [확인] [ts-nat25] [ts-conn] |
| ⑥ 보안 | WireGuard 종단 간 · 개인키는 기기 밖으로 안 나감 · DERP는 복호 불가 | [확인] [ts-derp] |
| ⑦ 크기 | 공개 수치 확인 못 함 | — |
| ⑧ 라이선스 | 클라이언트 저장소 **BSD-3-Clause** · `wireguard-go` **MIT** → 참고 · 차용 가능(Go) | [확인] [gh-api] |
| ⑨ 장단점 | 장: NAT 통과의 깊이 · 무중단 경로 승격 / 단: 기기 전체를 망에 붙이는 L3 모델(TUN 드라이버 · 관리자 권한) · 기본 릴레이가 TCP(HTTPS)라 릴레이 시 TCP-over-TCP [추정] | — |

### 3.2 iroh · noq · dumbpipe — 우리 후보 스택([01 §3](01-architecture.md))

| 항목 | 내용 | 근거 |
| --- | --- | --- |
| 상태 | **iroh 1.0 = 2026-06-15** 첫 안정판(65번째 판 뒤) · v1끼리 선 규약 호환 약속 · 공개 릴레이 30일간 엔드포인트 2억 개 이상 생성 · **공개 릴레이 트래픽은 속도 제한**(수시 변경) · 0.35 줄 지원 2026-12-31 종료 | [확인] [iroh-v1] |
| 전송 | QUIC 구현 **noq**(Quinn의 하드 포크 · v0.96부터) = RFC 9000/9001/9002 + **RFC 9221 비신뢰 데이터그램** + 초안 **QUIC Multipath**(릴레이 · 직접 UDP를 경로마다 혼잡 상태를 갖는 1급 QUIC 경로로) + **QUIC NAT traversal** + **QUIC Address Discovery**(STUN 대체) · 순서/비순서 스트림 읽기 · 0-RTT | [확인] [noq-blog] [noq-gh] |
| 직접 비율 | 문서 "**대략 10개 중 9개 네트워크 구성**에서 직접 연결" · 블로그 "연결 데이터의 **95%**가 직접 경로로 흐르는 것이 보통" | [확인] [iroh-hp] [iroh-v1] |
| ★ 우리에게 쓸 손잡이 | ① **`send_datagram(data, drop=true)` = 송신 대기 중인 옛 데이터그램을 "오래된 것부터" 버리고 새것을 넣음** — DR-12 ①과 같은 동작이 API로 있음 ② `max_size()` = 현재 경로 MTU 기준 데이터그램 최대 크기 ③ `SendStream::set_priority(i32)` 스트림 우선순위 ④ 혼잡 제어 **Cubic(기본) · NewReno · BBRv3** 교체식 ⑤ **페이싱**(`pacing.rs`) · **경로 MTU 탐색**(`mtud.rs`) ⑥ `max_outgoing_bytes_per_second` 송신 상한 | [확인] [noq-dg] [noq-cfg] [noq-cc] |
| ★ 기본값 주의 | `datagram_send_buffer_size` **1 MiB** · `stream_receive_window` **1.25 MB**(100 ms × 100 Mbps 가정) · `send_window` 그 8배 · `initial_rtt` 333 ms · 멀티패스 · NAT 통과는 noq 기본값에선 꺼짐(iroh가 켬 [추정]) → **대화형 원격엔 데이터그램 대기열과 창이 크다**(1 MiB는 10 Mbps에서 약 0.8초 분량 [추정 — 산술]) | [확인] [noq-cfg] |
| dumbpipe | iroh 예제 겸 도구: `listen`/`connect`(표준 입출력) · **`listen-tcp`/`connect-tcp`**(TCP 연결마다 별도 스트림 · 한 파이프 공유) · 유닉스 소켓 · 티켓으로 주소 지정 · **UDP 전달 기능 없음**(문서에 없음) · Windows 배포 2 MiB(v0.40.4) | [확인] [dp-gh] [gh-api] |
| 라이선스 | iroh · noq · dumbpipe = **MIT OR Apache-2.0** → 차용 가능 | [확인] [gh-api] |

### 3.3 그 밖의 터널 · 게이트웨이 (간단)

| 제품 | 구조 · 전송 | 직접 경로 | 서버가 보는 것 | 라이선스 · 크기 | 근거 |
| --- | --- | --- | --- | --- | --- |
| **ZeroTier** | L2 가상망 · UDP 9993 · 루트 서버가 직접 경로 없을 때 중계하며 그 중계가 직접 연결 시도를 촉발 · UDP 불가 시 느린 TCP 릴레이 | 홀펀칭 · 비율 공개 확인 못 함 | 루트는 노드 ID ↔ IP 대응만 · 트래픽은 종단 간 암호 | 대부분 **MPL-2.0** + `nonfree/` 소스 공개 비자유 | [확인·요약] [zt-fw] [확인] [zt-lic] |
| **Cloudflare Tunnel** | `cloudflared`가 엣지로 **나가는 연결**만 · QUIC 우선(HTTP/2 대체) · `--protocol auto/quic/http2` · QUIC 전환 이유 = HTTP/2-over-TCP 머리 막힘 | 없음(항상 엣지 경유) | 엣지가 종단(HTTP는 내용 가시) [추정] | cloudflared **Apache-2.0** · Windows exe 53 MiB | [확인·요약] [cf-quic] [cf-cfg] [gh-api] |
| **Cloudflare WARP** | MASQUE(HTTP/3 위 터널 · CONNECT-IP) 기본 · WireGuard 선택 가능 | 없음 | 엣지 경유 | 비공개 | [확인·요약] [cf-masque] |
| **ngrok** | 에이전트 → ngrok 엣지 리버스 터널 · TLS 종단을 엣지/에이전트/상류 중 선택 · TCP 엔드포인트 기본은 TLS 종단 안 함 | 없음 | 에이전트/상류 종단이면 내용 못 봄 | 라이브러리 `ngrok-go` MIT · 에이전트 라이선스 확인 못 함 | [확인·요약] [ng-tls] |
| **frp** | frps(서버) 경유 리버스 프록시 · **xtcp** = P2P 홀펀칭(실패 시 stcp 폴백 · 성공한 터널 재사용) · 전송 KCP · QUIC 지원 · 대역 제한 · KCP는 "평균 지연 30~40% · 최대 지연 1/3, 대역 10~20% 더 씀"(자체 주장) | xtcp만 · NAT 따라 보장 안 됨 | 서버 경유 시 평문 가능(암호화 옵션) | **Apache-2.0** · Windows zip 13 MiB | [확인] [frp-gh] [frp-xtcp] [gh-api] |
| **rathole** | 서버 경유 리버스 프록시(Rust) · TCP · TLS · **Noise**(`Noise_NK_25519_ChaChaPoly_BLAKE2s`) · WebSocket · TCP/UDP 전달 · "바이너리 약 500 KiB까지" | 없음 | Noise/TLS면 못 봄 | **Apache-2.0** | [확인] [rh-gh] |
| **bore** | TCP만 · 제어 포트 7835 · 연결마다 UUID로 짝짓기 · 비밀값은 핸드셰이크 HMAC에만 · **트래픽 암호화 없음** | 없음 | 전부 | **MIT** · Rust 29 KB | [확인] [bore-gh] [gh-api] |
| **Teleport** | Windows Desktop Service가 RDP를 끝내고 **TDP**(WebSocket + TLS · PNG 프레임 → 캔버스)로 바꿔 브라우저에 | 없음 | 프록시가 화면을 봄(세션 녹화 가능) [추정] | 저장소 **AGPL-3.0** | [확인·요약] [tp-desk] [확인] [gh-api] |
| **Boundary** | 워커 경유 세션 프록시(TCP) | 없음 | 워커 경유 | **BUSL-1.1**(MariaDB BSL) | [확인] [bd-lic] |
| **Apache Guacamole** | `guacd`가 RDP/VNC/SSH 클라이언트 플러그인으로 접속해 **Guacamole 프로토콜**로 변환 · 브라우저까지 WebSocket(대체 HTTP 터널) | 없음 | 서버가 화면 · 입력을 봄 | **Apache-2.0** | [확인] [gu-arch] [gh-api] |

---

## 4. 종합

### A. 비교 표

| 제품 | 모델 | 전송 | 직접 연결 방식 | 릴레이 | 코덱 | 입력 · 음성 분리 | 라이선스 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Chrome Remote Desktop | 자체 화면 | WebRTC(SRTP · SCTP 데이터 채널) | ICE(STUN) | Google TURN(UDP→TCP) | VP8 · VP9 · AV1 · H.264(GPU) | event/control 채널 · 음성 트랙 · 커서 모양 별도 | BSD-3 |
| RustDesk | 자체 화면 | UDP(KCP) · TCP · WebRTC 경주 | UDP/TCP 홀펀칭 · ICE | hbbr(TCP · WS) | VP8 · VP9 · AV1 · H.264/5(HW) | 메시지 종류 다중화 · 커서 별도 | AGPL-3.0 |
| Microsoft RDP | OS 기본 | TCP + RDP-UDP(R/L · FEC) | (Azure만 ICE) | (Azure TURN) | RDPEGFX(AVC444 · Progressive · ClearCodec 등) | fast-path 입력 · 포인터 PDU · 음성 DVC(손실 허용 판) | 명세 공개 · 특허 별도 |
| Apple 화면 공유 HP | OS 기본 | UDP 5900~5902 | 없음 | 없음 | 확인 못 함(4:4:4 · HDR) | 확인 못 함 | 비공개 |
| Parsec | 자체 화면 | BUD(UDP · DTLS 1.2) | STUN 홀펀칭(97%) | 엔터프라이즈 릴레이 | H.264(HW) | 확인 못 함 | 비공개 |
| Sunshine/Moonlight | 자체 화면 | RTP/UDP + ENet + RTSP | 없음(포트 개방) | 없음 | H.264 · HEVC · AV1(HW/SW) [추정] | ENet 신뢰 채널(종류별) · 1 ms 묶음 | GPL-3.0 |
| AnyDesk | 자체 화면 | TLS 1.3(TCP) | TCP 7070 직접 | 자사 망 | DeskRT | 확인 못 함 | 비공개 |
| TeamViewer | 자체 화면 | UDP/TCP · TLS 1.3 | 직접 70% | 라우터망(TCP · HTTP) | 확인 못 함 | 확인 못 함 | 비공개 |
| Tailscale | 터널(L3) | WireGuard/UDP | STUN · 생일 탐침 · PCP 등 | DERP(HTTPS) · peer relay | — | (내용 모름) | BSD-3 |
| iroh / dumbpipe | 터널(L4 · 스트림) | QUIC(noq · 멀티패스 · 데이터그램) | QUIC NAT traversal · QAD | iroh-relay(속도 제한) | — | (내용 모름) | MIT/Apache-2.0 |
| ZeroTier | 터널(L2) | UDP 9993 | 홀펀칭 | 루트 · TCP 릴레이 | — | (내용 모름) | MPL-2.0 + 비자유 |
| frp / rathole / bore | 리버스 프록시 | TCP(·KCP · QUIC · Noise) | frp xtcp만 | 서버가 상시 경유 | — | (내용 모름) | Apache-2.0 / Apache-2.0 / MIT |
| **Nexa Link(현재)** | 터널(L4) | QUIC(후보) | 홀펀칭(direct-only) | 확장 지점만(DR-4) | — | 연결 단위까지만(DR-13) | PolyForm NC |

### B. 업계가 실제로 쓰는 지연 저감 기법

| 기법 | 무엇 | 누가 | 공개 수치 · 효과 | 근거 |
| --- | --- | --- | --- | --- |
| 비신뢰 전송 + 최신 우선 | 늦은 데이터를 재전송 · 순서 대기하지 않고 버림 | RDP-UDP-L · CRD(대기 프레임 교체) · noq 데이터그램 drop | RDP-UDP-L은 "적시성 보존을 위해 재전송을 피함" | [rdp-udp] [crd-enc] [noq-dg] |
| 프레임 건너뛰기 | 캡처/인코딩이 밀리면 밀린 주기를 쌓지 않음 · 변경 영역은 누적 | CRD · RustDesk(fps 하향) | CRD 프레임 간격 15~120 Hz · RustDesk fps 하한 5 | [crd-fs] [crd-enc] [rd-qos] |
| 수신 측 흐름 제어 신호 | 받는 쪽이 처리 못 한 양을 알려 보내는 쪽이 조절 | RDPEGFX `queueDepth` · RustDesk `TestDelay`(대기열 지연 측정) | 초과 지연 150 ms 기준(RustDesk) | [rdp-ack] [rd-qos] |
| 적응형 비트레이트 | 정체 시 비트레이트 먼저 · 그다음 fps | RustDesk · Parsec · CRD(WebRTC) · AnyDesk | Parsec 우선순위 = 지연 > fps > 화질 | [rd-qos] [ps-bud] [crd-tr] |
| 정지 화면 화질 끌어올리기 | 움직임이 멎으면 같은 프레임을 고화질로 재부호화 | CRD top-off · PCoIP build-to-lossless · RemoteFX Progressive | 확인 못 함 | [crd-enc] [pcoip-ultra] [rdp-gfx] |
| FEC | 패리티로 손실 복원(재전송 왕복 없음) | RDP-UDP(블록당 1개) · Sunshine(기본 20%) | Sunshine 기본 20% · RDP 블록 ≤255 | [rdp-udpdt] [ss-cfg] |
| 참조 프레임 무효화 | 손실 시 IDR 대신 손상 참조만 무효화 | Moonlight/Sunshine | 확인 못 함 | [ml-ctl] |
| 하드웨어 인코딩 · 제로 카피 | GPU에서 캡처 → 인코딩 | Parsec · Sunshine · RustDesk(hwcodec) · CRD(H.264 GPU) | Parsec LAN 추가 지연 7 ms(자사) | [ps-tech] [ss-cfg] |
| 무손실 4:4:4 | 글자 번짐 없는 색 표본 | CRD(VP9/AV1 프로파일 1) · RDP AVC444 · Apple HP · Splashtop | — | [crd-enc] [rdp-gfxw] [mac-hp] |
| 커서 로컬 렌더링 | 커서 모양 · 위치를 화면과 따로 보내 받는 쪽이 그림 | CRD · RDP · RustDesk | 확인 못 함 | [crd-ctl] [rdp-ptr] [rd-conn] |
| 입력 별도 채널 · 우선 | 입력을 화면 흐름과 다른 채널로 · 즉시 | CRD event 채널 · RDP fast-path · Moonlight ENet 채널 | Moonlight: 1 ms 묶음이 오히려 큐잉 지연을 줄임 | [crd-evt] [rdp-fpin] [ml-in] |
| 입력 시 캡처 가속 | 입력 직후 캡처 주기를 일시적으로 당김 | CRD `BoostCaptureRate` | 확인 못 함 | [crd-fs] [crd-vs] |
| 음성 손실 허용 채널 | 음성을 별도 · 손실 허용 경로로 | RDP `AUDIO_PLAYBACK_LOSSY_DVC` · CRD Opus 트랙 | — | [rdp-aud] [crd-tr] |
| 지연 기반 혼잡 제어 | 손실 전에 지연 증가로 정체 감지 | WebRTC GCC · Parsec · RDP URCP | GCC = 도착 시간 필터 + 과사용 감지 + 속도 제어 | [gcc] [ps-bud] [rdp-sp] |
| BBR | 병목 대역 · 최소 RTT 모델 기반 · 페이싱 | noq BBRv3 · Google | YouTube 중앙 RTT 53% 감소(요약) / 32%(IETF 98 슬라이드) — 수치 상충 | [bbr] [2차] [bbr-sum] [bbr-98] |
| 패킷 페이싱 | 버스트 대신 고르게 송신 | noq · BBR | — | [noq-cc] [bbr] |
| 경로 MTU · 단편화 회피 | 경로에 맞는 패킷 크기 | QUIC DPLPMTUD(RFC 8899) · RDP-UDP MTU 협상 · Sunshine `packetsize` | RDP-UDP [1132, 1232] | [rfc8899] [rdp-mtu] [ss-cfg] |
| 직접 경로 우선 · 무중단 승격 | 릴레이로 시작 → 직접으로 전환 · 지연 기준 선택 | Tailscale · iroh · RDP Shortpath | Tailscale 직접 9할 이상 | [ts-nat] [ts-nat25] [iroh-v1] [rdp-sp] |
| 연결 이동 · 다중 경로 | 주소가 바뀌어도 연결 유지 · 예비 경로 | QUIC 연결 이동(RFC 9000) · iroh 멀티패스 · RDP Multipath | RDP: 세션당 UDP 3 + TCP 2 경로 | [rfc9000] [noq-blog] [rdp-mp] |
| 여러 전송 경주 | 후보를 동시에 시도해 먼저 된 것 | RustDesk · RDP(first-found) · Tailscale | — | [rd-cli] [rdp-sp] [ts-nat25] |
| TCP-over-TCP 회피 | UDP 원격 트래픽을 TCP 터널에 넣지 않음 | Microsoft 권고 · Cloudflare(QUIC 전환) | "TCP 혼잡 제어 중첩 부담이 RDP를 느리게" | [rdp-sp] [cf-quic] |

### C. Nexa Link에 주는 시사점

#### C-1. 터널 모델에서 지금 적용할 수 있는 것 (원격 프로그램의 바이트는 볼 수 없다는 제약 안)

| # | 기법 | 내용 | 근거 | 원장(DR-14) 위치 |
| --- | --- | --- | --- | --- |
| 1 ★ | **UDP 흐름 = 데이터그램 중계 + 짧은 대기열 · 오래된 것부터 버림** | RDP UDP(3389) · Apple HP(5900~5902)를 QUIC 데이터그램으로 실음 · `send_datagram(drop=true)` · 송신 버퍼를 1 MiB → **수 ms~수십 ms 분량**으로 축소(값은 실측) · 재전송 · 순서 맞춤 없음(RDP-UDP가 R/L 모드 · FEC로 스스로 처리) | [rdp-udp] [rdp-sp] [mac-hp] [noq-dg] [noq-cfg] | 데이터그램 최신 우선 버리기 |
| 2 ★ | **데이터그램 크기 맞추기** | RDP-UDP는 최대 1232바이트(+ACK 헤더) → QUIC 데이터그램 `max_size()`가 이보다 작으면 중계가 깨진다. QUIC 최소 MTU 1200에선 못 담을 수 있다 [추정 — 오버헤드 산술] → 경로 MTU 탐색을 켜고, 담지 못하는 경로에선 **UDP 중계를 하지 말고 거부**해 RDP가 정상적으로 TCP로 떨어지게(조용한 절단 금지) | [rdp-mtu] [noq-dg] [rfc8899] | 경로 MTU 탐색 |
| 3 ★ | **TCP 연결 = 스트림 1개 + 작은 창 + 백프레셔** | 연결끼리 머리 막힘 없음(이미 [01 §3](01-architecture.md) 안) · 대화형 흐름은 `stream_receive_window` · `send_window`를 BDP 기준으로 줄여 터널 안에 쌓지 않음 → RDP의 프레임 ACK(`queueDepth`)나 SSH가 막힘을 빨리 느껴 스스로 건너뜀 [추정 — 실측] · 로컬 소켓 `TCP_NODELAY` [추정] | [rdp-ack] [noq-cfg] [cf-quic] | 적응형 버퍼 |
| 4 ★ | **흐름 우선순위** | 성격별 우선 = UDP 데이터그램(대화형) · SSH · RDP 주 연결 > 대량 전송(파일 복사 등 별도 연결) · `set_priority` · 한계: RDP는 한 TCP 연결 안에 입력 · 화면이 섞여 있어 **입력 · 화면을 실제로 나누는 길은 RDP가 UDP로 옮겨 갈 때뿐**(DVC 전부가 UDP로 이동) → 1번이 사실상 DR-13의 실현 수단 | [rdp-sp] [noq-gh] | 흐름 우선순위 스케줄링 |
| 5 ★ | **혼잡 제어 · 페이싱 선택** | 기본 Cubic ↔ **BBRv3** ↔ (필요 시) 송신 상한을 같은 측정 흐름으로 비교 · 페이싱 켬 · 큰 화면 갱신이 작은 입력 패킷 앞을 막지 않는지가 판정 기준 | [noq-cc] [bbr] [gcc] [ps-bud] | 혼잡 제어 선택 · 페이싱 |
| 6 | 직접 경로 우선 + 무중단 승격 · 빠른 재펀칭 | 릴레이로 시작해 직접으로 옮기는 Tailscale/iroh 방식은 direct-only(DR-4)와 충돌 → direct-only는 "직접 성립 전 원격 데이터 0" 유지 · 경로 변화 감지 시 멀티패스로 즉시 재펀칭 | [ts-nat] [iroh-v1] [noq-blog] | 경로 변화 감지 · 재펀칭 |
| 7 | 압축 기본 끔 | 원격 프로그램 트래픽은 이미 TLS/DTLS · SSH로 암호화 → 재압축 무익(DR-11 ② 확인) | [rdp-mt] [rdp-sp] | 적응형 압축(기본 꺼짐) |
| 8 | 손실 복구(FEC)는 기본 끔 | RDP-UDP가 이미 FEC를 가짐 → 터널 FEC는 중복 · 직접 경로 손실이 큰 환경에서만 실측 후 | [rdp-udpdt] | 순방향 오류 정정 |
| 9 | L3(TUN) 대안은 기록만 | Tailscale식 IP 패킷 터널이면 **TCP도 버려도 안전**(안쪽 TCP가 재전송)하지만 TUN 드라이버 · 관리자 권한 · 메모리가 들고 localhost 모델(DR-1)과 다름 → 채택하지 않되 근거로 남김 | [ts-nat] | — |

**실측이 필요한 의문 3개**: ① mstsc가 `127.0.0.1:13389`로 붙었을 때 UDP 다중 전송을 **같은 localhost 포트의 UDP**로 여는가 ② Apple HP 모드가 localhost 경유로 성립하는가 · 로컬 5900 충돌 ③ 터널 경유 RDP-UDP가 R/L 중 어느 모드로 협상되는가.

#### C-2. 자체 화면 프로토콜을 만든다면

| 구성 요소 | 필요한 것 | 선례 · 차용 후보(라이선스) |
| --- | --- | --- |
| 캡처 | Windows DXGI Desktop Duplication/WGC · macOS ScreenCaptureKit(화면 기록 권한) · Linux X11/PipeWire 포털 · KMS(Wayland는 포털 동의 필요) [추정] | Sunshine 캡처 목록(GPL — 참고만) [ss-cfg] · CRD `DesktopCapturer`(BSD) |
| 인코딩 | 소프트웨어: libvpx(BSD-3) · rav1e(BSD-2) · SVT-AV1(BSD-3-Clear) · openh264(BSD-2) / 하드웨어: OS API(Media Foundation · VideoToolbox · VA-API) [추정] · **FFmpeg은 LGPL-2.1+(일부 GPL)** → 금지 규칙에 걸림 | [gh-api] [ffmpeg-lic] |
| 특허 | H.264/HEVC는 특허 풀 대상 · AV1은 AOM 특허 라이선스 · VP8/VP9는 Google 무상 허락 [추정 — 착수 시 법무 확인] · RDP 명세도 특허 별도 [rdp-gfx] | — |
| 전송 | 화면 = 데이터그램(최신 우선) + FEC/RFI · 입력 = 별도 신뢰 스트림(최우선 · 1 ms 묶음) · 커서 = 모양 캐시 + 위치(수신 측 렌더) · 음성 = Opus(BSD) 데이터그램 · 클립보드/파일 = 낮은 우선 스트림 | CRD 채널 구조(BSD) · Moonlight 기법(GPL — 아이디어만) · noq(Apache) |
| 흐름 제어 | 수신 측 대기열/지연 신호 → 비트레이트 먼저 · fps 나중 · 정지 시 화질 끌어올림 | RustDesk QoS(AGPL — 아이디어만) · CRD top-off(BSD) |
| 입력 주입 · 권한 | Windows `SendInput`(UAC 화면 · 로그인 화면은 서비스/세션 0 처리) · macOS 손쉬운 사용 + 화면 기록 권한 · Linux uinput/libei [추정] | RustDesk `enigo`(AGPL — 참고만) |
| 규모 감각 | RustDesk: 번역 제외 Rust 약 5.8 MB(≈14만 줄 [추정]) + UI 2.6 MB · Chrome `remoting/`: C++ 약 7.2 MB(≈20만 줄 [추정] · libwebrtc 별도) · Sunshine: C++ 4.1 MB | [gh-api] |
| RDP 호환 대안 | 자체 프로토콜 대신 **RDP를 이해하는 터널**(IronRDP, Apache-2.0)로 RDP 안쪽을 다루는 길도 있음 — 단 TLS를 터널이 끝내야 해 종단 간 원칙과 충돌 [추정] | [gh-api] |

#### C-3. 터널 모델 ↔ 자체 화면 모델 대조

| 기준 | 터널(현재 · DR-1) | 자체 화면 프로토콜 |
| --- | --- | --- |
| 속도 상한 | 원격 프로그램 몫 — RDP(UDP · AVC444 · FEC)와 Apple HP는 이미 업계 수준 · 터널은 **더하지 않는 것**이 목표 | 화면 · 입력 · 음성 단위 최적화 가능(DR-12 · 13 완전 적용) — 단 RDP 수준에 도달하는 데 큰 투자 |
| 개발 규모 | 작음(전송 · 신원 · 정책) | 별도 제품 규모(§C-2 · 선례 수십만 줄 [추정]) |
| 유지 부담 | OS 원격 프로그램 갱신을 따라가지 않아도 됨 | OS마다 캡처 · 입력 API · 권한 정책 변화 추적 · 코덱 · GPU 드라이버 호환 |
| 보안 | 내용은 원격 프로그램의 TLS/SSH로 이중 암호 · 터널은 내용을 모름 | 캡처 · 입력 주입 권한을 우리 에이전트가 가짐 → 공격면 · 악용(원격 지원 사기) 대응 필요 |
| 기존 원격 호환 | mstsc · 화면 공유 · ssh 그대로 | 자체 뷰어 필요 · 기존 도구와 별개 |
| 파일 · 메모리(DR-7) | 작게 유지 쉬움(dumbpipe 2 MiB · rathole ~500 KiB 선례) | 코덱 · UI로 커짐(RustDesk 설치본 25 MiB 선례) |

**권고(결정은 사용자가 한다)**: 조사로 보면 RDP와 Apple 고성능 모드는 DR-11~13이 바라는 기법(손실 허용 UDP · FEC · 입력/화면/음성 채널 분리 · 커서 별도 · 4:4:4)을 이미 갖고 있고, 체감 속도를 가장 크게 좌우하는 것은 **그 UDP 경로가 살아 있느냐**다(Microsoft가 TCP 터널을 피하라고 명시). 따라서 **터널을 먼저 완성하되 UDP 데이터그램 경로(C-1 ①②)를 1차 범위의 필수로 올리고**, 자체 화면 프로토콜은 터널 · 측정 흐름이 선 뒤 별도 단계로 결정하는 것을 권한다 — 자체 화면 기능도 같은 QUIC 전송(데이터그램 · 우선순위 · 멀티패스) 위에 얹히므로 버려지는 작업이 없다. 자체 화면으로 가게 되면 구조 참고는 Chrome `remoting/`(BSD-3)과 IronRDP(Apache-2.0)를, RustDesk(AGPL) · Sunshine/Moonlight(GPL) · FFmpeg(LGPL)은 아이디어 참고만 한다.

### D. 차용 가능 / 불가 (우리 규칙: GPL/LGPL 코드 차용 금지 · 퍼미시브만)

| 구분 | 대상 | 라이선스 | 근거 |
| --- | --- | --- | --- |
| **코드 차용 가능** | iroh · noq · dumbpipe | MIT OR Apache-2.0 | [gh-api] |
| | quinn · webrtc-rs · IronRDP · FreeRDP | Apache-2.0 | [gh-api] |
| | Chromium `remoting/`(CRD) | BSD-3-Clause | [crd-lic] |
| | Tailscale 클라이언트 · wireguard-go | BSD-3 · MIT | [gh-api] |
| | frp · rathole · cloudflared · Guacamole / bore | Apache-2.0 / MIT | [gh-api] |
| | libvpx · openh264 · rav1e · SVT-AV1 · nanors · Opus | BSD-3 · BSD-2 · BSD-2 · BSD-3-Clear · MIT · BSD 계열 | [gh-api] [nanors] [opus-lic] |
| **아이디어 · 구조만(코드 불가)** | RustDesk · rustdesk-server | AGPL-3.0 | [gh-api] |
| | Sunshine · Moonlight(qt · common-c) | GPL-3.0 | [gh-api] |
| | Teleport | AGPL-3.0 | [gh-api] |
| | FFmpeg · x264 | LGPL-2.1+(일부 GPL) · GPL-2.0 | [ffmpeg-lic] [gh-api] |
| | ZeroTier `nonfree/` · Boundary | 소스 공개 비자유 · BUSL-1.1 | [zt-lic] [bd-lic] |
| | RustDesk `hwcodec` | 라이선스 파일 없음 | [gh-api] |
| **비공개(공개 문서만)** | Parsec · AnyDesk · TeamViewer · Splashtop · NoMachine · Jump Desktop · DCV · HP Anyware · Apple 화면 공유 | — | — |
| **명세(구현 허락 · 특허 별도)** | MS-RDPBCGR · RDPEUDP(2) · RDPEMT · RDPEGFX · RDPEA | Microsoft Open Specifications | [rdp-gfx] |

**참고할 공개 문서 · 소스 위치**: Tailscale NAT 통과 글 [ts-nat] · Chromium `remoting/protocol/`(WebRTC 전송 · 채널 · 프레임 스케줄러 · 인코더 래퍼) [crd-src] · noq `noq-proto/src/{connection/datagrams.rs, congestion/, connection/pacing.rs, connection/mtud.rs, config/transport.rs}` [noq-gh] · MS-RDPEUDP §1.3 · §3.1.1.3 MTU [rdp-udp] [rdp-mtu] · MS-RDPEMT §1.3 [rdp-mt] · Azure RDP Shortpath 문서(ICE · 포트 · 권고) [rdp-sp] · RustDesk `src/server/video_qos.rs` 머리 주석(QoS 규칙) [rd-qos] · moonlight-common-c `src/InputStream.c` · `ControlStream.c` [ml-in] [ml-ctl] · libp2p NAT 통과 대규모 실측 논문 [p2p-meas].

### E. 직접 연결 비율 — 공개 수치 모음 (DR §2 "약 70~90%" 검증)

| 출처 | 수치 | 성격 | 근거 |
| --- | --- | --- | --- |
| Tailscale(2025-10-15) | 직접 P2P "9할 이상" · "well north of 90%" | 내부 지표 · 일반 조건 | [확인] [ts-nat25] |
| Tailscale NAT 글 | STUN + 방화벽 통과 + 동시 송신만으로 "90% 이상" | 저자 추정 | [확인] [ts-nat] |
| iroh | "대략 10개 중 9개 네트워크 구성" · 데이터 95% 직접 | 문서 · 블로그 | [확인] [iroh-hp] [iroh-v1] |
| Parsec | NAT 통과 97% · 친구 P2P 95% | 자사 | [확인] [ps-tech] |
| TeamViewer | 직접 UDP/TCP 70% | 자사 · 날짜 불명 수치(페이지 2026-05 갱신) | [확인] [tv-sec] |
| libp2p DCUtR | 70% ± 7.1%(440만 회 · 8.5만 네트워크 · 167개국) · TCP ≈ QUIC · 성공의 97.6%가 첫 시도 | 학술 실측 | [확인] [p2p-meas] |

→ "70~90%"는 **기법 수준에 따라 갈리는 범위**로 쓸 수 있다(기본 홀펀칭 ≈ 70% · 생일 탐침 · PCP · IPv6 등을 다 쓰면 ≈ 90%+). 우리 수치는 0단계 시제품에서 실측으로 정한다.

---

## 5. 장단점 · 사용자 불만 요약

| 제품 | 장점 | 단점 · 알려진 불만 |
| --- | --- | --- |
| Chrome Remote Desktop | 설치 쉬움 · 표준 WebRTC · 무손실 4:4:4 | Google 계정 · 서비스 의존 · 고프레임 용도 아님 [추정] |
| RustDesk | 자체 서버 · 다중 전송 · QoS | AGPL · 규모 · Direct IP 평문 |
| RDP | 채널 분리 · UDP · FEC · AVC444 | 홀펀칭 없음 · UDP 실패 시 TCP로 조용히 저하 [2차] |
| Apple HP | 4:4:4 · HDR · 60 fps | Apple silicon · Sonoma 이상 · 75 Mbps 권장 · UDP 필수 |
| Parsec | 저지연 · 97% NAT 통과 | 비공개 · 대칭 NAT · 방화벽 문제 자인 [ps-bud] |
| Sunshine/Moonlight | 저지연 기본값 · FEC · RFI | GPL · 홀펀칭 없음(포트 개방) |
| Tailscale | NAT 통과 깊이 · 무중단 승격 | L3 · TUN · 릴레이 시 성능 저하가 가장 흔한 문제 [ts-conn] |
| iroh | 멀티패스 · 데이터그램 · Rust · 퍼미시브 | 기본값이 처리량 지향 · 공개 릴레이 속도 제한 [iroh-v1] |

## 6. 확인하지 못한 것 (다음 조사 · 실측 후보)

- Chrome Remote Desktop: 직접/릴레이 비율 · 상주 메모리 · 기본 선호 코덱 · 수신 측 지터 버퍼(재생 지연) 설정 · 커서 로컬 렌더링의 실제 동작.
- RDP: 일반 Windows(비 Azure)에서 RDP-UDP 혼잡 제어가 URCP인지 · localhost 경유 UDP 다중 전송의 대상 주소/포트(§C-1 의문 ①) · 클라이언트 커서 로컬 이동 여부(원문은 "서버가 위치를 지시" 수준만 확인).
- Apple 화면 공유: 코덱 · 입력 채널 구조 · 암호화 방식 · localhost 경유 가능 여부.
- Parsec · AnyDesk · TeamViewer · Splashtop: 코덱 · 입력 분리 · 혼잡 제어 내부(비공개).
- RustDesk: 채널별 우선순위 유무 · 공개 직접 연결 비율 · 상주 메모리.
- Tailscale · iroh: 상주 메모리 · 산출물 크기 공식 수치 · iroh가 noq 기본값을 어디까지 바꾸는지(데이터그램 버퍼 · 창 · 혼잡 제어).
- BBR YouTube 수치(53% vs 32%)의 원문 대조(ACM Queue 원문 접근 실패).
- [확인·요약] 표기 항목(NoMachine · Jump · DCV · PCoIP · ZeroTier · Cloudflare · ngrok · Teleport · AnyDesk)의 원문 열람.
- 코덱 특허(H.264 · HEVC · AV1 · VP9) 조건 — 자체 화면으로 갈 때 별도 확인.

## 7. 조사 방법

공식 문서 · 블로그는 웹 열람 도구로, 소스는 GitHub/Gitiles 원문(`gh api` 포함)으로 읽었다. 저장소 크기 · 라이선스 · 릴리스 크기는 GitHub REST API(`repos/*` · `languages` · `releases/latest` · `git/trees`)로 2026-12-24 조회했다. "줄 수"는 받은 파일의 바이트/줄 비율(약 41바이트/줄)로 환산한 **추정**이다.

## 8. 출처

[ts-nat]: https://tailscale.com/blog/how-nat-traversal-works
[ts-nat25]: https://tailscale.com/blog/nat-traversal-improvements-pt-1
[ts-derp]: https://tailscale.com/kb/1232/derp-servers
[ts-conn]: https://tailscale.com/kb/1257/connection-types
[crd-net]: https://support.google.com/chrome/a/answer/16364503?hl=en
[crd-src]: https://chromium.googlesource.com/chromium/src/+/main/remoting/protocol/
[crd-c2c]: https://chromium.googlesource.com/chromium/src/+/main/remoting/protocol/webrtc_connection_to_client.cc
[crd-tr]: https://chromium.googlesource.com/chromium/src/+/main/remoting/protocol/webrtc_transport.cc
[crd-enc]: https://chromium.googlesource.com/chromium/src/+/main/remoting/protocol/webrtc_video_encoder_wrapper.cc
[crd-encf]: https://chromium.googlesource.com/chromium/src/+/main/remoting/protocol/webrtc_video_encoder_factory.cc
[crd-vs]: https://chromium.googlesource.com/chromium/src/+/main/remoting/protocol/webrtc_video_stream.cc
[crd-fs]: https://chromium.googlesource.com/chromium/src/+/main/remoting/protocol/webrtc_frame_scheduler_constant_rate.cc
[crd-ctl]: https://chromium.googlesource.com/chromium/src/+/main/remoting/protocol/host_control_dispatcher.cc
[crd-evt]: https://chromium.googlesource.com/chromium/src/+/main/remoting/protocol/host_event_dispatcher.cc
[crd-cur]: https://chromium.googlesource.com/chromium/src/+/main/remoting/protocol/cursor_shape_stub.h
[crd-lic]: https://chromium.googlesource.com/chromium/src/+/main/LICENSE
[rd-self]: https://rustdesk.com/docs/en/self-host/
[rd-blog]: https://rustdesk.com/blog/rustdesk-vs-vnc
[rd-qos]: https://github.com/rustdesk/rustdesk/blob/master/src/server/video_qos.rs
[rd-rz]: https://github.com/rustdesk/rustdesk/blob/master/src/rendezvous_mediator.rs
[rd-cli]: https://github.com/rustdesk/rustdesk/blob/master/src/client.rs
[rd-conn]: https://github.com/rustdesk/rustdesk/blob/master/src/server/connection.rs
[rd-proto]: https://github.com/rustdesk/hbb_common/blob/main/protos/rendezvous.proto
[rd-hw]: https://github.com/21pages/hwcodec
[rdp-sp]: https://learn.microsoft.com/en-us/azure/virtual-desktop/rdp-shortpath
[rdp-mp]: https://learn.microsoft.com/en-us/windows-365/enterprise/rdp-multipath
[rdp-ports]: https://learn.microsoft.com/en-us/troubleshoot/windows-server/remote/ports-used-by-rds
[rdp-udp]: https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-rdpeudp/fe211d97-92dd-47e6-8fa3-b23f2c1a5af9
[rdp-udpdt]: https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-rdpeudp/d6dc8925-ca52-4045-8451-95a0f58a870e
[rdp-mtu]: https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-rdpeudp/ffbc66ef-e79f-49f7-b208-76d4a68339e8
[rdp-udp2]: https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-rdpeudp2/c1ff35b9-fdb4-474b-ba32-a91ebf047561
[rdp-mt]: https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-rdpemt/5aa61c5c-e864-4ec6-bd80-e1df51555a48
[rdp-gfx]: https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-rdpegfx/da5c75f9-cd99-450c-98c4-014a496942b0
[rdp-gfxw]: https://msdn.microsoft.com/en-us/library/hh537896.aspx
[rdp-ack]: https://msdn.microsoft.com/en-us/library/hh536537.aspx
[rdp-ptr]: https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-rdpbcgr/c4490937-74aa-497c-94e4-17a78015e1a0
[rdp-fpin]: https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-rdpbcgr/16a96ded-b3d3-4468-b993-9c7a51297510
[rdp-aud]: https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-rdpea/40527932-258d-4664-bf5a-e569222e23ed
[mac-hp]: https://support.apple.com/guide/mac-help/mchl1883115d/mac
[mac-ard]: https://support.apple.com/guide/remote-desktop/apdf8e09f5a9/mac
[ps-tech]: https://parsec.app/technology
[ps-bud]: https://parsec.app/blog/a-networking-protocol-built-for-the-lowest-latency-interactive-game-streaming-1fd5a03a6007
[ps-conn]: https://support.parsec.app/hc/en-us/articles/32381460716180-Parsec-Connectivity-Requirements
[ps-relay]: https://support.parsec.app/hc/en-us/articles/4421486318093-Configure-Parsec-Relay-Server
[ss-cfg]: https://docs.lizardbyte.dev/projects/sunshine/latest/md_docs_2configuration.html
[ml-c]: https://github.com/moonlight-stream/moonlight-common-c
[ml-in]: https://github.com/moonlight-stream/moonlight-common-c/blob/master/src/InputStream.c
[ml-ctl]: https://github.com/moonlight-stream/moonlight-common-c/blob/master/src/ControlStream.c
[ml-vq]: https://github.com/moonlight-stream/moonlight-common-c/blob/master/src/RtpVideoQueue.c
[nanors]: https://github.com/sleepybishop/nanors
[ad-perf]: https://anydesk.com/en/performance
[ad-fw]: https://support.anydesk.com/firewall
[tv-sec]: https://www.teamviewer.com/en/global/support/knowledge-base/teamviewer-remote/security/security-statement/
[sp-sec]: https://splashtop.com/api/assets/2WcfKvs6YRyWhNu6mxUVFl/Splashtop_Cloud_Security.pdf
[nx-kb]: https://kb.nomachine.com/?p=11048
[jd-fluid]: https://support.jumpdesktop.com/hc/en-us/articles/360047204251
[dcv-quic]: https://docs.aws.amazon.com/dcv/latest/adminguide/enable-quic.html
[pcoip-ports]: https://anyware.hp.com/node/5968
[pcoip-ultra]: https://anyware.hp.com/products/hp-anyware/2025.03/documentation/architecture-guide/pcoip-ultra
[iroh-hp]: https://docs.iroh.computer/concepts/holepunching
[iroh-v1]: https://iroh.computer/blog/v1
[noq-blog]: https://iroh.computer/blog/noq-announcement
[noq-gh]: https://github.com/n0-computer/noq
[noq-dg]: https://github.com/n0-computer/noq/blob/main/noq-proto/src/connection/datagrams.rs
[noq-cfg]: https://github.com/n0-computer/noq/blob/main/noq-proto/src/config/transport.rs
[noq-cc]: https://github.com/n0-computer/noq/tree/main/noq-proto/src/congestion
[dp-gh]: https://github.com/n0-computer/dumbpipe
[zt-fw]: https://docs.zerotier.com/corporate-firewalls/
[zt-lic]: https://github.com/zerotier/ZeroTierOne/blob/dev/LICENSE.txt
[cf-quic]: https://blog.cloudflare.com/getting-cloudflare-tunnels-to-connect-to-the-cloudflare-network-with-quic/
[cf-cfg]: https://developers.cloudflare.com/tunnel/configuration
[cf-masque]: https://blog.cloudflare.com/zero-trust-warp-with-a-masque/
[ng-tls]: https://ngrok.com/docs/tls/
[frp-gh]: https://github.com/fatedier/frp
[frp-xtcp]: https://gofrp.org/en/docs/features/xtcp/
[rh-gh]: https://github.com/rathole-org/rathole
[bore-gh]: https://github.com/ekzhang/bore
[tp-desk]: https://goteleport.com/docs/enroll-resources/desktop-access/introduction/
[bd-lic]: https://github.com/hashicorp/boundary/blob/main/LICENSE
[gu-arch]: https://guacamole.apache.org/doc/gug/guacamole-architecture.html
[ffmpeg-lic]: https://github.com/FFmpeg/FFmpeg/blob/master/LICENSE.md
[opus-lic]: https://github.com/xiph/opus/blob/main/COPYING
[gcc]: https://datatracker.ietf.org/doc/html/draft-ietf-rmcat-gcc-02
[bbr]: https://datatracker.ietf.org/doc/html/draft-ietf-ccwg-bbr-00
[bbr-sum]: https://blog.acolyer.org/2017/03/31/bbr-congestion-based-congestion-control/
[bbr-98]: https://www.ietf.org/proceedings/98/slides/slides-98-iccrg-an-update-on-bbr-congestion-control-00.pdf
[rfc8899]: https://www.rfc-editor.org/rfc/rfc8899
[rfc9000]: https://www.rfc-editor.org/rfc/rfc9000
[p2p-meas]: https://arxiv.org/abs/2510.27500
[gh-api]: https://docs.github.com/en/rest/repos/repos

| 키 | 설명 |
| --- | --- |
| `gh-api` | GitHub REST API 조회값(2026-12-24): 저장소 라이선스(SPDX) · 언어별 바이트 · 최신 릴리스 산출물 크기 · 트리 파일 크기. 대상 = rustdesk/rustdesk · rustdesk/rustdesk-server · LizardByte/Sunshine · moonlight-stream/* · n0-computer/{iroh, noq, dumbpipe} · fatedier/frp · rathole-org/rathole · ekzhang/bore · apache/guacamole-server · zerotier/ZeroTierOne · tailscale/tailscale · wireguard/wireguard-go · gravitational/teleport · hashicorp/boundary · cloudflare/cloudflared · chromium/chromium(`remoting/`) · webmproject/libvpx · cisco/openh264 · xiph/rav1e · AOMediaCodec/SVT-AV1 · mirror/x264 · quinn-rs/quinn · webrtc-rs/webrtc · freerdp/freerdp · Devolutions/IronRDP · 21pages/hwcodec |
