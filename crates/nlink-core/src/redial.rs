//! 끊긴 터널을 다시 걸 때의 판단(순수) — 기다림의 길이와, 망이 달라졌을 때 기다림을 끝낼 만한가.
//!
//! 망 변화의 감지 · 재바인드 · 릴레이 재접속 · 재펀칭은 전송(iroh)이 스스로 한다. 여기서 다루는 것은 그
//! 바깥의 빈틈 하나다: 연결이 이미 죽어 다시 걸기를 **기다리는 동안** 망이 돌아와도, 기다림을 끝까지
//! 채우던 것(T-35 · A-10의 첫 조각 · 설정 `connect.redial_on_change`).

use std::net::IpAddr;

/// 다시 걸기 사이의 기다림(초) — 1초부터 두 배씩, 상한까지.
///
/// `connect`와 `link`가 따로 세던 것을 한 곳에 모았다(두 고리의 간격은 전과 같다 — 시험이 고정한다).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Backoff {
    wait: u64,
    cap: u64,
}

impl Backoff {
    /// 상한(초)을 주고 만든다. 0은 1로 본다(기다림 없이 도는 고리가 되지 않게).
    #[must_use]
    pub fn new(cap_secs: u64) -> Self {
        Self {
            wait: 1,
            cap: cap_secs.max(1),
        }
    }

    /// 이번에 기다릴 길이를 돌려주고, 다음 것을 두 배로(상한까지) 늘린다.
    pub fn next_wait(&mut self) -> u64 {
        let now = self.wait.min(self.cap);
        self.wait = now.saturating_mul(2).min(self.cap);
        now
    }

    /// 다음에 기다릴 길이(늘리지 않고 보기만 — 안내 글용).
    #[must_use]
    pub fn upcoming(&self) -> u64 {
        self.wait.min(self.cap)
    }

    /// 처음(1초)으로 되돌린다 — 연결이 한동안 이어졌을 때.
    pub fn reset(&mut self) {
        self.wait = 1;
    }

    /// 상한(초).
    #[must_use]
    pub fn cap(&self) -> u64 {
        self.cap
    }
}

/// 이 기기가 지금 망에서 가진 것 — 쓸 수 있는 IP와, 릴레이에 붙어 있는가.
///
/// 포트는 담지 않는다: 전송이 주기적으로 주소를 다시 알아볼 때 NAT가 준 포트만 바뀌는 일이 잦고, 그것은
/// "망이 돌아왔다"는 신호가 아니다.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NetView {
    /// 끝점이 가진 IP(로컬 인터페이스 · 밖에서 보이는 주소).
    pub ips: Vec<IpAddr>,
    /// 릴레이 하나에라도 붙어 있는가. 자리를 내준 것(T-58의 `displaced`)은 붙어 있는 것으로 센다 — 릴레이
    /// 연결 자체는 그대로다.
    pub relay_up: bool,
}

/// 다시 걸 때 상대에게 닿을 수 있을 만한 IP인가 — loopback과 미지정 주소는 망이 돌아온 표시가 아니다.
fn usable(ip: &IpAddr) -> bool {
    !ip.is_loopback() && !ip.is_unspecified()
}

/// 망이 이렇게 달라졌으면 기다림을 끝내고 지금 다시 걸어 볼 만한가.
///
/// - 전에 없던 쓸 만한 IP가 생겼다(인터페이스가 올라옴 · 다른 망으로 옮김), 또는
/// - 릴레이가 안 붙어 있다가 붙었다(상대를 릴레이로 찾을 수 있게 됨).
///
/// 주소가 사라지기만 한 것 · 릴레이가 끊긴 것은 신호가 아니다(지금 걸어도 더 나을 것이 없다).
#[must_use]
pub fn worth_redialing(before: &NetView, after: &NetView) -> bool {
    let new_ip = after
        .ips
        .iter()
        .any(|ip| usable(ip) && !before.ips.contains(ip));
    let relay_back = !before.relay_up && after.relay_up;
    new_ip || relay_back
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(ips: &[&str], relay_up: bool) -> NetView {
        NetView {
            ips: ips.iter().map(|ip| ip.parse().expect("ip")).collect(),
            relay_up,
        }
    }

    /// `connect`가 전에 세던 대로: 1 · 2 · 4 … 상한(`(wait * 2).min(max)`), 안내 글의 "다음" 값도 같다.
    #[test]
    fn the_wait_doubles_from_one_second_up_to_the_cap() {
        let mut b = Backoff::new(30);
        let mut seen = Vec::new();
        for _ in 0..8 {
            seen.push(b.next_wait());
        }
        assert_eq!(seen, [1, 2, 4, 8, 16, 30, 30, 30]);
        assert_eq!(b.upcoming(), 30);
        b.reset();
        assert_eq!((b.upcoming(), b.next_wait(), b.upcoming()), (1, 1, 2));
        assert_eq!(b.cap(), 30);
    }

    /// `link`가 전에 세던 대로(`wait.saturating_mul(2).min(cap.max(1))`): 상한이 작아도, 0이어도 멈추지 않는다.
    #[test]
    fn a_small_or_zero_cap_still_waits_a_second() {
        let mut b = Backoff::new(5);
        assert_eq!(
            [b.next_wait(), b.next_wait(), b.next_wait(), b.next_wait()],
            [1, 2, 4, 5]
        );
        let mut zero = Backoff::new(0);
        assert_eq!([zero.next_wait(), zero.next_wait()], [1, 1]);
        let mut one = Backoff::new(1);
        assert_eq!([one.next_wait(), one.next_wait()], [1, 1]);
        let mut huge = Backoff::new(u64::MAX);
        for _ in 0..70 {
            huge.next_wait();
        }
        assert_eq!(huge.upcoming(), u64::MAX, "no overflow");
    }

    /// MC/DC: 새 IP(있음 × 쓸 만함 × 전에 없었음) · 릴레이(전 × 후)가 각각 결과를 뒤집는다.
    #[test]
    fn a_new_usable_address_or_a_relay_that_came_back_is_worth_a_try() {
        let none = view(&[], false);
        // 바뀐 것이 없으면 아니다.
        assert!(!worth_redialing(&none, &none));
        // 쓸 만한 새 IP.
        assert!(worth_redialing(&none, &view(&["192.0.2.7"], false)));
        assert!(worth_redialing(&none, &view(&["2001:db8::7"], false)));
        // 전에도 있던 IP는 새것이 아니다.
        let had = view(&["192.0.2.7"], false);
        assert!(!worth_redialing(&had, &view(&["192.0.2.7"], false)));
        assert!(worth_redialing(
            &had,
            &view(&["192.0.2.7", "198.51.100.3"], false)
        ));
        // 쓸 만하지 않은 새 IP(loopback · 미지정)는 아니다.
        assert!(!worth_redialing(&none, &view(&["127.0.0.1"], false)));
        assert!(!worth_redialing(
            &none,
            &view(&["::1", "0.0.0.0", "::"], false)
        ));
        // 주소가 사라지기만 한 것은 아니다.
        assert!(!worth_redialing(&had, &none));
        // 릴레이: 안 붙음 → 붙음만 신호다.
        assert!(worth_redialing(&none, &view(&[], true)));
        assert!(!worth_redialing(&view(&[], true), &view(&[], true)));
        assert!(!worth_redialing(&view(&[], true), &none));
        // 자리를 내줬다 돌아온 것(T-58)은 릴레이 연결이 그대로라 `relay_up`이 줄곧 참이다 — 신호가 아니다.
        let seated = view(&["192.0.2.7"], true);
        assert!(!worth_redialing(&seated, &seated.clone()));
    }
}
