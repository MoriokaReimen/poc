//! Background work: what the app asks for, and the threads that do it.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use chrono::Utc;

use crate::{Event, Library, append_log, load_feed, save_library};

/// How long loading a feed may take in total.
const FEED_TIMEOUT: Duration = Duration::from_secs(30);

/// Work that the app wants done outside the UI thread. Results come back as [`Event`]s.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Load the feed at this URL, and answer with [`Event::FeedLoaded`].
    LoadFeed(String),
    /// Write this library to `library.json`. Only a failure is answered, with
    /// [`Event::SaveFailed`].
    SaveLibrary(Library),
    /// Add this English message to the log file, with the current time. Failures are ignored.
    Log(String),
}

/// Does the actions of the app, so tests can pass in a fake.
pub trait Worker {
    /// Starts `action` without waiting for it. Libraries are saved in the order of the calls.
    fn start(&mut self, action: Action);

    /// Waits until the last [`Action::SaveLibrary`] is done, and for nothing else.
    ///
    /// The run loop calls it once, at the end. No action is started after it.
    fn finish(&mut self);
}

/// The worker of the program, which runs actions on threads.
pub struct BackgroundWorker {
    /// The libraries to save, until [`Worker::finish`].
    saves: Option<Sender<Library>>,
    saver: Option<JoinHandle<Option<String>>>,
    save_error: Option<String>,
    log: Sender<String>,
    events: Sender<io::Result<Event>>,
}

impl BackgroundWorker {
    /// Starts the threads that save and log.
    ///
    /// `data_dir` is the existing directory of `library.json`. `state_dir` is the directory of the
    /// log file; without one, nothing is logged. Results are sent to `events`; once its receiver
    /// is dropped, they are lost.
    pub fn new(
        data_dir: PathBuf,
        state_dir: Option<PathBuf>,
        events: Sender<io::Result<Event>>,
    ) -> Self {
        let (saves, libraries) = channel();
        let save_events = events.clone();
        let saver = thread::spawn(move || save_all(&data_dir, libraries, &save_events));
        let (log, messages) = channel::<String>();
        if let Some(state_dir) = state_dir {
            thread::spawn(move || {
                for message in messages {
                    // C-27: a log that cannot be written is ignored.
                    let _ = append_log(&state_dir, Utc::now(), &message);
                }
            });
        }
        Self {
            saves: Some(saves),
            saver: Some(saver),
            save_error: None,
            log,
            events,
        }
    }

    /// Returns why the last save failed, or `None` when the library on the disk is up to date.
    ///
    /// Only known after [`Worker::finish`]; before that, it returns `None`.
    pub fn save_error(&self) -> Option<&str> {
        self.save_error.as_deref()
    }
}

/// Saves the `libraries` in order until their sender is dropped, and reports failures to `events`.
///
/// Returns why the last save failed.
fn save_all(
    data_dir: &Path,
    libraries: Receiver<Library>,
    events: &Sender<io::Result<Event>>,
) -> Option<String> {
    let mut last_error = None;
    for library in libraries {
        last_error = save_library(data_dir, &library)
            .err()
            .map(|error| error.to_string());
        if let Some(reason) = &last_error {
            let _ = events.send(Ok(Event::SaveFailed(reason.clone())));
        }
    }
    last_error
}

impl Worker for BackgroundWorker {
    fn start(&mut self, action: Action) {
        // Sending fails only when the receiving thread has ended, and then nobody needs the result.
        match action {
            Action::LoadFeed(url) => {
                let events = self.events.clone();
                thread::spawn(move || {
                    let result = load_feed(&url, FEED_TIMEOUT);
                    let _ = events.send(Ok(Event::FeedLoaded { url, result }));
                });
            }
            Action::SaveLibrary(library) => {
                let _ = self.saves.as_ref().map(|saves| saves.send(library));
            }
            Action::Log(message) => {
                let _ = self.log.send(message);
            }
        }
    }

    fn finish(&mut self) {
        // Without a sender, the thread ends after the last save.
        self.saves = None;
        if let Some(saver) = self.saver.take() {
            self.save_error = saver
                .join()
                .unwrap_or_else(|_| Some("the saving thread panicked".to_owned()));
        }
    }
}
