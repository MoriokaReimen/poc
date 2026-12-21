//! The charts of the Downloads tab (charts FR-5 to FR-9): the download speed of the last 50
//! seconds and the storage that the downloaded files use.

use std::time::Duration;

/// The seconds that the speed chart shows, one cell each.
pub(super) const SECONDS: usize = 50;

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

/// Returns the sparkline of `seconds` (FR-7): one cell per value, the highest value `█`, a value
/// above 0 `▁` to `█` in proportion to it, rounded up to the next eighth, and 0 a space.
pub(super) fn sparkline(seconds: &[u64; SECONDS]) -> String {
    const CELLS: [char; 9] = [' ', '▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    let highest = u128::from(seconds.iter().copied().max().unwrap_or(0).max(1));
    let cell = |value: &u64| {
        // At most 8, because no value is above the highest.
        let eighths = (u128::from(*value) * 8).div_ceil(highest);
        CELLS[usize::try_from(eighths).unwrap_or(8).min(8)]
    };
    seconds.iter().map(cell).collect()
}

/// Returns a speed in bytes per second as text (FR-8): `<n> KB/s` below 1,000,000 bytes per second
/// (1 KB is 1,000 bytes, rounded down), otherwise `<n.n> MB/s` (1 MB is 1,000,000 bytes, rounded
/// down to one decimal).
pub(super) fn speed_text(bytes_per_second: u64) -> String {
    match bytes_per_second {
        0..1_000_000 => format!("{} KB/s", bytes_per_second / 1000),
        _ => {
            let tenths = bytes_per_second / 100_000;
            format!("{}.{} MB/s", tenths / 10, tenths % 10)
        }
    }
}

/// Returns what row `H`-5 shows from column 12 on (FR-9) for downloaded files of `total` bytes.
///
/// With a limit of `limit_mb` MB, which must be above 0: a gauge of 40 cells, `▰` for the used part
/// (`total` divided by the limit, in 40ths, rounded down, at most 40) and `▱` for the rest, then
/// two spaces and `<n> MB / <m> MB`. Without a limit: `<n> MB`. `<n>` is `total` in MB, rounded
/// up.
pub(super) fn storage_text(total: u128, limit_mb: Option<u64>) -> String {
    const MEGABYTE: u128 = 1_000_000;
    let size = total.div_ceil(MEGABYTE);
    let Some(limit) = limit_mb else {
        return format!("{size} MB");
    };
    let used = total.saturating_mul(40) / (u128::from(limit) * MEGABYTE).max(1);
    // At most 40.
    let full = usize::try_from(used.min(40)).unwrap_or(40);
    let gauge = "▰".repeat(full) + &"▱".repeat(40 - full);
    format!("{gauge}  {size} MB / {limit} MB")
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

    /// `values` at the end of an otherwise empty chart.
    fn chart(values: &[u64]) -> [u64; SECONDS] {
        let mut seconds = [0; SECONDS];
        seconds[SECONDS - values.len()..].copy_from_slice(values);
        seconds
    }

    // SpeedHistory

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
        assert_eq!(history.seconds(), chart(&[0, 1000, 2000, 4000, 8000]));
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

    // Sparkline

    #[test]
    fn fr_7_no_bytes_give_only_spaces() {
        assert_eq!(sparkline(&[0; SECONDS]), " ".repeat(SECONDS));
    }

    /// AC-6: the last 5 cells.
    #[test]
    fn ac_6_highest_value_is_a_full_block() {
        let expected = " ".repeat(45) + " ▁▂▄█";
        assert_eq!(sparkline(&chart(&[0, 1000, 2000, 4000, 8000])), expected);
    }

    #[test]
    fn fr_7_values_are_rounded_up_to_the_next_eighth() {
        let values = [1, 100, 101, 200, 201, 399, 400, 401, 799, 800];
        let expected = " ".repeat(40) + "▁▁▂▂▃▄▄▅██";
        assert_eq!(sparkline(&chart(&values)), expected);
    }

    #[test]
    fn fr_7_single_value_is_a_full_block_whatever_its_size() {
        for value in [1, 999, u64::MAX] {
            let expected = " ".repeat(49) + "█";
            assert_eq!(sparkline(&chart(&[value])), expected, "{value}");
        }
        let mut first = [0; SECONDS];
        first[0] = 3;
        assert_eq!(sparkline(&first), "█".to_owned() + &" ".repeat(49));
    }

    #[test]
    fn fr_7_largest_values_do_not_overflow() {
        let expected = " ".repeat(47) + "▄█▁";
        assert_eq!(sparkline(&chart(&[u64::MAX / 2, u64::MAX, 1])), expected);
    }

    // Speed

    #[test]
    fn fr_8_speed_below_1_mb_per_second_is_in_kb() {
        for (bytes, expected) in [
            (0, "0 KB/s"),
            (999, "0 KB/s"),
            (1000, "1 KB/s"),
            (8000, "8 KB/s"),
            (8999, "8 KB/s"),
            (999_999, "999 KB/s"),
        ] {
            assert_eq!(speed_text(bytes), expected, "{bytes}");
        }
    }

    #[test]
    fn fr_8_speed_from_1_mb_per_second_on_is_in_mb_with_one_decimal() {
        for (bytes, expected) in [
            (1_000_000, "1.0 MB/s"),
            (1_099_999, "1.0 MB/s"),
            (1_250_000, "1.2 MB/s"),
            (1_299_999, "1.2 MB/s"),
            (12_345_678, "12.3 MB/s"),
            (u64::MAX, "18446744073709.5 MB/s"),
        ] {
            assert_eq!(speed_text(bytes), expected, "{bytes}");
        }
    }

    // Storage

    fn gauge(full: usize) -> String {
        "▰".repeat(full) + &"▱".repeat(40 - full)
    }

    /// AC-5: 1,200 MB of 5,000 MB is 9.6 40ths.
    #[test]
    fn ac_5_gauge_is_rounded_down() {
        let expected = gauge(9) + "  1200 MB / 5000 MB";
        assert_eq!(storage_text(1_200_000_000, Some(5000)), expected);
    }

    #[test]
    fn ac_9_gauge_is_full_above_the_limit() {
        let expected = gauge(40) + "  6000 MB / 5000 MB";
        assert_eq!(storage_text(6_000_000_000, Some(5000)), expected);
    }

    #[test]
    fn ac_8_without_a_limit_only_the_size_is_shown() {
        assert_eq!(storage_text(1_200_000_000, None), "1200 MB");
    }

    #[test]
    fn fr_9_gauge_edges() {
        for (total, limit, full, text) in [
            (0, 5000, 0, "0 MB / 5000 MB"),
            (1, 5000, 0, "1 MB / 5000 MB"),
            (124_999_999, 5000, 0, "125 MB / 5000 MB"),
            (125_000_000, 5000, 1, "125 MB / 5000 MB"),
            (4_999_999_999, 5000, 39, "5000 MB / 5000 MB"),
            (5_000_000_000, 5000, 40, "5000 MB / 5000 MB"),
            (5_000_000_001, 5000, 40, "5001 MB / 5000 MB"),
            (1, 1, 0, "1 MB / 1 MB"),
            (1_000_000, 1, 40, "1 MB / 1 MB"),
        ] {
            let expected = format!("{}  {text}", gauge(full));
            assert_eq!(storage_text(total, Some(limit)), expected, "{total}");
        }
    }

    #[test]
    fn fr_9_size_is_rounded_up() {
        for (total, expected) in [
            (0, "0 MB"),
            (1, "1 MB"),
            (1_000_000, "1 MB"),
            (1_000_001, "2 MB"),
        ] {
            assert_eq!(storage_text(total, None), expected, "{total}");
        }
    }

    #[test]
    fn fr_9_largest_sizes_do_not_overflow() {
        let total = u128::from(u64::MAX) * 3;
        let mb = total.div_ceil(1_000_000);
        let expected = format!("{}  {mb} MB / 10000000 MB", gauge(40));
        assert_eq!(storage_text(total, Some(10_000_000)), expected);
        assert_eq!(storage_text(total, Some(u64::MAX)), {
            // 3 * u64::MAX bytes of u64::MAX MB is far below one 40th.
            format!("{}  {mb} MB / {} MB", gauge(0), u64::MAX)
        });
    }
}
