//! 흐름 등급 — 한 연결 안에서 많이 보내는 스트림을 뒤로 돌린다(A-4 · DR-13).
//!
//! 터널은 원격 프로그램의 내용을 볼 수 없다(종단 간 암호화). 나눌 수 있는 단위는 원격 프로그램이
//! 여는 연결(= 스트림)뿐이므로, 스트림이 **얼마나 보내고 있는가**만으로 가른다: 조금씩 보내는
//! 스트림(키 입력 · 명령 줄)은 앞에, 많이 보내는 스트림(화면 · 파일)은 뒤에. 혼자 있는 스트림은
//! 등급이 무엇이든 손해가 없다(등급은 같은 연결의 다른 스트림과의 순서만 정한다).
//!
//! 여기에는 판정만 있다(시계 · 입출력 없음). 시간은 호출자가 잰다.

/// 스트림의 전송 순서 등급.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StreamClass {
    /// 먼저 보낸다(기본).
    #[default]
    Interactive,
    /// 같은 연결의 `Interactive` 스트림 뒤에 보낸다.
    Bulk,
}

/// 보낸 양으로 등급을 정하는 계량기.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RateMeter {
    limit: u64,
    sent: u64,
    class: StreamClass,
}

impl RateMeter {
    /// 판정 구간(밀리초). 이보다 짧게는 판정하지 않는다.
    pub const WINDOW_MS: u64 = 100;

    /// `limit_bytes_per_sec`를 넘게 보내면 `Bulk`. 0이면 끈다(늘 `Interactive`).
    pub const fn new(limit_bytes_per_sec: u64) -> Self {
        Self {
            limit: limit_bytes_per_sec,
            sent: 0,
            class: StreamClass::Interactive,
        }
    }

    /// 켜져 있는가.
    pub const fn enabled(&self) -> bool {
        self.limit > 0
    }

    /// 지금 등급.
    pub const fn class(&self) -> StreamClass {
        self.class
    }

    /// 보낸 양을 더한다.
    pub fn add(&mut self, bytes: usize) {
        self.sent = self.sent.saturating_add(bytes as u64);
    }

    /// 구간을 닫고 등급을 다시 정한다. `elapsed_ms` = 지난 판정 뒤 흐른 시간([`Self::WINDOW_MS`] 이상일 때 부른다).
    ///
    /// 오르내림이 잦지 않게 문턱을 둘로 둔다: 한도를 넘으면 `Bulk`, 한도의 절반 아래로 내려가야 `Interactive`.
    /// 오래 쉬었다 다시 보내는 스트림은 긴 구간에 적은 양이므로 곧바로 `Interactive`로 돌아온다.
    pub fn close_window(&mut self, elapsed_ms: u64) -> StreamClass {
        let rate = self.sent.saturating_mul(1000) / elapsed_ms.max(1);
        self.sent = 0;
        if self.limit == 0 {
            self.class = StreamClass::Interactive;
        } else if rate > self.limit {
            self.class = StreamClass::Bulk;
        } else if rate < self.limit / 2 {
            self.class = StreamClass::Interactive;
        }
        self.class
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMIT: u64 = 100_000;

    fn after(meter: &mut RateMeter, bytes: usize, ms: u64) -> StreamClass {
        meter.add(bytes);
        meter.close_window(ms)
    }

    #[test]
    fn starts_interactive_and_small_senders_stay_there() {
        let mut m = RateMeter::new(LIMIT);
        assert!(m.enabled());
        assert_eq!(m.class(), StreamClass::Interactive);
        // 100ms에 1 KB = 초당 10 KB.
        assert_eq!(after(&mut m, 1_000, 100), StreamClass::Interactive);
        // 한도와 같으면 넘은 것이 아니다.
        assert_eq!(after(&mut m, 10_000, 100), StreamClass::Interactive);
    }

    #[test]
    fn heavy_sender_becomes_bulk_and_needs_half_the_limit_to_return() {
        let mut m = RateMeter::new(LIMIT);
        assert_eq!(after(&mut m, 10_001, 100), StreamClass::Bulk);
        // 한도 아래지만 절반 이상 → 그대로 Bulk(오르내림 방지).
        assert_eq!(after(&mut m, 7_000, 100), StreamClass::Bulk);
        assert_eq!(after(&mut m, 5_000, 100), StreamClass::Bulk);
        // 절반 아래 → Interactive.
        assert_eq!(after(&mut m, 4_999, 100), StreamClass::Interactive);
        // 다시 올라갈 때는 한도를 넘어야 한다(절반과 한도 사이에서는 그대로).
        assert_eq!(after(&mut m, 7_000, 100), StreamClass::Interactive);
    }

    #[test]
    fn a_burst_after_a_long_pause_counts_against_the_whole_pause() {
        let mut m = RateMeter::new(LIMIT);
        assert_eq!(after(&mut m, 50_000, 100), StreamClass::Bulk);
        // 10초 쉬고 4 KB — 초당 400바이트.
        assert_eq!(after(&mut m, 4_000, 10_000), StreamClass::Interactive);
    }

    #[test]
    fn each_window_starts_from_zero() {
        let mut m = RateMeter::new(LIMIT);
        assert_eq!(after(&mut m, 9_000, 100), StreamClass::Interactive);
        // 앞 구간의 9 KB가 남아 있었다면 넘었을 양.
        assert_eq!(after(&mut m, 9_000, 100), StreamClass::Interactive);
    }

    #[test]
    fn zero_limit_turns_it_off_and_zero_elapsed_does_not_divide_by_zero() {
        let mut m = RateMeter::new(0);
        assert!(!m.enabled());
        assert_eq!(after(&mut m, usize::MAX, 1), StreamClass::Interactive);
        let mut m = RateMeter::new(LIMIT);
        assert_eq!(after(&mut m, 1_000, 0), StreamClass::Bulk);
        // 아주 큰 양도 넘치지 않는다.
        m.add(usize::MAX);
        m.add(usize::MAX);
        assert_eq!(m.close_window(1), StreamClass::Bulk);
    }
}
