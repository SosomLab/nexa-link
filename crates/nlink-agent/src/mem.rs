//! 메모리 전송 — 전송 포트의 시험용 가짜 구현(프로세스 안 · 네트워크 없음).
//!
//! 진짜 전송 없이 중계기와 터널 흐름을 시험하려고 둔다. 경로 상태를 시험이 직접 바꿀 수 있고,
//! 직접 경로가 아닐 때 흘러간 바이트를 센다 — direct-only가 지켜지는지 확인하는 데 쓴다.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use nlink_core::id::PeerId;
use nlink_core::policy::PathState;
use nlink_core::transport::{
    Connection, DatagramError, PeerAddr, RecvStream, SendStream, Transport, TransportError,
    TransportErrorKind, TransportResult,
};
use tokio::sync::{mpsc, watch};

/// 스트림 한 방향에 쌓아 둘 수 있는 조각 수(넘으면 쓰는 쪽이 기다린다).
const STREAM_QUEUE: usize = 8;
/// 방향마다 쌓아 둘 수 있는 데이터그램 수(넘으면 오래된 것부터 버린다).
const DATAGRAM_QUEUE: usize = 32;
/// 데이터그램 하나의 최대 크기.
pub const MEM_MAX_DATAGRAM: usize = 1200;
/// 받지 않은 연결 · 스트림의 대기열 길이.
const ACCEPT_QUEUE: usize = 16;

fn err(kind: TransportErrorKind, detail: &str) -> TransportError {
    TransportError::new(kind, detail)
}

#[derive(Debug)]
enum Frame {
    Data(Vec<u8>),
    Fin,
}

/// 한 방향의 데이터그램 대기열 — 짧고, 넘치면 오래된 것부터 버린다.
#[derive(Debug, Default)]
struct DatagramQueue {
    items: Mutex<std::collections::VecDeque<Vec<u8>>>,
    ready: tokio::sync::Notify,
    dropped: AtomicU64,
}

impl DatagramQueue {
    fn push(&self, data: Vec<u8>) {
        let mut items = self.items.lock().unwrap_or_else(PoisonError::into_inner);
        if items.len() == DATAGRAM_QUEUE {
            items.pop_front();
            self.dropped.fetch_add(1, Ordering::Relaxed);
        }
        items.push_back(data);
        drop(items);
        self.ready.notify_one();
    }

    fn pop(&self) -> Option<Vec<u8>> {
        self.items
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pop_front()
    }
}

/// 연결 양 끝이 함께 보는 상태.
#[derive(Debug)]
struct Link {
    path: watch::Sender<PathState>,
    closed: watch::Sender<bool>,
    /// 닫는 사유가 "직접 경로 없음"이었는가.
    no_direct: AtomicBool,
    off_direct: AtomicU64,
    /// [0] = 연결을 건 쪽 → 받은 쪽 · [1] = 그 반대.
    datagrams: [DatagramQueue; 2],
}

impl Link {
    /// 닫힌 연결에서 돌려줄 오류 — 닫는 사유가 "직접 경로 없음"이었으면 그 종류로(실제 전송과 같게).
    /// 시험용이라 닫은 쪽 자신도 같은 종류를 본다(실제 전송은 닫은 쪽에 `Closed`를 준다).
    fn closed_err(&self) -> TransportError {
        if self.no_direct.load(Ordering::Relaxed) {
            err(TransportErrorKind::ClosedNoDirectPath, "connection closed")
        } else {
            err(TransportErrorKind::Closed, "connection closed")
        }
    }

    /// 직접 경로가 될 때까지 기다린다. 연결이 닫히면 오류.
    async fn wait_direct(&self) -> TransportResult<()> {
        let mut path = self.path.subscribe();
        let mut closed = self.closed.subscribe();
        loop {
            if *closed.borrow_and_update() {
                return Err(self.closed_err());
            }
            if *path.borrow_and_update() == PathState::Direct {
                return Ok(());
            }
            let gone = tokio::select! {
                r = path.changed() => r.is_err(),
                r = closed.changed() => r.is_err(),
            };
            if gone {
                return Err(err(TransportErrorKind::Closed, "connection dropped"));
            }
        }
    }
}

type Peers = HashMap<PeerId, mpsc::Sender<MemConn>>;

/// 끝점들이 서로를 찾는 자리.
#[derive(Clone, Debug)]
pub struct MemHub {
    peers: Arc<Mutex<Peers>>,
    initial: PathState,
    /// 일회용 끝점([`Transport::ephemeral`])이 거는 연결의 처음 경로 상태 — 되걸기가 여는 길을 흉내 낸다.
    dial_back: PathState,
    /// 일회용 끝점의 ID를 만드는 번호.
    ephemeral_seq: Arc<AtomicU64>,
}

impl Default for MemHub {
    fn default() -> Self {
        Self::new()
    }
}

impl MemHub {
    /// 새 연결이 직접 경로로 시작하는 허브.
    pub fn new() -> Self {
        Self::with_path(PathState::Direct)
    }

    /// 새 연결이 `initial` 경로 상태로 시작하는 허브.
    pub fn with_path(initial: PathState) -> Self {
        Self {
            peers: Arc::new(Mutex::new(HashMap::new())),
            initial,
            dial_back: initial,
            ephemeral_seq: Arc::default(),
        }
    }

    /// 일회용 끝점이 거는 연결(되걸기)은 `state` 경로로 시작하게 한다 — "거는 방향을 뒤집으면 직접 경로가
    /// 열리는 망"을 흉내 낸다.
    pub fn dial_back_path(mut self, state: PathState) -> Self {
        self.dial_back = state;
        self
    }

    /// 이 허브에 끝점을 하나 만든다. 같은 ID로 다시 만들면 앞의 것은 더 받지 못한다.
    pub fn endpoint(&self, id: PeerId) -> MemTransport {
        let (tx, rx) = mpsc::channel(ACCEPT_QUEUE);
        self.lock().insert(id, tx);
        MemTransport {
            id,
            hub: self.clone(),
            incoming: tokio::sync::Mutex::new(rx),
            initial: self.initial,
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Peers> {
        self.peers.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// 메모리 끝점.
#[derive(Debug)]
pub struct MemTransport {
    id: PeerId,
    hub: MemHub,
    incoming: tokio::sync::Mutex<mpsc::Receiver<MemConn>>,
    /// 이 끝점이 거는 연결의 처음 경로 상태.
    initial: PathState,
}

impl Transport for MemTransport {
    type Conn = MemConn;

    fn local_id(&self) -> PeerId {
        self.id
    }

    fn local_addr(&self) -> PeerAddr {
        PeerAddr::new(self.id)
    }

    async fn connect(&self, peer: &PeerAddr) -> TransportResult<MemConn> {
        let tx = self.hub.lock().get(&peer.id).cloned();
        let tx = tx.ok_or_else(|| err(TransportErrorKind::Unreachable, "no such peer"))?;
        let link = Arc::new(Link {
            path: watch::channel(self.initial).0,
            closed: watch::channel(false).0,
            no_direct: AtomicBool::new(false),
            off_direct: AtomicU64::new(0),
            datagrams: [DatagramQueue::default(), DatagramQueue::default()],
        });
        let (to_them, from_me) = mpsc::channel(ACCEPT_QUEUE);
        let (to_me, from_them) = mpsc::channel(ACCEPT_QUEUE);
        let mine = MemConn {
            dialer: true,
            peer: peer.id,
            link: Arc::clone(&link),
            out: to_them,
            inc: tokio::sync::Mutex::new(from_them),
        };
        let theirs = MemConn {
            dialer: false,
            peer: self.id,
            link,
            out: to_me,
            inc: tokio::sync::Mutex::new(from_me),
        };
        tx.send(theirs)
            .await
            .map_err(|_| err(TransportErrorKind::Unreachable, "peer endpoint closed"))?;
        Ok(mine)
    }

    async fn accept(&self) -> TransportResult<MemConn> {
        let mut rx = self.incoming.lock().await;
        rx.recv()
            .await
            .ok_or_else(|| err(TransportErrorKind::Closed, "endpoint closed"))
    }

    async fn close(&self) {
        self.hub.lock().remove(&self.id);
        self.incoming.lock().await.close();
    }

    async fn ephemeral(&self) -> TransportResult<Self> {
        // 시험용 일회용 ID: 0xEE로 시작하고 뒤에 번호를 싣는다(실제 키와 겹치지 않으면 된다).
        let n = self.hub.ephemeral_seq.fetch_add(1, Ordering::Relaxed);
        let mut id = [0xEE; 32];
        id[24..].copy_from_slice(&n.to_be_bytes());
        let mut made = self.hub.endpoint(PeerId::from_bytes(id));
        made.initial = self.hub.dial_back;
        Ok(made)
    }
}

/// 메모리 연결의 한쪽 끝.
#[derive(Debug)]
pub struct MemConn {
    /// 연결을 건 쪽인지(데이터그램 대기열의 방향을 정한다).
    dialer: bool,
    peer: PeerId,
    link: Arc<Link>,
    out: mpsc::Sender<(MemSend, MemRecv)>,
    inc: tokio::sync::Mutex<mpsc::Receiver<(MemSend, MemRecv)>>,
}

impl MemConn {
    /// (시험용) 경로 상태를 바꾼다. 양 끝이 함께 본다.
    pub fn set_path(&self, state: PathState) {
        self.link.path.send_replace(state);
    }

    /// (시험용) 직접 경로가 아닐 때 흘러간 바이트 수 — direct-only에서는 0이어야 한다.
    pub fn off_direct_bytes(&self) -> u64 {
        self.link.off_direct.load(Ordering::Relaxed)
    }

    /// (시험용) 대기열이 넘쳐 버려진 데이터그램 수(이 끝이 보낸 방향).
    pub fn dropped_datagrams(&self) -> u64 {
        self.outbox().dropped.load(Ordering::Relaxed)
    }

    fn outbox(&self) -> &DatagramQueue {
        &self.link.datagrams[usize::from(!self.dialer)]
    }

    fn inbox(&self) -> &DatagramQueue {
        &self.link.datagrams[usize::from(self.dialer)]
    }

    fn is_closed(&self) -> bool {
        *self.link.closed.borrow()
    }
}

impl Connection for MemConn {
    type Send = MemSend;
    type Recv = MemRecv;

    fn peer(&self) -> PeerId {
        self.peer
    }

    fn path_state(&self) -> PathState {
        *self.link.path.borrow()
    }

    async fn path_changed(&self, seen: PathState) -> TransportResult<PathState> {
        let mut path = self.link.path.subscribe();
        let mut closed = self.link.closed.subscribe();
        loop {
            if *closed.borrow_and_update() {
                return Err(self.link.closed_err());
            }
            let now = *path.borrow_and_update();
            if now != seen {
                return Ok(now);
            }
            let gone = tokio::select! {
                r = path.changed() => r.is_err(),
                r = closed.changed() => r.is_err(),
            };
            if gone {
                return Err(err(TransportErrorKind::Closed, "connection dropped"));
            }
        }
    }

    async fn open_stream(&self) -> TransportResult<(MemSend, MemRecv)> {
        if self.is_closed() {
            return Err(self.link.closed_err());
        }
        let (near_tx, far_rx) = mpsc::channel(STREAM_QUEUE);
        let (far_tx, near_rx) = mpsc::channel(STREAM_QUEUE);
        let near = (MemSend::new(near_tx, &self.link), MemRecv::new(near_rx));
        let far = (MemSend::new(far_tx, &self.link), MemRecv::new(far_rx));
        self.out
            .send(far)
            .await
            .map_err(|_| err(TransportErrorKind::Closed, "peer gone"))?;
        Ok(near)
    }

    async fn accept_stream(&self) -> TransportResult<(MemSend, MemRecv)> {
        let mut closed = self.link.closed.subscribe();
        let mut inc = self.inc.lock().await;
        loop {
            if *closed.borrow_and_update() {
                return Err(self.link.closed_err());
            }
            tokio::select! {
                got = inc.recv() => {
                    return got.ok_or_else(|| err(TransportErrorKind::Closed, "peer gone"));
                }
                r = closed.changed() => {
                    if r.is_err() {
                        return Err(err(TransportErrorKind::Closed, "connection dropped"));
                    }
                }
            }
        }
    }

    fn max_datagram_size(&self) -> Option<usize> {
        Some(MEM_MAX_DATAGRAM)
    }

    fn send_datagram(&self, data: &[u8], direct_only: bool) -> Result<(), DatagramError> {
        if self.is_closed() {
            return Err(DatagramError::Closed);
        }
        if data.len() > MEM_MAX_DATAGRAM {
            return Err(DatagramError::TooLarge);
        }
        if *self.link.path.borrow() != PathState::Direct {
            if direct_only {
                return Err(DatagramError::NoDirectPath);
            }
            self.link
                .off_direct
                .fetch_add(data.len() as u64, Ordering::Relaxed);
        }
        self.outbox().push(data.to_vec());
        Ok(())
    }

    async fn recv_datagram(&self) -> TransportResult<Vec<u8>> {
        let mut closed = self.link.closed.subscribe();
        loop {
            if let Some(data) = self.inbox().pop() {
                return Ok(data);
            }
            if *closed.borrow_and_update() {
                return Err(self.link.closed_err());
            }
            tokio::select! {
                () = self.inbox().ready.notified() => {}
                r = closed.changed() => {
                    if r.is_err() {
                        return Err(err(TransportErrorKind::Closed, "connection dropped"));
                    }
                }
            }
        }
    }

    fn close(&self, reason: &str) {
        // 실제 전송처럼 처음 닫는 사유만 남는다.
        if !self.is_closed() && reason == nlink_core::transport::CLOSE_NO_DIRECT_PATH {
            self.link.no_direct.store(true, Ordering::Relaxed);
        }
        self.link.closed.send_replace(true);
    }
}

/// 메모리 스트림의 보내는 쪽.
#[derive(Debug)]
pub struct MemSend {
    tx: Option<mpsc::Sender<Frame>>,
    link: Arc<Link>,
    direct_only: bool,
}

impl MemSend {
    fn new(tx: mpsc::Sender<Frame>, link: &Arc<Link>) -> Self {
        Self {
            tx: Some(tx),
            link: Arc::clone(link),
            direct_only: false,
        }
    }
}

impl SendStream for MemSend {
    fn restrict_to_direct(&mut self) -> TransportResult<()> {
        self.direct_only = true;
        Ok(())
    }

    async fn write_all(&mut self, buf: &[u8]) -> TransportResult<()> {
        if buf.is_empty() {
            return Ok(());
        }
        if *self.link.closed.borrow() {
            return Err(self.link.closed_err());
        }
        if self.direct_only {
            self.link.wait_direct().await?;
        } else if *self.link.path.borrow() != PathState::Direct {
            self.link
                .off_direct
                .fetch_add(buf.len() as u64, Ordering::Relaxed);
        }
        let tx = self
            .tx
            .as_ref()
            .ok_or_else(|| err(TransportErrorKind::Closed, "stream finished"))?;
        tx.send(Frame::Data(buf.to_vec()))
            .await
            .map_err(|_| err(TransportErrorKind::Reset, "stopped by peer"))
    }

    async fn finish(&mut self) -> TransportResult<()> {
        match self.tx.take() {
            Some(tx) => tx
                .send(Frame::Fin)
                .await
                .map_err(|_| err(TransportErrorKind::Reset, "stopped by peer")),
            None => Ok(()),
        }
    }

    fn reset(&mut self) {
        // Fin 없이 닫히면 받는 쪽은 Reset으로 본다.
        self.tx = None;
    }
}

/// 메모리 스트림의 받는 쪽.
#[derive(Debug)]
pub struct MemRecv {
    rx: mpsc::Receiver<Frame>,
    left: Vec<u8>,
    pos: usize,
    fin: bool,
}

impl MemRecv {
    fn new(rx: mpsc::Receiver<Frame>) -> Self {
        Self {
            rx,
            left: Vec::new(),
            pos: 0,
            fin: false,
        }
    }
}

impl RecvStream for MemRecv {
    async fn read(&mut self, buf: &mut [u8]) -> TransportResult<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        while self.pos == self.left.len() {
            if self.fin {
                return Ok(0);
            }
            match self.rx.recv().await {
                Some(Frame::Data(data)) => {
                    self.left = data;
                    self.pos = 0;
                }
                Some(Frame::Fin) => self.fin = true,
                None => return Err(err(TransportErrorKind::Reset, "reset by peer")),
            }
        }
        let n = buf.len().min(self.left.len() - self.pos);
        buf[..n].copy_from_slice(&self.left[self.pos..self.pos + n]);
        self.pos += n;
        Ok(n)
    }

    fn stop(&mut self) {
        self.rx.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    async fn pair(hub: &MemHub) -> (MemConn, MemConn) {
        let a = hub.endpoint(PeerId::from_bytes([1; 32]));
        let b = hub.endpoint(PeerId::from_bytes([2; 32]));
        let ca = a
            .connect(&PeerAddr::new(b.local_id()))
            .await
            .expect("connect");
        let cb = b.accept().await.expect("accept");
        assert_eq!(ca.peer(), b.local_id());
        assert_eq!(cb.peer(), a.local_id());
        (ca, cb)
    }

    #[tokio::test]
    async fn unknown_peer_is_unreachable() {
        let hub = MemHub::new();
        let a = hub.endpoint(PeerId::from_bytes([1; 32]));
        let got = a
            .connect(&PeerAddr::new(PeerId::from_bytes([9; 32])))
            .await
            .map_err(|e| e.kind);
        assert_eq!(got.err(), Some(TransportErrorKind::Unreachable));
    }

    #[tokio::test]
    async fn restricted_stream_waits_for_direct_path() {
        let hub = MemHub::with_path(PathState::RelayOnly);
        let (ca, cb) = pair(&hub).await;
        let (mut send, _recv) = ca.open_stream().await.expect("open");
        let (_far_send, mut far_recv) = cb.accept_stream().await.expect("accept");
        send.restrict_to_direct().expect("restrict");

        let writer = tokio::spawn(async move {
            send.write_all(b"only direct").await.expect("write");
            send
        });
        // 릴레이뿐인 동안은 아무것도 흐르지 않는다.
        let mut buf = [0u8; 16];
        let waited = tokio::time::timeout(Duration::from_millis(50), far_recv.read(&mut buf)).await;
        assert!(waited.is_err(), "data must not flow while relay-only");
        assert_eq!(cb.off_direct_bytes(), 0);

        let watcher = tokio::spawn(async move {
            let now = ca.path_changed(PathState::RelayOnly).await;
            (ca, now.map_err(|e| e.kind))
        });
        cb.set_path(PathState::Direct);
        let n = far_recv.read(&mut buf).await.expect("read");
        assert_eq!(&buf[..n], b"only direct");
        let (ca, now) = watcher.await.expect("watcher");
        assert_eq!(now, Ok(PathState::Direct));
        assert_eq!(ca.off_direct_bytes(), 0);
        drop(writer.await.expect("writer"));
    }

    #[tokio::test]
    async fn unrestricted_stream_counts_off_direct_bytes() {
        let hub = MemHub::with_path(PathState::RelayOnly);
        let (ca, cb) = pair(&hub).await;
        let (mut send, _recv) = ca.open_stream().await.expect("open");
        let (_s, mut far_recv) = cb.accept_stream().await.expect("accept");
        send.write_all(b"12345").await.expect("write");
        let mut buf = [0u8; 8];
        assert_eq!(far_recv.read(&mut buf).await.expect("read"), 5);
        assert_eq!(ca.off_direct_bytes(), 5);
    }

    #[tokio::test]
    async fn close_wakes_waiters() {
        let hub = MemHub::with_path(PathState::None);
        let (ca, cb) = pair(&hub).await;
        let waiter =
            tokio::spawn(async move { cb.accept_stream().await.map(|_| ()).map_err(|e| e.kind) });
        tokio::task::yield_now().await;
        ca.close("test");
        assert_eq!(waiter.await.expect("join"), Err(TransportErrorKind::Closed));
        assert_eq!(
            ca.path_changed(PathState::None).await.map_err(|e| e.kind),
            Err(TransportErrorKind::Closed)
        );
        assert_eq!(
            ca.open_stream().await.map(|_| ()).map_err(|e| e.kind),
            Err(TransportErrorKind::Closed)
        );
    }

    #[tokio::test]
    async fn stop_makes_writer_fail() {
        let hub = MemHub::new();
        let (ca, cb) = pair(&hub).await;
        let (mut send, _recv) = ca.open_stream().await.expect("open");
        let (_s, mut far_recv) = cb.accept_stream().await.expect("accept");
        far_recv.stop();
        assert_eq!(
            send.write_all(b"x").await.map_err(|e| e.kind),
            Err(TransportErrorKind::Reset)
        );
    }

    #[tokio::test]
    async fn datagrams_go_both_ways_and_drop_oldest_when_full() {
        let hub = MemHub::new();
        let (ca, cb) = pair(&hub).await;
        ca.send_datagram(b"to b", true).expect("send");
        cb.send_datagram(b"to a", true).expect("send");
        assert_eq!(cb.recv_datagram().await.expect("recv"), b"to b");
        assert_eq!(ca.recv_datagram().await.expect("recv"), b"to a");
        // 받는 쪽이 읽지 않으면 대기열은 짧게 유지되고 오래된 것이 버려진다.
        for i in 0..(DATAGRAM_QUEUE as u8 + 5) {
            ca.send_datagram(&[i], true).expect("send");
        }
        assert_eq!(ca.dropped_datagrams(), 5);
        assert_eq!(
            cb.recv_datagram().await.expect("recv"),
            [5],
            "oldest five are gone, newest are kept"
        );
        assert_eq!(
            ca.send_datagram(&[0; MEM_MAX_DATAGRAM + 1], true),
            Err(DatagramError::TooLarge)
        );
    }

    #[tokio::test]
    async fn direct_only_datagrams_are_dropped_off_the_direct_path() {
        let hub = MemHub::with_path(PathState::RelayOnly);
        let (ca, cb) = pair(&hub).await;
        assert_eq!(
            ca.send_datagram(b"x", true),
            Err(DatagramError::NoDirectPath)
        );
        assert_eq!(ca.off_direct_bytes(), 0);
        ca.send_datagram(b"yy", false).expect("unrestricted send");
        assert_eq!(ca.off_direct_bytes(), 2);
        assert_eq!(cb.recv_datagram().await.expect("recv"), b"yy");
        ca.close("bye");
        assert_eq!(
            cb.recv_datagram().await.map_err(|e| e.kind),
            Err(TransportErrorKind::Closed)
        );
        assert_eq!(ca.send_datagram(b"x", false), Err(DatagramError::Closed));
    }
}
