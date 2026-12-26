//! 열린 세션 등록부 — 제공 측이 지금 누구에게 무엇을 열어 두고 있는지.
//!
//! 터널 흐름이 세션을 열 때 등록하고, 받은 표(guard)를 버리면 지워진다 — 어떤 길로 끝나든(정상 종료 ·
//! 오류 · 회수 · 작업 취소) 빠짐없이 지워진다. 제어 통로의 `status`가 이것을 읽는다.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use nlink_core::id::PeerId;
use nlink_core::service::Service;
use nlink_core::wire::Kind;

/// 열린 세션 하나의 모습.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpenSession {
    /// 상대 기기.
    pub peer: PeerId,
    /// 서비스.
    pub service: Service,
    /// TCP 스트림인가 UDP 흐름인가.
    pub kind: Kind,
    /// 열린 뒤 지난 시간.
    pub age: Duration,
    /// UDP 세션이 마지막으로 보낸 결과(`true` = 나갔다 · `false` = 직접 경로 보호에 막혔다 · `None` = 아직 없음).
    pub udp_sending: Option<bool>,
}

#[derive(Debug)]
struct Entry {
    peer: PeerId,
    service: Service,
    kind: Kind,
    since: Instant,
    udp_sending: Option<bool>,
}

#[derive(Debug, Default)]
struct Inner {
    next: u64,
    open: BTreeMap<u64, Entry>,
}

/// 열린 세션 등록부.
#[derive(Debug, Default)]
pub struct Sessions {
    inner: Mutex<Inner>,
}

/// 등록한 세션의 표 — 버리면 등록부에서 지워진다.
#[derive(Debug)]
pub struct SessionGuard {
    sessions: Arc<Sessions>,
    key: u64,
}

impl Sessions {
    /// 세션 하나를 등록한다. 돌려준 표를 세션이 사는 동안 들고 있는다.
    pub fn open(self: &Arc<Self>, peer: PeerId, service: Service, kind: Kind) -> SessionGuard {
        crate::activity::bump(0);
        let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        let key = inner.next;
        inner.next += 1;
        inner.open.insert(
            key,
            Entry {
                peer,
                service,
                kind,
                since: Instant::now(),
                udp_sending: None,
            },
        );
        SessionGuard {
            sessions: Arc::clone(self),
            key,
        }
    }

    /// 지금 열린 세션(열린 순서).
    pub fn snapshot(&self) -> Vec<OpenSession> {
        let inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        inner
            .open
            .values()
            .map(|e| OpenSession {
                peer: e.peer,
                service: e.service,
                kind: e.kind,
                age: e.since.elapsed(),
                udp_sending: e.udp_sending,
            })
            .collect()
    }
}

impl SessionGuard {
    /// 이 세션의 UDP가 나가고 있는지 · 막혔는지를 적는다(바뀔 때만 불린다).
    pub fn set_udp_sending(&self, sending: bool) {
        let mut inner = self
            .sessions
            .inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(entry) = inner.open.get_mut(&self.key) {
            entry.udp_sending = Some(sending);
        }
    }
}

impl Drop for SessionGuard {
    fn drop(&mut self) {
        crate::activity::bump(0);
        self.sessions
            .inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .open
            .remove(&self.key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_remembers_its_last_udp_result() {
        let sessions = Arc::new(Sessions::default());
        let peer = PeerId::from_bytes([7; 32]);
        let a = sessions.open(peer, Service::Rdp, Kind::Datagram);
        let _b = sessions.open(peer, Service::Rdp, Kind::Datagram);
        let states = || {
            sessions
                .snapshot()
                .iter()
                .map(|s| s.udp_sending)
                .collect::<Vec<_>>()
        };
        assert_eq!(states(), [None, None]);
        a.set_udp_sending(true);
        assert_eq!(states(), [Some(true), None], "only its own session");
        a.set_udp_sending(false);
        assert_eq!(states(), [Some(false), None]);
    }

    #[test]
    fn sessions_are_listed_while_their_guard_lives() {
        let sessions = Arc::new(Sessions::default());
        let peer = PeerId::from_bytes([4; 32]);
        assert!(sessions.snapshot().is_empty());
        let a = sessions.open(peer, Service::Rdp, Kind::Stream);
        let b = sessions.open(peer, Service::Rdp, Kind::Datagram);
        let seen: Vec<_> = sessions.snapshot().iter().map(|s| s.kind).collect();
        assert_eq!(seen, [Kind::Stream, Kind::Datagram]);
        drop(a);
        let seen = sessions.snapshot();
        assert_eq!(seen.len(), 1);
        assert_eq!(
            (seen[0].peer, seen[0].service, seen[0].kind),
            (peer, Service::Rdp, Kind::Datagram)
        );
        drop(b);
        assert!(sessions.snapshot().is_empty());
    }
}
