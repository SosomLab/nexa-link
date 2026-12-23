//! 전송 어댑터 — `nlink_core::transport`의 포트(trait)를 iroh 1.7로 구현한다(docs/01 §3-1).
//!
//! - 신원: 호출자가 넘긴 32바이트 비밀키(Ed25519). 이 크레이트는 키를 파일에 쓰지 않는다.
//! - 공용 인프라 미사용: n0 공용 릴레이 · 공용 주소 찾기(discovery)를 켜지 않는다. 기본은 릴레이 없음
//!   (직접 주소만)이고, 호출자가 릴레이 URL을 주면 그것만 쓴다.
//! - 연결 협상 이름(ALPN) = [`nlink_core::wire::ALPN`].
//! - 직접 경로 고정: noq의 스트림 경로 고정(`StreamAffinity::Sticky` / `Block`)으로
//!   [`SendStream::restrict_to_direct`]를 구현한다.

use core::future::{poll_fn, Future};
use core::pin::pin;
use core::task::Poll;
use std::net::SocketAddr;

use futures_core::Stream;
use iroh::endpoint::{
    presets, ConnectError, ConnectWithOptsError, ConnectingError, ConnectionError, PathId,
    ReadError, StoppedError, VarInt, WriteError,
};
use iroh::{Endpoint, EndpointAddr, PublicKey, RelayMode, RelayUrl, SecretKey, TransportAddr};
use nlink_core::id::PeerId;
use nlink_core::policy::PathState;
use nlink_core::transport::{
    Connection, DatagramError, PeerAddr, RecvStream, SendStream, Transport, TransportError,
    TransportErrorKind, TransportResult,
};
use noq_proto::StreamAffinity;

/// 스트림 · 연결을 정상 종료할 때 쓰는 응용 오류 코드.
const CODE_NORMAL: u32 = 0;

/// 끝점을 묶을 때의 선택.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BindOptions {
    /// 쓸 릴레이 URL(예: `https://relay.example`). 비어 있으면 릴레이 없음(직접 주소만 · 기본).
    /// n0 공용 릴레이는 어떤 경우에도 넣지 않는다.
    pub relay_urls: Vec<String>,
    /// 묶을 UDP 소켓 주소. 비어 있으면 iroh 기본(IPv4 · IPv6 임의 주소 · 임의 포트).
    pub bind_addrs: Vec<SocketAddr>,
}

/// 새 32바이트 비밀키를 만든다(운영체제 난수). 저장은 호출자 몫이다.
pub fn generate_secret() -> [u8; 32] {
    SecretKey::generate().to_bytes()
}

/// 비밀키에서 기기 ID(공개키)를 구한다.
pub fn peer_id_of(secret: &[u8; 32]) -> PeerId {
    PeerId::from_bytes(*SecretKey::from_bytes(secret).public().as_bytes())
}

/// iroh 끝점 — [`Transport`] 구현.
#[derive(Debug, Clone)]
pub struct IrohTransport {
    ep: Endpoint,
}

impl IrohTransport {
    /// 주어진 비밀키 · 선택으로 끝점을 묶는다.
    pub async fn bind(secret: [u8; 32], opts: BindOptions) -> TransportResult<Self> {
        let relay_mode = if opts.relay_urls.is_empty() {
            RelayMode::Disabled
        } else {
            let mut urls = Vec::with_capacity(opts.relay_urls.len());
            for s in &opts.relay_urls {
                let url: RelayUrl = s.parse().map_err(|_| other("relay url does not parse"))?;
                urls.push(url);
            }
            RelayMode::custom(urls)
        };
        // Minimal = 빈 설정(주소 찾기 없음 · 릴레이 없음) + 암호 공급자만.
        let mut builder = Endpoint::builder(presets::Minimal)
            .secret_key(SecretKey::from_bytes(&secret))
            .alpns(vec![nlink_core::wire::ALPN.to_vec()])
            .relay_mode(relay_mode);
        if !opts.bind_addrs.is_empty() {
            builder = builder.clear_ip_transports();
            for a in opts.bind_addrs {
                builder = builder
                    .bind_addr(a)
                    .map_err(|_| other("invalid bind address"))?;
            }
        }
        let ep = builder
            .bind()
            .await
            .map_err(|_| other("endpoint bind failed"))?;
        Ok(Self { ep })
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
            Ok(IrohConnection::new(conn))
        }
    }

    async fn accept(&self) -> TransportResult<Self::Conn> {
        let incoming =
            self.ep.accept().await.ok_or_else(|| {
                TransportError::new(TransportErrorKind::Closed, "endpoint closed")
            })?;
        let conn = incoming.await.map_err(map_connecting)?;
        Ok(IrohConnection::new(conn))
    }

    fn close(&self) -> impl Future<Output = ()> + Send {
        self.ep.close()
    }
}

/// iroh 연결 — [`Connection`] 구현.
#[derive(Debug, Clone)]
pub struct IrohConnection {
    conn: iroh::endpoint::Connection,
}

impl IrohConnection {
    fn new(conn: iroh::endpoint::Connection) -> Self {
        Self { conn }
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

/// 고정할 직접 경로를 고른다 — 선택된(전송 중인) 직접 경로가 먼저, 없으면 아무 직접 경로.
fn pick_direct(paths: &iroh::endpoint::PathList<'_>) -> Option<PathId> {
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
        // 데이터그램 중계는 아직 이 어댑터에 없다 — 터널 쪽은 UDP 흐름을 열지 않는다.
        None
    }

    fn send_datagram(&self, _data: &[u8], _direct_only: bool) -> Result<(), DatagramError> {
        Err(DatagramError::Unsupported)
    }

    async fn recv_datagram(&self) -> TransportResult<Vec<u8>> {
        core::future::pending().await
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
    fn restrict_to_direct(&mut self) -> TransportResult<()> {
        self.direct_only = true;
        self.refresh_affinity()
    }

    async fn write_all(&mut self, buf: &[u8]) -> TransportResult<()> {
        if !self.direct_only {
            return self.inner.write_all(buf).await.map_err(|e| map_write(&e));
        }
        let mut rest = buf;
        while !rest.is_empty() {
            self.refresh_affinity()?;
            let pinned = self.pinned;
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
        match self.inner.stopped().await {
            Ok(_) => Ok(()),
            Err(StoppedError::ConnectionLost(e)) => Err(map_conn(&e)),
            Err(e) => Err(TransportError::new(
                TransportErrorKind::Other,
                format!("finish: {e}"),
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
        ConnectionError::ApplicationClosed(_)
        | ConnectionError::ConnectionClosed(_)
        | ConnectionError::LocallyClosed => K::Closed,
        ConnectionError::Reset => K::Reset,
        ConnectionError::TimedOut => K::TimedOut,
        _ => K::Other,
    };
    TransportError::new(kind, format!("connection: {e}"))
}

fn map_write(e: &WriteError) -> TransportError {
    use TransportErrorKind as K;
    match e {
        WriteError::Stopped(_) => TransportError::new(K::Reset, "stream stopped by peer"),
        WriteError::ConnectionLost(c) => map_conn(c),
        WriteError::ClosedStream => TransportError::new(K::Closed, "stream closed"),
        _ => TransportError::new(K::Other, format!("write: {e}")),
    }
}

fn map_read(e: &ReadError) -> TransportError {
    use TransportErrorKind as K;
    match e {
        ReadError::Reset(_) => TransportError::new(K::Reset, "stream reset by peer"),
        ReadError::ConnectionLost(c) => map_conn(c),
        ReadError::ClosedStream => TransportError::new(K::Closed, "stream closed"),
        _ => TransportError::new(K::Other, format!("read: {e}")),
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
