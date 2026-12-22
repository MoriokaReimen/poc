//! The listening time (about-tab FR-10, FR-11).

use std::time::Duration;

use chrono::{NaiveDate, NaiveDateTime};

use super::Core;

/// The clock of the listening time.
#[derive(Default)]
pub(super) struct Listening {
    /// The last local time, once one has come.
    pub(super) now: Option<NaiveDateTime>,
    /// The time of the last tick since the start of the program.
    last_tick: Option<Duration>,
    /// The listening time that is not yet a whole second in the library.
    rest: Duration,
}

impl Core {
    /// Sets the local time, and removes the listening times that are too old (FR-11).
    pub(super) fn set_local_time(&mut self, now: NaiveDateTime) {
        self.listening.now = Some(now);
        self.library.prune_listening(now.date());
    }

    /// Adds the time since the last tick to the listening time while an item plays (FR-10).
    pub(super) fn count_listening(&mut self, time: Duration) {
        let last = self.listening.last_tick.replace(time);
        let elapsed = last.map_or(Duration::ZERO, |last| time.saturating_sub(last));
        let Some(now) = self.listening.now.filter(|_| self.player.is_playing()) else {
            return;
        };
        let (before, today) = split_at_midnight(now, elapsed);
        let date = now.date();
        if let Some(yesterday) = date.pred_opt() {
            self.add_listening(yesterday, before);
        }
        self.add_listening(date, today);
    }

    /// Adds `time` to `date`, and keeps what is not a whole second for the next time.
    fn add_listening(&mut self, date: NaiveDate, time: Duration) {
        let total = self.listening.rest + time;
        let seconds = total.as_secs();
        self.listening.rest = total.saturating_sub(Duration::from_secs(seconds));
        if seconds > 0 {
            self.library.add_listening(date, seconds);
        }
    }
}

/// Splits `elapsed`, the listening time that ends at the local time `end`, at the last midnight
/// before `end` (FR-10).
///
/// Returns the part on the day before the date of `end` and the part on the date of `end`. The
/// second part is the time since midnight, at most `elapsed`; all of the rest goes to the day
/// before, also when `elapsed` is longer than a day.
fn split_at_midnight(end: NaiveDateTime, elapsed: Duration) -> (Duration, Duration) {
    let since_midnight = (end - end.date().and_time(chrono::NaiveTime::MIN))
        .to_std()
        .unwrap_or(Duration::ZERO);
    let today = elapsed.min(since_midnight);
    (elapsed.saturating_sub(today), today)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> NaiveDateTime {
        text.parse().unwrap()
    }

    const fn secs(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    #[test]
    fn fr_10_time_within_one_day_goes_to_that_day() {
        let split = split_at_midnight(at("2026-12-20T10:00:00"), secs(90));
        assert_eq!(split, (Duration::ZERO, secs(90)));
        let split = split_at_midnight(at("2026-12-20T00:00:30"), secs(30));
        assert_eq!(split, (Duration::ZERO, secs(30)));
        let split = split_at_midnight(at("2026-12-20T10:00:00"), Duration::ZERO);
        assert_eq!(split, (Duration::ZERO, Duration::ZERO));
    }

    #[test]
    fn ac_9_time_across_midnight_is_split() {
        let split = split_at_midnight(at("2026-12-20T00:00:30"), secs(60));
        assert_eq!(split, (secs(30), secs(30)));
        let end = at("2026-12-20T00:00:00.100");
        let split = split_at_midnight(end, Duration::from_millis(250));
        let parts = (Duration::from_millis(150), Duration::from_millis(100));
        assert_eq!(split, parts);
    }

    #[test]
    fn fr_10_time_that_ends_at_midnight_is_the_day_before() {
        let split = split_at_midnight(at("2026-12-20T00:00:00"), secs(10));
        assert_eq!(split, (secs(10), Duration::ZERO));
    }

    /// After a sleep of the computer, the rest of a long interval goes to the day before.
    #[test]
    fn fr_10_more_than_a_day_gives_the_rest_to_the_day_before() {
        let split = split_at_midnight(at("2026-12-20T00:00:30"), secs(2 * 86_400));
        assert_eq!(split, (secs(2 * 86_400 - 30), secs(30)));
    }
}
