//! 릴레이 자리를 다른 프로그램에 내줬는가 — 릴레이가 알려 주는 신호를 받아 끝점마다 들고 있는다.
//!
//! 릴레이(iroh-relay 1.7.0 `server/clients.rs`)는 신원 하나에 자리 하나만 준다. 같은 신원이 또 붙으면 먼저 붙은
//! 접속을 쉬게 두고 그쪽에 `Status::SameEndpointIdConnected`를 보내며, 나중 것이 떠나 자리가 돌아오면
//! `Status::Healthy`를 보낸다. 쉬는 동안에도 연결은 붙어 있어 `RelayStatus::is_connected()`는 참이다 — 그런데
//! 상대는 이 기기를 릴레이로 찾지 못한다.
//!
//! iroh 1.7.0은 그 신호를 API로 내놓지 않고 로그(`tracing`)로만 남긴다
//! (`socket/transports/relay/actor.rs`의 `handle_relay_msg`). 그래서 그 두 줄만 받는 아주 작은 구독자를 둔다:
//!
//! - 받는 것 = 릴레이 일꾼의 span 셋(`relay-actor` · `active-relay` · `connected`)과 그 모듈의 INFO 이상 이벤트,
//!   그리고 끝점을 가리는 우리 span 하나. 나머지 콜사이트는 "관심 없음"으로 캐시돼 일을 더하지 않는다.
//! - 어느 끝점의 일인지는 span의 족보로 안다 — 끝점을 묶는 호출을 우리 span으로 감싸면 그 안에서 만들어지는
//!   릴레이 일꾼의 span이 그것을 부모로 삼는다(한 프로세스에 끝점이 여럿일 수 있다: 되걸기용 일회용 끝점).
//! - 다시 붙으면(`connected` span이 새로 생기면) 표시를 지운다 — 새로 붙은 쪽이 자리를 갖기 때문이다.
//!
//! 전역 구독자는 프로세스에 하나뿐이다. 다른 것이 먼저 걸려 있으면 우리 것은 걸리지 않고, 그때는 표시가
//! 켜지지 않을 뿐이다(전과 같은 동작 — 릴레이가 "connected"로 보인다).
//!
//! 글자를 맞추는 일이라 iroh를 올릴 때 깨질 수 있다 — `tests/relay.rs`의 같은 신원 시험이 지킨다.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};

use iroh_relay::protos::relay::Status;
use tokio::sync::watch;
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::subscriber::Interest;
use tracing::{Event, Level, Metadata, Subscriber};

/// 릴레이 일꾼이 사는 모듈(span · 이벤트의 target).
const RELAY_TARGET: &str = "iroh::socket::transports::relay";
/// 건강 신호를 찍는 모듈.
const ACTOR_TARGET: &str = "iroh::socket::transports::relay::actor";
/// 족보를 잇는 데 필요한 span들(이름). 그 밖의 span(`tx` · `dialing`)은 받지 않는다.
const RELAY_SPANS: [&str; 3] = ["relay-actor", "active-relay", "connected"];
/// 다시 붙을 때마다 새로 생기는 span.
const CONNECTED_SPAN: &str = "connected";
/// 끝점을 가리는 우리 span의 이름과 그 표 필드.
const ENDPOINT_SPAN: &str = "nlink-endpoint";
const TAG_FIELD: &str = "tag";
/// 우리 span의 target(이 모듈).
const OUR_TARGET: &str = module_path!();

/// 이 콜사이트를 받는가. 순수 — `(span인가, target, 이름, INFO 이상인가)`.
fn wanted(is_span: bool, target: &str, name: &str, info_or_above: bool) -> bool {
    if is_span {
        (target == OUR_TARGET && name == ENDPOINT_SPAN)
            || (target.starts_with(RELAY_TARGET) && RELAY_SPANS.contains(&name))
    } else {
        target == ACTOR_TARGET && info_or_above
    }
}

/// 이벤트의 글이 뜻하는 것 — `Some(true)` = 자리를 내줬다 · `Some(false)` = 자리가 돌아왔다 · `None` = 다른 글.
fn meaning(message: &str) -> Option<bool> {
    static WORDS: OnceLock<(String, String)> = OnceLock::new();
    // iroh의 두 줄(`warn!("Relay server reports problem: {status}")` · `info!("Relay server reports: {status}")`)에
    // 릴레이 crate가 내는 글을 그대로 끼운다 — 상태의 글을 여기에 베껴 적지 않는다.
    let (lost, back) = WORDS.get_or_init(|| {
        (
            format!(
                "Relay server reports problem: {}",
                Status::SameEndpointIdConnected
            ),
            format!("Relay server reports: {}", Status::Healthy),
        )
    });
    if message == lost {
        Some(true)
    } else if message == back {
        Some(false)
    } else {
        None
    }
}

#[derive(Default)]
struct State {
    /// span → (끝점 표, 참조 수). 표 0 = 어느 끝점의 것도 아니다.
    spans: HashMap<u64, (u64, usize)>,
    /// 끝점 표 → 그 끝점의 "자리를 내줬다" 값.
    seats: HashMap<u64, Weak<watch::Sender<bool>>>,
}

fn state() -> &'static Mutex<State> {
    static STATE: OnceLock<Mutex<State>> = OnceLock::new();
    STATE.get_or_init(Mutex::default)
}

fn with_state<T>(f: impl FnOnce(&mut State) -> T) -> T {
    f(&mut state().lock().unwrap_or_else(PoisonError::into_inner))
}

thread_local! {
    /// 이 스레드가 지금 들어가 있는 span들(받는 것만).
    static ENTERED: RefCell<Vec<u64>> = const { RefCell::new(Vec::new()) };
}

fn current() -> Option<u64> {
    ENTERED.with(|s| s.borrow().last().copied())
}

fn set_lost(tag: u64, lost: bool) {
    if tag == 0 {
        return;
    }
    let seat = with_state(|s| s.seats.get(&tag).and_then(Weak::upgrade));
    if let Some(seat) = seat {
        seat.send_if_modified(|now| std::mem::replace(now, lost) != lost);
    }
}

struct TagVisitor(u64);

impl Visit for TagVisitor {
    fn record_u64(&mut self, field: &Field, value: u64) {
        if field.name() == TAG_FIELD {
            self.0 = value;
        }
    }
    fn record_debug(&mut self, _: &Field, _: &dyn std::fmt::Debug) {}
}

struct MessageVisitor(String);

impl Visit for MessageVisitor {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            use std::fmt::Write;
            let _ = write!(self.0, "{value:?}");
        }
    }
}

struct Watcher {
    next: AtomicU64,
}

impl Watcher {
    fn wants(meta: &Metadata<'_>) -> bool {
        wanted(
            meta.is_span(),
            meta.target(),
            meta.name(),
            *meta.level() <= Level::INFO,
        )
    }
}

impl Subscriber for Watcher {
    fn register_callsite(&self, meta: &'static Metadata<'static>) -> Interest {
        if Self::wants(meta) {
            Interest::always()
        } else {
            Interest::never()
        }
    }

    fn enabled(&self, meta: &Metadata<'_>) -> bool {
        Self::wants(meta)
    }

    fn max_level_hint(&self) -> Option<tracing::level_filters::LevelFilter> {
        Some(tracing::level_filters::LevelFilter::INFO)
    }

    fn new_span(&self, attrs: &Attributes<'_>) -> Id {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let meta = attrs.metadata();
        let tag = if meta.name() == ENDPOINT_SPAN {
            let mut visitor = TagVisitor(0);
            attrs.record(&mut visitor);
            visitor.0
        } else {
            let parent = attrs
                .parent()
                .map(Id::into_u64)
                .or_else(|| attrs.is_contextual().then(current).flatten());
            let tag = parent
                .and_then(|p| with_state(|s| s.spans.get(&p).map(|(tag, _)| *tag)))
                .unwrap_or(0);
            if meta.name() == CONNECTED_SPAN {
                // 새로 붙었다 — 새로 붙은 쪽이 자리를 갖는다.
                set_lost(tag, false);
            }
            tag
        };
        with_state(|s| s.spans.insert(id, (tag, 1)));
        Id::from_u64(id)
    }

    fn record(&self, _: &Id, _: &Record<'_>) {}

    fn record_follows_from(&self, _: &Id, _: &Id) {}

    fn event(&self, event: &Event<'_>) {
        let mut visitor = MessageVisitor(String::new());
        event.record(&mut visitor);
        let Some(lost) = meaning(&visitor.0) else {
            return;
        };
        let parent = event
            .parent()
            .map(Id::into_u64)
            .or_else(|| event.is_contextual().then(current).flatten());
        let tag = parent
            .and_then(|p| with_state(|s| s.spans.get(&p).map(|(tag, _)| *tag)))
            .unwrap_or(0);
        set_lost(tag, lost);
    }

    fn enter(&self, id: &Id) {
        ENTERED.with(|s| s.borrow_mut().push(id.into_u64()));
    }

    fn exit(&self, id: &Id) {
        let id = id.into_u64();
        ENTERED.with(|s| {
            let mut stack = s.borrow_mut();
            if let Some(at) = stack.iter().rposition(|entered| *entered == id) {
                stack.remove(at);
            }
        });
    }

    fn clone_span(&self, id: &Id) -> Id {
        with_state(|s| {
            if let Some((_, refs)) = s.spans.get_mut(&id.into_u64()) {
                *refs += 1;
            }
        });
        id.clone()
    }

    fn try_close(&self, id: Id) -> bool {
        with_state(|s| {
            let key = id.into_u64();
            match s.spans.get_mut(&key) {
                Some((_, refs)) if *refs > 1 => {
                    *refs -= 1;
                    false
                }
                Some(_) => {
                    s.spans.remove(&key);
                    true
                }
                None => false,
            }
        })
    }
}

/// 구독자를 한 번만 건다. 다른 구독자가 이미 걸려 있으면 그대로 둔다(그때는 표시가 켜지지 않는다).
fn install() {
    static ONCE: OnceLock<()> = OnceLock::new();
    ONCE.get_or_init(|| {
        let _ = tracing::subscriber::set_global_default(Watcher {
            next: AtomicU64::new(1),
        });
    });
}

/// 끝점 하나의 릴레이 자리.
pub(crate) struct Seat {
    tag: u64,
    lost: Arc<watch::Sender<bool>>,
}

impl std::fmt::Debug for Seat {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Seat")
            .field("tag", &self.tag)
            .field("lost", &self.is_lost())
            .finish()
    }
}

impl Seat {
    pub(crate) fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        install();
        let tag = NEXT.fetch_add(1, Ordering::Relaxed);
        let lost = Arc::new(watch::Sender::new(false));
        with_state(|s| s.seats.insert(tag, Arc::downgrade(&lost)));
        Self { tag, lost }
    }

    /// 끝점을 묶는 호출을 감쌀 span — 그 안에서 생기는 릴레이 일꾼이 이 끝점의 것으로 가려진다.
    pub(crate) fn span(&self) -> tracing::Span {
        tracing::info_span!("nlink-endpoint", tag = self.tag)
    }

    /// 지금 자리를 내준 상태인가.
    pub(crate) fn is_lost(&self) -> bool {
        *self.lost.borrow()
    }

    /// 바뀌는 것을 지켜본다.
    pub(crate) fn watch(&self) -> watch::Receiver<bool> {
        self.lost.subscribe()
    }
}

impl Drop for Seat {
    fn drop(&mut self) {
        with_state(|s| s.seats.remove(&self.tag));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 받는 콜사이트 — span은 우리 것과 릴레이 일꾼의 셋만, 이벤트는 그 모듈의 INFO 이상만(MC/DC).
    #[test]
    fn only_the_relay_workers_spans_and_notices_are_taken() {
        let ours = OUR_TARGET;
        assert!(wanted(true, ours, ENDPOINT_SPAN, true));
        assert!(
            !wanted(true, ours, "other", true),
            "our module, another span"
        );
        assert!(
            !wanted(true, "elsewhere", ENDPOINT_SPAN, true),
            "another module"
        );
        for name in RELAY_SPANS {
            assert!(wanted(true, ACTOR_TARGET, name, true), "{name}");
        }
        assert!(wanted(true, RELAY_TARGET, "relay-actor", true));
        assert!(
            !wanted(true, ACTOR_TARGET, "tx", true),
            "the send loop's span"
        );
        assert!(!wanted(true, "iroh::socket", "connected", true));
        // 이벤트: 모듈과 수준이 각각 결과를 뒤집는다.
        assert!(wanted(false, ACTOR_TARGET, "event", true));
        assert!(
            !wanted(false, ACTOR_TARGET, "event", false),
            "debug and trace"
        );
        assert!(
            !wanted(false, RELAY_TARGET, "event", true),
            "the parent module"
        );
    }

    /// 글 풀이 — 릴레이 crate가 내는 글 그대로일 때만.
    #[test]
    fn only_the_two_seat_notices_mean_something() {
        let lost = format!(
            "Relay server reports problem: {}",
            Status::SameEndpointIdConnected
        );
        assert_eq!(meaning(&lost), Some(true));
        let back = format!("Relay server reports: {}", Status::Healthy);
        assert_eq!(meaning(&back), Some(false));
        let limited = format!("Relay server reports problem: {}", Status::RateLimited);
        assert_eq!(meaning(&limited), None);
        assert_eq!(meaning(""), None);
        assert_eq!(meaning("Relay server reports problem: "), None);
    }

    /// 자리는 끝점마다 따로다 · 버린 끝점은 등록부에서 빠진다.
    #[test]
    fn each_endpoint_has_its_own_seat() {
        let (a, b) = (Seat::new(), Seat::new());
        assert!(a.tag != b.tag && !a.is_lost() && !b.is_lost());
        let mut seen = a.watch();
        set_lost(a.tag, true);
        assert!(a.is_lost() && !b.is_lost());
        assert!(seen.has_changed().unwrap_or(false));
        seen.mark_unchanged();
        set_lost(a.tag, true);
        assert!(
            !seen.has_changed().unwrap_or(true),
            "the same value is not a change"
        );
        set_lost(a.tag, false);
        assert!(!a.is_lost());
        set_lost(0, true);
        assert!(!a.is_lost() && !b.is_lost(), "no endpoint: nobody is told");
        let gone = b.tag;
        drop(b);
        assert!(with_state(|s| !s.seats.contains_key(&gone)));
    }
}
