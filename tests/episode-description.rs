//! Acceptance tests of `specs/episode-description/requirement.md`.

mod common;

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::ops::ControlFlow;
use std::sync::mpsc::channel;
use std::thread;
use std::time::Duration;

use common::{
    CTRL_C, ENTER, ESC, HELP, TempDir, Tui, columns, episode, fixture, key, list_row, marked_row,
    panel_row, panel_top, podcast, press,
};
use poc::{
    Action, BackgroundWorker, Config, Event, ItemKey, ItemState, Library, List, LoadError, Track,
    Worker, parse_description,
};
use ratatui::crossterm::event::KeyCode;

const URL: &str = "https://a.example/rss";
const KEYS: &str = "j/k: Scroll  Esc: Close";
const LOADING: &str = "Loading...";
const NONE: &str = "No description";
const NOT_FOUND: &str = " Cannot load https://a.example/rss: HTTP 404";
/// Longer than any request on 127.0.0.1 takes.
const TIMEOUT: Duration = Duration::from_secs(30);

/// The podcast `Alpha` with the episodes `E1` and `E2`.
fn library() -> Library {
    let episodes = vec![episode("E1", ""), episode("E2", "")];
    Library {
        podcasts: vec![podcast(URL, "Alpha", episodes)],
        ..Library::default()
    }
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

/// The list `Morning` with `E1` and the track `T1`, both downloaded. `E1` comes first in the
/// Downloads tab too.
fn mixed() -> Library {
    let mut library = library();
    library.podcasts[0].episodes[0].state = downloaded(2);
    library.tracks = vec![Track {
        id: "t1".to_owned(),
        title: "T1".to_owned(),
        state: downloaded(1),
    }];
    let track = ItemKey::Track {
        track: "t1".to_owned(),
    };
    library.lists = vec![List {
        name: "Morning".to_owned(),
        items: vec![item("E1"), track],
    }];
    library
}

/// [`mixed`] after `Alpha` was removed: only `E1` is kept, because it is in a list.
fn unsubscribed() -> Library {
    let mut library = mixed();
    library.kept_podcasts = std::mem::take(&mut library.podcasts);
    library.kept_podcasts[0].episodes.truncate(1);
    library
}

fn item(id: &str) -> ItemKey {
    ItemKey::Episode {
        podcast: URL.to_owned(),
        id: id.to_owned(),
    }
}

/// The app with the open episode list of the first podcast of `library`.
fn episodes(library: Library) -> Tui {
    let mut tui = Tui::with_library(library);
    tui.send(ENTER);
    assert_eq!(tui.row(2), panel_top("Alpha", 80));
    tui
}

fn load(id: &str) -> Action {
    Action::LoadDescription {
        url: URL.to_owned(),
        id: id.to_owned(),
    }
}

/// The end of loading the description of the episode `id` of `Alpha`.
fn loaded(id: &str, result: Result<Option<&str>, LoadError>) -> Event {
    Event::DescriptionLoaded {
        url: URL.to_owned(),
        id: id.to_owned(),
        result: result.map(|text| text.map(str::to_owned)),
    }
}

/// AC-1: the app with the dialog of `E1`, which is loading.
#[track_caller]
fn loading() -> Tui {
    let mut tui = episodes(library());
    open(&mut tui, "E1");
    tui
}

/// Presses `i`, and checks that it opens the dialog of the episode `id` and loads its feed.
#[track_caller]
fn open(tui: &mut Tui, id: &str) {
    assert_eq!(tui.send(key('i')), [load(id)]);
    assert_dialog(tui, id, &[LOADING]);
}

/// The app with the dialog of `E1`, which shows `text`.
#[track_caller]
fn showing(text: &str) -> Tui {
    let mut tui = loading();
    assert_eq!(tui.send(loaded("E1", Ok(Some(text)))), []);
    tui
}

/// Checks all rows of the English dialog on an 80x24 screen.
#[track_caller]
fn assert_dialog(tui: &Tui, title: &str, text: &[&str]) {
    assert_dialog_with(tui, title, text, KEYS);
}

#[track_caller]
fn assert_dialog_with(tui: &Tui, title: &str, text: &[&str], keys: &str) {
    let mut expected = vec![panel_top(title, 76)];
    expected.extend(text.iter().map(|row| panel_row(row, 76)));
    expected.resize(16, panel_row("", 76));
    expected.push(panel_row(keys, 76));
    expected.push(format!("╰{}╯", "─".repeat(74)));
    let dialog: Vec<String> = (4..=21).map(|row| columns(tui, row, 3, 78)).collect();
    assert_eq!(dialog, expected);
}

/// Checks that `event` changes nothing on the screen and starts nothing.
#[track_caller]
fn assert_ignored(tui: &mut Tui, event: Event) {
    let before = tui.rows();
    let name = format!("{event:?}");
    assert_eq!(tui.send(event), [], "{name}");
    assert_eq!(tui.rows(), before, "{name}");
}

/// The numbers from `first` to `last`, one per row.
fn numbers(first: usize, last: usize) -> Vec<String> {
    (first..=last).map(|n| n.to_string()).collect()
}

/// Checks that rows 5 to 19 show the 15 numbers from `first` on.
#[track_caller]
fn assert_numbers(tui: &Tui, first: usize) {
    let rows = numbers(first, first + 14);
    let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
    assert_dialog(tui, "E1", &rows);
}

/// An RSS feed whose only episode is `E1` with `content`.
fn rss(content: &str) -> String {
    rss_items(&rss_item(content))
}

fn rss_items(items: &str) -> String {
    format!(
        "<rss version=\"2.0\" xmlns:content=\"http://purl.org/rss/1.0/modules/content/\">\
         <channel><title>Alpha</title>{items}</channel></rss>"
    )
}

fn rss_item(content: &str) -> String {
    format!(
        "<item><guid>E1</guid>{content}\
         <enclosure url=\"https://a.example/1.mp3\" length=\"1\" type=\"audio/mpeg\"/></item>"
    )
}

/// An Atom feed whose only episode is `E1` with `content`.
fn atom(content: &str) -> String {
    format!(
        "<feed xmlns=\"http://www.w3.org/2005/Atom\"><title>Alpha</title><entry><id>E1</id>\
         <link rel=\"enclosure\" type=\"audio/mpeg\" href=\"https://a.example/1.mp3\"/>\
         {content}</entry></feed>"
    )
}

/// The description of `E1` in `feed`.
fn description(feed: &str) -> Option<String> {
    parse_description(URL, feed.as_bytes(), "E1").unwrap()
}

/// Checks the rows that the dialog shows for an RSS feed with `html` in a CDATA section.
#[track_caller]
fn assert_shown(html: &str, rows: &[&str]) {
    let feed = rss(&format!("<description><![CDATA[{html}]]></description>"));
    let text = description(&feed);
    let mut tui = loading();
    assert_eq!(tui.send(loaded("E1", Ok(text.as_deref()))), []);
    assert_dialog(&tui, "E1", rows);
}

// Opening and closing

#[test]
fn ac_1_i_opens_the_dialog_and_loads_the_description() {
    let mut tui = episodes(library());
    let hints = tui.row(24);

    assert_eq!(tui.send(key('i')), [load("E1")]);

    assert_dialog(&tui, "E1", &[LOADING]);
    assert_eq!(columns(&tui, 5, 5, 14), LOADING);
    assert_eq!(columns(&tui, 20, 5, 27), KEYS);
    // FR-20: the key hints are unchanged.
    assert_eq!(tui.row(24), hints);
}

#[test]
fn ac_2_description_is_shown() {
    let mut tui = loading();
    assert_eq!(tui.send(loaded("E1", Ok(Some("About E1")))), []);
    assert_dialog(&tui, "E1", &["About E1"]);
}

#[test]
fn ac_2_missing_description_is_reported() {
    let mut tui = loading();
    assert_eq!(tui.send(loaded("E1", Ok(None))), []);
    assert_dialog(&tui, "E1", &[NONE]);
}

#[test]
fn ac_3_i_works_in_an_open_list() {
    for library in [mixed(), unsubscribed()] {
        let mut tui = Tui::with_library(library);
        tui.send(key('2'));
        tui.send(ENTER);
        assert_eq!(tui.row(2), panel_top("Morning", 80));
        open(&mut tui, "E1");
        tui.send(loaded("E1", Ok(Some("About E1"))));
        assert_dialog(&tui, "E1", &["About E1"]);
    }
}

#[test]
fn ac_3_i_works_in_the_downloads_tab() {
    for library in [mixed(), unsubscribed()] {
        let mut tui = Tui::with_library(library);
        tui.send(key('4'));
        assert_eq!(tui.row(3), list_row("E1", "✓ 1 MB"));
        open(&mut tui, "E1");
        tui.send(loaded("E1", Ok(Some("About E1"))));
        assert_dialog(&tui, "E1", &["About E1"]);
    }
}

#[test]
fn ac_3_i_does_nothing_on_a_track() {
    for keys in ["2\nj", "4j"] {
        let mut tui = Tui::with_library(mixed());
        for c in keys.chars() {
            tui.send(if c == '\n' { ENTER } else { key(c) });
        }
        assert_eq!(tui.selected_rows(), [4], "{keys:?}");
        assert_ignored(&mut tui, key('i'));
        // The episode above it shows that the key is there.
        tui.send(key('k'));
        open(&mut tui, "E1");
    }
}

/// The podcast list, the my lists, the tracks and the About tab, with items and empty.
#[test]
fn ac_3_i_does_nothing_in_other_views() {
    for library in [mixed(), Library::default()] {
        let mut tui = Tui::with_library(library);
        for tab in ['1', '2', '3', '5'] {
            tui.send(key(tab));
            assert_ignored(&mut tui, key('i'));
        }
    }
    let mut tui = episodes(library());
    open(&mut tui, "E1");
}

#[test]
fn ac_3_i_does_nothing_without_an_item() {
    let mut library = library();
    library.lists = vec![List {
        name: "Morning".to_owned(),
        items: Vec::new(),
    }];
    let mut tui = Tui::with_library(library);
    tui.send(key('4'));
    assert_ignored(&mut tui, key('i'));
    tui.send(key('2'));
    tui.send(ENTER);
    assert_ignored(&mut tui, key('i'));
    tui.send(key('1'));
    tui.send(ENTER);
    open(&mut tui, "E1");
}

#[test]
fn ac_4_esc_and_i_close_the_dialog() {
    for close in [ESC, key('i')] {
        let mut tui = episodes(library());
        let before = tui.rows();
        open(&mut tui, "E1");

        assert_eq!(tui.send(close), []);

        assert_eq!(tui.rows(), before);
        assert_ignored(&mut tui, loaded("E1", Ok(Some("About E1"))));
        assert_ignored(&mut tui, loaded("E1", Ok(None)));
    }
}

#[test]
fn fr_5_i_closes_a_dialog_with_a_description() {
    let before = episodes(library()).rows();
    let mut tui = showing("About E1");
    assert_eq!(tui.send(key('i')), []);
    assert_eq!(tui.rows(), before);
}

#[test]
fn ac_4_description_of_another_episode_is_ignored() {
    let mut tui = loading();
    tui.send(ESC);
    tui.send(key('j'));
    open(&mut tui, "E2");

    assert_ignored(&mut tui, loaded("E1", Ok(Some("About E1"))));
    assert_eq!(tui.send(loaded("E2", Ok(Some("About E2")))), []);
    assert_dialog(&tui, "E2", &["About E2"]);
}

/// An ID is unique only in its podcast.
#[test]
fn fr_6_episode_of_another_podcast_with_the_same_id_is_ignored() {
    let mut tui = loading();
    let other = |result| Event::DescriptionLoaded {
        url: "https://b.example/rss".to_owned(),
        id: "E1".to_owned(),
        result,
    };
    assert_ignored(&mut tui, other(Ok(Some("Other".to_owned()))));
    tui.send(other(Err(LoadError::Status(404))));
    assert_dialog(&tui, "E1", &[LOADING]);
}

#[test]
fn fr_6_second_description_is_ignored() {
    let mut tui = showing("About E1");
    assert_ignored(&mut tui, loaded("E1", Ok(Some("Other"))));
    assert_ignored(&mut tui, loaded("E1", Ok(None)));
}

/// C-2: only the keys of the dialog and `Ctrl+C` work.
#[test]
fn c_2_other_keys_do_nothing_in_the_dialog() {
    for mut tui in [loading(), showing("About E1")] {
        for event in [
            key('q'),
            key('?'),
            key('2'),
            key('d'),
            key('/'),
            key(' '),
            ENTER,
        ] {
            assert_ignored(&mut tui, event);
        }
        assert!(matches!(
            tui.app.handle_event(CTRL_C),
            ControlFlow::Break(_)
        ));
    }
}

#[test]
fn ac_5_failed_load_closes_the_dialog() {
    let before = episodes(library()).rows();
    let mut tui = loading();

    let actions = tui.send(loaded("E1", Err(LoadError::Status(404))));

    assert_eq!(actions, [Action::Log(NOT_FOUND.trim().to_owned())]);
    assert_eq!(tui.row(24), NOT_FOUND);
    assert_eq!(tui.rows()[..23], before[..23]);
}

#[test]
fn ac_5_failed_load_is_shown_without_a_dialog() {
    let mut tui = loading();
    tui.send(ESC);

    let actions = tui.send(loaded("E1", Err(LoadError::Status(404))));

    assert_eq!(actions, [Action::Log(NOT_FOUND.trim().to_owned())]);
    assert_eq!(tui.row(24), NOT_FOUND);
}

#[test]
fn ac_5_failed_load_keeps_the_dialog_of_another_episode() {
    let mut tui = loading();
    tui.send(ESC);
    tui.send(key('j'));
    open(&mut tui, "E2");

    let actions = tui.send(loaded("E1", Err(LoadError::Status(404))));

    assert_eq!(actions, [Action::Log(NOT_FOUND.trim().to_owned())]);
    assert_eq!(tui.row(24), NOT_FOUND);
    assert_dialog(&tui, "E2", &[LOADING]);
}

/// The dialog was closed and opened again, so there are two results. The first one is shown.
#[test]
fn fr_7_failed_load_keeps_a_dialog_that_is_not_loading() {
    let mut tui = showing("About E1");
    tui.send(loaded("E1", Err(LoadError::Status(404))));
    assert_eq!(tui.row(24), NOT_FOUND);
    assert_dialog(&tui, "E1", &["About E1"]);
}

#[test]
fn fr_7_every_reason_is_shown() {
    for (error, reason) in [
        (LoadError::NotAFeed, "not an RSS or Atom feed"),
        (LoadError::NoAudio, "no audio episodes"),
        (LoadError::Other("a\nb".to_owned()), "a b"),
    ] {
        let mut tui = loading();
        let actions = tui.send(loaded("E1", Err(error)));
        let message = format!("Cannot load {URL}: {reason}");
        assert_eq!(tui.row(24), format!(" {message}"));
        assert_eq!(actions, [Action::Log(message)]);
    }
}

#[test]
fn ac_6_new_episode_keeps_its_mark_and_nothing_is_saved() {
    let mut library = library();
    library.podcasts[0].episodes[0].state.new = true;
    let mut tui = episodes(library);
    let before = tui.rows();
    assert_eq!(tui.row(3), marked_row('●', "E1", ""));

    // Each step checks that it saves nothing.
    open(&mut tui, "E1");
    assert_eq!(tui.send(loaded("E1", Ok(Some("About E1")))), []);
    assert_eq!(tui.send(ESC), []);

    assert_eq!(tui.rows(), before);
}

// The dialog

#[test]
fn fr_3_long_title_is_cut() {
    for (title, shown) in [
        ("a".repeat(72), "a".repeat(72)),
        ("a".repeat(73), format!("{}…", "a".repeat(71))),
        ("a\tb".to_owned(), "a b".to_owned()),
    ] {
        let mut library = library();
        library.podcasts[0].episodes[0].title = title;
        let mut tui = episodes(library);
        assert_eq!(tui.send(key('i')), [load("E1")]);
        assert_dialog(&tui, &shown, &[LOADING]);
    }
}

/// C-9: the dialog keeps its size, its text and the first visible row, and stays in the center.
#[test]
fn fr_3_dialog_is_centered_after_a_resize() {
    let mut tui = showing(&numbers(1, 40).join("\n"));
    tui.send(key('j'));
    tui.resize(100, 30);

    // 12 columns and 6 rows are free on each side.
    assert_eq!(columns(&tui, 7, 13, 88), panel_top("E1", 76));
    assert_eq!(columns(&tui, 8, 13, 88), panel_row("2", 76));
    assert_eq!(columns(&tui, 22, 13, 88), panel_row("16", 76));
    assert_eq!(columns(&tui, 23, 13, 88), panel_row(KEYS, 76));
    let bottom = format!("╰{}╯", "─".repeat(74));
    assert_eq!(columns(&tui, 24, 13, 88), bottom);

    tui.resize(80, 24);
    assert_numbers(&tui, 2);
}

// Which text

#[test]
fn ac_7_rss_uses_content_encoded_before_description() {
    let short = "<description>short</description>";
    let long = "<content:encoded><![CDATA[<p>long</p>]]></content:encoded>";
    let empty = "<content:encoded><![CDATA[<p> </p>]]></content:encoded>";
    for (content, expected) in [
        (format!("{short}{long}"), "long"),
        (short.to_owned(), "short"),
        (format!("{empty}{short}"), "short"),
    ] {
        assert_eq!(
            description(&rss(&content)).as_deref(),
            Some(expected),
            "{content}"
        );
    }
}

#[test]
fn ac_7_atom_uses_content_before_summary() {
    let summary = "<summary>short</summary>";
    let html = "<content type=\"html\">&lt;p&gt;long&lt;/p&gt;</content>";
    let xhtml = "<content type=\"xhtml\"><div xmlns=\"http://www.w3.org/1999/xhtml\">\
                 <p>long</p></div></content>";
    for (content, expected) in [
        (format!("{summary}{html}"), "long"),
        (format!("{summary}{xhtml}"), "long"),
        (summary.to_owned(), "short"),
    ] {
        assert_eq!(
            description(&atom(&content)).as_deref(),
            Some(expected),
            "{content}"
        );
    }
}

#[test]
fn ac_7_unknown_id_and_entry_without_a_description_give_none() {
    let feed = rss("<description>text</description>");
    assert_eq!(parse_description(URL, feed.as_bytes(), "E2"), Ok(None));
    assert_eq!(description(&rss("")), None);
    assert_eq!(description(&atom("")), None);
}

#[test]
fn ac_7_first_entry_with_the_id_counts() {
    let items = ["1", "2"].map(|text| rss_item(&format!("<description>{text}</description>")));
    assert_eq!(
        description(&rss_items(&items.concat())).as_deref(),
        Some("1")
    );
}

// From HTML to text

/// The HTML of the spec, whose references are escaped twice: `&amp;eacute;` becomes `&eacute;`,
/// and that becomes `\u{e9}`.
#[test]
fn ac_8_tags_comments_scripts_and_references() {
    assert_shown(
        "<p>A &amp; <b>B</b></p><!-- x --><script>y</script><p>C<br>D&eacute;</p>",
        &["A & B", "", "C", "D\u{e9}"],
    );
    assert_shown("1 < 2 &nope;", &["1 < 2 &nope;"]);
    assert_shown("&amp;lt;", &["&lt;"]);
}

#[test]
fn ac_9_list_items_have_a_bullet() {
    assert_shown(
        "Links:<ul><li><p>One</p></li><li>Two</li></ul>End",
        &["Links:", "", "• One", "", "• Two", "", "End"],
    );
}

#[test]
fn ac_10_line_breaks_in_the_source() {
    assert_shown(
        "One\r\nTwo\n\n\n\nThree  <b>x</b>\n",
        &["One", "Two", "", "Three x"],
    );
    assert_shown("<p>One\nTwo</p>", &["One Two"]);
}

#[test]
fn ac_11_control_characters_are_spaces() {
    assert_shown("a\tb\x1bc", &["a b c"]);
}

// Reading

#[test]
fn ac_12_long_text_goes_on_in_the_next_row() {
    let words = |count| vec!["abcd"; count].join(" ");
    assert_shown(&"abcd ".repeat(20), &[&words(14), &words(6)]);
    assert_shown(&"あ".repeat(40), &[&"あ".repeat(36), &"あ".repeat(4)]);
    assert_shown(&"a".repeat(100), &[&"a".repeat(72), &"a".repeat(28)]);
}

#[test]
fn ac_13_keys_scroll_the_text() {
    let mut tui = showing(&numbers(1, 40).join("\n"));
    assert_numbers(&tui, 1);
    for (code, first) in [
        (KeyCode::Char('j'), 2),
        (KeyCode::PageDown, 17),
        (KeyCode::End, 26),
        (KeyCode::Char('j'), 26),
        (KeyCode::Char('k'), 25),
        (KeyCode::Home, 1),
        // The other keys of FR-19, and the stop at the first row.
        (KeyCode::Char('k'), 1),
        (KeyCode::Up, 1),
        (KeyCode::PageUp, 1),
        (KeyCode::Down, 2),
        (KeyCode::Down, 3),
        (KeyCode::Up, 2),
        (KeyCode::PageDown, 17),
        (KeyCode::PageDown, 26),
        (KeyCode::PageUp, 11),
        (KeyCode::PageUp, 1),
    ] {
        assert_eq!(tui.send(press(code)), [], "{code:?}");
        assert_numbers(&tui, first);
    }
}

#[test]
fn ac_13_text_of_15_rows_does_not_move() {
    let mut fifteen = showing(&numbers(1, 15).join("\n"));
    assert_numbers(&fifteen, 1);
    for mut tui in [loading(), showing("About E1")] {
        assert_scroll_keys_ignored(&mut tui);
    }
    assert_scroll_keys_ignored(&mut fifteen);
}

#[track_caller]
fn assert_scroll_keys_ignored(tui: &mut Tui) {
    for code in [
        KeyCode::Char('j'),
        KeyCode::Down,
        KeyCode::PageDown,
        KeyCode::End,
        KeyCode::Char('k'),
        KeyCode::Up,
        KeyCode::PageUp,
        KeyCode::Home,
    ] {
        assert_ignored(tui, press(code));
    }
}

/// The rows on the screen count, not those of the description.
#[test]
fn fr_19_wrapped_rows_scroll() {
    let mut tui = showing(&format!("{} end", "a".repeat(72 * 15)));
    let full = "a".repeat(72);
    assert_dialog(&tui, "E1", &[full.as_str(); 15]);
    tui.send(press(KeyCode::End));
    let mut rows = [full.as_str(); 15];
    rows[14] = "end";
    assert_dialog(&tui, "E1", &rows);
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
fn assert_language(language: &str, loading: &str, none: &str, keys: &str) {
    let config = Config::parse(&format!("language = \"{language}\"")).unwrap();
    let mut tui = Tui::new(80, 24, config, library());
    tui.send(ENTER);
    assert_eq!(tui.send(key('i')), [load("E1")]);
    assert_dialog_with(&tui, "E1", &[loading], keys);
    tui.send(loaded("E1", Ok(None)));
    assert_dialog_with(&tui, "E1", &[none], keys);
}

#[test]
fn ac_15_dialog_in_japanese() {
    assert_language(
        "ja",
        "読み込み中...",
        "説明はありません",
        "j/k: スクロール  Esc: 閉じる",
    );
}

#[test]
fn fr_4_dialog_in_simplified_chinese() {
    assert_language("zh-CN", "正在加载...", "没有简介", "j/k: 滚动  Esc: 关闭");
}

// The worker

/// Answers one request on 127.0.0.1 and returns the URL for it.
fn serve(status: &'static str, body: Vec<u8>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/rss", listener.local_addr().unwrap());
    thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let request = BufReader::new(stream.try_clone().unwrap());
        // The request ends with an empty line.
        for line in request.lines() {
            if line.unwrap().is_empty() {
                break;
            }
        }
        let length = body.len();
        let head =
            format!("HTTP/1.1 {status}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n");
        // The client may close the connection before it has read everything.
        let _ = stream
            .write_all(head.as_bytes())
            .and_then(|()| stream.write_all(&body));
    });
    url
}

/// The result of the worker for the description of `E1` in the feed that the server answers with.
#[track_caller]
fn load_from_server(
    name: &str,
    status: &'static str,
    body: Vec<u8>,
) -> Result<Option<String>, LoadError> {
    let dir = TempDir::new(name);
    fs::create_dir_all(dir.data_dir()).unwrap();
    let url = serve(status, body);
    let (sender, events) = channel();
    let mut worker = BackgroundWorker::new(dir.data_dir(), None, sender);

    worker.start(Action::LoadDescription {
        url: url.clone(),
        id: "E1".to_owned(),
    });

    let event = events.recv_timeout(TIMEOUT).unwrap().unwrap();
    let Event::DescriptionLoaded {
        url: loaded,
        id,
        result,
    } = event
    else {
        panic!("{event:?}");
    };
    assert_eq!((loaded, id), (url, "E1".to_owned()));
    result
}

#[test]
fn ac_16_worker_loads_the_description() {
    let feed = rss("<description>About E1</description>");
    let result = load_from_server("ac_16", "200 OK", feed.into());
    assert_eq!(result, Ok(Some("About E1".to_owned())));
}

#[test]
fn ac_16_worker_reports_an_error_status() {
    // The status counts, even with a feed as content.
    let feed = rss("<description>About E1</description>");
    let result = load_from_server("ac_16_404", "404 Not Found", feed.into());
    assert_eq!(result, Err(LoadError::Status(404)));
}

#[test]
fn fr_7_feed_larger_than_20_mb_fails() {
    let result = load_from_server("fr_7", "200 OK", vec![b'x'; 20_000_001]);
    assert!(matches!(result, Err(LoadError::Other(_))), "{result:?}");
}
