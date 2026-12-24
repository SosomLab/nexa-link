//! 활동량 — 이 프로세스가 터널로 옮긴 양의 누적(늘기만 한다).
//!
//! 유휴 판정(`nlink_core::idle::Reclaim`)이 "일이 있었는가"를 아는 데 쓴다. 통계가 아니라 변화 여부만 보므로
//! 프로세스 전역 원자 값 하나로 둔다(중계 루프의 비용 = 느슨한 덧셈 한 번).

use std::sync::atomic::{AtomicU64, Ordering};

static TOTAL: AtomicU64 = AtomicU64::new(0);

/// 일이 있었다(옮긴 바이트 수 · 세션이 열리고 닫힌 것은 1).
pub fn bump(n: usize) {
    TOTAL.fetch_add(n as u64 | 1, Ordering::Relaxed);
}

/// 지금까지의 누적.
#[must_use]
pub fn total() -> u64 {
    TOTAL.load(Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    #[test]
    fn bump_always_changes_the_total() {
        let before = super::total();
        super::bump(0);
        assert_ne!(super::total(), before);
    }
}
