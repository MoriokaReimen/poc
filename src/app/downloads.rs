//! Downloads: the Downloads tab, and requesting, cancelling and deleting downloads.

use chrono::{DateTime, TimeDelta, Utc};
use ratatui::Frame;
use ratatui::crossterm::event::KeyCode;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::widgets::{List, Paragraph};

use super::charts::{sparkline, speed_text, storage_text};
use super::tracks::yt_dlp_reason;
use super::{App, Dialog, guided};
use crate::library::Item;
use crate::queue::{Download, DownloadState, progress_gauge, progress_text, size_text};
use crate::text::Texts;
use crate::theme::icon;
use crate::widgets::{clean, list_row, move_selection, panel, spread, track_row, width};
use crate::{Action, DownloadError, DownloadedFile, Event, ItemKey, Podcast, Track};

impl App {
    /// The items of the Downloads tab, in the order of their rows.
    pub(super) fn listed_downloads(&self) -> Vec<Item<'_>> {
        let unfinished = self.queue.listed().into_iter();
        unfinished
            .filter_map(|download| self.library.item(&download.item))
            .chain(self.library.downloaded())
            .collect()
    }

    /// The item that is selected in the Downloads tab.
    pub(super) fn selected_download(&self) -> Option<Item<'_>> {
        let selected = self.downloads.selected()?;
        self.listed_downloads().into_iter().nth(selected)
    }

    /// Selects `item` again after its row may have moved. If it is gone, the row stays selected.
    ///
    /// So `x` never cancels another download because one has just finished.
    pub(super) fn reselect_download(&mut self, item: &ItemKey) {
        let listed = self.listed_downloads();
        if let Some(index) = listed.iter().position(|listed| listed.key == *item) {
            self.downloads.select(Some(index));
        }
    }

    /// Handles a key of the Downloads tab while no dialog is open.
    pub(super) fn handle_downloads_key(&mut self, code: KeyCode) -> Vec<Action> {
        match code {
            KeyCode::Enter | KeyCode::Char('d' | 'p') => self.handle_download_key(code),
            KeyCode::Char('x') => self.remove_selected_download(),
            _ => {
                let count = self.listed_downloads().len();
                let page = self.page();
                move_selection(&mut self.downloads, count, page, code);
                Vec::new()
            }
        }
    }

    /// Handles a key for the selected item, and keeps it selected when that moves its row.
    fn handle_download_key(&mut self, code: KeyCode) -> Vec<Action> {
        let Some(item) = self.selected_download().map(|item| item.key) else {
            return Vec::new();
        };
        let actions = self.handle_item_key(code, item.clone(), None);
        self.reselect_download(&item);
        actions
    }

    /// Cancels or forgets the selected download, or asks whether to delete the selected file.
    fn remove_selected_download(&mut self) -> Vec<Action> {
        let Some(item) = self.selected_download() else {
            return Vec::new();
        };
        let (key, title) = (item.key, item.title.to_owned());
        if let Some(file) = item.state.file.clone() {
            self.dialog = Some(Dialog::DeleteFile { title, file });
            return Vec::new();
        }
        let mut actions: Vec<Action> = self.cancel_download(&key).into_iter().collect();
        self.show(&(self.texts.cancelled)(&title));
        actions.extend(self.start_downloads());
        actions
    }

    /// Takes the download of `item` out of the queue, and returns the action that stops it if it
    /// runs.
    fn cancel_download(&mut self, item: &ItemKey) -> Option<Action> {
        self.forget_wanted(item);
        let download = self.queue.remove(item)?;
        matches!(download.state, DownloadState::Running { .. })
            .then_some(Action::CancelDownload(download.id))
    }

    /// Returns the actions that stop playing and downloading `item` and delete its file.
    pub(super) fn discard(&mut self, item: &Item) -> Vec<Action> {
        let delete = item.state.file.clone().map(|file| Action::DeleteFile {
            title: item.title.to_owned(),
            file,
        });
        let mut actions = self.stop(&item.key);
        actions.extend(self.cancel_download(&item.key));
        actions.extend(delete);
        actions
    }

    /// Discards all episodes of `podcasts` and all `tracks`, which are no longer in the library,
    /// and saves it.
    pub(super) fn discard_all(&mut self, podcasts: &[Podcast], tracks: &[Track]) -> Vec<Action> {
        let episodes = podcasts
            .iter()
            .flat_map(|podcast| podcast.episodes.iter().map(|e| podcast.item(e)));
        let items = episodes.chain(tracks.iter().map(Track::item));
        let mut actions: Vec<Action> = items.flat_map(|item| self.discard(&item)).collect();
        actions.push(Action::SaveLibrary(self.library.clone()));
        actions.extend(self.start_downloads());
        actions
    }

    /// Adds a download of `item` unless it is downloaded, queued or running.
    pub(super) fn request_download(&mut self, item: ItemKey) -> Vec<Action> {
        let found = self.library.item(&item);
        if found.is_none_or(|item| item.state.file.is_some()) {
            return Vec::new();
        }
        self.queue.request(item);
        self.start_downloads()
    }

    /// Starts as many queued downloads as may run now.
    pub(super) fn start_downloads(&mut self) -> Vec<Action> {
        let started = self.queue.start_next().into_iter();
        started
            .filter_map(|Download { id, item, .. }| {
                let url = self.library.item(&item)?.url.to_owned();
                Some(match item {
                    ItemKey::Episode { .. } => Action::Download { id, url },
                    ItemKey::Track { track } => Action::DownloadTrack { id, track },
                })
            })
            .collect()
    }

    /// Handles the start of the program, and the events of downloads and deletions. Others do
    /// nothing.
    pub(super) fn handle_file_event(&mut self, event: Event) -> Vec<Action> {
        match event {
            Event::Started(time) => self.auto_delete(time),
            Event::DownloadProgress {
                id,
                received,
                total,
            } => {
                let added = self.queue.progress(id, received, total);
                self.speeds.add(added);
                Vec::new()
            }
            Event::DownloadFinished { id, time, result } => {
                self.download_finished(id, time, result)
            }
            Event::FileDeleted {
                title,
                file,
                result,
            } => self.file_deleted(&title, &file, result),
            _ => Vec::new(),
        }
    }

    /// Handles the end of the download `id` at `time`.
    fn download_finished(
        &mut self,
        id: u64,
        time: DateTime<Utc>,
        result: Result<DownloadedFile, DownloadError>,
    ) -> Vec<Action> {
        let mut actions = match result {
            Ok(file) => self.file_downloaded(id, time, file),
            Err(error) => self.download_failed(id, &error),
        };
        actions.extend(self.start_downloads());
        actions
    }

    fn download_failed(&mut self, id: u64, error: &DownloadError) -> Vec<Action> {
        let Some(item) = self.queue.fail(id) else {
            return Vec::new();
        };
        let title = self.title(&item);
        let mut actions =
            self.show_error(|texts| (texts.cannot_download)(&title, &reason(texts, error)));
        if self.forget_wanted(&item) {
            actions.extend(self.play_next(&item));
        }
        actions
    }

    fn file_downloaded(
        &mut self,
        id: u64,
        time: DateTime<Utc>,
        file: DownloadedFile,
    ) -> Vec<Action> {
        // The worker may have left out the last progress (charts FR-7).
        let rest = self.queue.progress(id, file.size, Some(file.size));
        self.speeds.add(rest);
        let item = self.queue.finish(id);
        let found = item.and_then(|item| Some((self.library.state_mut(&item)?, item)));
        let Some((state, item)) = found else {
            // It was cancelled too late. No item belongs to the file, so its name is the title.
            return vec![Action::DeleteFile {
                title: file.name.clone(),
                file: file.name,
            }];
        };
        state.file = Some(file.name);
        state.size = Some(file.size);
        state.downloaded_at = Some(time);
        // After a clock change, the item may have been played in the future. Auto-delete must still
        // see that this file is newer.
        if state.played_at.is_some_and(|played| played >= time) {
            state.played_at = time.checked_sub_signed(TimeDelta::seconds(1));
        }
        let title = self.title(&item);
        self.show(&(self.texts.download_finished)(&title));
        let mut actions = vec![Action::SaveLibrary(self.library.clone())];
        actions.extend(self.play_if_wanted(item));
        // Last, because it keeps the file that is loaded now.
        actions.extend(self.auto_delete(time));
        actions
    }

    pub(super) fn title(&self, item: &ItemKey) -> String {
        let item = self.library.item(item);
        item.map_or_else(String::new, |item| item.title.to_owned())
    }

    /// The state of `item` as an episode row shows it, or `None` when there is nothing to show.
    pub(super) fn state_text(&self, item: &Item) -> Option<String> {
        let texts = self.texts;
        let (icon, text) = match self.queue.state(&item.key) {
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
    pub(super) fn draw_downloads(&mut self, frame: &mut Frame, area: Rect) {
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
        let listed = self.listed_downloads();
        if listed.is_empty() {
            let text = guided(texts.no_downloads, texts.downloads_guide);
            frame.render_widget(Paragraph::new(text), rows);
        } else {
            let rows_text = listed.iter().map(|item| {
                let right = self.download_text(item).unwrap_or_default();
                item_row(item, &right, text_width)
            });
            let list =
                List::new(rows_text.collect::<Vec<_>>()).highlight_style(Style::new().reversed());
            frame.render_stateful_widget(list, rows, &mut self.downloads);
        }
        let seconds = self.speeds.seconds();
        let speed_row = spread(
            &chart_label(texts.speed, &sparkline(&seconds)),
            &speed_text(seconds[seconds.len() - 1]),
            text_width,
        );
        frame.render_widget(speed_row, speed);
        let total = self.library.with_files();
        let total = total
            .map(|item| u128::from(item.state.size.unwrap_or(0)))
            .sum();
        let limit = self.deletions.limit_mb();
        let storage_row = chart_label(texts.storage, &storage_text(total, limit));
        frame.render_widget(storage_row, storage);
    }

    /// The right-hand text of `item` in the Downloads tab.
    fn download_text(&self, item: &Item) -> Option<String> {
        if item.state.file.is_some() {
            let size = size_text(item.state.size.unwrap_or(0));
            return Some(format!("{} {size}", icon::DONE));
        }
        match self.queue.state(&item.key) {
            Some(DownloadState::Running { received, total }) => Some(format!(
                "{} {}",
                icon::DOWNLOADING,
                progress_gauge(received, total)
            )),
            _ => self.state_text(item),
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

/// Returns why a file cannot be downloaded, in the language of `texts`.
fn reason(texts: &Texts, error: &DownloadError) -> String {
    match error {
        DownloadError::Status(status) => format!("HTTP {status}"),
        DownloadError::Incomplete => texts.incomplete_file.to_owned(),
        DownloadError::YtDlp(error) => yt_dlp_reason(texts, error),
        DownloadError::Other(message) => message.clone(),
    }
}
