//! 에이전트가 맡는 나가는 접속("링크").
//!
//! `connect`는 접속 하나에 프로세스 하나를 쓴다. 떠 있는 `expose`가 같은 홈으로 그 일을 맡으면 끝점 ·
//! 신원 · 릴레이 자리를 나눠 쓰므로 자리가 겹치지 않고(신원 하나 = 릴레이 자리 하나), 창은 제어 통로로
//! 접속을 걸고 거둘 수 있다. 링크 하나 = loopback 포트 하나 + 다시 잇는 고리 하나.
//!
//! 링크는 홈 폴더의 `links.conf`에 남는다 — 에이전트가 다시 뜨면(재부팅 · 로그인) 같은 포트로 되살린다.
//! 그 파일은 떠 있는 에이전트만 쓴다(에이전트 잠금이 하나만 뜨게 한다).
//!
//! 제어 통로의 요청은 런타임 안의 동기 자리에서 처리된다 — 여기 함수들은 막지 않는다(포트는 곧바로
//! 묶고, 붙는 일은 태스크에 맡긴다).

use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use nlink_agent::tunnel::{
    dial_sharing, forward, path_close_reason, port_candidates, port_unusable, Audit, DialBacks,
    Dialed, ForwardConfig, Listeners, StreamReport, TunnelConfig, TunnelEnd,
};
use nlink_core::control::{LinkInfo, LinkState};
use nlink_core::id::PeerId;
use nlink_core::policy::PathState;
use nlink_core::service::Service;
use nlink_core::transport::{Connection, PeerAddr, Transport};

/// 에이전트 하나가 맡는 링크 수의 상한 — 링크마다 포트 · 연결 · 태스크가 든다.
pub(crate) const MAX_LINKS: usize = 16;

/// 링크 하나의 지금 모습을 고리와 상태 조회가 함께 본다.
struct Slot<C> {
    conn: Mutex<Option<Arc<C>>>,
    retrying: AtomicBool,
    /// 마지막으로 연 흐름에 상대가 한 답([`ANSWER_OK`] 등) — 길은 열렸는데 쓰지 못하는 링크를 가려낸다.
    answer: Arc<AtomicU8>,
}

const ANSWER_OK: u8 = 0;
const ANSWER_REFUSED: u8 = 1;
const ANSWER_UNAVAILABLE: u8 = 2;

/// 링크의 흐름이 받은 답을 적어 두고, 나머지는 에이전트의 기록으로 그대로 넘긴다.
#[derive(Debug)]
struct LinkAudit {
    inner: Arc<dyn Audit>,
    answer: Arc<AtomicU8>,
}

impl Audit for LinkAudit {
    fn route_ready(&self, peer: PeerId, route: nlink_core::policy::Route) {
        self.inner.route_ready(peer, route);
    }
    fn stream_closed(&self, report: &StreamReport) {
        use nlink_core::wire::Reply;
        let answer = match report.reply {
            Some(Reply::Ok) => Some(ANSWER_OK),
            Some(Reply::Denied) => Some(ANSWER_REFUSED),
            Some(Reply::Unavailable) => Some(ANSWER_UNAVAILABLE),
            // 답을 받기 전에 끊긴 것 · 그 밖의 답은 판정을 바꾸지 않는다.
            _ => None,
        };
        if let Some(answer) = answer {
            self.answer.store(answer, Ordering::Relaxed);
        }
        self.inner.stream_closed(report);
    }
    fn path_ended(&self, peer: PeerId, reason: nlink_core::policy::EndReason) {
        self.inner.path_ended(peer, reason);
    }
    fn datagram_gate(&self, peer: PeerId, service: Service, open: bool) {
        self.inner.datagram_gate(peer, service, open);
    }
    fn dialed_back(&self, peer: PeerId, asked: bool) {
        self.inner.dialed_back(peer, asked);
    }
}

impl<C: Connection> Slot<C> {
    fn state(&self) -> LinkState {
        let conn = self.conn.lock().unwrap_or_else(PoisonError::into_inner);
        match conn.as_ref().map(|c| c.path_state()) {
            Some(PathState::Direct) => match self.answer.load(Ordering::Relaxed) {
                ANSWER_REFUSED => LinkState::Refused,
                ANSWER_UNAVAILABLE => LinkState::Unavailable,
                _ => LinkState::Direct,
            },
            Some(_) => LinkState::Opening,
            None if self.retrying.load(Ordering::Relaxed) => LinkState::Retrying,
            None => LinkState::Connecting,
        }
    }

    fn set(&self, conn: Option<Arc<C>>) {
        *self.conn.lock().unwrap_or_else(PoisonError::into_inner) = conn;
    }

    fn close(&self) {
        let conn = self.conn.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(conn) = conn.as_ref() {
            conn.close("stopped");
        }
    }
}

/// 파일에 남는 링크 한 줄 — `link <기기 ID> <서비스> <로컬 포트> [<주소>...]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Saved {
    peer: PeerId,
    service: Service,
    port: u16,
    addrs: Vec<SocketAddr>,
}

impl Saved {
    /// 이 링크가 가리키는 기기.
    pub(crate) fn peer(&self) -> PeerId {
        self.peer
    }

    /// 돌지 않는 채 저장만 돼 있는 링크의 모습.
    fn info(&self) -> LinkInfo {
        LinkInfo {
            peer: self.peer,
            service: self.service,
            port: self.port,
            state: LinkState::Stopped,
        }
    }

    fn line(&self) -> String {
        let mut line = format!("link {} {} {}", self.peer, self.service, self.port);
        for addr in &self.addrs {
            line.push_str(&format!(" {addr}"));
        }
        line.push('\n');
        line
    }

    /// 한 줄을 읽는다. 빈 줄과 `#` 줄은 `Ok(None)` · 읽지 못하는 줄은 `Err`(그 줄만 버린다).
    fn parse(line: &str) -> Result<Option<Self>, ()> {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            return Ok(None);
        }
        let mut words = line.split_whitespace();
        if words.next() != Some("link") {
            return Err(());
        }
        let mut next = || words.next().ok_or(());
        let saved = Self {
            peer: next()?.parse().map_err(|_| ())?,
            service: next()?.parse().map_err(|_| ())?,
            port: next()?.parse().map_err(|_| ())?,
            addrs: Vec::new(),
        };
        let addrs = words
            .map(|a| a.parse().map_err(|_| ()))
            .collect::<Result<Vec<SocketAddr>, ()>>()?;
        if saved.port == 0 || addrs.len() > nlink_core::control::MAX_LINK_ADDRS {
            return Err(());
        }
        Ok(Some(Self { addrs, ..saved }))
    }
}

/// 링크 파일의 글을 읽는다 — 읽은 줄들과, 읽지 못한 줄들(그대로 — 다시 쓸 때 지우지 않는다).
pub(crate) fn parse_saved(text: &str) -> (Vec<Saved>, Vec<String>) {
    let (mut saved, mut bad) = (Vec::new(), Vec::new());
    for line in text.lines() {
        match Saved::parse(line) {
            Ok(Some(link)) => saved.push(link),
            Ok(None) => {}
            Err(()) => bad.push(line.to_owned()),
        }
    }
    (saved, bad)
}

struct Entry<C> {
    peer: PeerId,
    service: Service,
    port: u16,
    addrs: Vec<SocketAddr>,
    slot: Arc<Slot<C>>,
    task: tokio::task::AbortHandle,
}

impl<C: Connection> Entry<C> {
    fn info(&self) -> LinkInfo {
        LinkInfo {
            peer: self.peer,
            service: self.service,
            port: self.port,
            state: self.slot.state(),
        }
    }

    fn saved(&self) -> Saved {
        Saved {
            peer: self.peer,
            service: self.service,
            port: self.port,
            addrs: self.addrs.clone(),
        }
    }

    fn stop(&self) {
        // 연결부터 닫아 상대가 곧바로 알게 한 뒤 고리를 멈춘다(리스너는 고리와 함께 사라진다).
        self.slot.close();
        self.task.abort();
    }
}

/// 링크를 걸 때 쓰는 것들(에이전트의 끝점과 설정).
pub(crate) struct LinkSetup<T: Transport> {
    pub(crate) transport: Arc<T>,
    pub(crate) backs: Arc<DialBacks<T::Conn>>,
    pub(crate) tunnel: TunnelConfig,
    /// 상대를 찾을 릴레이(없으면 전송이 아는 길로만).
    pub(crate) relay: Option<String>,
    /// 기본 포트를 쓸 수 없을 때 옮겨 가 볼 포트 수.
    pub(crate) port_tries: u16,
    /// 다시 잇기 사이 기다림의 상한(초).
    pub(crate) retry_max_secs: u64,
    /// 망이 달라졌다는 신호(`connect.redial_on_change`가 켜져 있을 때만) — 다시 걸기를 기다리는 링크가
    /// 기다림을 일찍 끝낸다.
    pub(crate) changes: Option<Arc<nlink_agent::redial::Changes>>,
    pub(crate) audit: Arc<dyn Audit>,
    /// 링크 목록을 남길 홈 폴더.
    pub(crate) home: PathBuf,
}

/// 맡은 링크들과, 파일에는 있지만 이번에 되살리지 못한 줄들(포트를 다른 프로그램이 쓰는 중 등) —
/// 뒤의 것도 파일에 그대로 남겨 다음에 다시 해 본다.
struct State<C> {
    entries: Vec<Entry<C>>,
    parked: Vec<Saved>,
    /// 파일에 있던, 읽지 못한 줄들 — 다시 쓸 때 그대로 둔다(사람이 고칠 수 있게).
    unread: Vec<String>,
    /// 파일을 읽지 못했다(권한 검사 등) — 그 파일을 덮어쓰지 않는다(저장돼 있던 링크가 사라진다).
    frozen: bool,
}

/// 에이전트가 맡은 링크들.
pub(crate) struct Links<T: Transport> {
    setup: LinkSetup<T>,
    state: Mutex<State<Dialed<T::Conn>>>,
}

/// `first`부터 `tries`개 포트 가운데 처음 열리는 loopback TCP 리스너(막지 않는다).
fn bind_tcp_near(first: u16, tries: u16) -> std::io::Result<std::net::TcpListener> {
    let mut last = std::io::Error::new(std::io::ErrorKind::InvalidInput, "no port to try");
    for port in port_candidates(first, tries) {
        match std::net::TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, port))) {
            Ok(listener) => return Ok(listener),
            Err(e) if port_unusable(e.kind()) => last = e,
            Err(e) => return Err(e),
        }
    }
    Err(last)
}

/// 이 서비스가 쓸 loopback 자리를 연다 — TCP 리스너와, 서비스가 UDP도 쓰면 같은 번호의 UDP 소켓.
/// UDP를 열지 못해도 TCP가 있으면 계속한다(원격 프로그램은 UDP가 안 되면 TCP로 내려간다).
fn bind_listeners(
    service: Service,
    port: Option<u16>,
    port_tries: u16,
) -> Result<(Listeners, u16), String> {
    // 직접 고른 포트는 옮기지 않는다. 기본 포트만 다음 빈 포트로 옮긴다(`connect`와 같다).
    let (first, tries) = match (port, service.default_local_port()) {
        (Some(port), _) => (port, 1),
        (None, Some(port)) => (port, port_tries),
        (None, None) => {
            return Err(format!(
                "service '{service}' has no default local port; give a local port"
            ));
        }
    };
    let mut listeners = Listeners::default();
    let mut port = first;
    if service.has_tcp() {
        let listener =
            bind_tcp_near(first, tries).map_err(|e| format!("local port {first}: {e}"))?;
        port = listener.local_addr().map_err(|e| e.to_string())?.port();
        listener.set_nonblocking(true).map_err(|e| e.to_string())?;
        listeners.tcp =
            Some(tokio::net::TcpListener::from_std(listener).map_err(|e| e.to_string())?);
    }
    if service.udp_port().is_some() {
        let opened = std::net::UdpSocket::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, port)))
            .and_then(|socket| {
                socket.set_nonblocking(true)?;
                tokio::net::UdpSocket::from_std(socket)
            });
        match opened {
            Ok(socket) => {
                if listeners.tcp.is_none() {
                    port = socket.local_addr().map_err(|e| e.to_string())?.port();
                }
                listeners.udp = Some(socket);
            }
            Err(e) if listeners.tcp.is_some() => {
                eprintln!("note: link UDP port {port} is not available ({e}); TCP only");
            }
            Err(e) => return Err(format!("local UDP port {port}: {e}")),
        }
    }
    Ok((listeners, port))
}

/// `connect.reconnect_max_secs`가 0(다시 잇지 않음)일 때 링크가 쓰는 상한(초) — 링크는 거둘 때까지 이어
/// 두는 것이라 다시 잇기를 끌 수 없다. 꺼진 상대를 1초마다 찾으면 릴레이에 짐이 되므로 기본값과 같게 둔다.
const RETRY_CAP_WHEN_OFF: u64 = 30;

/// 다시 잇기 사이 기다림의 상한(초).
fn retry_cap(setting: u64) -> u64 {
    if setting == 0 {
        RETRY_CAP_WHEN_OFF
    } else {
        setting
    }
}

impl<T> Links<T>
where
    T: Transport + Send + Sync + 'static,
    T::Conn: Send + Sync + 'static,
    <T::Conn as Connection>::Send: 'static,
    <T::Conn as Connection>::Recv: 'static,
{
    pub(crate) fn new(setup: LinkSetup<T>) -> Arc<Self> {
        Arc::new(Self {
            setup,
            state: Mutex::new(State {
                entries: Vec::new(),
                parked: Vec::new(),
                unread: Vec::new(),
                frozen: false,
            }),
        })
    }

    /// 파일에 남아 있던 링크들을 되살린다(에이전트가 뜰 때 한 번). 되살리지 못한 것은 알리고 파일에 둔다.
    pub(crate) fn restore(self: &Arc<Self>) {
        let text = match nlink_plat::home::load_links_text(&self.setup.home) {
            Ok(text) => text,
            Err(e) => {
                eprintln!(
                    "warning: saved links are not restored, and links made in this run will not be saved (links.conf: {e})"
                );
                self.state
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .frozen = true;
                return;
            }
        };
        let (saved, bad) = parse_saved(&text);
        if !bad.is_empty() {
            eprintln!(
                "warning: links.conf has {} line(s) that cannot be read; left as they are",
                bad.len()
            );
        }
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.unread = bad;
        for link in saved {
            let made = self.open_locked(
                &mut state,
                link.peer,
                link.service,
                Some(link.port),
                link.addrs.clone(),
            );
            if let Err(why) = made {
                eprintln!(
                    "warning: link {} {} is not restored: {why}",
                    link.peer.short(),
                    link.service
                );
                state.parked.push(link);
            }
        }
    }

    /// 지금 목록을 파일에 쓴다. 쓰지 못해도 링크는 돈다 — 다시 뜰 때 되살아나지 않을 뿐이라 알리기만 한다.
    fn save(&self, state: &State<Dialed<T::Conn>>) {
        if state.frozen {
            return;
        }
        let text: String = state
            .entries
            .iter()
            .map(|e| e.saved().line())
            .chain(state.parked.iter().map(Saved::line))
            .chain(state.unread.iter().map(|line| format!("{line}\n")))
            .collect();
        if let Err(e) = nlink_plat::home::save_links_text(&self.setup.home, &text) {
            eprintln!("warning: links are not saved (links.conf: {e})");
        }
    }

    /// 지금 맡고 있는 링크들.
    pub(crate) fn snapshot(&self) -> Vec<LinkInfo> {
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state
            .entries
            .iter()
            .map(Entry::info)
            .chain(state.parked.iter().map(Saved::info))
            .collect()
    }

    /// 링크를 건다. 이미 같은 기기 · 서비스의 링크가 있으면 그것을 그대로 알려 준다(포트를 달리 청했으면 거절).
    pub(crate) fn open(
        self: &Arc<Self>,
        peer: PeerId,
        service: Service,
        port: Option<u16>,
        addrs: Vec<SocketAddr>,
    ) -> Result<LinkInfo, String> {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let before = state.entries.len();
        let info = self.open_locked(&mut state, peer, service, port, addrs)?;
        if state.entries.len() != before {
            // 되살리지 못해 묵혀 둔 같은 링크가 있었으면 새것이 그 자리를 갈음한다.
            state
                .parked
                .retain(|p| p.peer != peer || p.service != service);
            self.save(&state);
        }
        Ok(info)
    }

    fn open_locked(
        self: &Arc<Self>,
        state: &mut State<Dialed<T::Conn>>,
        peer: PeerId,
        service: Service,
        port: Option<u16>,
        addrs: Vec<SocketAddr>,
    ) -> Result<LinkInfo, String> {
        if peer == self.setup.transport.local_id() {
            return Err("that is this device's own ID".to_owned());
        }
        let entries = &mut state.entries;
        if let Some(entry) = entries
            .iter()
            .find(|e| e.peer == peer && e.service == service)
        {
            return match port {
                Some(port) if port != entry.port => Err(format!(
                    "already linked on local port {}; unlink it first to move it",
                    entry.port
                )),
                // 주소 실마리는 도는 고리가 이미 쥐고 있다 — 말없이 버리지 않는다.
                _ if !addrs.is_empty() && addrs != entry.addrs => Err(
                    "already linked with other addresses; unlink it first to change them"
                        .to_owned(),
                ),
                _ => Ok(entry.info()),
            };
        }
        if entries.len() >= MAX_LINKS {
            return Err(format!(
                "too many links (at most {MAX_LINKS}); unlink one first"
            ));
        }
        let (listeners, port) = bind_listeners(service, port, self.setup.port_tries)?;
        let slot = Arc::new(Slot {
            conn: Mutex::new(None),
            retrying: AtomicBool::new(false),
            answer: Arc::new(AtomicU8::new(ANSWER_OK)),
        });
        let task = tokio::spawn(Arc::clone(self).run(
            peer,
            service,
            addrs.clone(),
            listeners,
            Arc::clone(&slot),
        ));
        let entry = Entry {
            peer,
            service,
            port,
            addrs,
            slot,
            task: task.abort_handle(),
        };
        let info = entry.info();
        entries.push(entry);
        eprintln!("link {} {service} 127.0.0.1:{port} added", peer.short());
        Ok(info)
    }

    /// 링크를 거둔다(서비스가 없으면 그 기기로 가는 것 모두). 거둔 것들을 돌려준다.
    pub(crate) fn close(&self, peer: PeerId, service: Option<Service>) -> Vec<LinkInfo> {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let mut closed = Vec::new();
        // 돌지 않는 채 저장만 돼 있던 것도 거둔 것으로 알린다.
        state.parked.retain(|p| {
            if p.peer != peer || service.is_some_and(|s| s != p.service) {
                return true;
            }
            closed.push(p.info());
            false
        });
        state.entries.retain(|entry| {
            if entry.peer != peer || service.is_some_and(|s| s != entry.service) {
                return true;
            }
            closed.push(entry.info());
            entry.stop();
            eprintln!(
                "link {} {} 127.0.0.1:{} removed",
                entry.peer.short(),
                entry.service,
                entry.port
            );
            false
        });
        if !closed.is_empty() {
            self.save(&state);
        }
        closed
    }

    /// 모두 멈춘다(에이전트가 끝날 때). 파일은 그대로 둔다 — 다시 뜨면 되살아난다.
    pub(crate) fn close_all(&self) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        for entry in state.entries.drain(..) {
            entry.stop();
        }
    }

    /// 고리가 스스로 끝날 때 제 자리를 지운다(다시 해도 같은 결과인 끝). 파일의 줄은 남긴다 — 에이전트가
    /// 다시 뜨면 한 번 더 해 본다.
    fn forget(&self, slot: &Arc<Slot<Dialed<T::Conn>>>) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(at) = state
            .entries
            .iter()
            .position(|entry| Arc::ptr_eq(&entry.slot, slot))
        else {
            return;
        };
        let entry = state.entries.remove(at);
        state.parked.push(entry.saved());
    }

    /// 링크 하나의 고리 — 붙고, 잇고, 끊기면 다시 붙는다. 로컬 포트는 그동안 그대로 열려 있다.
    async fn run(
        self: Arc<Self>,
        peer: PeerId,
        service: Service,
        addrs: Vec<SocketAddr>,
        listeners: Listeners,
        slot: Arc<Slot<Dialed<T::Conn>>>,
    ) {
        let setup = &self.setup;
        let target = PeerAddr {
            id: peer,
            relay: setup.relay.clone(),
            direct: addrs,
        };
        let listeners = Arc::new(listeners);
        let cfg = Arc::new(ForwardConfig {
            service,
            tunnel: setup.tunnel,
            audit: Arc::new(LinkAudit {
                inner: Arc::clone(&setup.audit),
                answer: Arc::clone(&slot.answer),
            }),
        });
        let who = format!("link {} {service}", peer.short());
        let cap = retry_cap(setup.retry_max_secs);
        let mut backoff = nlink_core::redial::Backoff::new(cap);
        let mut listener = setup.changes.as_ref().map(|changes| changes.listen());
        // 같은 까닭은 한 번만 적는다 — 꺼져 있는 상대를 며칠씩 찾는 링크가 로그를 채우지 않게.
        let mut said = String::new();
        loop {
            // 걸기 직전까지의 신호는 본 것으로 친다 — 걸고 있는 동안과 그 직후의 신호가 다음 기다림을 끝낸다.
            if let Some(listener) = listener.as_mut() {
                listener.mark_seen();
            }
            let dialed = dial_sharing(
                &*setup.transport,
                &target,
                &setup.tunnel,
                &*setup.audit,
                Some(&setup.backs),
            )
            .await;
            let why = match dialed {
                Ok(conn) => {
                    let conn = Arc::new(conn);
                    slot.retrying.store(false, Ordering::Relaxed);
                    slot.answer.store(ANSWER_OK, Ordering::Relaxed);
                    slot.set(Some(Arc::clone(&conn)));
                    eprintln!("{who} connected");
                    said.clear();
                    let started = tokio::time::Instant::now();
                    let end =
                        forward(Arc::clone(&conn), Arc::clone(&listeners), Arc::clone(&cfg)).await;
                    conn.close(path_close_reason(&end).unwrap_or("stopped"));
                    slot.set(None);
                    if !end.is_retryable() {
                        eprintln!("{who} ended: {}; link removed", describe(&end));
                        self.forget(&slot);
                        return;
                    }
                    // 한동안 이어져 있었으면 기다림을 처음으로 되돌린다.
                    if started.elapsed() >= Duration::from_secs(cap) {
                        backoff.reset();
                    }
                    describe(&end)
                }
                Err(e) => e.to_string(),
            };
            slot.retrying.store(true, Ordering::Relaxed);
            if why != said {
                eprintln!("{who} not connected: {why}; trying again (every {cap}s at most)");
                said = why;
            }
            // 망이 달라졌다는 신호로 깨어나도 기다림의 길이는 이어 간다(되돌리는 것은 위 한 곳뿐).
            nlink_agent::redial::pause(&mut backoff, listener.as_mut()).await;
        }
    }
}

/// 링크가 끊긴 까닭(로그용 — 자세한 진단은 `connect` · `doctor`가 한다).
fn describe(end: &TunnelEnd) -> String {
    crate::run::describe(end)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_double_up_to_the_cap() {
        // 간격 자체는 `nlink_core::redial::Backoff`가 센다(1 · 2 · 4 … 상한) — 여기서는 상한만.
        let mut backoff = nlink_core::redial::Backoff::new(retry_cap(0));
        let waits: Vec<u64> = (0..7).map(|_| backoff.next_wait()).collect();
        assert_eq!(waits, [1, 2, 4, 8, 16, 30, 30]);
        // 다시 잇기를 끈 설정(0)이어도 링크는 다시 잇는다 — 기본 상한으로.
        assert_eq!(retry_cap(0), RETRY_CAP_WHEN_OFF);
        assert_eq!(retry_cap(5), 5);
    }

    #[test]
    fn a_chosen_port_is_not_moved_but_a_default_one_is() {
        // 먼저 한 자리를 잡아 두고, 같은 번호를 직접 고르면 거절 · 기본 포트 탐색은 다음으로 옮긴다.
        let held = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let taken = held.local_addr().unwrap().port();
        assert!(bind_tcp_near(taken, 1).is_err());
        if taken < u16::MAX - 8 {
            let moved = bind_tcp_near(taken, 8).unwrap();
            assert_ne!(moved.local_addr().unwrap().port(), taken);
        }
    }

    #[test]
    fn saved_lines_round_trip_and_bad_lines_are_dropped_one_by_one() {
        let peer = PeerId::from_bytes([3; 32]);
        let links = [
            Saved {
                peer,
                service: "rdp".parse().unwrap(),
                port: 13389,
                addrs: Vec::new(),
            },
            Saved {
                peer,
                service: "tcp:9000".parse().unwrap(),
                port: 19000,
                addrs: vec!["192.0.2.7:4433".parse().unwrap()],
            },
        ];
        let text: String = links.iter().map(Saved::line).collect();
        assert_eq!(parse_saved(&text), (links.to_vec(), Vec::new()));
        // 주석 · 빈 줄은 세지 않고, 읽지 못하는 줄(포트 0 · 모르는 서비스 · 낱말 모자람 · 주소 넘침)은 그 줄만 버린다.
        let messy = format!(
            "# links\n\n{}link {peer} rdp 0\nlink {peer} nope 1\nlink {peer}\nallow {peer} rdp\n\
             link {peer} ssh 1 192.0.2.1:1 192.0.2.1:2 192.0.2.1:3 192.0.2.1:4\n",
            links[0].line()
        );
        let (read, unread) = parse_saved(&messy);
        assert_eq!(read, links[..1].to_vec());
        assert_eq!(unread.len(), 5);
        assert_eq!(unread[0], format!("link {peer} rdp 0"));
    }

    #[test]
    fn a_service_without_a_default_port_needs_one() {
        let service: Service = "tcp:9000".parse().unwrap();
        if service.default_local_port().is_none() {
            assert!(bind_listeners(service, None, 4).is_err());
        }
    }
}
