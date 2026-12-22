//! Acceptance tests of `specs/feed-subscription/requirement.md`.

mod common;

use std::fs;
use std::io::{self, BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::mpsc::channel;
use std::thread;
use std::time::Duration;

#[cfg(target_os = "linux")]
use common::pty::Pty;
use common::{
    BACKSPACE, CTRL_C, ENTER, ESC, FakeWorker, HELP, HELP_JA, HELP_ZH_CN, MAIN, TempDir, Tui,
    assert_dialog, assert_help, assert_no_dialog, assert_one_line, columns, episode, file_names,
    fixture, key, list_row, panel_row, panel_top, podcast, press, stderr,
};
use poc::{
    Action, App, BackgroundWorker, Config, Event, Library, LoadError, Podcast, Screen, Signal,
    Worker, append_log, load_feed, load_library, lock_data, parse_feed, prepare_log, run,
    save_library,
};
use ratatui::crossterm::event::KeyCode;
use ratatui::layout::Size;

const RSS: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/specs/feed-subscription/feed.xml"
));
const ATOM: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/specs/feed-subscription/atom.xml"
));

const URL: &str = "https://c.example/rss";
/// The hints of the Podcasts tab without podcasts (easy-controls FR-2).
const HINTS: &str = " ? Help  q Quit  a Add";

/// Longer than any request on 127.0.0.1 takes.
const TIMEOUT: Duration = Duration::from_secs(30);

fn alpha() -> Podcast {
    let episodes = vec![
        episode("A3", "2026-12-03"),
        episode("A2", "2026-12-02"),
        episode("A1", "2026-12-01"),
    ];
    podcast("https://a.example/feed", "Alpha", episodes)
}

fn beta() -> Podcast {
    let episodes = vec![episode("B1", "2026-12-01")];
    podcast("https://b.example/feed", "Beta", episodes)
}

fn library_a() -> Library {
    Library {
        podcasts: vec![alpha(), beta()],
        ..Library::default()
    }
}

/// `count` podcasts with the titles `P1`, `P2` and so on.
fn many_podcasts(count: usize) -> Library {
    let podcasts = (1..=count)
        .map(|n| {
            let url = format!("https://p{n}.example/");
            podcast(&url, &format!("P{n}"), vec![episode("E", "")])
        })
        .collect();
    Library {
        podcasts,
        ..Library::default()
    }
}

fn empty() -> Tui {
    Tui::with_library(Library::default())
}

/// The end of loading the feed at [`URL`].
fn loaded(result: Result<Podcast, LoadError>) -> Event {
    Event::FeedLoaded {
        url: URL.to_owned(),
        result,
    }
}

/// Adds `url` with the dialog, and returns the actions.
#[track_caller]
fn add(tui: &mut Tui, url: &str) -> Vec<Action> {
    assert_eq!(tui.send(key('a')), []);
    assert_eq!(tui.type_text(url), []);
    tui.send(ENTER)
}

/// The app after adding `feed.xml`, and the library that it saved.
#[track_caller]
fn with_gamma() -> (Tui, Library) {
    let mut tui = empty();
    add(&mut tui, URL);
    let gamma = parse_feed(URL, RSS.as_bytes()).unwrap();
    let mut actions = tui.send(loaded(Ok(gamma)));
    let Some(Action::SaveLibrary(library)) = actions.pop() else {
        panic!("the library is not saved");
    };
    assert_eq!(actions, []);
    (tui, library)
}

#[track_caller]
fn assert_input(tui: &Tui, input: &str) {
    assert_dialog(tui, "Add podcast", input, "Enter: OK  Esc: Cancel");
}

#[test]
fn ac_1_a_opens_the_input_dialog_and_esc_closes_it() {
    let mut tui = empty();

    assert_eq!(tui.send(key('a')), []);
    assert_input(&tui, "");
    // Nothing else on the screen changes.
    let (rows, main) = (tui.rows(), fixture(MAIN));
    assert_eq!(rows[..10], main[..10]);
    assert_eq!(rows[14..], main[14..]);

    assert_eq!(tui.send(ESC), []);
    assert_eq!(tui.rows(), main);
}

#[test]
fn ac_1_cancelled_input_is_not_kept() {
    let mut tui = empty();
    tui.send(key('a'));
    tui.type_text("abc");
    tui.send(ESC);
    tui.send(key('a'));
    assert_input(&tui, "");
}

#[test]
fn fr_1_a_does_nothing_in_the_episode_list() {
    let mut tui = Tui::with_library(library_a());
    tui.send(ENTER);
    let before = tui.rows();
    assert_eq!(tui.send(key('a')), []);
    assert_eq!(tui.rows(), before);
}

/// A full-width character that the dialog covers by half is not shown, so the border stays whole.
#[test]
fn c_11_dialog_over_full_width_characters_keeps_its_border() {
    let podcasts = (1..=12)
        .map(|n| {
            podcast(
                &format!("https://p{n}.example/"),
                "a語語語語",
                vec![episode("E", "")],
            )
        })
        .collect();
    let mut tui = Tui::with_library(Library {
        podcasts,
        ..Library::default()
    });
    tui.send(key('a'));
    let row = format!(
        "│   a語語 {}{}1 │",
        panel_top("Add podcast", 60),
        " ".repeat(7)
    );
    assert_eq!(tui.row(11), row);
}

#[test]
fn ac_2_invalid_url_keeps_the_dialog_open() {
    for text in ["abc", "ftp://a.example/x", "https://"] {
        let mut tui = empty();

        let actions = add(&mut tui, text);

        assert_eq!(tui.row(24), format!(" Invalid feed URL: {text}"));
        assert_input(&tui, text);
        // The spec leaves open whether this message also goes to the log.
        assert!(
            actions
                .iter()
                .all(|action| matches!(action, Action::Log(_))),
            "{actions:?}"
        );
    }
}

#[test]
fn ac_2_empty_input_does_nothing() {
    for text in ["", "  "] {
        let mut tui = empty();
        assert_eq!(add(&mut tui, text), [], "{text:?}");
        assert_eq!(tui.row(24), HINTS);
        assert_input(&tui, text);
    }
}

#[test]
fn c_14_message_goes_away_at_the_next_key() {
    let mut tui = empty();
    add(&mut tui, "abc");
    tui.send(key('d'));
    assert_eq!(tui.row(24), HINTS);
    assert_input(&tui, "abcd");
}

#[test]
fn ac_3_subscribed_url_is_not_requested() {
    for url in ["https://a.example/feed", " https://a.example/feed "] {
        let mut tui = Tui::with_library(library_a());
        assert_eq!(add(&mut tui, url), []);
        assert_eq!(tui.row(24), " Already subscribed: Alpha");
        assert_no_dialog(&tui);
    }
}

/// The user can add a URL again while its first request still runs.
#[test]
fn fr_3_feed_that_is_loaded_twice_is_listed_once() {
    let mut tui = empty();
    add(&mut tui, URL);
    add(&mut tui, URL);
    let gamma = parse_feed(URL, RSS.as_bytes()).unwrap();
    tui.send(loaded(Ok(gamma.clone())));
    tui.send(loaded(Ok(gamma)));
    assert_eq!(tui.row(3), list_row("Gamma 日本語", "3"));
    assert_eq!(tui.row(4), panel_row("", 80));
}

#[test]
fn ac_4_rss_feed_is_loaded_and_added() {
    let mut tui = empty();

    let actions = add(&mut tui, " https://c.example/rss ");
    assert_eq!(actions, [Action::LoadFeed(URL.to_owned())]);
    assert_eq!(tui.row(24), " Loading https://c.example/rss");
    assert_no_dialog(&tui);

    let gamma = parse_feed(URL, RSS.as_bytes()).unwrap();
    let library = Library {
        podcasts: vec![gamma.clone()],
        ..Library::default()
    };
    let actions = tui.send(loaded(Ok(gamma)));
    assert_eq!(actions, [Action::SaveLibrary(library)]);
    assert_eq!(tui.row(24), " Subscribed: Gamma 日本語");
    assert_eq!(tui.row(3), list_row("Gamma 日本語", "3"));
}

#[test]
fn ac_4_rss_entries_become_episodes() {
    let gamma = parse_feed(URL, RSS.as_bytes()).unwrap();
    assert_eq!(gamma.url, URL);
    assert_eq!(gamma.title, "Gamma 日本語");
    let episodes: Vec<(&str, &str)> = gamma
        .episodes
        .iter()
        .map(|episode| (episode.id.as_str(), episode.audio_url.as_str()))
        .collect();
    assert_eq!(
        episodes,
        [
            ("g4", "https://c.example/4.m4a"),
            ("g1", "https://c.example/1.mp3"),
            ("g2", "https://c.example/2.mp3"),
        ]
    );
}

#[test]
fn fr_5_podcast_is_added_at_the_end() {
    let mut tui = Tui::with_library(library_a());
    add(&mut tui, URL);
    tui.send(loaded(Ok(podcast(URL, "Aaa", vec![episode("E", "")]))));
    assert_eq!(tui.row(3), list_row("Alpha", "3"));
    assert_eq!(tui.row(4), list_row("Beta", "1"));
    assert_eq!(tui.row(5), list_row("Aaa", "1"));
    assert_eq!(tui.selected_rows(), [3]);
}

#[test]
fn ac_5_atom_feed_is_added() {
    let mut tui = empty();
    add(&mut tui, URL);
    tui.send(loaded(parse_feed(URL, ATOM.as_bytes())));
    assert_eq!(tui.row(24), " Subscribed: Delta");
    assert_eq!(tui.row(3), list_row("Delta", "1"));
    tui.send(ENTER);
    assert_eq!(tui.row(3), list_row("Only one", "2026-12-01"));
}

#[test]
fn ac_6_feed_that_cannot_be_loaded_is_reported() {
    let no_audio = "<rss version=\"2.0\"><channel><title>T</title></channel></rss>";
    for (result, reason) in [
        (Err(LoadError::Status(404)), "HTTP 404"),
        (parse_feed(URL, b"<html></html>"), "not an RSS or Atom feed"),
        (parse_feed(URL, no_audio.as_bytes()), "no audio episodes"),
        (Err(LoadError::Other("timeout: x".to_owned())), "timeout: x"),
    ] {
        let mut tui = empty();
        add(&mut tui, URL);

        let actions = tui.send(loaded(result));

        let message = format!("Cannot load {URL}: {reason}");
        assert_eq!(tui.row(24), format!(" {message}"));
        assert_eq!(tui.row(3), panel_row("No podcasts yet", 80));
        // C-27: the error also goes to the log.
        assert_eq!(actions, [Action::Log(message)]);
    }
}

/// Answers one request on 127.0.0.1 and returns the URL for it.
fn serve(status: &'static str, body: Vec<u8>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/feed", listener.local_addr().unwrap());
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

#[test]
fn ac_4_feed_is_loaded_from_a_server() {
    let url = serve("200 OK", RSS.into());
    let podcast = load_feed(&url, TIMEOUT).unwrap();
    assert_eq!(podcast, parse_feed(&url, RSS.as_bytes()).unwrap());
}

#[test]
fn ac_6_error_status_of_a_server_is_reported() {
    for (status, code) in [("404 Not Found", 404), ("500 Internal Server Error", 500)] {
        // The status counts, even with a feed as content.
        let url = serve(status, RSS.into());
        assert_eq!(load_feed(&url, TIMEOUT), Err(LoadError::Status(code)));
    }
}

#[test]
fn fr_7_message_of_the_http_library_is_the_reason() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/feed", listener.local_addr().unwrap());
    // Closes every connection without an answer.
    thread::spawn(move || listener.incoming().for_each(drop));
    let error = load_feed(&url, TIMEOUT).unwrap_err();
    let LoadError::Other(message) = error else {
        panic!("{error:?}");
    };
    assert_ne!(message, "");
}

#[test]
fn fr_8_feed_of_20_mb_is_read_and_a_larger_one_fails() {
    let url = serve("200 OK", vec![b'x'; 20_000_000]);
    assert_eq!(load_feed(&url, TIMEOUT), Err(LoadError::NotAFeed));

    let url = serve("200 OK", vec![b'x'; 20_000_001]);
    let error = load_feed(&url, TIMEOUT).unwrap_err();
    assert!(matches!(error, LoadError::Other(_)), "{error:?}");
}

/// The server never answers, so the result does not depend on how fast the test runs.
#[test]
fn fr_8_request_without_an_answer_fails_after_the_timeout() {
    // The system accepts the connection; nothing reads the request.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/feed", listener.local_addr().unwrap());
    let error = load_feed(&url, Duration::from_millis(50)).unwrap_err();
    assert!(matches!(error, LoadError::Other(_)), "{error:?}");
}

#[test]
fn ac_7_podcast_list() {
    let tui = Tui::with_library(library_a());
    assert_eq!(tui.row(2), panel_top("Podcasts", 80));
    assert_eq!(tui.row(3), list_row("Alpha", "3"));
    assert_eq!(tui.row(4), list_row("Beta", "1"));
    assert_eq!(tui.row(5), panel_row("", 80));
    assert_eq!(tui.selected_rows(), [3]);
}

#[test]
fn c_24_long_title_is_cut_before_the_right_hand_text() {
    let long = "あ".repeat(40);
    let library = Library {
        podcasts: vec![podcast(URL, &long, vec![episode("E", "")])],
        ..Library::default()
    };
    let tui = Tui::with_library(library);
    // 71 cells are free for the title: 35 full-width characters and the ellipsis.
    let title = format!("{}…", "あ".repeat(35));
    assert_eq!(tui.row(3), list_row(&title, "1"));
}

/// `Line::width` and the number of characters are not the width of all these texts.
#[test]
fn c_24_right_hand_text_ends_at_column_78_for_every_script() {
    for (word, shown) in [("ﾗｼﾞｵ", "ラジオ"), ("لا", "لا"), ("👨‍👩‍👧", "👨‍👩‍👧")]
    {
        for count in [1, 40] {
            let title = word.repeat(count);
            let library = Library {
                podcasts: vec![podcast(URL, &title, vec![episode("E", "")])],
                ..Library::default()
            };
            let mut tui = Tui::with_library(library);
            let row = tui.row(3);
            assert_eq!(columns(&tui, 3, 76, 80), "  1 │", "{row}");
            assert!(count > 1 || row == list_row(shown, "1"), "{row}");
            assert!(count == 1 || row.contains('…'), "{row}");

            tui.send(key('x'));
            assert_eq!(columns(&tui, 12, 70, 70), "│", "{}", tui.row(12));
            tui.send(ESC);
            tui.send(ENTER);
            let top = tui.row(2);
            assert_eq!(columns(&tui, 2, 78, 80).chars().last(), Some('╮'), "{top}");
            assert!(count > 1 || top == panel_top(shown, 80), "{top}");
            assert!(count == 1 || top.contains('…'), "{top}");
        }
    }
}

#[test]
fn c_26_titles_are_shown_in_their_normal_form_and_saved_unchanged() {
    for (title, shown) in [
        ("ﾗｼﾞｵ", "ラジオ"),
        ("カﾞ full", "ガ full"),
        ("か\u{3099}", "が"),
        ("🎙\u{fe0f} Talk", "🎙 Talk"),
        ("ＡＢＣ①", "ＡＢＣ①"),
    ] {
        let mut tui = empty();
        add(&mut tui, URL);
        let new = podcast(URL, title, vec![episode(title, "")]);
        let actions = tui.send(loaded(Ok(new.clone())));
        let podcasts = vec![new];
        assert_eq!(
            actions,
            [Action::SaveLibrary(Library {
                podcasts,
                ..Library::default()
            })]
        );
        assert_eq!(tui.row(24), format!(" Subscribed: {shown}"));
        assert_eq!(tui.row(3), list_row(shown, "1"));
        tui.send(ENTER);
        assert_eq!(tui.row(2), panel_top(shown, 80));
        assert_eq!(tui.row(3), list_row(shown, ""));
    }
}

#[test]
fn ac_8_episodes_are_shown_newest_first() {
    let (mut tui, _) = with_gamma();

    assert_eq!(tui.send(ENTER), []);
    assert_eq!(tui.row(2), panel_top("Gamma 日本語", 80));
    assert_eq!(tui.row(3), list_row("Third", "2026-12-03"));
    assert_eq!(tui.row(4), list_row("First", "2026-12-01"));
    assert_eq!(tui.row(5), list_row("No date", ""));
    assert_eq!(tui.row(6), panel_row("", 80));
    assert_eq!(tui.selected_rows(), [3]);

    assert_eq!(tui.send(ESC), []);
    assert_eq!(tui.row(2), panel_top("Podcasts", 80));
    assert_eq!(tui.row(3), list_row("Gamma 日本語", "3"));
}

#[test]
fn fr_10_esc_goes_back_to_the_same_podcast() {
    let mut tui = Tui::with_library(library_a());
    tui.send(key('j'));
    tui.send(ENTER);
    assert_eq!(tui.row(2), panel_top("Beta", 80));
    tui.send(ESC);
    assert_eq!(tui.row(2), panel_top("Podcasts", 80));
    assert_eq!(tui.selected_rows(), [4]);
}

#[test]
fn ac_9_selection_stops_at_both_ends() {
    let down = || press(KeyCode::Down);
    let up = || press(KeyCode::Up);
    for keys in [[key('j'), key('j'), key('k')], [down(), down(), up()]] {
        let mut tui = Tui::with_library(library_a());
        let selected: Vec<_> = keys
            .into_iter()
            .map(|key| {
                tui.send(key);
                tui.selected_rows()
            })
            .collect();
        assert_eq!(selected, [[4], [4], [3]]);
        tui.send(key('k'));
        assert_eq!(tui.selected_rows(), [3]);
    }
}

#[test]
fn ac_9_list_scrolls_to_the_selected_item() {
    let mut tui = Tui::with_library(many_podcasts(30));
    let assert_selected = |tui: &Tui, title: &str| {
        let selected = tui.selected_rows();
        assert_eq!(selected.len(), 1, "{title}");
        assert_eq!(tui.row(selected[0].into()), list_row(title, "1"));
    };

    tui.type_text(&"j".repeat(20));
    assert_selected(&tui, "P21");
    tui.type_text(&"j".repeat(20));
    assert_selected(&tui, "P30");
    tui.type_text(&"k".repeat(40));
    assert_selected(&tui, "P1");
    assert_eq!(tui.selected_rows(), [3]);
}

#[test]
fn c_5_episode_list_has_a_selection_too() {
    let mut tui = Tui::with_library(library_a());
    tui.send(ENTER);
    tui.type_text("jjjj");
    assert_eq!(tui.selected_rows(), [5]);
    tui.send(key('k'));
    assert_eq!(tui.selected_rows(), [4]);
}

#[test]
fn c_9_resize_keeps_the_selection_and_the_dialog() {
    let mut tui = Tui::with_library(library_a());
    tui.send(key('j'));
    tui.resize(100, 30);
    assert_eq!(tui.selected_rows(), [4]);
    tui.send(key('a'));
    tui.type_text("ab");
    tui.resize(79, 24);
    // C-8: this key does nothing on a small terminal.
    tui.send(key('c'));
    tui.resize(80, 24);
    assert_input(&tui, "ab");
    assert_eq!(tui.selected_rows(), [4]);
}

#[test]
fn ac_10_n_and_esc_keep_the_podcast() {
    for cancel in [key('n'), ESC] {
        let mut tui = Tui::with_library(library_a());

        assert_eq!(tui.send(key('x')), []);
        assert_dialog(&tui, "Remove podcast", "Remove \"Alpha\"?", "y: Yes  n: No");

        assert_eq!(tui.send(cancel), []);
        assert_no_dialog(&tui);
        assert_eq!(tui.row(3), list_row("Alpha", "3"));
        assert_eq!(tui.row(4), list_row("Beta", "1"));
    }
}

#[test]
fn c_2_other_keys_do_nothing_in_the_confirmation() {
    let mut tui = Tui::with_library(library_a());
    tui.send(key('x'));
    let before = tui.rows();
    for event in [key('q'), key('?'), key('2'), key('j'), key('a'), ENTER] {
        assert_eq!(tui.send(event), []);
        assert_eq!(tui.rows(), before);
    }
}

#[test]
fn fr_12_only_the_title_in_a_long_question_is_cut() {
    let title = "0123456789".repeat(7);
    let library = Library {
        podcasts: vec![podcast(URL, &title, vec![episode("E", "")])],
        ..Library::default()
    };
    let mut tui = Tui::with_library(library);
    tui.send(key('x'));
    // 56 cells are free inside the dialog.
    let question = format!("Remove \"{}…\"?", &title[..45]);
    assert_dialog(&tui, "Remove podcast", &question, "y: Yes  n: No");
}

#[test]
fn fr_12_x_without_a_podcast_does_nothing() {
    let mut tui = empty();
    assert_eq!(tui.send(key('x')), []);
    assert_eq!(tui.rows(), fixture(MAIN));
}

#[test]
fn ac_11_confirming_removes_the_podcast() {
    let dir = TempDir::new("ac_11");
    fs::create_dir_all(dir.data_dir()).unwrap();
    let mut tui = Tui::with_library(library_a());
    tui.send(key('x'));

    let actions = tui.send(key('y'));

    assert_eq!(tui.row(24), " Removed: Alpha");
    assert_no_dialog(&tui);
    assert_eq!(tui.row(3), list_row("Beta", "1"));
    assert_eq!(tui.row(4), panel_row("", 80));
    assert_eq!(tui.selected_rows(), [3]);
    let only_beta = Library {
        podcasts: vec![beta()],
        ..Library::default()
    };
    assert_eq!(actions, [Action::SaveLibrary(only_beta.clone())]);
    start_and_finish(&dir, actions);
    assert_eq!(load_library(&dir.data_dir()), Ok(only_beta));
}

#[test]
fn fr_13_selection_goes_to_the_next_podcast_or_the_last_one() {
    let mut tui = Tui::with_library(many_podcasts(3));
    tui.type_text("jxy");
    assert_eq!(tui.row(4), list_row("P3", "1"));
    assert_eq!(tui.selected_rows(), [4]);
    tui.type_text("xy");
    assert_eq!(tui.row(3), list_row("P1", "1"));
    assert_eq!(tui.selected_rows(), [3]);
    tui.type_text("xy");
    assert_eq!(tui.row(3), panel_row("No podcasts yet", 80));
    assert_eq!(tui.selected_rows(), [0_u16; 0]);
}

/// Gives `actions` to the real worker, finishes it and returns the events that it sent.
fn start_and_finish(dir: &TempDir, actions: Vec<Action>) -> Vec<Event> {
    let (sender, events) = channel();
    let mut worker = BackgroundWorker::new(dir.data_dir(), None, sender);
    for action in actions {
        worker.start(action);
    }
    worker.finish();
    events.try_iter().map(Result::unwrap).collect()
}

#[test]
fn ac_12_library_is_there_after_a_restart() {
    let dir = TempDir::new("ac_12");
    fs::create_dir_all(dir.data_dir()).unwrap();
    let (mut before, library) = with_gamma();
    let events = start_and_finish(&dir, vec![Action::SaveLibrary(library)]);
    assert!(events.is_empty(), "{events:?}");

    let mut after = Tui::with_library(load_library(&dir.data_dir()).unwrap());

    // The first key also removes the message of the first run.
    for event in [|| key('j'), || ENTER] {
        before.send(event());
        after.send(event());
        assert_eq!(after.rows(), before.rows());
    }
    assert_eq!(after.row(3), list_row("Third", "2026-12-03"));
}

#[test]
fn fr_14_last_save_wins_and_leaves_no_temporary_file() {
    let dir = TempDir::new("fr_14");
    dir.write_library("old");
    let actions = [
        library_a(),
        many_podcasts(50),
        library_a(),
        many_podcasts(2),
    ];
    let actions = actions.map(Action::SaveLibrary).into();

    let events = start_and_finish(&dir, actions);

    assert!(events.is_empty(), "{events:?}");
    assert_eq!(load_library(&dir.data_dir()), Ok(many_podcasts(2)));
    assert_eq!(file_names(&dir.data_dir()), ["library.json"]);
}

#[test]
fn fr_14_worker_keeps_the_error_of_the_last_save() {
    let dir = TempDir::new("fr_14_last");
    let save_error = || {
        let mut worker = BackgroundWorker::new(dir.data_dir(), None, channel().0);
        worker.start(Action::SaveLibrary(library_a()));
        worker.finish();
        worker.save_error().map(str::to_owned)
    };
    // The directory does not exist yet.
    assert!(save_error().is_some());
    fs::create_dir_all(dir.data_dir()).unwrap();
    assert_eq!(save_error(), None);
}

#[test]
fn fr_14_failed_save_is_sent_as_an_event() {
    let dir = TempDir::new("fr_14_failed");
    // A directory in place of the file makes the rename fail.
    fs::create_dir_all(dir.data_dir().join("library.json/x")).unwrap();
    assert!(save_library(&dir.data_dir(), &library_a()).is_err());

    let events = start_and_finish(&dir, vec![Action::SaveLibrary(library_a())]);

    let [Event::SaveFailed(reason)] = &events[..] else {
        panic!("{events:?}");
    };
    assert_ne!(reason, "");
}

/// The user must learn that the last change is lost, although the screen is gone (C-22, C-23).
#[cfg(target_os = "linux")]
#[test]
fn fr_14_failed_save_at_the_end_is_written_to_stderr() {
    let dir = TempDir::new("fr_14_exit");
    let mut pty = Pty::start(&dir);
    pty.wait_for("Quit");
    // A directory in place of the file makes the rename fail.
    fs::create_dir_all(dir.data_dir().join("library.json/x")).unwrap();
    // The new volume is saved.
    pty.send(b"-q");

    let (output, status) = pty.finish();

    assert_eq!(status.code(), Some(1), "{output:?}");
    let (_, after) = output.rsplit_once("\x1b[?1049l").unwrap();
    let message = after.find("poc: ").map(|start| &after[start..]);
    let message = message.unwrap_or_else(|| panic!("{output:?}"));
    assert_one_line(message, "poc: Cannot save library: ");
}

#[test]
fn fr_4_worker_loads_the_feed_in_the_background() {
    let dir = TempDir::new("fr_4");
    fs::create_dir_all(dir.data_dir()).unwrap();
    let url = serve("200 OK", RSS.into());
    let (sender, events) = channel();
    let mut worker = BackgroundWorker::new(dir.data_dir(), None, sender);

    worker.start(Action::LoadFeed(url.clone()));

    let event = events.recv().unwrap().unwrap();
    let Event::FeedLoaded {
        url: loaded,
        result,
    } = event
    else {
        panic!("{event:?}");
    };
    assert_eq!(loaded, url);
    assert_eq!(result, parse_feed(&url, RSS.as_bytes()));
}

#[test]
fn ac_13_failed_save_is_reported() {
    let mut tui = Tui::with_library(library_a());
    tui.type_text("xy");

    let actions = tui.send(Event::SaveFailed("disk full".to_owned()));

    assert_eq!(tui.row(24), " Cannot save library: disk full");
    let message = "Cannot save library: disk full".to_owned();
    assert_eq!(actions, [Action::Log(message)]);
    tui.send(key('j'));
    assert_eq!(tui.row(3), list_row("Beta", "1"));
}

#[test]
fn ac_14_unsupported_version_stops_the_start() {
    let dir = TempDir::new("ac_14_version");
    let path = dir.write_library(r#"{"version": 2}"#);
    assert_eq!(
        stderr(&mut dir.poc(), 1),
        format!("poc: {path}: unsupported version 2\n")
    );
    assert_eq!(fs::read_to_string(path).unwrap(), r#"{"version": 2}"#);
}

#[test]
fn ac_14_library_that_is_not_valid_stops_the_start() {
    let dir = TempDir::new("ac_14_invalid");
    for content in [&b"{"[..], b"", b"\xff"] {
        let path = dir.write_library(content);
        assert_one_line(&stderr(&mut dir.poc(), 1), &format!("poc: {path}: "));
        assert_eq!(fs::read(path).unwrap(), content);
    }
}

#[cfg(target_os = "linux")]
#[test]
fn fr_16_library_that_cannot_be_read_stops_the_start() {
    let dir = TempDir::new("fr_16");
    let path = dir.data_dir().join("library.json");
    fs::create_dir_all(&path).unwrap();
    assert_eq!(
        stderr(&mut dir.poc(), 1),
        format!("poc: {}: Is a directory (os error 21)\n", path.display())
    );
}

#[test]
fn fr_15_missing_library_is_empty() {
    let dir = TempDir::new("fr_15");
    fs::create_dir_all(dir.data_dir()).unwrap();
    assert_eq!(load_library(&dir.data_dir()), Ok(Library::default()));
}

#[test]
fn ac_15_second_program_stops() {
    let dir = TempDir::new("ac_15");
    let lock = lock_data(&dir.data_dir()).unwrap();
    assert_eq!(stderr(&mut dir.poc(), 1), "poc: already running\n");
    drop(lock);
    // The terminal is checked last, so the lock is free now.
    assert_eq!(stderr(&mut dir.poc(), 1), "poc: not a terminal\n");
}

#[test]
fn fr_17_data_directory_is_locked_once() {
    let dir = TempDir::new("fr_17");
    let lock = lock_data(&dir.data_dir()).unwrap();
    let second = lock_data(&dir.data_dir()).unwrap_err();
    assert_eq!(second, "already running");
    drop(lock);
    assert!(lock_data(&dir.data_dir()).is_ok());
}

#[test]
fn fr_18_startup_checks_have_an_order() {
    let dir = TempDir::new("fr_18");
    let library = dir.write_library("{");
    let config = dir.write_config("theme = 5");
    let lock = lock_data(&dir.data_dir()).unwrap();

    assert_eq!(
        stderr(dir.poc().arg("foo"), 2),
        "poc: unexpected argument: foo\n"
    );
    assert_one_line(&stderr(&mut dir.poc(), 1), &format!("poc: {config}:1: "));
    fs::remove_file(config).unwrap();
    assert_eq!(stderr(&mut dir.poc(), 1), "poc: already running\n");
    drop(lock);
    assert_one_line(&stderr(&mut dir.poc(), 1), &format!("poc: {library}: "));
    fs::remove_file(library).unwrap();
    assert_eq!(stderr(&mut dir.poc(), 1), "poc: not a terminal\n");
}

#[test]
fn ac_16_help_equals_the_fixture() {
    let mut tui = empty();
    assert_eq!(tui.send(key('?')), []);
    assert_eq!(tui.rows(), fixture(HELP));
}

#[test]
fn ac_16_japanese_and_chinese_help() {
    assert_help("language = \"ja\"", "ヘルプ", &HELP_JA);
    assert_help("language = \"zh-CN\"", "帮助", &HELP_ZH_CN);
}

#[test]
fn ac_17_every_printable_key_is_text_in_the_input() {
    let mut tui = empty();
    tui.send(key('a'));
    assert_eq!(tui.type_text("q?1"), []);
    assert_input(&tui, "q?1");
    assert_eq!(tui.send(BACKSPACE), []);
    assert_input(&tui, "q?");
}

#[test]
fn c_25_backspace_deletes_a_whole_character_and_stops_at_the_start() {
    let mut tui = empty();
    tui.send(key('a'));
    tui.type_text("é語");
    assert_input(&tui, "é語");
    tui.send(BACKSPACE);
    assert_input(&tui, "é");
    tui.send(BACKSPACE);
    tui.send(BACKSPACE);
    assert_input(&tui, "");
}

#[test]
fn c_25_long_input_shows_its_end() {
    let text: String = ('!'..='~').collect();
    let mut tui = empty();
    tui.send(key('a'));
    tui.type_text(&text);
    let row = columns(&tui, 12, 13, 68);
    let shown = row.trim_end();
    assert!(text.ends_with(shown), "{shown}");
    // One of the 56 cells may be kept for a cursor.
    assert!(shown.len() >= 55, "{shown}");
}

#[test]
fn ac_18_control_characters_in_a_title_become_spaces() {
    let mut tui = empty();
    add(&mut tui, URL);
    let episodes = vec![episode("E\u{1b}\r1", "")];
    tui.send(loaded(Ok(podcast(URL, "a\u{1b}b\nc", episodes))));
    assert_eq!(tui.row(24), " Subscribed: a b c");
    assert_eq!(tui.row(3), list_row("a b c", "1"));
    tui.send(ENTER);
    assert_eq!(tui.row(2), panel_top("a b c", 80));
    assert_eq!(tui.row(3), list_row("E  1", ""));
    tui.send(ESC);
    tui.send(key('x'));
    assert_dialog(&tui, "Remove podcast", "Remove \"a b c\"?", "y: Yes  n: No");
}

#[test]
fn ac_18_control_characters_in_a_reason_become_spaces() {
    let mut tui = empty();
    add(&mut tui, URL);
    let actions = tui.send(loaded(Err(LoadError::Other("a\nb\u{1b}c".to_owned()))));
    let message = format!("Cannot load {URL}: a b c");
    assert_eq!(tui.row(24), format!(" {message}"));
    assert_eq!(actions, [Action::Log(message)]);
}

#[test]
fn ac_18_failed_load_is_logged_with_its_time() {
    let dir = TempDir::new("ac_18");
    let mut tui = empty();
    add(&mut tui, URL);
    let actions = tui.send(loaded(Err(LoadError::Status(404))));
    let [Action::Log(message)] = &actions[..] else {
        panic!("{actions:?}");
    };

    prepare_log(&dir.0.join("state/poc")).unwrap();
    for (time, message) in [
        ("2026-12-20T09:59:59.999Z", "first"),
        ("2026-12-20T10:00:00Z", message),
    ] {
        append_log(&dir.0.join("state/poc"), time.parse().unwrap(), message).unwrap();
    }

    assert_eq!(
        fs::read_to_string(dir.0.join("state/poc/poc.log")).unwrap(),
        format!(
            "2026-12-20T09:59:59Z first\n\
             2026-12-20T10:00:00Z Cannot load {URL}: HTTP 404\n"
        )
    );
}

#[test]
fn c_27_only_a_log_larger_than_1_mb_is_emptied() {
    let dir = TempDir::new("c_27");
    let log = dir.0.join("poc.log");
    for (size, expected) in [(1_000_000, 1_000_000), (1_000_001, 0)] {
        fs::write(&log, vec![b'x'; size]).unwrap();
        prepare_log(&dir.0).unwrap();
        assert_eq!(fs::metadata(&log).unwrap().len(), expected);
    }
}

#[test]
fn ac_19_keys_work_while_a_feed_is_loading() {
    let mut tui = empty();
    add(&mut tui, URL);
    tui.send(key('2'));
    assert_eq!(tui.row(2), panel_top("My Lists", 80));
    assert_eq!(tui.row(3), panel_row("No lists yet", 80));
}

/// Goes through every message and dialog, and checks them against `texts`, in the order of the
/// table in the spec.
#[track_caller]
fn assert_texts(language: &str, texts: [&str; 14]) {
    let config = || Config::parse(&format!("language = \"{language}\"")).unwrap();
    let [
        add_title,
        input_keys,
        confirm_keys,
        remove_title,
        question,
        invalid,
        already,
        loading,
        subscribed,
        not_loaded,
        removed,
        not_saved,
        not_a_feed,
        no_audio,
    ] = texts;
    let status = |tui: &Tui| tui.row(24);

    let mut tui = Tui::new(80, 24, config(), library_a());
    tui.send(key('a'));
    tui.type_text("x");
    assert_dialog(&tui, add_title, "x", input_keys);
    tui.send(ENTER);
    assert_eq!(status(&tui), format!(" {invalid}"));
    tui.send(ESC);
    add(&mut tui, "https://a.example/feed");
    assert_eq!(status(&tui), format!(" {already}"));
    add(&mut tui, URL);
    assert_eq!(status(&tui), format!(" {loading}"));
    for (error, reason, english) in [
        (LoadError::Status(404), "HTTP 404", "HTTP 404"),
        (LoadError::NotAFeed, not_a_feed, "not an RSS or Atom feed"),
        (LoadError::NoAudio, no_audio, "no audio episodes"),
    ] {
        let actions = tui.send(loaded(Err(error)));
        assert_eq!(status(&tui), format!(" {not_loaded}{reason}"));
        // C-27: the log is always in English.
        let message = format!("Cannot load {URL}: {english}");
        assert_eq!(actions, [Action::Log(message)]);
    }
    tui.send(loaded(Ok(podcast(URL, "Gamma", vec![episode("E", "")]))));
    assert_eq!(status(&tui), format!(" {subscribed}"));
    tui.send(key('x'));
    assert_dialog(&tui, remove_title, question, confirm_keys);
    tui.send(key('y'));
    assert_eq!(status(&tui), format!(" {removed}"));
    let actions = tui.send(Event::SaveFailed("disk full".to_owned()));
    assert_eq!(status(&tui), format!(" {not_saved}"));
    let message = "Cannot save library: disk full".to_owned();
    assert_eq!(actions, [Action::Log(message)]);
}

#[test]
fn c_13_japanese_texts() {
    assert_texts(
        "ja",
        [
            "ポッドキャストを追加",
            "Enter: 決定  Esc: キャンセル",
            "y: はい  n: いいえ",
            "ポッドキャストを削除",
            "「Alpha」を削除しますか?",
            "無効なフィードURL: x",
            "登録済みです: Alpha",
            "読み込み中: https://c.example/rss",
            "登録しました: Gamma",
            "読み込めません: https://c.example/rss: ",
            "削除しました: Alpha",
            "ライブラリを保存できません: disk full",
            "RSS/Atomフィードではありません",
            "音声のエピソードがありません",
        ],
    );
}

#[test]
fn c_13_chinese_texts() {
    assert_texts(
        "zh-CN",
        [
            "添加播客",
            "Enter: 确定  Esc: 取消",
            "y: 是  n: 否",
            "删除播客",
            "删除“Alpha”?",
            "无效的订阅地址: x",
            "已订阅: Alpha",
            "正在加载: https://c.example/rss",
            "订阅成功: Gamma",
            "无法加载 https://c.example/rss: ",
            "已删除: Alpha",
            "无法保存资料库: disk full",
            "不是 RSS 或 Atom 订阅",
            "没有音频节目",
        ],
    );
}

struct FakeScreen;

impl Screen for FakeScreen {
    fn draw(&mut self, _app: &mut App) -> io::Result<()> {
        Ok(())
    }

    fn restore(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Runs the app with library A and `events`, and returns the exit code and the worker.
fn run_app(events: Vec<io::Result<Event>>) -> (u8, FakeWorker) {
    let mut worker = FakeWorker::default();
    let mut events = events.into_iter();
    let code = run(
        App::new(Size::new(80, 24), Config::default(), library_a()),
        &mut FakeScreen,
        &mut worker,
        || events.next().expect("the app did not end"),
        &mut Vec::new(),
    );
    assert!(events.next().is_none(), "the app ended too early");
    (code, worker)
}

#[test]
fn fr_14_run_loop_gives_the_actions_to_the_worker() {
    let (code, worker) = run_app(vec![
        Ok(key('x')),
        Ok(key('y')),
        Ok(Event::SaveFailed("disk full".to_owned())),
        Ok(key('q')),
    ]);
    assert_eq!(code, 0);
    let only_beta = Library {
        podcasts: vec![beta()],
        ..Library::default()
    };
    assert_eq!(
        worker.actions,
        [
            Action::SaveLibrary(only_beta),
            Action::Log("Cannot save library: disk full".to_owned()),
        ]
    );
}

/// So the last save is done before the program ends.
#[test]
fn fr_14_worker_is_finished_once_at_every_end() {
    for (end, expected) in [
        (Ok(key('q')), 0),
        (Ok(CTRL_C), 0),
        (Ok(Event::Signal(Signal::Terminate)), 143),
        (Err(io::Error::other("boom")), 1),
    ] {
        let name = format!("{end:?}");
        let (code, worker) = run_app(vec![end]);
        assert_eq!(code, expected, "{name}");
        assert_eq!(worker.finished, 1, "{name}");
    }
}
