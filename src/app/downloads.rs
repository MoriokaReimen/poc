//! The Downloads tab.

use ratatui::Frame;
use ratatui::crossterm::event::KeyCode;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::widgets::{List, Paragraph};

use super::App;
use super::charts::{sparkline, speed_text, storage_text};
use super::core::Core;
use super::ui::{Dialog, Ui, guided};
use crate::library::Item;
use crate::queue::{DownloadState, progress_gauge, progress_text, size_text};
use crate::theme::icon;
use crate::widgets::{clean, list_row, move_selection, panel, spread, track_row, width};
use crate::{Action, ItemKey};

impl App {
    /// Handles a key of the Downloads tab while no dialog is open.
    pub(super) fn handle_downloads_key(&mut self, code: KeyCode) -> Vec<Action> {
        match code {
            KeyCode::Enter | KeyCode::Char('d' | 'p') => self.handle_download_key(code),
            KeyCode::Char('x') => self.remove_selected_download(),
            _ => {
                let count = self.core.listed_downloads().len();
                let page = self.ui.page(&self.core);
                move_selection(&mut self.ui.downloads, count, page, code);
                Vec::new()
            }
        }
    }

    /// Handles a key for the selected item, and keeps it selected when that moves its row.
    fn handle_download_key(&mut self, code: KeyCode) -> Vec<Action> {
        let Some(item) = self.ui.selected_download(&self.core).map(|item| item.key) else {
            return Vec::new();
        };
        let actions = self.handle_item_key(code, item.clone(), None);
        self.ui.reselect_download(&self.core, &item);
        actions
    }

    /// Cancels or forgets the selected download, or asks whether to delete the selected file.
    fn remove_selected_download(&mut self) -> Vec<Action> {
        let Some(item) = self.ui.selected_download(&self.core) else {
            return Vec::new();
        };
        let (key, title) = (item.key, item.title.to_owned());
        if let Some(file) = item.state.file.clone() {
            self.ui.dialog = Some(Dialog::DeleteFile { title, file });
            return Vec::new();
        }
        self.core.cancel(&key)
    }
}

impl Ui {
    /// The item that is selected in the Downloads tab.
    pub(super) fn selected_download<'a>(&self, core: &'a Core) -> Option<Item<'a>> {
        let selected = self.downloads.selected()?;
        core.listed_downloads().into_iter().nth(selected)
    }

    /// Selects `item` again after its row may have moved. If it is gone, the row stays selected.
    ///
    /// So `x` never cancels another download because one has just finished.
    pub(super) fn reselect_download(&mut self, core: &Core, item: &ItemKey) {
        let listed = core.listed_downloads();
        if let Some(index) = listed.iter().position(|listed| listed.key == *item) {
            self.downloads.select(Some(index));
        }
    }

    /// The state of `item` as an episode row shows it, or `None` when there is nothing to show.
    pub(super) fn state_text(&self, core: &Core, item: &Item) -> Option<String> {
        let texts = self.texts;
        let (icon, text) = match core.download_state(&item.key) {
            Some(DownloadState::Queued) => (icon::QUEUED, texts.queued.to_owned()),
            Some(DownloadState::Running { received, total }) => {
                (icon::DOWNLOADING, progress_text(received, total))
            }
            Some(DownloadState::Failed) => (icon::FAILED, texts.failed.to_owned()),
            None => {
                item.state.file.as_ref()?;
                let played = item.state.played_at.is_some();
                let text = if played {
                    texts.played
                } else {
                    texts.downloaded
                };
                (icon::DONE, text.to_owned())
            }
        };
        Some(format!("{icon} {text}"))
    }

    /// Draws the Downloads tab: the list, or what to do while it is empty, on all rows but the
    /// last three, then an empty row and the speed and storage charts (charts FR-5).
    pub(super) fn draw_downloads(&mut self, core: &Core, frame: &mut Frame, area: Rect) {
        let texts = self.texts;
        let block = panel(texts.downloads, self.theme);
        let inside = block.inner(area);
        frame.render_widget(block, area);
        let [rows, _, speed, storage] = inside.layout(&Layout::vertical([
            Constraint::Fill(1),
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(1),
        ]));
        self.hits.list = rows;
        let text_width = usize::from(inside.width);
        let listed = core.listed_downloads();
        if listed.is_empty() {
            let text = guided(texts.no_downloads, texts.downloads_guide);
            frame.render_widget(Paragraph::new(text), rows);
        } else {
            let rows_text = listed.iter().map(|item| {
                let right = self.download_text(core, item).unwrap_or_default();
                item_row(item, &right, text_width)
            });
            let list =
                List::new(rows_text.collect::<Vec<_>>()).highlight_style(Style::new().reversed());
            frame.render_stateful_widget(list, rows, &mut self.downloads);
        }
        let seconds = core.speeds();
        let speed_row = spread(
            &chart_label(texts.speed, &sparkline(&seconds)),
            &speed_text(seconds[seconds.len() - 1]),
            text_width,
        );
        frame.render_widget(speed_row, speed);
        let total = core.library().with_files();
        let total = total
            .map(|item| u128::from(item.state.size.unwrap_or(0)))
            .sum();
        let limit = core.limit_mb();
        let storage_row = chart_label(texts.storage, &storage_text(total, limit));
        frame.render_widget(storage_row, storage);
    }

    /// The right-hand text of `item` in the Downloads tab.
    fn download_text(&self, core: &Core, item: &Item) -> Option<String> {
        if item.state.file.is_some() {
            let size = size_text(item.state.size.unwrap_or(0));
            return Some(format!("{} {size}", icon::DONE));
        }
        match core.download_state(&item.key) {
            Some(DownloadState::Running { received, total }) => Some(format!(
                "{} {}",
                icon::DOWNLOADING,
                progress_gauge(received, total)
            )),
            _ => self.state_text(core, item),
        }
    }
}

/// Returns `label` with `chart` after it from the 10th cell on (charts FR-6, FR-9).
fn chart_label(label: &str, chart: &str) -> String {
    let gap = " ".repeat(9usize.saturating_sub(width(label)));
    format!("{label}{gap}{chart}")
}

/// Returns the row of `item`: a track has the marker `♪`, an episode the marker of [`list_row`].
pub(super) fn item_row(item: &Item, right: &str, row_width: usize) -> String {
    let title = clean(item.title);
    match item.key {
        ItemKey::Track { .. } => track_row(&title, right, row_width),
        ItemKey::Episode { .. } => list_row(item.state.new, &title, right, row_width),
    }
}
