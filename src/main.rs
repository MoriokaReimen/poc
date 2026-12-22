//! Thin entry point of the `poc` program.
#![warn(missing_docs)]
#![forbid(unsafe_code)]

use std::env;
use std::fmt::Display;
use std::fs;
#[cfg(unix)]
use std::fs::File;
use std::io::{self, IsTerminal, Write, stdout};
use std::mem;
#[cfg(unix)]
use std::os::fd::AsFd;
use std::panic;
use std::path::{Path, PathBuf};
use std::process::{self, ExitCode};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

use chrono::{Local, Utc};
use poc::{
    App, BackgroundWorker, Config, Event, Library, Paths, Screen, Signal, app_directory,
    is_panic_contained, load_library, lock_data, prepare_log, prepare_media, run, start_mcp,
    stop_every_yt_dlp, write_error,
};
use ratatui::DefaultTerminal;
use ratatui::crossterm::{cursor::Show, event, execute};
#[cfg(windows)]
use ratatui::crossterm::{
    event::{DisableMouseCapture, EnableMouseCapture},
    terminal::disable_raw_mode,
};
use ratatui::layout::Size;
#[cfg(unix)]
use rustix::stdio::dup2_stderr;
#[cfg(unix)]
use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
#[cfg(unix)]
use signal_hook::iterator::Signals;

/// The variables that name the base directories of the configuration and of all other files when no
/// `XDG_*` variable does.
#[cfg(unix)]
const BASES: [&str; 2] = ["HOME", "HOME"];
/// See above (cross-platform FR-2 to FR-4).
#[cfg(windows)]
const BASES: [&str; 2] = ["APPDATA", "LOCALAPPDATA"];
/// How long an error waits for the signal that may explain it.
const SIGNAL_WAIT: Duration = Duration::from_millis(100);
/// Turns on mouse reporting: presses and releases (no moves), in the SGR format (easy-controls FR-9),
/// and bracketed paste (url-paste FR-1).
#[cfg(unix)]
const MOUSE_ON: &[u8] = b"\x1b[?1000h\x1b[?1006h\x1b[?2004h";
/// Turns bracketed paste and mouse reporting off again.
#[cfg(unix)]
const MOUSE_OFF: &[u8] = b"\x1b[?2004l\x1b[?1006l\x1b[?1000l";
/// The time between two [`Event::Tick`]s.
const TICK_INTERVAL: Duration = Duration::from_millis(250);

struct RealScreen {
    terminal: DefaultTerminal,
    events: Sender<io::Result<Event>>,
}

impl Screen for RealScreen {
    fn draw(&mut self, app: &mut App) -> io::Result<()> {
        if let Err(error) = self.terminal.draw(|frame| app.draw(frame)) {
            // Reported as the next event, so that `next_event` can prefer a signal to it.
            self.events.send(Err(error)).map_err(io::Error::other)?;
        }
        Ok(())
    }

    fn restore(&mut self) -> io::Result<()> {
        // `try_restore` leaves the cursor hidden. `and` evaluates its argument, so all always run.
        let mouse = mouse_off();
        mouse
            .and(self.terminal.show_cursor())
            .and(ratatui::try_restore())
    }
}

fn main() -> ExitCode {
    if let Some(argument) = env::args_os().nth(1) {
        return fail(
            format_args!("unexpected argument: {}", argument.display()),
            2,
        );
    }
    start().unwrap_or_else(|message| fail(message, 1))
}

/// Does the startup checks and runs the app, and returns the exit code of the program.
///
/// Returns the error message of the first check that fails.
fn start() -> Result<ExitCode, String> {
    let mut config = load_config()?;
    let locale = ["LC_ALL", "LC_MESSAGES", "LANG"].map(env::var_os);
    config.language = config.language.resolve(locale);

    let data_dir = directory("XDG_DATA_HOME", ".local/share")?;
    // Held until the app has ended.
    let _lock = lock_data(&data_dir)?;
    let mut library = load_library(&data_dir)?;
    if !io::stdin().is_terminal() || !stdout().is_terminal() {
        return Err("not a terminal".to_owned());
    }

    let state_dir = directory("XDG_STATE_HOME", ".local/state").ok();
    if let Some(state_dir) = &state_dir {
        // C-27: a log that cannot be written is ignored.
        let _ = prepare_log(state_dir);
    }
    prepare_media(&data_dir, &mut library);
    let (sender, events) = channel();
    // The receiver is still there. Auto-delete runs when the app handles this event.
    let _ = sender.send(Ok(Event::Started(Utc::now())));
    if config.mcp.enabled {
        serve_mcp(&data_dir, config.mcp.port, &sender);
    }
    let worker = BackgroundWorker::new(data_dir, state_dir, sender.clone());
    Ok(run_in_terminal(config, library, worker, sender, &events))
}

/// Returns the directory of POC that the variable `xdg` or the default base directory gives, see
/// [`app_directory`], or the error message when neither is known. Not for the configuration.
fn directory(xdg: &str, default: &str) -> Result<PathBuf, String> {
    let [_, base] = BASES;
    // On Windows, the base directory itself is the default.
    let default = if cfg!(windows) { "" } else { default };
    app_directory(env::var_os(xdg), env::var_os(base), default)
        .ok_or_else(|| format!("{base} is not set"))
}

/// Starts the MCP server, and sends the app its URL or the reason why it cannot start.
fn serve_mcp(data_dir: &Path, port: u16, sender: &Sender<io::Result<Event>>) {
    let result = start_mcp(data_dir, port, sender.clone());
    let result = result.map_err(|error| error.to_string());
    // The receiver is still there.
    let _ = sender.send(Ok(Event::McpStarted(result)));
}

/// Reads the configuration file, and returns the error message when that fails.
fn load_config() -> Result<Config, String> {
    let [base, _] = BASES;
    let path = Config::path(env::var_os("XDG_CONFIG_HOME"), env::var_os(base))
        .ok_or_else(|| format!("{base} is not set"))?;
    let text = match fs::read_to_string(&path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Config::default()),
        text => text.map_err(|error| format!("{}: {error}", path.display()))?,
    };
    Config::parse(&text)
        .map_err(|error| format!("{}:{}: {}", path.display(), error.line, error.reason))
}

/// Runs the app in the terminal until it ends, and returns the exit code of the program.
///
/// `events` receives what is sent to `sender`.
fn run_in_terminal(
    config: Config,
    library: Library,
    worker: BackgroundWorker,
    sender: Sender<io::Result<Event>>,
    events: &Receiver<io::Result<Event>>,
) -> ExitCode {
    // Before raw mode, so that a signal during the startup does not skip the restore. Windows has no
    // signals (cross-platform FR-10).
    #[cfg(unix)]
    if let Err(error) = send_signals(sender.clone()) {
        return fail(error, 1);
    }
    let mut stderr = match mute_stderr() {
        Ok(stderr) => stderr,
        Err(error) => return fail(error, 1),
    };
    match start_terminal() {
        Ok((terminal, size)) => {
            let app = App::new(size, config, library).with_paths(paths());
            run_app(app, terminal, worker, sender, events, &mut stderr)
        }
        Err(error) => {
            // The setup may have failed halfway; its own error is the one to report.
            let _ = mouse_off();
            let _ = ratatui::try_restore();
            match signal_soon(events) {
                Some(signal) => ExitCode::from(signal.exit_code()),
                None => fail_on(&mut stderr, error, 1),
            }
        }
    }
}

/// The paths of the files for the About tab.
fn paths() -> Paths {
    let [config_home, data_home, state_home] =
        ["XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_STATE_HOME"].map(env::var_os);
    #[cfg(unix)]
    return Paths::new(config_home, data_home, state_home, env::var_os("HOME"));
    #[cfg(windows)]
    {
        let [app_data, local_app_data] = BASES.map(env::var_os);
        Paths::new(config_home, data_home, state_home, app_data, local_app_data)
    }
}

/// Hides everything that libraries write to stderr from now on, and returns the real stderr for
/// the messages of POC. A panic still writes to the real one.
///
/// The audio system of Linux writes messages of its own, which would damage the screen (C-23).
#[cfg(unix)]
fn mute_stderr() -> io::Result<File> {
    let real = File::from(io::stderr().as_fd().try_clone_to_owned()?);
    let hook_stderr = real.try_clone()?;
    dup2_stderr(File::options().write(true).open("/dev/null")?)?;
    let default_hook = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        let _ = dup2_stderr(&hook_stderr);
        default_hook(info);
    }));
    Ok(real)
}

/// Returns the real stderr for the messages of POC. Libraries write nothing to it on Windows, so
/// nothing is hidden.
#[cfg(windows)]
fn mute_stderr() -> io::Result<io::Stderr> {
    // Not a `File`, which would skip the conversion to the characters of the console.
    Ok(io::stderr())
}

/// Runs `app` in the prepared `terminal`, see [`run_in_terminal`]. Errors go to `stderr`.
fn run_app(
    app: App,
    terminal: DefaultTerminal,
    mut worker: BackgroundWorker,
    sender: Sender<io::Result<Event>>,
    events: &Receiver<io::Result<Event>>,
    stderr: &mut impl Write,
) -> ExitCode {
    send_terminal_events(sender.clone());
    send_ticks(sender.clone());
    // Here, because `run` ends with `Worker::finish`, which stops it (about-tab FR-5).
    worker.check_yt_dlp();
    let mut screen = RealScreen {
        terminal,
        events: sender,
    };
    let code = run(app, &mut screen, &mut worker, || next_event(events), stderr);
    // Dropping the terminal writes to stderr when the cursor could not be restored.
    mem::forget(screen);
    match worker.save_error() {
        // C-22, C-23: an error was already written, and a signal writes nothing.
        Some(reason) if code == 0 => {
            fail_on(stderr, format_args!("Cannot save library: {reason}"), 1)
        }
        _ => ExitCode::from(code),
    }
}

/// Handles SIGHUP, SIGINT and SIGTERM from now on, and sends them to `events` from a thread.
#[cfg(unix)]
fn send_signals(events: Sender<io::Result<Event>>) -> io::Result<()> {
    let mut signals = Signals::new([SIGHUP, SIGINT, SIGTERM])?;
    thread::spawn(move || {
        for signal in signals.forever() {
            let signal = match signal {
                SIGHUP => Signal::Hangup,
                SIGINT => Signal::Interrupt,
                _ => Signal::Terminate,
            };
            if events.send(Ok(Event::Signal(signal))).is_err() {
                return;
            }
        }
    });
    Ok(())
}

/// Sends the events of the terminal to `events` from a thread, up to the first error.
fn send_terminal_events(events: Sender<io::Result<Event>>) {
    thread::spawn(move || {
        loop {
            let event = event::read().map(Event::Terminal);
            let failed = event.is_err();
            if events.send(event).is_err() || failed {
                return;
            }
        }
    });
}

/// Sends the time since now to `events` from a thread, at once and then at intervals, each time
/// after the local time.
fn send_ticks(events: Sender<io::Result<Event>>) {
    let start = Instant::now();
    thread::spawn(move || {
        loop {
            let local_time = Event::LocalTime(Local::now().naive_local());
            let sent = events.send(Ok(local_time));
            if sent
                .and_then(|()| events.send(Ok(Event::Tick(start.elapsed()))))
                .is_err()
            {
                return;
            }
            thread::sleep(TICK_INTERVAL);
        }
    });
}

/// Waits for the next event.
///
/// Closing the terminal makes reading and drawing fail, perhaps before SIGHUP arrives. So after
/// an error, a signal that arrives shortly is returned instead.
fn next_event(events: &Receiver<io::Result<Event>>) -> io::Result<Event> {
    events
        .recv()
        .map_err(io::Error::other)?
        .or_else(|error| signal_soon(events).map(Event::Signal).ok_or(error))
}

/// Returns the first signal that arrives within [`SIGNAL_WAIT`], and drops the events before it.
fn signal_soon(events: &Receiver<io::Result<Event>>) -> Option<Signal> {
    let deadline = Instant::now() + SIGNAL_WAIT;
    while let Ok(event) = events.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
        if let Ok(Event::Signal(signal)) = event {
            return Some(signal);
        }
    }
    None
}

/// Switches to raw mode and the alternate screen, and returns the terminal with its size.
fn start_terminal() -> io::Result<(DefaultTerminal, Size)> {
    // The hook of `try_init` restores all but the cursor, then calls this one.
    let default_hook = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        let _ = execute!(stdout(), Show);
        let _ = mouse_off();
        default_hook(info);
        stop_every_yt_dlp();
        // A panic on a background thread would leave the app running on the restored terminal.
        process::exit(101);
    }));
    let terminal = ratatui::try_init()?;
    // Around all other hooks, because the one of `try_init` restores the terminal.
    let hook = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        if !is_panic_contained() {
            hook(info);
        }
    }));
    mouse_on()?;
    let size = terminal.size()?;
    Ok((terminal, size))
}

/// Turns on the mouse and bracketed paste, see [`MOUSE_ON`].
#[cfg(unix)]
fn mouse_on() -> io::Result<()> {
    write_terminal(MOUSE_ON)
}

/// Turns on the mouse, which on Windows is a mode of the console. It has no bracketed paste there.
#[cfg(windows)]
fn mouse_on() -> io::Result<()> {
    execute!(stdout(), EnableMouseCapture)
}

/// Turns the mouse and bracketed paste off again.
#[cfg(unix)]
fn mouse_off() -> io::Result<()> {
    write_terminal(MOUSE_OFF)
}

/// Turns the mouse off again. Fails when it was never on, and then changes nothing.
#[cfg(windows)]
fn mouse_off() -> io::Result<()> {
    execute!(stdout(), DisableMouseCapture)?;
    // That goes back to the mode at `mouse_on`, which was the raw one. A panic hook may have left
    // it before.
    disable_raw_mode()
}

/// Writes the control sequence `sequence` to the terminal at once.
#[cfg(unix)]
fn write_terminal(sequence: &[u8]) -> io::Result<()> {
    let mut stdout = stdout();
    stdout.write_all(sequence)?;
    stdout.flush()
}

/// Writes `poc: <message>` to stderr and returns `code`.
fn fail(message: impl Display, code: u8) -> ExitCode {
    fail_on(&mut io::stderr(), message, code)
}

/// Writes `poc: <message>` to `stderr` and returns `code`.
fn fail_on(stderr: &mut impl Write, message: impl Display, code: u8) -> ExitCode {
    write_error(stderr, message);
    ExitCode::from(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// charts FR-7: the speed chart has one value per second, so a second never passes without
    /// a tick.
    #[test]
    fn charts_fr_7_ticks_come_at_least_once_per_second() {
        assert!(TICK_INTERVAL <= Duration::from_secs(1), "{TICK_INTERVAL:?}");
    }

    #[test]
    fn signal_shortly_after_an_error_replaces_it() {
        let (sender, events) = channel();
        sender.send(Err(io::Error::other("gone"))).unwrap();
        sender.send(Err(io::Error::other("gone"))).unwrap();
        sender.send(Ok(Event::Signal(Signal::Hangup))).unwrap();

        let event = next_event(&events);

        assert!(matches!(event, Ok(Event::Signal(Signal::Hangup))));
    }

    #[test]
    fn error_without_a_signal_is_returned() {
        let (sender, events) = channel();
        sender.send(Err(io::Error::other("gone"))).unwrap();
        // Ends the wait for a signal at once.
        drop(sender);

        let error = next_event(&events).unwrap_err();

        assert_eq!(error.to_string(), "gone");
    }
}
