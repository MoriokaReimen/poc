//! The key hints in the status line (easy-controls FR-1 to FR-4).

use super::core::Core;
use super::tab::Tab;
use super::ui::Ui;
use crate::widgets::width;

/// A key and its description in the help dialog.
type Hint = (&'static str, &'static str);

impl Ui {
    /// The hints of the current view, after `? Help` and `q Quit` (FR-2). A dialog does not change
    /// them (FR-4).
    pub(super) fn hints(&self, core: &Core) -> Vec<Hint> {
        let t = self.texts;
        let (enter, add, remove) = (("Enter", t.open_or_play), ("a", t.add), ("x", t.remove));
        match self.tab {
            Tab::Podcasts => self.podcast_hints(core),
            Tab::Lists => self.list_hints(core),
            Tab::Tracks if core.library().tracks.is_empty() => vec![add],
            Tab::Tracks => vec![enter, ("d", t.download), ("p", t.add_to_list), add, remove],
            Tab::Downloads if core.listed_downloads().is_empty() => Vec::new(),
            Tab::Downloads => vec![enter, remove],
            Tab::About => Vec::new(),
        }
    }

    /// The hints of the Podcasts tab and of the episode list.
    fn podcast_hints(&self, core: &Core) -> Vec<Hint> {
        let t = self.texts;
        if self.episodes.is_some() {
            let back = ("Esc", t.close_or_go_back);
            vec![
                ("Enter", t.open_or_play),
                ("d", t.download),
                ("p", t.add_to_list),
                back,
            ]
        } else if core.library().podcasts.is_empty() {
            vec![("a", t.add)]
        } else {
            let check = ("r", t.check_for_updates);
            vec![
                ("Enter", t.open_or_play),
                ("a", t.add),
                ("x", t.remove),
                check,
            ]
        }
    }

    /// The hints of the My Lists tab and of an open list, also an empty one.
    fn list_hints(&self, core: &Core) -> Vec<Hint> {
        let t = self.texts;
        if self.items.is_some() {
            let back = ("Esc", t.close_or_go_back);
            vec![
                ("Enter", t.open_or_play),
                ("J/K", t.move_item),
                ("x", t.remove),
                back,
            ]
        } else if core.library().lists.is_empty() {
            vec![("a", t.add)]
        } else {
            let rename = ("e", t.rename_list);
            vec![
                ("Enter", t.open_or_play),
                ("a", t.add),
                rename,
                ("x", t.remove),
            ]
        }
    }
}

/// Returns `start` (` ? Help  q Quit` in English) followed by as many of `hints` as fit in
/// `max_width` cells, each one as two spaces, its key, a space and its description.
///
/// Hints are left out from the end, whole hints only (FR-3): once one does not fit, none after it
/// is shown, even a shorter one. Widths are counted in terminal cells (C-11).
pub(super) fn hints_line(start: &str, hints: &[(&str, &str)], max_width: usize) -> String {
    let mut line = start.to_owned();
    for (key, description) in hints {
        let longer = format!("{line}  {key} {description}");
        if width(&longer) > max_width {
            break;
        }
        line = longer;
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: &str = " ? Help  q Quit";

    /// The hints of the episode list (FR-2).
    const EPISODES: [(&str, &str); 4] = [
        ("Enter", "Open or play"),
        ("d", "Download"),
        ("p", "Add to a list"),
        ("Esc", "Close or go back"),
    ];

    #[test]
    fn fr_1_no_hints_leave_the_start() {
        assert_eq!(hints_line(START, &[], 79), START);
        assert_eq!(hints_line("", &[], 79), "");
    }

    #[test]
    fn fr_1_hints_follow_with_two_spaces_each() {
        assert_eq!(
            hints_line(START, &[("a", "Add")], 79),
            " ? Help  q Quit  a Add"
        );
        assert_eq!(
            hints_line(START, &[("Enter", "Open or play"), ("x", "Remove")], 79),
            " ? Help  q Quit  Enter Open or play  x Remove"
        );
    }

    /// AC-4: `Esc Close or go back` would end at cell 86.
    #[test]
    fn fr_3_hints_that_do_not_fit_are_left_out() {
        let three = " ? Help  q Quit  Enter Open or play  d Download  p Add to a list";
        let all = format!("{three}  Esc Close or go back");
        assert_eq!(all.len(), 86);
        assert_eq!(hints_line(START, &EPISODES, 79), three);
        assert_eq!(hints_line(START, &EPISODES, 85), three);
        assert_eq!(hints_line(START, &EPISODES, 86), all);
        assert_eq!(hints_line(START, &EPISODES, 200), all);
    }

    #[test]
    fn fr_3_hint_that_just_fits_is_shown() {
        // 15 + 7 cells.
        assert_eq!(
            hints_line(START, &[("a", "Add")], 22),
            " ? Help  q Quit  a Add"
        );
        assert_eq!(hints_line(START, &[("a", "Add")], 21), START);
        assert_eq!(hints_line(START, &[("a", "Add")], 15), START);
    }

    #[test]
    fn fr_3_no_shorter_hint_comes_after_one_that_is_left_out() {
        let hints = [("a", "Add"), ("r", "Check for updates"), ("x", "Remove")];
        // `  r Check for updates` needs 21 cells more than the 22, `  x Remove` only 10.
        assert_eq!(hints_line(START, &hints, 40), " ? Help  q Quit  a Add");
    }

    #[test]
    fn fr_3_full_width_text_counts_two_cells_per_character() {
        let start = " ? ヘルプ  q 終了";
        let hints = [("Enter", "開く・再生"), ("a", "追加"), ("x", "削除")];
        // 17 cells, then 18, 8 and 8.
        let two = " ? ヘルプ  q 終了  Enter 開く・再生  a 追加";
        assert_eq!(hints_line(start, &hints, 51), format!("{two}  x 削除"));
        assert_eq!(hints_line(start, &hints, 50), two);
        assert_eq!(hints_line(start, &hints, 43), two);
        assert_eq!(
            hints_line(start, &hints, 42),
            " ? ヘルプ  q 終了  Enter 開く・再生"
        );
    }
}
