//! Acceptance tests of `specs/easy-controls/requirement.md`.

mod common;

use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::process::{Command, ExitStatus};

use chrono::{DateTime, Utc};
use common::{
    ENTER, HELP, MAIN, SHIFT_TAB, TempDir, Tui, assert_dialog, cells, columns, episode, fixture,
    key, list_row, mouse, panel_row, panel_top, podcast, press, wheel_down, wheel_up,
};
use poc::{
    Action, Config, DownloadedFile, Event, ItemKey, ItemState, Library, List, PlaybackCommand,
    Podcast, Track,
};
use ratatui::crossterm::event::{KeyCode, MouseButton, MouseEventKind};
use ratatui::style::Modifier;
use rustix::fs::OFlags;
use rustix::process::{Pid, Signal, kill_process};
use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};
use rustix::termios::{Winsize, tcsetwinsize};

const ALPHA: &str = "https://a.example/feed";
const BETA: &str = "https://b.example/feed";

const NO_HINTS: &str = " ? Help  q Quit";
/// The hints of every tab without items but the Downloads tab.
const EMPTY_HINTS: &str = " ? Help  q Quit  a Add";
const PODCAST_HINTS: &str =
    " ? Help  q Quit  Enter Open or play  a Add  x Remove  r Check for updates";
const EPISODE_HINTS: &str = " ? Help  q Quit  Enter Open or play  d Download  p Add to a list";
const LIST_HINTS: &str = " ? Help  q Quit  Enter Open or play  a Add  e Rename list  x Remove";
const OPEN_LIST_HINTS: &str =
    " ? Help  q Quit  Enter Open or play  J/K Move item down/up  x Remove";
/// `x Remove` does not fit after these (FR-3).
const TRACK_HINTS: &str = " ? Help  q Quit  Enter Open or play  d Download  p Add to a list  a Add";
const DOWNLOAD_HINTS: &str = " ? Help  q Quit  Enter Open or play  x Remove";

const JA: &str = "language = \"ja\"";
const ZH_CN: &str = "language = \"zh-CN\"";

/// `Alpha` with `E1` to `E3` and `Beta` with `B1`, no episode has a date.
fn two() -> Library {
    let episodes = |ids: &[&str]| ids.iter().map(|id| episode(id, "")).collect();
    Library {
        podcasts: vec![
            podcast(ALPHA, "Alpha", episodes(&["E1", "E2", "E3"])),
            podcast(BETA, "Beta", episodes(&["B1"])),
        ],
        ..Library::default()
    }
}

/// `Alpha` with the episodes `E1` to `E<count>`, without dates.
fn alpha(count: usize) -> Podcast {
    let episodes = (1..=count).map(|n| episode(&format!("E{n}"), ""));
    podcast(ALPHA, "Alpha", episodes.collect())
}

fn with_podcasts(podcasts: Vec<Podcast>) -> Library {
    Library {
        podcasts,
        ..Library::default()
    }
}

fn key_of(id: &str) -> ItemKey {
    ItemKey::Episode {
        podcast: ALPHA.to_owned(),
        id: id.to_owned(),
    }
}

fn list(name: &str, ids: &[String]) -> List {
    List {
        name: name.to_owned(),
        items: ids.iter().map(|id| key_of(id)).collect(),
    }
}

fn track(n: usize) -> Track {
    Track {
        id: format!("t{n}"),
        title: format!("T{n}"),
        state: ItemState::default(),
    }
}

/// `E<n>` downloaded as `e<n>.mp3` on a day of December 2026, a later `n` later.
fn downloaded(n: usize) -> ItemState {
    let time = format!("2026-12-01T10:{:02}:00Z", n % 60);
    ItemState {
        file: Some(format!("e{n}.mp3")),
        size: Some(1_000_000),
        downloaded_at: Some(time.parse().unwrap()),
        ..ItemState::default()
    }
}

fn time() -> DateTime<Utc> {
    "2026-12-20T10:00:00Z".parse().unwrap()
}

fn start(library: Library) -> Tui {
    Tui::with_library(library)
}

fn start_with(config: &str, library: Library) -> Tui {
    Tui::new(80, 24, Config::parse(config).unwrap(), library)
}

/// Starts with `library` and presses the key of each character of `keys`; `\n` is `Enter`.
fn after(library: Library, keys: &str) -> Tui {
    let mut tui = start(library);
    send_keys(&mut tui, keys);
    tui
}

fn send_keys(tui: &mut Tui, keys: &str) {
    for c in keys.chars() {
        tui.send(if c == '\n' { ENTER } else { key(c) });
    }
}

/// The only selected list row, which must be in the content panel.
#[track_caller]
fn selected_row(tui: &Tui) -> String {
    let [row] = tui.selected_rows()[..] else {
        panic!("not one selected row: {:?}", tui.selected_rows());
    };
    tui.row(usize::from(row))
}

/// The number of list rows that the content panel shows from row 3 on.
fn visible_rows(tui: &Tui) -> usize {
    let empty = panel_row("", 80);
    (3..)
        .take_while(|&row| {
            let row = tui.row(row);
            row.starts_with('│') && row != empty
        })
        .count()
}

/// The text in reversed video of each row below row 1, with the row number.
fn reversed(tui: &Tui) -> Vec<(u16, String)> {
    let buffer = tui.buffer();
    (1..buffer.area.height)
        .filter_map(|y| {
            let text: String = (0..buffer.area.width)
                .filter(|&x| buffer[(x, y)].modifier.contains(Modifier::REVERSED))
                .map(|x| buffer[(x, y)].symbol())
                .collect();
            (!text.is_empty()).then_some((y + 1, text))
        })
        .collect()
}

/// The text of the screen and the text in reversed video, which shows what is selected.
fn snapshot(tui: &Tui) -> (Vec<String>, Vec<(u16, String)>) {
    (tui.rows(), reversed(tui))
}

/// Checks that `event` changes neither the screen nor anything else that the app reports.
#[track_caller]
fn assert_ignored(tui: &mut Tui, event: Event) {
    let before = snapshot(tui);
    let name = format!("{event:?}");
    assert_eq!(tui.send(event), [], "{name}");
    assert_eq!(snapshot(tui), before, "{name}");
}

/// Checks that a left click on the cell changes nothing.
#[track_caller]
fn assert_click_ignored(tui: &mut Tui, column: u16, row: u16) {
    let before = snapshot(tui);
    assert_eq!(tui.click(column, row), [], "column {column} of row {row}");
    assert_eq!(snapshot(tui), before, "column {column} of row {row}");
}

// Key hints

#[test]
fn ac_1_start_screen_equals_fixture() {
    let tui = start(Library::default());
    assert_eq!(tui.rows(), fixture(MAIN));
    assert_eq!(
        tui.row(5),
        panel_row("Press a to add a podcast feed URL.", 80)
    );
    assert_eq!(cells(&tui.row(5)), 80);
    assert_eq!(tui.row(24), EMPTY_HINTS);
}

#[test]
fn ac_2_help_equals_fixture() {
    let mut tui = start(Library::default());
    tui.send(key('?'));
    assert_eq!(tui.rows(), fixture(HELP));
}

#[test]
fn ac_3_podcasts_tab_shows_its_hints() {
    assert_eq!(start(two()).row(24), PODCAST_HINTS);
}

#[test]
fn ac_4_esc_hint_of_the_episode_list_does_not_fit() {
    let tui = after(two(), "\n");
    assert_eq!(tui.row(2), panel_top("Alpha", 80));
    assert_eq!(tui.row(24), EPISODE_HINTS);
}

#[test]
fn ac_5_open_list_shows_its_hints() {
    let library = Library {
        lists: vec![list("Morning", &["E1".to_owned()])],
        ..two()
    };
    let tui = after(library, "2\n");
    assert_eq!(tui.row(3), list_row("E1", ""));
    assert_eq!(tui.row(24), OPEN_LIST_HINTS);
}

#[test]
fn ac_5_downloads_tab_shows_its_hints() {
    let mut library = two();
    library.podcasts[0].episodes[0].state = downloaded(1);
    let tui = after(library, "4");
    assert_eq!(tui.row(2), panel_top("Downloads", 80));
    assert_eq!(tui.row(24), DOWNLOAD_HINTS);
}

#[test]
fn ac_6_japanese_hints_without_podcasts() {
    let tui = start_with(JA, Library::default());
    assert_eq!(tui.row(24), " ? ヘルプ  q 終了  a 追加");
}

#[test]
fn ac_7_dialog_keeps_the_hints_of_the_view_behind_it() {
    let mut tui = start(two());
    tui.send(key('x'));
    let margin = " ".repeat(9);
    let top = panel_top("Remove podcast", 60);
    assert_eq!(tui.row(11), format!("│{margin}{top}{margin}│"));
    assert_eq!(tui.row(24), PODCAST_HINTS);
}

#[test]
fn ac_7_message_replaces_the_hints() {
    let mut tui = after(two(), "\n");
    let actions = tui.send(key('d'));
    let [Action::Download { id, .. }] = actions[..] else {
        panic!("not one download: {actions:?}");
    };
    tui.send(Event::DownloadFinished {
        id,
        time: time(),
        result: Ok(DownloadedFile {
            name: "e1.mp3".to_owned(),
            size: 5,
        }),
    });
    assert_eq!(tui.row(24), " Downloaded: E1");
    // C-14: until the next key.
    tui.send(key('j'));
    assert_eq!(tui.row(24), EPISODE_HINTS);
}

#[test]
fn fr_2_hints_of_every_view() {
    let lists = vec![list("Morning", &["E1".to_owned()]), list("Empty", &[])];
    let full = Library {
        lists,
        tracks: vec![track(1)],
        ..two()
    };
    for (library, keys, hints) in [
        (Library::default(), "", EMPTY_HINTS),
        (Library::default(), "2", EMPTY_HINTS),
        (Library::default(), "3", EMPTY_HINTS),
        (Library::default(), "4", NO_HINTS),
        (full.clone(), "", PODCAST_HINTS),
        (full.clone(), "\n", EPISODE_HINTS),
        (full.clone(), "2", LIST_HINTS),
        (full.clone(), "2\n", OPEN_LIST_HINTS),
        // An empty open list is still an open list.
        (full.clone(), "2j\n", OPEN_LIST_HINTS),
        (full.clone(), "3", TRACK_HINTS),
        (full.clone(), "4", NO_HINTS),
    ] {
        let tui = after(library, keys);
        assert_eq!(tui.row(24), hints, "{keys:?}");
    }
}

#[test]
fn fr_3_wider_terminal_shows_the_hints_that_fit() {
    let all = format!("{EPISODE_HINTS}  Esc Close or go back");
    assert_eq!(cells(&all), 86);
    for (width, expected) in [(86, EPISODE_HINTS), (87, all.as_str()), (120, all.as_str())] {
        let mut tui = Tui::new(width, 24, Config::default(), two());
        tui.send(ENTER);
        assert_eq!(tui.row(24), expected, "{width}");
    }
}

#[test]
fn fr_3_full_width_hints_are_counted_in_cells() {
    let library = Library {
        tracks: vec![track(1)],
        ..two()
    };
    let mut tui = start_with(JA, library.clone());
    tui.send(key('3'));
    // `  x 削除` would end at cell 83.
    let expected = " ? ヘルプ  q 終了  Enter 開く・再生  d ダウンロード  p リストに追加  a 追加";
    assert_eq!(cells(expected), 75);
    assert_eq!(tui.row(24), expected);

    let mut tui = start_with(ZH_CN, library);
    tui.send(key('3'));
    assert_eq!(
        tui.row(24),
        " ? 帮助  q 退出  Enter 打开或播放  d 下载  p 加入列表  a 添加  x 删除"
    );
}

#[test]
fn fr_3_episode_list_hints_in_japanese_and_chinese() {
    let mut tui = start_with(JA, two());
    tui.send(ENTER);
    assert_eq!(
        tui.row(24),
        " ? ヘルプ  q 終了  Enter 開く・再生  d ダウンロード  p リストに追加"
    );
    // 69 cells, so `Esc` fits.
    let mut tui = start_with(ZH_CN, two());
    tui.send(ENTER);
    assert_eq!(
        tui.row(24),
        " ? 帮助  q 退出  Enter 打开或播放  d 下载  p 加入列表  Esc 关闭或返回"
    );
}

#[test]
fn fr_2_podcast_hints_in_japanese() {
    assert_eq!(
        start_with(JA, two()).row(24),
        " ? ヘルプ  q 終了  Enter 開く・再生  a 追加  x 削除  r 更新を確認"
    );
}

#[test]
fn fr_4_help_and_add_to_list_dialogs_keep_the_hints_behind_them() {
    let mut tui = start(two());
    tui.send(key('?'));
    assert_eq!(tui.row(24), PODCAST_HINTS);

    let library = Library {
        lists: vec![list("Morning", &[])],
        ..two()
    };
    let mut tui = after(library, "\n");
    tui.send(key('p'));
    assert_eq!(
        tui.row(7),
        format!(
            "│{}{}{}│",
            " ".repeat(9),
            panel_top("Add to list", 60),
            " ".repeat(9)
        )
    );
    assert_eq!(tui.row(24), EPISODE_HINTS);

    let mut tui = start(Library::default());
    tui.send(key('a'));
    assert_eq!(tui.row(24), EMPTY_HINTS);
}

// Empty views

#[test]
fn ac_8_empty_tabs_say_what_to_do_first() {
    for (keys, text, guide) in [
        ("2", "No lists yet", "Press a to create a list."),
        ("3", "No tracks yet", "Press a to add a YouTube Music URL."),
        (
            "4",
            "No downloads yet",
            "Press d on an episode or track to download it.",
        ),
    ] {
        let tui = after(Library::default(), keys);
        assert_eq!(tui.row(3), panel_row(text, 80), "{keys}");
        assert_eq!(tui.row(4), panel_row("", 80), "{keys}");
        assert_eq!(tui.row(5), panel_row(guide, 80), "{keys}");
        assert_eq!(tui.row(6), panel_row("", 80), "{keys}");
    }
}

#[test]
fn ac_8_empty_open_list_says_what_to_do() {
    let library = Library {
        lists: vec![list("Morning", &[])],
        ..two()
    };
    let tui = after(library, "2\n");
    assert_eq!(tui.row(2), panel_top("Morning", 80));
    assert_eq!(tui.row(3), panel_row("This list is empty", 80));
    assert_eq!(tui.row(4), panel_row("", 80));
    assert_eq!(
        tui.row(5),
        panel_row("Press p on an episode or track to add it.", 80)
    );
}

#[test]
fn fr_5_downloads_tab_with_podcasts_but_no_downloads_says_what_to_do() {
    let tui = after(two(), "4");
    assert_eq!(
        tui.row(5),
        panel_row("Press d on an episode or track to download it.", 80)
    );
}

#[test]
fn fr_5_views_with_items_have_no_second_line() {
    let library = Library {
        lists: vec![list("Morning", &["E1".to_owned()])],
        tracks: vec![track(1)],
        ..two()
    };
    for keys in ["", "2", "2\n", "3"] {
        let tui = after(library.clone(), keys);
        let rows = tui.rows();
        assert!(
            !rows.iter().any(|row| row.contains("Press ")),
            "{keys:?}: {rows:#?}"
        );
    }
}

#[test]
fn fr_5_second_lines_in_japanese_and_chinese() {
    let library = Library {
        lists: vec![list("Morning", &[])],
        ..Library::default()
    };
    for (config, texts) in [
        (
            JA,
            [
                "a キーでポッドキャストのフィードURLを追加します。",
                "a キーでリストを作成します。",
                "a キーで YouTube Music の URL を追加します。",
                "エピソードや曲で d キーを押すとダウンロードします。",
                "エピソードや曲で p キーを押すと追加します。",
            ],
        ),
        (
            ZH_CN,
            [
                "按 a 添加播客订阅地址。",
                "按 a 创建列表。",
                "按 a 添加 YouTube Music 链接。",
                "在单集或曲目上按 d 下载。",
                "在单集或曲目上按 p 加入。",
            ],
        ),
    ] {
        // The open list needs a list, so the My Lists tab is checked without lists.
        for (keys, text) in ["1", "3", "4", "2\n"].into_iter().zip([0, 2, 3, 4]) {
            let mut tui = start_with(config, library.clone());
            send_keys(&mut tui, keys);
            assert_eq!(tui.row(5), panel_row(texts[text], 80), "{config} {keys:?}");
        }
        let mut tui = start_with(config, Library::default());
        tui.send(key('2'));
        assert_eq!(tui.row(5), panel_row(texts[1], 80), "{config}");
    }
}

// Page keys

/// The episode list of `Alpha` with 40 episodes, with `E1` selected.
fn forty_episodes() -> Tui {
    after(with_podcasts(vec![alpha(40)]), "\n")
}

#[track_caller]
fn assert_selected_episode(tui: &Tui, n: usize) {
    assert_eq!(selected_row(tui), list_row(&format!("E{n}"), ""));
}

#[test]
fn ac_9_page_down_and_up_move_by_the_visible_rows() {
    let mut tui = forty_episodes();
    assert_selected_episode(&tui, 1);
    let n = visible_rows(&tui);
    assert!((2..40).contains(&n), "{n}");

    tui.send(press(KeyCode::PageDown));
    assert_selected_episode(&tui, 1 + n);
    tui.send(press(KeyCode::PageDown));
    tui.send(press(KeyCode::PageDown));
    assert_selected_episode(&tui, 40);
    tui.send(press(KeyCode::PageUp));
    assert_selected_episode(&tui, 40 - n);
}

#[test]
fn ac_10_end_and_home_select_the_last_and_the_first_episode() {
    let mut tui = forty_episodes();
    tui.send(press(KeyCode::End));
    assert_selected_episode(&tui, 40);
    tui.send(press(KeyCode::Home));
    assert_selected_episode(&tui, 1);
    assert_eq!(tui.selected_rows(), [3]);
}

/// C-5: the view follows the selection, and the selection stops at both ends.
#[test]
fn fr_6_page_keys_move_the_view_and_stop_at_the_ends() {
    let mut tui = forty_episodes();
    let n = visible_rows(&tui);
    let first = tui.rows();
    let last_row = u16::try_from(2 + n).unwrap();

    assert_ignored(&mut tui, press(KeyCode::PageUp));
    assert_ignored(&mut tui, press(KeyCode::Home));
    tui.send(press(KeyCode::PageDown));
    assert_eq!(tui.selected_rows(), [last_row]);
    // The view has moved by one row.
    assert_eq!(tui.row(3), first[3]);

    tui.send(press(KeyCode::End));
    assert_eq!(tui.selected_rows(), [last_row]);
    assert_eq!(tui.row(3), list_row(&format!("E{}", 41 - n), ""));
    assert_ignored(&mut tui, press(KeyCode::PageDown));
    assert_ignored(&mut tui, press(KeyCode::End));

    tui.send(press(KeyCode::Home));
    assert_eq!(tui.rows(), first);
}

/// Checks the page keys in a list of 40 items whose first item is selected, from its screen alone.
#[track_caller]
fn assert_pages(tui: &mut Tui, name: &str) {
    let n = visible_rows(tui);
    assert!((2..40).contains(&n), "{name}: {n}");
    let first = tui.rows();
    assert_eq!(tui.selected_rows(), [3], "{name}");
    let last_row = u16::try_from(2 + n).unwrap();

    tui.send(press(KeyCode::PageDown));
    assert_eq!(tui.selected_rows(), [last_row], "{name}");
    assert_eq!(tui.row(3), first[3], "{name}");
    tui.send(press(KeyCode::End));
    let end = tui.rows();
    assert_eq!(tui.selected_rows(), [last_row], "{name}");
    tui.send(press(KeyCode::PageDown));
    assert_eq!(tui.rows(), end, "{name}");
    tui.send(press(KeyCode::PageUp));
    assert_eq!(tui.selected_rows(), [3], "{name}");
    tui.send(press(KeyCode::Home));
    assert_eq!(tui.rows(), first, "{name}");
}

#[test]
fn fr_6_fr_7_page_keys_work_in_every_list() {
    let ids: Vec<String> = (1..=40).map(|n| format!("E{n}")).collect();
    let podcasts = (1..=40).map(|n| {
        let url = format!("https://{n}.example/feed");
        podcast(&url, &format!("P{n}"), vec![episode("E1", "")])
    });
    let mut files = alpha(40);
    for (n, episode) in (1..).zip(&mut files.episodes) {
        episode.state = downloaded(n);
    }
    let lists = (1..=40).map(|n| list(&format!("L{n}"), &[])).collect();
    for (name, library, keys) in [
        ("podcasts", with_podcasts(podcasts.collect()), ""),
        ("episodes", with_podcasts(vec![alpha(40)]), "\n"),
        (
            "lists",
            Library {
                lists,
                ..Library::default()
            },
            "2",
        ),
        (
            "open list",
            Library {
                lists: vec![list("Morning", &ids)],
                ..with_podcasts(vec![alpha(40)])
            },
            "2\n",
        ),
        (
            "tracks",
            Library {
                tracks: (1..=40).map(track).collect(),
                ..Library::default()
            },
            "3",
        ),
        ("downloads", with_podcasts(vec![files]), "4"),
    ] {
        let mut tui = after(library, keys);
        assert_pages(&mut tui, name);
    }
}

/// The row of list `L<n>` without items in the `Add to list` dialog: 56 cells.
fn choice_row(n: usize) -> String {
    let name = format!("L{n}");
    format!("  {name}{}0", " ".repeat(56 - 3 - name.len()))
}

/// The selected list in the dialog in rows 7 to 18, as its reversed row shows it.
#[track_caller]
fn selected_choice(tui: &Tui) -> (u16, String) {
    let mut reversed = reversed(tui);
    // The selected episode behind the dialog is in row 3.
    reversed.retain(|&(row, _)| (7..=18).contains(&row));
    let [(row, text)] = &reversed[..] else {
        panic!("not one reversed row: {reversed:?}");
    };
    (*row, text.clone())
}

#[test]
fn fr_6_page_keys_work_in_the_add_to_list_dialog() {
    let lists = (1..=30).map(|n| list(&format!("L{n}"), &[])).collect();
    let library = Library { lists, ..two() };
    let mut tui = after(library, "\np");
    let (top, text) = selected_choice(&tui);
    assert_eq!(text, choice_row(1));
    // The lists that the dialog shows, from the selected first one on.
    let rows = (top..)
        .take_while(|&row| (1..=30).any(|n| columns(&tui, row, 13, 68) == choice_row(n)))
        .count();
    assert!((2..30).contains(&rows), "{rows}");

    tui.send(press(KeyCode::PageUp));
    assert_eq!(selected_choice(&tui), (top, choice_row(1)));
    tui.send(press(KeyCode::PageDown));
    assert_eq!(selected_choice(&tui).1, choice_row(1 + rows));
    tui.send(press(KeyCode::End));
    let bottom = top + u16::try_from(rows).unwrap() - 1;
    assert_eq!(selected_choice(&tui), (bottom, choice_row(30)));
    tui.send(press(KeyCode::PageDown));
    assert_eq!(selected_choice(&tui), (bottom, choice_row(30)));
    tui.send(press(KeyCode::PageUp));
    assert_eq!(selected_choice(&tui).1, choice_row(30 - rows));
    tui.send(press(KeyCode::Home));
    assert_eq!(selected_choice(&tui), (top, choice_row(1)));
    tui.send(press(KeyCode::PageDown));

    let actions = tui.send(ENTER);
    assert_eq!(tui.row(24), format!(" Added to L{}", 1 + rows));
    let [Action::SaveLibrary(saved)] = &actions[..] else {
        panic!("{actions:?}");
    };
    assert_eq!(saved.lists[rows].items, [key_of("E1")]);
}

#[test]
fn fr_8_shift_tab_while_a_dialog_is_open_does_nothing() {
    let mut tui = start(Library::default());
    tui.send(key('?'));
    assert_ignored(&mut tui, SHIFT_TAB);
    assert_eq!(tui.rows(), fixture(HELP));

    let mut tui = start(Library::default());
    tui.send(key('a'));
    tui.send(SHIFT_TAB);
    assert_dialog(&tui, "Add podcast", "", "Enter: OK  Esc: Cancel");
}

#[test]
fn ac_11_shift_tab_selects_the_previous_tab() {
    let mut tui = start(Library::default());
    // about-tab FR-1: the last tab is About.
    tui.send(SHIFT_TAB);
    assert_eq!(tui.row(2), panel_top("About", 80));
    tui.send(SHIFT_TAB);
    assert_eq!(tui.row(2), panel_top("Downloads", 80));
    tui.send(SHIFT_TAB);
    assert_eq!(tui.row(2), panel_top("YouTube Music", 80));
    tui.send(SHIFT_TAB);
    tui.send(SHIFT_TAB);
    assert_eq!(tui.row(2), panel_top("Podcasts", 80));
}

// Mouse

#[test]
fn ac_12_click_on_downloads_selects_the_tab() {
    let mut tui = start(Library::default());
    let column = tui.find(1, "Downloads");
    assert_eq!(tui.click(column, 1), []);
    assert_eq!(tui.row(2), panel_top("Downloads", 80));
    assert_eq!(tui.row(3), panel_row("No downloads yet", 80));
}

#[test]
fn fr_10_click_on_any_cell_of_a_tab_name_selects_it() {
    for name in ["Podcasts", "My Lists", "YouTube Music", "Downloads"] {
        for offset in [0, cells(name) - 1] {
            let mut tui = start(Library::default());
            // From another tab, so that each click changes something.
            tui.send(key(if name == "Downloads" { '3' } else { '4' }));
            let column = tui.find(1, name) + u16::try_from(offset).unwrap();
            assert_eq!(tui.click(column, 1), [], "{name}");
            assert_eq!(tui.row(2), panel_top(name, 80), "{name} at {column}");
        }
    }
}

#[test]
fn fr_14_click_on_row_1_outside_the_tab_names_does_nothing() {
    let mut tui = start(Library::default());
    let divider = tui.find(1, "│");
    assert_click_ignored(&mut tui, divider, 1);
    // about-tab FR-1: the last tab name is About; its label ends one column after the text.
    let end = tui.find(1, "About") + 7;
    assert_click_ignored(&mut tui, end, 1);
    assert_click_ignored(&mut tui, 80, 1);
}

#[test]
fn ac_13_click_selects_and_second_click_opens() {
    let mut tui = start(two());
    assert_eq!(selected_row(&tui), list_row("Alpha", "3"));
    let column = tui.find(4, "Beta");

    assert_eq!(tui.click(column, 4), []);
    assert_eq!(selected_row(&tui), list_row("Beta", "1"));
    assert_eq!(tui.row(2), panel_top("Podcasts", 80));

    assert_eq!(tui.click(column, 4), []);
    assert_eq!(tui.row(2), panel_top("Beta", 80));
    assert_eq!(tui.row(3), list_row("B1", ""));
}

#[test]
fn fr_11_click_on_the_selected_episode_acts_like_enter() {
    let mut by_key = after(two(), "\nj");
    let mut by_mouse = after(two(), "\n");
    let column = by_mouse.find(4, "E2");
    assert_eq!(by_mouse.click(column, 4), []);
    assert_eq!(snapshot(&by_mouse), snapshot(&by_key));

    let expected = by_key.send(ENTER);
    assert!(
        matches!(expected[..], [Action::Download { .. }]),
        "{expected:?}"
    );
    assert_eq!(by_mouse.click(column, 4), expected);
    assert_eq!(snapshot(&by_mouse), snapshot(&by_key));
}

#[test]
fn fr_11_click_selects_in_every_list() {
    let library = Library {
        lists: vec![
            list("Morning", &["E1".to_owned(), "E2".to_owned()]),
            list("Evening", &[]),
        ],
        tracks: vec![track(1), track(2)],
        ..two()
    };
    let mut files = library.clone();
    files.podcasts[0].episodes[0].state = downloaded(1);
    files.podcasts[0].episodes[1].state = downloaded(2);
    for (library, keys, title) in [
        (library.clone(), "2", "Evening"),
        (library.clone(), "2\n", "E2"),
        (library.clone(), "3", "T2"),
        // The newest download first, so `E1` is in row 4.
        (files, "4", "E1"),
    ] {
        let by_key = snapshot(&after(library.clone(), &format!("{keys}j")));
        let mut tui = after(library, keys);
        assert_ne!(snapshot(&tui), by_key, "{keys:?}");
        let column = tui.find(4, title);
        assert_eq!(tui.click(column, 4), [], "{keys:?}");
        assert_eq!(snapshot(&tui), by_key, "{keys:?}");
    }
}

#[test]
fn fr_11_click_on_a_scrolled_list_selects_the_row_that_is_shown() {
    let mut tui = forty_episodes();
    tui.send(press(KeyCode::End));
    let shown = tui.row(3);
    assert_ne!(shown, list_row("E1", ""));
    assert_eq!(tui.click(10, 3), []);
    assert_eq!(tui.selected_rows(), [3]);
    assert_eq!(tui.row(3), shown);
}

#[test]
fn fr_14_clicks_outside_the_list_rows_do_nothing() {
    let mut tui = start(two());
    for (column, row) in [
        // Below the last podcast.
        (10, 5),
        (10, 19),
        // Borders.
        (1, 4),
        (80, 4),
        (10, 2),
        (10, 20),
        (10, 21),
        (10, 23),
        // The player panel without an item, and the status line.
        (10, 22),
        (10, 24),
    ] {
        assert_click_ignored(&mut tui, column, row);
    }
}

#[test]
fn fr_14_click_on_the_text_of_an_empty_tab_does_nothing() {
    let mut tui = start(Library::default());
    assert_click_ignored(&mut tui, 5, 3);
    assert_click_ignored(&mut tui, 5, 5);
}

#[test]
fn fr_14_other_buttons_dragging_and_moving_do_nothing() {
    let mut tui = start(two());
    assert_eq!(tui.click_with(MouseButton::Right, 10, 4), []);
    assert_eq!(tui.click_with(MouseButton::Middle, 10, 4), []);
    assert_eq!(selected_row(&tui), list_row("Alpha", "3"));
    for kind in [
        MouseEventKind::Drag(MouseButton::Left),
        MouseEventKind::Moved,
        MouseEventKind::Up(MouseButton::Left),
        MouseEventKind::ScrollLeft,
        MouseEventKind::ScrollRight,
    ] {
        assert_ignored(&mut tui, mouse(kind, 10, 4));
    }
    // Dragging onto the selected row is no click on it either.
    tui.send(mouse(MouseEventKind::Down(MouseButton::Right), 10, 3));
    assert_ignored(
        &mut tui,
        mouse(MouseEventKind::Drag(MouseButton::Left), 10, 3),
    );
    assert_ignored(
        &mut tui,
        mouse(MouseEventKind::Up(MouseButton::Left), 10, 3),
    );
}

#[test]
fn ac_14_wheel_moves_the_selection_by_one_per_step() {
    let podcasts = ["P1", "P2", "P3"].map(|title| {
        let url = format!("https://{title}.example/feed");
        podcast(&url, title, vec![episode("E1", "")])
    });
    let mut tui = start(with_podcasts(podcasts.to_vec()));
    assert_eq!(selected_row(&tui), list_row("P1", "1"));
    assert_eq!(tui.send(wheel_down(10, 4)), []);
    assert_eq!(tui.send(wheel_down(10, 4)), []);
    assert_eq!(selected_row(&tui), list_row("P3", "1"));
    assert_ignored(&mut tui, wheel_down(10, 4));
    assert_eq!(selected_row(&tui), list_row("P3", "1"));
}

#[test]
fn fr_12_wheel_up_stops_at_the_first_item() {
    let mut tui = forty_episodes();
    assert_ignored(&mut tui, wheel_up(10, 4));
    tui.send(press(KeyCode::End));
    tui.send(wheel_up(10, 4));
    assert_selected_episode(&tui, 39);
    tui.send(wheel_down(10, 4));
    assert_selected_episode(&tui, 40);
}

#[test]
fn fr_12_wheel_moves_the_view_with_the_selection() {
    let mut tui = forty_episodes();
    let n = visible_rows(&tui);
    for _ in 0..n {
        tui.send(wheel_down(10, 4));
    }
    assert_selected_episode(&tui, 1 + n);
    assert_eq!(tui.row(3), list_row("E2", ""));
}

#[test]
fn fr_12_wheel_in_an_empty_view_does_nothing() {
    for keys in ["", "2", "3", "4"] {
        let mut tui = after(Library::default(), keys);
        assert_ignored(&mut tui, wheel_down(10, 4));
        assert_ignored(&mut tui, wheel_up(10, 4));
    }
}

/// Opens `Alpha`, plays the downloaded `E1` and reports 0:00 of `length` seconds.
fn playing(length: Option<u64>) -> Tui {
    let mut library = with_podcasts(vec![alpha(3)]);
    library.podcasts[0].episodes[0].state = downloaded(1);
    let mut tui = after(library, "\n");
    let actions = tui.send(ENTER);
    let [Action::Playback(PlaybackCommand::Play { id, .. })] = actions[..] else {
        panic!("not one `Play`: {actions:?}");
    };
    tui.send(Event::PlaybackProgress {
        id,
        seeks: 0,
        position: 0,
        length,
    });
    tui
}

/// Row 22 while `E1` plays with `bar`, at `times`, at 1.0x and full volume.
fn player_row(bar: &str, times: &str) -> String {
    let right = format!("{bar}  {times}  1.0x  Vol 100%");
    let gap = " ".repeat(76 - cells("▶ E1") - cells(&right));
    panel_row(&format!("▶ E1{gap}{right}"), 80)
}

/// The column of the first cell of the progress bar, which is empty.
#[track_caller]
fn bar_column(tui: &Tui, times: &str) -> u16 {
    assert_eq!(tui.row(22), player_row(&"─".repeat(20), times));
    tui.find(22, &format!("{}  {times}", "─".repeat(20)))
}

#[test]
fn ac_15_click_on_the_progress_bar_seeks() {
    let mut tui = playing(Some(2700));
    let column = bar_column(&tui, "0:00 / 45:00");
    let actions = tui.click(column + 5, 22);
    assert_eq!(actions, [Action::Playback(PlaybackCommand::Seek(675))]);
    let bar = "━".repeat(5) + &"─".repeat(15);
    assert_eq!(tui.row(22), player_row(&bar, "11:15 / 45:00"));
}

#[test]
fn fr_13_first_and_last_cells_of_the_bar() {
    for (cell, seconds) in [(0, 0), (19, 2565)] {
        let mut tui = playing(Some(2700));
        let column = bar_column(&tui, "0:00 / 45:00");
        let actions = tui.click(column + cell, 22);
        assert_eq!(
            actions,
            [Action::Playback(PlaybackCommand::Seek(seconds))],
            "{cell}"
        );
    }
}

#[test]
fn fr_13_seek_is_rounded_down_to_whole_seconds() {
    let mut tui = playing(Some(2701));
    let column = bar_column(&tui, "0:00 / 45:01");
    // 945.35 seconds.
    let actions = tui.click(column + 7, 22);
    assert_eq!(actions, [Action::Playback(PlaybackCommand::Seek(945))]);
}

#[test]
fn fr_13_click_beside_the_bar_does_nothing() {
    let mut tui = playing(Some(2700));
    let column = bar_column(&tui, "0:00 / 45:00");
    assert_click_ignored(&mut tui, column - 1, 22);
    assert_click_ignored(&mut tui, column + 20, 22);
    assert_click_ignored(&mut tui, 3, 22);
}

#[test]
fn fr_13_click_on_the_bar_with_an_unknown_length_does_nothing() {
    let mut tui = playing(None);
    let column = bar_column(&tui, "0:00 / --:--");
    for cell in [0, 5, 19] {
        assert_click_ignored(&mut tui, column + cell, 22);
    }
}

#[test]
fn ac_16_click_on_a_tab_while_help_is_open_does_nothing() {
    let mut tui = start(Library::default());
    tui.send(key('?'));
    let column = tui.find(1, "Downloads");
    assert_click_ignored(&mut tui, column, 1);
    assert_eq!(tui.rows(), fixture(HELP));
}

#[test]
fn fr_14_mouse_does_nothing_while_any_dialog_is_open() {
    let library = Library {
        lists: vec![list("Morning", &[]), list("Evening", &[])],
        ..two()
    };
    for keys in ["?", "a", "x", "\np"] {
        let mut tui = after(library.clone(), keys);
        let downloads = tui.find(1, "Downloads");
        assert_click_ignored(&mut tui, downloads, 1);
        // A list row behind the dialog, and one of the dialog.
        assert_click_ignored(&mut tui, 5, 4);
        assert_click_ignored(&mut tui, 20, 9);
        assert_click_ignored(&mut tui, 20, 8);
        assert_ignored(&mut tui, wheel_down(20, 9));
        assert_ignored(&mut tui, wheel_down(5, 4));
        assert_ignored(&mut tui, wheel_up(5, 4));
    }
}

#[test]
fn fr_14_mouse_does_nothing_while_playing_behind_a_dialog() {
    let mut tui = playing(Some(2700));
    let column = bar_column(&tui, "0:00 / 45:00");
    tui.send(key('?'));
    assert_click_ignored(&mut tui, column + 5, 22);
}

/// C-8: only `q` and `Ctrl+C` work on a small terminal.
#[test]
fn c_8_mouse_does_nothing_on_a_small_terminal() {
    let mut tui = start(two());
    let downloads = tui.find(1, "Downloads");
    tui.resize(79, 24);
    assert_eq!(tui.click(downloads, 1), []);
    assert_eq!(tui.click(10, 4), []);
    assert_eq!(tui.send(wheel_down(10, 4)), []);
    tui.resize(80, 24);
    assert_eq!(tui.row(2), panel_top("Podcasts", 80));
    assert_eq!(selected_row(&tui), list_row("Alpha", "3"));
}

#[test]
fn fr_11_click_works_after_a_resize() {
    let mut tui = start(two());
    tui.resize(100, 30);
    let column = tui.find(4, "Beta");
    tui.click(column, 4);
    let selected = tui.selected_rows();
    assert_eq!(selected, [4]);
    let downloads = tui.find(1, "Downloads");
    tui.click(downloads, 1);
    assert_eq!(tui.row(2), panel_top("Downloads", 100));
}

// The real terminal (FR-9)

const MOUSE_ON: [&str; 2] = ["\x1b[?1000h", "\x1b[?1006h"];
const MOUSE_OFF: [&str; 2] = ["\x1b[?1000l", "\x1b[?1006l"];

/// How the test ends the program once its first screen is drawn.
enum End {
    Key(u8),
    Signal(Signal),
}

/// Runs the built program in a new session on an 80x24 pseudo-terminal, ends it with `end` once
/// the status line of its first screen is drawn, and returns all that it wrote and its status.
fn run_in_pty(name: &str, end: End) -> (String, ExitStatus) {
    let dir = TempDir::new(name);
    let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).unwrap();
    grantpt(&master).unwrap();
    unlockpt(&master).unwrap();
    let size = Winsize {
        ws_row: 24,
        ws_col: 80,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    tcsetwinsize(&master, size).unwrap();
    let path = ptsname(&master, Vec::new()).unwrap();
    let slave = OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(OFlags::NOCTTY.bits() as i32)
        .open(path.to_str().unwrap())
        .unwrap();

    let mut child = {
        let template = dir.poc();
        // A session of its own, so that the terminal of the test run is not the program's.
        let mut command = Command::new("setsid");
        command.arg(template.get_program());
        for (variable, value) in template.get_envs() {
            match value {
                Some(value) => command.env(variable, value),
                None => command.env_remove(variable),
            };
        }
        command
            .stdin(slave.try_clone().unwrap())
            .stdout(slave.try_clone().unwrap())
            .stderr(slave);
        // The command keeps its copies of the terminal until it is dropped here.
        command.spawn().unwrap()
    };

    let mut master = File::from(master);
    let mut output = Vec::new();
    read_until(&mut master, &mut output, Some(b"Quit"));
    match end {
        // Fails when the program has already ended, which the checks then show.
        End::Key(key) => drop(master.write_all(&[key])),
        End::Signal(signal) => kill_process(Pid::from_child(&child), signal).unwrap(),
    }
    read_until(&mut master, &mut output, None);
    let status = child.wait().unwrap();
    (String::from_utf8_lossy(&output).into_owned(), status)
}

/// Reads from `master` into `output` until `output` holds `text`, or up to the end without one.
fn read_until(master: &mut File, output: &mut Vec<u8>, text: Option<&[u8]>) {
    let mut buffer = [0; 4096];
    loop {
        if text.is_some_and(|text| output.windows(text.len()).any(|w| w == text)) {
            return;
        }
        match master.read(&mut buffer) {
            Ok(0) => return,
            Ok(count) => output.extend_from_slice(&buffer[..count]),
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            // Linux reports the end of the other side as EIO.
            Err(_) => return,
        }
    }
}

/// Checks that each mouse mode was turned on and, after the last time, turned off again.
#[track_caller]
fn assert_mouse_on_then_off(output: &str) {
    for (on, off) in MOUSE_ON.into_iter().zip(MOUSE_OFF) {
        let last_on = output.rfind(on);
        let last_on = last_on.unwrap_or_else(|| panic!("{on:?} is missing: {output:?}"));
        let last_off = output.rfind(off);
        let last_off = last_off.unwrap_or_else(|| panic!("{off:?} is missing: {output:?}"));
        assert!(last_on < last_off, "{on:?} after {off:?}: {output:?}");
    }
}

#[test]
fn ac_17_mouse_reporting_is_on_while_poc_runs_and_off_after_q() {
    let (output, status) = run_in_pty("ac_17", End::Key(b'q'));
    assert_eq!(status.code(), Some(0), "{output:?}");
    assert_mouse_on_then_off(&output);
    // On before the first screen is complete, off after the last one.
    let quit = output.find("Quit").unwrap();
    for on in MOUSE_ON {
        assert!(output.find(on).unwrap() < quit, "{on:?}: {output:?}");
    }
    let last_quit = output.rfind("Quit").unwrap();
    for off in MOUSE_OFF {
        assert!(
            output.rfind(off).unwrap() > last_quit,
            "{off:?}: {output:?}"
        );
    }
}

#[test]
fn fr_9_mouse_reporting_is_off_after_sigterm() {
    let (output, status) = run_in_pty("fr_9_term", End::Signal(Signal::TERM));
    assert_eq!(status.code(), Some(143), "{output:?}");
    assert_mouse_on_then_off(&output);
}

#[test]
fn fr_9_mouse_reporting_is_off_after_sigint() {
    let (output, status) = run_in_pty("fr_9_int", End::Signal(Signal::INT));
    assert_eq!(status.code(), Some(130), "{output:?}");
    assert_mouse_on_then_off(&output);
}

#[test]
fn fr_9_mouse_reporting_is_off_after_sighup() {
    let (output, status) = run_in_pty("fr_9_hup", End::Signal(Signal::HUP));
    assert_eq!(status.code(), Some(129), "{output:?}");
    assert_mouse_on_then_off(&output);
}

/// `Ctrl+C` is a key in raw mode, and quits with 0 (C-21).
#[test]
fn fr_9_mouse_reporting_is_off_after_ctrl_c() {
    let (output, status) = run_in_pty("fr_9_ctrl_c", End::Key(3));
    assert_eq!(status.code(), Some(0), "{output:?}");
    assert_mouse_on_then_off(&output);
}
