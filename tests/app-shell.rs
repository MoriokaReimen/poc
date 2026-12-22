//! Acceptance tests of `specs/app-shell/requirement.md`.

mod common;

use std::cell::RefCell;
use std::io::{self, Write};
#[cfg(unix)]
use std::process::Stdio;

use common::{
    CTRL_C, ESC, FakeWorker, HELP, MAIN, TAB, TempDir, Tui, fixture, key, panel_row, panel_top,
    stderr,
};
use poc::{App, Config, Event, Library, Screen, run};
use ratatui::layout::Size;
use ratatui::style::{Color, Modifier};

fn start(width: u16, height: u16) -> Tui {
    Tui::new(width, height, Config::default(), Library::default())
}

/// The text in reversed video on row 1 and the column (from 1) where it starts.
fn selected_label(tui: &Tui) -> (u16, String) {
    let buffer = tui.buffer();
    let reversed: Vec<u16> = (0..buffer.area.width)
        .filter(|&x| buffer[(x, 0)].modifier.contains(Modifier::REVERSED))
        .collect();
    let text = reversed.iter().map(|&x| buffer[(x, 0)].symbol()).collect();
    (reversed.first().map_or(0, |x| x + 1), text)
}

#[track_caller]
fn assert_tab(tui: &Tui, column: u16, label: &str, title: &str, text: &str) {
    let rows = tui.rows();
    assert_eq!(selected_label(tui), (column, label.to_owned()));
    assert_eq!(rows[1], panel_top(title, 80));
    assert_eq!(rows[2], panel_row(text, 80));
}

#[track_caller]
fn assert_podcasts(tui: &Tui) {
    assert_tab(tui, 1, " 1 Podcasts ", "Podcasts", "No podcasts yet");
}

#[track_caller]
fn assert_my_lists(tui: &Tui) {
    assert_tab(tui, 14, " 2 My Lists ", "My Lists", "No lists yet");
}

#[track_caller]
fn assert_youtube_music(tui: &Tui) {
    assert_tab(
        tui,
        27,
        " 3 YouTube Music ",
        "YouTube Music",
        "No tracks yet",
    );
}

#[track_caller]
fn assert_downloads(tui: &Tui) {
    assert_tab(tui, 45, " 4 Downloads ", "Downloads", "No downloads yet");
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
    let mut events = events.into_iter();
    let code = run(
        App::new(
            Size::new(width, height),
            Config::default(),
            Library::default(),
        ),
        &mut FakeScreen(&calls),
        &mut FakeWorker::default(),
        || events.next().expect("the app did not end"),
        &mut FakeErr(&calls),
    );
    assert!(events.next().is_none(), "the app ended too early");
    let mut calls = calls.into_inner();
    calls.retain(|call| *call != Call::Draw);
    (code, calls)
}

#[test]
fn ac_1_start_screen_equals_fixture() {
    let tui = start(80, 24);
    assert_eq!(tui.rows(), fixture(MAIN));
}

#[test]
fn ac_1_only_podcasts_label_is_reversed() {
    let tui = start(80, 24);
    assert_eq!(selected_label(&tui), (1, " 1 Podcasts ".to_owned()));
}

#[test]
fn ac_2_number_keys_select_tabs() {
    let mut tui = start(80, 24);
    tui.send(key('2'));
    assert_my_lists(&tui);
    tui.send(key('3'));
    assert_youtube_music(&tui);
    tui.send(key('4'));
    assert_downloads(&tui);
    tui.send(key('1'));
    assert_podcasts(&tui);
}

#[test]
fn ac_3_tab_key_cycles_through_tabs() {
    let mut tui = start(80, 24);
    tui.send(TAB);
    assert_my_lists(&tui);
    tui.send(TAB);
    assert_youtube_music(&tui);
    tui.send(TAB);
    assert_downloads(&tui);
    // about-tab FR-1: the fifth tab comes after Downloads.
    tui.send(TAB);
    assert_eq!(selected_label(&tui), (59, " 5 About ".to_owned()));
    tui.send(TAB);
    assert_podcasts(&tui);
}

#[test]
fn ac_4_question_mark_opens_help() {
    let mut tui = start(80, 24);
    tui.send(key('?'));
    assert_eq!(tui.rows(), fixture(HELP));
}

#[test]
fn ac_5_question_mark_closes_help() {
    let mut tui = start(80, 24);
    tui.send(key('?'));
    tui.send(key('?'));
    assert_eq!(tui.rows(), fixture(MAIN));
}

#[test]
fn ac_5_esc_closes_help() {
    let mut tui = start(80, 24);
    tui.send(key('?'));
    tui.send(ESC);
    assert_eq!(tui.rows(), fixture(MAIN));
}

#[test]
fn ac_6_other_keys_do_nothing_while_help_is_open() {
    let mut tui = start(80, 24);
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
    assert_eq!(start(79, 24).rows(), expected);
}

#[test]
fn ac_9_low_terminal_shows_only_the_size_message() {
    let mut expected = vec![""; 23];
    expected[0] = "Terminal too small: 80x23 (need 80x24)";
    assert_eq!(start(80, 23).rows(), expected);
}

#[test]
fn ac_10_keys_do_nothing_on_a_small_terminal() {
    let mut tui = start(79, 24);
    tui.send(key('2'));
    tui.send(key('?'));
    tui.resize(80, 24);
    assert_eq!(tui.rows(), fixture(MAIN));
    assert_podcasts(&tui);
}

#[test]
fn ac_11_q_quits_on_a_small_terminal() {
    assert_eq!(run_app(79, 24, vec![Ok(key('q'))]).0, 0);
}

#[test]
fn ac_12_resize_redraws_and_keeps_the_tab() {
    let mut tui = start(80, 24);
    tui.send(key('3'));
    tui.resize(100, 30);
    let rows = tui.rows();
    assert_eq!(rows[1], panel_top("YouTube Music", 100));
    assert_eq!(rows[26], panel_top("Player", 100));
    // easy-controls FR-2: the hints of the YouTube Music tab without tracks.
    assert_eq!(rows[29], " ? Help  q Quit  a Add");
    assert_eq!(selected_label(&tui), (27, " 3 YouTube Music ".to_owned()));
}

#[test]
fn ac_13_resize_keeps_help_open() {
    let mut tui = start(80, 24);
    tui.send(key('?'));
    tui.resize(79, 24);
    assert_eq!(tui.rows()[0], "Terminal too small: 79x24 (need 80x24)");
    tui.resize(80, 24);
    assert_eq!(tui.rows(), fixture(HELP));
}

#[test]
fn ac_14_argument_is_an_error_before_the_terminal_check() {
    let dir = TempDir::new("ac_14");
    assert_eq!(
        stderr(dir.poc().args(["foo", "bar"]), 2),
        "poc: unexpected argument: foo\n"
    );
}

#[test]
fn fr_12_empty_argument_is_an_error() {
    let dir = TempDir::new("fr_12_empty");
    assert_eq!(stderr(dir.poc().arg(""), 2), "poc: unexpected argument: \n");
}

#[cfg(unix)]
#[test]
fn fr_12_argument_that_is_not_utf_8_is_an_error() {
    use std::os::unix::ffi::OsStrExt;

    let dir = TempDir::new("fr_12_utf_8");
    let mut command = dir.poc();
    command.arg(std::ffi::OsStr::from_bytes(b"\xff"));
    let output = command.stdin(Stdio::piped()).output().unwrap();
    // The spec does not say how to print such bytes, so only the exit code is checked.
    assert_eq!(output.status.code(), Some(2));
}

#[test]
fn ac_15_pipes_are_not_a_terminal() {
    let dir = TempDir::new("ac_15");
    assert_eq!(stderr(&mut dir.poc(), 1), "poc: not a terminal\n");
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
    let mut tui = start(80, 24);
    tui.send(key('?'));
    let buffer = tui.buffer();
    // Row and first column, both from 0, of each title in help-80x24.txt.
    for (title, x, y) in [("Podcasts", 2, 1), ("Help", 17, 0), ("Player", 2, 20)] {
        for (x, letter) in (x..).zip(title.chars()) {
            assert_eq!(buffer[(x, y)].symbol(), letter.to_string());
            assert_eq!(buffer[(x, y)].fg, Color::Cyan, "{title}");
        }
    }
}
