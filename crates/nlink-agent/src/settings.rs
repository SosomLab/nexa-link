//! 설정 — 키 · 기본값 · 범위를 이 한 곳에 둔다(설정 키 레지스트리).
//!
//! 글 형식은 형제 저장소의 `nexa-conf`와 같다: UTF-8 · 한 줄 = `key=value` · `#` 주석 · `=` 첫 번째에서 나눔.
//! 읽기 규칙:
//! - 파일이 없거나 키가 빠져 있으면 기본값.
//! - **아는 키의 값이 틀리면 오류**(조용히 기본값으로 바꾸지 않는다 — 사용자는 적은 값이 적용됐다고 믿는다).
//! - 모르는 키는 건너뛰고 경고로 돌려준다(새 판이 쓴 파일을 옛 판이 읽을 수 있게).

use std::fmt;
use std::net::SocketAddr;
use std::time::Duration;

use nlink_core::policy::{Congestion, DatagramGuard, PathPolicy, PathTimers};

use crate::relay::RelayConfig;
use crate::tunnel::TunnelConfig;

/// 설정 키 하나의 설명(도움말 · `config` 출력용).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyInfo {
    /// 키 이름.
    pub key: &'static str,
    /// 허용 값 설명(영어).
    pub accepts: &'static str,
    /// 뜻(영어).
    pub about: &'static str,
}

/// 경로 정책.
pub const KEY_PATH_POLICY: &str = "path.policy";
/// 연결 직후 직접 경로를 기다리는 초.
pub const KEY_DIRECT_WAIT: &str = "path.direct_wait_secs";
/// 직접 경로를 잃은 뒤 기다리는 초.
pub const KEY_REPUNCH_GRACE: &str = "path.repunch_grace_secs";
/// 접속 측이 되걸기를 청하기까지 기다리는 시간(초 · 0 = 청하지 않는다).
pub const KEY_DIAL_BACK: &str = "path.dial_back_secs";
/// 중계 버퍼 바이트.
pub const KEY_RELAY_BUF: &str = "relay.buf_bytes";
/// 이 속도(바이트/초)를 넘게 보내는 스트림을 뒤로 돌린다(0 = 끔).
pub const KEY_RELAY_BULK: &str = "relay.bulk_bytes_per_sec";
/// 머리말 대기 초.
pub const KEY_HEADER_TIMEOUT: &str = "tunnel.header_timeout_secs";
/// 대상 서비스 연결 대기 초.
pub const KEY_TARGET_TIMEOUT: &str = "tunnel.target_connect_timeout_secs";
/// 열린 세션의 허용 여부를 다시 확인하는 간격(초).
pub const KEY_ACL_RECHECK: &str = "acl.recheck_secs";
/// 허용되지 않은 요청에 응답 없이 끊을지.
pub const KEY_ACL_SILENT: &str = "acl.silent_deny";
/// 허용 목록에 없는 기기들이 함께 맺어 둘 수 있는 연결 수.
pub const KEY_ACL_MAX_UNKNOWN: &str = "acl.max_unknown_conns";
/// 기기 하나가 함께 맺어 둘 수 있는 연결 수.
pub const KEY_MAX_CONNS_PER_PEER: &str = "quic.max_conns_per_peer";
/// 접속을 받는 시간대.
pub const KEY_ACL_HOURS: &str = "acl.hours";
/// UDP 흐름을 닫는 유휴 초.
pub const KEY_UDP_IDLE: &str = "udp.flow_idle_secs";
/// direct-only에서 데이터그램을 내보내는 판정 방식.
pub const KEY_UDP_GUARD: &str = "udp.direct_guard";
/// 데이터그램 송신 대기열 바이트.
pub const KEY_UDP_SEND_BUF: &str = "udp.send_buffer_bytes";
/// 기본 로컬 포트가 쓰이는 중일 때 옮겨 볼 포트 수.
pub const KEY_PORT_TRIES: &str = "local.port_tries";
/// 일이 지나간 뒤 이만큼 조용하면 쓰지 않는 메모리를 OS에 돌려준다(0 = 끔).
pub const KEY_MEM_RECLAIM: &str = "mem.reclaim_idle_secs";
/// 접속 기록을 덧붙일 파일.
pub const KEY_AUDIT_FILE: &str = "audit.file";
/// 접속 기록 파일의 크기 상한.
pub const KEY_AUDIT_MAX: &str = "audit.max_bytes";
/// 끊긴 터널을 다시 잇는 시도 사이의 최대 대기 초(0 = 다시 잇지 않음).
pub const KEY_RECONNECT: &str = "connect.reconnect_max_secs";
/// 다시 걸기를 기다리는 동안 망이 달라지면(새 주소 · 릴레이가 다시 붙음) 기다림을 끝내고 곧바로 건다.
pub const KEY_REDIAL_ON_CHANGE: &str = "connect.redial_on_change";
/// 터널 끝점을 묶을 로컬 UDP 주소 목록.
pub const KEY_NET_BIND: &str = "net.bind";
pub const KEY_NET_DIAL_BACK_BIND: &str = "net.dial_back_bind";
/// 밖에서 이 기기에 닿는 주소 목록(공인 주소 · 손으로 넘긴 포트).
pub const KEY_NET_EXTERNAL: &str = "net.external_addr";
/// 랑데부 릴레이 URL 목록.
pub const KEY_NET_RELAY: &str = "net.relay";
pub const KEY_NET_RELAY_TOKEN: &str = "net.relay_token";
/// SosomLab의 공용 릴레이를 쓴다(스위치 · 기본 꺼짐 — DR-29).
pub const KEY_NET_PUBLIC_RELAY: &str = "net.public_relay";
/// SosomLab이 운영하는 공용 랑데부 릴레이(DR-29). `net.public_relay=on`이고 `net.relay`가 비어 있을 때만
/// 쓰인다 — 켜지 않으면 이 주소로는 아무것도 보내지 않는다(DR-21).
pub const PUBLIC_RELAY_URL: &str = "https://nlink.sosomlab.com";
/// 공용 릴레이가 주소 발견에 답하는 UDP 포트.
pub const PUBLIC_RELAY_QUIC_PORT: u16 = 7842;
/// 릴레이의 주소 발견(QAD) UDP 포트(0 = 묻지 않는다).
pub const KEY_NET_RELAY_QUIC_PORT: &str = "net.relay_quic_port";
/// 경로 MTU 탐색 전에 쓸 UDP 페이로드 크기.
pub const KEY_NET_INITIAL_MTU: &str = "net.initial_mtu";
/// 스트림 하나의 수신 창 바이트(0 = 전송 기본값).
pub const KEY_STREAM_WINDOW: &str = "quic.stream_window_bytes";
/// 연결 하나의 송신 창 바이트(0 = 전송 기본값).
pub const KEY_SEND_WINDOW: &str = "quic.send_window_bytes";
/// 연결 하나의 수신 창 바이트(0 = 전송 기본값 = 상한 없음).
pub const KEY_RECEIVE_WINDOW: &str = "quic.receive_window_bytes";
/// 상대가 한 연결에 함께 열 수 있는 스트림 수.
pub const KEY_MAX_STREAMS: &str = "quic.max_streams";
/// 혼잡 제어 방식.
pub const KEY_CONGESTION: &str = "quic.congestion";
/// 상대가 조용할 때 연결을 끊기까지의 초.
pub const KEY_IDLE_TIMEOUT: &str = "quic.idle_timeout_secs";

/// 모든 설정 키 — 파일 출력 순서이기도 하다.
pub const KEYS: &[KeyInfo] = &[
    KeyInfo {
        key: KEY_PATH_POLICY,
        accepts: "direct-only | limited",
        about: "direct-only never sends session data through a relay; limited is reserved and not implemented yet",
    },
    KeyInfo { key: KEY_DIRECT_WAIT, accepts: "1..=300", about: "seconds to wait for a direct path after connecting" },
    KeyInfo {
        key: KEY_REPUNCH_GRACE,
        accepts: "0..=3600",
        about: "seconds to keep local connections open after the direct path is lost",
    },
    KeyInfo {
        key: KEY_DIAL_BACK,
        accepts: "0..=60",
        about: "when connecting: seconds without a direct path before asking the peer to dial back from a fresh port (some NATs only open when their side sends first); 0 = never ask, and never dial back when asked",
    },
    KeyInfo { key: KEY_RELAY_BUF, accepts: "1024..=1048576", about: "bytes buffered per direction per stream" },
    KeyInfo {
        key: KEY_RELAY_BULK,
        accepts: "0..=1073741824",
        about: "a stream sending faster than this many bytes per second is sent after the other streams of the same connection, so small interactive traffic is not stuck behind bulk data (0 = off)",
    },
    KeyInfo { key: KEY_HEADER_TIMEOUT, accepts: "1..=120", about: "seconds to wait for a tunnel request header" },
    KeyInfo { key: KEY_TARGET_TIMEOUT, accepts: "1..=120", about: "seconds to wait for the local target service" },
        KeyInfo {
        key: KEY_ACL_RECHECK,
        accepts: "1..=3600",
        about: "seconds between allow-list checks of open sessions; a revoked device is cut off within this time",
    },
    KeyInfo {
        key: KEY_ACL_SILENT,
        accepts: "off | on",
        about: "on = a device that is not allowed for the requested service gets no reply of any kind, the stream is just cut (it cannot tell 'not allowed' from a failure and may keep retrying); the reason is still logged here",
    },
    KeyInfo {
        key: KEY_ACL_HOURS,
        accepts: "HH:MM-HH:MM with an optional UTC offset, e.g. 09:00-18:00+09:00 (empty = always)",
        about: "'expose' accepts connections only inside this daily window; open sessions are closed when it ends. The offset is fixed (no daylight saving)",
    },
    KeyInfo {
        key: KEY_UDP_IDLE,
        accepts: "5..=3600",
        about: "seconds of silence after which a UDP flow is closed",
    },
        KeyInfo {
        key: KEY_UDP_GUARD,
        accepts: "strict | selected",
        about: "selected (default) sends UDP datagrams while the direct path is the selected one (up to one send queue may leave through the relay at the moment the direct path dies); strict sends only while no relay path is open (never leaks, but UDP is off when a relay is configured)",
    },
    KeyInfo {
        key: KEY_UDP_SEND_BUF,
        accepts: "4096..=4194304",
        about: "datagram send queue in bytes; when it is full the oldest datagrams are dropped (small = fresher)",
    },
    KeyInfo {
        key: KEY_PORT_TRIES,
        accepts: "1..=100",
        about: "how many ports to try, counting up, when the default local port is busy (1 = never move)",
    },
            KeyInfo {
        key: KEY_RECONNECT,
        accepts: "0..=3600",
        about: "when the tunnel drops, connect keeps its local port and redials, waiting 1s, 2s, 4s ... up to this many seconds between tries (0 = exit instead)",
    },
    KeyInfo {
        key: KEY_REDIAL_ON_CHANGE,
        accepts: "off | on",
        about: "on: while connect or a link waits to redial, a network change (a new local address, or the relay connecting again) ends the wait after at least 1s instead of the full wait; the waits still grow as before",
    },
    KeyInfo {
        key: KEY_NET_INITIAL_MTU,
        accepts: "1200..=1452",
        about: "UDP payload size used before path MTU discovery; 1280 lets a 1232-byte RDP UDP packet through from the start, a path that cannot carry it falls back to 1200",
    },
        KeyInfo {
        key: KEY_STREAM_WINDOW,
        accepts: "0 | 16384..=16777216",
        about: "per-stream receive window in bytes (0 = transport default, 1.25 MB); smaller keeps less data queued inside the tunnel so input is delayed less behind bulk data and less memory is used, larger allows more throughput on long paths (one stream carries at most this many bytes per round trip)",
    },
    KeyInfo {
        key: KEY_RECEIVE_WINDOW,
        accepts: "0 | 65536..=1073741824",
        about: "how many received-but-unread bytes one connection may hold across all its streams (0 = no limit); bounds the memory a device that merely completed the handshake can pin",
    },
    KeyInfo {
        key: KEY_MAX_CONNS_PER_PEER,
        accepts: "1..=256",
        about: "how many connections one device may hold at once (each 'connect' or 'proxy' run is one connection); further ones are closed at once",
    },
    KeyInfo {
        key: KEY_ACL_MAX_UNKNOWN,
        accepts: "0..=256",
        about: "how many connections devices that are not on the allow list may hold at once, all of them together (0 = such a device is cut off without the 'not allowed' reply); allowed devices are not counted",
    },
    KeyInfo {
        key: KEY_MAX_STREAMS,
        accepts: "1..=1024",
        about: "how many streams the peer may have open at once on one connection (one TCP connection through the tunnel uses one stream)",
    },
    KeyInfo {
        key: KEY_SEND_WINDOW,
        accepts: "0 | 16384..=134217728",
        about: "per-connection limit on sent but unacknowledged bytes (0 = transport default, 10 MB)",
    },
        KeyInfo {
        key: KEY_CONGESTION,
        accepts: "default | cubic | newreno | bbr",
        about: "congestion control: default is the transport's own choice (cubic); cubic and newreno grow until packets are lost and tend to fill the bottleneck queue; bbr estimates bandwidth and delay and aims to keep that queue short",
    },
        KeyInfo {
        key: KEY_IDLE_TIMEOUT,
        accepts: "10..=300",
        about: "seconds without anything from the peer before the tunnel is considered dead (a peer that vanishes without closing is noticed after about this long; keep-alives go out every 5 seconds)",
    },
    KeyInfo {
        key: KEY_NET_BIND,
        accepts: "comma-separated ip:port list (empty = any address, any port)",
        about: "local UDP addresses of the tunnel endpoint",
    },
    KeyInfo {
        key: KEY_NET_DIAL_BACK_BIND,
        accepts: "comma-separated ip:port list (empty = the addresses of net.bind with any port)",
        about: "local UDP addresses of the one-off endpoint that dials back to a device that asked (use port 0: it must be a port the other device has not been sent from)",
    },
    KeyInfo {
        key: KEY_NET_EXTERNAL,
        accepts: "comma-separated ip:port list (empty = none; one real address each: not 0.0.0.0, loopback, multicast or broadcast, and not port 0)",
        about: "addresses this device can be reached at from outside (a public address, a port you forwarded); offered to peers as direct-path candidates",
    },
    KeyInfo {
        key: KEY_NET_RELAY,
        accepts: "comma-separated URL list (empty = none)",
                about: "rendezvous relays used to find peers; they never carry session data in direct-only",
    },
    KeyInfo {
        key: KEY_NET_PUBLIC_RELAY,
        accepts: "off | on",
        about: "on = find peers through the public relay run by SosomLab when net.relay is empty (your own relays in net.relay take its place); the relay sees your device ID and IP address and cannot read your sessions; off = nothing is sent to it",
    },
    KeyInfo {
        key: KEY_NET_RELAY_QUIC_PORT,
        accepts: "0..=65535 (0 = do not ask)",
        about: "UDP port on which the relays answer address discovery; change it only if your relay uses another port or has address discovery turned off (a wrong port costs about 3 seconds each time a relay is joined)",
    },
    KeyInfo {
        key: KEY_MEM_RECLAIM,
        accepts: "0..=3600",
        about: "after traffic stops for this many seconds, memory the process no longer uses is handed back to the OS (0 = never)",
    },
    KeyInfo {
        key: KEY_AUDIT_FILE,
        accepts: "file path (empty = off; a relative path is inside the home folder)",
        about: "'expose' appends one line per connection event (UTC time, full device ID, service, result, bytes) to this file",
    },
    KeyInfo {
        key: KEY_AUDIT_MAX,
        accepts: "4096..=1073741824",
        about: "when the audit file reaches this size it is renamed to <file>.1 (replacing the older one) and a new file starts",
    },
    KeyInfo {
        key: KEY_NET_RELAY_TOKEN,
        accepts: "token of 1 to 256 letters, digits and ._~+/=- (empty = none)",
        about: "access token sent to the relays (for a relay that admits only token holders); needs https relays; 'config' never prints it",
    },
];

/// 비밀 값 — 디버그 출력에 내용이 나오지 않는다.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    /// 값이 있으면 그 값.
    pub fn get(&self) -> Option<&str> {
        (!self.0.is_empty()).then_some(self.0.as_str())
    }
}

impl core::fmt::Debug for Secret {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(if self.0.is_empty() {
            "Secret(none)"
        } else {
            "Secret(set)"
        })
    }
}

/// `config`가 비밀 값 자리에 보여 주는 글 — 설정 값으로는 받지 않는 글자(`<`)를 써서, 출력을 그대로
/// 설정 파일에 붙여도 이 글이 토큰이 되지 않는다.
pub const HIDDEN: &str = "<hidden>";

/// 토큰으로 받는 글자(HTTP Bearer 토큰의 글자 범위).
fn token_ok(value: &str) -> bool {
    value.len() <= 256
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._~+/=-".contains(&b))
}

/// 읽어 낸 설정.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// 경로 정책.
    pub policy: PathPolicy,
    /// 직접 경로 대기(초).
    pub direct_wait_secs: u64,
    /// 직접 경로 상실 유예(초).
    pub repunch_grace_secs: u64,
    /// 되걸기를 청하기까지(초 · 0 = 끔).
    pub dial_back_secs: u64,
    /// 중계 버퍼(바이트).
    pub relay_buf_bytes: usize,
    /// 머리말 대기(초).
    pub header_timeout_secs: u64,
    /// 대상 연결 대기(초).
    pub target_connect_timeout_secs: u64,
    /// UDP 흐름 유휴(초).
    pub udp_flow_idle_secs: u64,
    /// 열린 세션의 허용 재확인 간격(초).
    pub acl_recheck_secs: u64,
    /// 허용되지 않은 요청에 응답 없이 끊는다.
    pub acl_silent_deny: bool,
    /// 허용 목록에 없는 기기들의 연결 수 상한.
    pub acl_max_unknown_conns: u32,
    /// 기기 하나의 연결 수 상한.
    pub max_conns_per_peer: u32,
    /// 접속을 받는 시간대(없으면 언제나).
    pub acl_hours: Option<nlink_core::acl::Hours>,
    /// direct-only 데이터그램 판정 방식.
    pub udp_direct_guard: DatagramGuard,
    /// 데이터그램 송신 대기열(바이트).
    pub udp_send_buffer_bytes: usize,
    /// 대량 스트림으로 보는 속도(바이트/초 · 0 = 끔).
    pub relay_bulk_bytes_per_sec: u64,
    /// 경로 MTU 탐색 전 UDP 페이로드 크기.
    pub initial_mtu: u16,
    /// 스트림 수신 창(없으면 전송 기본값).
    pub stream_window_bytes: Option<u32>,
    /// 연결 송신 창(없으면 전송 기본값).
    pub send_window_bytes: Option<u64>,
    /// 연결 수신 창(없으면 전송 기본값 = 상한 없음).
    pub receive_window_bytes: Option<u32>,
    /// 상대가 한 연결에 함께 열 수 있는 스트림 수.
    pub max_streams: u32,
    /// 혼잡 제어 방식.
    pub congestion: Congestion,
    /// 상대가 조용할 때 연결을 끊기까지의 초.
    pub idle_timeout_secs: u32,
    /// 기본 로컬 포트가 쓰이는 중일 때 시도할 포트 수.
    pub port_tries: u16,
    /// 재연결 시도 사이의 최대 대기 초(0 = 끔).
    pub reconnect_max_secs: u64,
    /// 다시 걸기를 기다리는 동안 망이 달라지면 곧바로 다시 건다(기본 꺼짐 — 이득을 재기 전 · DR-14).
    pub redial_on_change: bool,
    /// 끝점 로컬 주소.
    pub bind: Vec<SocketAddr>,
    /// 되걸기용 일회용 끝점의 로컬 주소(비면 `bind`의 주소에 임의 포트).
    pub dial_back_bind: Vec<SocketAddr>,
    /// 밖에서 닿는 주소(상대에게 직접 경로 후보로 알린다).
    pub external_addr: Vec<SocketAddr>,
    /// 릴레이의 주소 발견 UDP 포트(0 = 묻지 않는다).
    pub relay_quic_port: u16,
    /// 랑데부 릴레이 URL.
    pub relay: Vec<String>,
    /// 공용 릴레이 스위치(`net.relay`가 비어 있을 때만 듣는다 — [`Settings::use_public_relay`]).
    pub public_relay: bool,
    /// 릴레이 접근 토큰(없으면 보내지 않는다).
    pub relay_token: Secret,
    /// 접속 기록 파일(빈 글 = 끔).
    pub audit_file: String,
    /// 접속 기록 파일의 크기 상한(바이트).
    pub audit_max_bytes: u64,
    /// 조용해진 뒤 메모리를 반납하기까지의 시간(초 · 0 = 끔).
    pub mem_reclaim_idle_secs: u64,
}

impl Default for Settings {
    fn default() -> Self {
        let tunnel = TunnelConfig::default();
        Self {
            policy: tunnel.policy,
            direct_wait_secs: tunnel.timers.direct_wait.as_secs(),
            repunch_grace_secs: tunnel.timers.repunch_grace.as_secs(),
            dial_back_secs: tunnel.dial_back_after.as_secs(),
            relay_buf_bytes: tunnel.relay.buf_size,
            relay_bulk_bytes_per_sec: tunnel.relay.bulk_bytes_per_sec,
            header_timeout_secs: tunnel.header_timeout.as_secs(),
            target_connect_timeout_secs: tunnel.target_connect_timeout.as_secs(),
            udp_flow_idle_secs: tunnel.udp_flow_idle.as_secs(),
            acl_recheck_secs: tunnel.acl_recheck.as_secs(),
            acl_silent_deny: tunnel.silent_deny,
            acl_max_unknown_conns: tunnel.max_unknown_conns,
            max_conns_per_peer: tunnel.max_conns_per_peer,
            acl_hours: None,
            // 기본 = selected(사용자 확정 2026-12-26 · DR-26): 릴레이로 만난 구성에서도
            // UDP가 산다. 직접 경로가 죽는 순간 릴레이로 샐 수 있는 양은 대기열 하나(`udp.send_buffer_bytes`)다.
            // 대기열은 64 KiB — 16 KiB는 한꺼번에 몰리는 UDP를 크게 버렸다(1,200바이트 × 40개 묶음에서 손실
            // 37~52% · 64 KiB는 0.4~2.3% · 12-26 실측). 틈을 더 좁히려면 사용자가 이 값을 줄인다.
            udp_send_buffer_bytes: 65_536,
            udp_direct_guard: DatagramGuard::Selected,
            initial_mtu: 1280,
            // 전송 기본값(1.25 MB)보다 작게 — 포화 전송 중에도 터널 안에 덜 쌓이게(A-16 · 실측은
            // docs/journal 2026-12-24 §16).
            stream_window_bytes: Some(524_288),
            send_window_bytes: None,
            receive_window_bytes: Some(4_194_304),
            max_streams: 64,
            // 대량 전송 중에도 작은 왕복이 덜 밀리는 쪽(A-5 · 실측은 docs/journal 2026-12-24 §17).
            congestion: Congestion::Bbr,
            idle_timeout_secs: 20,
            port_tries: 10,
            reconnect_max_secs: 30,
            redial_on_change: false,
            bind: Vec::new(),
            dial_back_bind: Vec::new(),
            external_addr: Vec::new(),
            relay_quic_port: 7842,
            relay: Vec::new(),
            public_relay: false,
            relay_token: Secret::default(),
            audit_file: String::new(),
            audit_max_bytes: 1_048_576,
            mem_reclaim_idle_secs: 5,
        }
    }
}

/// 설정 글의 오류 — 어느 줄의 어느 키가 왜 틀렸는지.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingsError {
    /// 1부터 세는 줄 번호.
    pub line: usize,
    /// 키.
    pub key: String,
    /// 받는 값 설명.
    pub accepts: &'static str,
}

impl fmt::Display for SettingsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "line {}: bad value for '{}' (accepts: {})",
            self.line, self.key, self.accepts
        )
    }
}

impl std::error::Error for SettingsError {}

fn number<T: std::str::FromStr + PartialOrd>(value: &str, min: T, max: T) -> Option<T> {
    value.parse::<T>().ok().filter(|n| *n >= min && *n <= max)
}

/// 창 크기 — `0`은 "전송 기본값"(없음), 그 밖에는 범위 안의 수.
fn window<T: std::str::FromStr + PartialOrd + Default>(
    value: &str,
    min: T,
    max: T,
) -> Option<Option<T>> {
    let n = value.parse::<T>().ok()?;
    if n == T::default() {
        Some(None)
    } else if n >= min && n <= max {
        Some(Some(n))
    } else {
        None
    }
}

fn list(value: &str) -> impl Iterator<Item = &str> {
    value
        .split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
}

impl Settings {
    /// 키 하나를 적용한다. `None` = 모르는 키 · `Some(false)` = 값이 틀림.
    fn apply(&mut self, key: &str, value: &str) -> Option<bool> {
        let ok = match key {
            KEY_PATH_POLICY => match value {
                "direct-only" => Some(PathPolicy::DirectOnly),
                "limited" => Some(PathPolicy::Limited),
                _ => None,
            }
            .map(|v| self.policy = v),
            KEY_DIRECT_WAIT => number(value, 1, 300).map(|v| self.direct_wait_secs = v),
            KEY_REPUNCH_GRACE => number(value, 0, 3600).map(|v| self.repunch_grace_secs = v),
            KEY_DIAL_BACK => number(value, 0, 60).map(|v| self.dial_back_secs = v),
            KEY_RELAY_BUF => number(value, 1024, 1_048_576).map(|v| self.relay_buf_bytes = v),
            KEY_RELAY_BULK => {
                number(value, 0, 1_073_741_824_u64).map(|v| self.relay_bulk_bytes_per_sec = v)
            }
            KEY_HEADER_TIMEOUT => number(value, 1, 120).map(|v| self.header_timeout_secs = v),
            KEY_TARGET_TIMEOUT => {
                number(value, 1, 120).map(|v| self.target_connect_timeout_secs = v)
            }
            KEY_UDP_IDLE => number(value, 5, 3600).map(|v| self.udp_flow_idle_secs = v),
            KEY_ACL_RECHECK => number(value, 1, 3600).map(|v| self.acl_recheck_secs = v),
            KEY_ACL_SILENT => match value {
                "off" => Some(false),
                "on" => Some(true),
                _ => None,
            }
            .map(|v| self.acl_silent_deny = v),
            KEY_ACL_HOURS if value.is_empty() => {
                self.acl_hours = None;
                Some(())
            }
            KEY_ACL_HOURS => nlink_core::acl::Hours::parse(value).map(|v| self.acl_hours = Some(v)),
            KEY_UDP_GUARD => match value {
                "strict" => Some(DatagramGuard::Strict),
                "selected" => Some(DatagramGuard::Selected),
                _ => None,
            }
            .map(|v| self.udp_direct_guard = v),
            KEY_UDP_SEND_BUF => {
                number(value, 4096, 4_194_304).map(|v| self.udp_send_buffer_bytes = v)
            }
            KEY_PORT_TRIES => number(value, 1, 100).map(|v| self.port_tries = v),
            KEY_RECONNECT => number(value, 0, 3600).map(|v| self.reconnect_max_secs = v),
            KEY_REDIAL_ON_CHANGE => match value {
                "off" => Some(false),
                "on" => Some(true),
                _ => None,
            }
            .map(|v| self.redial_on_change = v),
            KEY_NET_INITIAL_MTU => number(value, 1200, 1452).map(|v| self.initial_mtu = v),
            KEY_STREAM_WINDOW => {
                window(value, 16_384, 16_777_216_u32).map(|v| self.stream_window_bytes = v)
            }
            KEY_SEND_WINDOW => {
                window(value, 16_384, 134_217_728_u64).map(|v| self.send_window_bytes = v)
            }
            KEY_RECEIVE_WINDOW => {
                window(value, 65_536, 1_073_741_824_u32).map(|v| self.receive_window_bytes = v)
            }
            KEY_MAX_STREAMS => number(value, 1, 1024_u32).map(|v| self.max_streams = v),
            KEY_MAX_CONNS_PER_PEER => {
                number(value, 1, 256_u32).map(|v| self.max_conns_per_peer = v)
            }
            KEY_ACL_MAX_UNKNOWN => {
                number(value, 0, 256_u32).map(|v| self.acl_max_unknown_conns = v)
            }
            KEY_IDLE_TIMEOUT => number(value, 10, 300).map(|v| self.idle_timeout_secs = v),
            KEY_CONGESTION => match value {
                "default" => Some(Congestion::TransportDefault),
                "cubic" => Some(Congestion::Cubic),
                "newreno" => Some(Congestion::NewReno),
                "bbr" => Some(Congestion::Bbr),
                _ => None,
            }
            .map(|v| self.congestion = v),
            KEY_NET_BIND => list(value)
                .map(|a| a.parse().ok())
                .collect::<Option<Vec<_>>>()
                .map(|v| self.bind = v),
            KEY_NET_DIAL_BACK_BIND => list(value)
                .map(|a| a.parse().ok())
                .collect::<Option<Vec<_>>>()
                .map(|v| self.dial_back_bind = v),
            KEY_NET_PUBLIC_RELAY => match value {
                "off" => Some(false),
                "on" => Some(true),
                _ => None,
            }
            .map(|v| self.public_relay = v),
            KEY_NET_RELAY_QUIC_PORT => {
                number(value, 0, 65535_u16).map(|v| self.relay_quic_port = v)
            }
            KEY_NET_EXTERNAL => list(value)
                .map(|a| a.parse().ok().filter(external_addr_ok))
                .collect::<Option<Vec<_>>>()
                .map(|v| self.external_addr = v),
            KEY_NET_RELAY => {
                let urls: Vec<String> = list(value).map(str::to_owned).collect();
                let fine = urls.iter().all(|u| relay_url_ok(u));
                fine.then(|| self.relay = urls)
            }
            KEY_AUDIT_FILE => {
                (!value.chars().any(char::is_control)).then(|| self.audit_file = value.to_owned())
            }
            KEY_MEM_RECLAIM => number(value, 0, 3600_u64).map(|v| self.mem_reclaim_idle_secs = v),
            KEY_AUDIT_MAX => {
                number(value, 4096, 1_073_741_824_u64).map(|v| self.audit_max_bytes = v)
            }
            KEY_NET_RELAY_TOKEN => {
                token_ok(value).then(|| self.relay_token = Secret(value.to_owned()))
            }
            _ => return None,
        };
        Some(ok.is_some())
    }

    /// 설정 글을 읽는다. 돌려주는 것 = 설정과, 건너뛴 모르는 키 목록.
    pub fn from_text(text: &str) -> Result<(Self, Vec<String>), SettingsError> {
        let mut settings = Self::default();
        let mut unknown = Vec::new();
        for (index, raw) in text.lines().enumerate() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (key, value) = match line.split_once('=') {
                Some((k, v)) => (k.trim(), v.trim()),
                None => (line, ""),
            };
            if key == "_schema" {
                continue;
            }
            match settings.apply(key, value) {
                Some(true) => {}
                Some(false) => {
                    let accepts = KEYS.iter().find(|k| k.key == key).map_or("", |k| k.accepts);
                    return Err(SettingsError {
                        line: index + 1,
                        key: key.to_owned(),
                        accepts,
                    });
                }
                // 경고에 찍힐 이름 — 키에 쓰는 글자까지만 남긴다. `=` 없이 적은 줄(예: `키: 값`)은 줄
                // 전체가 키 자리에 오므로, 그대로 찍으면 값(토큰일 수 있다)이 기록에 샌다.
                None => unknown.push(
                    key.chars()
                        .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
                        .collect(),
                ),
            }
        }
        Ok((settings, unknown))
    }

    /// 키의 현재 값을 글로.
    fn value_of(&self, key: &str) -> String {
        match key {
            KEY_PATH_POLICY => match self.policy {
                PathPolicy::DirectOnly => "direct-only".to_owned(),
                PathPolicy::Limited => "limited".to_owned(),
            },
            KEY_DIRECT_WAIT => self.direct_wait_secs.to_string(),
            KEY_REPUNCH_GRACE => self.repunch_grace_secs.to_string(),
            KEY_DIAL_BACK => self.dial_back_secs.to_string(),
            KEY_RELAY_BUF => self.relay_buf_bytes.to_string(),
            KEY_RELAY_BULK => self.relay_bulk_bytes_per_sec.to_string(),
            KEY_HEADER_TIMEOUT => self.header_timeout_secs.to_string(),
            KEY_TARGET_TIMEOUT => self.target_connect_timeout_secs.to_string(),
            KEY_UDP_IDLE => self.udp_flow_idle_secs.to_string(),
            KEY_ACL_RECHECK => self.acl_recheck_secs.to_string(),
            KEY_ACL_SILENT => if self.acl_silent_deny { "on" } else { "off" }.to_owned(),
            KEY_ACL_HOURS => self.acl_hours.map(|h| h.to_string()).unwrap_or_default(),
            KEY_UDP_SEND_BUF => self.udp_send_buffer_bytes.to_string(),
            KEY_UDP_GUARD => match self.udp_direct_guard {
                DatagramGuard::Strict => "strict".to_owned(),
                DatagramGuard::Selected => "selected".to_owned(),
            },
            KEY_PORT_TRIES => self.port_tries.to_string(),
            KEY_RECONNECT => self.reconnect_max_secs.to_string(),
            KEY_REDIAL_ON_CHANGE => if self.redial_on_change { "on" } else { "off" }.to_owned(),
            KEY_NET_INITIAL_MTU => self.initial_mtu.to_string(),
            KEY_STREAM_WINDOW => self.stream_window_bytes.unwrap_or(0).to_string(),
            KEY_SEND_WINDOW => self.send_window_bytes.unwrap_or(0).to_string(),
            KEY_RECEIVE_WINDOW => self.receive_window_bytes.unwrap_or(0).to_string(),
            KEY_MAX_STREAMS => self.max_streams.to_string(),
            KEY_MAX_CONNS_PER_PEER => self.max_conns_per_peer.to_string(),
            KEY_ACL_MAX_UNKNOWN => self.acl_max_unknown_conns.to_string(),
            KEY_IDLE_TIMEOUT => self.idle_timeout_secs.to_string(),
            KEY_CONGESTION => match self.congestion {
                Congestion::TransportDefault => "default",
                Congestion::Cubic => "cubic",
                Congestion::NewReno => "newreno",
                Congestion::Bbr => "bbr",
            }
            .to_owned(),
            KEY_NET_BIND => self
                .bind
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(","),
            KEY_NET_DIAL_BACK_BIND => self
                .dial_back_bind
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(","),
            KEY_NET_EXTERNAL => self
                .external_addr
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(","),
            KEY_NET_PUBLIC_RELAY => if self.public_relay { "on" } else { "off" }.to_owned(),
            KEY_NET_RELAY_QUIC_PORT => self.relay_quic_port.to_string(),
            KEY_NET_RELAY => self.relay.join(","),
            KEY_NET_RELAY_TOKEN => self.relay_token.0.clone(),
            KEY_AUDIT_FILE => self.audit_file.clone(),
            KEY_AUDIT_MAX => self.audit_max_bytes.to_string(),
            KEY_MEM_RECLAIM => self.mem_reclaim_idle_secs.to_string(),
            _ => String::new(),
        }
    }

    /// 설정 글로 쓴다(모든 키 · 설명 주석 포함). `from_text`로 다시 읽으면 같은 설정이 된다.
    pub fn to_text(&self) -> String {
        let mut out = String::from("_schema=1\n");
        for info in KEYS {
            out.push_str(&format!(
                "# {} ({})\n{}={}\n",
                info.about,
                info.accepts,
                info.key,
                self.value_of(info.key)
            ));
        }
        out
    }

    /// 화면에 보여 줄 설정 글 — [`Self::to_text`]와 같되 비밀 값은 [`HIDDEN`]으로 가린다.
    pub fn to_display_text(&self) -> String {
        match self.relay_token.get() {
            Some(token) => self.to_text().replace(
                &format!("{KEY_NET_RELAY_TOKEN}={token}\n"),
                &format!("{KEY_NET_RELAY_TOKEN}={HIDDEN}\n"),
            ),
            None => self.to_text(),
        }
    }

    /// 터널 설정으로.
    pub fn tunnel(&self) -> TunnelConfig {
        TunnelConfig {
            policy: self.policy,
            timers: PathTimers {
                direct_wait: Duration::from_secs(self.direct_wait_secs),
                repunch_grace: Duration::from_secs(self.repunch_grace_secs),
            },
            relay: RelayConfig {
                buf_size: self.relay_buf_bytes,
                bulk_bytes_per_sec: self.relay_bulk_bytes_per_sec,
            },
            header_timeout: Duration::from_secs(self.header_timeout_secs),
            target_connect_timeout: Duration::from_secs(self.target_connect_timeout_secs),
            udp_flow_idle: Duration::from_secs(self.udp_flow_idle_secs),
            udp_held_nudge: TunnelConfig::default().udp_held_nudge,
            acl_recheck: Duration::from_secs(self.acl_recheck_secs),
            silent_deny: self.acl_silent_deny,
            max_conns_per_peer: self.max_conns_per_peer,
            max_unknown_conns: self.acl_max_unknown_conns,
            dial_back_after: Duration::from_secs(self.dial_back_secs),
        }
    }
}

/// 밖에서 닿는 주소로 쓸 수 있는가. 상대가 그대로 패킷을 보낼 주소라, 한 기기를 가리키지 않는 값은 받지
/// 않는다: 아무 주소(0.0.0.0 · ::) · 포트 0 · loopback(상대 자신에게 간다) · 멀티캐스트 · 브로드캐스트
/// (여럿에게 간다).
fn external_addr_ok(addr: &SocketAddr) -> bool {
    let ip = addr.ip();
    let broadcast = matches!(ip, std::net::IpAddr::V4(v4) if v4.is_broadcast());
    addr.port() != 0
        && !ip.is_unspecified()
        && !ip.is_loopback()
        && !ip.is_multicast()
        && !broadcast
}

impl Settings {
    /// 공용 릴레이를 쓸 차례인가 — 스위치가 켜져 있고 직접 정한 릴레이가 없을 때만(직접 정한 것이 그 자리를
    /// 대신한다 · DR-29).
    #[must_use]
    pub fn uses_public_relay(&self) -> bool {
        self.public_relay && self.relay.is_empty()
    }

    /// 공용 릴레이를 쓸 차례면 그것을 릴레이 목록에 넣는다(그 뒤로는 직접 정한 릴레이와 같은 길을 탄다).
    /// 넣었으면 `true`.
    ///
    /// 함께 바꾸는 둘: **접근 토큰은 지운다**(`net.relay_token`은 직접 정한 릴레이의 것이다 — 공용 릴레이에
    /// 보내지 않는다) · 주소 발견 포트는 공용 릴레이의 것으로 둔다(`net.relay_quic_port`도 직접 정한 릴레이의 것).
    pub fn apply_public_relay(&mut self) -> bool {
        if !self.uses_public_relay() {
            return false;
        }
        self.relay = vec![PUBLIC_RELAY_URL.to_owned()];
        self.relay_token = Secret::default();
        self.relay_quic_port = PUBLIC_RELAY_QUIC_PORT;
        true
    }
}

/// 설정 글에서 키 하나의 값을 바꾼 새 글을 낸다(`nexa-link config --set` · 창의 스위치가 쓰는 한 길).
/// 다른 줄(주석 · 빈 줄 · 다른 키 · 모르는 키)은 그대로 둔다. 그 키의 줄이 있으면 첫 줄을 바꾸고 나머지는
/// 지우며(뒤의 줄이 이기므로 남기면 바꾼 값이 듣지 않는다), 없으면 끝에 더한다.
///
/// **릴레이 주소(`net.relay`)가 바뀌면 접근 토큰(`net.relay_token`)의 줄을 지운다** — 토큰은 바뀌기 전 주소의
/// 릴레이에 내던 것이고, 남겨 두면 새 주소의 서버로 간다(DR-21 · 사용자 확정 2026-12-30). 전에 주소가 없었으면
/// (토큰을 먼저 적고 주소를 나중에 넣는 차례) 지우지 않는다. 지웠는지는 [`drops_relay_token`]으로 안다.
///
/// 거절하는 것(까닭은 영어): 모르는 키 · 받지 않는 값 · 줄을 넘기는 글자 · **비밀 값**(`net.relay_token` —
/// 명령줄은 프로세스 목록에 보인다. 파일을 직접 고친다) · 고친 글이 설정으로 읽히지 않는 경우(다른 줄이 틀렸다).
pub fn set_in_text(text: &str, key: &str, value: &str) -> Result<String, String> {
    let value = value.trim();
    let Some(info) = KEYS.iter().find(|k| k.key == key) else {
        // 키 자리에 값이 붙어 왔을 수 있다(`key:value=`) — 키에 쓰는 글자까지만 찍는다.
        return Err(format!(
            "unknown setting '{}' (see 'nexa-link config' for the keys)",
            key_part(key)
        ));
    };
    if key == KEY_NET_RELAY_TOKEN {
        return Err(format!(
            "'{key}' is a secret and a command line can be seen by other programs: put it in the settings file with an editor"
        ));
    }
    if value.contains(char::is_control) || Settings::default().apply(key, value) != Some(true) {
        return Err(format!("bad value for '{key}' (accepts: {})", info.accepts));
    }
    let names = |raw: &str| {
        let line = raw.trim();
        !line.starts_with('#') && line.split_once('=').map_or(line, |(k, _)| k.trim()) == key
    };
    // 줄 끝(LF · CRLF)까지 그대로 둔다 — 다른 줄은 한 바이트도 바꾸지 않는다.
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut out = String::with_capacity(text.len() + key.len() + value.len() + 4);
    let mut placed = false;
    for raw in text.split_inclusive('\n') {
        let body = raw.trim_end_matches(['\r', '\n']);
        if !names(body) {
            out.push_str(raw);
            continue;
        }
        if placed {
            continue;
        }
        out.push_str(&format!("{key}={value}"));
        out.push_str(&raw[body.len()..]);
        placed = true;
    }
    if !placed {
        if !out.is_empty() && !out.ends_with('\n') {
            out.push_str(eol);
        }
        out.push_str(&format!("{key}={value}{eol}"));
    }
    let (after, _) = Settings::from_text(&out).map_err(|e| e.to_string())?;
    if key == KEY_NET_RELAY && after.relay_token.get().is_some() {
        let before = Settings::from_text(text).map(|(s, _)| s.relay);
        if before.is_ok_and(|was| !was.is_empty() && was != after.relay) {
            out = out
                .split_inclusive('\n')
                .filter(|raw| !names_key(raw, KEY_NET_RELAY_TOKEN))
                .collect();
        }
    }
    Ok(out)
}

/// 그 줄이 `key`의 줄인가(주석 줄은 아니다).
fn names_key(raw: &str, key: &str) -> bool {
    let line = raw.trim();
    !line.starts_with('#') && line.split_once('=').map_or(line, |(k, _)| k.trim()) == key
}

/// `set_in_text`가 접근 토큰을 지웠는가 — 고치기 전 글에는 토큰이 있고 고친 글에는 없다(알릴 때 쓴다).
#[must_use]
pub fn drops_relay_token(before: &str, after: &str) -> bool {
    let has =
        |text: &str| Settings::from_text(text).is_ok_and(|(s, _)| s.relay_token.get().is_some());
    has(before) && !has(after)
}

/// 오류 글에 찍을 키 부분 — 설정 키에 쓰는 글자(영문 소문자 · 숫자 · `.` · `_`)가 이어지는 데까지만.
/// 사용자가 키와 값을 틀린 꼴로 붙여 쓰면(`key:value`) 그 값이 비밀일 수 있다.
#[must_use]
pub fn key_part(text: &str) -> &str {
    const MAX: usize = 40;
    let end = text
        .char_indices()
        .find(|(i, c)| {
            *i >= MAX || !(c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_'))
        })
        .map_or(text.len(), |(i, _)| i);
    &text[..end]
}

/// 릴레이 주소로 받아도 되는가 — `https://…`이거나, 평문 `http://`이면 **이 PC 자신**(loopback)일 때만.
///
/// 평문 릴레이로는 기기 ID와 "누가 누구와 이어지려 하는가"가 길목에서 그대로 보이고 주소 교환을
/// 바꿔치기할 수 있다(터널 내용은 그래도 종단 간 암호화다). 시험용 릴레이를 다른 PC에 두려면 TLS를
/// 붙이거나 그 PC로 포트를 넘겨(예: `ssh -L`) loopback 주소로 쓴다.
#[must_use]
pub fn relay_url_ok(url: &str) -> bool {
    if url.starts_with("https://") {
        return true;
    }
    let Some(rest) = url.strip_prefix("http://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.contains('@') {
        return false;
    }
    let host = match authority.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or(""),
        None => authority
            .rsplit_once(':')
            .map_or(authority, |(host, _)| host),
    };
    host == "localhost"
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_text_is_defaults_and_defaults_match_tunnel_defaults() {
        let (s, unknown) = Settings::from_text("").expect("parse");
        assert_eq!(s, Settings::default());
        assert!(unknown.is_empty());
        assert_eq!(s.tunnel(), TunnelConfig::default());
        assert_eq!(s.policy, PathPolicy::DirectOnly);
    }

    #[test]
    fn text_round_trips_and_lists_every_key() {
        let custom = Settings {
            policy: PathPolicy::Limited,
            direct_wait_secs: 7,
            repunch_grace_secs: 0,
            dial_back_secs: 9,
            relay_buf_bytes: 4096,
            relay_bulk_bytes_per_sec: 131_072,
            header_timeout_secs: 3,
            target_connect_timeout_secs: 9,
            udp_flow_idle_secs: 120,
            acl_recheck_secs: 2,
            acl_silent_deny: true,
            acl_max_unknown_conns: 2,
            max_conns_per_peer: 3,
            acl_hours: nlink_core::acl::Hours::parse("22:00-06:00+09:00"),
            udp_send_buffer_bytes: 8192,
            udp_direct_guard: DatagramGuard::Selected,
            initial_mtu: 1300,
            stream_window_bytes: Some(262_144),
            send_window_bytes: None,
            receive_window_bytes: None,
            max_streams: 8,
            congestion: Congestion::Bbr,
            idle_timeout_secs: 45,
            port_tries: 3,
            reconnect_max_secs: 0,
            redial_on_change: true,
            bind: vec![
                "127.0.0.1:0".parse().expect("addr"),
                "[::1]:7000".parse().expect("addr"),
            ],
            dial_back_bind: vec!["127.0.0.1:0".parse().expect("addr")],
            relay_quic_port: 3478,
            public_relay: true,
            external_addr: vec![
                "192.0.2.7:4242".parse().expect("addr"),
                "[2001:db8::7]:4242".parse().expect("addr"),
            ],
            relay: vec!["https://relay.example".to_owned()],
            relay_token: Secret("tok-1.A.b~c+d/e=".to_owned()),
            audit_file: "logs/audit log.txt".to_owned(),
            audit_max_bytes: 4096,
            mem_reclaim_idle_secs: 0,
        };
        for s in [Settings::default(), custom] {
            let text = s.to_text();
            for info in KEYS {
                assert!(
                    text.contains(&format!("\n{}=", info.key)),
                    "{} missing",
                    info.key
                );
            }
            assert_eq!(Settings::from_text(&text), Ok((s, Vec::new())));
        }
    }

    #[test]
    fn reads_values_comments_blank_lines_and_crlf() {
        let text = "# comment\r\n\r\n path.direct_wait_secs = 20 \r\nrelay.buf_bytes=8192\nnet.bind=127.0.0.1:9, \n";
        let (s, _) = Settings::from_text(text).expect("parse");
        assert_eq!(s.direct_wait_secs, 20);
        assert_eq!(s.relay_buf_bytes, 8192);
        assert_eq!(s.bind, vec!["127.0.0.1:9".parse().expect("addr")]);
        assert_eq!(s.tunnel().timers.direct_wait, Duration::from_secs(20));
    }

    #[test]
    fn unknown_keys_are_reported_not_fatal() {
        let (s, unknown) =
            Settings::from_text("future.key=1\npath.direct_wait_secs=5\nloose-word\n")
                .expect("parse");
        assert_eq!(s.direct_wait_secs, 5);
        assert_eq!(
            unknown,
            vec!["future.key".to_owned(), "loose-word".to_owned()]
        );
    }

    #[test]
    fn bad_values_of_known_keys_are_errors_with_line_numbers() {
        for (text, line, key) in [
            ("path.policy=fastest", 1, KEY_PATH_POLICY),
            ("\npath.direct_wait_secs=0", 2, KEY_DIRECT_WAIT),
            ("path.direct_wait_secs=301", 1, KEY_DIRECT_WAIT),
            ("path.repunch_grace_secs=-1", 1, KEY_REPUNCH_GRACE),
            ("relay.buf_bytes=1023", 1, KEY_RELAY_BUF),
            ("relay.buf_bytes=", 1, KEY_RELAY_BUF),
            ("tunnel.header_timeout_secs=abc", 1, KEY_HEADER_TIMEOUT),
            (
                "tunnel.target_connect_timeout_secs=121",
                1,
                KEY_TARGET_TIMEOUT,
            ),
            ("net.bind=127.0.0.1", 1, KEY_NET_BIND),
            ("net.external_addr=192.0.2.7", 1, KEY_NET_EXTERNAL),
            ("net.external_addr=192.0.2.7:0", 1, KEY_NET_EXTERNAL),
            ("net.external_addr=0.0.0.0:4242", 1, KEY_NET_EXTERNAL),
            ("net.external_addr=[::]:4242", 1, KEY_NET_EXTERNAL),
            ("net.external_addr=127.0.0.1:4242", 1, KEY_NET_EXTERNAL),
            ("net.external_addr=[::1]:4242", 1, KEY_NET_EXTERNAL),
            ("net.external_addr=224.0.0.1:4242", 1, KEY_NET_EXTERNAL),
            (
                "net.external_addr=255.255.255.255:4242",
                1,
                KEY_NET_EXTERNAL,
            ),
            ("net.external_addr=192.0.2.7:4242,nope", 1, KEY_NET_EXTERNAL),
            ("net.relay=relay.example", 1, KEY_NET_RELAY),
            ("net.relay_quic_port=65536", 1, KEY_NET_RELAY_QUIC_PORT),
            ("net.relay_quic_port=-1", 1, KEY_NET_RELAY_QUIC_PORT),
            ("net.relay=http://relay.example", 1, KEY_NET_RELAY),
            ("net.relay_token=has space", 1, KEY_NET_RELAY_TOKEN),
            ("acl.silent_deny=yes", 1, KEY_ACL_SILENT),
            ("acl.hours=9-18", 1, KEY_ACL_HOURS),
            ("audit.max_bytes=4095", 1, KEY_AUDIT_MAX),
            ("net.relay_token=<hidden>", 1, KEY_NET_RELAY_TOKEN),
        ] {
            let got = Settings::from_text(text).expect_err(text);
            assert_eq!((got.line, got.key.as_str()), (line, key), "{text}");
            assert!(!got.accepts.is_empty());
            assert!(got.to_string().contains(key));
        }
    }

    #[test]
    fn boundaries_are_accepted() {
        let text = "path.direct_wait_secs=1\npath.repunch_grace_secs=3600\nrelay.buf_bytes=1048576\nnet.bind=\nnet.relay=";
        let (s, _) = Settings::from_text(text).expect("parse");
        assert_eq!(
            (s.direct_wait_secs, s.repunch_grace_secs, s.relay_buf_bytes),
            (1, 3600, 1_048_576)
        );
        assert!(s.bind.is_empty() && s.relay.is_empty());
    }

    #[test]
    fn plain_http_relays_are_accepted_only_on_this_machine() {
        for good in [
            "https://relay.example",
            "https://relay.example:8443/path",
            "http://127.0.0.1:3340",
            "http://127.9.9.9",
            "http://localhost:3340/",
            "http://[::1]:3340",
        ] {
            assert!(relay_url_ok(good), "{good}");
        }
        for bad in [
            "http://relay.example",
            "http://192.0.2.7:3340",
            "http://127.0.0.1.relay.example",
            "http://localhost.relay.example:80",
            "http://user@127.0.0.1:3340",
            "http://127.0.0.1@relay.example",
            "http://[2001:db8::1]:3340",
            "http://",
            "relay.example",
            "ftp://127.0.0.1",
        ] {
            assert!(!relay_url_ok(bad), "{bad}");
        }
    }

    #[test]
    fn setting_one_key_in_the_text_keeps_every_other_line() {
        let text = "# mine\nnet.bind = 127.0.0.1:0\n\nfuture.key=1\nacl.silent_deny=off\nacl.silent_deny=on";
        // 있는 키: 첫 줄을 바꾸고 뒤의 같은 키 줄은 지운다. 나머지는 그대로(주석 · 빈 줄 · 모르는 키).
        let set = set_in_text(text, KEY_ACL_SILENT, "off").expect("set");
        assert_eq!(
            set,
            "# mine\nnet.bind = 127.0.0.1:0\n\nfuture.key=1\nacl.silent_deny=off\n"
        );
        // 없는 키: 끝에 더한다 · 빈 글에서도 된다.
        let added = set_in_text(text, KEY_NET_PUBLIC_RELAY, " on ").expect("add");
        assert!(
            added.ends_with("acl.silent_deny=on\nnet.public_relay=on\n"),
            "{added}"
        );
        assert_eq!(
            set_in_text("", KEY_NET_PUBLIC_RELAY, "on").expect("empty"),
            "net.public_relay=on\n"
        );
        // 비워서 기본으로 돌리는 키.
        assert_eq!(
            set_in_text("net.relay=https://relay.example\n", KEY_NET_RELAY, "").expect("clear"),
            "net.relay=\n"
        );
        // 주석 처리된 줄은 그 키의 줄이 아니다.
        let kept =
            set_in_text("#net.public_relay=on\n", KEY_NET_PUBLIC_RELAY, "off").expect("comment");
        assert_eq!(kept, "#net.public_relay=on\nnet.public_relay=off\n");
        // 거절: 모르는 키 · 틀린 값 · 줄을 넘기는 값 · 비밀 값 · 다른 줄이 틀린 파일.
        assert!(set_in_text("", "acl.off", "1").is_err_and(|e| e.contains("unknown setting")));
        assert!(set_in_text("", KEY_NET_PUBLIC_RELAY, "yes").is_err_and(|e| e.contains("off | on")));
        assert!(set_in_text("", KEY_NET_RELAY, "https://a\nacl.x=1").is_err());
        let secret = set_in_text("", KEY_NET_RELAY_TOKEN, "s3cret-Token").expect_err("secret");
        assert!(
            secret.contains("secret") && !secret.contains("s3cret-Token"),
            "{secret}"
        );
        assert!(set_in_text("net.bind=nope\n", KEY_NET_PUBLIC_RELAY, "on").is_err());
        // 줄 끝은 그대로다(CRLF 파일 · 끝에 줄바꿈이 없는 파일) — 값이 같으면 글도 같다.
        let crlf = "# mine\r\nnet.public_relay=off\r\nacl.silent_deny=on\r\n";
        assert_eq!(
            set_in_text(crlf, KEY_NET_PUBLIC_RELAY, "off").expect("same"),
            crlf
        );
        assert_eq!(
            set_in_text(crlf, KEY_NET_PUBLIC_RELAY, "on").expect("crlf"),
            "# mine\r\nnet.public_relay=on\r\nacl.silent_deny=on\r\n"
        );
        assert_eq!(
            set_in_text("# mine\r\nacl.silent_deny=on", KEY_NET_PUBLIC_RELAY, "on").expect("add"),
            "# mine\r\nacl.silent_deny=on\r\nnet.public_relay=on\r\n"
        );
        let bare = "net.public_relay=on";
        assert_eq!(
            set_in_text(bare, KEY_NET_PUBLIC_RELAY, "on").expect("bare"),
            bare
        );
        // 키 자리에 붙어 온 값은 오류 글에 실리지 않는다.
        let glued = set_in_text("", "net.relay_token:s3cret", "").expect_err("glued");
        assert!(
            glued.contains("'net.relay_token'") && !glued.contains("s3cret"),
            "{glued}"
        );
        assert_eq!(key_part("net.bind"), "net.bind");
        assert_eq!(key_part("Net"), "");
        assert_eq!(key_part(&"a".repeat(99)).len(), 40);
    }

    #[test]
    fn changing_the_relay_address_drops_the_token_of_the_old_one() {
        let old = "# mine\nnet.relay=https://a.relay.example\nnet.relay_token=tok-A\nacl.silent_deny=on\n";
        // 다른 주소로 · 비우기: 토큰 줄만 사라지고 다른 줄은 그대로다.
        let moved = set_in_text(old, KEY_NET_RELAY, "https://b.relay.example").expect("moved");
        assert_eq!(
            moved,
            "# mine\nnet.relay=https://b.relay.example\nacl.silent_deny=on\n"
        );
        assert!(drops_relay_token(old, &moved));
        let emptied = set_in_text(old, KEY_NET_RELAY, "").expect("emptied");
        assert!(!emptied.contains("tok-A") && drops_relay_token(old, &emptied));
        // 같은 주소를 다시 적으면 그대로다.
        let same = set_in_text(old, KEY_NET_RELAY, "https://a.relay.example").expect("same");
        assert_eq!(same, old);
        assert!(!drops_relay_token(old, &same));
        // 다른 키를 바꿀 때도 그대로다.
        let other = set_in_text(old, KEY_NET_PUBLIC_RELAY, "on").expect("other");
        assert!(other.contains("net.relay_token=tok-A"));
        // 주소가 없던 자리에 처음 넣을 때는 지우지 않는다(토큰을 먼저 적어 둔 차례).
        let first = set_in_text(
            "net.relay_token=tok-A\n",
            KEY_NET_RELAY,
            "https://a.relay.example",
        )
        .expect("first");
        assert!(first.contains("net.relay_token=tok-A"));
    }

    #[test]
    fn the_public_relay_is_off_by_default_and_never_gets_the_token_of_a_private_one() {
        // 기본: 꺼져 있고 릴레이 목록은 빈 채다(아무 데도 보내지 않는다).
        let mut plain = Settings::default();
        assert!(!plain.public_relay && !plain.apply_public_relay() && plain.relay.is_empty());
        // 켜면 공용 릴레이 하나 — 직접 정한 릴레이용 토큰과 포트는 따라가지 않는다.
        let (mut on, _) = Settings::from_text(
            "net.public_relay=on\nnet.relay_token=s3cret-Token\nnet.relay_quic_port=3478",
        )
        .expect("parse");
        assert!(on.uses_public_relay() && on.apply_public_relay());
        assert_eq!(on.relay, [PUBLIC_RELAY_URL]);
        assert_eq!(on.relay_token.get(), None);
        assert_eq!(on.relay_quic_port, PUBLIC_RELAY_QUIC_PORT);
        assert!(relay_url_ok(PUBLIC_RELAY_URL));
        // 직접 정한 릴레이가 있으면 그것이 자리를 대신한다(스위치가 켜져 있어도 공용은 쓰지 않는다).
        let (mut own, _) = Settings::from_text(
            "net.public_relay=on\nnet.relay=https://relay.example\nnet.relay_token=tok",
        )
        .expect("parse");
        assert!(!own.apply_public_relay());
        assert_eq!(own.relay, ["https://relay.example"]);
        assert_eq!(own.relay_token.get(), Some("tok"));
        // 값은 off | on뿐이고, 되쓴 글에 스위치가 그대로 남는다(주소로 바뀌어 적히지 않는다).
        assert!(Settings::from_text("net.public_relay=yes").is_err());
        let (kept, _) = Settings::from_text("net.public_relay=on").expect("parse");
        let shown = kept.to_display_text();
        assert!(
            shown.contains("net.public_relay=on\n") && !shown.contains("sosomlab"),
            "{shown}"
        );
    }

    #[test]
    fn display_text_hides_the_relay_token_and_cannot_be_read_back_as_one() {
        let (s, _) = Settings::from_text("net.relay_token=s3cret-Token").expect("parse");
        assert_eq!(s.relay_token.get(), Some("s3cret-Token"));
        let shown = s.to_display_text();
        assert!(!shown.contains("s3cret-Token"), "{shown}");
        assert!(shown.contains("net.relay_token=<hidden>\n"));
        assert!(!format!("{s:?}").contains("s3cret-Token"));
        // 가린 출력을 그대로 설정 파일로 쓰면 토큰이 되지 않고 오류로 멈춘다.
        assert!(Settings::from_text(&shown).is_err());
        // 토큰이 없으면 두 출력은 같다.
        let none = Settings::default();
        assert_eq!(none.to_display_text(), none.to_text());
    }

    #[test]
    fn unknown_key_names_never_carry_the_rest_of_the_line() {
        let (_, unknown) =
            Settings::from_text("net.relay_token: s3cret\nfuture.key=1\nnet.relay_token s3cret")
                .expect("parse");
        assert_eq!(
            unknown,
            ["net.relay_token", "future.key", "net.relay_token"]
        );
    }
}
