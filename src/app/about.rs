//! The About tab (about-tab FR-2 to FR-9) and the listening time (FR-10).

use std::time::Duration;

use chrono::{NaiveDate, NaiveDateTime, TimeDelta};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::Text;
use ratatui::widgets::Paragraph;

use super::App;
use crate::widgets::{PANEL_MARGIN, clean, cut, panel, width};
use crate::{Paths, YtDlpVersionError};

/// The days of the chart.
const DAYS: usize = 14;
/// The cells of a label before its value (FR-4, FR-5: values start at column 14).
const LABEL_WIDTH: usize = 11;

/// What the About tab shows besides the library, and the clock of the listening time.
#[derive(Default)]
pub(super) struct About {
    pub(super) paths: Paths,
    /// The answer of `yt-dlp --version`, once it has come.
    pub(super) version: Option<Result<String, YtDlpVersionError>>,
    /// The last local time, once one has come.
    now: Option<NaiveDateTime>,
    /// The time of the last tick since the start of the program.
    last_tick: Option<Duration>,
    /// The listening time that is not yet a whole second in the library.
    rest: Duration,
}

impl App {
    /// Sets the local time, and removes the listening times that are too old (FR-11).
    pub(super) fn set_local_time(&mut self, now: NaiveDateTime) {
        self.about.now = Some(now);
        self.library.prune_listening(now.date());
    }

    /// Adds the time since the last tick to the listening time while an item plays (FR-10).
    pub(super) fn count_listening(&mut self, time: Duration) {
        let last = self.about.last_tick.replace(time);
        let elapsed = last.map_or(Duration::ZERO, |last| time.saturating_sub(last));
        let Some(now) = self.about.now.filter(|_| self.player.is_playing()) else {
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
        let total = self.about.rest + time;
        let seconds = total.as_secs();
        self.about.rest = total - Duration::from_secs(seconds);
        if seconds > 0 {
            self.library.add_listening(date, seconds);
        }
    }

    /// Draws the About tab in `area`.
    pub(super) fn draw_about(&self, frame: &mut Frame, area: Rect) {
        let max_width = usize::from(area.width.saturating_sub(PANEL_MARGIN));
        let lines: Vec<_> = self
            .about_lines()
            .iter()
            .map(|line| cut(line, max_width))
            .collect();
        let panel = panel(self.texts.about, self.theme);
        frame.render_widget(Paragraph::new(Text::from_iter(lines)).block(panel), area);
    }

    /// The rows of the About tab from row 3 on.
    fn about_lines(&self) -> Vec<String> {
        let t = self.texts;
        let paths = &self.about.paths;
        let mut lines = vec![
            format!("POC {}", env!("CARGO_PKG_VERSION")),
            t.description.to_owned(),
            String::new(),
            labeled(t.config, &paths.config),
            labeled(t.library, &paths.library),
            labeled(t.media, &paths.media),
            labeled(t.log, &paths.log),
            labeled("yt-dlp", &self.version_text()),
            String::new(),
            self.summary(),
            String::new(),
        ];
        lines.extend(self.chart_lines());
        lines
    }

    /// The version of `yt-dlp` as row 10 shows it (FR-5).
    fn version_text(&self) -> String {
        let t = self.texts;
        match &self.about.version {
            None => t.checking.to_owned(),
            Some(Ok(version)) => clean(version),
            Some(Err(YtDlpVersionError::NotFound)) => t.not_found.to_owned(),
            Some(Err(YtDlpVersionError::Unknown)) => t.unknown.to_owned(),
        }
    }

    /// Row 12 (FR-6).
    fn summary(&self) -> String {
        let library = &self.library;
        let episodes = library.podcasts.iter().map(|p| p.episodes.len()).sum();
        let bytes = library
            .with_files()
            .map(|item| item.state.size.unwrap_or(0));
        let bytes = bytes.fold(0, u64::saturating_add);
        let (podcasts, tracks, lists) = (
            library.podcasts.len(),
            library.tracks.len(),
            library.lists.len(),
        );
        (self.texts.summary)(podcasts, episodes, tracks, lists, megabytes(bytes))
    }

    /// Rows 14 to 19 (FR-7 to FR-9). Without a local time, the days are unknown and there are no
    /// bars.
    fn chart_lines(&self) -> Vec<String> {
        let days = self.about.now.map(|now| chart_days(now.date()));
        let seconds = days.map_or([0; DAYS], |days| {
            days.map(|day| self.library.listening.get(&day).copied().unwrap_or(0))
        });
        let highest = seconds.iter().copied().max().unwrap_or(0);
        let bars = seconds.map(|seconds| bar(seconds, highest));
        let mut lines = vec![(self.texts.listening_chart)(highest / 60)];
        lines.extend((0..4).map(|row| {
            bars.iter()
                .map(|bar| format!("{0}{0}{0} ", bar[row]))
                .collect()
        }));
        let day_row = days.map(|days| days.map(|day| format!(" {} ", day.format("%d"))).concat());
        lines.push(day_row.unwrap_or_default());
        lines
    }
}

/// `label` padded to [`LABEL_WIDTH`] cells, then `value` with its control characters as spaces.
fn labeled(label: &str, value: &str) -> String {
    let gap = " ".repeat(LABEL_WIDTH.saturating_sub(width(label)).max(1));
    format!("{label}{gap}{}", clean(value))
}

/// Splits `elapsed`, the listening time that ends at the local time `end`, at the last midnight
/// before `end` (FR-10).
///
/// Returns the part on the day before the date of `end` and the part on the date of `end`. The
/// second part is the time since midnight, at most `elapsed`; all of the rest goes to the day
/// before, also when `elapsed` is longer than a day.
pub(super) fn split_at_midnight(end: NaiveDateTime, elapsed: Duration) -> (Duration, Duration) {
    let since_midnight = (end - end.date().and_time(chrono::NaiveTime::MIN))
        .to_std()
        .unwrap_or(Duration::ZERO);
    let today = elapsed.min(since_midnight);
    (elapsed - today, today)
}

/// The 14 dates of the chart, the oldest first and `today` last (FR-8).
pub(super) fn chart_days(today: NaiveDate) -> [NaiveDate; DAYS] {
    // Every count fits, because 13 days are far from the limits of the dates in use.
    std::array::from_fn(|k| today - TimeDelta::days(i64::try_from(DAYS - 1 - k).unwrap_or(0)))
}

/// The cells of the bar of a day with `seconds` of listening, from the top row (15) to the bottom
/// row (18), when `highest` is the highest listening time of the chart (FR-8).
///
/// The height is `seconds / highest` of 32 eighths, rounded up. Full rows are `█`, the top row
/// of the bar is `▁` to `▇` for a part, and the rest are spaces. With `seconds` 0 there is no bar.
pub(super) fn bar(seconds: u64, highest: u64) -> [char; 4] {
    const CELLS: [char; 9] = [' ', '▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    let eighths = (u128::from(seconds) * 32).div_ceil(u128::from(highest.max(1)));
    // At most 32, because no day is above the highest.
    let eighths = usize::try_from(eighths.min(32)).unwrap_or(32);
    std::array::from_fn(|row| {
        let below = (3 - row) * 8;
        CELLS[eighths.saturating_sub(below).min(8)]
    })
}

/// `bytes` in MB of 1,000,000 bytes, rounded up (FR-6).
pub(super) fn megabytes(bytes: u64) -> u64 {
    bytes.div_ceil(1_000_000)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> NaiveDateTime {
        text.parse().unwrap()
    }

    fn date(text: &str) -> NaiveDate {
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

    #[test]
    fn fr_8_chart_has_the_last_14_days() {
        let days = chart_days(date("2026-12-20"));
        assert_eq!(days[0], date("2026-12-07"));
        assert_eq!(days[13], date("2026-12-20"));
        assert!(
            days.windows(2)
                .all(|pair| pair[0].succ_opt() == Some(pair[1]))
        );
    }

    #[test]
    fn fr_9_chart_days_cross_a_month_and_a_year() {
        let days = chart_days(date("2027-01-05"));
        assert_eq!(days[0], date("2026-12-23"));
        assert_eq!(days[9], date("2027-01-01"));
        assert_eq!(days[13], date("2027-01-05"));
    }

    #[test]
    fn ac_7_bars_of_the_example() {
        assert_eq!(bar(2400, 2400), ['█'; 4]);
        // 525 / 2400 is exactly 7 of 32 eighths.
        assert_eq!(bar(525, 2400), [' ', ' ', ' ', '▇']);
        assert_eq!(bar(300, 2400), [' ', ' ', ' ', '▄']);
        assert_eq!(bar(0, 2400), [' '; 4]);
    }

    #[test]
    fn fr_8_parts_are_rounded_up() {
        assert_eq!(bar(1, 2400), [' ', ' ', ' ', '▁']);
        // 9 eighths: one full row and one eighth on top of it.
        assert_eq!(bar(675, 2400), [' ', ' ', '▁', '█']);
        // 16 eighths are two full rows.
        assert_eq!(bar(1200, 2400), [' ', ' ', '█', '█']);
        // Just above 31 eighths.
        assert_eq!(bar(2326, 2400), ['█'; 4]);
        assert_eq!(bar(2325, 2400), ['▇', '█', '█', '█']);
    }

    #[test]
    fn fr_8_no_listening_gives_no_bars() {
        assert_eq!(bar(0, 0), [' '; 4]);
    }

    #[test]
    fn fr_8_highest_times_do_not_overflow() {
        assert_eq!(bar(u64::MAX, u64::MAX), ['█'; 4]);
        assert_eq!(bar(u64::MAX / 2, u64::MAX), [' ', ' ', '█', '█']);
    }

    #[test]
    fn fr_6_megabytes_are_rounded_up() {
        assert_eq!(megabytes(0), 0);
        assert_eq!(megabytes(1), 1);
        assert_eq!(megabytes(1_000_000), 1);
        assert_eq!(megabytes(1_000_001), 2);
        assert_eq!(megabytes(1_500_000), 2);
        assert_eq!(megabytes(u64::MAX), u64::MAX.div_ceil(1_000_000));
    }
}
