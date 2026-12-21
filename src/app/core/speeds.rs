//! The bytes that the downloads received in the last seconds (charts FR-7).

use std::time::Duration;

/// The seconds that the speed chart shows, one cell each.
pub(in crate::app) const SECONDS: usize = 50;

/// The bytes that all downloads received in each of the last [`SECONDS`] seconds.
///
/// Time comes only from [`SpeedHistory::tick`], as the time since the start of the program, so the
/// history never reads a clock. The second that is open at the start is second 0.
pub(super) struct SpeedHistory {
    /// The full seconds, the oldest first.
    seconds: [u64; SECONDS],
    /// The whole second, since the start, that is open.
    open: u64,
    /// The bytes of the open second.
    bytes: u64,
}

impl SpeedHistory {
    /// Creates a history in which every second received 0 bytes and second 0 is open.
    pub(super) fn new() -> Self {
        Self {
            seconds: [0; SECONDS],
            open: 0,
            bytes: 0,
        }
    }

    /// Adds `bytes` that have just arrived to the second that is open.
    pub(super) fn add(&mut self, bytes: u64) {
        self.bytes = self.bytes.saturating_add(bytes);
    }

    /// Whether `time` is in a later second than the open one, so that [`SpeedHistory::tick`]
    /// changes the chart.
    pub(super) fn ends_second(&self, time: Duration) -> bool {
        time.as_secs() > self.open
    }

    /// Moves on to the whole second of `time`, the time since the start of the program.
    ///
    /// When that is a later second than the open one, the open second is full with the bytes that
    /// it has, every second between them is full with 0 bytes, and the second of `time` is open
    /// and empty. A time in the open second or before it changes nothing. Gaps of any length are
    /// allowed.
    pub(super) fn tick(&mut self, time: Duration) {
        let second = time.as_secs();
        if second <= self.open {
            return;
        }
        let empty = usize::try_from(second - self.open - 1).unwrap_or(SECONDS);
        let full = [std::mem::take(&mut self.bytes)].into_iter();
        for bytes in full.chain(std::iter::repeat_n(0, empty.min(SECONDS))) {
            self.seconds.rotate_left(1);
            self.seconds[SECONDS - 1] = bytes;
        }
        self.open = second;
    }

    /// The bytes of the last [`SECONDS`] full seconds, the oldest first. Seconds before the start
    /// have 0. The last one is the current speed (FR-8).
    pub(super) fn seconds(&self) -> [u64; SECONDS] {
        self.seconds
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secs(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    /// The last `count` values of `history`, the oldest first.
    fn last(history: &SpeedHistory, count: usize) -> Vec<u64> {
        history.seconds()[SECONDS - count..].to_vec()
    }

    #[test]
    fn fr_7_new_history_is_empty() {
        assert_eq!(SpeedHistory::new().seconds(), [0; SECONDS]);
    }

    /// AC-6: the seconds received 0, 1,000, 2,000, 4,000 and 8,000 bytes.
    #[test]
    fn ac_6_each_tick_ends_a_second() {
        let mut history = SpeedHistory::new();
        history.tick(secs(0));
        for (second, bytes) in (1..).zip([0, 1000, 2000, 4000, 8000]) {
            history.add(bytes);
            history.tick(secs(second));
        }
        let mut expected = [0; SECONDS];
        expected[SECONDS - 5..].copy_from_slice(&[0, 1000, 2000, 4000, 8000]);
        assert_eq!(history.seconds(), expected);
    }

    /// Bytes before the first tick belong to second 0.
    #[test]
    fn fr_7_bytes_before_the_first_tick_are_in_second_0() {
        let mut history = SpeedHistory::new();
        history.add(500);
        history.tick(secs(0));
        assert_eq!(history.seconds(), [0; SECONDS]);
        history.tick(secs(1));
        assert_eq!(last(&history, 1), [500]);
    }

    #[test]
    fn fr_7_bytes_between_ticks_add_up() {
        let mut history = SpeedHistory::new();
        for bytes in [100, 250, 1, 0] {
            history.add(bytes);
        }
        history.tick(secs(1));
        assert_eq!(last(&history, 1), [351]);
    }

    /// Ticks can come more often than once per second; only a new whole second ends the open one.
    #[test]
    fn fr_7_ticks_within_a_second_end_nothing() {
        let mut history = SpeedHistory::new();
        history.add(100);
        history.tick(Duration::from_millis(400));
        history.add(200);
        history.tick(Duration::from_millis(999));
        assert_eq!(history.seconds(), [0; SECONDS]);
        history.add(300);
        history.tick(Duration::from_millis(1000));
        history.add(5);
        history.tick(Duration::from_millis(1500));
        assert_eq!(last(&history, 1), [600]);
        history.tick(Duration::from_millis(2001));
        assert_eq!(last(&history, 2), [600, 5]);
    }

    /// The computer may sleep: the open second keeps its bytes, the missed ones are 0.
    #[test]
    fn fr_7_seconds_without_a_tick_are_0() {
        let mut history = SpeedHistory::new();
        for (second, bytes) in (1..).zip([10, 20, 30]) {
            history.add(bytes);
            history.tick(secs(second));
        }
        history.add(40);
        history.tick(secs(7));
        assert_eq!(last(&history, 7), [10, 20, 30, 40, 0, 0, 0]);
        history.add(50);
        history.tick(secs(8));
        assert_eq!(last(&history, 8), [10, 20, 30, 40, 0, 0, 0, 50]);
    }

    #[test]
    fn fr_7_only_the_last_50_seconds_are_kept() {
        let mut history = SpeedHistory::new();
        for second in 1..=60 {
            history.add(second);
            history.tick(secs(second));
        }
        let expected: Vec<u64> = (11..=60).collect();
        assert_eq!(history.seconds().to_vec(), expected);
    }

    #[test]
    fn fr_7_long_gap_empties_the_chart() {
        let mut history = SpeedHistory::new();
        history.add(1000);
        history.tick(secs(1));
        history.tick(secs(51));
        assert_eq!(history.seconds(), [0; SECONDS]);
        history.add(7);
        // Must neither take long nor overflow.
        history.tick(Duration::MAX);
        assert_eq!(history.seconds(), [0; SECONDS]);
        history.add(7);
        history.tick(Duration::MAX);
        assert_eq!(history.seconds(), [0; SECONDS]);
    }

    #[test]
    fn fr_7_huge_byte_counts_do_not_overflow() {
        let mut history = SpeedHistory::new();
        history.add(u64::MAX);
        history.add(1);
        history.tick(secs(1));
        assert_eq!(last(&history, 1), [u64::MAX]);
    }
}
