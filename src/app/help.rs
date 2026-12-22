//! The help dialog.

use ratatui::layout::Size;

use crate::text::Texts;

/// The size of the dialog.
pub(super) const SIZE: Size = Size::new(50, 23);

/// Returns the text of the dialog: one row per key, with the descriptions at the same column.
pub(super) fn text(texts: &Texts) -> String {
    [
        ("1-5", texts.go_to_tab),
        ("Tab", texts.next_tab),
        ("j/k", texts.move_selection),
        ("Enter", texts.open_or_play),
        ("Esc", texts.close_or_go_back),
        ("a", texts.add),
        ("x", texts.remove),
        ("d", texts.download),
        ("Space", texts.pause_or_resume),
        ("h/l", texts.seek),
        ("-/+ m", texts.volume_and_mute),
        ("</>", texts.speed),
        ("p", texts.add_to_list),
        ("J/K", texts.move_item),
        ("e", texts.rename_list),
        ("r", texts.check_for_updates),
        ("/", texts.search),
        ("i", texts.episode_description),
        ("?", texts.toggle_help),
        ("q", texts.quit),
        ("Ctrl+C", texts.quit),
    ]
    .map(|(key, description)| format!("{key:<8}{description}"))
    .join("\n")
}
