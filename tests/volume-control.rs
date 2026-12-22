//! Acceptance tests of `specs/volume-control/requirement.md`.

mod common;

use std::fs;
use std::ops::ControlFlow;

use common::{
    ENTER, ESC, HELP, MAIN, TempDir, Tui, assert_help, cells, columns, episode, fixture, key,
    panel_row, podcast,
};
use poc::{
    Action, Config, Event, ItemState, Library, PlaybackCommand, PlaybackEvent, PlayerSettings,
    load_library, save_library,
};
use ratatui::style::Color;
use serde_json::{Value, json};

const MAGENTA: Color = Color::Rgb(255, 43, 214);

/// The library of `audio-playback`: `E1` and `E2` are downloaded.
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
    /// The library of the last save, if there was one.
    saved: Option<Library>,
    commands: Vec<PlaybackCommand>,
}

impl Poc {
    /// The app on an 80x24 screen with `config`: the episode list of `Alpha` is open with `E1`
    /// selected.
    fn with_config(config: Config, library: Library) -> Self {
        let mut poc = Self {
            tui: Tui::new(80, 24, config, library),
            saved: None,
            commands: Vec::new(),
        };
        poc.send(ENTER);
        poc
    }

    fn new(library: Library) -> Self {
        Self::with_config(Config::default(), library)
    }

    fn record(&mut self, actions: &[Action]) {
        for action in actions {
            match action {
                Action::SaveLibrary(library) => self.saved = Some(library.clone()),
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

    /// Presses `Enter` on the selected `E1`, checks that it is played with `speed` and `volume`,
    /// and reports the position 0:00 of 45:00.
    #[track_caller]
    fn play_e1(&mut self, speed: u8, volume: u8) {
        self.take();
        self.send(ENTER);
        let commands = self.take();
        let [PlaybackCommand::Play { id, .. }] = commands[..] else {
            panic!("not one `Play`: {commands:?}");
        };
        let expected = PlaybackCommand::Play {
            id,
            file: "e1.mp3".to_owned(),
            position: 0,
            speed,
            volume,
        };
        assert_eq!(commands, [expected]);
        self.send(Event::Playback(PlaybackEvent::Progress {
            id,
            seeks: 0,
            position: 0,
            length: Some(2700),
        }));
    }

    /// The player settings of the last save.
    #[track_caller]
    fn saved_player(&self) -> PlayerSettings {
        self.saved.as_ref().expect("nothing was saved").player
    }
}

/// `E1` plays at 1.0x and `volume`, which must be a multiple of 5.
#[track_caller]
fn playing_at(volume: u8) -> Poc {
    let mut poc = Poc::new(library());
    poc.play_e1(10, 100);
    poc.type_text(&"-".repeat(usize::from((100 - volume) / 5)));
    if volume < 100 {
        assert_eq!(poc.take().last(), Some(&PlaybackCommand::SetVolume(volume)));
    }
    poc
}

/// The volume bar with `full` cells `▮`.
fn bar(full: usize) -> String {
    "▮".repeat(full) + &"▯".repeat(10 - full)
}

/// Row 23 of an 80 cells wide screen in `dark` with `full` cells `▮` in the volume bar.
fn bottom_row(full: usize) -> String {
    format!("╰ {} {}╯", bar(full), "─".repeat(66))
}

/// Row 22 while `E1` plays at 0:00 of 45:00, with `end` after the times, for example
/// `1.0x  Vol 100%`.
fn player_row(end: &str) -> String {
    let right = format!("{}  0:00 / 45:00  {end}", "─".repeat(20));
    let gap = " ".repeat(76 - cells("▶ E1") - cells(&right));
    panel_row(&format!("▶ E1{gap}{right}"), 80)
}

/// Checks that the screen equals the fixture `text` of this feature in all rows but 5 and 24,
/// which `easy-controls` changes, and those in `changed`, which `about-tab` changes.
#[track_caller]
fn assert_fixture_rows_but_5_and_24(tui: &Tui, text: &str, changed: &[usize]) {
    for (row, (shown, expected)) in (1..).zip(tui.rows().iter().zip(fixture(text))) {
        if row != 5 && row != 24 && !changed.contains(&row) {
            assert_eq!(shown, expected, "row {row}");
        }
    }
}

// AC-1

#[test]
fn ac_1_start_screen_shows_the_full_volume_bar() {
    let tui = Tui::with_library(Library::default());
    assert_eq!(tui.row(23), bottom_row(10));
    assert_eq!(tui.row(23), format!("╰ ▮▮▮▮▮▮▮▮▮▮ {}╯", "─".repeat(66)));
    assert_eq!(cells(&tui.row(23)), 80);
}

#[test]
fn ac_1_start_screen_equals_fixture() {
    let tui = Tui::with_library(Library::default());
    let own = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/specs/volume-control/main-80x24.txt"
    ));
    let expected = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/specs/about-tab/main-80x24.txt"
    ));
    assert_eq!(tui.rows(), fixture(expected));
    // easy-controls replaces this fixture and changes only rows 5 and 24 (FR-1, FR-5); about-tab
    // adds the fifth tab to row 1.
    assert_fixture_rows_but_5_and_24(&tui, own, &[1]);
    // The shared fixture of the other tests is this one.
    assert_eq!(MAIN, expected);
}

/// FR-4: the bar follows the width of the terminal.
#[test]
fn fr_4_bar_is_at_column_3_on_a_wider_terminal() {
    let tui = Tui::new(100, 30, Config::default(), Library::default());
    assert_eq!(tui.row(29), format!("╰ {} {}╯", bar(10), "─".repeat(86)));
}

// AC-2

#[test]
fn ac_2_m_mutes_and_keeps_the_level() {
    let mut poc = playing_at(70);
    assert_eq!(poc.tui.row(22), player_row("1.0x  Vol 70%"));
    assert_eq!(poc.tui.row(23), bottom_row(7));

    poc.send(key('m'));

    assert_eq!(poc.take(), [PlaybackCommand::SetVolume(0)]);
    assert_eq!(poc.tui.row(22), player_row("1.0x  Mute"));
    assert_eq!(columns(&poc.tui, 22, 75, 78), "Mute");
    assert_eq!(poc.tui.row(23), bottom_row(0));
}

#[test]
fn ac_2_m_again_unmutes_to_the_kept_level() {
    let mut poc = playing_at(70);
    poc.send(key('m'));
    poc.take();

    poc.send(key('m'));

    assert_eq!(poc.take(), [PlaybackCommand::SetVolume(70)]);
    assert_eq!(poc.tui.row(22), player_row("1.0x  Vol 70%"));
    assert_eq!(poc.tui.row(23), bottom_row(7));
}

/// FR-1: other player keys do not unmute, and the next item also plays muted.
#[test]
fn fr_1_mute_stays_for_other_keys_and_the_next_item() {
    let mut poc = playing_at(70);
    poc.send(key('m'));
    poc.take();
    poc.type_text(" ><");
    assert!(
        !poc.take()
            .iter()
            .any(|c| matches!(c, PlaybackCommand::SetVolume(_))),
    );
    assert_eq!(poc.tui.row(23), bottom_row(0));

    poc.type_text("j");
    poc.send(ENTER);
    let commands = poc.take();
    assert!(
        matches!(commands[..], [PlaybackCommand::Play { volume: 0, .. }]),
        "{commands:?}"
    );
}

// AC-3

#[test]
fn ac_3_plus_while_muted_unmutes_and_raises_the_kept_level() {
    let mut poc = playing_at(70);
    poc.send(key('m'));
    poc.take();

    poc.send(key('+'));

    assert_eq!(poc.take(), [PlaybackCommand::SetVolume(75)]);
    assert_eq!(poc.tui.row(22), player_row("1.0x  Vol 75%"));
    assert_eq!(poc.tui.row(23), bottom_row(7));
}

#[test]
fn fr_2_minus_while_muted_unmutes_and_lowers_the_kept_level() {
    let mut poc = playing_at(70);
    poc.send(key('m'));
    poc.take();

    poc.send(key('-'));

    assert_eq!(poc.take(), [PlaybackCommand::SetVolume(65)]);
    assert_eq!(poc.tui.row(22), player_row("1.0x  Vol 65%"));
    assert_eq!(poc.tui.row(23), bottom_row(6));
}

/// FR-2 with the limits of `audio-playback` FR-7.
#[test]
fn fr_2_plus_and_minus_while_muted_unmute_at_the_limits() {
    let mut poc = playing_at(100);
    poc.send(key('m'));
    poc.take();
    poc.send(key('+'));
    assert_eq!(poc.take(), [PlaybackCommand::SetVolume(100)]);
    assert_eq!(poc.tui.row(22), player_row("1.0x  Vol 100%"));
    assert_eq!(poc.tui.row(23), bottom_row(10));

    let mut poc = playing_at(0);
    poc.send(key('m'));
    poc.take();
    poc.send(key('-'));
    assert_eq!(poc.take(), [PlaybackCommand::SetVolume(0)]);
    assert_eq!(poc.tui.row(22), player_row("1.0x  Vol 0%"));
}

// AC-4

#[test]
fn ac_4_bar_at_45_percent_has_four_full_cells() {
    let mut tui = Tui::with_library(Library::default());
    tui.type_text(&"-".repeat(11));
    assert_eq!(tui.row(23), bottom_row(4));
}

#[test]
fn fr_4_bar_follows_every_volume() {
    let mut tui = Tui::with_library(Library::default());
    for volume in (0..100u8).step_by(5).rev() {
        tui.send(key('-'));
        assert_eq!(
            tui.row(23),
            bottom_row(usize::from(volume / 10)),
            "{volume}"
        );
    }
}

// AC-5

#[test]
fn ac_5_m_without_an_item_mutes() {
    let mut poc = Poc::new(library());
    let actions = poc.send(key('m'));
    let playback = actions.iter().find(|a| matches!(a, Action::Playback(_)));
    assert_eq!(playback, None);
    assert_eq!(poc.tui.row(23), bottom_row(0));
    assert_eq!(poc.tui.row(22), panel_row("Nothing is playing", 80));
}

#[test]
fn ac_5_item_started_while_muted_plays_muted() {
    let mut poc = Poc::new(library());
    poc.send(key('m'));

    poc.play_e1(10, 0);

    assert_eq!(poc.tui.row(22), player_row("1.0x  Mute"));
    assert_eq!(poc.tui.row(23), bottom_row(0));
}

#[test]
fn fr_1_m_again_without_an_item_unmutes() {
    let mut poc = Poc::new(library());
    poc.type_text("------mm");
    assert_eq!(poc.tui.row(23), bottom_row(7));
    poc.play_e1(10, 70);
    assert_eq!(poc.tui.row(22), player_row("1.0x  Vol 70%"));
}

// AC-6

#[test]
fn ac_6_volume_mute_and_speed_survive_a_restart() {
    let mut poc = Poc::new(library());
    poc.type_text(&"-".repeat(8));
    poc.type_text("m>>>");
    poc.end(key('q'));
    let dir = TempDir::new("ac_6");
    fs::create_dir_all(dir.data_dir()).unwrap();
    save_library(
        &dir.data_dir(),
        poc.saved.as_ref().expect("nothing was saved"),
    )
    .unwrap();

    let text = fs::read_to_string(dir.data_dir().join("library.json")).unwrap();
    let json: Value = serde_json::from_str(&text).unwrap();
    let expected = json!({"volume": 60, "muted": true, "speed": 1.3});
    assert_eq!(json["player"], expected);

    let mut poc = Poc::new(load_library(&dir.data_dir()).unwrap());
    assert_eq!(poc.tui.row(23), bottom_row(0));
    poc.play_e1(13, 0);
    assert_eq!(poc.tui.row(22), player_row("1.3x  Mute"));
    // Unmuting goes back to the saved level.
    poc.send(key('m'));
    assert_eq!(poc.take(), [PlaybackCommand::SetVolume(60)]);
    assert_eq!(poc.tui.row(22), player_row("1.3x  Vol 60%"));
}

/// FR-5: each change is saved at once, with or without an item.
#[test]
fn fr_5_each_change_is_saved() {
    let settings = |volume, muted, speed| PlayerSettings {
        volume,
        muted,
        speed,
    };
    let mut poc = Poc::new(library());
    for (keys, expected) in [
        ("-", settings(95, false, 10)),
        ("m", settings(95, true, 10)),
        (">", settings(95, true, 11)),
        ("+", settings(100, false, 11)),
        ("<", settings(100, false, 10)),
    ] {
        poc.saved = None;
        poc.type_text(keys);
        assert_eq!(poc.saved_player(), expected, "{keys}");
    }
    poc.play_e1(10, 100);
    for (keys, expected) in [
        ("m", settings(100, true, 10)),
        ("-", settings(95, false, 10)),
        ("<", settings(95, false, 9)),
    ] {
        poc.saved = None;
        poc.type_text(keys);
        assert_eq!(poc.saved_player(), expected, "{keys}");
    }
}

/// FR-5: the save keeps the rest of the library.
#[test]
fn fr_5_save_keeps_the_library() {
    let mut poc = Poc::new(library());
    poc.type_text("m");
    let mut expected = library();
    expected.player.muted = true;
    assert_eq!(poc.saved, Some(expected));
}

// AC-7

#[test]
fn ac_7_invalid_saved_volume_and_speed_give_the_defaults() {
    let dir = TempDir::new("ac_7");
    let mut json: Value = serde_json::from_str(&library().to_json()).unwrap();
    json["player"] = json!({"volume": 63, "muted": false, "speed": 7});
    dir.write_library(json.to_string());

    let library = load_library(&dir.data_dir()).unwrap();

    let mut poc = Poc::new(library);
    assert_eq!(poc.tui.row(23), bottom_row(10));
    poc.play_e1(10, 100);
    assert_eq!(poc.tui.row(22), player_row("1.0x  Vol 100%"));
}

// AC-8

#[test]
fn ac_8_defaults_leave_out_the_player_key() {
    let json: Value = serde_json::from_str(&library().to_json()).unwrap();
    assert_eq!(json.get("player"), None);
}

/// AC-8 after a change and its reverse: the settings are the defaults again.
#[test]
fn ac_8_save_after_going_back_to_the_defaults_has_no_player_key() {
    let mut poc = Poc::new(library());
    poc.type_text("-+m");
    poc.saved = None;
    poc.type_text("m");
    let saved = poc.saved.expect("nothing was saved");
    assert_eq!(saved.player, PlayerSettings::default());
    let json: Value = serde_json::from_str(&saved.to_json()).unwrap();
    assert_eq!(json.get("player"), None);
}

// AC-9

#[test]
fn ac_9_help_equals_fixture() {
    let mut tui = Tui::with_library(Library::default());
    tui.send(key('?'));
    let own = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/specs/volume-control/help-80x24.txt"
    ));
    let expected = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/specs/episode-description/help-80x24.txt"
    ));
    assert_eq!(tui.rows(), fixture(expected));
    // about-tab makes `1-4` `1-5` in row 3. list-search and episode-description add the keys `/`
    // and `i` above `?` in row 19, and the dialog starts one row higher.
    for (row, text) in (1..).zip(fixture(own)) {
        let shown = match row {
            2 | 4..=18 => row - 1,
            19..=22 => row + 1,
            _ => continue,
        };
        let dialog: String = text.chars().skip(15).take(50).collect();
        assert_eq!(columns(&tui, shown, 16, 65), dialog, "row {row}");
    }
    assert_eq!(HELP, expected);
}

/// FR-7 with the texts of the table.
#[test]
fn fr_7_help_in_japanese_and_chinese() {
    assert_eq!(common::HELP_KEYS[10], "-/+ m");
    assert_eq!(common::HELP_JA[10], "音量・ミュート");
    assert_eq!(common::HELP_ZH_CN[10], "音量、静音");
    assert_help("language = \"ja\"", "ヘルプ", &common::HELP_JA);
    assert_help("language = \"zh-CN\"", "帮助", &common::HELP_ZH_CN);
}

/// C-2: `m` does nothing while a dialog is open, and is text in an input (C-3).
#[test]
fn c_2_m_does_nothing_in_a_dialog() {
    let mut poc = playing_at(70);
    poc.saved = None;
    poc.type_text("?m?");
    // Back to the podcasts, where `a` opens the input.
    poc.send(ESC);
    poc.type_text("am");
    assert_eq!(poc.take(), []);
    assert_eq!(poc.saved, None);
    assert_eq!(columns(&poc.tui, 12, 11, 70), panel_row("m", 60));
    poc.send(ESC);
    assert_eq!(poc.tui.row(22), player_row("1.0x  Vol 70%"));
}

// AC-10

#[test]
fn ac_10_scifi_full_cells_are_magenta() {
    let config = Config::parse("theme = \"scifi\"").unwrap();
    let mut tui = Tui::themed(80, 24, config, Library::default());
    // 100 % down to 30 %.
    tui.type_text(&"-".repeat(14));

    assert_eq!(tui.row(23), format!("╚ {} {}╝", bar(3), "═".repeat(66)));
    let buffer = tui.buffer();
    for x in 2..5 {
        let cell = &buffer[(x, 22)];
        assert_eq!(cell.symbol(), "▮", "column {}", x + 1);
        assert_eq!(cell.fg, MAGENTA, "column {}", x + 1);
    }
}

// AC-11

#[test]
fn ac_11_japanese_mute() {
    let config = Config::parse("language = \"ja\"").unwrap();
    let mut poc = Poc::with_config(config, library());
    poc.play_e1(10, 100);
    poc.send(key('m'));
    assert_eq!(poc.tui.row(22), player_row("1.0x  ミュート"));
    assert_eq!(columns(&poc.tui, 22, 71, 78), "ミュート");
}

#[test]
fn c_13_chinese_mute() {
    let config = Config::parse("language = \"zh-CN\"").unwrap();
    let mut poc = Poc::with_config(config, library());
    poc.play_e1(10, 100);
    poc.send(key('m'));
    assert_eq!(poc.tui.row(22), player_row("1.0x  静音"));
    assert_eq!(columns(&poc.tui, 22, 75, 78), "静音");
}
