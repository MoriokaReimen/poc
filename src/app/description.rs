//! The dialog that shows the description of an episode.

use ratatui::Frame;
use ratatui::crossterm::event::KeyCode;
use ratatui::layout::Size;

use super::App;
use super::notice::load_reason;
use super::ui::{Dialog, Ui};
use crate::widgets::{PANEL_MARGIN, clean, cut, draw_dialog, next_selection, wrap};
use crate::{Action, ItemKey, LoadError};

/// The size of the dialog.
const SIZE: Size = Size::new(76, 18);
/// The cells of a row of the text.
const TEXT_WIDTH: usize = (SIZE.width - PANEL_MARGIN) as usize;
/// The rows of the dialog that show the text: all but the borders and the row of the keys.
const TEXT_ROWS: usize = (SIZE.height - 3) as usize;

impl App {
    /// Opens the dialog for `item` and loads its description, unless it is a track (FR-1, FR-2).
    pub(super) fn open_description(&mut self, item: ItemKey) -> Vec<Action> {
        let ItemKey::Episode { podcast, id } = &item else {
            return Vec::new();
        };
        let action = Action::LoadDescription {
            url: podcast.clone(),
            id: id.clone(),
        };
        self.ui.dialog = Some(Dialog::Description {
            title: self.core.title(&item),
            item,
            rows: None,
            offset: 0,
        });
        vec![action]
    }

    /// Shows the description of the episode `id` of the podcast at `url` if the open dialog waits
    /// for it (FR-6), or why it cannot be loaded (FR-7).
    pub(super) fn description_loaded(
        &mut self,
        url: String,
        id: String,
        result: Result<Option<String>, LoadError>,
    ) -> Vec<Action> {
        let episode = ItemKey::Episode {
            podcast: url.clone(),
            id,
        };
        let waiting = self.ui.waiting_rows(&episode);
        match result {
            Ok(text) => {
                if let Some(rows) = waiting {
                    *rows = Some(text.map_or_else(Vec::new, |text| wrap(&text, TEXT_WIDTH)));
                }
                Vec::new()
            }
            Err(error) => {
                if waiting.is_some() {
                    self.ui.dialog = None;
                }
                self.show_error(move |texts| (texts.cannot_load)(&url, &load_reason(texts, &error)))
            }
        }
    }

    /// Handles a key while the dialog is open.
    pub(super) fn handle_description_key(&mut self, code: KeyCode) {
        let Some(Dialog::Description { rows, offset, .. }) = &mut self.ui.dialog else {
            return;
        };
        if matches!(code, KeyCode::Esc | KeyCode::Char('i')) {
            self.ui.dialog = None;
            return;
        }
        // The last offset shows the last row of the text in the last visible row (FR-19).
        let offsets = (rows.as_ref().map_or(0, Vec::len) + 1).saturating_sub(TEXT_ROWS);
        *offset = next_selection(*offset, offsets, TEXT_ROWS, code).unwrap_or(*offset);
    }
}

impl Ui {
    /// The rows of the open dialog if it is the one of `episode` and still loading.
    fn waiting_rows(&mut self, episode: &ItemKey) -> Option<&mut Option<Vec<String>>> {
        match &mut self.dialog {
            Some(Dialog::Description { item, rows, .. }) if item == episode && rows.is_none() => {
                Some(rows)
            }
            _ => None,
        }
    }

    /// Draws the dialog, if it is open.
    pub(super) fn draw_description(&self, frame: &mut Frame) {
        let texts = self.texts;
        let Some(Dialog::Description {
            title,
            rows,
            offset,
            ..
        }) = &self.dialog
        else {
            return;
        };
        let visible = match rows {
            None => texts.loading_description.to_owned(),
            Some(rows) if rows.is_empty() => texts.no_description.to_owned(),
            Some(rows) => {
                let end = rows.len().min(offset + TEXT_ROWS);
                rows[*offset..end].join("\n")
            }
        };
        // The keys are in the last row, below the text.
        let gap = "\n".repeat(TEXT_ROWS - visible.matches('\n').count());
        let text = format!("{visible}{gap}{}", texts.description_keys);
        let title = cut(&clean(title), TEXT_WIDTH);
        draw_dialog(frame, SIZE, &title, &text, self.theme);
    }
}
