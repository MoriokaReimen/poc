//! Podcast on Console: a podcast player with a text user interface.
#![warn(missing_docs)]
#![forbid(unsafe_code)]

mod app;

use std::io::{self, Write};

use ratatui::crossterm::event::Event;

pub use app::App;

/// The terminal as the run loop needs it, so tests can pass in a fake.
pub trait Screen {
    /// Draws the current state of `app` on the whole terminal.
    ///
    /// # Errors
    /// Returns the error of the terminal when it cannot be written to.
    fn draw(&mut self, app: &App) -> io::Result<()>;

    /// Restores the normal mode, the main screen and the visible cursor.
    ///
    /// # Errors
    /// Returns the error of the terminal when it cannot be written to.
    fn restore(&mut self) -> io::Result<()>;
}

/// Runs `app` until the user quits or an error ends it, and returns the exit code.
///
/// Draws on `screen` at the start and after each event from `next_event`, which blocks until an
/// event arrives. `screen` is restored exactly once, also after an error. Only then is an error
/// written to `err`, as one line `poc: <message>`.
///
/// Returns 0 when the user quit and 1 after an error.
pub fn run(
    mut app: App,
    screen: &mut impl Screen,
    next_event: impl FnMut() -> io::Result<Event>,
    err: &mut impl Write,
) -> u8 {
    let result = event_loop(&mut app, screen, next_event);
    // `and` evaluates its argument, so the terminal is restored after an error too.
    match result.and(screen.restore()) {
        Ok(()) => 0,
        Err(error) => {
            // When stderr fails as well, there is nowhere left to report it.
            let _ = writeln!(err, "poc: {error}");
            1
        }
    }
}

fn event_loop(
    app: &mut App,
    screen: &mut impl Screen,
    mut next_event: impl FnMut() -> io::Result<Event>,
) -> io::Result<()> {
    loop {
        screen.draw(app)?;
        if app.handle_event(&next_event()?).is_break() {
            return Ok(());
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use ratatui::crossterm::event::KeyCode;
    use ratatui::layout::Size;

    use super::*;

    /// Records the calls of the run loop; `draw_error` makes drawing fail.
    struct FakeScreen<'a> {
        calls: &'a RefCell<Vec<&'static str>>,
        draw_error: Option<&'static str>,
    }

    impl Screen for FakeScreen<'_> {
        fn draw(&mut self, _app: &App) -> io::Result<()> {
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
            Event::Resize(100, 30),
            Event::Key(KeyCode::Char('q').into()),
        ]
        .into_iter();
        let mut err = Vec::new();

        let code = run(
            App::new(Size::new(80, 24)),
            &mut screen,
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
    fn fr_14_failed_draw_restores_the_terminal_and_is_reported() {
        let calls = RefCell::new(Vec::new());
        let mut screen = FakeScreen {
            calls: &calls,
            draw_error: Some("no screen"),
        };
        let mut err = Vec::new();

        let code = run(
            App::new(Size::new(80, 24)),
            &mut screen,
            || panic!("the app reads on after a failed draw"),
            &mut err,
        );

        assert_eq!(code, 1);
        assert_eq!(String::from_utf8(err).unwrap(), "poc: no screen\n");
        assert_eq!(*calls.borrow(), ["draw", "restore"]);
    }
}
