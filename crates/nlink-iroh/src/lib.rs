//! 전송 어댑터 — `nlink_core::transport`의 포트(trait)를 iroh 1.7로 구현한다(docs/01 §3-1).
//!
//! - 신원: 호출자가 넘긴 32바이트 비밀키(Ed25519). 이 크레이트는 키를 파일에 쓰지 않는다.
//! - 공용 인프라 미사용: n0 공용 릴레이 · 공용 주소 찾기(discovery)를 켜지 않는다. 기본은 릴레이 없음
//!   (직접 주소만)이고, 호출자가 릴레이 URL을 주면 그것만 쓴다.
//! - 연결 협상 이름(ALPN) = [`nlink_core::wire::ALPN`].
//! - 직접 경로 고정: noq의 스트림 경로 고정(`StreamAffinity::Sticky` / `Block`)으로
//!   [`SendStream::restrict_to_direct`]를 구현한다.
//! - 데이터그램: QUIC 데이터그램(RFC 9221). noq는 데이터그램에 경로 고정 수단이 없어
//!   `direct_only` 송신은 "열린 경로가 전부 직접(IP) 경로일 때만" 보낸다([`direct_only_allows`]).

mod seat;

use core::future::{poll_fn, Future};
use core::pin::pin;
use core::task::Poll;
use std::net::SocketAddr;

use futures_core::Stream;
use iroh::endpoint::{
    presets, ConnectError, ConnectWithOptsError, ConnectingError, ConnectionError, PathId,
    QuicTransportConfig, ReadError, SendDatagramError, StoppedError, VarInt, WriteError,
};
use iroh::{
    Endpoint, EndpointAddr, PublicKey, RelayConfig, RelayMap, RelayMode, RelayUrl, SecretKey,
    TransportAddr, Watcher as _,
};
use nlink_core::id::PeerId;
use nlink_core::policy::{Congestion, DatagramGuard, PathState};
use nlink_core::transport::{
    Connection, DatagramError, PeerAddr, RecvStream, SendStream, Transport, TransportError,
    TransportErrorKind, TransportResult,
};
use noq_proto::StreamAffinity;

/// 핸드셰이크 하나에 주는 시간. 넘으면 버린다(신원을 증명하지 않은 상대가 자리를 붙들지 못하게).
const HANDSHAKE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);
/// 한꺼번에 진행하는 핸드셰이크 수. 넘는 시도는 답 없이 버린다.
const MAX_HANDSHAKES: usize = 32;
/// 상대가 한 연결에 함께 열 수 있는 양방향 스트림 수의 기본값(터널로 지나는 TCP 연결 하나 = 스트림 하나).
pub const DEFAULT_MAX_STREAMS: u32 = 64;
/// 오류 글의 길이 상한(글자).
const MAX_DETAIL: usize = 200;

/// 오류 글에서 제어 문자를 빈칸으로 바꾸고 길이를 자른다 — 상대가 정한 글(닫는 사유)이 섞일 수 있어,
/// 터미널 제어열이나 가짜 로그 줄이 그대로 찍히지 않게 한다.
fn clean(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(MAX_DETAIL)
        .collect()
}

/// 스트림 · 연결을 정상 종료할 때 쓰는 응용 오류 코드.
const CODE_NORMAL: u32 = 0;

/// 끝점을 묶을 때의 선택.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct BindOptions {
    /// 쓸 릴레이 URL(예: `https://relay.example`). 비어 있으면 릴레이 없음(직접 주소만 · 기본).
    /// n0 공용 릴레이는 어떤 경우에도 넣지 않는다.
    pub relay_urls: Vec<String>,
    /// 릴레이에 보낼 접근 토큰(토큰 가진 쪽만 받는 릴레이용). 릴레이 URL이 전부 `https://`일 때만
    /// 받는다 — 평문 연결로 토큰을 흘리지 않는다.
    pub relay_token: Option<String>,
    /// 릴레이의 주소 발견(QUIC Address Discovery) UDP 포트. `None` = 라이브러리 기본(7842) · `Some(0)` =
    /// 묻지 않는다 · 그 밖 = 그 포트로 묻는다(목록의 모든 릴레이에 같이 적용).
    ///
    /// 끝점은 릴레이에 붙을 때 이 포트로 "내 바깥 주소가 무엇으로 보이느냐"를 묻고, 답이 없으면 약 3초를
    /// 기다린 뒤에야 릴레이를 쓸 수 있게 된다(iroh 1.7.0 실측 3.03초 ↔ 맞는 포트나 묻지 않음 0.25초).
    /// 릴레이가 다른 포트를 쓰거나 주소 발견을 껐을 때 맞춘다. 묻지 않으면 릴레이가 알려 주는 바깥 주소를
    /// 잃는다(NAT 뒤에서 직접 경로 후보가 줄 수 있다).
    pub relay_quic_port: Option<u16>,
    /// 묶을 UDP 소켓 주소. 비어 있으면 iroh 기본(IPv4 · IPv6 임의 주소 · 임의 포트).
    pub bind_addrs: Vec<SocketAddr>,
    /// 되걸기용 일회용 끝점([`Transport::ephemeral`])이 묶을 주소. 비어 있으면 `bind_addrs`의 IP를 그대로 쓰고
    /// 포트만 임의로 고른다(인터페이스를 고른 선택은 지키고, 새로 필요한 것은 포트뿐이다).
    pub dial_back_bind: Vec<SocketAddr>,
    /// 밖에서 이 끝점에 닿는 주소(사용자가 아는 공인 주소 · 손으로 넘긴 포트). 스스로 알아낸 주소와 함께
    /// 상대에게 알려 직접 경로의 후보로 쓴다 — 서버(STUN · 릴레이)가 없어도 공인 주소를 후보에 넣는 수단.
    /// 비어 있으면 아무것도 더하지 않는다(iroh `Builder::external_addr`).
    pub external_addrs: Vec<SocketAddr>,
    /// 데이터그램 송신 버퍼(바이트 · 대기열의 데이터그램 본문 + 항목당 부대 비용의 합). 가득 차면 새 것을
    /// 넣을 자리가 날 때까지 **가장 오래된 것부터** 버린다. `None` = 라이브러리 기본(noq 1 MiB ·
    /// `noq-proto` `config/transport.rs`의 `TransportConfig::default`). 대화형(RDP UDP)에는 작게
    /// (예: 수십 KiB) 두어 밀렸을 때 낡은 조각이 쌓이지 않게 한다. 값이 한 데이터그램보다 작으면 그보다
    /// 큰 데이터그램은 `TooLarge`가 된다. 끝점 단위 설정이다(iroh `QuicTransportConfigBuilder::
    /// datagram_send_buffer_size` → `Endpoint::builder().transport_config`).
    pub datagram_send_buffer: Option<usize>,
    /// 경로 MTU 탐색 전에 쓸 UDP 페이로드 크기. `None`이면 라이브러리 기본(1200).
    ///
    /// 1200에서는 데이터그램 하나가 최대 1162바이트라 RDP UDP 패킷(1232 + 흐름 번호 4)을 연결
    /// 직후에는 싣지 못한다. 1280이면 1242바이트까지 실린다. 경로가 이 크기를 못 견디면 손실로
    /// 감지해 1200으로 내려간다(noq `TransportConfig::initial_mtu`의 계약 — 최소 MTU는 건드리지
    /// 않는다. 최소 MTU를 올리면 못 견디는 경로에서 복구 없이 끊긴다).
    pub initial_mtu: Option<u16>,
    /// `direct_only` 데이터그램의 판정 방식([`DatagramGuard`]). 기본은 엄격.
    pub datagram_guard: DatagramGuard,
    /// 스트림 하나의 수신 창(바이트). `None`이면 라이브러리 기본(1.25 MB = 100 Mbps × 100ms).
    ///
    /// 상대가 이 스트림으로 "아직 읽히지 않은 채" 보내 둘 수 있는 양의 상한이다. 크면 처리량에
    /// 유리하고, 작으면 터널 안에 쌓이는 양이 줄어 같은 연결의 다른 흐름(입력)이 덜 밀린다.
    pub stream_receive_window: Option<u32>,
    /// 연결 하나가 "보냈지만 아직 확인받지 못한" 채로 둘 수 있는 양의 상한(바이트). `None`이면
    /// 라이브러리 기본(10 MB).
    pub send_window: Option<u64>,
    /// 혼잡 제어 방식([`Congestion`]). 기본은 전송 기본값(noq: CUBIC).
    pub congestion: Congestion,
    /// 상대에게서 아무것도 오지 않을 때 연결을 끊기까지의 초. `None`이면 라이브러리 기본(30초).
    ///
    /// 상대가 닫는다는 말 없이 사라졌을 때(전원 · 망 단절) 이 시간이 지나야 끊긴 줄 안다. 유지 신호는
    /// 라이브러리가 5초마다 보내므로, 그보다 넉넉히 길어야 멀쩡한 연결이 끊기지 않는다.
    pub idle_timeout_secs: Option<u32>,
    /// 상대가 한 연결에 함께 열 수 있는 양방향 스트림 수. `None`이면 [`DEFAULT_MAX_STREAMS`]
    /// (라이브러리 기본은 100). 단방향 스트림은 쓰지 않으므로 언제나 0으로 막는다.
    pub max_streams: Option<u32>,
    /// 연결 하나가 "받았지만 아직 읽히지 않은" 채로 둘 수 있는 양의 상한(바이트 · 모든 스트림 합).
    /// `None`이면 라이브러리 기본(상한 없음) — 신원만 증명한 상대가 연결 하나로 스트림 수 × 스트림 창만큼
    /// 메모리를 붙들 수 있다.
    pub receive_window: Option<u32>,
}

/// 새 32바이트 비밀키를 만든다(운영체제 난수). 저장은 호출자 몫이다.
pub fn generate_secret() -> [u8; 32] {
    SecretKey::generate().to_bytes()
}

/// 비밀키에서 기기 ID(공개키)를 구한다.
pub fn peer_id_of(secret: &[u8; 32]) -> PeerId {
    PeerId::from_bytes(*SecretKey::from_bytes(secret).public().as_bytes())
}
/// 기기 ID를 **릴레이 서버 설정이 받는 표기**(iroh의 끝점 ID 글)로 바꾼다 — 릴레이의 허용 · 차단
/// 목록에 적을 때 쓴다. 공개키로 쓸 수 없는 32바이트면 `None`.
pub fn relay_id_of(id: &PeerId) -> Option<String> {
    PublicKey::from_bytes(id.as_bytes())
        .ok()
        .map(|key| key.to_string())
}

/// iroh 끝점 — [`Transport`] 구현.
#[derive(Debug, Clone)]
pub struct IrohTransport {
    ep: Endpoint,
    /// 데이터그램 송신 버퍼 크기(설정했을 때만) — `max_datagram_size`의 상한에 쓴다.
    datagram_send_buffer: Option<usize>,
    datagram_guard: DatagramGuard,
    /// 진행 중인 핸드셰이크들(수락은 끝난 것만 넘긴다).
    handshakes: std::sync::Arc<
        tokio::sync::Mutex<tokio::task::JoinSet<Option<iroh::endpoint::Connection>>>,
    >,
    /// 되걸기용 일회용 끝점([`Transport::ephemeral`])을 묶을 선택 — 이 끝점의 것에서 묶을 주소의 포트를
    /// 임의로 바꾸고(또는 `dial_back_bind`) 바깥 주소를 비운 것.
    opts: BindOptions,
    trust_test_relay: bool,
    /// 이 끝점에서 뽑은 일회용 끝점들 — 이 끝점을 닫을 때 함께 닫는다. 되건 세션을 맡은 태스크가 중단되면
    /// 제 끝점을 닫지 못하고, 그러면 상대는 유휴 시간 초과까지 세션이 끝난 줄 모른다.
    children: std::sync::Arc<std::sync::Mutex<Vec<Endpoint>>>,
    /// 이 끝점이 일회용 끝점이면, 저를 뽑은 끝점의 목록 — 닫힐 때 거기서 빠진다(닫힌 끝점이 목록에 남아
    /// 메모리를 붙들지 않게 · DR-17).
    listed_in: Option<std::sync::Arc<std::sync::Mutex<Vec<Endpoint>>>>,
    /// 이 끝점의 릴레이 자리 — 같은 신원의 다른 프로그램에 내줬는지([`RelayState::Displaced`]).
    seat: std::sync::Arc<seat::Seat>,
}

// 디버그 출력에 릴레이 토큰이 나오지 않게 한다(있다 · 없다만).
impl core::fmt::Debug for BindOptions {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("BindOptions")
            .field("relay_urls", &self.relay_urls)
            .field(
                "relay_token",
                &self.relay_token.as_ref().map(|_| "<hidden>"),
            )
            .field("relay_quic_port", &self.relay_quic_port)
            .field("bind_addrs", &self.bind_addrs)
            .field("external_addrs", &self.external_addrs)
            .field("datagram_send_buffer", &self.datagram_send_buffer)
            .field("initial_mtu", &self.initial_mtu)
            .field("datagram_guard", &self.datagram_guard)
            .field("stream_receive_window", &self.stream_receive_window)
            .field("send_window", &self.send_window)
            .field("congestion", &self.congestion)
            .field("idle_timeout_secs", &self.idle_timeout_secs)
            .finish()
    }
}

/// 릴레이 하나와의 연결 상태.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RelayState {
    /// 아직 붙는 중이다(실패한 적 없음).
    Connecting,
    /// 붙었다 — 이 릴레이로 상대가 이 기기를 찾을 수 있다.
    Connected,
    /// 붙어 있지만 자리를 내줬다 — 같은 신원의 다른 프로그램이 이 릴레이에 나중에 붙었다. 릴레이는 신원 하나에
    /// 자리 하나만 주므로, 그 프로그램이 떠날 때까지 상대는 이 기기를 릴레이로 찾지 못한다(이미 열린 직접
    /// 경로의 세션은 그대로다). 자리가 돌아오면 `Connected`가 된다.
    Displaced,
    /// 릴레이가 이 기기를 받아 주지 않았다(토큰 · 허용 목록). 다시 해도 같은 결과이므로 사용자가 고쳐야
    /// 한다. 글은 릴레이가 알려 준 까닭(없을 수 있다).
    Denied(String),
    /// 그 밖의 까닭으로 붙지 못했다(다시 시도하는 중). 글은 사람이 읽을 오류.
    Failed(String),
}

/// 릴레이 하나의 상태 보고.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelayReport {
    /// 릴레이 URL.
    pub url: String,
    /// 지금 상태.
    pub state: RelayState,
}

/// `seat_lost(주소)` = 그 릴레이가 이 끝점에 "같은 신원이 또 붙었다"고 알린 상태인가([`seat`] —
/// 릴레이마다 따로 본다).
fn relay_report(
    status: &iroh::endpoint::RelayStatus,
    seat_lost: impl FnOnce(&str) -> bool,
) -> RelayReport {
    let url = status.url().to_string();
    let seat_lost = status.is_connected() && seat_lost(&url);
    RelayReport {
        url,
        state: if status.is_connected() {
            if seat_lost {
                RelayState::Displaced
            } else {
                RelayState::Connected
            }
        } else if let Some(reason) = status.auth_denied_reason() {
            RelayState::Denied(reason.to_owned())
        } else if let Some(error) = status.last_error() {
            RelayState::Failed(error.to_string())
        } else {
            RelayState::Connecting
        },
    }
}

impl IrohTransport {
    /// 릴레이 연결 상태를 지금 한 번 읽는다(진단용 · 지켜보려면 [`Self::watch_relays`]).
    #[must_use]
    pub fn relays(&self) -> Vec<RelayReport> {
        self.ep
            .home_relay_status()
            .get()
            .iter()
            .map(|status| relay_report(status, |url| self.seat.is_lost(url)))
            .collect()
    }

    /// 릴레이 연결 상태를 지켜본다 — 지금 상태로 한 번, 그 뒤로는 바뀔 때마다 `on_change`를 부른다
    /// (주기적으로 깨어나지 않는다). 돌려준 future를 버리면 멈춘다. 릴레이를 쓰지 않으면 빈 목록으로
    /// 한 번 부르고 기다리기만 한다.
    ///
    /// "홈 릴레이 주소가 있다"([`Transport::local_addr`]의 `relay`)는 붙었다는 뜻이 **아니다** — 릴레이가
    /// 거절해도 주소는 나온다. 붙었는지는 이것으로 본다.
    pub fn watch_relays(
        &self,
        mut on_change: impl FnMut(&[RelayReport]) + Send + 'static,
    ) -> impl Future<Output = ()> + Send + 'static {
        let mut watcher = self.ep.home_relay_status();
        // 자리를 내준 것은 연결 상태가 바뀌지 않은 채로 일어난다 — 그 표시도 함께 지켜본다.
        let seat = std::sync::Arc::clone(&self.seat);
        let mut seat_changes = seat.watch();
        async move {
            let mut value = watcher.get();
            loop {
                let lost = seat_changes.borrow_and_update().clone();
                let reports: Vec<RelayReport> = value
                    .iter()
                    .map(|status| relay_report(status, |url| lost.iter().any(|l| l == url)))
                    .collect();
                on_change(&reports);
                tokio::select! {
                    next = watcher.updated() => match next {
                        Ok(next) => value = next,
                        Err(_) => return,
                    },
                    // 보내는 쪽(`seat`)을 이 future가 쥐고 있어 닫히지 않는다.
                    _ = seat_changes.changed() => {}
                }
            }
        }
    }

    /// 이 끝점이 망에서 가진 것(IP · 릴레이에 붙어 있는가)을 지켜본다 — 지금 것으로 한 번, 그 뒤로는 바뀔
    /// 때마다 `on_change`를 부른다(주기적으로 깨어나지 않는다). 돌려준 future를 버리면 멈춘다.
    ///
    /// 망 변화의 감지 · 재바인드 · 릴레이 재접속은 전송이 스스로 한다. 이것은 그 **결과**를 내놓을 뿐이고,
    /// 다시 걸기를 기다리는 고리가 기다림을 끝낼지 정하는 데 쓴다(`nlink_core::redial::worth_redialing`).
    /// 릴레이는 연결 그 자체만 본다 — 자리를 내준 것([`RelayState::Displaced`])은 붙어 있는 것으로 센다.
    pub fn watch_net(
        &self,
        mut on_change: impl FnMut(&nlink_core::redial::NetView) + Send + 'static,
    ) -> impl Future<Output = ()> + Send + 'static {
        let mut addrs = self.ep.watch_addr();
        let mut relays = self.ep.home_relay_status();
        async move {
            let mut addr = addrs.get();
            let mut status = relays.get();
            loop {
                let mut ips: Vec<std::net::IpAddr> = addr.ip_addrs().map(SocketAddr::ip).collect();
                ips.sort_unstable();
                ips.dedup();
                on_change(&nlink_core::redial::NetView {
                    ips,
                    relay_up: status.iter().any(iroh::endpoint::RelayStatus::is_connected),
                });
                tokio::select! {
                    next = addrs.updated() => match next {
                        Ok(next) => addr = next,
                        Err(_) => return,
                    },
                    next = relays.updated() => match next {
                        Ok(next) => status = next,
                        Err(_) => return,
                    },
                }
            }
        }
    }

    /// 주어진 비밀키 · 선택으로 끝점을 묶는다.
    pub async fn bind(secret: [u8; 32], opts: BindOptions) -> TransportResult<Self> {
        Self::bind_inner(secret, opts, false).await
    }

    /// 시험 전용 — 릴레이 서버의 TLS 인증서를 검증하지 않고 묶는다.
    ///
    /// 이 PC에서 띄운 시험용 릴레이(자체 서명 인증서)에 붙기 위한 것이다. `relay-test` 기능을 켠
    /// 빌드에만 있고, 배포 실행 파일은 그 기능 없이 만들어지므로 이 코드가 들어가지 않는다.
    /// 기기 간 상호 인증 · 종단 간 암호화(터널 본체)는 이 선택과 무관하게 그대로다.
    #[cfg(feature = "relay-test")]
    pub async fn bind_trusting_test_relay(
        secret: [u8; 32],
        opts: BindOptions,
    ) -> TransportResult<Self> {
        Self::bind_inner(secret, opts, true).await
    }

    async fn bind_inner(
        secret: [u8; 32],
        opts: BindOptions,
        trust_test_relay: bool,
    ) -> TransportResult<Self> {
        let kept = BindOptions {
            bind_addrs: if opts.dial_back_bind.is_empty() {
                opts.bind_addrs
                    .iter()
                    .map(|a| SocketAddr::new(a.ip(), 0))
                    .collect()
            } else {
                opts.dial_back_bind.clone()
            },
            external_addrs: Vec::new(),
            ..opts.clone()
        };
        let relay_mode = if opts.relay_urls.is_empty() {
            RelayMode::Disabled
        } else {
            let mut relays = Vec::with_capacity(opts.relay_urls.len());
            for s in &opts.relay_urls {
                let url: RelayUrl = s.parse().map_err(|_| other("relay url does not parse"))?;
                // URL만으로 만들면 주소 발견 포트는 라이브러리 기본(7842)이다.
                let mut relay = RelayConfig::from(url);
                match opts.relay_quic_port {
                    None => {}
                    Some(0) => relay.quic = None,
                    Some(port) => {
                        if let Some(quic) = relay.quic.as_mut() {
                            quic.port = port;
                        }
                    }
                }
                relays.push(relay);
            }
            let map = RelayMap::from_iter(relays);
            match &opts.relay_token {
                Some(token) => {
                    if !opts.relay_urls.iter().all(|u| u.starts_with("https://")) {
                        return Err(other("a relay token needs https relay urls"));
                    }
                    RelayMode::Custom(map.with_auth_token(token.as_str()))
                }
                None => RelayMode::Custom(map),
            }
        };
        // Minimal = 빈 설정(주소 찾기 없음 · 릴레이 없음) + 암호 공급자만.
        let mut builder = Endpoint::builder(presets::Minimal)
            .secret_key(SecretKey::from_bytes(&secret))
            .alpns(vec![nlink_core::wire::ALPN.to_vec()])
            .relay_mode(relay_mode);
        // 이름 풀이는 이 PC의 DNS 설정만 쓴다. 라이브러리 기본은 시스템 DNS가 답하지 않으면 공용 해석기
        // (제3자)로 넘어가는데, 그러면 사용자가 설정하지 않은 서버로 릴레이 호스트 이름이 나간다(DR-21).
        builder = builder.dns_resolver(
            iroh::dns::DnsResolver::builder()
                .with_system_defaults()
                .disable_fallback()
                .build(),
        );
        {
            // iroh 기본 전송 설정(홀펀칭 · 멀티패스용 조정 포함)에서 시작해 준 값만 바꾼다.
            let mut cfg = QuicTransportConfig::builder();
            // 신원만 증명한(허용되지 않은) 상대가 붙들 수 있는 자원의 상한(DR-21). 단방향 스트림은 이
            // 프로그램이 쓰지 않는다 — 받아 주면 읽히지 않은 채 스트림 창만큼씩 쌓인다.
            cfg = cfg.max_concurrent_uni_streams(VarInt::from_u32(0));
            cfg = cfg.max_concurrent_bidi_streams(VarInt::from_u32(
                opts.max_streams.unwrap_or(DEFAULT_MAX_STREAMS),
            ));
            if let Some(window) = opts.receive_window {
                cfg = cfg.receive_window(VarInt::from_u32(window));
            }
            if let Some(size) = opts.datagram_send_buffer {
                cfg = cfg.datagram_send_buffer_size(size);
            }
            if let Some(mtu) = opts.initial_mtu {
                cfg = cfg.initial_mtu(mtu);
            }
            if let Some(window) = opts.stream_receive_window {
                cfg = cfg.stream_receive_window(VarInt::from_u32(window));
            }
            if let Some(window) = opts.send_window {
                cfg = cfg.send_window(window);
            }
            if let Some(secs) = opts.idle_timeout_secs {
                // 밀리초 VarInt — u32 초 × 1000은 VarInt 범위 안이다.
                let ms = VarInt::from_u64(u64::from(secs) * 1000)
                    .map_err(|_| other("idle timeout out of range"))?;
                cfg = cfg.max_idle_timeout(Some(ms.into()));
            }
            {
                use noq_proto::congestion::{Bbr3Config, CubicConfig, NewRenoConfig};
                use std::sync::Arc;
                cfg = match opts.congestion {
                    Congestion::TransportDefault => cfg,
                    Congestion::Cubic => {
                        cfg.congestion_controller_factory(Arc::new(CubicConfig::default()))
                    }
                    Congestion::NewReno => {
                        cfg.congestion_controller_factory(Arc::new(NewRenoConfig::default()))
                    }
                    Congestion::Bbr => {
                        cfg.congestion_controller_factory(Arc::new(Bbr3Config::default()))
                    }
                };
            }
            builder = builder.transport_config(cfg.build());
        }
        #[cfg(feature = "relay-test")]
        if trust_test_relay {
            builder = builder.ca_tls_config(iroh::tls::CaTlsConfig::insecure_skip_verify());
        }
        #[cfg(not(feature = "relay-test"))]
        let _ = trust_test_relay;
        if !opts.bind_addrs.is_empty() {
            builder = builder.clear_ip_transports();
            for a in opts.bind_addrs {
                builder = builder
                    .bind_addr(a)
                    .map_err(|_| other("invalid bind address"))?;
            }
        }
        for a in opts.external_addrs {
            builder = builder.external_addr(a);
        }
        // 끝점을 우리 span 안에서 묶는다 — 그 안에서 생기는 릴레이 일꾼의 로그가 이 끝점의 것으로 가려진다.
        let seat = std::sync::Arc::new(seat::Seat::new());
        let ep = tracing::Instrument::instrument(builder.bind(), seat.span())
            .await
            .map_err(|e| {
                // 까닭을 남긴다(주소가 이미 쓰이는지 · 권한인지 — 진단의 첫 단서 · docs/01 §4-5).
                TransportError::new(
                    TransportErrorKind::Other,
                    format!("endpoint bind failed: {e}"),
                )
            })?;
        Ok(Self {
            ep,
            datagram_send_buffer: opts.datagram_send_buffer,
            datagram_guard: opts.datagram_guard,
            handshakes: std::sync::Arc::default(),
            opts: kept,
            trust_test_relay,
            children: std::sync::Arc::default(),
            listed_in: None,
            seat,
        })
    }
}

impl Transport for IrohTransport {
    type Conn = IrohConnection;

    fn local_id(&self) -> PeerId {
        PeerId::from_bytes(*self.ep.id().as_bytes())
    }

    fn local_addr(&self) -> PeerAddr {
        let addr = self.ep.addr();
        let mut direct: Vec<SocketAddr> = addr.ip_addrs().copied().collect();
        for s in self.ep.bound_sockets() {
            if !s.ip().is_unspecified() && !direct.contains(&s) {
                direct.push(s);
            }
        }
        let relay = addr.relay_urls().next().map(|u| u.to_string());
        PeerAddr {
            id: self.local_id(),
            relay,
            direct,
        }
    }

    fn connect(&self, peer: &PeerAddr) -> impl Future<Output = TransportResult<Self::Conn>> + Send {
        let peer = peer.clone();
        async move {
            let id = PublicKey::from_bytes(peer.id.as_bytes())
                .map_err(|_| other("peer id is not a valid public key"))?;
            let mut addrs: Vec<TransportAddr> =
                peer.direct.iter().copied().map(TransportAddr::Ip).collect();
            if let Some(r) = &peer.relay {
                let url: RelayUrl = r.parse().map_err(|_| other("relay url does not parse"))?;
                addrs.push(TransportAddr::Relay(url));
            }
            let conn = self
                .ep
                .connect(EndpointAddr::from_parts(id, addrs), nlink_core::wire::ALPN)
                .await
                .map_err(map_connect)?;
            Ok(IrohConnection::new(conn, self))
        }
    }

    /// 핸드셰이크를 끝낸 연결 하나를 돌려준다. **오류는 끝점이 닫혔을 때뿐이다** — 실패한 핸드셰이크
    /// (다른 프로토콜의 탐색 · 침묵 · 틀린 키)는 버리고 다음을 기다린다. 신원을 증명하지 않은 패킷
    /// 몇 개가 수락 고리를 끝내거나 다른 접속을 막아서는 안 된다(DR-21).
    async fn accept(&self) -> TransportResult<Self::Conn> {
        use std::future::IntoFuture as _;
        let mut pending = self.handshakes.lock().await;
        loop {
            tokio::select! {
                incoming = self.ep.accept() => {
                    let Some(incoming) = incoming else {
                        return Err(TransportError::new(TransportErrorKind::Closed, "endpoint closed"));
                    };
                    if pending.len() >= MAX_HANDSHAKES {
                        // 자리가 없다 — 답하지 않고 버린다(거절 답은 출처를 속인 패킷의 표적에게 간다).
                        incoming.ignore();
                        continue;
                    }
                    pending.spawn(async move {
                        tokio::time::timeout(HANDSHAKE_TIMEOUT, incoming.into_future())
                            .await
                            .ok()?
                            .ok()
                    });
                }
                Some(done) = pending.join_next(), if !pending.is_empty() => {
                    if let Ok(Some(conn)) = done {
                        return Ok(IrohConnection::new(conn, self));
                    }
                }
            }
        }
    }

    async fn close(&self) {
        let children = match self.children.lock() {
            Ok(mut list) => std::mem::take(&mut *list),
            Err(_) => Vec::new(),
        };
        for child in children {
            child.close().await;
        }
        self.ep.close().await;
        if let Some(Ok(mut list)) = self.listed_in.as_ref().map(|l| l.lock()) {
            list.retain(|ep| !ep.is_closed());
        }
    }

    async fn ephemeral(&self) -> TransportResult<Self> {
        // 새 소켓(임의 포트) · 일회용 신원. 릴레이 · 전송 조정은 이 끝점과 같다.
        let mut eph =
            Self::bind_inner(generate_secret(), self.opts.clone(), self.trust_test_relay).await?;
        eph.listed_in = Some(std::sync::Arc::clone(&self.children));
        if let Ok(mut list) = self.children.lock() {
            list.retain(|ep| !ep.is_closed());
            list.push(eph.ep.clone());
        }
        Ok(eph)
    }
}

/// iroh 연결 — [`Connection`] 구현.
#[derive(Debug, Clone)]
pub struct IrohConnection {
    conn: iroh::endpoint::Connection,
    /// 데이터그램 송신 버퍼 크기(설정했을 때만).
    datagram_send_buffer: Option<usize>,
    datagram_guard: DatagramGuard,
}

impl IrohConnection {
    fn new(conn: iroh::endpoint::Connection, from: &IrohTransport) -> Self {
        Self {
            conn,
            datagram_send_buffer: from.datagram_send_buffer,
            datagram_guard: from.datagram_guard,
        }
    }

    /// 경로 종류별로 지금까지 오간 바이트 — "릴레이를 얼마나 지났는가"를 재는 데 쓴다.
    ///
    /// 열려 있는 경로의 통계를 더한 값이다(QUIC 패킷 기준 · UDP/IP 머리는 빼고). 릴레이 경로는
    /// 연결 내내 열려 있으므로 릴레이 쪽 값은 누적치로 읽어도 된다. 닫힌 직접 경로의 몫은 빠진다.
    pub fn path_bytes(&self) -> PathBytes {
        let mut out = PathBytes::default();
        for p in self.conn.paths().iter() {
            let s = p.stats();
            let (tx, rx) = if p.is_ip() {
                (&mut out.direct_sent, &mut out.direct_received)
            } else {
                (&mut out.relay_sent, &mut out.relay_received)
            };
            *tx += s.udp_tx.bytes;
            *rx += s.udp_rx.bytes;
        }
        out
    }
}

/// 경로 종류별 바이트([`IrohConnection::path_bytes`]). 직접이 아닌 것(릴레이 · 사용자 정의 전송)은
/// 전부 릴레이 쪽에 넣는다(보수적).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PathBytes {
    /// 직접 경로로 보낸 바이트.
    pub direct_sent: u64,
    /// 직접 경로로 받은 바이트.
    pub direct_received: u64,
    /// 릴레이 경로로 보낸 바이트.
    pub relay_sent: u64,
    /// 릴레이 경로로 받은 바이트.
    pub relay_received: u64,
}

/// `direct_only` 데이터그램을 지금 보내도 되는지 — 열린 경로가 하나 이상이고 **전부** 직접(IP) 경로일 때만.
///
/// 근거(iroh 1.7 · noq 1.7 소스):
/// - noq의 데이터그램 대기열은 연결 하나에 하나다. 경로를 고르는 인자 · 설정이 없고(스트림의
///   `StreamAffinity` 같은 것이 없다), 패킷을 짓는 경로가 데이터를 실어도 되면 그 경로로 나간다
///   (`noq-proto` `connection/mod.rs`의 DATAGRAM 프레임 쓰기 · `scheduling_info`).
/// - 어느 경로가 데이터를 싣는지는 경로 상태(Available / Backup)로 정해지고, iroh가 선택 경로를
///   Available · 나머지를 Backup으로 바꾼다. Backup도 검증된 Available 경로가 없으면(직접 경로가
///   죽어 가는 중 · 선택이 릴레이로 바뀐 직후 · 핸드셰이크 중) 데이터를 싣는다. 이 상태는 iroh 밖으로
///   드러나지 않으므로 "직접 경로가 선택돼 있다"만으로는 릴레이로 새지 않는다고 보장할 수 없다.
/// - 그래서 릴레이(또는 사용자 정의) 경로가 하나라도 열려 있으면 보내지 않는다. 덜 보낼 수는 있어도
///   릴레이로 새지는 않는 쪽이다. 대가: 릴레이를 켠 끝점은 iroh가 릴레이 경로를 늘 열어 두므로
///   (`remote_state.rs`의 `apply_selected_path` — 릴레이 경로는 닫지 않는다) `direct_only` 데이터그램이
///   사실상 나가지 않는다. 기본(릴레이 없음)에서는 직접 경로가 있으면 그대로 나간다.
/// - 남는 틈: 판정과 실제 전송 사이(대기열에 있는 동안)에 릴레이 경로가 새로 열리고 검증까지 끝나면
///   그 짧은 동안 대기한 것이 릴레이로 나갈 수 있다. 데이터그램은 곧바로 나가고 새 경로 검증에는
///   왕복 하나 이상이 걸리므로 좁은 틈이며, 송신 버퍼를 작게 두면(`BindOptions::datagram_send_buffer`)
///   더 좁아진다.
///
/// [`DatagramGuard::Selected`]는 위 보장을 한 단계 내린 선택이다: 선택된 경로(= iroh가 Available로
/// 둔 경로)가 직접이면 보낸다. 평소에는 Backup인 릴레이 경로가 데이터를 싣지 않으므로(noq
/// `scheduling_info` — Backup은 검증된 Available 경로가 없을 때만) 직접 경로로 나간다. 새는 경우는
/// 직접 경로가 죽어 선택이 릴레이로 넘어가는 순간 대기열에 남아 있던 것 — 최대 송신 버퍼 크기만큼이다.
///
/// `Selected`는 `Strict`가 허용하는 경우를 모두 포함한다(열린 경로가 전부 직접이면 선택 여부를 묻지 않는다).
/// iroh는 선택 경로를 연결마다가 아니라 **상대 기기마다 하나** 두므로(`remote_state.rs`), 같은 기기가 연결을
/// 둘 열면 둘째 연결의 직접 경로는 "선택됨"이 되지 않는다 — "선택된 직접 경로"만 보면 릴레이가 없는데도 둘째
/// 연결의 데이터그램이 전부 버려진다(12-26 · `connect` 둘 · 앞 `connect`가 닫는 말 없이 죽은 뒤의 새
/// `connect`). 릴레이 경로가 함께 열린 둘째 연결은 여전히 막는다 — 두 경로가 모두 Backup이라 허용하면
/// 릴레이로 나갈 수 있다.
fn direct_only_allows(paths: &iroh::endpoint::PathList<'_>, guard: DatagramGuard) -> bool {
    let all_direct = || {
        let mut any = false;
        for p in paths.iter() {
            if !p.is_ip() {
                return false;
            }
            any = true;
        }
        any
    };
    match guard {
        DatagramGuard::Strict => all_direct(),
        DatagramGuard::Selected => {
            paths.iter().any(|p| p.is_selected() && p.is_ip()) || all_direct()
        }
    }
}

/// 열린 경로 목록에서 경로 상태를 판정한다. 직접(IP) 경로가 하나라도 열려 있으면 `Direct`
/// (core 정의: 릴레이가 함께 있어도 `Direct`), 릴레이만 있으면 `RelayOnly`, 없으면 `None`.
/// 사용자 정의 전송 경로는 직접으로 치지 않는다(보수적).
fn classify(paths: &iroh::endpoint::PathList<'_>) -> PathState {
    let mut relay = false;
    for p in paths.iter() {
        if p.is_ip() {
            return PathState::Direct;
        }
        relay |= p.is_relay();
    }
    if relay {
        PathState::RelayOnly
    } else {
        PathState::None
    }
}

/// 시험 전용 — 켜면 `pick_direct`가 일부러 **선택되지 않은** 직접 경로를 먼저 고른다. iroh는 직접 경로가
/// 둘 이상이면 고르지 않은 것을 곧 닫으므로, "고정한 경로가 닫히는" 일을 이 PC에서 자주 만들 수 있다.
#[cfg(feature = "relay-test")]
pub static PIN_UNSELECTED_FOR_TEST: core::sync::atomic::AtomicBool =
    core::sync::atomic::AtomicBool::new(false);

/// 고정할 직접 경로를 고른다 — 선택된(전송 중인) 직접 경로가 먼저, 없으면 아무 직접 경로.
fn pick_direct(paths: &iroh::endpoint::PathList<'_>) -> Option<PathId> {
    #[cfg(feature = "relay-test")]
    if PIN_UNSELECTED_FOR_TEST.load(core::sync::atomic::Ordering::Relaxed) {
        if let Some(p) = paths.iter().find(|p| p.is_ip() && !p.is_selected()) {
            return Some(p.id());
        }
    }
    let mut any = None;
    for p in paths.iter() {
        if p.is_ip() {
            if p.is_selected() {
                return Some(p.id());
            }
            any.get_or_insert(p.id());
        }
    }
    any
}

impl Connection for IrohConnection {
    type Send = IrohSend;
    type Recv = IrohRecv;

    fn peer(&self) -> PeerId {
        PeerId::from_bytes(*self.conn.remote_id().as_bytes())
    }

    fn path_state(&self) -> PathState {
        classify(&self.conn.paths())
    }

    async fn path_changed(&self, seen: PathState) -> TransportResult<PathState> {
        // 경로 목록 스트림은 첫 값으로 현재 스냅숏을 주고, 경로가 바뀔 때마다 새 스냅숏을 준다.
        let mut stream = pin!(self.conn.paths_stream());
        loop {
            match poll_fn(|cx| stream.as_mut().poll_next(cx)).await {
                Some(paths) => {
                    let now = classify(&paths);
                    if now != seen {
                        return Ok(now);
                    }
                }
                None => {
                    return Err(self
                        .conn
                        .close_reason()
                        .map(|e| map_conn(&e))
                        .unwrap_or_else(|| {
                            TransportError::new(TransportErrorKind::Closed, "connection closed")
                        }))
                }
            }
        }
    }

    async fn open_stream(&self) -> TransportResult<(Self::Send, Self::Recv)> {
        let (s, r) = self.conn.open_bi().await.map_err(|e| map_conn(&e))?;
        Ok((IrohSend::new(s, self.conn.clone()), IrohRecv { inner: r }))
    }

    async fn accept_stream(&self) -> TransportResult<(Self::Send, Self::Recv)> {
        let (s, r) = self.conn.accept_bi().await.map_err(|e| map_conn(&e))?;
        Ok((IrohSend::new(s, self.conn.clone()), IrohRecv { inner: r }))
    }

    fn max_datagram_size(&self) -> Option<usize> {
        // noq: 열린 경로 중 가장 작은 경로 MTU − 패킷 부대 비용과 상대가 알린 한도 중 작은 것.
        // 경로 MTU 탐색으로 연결 중에 바뀐다(처음 1200바이트 MTU에서 시작). 송신 버퍼보다 큰 것은
        // noq가 `TooLarge`로 거절하므로 그 값으로도 자른다.
        let max = self.conn.max_datagram_size()?;
        Some(match self.datagram_send_buffer {
            Some(buf) => max.min(buf),
            None => max,
        })
    }

    fn send_datagram(&self, data: &[u8], direct_only: bool) -> Result<(), DatagramError> {
        if direct_only && !direct_only_allows(&self.conn.paths(), self.datagram_guard) {
            return Err(DatagramError::NoDirectPath);
        }
        // noq `send_datagram`은 기다리지 않는다 — 송신 버퍼가 차면 대기열의 가장 오래된 것부터 버리고
        // 새것을 넣는다(`noq` `connection.rs`의 `send_datagram` → `datagrams().send(data, true)`).
        match self.conn.send_datagram(data.to_vec().into()) {
            Ok(()) => Ok(()),
            Err(SendDatagramError::TooLarge) => Err(DatagramError::TooLarge),
            Err(SendDatagramError::ConnectionLost(_)) => Err(DatagramError::Closed),
            Err(SendDatagramError::UnsupportedByPeer | SendDatagramError::Disabled) => {
                Err(DatagramError::Unsupported)
            }
        }
    }

    async fn recv_datagram(&self) -> TransportResult<Vec<u8>> {
        let b = self.conn.read_datagram().await.map_err(|e| map_conn(&e))?;
        Ok(Vec::from(b))
    }

    fn close(&self, reason: &str) {
        self.conn
            .close(VarInt::from_u32(CODE_NORMAL), reason.as_bytes());
    }
}

/// 스트림의 보내는 쪽 — [`SendStream`] 구현.
///
/// 직접 경로 고정이 켜지면 쓰기마다 고정 경로가 아직 열려 있는지 확인하고, 닫혔으면 다른 직접 경로로
/// 옮기거나(없으면 `Block`) 쓰기 대기 중에도 경로 변화를 함께 기다려 다시 고정한다.
#[derive(Debug)]
pub struct IrohSend {
    inner: iroh::endpoint::SendStream,
    conn: iroh::endpoint::Connection,
    direct_only: bool,
    /// 지금 고정된 직접 경로. `None`이면 막힘(`Block`) 상태.
    pinned: Option<PathId>,
}

impl IrohSend {
    fn new(inner: iroh::endpoint::SendStream, conn: iroh::endpoint::Connection) -> Self {
        Self {
            inner,
            conn,
            direct_only: false,
            pinned: None,
        }
    }

    /// 현재 경로 목록으로 고정을 다시 맞춘다. 고정 경로가 살아 있으면 그대로 둔다.
    fn refresh_affinity(&mut self) -> TransportResult<()> {
        let paths = self.conn.paths();
        if let Some(id) = self.pinned {
            if paths.get(id).is_some_and(|p| p.is_ip()) {
                return Ok(());
            }
        }
        let next = pick_direct(&paths);
        let affinity = match next {
            Some(id) => StreamAffinity::Sticky(id),
            None => StreamAffinity::Block,
        };
        self.inner
            .set_affinity(affinity)
            .map_err(|_| TransportError::new(TransportErrorKind::Closed, "stream closed"))?;
        self.pinned = next;
        Ok(())
    }
}

#[cfg(feature = "relay-test")]
impl IrohSend {
    /// 시험 전용 — "고정을 확인한 뒤 쓰기 전에 그 경로가 닫히는" 틈을 일부러 벌린다: 직접 경로가 둘이 될
    /// 때까지(100ms 한도) 기다려 곧 닫힐 경로에 묶고, 그 경로가 사라질 때까지(500ms 한도) 기다린 뒤,
    /// 다시 맞추지 않고 바이트를 넘긴다. 그 뒤 옮겨 주는 것은 `keep_direct` · `finish`뿐이다.
    async fn write_into_a_closing_path(&mut self, buf: &[u8]) -> TransportResult<()> {
        let tick = std::time::Duration::from_millis(1);
        // 둘째 직접 경로는 1ms쯤만 살아 있다 — 잠들면 그 사이에 지나가므로 양보만 하며 본다.
        let until = std::time::Instant::now() + std::time::Duration::from_millis(100);
        while self.conn.paths().iter().filter(|p| p.is_ip()).count() < 2
            && std::time::Instant::now() < until
        {
            tokio::task::yield_now().await;
        }
        // 이미 (닫히지 않을) 선택된 경로에 묶여 있으면 그대로 두므로, 고정을 잊고 다시 고르게 한다.
        self.pinned = None;
        self.refresh_affinity()?;
        if let Some(id) = self.pinned {
            // 횟수가 아니라 시각으로 끊는다 — Windows에서는 1ms 잠이 15ms쯤이라 500번이 8초가 되어,
            // 경로가 닫히지 않은 회차에 양쪽 쓰기만으로 시험의 10초 제한을 넘겼다(T-65).
            let until = std::time::Instant::now() + std::time::Duration::from_millis(500);
            while self.conn.paths().get(id).is_some() && std::time::Instant::now() < until {
                tokio::time::sleep(tick).await;
            }
        }
        self.inner.write_all(buf).await.map_err(|e| map_write(&e))
    }
}

/// 고정 상태가 바뀌어야 할 때까지 기다린다 — 고정 경로가 닫히거나(`Some`), 막힌 동안 직접 경로가
/// 생기면(`None`) 끝난다. 연결이 닫히면 영원히 기다린다(쓰기 쪽이 오류로 먼저 끝난다).
async fn affinity_stale(conn: &iroh::endpoint::Connection, pinned: Option<PathId>) {
    let mut stream = conn.paths_stream();
    let ended = match pinned {
        Some(id) => stream.wait_closed(id).await.is_none(),
        None => stream.wait_any(|p| p.is_ip()).await.is_none(),
    };
    if ended {
        core::future::pending::<()>().await;
    }
}

impl SendStream for IrohSend {
    fn set_class(&mut self, class: nlink_core::class::StreamClass) {
        // noq: 우선순위가 높은 스트림의 대기 데이터를 먼저 싣는다(기본 0). 닫힌 스트림이면 무시한다.
        let priority = match class {
            nlink_core::class::StreamClass::Interactive => 0,
            nlink_core::class::StreamClass::Bulk => -1,
        };
        let _ = self.inner.set_priority(priority);
    }

    fn restrict_to_direct(&mut self) -> TransportResult<()> {
        self.direct_only = true;
        self.refresh_affinity()
    }

    async fn keep_direct(&mut self) {
        if !self.direct_only {
            return core::future::pending().await;
        }
        loop {
            // 고정 경로가 닫히거나(고정이 있을 때) 직접 경로가 생기면(없을 때) 깨어 다시 맞춘다.
            affinity_stale(&self.conn, self.pinned).await;
            if self.refresh_affinity().is_err() {
                // 스트림이 닫혔다 — 지킬 것이 없다.
                return core::future::pending().await;
            }
        }
    }

    async fn write_all(&mut self, buf: &[u8]) -> TransportResult<()> {
        if !self.direct_only {
            return self.inner.write_all(buf).await.map_err(|e| map_write(&e));
        }
        #[cfg(feature = "relay-test")]
        if PIN_UNSELECTED_FOR_TEST.load(core::sync::atomic::Ordering::Relaxed) {
            return self.write_into_a_closing_path(buf).await;
        }
        let mut rest = buf;
        while !rest.is_empty() {
            self.refresh_affinity()?;
            let pinned = self.pinned;
            if pinned.is_none() {
                // 직접 경로가 아직 없다 — 바이트를 noq에 넘기지 않고 기다린다. noq의 `write`는 보낼 수
                // 없어도(`Block`) 버퍼에 담고 곧바로 끝나므로, 넘겨 버리면 고정을 다시 맞출 다음 쓰기가
                // 없는 흐름(머리말을 쓰고 답을 기다리는 `open_service`)에서 그 바이트가 영영 나가지 않는다
                // — 릴레이로 만난 직후에 스트림을 여는 `proxy`가 직접 경로가 생긴 뒤에도 멈춰 있던 까닭.
                let mut stream = self.conn.paths_stream();
                if stream.wait_any(|p| p.is_ip()).await.is_none() {
                    return Err(self.conn.close_reason().map_or_else(
                        || TransportError::new(TransportErrorKind::Closed, "connection closed"),
                        |e| map_conn(&e),
                    ));
                }
                continue;
            }
            // noq `write`는 취소 안전하다(끝나지 않으면 한 바이트도 쓰지 않았다).
            let mut write = pin!(self.inner.write(rest));
            let mut stale = pin!(affinity_stale(&self.conn, pinned));
            let done = poll_fn(|cx| {
                if let Poll::Ready(r) = write.as_mut().poll(cx) {
                    return Poll::Ready(Some(r));
                }
                if stale.as_mut().poll(cx).is_ready() {
                    return Poll::Ready(None);
                }
                Poll::Pending
            })
            .await;
            if let Some(r) = done {
                let n = r.map_err(|e| map_write(&e))?;
                rest = &rest[n..];
            }
        }
        Ok(())
    }

    async fn finish(&mut self) -> TransportResult<()> {
        if self.direct_only {
            self.refresh_affinity()?;
        }
        self.inner
            .finish()
            .map_err(|_| TransportError::new(TransportErrorKind::Closed, "stream closed"))?;
        // 상대가 다 받았다고 확인할 때까지 기다린다 — 곧바로 연결을 닫아도 꼬리가 잘리지 않게.
        // 상대가 읽기를 멈춘 경우(`Some`)도 더 보낼 것이 없으므로 끝난 것으로 본다.
        // 기다리는 동안에도 고정을 지킨다 — 꼬리가 묶인 경로가 닫히면 다른 직접 경로로 옮겨야 끝난다.
        let mut watch = self.direct_only;
        let stopped = loop {
            let done = {
                let (conn, pinned) = (&self.conn, self.pinned);
                let mut stopped = pin!(self.inner.stopped());
                let mut stale = pin!(async {
                    if watch {
                        affinity_stale(conn, pinned).await;
                    } else {
                        core::future::pending::<()>().await;
                    }
                });
                poll_fn(|cx| {
                    if let Poll::Ready(r) = stopped.as_mut().poll(cx) {
                        return Poll::Ready(Some(r));
                    }
                    if stale.as_mut().poll(cx).is_ready() {
                        return Poll::Ready(None);
                    }
                    Poll::Pending
                })
                .await
            };
            match done {
                Some(r) => break r,
                // 다 확인된 스트림은 고정을 받지 않는다(닫힘 오류) — 그때는 곧 `stopped`가 끝나므로
                // 더 지켜보지 않는다(같은 닫힌 경로를 두고 헛돌지 않게).
                None => watch = self.refresh_affinity().is_ok(),
            }
        };
        match stopped {
            Ok(_) => Ok(()),
            Err(StoppedError::ConnectionLost(e)) => Err(map_conn(&e)),
            Err(e) => Err(TransportError::new(
                TransportErrorKind::Other,
                clean(&format!("finish: {e}")),
            )),
        }
    }

    fn reset(&mut self) {
        // 이미 닫힌 스트림이면 할 일이 없다.
        let _ = self.inner.reset(VarInt::from_u32(CODE_NORMAL));
    }
}

/// 스트림의 받는 쪽 — [`RecvStream`] 구현.
#[derive(Debug)]
pub struct IrohRecv {
    inner: iroh::endpoint::RecvStream,
}

impl RecvStream for IrohRecv {
    async fn read(&mut self, buf: &mut [u8]) -> TransportResult<usize> {
        match self.inner.read(buf).await {
            Ok(Some(n)) => Ok(n),
            Ok(None) => Ok(0),
            Err(e) => Err(map_read(&e)),
        }
    }

    fn stop(&mut self) {
        // 이미 닫힌 스트림이면 할 일이 없다.
        let _ = self.inner.stop(VarInt::from_u32(CODE_NORMAL));
    }
}

// --- 오류 매핑 -------------------------------------------------------------------------------

fn other(detail: &'static str) -> TransportError {
    TransportError::new(TransportErrorKind::Other, detail)
}

fn map_conn(e: &ConnectionError) -> TransportError {
    use TransportErrorKind as K;
    let kind = match e {
        ConnectionError::ApplicationClosed(close)
            if close.reason.as_ref() == nlink_core::transport::CLOSE_NO_DIRECT_PATH.as_bytes() =>
        {
            K::ClosedNoDirectPath
        }
        ConnectionError::ApplicationClosed(_)
        | ConnectionError::ConnectionClosed(_)
        | ConnectionError::LocallyClosed => K::Closed,
        ConnectionError::Reset => K::Reset,
        ConnectionError::TimedOut => K::TimedOut,
        _ => K::Other,
    };
    TransportError::new(kind, clean(&format!("connection: {e}")))
}

fn map_write(e: &WriteError) -> TransportError {
    use TransportErrorKind as K;
    match e {
        WriteError::Stopped(_) => TransportError::new(K::Reset, "stream stopped by peer"),
        WriteError::ConnectionLost(c) => map_conn(c),
        WriteError::ClosedStream => TransportError::new(K::Closed, "stream closed"),
        _ => TransportError::new(K::Other, clean(&format!("write: {e}"))),
    }
}

fn map_read(e: &ReadError) -> TransportError {
    use TransportErrorKind as K;
    match e {
        ReadError::Reset(_) => TransportError::new(K::Reset, "stream reset by peer"),
        ReadError::ConnectionLost(c) => map_conn(c),
        ReadError::ClosedStream => TransportError::new(K::Closed, "stream closed"),
        _ => TransportError::new(K::Other, clean(&format!("read: {e}"))),
    }
}

fn map_connecting(e: ConnectingError) -> TransportError {
    match e {
        ConnectingError::ConnectionError { source, .. } => map_conn(&source),
        ConnectingError::HandshakeFailure { .. } => other("handshake failed"),
        ConnectingError::LocallyRejected { .. } => other("connection rejected locally"),
        _ => other("connecting failed"),
    }
}

fn map_connect(e: ConnectError) -> TransportError {
    use TransportErrorKind as K;
    match e {
        ConnectError::Connect { source, .. } => match source {
            ConnectWithOptsError::NoAddress { .. } => {
                TransportError::new(K::Unreachable, "no address for peer")
            }
            ConnectWithOptsError::EndpointClosed { .. } => {
                TransportError::new(K::Closed, "endpoint closed")
            }
            ConnectWithOptsError::SelfConnect { .. } => other("cannot connect to self"),
            _ => other("connect failed"),
        },
        ConnectError::Connecting { source, .. } => map_connecting(source),
        ConnectError::Connection { source, .. } => map_conn(&source),
        _ => other("connect failed"),
    }
}
