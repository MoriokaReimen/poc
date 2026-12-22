//! Requesting, cancelling and finishing downloads.

use chrono::{DateTime, TimeDelta, Utc};

use super::Core;
use crate::app::notice::download_reason;
use crate::library::Item;
use crate::queue::{Download, DownloadState};
use crate::{Action, DownloadError, DownloadedFile, Event, ItemKey, Podcast, Track};

impl Core {
    /// The items that are in the queue or downloaded, in the order of the Downloads tab.
    pub(in crate::app) fn listed_downloads(&self) -> Vec<Item<'_>> {
        let unfinished = self.queue.listed().into_iter();
        unfinished
            .filter_map(|download| self.library.item(&download.item))
            .chain(self.library.downloaded())
            .collect()
    }

    /// Cancels or forgets the download of `item`, and tells the user.
    pub(in crate::app) fn cancel(&mut self, item: &ItemKey) -> Vec<Action> {
        let title = self.title(item);
        let mut actions: Vec<Action> = self.cancel_download(item).into_iter().collect();
        self.notify(move |texts| (texts.cancelled)(&title));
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
    fn discard(&mut self, item: &Item) -> Vec<Action> {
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
        self.request_save();
        actions.extend(self.start_downloads());
        actions
    }

    /// Adds a download of `item` unless it is downloaded, queued or running.
    pub(in crate::app) fn request_download(&mut self, item: ItemKey) -> Vec<Action> {
        let found = self.library.item(&item);
        if found.is_none_or(|item| item.state.file.is_some()) {
            return Vec::new();
        }
        self.queue.request(item);
        self.start_downloads()
    }

    /// Starts as many queued downloads as may run now.
    fn start_downloads(&mut self) -> Vec<Action> {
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
            // No `_`, so that the compiler asks where a new event belongs.
            Event::Terminal(_)
            | Event::Signal(_)
            | Event::FeedLoaded { .. }
            | Event::DescriptionLoaded { .. }
            | Event::TracksLoaded { .. }
            | Event::Tick(_)
            | Event::LocalTime(_)
            | Event::YtDlpVersion(_)
            | Event::FeedChecked { .. }
            | Event::SaveFailed(_)
            | Event::Playback(_)
            | Event::ClipboardRead(_)
            | Event::ToolCalled(_)
            | Event::McpStarted(_) => Vec::new(),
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
            Err(error) => self.download_failed(id, error),
        };
        actions.extend(self.start_downloads());
        actions
    }

    fn download_failed(&mut self, id: u64, error: DownloadError) -> Vec<Action> {
        let Some(item) = self.queue.fail(id) else {
            return Vec::new();
        };
        let title = self.title(&item);
        let mut actions = self
            .fail(move |texts| (texts.cannot_download)(&title, &download_reason(texts, &error)));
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
        self.notify(move |texts| (texts.download_finished)(&title));
        self.request_save();
        let mut actions = self.play_if_wanted(item);
        // Last, because it keeps the file that is loaded now.
        actions.extend(self.auto_delete(time));
        actions
    }

    /// The title of `item`, or an empty text when it is not in the library.
    pub(in crate::app) fn title(&self, item: &ItemKey) -> String {
        let item = self.library.item(item);
        item.map_or_else(String::new, |item| item.title.to_owned())
    }
}
