//! 전송 포트 — 기기 사이의 연결을 만드는 외부 기술이 맞춰야 하는 모양.
//!
//! core와 중계기는 이 trait만 안다. 어느 전송 기술인지, 어느 비동기 런타임인지는 모른다
//! (런타임 · 외부 크레이트의 타입이 이 시그니처에 나오면 안 된다 — docs/15 §2 3).
//! 구현은 wrapper 층의 어댑터 크레이트가 한다.

use core::fmt;
use core::future::Future;
use std::net::SocketAddr;

use crate::id::PeerId;
use crate::policy::PathState;

/// 상대에게 닿는 법 — 기기 ID와 길 힌트.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeerAddr {
    /// 상대 기기 ID. 연결은 이 ID의 개인키를 가진 상대와만 성립한다.
    pub id: PeerId,
    /// 상대가 머무는 릴레이 주소(찾기 · 홀펀칭 조율용). 없으면 `direct`만으로 시도한다.
    pub relay: Option<String>,
    /// 이미 아는 직접 주소(같은 LAN · 시험 · 대역 외로 받은 주소).
    pub direct: Vec<SocketAddr>,
}

impl PeerAddr {
    /// 힌트 없이 ID만으로 만든다.
    pub fn new(id: PeerId) -> Self {
        Self {
            id,
            relay: None,
            direct: Vec::new(),
        }
    }
}

/// 직접 경로를 만들지 못해 연결을 닫을 때의 닫는 사유(프로토콜의 일부 — 받는 쪽이 이 글로 가른다).
/// 상대가 정하는 글이라 **판정에만** 쓴다 — 이 글을 새로 화면이나 기록에 옮기는 자리를 만들지 않는다
/// (전송 오류의 `detail`에는 전부터 닫는 사유가 걸러져 들어간다).
pub const CLOSE_NO_DIRECT_PATH: &str = "no direct path";

/// 전송 오류의 종류.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransportErrorKind {
    /// 상대나 내가 정상적으로 닫았다.
    Closed,
    /// 상대가 "직접 경로를 만들지 못했다"며 닫았다([`CLOSE_NO_DIRECT_PATH`]). 양쪽이 같은 시간만큼
    /// 기다리다 거의 동시에 포기하므로, 늦은 쪽은 자기 판정 대신 이 닫힘을 받는다 — 까닭을 잃지 않게 가른다.
    ClosedNoDirectPath,
    /// 상대가 흐름을 중단시켰다(reset · stop).
    Reset,
    /// 상대에게 닿지 못했다.
    Unreachable,
    /// 시간 안에 끝나지 않았다.
    TimedOut,
    /// 그 밖의 실패.
    Other,
}

/// 전송 오류. `detail`은 로그용 영어 글이다(주소 · 키 전문을 넣지 않는다).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransportError {
    /// 종류.
    pub kind: TransportErrorKind,
    /// 로그용 설명.
    pub detail: String,
}

impl TransportError {
    /// 종류와 설명으로 만든다.
    pub fn new(kind: TransportErrorKind, detail: impl Into<String>) -> Self {
        Self {
            kind,
            detail: detail.into(),
        }
    }
}

impl fmt::Display for TransportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "transport {:?}: {}", self.kind, self.detail)
    }
}

impl std::error::Error for TransportError {}

/// 데이터그램을 보내지 못한 까닭. 어느 경우든 그 데이터그램은 버려진다(재전송하지 않는다).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DatagramError {
    /// 이 연결은 데이터그램을 쓸 수 없다.
    Unsupported,
    /// 한 번에 실을 수 있는 크기를 넘는다.
    TooLarge,
    /// 직접 경로로만 보내라고 했는데 지금 직접 경로로 보낼 수 없다.
    NoDirectPath,
    /// 연결이 닫혔다.
    Closed,
}

/// 전송 결과.
pub type TransportResult<T> = Result<T, TransportError>;

/// 끝점 — 이 기기의 신원으로 연결을 걸고 받는다.
pub trait Transport: Send + Sync {
    /// 이 전송의 연결.
    type Conn: Connection;

    /// 이 기기의 ID.
    fn local_id(&self) -> PeerId;

    /// 내가 지금 닿을 수 있는 주소(상대에게 건넬 힌트).
    fn local_addr(&self) -> PeerAddr;

    /// 상대에게 연결한다. 상대 신원 확인(상호 인증)과 암호화는 전송이 책임진다.
    fn connect(&self, peer: &PeerAddr) -> impl Future<Output = TransportResult<Self::Conn>> + Send;

    /// 들어오는 연결을 하나 받는다. 끝점이 닫히면 `Closed`.
    fn accept(&self) -> impl Future<Output = TransportResult<Self::Conn>> + Send;

    /// 끝점을 닫는다(열린 연결도 함께).
    fn close(&self) -> impl Future<Output = ()> + Send;

    /// 같은 설정(릴레이 · 전송 조정)으로 **일회용 신원 · 새 소켓**의 끝점을 하나 더 만든다 — 되걸기용.
    ///
    /// 왜 새 소켓인가: 바깥 상대가 먼저 보낸 패킷이 닿은 공인 포트로는 그 상대에게 나가지 못하는 NAT가
    /// 있다(나갈 때 다른 공인 포트로 바뀐다). 상대가 한 번도 보낸 적 없는 새 포트로 이쪽이 먼저 걸면 열린다.
    /// 왜 일회용 신원인가: 같은 신원의 끝점을 둘 띄우면 릴레이 자리(신원 하나 = 자리 하나)를 서로 빼앗는다.
    /// 일회용 신원이 누구 것인지는 원래 연결(상호 인증된 통로)로 상대에게 알린다.
    /// 사용자가 고정한 묶을 주소의 포트와 바깥 주소는 물려받지 않는다(새 포트여야 한다 · 인터페이스 선택은 지킨다).
    /// 이 끝점을 닫으면 여기서 뽑은 일회용 끝점도 함께 닫힌다.
    fn ephemeral(&self) -> impl Future<Output = TransportResult<Self>> + Send
    where
        Self: Sized;
}

/// 두 기기 사이의 연결 하나. 그 안에 서로 막지 않는 스트림을 여러 개 연다.
pub trait Connection: Send + Sync {
    /// 보내는 쪽 반.
    type Send: SendStream;
    /// 받는 쪽 반.
    type Recv: RecvStream;

    /// 인증된 상대 기기 ID.
    fn peer(&self) -> PeerId;

    /// 지금 쓸 수 있는 경로.
    fn path_state(&self) -> PathState;

    /// 경로 상태가 `seen`과 달라질 때까지 기다렸다가 새 상태를 돌려준다. 연결이 닫히면 오류.
    fn path_changed(
        &self,
        seen: PathState,
    ) -> impl Future<Output = TransportResult<PathState>> + Send;

    /// 양방향 스트림을 연다.
    fn open_stream(&self)
        -> impl Future<Output = TransportResult<(Self::Send, Self::Recv)>> + Send;

    /// 상대가 연 양방향 스트림을 받는다.
    fn accept_stream(
        &self,
    ) -> impl Future<Output = TransportResult<(Self::Send, Self::Recv)>> + Send;

    /// 데이터그램 하나에 실을 수 있는 최대 바이트. 데이터그램을 쓸 수 없으면 `None`.
    /// 연결 중에 변한다(경로 MTU 탐색으로 커지고, 경로가 바뀌면 줄 수 있다) — 값을 붙잡아 두지 않는다.
    fn max_datagram_size(&self) -> Option<usize>;

    /// 데이터그램을 보낸다 — 기다리지 않는다. 재전송 · 순서 보장이 없고, 밀리면 **오래된 것부터** 버린다
    /// (낡은 화면 조각을 늦게 전하느니 새것을 보낸다 — DR-12).
    ///
    /// `direct_only`면 직접 경로로 보낼 수 있을 때만 보낸다. 릴레이로는 절대 넘기지 않고 `NoDirectPath`로 버린다.
    /// 전송이 데이터그램의 경로를 고를 수 없으면, 릴레이 경로가 열려 있는 동안은 직접 경로가 있어도 버릴 수 있다
    /// (덜 보내는 것은 허용 · 릴레이로 새는 것은 불허).
    fn send_datagram(&self, data: &[u8], direct_only: bool) -> Result<(), DatagramError>;

    /// 상대가 보낸 데이터그램을 하나 받는다. 연결이 닫히면 오류.
    fn recv_datagram(&self) -> impl Future<Output = TransportResult<Vec<u8>>> + Send;

    /// 연결을 닫는다.
    fn close(&self, reason: &str);
}

/// 스트림의 보내는 쪽.
pub trait SendStream: Send {
    /// 이 스트림의 데이터를 **직접 경로로만** 보내게 고정한다. 직접 경로가 없는 동안은 보내지 않고 막힌다
    /// (릴레이로 넘어가지 않는다). direct-only 정책의 실행 수단이다.
    fn restrict_to_direct(&mut self) -> TransportResult<()>;

    /// 직접 경로 고정을 지키며 기다린다 — **스스로는 끝나지 않는다**. 쓰고 있지 않은 동안(답을 기다리거나
    /// 로컬 쪽이 줄 것을 기다리는 동안) 다른 기다림과 함께 돌린다(select). 취소해도 된다.
    ///
    /// 왜 필요한가: 고정된 직접 경로가 닫히면 다른 직접 경로로 옮겨 묶어야 하는데, 그 일을 쓰기 때만 하면
    /// 이미 넘긴 바이트(아직 안 나간 것 · 잃어서 다시 보낼 것)가 다음 쓰기가 올 때까지 닫힌 경로에 묶여 있다.
    /// 경로를 고르지 않는 전송은 할 일이 없다(기본 구현 — 영원히 기다린다).
    fn keep_direct(&mut self) -> impl Future<Output = ()> + Send {
        core::future::pending()
    }

    /// 전부 쓴다. 받는 쪽이 느리면 여기서 기다린다(백프레셔).
    fn write_all(&mut self, buf: &[u8]) -> impl Future<Output = TransportResult<()>> + Send;

    /// 더 보낼 것이 없음을 알리고(반닫힘), 상대가 지금까지 보낸 것을 다 받을 때까지 기다린다.
    /// 이 호출이 `Ok`로 끝난 뒤에는 연결을 닫아도 보낸 바이트가 잘리지 않는다.
    fn finish(&mut self) -> impl Future<Output = TransportResult<()>> + Send;

    /// 흐름을 중단한다(오류 종료). 보내던 것은 버려진다.
    fn reset(&mut self);

    /// 같은 연결의 다른 스트림과의 전송 순서 등급을 바꾼다([`crate::class`]). 순서를 정할 수 없는
    /// 전송은 아무것도 하지 않는다(기본 구현) — 동작의 옳고 그름에는 영향이 없다.
    fn set_class(&mut self, _class: crate::class::StreamClass) {}
}

/// 스트림의 받는 쪽.
pub trait RecvStream: Send {
    /// 읽는다. `Ok(0)`은 상대가 `finish`했다는 뜻이다.
    fn read(&mut self, buf: &mut [u8]) -> impl Future<Output = TransportResult<usize>> + Send;

    /// 더 받지 않겠다고 알린다(상대의 쓰기가 `Reset`으로 끝난다).
    fn stop(&mut self);
}
