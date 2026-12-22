//! Acceptance tests of `specs/scifi-theme/requirement.md`.

mod common;

use common::{
    ENTER, MAIN, TempDir, Tui, cells, episode, fixture, key, list_row, marked_row, podcast, stderr,
    track_row,
};
use poc::{
    Action, Config, DownloadError, Event, ItemState, Library, PlaybackCommand, PlaybackEvent,
    Podcast, Theme, Track,
};
use ratatui::buffer::Buffer;
use ratatui::style::{Color, Modifier};

const BACKGROUND: Color = Color::Rgb(10, 14, 26);
const TEXT: Color = Color::Rgb(200, 211, 245);
const CYAN: Color = Color::Rgb(0, 229, 255);
const MAGENTA: Color = Color::Rgb(255, 43, 214);
const RED: Color = Color::Rgb(255, 85, 85);

const ALPHA: &str = "https://a.example/feed";
const BETA: &str = "https://b.example/feed";
const TIME: &str = "2026-12-20T10:00:00Z";
const BANNER: &str = "◢ POC ◣";
/// The tab bar in English, without the space after the last tab.
const TABS: &str = " 1 Podcasts │ 2 My Lists │ 3 YouTube Music │ 4 Downloads │ 5 About";
/// The tab bar in Japanese, without the space after the last tab.
const TABS_JA: &str =
    " 1 ポッドキャスト │ 2 マイリスト │ 3 YouTube Music │ 4 ダウンロード │ 5 情報";

/// The app on an 80x24 screen with `config` as the file content, theme included.
fn start(config: &str, library: Library) -> Tui {
    Tui::themed(80, 24, Config::parse(config).unwrap(), library)
}

/// `Config::default()` with `theme`.
fn with_theme(theme: Theme) -> Config {
    Config {
        theme,
        ..Config::default()
    }
}

/// The cell at `column` and `row`, both counted from 1 as in the specs.
fn cell(buffer: &Buffer, column: u16, row: u16) -> &ratatui::buffer::Cell {
    &buffer[(column - 1, row - 1)]
}

/// Checks that the cells of `text`, from `column` of `row` on, show it in the color `fg`.
#[track_caller]
fn assert_colored(buffer: &Buffer, column: u16, row: u16, text: &str, fg: Color) {
    for (column, c) in (column..).zip(text.chars()) {
        let cell = cell(buffer, column, row);
        assert_eq!(cell.symbol(), c.to_string(), "column {column} of row {row}");
        assert_eq!(cell.fg, fg, "{c:?} at column {column} of row {row}");
    }
}

/// Checks that each cell of `text`, from `column` of `row` on, is bold.
#[track_caller]
fn assert_bold(buffer: &Buffer, column: u16, row: u16, text: &str) {
    for column in (column..).take(text.chars().count()) {
        let modifier = cell(buffer, column, row).modifier;
        assert!(
            modifier.contains(Modifier::BOLD),
            "column {column} of row {row}"
        );
    }
}

/// A row of 80 cells with `start`, `fill` up to column 79 and `end` at column 80.
fn border(start: &str, fill: &str, end: &str) -> String {
    format!("{start}{}{end}", fill.repeat(80 - cells(start) - 1))
}

/// Row 1 with `tabs` and the banner at columns 73 to 79.
fn tab_bar_with_banner(tabs: &str) -> String {
    format!("{tabs}{}{BANNER}", " ".repeat(72 - cells(tabs)))
}

// AC-1

#[test]
fn ac_1_empty_config_gives_double_line_borders() {
    let tui = start("", Library::default());
    let rows = tui.rows();
    assert_eq!(rows[1], border("╔ Podcasts ", "═", "╗"));
    assert_eq!(rows[19], border("╚", "═", "╝"));
    assert_eq!(rows[20], border("╔ Player ", "═", "╗"));
    // volume-control FR-4: the volume bar is in the bottom border of the player panel.
    assert_eq!(rows[22], border("╚ ▮▮▮▮▮▮▮▮▮▮ ", "═", "╝"));
    for row in [3, 21] {
        assert!(rows[row].starts_with('║'), "row {}: {}", row + 1, rows[row]);
        assert!(rows[row].ends_with('║'), "row {}: {}", row + 1, rows[row]);
    }
}

#[test]
fn ac_1_every_cell_has_the_scifi_background() {
    let tui = start("", Library::default());
    let buffer = tui.buffer();
    for row in 1..=24 {
        for column in 1..=80 {
            let bg = cell(buffer, column, row).bg;
            assert_eq!(bg, BACKGROUND, "column {column} of row {row}");
        }
    }
}

#[test]
fn ac_1_panel_titles_are_bold_and_cyan() {
    let tui = start("", Library::default());
    let buffer = tui.buffer();
    assert_colored(buffer, 3, 2, "Podcasts", CYAN);
    assert_bold(buffer, 3, 2, "Podcasts");
    assert_colored(buffer, 3, 21, "Player", CYAN);
    assert_bold(buffer, 3, 21, "Player");
}

/// FR-2: the border lines are cyan too.
#[test]
fn fr_2_border_lines_are_cyan() {
    let tui = start("", Library::default());
    let buffer = tui.buffer();
    for (column, row) in [
        (1, 2),
        (2, 2),
        (80, 2),
        (1, 3),
        (80, 3),
        (1, 20),
        (40, 20),
        (80, 20),
    ] {
        let cell = cell(buffer, column, row);
        assert_eq!(
            cell.fg,
            CYAN,
            "{:?} at column {column} of row {row}",
            cell.symbol()
        );
    }
}

/// FR-1: text without another color is RGB(200, 211, 245).
#[test]
fn fr_1_plain_text_has_the_scifi_text_color() {
    let tui = start("", Library::default());
    let buffer = tui.buffer();
    assert_eq!(tui.row(3), format!("║ No podcasts yet{}║", " ".repeat(62)));
    assert_colored(buffer, 3, 3, "No podcasts yet", TEXT);
    assert_colored(buffer, 3, 22, "Nothing is playing", TEXT);
    assert_colored(buffer, 2, 24, "? Help  q Quit", TEXT);
    // The title of a tab that is not selected.
    assert_colored(buffer, 17, 1, "My Lists", TEXT);
}

// AC-2

#[test]
fn ac_2_row_1_ends_with_the_banner() {
    let tui = start("", Library::default());
    assert_eq!(tui.row(1), tab_bar_with_banner(TABS));
    assert_colored(tui.buffer(), 73, 1, BANNER, MAGENTA);
    // The last column stays empty.
    assert_eq!(cell(tui.buffer(), 80, 1).symbol(), " ");
}

#[test]
fn ac_2_tab_numbers_are_magenta() {
    let tui = start("", Library::default());
    let buffer = tui.buffer();
    assert_colored(buffer, 2, 1, "1", MAGENTA);
    // FR-3: the other tab numbers too.
    let mut numbers = Vec::new();
    for column in 1..=72 {
        let cell = cell(buffer, column, 1);
        if matches!(cell.symbol(), "1" | "2" | "3" | "4" | "5") {
            assert_eq!(cell.fg, MAGENTA, "{} at column {column}", cell.symbol());
            numbers.push(cell.symbol().to_owned());
        }
    }
    assert_eq!(numbers, ["1", "2", "3", "4", "5"]);
}

// AC-3

#[test]
fn ac_3_japanese_tab_bar_leaves_room_for_the_banner() {
    // about-tab AC-12: with the fifth tab, the Japanese tabs end at column 76, so the banner does
    // not fit any more (FR-6).
    assert_eq!(cells(TABS_JA), 76);
    let tui = start("language = \"ja\"", Library::default());
    assert_eq!(tui.row(1), TABS_JA);
}

// AC-4

#[test]
fn ac_4_help_dialog_has_double_lines_and_a_cyan_title() {
    let mut tui = start("theme = \"scifi\"", Library::default());
    tui.send(key('?'));
    // The 50x23 dialog is at columns 16 to 65 of rows 1 to 23 (episode-description FR-20).
    let inside = |row: usize| {
        tui.rows()[row - 1]
            .chars()
            .skip(15)
            .take(50)
            .collect::<String>()
    };
    assert_eq!(inside(1), format!("╔ Help {}╗", "═".repeat(42)));
    assert_eq!(inside(23), format!("╚{}╝", "═".repeat(48)));
    for row in 2..=22 {
        let text = inside(row);
        assert!(
            text.starts_with('║') && text.ends_with('║'),
            "row {row}: {text}"
        );
    }
    assert_colored(tui.buffer(), 18, 1, "Help", CYAN);
    assert_bold(tui.buffer(), 18, 1, "Help");
    assert_eq!(cell(tui.buffer(), 16, 1).fg, CYAN);
}

/// FR-2: input dialogs have double lines too.
#[test]
fn fr_2_input_dialog_has_double_lines() {
    let mut tui = start("", Library::default());
    tui.send(key('a'));
    // The 60x4 dialog is at columns 11 to 70 of rows 11 to 14.
    let inside = |row: usize| {
        tui.rows()[row - 1]
            .chars()
            .skip(10)
            .take(60)
            .collect::<String>()
    };
    assert_eq!(inside(11), format!("╔ Add podcast {}╗", "═".repeat(45)));
    assert_eq!(inside(14), format!("╚{}╝", "═".repeat(58)));
    assert_colored(tui.buffer(), 13, 11, "Add podcast", CYAN);
}

// AC-5

fn two_podcasts() -> Library {
    Library {
        podcasts: vec![
            podcast(ALPHA, "Alpha", vec![episode("E1", "2026-12-01")]),
            podcast(BETA, "Beta", vec![episode("B1", "2026-12-01")]),
        ],
        ..Library::default()
    }
}

#[test]
fn ac_5_selected_row_is_reversed() {
    let mut tui = start("", two_podcasts());
    assert_eq!(tui.row(3), list_row("Alpha", "1").replace('│', "║"));
    assert_eq!(tui.selected_rows(), [3]);
    tui.send(key('j'));
    assert_eq!(tui.selected_rows(), [4]);
}

/// FR-4: the selected tab stays in reversed video, and only that one.
#[test]
fn fr_4_selected_tab_is_reversed() {
    let mut tui = start("", Library::default());
    let reversed = |tui: &Tui| -> Vec<u16> {
        let buffer = tui.buffer();
        (1..=80)
            .filter(|&column| {
                cell(buffer, column, 1)
                    .modifier
                    .contains(Modifier::REVERSED)
            })
            .collect()
    };
    assert_eq!(reversed(&tui), (1..=12).collect::<Vec<_>>());
    tui.send(key('2'));
    assert_eq!(reversed(&tui), (14..=25).collect::<Vec<_>>());
}

// AC-6

#[test]
fn ac_6_dark_theme_looks_as_before() {
    let tui = Tui::themed(80, 24, with_theme(Theme::Dark), Library::default());
    assert_eq!(tui.rows(), fixture(MAIN));
    assert!(
        tui.buffer()
            .content
            .iter()
            .all(|cell| cell.bg == Color::Reset)
    );
}

#[test]
fn ac_6_light_theme_looks_as_before() {
    let tui = Tui::themed(80, 24, with_theme(Theme::Light), Library::default());
    assert_eq!(tui.rows(), fixture(MAIN));
    assert!(
        tui.buffer()
            .content
            .iter()
            .all(|cell| cell.bg == Color::Reset)
    );
}

// AC-7

/// The IDs and URLs of the downloads that `actions` start.
fn downloads(actions: &[Action]) -> Vec<(u64, String)> {
    let downloads = actions.iter().filter_map(|action| match action {
        Action::Download { id, url } => Some((*id, url.clone())),
        _ => None,
    });
    downloads.collect()
}

/// Checks that `actions` start exactly the download of the episode `id`, and returns its ID.
#[track_caller]
fn started(actions: &[Action], id: &str) -> u64 {
    let downloads = downloads(actions);
    assert_eq!(downloads.len(), 1, "{actions:?}");
    assert_eq!(downloads[0].1, format!("https://audio.example/{id}.mp3"));
    downloads[0].0
}

fn failed(id: u64, error: DownloadError) -> Event {
    let time = TIME.parse().unwrap();
    Event::DownloadFinished {
        id,
        time,
        result: Err(error),
    }
}

#[test]
fn ac_7_error_message_is_red() {
    let library = Library {
        podcasts: vec![podcast(ALPHA, "Alpha", vec![episode("E1", "2026-12-05")])],
        ..Library::default()
    };
    let mut tui = start("", library);
    tui.send(ENTER);
    let id = started(&tui.send(key('d')), "E1");
    tui.send(failed(id, DownloadError::Status(404)));
    let message = "Cannot download E1: HTTP 404";
    assert_eq!(tui.row(24), format!(" {message}"));
    assert_colored(tui.buffer(), 2, 24, message, RED);
}

/// FR-7: a message that is no error keeps the text color.
#[test]
fn fr_7_other_messages_are_not_red() {
    let tui = after_update_check(OFF);
    assert_colored(tui.buffer(), 2, 24, "New episodes: 1", TEXT);
}

// AC-8

/// No check starts by itself.
const OFF: &str = "[update]\non_startup = false\ninterval_minutes = 0";

/// The podcast at `url` with the episodes `ids`, the newest first.
fn feed(url: &str, title: &str, ids: &[&str]) -> Podcast {
    let episode = |id: &&str| episode(id, &format!("2026-12-0{}", &id[1..]));
    podcast(url, title, ids.iter().map(episode).collect())
}

/// The app after `feed-update-check` AC-1: `r` has found `E2` in `Alpha`.
fn after_update_check(config: &str) -> Tui {
    let library = Library {
        podcasts: vec![feed(ALPHA, "Alpha", &["E1"]), feed(BETA, "Beta", &["B1"])],
        ..Library::default()
    };
    let mut tui = start(config, library);
    let checks: Vec<(u64, String)> = tui
        .send(key('r'))
        .into_iter()
        .filter_map(|action| match action {
            Action::CheckFeed { id, url } => Some((id, url)),
            _ => None,
        })
        .collect();
    assert_eq!(checks.len(), 2, "{checks:?}");
    for (id, url) in checks {
        let result = match url.as_str() {
            ALPHA => feed(ALPHA, "Alpha", &["E2", "E1"]),
            _ => feed(BETA, "Beta", &["B1"]),
        };
        tui.send(Event::FeedChecked {
            id,
            result: Ok(result),
        });
    }
    assert_eq!(tui.row(24), " New episodes: 1");
    tui
}

#[test]
fn ac_8_podcast_with_new_episodes_has_a_full_circle() {
    for theme in ["scifi", "dark", "light"] {
        let tui = after_update_check(&format!("theme = \"{theme}\"\n{OFF}"));
        let row = tui.row(3);
        assert_eq!(row.chars().nth(2), Some('●'), "{theme}: {row}");
        assert_eq!(row.chars().skip(4).take(5).collect::<String>(), "Alpha");
        let expected = marked_row('●', "Alpha", "2");
        let expected = match theme {
            "scifi" => expected.replace('│', "║"),
            _ => expected,
        };
        assert_eq!(row, expected, "{theme}");
    }
}

/// FR-8: the new episode itself has the marker too.
#[test]
fn fr_8_new_episode_has_a_full_circle() {
    let mut tui = after_update_check(&format!("theme = \"dark\"\n{OFF}"));
    tui.send(ENTER);
    assert_eq!(tui.row(3), marked_row('●', "E2", "2026-12-02"));
    assert_eq!(tui.row(4), list_row("E1", "2026-12-01"));
}

// AC-9

fn downloaded_track() -> Library {
    Library {
        tracks: vec![Track {
            id: "t1".to_owned(),
            title: "T1".to_owned(),
            state: ItemState {
                file: Some("t1.m4a".to_owned()),
                size: Some(3_000_000),
                downloaded_at: Some("2026-12-19T10:00:00Z".parse().unwrap()),
                ..ItemState::default()
            },
        }],
        ..Library::default()
    }
}

#[test]
fn ac_9_track_has_a_note_and_a_check_mark() {
    let mut tui = Tui::themed(80, 24, with_theme(Theme::Dark), downloaded_track());
    tui.send(key('3'));
    let row = tui.row(3);
    assert_eq!(row, track_row("T1", "✓ downloaded"));
    assert_eq!(row.chars().nth(2), Some('♪'));
    // `✓ downloaded` ends at column 78.
    assert_eq!(
        row.chars().skip(66).take(12).collect::<String>(),
        "✓ downloaded"
    );
    tui.send(key('4'));
    assert_eq!(tui.row(3), track_row("T1", "✓ 3 MB"));
}

#[test]
fn ac_9_icons_are_the_same_in_the_scifi_theme() {
    let mut tui = start("", downloaded_track());
    tui.send(key('3'));
    assert_eq!(
        tui.row(3),
        track_row("T1", "✓ downloaded").replace('│', "║")
    );
    tui.send(key('4'));
    assert_eq!(tui.row(3), track_row("T1", "✓ 3 MB").replace('│', "║"));
}

/// FR-9: a track in a my list has the marker too.
#[test]
fn fr_9_track_in_a_list_has_a_note() {
    let mut library = downloaded_track();
    library.lists.push(poc::List {
        name: "Mix".to_owned(),
        items: vec![poc::ItemKey::Track {
            track: "t1".to_owned(),
        }],
    });
    let mut tui = Tui::themed(80, 24, with_theme(Theme::Dark), library);
    tui.send(key('2'));
    tui.send(ENTER);
    assert_eq!(tui.row(3), track_row("T1", "✓ downloaded"));
}

// AC-10

/// `E1` to `E4`, all published on 2026-12-05, with `E4` downloaded.
fn four_episodes() -> Library {
    let mut episodes: Vec<_> = (1..=4)
        .map(|n| episode(&format!("E{n}"), "2026-12-05"))
        .collect();
    episodes[3].state = ItemState {
        file: Some("e4.mp3".to_owned()),
        size: Some(1_200_000),
        downloaded_at: Some("2026-12-19T10:00:00Z".parse().unwrap()),
        ..ItemState::default()
    };
    Library {
        podcasts: vec![podcast(ALPHA, "Alpha", episodes)],
        ..Library::default()
    }
}

/// Makes `E1` queued, `E2` 45 % downloaded and `E3` failed, with one download at a time.
fn download_states(config: &str) -> Tui {
    let mut tui = start(
        &format!("{config}\n[download]\nparallel = 1"),
        four_episodes(),
    );
    tui.send(ENTER);
    let e3 = started(&tui.type_text("jjd"), "E3");
    assert_eq!(downloads(&tui.type_text("kd")), []);
    let e2 = started(&tui.send(failed(e3, DownloadError::Status(500))), "E2");
    tui.send(Event::DownloadProgress {
        id: e2,
        received: 450,
        total: Some(1000),
    });
    assert_eq!(downloads(&tui.type_text("kd")), []);
    tui
}

#[test]
fn ac_10_download_states_have_icons() {
    let tui = download_states("theme = \"dark\"");
    assert_eq!(tui.row(3), list_row("E1", "○ queued  2026-12-05"));
    assert_eq!(tui.row(4), list_row("E2", "↓ 45%  2026-12-05"));
    assert_eq!(tui.row(5), list_row("E3", "✗ failed  2026-12-05"));
    assert_eq!(tui.row(6), list_row("E4", "✓ downloaded  2026-12-05"));
}

#[test]
fn ac_10_icons_are_the_same_in_the_scifi_theme() {
    let tui = download_states("theme = \"scifi\"");
    let row = |title: &str, right: &str| list_row(title, right).replace('│', "║");
    assert_eq!(tui.row(3), row("E1", "○ queued  2026-12-05"));
    assert_eq!(tui.row(4), row("E2", "↓ 45%  2026-12-05"));
    assert_eq!(tui.row(5), row("E3", "✗ failed  2026-12-05"));
    assert_eq!(tui.row(6), row("E4", "✓ downloaded  2026-12-05"));
}

/// FR-10: a download of unknown size shows its megabytes after `↓`, and an item without a state
/// shows no icon.
#[test]
fn fr_10_download_of_unknown_size_and_item_without_state() {
    let mut tui = Tui::themed(80, 24, with_theme(Theme::Dark), four_episodes());
    tui.send(ENTER);
    assert_eq!(tui.row(3), list_row("E1", "2026-12-05"));
    let e1 = started(&tui.send(key('d')), "E1");
    tui.send(Event::DownloadProgress {
        id: e1,
        received: 2_500_000,
        total: None,
    });
    assert_eq!(tui.row(3), list_row("E1", "↓ 2 MB  2026-12-05"));
    assert_eq!(tui.row(4), list_row("E2", "2026-12-05"));
}

/// FR-10: a played file shows `✓ played`; the Downloads tab shows its size.
#[test]
fn fr_10_played_file_has_a_check_mark() {
    let mut library = four_episodes();
    library.podcasts[0].episodes[3].state.played_at = Some(TIME.parse().unwrap());
    let mut tui = Tui::themed(80, 24, with_theme(Theme::Dark), library);
    tui.send(ENTER);
    assert_eq!(tui.row(6), list_row("E4", "✓ played  2026-12-05"));
    tui.send(key('4'));
    assert_eq!(tui.row(3), list_row("E4", "✓ 2 MB"));
}

/// FR-10: the states are translated, the icons stay.
#[test]
fn fr_10_icons_are_the_same_in_every_language() {
    for (language, queued, failed, downloaded) in [
        ("ja", "○ 待機中", "✗ 失敗", "✓ 保存済み"),
        ("zh-CN", "○ 排队中", "✗ 失败", "✓ 已下载"),
    ] {
        let tui = download_states(&format!("theme = \"dark\"\nlanguage = \"{language}\""));
        let row = |title: &str, state: &str| list_row(title, &format!("{state}  2026-12-05"));
        assert_eq!(tui.row(3), row("E1", queued), "{language}");
        assert_eq!(tui.row(4), row("E2", "↓ 45%"), "{language}");
        assert_eq!(tui.row(5), row("E3", failed), "{language}");
        assert_eq!(tui.row(6), row("E4", downloaded), "{language}");
    }
}

// FR-5

#[test]
fn fr_5_played_part_of_the_bar_is_magenta() {
    let mut tui = start("", four_episodes());
    tui.send(ENTER);
    let actions = tui.type_text("jjj");
    assert_eq!(actions, []);
    let actions = tui.send(ENTER);
    let id = actions
        .iter()
        .find_map(|action| match action {
            Action::Playback(PlaybackCommand::Play { id, .. }) => Some(*id),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no `Play`: {actions:?}"));
    tui.send(Event::Playback(PlaybackEvent::Progress {
        id,
        seeks: 0,
        position: 754,
        length: Some(2700),
    }));
    let buffer = tui.buffer();
    let played: Vec<u16> = (1..=80)
        .filter(|&column| cell(buffer, column, 22).symbol() == "━")
        .collect();
    assert_eq!(played.len(), 5, "{}", tui.row(22));
    for column in played {
        assert_eq!(cell(buffer, column, 22).fg, MAGENTA, "column {column}");
    }
}

// AC-11

#[test]
fn ac_11_unknown_theme_lists_the_three_themes() {
    let dir = TempDir::new("ac_11");
    let path = dir.write_config(b"# colors\ntheme = \"blue\"\n");
    assert_eq!(
        stderr(&mut dir.poc(), 1),
        format!(
            "poc: {path}:2: unknown variant `blue`, expected one of `scifi`, `dark`, `light`\n"
        )
    );
}

/// Settings: `scifi` is accepted, and the default.
#[test]
fn settings_scifi_is_the_default_theme() {
    assert_eq!(Config::parse("").unwrap().theme, Theme::Scifi);
    assert_eq!(
        Config::parse("theme = \"scifi\"").unwrap().theme,
        Theme::Scifi
    );
    assert_eq!(Config::default().theme, Theme::Scifi);
}

/// FR-1: a dialog that covers the first half of a full-width character leaves the background on
/// the cell of its second half, at even and odd widths. In row 3, the right border of Help covers
/// one at both widths.
#[test]
fn fr_1_dialog_over_full_width_text_keeps_the_background() {
    let title = "全角のとても長いポッドキャストのタイトルです全角のとても長いポッドキャストの";
    for width in [80, 81] {
        let library = Library {
            podcasts: vec![podcast(ALPHA, title, vec![episode("E1", "2026-12-01")])],
            ..Library::default()
        };
        let mut tui = Tui::themed(width, 24, Config::default(), library);
        tui.send(key('?'));
        let buffer = tui.buffer();
        for row in 1..=24 {
            for column in 1..=width {
                // The terminal draws the second half of a full-width character with its first.
                if column > 1 && cells(cell(buffer, column - 1, row).symbol()) > 1 {
                    continue;
                }
                let cell = cell(buffer, column, row);
                assert_eq!(
                    cell.bg, BACKGROUND,
                    "column {column} of row {row} at {width}"
                );
                assert_ne!(
                    cell.fg,
                    Color::Reset,
                    "column {column} of row {row} at {width}"
                );
            }
        }
    }
}
