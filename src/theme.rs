//! The colors and border characters of each theme, in one place.

use ratatui::style::{Color, Style};
use ratatui::widgets::BorderType;

use crate::Theme;

/// The banner at the end of row 1 in the `scifi` theme (FR-6).
pub(crate) const BANNER: &str = "◢ POC ◣";

/// The accent color of the `scifi` theme: borders and titles.
pub(crate) const CYAN: Color = Color::Rgb(0, 229, 255);
const BACKGROUND: Color = Color::Rgb(10, 14, 26);
const TEXT: Color = Color::Rgb(200, 211, 245);
const MAGENTA: Color = Color::Rgb(255, 43, 214);
const RED: Color = Color::Rgb(255, 85, 85);

/// The icons of every theme (FR-8 to FR-10). Each one takes one cell.
pub(crate) mod icon {
    /// A new episode, or a podcast with new episodes.
    pub(crate) const NEW: char = '●';
    /// A track, wherever it is listed.
    pub(crate) const TRACK: char = '♪';
    /// A queued download.
    pub(crate) const QUEUED: &str = "○";
    /// A running download.
    pub(crate) const DOWNLOADING: &str = "↓";
    /// A failed download.
    pub(crate) const FAILED: &str = "✗";
    /// A downloaded or played file.
    pub(crate) const DONE: &str = "✓";
}

/// A part of the screen whose look depends on the theme.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Part {
    /// Every cell, below all other styles: the background and the color of text without another
    /// color (FR-1).
    Screen,
    /// The border lines of panels and dialogs (FR-2).
    Border,
    /// Panel and dialog titles (FR-3).
    Title,
    /// The numbers `1` to `5` in the tab bar (FR-3).
    TabNumber,
    /// The played part `━` of the progress bar in the player panel (FR-5).
    Played,
    /// An error message in the status line (FR-7).
    Error,
    /// [`BANNER`] (FR-6).
    Banner,
    /// The sound meter in the player panel (charts FR-4).
    Meter,
}

/// The style of `part` in the `scifi` theme.
fn scifi_style(part: Part) -> Style {
    match part {
        Part::Title => Style::new().fg(CYAN).bold(),
        Part::Screen => Style::new().fg(TEXT).bg(BACKGROUND),
        Part::Border => Style::new().fg(CYAN),
        Part::TabNumber | Part::Played | Part::Banner | Part::Meter => Style::new().fg(MAGENTA),
        Part::Error => Style::new().fg(RED),
    }
}

impl Theme {
    /// The style of `part` in this theme. In `dark` and `light`, only [`Part::Title`] and
    /// [`Part::Meter`] have a color, the accent color (C-10); everything else keeps the colors of
    /// the terminal.
    pub(crate) fn style(self, part: Part) -> Style {
        if self == Self::Scifi {
            return scifi_style(part);
        }
        match part {
            Part::Title | Part::Meter => Style::new().fg(self.accent()),
            _ => Style::new(),
        }
    }

    /// The border characters of panels and dialogs: double lines in `scifi`, rounded corners
    /// otherwise (C-7).
    pub(crate) fn border_type(self) -> BorderType {
        match self {
            Self::Scifi => BorderType::Double,
            Self::Dark | Self::Light => BorderType::Rounded,
        }
    }

    /// The column, counted from 0, at which [`BANNER`] starts in row 1 of a screen `width` cells
    /// wide, so that its last character is at column `W`-1 (counted from 1).
    ///
    /// `tabs_width` is the column, counted from 1, of the last character of the tab bar, without
    /// the space after the last tab title. Returns `None` in `dark` and `light`, and when fewer
    /// than two spaces would be left between that character and the banner.
    pub(crate) fn banner_x(self, tabs_width: u16, width: u16) -> Option<u16> {
        // The banner and the empty column after it.
        let x = width.checked_sub(BANNER.chars().count() as u16 + 1)?;
        (self == Self::Scifi && x >= tabs_width.saturating_add(2)).then_some(x)
    }
}

#[cfg(test)]
mod tests {
    use ratatui::style::{Color, Modifier};

    use super::*;

    const BACKGROUND: Color = Color::Rgb(10, 14, 26);
    const TEXT: Color = Color::Rgb(200, 211, 245);
    const CYAN: Color = Color::Rgb(0, 229, 255);
    const MAGENTA: Color = Color::Rgb(255, 43, 214);
    const RED: Color = Color::Rgb(255, 85, 85);

    #[test]
    fn fr_1_scifi_screen_has_a_background_and_a_text_color() {
        assert_eq!(
            Theme::Scifi.style(Part::Screen),
            Style::new().fg(TEXT).bg(BACKGROUND)
        );
    }

    #[test]
    fn fr_2_scifi_borders_are_double_lines_in_cyan() {
        assert_eq!(Theme::Scifi.border_type(), BorderType::Double);
        assert_eq!(Theme::Scifi.style(Part::Border), Style::new().fg(CYAN));
    }

    #[test]
    fn fr_3_scifi_titles_are_bold_and_cyan_and_tab_numbers_magenta() {
        let title = Theme::Scifi.style(Part::Title);
        assert_eq!(title.fg, Some(CYAN));
        assert!(title.add_modifier.contains(Modifier::BOLD), "{title:?}");
        assert_eq!(
            Theme::Scifi.style(Part::TabNumber),
            Style::new().fg(MAGENTA)
        );
    }

    #[test]
    fn fr_5_fr_6_fr_7_scifi_accents() {
        assert_eq!(Theme::Scifi.style(Part::Played), Style::new().fg(MAGENTA));
        assert_eq!(Theme::Scifi.style(Part::Banner), Style::new().fg(MAGENTA));
        assert_eq!(Theme::Scifi.style(Part::Error), Style::new().fg(RED));
    }

    /// No background, no bold and no reversed video in any part: C-10 adds the reversed video for
    /// the selection, not the theme.
    #[test]
    fn fr_1_scifi_never_reverses_or_sets_another_background() {
        for part in [
            Part::Border,
            Part::Title,
            Part::TabNumber,
            Part::Played,
            Part::Error,
            Part::Banner,
        ] {
            let style = Theme::Scifi.style(part);
            assert_eq!(style.bg, None, "{part:?}");
            assert!(!style.add_modifier.contains(Modifier::REVERSED), "{part:?}");
        }
    }

    #[test]
    fn ac_6_dark_and_light_look_as_before() {
        for (theme, accent) in [(Theme::Dark, Color::Cyan), (Theme::Light, Color::Blue)] {
            assert_eq!(theme.border_type(), BorderType::Rounded, "{theme:?}");
            assert_eq!(
                theme.style(Part::Title),
                Style::new().fg(accent),
                "{theme:?}"
            );
            for part in [
                Part::Screen,
                Part::Border,
                Part::TabNumber,
                Part::Played,
                Part::Error,
                Part::Banner,
            ] {
                assert_eq!(theme.style(part), Style::new(), "{theme:?} {part:?}");
            }
        }
    }

    #[test]
    fn fr_6_banner_ends_one_column_before_the_right_edge() {
        // Columns 73 to 79 of 80, after the English tab bar that ends at column 57.
        assert_eq!(Theme::Scifi.banner_x(57, 80), Some(72));
        // AC-3: the Japanese tab bar ends at column 67.
        assert_eq!(Theme::Scifi.banner_x(67, 80), Some(72));
        assert_eq!(Theme::Scifi.banner_x(57, 100), Some(92));
    }

    #[test]
    fn fr_6_banner_needs_two_spaces_after_the_tabs() {
        // Two spaces in columns 71 and 72.
        assert_eq!(Theme::Scifi.banner_x(70, 80), Some(72));
        assert_eq!(Theme::Scifi.banner_x(71, 80), None);
        // about-tab AC-12: the Japanese tabs with About end at column 76.
        assert_eq!(Theme::Scifi.banner_x(76, 80), None);
        assert_eq!(Theme::Scifi.banner_x(80, 80), None);
        assert_eq!(Theme::Scifi.banner_x(200, 80), None);
    }

    #[test]
    fn fr_6_banner_fits_without_tabs() {
        assert_eq!(Theme::Scifi.banner_x(0, 80), Some(72));
        // Columns 1 and 2 count as the two spaces; `◢ POC ◣` and the empty column at the right edge.
        assert_eq!(Theme::Scifi.banner_x(0, 10), Some(2));
        assert_eq!(Theme::Scifi.banner_x(0, 9), None);
        assert_eq!(Theme::Scifi.banner_x(0, 7), None);
        assert_eq!(Theme::Scifi.banner_x(0, 0), None);
    }

    #[test]
    fn fr_6_dark_and_light_have_no_banner() {
        for theme in [Theme::Dark, Theme::Light] {
            assert_eq!(theme.banner_x(0, 80), None, "{theme:?}");
            assert_eq!(theme.banner_x(57, 80), None, "{theme:?}");
        }
    }
}
