//! Acceptance tests of `specs/app-shell/requirement.md`.

use std::cell::RefCell;
use std::io::{self, Write};
use std::ops::ControlFlow;
use std::process::{Command, Output, Stdio};

use poc::{App, Config, Screen, run};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Size;
use ratatui::style::{Color, Modifier};

const MAIN: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/specs/app-shell/main-80x24.txt"
));
const HELP: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/specs/app-shell/help-80x24.txt"
));

const CTRL_C: Event = Event::Key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL));

fn key(c: char) -> Event {
    Event::Key(KeyCode::Char(c).into())
}

const TAB: Event = Event::Key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
const ESC: Event = Event::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));

/// The app on an in-memory screen that is redrawn after each event.
struct Tui {
    app: App,
    terminal: Terminal<TestBackend>,
}

impl Tui {
    fn start(width: u16, height: u16) -> Self {
        let mut tui = Self {
            app: App::new(Size::new(width, height), Config::default()),
            terminal: Terminal::new(TestBackend::new(width, height)).unwrap(),
        };
        tui.draw();
        tui
    }

    fn draw(&mut self) {
        self.terminal.draw(|frame| self.app.draw(frame)).unwrap();
    }

    /// Sends an event that must not end the app.
    fn send(&mut self, event: Event) {
        assert_eq!(
            self.app.handle_event(&event),
            ControlFlow::Continue(()),
            "{event:?} ended the app"
        );
        self.draw();
    }

    fn resize(&mut self, width: u16, height: u16) {
        self.terminal.backend_mut().resize(width, height);
        self.send(Event::Resize(width, height));
    }

    /// All rows, without spaces at the end.
    fn rows(&self) -> Vec<String> {
        let buffer = self.terminal.backend().buffer();
        (0..buffer.area.height)
            .map(|y| {
                let row: String = (0..buffer.area.width)
                    .map(|x| buffer[(x, y)].symbol())
                    .collect();
                row.trim_end().to_owned()
            })
            .collect()
    }

    /// The text in reversed video on row 1 and the column (from 1) where it starts.
    fn selected_label(&self) -> (u16, String) {
        let buffer = self.terminal.backend().buffer();
        let reversed: Vec<u16> = (0..buffer.area.width)
            .filter(|&x| buffer[(x, 0)].modifier.contains(Modifier::REVERSED))
            .collect();
        let text = reversed.iter().map(|&x| buffer[(x, 0)].symbol()).collect();
        (reversed.first().map_or(0, |x| x + 1), text)
    }

    fn assert_tab(&self, column: u16, label: &str, title: &str, text: &str) {
        let rows = self.rows();
        assert_eq!(self.selected_label(), (column, label.to_owned()));
        assert_eq!(rows[1], panel_top(title, 80));
        assert_eq!(rows[2], format!("│ {text:<77}│"));
    }

    fn assert_podcasts(&self) {
        self.assert_tab(1, " 1 Podcasts ", "Podcasts", "No podcasts yet");
    }

    fn assert_my_lists(&self) {
        self.assert_tab(14, " 2 My Lists ", "My Lists", "No lists yet");
    }

    fn assert_youtube_music(&self) {
        self.assert_tab(27, " 3 YouTube Music ", "YouTube Music", "No tracks yet");
    }

    fn assert_downloads(&self) {
        self.assert_tab(45, " 4 Downloads ", "Downloads", "No downloads yet");
    }
}

/// The top border of a panel over the whole width.
fn panel_top(title: &str, width: usize) -> String {
    let line = "─".repeat(width - title.chars().count() - 4);
    format!("╭ {title} {line}╮")
}

fn fixture(text: &str) -> Vec<&str> {
    let rows: Vec<&str> = text.lines().map(str::trim_end).collect();
    assert_eq!(rows.len(), 24);
    rows
}

/// What the run loop did, in order.
#[derive(Debug, PartialEq)]
enum Call {
    Draw,
    Restore,
    Error(String),
}

struct FakeScreen<'a>(&'a RefCell<Vec<Call>>);

impl Screen for FakeScreen<'_> {
    fn draw(&mut self, _app: &mut App) -> io::Result<()> {
        self.0.borrow_mut().push(Call::Draw);
        Ok(())
    }

    fn restore(&mut self) -> io::Result<()> {
        self.0.borrow_mut().push(Call::Restore);
        Ok(())
    }
}

/// Error output that joins consecutive writes into one `Call::Error`.
struct FakeErr<'a>(&'a RefCell<Vec<Call>>);

impl Write for FakeErr<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let text = std::str::from_utf8(bytes).unwrap();
        let mut calls = self.0.borrow_mut();
        if let Some(Call::Error(written)) = calls.last_mut() {
            written.push_str(text);
        } else {
            calls.push(Call::Error(text.to_owned()));
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Runs the app with these events. Returns the exit code and the calls other than draws.
fn run_app(width: u16, height: u16, events: Vec<io::Result<Event>>) -> (u8, Vec<Call>) {
    let calls = RefCell::new(Vec::new());
    let mut events = events
        .into_iter()
        .map(|event| event.map(poc::Event::Terminal));
    let code = run(
        App::new(Size::new(width, height), Config::default()),
        &mut FakeScreen(&calls),
        || events.next().expect("the app did not end"),
        &mut FakeErr(&calls),
    );
    assert!(events.next().is_none(), "the app ended too early");
    let mut calls = calls.into_inner();
    calls.retain(|call| *call != Call::Draw);
    (code, calls)
}

/// Runs the built program with pipes for stdin, stdout and stderr.
fn run_program(command: &mut Command) -> Output {
    command.stdin(Stdio::piped()).output().unwrap()
}

/// The built program with an empty configuration directory instead of the one of the user.
fn poc() -> Command {
    // POC never writes there, so the tests can share it.
    let config_home = concat!(env!("CARGO_TARGET_TMPDIR"), "/app-shell");
    std::fs::create_dir_all(config_home).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_poc"));
    command.env("XDG_CONFIG_HOME", config_home);
    command
}

fn assert_output(output: &Output, stderr: &str, code: i32) {
    assert_eq!(String::from_utf8_lossy(&output.stdout), "");
    assert_eq!(String::from_utf8_lossy(&output.stderr), stderr);
    assert_eq!(output.status.code(), Some(code));
}

#[test]
fn ac_1_start_screen_equals_fixture() {
    let tui = Tui::start(80, 24);
    assert_eq!(tui.rows(), fixture(MAIN));
}

#[test]
fn ac_1_only_podcasts_label_is_reversed() {
    let tui = Tui::start(80, 24);
    assert_eq!(tui.selected_label(), (1, " 1 Podcasts ".to_owned()));
}

#[test]
fn ac_2_number_keys_select_tabs() {
    let mut tui = Tui::start(80, 24);
    tui.send(key('2'));
    tui.assert_my_lists();
    tui.send(key('3'));
    tui.assert_youtube_music();
    tui.send(key('4'));
    tui.assert_downloads();
    tui.send(key('1'));
    tui.assert_podcasts();
}

#[test]
fn ac_3_tab_key_cycles_through_tabs() {
    let mut tui = Tui::start(80, 24);
    tui.send(TAB);
    tui.assert_my_lists();
    tui.send(TAB);
    tui.assert_youtube_music();
    tui.send(TAB);
    tui.assert_downloads();
    tui.send(TAB);
    tui.assert_podcasts();
}

#[test]
fn ac_4_question_mark_opens_help() {
    let mut tui = Tui::start(80, 24);
    tui.send(key('?'));
    assert_eq!(tui.rows(), fixture(HELP));
}

#[test]
fn ac_5_question_mark_closes_help() {
    let mut tui = Tui::start(80, 24);
    tui.send(key('?'));
    tui.send(key('?'));
    assert_eq!(tui.rows(), fixture(MAIN));
}

#[test]
fn ac_5_esc_closes_help() {
    let mut tui = Tui::start(80, 24);
    tui.send(key('?'));
    tui.send(ESC);
    assert_eq!(tui.rows(), fixture(MAIN));
}

#[test]
fn ac_6_other_keys_do_nothing_while_help_is_open() {
    let mut tui = Tui::start(80, 24);
    tui.send(key('?'));
    for event in [key('2'), TAB, key('q')] {
        tui.send(event);
        assert_eq!(tui.rows(), fixture(HELP));
    }
}

#[test]
fn ac_7_q_quits_with_code_0() {
    assert_eq!(run_app(80, 24, vec![Ok(key('q'))]).0, 0);
}

#[test]
fn ac_8_ctrl_c_quits_with_code_0() {
    assert_eq!(run_app(80, 24, vec![Ok(CTRL_C)]).0, 0);
}

#[test]
fn ac_8_ctrl_c_quits_while_help_is_open() {
    assert_eq!(run_app(80, 24, vec![Ok(key('?')), Ok(CTRL_C)]).0, 0);
}

#[test]
fn ac_8_ctrl_c_quits_on_a_small_terminal() {
    assert_eq!(run_app(79, 24, vec![Ok(CTRL_C)]).0, 0);
}

#[test]
fn ac_9_narrow_terminal_shows_only_the_size_message() {
    let mut expected = vec![""; 24];
    expected[0] = "Terminal too small: 79x24 (need 80x24)";
    assert_eq!(Tui::start(79, 24).rows(), expected);
}

#[test]
fn ac_9_low_terminal_shows_only_the_size_message() {
    let mut expected = vec![""; 23];
    expected[0] = "Terminal too small: 80x23 (need 80x24)";
    assert_eq!(Tui::start(80, 23).rows(), expected);
}

#[test]
fn ac_10_keys_do_nothing_on_a_small_terminal() {
    let mut tui = Tui::start(79, 24);
    tui.send(key('2'));
    tui.send(key('?'));
    tui.resize(80, 24);
    assert_eq!(tui.rows(), fixture(MAIN));
    tui.assert_podcasts();
}

#[test]
fn ac_11_q_quits_on_a_small_terminal() {
    assert_eq!(run_app(79, 24, vec![Ok(key('q'))]).0, 0);
}

#[test]
fn ac_12_resize_redraws_and_keeps_the_tab() {
    let mut tui = Tui::start(80, 24);
    tui.send(key('3'));
    tui.resize(100, 30);
    let rows = tui.rows();
    assert_eq!(rows[1], panel_top("YouTube Music", 100));
    assert_eq!(rows[26], panel_top("Player", 100));
    assert_eq!(rows[29], " ? Help  q Quit");
    assert_eq!(tui.selected_label(), (27, " 3 YouTube Music ".to_owned()));
}

#[test]
fn ac_13_resize_keeps_help_open() {
    let mut tui = Tui::start(80, 24);
    tui.send(key('?'));
    tui.resize(79, 24);
    assert_eq!(tui.rows()[0], "Terminal too small: 79x24 (need 80x24)");
    tui.resize(80, 24);
    assert_eq!(tui.rows(), fixture(HELP));
}

#[test]
fn ac_14_argument_is_an_error_before_the_terminal_check() {
    let output = run_program(poc().args(["foo", "bar"]));
    assert_output(&output, "poc: unexpected argument: foo\n", 2);
}

#[test]
fn fr_12_empty_argument_is_an_error() {
    let output = run_program(poc().arg(""));
    assert_output(&output, "poc: unexpected argument: \n", 2);
}

#[cfg(unix)]
#[test]
fn fr_12_argument_that_is_not_utf_8_is_an_error() {
    use std::os::unix::ffi::OsStrExt;

    let output = run_program(poc().arg(std::ffi::OsStr::from_bytes(b"\xff")));
    // The spec does not say how to print such bytes, so only the exit code is checked.
    assert_eq!(output.status.code(), Some(2));
}

#[test]
fn ac_15_pipes_are_not_a_terminal() {
    let output = run_program(&mut poc());
    assert_output(&output, "poc: not a terminal\n", 1);
}

#[test]
fn ac_16_quitting_restores_the_terminal_once() {
    let (code, calls) = run_app(80, 24, vec![Ok(key('q'))]);
    assert_eq!(calls, [Call::Restore]);
    assert_eq!(code, 0);
}

#[test]
fn ac_17_read_error_is_written_after_restoring_the_terminal() {
    let (code, calls) = run_app(80, 24, vec![Err(io::Error::other("boom"))]);
    assert_eq!(
        calls,
        [Call::Restore, Call::Error("poc: boom\n".to_owned())]
    );
    assert_eq!(code, 1);
}

#[test]
fn c_10_titles_are_cyan() {
    let mut tui = Tui::start(80, 24);
    tui.send(key('?'));
    let buffer = tui.terminal.backend().buffer();
    // Row and first column, both from 0, of each title in help-80x24.txt.
    for (title, x, y) in [("Podcasts", 2, 1), ("Help", 22, 8), ("Player", 2, 20)] {
        for (x, letter) in (x..).zip(title.chars()) {
            assert_eq!(buffer[(x, y)].symbol(), letter.to_string());
            assert_eq!(buffer[(x, y)].fg, Color::Cyan, "{title}");
        }
    }
}
