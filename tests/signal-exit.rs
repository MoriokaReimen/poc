//! Acceptance tests of `specs/signal-exit/requirement.md`.

use std::io;

use poc::{App, Config, Event, Screen, Signal, run};
use ratatui::crossterm::event::{Event as TerminalEvent, KeyCode};
use ratatui::layout::Size;

/// Counts the restores; `restore_error` makes them fail.
#[derive(Default)]
struct FakeScreen {
    restores: usize,
    restore_error: Option<&'static str>,
}

impl Screen for FakeScreen {
    fn draw(&mut self, _app: &mut App) -> io::Result<()> {
        Ok(())
    }

    fn restore(&mut self) -> io::Result<()> {
        self.restores += 1;
        self.restore_error
            .map_or(Ok(()), |message| Err(io::Error::other(message)))
    }
}

/// Runs the app with these events, which must all be read. Returns the exit code.
///
/// Also checks what holds after every signal: one restore and an empty error output.
fn exit_code(width: u16, mut screen: FakeScreen, events: Vec<Event>) -> u8 {
    let mut events = events.into_iter();
    let mut err = Vec::new();
    let code = run(
        App::new(Size::new(width, 24), Config::default()),
        &mut screen,
        || Ok(events.next().expect("the app did not end")),
        &mut err,
    );
    assert!(events.next().is_none(), "the app ended too early");
    assert_eq!(screen.restores, 1);
    assert_eq!(String::from_utf8(err).unwrap(), "");
    code
}

fn exit_code_after(signal: Signal) -> u8 {
    exit_code(80, FakeScreen::default(), vec![Event::Signal(signal)])
}

#[test]
fn ac_1_sigterm_restores_the_terminal_and_exits_with_143() {
    assert_eq!(exit_code_after(Signal::Terminate), 143);
}

#[test]
fn ac_2_sigint_exits_with_130() {
    assert_eq!(exit_code_after(Signal::Interrupt), 130);
}

#[test]
fn ac_2_sighup_exits_with_129() {
    assert_eq!(exit_code_after(Signal::Hangup), 129);
}

#[test]
fn ac_3_sigterm_ends_the_app_while_help_is_open() {
    let events = vec![
        Event::Terminal(TerminalEvent::Key(KeyCode::Char('?').into())),
        Event::Signal(Signal::Terminate),
    ];
    assert_eq!(exit_code(80, FakeScreen::default(), events), 143);
}

#[test]
fn ac_3_sigterm_ends_the_app_on_a_small_terminal() {
    let events = vec![Event::Signal(Signal::Terminate)];
    assert_eq!(exit_code(79, FakeScreen::default(), events), 143);
}

#[test]
fn ac_4_failed_restore_after_sighup_is_not_reported() {
    let screen = FakeScreen {
        restore_error: Some("gone"),
        ..FakeScreen::default()
    };
    let events = vec![Event::Signal(Signal::Hangup)];
    assert_eq!(exit_code(80, screen, events), 129);
}
