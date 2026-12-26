//! UDP 흐름 중계 — 원격 프로그램의 UDP(RDP의 손실 허용 전송 · 화면 공유 고성능 모드)를 데이터그램으로 옮긴다.
//!
//! 원칙(DR-12 · A-13): **쌓지 않는다.** 받은 것은 곧바로 넘기고, 넘길 수 없으면 버린다. 재전송도 순서 맞춤도 하지 않는다 —
//! 원격 프로그램의 UDP 프로토콜이 손실을 스스로 다룬다. 낡은 화면 조각을 늦게 전하는 것보다 버리는 편이 낫다.
//!
//! 모양: 접속 측의 로컬 UDP 소켓에 말을 건 출발지 주소 하나 = 흐름 하나. 흐름마다 제어 스트림을 하나 열어
//! 허용 여부를 확인하고(TCP와 같은 허용 목록), 그 스트림이 열려 있는 동안만 흐름이 산다.
//! 데이터그램 = `흐름 번호 ‖ 내용`.

use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use nlink_core::policy::PathPolicy;
use nlink_core::transport::{Connection, DatagramError, RecvStream, SendStream};
use nlink_core::wire::{split_datagram, Kind, Reply, Request, FLOW_ID_LEN};
use tokio::net::UdpSocket;
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinSet;
use tokio::time::{sleep_until, Instant};

use crate::tunnel::{is_loopback, open_service, ForwardConfig, StreamReport, TunnelEnd};

/// UDP 한 개의 최대 내용 크기 — 받는 버퍼는 이만큼 잡는다(작게 잡으면 큰 패킷이 잘린 채 들어와 깨진 것을 넘기게 된다).
const MAX_UDP_PAYLOAD: usize = 65_507;
/// 한 연결에서 동시에 살아 있을 수 있는 흐름 수(양쪽 각각).
const MAX_FLOWS: usize = 64;
/// 흐름이 허용되기를 기다리는 동안 붙잡아 둘 데이터그램 수(넘으면 오래된 것부터 버린다).
const PENDING_MAX: usize = 16;
/// 유휴 흐름을 살피는 간격의 하한.
const SWEEP_MIN: Duration = Duration::from_millis(50);

/// 흐름 하나의 통계.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FlowStats {
    /// 상대에게 보낸 데이터그램.
    pub sent: u64,
    /// 상대에게서 받아 로컬로 넘긴 데이터그램.
    pub received: u64,
    /// 버린 데이터그램(너무 큼 · 직접 경로 없음 · 로컬 소켓이 받지 못함).
    pub dropped: u64,
}

fn frame_into(buf: &mut [u8], flow: u32, len: usize) -> &[u8] {
    buf[..FLOW_ID_LEN].copy_from_slice(&flow.to_be_bytes());
    &buf[..FLOW_ID_LEN + len]
}

/// 보낸 결과를 통계에 적는다. 연결이 닫혔으면 `false`.
fn count_send(result: Result<(), DatagramError>, stats: &mut FlowStats) -> bool {
    match result {
        Ok(()) => stats.sent += 1,
        Err(DatagramError::Closed) => return false,
        Err(_) => stats.dropped += 1,
    }
    true
}

/// UDP가 지금 나가는지, 직접 경로 보호에 막혔는지의 **바뀜**을 잡는다(처음 한 번도 바뀜이다).
#[derive(Debug, Default)]
struct Gate(Option<bool>);

impl Gate {
    /// 보낸 결과로 상태가 바뀌었으면 새 상태(`true` = 나간다). 크기 초과 같은 다른 실패는 보지 않는다.
    fn turn(&mut self, result: Result<(), DatagramError>) -> Option<bool> {
        let open = match result {
            Ok(()) => true,
            Err(DatagramError::NoDirectPath) => false,
            Err(_) => return None,
        };
        if self.0 == Some(open) {
            return None;
        }
        self.0 = Some(open);
        Some(open)
    }
}

// ───────────────────────── 제공 측 ─────────────────────────

/// 제공 측 흐름 하나 — 대상 서비스에 붙은 로컬 UDP 소켓과, 들어오는 쪽의 기록.
#[derive(Debug)]
pub(crate) struct ServerFlow {
    socket: UdpSocket,
    started: Instant,
    /// 마지막으로 상대에게서 받은 때(`started`부터의 밀리초).
    last_in_ms: AtomicU64,
    received: AtomicU64,
    dropped_in: AtomicU64,
}

/// 한 연결의 제공 측 흐름 표.
#[derive(Debug, Default)]
pub(crate) struct ServerFlows {
    map: Mutex<HashMap<u32, Arc<ServerFlow>>>,
}

impl ServerFlows {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<u32, Arc<ServerFlow>>> {
        self.map.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 흐름을 연다 — 이 PC의 loopback `port`에 붙은 UDP 소켓을 만들어 표에 올린다.
    pub(crate) async fn open(&self, flow: u32, port: u16) -> Result<Arc<ServerFlow>, Reply> {
        {
            let map = self.lock();
            if map.contains_key(&flow) {
                return Err(Reply::BadRequest);
            }
            if map.len() >= MAX_FLOWS {
                return Err(Reply::Unavailable);
            }
        }
        let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .map_err(|_| Reply::Unavailable)?;
        socket
            .connect((Ipv4Addr::LOCALHOST, port))
            .await
            .map_err(|_| Reply::Unavailable)?;
        // 쓸 수 있는 상태임을 한 번 확인해 둔다 — 기다리지 않는 보내기(try_send)는 이 확인이 없으면
        // 소켓을 막 만든 직후의 첫 데이터그램을 "아직 모름"으로 버린다.
        socket.writable().await.map_err(|_| Reply::Unavailable)?;
        let entry = Arc::new(ServerFlow {
            socket,
            started: Instant::now(),
            last_in_ms: AtomicU64::new(0),
            received: AtomicU64::new(0),
            dropped_in: AtomicU64::new(0),
        });
        let mut map = self.lock();
        if map.contains_key(&flow) {
            return Err(Reply::BadRequest);
        }
        map.insert(flow, Arc::clone(&entry));
        Ok(entry)
    }

    /// 흐름을 표에서 뺀다.
    pub(crate) fn close(&self, flow: u32) {
        self.lock().remove(&flow);
    }

    /// 상대가 보낸 데이터그램 하나를 그 흐름의 로컬 소켓으로 넘긴다. 모르는 흐름 · 틀이 깨진 것은 버린다.
    pub(crate) fn deliver(&self, frame: &[u8]) {
        let Some((flow, payload)) = split_datagram(frame) else {
            return;
        };
        let Some(entry) = self.lock().get(&flow).cloned() else {
            return;
        };
        entry.last_in_ms.store(
            entry.started.elapsed().as_millis() as u64,
            Ordering::Relaxed,
        );
        // 기다리지 않는다 — 로컬 소켓이 지금 받지 못하면 버린다.
        match entry.socket.try_send(payload) {
            Ok(_) => entry.received.fetch_add(1, Ordering::Relaxed),
            Err(_) => entry.dropped_in.fetch_add(1, Ordering::Relaxed),
        };
    }
}

/// 제공 측 흐름을 돌린다 — 대상 서비스가 보낸 것을 상대에게 넘긴다. 제어 스트림이 닫히거나 오래 조용하면 끝난다.
pub(crate) async fn serve_flow<C: Connection>(
    conn: &C,
    flow: u32,
    entry: &ServerFlow,
    ctl: &mut C::Recv,
    idle: Duration,
    on_gate: &(dyn Fn(bool) + Sync),
) -> FlowStats {
    let mut stats = FlowStats::default();
    let mut gate = Gate::default();
    let mut buf = vec![0u8; FLOW_ID_LEN + MAX_UDP_PAYLOAD];
    let mut ctl_buf = [0u8; 16];
    let mut last_out = Instant::now();
    loop {
        let last_in =
            entry.started + Duration::from_millis(entry.last_in_ms.load(Ordering::Relaxed));
        let deadline = last_out.max(last_in) + idle;
        tokio::select! {
            got = entry.socket.recv(&mut buf[FLOW_ID_LEN..]) => {
                // 대상 포트가 닫혀 있으면 OS가 오류로 알려 온다 — 흐름은 유지하고(서비스가 곧 뜰 수 있다) 그 한 번만 넘어간다.
                if let Ok(n) = got {
                    crate::activity::bump(n);
                    last_out = Instant::now();
                    let sent = conn.send_datagram(frame_into(&mut buf, flow, n), true);
                    if let Some(open) = gate.turn(sent) {
                        on_gate(open);
                    }
                    if !count_send(sent, &mut stats) {
                        break;
                    }
                }
            }
            // 제어 스트림: 내용은 쓰지 않는다. 닫히면 흐름이 끝난 것이다.
            read = ctl.read(&mut ctl_buf) => {
                if matches!(read, Ok(0) | Err(_)) {
                    break;
                }
            }
            () = sleep_until(deadline) => {
                // 깨어난 사이에 들어온 것이 있으면 마감이 밀렸을 수 있다 — 다시 계산해 정말 조용할 때만 끝낸다.
                let last_in = entry.started + Duration::from_millis(entry.last_in_ms.load(Ordering::Relaxed));
                if last_out.max(last_in) + idle <= Instant::now() {
                    break;
                }
            }
        }
    }
    stats.received = entry.received.load(Ordering::Relaxed);
    stats.dropped += entry.dropped_in.load(Ordering::Relaxed);
    stats
}

// ───────────────────────── 접속 측 ─────────────────────────

/// 접속 측 흐름 하나.
struct ClientFlow {
    src: SocketAddr,
    last: Instant,
    /// 허용 응답을 기다리는 동안 붙잡아 둔 데이터그램. 허용되면 `None`.
    pending: Option<Vec<Vec<u8>>>,
    stats: FlowStats,
    /// 버리면 제어 스트림 작업이 스트림을 닫는다.
    _stop: oneshot::Sender<()>,
}

enum FlowEvent {
    /// 상대가 답했다(열림 · 거절).
    Answered(Option<Reply>),
    /// 제어 스트림이 닫혔다.
    Closed,
}

/// 제어 스트림 하나를 맡는다: 흐름을 요청하고, 열리면 닫으라는 신호나 상대의 닫힘을 기다린다.
async fn control<C: Connection>(
    conn: Arc<C>,
    request: Request,
    flow: u32,
    events: mpsc::Sender<(u32, FlowEvent)>,
    stop: oneshot::Receiver<()>,
) {
    let mut stop = stop;
    let id_bytes = flow.to_be_bytes();
    let opened = tokio::select! {
        opened = open_service(conn.as_ref(), request, &id_bytes) => opened,
        // 답을 기다리는 중에 흐름이 치워졌다(유휴 · 종료).
        _ = &mut stop => return,
    };
    match opened {
        Ok((mut send, mut recv)) => {
            if events
                .send((flow, FlowEvent::Answered(Some(Reply::Ok))))
                .await
                .is_err()
            {
                return;
            }
            let mut buf = [0u8; 16];
            let peer_closed =
                async { while !matches!(recv.read(&mut buf).await, Ok(0) | Err(_)) {} };
            tokio::select! {
                _ = &mut stop => {}
                () = peer_closed => {}
            }
            let _ = send.finish().await;
            recv.stop();
            let _ = events.send((flow, FlowEvent::Closed)).await;
        }
        Err(reply) => {
            let _ = events.send((flow, FlowEvent::Answered(reply))).await;
        }
    }
}

/// 접속 측: 로컬 UDP 소켓으로 들어오는 흐름들을 `conn` 너머의 서비스로 잇는다. 연결이 닫히면 끝난다.
pub(crate) async fn forward_flows<C>(
    conn: Arc<C>,
    socket: &UdpSocket,
    cfg: &ForwardConfig,
) -> TunnelEnd
where
    C: Connection + 'static,
    C::Send: 'static,
    C::Recv: 'static,
{
    let request = Request {
        kind: Kind::Datagram,
        service: cfg.service,
    };
    let direct_only = cfg.tunnel.policy == PathPolicy::DirectOnly;
    let idle = cfg.tunnel.udp_flow_idle;
    let sweep = (idle / 4).max(SWEEP_MIN);
    let report = |flow: &ClientFlow, reply: Option<Reply>| {
        cfg.audit.stream_closed(&StreamReport {
            peer: conn.peer(),
            service: Some(cfg.service),
            reply,
            outcome: None,
            datagrams: Some(flow.stats),
            revoked: false,
        });
    };

    // 기다리지 않는 보내기가 첫 답을 버리지 않도록, 쓸 수 있는 상태임을 한 번 확인해 둔다.
    if let Err(e) = socket.writable().await {
        return TunnelEnd::Listener(e.kind());
    }
    let mut by_src: HashMap<SocketAddr, u32> = HashMap::new();
    let mut flows: HashMap<u32, ClientFlow> = HashMap::new();
    let mut next_id: u32 = 1;
    let (events_tx, mut events) = mpsc::channel::<(u32, FlowEvent)>(MAX_FLOWS);
    let mut controls = JoinSet::new();
    let mut buf = vec![0u8; FLOW_ID_LEN + MAX_UDP_PAYLOAD];
    let mut next_sweep = Instant::now() + sweep;
    let mut gate = Gate::default();

    loop {
        tokio::select! {
            got = socket.recv_from(&mut buf[FLOW_ID_LEN..]) => {
                // 받기 오류는 그 한 번만 넘어간다(앞서 보낸 것이 닿지 않았다는 OS의 통지일 수 있다).
                let Ok((n, src)) = got else { continue };
                crate::activity::bump(n);
                if !is_loopback(&src) {
                    continue;
                }
                let id = match by_src.get(&src) {
                    Some(id) => *id,
                    None if flows.len() >= MAX_FLOWS => continue,
                    None => {
                        let id = next_id;
                        next_id = next_id.wrapping_add(1);
                        let (stop_tx, stop_rx) = oneshot::channel();
                        controls.spawn(control(Arc::clone(&conn), request, id, events_tx.clone(), stop_rx));
                        by_src.insert(src, id);
                        flows.insert(id, ClientFlow {
                            src,
                            last: Instant::now(),
                            pending: Some(Vec::new()),
                            stats: FlowStats::default(),
                            _stop: stop_tx,
                        });
                        id
                    }
                };
                let Some(flow) = flows.get_mut(&id) else { continue };
                flow.last = Instant::now();
                let frame = frame_into(&mut buf, id, n);
                match &mut flow.pending {
                    Some(held) => {
                        if held.len() == PENDING_MAX {
                            held.remove(0);
                            flow.stats.dropped += 1;
                        }
                        held.push(frame.to_vec());
                    }
                    None => {
                        let sent = conn.send_datagram(frame, direct_only);
                        if let Some(open) = gate.turn(sent) {
                            cfg.audit.datagram_gate(conn.peer(), cfg.service, open);
                        }
                        if !count_send(sent, &mut flow.stats) {
                            break;
                        }
                    }
                }
            }
            datagram = conn.recv_datagram() => {
                let Ok(frame) = datagram else { break };
                let Some((id, payload)) = split_datagram(&frame) else { continue };
                let Some(flow) = flows.get_mut(&id) else { continue };
                flow.last = Instant::now();
                match socket.try_send_to(payload, flow.src) {
                    Ok(_) => flow.stats.received += 1,
                    Err(_) => flow.stats.dropped += 1,
                }
            }
            Some((id, event)) = events.recv() => {
                let answered_ok = matches!(event, FlowEvent::Answered(Some(Reply::Ok)));
                if answered_ok {
                    // 허용됐다 — 붙잡아 둔 것을 순서대로 내보낸다.
                    if let Some(flow) = flows.get_mut(&id) {
                        for frame in flow.pending.take().unwrap_or_default() {
                            let sent = conn.send_datagram(&frame, direct_only);
                            if let Some(open) = gate.turn(sent) {
                                cfg.audit.datagram_gate(conn.peer(), cfg.service, open);
                            }
                            count_send(sent, &mut flow.stats);
                        }
                    }
                } else if let Some(mut flow) = flows.remove(&id) {
                    by_src.remove(&flow.src);
                    let reply = match event {
                        FlowEvent::Answered(reply) => {
                            flow.stats.dropped += flow.pending.take().map_or(0, |held| held.len() as u64);
                            reply
                        }
                        FlowEvent::Closed => Some(Reply::Ok),
                    };
                    report(&flow, reply);
                }
            }
            () = sleep_until(next_sweep) => {
                next_sweep = Instant::now() + sweep;
                let now = Instant::now();
                let stale: Vec<u32> = flows.iter().filter(|(_, f)| f.last + idle <= now).map(|(id, _)| *id).collect();
                for id in stale {
                    if let Some(flow) = flows.remove(&id) {
                        by_src.remove(&flow.src);
                        let reply = if flow.pending.is_some() { None } else { Some(Reply::Ok) };
                        report(&flow, reply);
                    }
                }
            }
            Some(_) = controls.join_next(), if !controls.is_empty() => {}
        }
    }
    for flow in flows.values() {
        report(
            flow,
            if flow.pending.is_some() {
                None
            } else {
                Some(Reply::Ok)
            },
        );
    }
    TunnelEnd::Transport(nlink_core::transport::TransportError::new(
        nlink_core::transport::TransportErrorKind::Closed,
        "connection closed",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mem::{MemConn, MemHub, MEM_MAX_DATAGRAM};
    use crate::tunnel::{
        bind_loopback_udp, forward, serve, Audit, Listeners, ServeConfig, TunnelConfig,
    };
    use nlink_core::acl::AccessList;
    use nlink_core::id::PeerId;
    use nlink_core::policy::PathState;
    use nlink_core::service::Service;
    use nlink_core::transport::{PeerAddr, Transport};
    use std::sync::Mutex as StdMutex;
    use tokio::time::{sleep, timeout};

    const A: [u8; 32] = [1; 32];
    const B: [u8; 32] = [2; 32];
    const WAIT: Duration = Duration::from_secs(5);

    #[derive(Debug, Default)]
    struct Log(StdMutex<Vec<StreamReport>>, StdMutex<Vec<bool>>);

    impl Audit for Log {
        fn stream_closed(&self, report: &StreamReport) {
            self.0.lock().expect("lock").push(*report);
        }
        fn datagram_gate(&self, _peer: PeerId, _service: Service, open: bool) {
            self.1.lock().expect("lock").push(open);
        }
    }

    #[test]
    fn gate_reports_only_changes() {
        let mut gate = Gate::default();
        assert_eq!(gate.turn(Ok(())), Some(true), "the first send is a change");
        assert_eq!(gate.turn(Ok(())), None);
        assert_eq!(
            gate.turn(Err(DatagramError::TooLarge)),
            None,
            "not about the path"
        );
        assert_eq!(gate.turn(Err(DatagramError::NoDirectPath)), Some(false));
        assert_eq!(gate.turn(Err(DatagramError::NoDirectPath)), None);
        assert_eq!(gate.turn(Ok(())), Some(true));
        let mut held_first = Gate::default();
        assert_eq!(
            held_first.turn(Err(DatagramError::NoDirectPath)),
            Some(false)
        );
    }

    impl Log {
        async fn wait(&self, n: usize) -> Vec<StreamReport> {
            for _ in 0..1000 {
                {
                    let got = self.0.lock().expect("lock");
                    if got.len() >= n {
                        return got.clone();
                    }
                }
                sleep(Duration::from_millis(5)).await;
            }
            panic!("reports did not arrive");
        }
    }

    /// 받은 것을 보낸 곳으로 되돌리는 UDP 서비스. 돌려주는 것 = 포트.
    async fn udp_echo() -> u16 {
        let socket = bind_loopback_udp(0).await.expect("bind");
        let port = socket.local_addr().expect("addr").port();
        tokio::spawn(async move {
            let mut buf = vec![0u8; 65_536];
            while let Ok((n, from)) = socket.recv_from(&mut buf).await {
                let _ = socket.send_to(&buf[..n], from).await;
            }
        });
        port
    }

    struct Rig {
        conn: Arc<MemConn>,
        local: SocketAddr,
        serve_log: Arc<Log>,
        fwd_log: Arc<Log>,
    }

    async fn rig(
        path: PathState,
        allowed: Option<Service>,
        service: Service,
        idle: Duration,
    ) -> Rig {
        let hub = MemHub::with_path(path);
        let a = hub.endpoint(PeerId::from_bytes(A));
        let b = Arc::new(hub.endpoint(PeerId::from_bytes(B)));
        let mut acl = AccessList::new();
        if let Some(svc) = allowed {
            acl.allow(PeerId::from_bytes(A), svc);
        }
        let tunnel = TunnelConfig {
            udp_flow_idle: idle,
            ..TunnelConfig::default()
        };
        let (serve_log, fwd_log) = (Arc::new(Log::default()), Arc::new(Log::default()));
        tokio::spawn(serve(
            Arc::clone(&b),
            Arc::new(ServeConfig {
                acl: Arc::new(acl),
                sessions: Arc::default(),
                tunnel,
                audit: serve_log.clone(),
            }),
        ));
        let conn = Arc::new(
            a.connect(&PeerAddr::new(b.local_id()))
                .await
                .expect("connect"),
        );
        let socket = bind_loopback_udp(0).await.expect("bind");
        let local = socket.local_addr().expect("addr");
        let cfg = ForwardConfig {
            service,
            tunnel,
            audit: fwd_log.clone(),
        };
        let listeners = Listeners {
            tcp: None,
            udp: Some(socket),
        };
        tokio::spawn(forward(
            Arc::clone(&conn),
            Arc::new(listeners),
            Arc::new(cfg),
        ));
        Rig {
            conn,
            local,
            serve_log,
            fwd_log,
        }
    }

    async fn app(rig: &Rig) -> UdpSocket {
        let socket = bind_loopback_udp(0).await.expect("bind");
        socket.connect(rig.local).await.expect("connect");
        socket
    }

    async fn recv(socket: &UdpSocket) -> Vec<u8> {
        let mut buf = vec![0u8; 65_536];
        let n = timeout(WAIT, socket.recv(&mut buf))
            .await
            .expect("datagram in time")
            .expect("recv");
        buf.truncate(n);
        buf
    }

    async fn silent(socket: &UdpSocket) -> bool {
        let mut buf = [0u8; 64];
        timeout(Duration::from_millis(100), socket.recv(&mut buf))
            .await
            .is_err()
    }

    const LONG: Duration = Duration::from_secs(60);

    #[tokio::test]
    async fn datagrams_round_trip_and_each_local_source_is_its_own_flow() {
        let svc = Service::UdpPort(udp_echo().await);
        let rig = rig(PathState::Direct, Some(svc), svc, LONG).await;
        let (one, two) = (app(&rig).await, app(&rig).await);
        // 첫 데이터그램은 허용 응답을 기다리는 동안 붙잡혔다가 나간다 — 잃지 않는다.
        one.send(b"first from one").await.expect("send");
        assert_eq!(recv(&one).await, b"first from one");
        two.send(b"hello from two").await.expect("send");
        assert_eq!(recv(&two).await, b"hello from two");
        for i in 0..20u8 {
            one.send(&[i; 100]).await.expect("send");
            assert_eq!(recv(&one).await, [i; 100]);
        }
        // 답은 물은 쪽에게만 간다.
        assert!(silent(&two).await);
        assert_eq!(rig.conn.off_direct_bytes(), 0);
    }

    #[tokio::test]
    async fn the_largest_datagram_that_fits_passes_and_a_larger_one_is_dropped_whole() {
        let svc = Service::UdpPort(udp_echo().await);
        let rig = rig(PathState::Direct, Some(svc), svc, LONG).await;
        let one = app(&rig).await;
        let fits = vec![7u8; MEM_MAX_DATAGRAM - FLOW_ID_LEN];
        one.send(&fits).await.expect("send");
        assert_eq!(recv(&one).await, fits);
        // 넘치는 것은 잘라 보내지 않고 통째로 버린다 — 잘린 패킷은 깨진 패킷이다.
        one.send(&vec![8u8; MEM_MAX_DATAGRAM - FLOW_ID_LEN + 1])
            .await
            .expect("send");
        assert!(silent(&one).await);
        one.send(b"still alive").await.expect("send");
        assert_eq!(recv(&one).await, b"still alive");
    }

    #[tokio::test]
    async fn flows_need_the_allow_list_like_tcp_does() {
        let port = udp_echo().await;
        let svc = Service::UdpPort(port);
        // 허용 목록이 비었거나, 같은 번호의 TCP만 허용된 경우 — UDP는 열리지 않는다.
        for allowed in [None, Some(Service::Port(port))] {
            let rig = rig(PathState::Direct, allowed, svc, LONG).await;
            let one = app(&rig).await;
            one.send(b"let me in").await.expect("send");
            assert!(silent(&one).await);
            let served = rig.serve_log.wait(1).await[0];
            assert_eq!(
                (served.reply, served.datagrams),
                (Some(Reply::Denied), None)
            );
            let fwd = rig.fwd_log.wait(1).await[0];
            assert_eq!(fwd.reply, Some(Reply::Denied));
            assert_eq!(fwd.datagrams.map(|d| (d.sent, d.dropped)), Some((0, 1)));
        }
    }

    #[tokio::test]
    async fn tcp_only_service_cannot_be_opened_as_a_flow() {
        let rig = rig(PathState::Direct, Some(Service::Ssh), Service::Ssh, LONG).await;
        let one = app(&rig).await;
        one.send(b"x").await.expect("send");
        assert_eq!(
            rig.serve_log.wait(1).await[0].reply,
            Some(Reply::Unsupported)
        );
    }

    #[tokio::test]
    async fn direct_only_holds_datagrams_until_a_direct_path_exists() {
        let svc = Service::UdpPort(udp_echo().await);
        let rig = rig(PathState::RelayOnly, Some(svc), svc, LONG).await;
        let one = app(&rig).await;
        one.send(b"early").await.expect("send");
        assert!(silent(&one).await, "nothing may pass while relay-only");
        assert_eq!(
            rig.conn.off_direct_bytes(),
            0,
            "no byte may travel off the direct path"
        );
        rig.conn.set_path(PathState::Direct);
        assert_eq!(recv(&one).await, b"early");
        assert_eq!(rig.conn.off_direct_bytes(), 0);
    }

    #[tokio::test]
    async fn losing_the_direct_path_drops_datagrams_instead_of_relaying_them() {
        let svc = Service::UdpPort(udp_echo().await);
        let rig = rig(PathState::Direct, Some(svc), svc, LONG).await;
        let one = app(&rig).await;
        one.send(b"up").await.expect("send");
        assert_eq!(recv(&one).await, b"up");
        rig.conn.set_path(PathState::RelayOnly);
        one.send(b"lost").await.expect("send");
        assert!(silent(&one).await);
        assert_eq!(rig.conn.off_direct_bytes(), 0);
        rig.conn.set_path(PathState::Direct);
        one.send(b"back").await.expect("send");
        assert_eq!(
            recv(&one).await,
            b"back",
            "the dropped datagram is not replayed; the flow just continues"
        );
    }

    #[tokio::test]
    async fn idle_flow_is_closed_on_both_sides_and_reports_its_counts() {
        let svc = Service::UdpPort(udp_echo().await);
        let rig = rig(
            PathState::Direct,
            Some(svc),
            svc,
            Duration::from_millis(200),
        )
        .await;
        let one = app(&rig).await;
        for _ in 0..3 {
            one.send(b"tick").await.expect("send");
            assert_eq!(recv(&one).await, b"tick");
        }
        let fwd = rig.fwd_log.wait(1).await[0];
        assert_eq!(
            fwd.datagrams,
            Some(FlowStats {
                sent: 3,
                received: 3,
                dropped: 0
            })
        );
        let served = rig.serve_log.wait(1).await[0];
        assert_eq!(served.reply, Some(Reply::Ok));
        assert_eq!(
            served.datagrams,
            Some(FlowStats {
                sent: 3,
                received: 3,
                dropped: 0
            })
        );
        // UDP가 나가기 시작했다는 알림은 양쪽에서 한 번씩만 온다(데이터그램마다가 아니다).
        assert_eq!(*rig.fwd_log.1.lock().expect("lock"), [true]);
        assert_eq!(*rig.serve_log.1.lock().expect("lock"), [true]);
        // 닫힌 뒤 같은 출발지가 다시 말을 걸면 새 흐름이 열린다.
        one.send(b"again").await.expect("send");
        assert_eq!(recv(&one).await, b"again");
    }
}
