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
use crate::feed::load_description;
use crate::files::{MEDIA, delete_media};
use crate::ytdlp::track_file_name;
use crate::{
    AudioPlayer, DownloadError, DownloadedFile, Event, Library, PlaybackCommand, TrackSource,
    YtDlp, append_log, download, load_feed, save_library,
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
    /// Load the feed of a podcast again for the description of one episode, and answer with
    /// [`Event::DescriptionLoaded`] (episode-description FR-1). The limits of
    /// [`Action::LoadFeed`] apply.
    LoadDescription {
        /// The URL of the feed. Its podcast may be removed.
        url: String,
        /// The ID of the episode.
        id: String,
    },
    /// Ask `yt-dlp` for the titles of a track or playlist, and answer with [`Event::TracksLoaded`].
    LoadTracks {
        /// The URL as the user entered it. It only names this request in the event.
        url: String,
        /// What to load.
        source: TrackSource,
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
    /// Download the audio of a YouTube track with `yt-dlp`, like [`Action::Download`] and with the
    /// same events.
    DownloadTrack {
        /// As for [`Action::Download`], and different from the IDs of those.
        id: u64,
        /// The ID of the video. An invalid one fails and never reaches a command line.
        track: String,
    },
    /// Stop the [`Action::Download`] or [`Action::DownloadTrack`] with this ID and delete its
    /// `.part` file, without waiting for more data. No process of `yt-dlp` is left after it. If it
    /// has just finished, its file is deleted, so that nothing is left when the app ends before it
    /// handles [`Event::DownloadFinished`].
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
    /// Read the text of the system clipboard, and answer with [`Event::ClipboardRead`]
    /// (url-paste FR-4, FR-5).
    ReadClipboard {
        /// Read the primary selection (the text last selected with the mouse, on X11, and on
        /// Wayland through XWayland) in place of the clipboard, as a middle click does.
        primary: bool,
    },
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
    /// Also ends every process of `yt-dlp` that was started, with the processes that those started.
    /// Their downloads still answer with [`Event::DownloadFinished`].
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
    yt_dlp: YtDlp,
    /// Every [`Action::LoadTracks`] that was started, also after its end.
    loads: Vec<(Arc<AtomicBool>, JoinHandle<()>)>,
    /// The work on files that is done in order, until [`Worker::finish`].
    disk: Option<Sender<DiskWork>>,
    disk_thread: Option<JoinHandle<Option<String>>>,
    save_error: Option<String>,
    log: Sender<String>,
    player: Sender<PlaybackCommand>,
    /// Asks the clipboard thread for a read; `true` reads the primary selection.
    clipboard: Sender<bool>,
    events: Sender<io::Result<Event>>,
}

/// What is needed to cancel a download.
struct Running {
    cancelled: Arc<AtomicBool>,
    part: PathBuf,
    file: PathBuf,
    thread: JoinHandle<()>,
    /// Whether the thread runs `yt-dlp`. It ends soon after a cancel, and no process is left then.
    is_yt_dlp: bool,
}

/// Work on files that must be done in the order of the calls. Of saves that wait directly after each
/// other, only the newest is written.
enum DiskWork {
    // Boxed: the library is much larger than the other work.
    Save(Box<Library>),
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
        let player_events = events.clone();
        let audio = AudioPlayer::new(data_dir.join(MEDIA), output, move |event| {
            let _ = player_events.send(Ok(Event::Playback(event)));
        });
        thread::spawn(move || play(audio, &commands));
        let (clipboard, reads) = channel();
        let clipboard_events = events.clone();
        thread::spawn(move || read_clipboard(&reads, &clipboard_events));
        Self {
            data_dir,
            name_prefix: Utc::now().timestamp_micros(),
            downloads: HashMap::new(),
            yt_dlp: YtDlp::default(),
            loads: Vec::new(),
            disk: Some(disk),
            disk_thread: Some(disk_thread),
            save_error: None,
            log,
            player,
            clipboard,
            events,
        }
    }

    /// Uses `yt_dlp` instead of the default, so that tests can pass in a fake program.
    pub fn with_yt_dlp(self, yt_dlp: YtDlp) -> Self {
        Self { yt_dlp, ..self }
    }

    /// Runs `yt-dlp --version` in the background and answers with one [`Event::YtDlpVersion`]
    /// (about-tab FR-5). The program calls it once, at startup.
    ///
    /// [`Worker::finish`] stops a check that still runs, like a load of titles, so that no
    /// process is left; then no event may come.
    pub fn check_yt_dlp(&mut self) {
        let (events, yt_dlp) = (self.events.clone(), self.yt_dlp.clone());
        let cancelled = Arc::new(AtomicBool::new(false));
        let is_cancelled = cancelled.clone();
        let thread = thread::spawn(move || {
            let result = yt_dlp.version(&is_cancelled);
            let _ = events.send(Ok(Event::YtDlpVersion(result)));
        });
        self.loads.push((cancelled, thread));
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

    /// Starts an action that has a thread of its own. Any other does nothing.
    fn start_thread(&mut self, action: Action) {
        match action {
            Action::LoadFeed(url) => self.load_feed(url, None),
            Action::CheckFeed { id, url } => self.load_feed(url, Some(id)),
            Action::LoadDescription { url, id } => self.load_description(url, id),
            Action::LoadTracks { url, source } => self.load_tracks(url, source),
            Action::Download { id, url } => self.download(id, url),
            Action::DownloadTrack { id, track } => self.download_track(id, track),
            // No `_`, so that the compiler asks where a new action belongs.
            Action::SaveLibrary(_)
            | Action::Log(_)
            | Action::CancelDownload(_)
            | Action::DeleteFile { .. }
            | Action::Playback(_)
            | Action::ReadClipboard { .. } => {}
        }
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

    /// Starts the thread of an [`Action::LoadDescription`].
    fn load_description(&self, url: String, id: String) {
        let events = self.events.clone();
        thread::spawn(move || {
            let result = load_description(&url, &id, FEED_TIMEOUT);
            let _ = events.send(Ok(Event::DescriptionLoaded { url, id, result }));
        });
    }

    /// Starts the thread of an [`Action::LoadTracks`].
    fn load_tracks(&mut self, url: String, source: TrackSource) {
        let (events, yt_dlp) = (self.events.clone(), self.yt_dlp.clone());
        let cancelled = Arc::new(AtomicBool::new(false));
        let is_cancelled = cancelled.clone();
        let thread = thread::spawn(move || {
            let result = yt_dlp.load(&source, &is_cancelled);
            let _ = events.send(Ok(Event::TracksLoaded { url, result }));
        });
        self.loads.push((cancelled, thread));
    }

    /// The start of the names of all files of the download `id`.
    fn stem(&self, id: u64) -> String {
        format!("{}-{id}", self.name_prefix)
    }

    /// Starts the thread of an [`Action::Download`].
    fn download(&mut self, id: u64, url: String) {
        let stem = self.stem(id);
        let name = file_name(&stem, &url);
        self.start_download(id, &name, false, move |media, cancelled, progress| {
            // The directory may be gone since the start.
            fs::create_dir_all(media)?;
            download(&url, media, &stem, SILENCE, cancelled, progress)
        });
    }

    /// Starts the thread of an [`Action::DownloadTrack`].
    fn download_track(&mut self, id: u64, track: String) {
        let stem = self.stem(id);
        let name = track_file_name(&stem);
        let yt_dlp = self.yt_dlp.clone();
        self.start_download(id, &name, true, move |media, cancelled, progress| {
            yt_dlp.download(&track, media, &stem, cancelled, progress)
        });
    }

    /// Starts a thread that does `work`, and reports its progress and its result as the download
    /// `id`. `name` is the final name of the file, and `is_yt_dlp` is as in [`Running`].
    ///
    /// `work` gets the media directory, whether it is cancelled, and where to report its progress.
    fn start_download(
        &mut self,
        id: u64,
        name: &str,
        is_yt_dlp: bool,
        work: impl FnOnce(
            &Path,
            &AtomicBool,
            &mut dyn FnMut(u64, Option<u64>),
        ) -> Result<DownloadedFile, DownloadError>
        + Send
        + 'static,
    ) {
        let media = self.data_dir.join(MEDIA);
        let (part, file) = (media.join(part_name(&self.stem(id))), media.join(name));
        let cancelled = Arc::new(AtomicBool::new(false));
        let (is_cancelled, events) = (cancelled.clone(), self.events.clone());
        let thread = thread::spawn(move || {
            let mut last_sent: Option<Instant> = None;
            let mut progress = |received, total| {
                if last_sent.is_none_or(|time| time.elapsed() >= PROGRESS_INTERVAL) {
                    last_sent = Some(Instant::now());
                    let _ = events.send(Ok(Event::DownloadProgress {
                        id,
                        received,
                        total,
                    }));
                }
            };
            let result = work(&media, &is_cancelled, &mut progress);
            let time = Utc::now();
            let _ = events.send(Ok(Event::DownloadFinished { id, time, result }));
        });
        let running = Running {
            cancelled,
            part,
            file,
            thread,
            is_yt_dlp,
        };
        self.downloads.insert(id, running);
    }

    /// Ends every `yt-dlp` at the same time, and waits until none is left.
    fn stop_yt_dlp(&mut self) {
        let downloads = self.downloads.drain().map(|(_, running)| running);
        let downloads = downloads.filter(|running| running.is_yt_dlp);
        let downloads = downloads.map(|running| (running.cancelled, running.thread));
        let threads: Vec<_> = self.loads.drain(..).chain(downloads).collect();
        for (cancelled, _) in &threads {
            cancelled.store(true, Ordering::SeqCst);
        }
        for (_, thread) in threads {
            // A panic ends the program in its hook.
            let _ = thread.join();
        }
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
    // Work that was already taken out to look whether it is another save.
    let mut next = None;
    while let Some(current) = next.take().or_else(|| work.recv().ok()) {
        if matches!(current, DiskWork::Save(_)) {
            next = work.try_recv().ok();
            if matches!(next, Some(DiskWork::Save(_))) {
                continue;
            }
        }
        match current {
            DiskWork::Save(library) => last_error = save(data_dir, &library, events),
            DiskWork::Cancel(running) => cancel(running),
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

/// Writes `library`. A failure is reported to `events`, and its reason is returned.
fn save(data_dir: &Path, library: &Library, events: &Sender<io::Result<Event>>) -> Option<String> {
    let reason = save_library(data_dir, library).err()?.to_string();
    let _ = events.send(Ok(Event::SaveFailed(reason.clone())));
    Some(reason)
}

/// Deletes the file of a download that was told to stop, whatever the download does at the same
/// time.
fn cancel(running: Running) {
    if running.is_yt_dlp {
        // It deletes every unfinished file itself.
        let _ = running.thread.join();
    }
    // In this order: without the `.part` file, the download cannot create the final one any more.
    // Usually one of them is missing, and the next start deletes a `.part` file that is left.
    let _ = fs::remove_file(&running.part);
    let _ = fs::remove_file(&running.file);
}

/// Answers each read of `reads` with [`Event::ClipboardRead`] (url-paste FR-5). The clipboard is
/// opened at the first read and kept, because on Linux it must live long.
fn read_clipboard(reads: &Receiver<bool>, events: &Sender<io::Result<Event>>) {
    let mut clipboard = None;
    for primary in reads {
        // A failed open, such as without a display, is tried again at the next read.
        let result = match clipboard.take().map_or_else(arboard::Clipboard::new, Ok) {
            Ok(mut opened) => {
                let text = clipboard_text(&mut opened, primary);
                clipboard = Some(opened);
                text
            }
            Err(error) => Err(error.to_string()),
        };
        let _ = events.send(Ok(Event::ClipboardRead(result)));
    }
}

/// Reads the text of `clipboard`, or of the primary selection when `primary` is set and the
/// platform has one. No text in it is an empty text (FR-6).
fn clipboard_text(clipboard: &mut arboard::Clipboard, primary: bool) -> Result<String, String> {
    let get = clipboard.get();
    #[cfg(target_os = "linux")]
    let get = if primary {
        use arboard::GetExtLinux;
        get.clipboard(arboard::LinuxClipboardKind::Primary)
    } else {
        get
    };
    #[cfg(not(target_os = "linux"))]
    let _ = primary;
    match get.text() {
        Ok(text) => Ok(text),
        Err(arboard::Error::ContentNotAvailable) => Ok(String::new()),
        Err(error) => Err(error.to_string()),
    }
}

impl Worker for BackgroundWorker {
    fn start(&mut self, action: Action) {
        // Sending fails only when the receiving thread has ended, and then nobody needs the result.
        match action {
            Action::LoadFeed(_)
            | Action::CheckFeed { .. }
            | Action::LoadDescription { .. }
            | Action::LoadTracks { .. }
            | Action::Download { .. }
            | Action::DownloadTrack { .. } => self.start_thread(action),
            Action::SaveLibrary(library) => {
                self.work_on_disk(DiskWork::Save(Box::new(library)));
            }
            Action::Log(message) => {
                let _ = self.log.send(message);
            }
            Action::CancelDownload(id) => {
                if let Some(running) = self.downloads.remove(&id) {
                    // At once, also when the saving thread is busy.
                    running.cancelled.store(true, Ordering::SeqCst);
                    self.work_on_disk(DiskWork::Cancel(running));
                }
            }
            Action::DeleteFile { title, file } => {
                self.work_on_disk(DiskWork::Delete { title, file });
            }
            Action::Playback(command) => {
                let _ = self.player.send(command);
            }
            Action::ReadClipboard { primary } => {
                let _ = self.clipboard.send(primary);
            }
        }
    }

    fn finish(&mut self) {
        self.stop_yt_dlp();
        // Without a sender, the thread ends after the last work.
        self.disk = None;
        if let Some(disk_thread) = self.disk_thread.take() {
            self.save_error = disk_thread
                .join()
                .unwrap_or_else(|_| Some("the saving thread panicked".to_owned()));
        }
    }
}
