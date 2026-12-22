//! Acceptance tests of `specs/audio-playback/requirement.md`.
//!
//! `tests/audio/` holds 2 seconds of a 440 Hz tone in each format that a test cannot write itself,
//! and a short Opus file, which POC cannot play. They were made with GStreamer.

mod common;

use std::f32::consts::TAU;
use std::fs;
use std::io;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::{
    CTRL_C, ENTER, ESC, FakeWorker, TempDir, Tui, cells, episode, key, list_row, panel_row,
    podcast, press,
};
use poc::{
    Action, App, AudioOutput, AudioPlayer, AudioSource, CHANNELS, Config, DownloadError,
    DownloadedFile, Event, ItemState, Library, PlayError, PlaybackCommand, PlaybackEvent,
    SAMPLE_RATE, Samples, Screen, Signal, run,
};
use ratatui::crossterm::event::{Event as TerminalEvent, KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Size;

const TIME: &str = "2026-12-20T10:00:00Z";
/// The length of `E1` and `E2`.
const LENGTH: Option<u64> = Some(2700);

/// The library of the spec. `E1` is the newest download.
fn library() -> Library {
    let mut episodes = vec![
        episode("E1", "2026-12-05"),
        episode("E2", "2026-12-04"),
        episode("E3", "2026-12-03"),
    ];
    for (n, episode) in (1..).zip(&mut episodes[..2]) {
        episode.state = ItemState {
            file: Some(format!("e{n}.mp3")),
            size: Some(1_200_000),
            downloaded_at: Some(format!("2026-12-1{}T10:00:00Z", 9 - n).parse().unwrap()),
            ..ItemState::default()
        };
    }
    Library {
        podcasts: vec![podcast("https://a.example/feed", "Alpha", episodes)],
        ..Library::default()
    }
}

/// The app with what it has saved and told the player so far.
struct Poc {
    tui: Tui,
    /// The content of `library.json`.
    saved: Library,
    saves: usize,
    commands: Vec<PlaybackCommand>,
}

impl Poc {
    /// The app of the spec: the episode list is open with `E1` selected.
    fn new(library: Library) -> Self {
        Self::with_size(80, 24, Config::default(), library)
    }

    fn with_size(width: u16, height: u16, config: Config, library: Library) -> Self {
        let mut poc = Self {
            tui: Tui::new(width, height, config, library.clone()),
            saved: library,
            saves: 0,
            commands: Vec::new(),
        };
        poc.send(ENTER);
        poc
    }

    fn record(&mut self, actions: &[Action]) {
        for action in actions {
            match action {
                Action::SaveLibrary(library) => {
                    self.saved = library.clone();
                    self.saves += 1;
                }
                Action::Playback(command) => self.commands.push(command.clone()),
                _ => {}
            }
        }
    }

    #[track_caller]
    fn send(&mut self, event: Event) -> Vec<Action> {
        let actions = self.tui.send(event);
        self.record(&actions);
        actions
    }

    #[track_caller]
    fn type_text(&mut self, text: &str) -> Vec<Action> {
        text.chars().flat_map(|c| self.send(key(c))).collect()
    }

    /// Sends an event that must end the app.
    #[track_caller]
    fn end(&mut self, event: Event) {
        let ControlFlow::Break(actions) = self.tui.app.handle_event(event) else {
            panic!("the app goes on");
        };
        self.record(&actions);
    }

    /// The commands since the last call.
    fn take(&mut self) -> Vec<PlaybackCommand> {
        std::mem::take(&mut self.commands)
    }

    /// Checks that the commands since the last call are one `Play` with these values, and returns
    /// its ID.
    #[track_caller]
    fn played(&mut self, file: &str, position: u64, speed: u8, volume: u8) -> u64 {
        let commands = self.take();
        let [PlaybackCommand::Play { id, .. }] = commands[..] else {
            panic!("not one `Play`: {commands:?}");
        };
        let file = file.to_owned();
        let expected = PlaybackCommand::Play {
            id,
            file,
            position,
            speed,
            volume,
        };
        assert_eq!(commands, [expected]);
        id
    }

    /// Presses `Enter` on `E1` and lets it play up to `position`. Returns the ID of the playback.
    #[track_caller]
    fn play_e1(&mut self, position: u64) -> u64 {
        self.send(ENTER);
        let id = self.played("e1.mp3", 0, 10, 100);
        self.send(at(id, 0, position));
        id
    }

    fn state(&self, n: usize) -> &ItemState {
        &self.saved.podcasts[0].episodes[n - 1].state
    }

    #[track_caller]
    fn assert_nothing_is_playing(&self) {
        assert_eq!(self.tui.row(22), panel_row("Nothing is playing", 80));
    }
}

/// `E1` plays in the app of the spec, and `position` was reported. Also returns the ID.
#[track_caller]
fn playing(position: u64) -> (Poc, u64) {
    let mut poc = Poc::new(library());
    let id = poc.play_e1(position);
    (poc, id)
}

/// The position of a playback of 45:00 after `seeks` seeks.
fn at(id: u64, seeks: u64, position: u64) -> Event {
    Event::Playback(PlaybackEvent::Progress {
        id,
        seeks,
        position,
        length: LENGTH,
    })
}

fn ended(id: u64) -> Event {
    let time = TIME.parse().unwrap();
    Event::Playback(PlaybackEvent::Ended { id, time })
}

fn failed(id: u64, error: PlayError) -> Event {
    Event::Playback(PlaybackEvent::Failed { id, error })
}

fn downloaded(id: u64, name: &str) -> Event {
    let name = name.to_owned();
    Event::DownloadFinished {
        id,
        time: TIME.parse().unwrap(),
        result: Ok(DownloadedFile { name, size: 10 }),
    }
}

fn download_failed(id: u64) -> Event {
    Event::DownloadFinished {
        id,
        time: TIME.parse().unwrap(),
        result: Err(DownloadError::Status(404)),
    }
}

/// Checks that `actions` start exactly one download, the one of `E3`, and returns its ID.
#[track_caller]
fn e3_requested(actions: &[Action]) -> u64 {
    let downloads: Vec<(u64, &str)> = actions
        .iter()
        .filter_map(|action| match action {
            Action::Download { id, url } => Some((*id, url.as_str())),
            _ => None,
        })
        .collect();
    let [(id, "https://audio.example/E3.mp3")] = downloads[..] else {
        panic!("{actions:?}");
    };
    id
}

/// The right-hand text of the player panel, with `played` full cells in the bar.
fn right(played: usize, times: &str, speed: &str, volume: &str) -> String {
    let bar = "━".repeat(played) + &"─".repeat(20 - played);
    format!("{bar}  {times}  {speed}  {volume}")
}

/// Row `H`-2 of a screen that is `width` cells wide.
fn player_row(left: &str, right: &str, width: usize) -> String {
    let gap = " ".repeat(width - 4 - cells(left) - cells(right));
    panel_row(&format!("{left}{gap}{right}"), width)
}

#[test]
fn ac_1_player_panel_shows_the_position() {
    let (poc, _) = playing(754);
    let right = "━━━━━───────────────  12:34 / 45:00  1.0x  Vol 100%";
    assert_eq!(poc.tui.row(22), player_row("▶ E1", right, 80));
    assert_eq!(poc.tui.row(16), common::panel_top("Player", 80));
}

#[test]
fn fr_16_panel_is_filled_before_the_file_is_loaded() {
    let mut library = library();
    library.podcasts[0].episodes[0].state.position = 60;
    let mut poc = Poc::new(library);
    poc.send(ENTER);
    poc.played("e1.mp3", 60, 10, 100);
    let right = right(0, "1:00 / --:--", "1.0x", "Vol 100%");
    assert_eq!(poc.tui.row(22), player_row("▶ E1", &right, 80));
}

#[test]
fn fr_16_title_is_cleaned_and_cut_before_two_spaces() {
    // The right-hand text takes 51 cells of 76, the symbol and the spaces 4.
    for (title, expected) in [
        ("a".repeat(21), "a".repeat(21)),
        ("a".repeat(22), "a".repeat(20) + "…"),
        ("日".repeat(11), "日".repeat(10) + "…"),
        ("a\u{1b}\nb".to_owned(), "a  b".to_owned()),
    ] {
        let mut library = library();
        library.podcasts[0].episodes[0].title = title;
        let mut poc = Poc::new(library);
        poc.play_e1(754);
        let right = right(5, "12:34 / 45:00", "1.0x", "Vol 100%");
        let left = format!("▶ {expected}");
        assert_eq!(poc.tui.row(22), player_row(&left, &right, 80));
    }
}

#[test]
fn fr_16_right_hand_text_follows_the_size_of_the_terminal() {
    let mut poc = Poc::with_size(101, 30, Config::default(), library());
    poc.play_e1(754);
    let right = right(5, "12:34 / 45:00", "1.0x", "Vol 100%");
    assert_eq!(poc.tui.row(28), player_row("▶ E1", &right, 101));
}

#[test]
fn ac_2_space_pauses_saves_and_resumes() {
    let (mut poc, id) = playing(754);
    poc.send(at(id, 0, 755));

    poc.send(key(' '));

    assert_eq!(poc.take(), [PlaybackCommand::Pause]);
    let texts = right(5, "12:35 / 45:00", "1.0x", "Vol 100%");
    assert_eq!(poc.tui.row(22), player_row("‖ E1", &texts, 80));
    let json: serde_json::Value = serde_json::from_str(&poc.saved.to_json()).unwrap();
    assert_eq!(json["podcasts"][0]["episodes"][0]["position"], 755);

    poc.send(key(' '));
    assert_eq!(poc.take(), [PlaybackCommand::Resume]);
    assert_eq!(poc.tui.row(22), player_row("▶ E1", &texts, 80));
}

#[test]
fn fr_4_player_keys_without_an_episode_do_not_play() {
    let mut poc = Poc::new(library());
    let before = poc.tui.rows();
    poc.type_text(" hl");
    poc.send(press(KeyCode::Left));
    poc.send(press(KeyCode::Right));
    assert_eq!(poc.take(), []);
    assert_eq!(poc.tui.rows(), before);
}

#[test]
fn ac_3_h_and_l_seek() {
    let (mut poc, id) = playing(5);
    poc.send(key('h'));
    assert_eq!(poc.take(), [PlaybackCommand::Seek(0)]);

    poc.send(at(id, 1, 100));
    poc.send(key('l'));
    assert_eq!(poc.take(), [PlaybackCommand::Seek(130)]);
    // Shown before the player answers.
    let texts = right(0, "2:10 / 45:00", "1.0x", "Vol 100%");
    assert_eq!(poc.tui.row(22), player_row("▶ E1", &texts, 80));

    poc.send(at(id, 2, 100));
    poc.send(press(KeyCode::Left));
    assert_eq!(poc.take(), [PlaybackCommand::Seek(90)]);
    poc.send(at(id, 3, 100));
    poc.send(press(KeyCode::Right));
    assert_eq!(poc.take(), [PlaybackCommand::Seek(130)]);
}

#[test]
fn ac_3_jump_past_the_end_ends_the_episode() {
    for pause in [false, true] {
        let (mut poc, id) = playing(2690);
        if pause {
            poc.type_text(" ");
        }
        poc.take();
        poc.type_text("l");
        // The player ends the episode, because only it can tell the time.
        let commands = poc.take();
        assert!(
            matches!(commands[..], [PlaybackCommand::Seek(position)] if position >= 2700),
            "{commands:?}"
        );
        poc.send(ended(id));
        assert_played_to_the_end(&poc);
    }
}

/// A position from before a seek may arrive after the key press.
#[test]
fn fr_5_position_from_before_a_seek_is_ignored() {
    let (mut poc, id) = playing(100);
    poc.type_text("l");
    poc.send(at(id, 0, 101));
    poc.type_text("l");
    assert_eq!(
        poc.take(),
        [PlaybackCommand::Seek(130), PlaybackCommand::Seek(160)]
    );
    poc.send(at(id, 1, 131));
    let texts = right(1, "2:40 / 45:00", "1.0x", "Vol 100%");
    assert_eq!(poc.tui.row(22), player_row("▶ E1", &texts, 80));
    poc.send(at(id, 2, 161));
    let texts = right(1, "2:41 / 45:00", "1.0x", "Vol 100%");
    assert_eq!(poc.tui.row(22), player_row("▶ E1", &texts, 80));
}

#[test]
fn fr_5_seek_while_paused_stays_paused() {
    let (mut poc, _) = playing(100);
    poc.type_text(" l");
    assert_eq!(
        poc.take(),
        [PlaybackCommand::Pause, PlaybackCommand::Seek(130)]
    );
    let texts = right(0, "2:10 / 45:00", "1.0x", "Vol 100%");
    assert_eq!(poc.tui.row(22), player_row("‖ E1", &texts, 80));
    poc.end(key('q'));
    assert_eq!(poc.state(1).position, 130);
}

#[test]
fn ac_4_speed_changes_and_is_kept() {
    let (mut poc, _) = playing(0);
    for (keys, speed, text) in [
        (">".repeat(5), 15, "1.5x"),
        (">".repeat(20), 20, "2.0x"),
        ("<".repeat(30), 5, "0.5x"),
    ] {
        poc.type_text(&keys);
        let commands = poc.take();
        assert_eq!(commands.last(), Some(&PlaybackCommand::SetSpeed(speed)));
        let allowed = |c: &_| matches!(c, PlaybackCommand::SetSpeed(5..=20));
        assert!(commands.iter().all(allowed), "{commands:?}");
        let texts = right(0, "0:00 / 45:00", text, "Vol 100%");
        assert_eq!(poc.tui.row(22), player_row("▶ E1", &texts, 80));
    }

    poc.type_text("j");
    poc.send(ENTER);

    poc.played("e2.mp3", 0, 5, 100);
    let texts = right(0, "0:00 / --:--", "0.5x", "Vol 100%");
    assert_eq!(poc.tui.row(22), player_row("▶ E2", &texts, 80));
}

#[test]
fn ac_5_volume_changes_and_is_kept() {
    let (mut poc, _) = playing(0);
    for (keys, volume, text) in [
        ("-".to_owned(), 95, "Vol 95%"),
        ("-".repeat(30), 0, "Vol 0%"),
        ("+".repeat(30), 100, "Vol 100%"),
        ("-".repeat(2), 90, "Vol 90%"),
    ] {
        poc.type_text(&keys);
        let commands = poc.take();
        assert_eq!(commands.last(), Some(&PlaybackCommand::SetVolume(volume)));
        let allowed = |c: &_| matches!(c, PlaybackCommand::SetVolume(0..=100));
        assert!(commands.iter().all(allowed), "{commands:?}");
        let texts = right(0, "0:00 / 45:00", "1.0x", text);
        assert_eq!(poc.tui.row(22), player_row("▶ E1", &texts, 80));
    }
    poc.type_text("j");
    poc.send(ENTER);
    poc.played("e2.mp3", 0, 10, 90);
}

/// Checks the state after `E1` has ended at [`TIME`].
#[track_caller]
fn assert_played_to_the_end(poc: &Poc) {
    poc.assert_nothing_is_playing();
    assert_eq!(poc.tui.row(3), list_row("E1", "✓ played  2026-12-05"));
    assert_eq!(poc.state(1).played_at, Some(TIME.parse().unwrap()));
    assert_eq!(poc.state(1).position, 0);
}

#[test]
fn ac_6_episode_that_ends_counts_as_played() {
    let (mut poc, id) = playing(2699);
    assert_eq!(poc.tui.row(3), list_row("E1", "✓ downloaded  2026-12-05"));

    poc.send(ended(id));

    assert_played_to_the_end(&poc);
    assert_eq!(poc.state(1).file.as_deref(), Some("e1.mp3"));

    // Late events change nothing.
    let saves = poc.saves;
    poc.send(at(id, 0, 2700));
    poc.send(ended(id));
    poc.type_text(" hl");
    assert_played_to_the_end(&poc);
    assert_eq!(poc.saves, saves);
}

#[test]
fn fr_12_played_episode_is_still_played_after_a_restart_and_starts_again() {
    let (mut poc, id) = playing(2699);
    poc.send(ended(id));

    let mut poc = Poc::new(poc.saved);

    assert_eq!(poc.tui.row(3), list_row("E1", "✓ played  2026-12-05"));
    assert_eq!(poc.tui.row(4), list_row("E2", "✓ downloaded  2026-12-04"));
    poc.play_e1(20);
    poc.type_text(" ");
    assert_eq!(poc.state(1).position, 20);
    assert_eq!(poc.state(1).played_at, Some(TIME.parse().unwrap()));
}

#[test]
fn fr_12_played_episode_without_a_file_shows_no_state() {
    let mut library = library();
    library.podcasts[0].episodes[2].state.played_at = Some(TIME.parse().unwrap());
    assert_eq!(Poc::new(library).tui.row(5), list_row("E3", "2026-12-03"));
}

#[test]
fn ac_7_other_episode_starts_at_its_saved_position() {
    let mut library = library();
    library.podcasts[0].episodes[1].state.position = 60;
    let mut poc = Poc::new(library);
    let first = poc.play_e1(30);

    poc.type_text("j");
    poc.send(ENTER);

    let second = poc.played("e2.mp3", 60, 10, 100);
    assert_ne!(first, second);
    assert_eq!(poc.state(1).position, 30);
    assert_eq!(poc.state(2).position, 60);

    // Late events of `E1` change nothing.
    poc.send(at(second, 0, 62));
    let rows = poc.tui.rows();
    poc.send(at(first, 0, 31));
    poc.send(ended(first));
    poc.send(failed(first, PlayError::FileNotFound));
    assert_eq!(poc.tui.rows(), rows);
    assert_eq!(poc.state(1).position, 30);
    assert_eq!(poc.state(1).played_at, None);
}

#[test]
fn fr_1_downloaded_episode_plays_from_the_downloads_tab() {
    let mut poc = Poc::new(library());
    poc.type_text("4j");
    poc.send(ENTER);
    poc.played("e2.mp3", 0, 10, 100);
    let texts = right(0, "0:00 / --:--", "1.0x", "Vol 100%");
    assert_eq!(poc.tui.row(22), player_row("▶ E2", &texts, 80));
}

#[test]
fn fr_3_enter_on_the_loaded_episode_does_nothing() {
    let (mut poc, _) = playing(30);
    let rows = poc.tui.rows();
    assert_eq!(poc.send(ENTER), []);
    assert_eq!(poc.tui.rows(), rows);

    poc.type_text(" ");
    let rows = poc.tui.rows();
    assert_eq!(poc.send(ENTER), []);
    assert_eq!(poc.tui.rows(), rows);
}

#[test]
fn ac_8_episode_is_downloaded_and_then_plays() {
    let mut poc = Poc::new(library());
    poc.type_text("jj");
    let id = e3_requested(&poc.send(ENTER));
    assert_eq!(poc.take(), []);
    poc.assert_nothing_is_playing();
    assert_eq!(poc.send(ENTER), [], "it is already requested");

    poc.send(downloaded(id, "e3.mp3"));

    poc.played("e3.mp3", 0, 10, 100);
    let texts = right(0, "0:00 / --:--", "1.0x", "Vol 100%");
    assert_eq!(poc.tui.row(22), player_row("▶ E3", &texts, 80));
}

#[test]
fn ac_8_enter_on_another_episode_replaces_the_request() {
    // `E1` is not loaded, is loaded and playing, or is loaded and paused.
    for before in ["", "\n", "\n "] {
        let mut poc = Poc::new(library());
        for c in before.chars() {
            poc.send(if c == '\n' { ENTER } else { key(c) });
        }
        poc.type_text("jj");
        let id = e3_requested(&poc.send(ENTER));
        poc.type_text("kk");
        poc.send(ENTER);
        poc.take();
        let row = poc.tui.row(22);

        poc.send(downloaded(id, "e3.mp3"));

        assert_eq!(poc.take(), [], "{before:?}");
        assert_eq!(poc.tui.row(22), row);
        assert!(row.contains(" E1 "), "{row}");
    }
}

#[test]
fn fr_2_enter_also_plays_a_download_that_d_has_requested() {
    let mut poc = Poc::new(library());
    let id = e3_requested(&poc.type_text("jjd"));
    assert_eq!(poc.send(ENTER), []);
    poc.send(downloaded(id, "e3.mp3"));
    poc.played("e3.mp3", 0, 10, 100);
}

#[test]
fn fr_2_download_without_enter_does_not_play() {
    let mut poc = Poc::new(library());
    let id = e3_requested(&poc.type_text("jjd"));
    poc.send(downloaded(id, "e3.mp3"));
    assert_eq!(poc.take(), []);
    poc.assert_nothing_is_playing();
}

/// A new download with `d` is not a request to play.
#[test]
fn fr_2_failed_or_cancelled_download_is_not_played_later() {
    for cancel in [false, true] {
        let mut poc = Poc::new(library());
        poc.type_text("jj");
        let id = e3_requested(&poc.send(ENTER));
        if cancel {
            poc.type_text("4x1");
        } else {
            poc.send(download_failed(id));
        }
        let id = e3_requested(&poc.type_text("d"));
        poc.send(downloaded(id, "e3.mp3"));
        assert_eq!(poc.take(), [], "cancel: {cancel}");
    }
}

/// `E1` moves from the failed downloads to the running ones.
#[test]
fn fr_2_selection_follows_a_download_that_enter_requests_again() {
    let mut library = library();
    library.podcasts[0].episodes[1].state = ItemState::default();
    let mut poc = Poc::new(library);
    let started: Vec<u64> = poc
        .type_text("jdjd")
        .iter()
        .filter_map(|action| match action {
            Action::Download { id, .. } => Some(*id),
            _ => None,
        })
        .collect();
    for id in started {
        poc.send(download_failed(id));
    }
    poc.type_text("4j");
    assert_eq!(poc.tui.row(4), list_row("E3", "✗ failed"));

    e3_requested(&poc.send(ENTER));

    assert_eq!(poc.tui.row(3), list_row("E3", "↓ 0 MB"));
    assert_eq!(poc.tui.selected_rows(), [3]);
}

#[test]
fn ac_9_episode_that_cannot_be_played_is_reported() {
    for (error, reason) in [
        (PlayError::Other("no device".to_owned()), "no device"),
        (PlayError::FileNotFound, "file not found"),
        (PlayError::UnsupportedFormat, "unsupported format"),
        (PlayError::Other("a\nb".to_owned()), "a b"),
    ] {
        let mut library = library();
        library.podcasts[0].episodes[0].state.position = 60;
        let mut poc = Poc::new(library.clone());
        poc.send(ENTER);
        let id = poc.played("e1.mp3", 60, 10, 100);

        let actions = poc.send(failed(id, error));

        let message = format!("Cannot play E1: {reason}");
        assert_eq!(poc.tui.row(24), format!(" {message}"));
        assert!(actions.contains(&Action::Log(message)), "{actions:?}");
        poc.assert_nothing_is_playing();
        assert_eq!(poc.saved, library);
        assert_eq!(poc.tui.row(3), list_row("E1", "✓ downloaded  2026-12-05"));

        poc.send(ENTER);
        assert_ne!(poc.played("e1.mp3", 60, 10, 100), id);
    }
}

#[test]
fn ac_10_position_is_saved_at_the_end_of_the_app() {
    for event in [
        key('q'),
        CTRL_C,
        Event::Signal(Signal::Terminate),
        Event::Signal(Signal::Interrupt),
        Event::Signal(Signal::Hangup),
    ] {
        let name = format!("{event:?}");
        let (mut poc, id) = playing(95);
        poc.send(at(id, 0, 99));
        poc.end(event);
        assert_eq!(poc.state(1).position, 99, "{name}");
    }
}

#[test]
fn fr_10_nothing_is_saved_at_the_end_without_an_episode() {
    let mut poc = Poc::new(library());
    poc.end(key('q'));
    assert_eq!(poc.saves, 0);
    assert_eq!(poc.take(), []);
}

/// Draws nothing.
struct FakeScreen;

impl Screen for FakeScreen {
    fn draw(&mut self, _app: &mut App) -> io::Result<()> {
        Ok(())
    }

    fn restore(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn ac_10_run_loop_saves_the_position_after_sigterm() {
    // The app does not tell the ID before it is used, so a first app finds it out.
    let (_, id) = playing(0);
    let events = [
        ENTER,
        ENTER,
        at(id, 0, 99),
        Event::Signal(Signal::Terminate),
    ];
    let mut events = events.into_iter();
    let mut worker = FakeWorker::default();
    let code = run(
        App::new(Size::new(80, 24), Config::default(), library()),
        &mut FakeScreen,
        &mut worker,
        || Ok(events.next().expect("the app did not end")),
        &mut Vec::new(),
    );
    assert_eq!(code, 143);
    let saved = worker.actions.iter().rev().find_map(|action| match action {
        Action::SaveLibrary(library) => Some(library),
        _ => None,
    });
    let position = saved.map(|library| library.podcasts[0].episodes[0].state.position);
    assert_eq!(position, Some(99));
}

/// 10 seconds of playing are 5 seconds of the file at 0.5x and 20 at 2.0x.
#[test]
fn ac_10_position_is_saved_every_10_seconds_of_playing() {
    for (keys, seconds) in [("", 10), ("<<<<<", 5), (">>>>>>>>>>", 20)] {
        let (mut poc, id) = playing(0);
        poc.type_text(keys);
        // volume-control FR-5: each speed key saves too; only the saves of the position count.
        poc.saves = 0;
        for position in 1..=60 {
            poc.send(at(id, 0, position));
            let saved = poc.state(1).position;
            assert!(saved + seconds >= position, "{saved} at {position}");
        }
        // Each save writes the whole library.
        assert!(poc.saves as u64 <= 60 / seconds + 1, "{}", poc.saves);
    }
}

#[test]
fn fr_10_position_is_saved_on_time_after_going_back() {
    let (mut poc, id) = playing(100);
    poc.type_text(" ");
    poc.type_text(" hh");
    for position in 80..=90 {
        poc.send(at(id, 2, position));
    }
    let saved = poc.state(1).position;
    assert!((80..=90).contains(&saved), "{saved}");
}

/// Checks that the player was stopped once, before the file of `E1` is deleted.
#[track_caller]
fn assert_stopped_before_deletion(poc: &mut Poc, actions: &[Action]) {
    let stop = Action::Playback(PlaybackCommand::Stop);
    let stop = actions.iter().position(|action| *action == stop);
    let delete = actions
        .iter()
        .position(|action| matches!(action, Action::DeleteFile { file, .. } if file == "e1.mp3"));
    assert!(stop.is_some() && stop < delete, "{actions:?}");
    assert_eq!(poc.take(), [PlaybackCommand::Stop]);
    poc.assert_nothing_is_playing();
}

#[test]
fn ac_11_deleting_the_file_stops_it_first() {
    for pause in ["", " "] {
        let (mut poc, id) = playing(30);
        poc.type_text(pause);
        poc.type_text("4x");
        poc.take();

        let actions = poc.type_text("y");

        assert_stopped_before_deletion(&mut poc, &actions);
        poc.send(at(id, 0, 31));
        poc.assert_nothing_is_playing();
    }
}

#[test]
fn fr_15_removing_the_podcast_stops_its_episode_first() {
    let (mut poc, _) = playing(30);
    poc.send(ESC);
    let actions = poc.type_text("xy");
    assert_stopped_before_deletion(&mut poc, &actions);
    assert_eq!(poc.saved.podcasts, []);
    poc.end(key('q'));
    assert_eq!(poc.saved.podcasts, []);
}

#[test]
fn fr_15_other_files_and_podcasts_do_not_stop_it() {
    let mut library = library();
    let mut other = episode("O1", "");
    other.state = ItemState {
        file: Some("o1.mp3".to_owned()),
        ..ItemState::default()
    };
    let other = podcast("https://o.example/feed", "Other", vec![other]);
    library.podcasts.push(other);
    let mut poc = Poc::new(library);
    poc.play_e1(754);
    let row = poc.tui.row(22);
    assert!(row.starts_with("│ ▶ E1 "), "{row}");

    // The file of `E2`, and then the other podcast.
    poc.type_text("4jxy1");
    poc.send(ESC);
    poc.type_text("jxy");

    assert_eq!(poc.saved.podcasts.len(), 1);
    assert_eq!(poc.take(), []);
    assert_eq!(poc.tui.row(22), row);
}

#[test]
fn ac_12_long_and_unknown_lengths() {
    let (mut poc, id) = playing(0);
    let mut row = |position, length| {
        poc.send(Event::Playback(PlaybackEvent::Progress {
            id,
            seeks: 0,
            position,
            length,
        }));
        poc.tui.row(22)
    };
    let texts = right(19, "1:00:00 / 1:02:05", "1.0x", "Vol 100%");
    assert_eq!(row(3600, Some(3725)), player_row("▶ E1", &texts, 80));
    let texts = right(0, "0:05 / --:--", "1.0x", "Vol 100%");
    assert_eq!(row(5, None), player_row("▶ E1", &texts, 80));
}

#[test]
fn fr_5_episode_of_unknown_length_can_be_searched() {
    let mut poc = Poc::new(library());
    poc.send(ENTER);
    poc.take();
    poc.type_text("lh");
    assert_eq!(
        poc.take(),
        [PlaybackCommand::Seek(30), PlaybackCommand::Seek(20)]
    );
}

#[test]
fn c_2_player_keys_do_nothing_in_a_dialog_and_are_text_in_an_input() {
    let (mut poc, _) = playing(100);
    poc.take();
    poc.type_text("? hl<>-+?");
    assert_eq!(poc.take(), []);

    poc.send(ESC);
    poc.type_text("a hl<>-+");
    assert_eq!(poc.take(), []);
    let input = panel_row(" hl<>-+", 60);
    assert_eq!(common::columns(&poc.tui, 12, 11, 70), input);
    poc.send(ESC);

    let ctrl_space = KeyEvent::new(KeyCode::Char(' '), KeyModifiers::CONTROL);
    poc.send(Event::Terminal(TerminalEvent::Key(ctrl_space)));
    assert_eq!(poc.take(), []);
}

#[test]
fn fr_4_player_keys_work_in_every_tab() {
    for tab in ['1', '2', '3', '4'] {
        let (mut poc, _) = playing(100);
        poc.send(key(tab));
        poc.type_text(" h>-");
        let expected = [
            PlaybackCommand::Pause,
            PlaybackCommand::Seek(90),
            PlaybackCommand::SetSpeed(11),
            PlaybackCommand::SetVolume(95),
        ];
        assert_eq!(poc.take(), expected, "{tab}");
    }
}

/// `errors` are the messages for a missing file, an unsupported format, a missing device and one
/// that has stopped.
#[track_caller]
fn assert_texts(language: &str, played: &str, volume: &str, errors: [&str; 4]) {
    let config = Config::parse(&format!("language = \"{language}\"")).unwrap();
    let mut library = library();
    library.podcasts[0].episodes[0].state.played_at = Some(TIME.parse().unwrap());
    let mut poc = Poc::with_size(80, 24, config, library);
    let state = format!("{played}  2026-12-05");
    assert_eq!(poc.tui.row(3), list_row("E1", &state));
    let errors = errors.into_iter().zip([
        (PlayError::FileNotFound, "file not found"),
        (PlayError::UnsupportedFormat, "unsupported format"),
        (PlayError::NoDevice, "no audio device"),
        (PlayError::DeviceStopped, "the audio device has stopped"),
    ]);
    for (message, (error, english)) in errors {
        let id = poc.play_e1(754);
        let texts = right(5, "12:34 / 45:00", "1.0x", &format!("{volume} 100%"));
        assert_eq!(poc.tui.row(22), player_row("▶ E1", &texts, 80));
        let actions = poc.send(failed(id, error));
        assert_eq!(poc.tui.row(24), format!(" {message}"));
        let log = Action::Log(format!("Cannot play E1: {english}"));
        assert!(actions.contains(&log), "{actions:?}");
        // Back to the start, as `play_e1` expects.
        let mut library = poc.saved.clone();
        library.podcasts[0].episodes[0].state.position = 0;
        let config = Config::parse(&format!("language = \"{language}\"")).unwrap();
        poc = Poc::with_size(80, 24, config, library);
    }
}

#[test]
fn c_13_english_texts() {
    let errors = [
        "Cannot play E1: file not found",
        "Cannot play E1: unsupported format",
        "Cannot play E1: no audio device",
        "Cannot play E1: the audio device has stopped",
    ];
    assert_texts("en", "✓ played", "Vol", errors);
}

#[test]
fn c_13_japanese_texts() {
    let errors = [
        "再生できません: E1: ファイルが見つかりません",
        "再生できません: E1: 対応していない形式です",
        "再生できません: E1: 音声デバイスがありません",
        "再生できません: E1: 音声デバイスが停止しました",
    ];
    assert_texts("ja", "✓ 再生済み", "音量", errors);
}

#[test]
fn c_13_chinese_texts() {
    let errors = [
        "无法播放 E1: 找不到文件",
        "无法播放 E1: 不支持的格式",
        "无法播放 E1: 没有音频设备",
        "无法播放 E1: 音频设备已停止",
    ];
    assert_texts("zh-CN", "✓ 已播放", "音量", errors);
}

// The real decoding and speed code, without an audio device.

/// Samples of a sine with `frequency`, for `seconds` at `rate`.
fn sine(frequency: f32, seconds: u32, rate: u32) -> Vec<f32> {
    let step = TAU * frequency / rate as f32;
    let samples = (0..seconds * rate).map(|i| 0.5 * (step * (i % rate) as f32).sin());
    samples.collect()
}

/// Writes a 16 bit WAV file whose channels have the same number of samples, and returns its path.
fn write_wav(dir: &TempDir, name: &str, rate: u32, channels: &[Vec<f32>]) -> PathBuf {
    let count = channels.len() as u16;
    let mut data = Vec::new();
    for i in 0..channels[0].len() {
        for channel in channels {
            let sample = (channel[i] * f32::from(i16::MAX)) as i16;
            data.extend(sample.to_le_bytes());
        }
    }
    let mut wav = Vec::new();
    wav.extend(b"RIFF");
    wav.extend((36 + data.len() as u32).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16_u32.to_le_bytes());
    wav.extend(1_u16.to_le_bytes());
    wav.extend(count.to_le_bytes());
    wav.extend(rate.to_le_bytes());
    wav.extend((rate * u32::from(count) * 2).to_le_bytes());
    wav.extend((count * 2).to_le_bytes());
    wav.extend(16_u16.to_le_bytes());
    wav.extend(b"data");
    wav.extend((data.len() as u32).to_le_bytes());
    wav.extend(data);
    let path = dir.0.join(name);
    fs::write(&path, wav).unwrap();
    path
}

/// Writes the `tone.wav` of the spec and returns its path.
fn tone(dir: &TempDir) -> PathBuf {
    write_wav(dir, "tone.wav", 22_050, &[sine(440.0, 2, 22_050)])
}

/// One second of 440 Hz and one of 880 Hz.
fn two_tones(dir: &TempDir) -> PathBuf {
    let samples = [sine(440.0, 1, 22_050), sine(880.0, 1, 22_050)].concat();
    write_wav(dir, "two.wav", 22_050, &[samples])
}

/// The samples of `seconds` of sound.
fn sample_count(seconds: f64) -> usize {
    (seconds * f64::from(SAMPLE_RATE)) as usize * usize::from(CHANNELS)
}

/// All samples up to the end. Fails instead of running forever.
#[track_caller]
fn render(source: &mut AudioSource) -> Vec<f32> {
    let limit = sample_count(60.0);
    let samples: Vec<f32> = source.take(limit).collect();
    assert!(samples.len() < limit, "the source does not end");
    samples
}

fn seconds(samples: &[f32]) -> f64 {
    samples.len() as f64 / sample_count(1.0) as f64
}

/// The frequency of one channel in the middle half of `samples`, from its zero crossings.
fn frequency(samples: &[f32], channel: usize) -> f64 {
    let channel = samples.iter().skip(channel);
    let channel: Vec<f32> = channel.step_by(usize::from(CHANNELS)).copied().collect();
    let middle = &channel[channel.len() / 4..channel.len() * 3 / 4];
    let crossings = middle.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0);
    crossings.count() as f64 * f64::from(SAMPLE_RATE) / middle.len() as f64
}

fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0, |peak, s| s.abs().max(peak))
}

#[track_caller]
fn assert_close(actual: f64, expected: f64, tolerance: f64) {
    let close = (actual - expected).abs() <= tolerance;
    assert!(close, "{actual} is not {expected} +- {tolerance}");
}

#[track_caller]
fn open(path: &Path, speed: u8) -> AudioSource {
    AudioSource::open(path, speed).unwrap_or_else(|error| panic!("{path:?}: {error:?}"))
}

#[track_caller]
fn open_error(path: &Path) -> PlayError {
    match AudioSource::open(path, 10) {
        Ok(_) => panic!("{path:?} can be played"),
        Err(error) => error,
    }
}

/// A file in `tests/audio/`.
fn audio(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/audio")
        .join(name)
}

#[test]
fn ac_13_speed_changes_the_length_and_not_the_pitch() {
    let dir = TempDir::new("ac_13");
    let path = tone(&dir);
    for (speed, length) in [(10, 2.0), (15, 2.0 / 1.5), (5, 4.0), (20, 1.0)] {
        let samples = render(&mut open(&path, speed));
        assert_close(seconds(&samples), length, length * 0.05);
        for channel in [0, 1] {
            assert_close(frequency(&samples, channel), 440.0, 440.0 * 0.02);
        }
    }
}

#[test]
fn fr_6_stereo_channels_stay_apart_at_every_speed() {
    let dir = TempDir::new("fr_6_stereo");
    let channels = [sine(440.0, 2, 44_100), sine(880.0, 2, 44_100)];
    let path = write_wav(&dir, "stereo.wav", 44_100, &channels);
    for (speed, length) in [(10, 2.0), (15, 2.0 / 1.5), (5, 4.0)] {
        let samples = render(&mut open(&path, speed));
        assert_close(seconds(&samples), length, length * 0.05);
        assert_close(frequency(&samples, 0), 440.0, 440.0 * 0.02);
        assert_close(frequency(&samples, 1), 880.0, 880.0 * 0.02);
    }
}

#[test]
fn fr_9_content_decides_the_format() {
    let dir = TempDir::new("fr_9");
    for name in ["tone.mp3", "tone.m4a", "tone.flac", "tone.ogg"] {
        // Neither no ending nor a wrong one matters.
        for copy in ["tone", "tone.wav"] {
            let path = dir.0.join(copy);
            fs::copy(audio(name), &path).unwrap();
            let mut source = open(&path, 10);
            let length = source.length().expect(name).as_secs_f64();
            assert_close(length, 2.0, 0.15);
            let samples = render(&mut source);
            assert_close(seconds(&samples), 2.0, 0.15);
            assert_close(frequency(&samples, 0), 440.0, 440.0 * 0.02);
        }
    }
}

#[test]
fn fr_5_every_format_can_be_searched() {
    let dir = TempDir::new("fr_5_formats");
    let files = ["tone.mp3", "tone.m4a", "tone.flac", "tone.ogg"].map(audio);
    for path in files.into_iter().chain([tone(&dir)]) {
        let mut source = open(&path, 10);
        for (position, left) in [(1.5, 0.5), (0.5, 1.5), (0.0, 2.0), (1.0, 1.0)] {
            source.seek(Duration::from_secs_f64(position)).unwrap();
            assert_close(source.position().as_secs_f64(), position, 0.1);
            // The next seek starts from the end.
            assert_close(seconds(&render(&mut source)), left, 0.2);
        }
        for past in [5, 100_000] {
            source.seek(Duration::from_secs(past)).unwrap();
            // Some decoders still give the last packet.
            assert_close(seconds(&render(&mut source)), 0.0, 0.1);
            source.seek(Duration::from_secs(1)).unwrap();
            assert_close(seconds(&render(&mut source)), 1.0, 0.2);
        }
    }
}

#[test]
fn fr_5_sound_after_a_seek_is_the_one_at_that_position() {
    let dir = TempDir::new("fr_5_sound");
    let path = two_tones(&dir);
    for speed in [5, 10, 20] {
        let mut source = open(&path, speed);
        source.seek(Duration::from_secs(1)).unwrap();
        assert_close(frequency(&render(&mut source), 0), 880.0, 880.0 * 0.03);
        source.seek(Duration::ZERO).unwrap();
        let first: Vec<f32> = source
            .by_ref()
            .take(sample_count(8.0 / f64::from(speed)))
            .collect();
        assert_close(frequency(&first, 0), 440.0, 440.0 * 0.03);
    }
}

#[test]
fn fr_10_position_is_the_one_in_the_file_at_every_speed() {
    let dir = TempDir::new("fr_10_position");
    let path = tone(&dir);
    for (speed, expected) in [(20, 1.0), (10, 0.5), (5, 0.25)] {
        let mut source = open(&path, speed);
        assert_eq!(source.length().map(|length| length.as_secs()), Some(2));
        assert_close(source.position().as_secs_f64(), 0.0, 0.0);
        let count = source.by_ref().take(sample_count(0.5)).count();
        assert_eq!(count, sample_count(0.5));
        assert_close(source.position().as_secs_f64(), expected, 0.1);
        render(&mut source);
        assert_close(source.position().as_secs_f64(), 2.0, 0.1);
    }
}

#[test]
fn fr_6_speed_can_change_while_playing() {
    let dir = TempDir::new("fr_6_change");
    let mut source = open(&tone(&dir), 10);
    source.by_ref().take(sample_count(0.5)).for_each(drop);
    source.set_speed(20);
    assert_close(source.position().as_secs_f64(), 0.5, 0.1);
    let rest = render(&mut source);
    assert_close(seconds(&rest), 0.75, 0.15);
    assert_close(frequency(&rest, 0), 440.0, 440.0 * 0.03);
    assert_close(source.position().as_secs_f64(), 2.0, 0.1);
}

/// The stretcher has read more of the file than it has played, and that part must not get lost.
#[test]
fn fr_6_no_sound_is_lost_when_the_speed_changes_from_another_one() {
    let dir = TempDir::new("fr_6_lost");
    let path = two_tones(&dir);
    for (from, to) in [(20, 10), (20, 15), (5, 10)] {
        let mut source = open(&path, from);
        let half = sample_count(5.0 / f64::from(from));
        source.by_ref().take(half).for_each(drop);
        source.set_speed(to);
        assert_close(source.position().as_secs_f64(), 0.5, 0.02);

        let rest = render(&mut source);

        let factor = 10.0 / f64::from(to);
        assert_close(seconds(&rest), 1.5 * factor, 0.03);
        let (first, second) = rest.split_at(sample_count(0.5 * factor));
        assert_close(frequency(first, 0), 440.0, 440.0 * 0.03);
        assert_close(frequency(second, 0), 880.0, 880.0 * 0.03);
        assert_close(source.position().as_secs_f64(), 2.0, 0.05);
    }
}

#[test]
fn ac_14_file_without_audio_is_an_unsupported_format() {
    let dir = TempDir::new("ac_14");
    let path = dir.0.join("x.mp3");
    let long = "This line is not audio.\r\n".repeat(1000);
    for text in ["This is not audio.\n", "", " ", "<html></html>", &long] {
        fs::write(&path, text).unwrap();
        assert_eq!(open_error(&path), PlayError::UnsupportedFormat, "{text:?}");
    }
    // An audio file, but in a format that the spec does not list.
    assert_eq!(
        open_error(&audio("tone.opus")),
        PlayError::UnsupportedFormat
    );
}

#[test]
fn ac_9_missing_file_is_not_found() {
    let dir = TempDir::new("ac_9");
    let path = dir.0.join("missing.mp3");
    assert_eq!(open_error(&path), PlayError::FileNotFound);
}

/// WAV, MP3 and FLAC play up to the cut. The others cannot be opened without their end.
#[test]
fn fr_13_file_that_is_cut_off_ends_or_fails() {
    let dir = TempDir::new("fr_13");
    let cut = |path: PathBuf| {
        let content = fs::read(path).unwrap();
        let path = dir.0.join("cut");
        fs::write(&path, &content[..content.len() / 2]).unwrap();
        path
    };
    for path in [tone(&dir), audio("tone.mp3"), audio("tone.flac")] {
        let samples = render(&mut open(&cut(path), 10));
        assert_close(seconds(&samples), 1.0, 0.25);
    }
    for name in ["tone.m4a", "tone.ogg"] {
        let error = open_error(&cut(audio(name)));
        assert!(
            matches!(&error, PlayError::Other(message) if !message.is_empty()),
            "{name}: {error:?}"
        );
    }
}

/// A loud file becomes louder than 1.0 when it is stretched.
#[test]
fn fr_6_loud_sound_is_not_clipped_at_any_speed() {
    let dir = TempDir::new("fr_6_loud");
    let loud: Vec<f32> = sine(440.0, 2, 48_000).iter().map(|s| s * 1.98).collect();
    let path = write_wav(&dir, "loud.wav", 48_000, &[loud]);
    for speed in [5, 10, 15, 20] {
        let samples = render(&mut open(&path, speed));
        let peak = peak(&samples);
        assert!((0.9..=1.0).contains(&peak), "{peak} at {speed}");
        // A clipped wave stays at its limit for many samples.
        let middle = &samples[samples.len() / 4..samples.len() * 3 / 4];
        let limited = middle.iter().filter(|s| s.abs() > 0.995).count();
        assert!(limited < middle.len() / 10, "{limited} at {speed}");
    }
}

/// Films and some podcasts have the voices on the third channel.
#[test]
fn fr_9_every_channel_is_heard() {
    let dir = TempDir::new("fr_9_channels");
    for count in 1..=8 {
        for sounding in 0..count {
            let mut channels = vec![vec![0.0; 22_050]; count];
            channels[sounding] = sine(440.0, 1, 22_050);
            let path = write_wav(&dir, "many.wav", 22_050, &channels);
            let samples = render(&mut open(&path, 10));
            assert_close(seconds(&samples), 1.0, 0.01);
            assert!(peak(&samples) > 0.05, "channel {sounding} of {count}");
        }
    }
}

/// The length in a file that is cut off is the one of the whole file.
#[test]
fn fr_5_seek_after_the_cut_goes_to_the_end() {
    let dir = TempDir::new("fr_5_cut");
    let content = fs::read(audio("tone.flac")).unwrap();
    let path = dir.0.join("cut");
    fs::write(&path, &content[..content.len() / 2]).unwrap();
    let mut source = open(&path, 10);
    source.seek(Duration::from_millis(1800)).unwrap();
    assert_close(seconds(&render(&mut source)), 0.0, 0.1);
    source.seek(Duration::ZERO).unwrap();
    assert_close(seconds(&render(&mut source)), 1.0, 0.25);
}

/// The amplitude of the tone with `frequency` in the middle half of the left channel, and the one
/// of everything else there, as if it were one tone too.
fn tone_and_rest(samples: &[f32], frequency: f64) -> (f64, f64) {
    let left: Vec<f64> = samples.iter().step_by(2).map(|s| f64::from(*s)).collect();
    // Whole periods, so that sine and cosine are independent.
    let start = left.len() / 4;
    let middle = &left[start..start + left.len() / 2 / 48_000 * 48_000];
    let angle = |i: usize| std::f64::consts::TAU * frequency * i as f64 / f64::from(SAMPLE_RATE);
    let count = middle.len() as f64;
    let part = |wave: fn(f64) -> f64| {
        let products = middle.iter().enumerate().map(|(i, s)| s * wave(angle(i)));
        products.sum::<f64>() * 2.0 / count
    };
    let (sine, cosine) = (part(f64::sin), part(f64::cos));
    let rest = middle.iter().enumerate().map(|(i, sample)| {
        let tone = sine * angle(i).sin() + cosine * angle(i).cos();
        (sample - tone).powi(2)
    });
    (sine.hypot(cosine), (rest.sum::<f64>() * 2.0 / count).sqrt())
}

/// Most music has 44.1 kHz. High tones are the ones that a bad conversion damages.
#[test]
fn fr_9_music_at_44_100_hz_keeps_its_sound() {
    let dir = TempDir::new("fr_9_music");
    for frequency in [1000.0, 15_000.0] {
        let step = std::f64::consts::TAU * frequency / 44_100.0;
        let samples: Vec<f32> = (0..4 * 44_100)
            .map(|i| (0.5 * (step * f64::from(i)).sin()) as f32)
            .collect();
        let path = write_wav(&dir, "music.wav", 44_100, &[samples]);
        let (tone, rest) = tone_and_rest(&render(&mut open(&path, 10)), frequency);
        let level = 20.0 * (tone / 0.5).log10();
        assert_close(level, 0.0, 0.5);
        let rest = 20.0 * (rest / tone).log10();
        assert!(rest < -60.0, "{rest} dB at {frequency} Hz");
    }
}

/// The resampler gives its result late, which must not move the sound or cut off the end.
#[test]
fn fr_5_sound_is_not_moved_at_any_sample_rate() {
    let dir = TempDir::new("fr_5_moved");
    for rate in [8000, 22_050, 44_100, 48_000, 96_000] {
        let silence = vec![0.0; rate as usize];
        let samples = [silence, sine(440.0, 1, rate)].concat();
        let path = write_wav(&dir, "late.wav", rate, &[samples]);
        let mut source = open(&path, 10);
        for position in [0.0, 0.5] {
            source.seek(Duration::from_secs_f64(position)).unwrap();
            let samples = render(&mut source);
            assert_close(seconds(&samples), 2.0 - position, 0.001);
            let first = samples.iter().position(|s| s.abs() > 0.1).unwrap();
            assert_close(seconds(&samples[..first]), 1.0 - position, 0.002);
            let last = &samples[samples.len() - sample_count(0.005)..];
            assert!(peak(last) > 0.3, "the end is missing at {rate}");
        }
    }
}

/// The decoding library panics for a sample rate of 0.
#[test]
fn fr_13_impossible_sample_rate_is_an_unsupported_format() {
    let dir = TempDir::new("fr_13_rate");
    for rate in [0, 1, 1_000_000_000] {
        let path = write_wav(&dir, "x.wav", rate, &[sine(440.0, 1, 22_050)]);
        assert_eq!(open_error(&path), PlayError::UnsupportedFormat, "{rate}");
    }
}

// The player with a fake output. The test takes the samples, so no time passes on its own.

/// What the output is playing, and how often it was started.
#[derive(Default)]
struct Device {
    samples: Option<Samples>,
    starts: usize,
}

struct FakeOutput {
    device: Arc<Mutex<Device>>,
    error: Option<&'static str>,
}

impl AudioOutput for FakeOutput {
    fn start(&mut self, samples: Samples) -> Result<(), PlayError> {
        let mut device = self.device.lock().unwrap();
        device.starts += 1;
        if let Some(error) = self.error {
            return Err(PlayError::Other(error.to_owned()));
        }
        device.samples = Some(samples);
        Ok(())
    }

    fn stop(&mut self) {
        self.device.lock().unwrap().samples = None;
    }
}

/// The real player with files in a temporary directory.
struct Rig {
    player: AudioPlayer,
    device: Arc<Mutex<Device>>,
    events: Receiver<io::Result<Event>>,
    dir: TempDir,
}

impl Rig {
    /// With the file `long.wav`, a tone of 10 seconds.
    fn new(name: &str, error: Option<&'static str>) -> Self {
        let dir = TempDir::new(name);
        write_wav(&dir, "long.wav", 22_050, &[sine(440.0, 10, 22_050)]);
        let device = Arc::new(Mutex::new(Device::default()));
        let output = FakeOutput {
            device: device.clone(),
            error,
        };
        let (sender, events) = channel();
        Self {
            player: AudioPlayer::new(dir.0.clone(), Box::new(output), move |event| {
                let _ = sender.send(Ok(Event::Playback(event)));
            }),
            device,
            events,
            dir,
        }
    }

    fn play(&mut self, id: u64, file: &str, position: u64, speed: u8, volume: u8) {
        self.player.handle(PlaybackCommand::Play {
            id,
            file: file.to_owned(),
            position,
            speed,
            volume,
        });
    }

    /// Takes up to `seconds` of sound. It is shorter when the samples end or nothing plays.
    fn listen(&self, seconds: f64) -> Vec<f32> {
        // Not locked meanwhile, as with a real device.
        let samples = self.device.lock().unwrap().samples.take();
        let Some(mut samples) = samples else {
            return Vec::new();
        };
        let heard = samples.by_ref().take(sample_count(seconds)).collect();
        self.device.lock().unwrap().samples = Some(samples);
        heard
    }

    /// The events since the last call, without the sound levels of charts FR-4.
    fn events(&self) -> Vec<Event> {
        let events = self.events.try_iter().map(Result::unwrap);
        let events = events
            .filter(|event| !matches!(event, Event::Playback(PlaybackEvent::SoundLevels { .. })));
        events.collect()
    }

    /// Checks the last reported position of `long.wav`, and that nothing else happened.
    ///
    /// `position` is the real one. The report may be a second of sound older, in which `speed`
    /// tenths of a second of the file were played.
    #[track_caller]
    fn assert_position(&self, expected_id: u64, expected_seeks: u64, position: f64, speed: u8) {
        let mut last = None;
        for event in self.events() {
            let Event::Playback(PlaybackEvent::Progress {
                id,
                seeks,
                position,
                length,
            }) = event
            else {
                panic!("{event:?}");
            };
            assert_eq!((id, length), (expected_id, Some(10)));
            last = Some((seeks, position));
        }
        let (seeks, reported) = last.expect("no progress");
        assert_eq!(seeks, expected_seeks);
        let oldest = (position - f64::from(speed) / 10.0).floor();
        let allowed = oldest..=position.floor();
        assert!(
            allowed.contains(&(reported as f64)),
            "{reported}: {allowed:?}"
        );
    }
}

#[track_caller]
fn assert_ended(events: &[Event], expected: u64) {
    assert!(
        matches!(events.last(), Some(Event::Playback(PlaybackEvent::Ended { id, .. })) if *id == expected),
        "{events:?}"
    );
    let ends = events
        .iter()
        .filter(|event| matches!(event, Event::Playback(PlaybackEvent::Ended { .. })));
    assert_eq!(ends.count(), 1);
}

#[test]
fn fr_18_progress_is_reported_every_second() {
    for speed in [10, 20] {
        let mut rig = Rig::new(&format!("fr_18_{speed}"), None);
        rig.play(7, "long.wav", 0, speed, 100);
        for second in 1..=4 {
            let heard = rig.listen(1.0);
            assert_close(seconds(&heard), 1.0, 0.01);
            let position = f64::from(second) * f64::from(speed) / 10.0;
            rig.assert_position(7, 0, position, speed);
        }
    }
}

#[test]
fn fr_1_player_starts_at_the_position_and_ends_once() {
    let mut rig = Rig::new("fr_1_start", None);
    rig.play(1, "long.wav", 8, 10, 100);
    let heard = rig.listen(5.0);
    assert_close(seconds(&heard), 2.0, 0.2);
    assert_ended(&rig.events(), 1);
    rig.listen(1.0);
    rig.player.handle(PlaybackCommand::Seek(1));
    assert!(rig.events().is_empty());
}

#[test]
fn fr_1_position_after_the_end_ends_at_once() {
    let mut rig = Rig::new("fr_1_after", None);
    rig.play(1, "long.wav", 5000, 10, 100);
    assert_close(seconds(&rig.listen(5.0)), 0.0, 0.1);
    assert_ended(&rig.events(), 1);
}

#[test]
fn fr_4_paused_player_is_silent_and_keeps_its_position() {
    let mut rig = Rig::new("fr_4", None);
    rig.play(1, "long.wav", 0, 10, 100);
    assert!(peak(&rig.listen(2.1)) > 0.3);

    rig.player.handle(PlaybackCommand::Pause);
    // The sound may fade out.
    rig.listen(0.2);
    rig.events();
    assert_eq!(peak(&rig.listen(5.0)), 0.0);

    rig.player.handle(PlaybackCommand::Resume);
    rig.events();
    assert!(peak(&rig.listen(1.2)) > 0.3);
    rig.assert_position(1, 0, 3.4, 10);
}

#[test]
fn fr_5_player_seeks_and_counts_the_seeks() {
    let mut rig = Rig::new("fr_5_player", None);
    rig.play(1, "long.wav", 0, 10, 100);
    rig.listen(1.0);
    rig.events();

    rig.player.handle(PlaybackCommand::Seek(6));
    rig.listen(1.5);
    rig.assert_position(1, 1, 7.5, 10);
    rig.player.handle(PlaybackCommand::Seek(2));
    rig.player.handle(PlaybackCommand::Seek(3));
    rig.listen(1.5);
    rig.assert_position(1, 3, 4.5, 10);

    // The count starts again with the next playback.
    rig.play(2, "long.wav", 0, 10, 100);
    rig.events();
    rig.listen(1.5);
    rig.assert_position(2, 0, 1.5, 10);
}

#[test]
fn fr_5_seek_to_the_end_ends_a_paused_playback_too() {
    for pause in [false, true] {
        let mut rig = Rig::new(&format!("fr_5_end_{pause}"), None);
        rig.play(1, "long.wav", 0, 10, 100);
        rig.listen(1.0);
        if pause {
            rig.player.handle(PlaybackCommand::Pause);
        }
        rig.player.handle(PlaybackCommand::Seek(10));
        rig.listen(1.0);
        assert_ended(&rig.events(), 1);
    }
}

#[test]
fn fr_6_player_changes_the_speed() {
    let mut rig = Rig::new("fr_6_player", None);
    rig.play(1, "long.wav", 0, 10, 100);
    rig.listen(1.5);
    rig.player.handle(PlaybackCommand::SetSpeed(20));
    let heard = rig.listen(2.0);
    assert_close(frequency(&heard, 0), 440.0, 440.0 * 0.03);
    rig.assert_position(1, 0, 5.5, 20);
}

#[test]
fn fr_7_player_changes_the_volume() {
    let mut rig = Rig::new("fr_7", None);
    rig.play(1, "long.wav", 0, 10, 0);
    assert_eq!(peak(&rig.listen(1.5)), 0.0);
    rig.assert_position(1, 0, 1.5, 10);

    let mut peak_at = |volume| {
        rig.player.handle(PlaybackCommand::SetVolume(volume));
        // The change may be gradual.
        rig.listen(0.2);
        peak(&rig.listen(0.5))
    };
    let (full, half) = (peak_at(100), peak_at(50));
    assert_close(f64::from(full), 0.5, 0.1);
    assert!(half > 0.0 && half < full * 0.8, "{half} of {full}");
    assert_eq!(peak_at(0), 0.0);
}

#[test]
fn fr_1_next_file_replaces_the_first_and_stop_unloads_it() {
    let mut rig = Rig::new("fr_1_next", None);
    tone(&rig.dir);
    rig.play(1, "long.wav", 0, 10, 100);
    rig.listen(1.0);
    rig.events();

    rig.play(2, "tone.wav", 0, 10, 100);
    rig.listen(5.0);
    let events = rig.events();
    let of_first = |event: &Event| {
        matches!(
            event,
            Event::Playback(PlaybackEvent::Progress { id: 1, .. })
        )
    };
    assert!(!events.iter().any(of_first), "{events:?}");
    assert_ended(&events, 2);

    rig.play(3, "long.wav", 0, 10, 100);
    rig.listen(1.0);
    rig.events();
    rig.player.handle(PlaybackCommand::Stop);
    rig.player.handle(PlaybackCommand::Resume);
    assert!(rig.listen(1.0).is_empty());
    assert!(rig.events().is_empty());
}

/// Checks that the only event is that the playback `expected_id` failed, and returns the reason.
#[track_caller]
fn failure(rig: &Rig, expected_id: u64) -> PlayError {
    let mut events = rig.events();
    assert_eq!(events.len(), 1, "{events:?}");
    match events.remove(0) {
        Event::Playback(PlaybackEvent::Failed { id, error }) if id == expected_id => error,
        event => panic!("{event:?}"),
    }
}

#[test]
fn ac_9_player_without_a_device_reports_the_reason() {
    let mut rig = Rig::new("ac_9_device", Some("no device"));
    for id in [1, 2] {
        rig.play(id, "long.wav", 0, 10, 100);
        let error = failure(&rig, id);
        assert_eq!(error, PlayError::Other("no device".to_owned()));
        // The device may be there again, so each time is a new attempt.
        assert_eq!(rig.device.lock().unwrap().starts, id as usize);
    }
}

#[test]
fn ac_9_player_reports_a_bad_file_without_using_the_device() {
    let mut rig = Rig::new("ac_9_file", None);
    fs::write(rig.dir.0.join("x.mp3"), "text").unwrap();
    for (id, file, error) in [
        (1, "missing.mp3", PlayError::FileNotFound),
        (2, "x.mp3", PlayError::UnsupportedFormat),
    ] {
        rig.play(id, file, 0, 10, 100);
        assert_eq!(failure(&rig, id), error);
    }
    assert_eq!(rig.device.lock().unwrap().starts, 0);

    rig.play(3, "long.wav", 0, 10, 100);
    rig.listen(1.5);
    rig.assert_position(3, 0, 1.5, 10);
}
