//! Thin entry point of the `poc` program.
#![warn(missing_docs)]
#![forbid(unsafe_code)]

use std::env;
use std::fmt::Display;
use std::fs;
use std::io::{self, IsTerminal, stdout};
use std::mem;
use std::panic;
use std::process::ExitCode;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

use poc::{App, Config, Event, Screen, Signal, run, write_error};
use ratatui::DefaultTerminal;
use ratatui::crossterm::{cursor::Show, event, execute};
use ratatui::layout::Size;
use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
use signal_hook::iterator::Signals;

/// How long an error waits for the signal that may explain it.
const SIGNAL_WAIT: Duration = Duration::from_millis(100);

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
        // `try_restore` leaves the cursor hidden. `and` evaluates its argument, so both always run.
        self.terminal.show_cursor().and(ratatui::try_restore())
    }
}

fn main() -> ExitCode {
    if let Some(argument) = env::args_os().nth(1) {
        return fail(
            format_args!("unexpected argument: {}", argument.display()),
            2,
        );
    }
    match load_config() {
        Ok(mut config) => {
            let locale = ["LC_ALL", "LC_MESSAGES", "LANG"].map(env::var_os);
            config.language = config.language.resolve(locale);
            start(config)
        }
        Err(message) => fail(message, 1),
    }
}

/// Reads the configuration file, and returns the error message when that fails.
fn load_config() -> Result<Config, String> {
    let path = Config::path(env::var_os("XDG_CONFIG_HOME"), env::var_os("HOME"))
        .ok_or("HOME is not set")?;
    let text = match fs::read_to_string(&path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Config::default()),
        text => text.map_err(|error| format!("{}: {error}", path.display()))?,
    };
    Config::parse(&text)
        .map_err(|error| format!("{}:{}: {}", path.display(), error.line, error.reason))
}

/// Runs the app in the terminal until it ends, and returns the exit code of the program.
fn start(config: Config) -> ExitCode {
    if !io::stdin().is_terminal() || !stdout().is_terminal() {
        return fail("not a terminal", 1);
    }
    let (sender, events) = channel();
    // Before raw mode, so that a signal during the startup does not skip the restore.
    if let Err(error) = send_signals(sender.clone()) {
        return fail(error, 1);
    }
    match start_terminal() {
        Ok((terminal, size)) => {
            send_terminal_events(sender.clone());
            let mut screen = RealScreen {
                terminal,
                events: sender,
            };
            let code = run(
                App::new(size, config),
                &mut screen,
                || next_event(&events),
                &mut io::stderr(),
            );
            // Dropping the terminal writes to stderr when the cursor could not be restored.
            mem::forget(screen);
            ExitCode::from(code)
        }
        Err(error) => {
            // The setup may have failed halfway; its own error is the one to report.
            let _ = ratatui::try_restore();
            match signal_soon(&events) {
                Some(signal) => ExitCode::from(signal.exit_code()),
                None => fail(error, 1),
            }
        }
    }
}

/// Handles SIGHUP, SIGINT and SIGTERM from now on, and sends them to `events` from a thread.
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
        default_hook(info);
    }));
    let terminal = ratatui::try_init()?;
    let size = terminal.size()?;
    Ok((terminal, size))
}

/// Writes `poc: <message>` to stderr and returns `code`.
fn fail(message: impl Display, code: u8) -> ExitCode {
    write_error(&mut io::stderr(), message);
    ExitCode::from(code)
}

#[cfg(test)]
mod tests {
    use super::*;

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
