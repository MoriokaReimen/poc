//! Podcast on Console: a podcast player with a text user interface.
#![warn(missing_docs)]
#![forbid(unsafe_code)]

mod app;
mod audio;
mod auto_delete;
mod config;
mod download;
mod feed;
mod files;
mod library;
mod panics;
mod queue;
mod text;
mod theme;
mod widgets;
mod worker;
mod youtube;
mod ytdlp;

use std::fmt::Display;
use std::io::{self, Write};
use std::ops::ControlFlow;
use std::time::Duration;

use chrono::{DateTime, NaiveDateTime, Utc};
use ratatui::crossterm::event;

use widgets::clean;

pub use app::App;
pub use audio::{
    AudioOutput, AudioPlayer, AudioSource, CHANNELS, PlayError, PlaybackCommand, SAMPLE_RATE,
    Samples,
};
pub use config::{
    AutoDeleteConfig, Config, ConfigError, DownloadConfig, Language, Theme, UpdateConfig,
};
pub use download::{DownloadError, DownloadedFile, download};
pub use feed::{LoadError, load_feed, parse_feed};
pub use files::{
    DataLock, Paths, app_directory, append_log, load_library, lock_data, prepare_log,
    prepare_media, save_library,
};
pub use library::{Episode, ItemKey, ItemState, Library, List, PlayerSettings, Podcast, Track};
pub use panics::is_panic_contained;
pub use worker::{Action, BackgroundWorker, Worker};
pub use youtube::TrackSource;
pub use ytdlp::{YtDlp, YtDlpError, YtDlpVersionError, stop_every_yt_dlp};

/// What the run loop waits for.
#[derive(Debug)]
pub enum Event {
    /// A key press, a resize or another event of the terminal.
    Terminal(event::Event),
    /// A signal that ends the app.
    Signal(Signal),
    /// The program has started, at this time of the system clock. It comes exactly once, after
    /// [`prepare_media`], and starts the auto-delete at startup.
    Started(DateTime<Utc>),
    /// [`Action::LoadFeed`] has ended.
    FeedLoaded {
        /// The URL of the action.
        url: String,
        /// The podcast to add, or why there is none.
        result: Result<Podcast, LoadError>,
    },
    /// [`Action::LoadTracks`] has ended.
    TracksLoaded {
        /// The URL of the action, as the user entered it.
        url: String,
        /// The tracks of the URL in their order, without any state, or why there are none.
        result: Result<Vec<Track>, YtDlpError>,
    },
    /// The time since the start of the program, from a clock that never goes back. Changes of the
    /// system time have no effect on it.
    ///
    /// The first one comes at the start with a time of 0 and starts the check at startup. Later
    /// ones come often enough for an interval in minutes, with gaps of any length while the
    /// computer sleeps.
    Tick(Duration),
    /// The local time of the computer, in its time zone. The program sends it immediately before
    /// every [`Event::Tick`]. It only sets the current date and time for the listening time
    /// (about-tab FR-10) and never changes the screen by itself.
    LocalTime(NaiveDateTime),
    /// [`BackgroundWorker::check_yt_dlp`] has ended: the first line of the output of
    /// `yt-dlp --version`, or why there is none (about-tab FR-5). The text may hold control
    /// characters.
    YtDlpVersion(Result<String, YtDlpVersionError>),
    /// [`Action::CheckFeed`] has ended. Each one is answered exactly once, also when its podcast
    /// was removed in the meantime.
    FeedChecked {
        /// The ID of the action.
        id: u64,
        /// The podcast as the feed has it now, or why it cannot be loaded.
        result: Result<Podcast, LoadError>,
    },
    /// [`Action::SaveLibrary`] failed with this reason.
    SaveFailed(String),
    /// More data has arrived for an [`Action::Download`] or [`Action::DownloadTrack`]. The worker
    /// may leave some of these out.
    DownloadProgress {
        /// The ID of the action.
        id: u64,
        /// The bytes that have arrived so far.
        received: u64,
        /// The size of the whole file, if it is known.
        total: Option<u64>,
    },
    /// [`Action::Download`] or [`Action::DownloadTrack`] has ended. This can still arrive after
    /// [`Action::CancelDownload`], and then even with a finished file, which nobody needs any more.
    DownloadFinished {
        /// The ID of the action.
        id: u64,
        /// When it ended.
        time: DateTime<Utc>,
        /// The finished file, or why there is none.
        result: Result<DownloadedFile, DownloadError>,
    },
    /// [`Action::DeleteFile`] has ended.
    FileDeleted {
        /// The title of the action.
        title: String,
        /// The file name of the action.
        file: String,
        /// The reason of the system when the file is still there.
        result: Result<(), String>,
    },
    /// The file of a [`PlaybackCommand::Play`] is loaded, and playing has reached this position.
    PlaybackProgress {
        /// The ID of the command.
        id: u64,
        /// How many [`PlaybackCommand::Seek`]s of this playback were done before. With fewer than
        /// the app has asked for, the position is out of date.
        seeks: u64,
        /// The position in the file in seconds, rounded down.
        position: u64,
        /// The length of the file in seconds, rounded down, or `None` when it is unknown.
        length: Option<u64>,
    },
    /// A playback has reached the end of its file.
    PlaybackEnded {
        /// The ID of the command.
        id: u64,
        /// When it ended.
        time: DateTime<Utc>,
    },
    /// How loud each frequency band of the sound of a [`PlaybackCommand::Play`] is right now, after
    /// the speed change and before the volume (charts FR-2). Sent at least 10 times per second of
    /// played sound.
    SoundLevels {
        /// The ID of the command.
        id: u64,
        /// The level of each of the 16 bands in dB, the lowest band first. The bands are spaced
        /// evenly on a logarithmic scale from 60 Hz to 16,000 Hz; 0 dB is the loudest possible
        /// sample, and a band without sound is below -60 dB.
        levels: [f32; 16],
        /// The last 1024 samples of the sound, the mean of both channels, the newest last, from
        /// -1.0 to 1.0 (player-wave FR-6).
        wave: Vec<f32>,
    },
    /// A file cannot be played, or not any further.
    PlaybackFailed {
        /// The ID of the command.
        id: u64,
        /// The reason.
        error: PlayError,
    },
    /// [`Action::ReadClipboard`] has ended: the text of the clipboard or primary selection, or the
    /// reason why it cannot be read (url-paste FR-5, FR-6).
    ClipboardRead(Result<String, String>),
}

/// A signal that ends the app.
#[derive(Clone, Copy, Debug)]
pub enum Signal {
    /// SIGHUP: the terminal was closed.
    Hangup,
    /// SIGINT, sent with `kill -INT`. The key `Ctrl+C` is a terminal event instead.
    Interrupt,
    /// SIGTERM, sent with `kill`.
    Terminate,
}

impl Signal {
    /// The exit code of the program after this signal.
    pub fn exit_code(self) -> u8 {
        match self {
            Self::Hangup => 129,
            Self::Interrupt => 130,
            Self::Terminate => 143,
        }
    }
}

/// The terminal as the run loop needs it, so tests can pass in a fake.
pub trait Screen {
    /// Draws the current state of `app` on the whole terminal.
    ///
    /// # Errors
    /// Returns the error of the terminal when it cannot be written to.
    fn draw(&mut self, app: &mut App) -> io::Result<()>;

    /// Restores the normal mode, the main screen and the visible cursor.
    ///
    /// # Errors
    /// Returns the error of the terminal when it cannot be written to.
    fn restore(&mut self) -> io::Result<()>;
}

/// Runs `app` until the user quits, or a signal or an error ends it, and returns the exit code.
///
/// Draws on `screen` at the start and after each event from `next_event`, which blocks until an
/// event arrives. Mouse moves and [`Event::Tick`]s within the same second never change the screen,
/// so nothing is drawn after them. `screen` is restored exactly once, also after an error. Only
/// then is an error written to `err`, as one line `poc: <message>`.
///
/// `worker` gets the actions of the app, also those of its last event, and is always finished
/// exactly once before this function returns.
///
/// Returns 0 when the user quit, 1 after an error and [`Signal::exit_code`] after a signal. A
/// failed restore after a signal is ignored, because the terminal may be gone.
pub fn run(
    mut app: App,
    screen: &mut impl Screen,
    worker: &mut impl Worker,
    next_event: impl FnMut() -> io::Result<Event>,
    err: &mut impl Write,
) -> u8 {
    let result = event_loop(&mut app, screen, worker, next_event);
    let restored = screen.restore();
    worker.finish();
    if let Ok(Some(signal)) = result {
        return signal.exit_code();
    }
    match result.and(restored) {
        Ok(()) => 0,
        Err(error) => {
            write_error(err, error);
            1
        }
    }
}

/// Writes `poc: <message>` to `err` as one line, with a space for each control character or line break.
///
/// A failed write is ignored, because there is nowhere left to report it.
pub fn write_error(err: &mut impl Write, message: impl Display) {
    let message = clean(&message.to_string());
    let _ = writeln!(err, "poc: {message}");
}

/// Whether `event` never changes the screen of `app`: a tick within the same second, the local
/// time, which only comes before a tick, or a move of the mouse, which terminals report often.
fn is_idle(app: &App, event: &Event) -> bool {
    match event {
        Event::Tick(time) => !app.is_new_second(*time),
        Event::LocalTime(_) => true,
        Event::Terminal(event::Event::Mouse(mouse)) => mouse.kind == event::MouseEventKind::Moved,
        _ => false,
    }
}

/// Returns the signal that ended the loop, or `None` when the user quit.
fn event_loop(
    app: &mut App,
    screen: &mut impl Screen,
    worker: &mut impl Worker,
    mut next_event: impl FnMut() -> io::Result<Event>,
) -> io::Result<Option<Signal>> {
    let mut changed = true;
    loop {
        if changed {
            screen.draw(app)?;
        }
        let event = next_event()?;
        changed = !is_idle(app, &event);
        let signal = match event {
            Event::Signal(signal) => Some(signal),
            _ => None,
        };
        let flow = app.handle_event(event);
        let ended = flow.is_break();
        let (ControlFlow::Break(actions) | ControlFlow::Continue(actions)) = flow;
        for action in actions {
            worker.start(action);
        }
        if ended {
            return Ok(signal);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use ratatui::crossterm::event::KeyCode;
    use ratatui::layout::Size;

    use super::*;

    struct IdleWorker;

    impl Worker for IdleWorker {
        fn start(&mut self, action: Action) {
            panic!("{action:?}");
        }

        fn finish(&mut self) {}
    }

    /// Records the calls of the run loop; `draw_error` makes drawing fail.
    struct FakeScreen<'a> {
        calls: &'a RefCell<Vec<&'static str>>,
        draw_error: Option<&'static str>,
    }

    impl Screen for FakeScreen<'_> {
        fn draw(&mut self, _app: &mut App) -> io::Result<()> {
            self.calls.borrow_mut().push("draw");
            self.draw_error
                .map_or(Ok(()), |message| Err(io::Error::other(message)))
        }

        fn restore(&mut self) -> io::Result<()> {
            self.calls.borrow_mut().push("restore");
            Ok(())
        }
    }

    #[test]
    fn fr_11_screen_is_drawn_at_start_and_after_a_resize() {
        let calls = RefCell::new(Vec::new());
        let mut screen = FakeScreen {
            calls: &calls,
            draw_error: None,
        };
        let mut events = [
            Event::Terminal(event::Event::Resize(100, 30)),
            Event::Terminal(event::Event::Key(KeyCode::Char('q').into())),
        ]
        .into_iter();
        let mut err = Vec::new();

        let code = run(
            App::new(Size::new(80, 24), Config::default(), Library::default()),
            &mut screen,
            &mut IdleWorker,
            || {
                calls.borrow_mut().push("read");
                Ok(events.next().expect("the app reads on after `q`"))
            },
            &mut err,
        );

        assert_eq!(code, 0);
        assert_eq!(err, b"");
        assert_eq!(*calls.borrow(), ["draw", "read", "draw", "read", "restore"]);
    }

    #[test]
    fn easy_controls_mouse_moves_do_not_redraw() {
        let calls = RefCell::new(Vec::new());
        let mut screen = FakeScreen {
            calls: &calls,
            draw_error: None,
        };
        let moved = event::MouseEvent {
            kind: event::MouseEventKind::Moved,
            column: 3,
            row: 3,
            modifiers: event::KeyModifiers::NONE,
        };
        let mut events = [
            Event::Terminal(event::Event::Mouse(moved)),
            Event::Terminal(event::Event::Key(KeyCode::Char('q').into())),
        ]
        .into_iter();

        let code = run(
            App::new(Size::new(80, 24), Config::default(), Library::default()),
            &mut screen,
            &mut IdleWorker,
            || {
                calls.borrow_mut().push("read");
                Ok(events.next().expect("the app reads on after `q`"))
            },
            &mut Vec::new(),
        );

        assert_eq!(code, 0);
        assert_eq!(*calls.borrow(), ["draw", "read", "read", "restore"]);
    }

    /// about-tab FR-10: the local time only sets the date; the tick after it redraws.
    #[test]
    fn about_tab_local_time_does_not_redraw() {
        let calls = RefCell::new(Vec::new());
        let mut screen = FakeScreen {
            calls: &calls,
            draw_error: None,
        };
        let time = "2026-12-20T10:00:01".parse().unwrap();
        let mut events = [
            Event::LocalTime(time),
            Event::Tick(Duration::from_secs(1)),
            Event::Terminal(event::Event::Key(KeyCode::Char('q').into())),
        ]
        .into_iter();

        let code = run(
            App::new(Size::new(80, 24), Config::default(), Library::default()),
            &mut screen,
            &mut IdleWorker,
            || {
                calls.borrow_mut().push("read");
                Ok(events.next().expect("the app reads on after `q`"))
            },
            &mut Vec::new(),
        );

        assert_eq!(code, 0);
        let expected = ["draw", "read", "read", "draw", "read", "restore"];
        assert_eq!(*calls.borrow(), expected);
    }

    /// charts FR-4, FR-7: the sound meter and the speed chart change with these events, so the
    /// screen is drawn after each of them.
    #[test]
    fn charts_ticks_and_sound_levels_redraw() {
        let calls = RefCell::new(Vec::new());
        let mut screen = FakeScreen {
            calls: &calls,
            draw_error: None,
        };
        let mut events = [
            Event::Tick(Duration::from_secs(1)),
            Event::SoundLevels {
                id: 0,
                levels: [0.0; 16],
                wave: vec![0.0; 1024],
            },
            Event::Terminal(event::Event::Key(KeyCode::Char('q').into())),
        ]
        .into_iter();

        let code = run(
            App::new(Size::new(80, 24), Config::default(), Library::default()),
            &mut screen,
            &mut IdleWorker,
            || {
                calls.borrow_mut().push("read");
                Ok(events.next().expect("the app reads on after `q`"))
            },
            &mut Vec::new(),
        );

        assert_eq!(code, 0);
        let expected = ["draw", "read", "draw", "read", "draw", "read", "restore"];
        assert_eq!(*calls.borrow(), expected);
    }

    #[test]
    fn c_26_control_characters_in_an_error_become_spaces() {
        let mut err = Vec::new();
        write_error(&mut err, "a\nb\r\nc\x1b[31m\u{85}d\u{2028}e\u{202e}f");
        assert_eq!(String::from_utf8(err).unwrap(), "poc: a b  c [31m d e f\n");
    }

    #[test]
    fn fr_3_exit_code_is_128_plus_the_signal_number() {
        assert_eq!(Signal::Hangup.exit_code(), 129);
        assert_eq!(Signal::Interrupt.exit_code(), 130);
        assert_eq!(Signal::Terminate.exit_code(), 143);
    }

    #[test]
    fn fr_14_failed_draw_restores_the_terminal_and_is_reported() {
        let calls = RefCell::new(Vec::new());
        let mut screen = FakeScreen {
            calls: &calls,
            draw_error: Some("no screen"),
        };
        let mut err = Vec::new();

        let code = run(
            App::new(Size::new(80, 24), Config::default(), Library::default()),
            &mut screen,
            &mut IdleWorker,
            || panic!("the app reads on after a failed draw"),
            &mut err,
        );

        assert_eq!(code, 1);
        assert_eq!(String::from_utf8(err).unwrap(), "poc: no screen\n");
        assert_eq!(*calls.borrow(), ["draw", "restore"]);
    }
}
