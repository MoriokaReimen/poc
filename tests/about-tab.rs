//! Acceptance tests of `specs/about-tab/requirement.md`.

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::ops::ControlFlow;
#[cfg(target_os = "linux")]
use std::process::Command;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;
#[cfg(target_os = "linux")]
use std::{thread, time::Instant};

use chrono::{NaiveDate, NaiveDateTime, TimeDelta};
use common::{
    ENTER, HELP, MAIN, SHIFT_TAB, TAB, TempDir, Tui, cells, columns, episode, fixture, key,
    panel_row, panel_top, podcast, press, wheel_down,
};
use poc::{
    Action, BackgroundWorker, Config, Event, ItemState, Library, List, Paths, PlaybackCommand,
    PlaybackEvent, PlayerSettings, Track, Worker, YtDlp, YtDlpVersionError, load_library,
    save_library,
};
use ratatui::crossterm::event::KeyCode;

const ALPHA: &str = "https://a.example/feed";
const BETA: &str = "https://b.example/feed";
/// The fake clock of the acceptance criteria.
const NOW: &str = "2026-12-20T10:00:00";
const TABS: &str = " 1 Podcasts │ 2 My Lists │ 3 YouTube Music │ 4 Downloads │ 5 About";
const TABS_JA: &str =
    " 1 ポッドキャスト │ 2 マイリスト │ 3 YouTube Music │ 4 ダウンロード │ 5 情報";
/// Longer than any fake `yt-dlp` takes, and shorter than one that hangs.
const TIMEOUT: Duration = Duration::from_secs(30);
/// How soon a stopped `yt-dlp` must have ended.
#[cfg(target_os = "linux")]
const STOP_LIMIT: Duration = Duration::from_secs(5);

fn at(text: &str) -> NaiveDateTime {
    text.parse().unwrap()
}

fn date(text: &str) -> NaiveDate {
    text.parse().unwrap()
}

fn local(time: NaiveDateTime) -> Event {
    Event::LocalTime(time)
}

fn tick(time: Duration) -> Event {
    Event::Tick(time)
}

fn listening(days: &[(&str, u64)]) -> BTreeMap<NaiveDate, u64> {
    days.iter()
        .map(|&(day, seconds)| (date(day), seconds))
        .collect()
}

/// The app on an 80x24 screen with `config` as file content, `dark` unless it says otherwise,
/// at the time [`NOW`] after the first tick.
fn start(config: &str, library: Library) -> Tui {
    let mut tui = Tui::new(80, 24, Config::parse(config).unwrap(), library);
    tui.send(local(at(NOW)));
    tui.send(tick(Duration::ZERO));
    tui
}

/// [`start`] in English, with the About tab selected.
fn about(library: Library) -> Tui {
    let mut tui = start("", library);
    tui.send(key('5'));
    tui
}

/// `tui` with `paths` as the file locations, redrawn.
fn with_paths(tui: Tui, paths: Paths) -> Tui {
    let Tui { app, terminal } = tui;
    let mut tui = Tui {
        app: app.with_paths(paths),
        terminal,
    };
    tui.send(Event::Terminal(ratatui::crossterm::event::Event::Resize(
        80, 24,
    )));
    tui
}

/// A whole row of the content panel with `label` at column 3 and `value` from column 14.
fn labeled(label: &str, value: &str) -> String {
    let gap = " ".repeat(11 - cells(label));
    panel_row(&format!("{label}{gap}{value}"), 80)
}

/// Row 19 for the 14 days that end on `today`: two digits right-aligned in columns `4+4k` and
/// `5+4k`.
fn day_row(today: &str) -> String {
    let today = date(today);
    let days: Vec<String> = (0..14)
        .rev()
        .map(|back| today - TimeDelta::days(back))
        .map(|day| format!(" {} ", day.format("%d")))
        .collect();
    panel_row(days.concat().trim_end(), 80)
}

/// The library of AC-8 and AC-9: `Alpha` with the downloaded `E1`, at 2.0x, and the listening
/// times `days`.
fn playable(days: &[(&str, u64)]) -> Library {
    let mut e1 = episode("E1", "2026-12-05");
    e1.state = ItemState {
        file: Some("e1.mp3".to_owned()),
        size: Some(1_000),
        downloaded_at: Some("2026-12-19T10:00:00Z".parse().unwrap()),
        ..ItemState::default()
    };
    Library {
        podcasts: vec![podcast(ALPHA, "Alpha", vec![e1])],
        player: PlayerSettings {
            speed: 20,
            ..PlayerSettings::default()
        },
        listening: listening(days),
        ..Library::default()
    }
}

/// Opens `Alpha` and plays `E1`, and returns the ID of the playback.
#[track_caller]
fn play_e1(tui: &mut Tui) -> u64 {
    tui.send(ENTER);
    let actions = tui.send(ENTER);
    let [Action::Playback(PlaybackCommand::Play { id, .. })] = &actions[..] else {
        panic!("not one `Play`: {actions:?}");
    };
    *id
}

/// Sends the local time `start + time` and then a tick at `time`, as the program does, without
/// drawing.
fn clock(tui: &mut Tui, start: NaiveDateTime, time: Duration) {
    let local_time = start + TimeDelta::from_std(time).unwrap();
    for event in [local(local_time), tick(time)] {
        assert!(tui.app.handle_event(event).is_continue());
    }
}

/// Sends ticks every 250 ms after `from` up to `to`, both since the start of the program, with
/// `start` as the local time at 0.
fn run_clock(tui: &mut Tui, start: NaiveDateTime, from: Duration, to: Duration) {
    let mut time = from;
    while time < to {
        time = (time + Duration::from_millis(250)).min(to);
        clock(tui, start, time);
    }
}

/// Reports `position` for the playback `id` and quits, and returns the library that is saved
/// last then. The report itself may save, because positions are saved every 10 seconds
/// (audio-playback FR-10).
#[track_caller]
fn quit_and_save(mut tui: Tui, id: u64, position: u64) -> Library {
    let mut actions = tui.send(Event::Playback(PlaybackEvent::Progress {
        id,
        seeks: 0,
        position,
        length: Some(2_700),
    }));
    let ControlFlow::Break(last) = tui.app.handle_event(key('q')) else {
        panic!("`q` did not quit");
    };
    actions.extend(last);
    let mut saves = actions.iter().rev().filter_map(|action| match action {
        Action::SaveLibrary(library) => Some(library),
        _ => None,
    });
    saves
        .next()
        .unwrap_or_else(|| panic!("no save: {actions:?}"))
        .clone()
}

/// The library that the key `-` saves, which changes the volume.
#[track_caller]
fn saved_by_volume_key(tui: &mut Tui) -> Library {
    let actions = tui.send(key('-'));
    let Some(Action::SaveLibrary(library)) = actions.last() else {
        panic!("no save: {actions:?}");
    };
    library.clone()
}

// AC-1

#[test]
fn ac_1_tab_bar_has_the_fifth_tab() {
    let tui = start("", Library::default());
    assert_eq!(tui.row(1), TABS);
}

#[test]
fn ac_1_start_screen_equals_fixture() {
    let tui = start("", Library::default());
    let main = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/specs/about-tab/main-80x24.txt"
    ));
    assert_eq!(tui.rows(), fixture(main));
    // The shared fixture of the other tests is this one ("Effect on existing tests").
    assert_eq!(MAIN, main);
}

#[test]
fn ac_1_key_5_selects_about() {
    let mut tui = start("", Library::default());
    tui.send(key('5'));
    assert_eq!(tui.row(2), panel_top("About", 80));
    assert_eq!(tui.row(3), panel_row("POC 0.1.1", 80));
}

#[test]
fn ac_1_tab_goes_from_downloads_to_about_and_then_to_podcasts() {
    let mut tui = start("", Library::default());
    tui.send(key('4'));
    tui.send(TAB);
    assert_eq!(tui.row(2), panel_top("About", 80));
    tui.send(TAB);
    assert_eq!(tui.row(2), panel_top("Podcasts", 80));
    assert_eq!(tui.row(3), panel_row("No podcasts yet", 80));
}

/// C-1: from the first tab, `Shift+Tab` goes to the last one, which is About now.
#[test]
fn fr_1_shift_tab_goes_from_podcasts_to_about() {
    let mut tui = start("", Library::default());
    tui.send(SHIFT_TAB);
    assert_eq!(tui.row(2), panel_top("About", 80));
    tui.send(SHIFT_TAB);
    assert_eq!(tui.row(2), panel_top("Downloads", 80));
}

/// easy-controls FR-10: a click on the name of a tab selects it.
#[test]
fn fr_1_click_on_the_fifth_tab_selects_about() {
    for offset in [0, 4] {
        let mut tui = start("", Library::default());
        let column = tui.find(1, "About") + offset;
        assert_eq!(tui.click(column, 1), [], "column {column}");
        assert_eq!(tui.row(2), panel_top("About", 80), "column {column}");
    }
}

// AC-2

#[test]
fn ac_2_help_equals_fixture() {
    let mut tui = start("", Library::default());
    tui.send(key('?'));
    let help = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/specs/episode-description/help-80x24.txt"
    ));
    assert_eq!(tui.rows(), fixture(help));
    assert_eq!(HELP, help);
}

// AC-3

#[test]
fn ac_3_about_tab_shows_version_description_and_hints() {
    let tui = about(Library::default());
    assert_eq!(tui.row(2), panel_top("About", 80));
    assert!(tui.row(2).starts_with("╭ About ─"));
    assert_eq!(tui.row(3), panel_row("POC 0.1.1", 80));
    assert_eq!(tui.row(4), panel_row("Podcast player for the terminal", 80));
    assert_eq!(tui.row(24), " ? Help  q Quit");
}

/// FR-3 to FR-9: the whole content panel of the About tab at the start, before `yt-dlp` answered
/// and without paths.
#[test]
fn fr_3_whole_about_panel_at_the_start() {
    let tui = about(Library::default());
    let empty = panel_row("", 80);
    let mut expected = vec![
        panel_top("About", 80),
        panel_row("POC 0.1.1", 80),
        panel_row("Podcast player for the terminal", 80),
        empty.clone(),
        labeled("Config", ""),
        labeled("Library", ""),
        labeled("Media", ""),
        labeled("Log", ""),
        labeled("yt-dlp", "checking…"),
        empty.clone(),
        panel_row("Podcasts 0  Episodes 0  Tracks 0  Lists 0  Files 0 MB", 80),
        empty.clone(),
        panel_row("Listening, last 14 days (max 0 min)", 80),
    ];
    expected.extend([empty.clone(), empty.clone(), empty.clone(), empty]);
    expected.push(day_row("2026-12-20"));
    expected.push(format!("╰{}╯", "─".repeat(78)));
    assert_eq!(tui.rows()[1..20], expected);
}

/// FR-2: the About tab has no list, so the keys and clicks of lists do nothing there.
#[test]
fn fr_2_list_keys_do_nothing_in_the_about_tab() {
    let mut library = library_of_ac_6();
    library.listening = listening(&[("2026-12-20", 600)]);
    let mut tui = about(library);
    let before = tui.rows();
    let codes = [
        KeyCode::Char('j'),
        KeyCode::Char('k'),
        KeyCode::Down,
        KeyCode::Up,
        KeyCode::PageDown,
        KeyCode::PageUp,
        KeyCode::Home,
        KeyCode::End,
        KeyCode::Enter,
        KeyCode::Char('a'),
        KeyCode::Char('x'),
        KeyCode::Char('d'),
        KeyCode::Char('p'),
        KeyCode::Char('J'),
        KeyCode::Char('K'),
        KeyCode::Char('e'),
    ];
    for code in codes {
        assert_eq!(tui.send(press(code)), [], "{code:?}");
        assert_eq!(tui.rows(), before, "{code:?}");
    }
    for row in [3, 6, 12, 18] {
        assert_eq!(tui.click(5, row), [], "row {row}");
        assert_eq!(tui.rows(), before, "click on row {row}");
    }
    assert_eq!(tui.send(wheel_down(5, 6)), []);
    assert_eq!(tui.rows(), before);
    assert_eq!(tui.selected_rows(), Vec::<u16>::new());
}

// AC-4

#[cfg(unix)]
#[test]
fn ac_4_rows_6_to_9_show_the_file_locations() {
    let paths = Paths::new(
        Some("/c".into()),
        Some("/d".into()),
        Some("/s".into()),
        Some("/h".into()),
    );
    let tui = with_paths(about(Library::default()), paths);
    assert_eq!(tui.row(6), labeled("Config", "/c/poc/config.toml"));
    assert_eq!(tui.row(7), labeled("Library", "/d/poc/library.json"));
    assert_eq!(tui.row(8), labeled("Media", "/d/poc/media"));
    assert_eq!(tui.row(9), labeled("Log", "/s/poc/poc.log"));
    assert_eq!(tui.find(6, "/c/poc"), 14);
}

/// C-12: a path that is too wide for its row is cut and ends with `…` at column 78.
#[test]
fn fr_4_too_long_path_is_cut() {
    let long = format!("/{}/poc/config.toml", "x".repeat(100));
    let wide = format!("/{}", "あ".repeat(40));
    let paths = Paths {
        config: long.clone(),
        library: wide,
        media: "/d/poc/media".to_owned(),
        log: "/s/poc/poc.log".to_owned(),
    };
    let tui = with_paths(about(Library::default()), paths);
    // Columns 14 to 78 hold 65 cells.
    let cut: String = long.chars().take(64).collect();
    assert_eq!(tui.row(6), labeled("Config", &format!("{cut}…")));
    assert_eq!(columns(&tui, 6, 78, 78), "…");
    // C-11: a full-width character is never cut in half, so one cell stays empty.
    let cut = format!("/{}", "あ".repeat(31));
    assert_eq!(tui.row(7), labeled("Library", &format!("{cut}…")));
}

// AC-5

/// A fake `yt-dlp` in `dir` that writes its arguments to the file `args` and then does `body`.
#[cfg(target_os = "linux")]
fn fake(dir: &TempDir, body: &str) -> YtDlp {
    let path = dir.0.to_str().unwrap();
    let source = dir.0.join("yt-dlp.sh");
    let script = format!("#!/bin/sh\nprintf '%s\\n' \"$@\" > '{path}/args'\n{body}\n");
    fs::write(&source, script).unwrap();
    // Another test may start a process while a file is open for writing here. That process would
    // keep it open for a moment, and the system does not run such a file.
    let program = dir.0.join("yt-dlp");
    let mut install = Command::new("install");
    install.args(["-m", "755"]).args([&source, &program]);
    assert!(install.status().unwrap().success());
    YtDlp {
        program: program.into(),
        version_timeout: TIMEOUT,
        ..YtDlp::default()
    }
}

fn worker(dir: &TempDir, yt_dlp: YtDlp) -> (BackgroundWorker, Receiver<io::Result<Event>>) {
    fs::create_dir_all(dir.data_dir()).unwrap();
    let (sender, events) = channel();
    let worker = BackgroundWorker::new(dir.data_dir(), None, sender);
    (worker.with_yt_dlp(yt_dlp), events)
}

/// Checks the version of `yt_dlp` with the worker of the program, and returns its answer.
#[track_caller]
fn check(dir: &TempDir, yt_dlp: YtDlp) -> Result<String, YtDlpVersionError> {
    let (mut worker, events) = worker(dir, yt_dlp);
    worker.check_yt_dlp();
    let event = events.recv_timeout(TIMEOUT * 2);
    worker.finish();
    match event.expect("the worker sends no event").unwrap() {
        Event::YtDlpVersion(result) => result,
        event => panic!("{event:?}"),
    }
}

#[cfg(target_os = "linux")]
#[test]
fn ac_5_version_is_shown_once_yt_dlp_answered() {
    let dir = TempDir::new("ac_5_version");
    let mut tui = about(Library::default());
    assert_eq!(tui.row(10), labeled("yt-dlp", "checking…"));

    let result = check(&dir, fake(&dir, "echo 2026.12.12"));

    assert_eq!(result, Ok("2026.12.12".to_owned()));
    // Exactly `yt-dlp --version`.
    assert_eq!(
        fs::read_to_string(dir.0.join("args")).unwrap(),
        "--version\n"
    );
    tui.send(Event::YtDlpVersion(result));
    assert_eq!(tui.row(10), labeled("yt-dlp", "2026.12.12"));
}

#[test]
fn ac_5_missing_yt_dlp_is_not_found() {
    let dir = TempDir::new("ac_5_missing");
    let missing = YtDlp {
        program: dir.0.join("missing").into(),
        version_timeout: TIMEOUT,
        ..YtDlp::default()
    };

    let result = check(&dir, missing);

    assert_eq!(result, Err(YtDlpVersionError::NotFound));
    let mut tui = about(Library::default());
    tui.send(Event::YtDlpVersion(result));
    assert_eq!(tui.row(10), labeled("yt-dlp", "not found"));
}

#[cfg(target_os = "linux")]
#[test]
fn ac_5_yt_dlp_that_exits_with_1_is_unknown() {
    let dir = TempDir::new("ac_5_exit_1");

    let result = check(&dir, fake(&dir, "echo 2026.12.12\nexit 1"));

    assert_eq!(result, Err(YtDlpVersionError::Unknown));
    let mut tui = about(Library::default());
    tui.send(Event::YtDlpVersion(result));
    assert_eq!(tui.row(10), labeled("yt-dlp", "unknown"));
}

#[cfg(target_os = "linux")]
#[test]
fn fr_5_yt_dlp_without_output_is_unknown() {
    let dir = TempDir::new("fr_5_silent");
    let result = check(&dir, fake(&dir, "exit 0"));
    assert_eq!(result, Err(YtDlpVersionError::Unknown));
}

#[cfg(target_os = "linux")]
#[test]
fn fr_5_version_is_the_first_line() {
    let dir = TempDir::new("fr_5_lines");
    let result = check(&dir, fake(&dir, "printf '2026.12.12\\r\\nmore\\n'"));
    assert_eq!(result, Ok("2026.12.12".to_owned()));
}

#[cfg(target_os = "linux")]
#[test]
fn fr_5_yt_dlp_that_does_not_answer_in_time_is_unknown() {
    let dir = TempDir::new("fr_5_timeout");
    let yt_dlp = YtDlp {
        version_timeout: Duration::from_millis(500),
        ..fake(&dir, "exec sleep 60")
    };
    let started = Instant::now();

    let result = check(&dir, yt_dlp);

    assert_eq!(result, Err(YtDlpVersionError::Unknown));
    assert!(started.elapsed() < TIMEOUT, "{:?}", started.elapsed());
}

/// The version check runs in the background like a load of titles, and quitting stops it, so
/// that no process is left.
#[cfg(target_os = "linux")]
#[test]
fn fr_5_finish_stops_a_running_check() {
    let dir = TempDir::new("fr_5_finish");
    let pid_file = dir.0.join("pid");
    let body = format!(
        "echo $$ > '{}.tmp'\nmv '{0}.tmp' '{0}'\nexec sleep 60",
        pid_file.display()
    );
    let (mut worker, _events) = worker(&dir, fake(&dir, &body));
    worker.check_yt_dlp();
    // Waits for the process, not for an event of the app.
    let started = Instant::now();
    while !pid_file.exists() {
        assert!(started.elapsed() < TIMEOUT, "the fake did not start");
        thread::sleep(Duration::from_millis(10));
    }
    let pid = fs::read_to_string(&pid_file).unwrap();

    let stopping = Instant::now();
    worker.finish();

    assert!(stopping.elapsed() < STOP_LIMIT, "{:?}", stopping.elapsed());
    let alive = Command::new("kill")
        .args(["-0", pid.trim()])
        .status()
        .unwrap();
    assert!(!alive.success(), "yt-dlp {} still runs", pid.trim());
}

/// C-26: text from `yt-dlp` is shown with control characters as spaces.
#[test]
fn fr_5_control_characters_in_the_version_become_spaces() {
    let mut tui = about(Library::default());
    tui.send(Event::YtDlpVersion(Ok("2026\t12\x1b[31m".to_owned())));
    assert_eq!(tui.row(10), labeled("yt-dlp", "2026 12 [31m"));
}

// AC-6

/// 2 podcasts with 3 and 4 episodes, 1 track, 2 lists, and 2 files of 1,500,000 bytes in all.
fn library_of_ac_6() -> Library {
    let mut alpha = vec![
        episode("A1", "2026-12-03"),
        episode("A2", "2026-12-02"),
        episode("A3", "2026-12-01"),
    ];
    alpha[0].state = ItemState {
        file: Some("a1.mp3".to_owned()),
        size: Some(1_000_000),
        downloaded_at: Some("2026-12-19T10:00:00Z".parse().unwrap()),
        ..ItemState::default()
    };
    let beta = ["B1", "B2", "B3", "B4"].map(|id| episode(id, "2026-12-01"));
    let track = Track {
        id: "abc_-123456".to_owned(),
        title: "T1".to_owned(),
        state: ItemState {
            file: Some("t1.m4a".to_owned()),
            size: Some(500_000),
            downloaded_at: Some("2026-12-19T11:00:00Z".parse().unwrap()),
            ..ItemState::default()
        },
    };
    let list = |name: &str| List {
        name: name.to_owned(),
        items: Vec::new(),
    };
    Library {
        podcasts: vec![
            podcast(ALPHA, "Alpha", alpha),
            podcast(BETA, "Beta", beta.to_vec()),
        ],
        tracks: vec![track],
        lists: vec![list("Morning"), list("Evening")],
        ..Library::default()
    }
}

#[test]
fn ac_6_row_12_sums_up_the_library() {
    let tui = about(library_of_ac_6());
    let expected = "Podcasts 2  Episodes 7  Tracks 1  Lists 2  Files 2 MB";
    assert_eq!(tui.row(12), panel_row(expected, 80));
}

// AC-7

#[test]
fn ac_7_chart_of_the_last_14_days() {
    let library = Library {
        listening: listening(&[
            ("2026-12-07", 0),
            ("2026-12-08", 525),
            ("2026-12-19", 2_400),
            ("2026-12-20", 300),
        ]),
        ..Library::default()
    };
    let tui = about(library);

    assert_eq!(
        tui.row(14),
        panel_row("Listening, last 14 days (max 40 min)", 80)
    );
    for row in 15..=18 {
        assert_eq!(columns(&tui, row, 51, 53), "███", "2026-12-19, row {row}");
        assert_eq!(columns(&tui, row, 3, 5), "   ", "2026-12-07, row {row}");
    }
    for row in 15..=17 {
        assert_eq!(columns(&tui, row, 7, 9), "   ", "2026-12-08, row {row}");
        assert_eq!(columns(&tui, row, 55, 57), "   ", "2026-12-20, row {row}");
    }
    assert_eq!(columns(&tui, 18, 7, 9), "▇▇▇");
    assert_eq!(columns(&tui, 18, 55, 57), "▄▄▄");
    assert_eq!(columns(&tui, 19, 4, 5), "07");
    assert_eq!(columns(&tui, 19, 56, 57), "20");
    assert_eq!(tui.row(19), day_row("2026-12-20"));
}

/// FR-8: days before the 14 days of the chart are not in it, and do not set its maximum.
#[test]
fn fr_8_older_days_are_not_in_the_chart() {
    let library = Library {
        listening: listening(&[("2026-12-06", 6_000), ("2026-12-20", 600)]),
        ..Library::default()
    };
    let tui = about(library);
    assert_eq!(
        tui.row(14),
        panel_row("Listening, last 14 days (max 10 min)", 80)
    );
    // Only the bar of today, at full height.
    let bar = format!("{}███", " ".repeat(52));
    for row in 15..=18 {
        assert_eq!(tui.row(row), panel_row(&bar, 80), "row {row}");
    }
}

// AC-8

#[test]
fn ac_8_only_playing_time_counts_whatever_the_speed() {
    let mut tui = start("", playable(&[("2026-12-20", 100)]));
    let id = play_e1(&mut tui);
    let start = at(NOW);
    let secs = Duration::from_secs;

    run_clock(&mut tui, start, Duration::ZERO, secs(90));
    tui.send(key(' '));
    run_clock(&mut tui, start, secs(90), secs(150));
    tui.send(key(' '));
    run_clock(&mut tui, start, secs(150), secs(180));

    let saved = quit_and_save(tui, id, 60);
    assert_eq!(saved.listening, listening(&[("2026-12-20", 220)]));
}

/// FR-10: parts of a second add up, and the file has whole seconds, rounded down.
#[test]
fn fr_10_parts_of_seconds_add_up() {
    let mut tui = start("", playable(&[]));
    let id = play_e1(&mut tui);
    let start = at(NOW);
    for n in 1..=10 {
        clock(&mut tui, start, Duration::from_millis(170 * n));
    }
    let saved = quit_and_save(tui, id, 1);
    assert_eq!(saved.listening, listening(&[("2026-12-20", 1)]));
}

/// Without a local time, the date is unknown, so nothing counts.
#[test]
fn fr_10_nothing_counts_before_the_first_local_time() {
    let mut tui = Tui::new(80, 24, Config::default(), playable(&[]));
    tui.send(tick(Duration::ZERO));
    let id = play_e1(&mut tui);
    for n in 1..=8 {
        tui.send(tick(Duration::from_millis(250 * n)));
    }
    let saved = quit_and_save(tui, id, 2);
    assert_eq!(saved.listening, BTreeMap::new());
}

/// FR-10: without a loaded item, time does not count.
#[test]
fn fr_10_time_without_playing_does_not_count() {
    let mut tui = start("", playable(&[]));
    run_clock(&mut tui, at(NOW), Duration::ZERO, Duration::from_secs(5));
    let id = play_e1(&mut tui);
    let saved = quit_and_save(tui, id, 1);
    assert_eq!(saved.listening, BTreeMap::new());
}

/// FR-7: the listening time is on the screen of the About tab too. 80x40, because while an item
/// is loaded the player panel is a third of the screen high (`player-wave` FR-1).
#[test]
fn fr_7_listening_of_today_is_in_the_chart() {
    let mut tui = start("", playable(&[]));
    tui.resize(80, 40);
    play_e1(&mut tui);
    run_clock(&mut tui, at(NOW), Duration::ZERO, Duration::from_secs(150));
    tui.send(key('5'));
    assert_eq!(
        tui.row(14),
        panel_row("Listening, last 14 days (max 2 min)", 80)
    );
    assert_eq!(columns(&tui, 15, 55, 57), "███");
}

// AC-9

#[test]
fn ac_9_time_across_midnight_counts_for_both_dates() {
    let start = at("2026-12-19T23:59:30");
    let mut tui = Tui::new(80, 24, Config::default(), playable(&[]));
    clock(&mut tui, start, Duration::ZERO);
    let id = play_e1(&mut tui);

    run_clock(&mut tui, start, Duration::ZERO, Duration::from_secs(60));

    let saved = quit_and_save(tui, id, 60);
    let expected = listening(&[("2026-12-19", 30), ("2026-12-20", 30)]);
    assert_eq!(saved.listening, expected);
}

/// One interval that spans midnight, such as after the computer slept, is split too.
#[test]
fn ac_9_one_tick_across_midnight_is_split() {
    let start = at("2026-12-19T23:59:30");
    let mut tui = Tui::new(80, 24, Config::default(), playable(&[]));
    clock(&mut tui, start, Duration::ZERO);
    let id = play_e1(&mut tui);

    clock(&mut tui, start, Duration::from_secs(60));

    let saved = quit_and_save(tui, id, 60);
    let expected = listening(&[("2026-12-19", 30), ("2026-12-20", 30)]);
    assert_eq!(saved.listening, expected);
}

// AC-10

const LIBRARY_OF_AC_10: &str = r#"{
  "version": 1,
  "podcasts": [],
  "listening": { "2026-11-19": 10, "2026-11-20": 20 }
}"#;

#[test]
fn ac_10_days_more_than_30_days_ago_are_removed_when_saving() {
    let dir = TempDir::new("ac_10");
    dir.write_library(LIBRARY_OF_AC_10);
    let library = load_library(&dir.data_dir()).unwrap();
    assert_eq!(
        library.listening,
        listening(&[("2026-11-19", 10), ("2026-11-20", 20)])
    );
    let mut tui = start("", library);

    let saved = saved_by_volume_key(&mut tui);

    assert_eq!(saved.listening, listening(&[("2026-11-20", 20)]));
    save_library(&dir.data_dir(), &saved).unwrap();
    let text = fs::read_to_string(dir.data_dir().join("library.json")).unwrap();
    let json: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(json["listening"], serde_json::json!({ "2026-11-20": 20 }));
    assert_eq!(load_library(&dir.data_dir()).unwrap(), saved);
}

/// "File format": `listening` is left out while it is empty.
#[test]
fn file_format_has_no_listening_key_while_it_is_empty() {
    let dir = TempDir::new("no_listening");
    fs::create_dir_all(dir.data_dir()).unwrap();
    let mut tui = start("", Library::default());
    let saved = saved_by_volume_key(&mut tui);
    save_library(&dir.data_dir(), &saved).unwrap();
    let text = fs::read_to_string(dir.data_dir().join("library.json")).unwrap();
    let json: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(json.get("listening"), None);
}

// AC-11

#[test]
fn ac_11_no_listening_times_give_an_empty_chart() {
    let tui = about(Library::default());
    assert_eq!(
        tui.row(14),
        panel_row("Listening, last 14 days (max 0 min)", 80)
    );
    for row in 15..=18 {
        assert_eq!(tui.row(row), panel_row("", 80), "row {row}");
    }
}

// AC-12

#[test]
fn ac_12_japanese_scifi_tab_bar_has_five_tabs_and_no_banner() {
    assert_eq!(cells(TABS_JA), 76);
    let config = Config::parse("language = \"ja\"\ntheme = \"scifi\"").unwrap();
    let tui = Tui::themed(80, 24, config, Library::default());
    assert_eq!(tui.row(1), TABS_JA);
}

// Screen text

#[test]
fn screen_text_japanese_about_tab() {
    let mut tui = start("language = \"ja\"", Library::default());
    tui.send(key('5'));
    assert_eq!(tui.row(2), panel_top("情報", 80));
    assert_eq!(tui.row(3), panel_row("POC 0.1.1", 80));
    assert_eq!(
        tui.row(4),
        panel_row("ターミナルで使うポッドキャストプレーヤー", 80)
    );
    assert_eq!(tui.row(6), labeled("設定", ""));
    assert_eq!(tui.row(7), labeled("ライブラリ", ""));
    assert_eq!(tui.row(8), labeled("メディア", ""));
    assert_eq!(tui.row(9), labeled("ログ", ""));
    assert_eq!(tui.row(10), labeled("yt-dlp", "確認中…"));
    let summary = "ポッドキャスト 0  エピソード 0  曲 0  リスト 0  ファイル 0 MB";
    assert_eq!(tui.row(12), panel_row(summary, 80));
    assert_eq!(tui.row(14), panel_row("再生時間 直近14日 (最大 0 分)", 80));
    assert_eq!(tui.row(24), " ? ヘルプ  q 終了");
    tui.send(Event::YtDlpVersion(Err(YtDlpVersionError::NotFound)));
    assert_eq!(tui.row(10), labeled("yt-dlp", "見つかりません"));
    tui.send(Event::YtDlpVersion(Err(YtDlpVersionError::Unknown)));
    assert_eq!(tui.row(10), labeled("yt-dlp", "不明"));
}

/// The paths start at column 14 also after the longest Japanese label.
#[cfg(unix)]
#[test]
fn screen_text_japanese_paths_start_at_column_14() {
    let paths = Paths::new(
        Some("/c".into()),
        Some("/d".into()),
        Some("/s".into()),
        None,
    );
    let tui = start("language = \"ja\"", Library::default());
    let mut tui = with_paths(tui, paths);
    tui.send(key('5'));
    assert_eq!(tui.row(7), labeled("ライブラリ", "/d/poc/library.json"));
    assert_eq!(tui.find(7, "/d/poc"), 14);
}

#[test]
fn screen_text_chinese_about_tab() {
    let mut tui = start("language = \"zh-CN\"", Library::default());
    tui.send(key('5'));
    assert_eq!(
        tui.row(1),
        " 1 播客 │ 2 我的列表 │ 3 YouTube Music │ 4 下载 │ 5 关于"
    );
    assert_eq!(tui.row(2), panel_top("关于", 80));
    assert_eq!(tui.row(3), panel_row("POC 0.1.1", 80));
    assert_eq!(tui.row(4), panel_row("终端播客播放器", 80));
    assert_eq!(tui.row(6), labeled("配置", ""));
    assert_eq!(tui.row(7), labeled("媒体库", ""));
    assert_eq!(tui.row(8), labeled("媒体", ""));
    assert_eq!(tui.row(9), labeled("日志", ""));
    assert_eq!(tui.row(10), labeled("yt-dlp", "检查中…"));
    let summary = "播客 0  单集 0  曲目 0  列表 0  文件 0 MB";
    assert_eq!(tui.row(12), panel_row(summary, 80));
    assert_eq!(
        tui.row(14),
        panel_row("收听时间，最近 14 天 (最多 0 分钟)", 80)
    );
    assert_eq!(tui.row(24), " ? 帮助  q 退出");
    tui.send(Event::YtDlpVersion(Err(YtDlpVersionError::NotFound)));
    assert_eq!(tui.row(10), labeled("yt-dlp", "未找到"));
    tui.send(Event::YtDlpVersion(Err(YtDlpVersionError::Unknown)));
    assert_eq!(tui.row(10), labeled("yt-dlp", "未知"));
}

/// `player-wave` FR-1 overrides the rows: on 80x24 with a loaded item the content panel ends on
/// row 15, so the About rows below row 14 are cut.
#[test]
fn player_wave_taller_player_cuts_the_about_tab() {
    let mut tui = start("", playable(&[]));
    play_e1(&mut tui);
    tui.send(key('5'));
    assert_eq!(
        tui.row(14),
        panel_row("Listening, last 14 days (max 0 min)", 80)
    );
    assert!(tui.row(15).starts_with('╰'), "{}", tui.row(15));
    assert!(tui.row(16).starts_with("╭ Player "), "{}", tui.row(16));
}
