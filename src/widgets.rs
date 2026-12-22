//! Panels, dialogs and list rows. Widths are counted in terminal cells.

use std::iter;

use ratatui::Frame;
use ratatui::buffer::CellWidth;
use ratatui::crossterm::event::KeyCode;
use ratatui::layout::{Position, Rect, Size};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, List, ListState, Padding, Paragraph};
use unicode_normalization::UnicodeNormalization;

use crate::Theme;
use crate::theme::{Part, icon};

/// The size of input and confirmation dialogs.
pub(crate) const DIALOG_SIZE: Size = Size::new(60, 4);
/// The cells of a panel or dialog that its text cannot use: the borders and the space inside them.
pub(crate) const PANEL_MARGIN: u16 = 4;

/// Returns the border of panels and dialogs of `theme`, with `title`.
pub(crate) fn panel(title: &str, theme: Theme) -> Block<'static> {
    let title = format!(" {title} ");
    // `Block` reserves `Line::width` cells for the title and cuts off the rest. These spaces make up
    // for the difference to the drawn width, and are cut off themselves.
    let missing = width(&title).saturating_sub(Line::raw(&title).width());
    let title = title + &" ".repeat(missing);
    Block::bordered()
        .border_type(theme.border_type())
        .border_style(theme.style(Part::Border))
        .title(Line::styled(title, theme.style(Part::Title)))
        .padding(Padding::horizontal(1))
}

/// Returns a list of `rows` in a panel, with the selected row in reversed video.
pub(crate) fn list(title: &str, rows: Vec<String>, theme: Theme) -> List<'static> {
    List::new(rows)
        .block(panel(title, theme))
        .highlight_style(Style::new().reversed())
}

/// Returns a row for each of `items`, for a list that is `height` rows high and drawn with `state`.
///
/// Only rows that can be visible are made with `row`, and the others are empty, so that drawing a
/// long list stays fast. The selected row is always visible (C-5), so all visible rows are less
/// than `height` rows away from it.
pub(crate) fn visible_rows<T>(
    items: impl IntoIterator<Item = T>,
    state: &ListState,
    height: u16,
    row: impl Fn(T) -> String,
) -> Vec<String> {
    let items: Vec<T> = items.into_iter().collect();
    // Drawing the list selects the last item when the selected one is gone.
    let last = items.len().saturating_sub(1);
    let selected = state.selected().unwrap_or(0).min(last);
    let rows = items.into_iter().enumerate();
    rows.map(|(index, item)| {
        if index.abs_diff(selected) < height.into() {
            row(item)
        } else {
            String::new()
        }
    })
    .collect()
}

/// Draws `text` in a dialog of `size` in the center of the screen, over what is already there.
///
/// Returns the area of the text.
pub(crate) fn draw_dialog(
    frame: &mut Frame,
    size: Size,
    title: &str,
    text: &str,
    theme: Theme,
) -> Rect {
    let screen = frame.area();
    // Rounded down when the free rows are odd; `Rect::centered` rounds up.
    let x = screen.width.saturating_sub(size.width) / 2;
    let y = screen.height.saturating_sub(size.height) / 2;
    let area = Rect::from((Position::new(x, y), size)).intersection(screen);
    blank_covered_characters(frame, area);
    frame.render_widget(Clear, area);
    let panel = panel(title, theme);
    let inside = panel.inner(area);
    frame.render_widget(Paragraph::new(text).block(panel), area);
    inside
}

/// Gives every cell without a background or text color those of `theme`, once all is drawn.
///
/// Afterwards, because widgets such as `Clear` and full-width characters reset cells.
pub(crate) fn paint(frame: &mut Frame, theme: Theme) {
    let screen = theme.style(Part::Screen);
    for cell in &mut frame.buffer_mut().content {
        if let Some(fg) = screen.fg.filter(|_| cell.fg == Color::Reset) {
            cell.fg = fg;
        }
        if let Some(bg) = screen.bg.filter(|_| cell.bg == Color::Reset) {
            cell.bg = bg;
        }
    }
}

/// Blanks the full-width characters that reach into `area` from the left.
///
/// The terminal would draw them over the left border.
fn blank_covered_characters(frame: &mut Frame, area: Rect) {
    let Some(x) = area.x.checked_sub(1) else {
        return;
    };
    for y in area.rows().map(|row| row.y) {
        let cell = &mut frame.buffer_mut()[(x, y)];
        if cell.cell_width() > 1 {
            cell.set_symbol(" ");
        }
    }
}

/// The cells that ratatui fills with `text`. `Span::width` differs, for example for Arabic ligatures.
pub(crate) fn width(text: &str) -> usize {
    let span = Span::raw(text);
    let widths = graphemes(&span).into_iter().map(CellWidth::cell_width);
    widths.map(usize::from).sum()
}

/// Returns `text` from outside POC in the form in which it is shown and logged (C-26).
///
/// A space replaces each control character, line break and character that changes the direction of
/// the text after it. Terminals and ratatui disagree on the width of half-width katakana with a
/// mark and of characters with U+FE0F, so the former become full-width and the latter is removed,
/// like soft hyphens.
/// Combining marks are joined with their letter where Unicode has such a character.
pub(crate) fn clean(text: &str) -> String {
    text.chars()
        .filter(|c| !matches!(c, '\u{fe0f}' | '\u{ad}'))
        .map(|c| match c {
            '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => ' ',
            // Each of them stands for one full-width character or combining mark.
            '\u{ff61}'..='\u{ff9f}' => iter::once(c).nfkd().next().unwrap_or(c),
            c if c.is_control() => ' ',
            c => c,
        })
        .nfc()
        .collect()
}

/// Returns `text` if it fits in `max_width` cells, and otherwise its start with `…` as last character.
///
/// The result is narrower than `max_width` when a full-width character would be cut in half.
pub(crate) fn cut(text: &str, max_width: usize) -> String {
    if width(text) <= max_width {
        return text.to_owned();
    }
    let Some(free) = max_width.checked_sub(1) else {
        return String::new();
    };
    let span = Span::raw(text);
    let symbols = graphemes(&span);
    symbols[..count_fitting(symbols.iter(), free)].concat() + "…"
}

/// Returns the rows of `text`, each at most `max_width` cells wide (episode-description FR-18).
///
/// `text` has a `\n` between two rows, and an empty row stays one. A row that is too wide goes on
/// in the next one: from its last space that fits, which is left out, or before or after a
/// full-width character. A word that is wider than a whole row is broken at the end of the row.
pub(crate) fn wrap(text: &str, max_width: usize) -> Vec<String> {
    let rows = text.split('\n');
    rows.flat_map(|row| wrap_row(row, max_width)).collect()
}

/// Returns the rows of `text`, which has no line break, as [`wrap`] does.
fn wrap_row(text: &str, max_width: usize) -> Vec<String> {
    let span = Span::raw(text);
    let symbols = graphemes(&span);
    let mut rest = symbols.as_slice();
    let mut rows = Vec::new();
    loop {
        // At least one, so that it ends.
        let count = count_fitting(rest.iter(), max_width).max(1);
        if count >= rest.len() {
            rows.push(rest.concat());
            return rows;
        }
        let is_break = |index: &usize| {
            rest[*index] == " " || rest[index - 1..=*index].iter().any(|s| s.cell_width() > 1)
        };
        let end = (1..=count).rev().find(is_break).unwrap_or(count);
        rows.push(rest[..end].concat().trim_end_matches(' ').to_owned());
        rest = &rest[end..];
        rest = rest.strip_prefix(&[" "]).unwrap_or(rest);
    }
}

/// Returns the question that `question` makes of `title`, a text from outside POC.
///
/// When it is wider than `max_width` cells, only `title` is cut, so that the rest stays visible.
pub(crate) fn fit_question(
    question: impl Fn(&str) -> String,
    title: &str,
    max_width: usize,
) -> String {
    let free = max_width.saturating_sub(width(&question("")));
    question(&cut(&clean(title), free))
}

/// Returns the longest end of `text` that fits in `max_width` cells, as an input dialog shows it.
pub(crate) fn end(text: &str, max_width: usize) -> String {
    let span = Span::raw(text);
    let symbols = graphemes(&span);
    let count = count_fitting(symbols.iter().rev(), max_width);
    symbols[symbols.len() - count..].concat()
}

/// The characters of `text` as ratatui draws them, one after the other.
fn graphemes<'a>(text: &'a Span) -> Vec<&'a str> {
    let graphemes = text.styled_graphemes(Style::new());
    graphemes.map(|grapheme| grapheme.symbol).collect()
}

/// How many of `symbols`, from the first one on, fit in `free` cells.
fn count_fitting<'a>(symbols: impl Iterator<Item = &'a &'a str>, mut free: usize) -> usize {
    symbols
        .map_while(|symbol| {
            free = free.checked_sub(symbol.cell_width().into())?;
            Some(())
        })
        .count()
}

/// Returns a list row that is exactly `row_width` cells wide.
///
/// It holds `●` if `marked` or a space, a space, `title`, and `right` at its end. `title` is cut
/// so that at least two spaces are before `right`; an empty `right` takes no space.
pub(crate) fn list_row(marked: bool, title: &str, right: &str, row_width: usize) -> String {
    let marker = if marked { icon::NEW } else { ' ' };
    marker_row(marker, title, right, row_width)
}

/// Returns the row of a track, like [`list_row`] but with the marker `♪` (scifi-theme FR-9).
pub(crate) fn track_row(title: &str, right: &str, row_width: usize) -> String {
    marker_row(icon::TRACK, title, right, row_width)
}

fn marker_row(marker: char, title: &str, right: &str, row_width: usize) -> String {
    spread(&format!("{marker} {title}"), right, row_width)
}

/// Returns `left` and `right` at the two ends of a row that is exactly `row_width` cells wide.
///
/// `left` is cut so that at least two spaces are before `right`; an empty `right` takes no space.
pub(crate) fn spread(left: &str, right: &str, row_width: usize) -> String {
    let right = match right {
        "" => String::new(),
        right => format!("  {right}"),
    };
    let free = row_width.saturating_sub(width(&right));
    let left = cut(left, free);
    let gap = " ".repeat(free.saturating_sub(width(&left)));
    format!("{left}{gap}{right}")
}

/// Moves the selection of a list with `count` items, of which `page` rows are visible, when
/// `code` is a key for that (see [`next_selection`]).
pub(crate) fn move_selection(list: &mut ListState, count: usize, page: usize, code: KeyCode) {
    let selected = list.selected().unwrap_or(0);
    if let Some(selected) = next_selection(selected, count, page, code) {
        list.select(Some(selected));
    }
}

/// Returns the selection after `code` in a list of `count` items, of which `page` rows are
/// visible, or `None` when `code` is no key that moves the selection.
///
/// `j`/`Down` and `k`/`Up` move by one item, `PageDown` and `PageUp` by `page` items
/// (easy-controls FR-6), `Home` and `End` go to the first and the last item (FR-7). The selection
/// stops at the first and the last item (C-5); an empty list keeps 0.
pub(crate) fn next_selection(
    selected: usize,
    count: usize,
    page: usize,
    code: KeyCode,
) -> Option<usize> {
    let last = count.saturating_sub(1);
    let target = match code {
        KeyCode::Char('j') | KeyCode::Down => selected.saturating_add(1),
        KeyCode::Char('k') | KeyCode::Up => selected.saturating_sub(1),
        KeyCode::PageDown => selected.saturating_add(page),
        KeyCode::PageUp => selected.saturating_sub(page),
        KeyCode::Home => 0,
        KeyCode::End => last,
        _ => return None,
    };
    Some(target.min(last))
}

/// Selects the row at `index`, or the last one when the list has only `count` rows.
pub(crate) fn select_up_to(list: &mut ListState, index: usize, count: usize) {
    list.select(Some(index.min(count.saturating_sub(1))));
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use ratatui::buffer::Buffer;
    use ratatui::widgets::StatefulWidget;

    use super::*;

    /// Draws a list of `count` items with 5 visible rows, once with every row made and once with
    /// [`visible_rows`], after each of these selections, and expects the same.
    fn assert_same_rows(count: usize, selections: &[Option<usize>]) {
        let area = Rect::new(0, 0, 6, 5);
        let mut states = [ListState::default(), ListState::default()];
        for selection in selections {
            let [all, visible] = states.each_mut().map(|state| {
                state.select(*selection);
                state
            });
            let rows = visible_rows(0..count, visible, area.height, |i| i.to_string());
            let mut buffers = [Buffer::empty(area), Buffer::empty(area)];
            let all_rows = List::new((0..count).map(|i| i.to_string()));
            StatefulWidget::render(all_rows, area, &mut buffers[0], all);
            StatefulWidget::render(List::new(rows), area, &mut buffers[1], visible);
            assert_eq!(buffers[0], buffers[1], "{count} items, {selection:?}");
        }
    }

    #[test]
    fn c_5_every_visible_row_is_made() {
        let down = (0..40).map(Some);
        let up = (0..40).rev().map(Some);
        let jumps = [Some(20), Some(39), Some(0), Some(35), Some(31), None];
        let selections: Vec<_> = down.chain(up).chain(jumps).collect();
        assert_same_rows(40, &selections);
        assert_same_rows(3, &[Some(0), Some(2), None]);
        assert_same_rows(0, &[Some(0), None]);
    }

    #[test]
    fn c_5_rows_are_made_when_the_selected_item_is_gone() {
        assert_same_rows(40, &[Some(60), Some(usize::MAX)]);
    }

    #[test]
    fn rows_far_from_the_selection_are_not_made() {
        let made = RefCell::new(Vec::new());
        let state = ListState::default().with_selected(Some(1000));
        let rows = visible_rows(0..2000, &state, 3, |index| {
            made.borrow_mut().push(index);
            String::new()
        });
        assert_eq!(rows.len(), 2000);
        assert_eq!(made.into_inner(), [998, 999, 1000, 1001, 1002]);
    }

    /// Where a list of 40 items with 17 visible rows goes from each start.
    #[test]
    fn easy_controls_fr_6_page_keys_move_by_the_visible_rows() {
        for (selected, code, expected) in [
            (0, KeyCode::PageDown, 17),
            (17, KeyCode::PageDown, 34),
            (34, KeyCode::PageDown, 39),
            (39, KeyCode::PageDown, 39),
            (39, KeyCode::PageUp, 22),
            (22, KeyCode::PageUp, 5),
            (5, KeyCode::PageUp, 0),
            (0, KeyCode::PageUp, 0),
        ] {
            assert_eq!(
                next_selection(selected, 40, 17, code),
                Some(expected),
                "{code:?} from {selected}"
            );
        }
    }

    #[test]
    fn easy_controls_fr_6_page_larger_than_the_list_stops_at_its_ends() {
        assert_eq!(next_selection(0, 3, 17, KeyCode::PageDown), Some(2));
        assert_eq!(next_selection(2, 3, 17, KeyCode::PageUp), Some(0));
        assert_eq!(next_selection(1, 3, 1, KeyCode::PageDown), Some(2));
        assert_eq!(next_selection(1, 3, 1, KeyCode::PageUp), Some(0));
        assert_eq!(next_selection(0, 1, 17, KeyCode::PageDown), Some(0));
    }

    #[test]
    fn easy_controls_fr_7_home_and_end_go_to_the_first_and_the_last_item() {
        for selected in [0, 7, 39] {
            assert_eq!(next_selection(selected, 40, 17, KeyCode::Home), Some(0));
            assert_eq!(next_selection(selected, 40, 17, KeyCode::End), Some(39));
        }
    }

    #[test]
    fn easy_controls_every_move_in_an_empty_list_keeps_0() {
        for code in [
            KeyCode::Char('j'),
            KeyCode::Down,
            KeyCode::Char('k'),
            KeyCode::Up,
            KeyCode::PageDown,
            KeyCode::PageUp,
            KeyCode::Home,
            KeyCode::End,
        ] {
            assert_eq!(next_selection(0, 0, 17, code), Some(0), "{code:?}");
        }
    }

    #[test]
    fn c_5_single_steps_stop_at_the_ends() {
        assert_eq!(next_selection(0, 3, 17, KeyCode::Char('j')), Some(1));
        assert_eq!(next_selection(2, 3, 17, KeyCode::Down), Some(2));
        assert_eq!(next_selection(2, 3, 17, KeyCode::Char('k')), Some(1));
        assert_eq!(next_selection(0, 3, 17, KeyCode::Up), Some(0));
    }

    #[test]
    fn easy_controls_other_keys_do_not_move_the_selection() {
        for code in [
            KeyCode::Enter,
            KeyCode::Tab,
            KeyCode::BackTab,
            KeyCode::Char('J'),
            KeyCode::Char(' '),
        ] {
            assert_eq!(next_selection(1, 3, 17, code), None, "{code:?}");
        }
    }

    #[test]
    fn c_26_each_control_character_becomes_a_space() {
        assert_eq!(clean("a\u{1b}[1m\r\nb\tc\u{85}"), "a [1m  b c ");
        assert_eq!(clean("日本語 • é"), "日本語 • é");
        assert_eq!(clean(""), "");
    }

    #[test]
    fn c_26_line_separators_and_reordering_characters_become_spaces() {
        for c in "\u{2028}\u{2029}\u{202a}\u{202b}\u{202c}\u{202d}\u{202e}\u{2066}\u{2067}\u{2068}\u{2069}".chars() {
            assert_eq!(clean(&format!("a{c}b")), "a b", "{c:?}");
        }
        // Their neighbors are no controls.
        assert_eq!(
            clean("\u{2027}\u{202f}\u{2065}"),
            "\u{2027}\u{202f}\u{2065}"
        );
    }

    #[test]
    fn c_26_text_is_shown_in_its_normal_form() {
        for (text, expected) in [
            ("ﾗｼﾞｵ", "ラジオ"),
            ("ﾊﾟ｡｢ｱｰ｣", "パ。「アー」"),
            ("カﾞ", "ガ"),
            ("か\u{3099}", "が"),
            ("e\u{301}", "é"),
            ("🎙\u{fe0f} Talk", "🎙 Talk"),
            ("Pod\u{ad}cast\u{ad}", "Podcast"),
            ("ＡＢＣ①", "ＡＢＣ①"),
            ("👨‍👩‍👧 🇯🇵 لا", "👨‍👩‍👧 🇯🇵 لا"),
            ("ﾞ", "\u{3099}"),
        ] {
            assert_eq!(clean(text), expected, "{text:?}");
        }
    }

    /// ratatui draws the two letters of `لا` in a cell each.
    #[test]
    fn c_11_text_is_as_wide_as_ratatui_draws_it() {
        assert_eq!(list_row(false, "لا", "3", 10), "  لا     3");
        assert_eq!(cut("لالا", 3), "لا…");
        assert_eq!(end("لالا", 3), "الا");
    }

    #[test]
    fn c_12_text_that_fits_is_not_cut() {
        for (text, width) in [("", 0), ("", 5), ("  ", 2), ("abc", 3), ("日本語", 6)] {
            assert_eq!(cut(text, width), text, "{width}");
        }
    }

    #[test]
    fn c_12_longer_text_ends_with_an_ellipsis() {
        assert_eq!(cut("abcd", 3), "ab…");
        assert_eq!(cut("abcd", 1), "…");
        assert_eq!(cut("abcd", 0), "");
        assert_eq!(cut("日本語", 5), "日本…");
    }

    #[test]
    fn c_11_full_width_characters_are_not_cut_in_half() {
        assert_eq!(cut("日本語", 4), "日…");
        assert_eq!(cut("日本語", 2), "…");
        assert_eq!(end("日本語", 5), "本語");
        assert_eq!(end("日本語", 1), "");
    }

    #[test]
    fn c_25_input_shows_its_end() {
        assert_eq!(end("", 3), "");
        assert_eq!(end("abc", 3), "abc");
        assert_eq!(end("abcd", 3), "bcd");
        assert_eq!(end("abcd", 0), "");
        assert_eq!(end("日本語", 4), "本語");
    }

    #[test]
    fn episode_description_fr_18_text_without_words_has_no_words() {
        for text in ["", " "] {
            assert_eq!(wrap(text, 5).concat().trim(), "", "{text:?}");
        }
    }

    #[test]
    fn episode_description_fr_18_rows_that_fit_are_kept() {
        assert_eq!(wrap("abcde", 5), ["abcde"]);
        assert_eq!(wrap("ab cd", 5), ["ab cd"]);
        assert_eq!(wrap("a\n\nb", 5), ["a", "", "b"]);
    }

    #[test]
    fn episode_description_fr_18_row_is_broken_at_a_space() {
        assert_eq!(wrap("ab cd ef", 5), ["ab cd", "ef"]);
        assert_eq!(wrap("ab cd ef", 6), ["ab cd", "ef"]);
        assert_eq!(wrap("ab cdef", 5), ["ab", "cdef"]);
        assert_eq!(wrap("abcde f", 5), ["abcde", "f"]);
        assert_eq!(wrap("ab cd ef\ngh", 5), ["ab cd", "ef", "gh"]);
    }

    #[test]
    fn episode_description_fr_18_row_is_broken_beside_a_full_width_character() {
        assert_eq!(wrap("日本語日", 4), ["日本", "語日"]);
        // The third one would be cut in half (C-11).
        assert_eq!(wrap("日本語日", 5), ["日本", "語日"]);
        assert_eq!(wrap("ab 日本 cd", 6), ["ab 日", "本 cd"]);
        assert_eq!(wrap("abcd日", 5), ["abcd", "日"]);
        assert_eq!(wrap("日abcd", 5), ["日", "abcd"]);
        assert_eq!(wrap("日本 語", 4), ["日本", "語"]);
    }

    #[test]
    fn episode_description_fr_18_long_word_is_broken_at_the_end_of_the_row() {
        assert_eq!(wrap("abcdefghijkl", 5), ["abcde", "fghij", "kl"]);
        assert_eq!(wrap("abcdefg hi", 5), ["abcde", "fg hi"]);
        assert_eq!(wrap("ab cdefghi", 5), ["ab", "cdefg", "hi"]);
    }

    /// Several characters that are drawn as one stay together.
    #[test]
    fn episode_description_fr_18_joined_characters_are_not_broken() {
        let family = "👨‍👩‍👧";
        assert_eq!(
            wrap(&family.repeat(3), 4),
            [family.repeat(2), family.to_owned()]
        );
    }

    #[test]
    fn c_24_row_has_a_marker_a_title_and_a_right_hand_text() {
        assert_eq!(list_row(false, "Alpha", "3", 12), "  Alpha    3");
        assert_eq!(list_row(true, "Alpha", "3", 12), "● Alpha    3");
        assert_eq!(list_row(false, "Alpha", "", 12), "  Alpha     ");
        assert_eq!(list_row(false, "日本", "3", 12), "  日本     3");
    }

    #[test]
    fn c_24_two_spaces_are_before_the_right_hand_text() {
        assert_eq!(list_row(false, "1234567", "3", 12), "  1234567  3");
        assert_eq!(list_row(false, "12345678", "3", 12), "  123456…  3");
        assert_eq!(list_row(false, "1234567890", "", 12), "  1234567890");
        assert_eq!(list_row(false, "12345678901", "", 12), "  123456789…");
        // `日本語…` would be one cell too wide here.
        assert_eq!(list_row(false, "日本語日本", "3", 11), "  日本…   3");
    }

    #[test]
    fn scifi_theme_fr_8_new_marker_is_a_full_circle() {
        assert_eq!(list_row(true, "", "", 4), "●   ");
        assert_eq!(list_row(true, "Alpha", "", 8), "● Alpha ");
        assert_eq!(list_row(true, "日本", "3", 12), "● 日本     3");
    }

    #[test]
    fn scifi_theme_fr_9_track_has_a_note_as_marker() {
        assert_eq!(track_row("T1", "✓ downloaded", 18), "♪ T1  ✓ downloaded");
        assert_eq!(track_row("T1", "", 8), "♪ T1    ");
        assert_eq!(track_row("", "", 4), "♪   ");
        assert_eq!(track_row("  ", "", 4), "♪   ");
        assert_eq!(track_row("12345678", "3", 12), "♪ 123456…  3");
        assert_eq!(track_row("日本語日本", "3", 11), "♪ 日本…   3");
    }

    /// The icons and the banner take one cell each in this app, as in ratatui.
    #[test]
    fn scifi_theme_icons_are_one_cell_wide() {
        for icon in [
            "●", "♪", "○", "↓", "✗", "✓", "◢", "◣", "═", "║", "╔", "╗", "╚", "╝",
        ] {
            assert_eq!(width(icon), 1, "{icon}");
        }
        assert_eq!(width("◢ POC ◣"), 7);
        assert_eq!(
            list_row(false, "Alpha", "✓ downloaded", 21),
            "  Alpha  ✓ downloaded"
        );
    }
}
