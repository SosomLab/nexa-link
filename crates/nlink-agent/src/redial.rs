//! 다시 걸기를 기다리다가, 망이 달라졌다는 신호가 오면 기다림을 끝낸다(`connect.redial_on_change`).
//!
//! 무엇이 "달라졌다"인지는 `nlink_core::redial::worth_redialing`이 정하고, 신호를 보내는 쪽(전송을 지켜보는
//! 태스크)은 실행 파일이 붙인다. 여기는 기다림만 다룬다:
//!
//! - 신호가 와도 **최소 1초**는 기다린다 — 망이 붙었다 떨어졌다 할 때 신호마다 걸지 않게.
//! - 신호로 깨어나도 기다림의 길이는 **이어 간다**(1초로 되돌리지 않는다) — 깨어나 건 것이 또 실패하면 다음
//!   기다림은 전처럼 두 배다. 신호가 잦아도 걸기의 수는 최소 간격 하나로 묶인다.
//! - 걸고 있는 동안 온 신호는 잃지 않는다: 걸기 **직전에** [`Listener::mark_seen`]을 부르면, 그 뒤(걸고 있는
//!   동안 · 실패한 직후)에 온 신호가 다음 기다림에서 바로 쓰인다. 그 전의 낡은 신호는 버려진다.
//! - 신호를 보내는 쪽이 사라지면 시간만 기다린다(전과 같은 동작).

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use nlink_core::redial::Backoff;
use tokio::sync::watch;

/// 신호가 와도 다시 걸기 전에 기다리는 최소 시간.
pub const MIN_WAIT: Duration = Duration::from_secs(1);

/// 망이 달라졌다는 신호를 내는 쪽.
#[derive(Debug)]
pub struct Changes {
    tx: watch::Sender<u64>,
    waiting: Arc<AtomicUsize>,
}

impl Default for Changes {
    fn default() -> Self {
        Self::new()
    }
}

impl Changes {
    #[must_use]
    pub fn new() -> Self {
        Self {
            tx: watch::Sender::new(0),
            waiting: Arc::new(AtomicUsize::new(0)),
        }
    }

    /// 신호를 받을 쪽 하나를 만든다(다시 거는 고리마다 하나).
    #[must_use]
    pub fn listen(&self) -> Listener {
        Listener {
            rx: self.tx.subscribe(),
            waiting: Arc::clone(&self.waiting),
        }
    }

    /// 달라졌다고 알린다. 지금 다시 걸기를 기다리는 고리가 있었으면 참(안내 한 줄을 낼지 정하는 데 쓴다).
    pub fn notify(&self) -> bool {
        self.tx.send_modify(|n| *n = n.wrapping_add(1));
        self.waiting.load(Ordering::Relaxed) > 0
    }
}

/// 신호를 받는 쪽.
#[derive(Debug)]
pub struct Listener {
    rx: watch::Receiver<u64>,
    waiting: Arc<AtomicUsize>,
}

impl Listener {
    /// 지금까지의 신호를 본 것으로 친다 — **걸기 직전에** 부른다. 그 뒤에 온 신호만 다음 기다림을 끝낸다.
    pub fn mark_seen(&mut self) {
        self.rx.borrow_and_update();
    }
}

/// 기다림이 끝난 까닭.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Woke {
    /// 시간이 다 됐다.
    Elapsed,
    /// 망이 달라졌다는 신호가 왔다.
    Changed,
}

/// 기다리는 동안만 수를 올려 둔다.
struct Waiting<'a>(&'a AtomicUsize);

impl<'a> Waiting<'a> {
    fn new(count: &'a AtomicUsize) -> Self {
        count.fetch_add(1, Ordering::Relaxed);
        Self(count)
    }
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

/// `wait`만큼 기다리되, 신호가 오면 일찍 끝낸다(최소 [`MIN_WAIT`]은 늘 기다린다). `listener`가 없으면
/// (설정이 꺼져 있으면) 시간만 기다린다.
pub async fn wait_to_redial(wait: Duration, listener: Option<&mut Listener>) -> Woke {
    let Some(listener) = listener else {
        tokio::time::sleep(wait).await;
        return Woke::Elapsed;
    };
    let _waiting = Waiting::new(&listener.waiting);
    let deadline = tokio::time::Instant::now() + wait;
    tokio::time::sleep(wait.min(MIN_WAIT)).await;
    tokio::select! {
        // 신호가 이미 와 있으면 시간이 다 된 것보다 먼저 본다(둘이 같은 순간이면 까닭은 신호다).
        biased;
        changed = listener.rx.changed() => match changed {
            Ok(()) => Woke::Changed,
            // 보내는 쪽이 사라졌다 — 남은 시간만 기다린다.
            Err(_) => {
                tokio::time::sleep_until(deadline).await;
                Woke::Elapsed
            }
        },
        () = tokio::time::sleep_until(deadline) => Woke::Elapsed,
    }
}

/// 다시 걸기 전의 한 번 쉼 — 다음 기다림의 길이를 꺼내 그만큼(또는 신호까지) 기다린다.
///
/// 신호로 깨어나도 `backoff`는 되돌리지 않는다: 깨어나 건 것이 실패하면 다음 쉼은 전처럼 길어진다.
pub async fn pause(backoff: &mut Backoff, listener: Option<&mut Listener>) -> Woke {
    let wait = Duration::from_secs(backoff.next_wait());
    wait_to_redial(wait, listener).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::time::Instant;

    fn secs(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    /// 긴 기다림 중에 신호가 오면 곧 깨어난다 · 그동안 "기다리는 고리가 있다"가 참이다.
    #[tokio::test(start_paused = true)]
    async fn a_change_ends_a_long_wait_early() {
        let changes = Arc::new(Changes::new());
        let mut listener = changes.listen();
        listener.mark_seen();
        assert!(!changes.notify(), "nobody waits yet");
        listener.mark_seen();
        let started = Instant::now();
        let teller = Arc::clone(&changes);
        let told = tokio::spawn(async move {
            tokio::time::sleep(secs(5)).await;
            teller.notify()
        });
        assert_eq!(
            wait_to_redial(secs(16), Some(&mut listener)).await,
            Woke::Changed
        );
        assert_eq!(started.elapsed(), secs(5));
        assert!(told.await.expect("teller"), "a loop was waiting");
        assert!(!changes.notify(), "the wait is over");
    }

    /// 1초 안에 신호가 몰려도 최소 간격은 지킨다.
    #[tokio::test(start_paused = true)]
    async fn changes_in_the_first_second_still_wait_the_minimum() {
        let changes = Arc::new(Changes::new());
        let mut listener = changes.listen();
        listener.mark_seen();
        let teller = Arc::clone(&changes);
        tokio::spawn(async move {
            for _ in 0..5 {
                tokio::time::sleep(Duration::from_millis(100)).await;
                teller.notify();
            }
        });
        let started = Instant::now();
        assert_eq!(
            wait_to_redial(secs(30), Some(&mut listener)).await,
            Woke::Changed
        );
        assert_eq!(started.elapsed(), MIN_WAIT);
        // 1초보다 짧은 기다림은 그만큼만.
        let started = Instant::now();
        listener.mark_seen();
        assert_eq!(
            wait_to_redial(Duration::from_millis(300), Some(&mut listener)).await,
            Woke::Elapsed
        );
        assert_eq!(started.elapsed(), Duration::from_millis(300));
    }

    /// 걸기 직전에 본 것으로 친 뒤 — 걸고 있는 동안이나 실패한 직후(기다리기 시작하기 전)에 온 신호는 다음
    /// 기다림에서 바로 쓰이고, 그 전의 낡은 신호는 버려진다.
    #[tokio::test(start_paused = true)]
    async fn a_change_during_the_dial_is_kept_and_an_older_one_is_dropped() {
        let changes = Changes::new();
        let mut listener = changes.listen();
        // 낡은 신호 → 걸기 직전에 본 것으로 → 기다림은 끝까지.
        changes.notify();
        listener.mark_seen();
        let started = Instant::now();
        assert_eq!(
            wait_to_redial(secs(8), Some(&mut listener)).await,
            Woke::Elapsed
        );
        assert_eq!(started.elapsed(), secs(8));
        // 걸기 직전에 본 것으로 → (걸고 있는 동안 · 실패한 직후) 신호 → 다음 기다림은 최소 간격 뒤에 끝난다.
        listener.mark_seen();
        tokio::time::sleep(secs(3)).await; // 걸고 있는 동안
        changes.notify();
        let started = Instant::now();
        assert_eq!(
            wait_to_redial(secs(16), Some(&mut listener)).await,
            Woke::Changed
        );
        assert_eq!(started.elapsed(), MIN_WAIT);
    }

    /// 신호를 보내는 쪽이 사라지면 시간만 기다린다 · 듣는 쪽이 없으면(설정 꺼짐) 전과 같다.
    #[tokio::test(start_paused = true)]
    async fn without_a_teller_or_a_listener_only_time_ends_the_wait() {
        let changes = Changes::new();
        let mut listener = changes.listen();
        listener.mark_seen();
        drop(changes);
        let started = Instant::now();
        assert_eq!(
            wait_to_redial(secs(16), Some(&mut listener)).await,
            Woke::Elapsed
        );
        assert_eq!(started.elapsed(), secs(16));
        let started = Instant::now();
        assert_eq!(wait_to_redial(secs(4), None).await, Woke::Elapsed);
        assert_eq!(started.elapsed(), secs(4));
    }

    /// 신호로 깨어나도 기다림의 길이는 이어 간다 — 신호가 매번 와도 쉼은 1 · 2 · 4초로 늘고(각각 최소
    /// 간격 뒤에 끝남), 신호가 그치면 다음 쉼은 그 길이를 다 채운다.
    #[tokio::test(start_paused = true)]
    async fn a_wake_by_a_change_does_not_shorten_the_next_wait() {
        let changes = Changes::new();
        let mut listener = changes.listen();
        let mut backoff = Backoff::new(30);
        for expect_upcoming in [2, 4, 8] {
            listener.mark_seen();
            changes.notify(); // 걸고 있는 동안 온 신호
            let started = Instant::now();
            assert_eq!(
                pause(&mut backoff, Some(&mut listener)).await,
                Woke::Changed
            );
            assert_eq!(started.elapsed(), MIN_WAIT);
            assert_eq!(backoff.upcoming(), expect_upcoming);
        }
        listener.mark_seen();
        let started = Instant::now();
        assert_eq!(
            pause(&mut backoff, Some(&mut listener)).await,
            Woke::Elapsed
        );
        assert_eq!(started.elapsed(), secs(8));
        assert_eq!(backoff.upcoming(), 16);
    }
}
