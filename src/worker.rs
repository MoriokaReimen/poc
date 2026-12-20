//! Background work: what the app asks for, and the threads that do it.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use chrono::Utc;

use crate::audio::DeviceOutput;
use crate::download::{file_name, part_name};
use crate::files::{MEDIA, delete_media};
use crate::{
    AudioPlayer, DownloadError, Event, Library, PlaybackCommand, append_log, download, load_feed,
    save_library,
};

/// How long loading a feed may take in total.
const FEED_TIMEOUT: Duration = Duration::from_secs(30);
/// How long a download waits for more data.
const SILENCE: Duration = Duration::from_secs(30);
/// The shortest time between two progress events of a download.
const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);
/// How often the player looks for a device that has failed. It is longer than the sound that waits
/// for the device.
const OUTPUT_CHECK_INTERVAL: Duration = Duration::from_millis(500);

/// Work that the app wants done outside the UI thread. Results come back as [`Event`]s.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Load the feed at this URL, and answer with [`Event::FeedLoaded`].
    LoadFeed(String),
    /// Load the feed of a subscribed podcast to look for changes, and answer with
    /// [`Event::FeedChecked`]. The app never asks for more than four at the same time.
    CheckFeed {
        /// Names this request in the event. It is never used again, also not for the same URL.
        id: u64,
        /// The URL of the feed.
        url: String,
    },
    /// Write this library to `library.json`. Only a failure is answered, with
    /// [`Event::SaveFailed`].
    SaveLibrary(Library),
    /// Add this English message to the log file, with the current time. Failures are ignored.
    Log(String),
    /// Download the audio file at `url` to the media directory, with a new unique name. Answered
    /// with any number of [`Event::DownloadProgress`] and one [`Event::DownloadFinished`].
    Download {
        /// Names this request in the events. It is never used again, also not for the same item.
        id: u64,
        /// The URL of the audio file.
        url: String,
    },
    /// Stop the [`Action::Download`] with this ID and delete its `.part` file, without waiting for
    /// more data. If it has just finished, its file is deleted, so that nothing is left when the
    /// app ends before it handles [`Event::DownloadFinished`].
    CancelDownload(u64),
    /// Delete a file in the media directory, and answer with [`Event::FileDeleted`]. A file that
    /// is already gone counts as deleted. A name that leads out of the directory is an error.
    DeleteFile {
        /// The title of the item, for the message.
        title: String,
        /// The name of the file.
        file: String,
    },
    /// Give this command to the audio player. Commands are done in the order of the calls.
    Playback(PlaybackCommand),
}

/// Does the actions of the app, so tests can pass in a fake.
pub trait Worker {
    /// Starts `action` without waiting for it. Cancels, deletions and saves are done in the order
    /// of the calls.
    fn start(&mut self, action: Action);

    /// Waits until every [`Action::CancelDownload`], [`Action::DeleteFile`] and
    /// [`Action::SaveLibrary`] is done, and for nothing else. So a removed podcast leaves no files
    /// when the user quits at once, and quitting never waits for a download.
    ///
    /// The run loop calls it once, at the end. No action is started after it.
    fn finish(&mut self);
}

/// The worker of the program, which runs actions on threads.
pub struct BackgroundWorker {
    data_dir: PathBuf,
    /// The start of the names of all files that this worker downloads. No other run has the same.
    name_prefix: i64,
    /// Every download that was started and not cancelled, also after its end.
    downloads: HashMap<u64, Running>,
    /// The work on files that is done in order, until [`Worker::finish`].
    disk: Option<Sender<DiskWork>>,
    disk_thread: Option<JoinHandle<Option<String>>>,
    save_error: Option<String>,
    log: Sender<String>,
    player: Sender<PlaybackCommand>,
    events: Sender<io::Result<Event>>,
}

/// What is needed to cancel a download.
struct Running {
    cancelled: Arc<AtomicBool>,
    part: PathBuf,
    file: PathBuf,
}

/// Work on files that must be done in the order of the calls.
enum DiskWork {
    Save(Library),
    Cancel(Running),
    Delete { title: String, file: String },
}

impl BackgroundWorker {
    /// Starts the threads that work on files, log and play. No audio device is opened before the
    /// first [`PlaybackCommand::Play`].
    ///
    /// `data_dir` is the existing directory of `library.json`. `state_dir` is the directory of the
    /// log file; without one, nothing is logged. Results are sent to `events`; once its receiver
    /// is dropped, they are lost.
    pub fn new(
        data_dir: PathBuf,
        state_dir: Option<PathBuf>,
        events: Sender<io::Result<Event>>,
    ) -> Self {
        let (disk, work) = channel();
        let (disk_dir, disk_events) = (data_dir.clone(), events.clone());
        let disk_thread = thread::spawn(move || work_on_disk(&disk_dir, work, &disk_events));
        let (log, messages) = channel::<String>();
        if let Some(state_dir) = state_dir {
            thread::spawn(move || {
                for message in messages {
                    // C-27: a log that cannot be written is ignored.
                    let _ = append_log(&state_dir, Utc::now(), &message);
                }
            });
        }
        let (player, commands) = channel();
        let output = Box::new(DeviceOutput::default());
        let audio = AudioPlayer::new(data_dir.join(MEDIA), output, events.clone());
        thread::spawn(move || play(audio, &commands));
        Self {
            data_dir,
            name_prefix: Utc::now().timestamp_micros(),
            downloads: HashMap::new(),
            disk: Some(disk),
            disk_thread: Some(disk_thread),
            save_error: None,
            log,
            player,
            events,
        }
    }

    /// Returns why the last save failed, or `None` when the library on the disk is up to date.
    ///
    /// Only known after [`Worker::finish`]; before that, it returns `None`.
    pub fn save_error(&self) -> Option<&str> {
        self.save_error.as_deref()
    }

    fn work_on_disk(&self, work: DiskWork) {
        let _ = self.disk.as_ref().map(|disk| disk.send(work));
    }

    /// Starts the thread of an [`Action::CheckFeed`] with the ID `check`, or without one that of an
    /// [`Action::LoadFeed`].
    fn load_feed(&self, url: String, check: Option<u64>) {
        let events = self.events.clone();
        thread::spawn(move || {
            let result = load_feed(&url, FEED_TIMEOUT);
            let _ = events.send(Ok(match check {
                Some(id) => Event::FeedChecked { id, result },
                None => Event::FeedLoaded { url, result },
            }));
        });
    }

    /// Starts the thread of an [`Action::Download`].
    fn download(&mut self, id: u64, url: String) {
        let stem = format!("{}-{id}", self.name_prefix);
        let media = self.data_dir.join(MEDIA);
        let cancelled = Arc::new(AtomicBool::new(false));
        let running = Running {
            cancelled: cancelled.clone(),
            part: media.join(part_name(&stem)),
            file: media.join(file_name(&stem, &url)),
        };
        self.downloads.insert(id, running);
        let events = self.events.clone();
        thread::spawn(move || {
            let mut last_sent: Option<Instant> = None;
            let progress = |received, total| {
                if last_sent.is_none_or(|time| time.elapsed() >= PROGRESS_INTERVAL) {
                    last_sent = Some(Instant::now());
                    let _ = events.send(Ok(Event::DownloadProgress {
                        id,
                        received,
                        total,
                    }));
                }
            };
            // The directory may be gone since the start.
            let result = fs::create_dir_all(&media)
                .map_err(DownloadError::from)
                .and_then(|()| download(&url, &media, &stem, SILENCE, &cancelled, progress));
            let time = Utc::now();
            let _ = events.send(Ok(Event::DownloadFinished { id, time, result }));
        });
    }
}

/// Does the `commands` in order until their sender is dropped.
fn play(mut player: AudioPlayer, commands: &Receiver<PlaybackCommand>) {
    loop {
        match commands.recv_timeout(OUTPUT_CHECK_INTERVAL) {
            Ok(command) => player.handle(command),
            Err(RecvTimeoutError::Timeout) => player.check_output(),
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// Does the `work` in order until its sender is dropped, and reports to `events`.
///
/// Returns why the last save failed.
fn work_on_disk(
    data_dir: &Path,
    work: Receiver<DiskWork>,
    events: &Sender<io::Result<Event>>,
) -> Option<String> {
    let mut last_error = None;
    for work in work {
        match work {
            DiskWork::Save(library) => {
                last_error = save_library(data_dir, &library)
                    .err()
                    .map(|error| error.to_string());
                if let Some(reason) = &last_error {
                    let _ = events.send(Ok(Event::SaveFailed(reason.clone())));
                }
            }
            DiskWork::Cancel(running) => cancel(&running),
            DiskWork::Delete { title, file } => {
                let result = delete_media(data_dir, &file).map_err(|error| error.to_string());
                let _ = events.send(Ok(Event::FileDeleted {
                    title,
                    file,
                    result,
                }));
            }
        }
    }
    last_error
}

/// Stops a download and deletes its file, whatever the download does at the same time.
fn cancel(running: &Running) {
    running.cancelled.store(true, Ordering::SeqCst);
    // In this order: without the `.part` file, the download cannot create the final one any more.
    // Usually one of them is missing, and the next start deletes a `.part` file that is left.
    let _ = fs::remove_file(&running.part);
    let _ = fs::remove_file(&running.file);
}

impl Worker for BackgroundWorker {
    fn start(&mut self, action: Action) {
        // Sending fails only when the receiving thread has ended, and then nobody needs the result.
        match action {
            Action::LoadFeed(url) => self.load_feed(url, None),
            Action::CheckFeed { id, url } => self.load_feed(url, Some(id)),
            Action::SaveLibrary(library) => {
                self.work_on_disk(DiskWork::Save(library));
            }
            Action::Log(message) => {
                let _ = self.log.send(message);
            }
            Action::Download { id, url } => self.download(id, url),
            Action::CancelDownload(id) => {
                if let Some(running) = self.downloads.remove(&id) {
                    self.work_on_disk(DiskWork::Cancel(running));
                }
            }
            Action::DeleteFile { title, file } => {
                self.work_on_disk(DiskWork::Delete { title, file });
            }
            Action::Playback(command) => {
                let _ = self.player.send(command);
            }
        }
    }

    fn finish(&mut self) {
        // Without a sender, the thread ends after the last work.
        self.disk = None;
        if let Some(disk_thread) = self.disk_thread.take() {
            self.save_error = disk_thread
                .join()
                .unwrap_or_else(|_| Some("the saving thread panicked".to_owned()));
        }
    }
}
