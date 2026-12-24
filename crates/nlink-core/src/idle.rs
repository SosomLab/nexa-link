//! 유휴 판정 — 일이 지나간 뒤 조용해지면 "지금 메모리를 반납할 때"라고 알려 준다(DR-17).
//!
//! 동작 중에 늘어난 메모리는 일이 끝나도 할당기가 붙들고 있다(실측: 힙 0.5 MB · 상주 12.5 MB).
//! 반납은 OS 호출이라 wrapper 몫이고, 여기는 **언제** 할지만 정한다 — 시계 · OS를 모르는 순수 상태 기계.

/// 누적 활동량을 주기마다 받아, 일이 있었다가 한 주기 내내 조용했을 때 한 번만 `true`를 낸다.
///
/// 일이 없던 유휴에는 아무것도 하지 않는다(반납 호출도 공짜가 아니다).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Reclaim {
    last_total: u64,
    dirty: bool,
}

impl Reclaim {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// 한 주기가 지났다. `total` = 지금까지의 누적 활동량(늘기만 하는 값).
    pub fn tick(&mut self, total: u64) -> bool {
        if total != self.last_total {
            self.last_total = total;
            self.dirty = true;
            return false;
        }
        std::mem::take(&mut self.dirty)
    }
}

#[cfg(test)]
mod tests {
    use super::Reclaim;

    #[test]
    fn idle_from_the_start_never_reclaims() {
        let mut r = Reclaim::new();
        assert!((0..5).all(|_| !r.tick(0)));
    }

    #[test]
    fn reclaims_once_after_work_goes_quiet() {
        let mut r = Reclaim::new();
        assert!(!r.tick(10), "work seen this period");
        assert!(!r.tick(25), "still working");
        assert!(r.tick(25), "first quiet period");
        assert!(!r.tick(25), "only once");
        assert!(!r.tick(25));
    }

    #[test]
    fn work_after_a_reclaim_arms_it_again() {
        let mut r = Reclaim::new();
        assert!(!r.tick(1));
        assert!(r.tick(1));
        assert!(!r.tick(2));
        assert!(r.tick(2));
    }
}
