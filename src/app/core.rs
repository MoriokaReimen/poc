//! The logic of the app: the library, and all that changes it.
//!
//! [`Core`] does not know the screen: no tab, selection, dialog or language. It returns the actions
//! to start, and tells the user something with a [`Notice`]. Its fields are private, so the rest of
//! the app reads them through methods and changes them only through the operations here.

mod deletions;
mod downloads;
mod listening;
mod lists;
mod player;
mod podcasts;
mod speeds;
mod tracks;
mod updates;

use std::time::Duration;

use chrono::NaiveDateTime;

use self::deletions::Deletions;
use self::listening::Listening;
use self::player::Player;
pub(super) use self::speeds::SECONDS;
use self::speeds::SpeedHistory;
use self::updates::Updates;
use super::notice::Notice;
use crate::queue::{DownloadState, Queue};
use crate::text::Texts;
use crate::{Action, AutoDeleteConfig, Event, ItemKey, Library, UpdateConfig};

/// The state of the app without the screen.
pub(super) struct Core {
    library: Library,
    queue: Queue,
    player: Player,
    updates: Updates,
    deletions: Deletions,
    /// The bytes that the downloads received in the last seconds.
    speeds: SpeedHistory,
    listening: Listening,
    /// Whether the event that is being handled has asked to save the library.
    save_requested: bool,
    /// What to tell the user about the event that is being handled. The last notice wins.
    notice: Option<Notice>,
}

impl Core {
    /// Creates the state at startup, with the `library` that the last run saved and at most
    /// `parallel` downloads at the same time.
    pub(super) fn new(
        parallel: usize,
        update: UpdateConfig,
        auto_delete: AutoDeleteConfig,
        library: Library,
    ) -> Self {
        Self {
            library,
            queue: Queue::new(parallel),
            player: Player::new(),
            updates: Updates::new(update),
            deletions: Deletions::new(auto_delete),
            speeds: SpeedHistory::new(),
            listening: Listening::default(),
            save_requested: false,
            notice: None,
        }
    }

    /// The library as it is now.
    pub(super) fn library(&self) -> &Library {
        &self.library
    }

    /// What plays, and how.
    pub(super) fn player(&self) -> &Player {
        &self.player
    }

    /// The state of the download of `item`, or `None` when it is not in the queue.
    pub(super) fn download_state(&self, item: &ItemKey) -> Option<DownloadState> {
        self.queue.state(item)
    }

    /// The bytes that the downloads received in each of the last seconds, the oldest first.
    pub(super) fn speeds(&self) -> [u64; SECONDS] {
        self.speeds.seconds()
    }

    /// Whether `time` ends a second of [`Core::speeds`].
    pub(super) fn is_new_second(&self, time: Duration) -> bool {
        self.speeds.ends_second(time)
    }

    /// The size limit of all files together in MB, when auto-delete is on and has one.
    pub(super) fn limit_mb(&self) -> Option<u64> {
        self.deletions.limit_mb()
    }

    /// The last local time, once one has come.
    pub(super) fn now(&self) -> Option<NaiveDateTime> {
        self.listening.now
    }

    /// Handles the result of background work. Events that only the screen needs do nothing.
    pub(super) fn handle_result(&mut self, event: Event) -> Vec<Action> {
        match event {
            Event::FeedLoaded { url, result } => self.feed_loaded(&url, result),
            Event::TracksLoaded { url, result } => self.tracks_loaded(&url, result),
            Event::Tick(time) => {
                self.speeds.tick(time);
                self.count_listening(time);
                self.tick(time)
            }
            Event::FeedChecked { id, result } => self.feed_checked(id, result),
            Event::SaveFailed(reason) => {
                self.fail(move |texts| (texts.cannot_save_library)(&reason))
            }
            Event::LocalTime(now) => {
                self.set_local_time(now);
                Vec::new()
            }
            Event::Playback(event) => self.handle_playback_event(event),
            event => self.handle_file_event(event),
        }
    }

    /// Asks to save the library after the current event. Every change that must be kept calls it;
    /// the listening time does not, because it is only saved along with other changes (about-tab
    /// FR-11).
    fn request_save(&mut self) {
        self.save_requested = true;
    }

    /// Returns the action that saves the library if the current event has asked for it.
    pub(super) fn take_save(&mut self) -> Option<Action> {
        if !std::mem::take(&mut self.save_requested) {
            return None;
        }
        let mut library = self.library.clone();
        // Until its deletion has succeeded, a file may stay, and then the library must know it.
        self.deletions.undo_all(&mut library);
        Some(Action::SaveLibrary(library))
    }

    /// Tells the user something that is no error.
    fn notify(&mut self, text: impl Fn(&Texts) -> String + 'static) {
        self.notice = Some(Notice::info(text));
    }

    /// Tells the user about an error, and returns the action that logs it.
    fn fail(&mut self, text: impl Fn(&Texts) -> String + 'static) -> Vec<Action> {
        let (notice, log) = Notice::error(text);
        self.notice = Some(notice);
        vec![log]
    }

    /// Returns what the current event has to tell the user, once.
    pub(super) fn take_notice(&mut self) -> Option<Notice> {
        self.notice.take()
    }
}
