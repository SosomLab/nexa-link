//! 터널 흐름 — 제공 측 [`serve`]와 접속 측 [`forward`].
//!
//! - 제공 측: 들어온 스트림의 머리말을 읽고 → 허용 목록으로 판정 → 이 PC의 loopback 포트에 붙여 중계한다.
//! - 접속 측: loopback 리스너로 들어온 로컬 연결마다 스트림을 열어 서비스를 요청하고 중계한다.
//! - 경로 정책(core의 [`decide`])을 실행한다: direct-only에서는 스트림을 직접 경로에 고정하고,
//!   직접 경로를 기다리다 못 얻거나 잃고 유예가 지나면 연결을 끊는다.
//!
//! 끌 수 없는 기본선: 허용 목록 판정 · loopback 한정(대상도 리스너도) · direct-only의 직접 경로 고정.

use std::collections::HashMap;
use std::fmt;
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use nlink_core::acl::{Access, Decision};
use nlink_core::id::PeerId;
use nlink_core::policy::{decide, Action, EndReason, PathPolicy, PathTimers, Phase, Route};
use nlink_core::service::Service;
use nlink_core::transport::{
    Connection, DatagramError, PeerAddr, RecvStream, SendStream, Transport, TransportError,
    TransportResult,
};
use nlink_core::wire::{
    Kind, Reply, Request, WireError, DIAL_BACK_ID_LEN, FLOW_ID_LEN, MAX_REQUEST_LEN, RESPONSE_LEN,
};
use tokio::io::AsyncWriteExt;
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinSet;
use tokio::time::{sleep, timeout, Instant};

use crate::relay::{relay, RelayConfig, RelayOutcome};
use crate::sessions::Sessions;
use crate::udp::{self, FlowStats};

/// 요청을 읽는 버퍼 — 머리말 최대 길이 + 데이터그램 요청의 흐름 번호.
const REQUEST_BUF: usize = MAX_REQUEST_LEN + FLOW_ID_LEN;
/// 수락이 (끝점이 닫힌 것 말고) 오류를 냈을 때 다시 받기 전에 쉬는 시간.
const ACCEPT_BACKOFF: Duration = Duration::from_millis(100);

/// 양쪽이 함께 쓰는 터널 설정.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TunnelConfig {
    /// 경로 정책.
    pub policy: PathPolicy,
    /// 직접 경로를 기다리는 시간들.
    pub timers: PathTimers,
    /// 중계 버퍼.
    pub relay: RelayConfig,
    /// 스트림이 열린 뒤 머리말이 다 올 때까지 기다리는 시간(제공 측).
    pub header_timeout: Duration,
    /// 이 PC의 대상 서비스에 붙을 때 기다리는 시간(제공 측).
    pub target_connect_timeout: Duration,
    /// UDP 흐름이 이만큼 조용하면 닫는다(양쪽).
    pub udp_flow_idle: Duration,
    /// UDP 답이 직접 경로 보호에 붙잡힌 동안 제공 측이 그 흐름의 제어 스트림에 한 바이트를 쓰는 간격 —
    /// 경로 유휴 시간(약 15초)보다 충분히 짧아야 직접 경로가 유휴로 죽지 않는다(T-64).
    pub udp_held_nudge: Duration,
    /// 제공 측이 열린 세션의 허용 여부를 다시 확인하는 간격 — 회수가 열린 세션에 닿는 최대 시간.
    pub acl_recheck: Duration,
    /// 허용되지 않은 요청에 거절 응답을 보내지 않고 스트림만 끊는다(인증 전 무응답 · 옵션).
    pub silent_deny: bool,
    /// 기기 하나가 함께 맺어 둘 수 있는 연결 수(넘치면 새 연결을 곧바로 닫는다).
    pub max_conns_per_peer: u32,
    /// 허용 목록에 없는 기기들이 함께 맺어 둘 수 있는 연결 수 — 기기 ID는 얼마든지 새로 만들 수 있으므로
    /// 기기별 상한만으로는 모르는 기기의 연결을 묶지 못한다. 허용된 기기는 이 수에 들지 않는다.
    pub max_unknown_conns: u32,
    /// 접속 측: 붙은 뒤 이만큼 기다려도 직접 경로가 없으면 제공 측에 되걸기를 청한다(0 = 청하지 않는다).
    /// 제공 측은 이 값과 상관없이 허용된 기기의 청을 들어준다.
    pub dial_back_after: Duration,
}

impl Default for TunnelConfig {
    fn default() -> Self {
        Self {
            policy: PathPolicy::DirectOnly,
            timers: PathTimers::default(),
            relay: RelayConfig::default(),
            header_timeout: Duration::from_secs(10),
            target_connect_timeout: Duration::from_secs(5),
            udp_flow_idle: Duration::from_secs(60),
            udp_held_nudge: Duration::from_secs(4),
            acl_recheck: Duration::from_secs(5),
            silent_deny: false,
            max_conns_per_peer: 16,
            max_unknown_conns: 4,
            dial_back_after: Duration::from_secs(3),
        }
    }
}

/// 스트림 하나가 끝났을 때의 기록(감사 로그의 재료).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StreamReport {
    /// 상대 기기.
    pub peer: PeerId,
    /// 요청된 서비스(머리말을 읽지 못했으면 없음).
    pub service: Option<Service>,
    /// 응답 결과(응답을 주고받기 전에 끊겼으면 없음).
    pub reply: Option<Reply>,
    /// 중계 결과(TCP 스트림이 중계까지 갔을 때).
    pub outcome: Option<RelayOutcome>,
    /// 데이터그램 통계(UDP 흐름이었을 때).
    pub datagrams: Option<FlowStats>,
    /// 열려 있던 중에 허용이 회수돼 제공 측이 끊었다.
    pub revoked: bool,
}

/// 터널에서 일어난 일을 받는 쪽(로그 · 화면). 기본 구현은 아무것도 하지 않는다.
pub trait Audit: fmt::Debug + Send + Sync {
    /// 원격 데이터를 보낼 길이 정해졌다.
    fn route_ready(&self, _peer: PeerId, _route: Route) {}
    /// 스트림 하나가 끝났다.
    fn stream_closed(&self, _report: &StreamReport) {}
    /// 경로 정책이 연결을 끝냈다.
    fn path_ended(&self, _peer: PeerId, _reason: EndReason) {}
    /// UDP 데이터그램이 나가기 시작했거나(`open`) 직접 경로 보호(`udp.direct_guard`)에 막혀 버려지기
    /// 시작했다. 바뀔 때만 불린다 — 사용자가 "지금 UDP가 도는가"를 바로 볼 수 있게 하는 자리다.
    fn datagram_gate(&self, _peer: PeerId, _service: Service, _open: bool) {}
    /// 되걸기: 제공 측이 허용된 기기의 청을 받아 그 기기에 연결을 걸기 시작했다(`asked` = 청을 받은 쪽),
    /// 또는 접속 측이 되걸려 온 연결로 옮겨 탔다(`asked` 아님).
    fn dialed_back(&self, _peer: PeerId, _asked: bool) {}
}

/// 아무것도 기록하지 않는 [`Audit`].
#[derive(Clone, Copy, Debug, Default)]
pub struct NoAudit;

impl Audit for NoAudit {}

/// 터널 흐름이 끝난 까닭.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TunnelEnd {
    /// 경로 정책이 끝냈다.
    Path(EndReason),
    /// 전송(끝점 · 연결)이 닫혔다.
    Transport(TransportError),
    /// 로컬 리스너 오류.
    Listener(io::ErrorKind),
    /// 이 판이 아직 지원하지 않는 설정이다(조용히 넘기지 않는다).
    Unsupported(&'static str),
    /// 리스너가 loopback이 아니다 — 받지 않는다.
    NotLoopback,
    /// 상대가 서비스를 열어 주지 않았다(응답을 받기 전에 끊겼으면 `None`).
    Refused(Option<Reply>),
}

impl TunnelEnd {
    /// 다시 연결해 볼 만한 끝인가 — 전송이 끊겼거나 직접 경로를 잃은 경우.
    /// 설정 · 리스너 · 거절처럼 다시 해도 같은 결과인 것은 아니다.
    pub const fn is_retryable(&self) -> bool {
        matches!(self, Self::Path(_) | Self::Transport(_))
    }
}

/// 상대가 "직접 경로를 만들지 못했다"며 먼저 닫았으면 이쪽 기록에도 같은 까닭으로 남긴다 — 접속 측이
/// 늘 한발 먼저 포기해서, 이것이 없으면 제공 측 주인은 아무것도 보지 못한다(기본 설정 실측 0/21).
fn note_peer_gave_up(e: &TransportError, peer: PeerId, audit: &dyn Audit) {
    if e.kind == nlink_core::transport::TransportErrorKind::ClosedNoDirectPath {
        audit.path_ended(peer, EndReason::NoDirectPath);
    }
}

/// 이 끝을 상대에게 알릴 닫는 사유 — 경로 정책으로 끝났을 때만. "직접 경로를 만들지 못했다"는 따로 가른다:
/// 양쪽이 같은 시간만큼 기다리다 거의 동시에 포기하므로 늦은 쪽은 닫힘만 받는다 — 그쪽도 까닭을 알릴 수 있게.
/// 쓰던 경로를 잃은 것은 망이 흔들린 것이라 뭉뚱그린 사유로 둔다.
pub const fn path_close_reason(end: &TunnelEnd) -> Option<&'static str> {
    match end {
        TunnelEnd::Path(EndReason::NoDirectPath) => {
            Some(nlink_core::transport::CLOSE_NO_DIRECT_PATH)
        }
        TunnelEnd::Path(_) => Some("path policy"),
        _ => None,
    }
}

/// 상대가 "직접 경로를 만들지 못했다"며 닫아서 끝났는가.
pub fn peer_found_no_direct_path(end: &TunnelEnd) -> bool {
    matches!(end, TunnelEnd::Transport(e)
        if e.kind == nlink_core::transport::TransportErrorKind::ClosedNoDirectPath)
}

/// 이 판이 실행할 수 있는 정책인지. `Limited`(속도 제한 릴레이)는 확장 지점만 있고 아직 실행하지 않는다.
fn check_policy(policy: PathPolicy) -> Result<(), TunnelEnd> {
    match policy {
        PathPolicy::DirectOnly => Ok(()),
        PathPolicy::Limited => Err(TunnelEnd::Unsupported(
            "path policy 'limited' is not implemented yet",
        )),
    }
}

/// 리스너 주소가 이 PC 안에서만 닿는 주소인지.
pub fn is_loopback(addr: &SocketAddr) -> bool {
    addr.ip().is_loopback()
}

/// loopback(127.0.0.1)에만 묶인 리스너를 연다. `port` 0이면 빈 포트.
pub async fn bind_loopback(port: u16) -> io::Result<TcpListener> {
    TcpListener::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port)).await
}

/// `first`부터 차례로 시도할 포트들 — 최대 `tries`개 · 65535를 넘지 않는다.
pub fn port_candidates(first: u16, tries: u16) -> impl Iterator<Item = u16> {
    (0..tries).map_while(move |i| first.checked_add(i))
}

/// 이 오류는 "그 포트를 쓸 수 없다"는 뜻인가 — 그렇다면 다음 포트를 해 볼 만하다.
///
/// 쓰이는 중(`AddrInUse`)과 함께 `PermissionDenied`도 넣는다: Windows는 다른 프로그램이 혼자 쓰겠다고
/// 잡은 포트나 OS가 따로 떼어 둔 범위의 포트에 "쓰이는 중"이 아니라 접근 거부(10013)를 돌려준다
/// (CI의 Windows에서 실제로 났다). 유닉스에서 권한이 없어 못 여는 낮은 포트도 같은 종류다 — 다음
/// 포트들도 못 열면 마지막 오류가 그대로 나간다.
pub fn port_unusable(kind: io::ErrorKind) -> bool {
    matches!(
        kind,
        io::ErrorKind::AddrInUse | io::ErrorKind::PermissionDenied
    )
}

/// loopback 리스너를 `first` 포트에 열고, 그 포트를 쓸 수 없으면 다음 포트로 옮겨 가며 연다.
/// 포트 탓([`port_unusable`])이 아닌 오류는 곧바로 돌려준다.
pub async fn bind_loopback_near(first: u16, tries: u16) -> io::Result<TcpListener> {
    let mut last = io::Error::new(io::ErrorKind::InvalidInput, "no port to try");
    for port in port_candidates(first, tries) {
        match bind_loopback(port).await {
            Ok(listener) => return Ok(listener),
            Err(e) if port_unusable(e.kind()) => last = e,
            Err(e) => return Err(e),
        }
    }
    Err(last)
}

// ───────────────────────── 경로 정책 감시 ─────────────────────────

/// 경로 정책을 실행한다: 연결의 경로 상태를 지켜보다가 정책이 끝내라고 하면 그 까닭을 돌려준다.
///
/// 길이 처음 정해지면 `audit.route_ready`를 부른다. 연결이 닫히면 전송 오류로 끝난다.
pub async fn watch_path<C: Connection>(
    conn: &C,
    cfg: &TunnelConfig,
    audit: &dyn Audit,
) -> TunnelEnd {
    let started = Instant::now();
    let mut established = false;
    let mut lost_at: Option<Instant> = None;
    let mut state = conn.path_state();
    loop {
        let phase = if established {
            Phase::Established {
                lost_for: lost_at.map_or(Duration::ZERO, |t| t.elapsed()),
            }
        } else {
            Phase::Connecting {
                elapsed: started.elapsed(),
            }
        };
        let wait = match decide(cfg.policy, state, phase, cfg.timers) {
            Action::End(reason) => {
                audit.path_ended(conn.peer(), reason);
                return TunnelEnd::Path(reason);
            }
            Action::Send(route) => {
                if !established {
                    established = true;
                    audit.route_ready(conn.peer(), route);
                }
                lost_at = None;
                None
            }
            Action::Hold => Some(match phase {
                Phase::Connecting { elapsed } => cfg.timers.direct_wait.saturating_sub(elapsed),
                Phase::Established { lost_for } => {
                    if lost_at.is_none() {
                        lost_at = Some(Instant::now());
                    }
                    cfg.timers.repunch_grace.saturating_sub(lost_for)
                }
            }),
        };
        let changed = match wait {
            None => conn.path_changed(state).await.map(Some),
            Some(d) => tokio::select! {
                r = conn.path_changed(state) => r.map(Some),
                () = sleep(d) => Ok(None),
            },
        };
        match changed {
            Ok(Some(now)) => state = now,
            Ok(None) => {}
            Err(e) => return TunnelEnd::Transport(e),
        }
    }
}

// ───────────────────────── 제공 측 ─────────────────────────

/// 제공 측 설정.
#[derive(Clone, Debug)]
pub struct ServeConfig {
    /// 누가 무엇에 붙을 수 있는지 — 요청(스트림 · UDP 흐름)마다 묻는다.
    pub acl: Arc<dyn Access>,
    /// 열린 세션 등록부(제어 통로의 `status`가 읽는다).
    pub sessions: Arc<Sessions>,
    /// 터널 설정.
    pub tunnel: TunnelConfig,
    /// 기록 받는 쪽.
    pub audit: Arc<dyn Audit>,
}

/// 들어오는 연결을 받아 서비스한다. 끝점이 닫힐 때까지 돈다. 이 future를 버리면 진행 중인 중계도 함께 끝난다.
pub async fn serve<T>(transport: Arc<T>, cfg: Arc<ServeConfig>) -> TunnelEnd
where
    T: Transport + 'static,
    T::Conn: 'static,
    <T::Conn as Connection>::Send: 'static,
    <T::Conn as Connection>::Recv: 'static,
{
    serve_sharing(transport, cfg, Arc::new(DialBacks::new())).await
}

/// 되걸려 올 연결을 기다리는 자리들 — 한 끝점이 접속을 **받으면서**(이 모듈의 [`serve`]) 다른 기기로
/// **걸기도** 할 때 쓴다. 되걸려 온 연결은 받는 고리 하나로만 들어오므로, 거는 쪽([`dial_sharing`])이
/// 기다리는 일회용 ID를 여기에 적어 두면 받는 고리가 그 연결을 제공하지 않고 넘겨준다.
#[derive(Debug)]
pub struct DialBacks<C> {
    waiting: Mutex<std::collections::HashMap<PeerId, oneshot::Sender<C>>>,
}

impl<C> Default for DialBacks<C> {
    fn default() -> Self {
        Self::new()
    }
}

impl<C> DialBacks<C> {
    /// 빈 등록부.
    pub fn new() -> Self {
        Self {
            waiting: Mutex::new(std::collections::HashMap::new()),
        }
    }

    fn lock(
        &self,
    ) -> std::sync::MutexGuard<'_, std::collections::HashMap<PeerId, oneshot::Sender<C>>> {
        self.waiting
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// `id`로 걸려 올 연결을 기다린다고 적는다. 이미 누가 그 ID를 기다리고 있으면 `None` — 일회용 ID는
    /// 한 번만 쓰이므로 겹칠 수 없다(상대가 같은 ID를 두 번 불렀다면 앞 자리를 덮게 두지 않는다).
    fn expect(&self, id: PeerId) -> Option<oneshot::Receiver<C>> {
        let mut waiting = self.lock();
        if waiting.contains_key(&id) {
            return None;
        }
        let (tx, rx) = oneshot::channel();
        waiting.insert(id, tx);
        Some(rx)
    }

    /// 기다림을 거둔다(시간이 다 됐거나 그만뒀다).
    fn forget(&self, id: &PeerId) {
        self.lock().remove(id);
    }

    /// 받은 연결이 기다리던 것이면 넘겨주고 `None`, 아니면 그대로 돌려준다.
    fn claim(&self, peer: &PeerId, conn: C) -> Option<C> {
        let Some(waiter) = self.lock().remove(peer) else {
            return Some(conn);
        };
        // 기다리던 쪽이 이미 떠났으면 연결을 버린다(일회용 ID는 그 한 번을 위한 것이다).
        let _ = waiter.send(conn);
        None
    }
}

/// [`serve`]와 같되, 같은 끝점으로 거는 쪽과 되걸기 등록부를 함께 쓴다.
pub async fn serve_sharing<T>(
    transport: Arc<T>,
    cfg: Arc<ServeConfig>,
    backs: Arc<DialBacks<T::Conn>>,
) -> TunnelEnd
where
    T: Transport + 'static,
    T::Conn: 'static,
    <T::Conn as Connection>::Send: 'static,
    <T::Conn as Connection>::Recv: 'static,
{
    if let Err(end) = check_policy(cfg.tunnel.policy) {
        return end;
    }
    let mut conns = JoinSet::new();
    let table = Arc::new(Mutex::new(ConnTable::default()));
    // 되걸기 청은 스트림에서 오지만 끝점을 쥔 것은 이 고리다 — 통로로 넘겨받는다.
    let (dial_tx, mut dial_rx) = mpsc::channel::<DialAsk>(DIAL_QUEUE);
    loop {
        while conns.try_join_next().is_some() {}
        let accepted = tokio::select! {
            accepted = transport.accept() => accepted,
            Some(ask) = dial_rx.recv() => {
                conns.spawn(dial_back(
                    Arc::clone(&transport),
                    ask,
                    Arc::clone(&table),
                    Arc::clone(&cfg),
                ));
                continue;
            }
        };
        match accepted {
            Ok(conn) => {
                let peer = conn.peer();
                let known = is_known(cfg.acl.as_ref(), &peer);
                // 이 끝점에서 거는 쪽이 기다리던 되걸기 연결이면 넘겨준다(제공하지 않는다). 허용 목록에 있는
                // 기기의 연결은 넘기지 않는다 — 기다리는 ID는 우리가 건 상대가 불러 준 것이라, 그 상대가
                // 일회용 ID 대신 우리가 허용한 기기의 ID를 부르면 그 기기의 접속이 가로채인다(일회용 ID는
                // 허용 목록에 있을 수 없다).
                let conn = if known {
                    conn
                } else {
                    match backs.claim(&peer, conn) {
                        Some(conn) => conn,
                        None => continue,
                    }
                };
                match reserve(&table, peer, known, &cfg.tunnel) {
                    Some(slot) => {
                        let cfg = Arc::clone(&cfg);
                        let gate = Arc::new(DialGate {
                            tx: dial_tx.clone(),
                            used: AtomicBool::new(false),
                        });
                        conns.spawn(async move {
                            serve_conn(conn, cfg, Some(gate)).await;
                            drop(slot);
                        });
                    }
                    // 기록을 남기지 않는다 — 이 줄은 허용되지 않은 기기가 얼마든지 만들 수 있다.
                    None => conn.close("too many connections"),
                }
            }
            // 끝점이 닫혔을 때만 끝낸다. 그 밖의 오류(연결 하나의 실패)로 제공을 멈추면 신원을 증명하지
            // 않은 패킷 몇 개가 이 PC의 모든 세션을 끊을 수 있다 — 잠깐 쉬고 계속 받는다.
            Err(e) if e.kind == nlink_core::transport::TransportErrorKind::Closed => {
                // 열려 있던 세션이 끝을 기록할 틈을 준다 — 여기서 곧바로 돌아가면 세션을 맡은 태스크가
                // 중단돼 그 세션의 끝이 로그와 접속 기록 파일에서 빠진다(끝점이 닫혔으니 곧 끝난다).
                let _ = timeout(CLOSE_DRAIN, async {
                    while conns.join_next().await.is_some() {}
                })
                .await;
                return TunnelEnd::Transport(e);
            }
            Err(_) => tokio::time::sleep(ACCEPT_BACKOFF).await,
        }
    }
}

/// 끝점이 닫힌 뒤 열려 있던 세션들이 끝을 기록하기를 기다리는 상한.
const CLOSE_DRAIN: Duration = Duration::from_secs(2);

/// 함께 기다릴 수 있는 되걸기 청의 수(넘치면 그 청은 거절된다).
const DIAL_QUEUE: usize = 8;

/// 되걸기 청 하나 — 스트림이 끝점을 쥔 고리([`serve`])에게 넘긴다.
struct DialAsk {
    /// 청한 기기(상호 인증된 연결의 상대).
    peer: PeerId,
    /// 되거는 끝점의 일회용 기기 ID를 돌려받는 자리. 들어주지 못하면 `None`.
    answer: oneshot::Sender<Option<PeerId>>,
    /// 청한 쪽이 답을 읽고 받을 채비를 마쳤다는 신호(청한 쪽이 스트림을 닫으면 온다). 그 전에 걸면,
    /// 접속도 받고 있는 끝점에서는 되건 연결이 기다리는 자리보다 먼저 닿아 보통 접속으로 받아들여진다.
    go: oneshot::Receiver<()>,
}

/// 연결 하나가 되걸기를 청할 수 있는 자리 — 연결마다 한 번만 쓴다(허용된 기기라도 끝점을 줄줄이
/// 만들게 둘 수는 없다).
struct DialGate {
    tx: mpsc::Sender<DialAsk>,
    used: AtomicBool,
}

/// 허용된 기기의 청을 받아 그 기기에 연결을 건다 — 일회용 신원 · 새 소켓의 끝점으로([`Transport::ephemeral`]).
/// 걸린 연결은 들어온 연결과 똑같이 서비스한다(허용 목록 판정은 상대의 진짜 ID로 한다 — 거는 쪽이 이쪽이어도
/// 상대 신원은 전송이 확인한다). 연결이 끝나면 끝점도 닫는다.
async fn dial_back<T>(
    transport: Arc<T>,
    ask: DialAsk,
    table: Arc<Mutex<ConnTable>>,
    cfg: Arc<ServeConfig>,
) where
    T: Transport + 'static,
    T::Conn: 'static,
    <T::Conn as Connection>::Send: 'static,
    <T::Conn as Connection>::Recv: 'static,
{
    // 되건 연결도 그 기기의 연결 수에 든다.
    let Some(slot) = reserve(&table, ask.peer, true, &cfg.tunnel) else {
        let _ = ask.answer.send(None);
        return;
    };
    let Ok(eph) = transport.ephemeral().await else {
        let _ = ask.answer.send(None);
        return;
    };
    if ask.answer.send(Some(eph.local_id())).is_ok() && ask.go.await.is_ok() {
        cfg.audit.dialed_back(ask.peer, true);
        let target = PeerAddr {
            id: ask.peer,
            relay: transport.local_addr().relay,
            direct: Vec::new(),
        };
        if let Ok(Ok(conn)) = timeout(cfg.tunnel.timers.direct_wait, eph.connect(&target)).await {
            // 되건 연결에서는 다시 되걸기를 받지 않는다.
            serve_conn(conn, Arc::clone(&cfg), None).await;
        }
    }
    eph.close().await;
    drop(slot);
}

/// 허용 목록에 살아 있는 허용이 하나라도 있는 기기인가(서비스는 무엇이든 — 모르는 기기는 어느 서비스를
/// 물어도 같은 답이다). 접속 시간대 밖이면 모두 모르는 기기로 센다.
fn is_known(acl: &dyn Access, peer: &PeerId) -> bool {
    matches!(
        acl.decide(peer, Service::Ssh),
        Decision::Allow | Decision::DenyService
    )
}

/// 새 연결을 받을지의 판정.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Admit {
    Yes,
    /// 그 기기의 연결이 이미 상한이다.
    PeerFull,
    /// 모르는 기기들의 연결이 이미 상한이다.
    UnknownFull,
}

/// 새 연결을 받아도 되는가(순수 계산). `from_peer` = 그 기기가 지금 맺어 둔 연결 수 ·
/// `unknown` = 모르는 기기들이 지금 맺어 둔 연결 수.
fn admit_conn(known: bool, from_peer: u32, unknown: u32, cfg: &TunnelConfig) -> Admit {
    if from_peer >= cfg.max_conns_per_peer {
        Admit::PeerFull
    } else if !known && unknown >= cfg.max_unknown_conns {
        Admit::UnknownFull
    } else {
        Admit::Yes
    }
}

/// 지금 맺어 둔 연결의 수(기기별 · 모르는 기기 합계).
#[derive(Debug, Default)]
struct ConnTable {
    per_peer: HashMap<PeerId, u32>,
    unknown: u32,
}

/// 연결 하나의 자리 — 버려지면 표에서 빠진다.
#[derive(Debug)]
struct Slot {
    table: Arc<Mutex<ConnTable>>,
    peer: PeerId,
    known: bool,
}

impl Drop for Slot {
    fn drop(&mut self) {
        let mut table = self.table.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(count) = table.per_peer.get_mut(&self.peer) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                table.per_peer.remove(&self.peer);
            }
        }
        if !self.known {
            table.unknown = table.unknown.saturating_sub(1);
        }
    }
}

/// 자리를 잡는다. 상한에 닿았으면 `None`.
fn reserve(
    table: &Arc<Mutex<ConnTable>>,
    peer: PeerId,
    known: bool,
    cfg: &TunnelConfig,
) -> Option<Slot> {
    let mut held = table.lock().unwrap_or_else(PoisonError::into_inner);
    let from_peer = held.per_peer.get(&peer).copied().unwrap_or(0);
    if admit_conn(known, from_peer, held.unknown, cfg) != Admit::Yes {
        return None;
    }
    *held.per_peer.entry(peer).or_insert(0) += 1;
    if !known {
        held.unknown += 1;
    }
    Some(Slot {
        table: Arc::clone(table),
        peer,
        known,
    })
}

async fn serve_conn<C>(conn: C, cfg: Arc<ServeConfig>, dial: Option<Arc<DialGate>>)
where
    C: Connection + 'static,
    C::Send: 'static,
    C::Recv: 'static,
{
    let conn = Arc::new(conn);
    let peer = conn.peer();
    let flows = Arc::new(udp::ServerFlows::default());
    let mut streams = JoinSet::new();
    let watchdog = watch_path(conn.as_ref(), &cfg.tunnel, cfg.audit.as_ref());
    tokio::pin!(watchdog);
    loop {
        tokio::select! {
            accepted = conn.accept_stream() => match accepted {
                Ok((send, recv)) => {
                    streams.spawn(serve_stream(peer, Arc::clone(&conn), Arc::clone(&flows), send, recv, Arc::clone(&cfg), dial.clone()));
                }
                Err(e) => {
                    note_peer_gave_up(&e, peer, cfg.audit.as_ref());
                    break;
                }
            },
            // 들어온 데이터그램을 흐름의 로컬 소켓으로 곧바로 넘긴다(쌓아 두지 않는다).
            datagram = conn.recv_datagram() => match datagram {
                Ok(frame) => flows.deliver(&frame),
                Err(e) => {
                    note_peer_gave_up(&e, peer, cfg.audit.as_ref());
                    break;
                }
            },
            end = &mut watchdog => {
                // 경로 감시도 연결이 닫힌 것을 본다 — 어느 가지가 먼저 알아채든 같은 기록을 남긴다.
                match &end {
                    TunnelEnd::Transport(e) => note_peer_gave_up(e, peer, cfg.audit.as_ref()),
                    _ => conn.close(path_close_reason(&end).unwrap_or("path policy")),
                }
                break;
            }
            Some(_) = streams.join_next(), if !streams.is_empty() => {}
        }
    }
    // 연결이 닫혔으면 스트림들도 곧 오류로 끝난다 — 끊지 않고 끝나기를 기다려 기록(감사 로그)을 남긴다.
    while streams.join_next().await.is_some() {}
}

/// 읽어 낸 요청 — 요청과, 머리말 뒤에 함께 읽힌 바이트의 범위(`used..filled`).
#[derive(Clone, Copy)]
struct Parsed {
    req: Request,
    used: usize,
    filled: usize,
}

/// 머리말을 읽는다. 실패하면 보낼 응답(응답조차 못 하면 `None`).
async fn read_request<R: RecvStream>(
    recv: &mut R,
    buf: &mut [u8; REQUEST_BUF],
) -> Result<Parsed, Option<Reply>> {
    let mut filled = 0;
    loop {
        match Request::decode(&buf[..filled.min(MAX_REQUEST_LEN)]) {
            Ok(Some((req, used))) => {
                // 데이터그램 요청은 머리말 뒤의 흐름 번호까지 받아야 다 온 것이다.
                let need = if req.kind == Kind::Datagram {
                    used + FLOW_ID_LEN
                } else {
                    used
                };
                if filled >= need {
                    return Ok(Parsed { req, used, filled });
                }
            }
            Ok(None) if filled < MAX_REQUEST_LEN => {}
            Ok(None) => return Err(Some(Reply::BadRequest)),
            Err(WireError::BadVersion(_)) => return Err(Some(Reply::Unsupported)),
            Err(_) => return Err(Some(Reply::BadRequest)),
        }
        if filled == buf.len() {
            return Err(Some(Reply::BadRequest));
        }
        match recv.read(&mut buf[filled..]).await {
            Ok(0) | Err(_) => return Err(None),
            Ok(n) => filled += n,
        }
    }
}

/// 거절 응답을 보내고 스트림을 닫는다(응답이 `None`이면 그냥 끊는다).
async fn refuse<S: SendStream, R: RecvStream>(send: &mut S, recv: &mut R, reply: Option<Reply>) {
    match reply {
        Some(reply) => {
            if send.write_all(&reply.encode()).await.is_ok() {
                let _ = send.finish().await;
            }
        }
        None => send.reset(),
    }
    recv.stop();
}

async fn serve_stream<C: Connection>(
    peer: PeerId,
    conn: Arc<C>,
    flows: Arc<udp::ServerFlows>,
    mut send: C::Send,
    mut recv: C::Recv,
    cfg: Arc<ServeConfig>,
    dial: Option<Arc<DialGate>>,
) {
    let mut report = StreamReport {
        peer,
        service: None,
        reply: None,
        outcome: None,
        datagrams: None,
        revoked: false,
    };
    let mut buf = [0u8; REQUEST_BUF];
    let parsed = match timeout(cfg.tunnel.header_timeout, read_request(&mut recv, &mut buf)).await {
        Ok(Ok(parsed)) => Ok(parsed),
        Ok(Err(reply)) => Err(reply),
        Err(_) => Err(None),
    };
    // 되걸기 청은 서비스 요청이 아니다 — 직접 경로가 없어서 오는 것이라 답도 직접 경로에 묶지 않는다
    // (오가는 것은 이 머리말과 일회용 기기 ID뿐 · 세션 데이터는 없다).
    if matches!(&parsed, Ok(p) if p.req.kind == Kind::DialBack) {
        answer_dial_back(peer, &mut send, &mut recv, &cfg, dial.as_deref()).await;
        return;
    }
    // direct-only: 응답까지 포함해 이 스트림의 모든 바이트를 직접 경로에 묶는다(아직 아무것도 쓰지 않았다).
    let pinned = send.restrict_to_direct().is_ok();
    // 판정 순서: 전송 보장 → 허용 목록 → 이 서비스가 그 종류로 열리는가.
    // 허용되지 않은 상대에게는 "그 서비스가 그 종류를 지원하는지"조차 알려 주지 않는다.
    // 무응답 옵션에서 응답을 받을 자격 = 읽을 수 있는 요청이고 그 서비스에 허용된 상대일 때뿐이다.
    // 허용 판정보다 앞선 거절(읽지 못한 머리말 · 직접 경로에 묶지 못함)에 답하면, 그 답과 무응답을
    // 견주어 "목록에 없다"를 알아낼 수 있다.
    // 허용 판정은 요청 하나에 한 번만 한다(판정은 허용 목록 파일을 다시 읽는다 — 거절되는 요청으로
    // 그 일을 두 배로 시킬 수 없게).
    let decision = parsed
        .as_ref()
        .ok()
        .map(|p| cfg.acl.decide(&peer, p.req.service));
    let entitled = decision == Some(Decision::Allow);
    let checked = parsed.and_then(|p| {
        report.service = Some(p.req.service);
        if !pinned {
            Err(Some(Reply::Unavailable))
        } else if !entitled {
            Err(Some(Reply::Denied))
        } else {
            Ok(p)
        }
    });
    match checked {
        Err(reply) => {
            report.reply = reply;
            // 무응답 옵션: 자격 없는 상대에게는 어떤 거절도 답하지 않고 끊는다(기록에는 까닭이 남는다).
            let silent = cfg.tunnel.silent_deny && !entitled;
            refuse(&mut send, &mut recv, if silent { None } else { reply }).await;
        }
        Ok(p) if p.req.kind == Kind::Stream && p.req.service.has_tcp() => {
            let addr =
                SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), p.req.service.target_port());
            match timeout(cfg.tunnel.target_connect_timeout, TcpStream::connect(addr)).await {
                Ok(Ok(mut tcp)) => {
                    report.reply = Some(Reply::Ok);
                    // 작은 쓰기를 모으지 않는다(A-1). 실패해도 동작은 한다.
                    let _ = tcp.set_nodelay(true);
                    let early = &buf[p.used..p.filled];
                    let started = send.write_all(&Reply::Ok.encode()).await.is_ok()
                        && (early.is_empty() || tcp.write_all(early).await.is_ok());
                    if started {
                        let _open = cfg.sessions.open(peer, p.req.service, Kind::Stream);
                        let (rd, wr) = tcp.into_split();
                        // 중계와 회수 감시 중 먼저 끝나는 쪽. 회수되면 중계를 버린다 — 양쪽 스트림과
                        // 대상 소켓이 함께 닫혀 세션이 끝난다.
                        tokio::select! {
                            mut out = relay(rd, wr, send, recv, cfg.tunnel.relay) => {
                                out.from_peer += early.len() as u64;
                                report.outcome = Some(out);
                            }
                            () = revoked(&cfg, peer, p.req.service) => report.revoked = true,
                        }
                    } else {
                        send.reset();
                        recv.stop();
                    }
                }
                _ => {
                    report.reply = Some(Reply::Unavailable);
                    refuse(&mut send, &mut recv, Some(Reply::Unavailable)).await;
                }
            }
        }
        Ok(p) if p.req.kind == Kind::Datagram => {
            let flow = buf[p.used..]
                .first_chunk::<FLOW_ID_LEN>()
                .map(|b| u32::from_be_bytes(*b));
            let opened = match (flow, p.req.service.udp_port(), conn.max_datagram_size()) {
                (Some(flow), Some(port), Some(_)) => {
                    flows.open(flow, port).await.map(|entry| (flow, entry))
                }
                _ => Err(Reply::Unsupported),
            };
            match opened {
                Ok((flow, entry)) => {
                    report.reply = Some(Reply::Ok);
                    if send.write_all(&Reply::Ok.encode()).await.is_ok() {
                        let open = cfg.sessions.open(peer, p.req.service, Kind::Datagram);
                        let held = AtomicBool::new(false);
                        let on_gate = |sending: bool| {
                            held.store(!sending, Ordering::Relaxed);
                            open.set_udp_sending(sending);
                            cfg.audit.datagram_gate(peer, p.req.service, sending);
                        };
                        // 이 스트림에는 다음 쓰기가 없다 — 답이 묶인 직접 경로가 닫히면 옮겨 줄 이가
                        // 여기뿐이다(안 그러면 접속 쪽은 흐름이 열린 줄 모르고 기다린다).
                        // 그리고 답이 붙잡힌 동안에는 직접 경로로 접속 쪽에 가는 것이 하나도 없어
                        // 그 경로가 유휴로 죽고 조용한 다른 세션까지 끊긴다(T-64) — 그동안만
                        // 이 스트림(직접 경로에 묶여 있다)에 한 바이트씩 쓴다. 접속 쪽은 답 뒤의
                        // 바이트를 버리므로 옛 판과도 맞는다.
                        let hold_path = async {
                            loop {
                                tokio::select! {
                                    () = send.keep_direct() => unreachable!("keep_direct never ends"),
                                    () = sleep(cfg.tunnel.udp_held_nudge) => {}
                                }
                                if held.load(Ordering::Relaxed)
                                    && send.write_all(&[0]).await.is_err()
                                {
                                    // 스트림이 닫혔다 — 끝은 serve_flow가 본다.
                                    std::future::pending::<()>().await;
                                }
                            }
                        };
                        tokio::select! {
                            stats = udp::serve_flow(
                                conn.as_ref(),
                                flow,
                                &entry,
                                &mut recv,
                                cfg.tunnel.udp_flow_idle,
                                &on_gate,
                            ) => report.datagrams = Some(stats),
                            () = revoked(&cfg, peer, p.req.service) => report.revoked = true,
                            () = hold_path => unreachable!("hold_path never ends"),
                        }
                    }
                    flows.close(flow);
                    let _ = send.finish().await;
                    recv.stop();
                }
                Err(reply) => {
                    report.reply = Some(reply);
                    refuse(&mut send, &mut recv, Some(reply)).await;
                }
            }
        }
        Ok(_) => {
            report.reply = Some(Reply::Unsupported);
            refuse(&mut send, &mut recv, Some(Reply::Unsupported)).await;
        }
    }
    cfg.audit.stream_closed(&report);
}

/// 되걸기 청에 답한다. 들어주는 조건 = 허용 목록에 있는 기기 · 이 연결에서 처음 · 끝점을 쥔 고리가 받아 줌.
/// 들어주면 `Ok` 뒤에 되거는 끝점의 일회용 기기 ID를 붙인다.
async fn answer_dial_back<S: SendStream, R: RecvStream>(
    peer: PeerId,
    send: &mut S,
    recv: &mut R,
    cfg: &ServeConfig,
    dial: Option<&DialGate>,
) {
    if !is_known(cfg.acl.as_ref(), &peer) {
        // 모르는 기기에게는 서비스 요청의 거절과 같은 답(무응답 옵션이면 답하지 않는다).
        let reply = (!cfg.tunnel.silent_deny).then_some(Reply::Denied);
        return refuse(send, recv, reply).await;
    }
    let id = match dial {
        // 이 PC에서 되걸기를 껐다(`path.dial_back_secs=0`) — 청하지도 않고 받지도 않는다.
        _ if cfg.tunnel.dial_back_after.is_zero() => None,
        Some(gate) if !gate.used.swap(true, Ordering::Relaxed) => {
            let (answer, answered) = oneshot::channel();
            let (go, gone) = oneshot::channel();
            match gate.tx.try_send(DialAsk {
                peer,
                answer,
                go: gone,
            }) {
                Ok(()) => timeout(cfg.tunnel.header_timeout, answered)
                    .await
                    .ok()
                    .and_then(Result::ok)
                    .flatten()
                    .map(|id| (id, go)),
                Err(_) => None,
            }
        }
        _ => None,
    };
    match id {
        Some((id, go)) => {
            let mut out = Vec::with_capacity(RESPONSE_LEN + DIAL_BACK_ID_LEN);
            out.extend_from_slice(&Reply::Ok.encode());
            out.extend_from_slice(id.as_bytes());
            if send.write_all(&out).await.is_ok() {
                let _ = send.finish().await;
                // 청한 쪽이 답을 읽고 스트림을 닫을 때까지 기다렸다가 건다(닫힘이 보이지 않으면 상한에서 건다).
                let mut rest = [0u8; 8];
                let _ = timeout(cfg.tunnel.header_timeout, async {
                    while matches!(recv.read(&mut rest).await, Ok(n) if n > 0) {}
                })
                .await;
                let _ = go.send(());
            }
            recv.stop();
        }
        None => refuse(send, recv, Some(Reply::Unavailable)).await,
    }
}

/// 열린 세션의 허용이 회수될 때까지 기다린다 — `acl_recheck`마다 다시 묻는다.
///
/// 허용 목록에서 뺐는데 이미 열린 원격 세션이 계속 살아 있으면 회수가 아니다. 판정은 요청 때와
/// 같은 포트([`nlink_core::acl::Access`])에 묻는다.
async fn revoked(cfg: &ServeConfig, peer: PeerId, service: Service) {
    loop {
        tokio::time::sleep(cfg.tunnel.acl_recheck).await;
        if cfg.acl.decide(&peer, service) != Decision::Allow {
            return;
        }
    }
}

// ───────────────────────── 접속 측 ─────────────────────────

/// 접속 측 설정.
#[derive(Clone, Debug)]
pub struct ForwardConfig {
    /// 상대 PC에서 열 서비스.
    pub service: Service,
    /// 터널 설정.
    pub tunnel: TunnelConfig,
    /// 기록 받는 쪽.
    pub audit: Arc<dyn Audit>,
}

/// 접속 측이 로컬에서 받는 자리. 둘 다 loopback에 묶여 있어야 한다.
#[derive(Debug, Default)]
pub struct Listeners {
    /// TCP 연결을 받는 리스너([`bind_loopback`]).
    pub tcp: Option<TcpListener>,
    /// UDP 흐름을 받는 소켓([`bind_loopback_udp`]) — 서비스가 UDP를 쓰고 전송이 데이터그램을 지원할 때만.
    pub udp: Option<UdpSocket>,
}

/// loopback(127.0.0.1)에만 묶인 UDP 소켓을 연다. `port` 0이면 빈 포트.
pub async fn bind_loopback_udp(port: u16) -> io::Result<UdpSocket> {
    UdpSocket::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port)).await
}

/// `listeners`로 들어오는 로컬 연결 · UDP 흐름을 `conn` 너머의 서비스로 잇는다.
/// 경로 정책이 끝내거나 연결이 닫힐 때까지 돈다.
///
/// 받는 자리는 loopback에 묶여 있어야 한다. 아니면 받지 않고 끝낸다.
///
/// 받는 자리는 빌려 쓴다 — 연결이 끊긴 뒤 호출자가 같은 자리로 새 연결을 다시 이을 수 있다
/// (그 사이 들어온 로컬 연결은 OS 대기열에서 기다린다).
pub async fn forward<C>(
    conn: Arc<C>,
    listeners: Arc<Listeners>,
    cfg: Arc<ForwardConfig>,
) -> TunnelEnd
where
    C: Connection + 'static,
    C::Send: 'static,
    C::Recv: 'static,
{
    if let Err(end) = check_policy(cfg.tunnel.policy) {
        return end;
    }
    let addrs = [
        listeners.tcp.as_ref().map(TcpListener::local_addr),
        listeners.udp.as_ref().map(UdpSocket::local_addr),
    ];
    for addr in addrs.into_iter().flatten() {
        match addr {
            Ok(addr) if is_loopback(&addr) => {}
            Ok(_) => return TunnelEnd::NotLoopback,
            Err(e) => return TunnelEnd::Listener(e.kind()),
        }
    }
    let (tcp, udp) = (listeners.tcp.as_ref(), listeners.udp.as_ref());
    let mut streams = JoinSet::new();
    let watchdog = watch_path(conn.as_ref(), &cfg.tunnel, cfg.audit.as_ref());
    tokio::pin!(watchdog);
    let udp_flows = async {
        match udp {
            Some(socket) => udp::forward_flows(Arc::clone(&conn), socket, &cfg).await,
            None => std::future::pending().await,
        }
    };
    tokio::pin!(udp_flows);
    let end = loop {
        tokio::select! {
            accepted = accept_or_wait(tcp) => match accepted {
                Ok((tcp, from)) => {
                    // loopback 리스너라 밖에서 올 수 없지만, 판정은 한 번 더 한다.
                    if is_loopback(&from) {
                        streams.spawn(forward_stream(tcp, Arc::clone(&conn), Arc::clone(&cfg)));
                    }
                }
                Err(e) => break TunnelEnd::Listener(e.kind()),
            },
            end = &mut udp_flows => break end,
            end = &mut watchdog => break end,
            Some(_) = streams.join_next(), if !streams.is_empty() => {}
        }
    };
    // 닫는 사유는 먼저 부른 것만 상대에게 간다 — 까닭을 담은 사유로 닫는다(부른 쪽이 다시 닫아도 바뀌지 않는다).
    conn.close(path_close_reason(&end).unwrap_or("forward ended"));
    end
}

/// [`dial`]이 돌려주는 연결 — 그대로 붙은 연결이거나, 되걸려 온 연결이다.
///
/// 되걸려 온 연결의 전송상 상대는 제공 측의 **일회용 신원**이다. 그 신원이 누구 것인지는 원래 연결
/// (상호 인증된 통로)에서 받았으므로, [`Connection::peer`]는 원래 붙으려던 기기의 ID를 돌려준다.
#[derive(Debug)]
pub struct Dialed<C> {
    conn: C,
    peer: PeerId,
    back: bool,
}

impl<C> Dialed<C> {
    /// 되걸려 온 연결인가.
    pub const fn dialed_back(&self) -> bool {
        self.back
    }

    /// 전송의 연결.
    pub const fn inner(&self) -> &C {
        &self.conn
    }
}

impl<C: Connection> Connection for Dialed<C> {
    type Send = C::Send;
    type Recv = C::Recv;

    fn peer(&self) -> PeerId {
        self.peer
    }

    fn path_state(&self) -> nlink_core::policy::PathState {
        self.conn.path_state()
    }

    fn path_changed(
        &self,
        seen: nlink_core::policy::PathState,
    ) -> impl std::future::Future<Output = TransportResult<nlink_core::policy::PathState>> + Send
    {
        self.conn.path_changed(seen)
    }

    fn open_stream(
        &self,
    ) -> impl std::future::Future<Output = TransportResult<(Self::Send, Self::Recv)>> + Send {
        self.conn.open_stream()
    }

    fn accept_stream(
        &self,
    ) -> impl std::future::Future<Output = TransportResult<(Self::Send, Self::Recv)>> + Send {
        self.conn.accept_stream()
    }

    fn max_datagram_size(&self) -> Option<usize> {
        self.conn.max_datagram_size()
    }

    fn send_datagram(&self, data: &[u8], direct_only: bool) -> Result<(), DatagramError> {
        self.conn.send_datagram(data, direct_only)
    }

    fn recv_datagram(&self) -> impl std::future::Future<Output = TransportResult<Vec<u8>>> + Send {
        self.conn.recv_datagram()
    }

    fn close(&self, reason: &str) {
        self.conn.close(reason);
    }
}

/// 접속 측이 상대에 붙는다. 붙은 뒤 [`TunnelConfig::dial_back_after`]가 지나도록 직접 경로가 없으면
/// 제공 측에 되걸기를 청하고, 되걸려 온 연결이 오면 그것으로 옮겨 탄다.
///
/// 왜: 직접 경로를 열 때 전송은 거는 쪽이 먼저 상대 주소로 보낸다. 바깥에서 먼저 들어온 패킷이 닿은
/// 포트로는 그 상대에게 나가지 못하는 NAT(회사망에서 실측) 뒤의 제공 측에는 이 순서로는 영영 열리지 않고,
/// 그쪽이 새 포트로 먼저 걸면 열린다.
///
/// 되걸기가 안 되면(옛 판의 상대 · 거절 · 시간 안에 오지 않음) 처음 연결을 그대로 돌려준다 — 그 뒤는
/// 전과 같다(경로 정책이 직접 경로를 기다리다 끝낸다).
pub async fn dial<T: Transport>(
    transport: &T,
    target: &PeerAddr,
    cfg: &TunnelConfig,
    audit: &dyn Audit,
) -> TransportResult<Dialed<T::Conn>> {
    dial_sharing(transport, target, cfg, audit, None).await
}

/// [`dial`]과 같되, 이 끝점이 접속도 받고 있으면([`serve_sharing`]) 그 등록부를 준다 — 되걸려 온 연결을
/// 직접 받지 않고 받는 고리에게서 넘겨받는다(받는 고리가 둘이면 서로의 연결을 가로챈다).
pub async fn dial_sharing<T: Transport>(
    transport: &T,
    target: &PeerAddr,
    cfg: &TunnelConfig,
    audit: &dyn Audit,
    backs: Option<&DialBacks<T::Conn>>,
) -> TransportResult<Dialed<T::Conn>> {
    let conn = transport.connect(target).await?;
    let peer = conn.peer();
    let back = if cfg.dial_back_after.is_zero() || cfg.policy != PathPolicy::DirectOnly {
        None
    } else {
        match timeout(cfg.dial_back_after, wait_direct(&conn)).await {
            // 직접 경로가 열렸거나 연결이 닫혔다 — 청할 일이 없다(닫힘은 부른 쪽이 곧 본다).
            Ok(_) => None,
            // 기다리는 동안 처음 연결에 직접 경로가 열리면(또는 그 연결이 닫히면) 그만 기다린다 — 일회용 ID를
            // 받지 않는 릴레이에서는 되건 연결이 끝내 오지 않는다.
            Err(_) => tokio::select! {
                biased;
                _ = wait_direct(&conn) => None,
                back = take_dial_back(transport, &conn, cfg, backs) => back,
            },
        }
    };
    Ok(match back {
        Some(back) => {
            conn.close("dial back");
            audit.dialed_back(peer, false);
            Dialed {
                conn: back,
                peer,
                back: true,
            }
        }
        None => Dialed {
            conn,
            peer,
            back: false,
        },
    })
}

/// 직접 경로가 될 때까지 기다린다. 연결이 닫히면 `false`.
async fn wait_direct<C: Connection>(conn: &C) -> bool {
    let mut seen = conn.path_state();
    loop {
        if seen == nlink_core::policy::PathState::Direct {
            return true;
        }
        match conn.path_changed(seen).await {
            Ok(next) => seen = next,
            Err(_) => return false,
        }
    }
}

/// 되걸기를 청하고 되걸려 온 연결을 받는다. 어느 단계든 안 되면 `None`.
async fn take_dial_back<T: Transport>(
    transport: &T,
    conn: &T::Conn,
    cfg: &TunnelConfig,
    backs: Option<&DialBacks<T::Conn>>,
) -> Option<T::Conn> {
    let (id, mut asked) = timeout(cfg.header_timeout, ask_dial_back_held(conn))
        .await
        .ok()
        .flatten()?;
    if let Some(backs) = backs {
        // 받는 고리가 따로 있다 — 그 고리가 넘겨주기를 기다린다. 이 함수가 중간에 버려져도(처음 연결이 먼저
        // 열렸다) 적어 둔 자리가 남지 않게 지킴이가 거둔다.
        struct Forget<'a, C>(&'a DialBacks<C>, PeerId);
        impl<C> Drop for Forget<'_, C> {
            fn drop(&mut self) {
                self.0.forget(&self.1);
            }
        }
        // 상대가 부른 ID가 일회용일 수 없는 것이면 받지 않는다 — 이 끝점 자신 · 지금 그 상대의 ID.
        if id == transport.local_id() || id == conn.peer() {
            return None;
        }
        let waiting = backs.expect(id)?;
        let _forget = Forget(backs, id);
        // 기다릴 자리를 적은 뒤에야 스트림을 닫는다 — 상대는 그것을 보고 건다.
        let _ = asked.finish().await;
        return timeout(cfg.timers.direct_wait, waiting).await.ok()?.ok();
    }
    let _ = asked.finish().await;
    // 그 일회용 ID로 걸려 오는 연결만 받는다 — 그 밖의 것은 닫는다(접속 측은 받는 쪽이 아니다).
    timeout(cfg.timers.direct_wait, async {
        loop {
            match transport.accept().await {
                Ok(back) if back.peer() == id => return Some(back),
                Ok(other) => other.close("not expected"),
                Err(_) => return None,
            }
        }
    })
    .await
    .ok()
    .flatten()
}

/// 되걸기 청을 보내고 답(되거는 끝점의 일회용 기기 ID)을 읽는다. 이 스트림은 직접 경로에 묶지 않는다 —
/// 직접 경로가 없어서 청하는 것이다. 오가는 것은 머리말과 ID뿐이다.
#[cfg(test)]
async fn ask_dial_back<C: Connection>(conn: &C) -> Option<PeerId> {
    let (id, mut send) = ask_dial_back_held(conn).await?;
    let _ = send.finish().await;
    Some(id)
}

/// 위와 같되 스트림을 닫지 않고 돌려준다 — 닫는 것이 "이제 걸어도 된다"는 신호다(받을 채비를 마친 뒤 닫는다).
async fn ask_dial_back_held<C: Connection>(conn: &C) -> Option<(PeerId, C::Send)> {
    let (mut send, mut recv) = conn.open_stream().await.ok()?;
    send.write_all(&Request::dial_back().encode()).await.ok()?;
    let mut buf = [0u8; RESPONSE_LEN + DIAL_BACK_ID_LEN];
    let mut filled = 0;
    while filled < buf.len() {
        match recv.read(&mut buf[filled..]).await {
            // 거절 답은 머리말뿐이다 — 거기서 끝난다.
            Ok(0) | Err(_) => break,
            Ok(n) => filled += n,
        }
    }
    if filled < buf.len() || Reply::decode(&buf[..RESPONSE_LEN]) != Ok(Some(Reply::Ok)) {
        let _ = send.finish().await;
        return None;
    }
    let id: [u8; DIAL_BACK_ID_LEN] = buf[RESPONSE_LEN..].try_into().ok()?;
    Some((PeerId::from_bytes(id), send))
}

/// TCP 리스너가 있으면 연결을 받고, 없으면 영원히 기다린다(UDP만 받는 서비스).
async fn accept_or_wait(listener: Option<&TcpListener>) -> io::Result<(TcpStream, SocketAddr)> {
    match listener {
        Some(listener) => listener.accept().await,
        None => std::future::pending().await,
    }
}

/// 스트림을 열어 서비스를 요청한다. `extra`는 머리말 뒤에 붙여 보낼 바이트(데이터그램 요청의 흐름 번호).
/// 열렸으면 스트림을, 아니면 받은 응답(없으면 `None`)을 돌려준다.
pub(crate) async fn open_service<C: Connection>(
    conn: &C,
    request: Request,
    extra: &[u8],
) -> Result<(C::Send, C::Recv), Option<Reply>> {
    let (mut send, mut recv) = conn.open_stream().await.map_err(|_| None)?;
    let asked = async {
        send.restrict_to_direct().ok()?;
        let mut head = request.encode();
        head.extend_from_slice(extra);
        send.write_all(&head).await.ok()?;
        let mut buf = [0u8; RESPONSE_LEN];
        let mut filled = 0;
        while filled < buf.len() {
            // 답을 기다리는 동안에도 머리말이 묶인 직접 경로를 지킨다(닫히면 다른 직접 경로로 옮긴다).
            let read = tokio::select! {
                biased;
                read = recv.read(&mut buf[filled..]) => read,
                () = send.keep_direct() => unreachable!("keep_direct never ends"),
            };
            match read {
                Ok(0) | Err(_) => return None,
                Ok(n) => filled += n,
            }
        }
        Reply::decode(&buf).ok().flatten()
    }
    .await;
    if asked == Some(Reply::Ok) {
        Ok((send, recv))
    } else {
        send.reset();
        recv.stop();
        Err(asked)
    }
}

fn stream_request(service: Service) -> Request {
    Request {
        kind: Kind::Stream,
        service,
    }
}

async fn forward_stream<C: Connection>(tcp: TcpStream, conn: Arc<C>, cfg: Arc<ForwardConfig>) {
    let mut report = StreamReport {
        peer: conn.peer(),
        service: Some(cfg.service),
        reply: None,
        outcome: None,
        datagrams: None,
        revoked: false,
    };
    let _ = tcp.set_nodelay(true);
    match open_service(conn.as_ref(), stream_request(cfg.service), &[]).await {
        Ok((send, recv)) => {
            report.reply = Some(Reply::Ok);
            let (rd, wr) = tcp.into_split();
            report.outcome = Some(relay(rd, wr, send, recv, cfg.tunnel.relay).await);
        }
        Err(reply) => report.reply = reply,
    }
    cfg.audit.stream_closed(&report);
}

/// 로컬 읽기/쓰기 한 쌍(표준 입출력 등)을 `conn` 너머의 서비스 하나에 잇는다 — 리스너 없이 스트림 하나만.
///
/// SSH의 `ProxyCommand`처럼, 부르는 프로그램이 이 프로세스의 표준 입출력을 연결로 쓰는 경우에 쓴다.
/// 중계가 끝나면 결과를, 서비스가 열리지 않았거나 경로 정책이 끝냈으면 그 까닭을 돌려준다.
///
/// 연결은 닫지 않는다 — 부른 쪽이 닫는다. 경로 정책으로 끝났을 때 부른 쪽이 `path_state()`로
/// 까닭을 가려 안내하는데, 여기서 먼저 닫으면 그 값이 "경로 없음"으로 바뀌어 안내가 틀어진다.
pub async fn proxy<C, R, W>(
    conn: Arc<C>,
    local_rd: R,
    local_wr: W,
    cfg: Arc<ForwardConfig>,
) -> Result<RelayOutcome, TunnelEnd>
where
    C: Connection,
    R: tokio::io::AsyncRead + Unpin + Send,
    W: tokio::io::AsyncWrite + Unpin + Send,
{
    check_policy(cfg.tunnel.policy)?;
    let mut report = StreamReport {
        peer: conn.peer(),
        service: Some(cfg.service),
        reply: None,
        outcome: None,
        datagrams: None,
        revoked: false,
    };
    let work = async {
        match open_service(conn.as_ref(), stream_request(cfg.service), &[]).await {
            Ok((send, recv)) => {
                report.reply = Some(Reply::Ok);
                let out = relay(local_rd, local_wr, send, recv, cfg.tunnel.relay).await;
                report.outcome = Some(out);
                Ok(out)
            }
            Err(reply) => {
                report.reply = reply;
                Err(TunnelEnd::Refused(reply))
            }
        }
    };
    // 상대가 연결을 닫으면 두 가지가 함께 깨어난다: 서비스 열기는 오류를 "응답 전에 끊김"으로 뭉개고,
    // 경로 감시는 닫힌 까닭(전송 오류)을 그대로 돌려준다. 무작위로 고르면 절반은 까닭을 잃는다 —
    // 경로 감시를 먼저 본다.
    let result = tokio::select! {
        biased;
        end = watch_path(conn.as_ref(), &cfg.tunnel, cfg.audit.as_ref()) => Err(end),
        r = work => r,
    };
    cfg.audit.stream_closed(&report);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mem::{MemConn, MemHub};
    use crate::relay::RelayEnd;
    use nlink_core::acl::AccessList;
    use nlink_core::policy::PathState;
    use nlink_core::transport::PeerAddr;
    use std::sync::Mutex;
    use tokio::io::AsyncReadExt;

    #[derive(Debug, Default)]
    struct Log {
        reports: Mutex<Vec<StreamReport>>,
        ready: Mutex<Vec<Route>>,
        ended: Mutex<Vec<EndReason>>,
    }

    impl Audit for Log {
        fn route_ready(&self, _peer: PeerId, route: Route) {
            self.ready.lock().expect("lock").push(route);
        }
        fn stream_closed(&self, report: &StreamReport) {
            self.reports.lock().expect("lock").push(*report);
        }
        fn path_ended(&self, _peer: PeerId, reason: EndReason) {
            self.ended.lock().expect("lock").push(reason);
        }
    }

    impl Log {
        async fn wait_reports(&self, n: usize) -> Vec<StreamReport> {
            for _ in 0..500 {
                {
                    let got = self.reports.lock().expect("lock");
                    if got.len() >= n {
                        return got.clone();
                    }
                }
                sleep(Duration::from_millis(5)).await;
            }
            panic!("reports did not arrive");
        }
    }

    const A: [u8; 32] = [1; 32];
    const B: [u8; 32] = [2; 32];

    /// 받은 것을 되돌리는 로컬 서비스. 돌려주는 것 = 포트.
    async fn echo_service() -> u16 {
        let listener = bind_loopback(0).await.expect("bind");
        let port = listener.local_addr().expect("addr").port();
        tokio::spawn(async move {
            while let Ok((mut tcp, _)) = listener.accept().await {
                tokio::spawn(async move {
                    let (mut rd, mut wr) = tcp.split();
                    let _ = tokio::io::copy(&mut rd, &mut wr).await;
                    let _ = wr.shutdown().await;
                });
            }
        });
        port
    }

    struct Rig {
        conn: Arc<MemConn>,
        local_port: u16,
        serve_log: Arc<Log>,
        fwd_log: Arc<Log>,
        fwd: tokio::task::JoinHandle<TunnelEnd>,
        _serve: tokio::task::JoinHandle<TunnelEnd>,
    }

    /// B가 `acl`로 서비스하고 A가 `service`로 포워딩하는 한 쌍.
    async fn rig(path: PathState, acl: AccessList, service: Service, tunnel: TunnelConfig) -> Rig {
        rig_with(path, Arc::new(acl), service, tunnel).await
    }

    async fn rig_with(
        path: PathState,
        acl: Arc<dyn Access>,
        service: Service,
        tunnel: TunnelConfig,
    ) -> Rig {
        let hub = MemHub::with_path(path);
        let a = hub.endpoint(PeerId::from_bytes(A));
        let b = Arc::new(hub.endpoint(PeerId::from_bytes(B)));
        let serve_log = Arc::new(Log::default());
        let fwd_log = Arc::new(Log::default());
        let scfg = Arc::new(ServeConfig {
            acl,
            sessions: Arc::default(),
            tunnel,
            audit: serve_log.clone(),
        });
        let serve_task = tokio::spawn(serve(Arc::clone(&b), scfg));
        let conn = Arc::new(
            a.connect(&PeerAddr::new(b.local_id()))
                .await
                .expect("connect"),
        );
        let listener = bind_loopback(0).await.expect("bind");
        let local_port = listener.local_addr().expect("addr").port();
        let fcfg = Arc::new(ForwardConfig {
            service,
            tunnel,
            audit: fwd_log.clone(),
        });
        let listeners = Listeners {
            tcp: Some(listener),
            udp: None,
        };
        let fwd = tokio::spawn(forward(Arc::clone(&conn), Arc::new(listeners), fcfg));
        Rig {
            conn,
            local_port,
            serve_log,
            fwd_log,
            fwd,
            _serve: serve_task,
        }
    }

    #[test]
    fn admit_conn_mcdc() {
        let cfg = TunnelConfig {
            max_conns_per_peer: 2,
            max_unknown_conns: 1,
            ..TunnelConfig::default()
        };
        // 기준: 아는 기기 · 상한 아래 → 받는다.
        assert_eq!(admit_conn(true, 1, 0, &cfg), Admit::Yes);
        // 기기별 상한만 뒤집는다.
        assert_eq!(admit_conn(true, 2, 0, &cfg), Admit::PeerFull);
        // 모르는 기기 · 자리 있음 → 받는다 / 자리 없음만 뒤집는다 → 거절.
        assert_eq!(admit_conn(false, 0, 0, &cfg), Admit::Yes);
        assert_eq!(admit_conn(false, 0, 1, &cfg), Admit::UnknownFull);
        // 아는 기기만 뒤집는다 → 모르는 기기 자리가 찼어도 받는다(모르는 기기가 아는 기기를 밀어내지 못한다).
        assert_eq!(admit_conn(true, 0, 1, &cfg), Admit::Yes);
    }

    #[test]
    fn strangers_cannot_crowd_out_allowed_devices_and_slots_come_back() {
        let cfg = TunnelConfig {
            max_conns_per_peer: 2,
            max_unknown_conns: 2,
            ..TunnelConfig::default()
        };
        let acl = allow(Service::Rdp);
        let (friend, table) = (PeerId::from_bytes(A), Arc::default());
        assert!(
            is_known(&acl, &friend),
            "an allowed device is known whatever the service"
        );
        // 서로 다른 모르는 기기 셋 — 기기 ID를 바꿔 가며 붙어도 둘까지만.
        let stranger = |n: u8| PeerId::from_bytes([n; 32]);
        assert!(!is_known(&acl, &stranger(7)));
        let s1 = reserve(&table, stranger(7), false, &cfg).expect("first stranger");
        let _s2 = reserve(&table, stranger(8), false, &cfg).expect("second stranger");
        assert!(reserve(&table, stranger(9), false, &cfg).is_none());
        // 허용된 기기는 그래도 들어온다 — 제 상한까지.
        let _f1 = reserve(&table, friend, true, &cfg).expect("friend 1");
        let _f2 = reserve(&table, friend, true, &cfg).expect("friend 2");
        assert!(reserve(&table, friend, true, &cfg).is_none());
        // 연결이 끝나면 자리가 돌아온다.
        drop(s1);
        assert!(reserve(&table, stranger(9), false, &cfg).is_some());
    }

    fn allow(service: Service) -> AccessList {
        let mut acl = AccessList::new();
        acl.allow(PeerId::from_bytes(A), service);
        acl
    }

    async fn local(port: u16) -> TcpStream {
        TcpStream::connect(("127.0.0.1", port))
            .await
            .expect("local connect")
    }

    /// 실행 중에 뒤집을 수 있는 판정.
    #[derive(Debug)]
    struct Switch(std::sync::atomic::AtomicBool);

    impl Access for Switch {
        fn decide(&self, _peer: &PeerId, _service: Service) -> Decision {
            if self.0.load(std::sync::atomic::Ordering::SeqCst) {
                Decision::Allow
            } else {
                Decision::DenyUnknownPeer
            }
        }
    }

    #[tokio::test]
    async fn revoking_access_ends_the_open_session() {
        let svc = Service::Port(echo_service().await);
        let switch = Arc::new(Switch(std::sync::atomic::AtomicBool::new(true)));
        let tunnel = TunnelConfig {
            acl_recheck: Duration::from_millis(20),
            silent_deny: false,
            ..TunnelConfig::default()
        };
        let rig = rig_with(PathState::Direct, switch.clone(), svc, tunnel).await;

        // 세션을 열어 둔 채(닫지 않는다) 왕복이 되는 것을 확인한다.
        let mut app = local(rig.local_port).await;
        app.write_all(b"still open").await.expect("write");
        let mut back = [0u8; 10];
        app.read_exact(&mut back).await.expect("echo");
        assert_eq!(&back, b"still open");
        // 재확인이 몇 번 지나도 허용이면 끊기지 않는다.
        tokio::time::sleep(Duration::from_millis(100)).await;
        app.write_all(b"again").await.expect("write");
        app.read_exact(&mut back[..5]).await.expect("echo");

        // 회수 → 열린 세션이 제공 측에서 끊긴다(로컬 앱은 닫힘 또는 reset을 본다).
        switch.0.store(false, std::sync::atomic::Ordering::SeqCst);
        let mut rest = Vec::new();
        let _ = timeout(Duration::from_secs(5), app.read_to_end(&mut rest))
            .await
            .expect("revoked session must end");
        assert!(rest.is_empty(), "no data after revoke: {rest:?}");

        let served = rig.serve_log.wait_reports(1).await[0];
        assert_eq!(served.reply, Some(Reply::Ok));
        assert!(served.revoked, "{served:?}");
        assert!(served.outcome.is_none());
    }

    /// 되걸기 시험의 한 쌍: 처음 연결은 릴레이뿐이고, 제공 측이 되건 연결은 `back` 경로로 시작한다.
    /// 돌려주는 것 = (접속 측 끝점 A · 제공 측 ID · 제공 측 기록).
    async fn dial_rig(
        acl: AccessList,
        back: PathState,
    ) -> (crate::mem::MemTransport, PeerId, Arc<Log>) {
        dial_rig_with(acl, back, TunnelConfig::default()).await
    }

    /// 위와 같되 제공 측의 터널 설정을 고른다.
    async fn dial_rig_with(
        acl: AccessList,
        back: PathState,
        tunnel: TunnelConfig,
    ) -> (crate::mem::MemTransport, PeerId, Arc<Log>) {
        let hub = MemHub::with_path(PathState::RelayOnly).dial_back_path(back);
        let a = hub.endpoint(PeerId::from_bytes(A));
        let b = Arc::new(hub.endpoint(PeerId::from_bytes(B)));
        let log = Arc::new(Log::default());
        let scfg = Arc::new(ServeConfig {
            acl: Arc::new(acl),
            sessions: Arc::default(),
            tunnel,
            audit: log.clone(),
        });
        tokio::spawn(serve(Arc::clone(&b), scfg));
        (a, b.local_id(), log)
    }

    fn quick_dial() -> TunnelConfig {
        TunnelConfig {
            dial_back_after: Duration::from_millis(30),
            ..TunnelConfig::default()
        }
    }

    #[tokio::test]
    async fn dial_back_opens_the_tunnel_when_the_first_connection_gets_no_direct_path() {
        let svc = Service::Port(echo_service().await);
        let (a, b_id, serve_log) = dial_rig(allow(svc), PathState::Direct).await;
        let fwd_log = Arc::new(Log::default());
        let conn = dial(&a, &PeerAddr::new(b_id), &quick_dial(), fwd_log.as_ref())
            .await
            .expect("dial");
        // 되걸려 온 연결로 옮겨 탔다: 전송상의 상대는 일회용 신원이지만 이름은 붙으려던 기기다.
        assert!(conn.dialed_back());
        assert_eq!(conn.peer(), b_id);
        assert_ne!(conn.inner().peer(), b_id);
        assert_eq!(conn.path_state(), PathState::Direct);

        let listener = bind_loopback(0).await.expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let fcfg = Arc::new(ForwardConfig {
            service: svc,
            tunnel: TunnelConfig::default(),
            audit: fwd_log.clone(),
        });
        let listeners = Listeners {
            tcp: Some(listener),
            udp: None,
        };
        let conn = Arc::new(conn);
        tokio::spawn(forward(Arc::clone(&conn), Arc::new(listeners), fcfg));
        let mut app = local(port).await;
        app.write_all(b"over the dialed-back path")
            .await
            .expect("write");
        app.shutdown().await.expect("shutdown");
        let mut back = Vec::new();
        app.read_to_end(&mut back).await.expect("read");
        assert_eq!(back, b"over the dialed-back path");
        // 제공 측의 허용 판정과 기록은 상대의 진짜 ID로 한다(거는 쪽이 제공 측이어도).
        let served = serve_log.wait_reports(1).await[0];
        assert_eq!(served.peer, PeerId::from_bytes(A));
        assert_eq!((served.service, served.reply), (Some(svc), Some(Reply::Ok)));
        // 세션 데이터는 되건 연결의 직접 경로로만 갔다.
        assert_eq!(conn.inner().off_direct_bytes(), 0);
    }

    #[tokio::test]
    async fn dial_back_is_not_asked_when_off_or_when_the_direct_path_is_there() {
        let svc = Service::Port(9);
        // 꺼 두면 청하지 않는다 — 처음 연결(릴레이뿐)을 그대로 돌려준다.
        let (a, b_id, _log) = dial_rig(allow(svc), PathState::Direct).await;
        let off = TunnelConfig {
            dial_back_after: Duration::ZERO,
            ..TunnelConfig::default()
        };
        let conn = dial(&a, &PeerAddr::new(b_id), &off, &NoAudit)
            .await
            .expect("dial");
        assert!(!conn.dialed_back());
        assert_eq!(conn.path_state(), PathState::RelayOnly);
        // 직접 경로가 이미 있으면 기다리지도 청하지도 않는다.
        let hub = MemHub::with_path(PathState::Direct);
        let a = hub.endpoint(PeerId::from_bytes(A));
        let _b = hub.endpoint(PeerId::from_bytes(B));
        let conn = dial(
            &a,
            &PeerAddr::new(PeerId::from_bytes(B)),
            &quick_dial(),
            &NoAudit,
        )
        .await
        .expect("dial");
        assert!(!conn.dialed_back());
        assert_eq!(conn.path_state(), PathState::Direct);
    }

    #[tokio::test]
    async fn dial_back_is_refused_to_strangers_and_given_once_per_connection() {
        let svc = Service::Port(9);
        // 허용 목록에 없는 기기: 거절 — 처음 연결을 그대로 쓴다.
        let (a, b_id, _log) = dial_rig(AccessList::default(), PathState::Direct).await;
        let conn = a.connect(&PeerAddr::new(b_id)).await.expect("connect");
        assert_eq!(ask_dial_back(&conn).await, None);
        let conn = dial(&a, &PeerAddr::new(b_id), &quick_dial(), &NoAudit)
            .await
            .expect("dial");
        assert!(!conn.dialed_back());
        // 허용된 기기: 한 연결에서 한 번만 들어준다.
        let (a, b_id, _log) = dial_rig(allow(svc), PathState::Direct).await;
        let conn = a.connect(&PeerAddr::new(b_id)).await.expect("connect");
        let first = ask_dial_back(&conn).await.expect("first ask");
        assert_ne!(first, b_id);
        assert_eq!(ask_dial_back(&conn).await, None);
    }

    /// 접속을 받고 있는 끝점에서 걸어도 되걸기가 된다 — 되걸려 온 연결은 받는 고리로 들어오지만 등록부를
    /// 거쳐 거는 쪽에 넘어간다(제공되지 않는다). 등록부 없이 걸면 받는 고리가 그 연결을 가져가 버린다.
    #[tokio::test]
    async fn an_endpoint_that_serves_can_also_dial_and_take_the_dial_back() {
        let svc = Service::Port(9);
        let hub = MemHub::with_path(PathState::RelayOnly).dial_back_path(PathState::Direct);
        let a = Arc::new(hub.endpoint(PeerId::from_bytes(A)));
        let b = Arc::new(hub.endpoint(PeerId::from_bytes(B)));
        let serve_cfg = |log: &Arc<Log>| {
            Arc::new(ServeConfig {
                acl: Arc::new(allow(svc)),
                sessions: Arc::default(),
                tunnel: TunnelConfig::default(),
                audit: log.clone(),
            })
        };
        let (a_log, b_log) = (Arc::new(Log::default()), Arc::new(Log::default()));
        let backs = Arc::new(DialBacks::new());
        tokio::spawn(serve_sharing(
            Arc::clone(&a),
            serve_cfg(&a_log),
            Arc::clone(&backs),
        ));
        tokio::spawn(serve(Arc::clone(&b), serve_cfg(&b_log)));

        let conn = dial_sharing(
            a.as_ref(),
            &PeerAddr::new(b.local_id()),
            &quick_dial(),
            &NoAudit,
            Some(backs.as_ref()),
        )
        .await
        .expect("dial");
        assert!(conn.dialed_back());
        assert_eq!(conn.peer(), b.local_id());
        assert_eq!(conn.path_state(), PathState::Direct);
        // 기다리던 자리는 비었다.
        assert!(backs.lock().is_empty());
    }

    /// 기다리는 ID는 우리가 건 상대가 불러 준 것이다 — 그 상대가 우리가 허용한 기기의 ID를 불러도 그 기기의
    /// 접속은 넘어가지 않고 평소처럼 제공된다. 허용 목록에 없는 ID(일회용)만 넘어간다. 같은 ID를 두 번
    /// 기다릴 수도 없다.
    #[tokio::test]
    async fn a_waiting_slot_never_takes_the_connection_of_an_allowed_device() {
        let svc = Service::Port(9);
        let hub = MemHub::with_path(PathState::Direct);
        let server = Arc::new(hub.endpoint(PeerId::from_bytes(B)));
        let allowed = hub.endpoint(PeerId::from_bytes(A));
        let stranger = hub.endpoint(PeerId::from_bytes([7; 32]));
        let backs = Arc::new(DialBacks::new());
        tokio::spawn(serve_sharing(
            Arc::clone(&server),
            Arc::new(ServeConfig {
                acl: Arc::new(allow(svc)),
                sessions: Arc::default(),
                tunnel: TunnelConfig::default(),
                audit: Arc::new(Log::default()),
            }),
            Arc::clone(&backs),
        ));
        let mut for_allowed = backs.expect(allowed.local_id()).expect("first wait");
        assert!(backs.expect(allowed.local_id()).is_none());
        let mut for_stranger = backs.expect(stranger.local_id()).expect("wait");

        let target = PeerAddr::new(server.local_id());
        let _kept = allowed.connect(&target).await.expect("connect");
        let _gone = stranger.connect(&target).await.expect("connect");
        // 모르는 ID의 연결은 넘어오고, 허용된 기기의 연결은 넘어오지 않는다(자리가 그대로 남는다).
        let taken = timeout(Duration::from_secs(5), &mut for_stranger).await;
        assert!(matches!(taken, Ok(Ok(_))));
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(for_allowed.try_recv().is_err());
        assert!(backs.lock().contains_key(&allowed.local_id()));
    }

    /// 제공 측에서 되걸기를 껐으면(`path.dial_back_secs=0`) 허용된 기기의 청도 들어주지 않는다.
    #[tokio::test]
    async fn dial_back_is_not_given_when_the_serving_side_has_it_off() {
        let off = TunnelConfig {
            dial_back_after: Duration::ZERO,
            ..TunnelConfig::default()
        };
        let (a, b_id, _log) = dial_rig_with(allow(Service::Port(9)), PathState::Direct, off).await;
        let conn = a.connect(&PeerAddr::new(b_id)).await.expect("connect");
        assert_eq!(ask_dial_back(&conn).await, None);
    }

    /// 되걸기를 기다리는 동안 처음 연결에 직접 경로가 열리면 그 연결을 그대로 쓴다 — 답이 오지 않는 상대
    /// (되건 연결이 릴레이에서 막힌 경우와 같다)를 끝까지 기다리지 않는다.
    #[tokio::test]
    async fn dial_stops_waiting_for_the_dial_back_when_the_first_connection_goes_direct() {
        let hub = MemHub::with_path(PathState::RelayOnly);
        let a = hub.endpoint(PeerId::from_bytes(A));
        let b = hub.endpoint(PeerId::from_bytes(B));
        let cfg = TunnelConfig {
            // 답도 되건 연결도 오지 않는다 — 기다림이 끝나서 통과하는 일이 없게 길게 둔다.
            header_timeout: Duration::from_secs(600),
            ..quick_dial()
        };
        let target = PeerAddr::new(b.local_id());
        let started = std::time::Instant::now();
        let (conn, far) = tokio::join!(dial(&a, &target, &cfg, &NoAudit), async {
            let far = b.accept().await.expect("accept");
            // 청이 나간 뒤(30ms)에 경로가 열린다.
            tokio::time::sleep(Duration::from_millis(150)).await;
            far.set_path(PathState::Direct);
            far
        });
        let conn = conn.expect("dial");
        assert!(!conn.dialed_back());
        assert_eq!(conn.path_state(), PathState::Direct);
        assert!(started.elapsed() < Duration::from_secs(30));
        drop(far);
    }

    #[tokio::test]
    async fn dial_back_that_brings_no_direct_path_falls_back_to_the_first_connection() {
        // 되건 연결도 릴레이뿐이어도 접속 측은 그것을 받아 쓴다 — 그 뒤는 경로 정책이 끝낸다(전과 같다).
        // 옛 판의 상대(되걸기를 모름)는 "요청을 읽지 못했다"로 답한다 — 그것도 "되걸기 없음"이다.
        assert_eq!(
            Request::decode(&Request::dial_back().encode()[..4]),
            Ok(None)
        );
        let (a, b_id, _log) = dial_rig(allow(Service::Port(9)), PathState::RelayOnly).await;
        let conn = dial(&a, &PeerAddr::new(b_id), &quick_dial(), &NoAudit)
            .await
            .expect("dial");
        assert_eq!(conn.peer(), b_id);
        assert_eq!(conn.path_state(), PathState::RelayOnly);
    }

    #[tokio::test]
    async fn allowed_service_round_trips_over_direct_path() {
        let svc = Service::Port(echo_service().await);
        let rig = rig(PathState::Direct, allow(svc), svc, TunnelConfig::default()).await;
        let mut app = local(rig.local_port).await;
        app.write_all(b"ping through the tunnel")
            .await
            .expect("write");
        app.shutdown().await.expect("shutdown");
        let mut back = Vec::new();
        app.read_to_end(&mut back).await.expect("read");
        assert_eq!(back, b"ping through the tunnel");

        let served = rig.serve_log.wait_reports(1).await[0];
        assert_eq!(served.peer, PeerId::from_bytes(A));
        assert_eq!(served.service, Some(svc));
        assert_eq!(served.reply, Some(Reply::Ok));
        let out = served.outcome.expect("outcome");
        assert_eq!(
            (out.to_peer, out.from_peer, out.end),
            (23, 23, RelayEnd::Clean)
        );
        let fwd = rig.fwd_log.wait_reports(1).await[0];
        assert_eq!(fwd.reply, Some(Reply::Ok));
        assert_eq!(
            rig.fwd_log.ready.lock().expect("lock").as_slice(),
            &[Route::Direct]
        );
        assert_eq!(rig.conn.off_direct_bytes(), 0);
    }

    #[tokio::test]
    async fn several_local_connections_share_one_tunnel() {
        let svc = Service::Port(echo_service().await);
        let rig = rig(PathState::Direct, allow(svc), svc, TunnelConfig::default()).await;
        let mut tasks = Vec::new();
        for i in 0u8..8 {
            let port = rig.local_port;
            tasks.push(tokio::spawn(async move {
                let mut app = local(port).await;
                let msg = vec![i; 50_000];
                let (mut rd, mut wr) = app.split();
                let write = async {
                    wr.write_all(&msg).await.expect("write");
                    wr.shutdown().await.expect("shutdown");
                };
                let mut back = Vec::new();
                let read = async {
                    rd.read_to_end(&mut back).await.expect("read");
                };
                tokio::join!(write, read);
                assert_eq!(back, msg);
            }));
        }
        for t in tasks {
            t.await.expect("join");
        }
        assert_eq!(rig.serve_log.wait_reports(8).await.len(), 8);
    }

    #[tokio::test]
    async fn unknown_peer_and_unlisted_service_get_the_same_refusal() {
        let port = echo_service().await;
        let svc = Service::Port(port);
        // 허용 목록이 비어 있다(모르는 기기).
        let rig1 = rig(
            PathState::Direct,
            AccessList::new(),
            svc,
            TunnelConfig::default(),
        )
        .await;
        // 기기는 알지만 다른 서비스만 허용.
        let rig2 = rig(
            PathState::Direct,
            allow(Service::Ssh),
            svc,
            TunnelConfig::default(),
        )
        .await;
        for rig in [&rig1, &rig2] {
            let mut app = local(rig.local_port).await;
            let mut back = Vec::new();
            let _ = app.read_to_end(&mut back).await;
            assert!(back.is_empty(), "refused connection must carry no data");
            let served = rig.serve_log.wait_reports(1).await[0];
            assert_eq!((served.reply, served.outcome), (Some(Reply::Denied), None));
            assert_eq!(
                rig.fwd_log.wait_reports(1).await[0].reply,
                Some(Reply::Denied)
            );
        }
    }

    #[tokio::test]
    async fn target_not_listening_is_unavailable() {
        // 포트를 잡았다 놓아, 아무도 듣지 않는 포트를 얻는다.
        let port = bind_loopback(0)
            .await
            .expect("bind")
            .local_addr()
            .expect("addr")
            .port();
        let svc = Service::Port(port);
        let rig = rig(PathState::Direct, allow(svc), svc, TunnelConfig::default()).await;
        let mut app = local(rig.local_port).await;
        let mut back = Vec::new();
        let _ = app.read_to_end(&mut back).await;
        assert!(back.is_empty());
        assert_eq!(
            rig.serve_log.wait_reports(1).await[0].reply,
            Some(Reply::Unavailable)
        );
    }

    #[tokio::test]
    async fn direct_only_sends_nothing_until_direct_path_exists() {
        let svc = Service::Port(echo_service().await);
        let rig = rig(
            PathState::RelayOnly,
            allow(svc),
            svc,
            TunnelConfig::default(),
        )
        .await;
        let mut app = local(rig.local_port).await;
        app.write_all(b"held").await.expect("write");
        let mut buf = [0u8; 4];
        let early = timeout(Duration::from_millis(80), app.read_exact(&mut buf)).await;
        assert!(early.is_err(), "nothing may come back while relay-only");
        assert!(rig.serve_log.reports.lock().expect("lock").is_empty());
        assert_eq!(
            rig.conn.off_direct_bytes(),
            0,
            "no byte may travel off the direct path"
        );

        rig.conn.set_path(PathState::Direct);
        app.read_exact(&mut buf).await.expect("read after direct");
        assert_eq!(&buf, b"held");
        assert_eq!(rig.conn.off_direct_bytes(), 0);
    }

    #[tokio::test]
    async fn bad_header_and_datagram_kind_are_refused() {
        let hub = MemHub::new();
        let a = hub.endpoint(PeerId::from_bytes(A));
        let b = Arc::new(hub.endpoint(PeerId::from_bytes(B)));
        let log = Arc::new(Log::default());
        let mut acl = allow(Service::Ssh);
        acl.allow(PeerId::from_bytes(A), Service::UdpPort(9));
        let cfg = ServeConfig {
            acl: Arc::new(acl),
            sessions: Arc::default(),
            tunnel: TunnelConfig::default(),
            audit: log.clone(),
        };
        let _serve = tokio::spawn(serve(Arc::clone(&b), Arc::new(cfg)));
        let conn = a
            .connect(&PeerAddr::new(b.local_id()))
            .await
            .expect("connect");

        // 데이터그램 요청은 머리말 뒤에 흐름 번호가 붙는다. ssh는 UDP를 쓰지 않는 서비스다.
        let mut datagram = Request {
            kind: Kind::Datagram,
            service: Service::Ssh,
        }
        .encode();
        datagram.extend_from_slice(&7u32.to_be_bytes());
        // UDP 전용 서비스는 TCP 스트림으로 열 수 없다(허용 목록에 있어도).
        let udp_as_stream = Request {
            kind: Kind::Stream,
            service: Service::UdpPort(9),
        }
        .encode();
        for (bytes, want) in [
            (b"GET / HTTP/1.1\r\n".to_vec(), Reply::BadRequest),
            (datagram, Reply::Unsupported),
            (udp_as_stream, Reply::Unsupported),
        ] {
            let (mut send, mut recv) = conn.open_stream().await.expect("open");
            send.write_all(&bytes).await.expect("write");
            let mut buf = [0u8; RESPONSE_LEN];
            let mut n = 0;
            while n < buf.len() {
                n += recv.read(&mut buf[n..]).await.expect("read");
            }
            assert_eq!(Reply::decode(&buf), Ok(Some(want)));
        }
        let reports = log.wait_reports(3).await;
        assert_eq!(reports[0].service, None);
        assert_eq!(reports[1].service, Some(Service::Ssh));
    }

    /// 답이 붙잡힌 동안에는 직접 경로로 접속 쪽에 가는 것이 없다 — 제어 스트림에 쓰는 한 바이트가
    /// 그 경로를 살려 둔다(T-64). 나가는 동안에는 쓰지 않는다.
    #[tokio::test]
    async fn a_held_udp_flow_keeps_writing_on_its_control_stream() {
        let echo = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .expect("bind");
        let svc = Service::UdpPort(echo.local_addr().expect("addr").port());
        tokio::spawn(async move {
            let mut buf = [0u8; 64];
            while let Ok((n, from)) = echo.recv_from(&mut buf).await {
                let _ = echo.send_to(&buf[..n], from).await;
            }
        });
        let hub = MemHub::new();
        let a = hub.endpoint(PeerId::from_bytes(A));
        let b = Arc::new(hub.endpoint(PeerId::from_bytes(B)));
        let cfg = ServeConfig {
            acl: Arc::new(allow(svc)),
            sessions: Arc::default(),
            tunnel: TunnelConfig {
                udp_held_nudge: Duration::from_millis(50),
                ..TunnelConfig::default()
            },
            audit: Arc::new(NoAudit),
        };
        let _serve = tokio::spawn(serve(Arc::clone(&b), Arc::new(cfg)));
        let conn = a
            .connect(&PeerAddr::new(b.local_id()))
            .await
            .expect("connect");
        let (mut send, mut recv) = conn.open_stream().await.expect("open");
        let mut request = Request {
            kind: Kind::Datagram,
            service: svc,
        }
        .encode();
        request.extend_from_slice(&1u32.to_be_bytes());
        send.write_all(&request).await.expect("write");
        let mut buf = [0u8; RESPONSE_LEN];
        let mut n = 0;
        while n < buf.len() {
            n += recv.read(&mut buf[n..]).await.expect("read");
        }
        assert_eq!(Reply::decode(&buf), Ok(Some(Reply::Ok)));

        let frame = [0, 0, 0, 1, b'x'];
        conn.send_datagram(&frame, true).expect("send");
        assert_eq!(conn.recv_datagram().await.expect("echo"), frame);
        let mut one = [9u8; 4];
        assert!(
            timeout(Duration::from_millis(300), recv.read(&mut one))
                .await
                .is_err(),
            "nothing is written while datagrams go out"
        );

        // 메모리 전송은 "직접 경로가 있는데 선택되지 않았다"를 나타내지 못한다 — 직접 경로가 없는 동안
        // 답이 붙잡히게 하고(돌아오는 것이 없다), 경로가 돌아오면 그 바이트가 나오는지를 본다.
        conn.set_path(PathState::RelayOnly);
        conn.send_datagram(&frame, false).expect("send");
        assert!(
            timeout(Duration::from_millis(300), conn.recv_datagram())
                .await
                .is_err(),
            "the answer is held"
        );
        conn.set_path(PathState::Direct);
        let n = timeout(Duration::from_secs(5), recv.read(&mut one))
            .await
            .expect("a byte while held")
            .expect("read");
        assert_eq!(&one[..n], &[0u8; 4][..n]);
        assert!(n >= 1);
    }

    #[tokio::test]
    async fn limited_policy_is_refused_not_silently_run() {
        let svc = Service::Ssh;
        let tunnel = TunnelConfig {
            policy: PathPolicy::Limited,
            ..TunnelConfig::default()
        };
        let rig = rig(PathState::Direct, allow(svc), svc, tunnel).await;
        assert!(matches!(
            rig.fwd.await.expect("join"),
            TunnelEnd::Unsupported(_)
        ));
    }

    /// B가 `acl`로 서비스하는 상대에 붙은 A의 연결.
    async fn served_conn(
        path: PathState,
        acl: AccessList,
    ) -> (Arc<MemConn>, tokio::task::JoinHandle<TunnelEnd>) {
        let hub = MemHub::with_path(path);
        let a = hub.endpoint(PeerId::from_bytes(A));
        let b = Arc::new(hub.endpoint(PeerId::from_bytes(B)));
        let cfg = ServeConfig {
            acl: Arc::new(acl),
            sessions: Arc::default(),
            tunnel: TunnelConfig::default(),
            audit: Arc::new(NoAudit),
        };
        let task = tokio::spawn(serve(Arc::clone(&b), Arc::new(cfg)));
        (
            Arc::new(
                a.connect(&PeerAddr::new(b.local_id()))
                    .await
                    .expect("connect"),
            ),
            task,
        )
    }

    fn fwd_cfg(service: Service) -> Arc<ForwardConfig> {
        Arc::new(ForwardConfig {
            service,
            tunnel: TunnelConfig::default(),
            audit: Arc::new(NoAudit),
        })
    }

    #[tokio::test]
    async fn proxy_carries_one_stream_over_plain_io() {
        let svc = Service::Port(echo_service().await);
        let (conn, _serve) = served_conn(PathState::Direct, allow(svc)).await;
        let (mut app, agent_side) = tokio::io::duplex(256);
        let (rd, wr) = tokio::io::split(agent_side);
        let task = tokio::spawn(proxy(conn, rd, wr, fwd_cfg(svc)));
        app.write_all(b"SSH-2.0-client\r\n").await.expect("write");
        app.shutdown().await.expect("shutdown");
        let mut back = Vec::new();
        app.read_to_end(&mut back).await.expect("read");
        assert_eq!(back, b"SSH-2.0-client\r\n");
        let out = task.await.expect("join").expect("relay outcome");
        assert_eq!(
            (out.to_peer, out.from_peer, out.end),
            (16, 16, RelayEnd::Clean)
        );
    }

    #[tokio::test]
    async fn proxy_reports_refusal() {
        let (conn, _serve) = served_conn(PathState::Direct, AccessList::new()).await;
        let (_app, agent_side) = tokio::io::duplex(64);
        let (rd, wr) = tokio::io::split(agent_side);
        let end = proxy(conn, rd, wr, fwd_cfg(Service::Ssh)).await;
        assert_eq!(end, Err(TunnelEnd::Refused(Some(Reply::Denied))));
    }

    /// 무응답 옵션: 허용되지 않은 요청은 거절 응답 없이 끊긴다 — 접속 측은 "거절"을 받지 못한다.
    /// 제공 측 기록에는 거절로 남는다.
    #[tokio::test]
    async fn silent_deny_cuts_the_stream_without_a_reply_but_still_audits_denied() {
        let svc = Service::Port(echo_service().await);
        let rig = rig(
            PathState::Direct,
            AccessList::new(),
            svc,
            TunnelConfig {
                silent_deny: true,
                ..TunnelConfig::default()
            },
        )
        .await;
        let mut app = local(rig.local_port).await;
        let mut back = Vec::new();
        let _ = app.read_to_end(&mut back).await;
        assert!(back.is_empty(), "refused connection must carry no data");
        let served = rig.serve_log.wait_reports(1).await[0];
        assert_eq!((served.reply, served.outcome), (Some(Reply::Denied), None));
        // 접속 측은 어떤 응답도 받지 못했다.
        assert_eq!(rig.fwd_log.wait_reports(1).await[0].reply, None);
    }

    /// 무응답 옵션은 허용 판정보다 **앞선** 거절에도 걸린다 — 읽을 수 없는 머리말에 `BadRequest`로
    /// 답하면, 그 답과 무응답을 견주어 "목록에 없다"가 드러난다. 옵션이 꺼져 있으면 전처럼 답한다.
    #[tokio::test]
    async fn silent_deny_also_hides_refusals_that_come_before_the_allow_check() {
        for (silent_deny, answered) in [(true, false), (false, true)] {
            let hub = MemHub::with_path(PathState::Direct);
            let a = hub.endpoint(PeerId::from_bytes(A));
            let b = Arc::new(hub.endpoint(PeerId::from_bytes(B)));
            let cfg = ServeConfig {
                acl: Arc::new(AccessList::new()),
                sessions: Arc::default(),
                tunnel: TunnelConfig {
                    silent_deny,
                    ..TunnelConfig::default()
                },
                audit: Arc::new(NoAudit),
            };
            let _serve = tokio::spawn(serve(Arc::clone(&b), Arc::new(cfg)));
            let conn = a
                .connect(&PeerAddr::new(b.local_id()))
                .await
                .expect("connect");
            let (mut send, mut recv) = conn.open_stream().await.expect("open");
            send.write_all(b"not a nexa-link request at all")
                .await
                .expect("write");
            let mut byte = [0u8; 1];
            let got = matches!(recv.read(&mut byte).await, Ok(n) if n > 0);
            assert_eq!(got, answered, "silent_deny={silent_deny}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn proxy_gives_up_without_direct_path() {
        let (conn, _serve) = served_conn(PathState::RelayOnly, allow(Service::Ssh)).await;
        let (_app, agent_side) = tokio::io::duplex(64);
        let (rd, wr) = tokio::io::split(agent_side);
        let end = proxy(Arc::clone(&conn), rd, wr, fwd_cfg(Service::Ssh)).await;
        assert_eq!(end, Err(TunnelEnd::Path(EndReason::NoDirectPath)));
        assert_eq!(conn.off_direct_bytes(), 0);
        // 부른 쪽이 까닭을 가릴 수 있게, 끝난 뒤에도 경로 상태가 그대로 읽힌다(닫지 않았다).
        assert_eq!(conn.path_state(), PathState::RelayOnly);
    }

    #[test]
    fn port_candidates_stop_at_the_top() {
        assert_eq!(
            port_candidates(13389, 3).collect::<Vec<_>>(),
            vec![13389, 13390, 13391]
        );
        assert_eq!(
            port_candidates(65534, 5).collect::<Vec<_>>(),
            vec![65534, 65535]
        );
        assert_eq!(port_candidates(1, 0).count(), 0);
    }

    #[tokio::test]
    async fn busy_port_moves_to_the_next_free_one() {
        // 빈 포트 하나를 잡아 "쓰이는 중"으로 만든다.
        let busy = bind_loopback(0).await.expect("bind");
        let first = busy.local_addr().expect("addr").port();
        let moved = bind_loopback_near(first, 50).await.expect("next free port");
        let got = moved.local_addr().expect("addr").port();
        assert!(
            got > first && got < first.saturating_add(50),
            "{first} -> {got}"
        );
        // 옮길 여지를 주지 않으면 쓰이는 중이라고 알린다.
        let err = bind_loopback_near(first, 1).await.expect_err("must fail");
        assert!(port_unusable(err.kind()), "{err}");
    }

    #[test]
    fn only_port_trouble_moves_on_to_the_next_port() {
        assert!(port_unusable(io::ErrorKind::AddrInUse));
        // Windows: 남이 혼자 잡은 포트 · OS가 떼어 둔 범위(10013).
        assert!(port_unusable(io::ErrorKind::PermissionDenied));
        // 포트를 바꿔도 소용없는 오류는 곧바로 알린다.
        assert!(!port_unusable(io::ErrorKind::AddrNotAvailable));
        assert!(!port_unusable(io::ErrorKind::InvalidInput));
    }

    #[test]
    fn loopback_check() {
        assert!(is_loopback(&"127.0.0.1:13389".parse().expect("addr")));
        assert!(is_loopback(&"[::1]:13389".parse().expect("addr")));
        assert!(!is_loopback(&"0.0.0.0:13389".parse().expect("addr")));
        assert!(!is_loopback(&"192.0.2.10:13389".parse().expect("addr")));
    }

    // ── 경로 정책 감시(가짜 시계) ──

    async fn mem_pair(path: PathState) -> (Arc<MemConn>, MemConn) {
        let hub = MemHub::with_path(path);
        let a = hub.endpoint(PeerId::from_bytes(A));
        let b = hub.endpoint(PeerId::from_bytes(B));
        let ca = a
            .connect(&PeerAddr::new(b.local_id()))
            .await
            .expect("connect");
        let cb = b.accept().await.expect("accept");
        (Arc::new(ca), cb)
    }

    fn spawn_watch(
        conn: &Arc<MemConn>,
        log: &Arc<Log>,
    ) -> tokio::task::JoinHandle<(TunnelEnd, Duration)> {
        let (conn, log) = (Arc::clone(conn), Arc::clone(log));
        tokio::spawn(async move {
            let t0 = Instant::now();
            let end = watch_path(conn.as_ref(), &TunnelConfig::default(), log.as_ref()).await;
            (end, t0.elapsed())
        })
    }

    /// 접속 측이 먼저 "직접 경로 없음"으로 닫으면, 제공 측은 자기 판정을 내리기 전이어도 같은 까닭을 남긴다.
    /// 다른 사유로 닫으면 남기지 않는다(상대가 그냥 떠난 것).
    #[tokio::test(start_paused = true)]
    async fn the_serving_side_records_why_when_the_peer_gives_up_first() {
        for (reason, want) in [
            (
                nlink_core::transport::CLOSE_NO_DIRECT_PATH,
                vec![EndReason::NoDirectPath],
            ),
            ("stopped", vec![]),
        ] {
            let hub = MemHub::with_path(PathState::RelayOnly);
            let a = hub.endpoint(PeerId::from_bytes(A));
            let b = Arc::new(hub.endpoint(PeerId::from_bytes(B)));
            let log = Arc::new(Log::default());
            let cfg = ServeConfig {
                acl: Arc::new(allow(Service::Ssh)),
                sessions: Arc::default(),
                tunnel: TunnelConfig::default(),
                audit: Arc::clone(&log) as Arc<dyn Audit>,
            };
            let _serve = tokio::spawn(serve(Arc::clone(&b), Arc::new(cfg)));
            let conn = a
                .connect(&PeerAddr::new(b.local_id()))
                .await
                .expect("connect");
            // 제공 측의 기다림(direct_wait)이 끝나기 전에 접속 측이 먼저 닫는다.
            sleep(Duration::from_secs(1)).await;
            conn.close(reason);
            sleep(Duration::from_secs(1)).await;
            assert_eq!(
                log.ended.lock().expect("lock").as_slice(),
                want.as_slice(),
                "{reason}"
            );
        }
    }

    /// `forward`가 직접 경로를 못 만들어 끝나면 스스로 그 사유로 닫는다 — 상대(제공 측)는 그 종류의 오류를 받는다.
    /// (닫는 사유는 처음 것만 나가므로, forward가 다른 글로 먼저 닫으면 부른 쪽이 고쳐 닫을 수 없다.)
    #[tokio::test(start_paused = true)]
    async fn forward_tells_the_peer_why_it_gave_up() {
        let (conn, far) = mem_pair(PathState::RelayOnly).await;
        let listeners = Listeners {
            tcp: Some(bind_loopback(0).await.expect("bind")),
            udp: None,
        };
        let end = forward(
            Arc::clone(&conn),
            Arc::new(listeners),
            fwd_cfg(Service::Ssh),
        )
        .await;
        assert_eq!(end, TunnelEnd::Path(EndReason::NoDirectPath));
        // 부른 쪽이 다른 사유로 다시 닫아도 처음 사유가 남는다.
        conn.close("stopped");
        let got = far.accept_stream().await.map(|_| ()).map_err(|e| e.kind);
        assert_eq!(
            got,
            Err(nlink_core::transport::TransportErrorKind::ClosedNoDirectPath)
        );
    }

    /// `proxy`가 도는 중에 상대가 "직접 경로 없음"으로 닫으면 늘 그 까닭이 돌아온다 — "응답 전에 끊김"으로
    /// 뭉개지지 않는다. 두 가지가 함께 깨어나 무작위로 고르던 자리라 여러 번 되풀이해 본다.
    #[tokio::test(start_paused = true)]
    async fn proxy_keeps_the_reason_when_the_peer_gives_up_first() {
        for round in 0..40 {
            let (conn, far) = mem_pair(PathState::RelayOnly).await;
            let (_app, agent_side) = tokio::io::duplex(64);
            let (rd, wr) = tokio::io::split(agent_side);
            let task = tokio::spawn(proxy(Arc::clone(&conn), rd, wr, fwd_cfg(Service::Ssh)));
            sleep(Duration::from_secs(1)).await;
            far.close(nlink_core::transport::CLOSE_NO_DIRECT_PATH);
            let end = task.await.expect("join").expect_err("must end");
            assert!(peer_found_no_direct_path(&end), "round {round}: {end:?}");
        }
    }

    /// 제공 측이 먼저 "직접 경로 없음"으로 닫으면, 접속 측은 그 까닭을 알 수 있는 끝을 받는다.
    #[tokio::test(start_paused = true)]
    async fn the_connecting_side_can_tell_when_the_peer_gives_up_first() {
        let (conn, far) = mem_pair(PathState::RelayOnly).await;
        let log = Arc::new(Log::default());
        let task = spawn_watch(&conn, &log);
        sleep(Duration::from_secs(1)).await;
        far.close(nlink_core::transport::CLOSE_NO_DIRECT_PATH);
        let (end, _) = task.await.expect("join");
        assert!(peer_found_no_direct_path(&end), "{end:?}");
        assert_eq!(path_close_reason(&end), None);
        // 이쪽이 스스로 끝낸 것은 그렇게 보지 않는다.
        assert!(!peer_found_no_direct_path(&TunnelEnd::Path(
            EndReason::NoDirectPath
        )));
        assert_eq!(
            path_close_reason(&TunnelEnd::Path(EndReason::NoDirectPath)),
            Some(nlink_core::transport::CLOSE_NO_DIRECT_PATH)
        );
        assert_eq!(
            path_close_reason(&TunnelEnd::Path(EndReason::DirectLost)),
            Some("path policy")
        );
    }

    #[tokio::test(start_paused = true)]
    async fn gives_up_when_direct_path_never_comes() {
        let (conn, _far) = mem_pair(PathState::RelayOnly).await;
        let log = Arc::new(Log::default());
        let (end, took) = spawn_watch(&conn, &log).await.expect("join");
        assert_eq!(end, TunnelEnd::Path(EndReason::NoDirectPath));
        assert_eq!(took, PathTimers::default().direct_wait);
        assert!(log.ready.lock().expect("lock").is_empty());
        assert_eq!(
            log.ended.lock().expect("lock").as_slice(),
            &[EndReason::NoDirectPath]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn direct_path_arriving_in_time_is_used() {
        let (conn, _far) = mem_pair(PathState::None).await;
        let log = Arc::new(Log::default());
        let task = spawn_watch(&conn, &log);
        sleep(Duration::from_secs(14)).await;
        conn.set_path(PathState::Direct);
        sleep(Duration::from_secs(3600)).await;
        assert!(!task.is_finished(), "a direct path keeps the tunnel up");
        assert_eq!(log.ready.lock().expect("lock").as_slice(), &[Route::Direct]);
        task.abort();
    }

    #[tokio::test(start_paused = true)]
    async fn losing_direct_path_ends_after_grace_only() {
        let (conn, _far) = mem_pair(PathState::Direct).await;
        let log = Arc::new(Log::default());
        let task = spawn_watch(&conn, &log);
        sleep(Duration::from_secs(100)).await;
        // 잃었다가 유예 안에 되찾으면 이어진다.
        conn.set_path(PathState::RelayOnly);
        sleep(Duration::from_secs(29)).await;
        conn.set_path(PathState::Direct);
        sleep(Duration::from_secs(100)).await;
        assert!(!task.is_finished());
        // 다시 잃고 유예가 지나면 끝난다 — 유예는 새로 센다.
        conn.set_path(PathState::None);
        let lost = Instant::now();
        let (end, _) = task.await.expect("join");
        assert_eq!(end, TunnelEnd::Path(EndReason::DirectLost));
        assert_eq!(lost.elapsed(), PathTimers::default().repunch_grace);
    }

    #[tokio::test(start_paused = true)]
    async fn closed_connection_ends_the_watch() {
        let (conn, far) = mem_pair(PathState::Direct).await;
        let log = Arc::new(Log::default());
        let task = spawn_watch(&conn, &log);
        sleep(Duration::from_secs(1)).await;
        far.close("bye");
        let (end, _) = task.await.expect("join");
        assert!(matches!(end, TunnelEnd::Transport(_)));
    }
}
