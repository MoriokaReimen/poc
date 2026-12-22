//! Acceptance tests of `specs/list-search/requirement.md`.

mod common;

use common::{
    BACKSPACE, CTRL_C, ENTER, ESC, HELP, Tui, cells, columns, episode, fixture, key, list_row,
    panel_row, panel_top, podcast, press, wheel_down,
};
use poc::{Action, Config, Event, ItemKey, ItemState, Library, List, Podcast, Track};
use ratatui::crossterm::event::MouseButton;
use ratatui::crossterm::event::{Event as TerminalEvent, KeyCode, KeyEvent, KeyModifiers};
use ratatui::style::Modifier;

const FEED: &str = "https://a.example/feed";
const KEYS: &str = "Enter: Select  Up/Down: Move  Esc: Cancel";
const DOWN: Event = press(KeyCode::Down);
const UP: Event = press(KeyCode::Up);
const PAGE_DOWN: Event = press(KeyCode::PageDown);
const PAGE_UP: Event = press(KeyCode::PageUp);
const HOME: Event = press(KeyCode::Home);
const END: Event = press(KeyCode::End);

/// The podcasts `Alpha`, `Beta` and `Gamma` with one episode each.
fn three() -> Library {
    let podcast = |title: &str| {
        let url = format!("https://{title}.example/feed");
        podcast(&url, title, vec![episode("E1", "")])
    };
    Library {
        podcasts: ["Alpha", "Beta", "Gamma"].map(podcast).into(),
        ..Library::default()
    }
}

/// One podcast with episodes of these titles, which are also their IDs.
fn alpha(titles: &[&str]) -> Podcast {
    let episodes = titles.iter().map(|title| episode(title, ""));
    podcast(FEED, "Alpha", episodes.collect())
}

fn with_episodes(titles: &[&str]) -> Library {
    Library {
        podcasts: vec![alpha(titles)],
        ..Library::default()
    }
}

/// The app with the open list of episodes of these titles.
fn episodes(titles: &[&str]) -> Tui {
    let mut tui = Tui::with_library(with_episodes(titles));
    tui.send(ENTER);
    assert_eq!(tui.row(2), panel_top("Alpha", 80));
    tui
}

/// `E1` to `E40`.
fn forty() -> Vec<String> {
    (1..=40).map(|n| format!("E{n}")).collect()
}

/// The app with the open list of `E1` to `E40`.
fn forty_episodes() -> Tui {
    let titles = forty();
    let titles: Vec<&str> = titles.iter().map(String::as_str).collect();
    episodes(&titles)
}

/// The state of a file that was downloaded on this day of November 2026.
fn downloaded(day: usize) -> ItemState {
    ItemState {
        file: Some(format!("{day}.mp3")),
        size: Some(1_000_000),
        downloaded_at: Some(format!("2026-11-{day:02}T10:00:00Z").parse().unwrap()),
        ..ItemState::default()
    }
}

/// The downloaded episodes `Talk one`, `Other` and `Talk two`, in this order in the Downloads tab.
fn downloads() -> Library {
    let mut library = with_episodes(&["Talk one", "Other", "Talk two"]);
    for (n, episode) in library.podcasts[0].episodes.iter_mut().enumerate() {
        episode.state = downloaded(3 - n);
    }
    library
}

/// Opens the dialog, and checks that it is there before anything is typed into it.
#[track_caller]
fn open_search(tui: &mut Tui) {
    assert_eq!(tui.send(key('/')), []);
    assert_open(tui);
}

#[track_caller]
fn assert_open(tui: &Tui) {
    assert_eq!(columns(tui, 4, 3, 78), panel_top("Search", 76));
}

/// Checks all rows of the English dialog on an 80x24 screen. `selected` is counted from 0.
#[track_caller]
fn assert_search(tui: &Tui, input: &str, titles: &[&str], selected: usize) {
    let matches: Vec<String> = titles.iter().map(|title| format!("  {title}")).collect();
    assert_dialog_rows(tui, "Search", input, &matches, KEYS);
    assert_eq!(selected_rows(tui), [6 + selected as u16]);
}

/// Checks the dialog without a match. No row is selected then.
#[track_caller]
fn assert_no_match(tui: &Tui, input: &str) {
    assert_dialog_rows(tui, "Search", input, &["No matches".to_owned()], KEYS);
    assert_eq!(selected_rows(tui), [0; 0]);
}

#[track_caller]
fn assert_dialog_rows(tui: &Tui, title: &str, input: &str, matches: &[String], keys: &str) {
    let mut expected = vec![panel_top(title, 76), panel_row(&format!("/{input}"), 76)];
    expected.extend(matches.iter().map(|text| panel_row(text, 76)));
    expected.resize(16, panel_row("", 76));
    expected.push(panel_row(keys, 76));
    expected.push(format!("╰{}╯", "─".repeat(74)));
    let dialog: Vec<String> = (4..=21).map(|row| columns(tui, row, 3, 78)).collect();
    assert_eq!(dialog, expected);
}

/// The rows of the dialog in reversed video, which must cover columns 5 to 76.
///
/// The second cell of a full-width character is left out, because ratatui gives it no style.
#[track_caller]
fn selected_rows(tui: &Tui) -> Vec<u16> {
    let buffer = tui.buffer();
    let mut selected = Vec::new();
    for row in 4..=21 {
        let cell = |x: u16| &buffer[(x - 1, row - 1)];
        let shown = (3..=78).filter(|&x| cells(cell(x - 1).symbol()) < 2);
        let (reversed, plain): (Vec<u16>, Vec<u16>) =
            shown.partition(|&x| cell(x).modifier.contains(Modifier::REVERSED));
        if !reversed.is_empty() {
            assert_eq!(plain, [3, 4, 77, 78], "columns of row {row} not reversed");
            selected.push(row);
        }
    }
    selected
}

/// Checks that exactly one match is selected and visible, and that it has this title.
#[track_caller]
fn assert_selected_match(tui: &Tui, title: &str) {
    let rows = selected_rows(tui);
    let [row @ 6..=19] = rows[..] else {
        panic!("not one selected match: {rows:?}");
    };
    let expected = panel_row(&format!("  {title}"), 76);
    assert_eq!(columns(tui, row, 3, 78), expected);
}

fn paste(text: &str) -> Event {
    Event::Terminal(TerminalEvent::Paste(text.to_owned()))
}

fn ctrl_v() -> Event {
    Event::Terminal(TerminalEvent::Key(KeyEvent::new(
        KeyCode::Char('v'),
        KeyModifiers::CONTROL,
    )))
}

// Opening, the dialog and the matches

#[test]
fn ac_1_slash_opens_the_dialog_with_every_item() {
    let mut tui = Tui::with_library(three());
    let hints = tui.row(24);

    open_search(&mut tui);

    assert_search(&tui, "", &["Alpha", "Beta", "Gamma"], 0);
    // FR-14: the key hints are unchanged.
    assert_eq!(tui.row(24), hints);
}

#[test]
fn ac_2_enter_selects_the_match_and_does_not_open_it() {
    let mut tui = Tui::with_library(three());
    let before = tui.rows();
    open_search(&mut tui);

    assert_eq!(tui.type_text("ga"), []);
    assert_search(&tui, "ga", &["Gamma"], 0);

    assert_eq!(tui.send(ENTER), []);
    assert_eq!(tui.rows(), before);
    assert_eq!(tui.row(2), panel_top("Podcasts", 80));
    assert_eq!(tui.row(5), list_row("Gamma", "1"));
    assert_eq!(tui.selected_rows(), [5]);
}

#[test]
fn ac_3_found_episode_is_selected_and_visible() {
    let mut tui = forty_episodes();
    open_search(&mut tui);
    tui.type_text("e37");
    assert_search(&tui, "e37", &["E37"], 0);

    assert_eq!(tui.send(ENTER), []);

    let rows = tui.selected_rows();
    let [row] = rows[..] else {
        panic!("not one selected row: {rows:?}");
    };
    assert_eq!(tui.row(row.into()), list_row("E37", ""));

    let actions = tui.send(ENTER);
    let [Action::Download { url, .. }] = &actions[..] else {
        panic!("{actions:?}");
    };
    assert_eq!(url, "https://audio.example/E37.mp3");
}

/// Searches `input`, whose only match is `title`, and checks that `row` is selected after `Enter`.
#[track_caller]
fn assert_finds(tui: &mut Tui, input: &str, title: &str, row: u16) {
    let before = tui.rows();
    assert_ne!(tui.selected_rows(), [row]);
    open_search(tui);
    tui.type_text(input);
    assert_search(tui, input, &[title], 0);

    assert_eq!(tui.send(ENTER), []);

    assert_eq!(tui.rows(), before);
    assert_eq!(tui.selected_rows(), [row]);
}

fn list(name: &str, ids: &[&str]) -> List {
    let items = ids.iter().map(|id| ItemKey::Episode {
        podcast: FEED.to_owned(),
        id: (*id).to_owned(),
    });
    List {
        name: name.to_owned(),
        items: items.collect(),
    }
}

fn my_lists() -> Tui {
    let lists = vec![list("Morning", &["E1", "E2", "E3"]), list("Evening", &[])];
    let library = Library {
        lists,
        ..with_episodes(&["E1", "E2", "E3"])
    };
    let mut tui = Tui::with_library(library);
    tui.send(key('2'));
    tui
}

#[test]
fn ac_4_search_in_the_my_lists() {
    let mut tui = my_lists();
    assert_finds(&mut tui, "eve", "Evening", 4);
    assert_eq!(tui.row(4), list_row("Evening", "0"));
}

#[test]
fn ac_4_search_in_an_open_my_list() {
    let mut tui = my_lists();
    tui.send(ENTER);
    assert_eq!(tui.row(2), panel_top("Morning", 80));
    assert_finds(&mut tui, "e3", "E3", 5);
}

/// FR-6: the match has no marker, unlike the track in the list.
#[test]
fn ac_4_search_in_the_tracks() {
    let track = |n: usize| Track {
        id: format!("t{n}"),
        title: format!("T{n}"),
        state: ItemState::default(),
    };
    let library = Library {
        tracks: (1..=3).map(track).collect(),
        ..Library::default()
    };
    let mut tui = Tui::with_library(library);
    tui.send(key('3'));
    assert_finds(&mut tui, "t2", "T2", 4);
}

/// FR-6: the match has no right-hand text, unlike the download in the list.
#[test]
fn ac_4_search_in_the_downloads() {
    let mut tui = Tui::with_library(downloads());
    tui.send(key('4'));
    assert_finds(&mut tui, "two", "Talk two", 5);
}

#[track_caller]
fn assert_slash_does_nothing(tui: &mut Tui) {
    let before = tui.buffer().clone();
    assert_eq!(tui.send(key('/')), []);
    assert_eq!(tui.buffer(), &before);
}

#[test]
fn ac_5_slash_does_nothing_in_the_about_tab() {
    let mut tui = Tui::with_library(downloads());
    tui.send(key('5'));
    assert_slash_does_nothing(&mut tui);
}

#[test]
fn ac_5_slash_does_nothing_in_empty_tabs() {
    let mut tui = Tui::with_library(Library::default());
    for tab in ['1', '2', '3', '4'] {
        tui.send(key(tab));
        assert_slash_does_nothing(&mut tui);
    }
}

#[test]
fn ac_5_slash_does_nothing_in_an_empty_my_list() {
    let mut tui = my_lists();
    tui.send(DOWN);
    tui.send(ENTER);
    assert_eq!(tui.row(2), panel_top("Evening", 80));
    assert_slash_does_nothing(&mut tui);
}

const NEWS: [&str; 3] = ["Rust and audio", "Audio news", "Rust news"];

#[test]
fn ac_6_every_word_must_be_in_the_title() {
    let mut tui = episodes(&NEWS);
    open_search(&mut tui);
    tui.type_text("news rust");
    assert_search(&tui, "news rust", &["Rust news"], 0);
}

#[test]
fn ac_6_spaces_match_every_item() {
    let mut tui = episodes(&NEWS);
    open_search(&mut tui);
    tui.type_text("   ");
    assert_search(&tui, "   ", &NEWS, 0);
}

#[test]
fn ac_7_case_and_width_of_letters_are_ignored() {
    let mut tui = episodes(&["Other", "ａｂｃ radio"]);
    open_search(&mut tui);
    tui.type_text("ABC");
    assert_search(&tui, "ABC", &["ａｂｃ radio"], 0);
}

/// The spec does not say how the input shows half-width katakana, so only the matches count.
#[test]
fn ac_7_half_width_katakana_match_full_width_ones() {
    let mut tui = episodes(&["Other", "ラジオ"]);
    open_search(&mut tui);
    tui.type_text("ﾗｼﾞｵ");
    assert_selected_match(&tui, "ラジオ");
    assert_eq!(columns(&tui, 7, 3, 78), panel_row("", 76));
}

#[test]
fn ac_8_enter_without_a_match_leaves_the_dialog_open() {
    let mut tui = Tui::with_library(three());
    open_search(&mut tui);
    tui.type_text("zz");
    assert_no_match(&tui, "zz");

    assert_eq!(tui.send(ENTER), []);

    assert_no_match(&tui, "zz");
}

/// FR-3: `/` stays, and the end of the input takes the other 71 cells.
#[test]
fn fr_3_wide_input_shows_its_end_after_the_slash() {
    let mut tui = Tui::with_library(three());
    open_search(&mut tui);
    let input = "0123456789".repeat(8);
    tui.type_text(&input);
    assert_no_match(&tui, &input[80 - 71..]);
}

#[test]
fn fr_3_wide_input_is_not_cut_inside_a_full_width_character() {
    let mut tui = Tui::with_library(three());
    open_search(&mut tui);
    tui.type_text(&"あ".repeat(40));
    assert_no_match(&tui, &"あ".repeat(35));
}

#[test]
fn fr_6_long_title_is_cut() {
    let title = "a".repeat(71);
    let mut tui = episodes(&[&title, "Other"]);
    open_search(&mut tui);
    let shown = format!("{}…", "a".repeat(69));
    assert_search(&tui, "", &[&shown, "Other"], 0);
}

/// C-9: the dialog keeps its size and its state, and stays in the center.
#[test]
fn fr_3_dialog_is_centered_after_a_resize() {
    let mut tui = Tui::with_library(three());
    open_search(&mut tui);
    tui.type_text("ga");
    tui.resize(100, 30);

    // 12 columns and 6 rows are free on each side.
    assert_eq!(columns(&tui, 7, 13, 88), panel_top("Search", 76));
    assert_eq!(columns(&tui, 8, 13, 88), panel_row("/ga", 76));
    assert_eq!(columns(&tui, 9, 13, 88), panel_row("  Gamma", 76));
    assert_eq!(columns(&tui, 23, 13, 88), panel_row(KEYS, 76));
    let bottom = format!("╰{}╯", "─".repeat(74));
    assert_eq!(columns(&tui, 24, 13, 88), bottom);
}

// Keys

#[test]
fn ac_9_letters_with_a_meaning_elsewhere_are_text() {
    let mut tui = Tui::with_library(three());
    open_search(&mut tui);

    assert_eq!(tui.type_text("jkq?/"), []);
    assert_no_match(&tui, "jkq?/");

    assert_eq!(tui.send(BACKSPACE), []);
    assert_no_match(&tui, "jkq?");
}

#[test]
fn fr_8_backspace_brings_matches_back_and_keeps_an_empty_input() {
    let mut tui = Tui::with_library(three());
    open_search(&mut tui);
    tui.type_text("g");
    assert_search(&tui, "g", &["Gamma"], 0);
    for _ in 0..2 {
        tui.send(BACKSPACE);
        assert_search(&tui, "", &["Alpha", "Beta", "Gamma"], 0);
    }
}

#[test]
fn ac_10_keys_move_the_selection_of_the_matches() {
    let mut tui = forty_episodes();
    open_search(&mut tui);
    for (event, title) in [
        (UP, "E1"),
        (DOWN, "E2"),
        (PAGE_DOWN, "E16"),
        (END, "E40"),
        (DOWN, "E40"),
        (PAGE_DOWN, "E40"),
        (PAGE_UP, "E26"),
        (UP, "E25"),
        (HOME, "E1"),
        (UP, "E1"),
    ] {
        let name = format!("{event:?}");
        assert_eq!(tui.send(event), [], "{name}");
        assert_selected_match(&tui, title);
    }
}

#[test]
fn ac_10_typing_selects_the_first_match() {
    let mut tui = forty_episodes();
    open_search(&mut tui);
    tui.send(DOWN);
    assert_selected_match(&tui, "E2");

    tui.type_text("e");
    assert_selected_match(&tui, "E1");

    tui.send(END);
    assert_selected_match(&tui, "E40");
    tui.send(BACKSPACE);
    assert_selected_match(&tui, "E1");
}

#[test]
fn fr_10_enter_selects_the_match_that_was_moved_to() {
    let mut tui = episodes(&NEWS);
    open_search(&mut tui);
    tui.type_text("news");
    tui.send(DOWN);
    assert_search(&tui, "news", &["Audio news", "Rust news"], 1);

    assert_eq!(tui.send(ENTER), []);

    assert_eq!(tui.selected_rows(), [5]);
    assert_eq!(tui.row(5), list_row("Rust news", ""));
}

#[test]
fn ac_11_esc_keeps_the_selection_of_the_list() {
    let mut tui = Tui::with_library(three());
    tui.send(DOWN);
    let before = tui.buffer().clone();
    assert_eq!(tui.selected_rows(), [4]);
    open_search(&mut tui);
    tui.type_text("a");
    tui.send(DOWN);

    assert_eq!(tui.send(ESC), []);

    assert_eq!(tui.buffer(), &before);
}

/// In AC-11 the selected match is `Beta` too; here it is another one.
#[test]
fn fr_11_esc_does_not_select_the_match() {
    let mut tui = Tui::with_library(three());
    tui.send(DOWN);
    let before = tui.buffer().clone();
    open_search(&mut tui);
    tui.type_text("ga");
    assert_search(&tui, "ga", &["Gamma"], 0);

    assert_eq!(tui.send(ESC), []);

    assert_eq!(tui.buffer(), &before);
    // The next search starts with an empty input.
    open_search(&mut tui);
    assert_search(&tui, "", &["Alpha", "Beta", "Gamma"], 0);
}

/// C-2: the list behind and the player do not react.
#[test]
fn c_2_mouse_does_nothing_and_ctrl_c_quits() {
    let mut tui = Tui::with_library(three());
    open_search(&mut tui);
    let before = tui.buffer().clone();
    assert_eq!(tui.send(wheel_down(10, 7)), []);
    assert_eq!(tui.click(10, 7), []);
    assert_eq!(tui.buffer(), &before);
    assert!(tui.app.handle_event(CTRL_C).is_break());
}

// Paste

#[test]
fn ac_12_pasted_text_is_added_and_narrows_the_matches() {
    let mut tui = Tui::with_library(three());
    open_search(&mut tui);

    assert_eq!(tui.send(paste("ga\n")), []);
    assert_search(&tui, "ga ", &["Gamma"], 0);

    // Shows that the line break is a space in the input.
    tui.type_text("m");
    assert_search(&tui, "ga m", &["Gamma"], 0);
}

#[test]
fn ac_12_ctrl_v_reads_the_clipboard_and_adds_its_text() {
    let mut tui = Tui::with_library(three());
    open_search(&mut tui);
    tui.type_text("g");

    let read = Action::ReadClipboard { primary: false };
    assert_eq!(tui.send(ctrl_v()), [read]);
    assert_search(&tui, "g", &["Gamma"], 0);

    assert_eq!(tui.send(Event::ClipboardRead(Ok("am".to_owned()))), []);
    assert_search(&tui, "gam", &["Gamma"], 0);
}

/// FR-8: a paste changes the input too.
#[test]
fn fr_12_paste_selects_the_first_match() {
    let mut tui = Tui::with_library(three());
    open_search(&mut tui);
    tui.send(DOWN);
    tui.send(paste("a"));
    assert_search(&tui, "a", &["Alpha", "Beta", "Gamma"], 0);
}

/// FR-8: an empty paste does not change the input.
#[test]
fn fr_12_empty_paste_keeps_the_selected_match() {
    let mut tui = Tui::with_library(three());
    open_search(&mut tui);
    tui.send(DOWN);
    assert_eq!(tui.send(paste("")), []);
    assert_search(&tui, "", &["Alpha", "Beta", "Gamma"], 1);
}

/// url-paste FR-4: the middle button pastes too.
#[test]
fn fr_12_middle_click_reads_the_primary_selection() {
    let mut tui = Tui::with_library(three());
    open_search(&mut tui);
    let read = Action::ReadClipboard { primary: true };
    assert_eq!(tui.click_with(MouseButton::Middle, 40, 12), [read]);
}

/// C-8: the hidden input takes no paste.
#[test]
fn fr_12_paste_does_nothing_while_the_terminal_is_too_small() {
    let mut tui = Tui::with_library(three());
    open_search(&mut tui);
    tui.resize(79, 24);
    assert_eq!(tui.send(paste("ga")), []);
    tui.resize(80, 24);
    assert_search(&tui, "", &["Alpha", "Beta", "Gamma"], 0);
}

// Background work

#[test]
fn ac_13_new_episode_is_a_match_too() {
    let mut library = with_episodes(&[]);
    library.podcasts[0].episodes = vec![episode("E1", "2026-12-01")];
    let mut tui = Tui::with_library(library);
    tui.send(ENTER);
    let actions = tui.send(key('r'));
    let [Action::CheckFeed { id, .. }] = actions[..] else {
        panic!("{actions:?}");
    };
    open_search(&mut tui);
    assert_search(&tui, "", &["E1"], 0);

    let newer = vec![episode("E2", "2026-12-02"), episode("E1", "2026-12-01")];
    let result = Ok(podcast(FEED, "Alpha", newer));
    tui.send(Event::FeedChecked { id, result });

    // The selection stays on its row.
    assert_search(&tui, "", &["E2", "E1"], 0);
    tui.send(ENTER);
    assert_eq!(tui.selected_rows(), [3]);
}

/// Auto-delete takes the episode at `deleted` out of the Downloads tab while the last of the two
/// matches is selected. `title` is then the only match, in `row` of the list.
#[track_caller]
fn assert_match_is_left(deleted: usize, title: &str, row: u16) {
    let mut library = downloads();
    let state = &mut library.podcasts[0].episodes[deleted].state;
    state.played_at = Some("2026-11-20T10:00:00Z".parse().unwrap());
    let mut tui = Tui::with_library(library);
    tui.send(key('4'));
    open_search(&mut tui);
    tui.type_text("talk");
    tui.send(DOWN);
    assert_search(&tui, "talk", &["Talk one", "Talk two"], 1);

    let actions = tui.send(Event::Started("2026-12-20T10:00:00Z".parse().unwrap()));
    assert!(
        matches!(actions[..], [Action::DeleteFile { .. }]),
        "{actions:?}"
    );

    assert_search(&tui, "talk", &[title], 0);
    assert_eq!(tui.send(ENTER), []);
    assert_eq!(tui.selected_rows(), [row]);
    assert_eq!(tui.row(row.into()), list_row(title, "✓ 1 MB"));
}

#[test]
fn ac_13_selected_match_is_deleted() {
    assert_match_is_left(2, "Talk one", 3);
}

#[test]
fn ac_13_match_before_the_selected_one_is_deleted() {
    assert_match_is_left(0, "Talk two", 4);
}

// Help and languages

#[test]
fn ac_14_help_equals_the_fixture() {
    let mut tui = Tui::with_library(Library::default());
    tui.send(key('?'));
    let help = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/specs/episode-description/help-80x24.txt"
    ));
    assert_eq!(tui.rows(), fixture(help));
    assert_eq!(HELP, help);
}

#[track_caller]
fn assert_language(language: &str, title: &str, no_matches: &str, keys: &str) {
    let config = Config::parse(&format!("language = \"{language}\"")).unwrap();
    let mut tui = Tui::new(80, 24, config, three());
    assert_eq!(tui.send(key('/')), []);
    let all = ["  Alpha", "  Beta", "  Gamma"].map(str::to_owned);
    assert_dialog_rows(&tui, title, "", &all, keys);

    tui.type_text("zz");
    assert_dialog_rows(&tui, title, "zz", &[no_matches.to_owned()], keys);
}

#[test]
fn ac_15_dialog_in_japanese() {
    assert_language(
        "ja",
        "検索",
        "一致する項目がありません",
        "Enter: 選択  Up/Down: 移動  Esc: キャンセル",
    );
}

#[test]
fn fr_3_dialog_in_simplified_chinese() {
    assert_language(
        "zh-CN",
        "搜索",
        "没有匹配项",
        "Enter: 选择  Up/Down: 移动  Esc: 取消",
    );
}
