//! The dialog that finds an item of the current list by its title.

use ratatui::Frame;
use ratatui::crossterm::event::KeyCode;
use ratatui::layout::Size;
use ratatui::style::Style;
use ratatui::widgets::{List as Rows, ListState};
use unicode_normalization::UnicodeNormalization;

use super::App;
use super::core::Core;
use super::tab::Tab;
use super::ui::{Dialog, Ui};
use crate::widgets::{
    PANEL_MARGIN, clean, draw_dialog, end, list_row, move_selection, select_up_to, visible_rows,
};

/// The size of the dialog.
const SIZE: Size = Size::new(76, 18);
/// The rows of the dialog that show matches: all but the borders, the input and the keys.
const MATCH_ROWS: u16 = SIZE.height - 4;

impl App {
    /// Handles a key while the search dialog is open.
    pub(super) fn handle_search_key(&mut self, code: KeyCode) {
        let matches = self.ui.matches(&self.core);
        let Some(Dialog::Search { input, selection }) = &mut self.ui.dialog else {
            return;
        };
        // Background work may have taken matches away since the last key (FR-13).
        let selected = selection.selected().unwrap_or(0);
        select_up_to(selection, selected, matches.len());
        match code {
            KeyCode::Esc => self.ui.dialog = None,
            KeyCode::Enter => {
                let selected = selection.selected().and_then(|row| matches.get(row));
                if let Some(&(index, _)) = selected {
                    self.ui.dialog = None;
                    self.ui.current_list().select(Some(index));
                }
            }
            KeyCode::Char(c) => {
                input.push(c);
                selection.select(Some(0));
            }
            KeyCode::Backspace => {
                if input.pop().is_some() {
                    selection.select(Some(0));
                }
            }
            _ => move_selection(selection, matches.len(), MATCH_ROWS.into(), code),
        }
    }
}

impl Ui {
    /// Opens the search dialog, unless the content panel shows no item (FR-2).
    pub(super) fn open_search(&mut self, core: &Core) {
        if !self.titles(core).is_empty() {
            self.dialog = Some(Dialog::Search {
                input: String::new(),
                selection: ListState::default().with_selected(Some(0)),
            });
        }
    }

    /// The titles of the list that the content panel shows, at the indices of
    /// [`Ui::current_list`]. The About tab has none.
    fn titles<'a>(&self, core: &'a Core) -> Vec<&'a str> {
        match self.tab {
            Tab::Podcasts => self.podcasts_titles(core),
            Tab::Lists => self.lists_titles(core),
            Tab::Tracks => {
                let tracks = core.library().tracks.iter();
                tracks.map(|track| track.title.as_str()).collect()
            }
            Tab::Downloads => {
                let listed = core.listed_downloads().into_iter();
                listed.map(|item| item.title).collect()
            }
            Tab::About => Vec::new(),
        }
    }

    /// The titles of the open episode list, or else of the podcast list.
    fn podcasts_titles<'a>(&self, core: &'a Core) -> Vec<&'a str> {
        if self.episodes.is_none() {
            let podcasts = core.library().podcasts.iter();
            return podcasts.map(|podcast| podcast.title.as_str()).collect();
        }
        let podcast = self.selected_podcast(core).into_iter();
        let episodes = podcast.flat_map(|podcast| &podcast.episodes);
        episodes.map(|episode| episode.title.as_str()).collect()
    }

    /// The titles of the open list, or else the names in the overview of the lists.
    fn lists_titles<'a>(&self, core: &'a Core) -> Vec<&'a str> {
        let library = core.library();
        if self.items.is_none() {
            return library
                .lists
                .iter()
                .map(|list| list.name.as_str())
                .collect();
        }
        let list = self.selected_list(core).into_iter();
        let items = list.flat_map(|list| &list.items);
        items
            .map(|key| library.item(key).map_or("", |item| item.title))
            .collect()
    }

    /// The items that match the input of the open search dialog, as their index in
    /// [`Ui::current_list`] and their title.
    fn matches<'a>(&self, core: &'a Core) -> Vec<(usize, &'a str)> {
        let Some(Dialog::Search { input, .. }) = &self.dialog else {
            return Vec::new();
        };
        let titles = self.titles(core).into_iter().enumerate();
        titles.filter(|(_, title)| is_match(title, input)).collect()
    }

    /// Draws the search dialog, if it is open.
    pub(super) fn draw_search(&mut self, core: &Core, frame: &mut Frame) {
        let matches = self.matches(core);
        let (texts, theme) = (self.texts, self.theme);
        let Some(Dialog::Search { input, selection }) = &mut self.dialog else {
            return;
        };
        let text_width = usize::from(SIZE.width - PANEL_MARGIN);
        let input = end(&clean(input), text_width - 1);
        let none = if matches.is_empty() {
            texts.no_matches
        } else {
            ""
        };
        // The keys are in the last row, below the matches.
        let gap = "\n".repeat(MATCH_ROWS.into());
        let text = format!("/{input}\n{none}{gap}{}", texts.search_keys);
        let mut area = draw_dialog(frame, SIZE, texts.search, &text, theme);
        if matches.is_empty() {
            return;
        }
        area.y += 1;
        area.height = MATCH_ROWS;
        let selected = selection.selected().unwrap_or(0);
        select_up_to(selection, selected, matches.len());
        let rows = visible_rows(&matches, selection, MATCH_ROWS, |(_, title)| {
            list_row(false, &clean(title), "", text_width)
        });
        let rows = Rows::new(rows).highlight_style(Style::new().reversed());
        frame.render_stateful_widget(rows, area, selection);
    }
}

/// Whether `title` holds every word of `input` (list-search FR-4), so that the item is a match.
///
/// Spaces separate the words, and their order does not matter. Without a word, every title matches.
/// Case and the difference between full-width and half-width characters are ignored (FR-5).
fn is_match(title: &str, input: &str) -> bool {
    let title = normalized(title);
    let input = normalized(input);
    input.split_whitespace().all(|word| title.contains(word))
}

/// Returns `text` as it is shown, in NFKC and lower case.
fn normalized(text: &str) -> String {
    clean(text).nfkc().collect::<String>().to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fr_4_input_without_a_word_matches_every_title() {
        for input in ["", " ", "   "] {
            assert!(is_match("Alpha", input), "{input:?}");
            assert!(is_match("", input), "{input:?}");
        }
    }

    #[test]
    fn fr_4_empty_title_holds_no_word() {
        assert!(!is_match("", "a"));
        assert!(!is_match("  ", "a"));
    }

    #[test]
    fn fr_4_word_may_be_any_part_of_the_title() {
        for input in ["Gamma", "ga", "mm", "ma", "a"] {
            assert!(is_match("Gamma", input), "{input}");
        }
        assert!(!is_match("Gamma", "gm"));
        assert!(!is_match("Gamma", "gammas"));
    }

    #[test]
    fn fr_4_title_must_hold_every_word_in_any_order() {
        assert!(is_match("Rust news", "news rust"));
        assert!(is_match("Rust news", "rust news"));
        assert!(!is_match("Rust and audio", "news rust"));
        assert!(!is_match("Audio news", "news rust"));
    }

    #[test]
    fn fr_4_extra_spaces_make_no_word() {
        assert!(is_match("Rust news", "  news   rust "));
        assert!(!is_match("Rust news", "  audio "));
    }

    /// The stored title may hold line breaks (C-26).
    #[test]
    fn fr_4_line_breaks_in_the_title_do_not_hide_its_words() {
        assert!(is_match("Rust\r\nnews\n", "news rust"));
        assert!(is_match("Rust\nnews", "news rust"));
    }

    #[test]
    fn fr_5_case_is_ignored_on_both_sides() {
        assert!(is_match("RUST", "rust"));
        assert!(is_match("rust", "RUST"));
        assert!(is_match("Émile", "éMILE"));
    }

    #[test]
    fn fr_5_width_is_ignored_on_both_sides() {
        assert!(is_match("ａｂｃ radio", "ABC"));
        assert!(is_match("abc radio", "ＡＢＣ"));
        assert!(is_match("ラジオ", "ﾗｼﾞｵ"));
        assert!(is_match("ﾗｼﾞｵ", "ラジオ"));
        assert!(!is_match("ラジオ", "ﾃﾚﾋﾞ"));
    }

    /// The full-width space that a Japanese input method types is a space in NFKC.
    #[test]
    fn fr_5_full_width_space_separates_words() {
        assert!(is_match("Rust news", "news\u{3000}rust"));
        assert!(is_match("Rust news", "\u{3000}"));
    }
}
