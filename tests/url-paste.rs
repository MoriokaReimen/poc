//! Acceptance tests of `specs/url-paste/requirement.md`.

mod common;

#[cfg(target_os = "linux")]
use common::pty::{End, run_in_pty};
use common::{
    ENTER, ESC, HELP, MAIN, Tui, assert_dialog, assert_no_dialog, fixture, key, podcast, press,
};
use poc::{Action, Config, Event, Library, TrackSource};
use ratatui::crossterm::event::MouseButton;
use ratatui::crossterm::event::{Event as TerminalEvent, KeyCode, KeyEvent, KeyModifiers};

const FEED: &str = "https://example.com/feed.xml";
const RSS: &str = "https://a.example/rss";
const WATCH: &str = "https://music.youtube.com/watch?v=abc_-123456";
const INPUT_KEYS: &str = "Enter: OK  Esc: Cancel";

/// The terminal pastes `text` in bracketed paste mode.
fn paste(text: &str) -> Event {
    Event::Terminal(TerminalEvent::Paste(text.to_owned()))
}

fn ctrl_v() -> Event {
    Event::Terminal(TerminalEvent::Key(KeyEvent::new(
        KeyCode::Char('v'),
        KeyModifiers::CONTROL,
    )))
}

fn shift_insert() -> Event {
    Event::Terminal(TerminalEvent::Key(KeyEvent::new(
        KeyCode::Insert,
        KeyModifiers::SHIFT,
    )))
}

fn read_clipboard() -> Action {
    Action::ReadClipboard { primary: false }
}

fn read_primary() -> Action {
    Action::ReadClipboard { primary: true }
}

fn clipboard(text: &str) -> Event {
    Event::ClipboardRead(Ok(text.to_owned()))
}

/// The Podcasts tab of an empty library with the `Add podcast` input open.
fn add_podcast() -> Tui {
    let mut tui = Tui::with_library(Library::default());
    assert_eq!(tui.send(key('a')), []);
    tui
}

#[track_caller]
fn assert_input(tui: &Tui, input: &str) {
    assert_dialog(tui, "Add podcast", input, INPUT_KEYS);
}

// Bracketed paste (FR-2, FR-3)

#[test]
fn ac_1_pasted_url_is_the_input_and_enter_loads_it() {
    let mut tui = add_podcast();

    assert_eq!(tui.send(paste(FEED)), []);
    assert_input(&tui, FEED);

    assert_eq!(tui.send(ENTER), [Action::LoadFeed(FEED.to_owned())]);
    assert_no_dialog(&tui);
}

#[test]
fn ac_2_line_breaks_and_tabs_become_spaces() {
    let mut tui = add_podcast();
    tui.type_text("ab");

    assert_eq!(tui.send(paste("c\r\nd\te")), []);

    assert_input(&tui, "abc  d e");
}

/// The input keeps working after a paste: `Backspace` deletes the last pasted character, which
/// shows that the line break is stored as a space and not only drawn as one.
#[test]
fn fr_2_pasted_line_break_is_a_space_in_the_input() {
    let mut tui = add_podcast();
    tui.send(paste("ab\n"));
    tui.send(press(KeyCode::Backspace));
    tui.type_text("c");

    assert_input(&tui, "abc");
}

/// C-3: a paste that holds `q` or a line break neither quits nor submits.
#[test]
fn fr_2_paste_never_submits_or_quits() {
    let mut tui = add_podcast();

    assert_eq!(tui.send(paste("q\n?\r")), []);

    assert_input(&tui, "q ? ");
}

#[test]
fn ac_3_track_url_with_a_line_break_loads_the_url_without_it() {
    let mut tui = Tui::with_library(Library::default());
    tui.send(key('3'));
    assert_eq!(tui.send(key('a')), []);

    assert_eq!(tui.send(paste(&format!("{WATCH}\n"))), []);
    assert_dialog(
        &tui,
        "Add YouTube Music URL",
        &format!("{WATCH} "),
        INPUT_KEYS,
    );
    let actions = tui.send(ENTER);

    let load = Action::LoadTracks {
        url: WATCH.to_owned(),
        source: TrackSource::Track("abc_-123456".to_owned()),
    };
    assert_eq!(actions, [load]);
}

#[test]
fn ac_4_paste_without_a_dialog_does_nothing() {
    let mut tui = Tui::with_library(Library::default());

    assert_eq!(tui.send(paste("aq")), []);

    assert_eq!(tui.rows(), fixture(MAIN));
}

/// Out of scope: a paste in a confirmation dialog is not an answer.
#[test]
fn fr_3_paste_in_a_confirmation_dialog_does_nothing() {
    let library = Library {
        podcasts: vec![podcast("https://a.example/feed", "Alpha", Vec::new())],
        ..Library::default()
    };
    let mut tui = Tui::with_library(library);
    tui.send(key('x'));
    let before = tui.rows();

    assert_eq!(tui.send(paste("y")), []);

    assert_eq!(tui.rows(), before);
}

#[test]
fn fr_3_paste_in_help_does_nothing() {
    let mut tui = Tui::with_library(Library::default());
    tui.send(key('?'));

    assert_eq!(tui.send(paste("?a")), []);

    assert_eq!(tui.rows(), fixture(HELP));
}

/// C-8: below 80x24 only `q` and `Ctrl+C` work, so the hidden input takes no paste.
#[test]
fn c8_paste_does_nothing_while_the_terminal_is_too_small() {
    let mut tui = add_podcast();
    tui.resize(79, 24);

    assert_eq!(tui.send(paste(FEED)), []);

    tui.resize(80, 24);
    assert_input(&tui, "");
}

// The clipboard (FR-4, FR-5)

#[test]
fn ac_5_ctrl_v_reads_the_clipboard_and_adds_its_text() {
    let mut tui = add_podcast();

    assert_eq!(tui.send(ctrl_v()), [read_clipboard()]);
    assert_input(&tui, "");

    assert_eq!(tui.send(clipboard(RSS)), []);
    assert_input(&tui, RSS);
}

/// Keys keep working while the clipboard is read; its text comes after them.
#[test]
fn fr_5_keys_work_while_the_clipboard_is_read() {
    let mut tui = add_podcast();
    assert_eq!(tui.send(ctrl_v()), [read_clipboard()]);
    tui.type_text("x");
    assert_input(&tui, "x");

    tui.send(clipboard(RSS));

    assert_input(&tui, &format!("x{RSS}"));
}

#[test]
fn fr_4_clipboard_text_is_cleaned_like_a_paste() {
    let mut tui = add_podcast();
    tui.send(ctrl_v());

    tui.send(clipboard("c\r\nd\te"));

    assert_input(&tui, "c  d e");
}

#[test]
fn ac_6_shift_insert_reads_the_clipboard() {
    let mut tui = add_podcast();

    assert_eq!(tui.send(shift_insert()), [read_clipboard()]);
    tui.send(clipboard(RSS));

    assert_input(&tui, RSS);
}

/// A click is a press and a release; together they ask once.
#[test]
fn ac_6_middle_click_reads_the_primary_selection() {
    let mut tui = add_podcast();

    assert_eq!(
        tui.click_with(MouseButton::Middle, 40, 12),
        [read_primary()]
    );
    tui.send(clipboard(RSS));

    assert_input(&tui, RSS);
}

/// "Anywhere": also outside the dialog.
#[test]
fn fr_4_middle_click_outside_the_dialog_reads_the_primary_selection() {
    let mut tui = add_podcast();

    assert_eq!(tui.click_with(MouseButton::Middle, 1, 1), [read_primary()]);
}

#[test]
fn fr_4_ctrl_v_in_the_new_list_input_reads_the_clipboard() {
    let mut tui = Tui::with_library(Library::default());
    tui.send(key('2'));
    tui.send(key('a'));

    assert_eq!(tui.send(ctrl_v()), [read_clipboard()]);
    tui.send(clipboard("Mix"));

    assert_dialog(&tui, "New list", "Mix", INPUT_KEYS);
}

#[test]
fn ac_7_clipboard_text_after_esc_is_dropped() {
    let mut tui = add_podcast();
    assert_eq!(tui.send(ctrl_v()), [read_clipboard()]);
    assert_eq!(tui.send(ESC), []);
    let before = tui.rows();
    assert_eq!(before, fixture(MAIN));

    assert_eq!(tui.send(clipboard(RSS)), []);

    assert_eq!(tui.rows(), before);
    // A new input starts empty.
    tui.send(key('a'));
    assert_input(&tui, "");
}

// Errors (FR-6)

#[test]
fn ac_8_unreadable_clipboard_is_reported() {
    let mut tui = add_podcast();
    tui.type_text("ab");
    assert_eq!(tui.send(ctrl_v()), [read_clipboard()]);

    let actions = tui.send(Event::ClipboardRead(Err("no display".to_owned())));

    assert_eq!(tui.row(24), " Cannot paste: no display");
    // C-27: every error in the status line is logged in English.
    let log = Action::Log("Cannot paste: no display".to_owned());
    assert_eq!(actions, [log]);
    assert_input(&tui, "ab");
}

#[test]
fn ac_8_empty_clipboard_changes_nothing() {
    let mut tui = add_podcast();
    tui.type_text("ab");
    assert_eq!(tui.send(ctrl_v()), [read_clipboard()]);
    let before = tui.rows();

    assert_eq!(tui.send(clipboard("")), []);

    assert_eq!(tui.rows(), before);
}

#[test]
fn fr_6_cannot_paste_in_japanese() {
    let config = Config::parse("language = \"ja\"").unwrap();
    let mut tui = Tui::new(80, 24, config, Library::default());
    tui.send(key('a'));
    tui.send(ctrl_v());

    tui.send(Event::ClipboardRead(Err("no display".to_owned())));

    assert_eq!(tui.row(24), " 貼り付けできません: no display");
}

#[test]
fn fr_6_cannot_paste_in_simplified_chinese() {
    let config = Config::parse("language = \"zh-CN\"").unwrap();
    let mut tui = Tui::new(80, 24, config, Library::default());
    tui.send(key('a'));
    tui.send(ctrl_v());

    tui.send(Event::ClipboardRead(Err("no display".to_owned())));

    assert_eq!(tui.row(24), " 无法粘贴: no display");
}

// Without an input dialog (FR-4, FR-3)

#[test]
fn ac_10_ctrl_v_without_a_dialog_does_nothing() {
    let mut tui = Tui::with_library(Library::default());

    assert_eq!(tui.send(ctrl_v()), []);
    assert_eq!(tui.send(shift_insert()), []);

    assert_eq!(tui.rows(), fixture(MAIN));
}

#[test]
fn ac_10_middle_click_without_a_dialog_does_nothing() {
    let mut tui = Tui::with_library(Library::default());

    assert_eq!(tui.click_with(MouseButton::Middle, 40, 12), []);

    assert_eq!(tui.rows(), fixture(MAIN));
}

#[test]
fn fr_4_ctrl_v_and_middle_click_in_help_do_nothing() {
    let mut tui = Tui::with_library(Library::default());
    tui.send(key('?'));

    assert_eq!(tui.send(ctrl_v()), []);
    assert_eq!(tui.click_with(MouseButton::Middle, 40, 12), []);

    assert_eq!(tui.rows(), fixture(HELP));
}

/// Clipboard text that arrives without an input dialog, such as a late answer, is dropped.
#[test]
fn fr_5_clipboard_text_without_a_dialog_is_dropped() {
    let mut tui = Tui::with_library(Library::default());

    assert_eq!(tui.send(clipboard("aq")), []);

    assert_eq!(tui.rows(), fixture(MAIN));
}

// The real terminal (FR-1)

#[cfg(target_os = "linux")]
const PASTE_ON: &str = "\x1b[?2004h";
#[cfg(target_os = "linux")]
const PASTE_OFF: &str = "\x1b[?2004l";
/// Leaves the alternate screen; `ratatui::restore` writes it.
#[cfg(target_os = "linux")]
const MAIN_SCREEN: &str = "\x1b[?1049l";

#[cfg(target_os = "linux")]
#[test]
fn ac_9_bracketed_paste_is_on_while_poc_runs_and_off_before_the_main_screen() {
    let (output, status) = run_in_pty("ac_9", End::Key(b'q'));
    assert_eq!(status.code(), Some(0), "{output:?}");

    let find = |text: &str| output.find(text);
    let on = find(PASTE_ON).unwrap_or_else(|| panic!("{PASTE_ON:?} is missing: {output:?}"));
    let off = output.rfind(PASTE_OFF);
    let off = off.unwrap_or_else(|| panic!("{PASTE_OFF:?} is missing: {output:?}"));
    let main_screen = output.rfind(MAIN_SCREEN).unwrap();
    // On before the first screen is complete, off after the last one and before the main screen.
    assert!(on < output.find("Quit").unwrap(), "{output:?}");
    assert!(output.rfind(PASTE_ON).unwrap() < off, "{output:?}");
    assert!(off > output.rfind("Quit").unwrap(), "{output:?}");
    assert!(off < main_screen, "{output:?}");
}
