//! The player panel: its keys, text, bars, sound meter and waveform.

use ratatui::Frame;
use ratatui::crossterm::event::KeyCode;
use ratatui::layout::Rect;
use ratatui::symbols::Marker;
use ratatui::text::{Line, Span};
use ratatui::widgets::canvas::{self, Canvas};

use super::App;
use super::core::Core;
use super::ui::Ui;
use crate::theme::Part;
use crate::widgets::{clean, spread, width as width_of};
use crate::{Action, PlayerSettings};

/// The cells of the bar that shows the position.
const BAR_WIDTH: u16 = 20;

impl App {
    /// Handles `code` if it is a key of the player, and otherwise returns `None`.
    pub(super) fn handle_player_key(&mut self, code: KeyCode) -> Option<Vec<Action>> {
        Some(match code {
            KeyCode::Char(' ') => self.core.toggle_pause(),
            KeyCode::Char('h') | KeyCode::Left => {
                self.core.seek(|position| position.saturating_sub(10))
            }
            KeyCode::Char('l') | KeyCode::Right => self.core.seek(|position| position + 30),
            _ => return self.handle_sound_key(code),
        })
    }

    /// Handles `code` if it is a key for the speed or the volume, which also work without an item.
    fn handle_sound_key(&mut self, code: KeyCode) -> Option<Vec<Action>> {
        let PlayerSettings {
            speed,
            volume,
            muted,
        } = self.core.library().player;
        Some(match code {
            KeyCode::Char('<') => self.core.set_speed((speed - 1).max(5)),
            KeyCode::Char('>') => self.core.set_speed((speed + 1).min(20)),
            KeyCode::Char('-') => self.core.set_volume(volume.saturating_sub(5), false),
            KeyCode::Char('+') => self.core.set_volume((volume + 5).min(100), false),
            KeyCode::Char('m') => self.core.set_volume(volume, !muted),
            _ => return None,
        })
    }

    /// Seeks to the share of the length that the cell at `column` of the progress bar stands for
    /// (easy-controls FR-13). Does nothing with an unknown length.
    pub(super) fn click_bar(&mut self, column: u16) -> Vec<Action> {
        let cell = u64::from(column.saturating_sub(self.ui.hits.bar.x));
        let length = self.core.player().loaded().and_then(|loaded| loaded.length);
        match bar_seek(cell, length) {
            Some(position) => self.core.seek(|_| position),
            None => Vec::new(),
        }
    }
}

impl Ui {
    /// [`Ui::player_text`] with the played part of the bar in the color of the theme, and the
    /// cells before the progress bar while an item is loaded.
    pub(super) fn player_line(&self, core: &Core, width: usize) -> (Line<'static>, Option<u16>) {
        let text = self.player_text(core, width);
        let Some(loaded) = core.player().loaded() else {
            return (text.into(), None);
        };
        let bar = bar(loaded.position, loaded.length);
        // The bar starts the right-hand text, so it is the last one in the row.
        let Some(start) = text.rfind(&bar) else {
            return (text.into(), None);
        };
        let (left, right) = text.split_at(start);
        let (played, rest) = right.split_at(bar.trim_end_matches('─').len());
        let played = Span::styled(played.to_owned(), self.theme.style(Part::Played));
        let offset = u16::try_from(width_of(left)).ok();
        let line = Line::from(vec![left.to_owned().into(), played, rest.to_owned().into()]);
        (line, offset)
    }

    /// The sound meter while an item plays and has levels, with a space before and after it, in
    /// the color of the theme (charts FR-1, FR-4).
    pub(super) fn meter_line(&self, core: &Core) -> Option<Line<'static>> {
        let loaded = core.player().loaded().filter(|loaded| !loaded.paused)?;
        let meter = Span::styled(
            meter(loaded.levels.as_ref()?),
            self.theme.style(Part::Meter),
        );
        Some(Line::from(vec![" ".into(), meter, " ".into()]))
    }

    /// Draws the waveform of the playing item in `area` with braille dots, from -1.0 at the
    /// bottom to 1.0 at the top, each two neighbouring samples joined by a line (player-wave
    /// FR-7). Draws nothing while paused or before the first samples (FR-9).
    pub(super) fn draw_wave(&self, core: &Core, frame: &mut Frame, area: Rect) {
        let Some(loaded) = core.player().loaded().filter(|l| l.wave.len() > 1) else {
            return;
        };
        let color = self.theme.style(Part::Meter).fg.unwrap_or_default();
        let wave = &loaded.wave;
        let canvas = Canvas::default()
            .marker(Marker::Braille)
            .x_bounds([0.0, (wave.len() - 1) as f64])
            .y_bounds([-1.0, 1.0])
            .paint(|ctx| {
                let y = |i: usize| f64::from(wave[i].clamp(-1.0, 1.0));
                for i in 1..wave.len() {
                    let (x1, x2) = ((i - 1) as f64, i as f64);
                    ctx.draw(&canvas::Line::new(x1, y(i - 1), x2, y(i), color));
                }
            });
        frame.render_widget(canvas, area);
    }

    /// The volume bar in the bottom border of the player panel, with a space before and after it
    /// (FR-4). The full cells have the color of the played part of the progress bar.
    pub(super) fn volume_line(&self, core: &Core) -> Line<'static> {
        let PlayerSettings { volume, muted, .. } = core.library().player;
        let bar = volume_bar(volume, muted);
        let (full, empty) = bar.split_at(bar.trim_end_matches('▯').len());
        let full = Span::styled(full.to_owned(), self.theme.style(Part::Played));
        Line::from(vec![" ".into(), full, format!("{empty} ").into()])
    }

    /// The text of the player panel, `width` cells wide.
    fn player_text(&self, core: &Core, width: usize) -> String {
        let PlayerSettings { speed, volume, .. } = core.library().player;
        let Some(loaded) = core.player().loaded() else {
            return self.texts.nothing_is_playing.to_owned();
        };
        let symbol = if loaded.paused { '‖' } else { '▶' };
        let left = format!("{symbol} {}", clean(&core.title(&loaded.item)));
        let bar = bar(loaded.position, loaded.length);
        let position = time_text(loaded.position);
        let length = loaded.length.map_or("--:--".to_owned(), time_text);
        let (whole, tenth) = (speed / 10, speed % 10);
        let vol = if core.library().player.muted {
            self.texts.mute.to_owned()
        } else {
            format!("{} {volume}%", self.texts.vol)
        };
        let right = format!("{bar}  {position} / {length}  {whole}.{tenth}x  {vol}");
        spread(&left, &right, width)
    }
}

/// Returns `seconds` as `<m>:<ss>`, or as `<h>:<mm>:<ss>` from one hour on.
fn time_text(seconds: u64) -> String {
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    match hours {
        0 => format!("{minutes}:{seconds:02}"),
        _ => format!("{hours}:{minutes:02}:{seconds:02}"),
    }
}

/// Returns the bar of [`BAR_WIDTH`] cells for a position in an item of `length`, both in seconds.
///
/// The played part is rounded down and never longer than the bar. An unknown length or one of 0
/// gives an empty bar.
fn bar(position: u64, length: Option<u64>) -> String {
    let length = length.filter(|&length| length > 0);
    let played = length.map_or(0, |length| {
        u128::from(position.min(length)) * u128::from(BAR_WIDTH) / u128::from(length)
    });
    (0..u128::from(BAR_WIDTH))
        .map(|cell| if cell < played { '━' } else { '─' })
        .collect()
}

/// The area of the progress bar in the text area `inside` of the player panel, when it starts
/// `offset` cells into it.
pub(super) fn bar_area(inside: Rect, offset: u16) -> Rect {
    let y = inside.bottom().saturating_sub(1);
    let bar = Rect::new(inside.x.saturating_add(offset), y, BAR_WIDTH, 1);
    bar.intersection(inside)
}

/// Returns the volume bar of the player panel (volume-control FR-4): 10 cells, `▮` for every
/// full 10 % of `volume` and `▯` for the rest. While `muted`, all cells are `▯`.
fn volume_bar(volume: u8, muted: bool) -> String {
    let full = if muted { 0 } else { usize::from(volume / 10) };
    "▮".repeat(full) + &"▯".repeat(10 - full)
}

/// Returns the rows of the player panel on a screen `height` rows high (player-wave FR-1): a third
/// of them, rounded down, while an item is `loaded`, and 3 otherwise.
pub(super) fn panel_height(height: u16, loaded: bool) -> u16 {
    if loaded { height / 3 } else { 3 }
}

/// Returns the 16 cells of the sound meter for the band `levels` in dB (charts FR-3): a space below
/// -60 dB, then `▁ ▂ ▃ ▄ ▅ ▆ ▇ █`, one step for each 7.5 dB, with `█` from -7.5 dB on, also
/// above 0 dB.
fn meter(levels: &[f32; 16]) -> String {
    const CELLS: [char; 9] = [' ', '▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    let cell = |level: &f32| {
        // Saturates: -inf and levels below -67.5 dB give a negative step.
        let step = ((level + 67.5) / 7.5).floor() as i32;
        CELLS[usize::try_from(step.clamp(0, 8)).unwrap_or(0)]
    };
    levels.iter().map(cell).collect()
}

/// Returns the position in seconds that a click on the cell `cell` of the progress bar seeks to
/// (easy-controls FR-13): `cell / 20` of `length`, with the cells counted from 0 at the left and
/// the result rounded down. Returns `None` when the length is unknown.
fn bar_seek(cell: u64, length: Option<u64>) -> Option<u64> {
    let seconds = u128::from(length?) * u128::from(cell) / u128::from(BAR_WIDTH);
    // At most `length`, because `cell` is below `BAR_WIDTH`.
    u64::try_from(seconds).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// AC-1: the levels and the cells of the acceptance criterion.
    #[test]
    fn charts_ac_1_levels_have_steps_of_7_5_db() {
        let levels = [
            -70.0, -60.0, -52.5, -45.0, -37.5, -30.0, -22.5, -15.0, -7.5, 0.0, -61.0, -59.0, -8.0,
            -7.0, -3.0, -100.0,
        ];
        assert_eq!(meter(&levels), " ▁▂▃▄▅▆▇██ ▁▇██ ");
    }

    #[test]
    fn charts_fr_3_steps_change_exactly_at_their_limits() {
        for (level, cell) in [
            (f32::NEG_INFINITY, ' '),
            (-60.001, ' '),
            (-60.0, '▁'),
            (-52.501, '▁'),
            (-45.001, '▂'),
            (-37.501, '▃'),
            (-30.001, '▄'),
            (-22.501, '▅'),
            (-15.001, '▆'),
            (-7.501, '▇'),
            (-7.5, '█'),
            (6.0, '█'),
            (f32::INFINITY, '█'),
        ] {
            let expected = cell.to_string().repeat(16);
            assert_eq!(meter(&[level; 16]), expected, "{level}");
        }
    }

    #[test]
    fn volume_control_fr_4_bar_has_a_full_cell_per_full_10_percent() {
        for (volume, full) in [
            (100, 10),
            (95, 9),
            (90, 9),
            (70, 7),
            (45, 4),
            (30, 3),
            (15, 1),
            (10, 1),
            (5, 0),
            (0, 0),
        ] {
            let expected = "▮".repeat(full) + &"▯".repeat(10 - full);
            assert_eq!(volume_bar(volume, false), expected, "{volume}");
        }
    }

    #[test]
    fn volume_control_fr_4_bar_is_empty_while_muted() {
        for volume in [0, 5, 45, 70, 100] {
            assert_eq!(volume_bar(volume, true), "▯".repeat(10), "{volume}");
        }
    }

    #[test]
    fn fr_17_times_have_hours_only_from_one_hour_on() {
        for (seconds, expected) in [
            (0, "0:00"),
            (5, "0:05"),
            (59, "0:59"),
            (60, "1:00"),
            (754, "12:34"),
            (3599, "59:59"),
            (3600, "1:00:00"),
            (3725, "1:02:05"),
            (36_000, "10:00:00"),
            (360_000, "100:00:00"),
        ] {
            assert_eq!(time_text(seconds), expected, "{seconds}");
        }
    }

    #[test]
    fn fr_16_played_part_of_the_bar_is_rounded_down() {
        for (position, length, played) in [
            (0, 2700, 0),
            (134, 2700, 0),
            (135, 2700, 1),
            (754, 2700, 5),
            (2699, 2700, 19),
            (2700, 2700, 20),
            // The length in a file can be wrong.
            (9999, 2700, 20),
            (1, 1, 20),
            (u64::MAX, u64::MAX, 20),
        ] {
            let expected = "━".repeat(played) + &"─".repeat(20 - played);
            assert_eq!(bar(position, Some(length)), expected, "{position}/{length}");
        }
    }

    #[test]
    fn fr_17_bar_is_empty_without_a_length() {
        for length in [None, Some(0)] {
            assert_eq!(bar(5, length), "─".repeat(20), "{length:?}");
        }
    }

    #[test]
    fn player_wave_fr_1_panel_is_a_third_of_the_screen_while_loaded() {
        for (height, rows) in [(24, 8), (25, 8), (26, 8), (27, 9), (30, 10), (100, 33)] {
            assert_eq!(panel_height(height, true), rows, "{height}");
        }
    }

    #[test]
    fn player_wave_fr_1_panel_has_3_rows_with_nothing_loaded() {
        for height in [24, 30, 100, u16::MAX] {
            assert_eq!(panel_height(height, false), 3, "{height}");
        }
    }

    #[test]
    fn easy_controls_fr_13_click_seeks_to_the_share_of_its_cell() {
        for (cell, length, expected) in [
            (5, 2700, 675),
            (0, 2700, 0),
            (1, 2700, 135),
            (19, 2700, 2565),
            // 945.35 and 0.95 seconds, rounded down.
            (7, 2701, 945),
            (19, 1, 0),
            (10, 1, 0),
            (10, 2, 1),
            (19, u64::MAX, u64::MAX / 20 * 19 + 15 * 19 / 20),
        ] {
            assert_eq!(
                bar_seek(cell, Some(length)),
                Some(expected),
                "{cell}/{length}"
            );
        }
    }

    #[test]
    fn easy_controls_fr_13_click_does_nothing_without_a_length() {
        for cell in [0, 5, 19] {
            assert_eq!(bar_seek(cell, None), None, "{cell}");
        }
    }
}
