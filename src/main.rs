//! Thin entry point of the `poc` program.
#![warn(missing_docs)]
#![forbid(unsafe_code)]

use std::fmt::Display;
use std::io::{self, IsTerminal, Write, stdout};
use std::panic;
use std::process::ExitCode;

use poc::{App, Screen, run};
use ratatui::DefaultTerminal;
use ratatui::crossterm::{cursor::Show, event, execute};
use ratatui::layout::Size;

struct RealScreen(DefaultTerminal);

impl Screen for RealScreen {
    fn draw(&mut self, app: &App) -> io::Result<()> {
        self.0.draw(|frame| app.draw(frame))?;
        Ok(())
    }

    fn restore(&mut self) -> io::Result<()> {
        // `try_restore` leaves the cursor hidden. `and` evaluates its argument, so both always run.
        self.0.show_cursor().and(ratatui::try_restore())
    }
}

fn main() -> ExitCode {
    if let Some(argument) = std::env::args_os().nth(1) {
        return fail(
            format_args!("unexpected argument: {}", argument.display()),
            2,
        );
    }
    if !io::stdin().is_terminal() || !stdout().is_terminal() {
        return fail("not a terminal", 1);
    }
    match start_terminal() {
        Ok((terminal, size)) => ExitCode::from(run(
            App::new(size),
            &mut RealScreen(terminal),
            event::read,
            &mut io::stderr(),
        )),
        Err(error) => {
            // The setup may have failed halfway; its own error is the one to report.
            let _ = ratatui::try_restore();
            fail(error, 1)
        }
    }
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
    // Not `eprintln!`, which panics when stderr cannot be written to.
    let _ = writeln!(io::stderr(), "poc: {message}");
    ExitCode::from(code)
}
