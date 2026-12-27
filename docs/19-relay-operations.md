# 19 · 릴레이(랑데부) 서버 운영 — 띄우는 법 · 접근 제한 · 판단 근거

> Nexa Link가 상대를 찾는 데 쓰는 **릴레이 서버를 직접 운영하는 방법과 그 판단 근거**. TODO T-39("릴레이 운영 문서 · 릴레이 접근 토큰 · 터널 전용 안내")의 문서 부분이다. 구조 = [01](01-architecture.md) · 결정 = DR-4 · DR-12 · DR-15([10](10-decision-record.md)) · 시험 절차 = [18](18-build-and-test.md) · 실측 경위 = [journal 12-24 §13 · §14](journal/2026-12-24.md) · 남은 실측 = R-3 · R-4([TODO](TODO.md)).
> 작성 2026-12-24. 근거는 로컬 소스 **iroh-relay 1.7.0 · iroh 1.7.0**(`~/.cargo/registry/src/index.crates.io-*/`)이다. 소스와 다른 웹 문서가 있으면 소스를 따른다. **12-25에 `iroh-relay` 1.7.0 실행 파일을 이 PC의 loopback에서 띄워 확인했다**(자체 서명 인증서 · 밖으로 나가는 통신 없음 · [journal §76](journal/2026-12-24.md)) — "확인(12-25)"은 그 결과다. 실제 도메인 · 공인 인증서 · 서로 다른 망으로는 아직 띄워 보지 않았고, 실행으로 확인하지 않은 것은 "미확인"으로 표시한다.

## 1. 요지

- **릴레이가 하는 일**: 두 PC가 서로의 주소를 모를 때 공개 키(ID)로 만나게 해 주고, 홀펀칭 협상 패킷을 전해 준다. 선택적으로 QUIC 주소 발견(QAD — "밖에서 보이는 내 주소")을 알려 준다.
- **하지 않는 일**: direct-only(기본 · DR-4)에서는 **세션 데이터를 나르지 않는다**. 이 PC 실측에서 양방향 8 MiB 전송 중 릴레이 경로 0~4.3 KB(탐침 패킷으로 추정 · §2).
- **지금 상태**: SosomLab의 공용 릴레이를 12-27에 실제 서버에 띄웠다(DR-29 · T-69 · [journal 12-27 §11](journal/2026-12-27.md)) — 프로그램에는 켜는 스위치 `net.public_relay`(기본 꺼짐)와 주소가 들어갔고(`0aeb61d` · `v0.2.0`부터), 이 스위치는 토큰을 보내지 않는다. 공인 인증서로 실제 `nexa-link` 둘이 만나는 것까지 확인했다(두 프로그램은 같은 PC). 그 전의 시험은 iroh `test-utils`의 자체 서명 릴레이와 실제 `iroh-relay` 실행 파일로 했고, 둘 다 127.0.0.1에서만이다. 배포 실행 파일은 릴레이의 TLS 인증서를 정상 검증하므로 **공인 인증서를 단 실제 릴레이가 있어야** 실기 확인(R-3 · R-4)을 할 수 있다.
- **릴레이 접근 토큰**은 설정 `net.relay_token`으로 보낸다(12-24 추가 · `https` 릴레이에서만 · §5-2). 릴레이 쪽의 ID 허용 목록(`access.allowlist`)도 쓸 수 있다(단 ID 표기 변환이 필요).

## 2. 릴레이의 역할과 부담 — 실측 수치로

### 2-1. 흐름

1. 각 끝점은 시작할 때 설정한 릴레이에 WebSocket(HTTPS `/relay`)으로 붙어 **자기 ID로 자리를 잡는다**(홈 릴레이). 이 PC 실측으로 **주소 발견(QAD)이 켜진 릴레이면 0.29초 · 꺼졌으면 3.06초**(각 4회 · 12-25). QAD가 답하지 않으면 iroh가 주소 확인을 3초까지 기다린다(iroh 1.7.0 `src/net_report/defaults.rs`의 `PROBES_TIMEOUT`) — journal §13의 "3.0초"도 이것으로 보인다. UDP가 막힌 망에서도 같은 3초가 들 것으로 추정한다. 릴레이의 QAD를 다른 포트로 옮겼으면 양쪽 PC의 `net.relay_quic_port`를 그 포트로, QAD를 껐으면 `0`으로 맞춘다(기본 7842 · [journal §78](journal/2026-12-24.md)). 이 3초는 `expose`를 켠 뒤 릴레이로 찾을 수 있게 될 때까지에만 든다 — `connect` · `proxy`가 직접 경로를 여는 시간은 늘지 않는다(확인 12-25 · 한 PC).
2. 접속 측은 상대의 **ID + 릴레이 주소**만으로 연결을 건다. 첫 QUIC 패킷은 릴레이를 거쳐 상대에게 간다(실측: 첫 연결 1.05초 · 같은 프로세스의 두 번째 35ms).
3. 양쪽이 릴레이를 통해 직접 주소 후보를 주고받고 홀펀칭한다. 직접 경로가 열리면(실측: 연결 뒤 +5~7ms) 스트림을 직접 경로에 고정한다.
4. 이후 릴레이에는 유휴 유지 신호만 남는다. 릴레이 경로 자체는 닫히지 않는다(Backup 경로로 남음 · journal §13).

### 2-2. 실측(이 PC · loopback · 시험용 릴레이 · journal §14)

| 구간 | 한 끝점이 릴레이 경로로 보낸 양 |
| --- | --- |
| 연결 준비(핸드셰이크 + 홀펀칭 협상) | 11.4~15.6 KB |
| 양방향 4 MiB씩 전송 | **0~4.3 KB**(0 · 1452 · 2904 · 4334바이트 — 1452바이트 단위 · 경로 MTU 탐침으로 추정 · 전송량의 0.05% 이하 · journal §25) |
| 유휴 | 5초에 30바이트(초당 6바이트 · 하루 약 0.5 MB) |

릴레이 서버 자체도 붙어 있는 클라이언트마다 유지 신호를 보낸다 — 소스: iroh-relay 1.7.0 `src/protos/relay.rs`의 `PING_INTERVAL`(15초) + `src/server/client.rs`의 무작위 지연. 이 양은 위 실측에 따로 잡히지 않았다(**미측정**).

### 2-3. 접속 N개일 때의 대략 계산(추정)

위 값은 한 끝점이 보낸 양이다. 릴레이는 받은 것을 상대에게 다시 보내므로 연결 하나당 릴레이 입출력은 대략 **양쪽 합 × 2**로 본다.

| 항목 | 연결 1개 | 동시 유휴 연결 100개 |
| --- | --- | --- |
| 연결 준비(입+출) | 약 45~65 KB(1회) | 동시 재연결 폭주 때 약 4.5~6.5 MB |
| 유휴(입+출) | 약 24 B/s · 하루 약 2 MB | 약 2.4 KB/s · 하루 약 200 MB |
| 세션 데이터 | 0 | 0 |

- 위는 loopback 실측을 선형으로 늘린 **추정**이다. 실제 망에서 직접 경로가 흔들리면 재펀칭 협상이 늘어난다(R-3 · R-5에서 볼 것).
- 대역보다 먼저 닿을 한도는 **동시 접속 수**(끝점마다 TLS + WebSocket 연결 1개를 계속 붙들고 있다)일 것으로 본다 — 접속당 서버 메모리는 **약 160 KB**(확인 12-25 · 이 PC macOS · TLS 접속 0 · 50 · 100 · 200개에서 상주 5.8 · 12.6 · 21.0 · 37.3 MB · 붙어만 있는 상태). 1,000개면 약 160 MB로 추정한다.
- 결론(추정): 개인 · 소규모(끝점 수십~수백) 용도는 가장 작은 VPS로 충분하다. 대역 과금보다 "열린 릴레이가 남에게 쓰이는 위험"(§5-3)이 운영의 주 관심사다.

## 3. 띄우는 방법

### 3-1. 실행 파일 빌드 · 설치

- 실행 파일 이름 = **`iroh-relay`**. `server` 기능이 있어야 빌드된다 — 소스: iroh-relay 1.7.0 `Cargo.toml`의 `[[bin]] name = "iroh-relay"` · `required-features = ["server"]`.
- 공식 README의 빌드 방법(iroh 작업공간에서): `cargo build --profile optimized-release --package iroh-relay --features server` → `target/optimized-release/iroh-relay` — 소스: iroh-relay 1.7.0 `README.md` "Build the server".
- crates.io에서 바로 설치: `cargo install iroh-relay --version 1.7.0 --features server` — 위 `[[bin]]` 선언으로 보아 될 것으로 **추정 · 미확인**(실행해 보지 않았다). 같은 crate의 소스를 `cargo build --release --features server --bin iroh-relay`로 짓는 것은 확인했다(12-25 · 시험 전용 의존만 뺌 · 이 PC에서 2분 30초 · 12.9 MB).
- 판 맞추기: Nexa Link는 iroh `=1.7.0`을 쓴다. 릴레이도 **같은 1.7.0**으로 맞추는 것을 권한다(프로토콜 판 협상이 있으나 판 차이 조합은 미확인).
- 미리 빌드된 배포본: iroh의 GitHub 릴리스 `v1.7.0`에 `iroh-relay-v1.7.0-x86_64-unknown-linux-musl.tar.gz`(정적 링크)가 있다 — 받은 파일의 sha256을 릴리스가 준 값과 대조하고 쓴다(확인 12-27). 컨테이너 이미지는 미확인.

### 3-2. 명령줄

소스: iroh-relay 1.7.0 `src/main.rs`의 `struct Cli`.

| 옵션 | 뜻 |
| --- | --- |
| `--config-path <파일>` (`-c`) | TOML 설정 파일 |
| `--dev` | 평문 HTTP · 포트 3340 · TLS 관련 설정 무시(로컬 개발용) |

- **함정**: `--config-path`로 준 파일이 **없으면 오류 없이 기본 설정으로 뜬다** — 소스: `src/main.rs`의 `Config::load`(`if config_path.exists() … else Ok(Config::default())`). 기본 설정 = TLS 없음 · HTTP `[::]:80` · 접근 `everyone` · 지표 켜짐. 경로 오타 하나로 "아무나 쓰는 평문 릴레이"가 된다 → 서비스 기동 전에 파일 존재를 확인하는 단계를 둔다(§3-6).
- **`RUST_LOG=debug`는 운영에서 쓰지 않는다** — 시작할 때 설정 전체를 찍어 **접근 토큰이 로그에 그대로 남는다**(확인 12-25 · 소스 `src/main.rs`의 `debug!("{relay_config:#?}")`).
- 로그 수준은 환경 변수 `RUST_LOG`(`tracing_subscriber`의 `EnvFilter::from_default_env`) · 출력은 표준 오류.

### 3-3. 설정 파일 주요 항목

소스: iroh-relay 1.7.0 `src/main.rs`의 `struct Config` · `struct TlsConfig` · `struct Limits` · `mod cfg_defaults` · `src/defaults.rs`.

| 키 | 기본값 | 뜻 |
| --- | --- | --- |
| `enable_relay` | `true` | 끄면 중계 없이 QAD만 남는다(홀펀칭 보조 전용). **Nexa Link는 릴레이로 상대를 찾으므로 켜 둔다** |
| `http_bind_addr` | `[::]:80` | HTTP 소켓. TLS가 있으면 여기에는 captive portal 점검(`/generate_204`)만 남고 나머지는 HTTPS로 간다 |
| `tls.https_bind_addr` | `http_bind_addr`의 IP + **443** | HTTPS(`/relay` · `/ping` · `/generate_204` · `/healthz`) |
| `tls.quic_bind_addr` | HTTPS IP + **7842** | QAD용 QUIC(UDP) — `defaults.rs`의 `DEFAULT_RELAY_QUIC_PORT = 7842` |
| `enable_quic_addr_discovery` | `false` | QAD 켜기. TLS가 없으면 기동 오류 |
| `tls.cert_mode` | — | `Manual` · `LetsEncrypt` · `Reloading` |
| `tls.hostname` | — | 인증서 이름(LetsEncrypt 필수) · `relay_urls`를 안 주면 여기서 `https://<이름>/`을 만든다 |
| `tls.cert_dir` | 현재 작업 폴더 | LetsEncrypt 캐시 / Manual 기본 파일 자리(`default.crt` · `default.key`) |
| `tls.manual_cert_path` · `tls.manual_key_path` | `<cert_dir>/default.crt` · `default.key` | Manual · Reloading에서 읽는 파일 |
| `tls.contact` | — | LetsEncrypt 연락 메일(필수) |
| `tls.prod_tls` | `true` | LetsEncrypt 운영(`true`) / 스테이징 서버 |
| `access` | `"everyone"` | 접근 제어(§5-1) |
| `limits.client.rx.bytes_per_second` · `max_burst_bytes` | 없음(무제한) | 클라이언트당 수신 속도 제한(토큰 버킷) |
| `limits.accept_conn_limit` · `accept_conn_burst` | 없음 | **구현되지 않음 — 설정해도 효과 없음**(소스: `src/server.rs`의 `struct Limits` 주석 "Not currently implemented") |
| `enable_metrics` | `true` | 지표 서버 |
| `metrics_bind_addr` | `http_bind_addr`의 IP + **9090** | 지표 소켓 |
| `key_cache_capacity` · `listen_backlog` | 라이브러리 기본 · 1024 | 키 캐시 · 대기열 |
| `relay_urls` | `tls.hostname`에서 유도 | 클라이언트가 이 릴레이에 다는 URL. 없으면 릴레이 프로토콜 v3가 꺼진다(경고 로그) |
| `min_protocol_version` | 가장 오래된 판 | `"iroh-relay-v3"`로 두면 악의적 릴레이가 클라이언트 핸드셰이크 서명을 이 릴레이에 재사용하는 것을 막는다(소스 주석) · `relay_urls` 필요 |

- 공식 README의 "dev mode with QUIC address discovery" 절은 QUIC 포트를 **7824**로 적었지만 소스 상수는 **7842**다 → 소스를 따른다.

### 3-4. 최소 설정 예 — 자동 인증서(권장안)

`relay.example`(A/AAAA 레코드 → 192.0.2.10)을 가정한다. **이 설정의 키 이름과 값 형식으로 기동하는 것을 확인했다**(12-25 · 주소를 loopback으로 바꾸고 인증서 발급 주소는 이 PC의 닫힌 포트로 돌렸다). 실제 인증서도 이 형식으로 발급됐다(확인 12-27 · 기동 11초 만에 · 자동 갱신은 미확인).

```toml
# /etc/iroh-relay/config.toml
enable_relay = true
enable_quic_addr_discovery = true          # QAD(UDP 7842) — 홀펀칭에 "밖에서 보이는 주소"를 준다
relay_urls = ["https://relay.example/"]
min_protocol_version = "iroh-relay-v3"      # 1.7.0 클라이언트가 붙는 것을 확인(12-25) · relay_urls나 tls.hostname이 없으면 기동 실패

# 터널 전용: Nexa Link 기기만(§5). ID는 iroh EndpointId 표기(§5-2 참고).
access.allowlist = ["<endpoint-id-1>", "<endpoint-id-2>"]

# 지표는 밖에 열지 않는다(인증 없음 · §3-7)
metrics_bind_addr = "127.0.0.1:9090"

[tls]
cert_mode = "LetsEncrypt"
hostname = ["relay.example"]
contact = "admin@relay.example"
cert_dir = "/var/lib/iroh-relay"

[limits.client.rx]
bytes_per_second = 8192                     # 12-27 실측으로 정함 · 근거는 §5-3
max_burst_bytes = 65536
```

### 3-5. TLS 인증서 준비

| 방식 | 확인된 사실(소스) | 운영 메모 |
| --- | --- | --- |
| `LetsEncrypt` | ACME 자동 발급 · `tokio-rustls-acme` · 검증 방식 **TLS-ALPN-01**(소스: `src/server/http_server.rs`의 "received TLS-ALPN-01 validation request") · `tls.hostname` · `tls.contact` 필수 · 캐시는 `cert_dir` · ACME 디렉터리는 `IROH_RELAY_ACME_URL`로 바꿀 수 있다 | TLS-ALPN-01이므로 **TCP 443이 밖에서 바로 닿아야** 발급된다(앞단 TLS 종단 프록시를 두면 깨질 것으로 추정). `--dev`와 함께 못 쓴다 |
| `Manual` | 시작할 때 PEM 인증서 · 키를 한 번 읽는다 | 다른 도구(certbot 등)로 받은 인증서. 갱신 뒤 재시작 필요(추정) |
| `Reloading` | Manual과 같은 파일을 주기적으로 다시 읽는다(소스: `src/main.rs`의 `reloading_resolver(…, DEFAULT_CERT_RELOAD_INTERVAL)`) | 외부 갱신 도구와 짝지을 때 권장. 주기 = **24시간**(소스: `src/server/resolver.rs`의 `DEFAULT_CERT_RELOAD_INTERVAL`) — 만료 하루 전까지는 새 인증서를 놓아 둔다 |

- 클라이언트(Nexa Link 배포본)는 자체 서명을 받지 않는다 → **공인 CA가 서명한 인증서**여야 한다. Nexa Link가 쓰는 신뢰 저장소(내장 루트 / OS 저장소)가 어느 것인지는 **미확인**(iroh `CaTlsConfig` 기본값을 따름).

### 3-6. 열 포트

| 포트 | 용도 | 열지 여부 |
| --- | --- | --- |
| TCP 443 | `/relay`(WebSocket) · 지연 탐침 · ACME TLS-ALPN-01 | **필수** |
| UDP 7842 | QAD(`enable_quic_addr_discovery = true`일 때) | **강하게 권장** — 닿지 않으면 릴레이에 붙는 데 약 3초가 더 든다(§2-1) |
| TCP 80 | captive portal 점검(`/generate_204`) — 서버는 TLS가 있어도 HTTP 소켓을 항상 띄운다 | 선택 · 클라이언트가 이것을 얼마나 쓰는지 미확인 |
| TCP 9090 | 지표 | **밖에 열지 않는다**(loopback 또는 방화벽 차단) |

- 클라이언트 쪽 설정은 릴레이 URL에서 QAD 포트를 기본 7842로 잡는다(소스: iroh-relay 1.7.0 `src/relay_map.rs`의 `impl From<RelayUrl> for RelayConfig` → `RelayQuicConfig::default()`). 서버에서 QAD를 꺼도 연결은 되지만 릴레이에 붙기까지 약 3초가 걸린다(확인 12-25 · 켜면 0.29초).
- Nexa Link는 `presets::Minimal`로 끝점을 만든다(`crates/nlink-iroh/src/lib.rs` `bind_inner`) — 이 구성에서도 QAD 탐침이 돈다(확인 12-25 · 끝점 2개에 `qad_connections` 2).

### 3-7. 서비스로 돌리기(Linux systemd 예 — 기동 확인 12-27)

그대로 쓸 파일(설정 본보기 · 서비스 정의 · 점검 스크립트)과 운영자용 영어 안내는 [packaging/relay](../packaging/relay/README.md)에 있다(12-27 · DR-29). 실행 파일 자리는 거기서는 `/opt/iroh-relay`다. 이 문서는 그 근거를 적는다.

아래 예에 제한을 더한 것으로 실제 서버에서 기동을 확인했다. 더한 것 = `CapabilityBoundingSet` · `NoNewPrivileges` · `ProtectSystem=strict` · `ProtectHome` · `PrivateTmp` · `StateDirectoryMode=0700` · `MemoryMax`. `KillSignal=SIGINT`의 종료 동작은 아직 보지 못했다.

```ini
# /etc/systemd/system/iroh-relay.service
[Unit]
Description=iroh relay for Nexa Link
After=network-online.target
Wants=network-online.target

[Service]
User=iroh-relay
ExecStartPre=/usr/bin/test -f /etc/iroh-relay/config.toml   # §3-2 함정: 파일이 없으면 기본(평문 · 개방)으로 뜬다
ExecStart=/usr/local/bin/iroh-relay --config-path /etc/iroh-relay/config.toml
AmbientCapabilities=CAP_NET_BIND_SERVICE                     # 443 · 80 바인딩
Environment=RUST_LOG=info                                    # debug는 토큰을 찍는다(§3-2)
KillSignal=SIGINT                                            # SIGTERM은 정리 없이 끝난다(아래)
StateDirectory=iroh-relay                                    # /var/lib/iroh-relay (ACME 캐시)
Restart=on-failure

[Install]
WantedBy=multi-user.target
```

- 기동 확인: `curl -s https://relay.example/healthz`(경로는 소스 `src/server.rs`의 `request_handler(Method::GET, "/healthz", …)` · 응답 = `{"status":"ok","version":"1.7.0","git_hash":"unknown"}` · 확인 12-25). TLS를 켜면 **HTTPS에만** 있다 — HTTP 소켓의 `/healthz`는 404다.
- 지표: 9090 소켓은 **경로와 무관하게** OpenMetrics 텍스트를 돌려주고 인증이 없다(소스: iroh-metrics 1.0.3 `src/service.rs`의 `handler`). 주요 계수는 iroh-relay 1.7.0 `src/server/metrics.rs` — `bytes_sent` · `bytes_recv` · `accepts` · `disconnects` · `unique_client_keys` · `send_packets_dropped` · `bytes_rx_ratelimited_total` · `conns_rx_ratelimited_total` · `qad_connections` 등.
- 종료는 Ctrl-C(SIGINT)를 받으면 정리한다(소스: `src/main.rs`의 `tokio::signal::ctrl_c`). **SIGTERM은 처리하지 않아 정리 없이 바로 끝난다**(확인 12-25 · SIGINT = 종료 코드 0 · SIGTERM = 143). systemd 기본 종료 신호는 SIGTERM이라 위 예에 `KillSignal=SIGINT`를 넣었다(systemd로는 미확인).
- **재시작해도 기기 쪽은 손댈 것이 없다**(확인 12-25 · 평문 loopback): 릴레이를 껐다 켜니 떠 있던 `expose`가 스스로 다시 붙었고(1초 안), 직접 경로로 이어진 `connect`는 릴레이가 꺼진 뒤 5초 동안 끝나지 않았다. 릴레이가 없는 동안에는 `warning: relay … is not reachable yet (retrying)`이 되풀이해 나온다.

## 4. Nexa Link에서 쓰기

```bash
# 제공 측 PC와 접속 측 PC 양쪽에 같은 릴레이를 준다
nexa-link expose --relay https://relay.example
nexa-link connect <peer-id> rdp --relay https://relay.example
# 또는 설정으로(쉼표 목록 · 빈 값 = 릴레이 없음)
#   settings.conf:  net.relay=https://relay.example
```

- **양쪽 동일 지정이 필요한 까닭(코드 사실)**: 접속 측은 상대의 홈 릴레이를 **자기 설정의 첫 번째 릴레이로 가정**한다 — `crates/nexa-link/src/run.rs`에서 `PeerAddr { relay: settings.relay.first().cloned(), … }`. 그러므로 목록을 여러 개 줄 때도 **첫 항목을 양쪽에서 같게** 둔다.
- 설정 검사(`crates/nlink-agent/src/settings.rs`의 `relay_url_ok` · `--relay`도 같은 검사): `https://`이거나, 평문 `http://`이면 **이 PC 자신(loopback)** 일 때만 받는다(12-25 · 보안 검토 L-7 — 평문 릴레이로는 기기 ID와 누가 누구와 이어지려는지가 길목에서 보인다). `--dev` 릴레이를 다른 PC에 두고 시험하려면 TLS를 붙이거나 양쪽 PC에서 그 PC로 포트를 넘겨(`ssh -L 3340:127.0.0.1:3340 <릴레이 PC>`) `http://127.0.0.1:3340`으로 쓴다(포트 넘기기 방식은 미확인).
- **확인 방법**
  0. 릴레이에 붙었는지부터 본다(12-24 추가): `expose` · `connect`는 붙으면 표준 출력에 `relay ready <url>`을 내고, 릴레이가 거절하면(토큰 · 허용 목록) 표준 오류에 `warning: relay <url> refused this device …`, 10초 안에 어느 릴레이에도 붙지 못하면 `warning: no relay connected after 10s …`를 낸다. **홈 릴레이 주소가 보인다는 것은 붙었다는 뜻이 아니다** — 거절돼도 주소는 나온다(시험으로 확인 · journal §30).
  1. 두 PC에 같은 `--relay`를 주고 `connect`를 건다. 표준 출력에 `path direct <peer>`가 나오면 직접 경로가 성립한 것이다(`run.rs`의 `route_ready`).
  2. 직접 경로가 끝내 없으면 direct-only는 연결하지 않고 `no direct path to the peer (direct-only: session data never goes through a relay)`로 끝난다 — 릴레이로 데이터를 흘리지 않는 것이 정상 동작이다.
  3. 릴레이 쪽에서는 지표 `bytes_recv`가 연결당 수십 KB 안에서 멈추는지 본다(대량 전송 중 늘지 않아야 한다 · §2-2).
- UDP: 기본 `udp.direct_guard=selected`(DR-26)라 직접 경로가 선택돼 있는 동안 UDP 데이터그램이 나간다. 직접 경로가 죽는 순간에는 송신 대기열 하나(`udp.send_buffer_bytes` · 기본 64 KiB)만큼이 릴레이로 올 수 있다(종단 간 암호화). `strict`로 두면 릴레이 경로가 열려 있는 한 UDP를 버린다(RDP 등은 TCP로 동작). 어느 쪽인지는 양쪽의 `udp sending` · `udp held` 줄로 본다.

## 5. 접근 제한(터널 전용)

### 5-1. 릴레이 서버가 제공하는 접근 제어

소스: iroh-relay 1.7.0 `src/main.rs`의 `enum AccessConfig` · `README.md` "Access control". 판정은 **연결마다 한 번**(`src/server.rs`의 `trait AccessControl::on_connect` — "Called once per incoming connection, before the connection is registered"). 거부된 끝점은 릴레이에 자리를 잡지 못한다.

| 방식 | 설정 | 판정 근거 | 성질 |
| --- | --- | --- | --- |
| 모두 허용(기본) | `access = "everyone"` | — | 공개 릴레이 |
| ID 허용 목록 | `access.allowlist = ["<id>", …]` | 접속 끝점의 EndpointId(핸드셰이크로 증명된 공개 키) | 위조 불가 · 기기 추가 때마다 설정 갱신 + 재시작(설정 재적재 기능은 미확인) |
| ID 차단 목록 | `access.denylist = ["<id>"]` | 같음 | 공개 + 일부 차단 |
| 공유 토큰 | `access.shared_token = ["t1", "t2"]` · 또는 환경 변수 `IROH_RELAY_ACCESS_TOKEN`(값 하나 · 설정 파일보다 우선) | `Authorization: Bearer <토큰>` 헤더 또는 `?token=` 쿼리 | 빈 목록 · 빈 문자열이면 기동 실패 · **폐기는 설정 변경 + 재시작뿐**(README Note) |
| HTTP 콜아웃 | `access.http.url` · `access.http.bearer_token`(또는 `IROH_RELAY_HTTP_BEARER_TOKEN`) | 연결마다 POST · 헤더 `X-Iroh-Endpoint-Id` · 응답 `200` + 본문 `true`일 때만 허용 | 동적 목록 · 외부 서비스 필요 · 콜아웃 실패 = 거부 |

- **이 접근 제어는 QAD(UDP 7842)에 적용되지 않는다**(확인 12-25: 토큰이 틀려 릴레이가 거절한 끝점 둘도 `qad_connections` 2 · `accepts` 0). 아무나 "밖에서 보이는 내 주소"를 물을 수 있다는 뜻이고, 중계는 되지 않는다.
- 확인(12-25): 공유 토큰은 목록의 어느 값이든 통하고 틀리거나 없으면 거절 · 빈 목록이면 기동 실패 · 환경 변수가 설정 파일보다 우선. ID 허용 목록은 `nexa-link relay-id`의 출력을 그대로 넣어, 목록에 있는 기기만 만났다(실제 `nexa-link` 실행 파일).

### 5-2. Nexa Link가 지금 지원하는 것 · 하지 않는 것

| 수단 | 지금 | 근거 |
| --- | --- | --- |
| ID 허용 목록 | **코드 변경 없이 사용 가능** — 단 표기 변환 필요 | Nexa Link 기기 ID는 iroh 공개 키와 같은 32바이트다(`crates/nlink-iroh/src/lib.rs`의 `local_id` = `PeerId::from_bytes(*self.ep.id().as_bytes())`). 그러나 사용자에게 보이는 표기는 `nl` 접두 + 자체 인코딩 + 검사 문자(`crates/nlink-core/src/id.rs`)이고, 릴레이 설정은 iroh `PublicKey`의 문자열(`decode_base32_hex` — iroh-base `src/key.rs`)을 받는다 → 변환은 `nexa-link relay-id [<peer-id>]`(12-24 추가 · iroh가 끝점 ID를 쓰는 글과 같음을 시험으로 고정) |
| 공유 토큰 | **지원**(12-24) — `settings.conf`의 `net.relay_token=<토큰>` | 어댑터가 `RelayMode::Custom(RelayMap::from_iter(urls).with_auth_token(…))`로 넘긴다(`crates/nlink-iroh/src/lib.rs` `bind_inner`) · 릴레이 URL에 `http://`가 섞이면 거절 · `config` 출력은 `<hidden>` · 명령줄 옵션은 두지 않았다(프로세스 목록에 보인다) · 시험 = `tests/relay.rs`의 토큰 릴레이(맞는 토큰만 만남) |
| HTTP 콜아웃 | 클라이언트 쪽 변경 불필요(서버가 ID로 묻는다) | 콜아웃 서비스는 우리가 만들지 않았다 |

**토큰 지원의 구현 근거**(12-24 구현됨 · 아래는 설계 당시의 메모) — iroh 1.7.0이 이미 받는 자리가 있다.
- iroh가 `RelayMap` · `RelayConfig`를 다시 내보낸다(iroh 1.7.0 `src/lib.rs`의 `pub use iroh_relay::{RelayConfig, RelayMap, …}`) · `RelayMode::Custom(RelayMap)`(`src/endpoint.rs`).
- `RelayMap::with_auth_token(token)` / `RelayConfig::with_auth_token(token)`(iroh-relay 1.7.0 `src/relay_map.rs`) — 네이티브에서는 WebSocket 업그레이드 요청의 `Authorization: Bearer` 헤더로 보낸다.
- 어댑터: `BindOptions`에 `relay_token: Option<String>`을 더하고 `RelayMode::custom(urls)` 대신 `RelayMode::Custom(RelayMap::from_iter(urls).with_auth_token(t))`(`RelayMap::from_iter`가 `RelayUrl`을 받는 것은 iroh 1.7.0 `RelayMode::custom` 구현이 같은 호출을 쓰는 것으로 확인).
- wrapper: 설정 키 하나(예: `net.relay_token` · DR-15 "기법 하나 = 키 하나") + 설정 레지스트리 등재 + 시험 1개 이상. 토큰은 비밀이므로 `nexa-link config` 출력 · 로그에 찍지 않는다 · 토큰이 있는데 릴레이 URL이 `http://`면 거부(평문 유출 방지).
- 운영 편의: 기기 ID를 릴레이 표기로 내는 명령 = `nexa-link relay-id [<peer-id>]`(구현됨) — 허용 목록 운영에 쓴다.

### 5-3. 공개 릴레이가 되는 위험과 완화

- **위험**: iroh-relay는 Nexa Link 전용이 아니라 **범용 iroh 릴레이**다. `access = "everyone"`(기본)이면 iroh를 쓰는 아무 프로그램이 이 서버를 데이터 중계에 쓸 수 있다 — Nexa Link의 direct-only는 우리 클라이언트의 약속일 뿐 서버를 보호하지 않는다. 결과는 대역 · 비용 소모와 남의 트래픽이 이 서버 IP에서 나가는 문제다.
- **완화(권장 순)**
  1. **ID 허용 목록** — 위조 불가 · 지금 코드로 가능 · "터널 전용"에 가장 맞는다. 단점은 기기 추가 때 갱신 + 재시작.
  2. **공유 토큰** — 기기 추가가 쉽다(토큰 배포). 단점: 토큰을 가진 누구나(설정 파일 유출 포함) 쓸 수 있고 폐기는 재시작뿐 · Nexa Link 코드 변경 필요(§5-2).
  3. **클라이언트당 수신 속도 제한**(`limits.client.rx`) — 접근 제어를 뚫거나 허용된 기기가 오용해도 중계량에 상한을 건다. direct-only가 릴레이로 쓰는 양은 연결 준비 십여 KB · 유휴 초당 수 바이트이므로(§2-2) 낮은 값(예: 64 KiB/s)으로도 지장이 없다: 이 PC에서 직접 경로까지 걸린 시간이 64 · 16 KiB/s(순간 허용량은 그 4배)와 8 KiB/s(순간 허용량도 8 KiB)에서 약 50ms로 같았고, 4 KiB/s(순간 4 KiB)에서 230~260ms · 2 KiB/s에서 290~380ms로 늘었다(각 3회 · 12-25). **12-27에 8 KiB/s · 순간 64 KiB로 정했다**(`f43a935` · 공용 릴레이에도 적용): 한 기기가 한 번 만나는 데 약 9 KB를 보내고, 2 KiB/s · 순간 16 KiB까지는 만나는 시간이 165~265ms로 차이가 없고 버려진 패킷도 없었다. 1 KiB/s · 순간 8 KiB부터 릴레이가 패킷을 버렸다(각 5회 · [journal 12-27 §25](journal/2026-12-27.md)). 한 기기가 여러 기기를 동시에 받는 경우는 재지 않았다 — 그런 서버라면 올린다. 단 `limited` 모드(T-37 · 속도 제한 릴레이)를 쓰게 되면 다시 정해야 한다.
  4. 지표(9090)는 밖에 열지 않는다 · 동시 접속 수 제한(`accept_conn_limit`)은 구현돼 있지 않으므로 기대하지 않는다(필요하면 방화벽 · 앞단에서).

## 6. 보안 관점

| 릴레이가 볼 수 있는 것 | 근거 |
| --- | --- |
| 붙은 끝점의 ID(공개 키)와 접속 IP · 포트 · 접속 시각 | 접근 제어가 ID로 판정 · TCP 연결 |
| **누가 누구와 연결하려는지**(보내는 쪽 ID → 받는 쪽 ID) · 패킷 크기 · 시각 | 프로토콜 메시지 `ClientToRelayMsg::Datagrams { dst_endpoint_id, … }` · `RelayToClientMsg::Datagrams { remote_endpoint_id, … }`(iroh-relay 1.7.0 `src/protos/relay.rs`) |
| QAD를 쓰면 각 끝점의 바깥 주소 | QAD의 목적 자체 |
| 홀펀칭 협상이 오가는 시점(협상 내용은 QUIC 안에 있다 — 암호화) | 연결 준비 11~16 KB가 릴레이를 지남 |

| 릴레이가 볼 수 없는 것 · 할 수 없는 것 | 까닭 |
| --- | --- |
| 세션 내용 | 릴레이가 나르는 것은 두 끝점 사이 QUIC 패킷이다 — 종단 간 암호화(TLS 1.3 · 키 = 기기 비밀 키). direct-only에서는 세션 데이터가 애초에 릴레이를 지나지 않는다 |
| 다른 기기 사칭 | 상대 ID = 공개 키이고 연결 핸드셰이크에서 증명된다(비밀 키 없이는 불가) |
| Nexa Link 허용 목록(서비스별 허용) 우회 | 허용 판정은 제공 측 에이전트가 인증된 상대 ID로 한다(core · 보호의 기본선 · DR-15) — 릴레이는 그 판정에 끼지 않는다 |

**릴레이가 악의적이면 가능한 일**: 연결 방해(패킷 버림 · 지연 · 접속 거부 = 서비스 거부) · 메타데이터 수집(누가 언제 누구와) · 거짓 QAD 주소로 홀펀칭 실패 유도(결과는 연결 실패 · 지연이지 가로채기는 아니다 — 추정) · 클라이언트 핸드셰이크 서명을 다른 릴레이에 재사용 시도(받는 릴레이가 `min_protocol_version = "iroh-relay-v3"` + `relay_urls`로 막는다 · 소스 주석).
**불가능한 일**: 내용 열람 · 변조된 데이터를 정상으로 통과시키기 · 허용 목록 우회.

→ 운영 판단: 메타데이터가 민감하면 **남의 공용 릴레이 대신 자기 릴레이**를 쓰는 것이 이 문서의 존재 이유다. 릴레이 로그(`RUST_LOG`)와 지표에 ID · IP가 남을 수 있으므로 보존 기간을 정한다. 확인(12-25): `RUST_LOG=info`에서 기기가 떠날 때와 거절될 때마다 WARN 줄이 남는다 — 떠날 때는 **접속 IP · 포트와 기기 ID 앞 10자리**, 거절은 IP · 포트. 아무 문제 없이 떠나도 WARN이다. `debug`는 접근 토큰까지 찍는다(§3-2).

## 7. 남은 일(체크리스트)

- [x] 실제 서버(공인 주소 · 공인 인증서)에 `iroh-relay` 1.7.0을 띄워 §3-4 설정이 기동하는지 — 12-27(LetsEncrypt 발급 · `/healthz` · 실제 `nexa-link` 둘이 만남)
- [ ] 인증서 자동 갱신 · systemd 종료 동작 확인
- [ ] 공용 릴레이의 접근 제한 · 로그 보존 기간 · 판 올리기 책임 정하기([journal 12-27 §11](journal/2026-12-27.md))
- [ ] 서로 다른 망의 PC 2대로 직접 연결 성립 여부 · 걸리는 시간(R-3) · 릴레이를 지나는 바이트(연결당 · 유휴 · 재펀칭 · R-4)를 실제 릴레이 지표로 확인
- [ ] 동시 접속 상한 실측(접속당 메모리는 ✅ 12-25 약 160 KB · 200개까지 · §2-3)
- [ ] 클라이언트당 수신 속도 제한 — 값은 정함 ✅ 12-27(8 KiB/s · 순간 64 KiB · §5-3) · 남은 것 = 서로 다른 망 · 여러 연결 동시
- [x] Nexa Link 토큰 지원 — `net.relay_token`(12-24 · journal §25) · 실제 릴레이의 `access.shared_token`과 맞물림(12-25 · 어댑터 수준 — 배포 실행 파일은 자체 서명을 받지 않아 공인 인증서가 있어야 한다)
- [x] 기기 ID → 릴레이 표기 출력 — `nexa-link relay-id [<peer-id>]`(12-24 · 64자리 소문자 16진 · journal §26)
- [x] QAD 서버 유무가 Nexa Link(`presets::Minimal`) 연결에 주는 영향 — 없으면 붙는 데 약 3초(12-25 · §2-1)
- [x] 접근 제어가 QAD에도 걸리는지 — 걸리지 않는다(12-25 · §5-1) · 허용 목록은 재시작으로 바꾼다: 소스에 설정을 다시 읽는 코드가 없고, 기기는 스스로 다시 붙는다
- [x] SIGTERM 종료 동작 · `/healthz` 응답 형식(§3-7) · 로그에 남는 개인 정보(§6)(12-25)
- [x] `udp.direct_guard` 기본값 결정 — `selected`(DR-26 · 2026-12-26)
- [ ] 운영 지표 감시 항목 정하기(`bytes_recv` 급증 = 오용 신호 · `conns_rx_ratelimited_total` · `unique_client_keys`)
