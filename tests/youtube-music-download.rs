//! Acceptance tests of `specs/youtube-music-download/requirement.md`.

mod common;

#[cfg(unix)]
use std::fs::File;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;
use std::{fs, io};
#[cfg(target_os = "linux")]
use std::{
    io::{BufRead, BufReader},
    sync::mpsc::RecvTimeoutError,
    thread,
};
#[cfg(unix)]
use std::{path::Path, process::Command};

#[cfg(target_os = "linux")]
use common::CTRL_C;

use common::{
    BACKSPACE, ENTER, ESC, TempDir, Tui, assert_dialog, assert_no_dialog, cells, episode,
    file_names, key, marked_row, panel_row, panel_top, podcast, track_row,
};
use poc::{
    Action, BackgroundWorker, Config, DownloadError, DownloadedFile, Event, ItemKey, ItemState,
    Library, List, PlaybackCommand, PlaybackEvent, Track, TrackSource, Worker, YtDlp, YtDlpError,
    load_library, prepare_media,
};
#[cfg(target_os = "linux")]
use poc::{App, Screen, Signal, run};
#[cfg(target_os = "linux")]
use ratatui::layout::Size;

const FEED: &str = "https://a.example/feed";
const TIME: &str = "2026-12-20T10:00:00Z";
/// The hints of the YouTube Music tab without tracks (easy-controls FR-2), without the first space.
const HINTS: &str = "? Help  q Quit  a Add";
const INPUT_KEYS: &str = "Enter: OK  Esc: Cancel";
const CONFIRM_KEYS: &str = "y: Yes  n: No";
const ADD: &str = "Add YouTube Music URL";
const WATCH: &str = "https://music.youtube.com/watch?v=abc_-123456&list=RDx";
const PLAYLIST: &str = "https://music.youtube.com/playlist?list=PL_1";
const NOT_INSTALLED: &str =
    "yt-dlp is not installed, see https://github.com/yt-dlp/yt-dlp/wiki/Installation";
#[cfg(target_os = "linux")]
const FORMAT: &str = "ba[ext=m4a][acodec^=mp4a.40.2][audio_channels<=2]";

/// Longer than any step of a fake `yt-dlp` takes, and shorter than one that hangs.
const TIMEOUT: Duration = Duration::from_secs(30);
/// How soon a stopped `yt-dlp` must have ended (AC-13).
#[cfg(target_os = "linux")]
const STOP_LIMIT: Duration = Duration::from_secs(2);

fn track(id: &str, title: &str) -> Track {
    Track {
        id: id.to_owned(),
        title: title.to_owned(),
        state: ItemState::default(),
    }
}

/// The track `T<n>` with the file `t<n>.m4a`. A higher `n` is an older download.
fn downloaded_track(n: usize) -> Track {
    let mut track = track(&format!("t{n}"), &format!("T{n}"));
    track.state = ItemState {
        file: Some(format!("t{n}.m4a")),
        size: Some(1_200_000),
        downloaded_at: Some(format!("2026-12-1{}T10:00:00Z", 9 - n).parse().unwrap()),
        ..ItemState::default()
    };
    track
}

fn with_tracks(tracks: Vec<Track>) -> Library {
    Library {
        tracks,
        ..Library::default()
    }
}

fn track_key(id: &str) -> ItemKey {
    ItemKey::Track {
        track: id.to_owned(),
    }
}

fn list(items: Vec<ItemKey>) -> List {
    List {
        name: "Mix".to_owned(),
        items,
    }
}

/// The app with the YouTube Music tab open.
fn open(library: Library) -> Tui {
    open_with(Config::default(), library)
}

fn open_with(config: Config, library: Library) -> Tui {
    let mut tui = Tui::new(80, 24, config, library);
    tui.send(key('3'));
    tui
}

/// Enters `url` in the dialog, and returns the actions of that.
#[track_caller]
fn enter(tui: &mut Tui, url: &str) -> Vec<Action> {
    let mut actions = tui.send(key('a'));
    actions.extend(tui.type_text(url));
    actions.extend(tui.send(ENTER));
    actions
}

fn load(url: &str, source: TrackSource) -> Action {
    Action::LoadTracks {
        url: url.to_owned(),
        source,
    }
}

fn loaded(url: &str, result: Result<Vec<Track>, YtDlpError>) -> Event {
    Event::TracksLoaded {
        url: url.to_owned(),
        result,
    }
}

fn other(message: &str) -> YtDlpError {
    YtDlpError::Other(message.to_owned())
}

/// The IDs of the downloads that `actions` start, and those of their tracks.
fn downloads(actions: &[Action]) -> Vec<(u64, &str)> {
    let downloads = actions.iter().filter_map(|action| match action {
        Action::DownloadTrack { id, track } => Some((*id, track.as_str())),
        Action::Download { .. } => panic!("{action:?}"),
        _ => None,
    });
    downloads.collect()
}

/// Checks that `actions` start exactly the download of the track `id`, and returns its ID.
#[track_caller]
fn started(actions: &[Action], id: &str) -> u64 {
    let downloads = downloads(actions);
    assert_eq!(downloads.len(), 1, "{actions:?}");
    assert_eq!(downloads[0].1, id);
    downloads[0].0
}

/// The library that `actions` save last.
#[track_caller]
fn saved(actions: &[Action]) -> &Library {
    let mut libraries = actions.iter().rev().filter_map(|action| match action {
        Action::SaveLibrary(library) => Some(library),
        _ => None,
    });
    libraries.next().expect("nothing is saved")
}

/// The names of the files that `actions` delete.
fn deletions(actions: &[Action]) -> Vec<&str> {
    let files = actions.iter().filter_map(|action| match action {
        Action::DeleteFile { file, .. } => Some(file.as_str()),
        _ => None,
    });
    files.collect()
}

/// The file that `actions` play, with the ID of the playback.
#[track_caller]
fn played(actions: &[Action]) -> (u64, &str) {
    let mut plays = actions.iter().filter_map(|action| match action {
        Action::Playback(PlaybackCommand::Play { id, file, .. }) => Some((*id, file.as_str())),
        _ => None,
    });
    let play = plays.next().expect("nothing plays");
    assert_eq!(plays.next(), None);
    play
}

fn progress(id: u64, received: u64, total: u64) -> Event {
    Event::DownloadProgress {
        id,
        received,
        total: Some(total),
    }
}

fn ended(id: u64, result: Result<DownloadedFile, DownloadError>) -> Event {
    let time = TIME.parse().unwrap();
    Event::DownloadFinished { id, time, result }
}

fn finished(id: u64, name: &str) -> Event {
    let name = name.to_owned();
    ended(id, Ok(DownloadedFile { name, size: 10 }))
}

fn playback_ended(id: u64) -> Event {
    let time = TIME.parse().unwrap();
    Event::Playback(PlaybackEvent::Ended { id, time })
}

fn log(message: &str) -> Action {
    Action::Log(message.to_owned())
}

#[track_caller]
fn assert_status(tui: &Tui, message: &str) {
    assert_eq!(tui.row(24), format!(" {message}"));
}

/// Checks a status line that is too long for the row, as in C-12.
#[track_caller]
fn assert_cut_status(tui: &Tui, message: &str) {
    assert!(message.is_ascii() && cells(message) > 79, "{message}");
    assert_status(tui, &format!("{}…", &message[..78]));
}

/// Checks the track rows from row 3 on, and that the row after them is empty.
#[track_caller]
fn assert_rows(tui: &Tui, rows: &[(&str, &str)]) {
    let rows: Vec<_> = rows
        .iter()
        .map(|&(title, right)| ('♪', title, right))
        .collect();
    assert_marked_rows(tui, &rows);
}

/// Checks the rows, each with its marker, from row 3 on, and that the row after them is empty.
#[track_caller]
fn assert_marked_rows(tui: &Tui, rows: &[(char, &str, &str)]) {
    let expected = rows
        .iter()
        .map(|&(marker, title, right)| marked_row(marker, title, right));
    let mut expected: Vec<String> = expected.collect();
    expected.push(panel_row("", 80));
    assert_eq!(tui.rows()[2..3 + rows.len()], expected);
}

#[track_caller]
fn assert_no_tracks(tui: &Tui) {
    assert_eq!(tui.row(3), panel_row("No tracks yet", 80));
}

#[test]
fn ac_1_track_is_added_and_downloaded() {
    let mut tui = open(Library::default());
    assert_eq!(tui.send(key('a')), []);
    assert_dialog(&tui, ADD, "", INPUT_KEYS);
    assert_eq!(tui.type_text(&format!(" {WATCH} ")), []);

    let actions = tui.send(ENTER);

    let source = TrackSource::Track("abc_-123456".to_owned());
    assert_eq!(actions, [load(WATCH, source)]);
    assert_no_dialog(&tui);
    assert_status(&tui, &format!("Loading {WATCH}"));
    assert_no_tracks(&tui);

    let song = track("abc_-123456", "Song 曲");
    let actions = tui.send(loaded(WATCH, Ok(vec![song.clone()])));

    assert_status(&tui, "Added tracks: 1");
    assert_eq!(tui.row(2), panel_top("YouTube Music", 80));
    // Its download runs, and nothing has arrived yet.
    assert_rows(&tui, &[("Song 曲", "↓ 0 MB")]);
    started(&actions, "abc_-123456");
    assert_eq!(*saved(&actions), with_tracks(vec![song]));
}

#[test]
fn ac_2_only_new_tracks_of_a_playlist_are_added() {
    let mut tui = open(with_tracks(vec![downloaded_track(1)]));
    let source = TrackSource::Playlist("PL_1".to_owned());
    assert_eq!(enter(&mut tui, PLAYLIST), [load(PLAYLIST, source)]);

    let new = [track("z", "Z"), track("t1", "T1"), track("b", "B")];
    let actions = tui.send(loaded(PLAYLIST, Ok(new.into())));

    assert_status(&tui, "Added tracks: 2");
    assert_rows(
        &tui,
        &[("T1", "✓ downloaded"), ("Z", "↓ 0 MB"), ("B", "↓ 0 MB")],
    );
    let tracks: Vec<&str> = downloads(&actions).iter().map(|(_, t)| *t).collect();
    assert_eq!(tracks, ["z", "b"]);
    let expected = vec![downloaded_track(1), track("z", "Z"), track("b", "B")];
    assert_eq!(saved(&actions).tracks, expected);
}

#[test]
fn fr_5_nothing_new_adds_no_tracks() {
    let mut tui = open(with_tracks(vec![downloaded_track(1)]));
    for tracks in [vec![track("t1", "T1")], Vec::new()] {
        let actions = tui.send(loaded(PLAYLIST, Ok(tracks)));
        assert_status(&tui, "Added tracks: 0");
        assert_eq!(downloads(&actions), []);
        assert_rows(&tui, &[("T1", "✓ downloaded")]);
    }
}

#[test]
fn ac_3_invalid_url_is_refused() {
    for url in [
        "https://example.com/watch?v=abc",
        "abc",
        "https://www.youtube.com/watch",
        "https://youtu.be/",
        "https://music.youtube.com.example.com/watch?v=abc",
        "https://youtu.be/a$b",
    ] {
        let mut tui = open(Library::default());
        let actions = enter(&mut tui, url);
        let message = format!("Invalid YouTube URL: {url}");
        assert_status(&tui, &message);
        assert_dialog(&tui, ADD, url, INPUT_KEYS);
        assert_eq!(actions, [log(&message)]);
    }
}

#[test]
fn ac_4_every_form_of_url_is_accepted() {
    let track = TrackSource::Track("abc".to_owned());
    let playlist = TrackSource::Playlist("PL_1".to_owned());
    for (url, source) in [
        ("https://youtu.be/abc?t=5", &track),
        ("https://www.youtube.com/watch?x=1&v=abc", &track),
        ("http://m.youtube.com/watch?v=abc", &track),
        (PLAYLIST, &playlist),
    ] {
        let mut tui = open(Library::default());
        assert_eq!(enter(&mut tui, url), [load(url, source.clone())]);
        assert_status(&tui, &format!("Loading {url}"));
        assert_no_dialog(&tui);
    }
}

#[test]
fn fr_2_empty_input_does_nothing() {
    for input in ["", "  "] {
        let mut tui = open(Library::default());
        assert_eq!(enter(&mut tui, input), []);
        assert_dialog(&tui, ADD, input, INPUT_KEYS);
        assert_status(&tui, HINTS);
        for _ in input.chars() {
            tui.send(BACKSPACE);
        }
        tui.send(ESC);
        assert_no_dialog(&tui);
        assert_no_tracks(&tui);
    }
}

#[test]
fn ac_5_failed_loading_is_reported() {
    let mut tui = open(Library::default());
    let url = "https://youtu.be/abc";
    enter(&mut tui, url);

    let actions = tui.send(loaded(url, Err(other("Video unavailable"))));

    let message = format!("Cannot load {url}: Video unavailable");
    assert_status(&tui, &message);
    assert_eq!(actions, [log(&message)]);
    assert_no_tracks(&tui);

    let url = format!("{PLAYLIST}{}", "x".repeat(40));
    let actions = tui.send(loaded(&url, Err(other("Video\nunavailable"))));
    let message = format!("Cannot load {url}: Video unavailable");
    assert_cut_status(&tui, &message);
    assert_eq!(actions, [log(&message)]);
    assert_no_tracks(&tui);
}

#[test]
fn ac_6_tracks_wait_in_the_queue_of_the_episodes() {
    let config = Config::parse("[download]\nparallel = 1\n").unwrap();
    let library = Library {
        podcasts: vec![podcast(FEED, "Alpha", vec![episode("E1", "")])],
        ..Library::default()
    };
    let mut tui = Tui::new(80, 24, config, library);
    tui.send(ENTER);
    let actions = tui.send(key('d'));
    let [Action::Download { id: e1, .. }] = actions[..] else {
        panic!("{actions:?}");
    };
    tui.send(key('3'));

    let actions = tui.send(loaded(WATCH, Ok(vec![track("t1", "T1")])));
    assert_eq!(downloads(&actions), []);
    assert_rows(&tui, &[("T1", "○ queued")]);

    let t1 = started(&tui.send(finished(e1, "e1.mp3")), "t1");
    assert_ne!(t1, e1);
    assert_eq!(tui.send(progress(t1, 500, 1000)), []);
    assert_rows(&tui, &[("T1", "↓ 50%")]);
    tui.send(key('4'));
    // charts FR-10: the Downloads tab shows a gauge before the percentage.
    assert_marked_rows(
        &tui,
        &[('♪', "T1", "↓ ▰▰▰▰▰▱▱▱▱▱ 50%"), (' ', "E1", "✓ 1 MB")],
    );
    tui.send(key('3'));

    let actions = tui.send(finished(t1, "t1.m4a"));
    assert_rows(&tui, &[("T1", "✓ downloaded")]);
    assert_status(&tui, "Downloaded: T1");
    let expected = ItemState {
        file: Some("t1.m4a".to_owned()),
        size: Some(10),
        downloaded_at: Some(TIME.parse().unwrap()),
        ..ItemState::default()
    };
    assert_eq!(saved(&actions).tracks[0].state, expected);
}

#[test]
fn fr_7_d_downloads_a_failed_or_deleted_track_again() {
    let mut tui = open(with_tracks(vec![track("t1", "T1"), downloaded_track(2)]));
    assert_rows(&tui, &[("T1", ""), ("T2", "✓ downloaded")]);
    let first = started(&tui.send(key('d')), "t1");
    let error = DownloadError::YtDlp(other("Video unavailable"));
    let actions = tui.send(ended(first, Err(error)));
    let message = "Cannot download T1: Video unavailable";
    assert_status(&tui, message);
    assert_eq!(actions, [log(message)]);
    assert_rows(&tui, &[("T1", "✗ failed"), ("T2", "✓ downloaded")]);
    assert_ne!(started(&tui.send(key('d')), "t1"), first);

    // The downloaded file is the second row of the Downloads tab.
    assert_eq!(deletions(&tui.type_text("4jxy")), ["t2.m4a"]);
    tui.send(Event::FileDeleted {
        title: "T2".to_owned(),
        file: "t2.m4a".to_owned(),
        result: Ok(()),
    });
    assert_status(&tui, "Deleted: T2");
    tui.send(key('3'));
    assert_rows(&tui, &[("T1", "↓ 0 MB"), ("T2", "")]);
    started(&tui.type_text("jd"), "t2");
}

#[test]
fn ac_7_enter_plays_a_track() {
    let mut library = with_tracks(vec![downloaded_track(1), downloaded_track(2)]);
    library.tracks[1].state.position = 30;
    for keys in ["j", "4j"] {
        let mut tui = open(library.clone());
        tui.type_text(keys);
        let actions = tui.send(ENTER);
        let (id, file) = played(&actions);
        assert_eq!(file, "t2.m4a");
        let row = tui.row(22);
        assert!(row.starts_with("│ ▶ T2 "), "{row}");
        assert!(row.contains("0:30 / --:--"), "{row}");

        let actions = tui.send(playback_ended(id));
        let state = &saved(&actions).tracks[1].state;
        assert_eq!(state.position, 0);
        assert_eq!(state.played_at, Some(TIME.parse().unwrap()));
        tui.send(key('3'));
        assert_rows(&tui, &[("T1", "✓ downloaded"), ("T2", "✓ played")]);
    }
}

#[test]
fn ac_7_enter_downloads_a_track_before_it_plays() {
    let mut tui = open(with_tracks(vec![track("t1", "T1")]));
    let id = started(&tui.send(ENTER), "t1");
    assert_eq!(played(&tui.send(finished(id, "1.m4a"))).1, "1.m4a");
}

#[test]
fn ac_7_track_plays_after_an_episode_in_a_list() {
    let mut e1 = episode("E1", "");
    e1.state.file = Some("e1.mp3".to_owned());
    let item = ItemKey::Episode {
        podcast: FEED.to_owned(),
        id: "E1".to_owned(),
    };
    let mut tui = open(Library {
        podcasts: vec![podcast(FEED, "Alpha", vec![e1])],
        tracks: vec![downloaded_track(1)],
        lists: vec![list(vec![item.clone()])],
        ..Library::default()
    });

    tui.send(key('p'));
    let actions = tui.send(ENTER);
    assert_status(&tui, "Added to Mix");
    assert_eq!(saved(&actions).lists, [list(vec![item, track_key("t1")])]);

    tui.send(key('2'));
    tui.send(ENTER);
    assert_marked_rows(
        &tui,
        &[(' ', "E1", "✓ downloaded"), ('♪', "T1", "✓ downloaded")],
    );
    let actions = tui.send(ENTER);
    let (e1, file) = played(&actions);
    assert_eq!(file, "e1.mp3");
    let actions = tui.send(playback_ended(e1));
    let (t1, file) = played(&actions);
    assert_eq!(file, "t1.m4a");
    tui.send(playback_ended(t1));
    assert_eq!(tui.row(22), panel_row("Nothing is playing", 80));
}

/// A new directory for the files of POC, with a media directory that holds these files.
fn data(name: &str, files: &[&str]) -> TempDir {
    let dir = TempDir::new(name);
    fs::create_dir_all(media(&dir)).unwrap();
    for file in files {
        fs::write(media(&dir).join(file), "audio").unwrap();
    }
    dir
}

fn media(dir: &TempDir) -> PathBuf {
    dir.data_dir().join("media")
}

/// Gives the file work of `actions` to a real worker, and waits until it is done.
fn work(dir: &TempDir, actions: Vec<Action>) {
    let mut worker = BackgroundWorker::new(dir.data_dir(), None, channel().0);
    for action in actions {
        // Never the player: it would open an audio device.
        if matches!(
            action,
            Action::SaveLibrary(_) | Action::DeleteFile { .. } | Action::CancelDownload(_)
        ) {
            worker.start(action);
        }
    }
    worker.finish();
    assert_eq!(worker.save_error(), None);
}

fn restart(dir: &TempDir) -> Library {
    let mut library = load_library(&dir.data_dir()).unwrap();
    prepare_media(&dir.data_dir(), &mut library);
    library
}

#[test]
fn ac_8_removed_track_is_deleted_with_its_file() {
    let dir = data("ac_8", &["t1.m4a"]);
    let mut tui = open(with_tracks(vec![downloaded_track(1)]));
    assert_eq!(tui.send(key('x')), []);
    assert_dialog(&tui, "Remove track", "Remove \"T1\"?", CONFIRM_KEYS);

    let actions = tui.send(key('y'));

    assert_no_dialog(&tui);
    assert_no_tracks(&tui);
    assert_status(&tui, "Removed: T1");
    assert_eq!(deletions(&actions), ["t1.m4a"]);
    work(&dir, actions);
    assert_eq!(file_names(&media(&dir)), [""; 0]);
    assert_eq!(load_library(&dir.data_dir()), Ok(Library::default()));
}

#[test]
fn ac_8_track_in_a_list_keeps_its_file() {
    let dir = data("ac_8_list", &["t1.m4a"]);
    let mut tui = open(Library {
        lists: vec![list(vec![track_key("t1")])],
        ..with_tracks(vec![downloaded_track(1)])
    });

    work(&dir, tui.type_text("xy"));

    assert_no_tracks(&tui);
    assert_status(&tui, "Removed: T1");
    assert_eq!(file_names(&media(&dir)), ["t1.m4a"]);
    // Also after a restart.
    let mut tui = open(restart(&dir));
    assert_no_tracks(&tui);
    tui.send(key('2'));
    tui.send(ENTER);
    assert_rows(&tui, &[("T1", "✓ downloaded")]);
    assert_eq!(played(&tui.send(ENTER)).1, "t1.m4a");

    // `my-list` FR-18: it goes with its last list, and stops first.
    let actions = tui.type_text("xy");
    assert_eq!(deletions(&actions), ["t1.m4a"]);
    let position = |wanted: &dyn Fn(&Action) -> bool| actions.iter().position(wanted);
    let stop = position(&|action| *action == Action::Playback(PlaybackCommand::Stop));
    let delete = position(&|action| matches!(action, Action::DeleteFile { .. }));
    assert!(stop.is_some() && stop < delete, "{actions:?}");
    assert_eq!(saved(&actions).kept_tracks, []);
}

/// As in `my-list` FR-20.
#[test]
fn fr_15_kept_track_is_connected_when_it_is_added_again() {
    let mut before = Library {
        lists: vec![list(vec![track_key("t1")])],
        ..with_tracks(vec![downloaded_track(1)])
    };
    before.tracks[0].state.position = 30;
    let mut tui = open(before.clone());
    tui.type_text("xy");
    assert_no_tracks(&tui);

    let actions = tui.send(loaded(WATCH, Ok(vec![track("t1", "T1")])));

    assert_status(&tui, "Added tracks: 1");
    assert_eq!(downloads(&actions), []);
    assert_eq!(*saved(&actions), before);
    assert_rows(&tui, &[("T1", "✓ downloaded")]);
}

#[test]
fn fr_15_removing_cancels_the_download_and_the_next_one_starts() {
    let config = Config::parse("[download]\nparallel = 1\n").unwrap();
    let tracks = vec![track("t1", "T1"), track("t2", "T2")];
    let mut tui = open_with(config, with_tracks(tracks));
    let t1 = started(&tui.type_text("djd"), "t1");

    let actions = tui.type_text("kxy");

    assert!(actions.contains(&Action::CancelDownload(t1)), "{actions:?}");
    started(&actions, "t2");
    assert_rows(&tui, &[("T2", "↓ 0 MB")]);
    assert_eq!(tui.selected_rows(), [3]);
    // It finished just before the cancel.
    assert_eq!(deletions(&tui.send(finished(t1, "late.m4a"))), ["late.m4a"]);
}

#[test]
fn fr_15_n_and_esc_keep_the_track() {
    for cancel in [key('n'), ESC] {
        let mut tui = open(with_tracks(vec![downloaded_track(1)]));
        tui.send(key('x'));
        assert_eq!(tui.send(cancel), []);
        assert_no_dialog(&tui);
        assert_rows(&tui, &[("T1", "✓ downloaded")]);
    }
}

#[test]
fn fr_13_selection_moves_in_the_list_of_tracks() {
    let mut tui = open(with_tracks((1..=3).map(downloaded_track).collect()));
    for (keys, row) in [("", 3), ("k", 3), ("j", 4), ("jjj", 5), ("k", 4)] {
        tui.type_text(keys);
        assert_eq!(tui.selected_rows(), [row], "{keys}");
    }
    // The last track takes the place of a removed one.
    tui.type_text("jxy");
    assert_rows(&tui, &[("T1", "✓ downloaded"), ("T2", "✓ downloaded")]);
    assert_eq!(tui.selected_rows(), [4]);
}

#[test]
fn fr_13_keys_do_nothing_without_a_track() {
    let mut tui = open(Library::default());
    let rows = tui.rows();
    assert_eq!(tui.type_text("xdpjkJKe"), []);
    assert_eq!(tui.send(ENTER), []);
    assert_eq!(tui.send(ESC), []);
    assert_eq!(tui.rows(), rows);
}

/// C-12, C-25 and C-26.
#[test]
fn fr_13_long_title_from_outside_is_cleaned_and_cut() {
    let title = "b\u{1b}".repeat(50);
    let mut tui = open(with_tracks(vec![track("t1", &title)]));
    let cut = |width: usize| format!("{}…", &"b ".repeat(50)[..width - 1]);
    assert_eq!(tui.row(3), track_row(&cut(74), ""));
    tui.send(key('x'));
    let question = format!("Remove \"{}\"?", cut(56 - 10));
    assert_dialog(&tui, "Remove track", &question, CONFIRM_KEYS);
}

/// Goes through every new text, in the order of the table in the spec.
#[track_caller]
fn assert_texts(language: &str, input_keys: &str, confirm_keys: &str, texts: [&str; 7]) {
    let [
        add,
        invalid,
        added,
        remove,
        not_installed,
        exited,
        timed_out,
    ] = texts;
    let config = Config::parse(&format!("language = \"{language}\"")).unwrap();
    let mut tui = open_with(config, Library::default());
    enter(&mut tui, "x");
    assert_dialog(&tui, add, "x", input_keys);
    assert_status(&tui, invalid);
    tui.send(ESC);
    let id = started(&tui.send(loaded(WATCH, Ok(vec![track("t1", "T1")]))), "t1");
    assert_status(&tui, added);
    let error = DownloadError::YtDlp(YtDlpError::NotInstalled);
    // C-27: the log is always in English.
    let message = format!("Cannot download T1: {NOT_INSTALLED}");
    assert_eq!(tui.send(ended(id, Err(error))), [log(&message)]);
    let row = tui.row(24);
    // It is cut at the end of the row.
    assert!(row.contains(not_installed), "{row}");
    let error = Err(YtDlpError::Exited(3));
    let message = "Cannot load u: yt-dlp exited with 3";
    assert_eq!(tui.send(loaded("u", error)), [log(message)]);
    assert_status(&tui, exited);
    let message = "Cannot load u: yt-dlp timed out";
    let actions = tui.send(loaded("u", Err(YtDlpError::TimedOut)));
    assert_eq!(actions, [log(message)]);
    assert_status(&tui, timed_out);
    let question = match language {
        "ja" => "「T1」を削除しますか?",
        _ => "删除“T1”?",
    };
    tui.send(key('x'));
    assert_dialog(&tui, remove, question, confirm_keys);
}

#[test]
fn c_13_japanese_texts() {
    assert_texts(
        "ja",
        "Enter: 決定  Esc: キャンセル",
        "y: はい  n: いいえ",
        [
            "YouTube MusicのURLを追加",
            "無効なYouTubeのURL: x",
            "追加した曲: 1",
            "曲を削除",
            "yt-dlpがインストールされていません: ",
            "読み込めません: u: yt-dlpが終了コード3で終了しました",
            "読み込めません: u: yt-dlpが応答しません",
        ],
    );
}

#[test]
fn c_13_chinese_texts() {
    assert_texts(
        "zh-CN",
        "Enter: 确定  Esc: 取消",
        "y: 是  n: 否",
        [
            "添加 YouTube Music 地址",
            "无效的 YouTube 地址: x",
            "已添加曲目: 1",
            "删除曲目",
            "未安装 yt-dlp，请参阅 https://github.com/",
            "无法加载 u: yt-dlp 已退出，代码 3",
            "无法加载 u: yt-dlp 超时",
        ],
    );
}

/// What every fake `yt-dlp` does first. `$dir` is the directory of the test.
///
/// It writes its arguments to `$dir/args`, one per line. `$out` is the file name that the template
/// after `-o` gives. `$part` is the file that the data goes to, as the real program names it.
#[cfg(target_os = "linux")]
const FAKE_START: &str = r#"
printf '%s\n' "$@" > "$dir/args"
readlink /proc/self/fd/0 > "$dir/stdin"
out= direct= json=
while [ $# -gt 0 ]; do
    case "$1" in
        -o | --output) out=$2; shift ;;
        --no-part) direct=1 ;;
        -J | --dump-single-json) json=1 ;;
        --) break ;;
    esac
    shift
done
out=$(printf '%s' "$out" | sed 's/%%/\x01/g; s/%(id)s/ID/g; s/%(ext)s/m4a/g; s/\x01/%/g')
part=$out.part
[ -z "$direct" ] || part=$out
finish() {
    printf audio > "$part"
    [ "$part" = "$out" ] || mv "$part" "$out"
}
"#;

/// Runs until it is stopped. Like the real program, it starts another process and leaves more than
/// one file. Every process holds `$dir/alive` open. The shell handles a signal only between two
/// commands, so the last ones are short.
#[cfg(target_os = "linux")]
const HANG: &str = r#"
exec 3> "$dir/alive"
if [ -n "$out" ]; then
    printf half > "$part"
    : > "$out.ytdl"
    : > "$part-Frag1"
    : > "$part-Frag1.part"
fi
sleep 60 &
echo running >&3
[ -n "$json" ] || echo 'POC 500 1000 NA'
n=0
while [ $n -lt 600 ]; do sleep 0.1; n=$((n + 1)); done
"#;

/// Makes the fake ignore a polite request to end.
#[cfg(target_os = "linux")]
const STUBBORN: &str = "trap '' TERM\n";

/// A fake `yt-dlp` that does `body` after [`FAKE_START`].
#[cfg(target_os = "linux")]
fn fake(dir: &TempDir, body: &str) -> YtDlp {
    let path = dir.0.to_str().unwrap();
    let source = dir.0.join("yt-dlp.sh");
    fs::write(
        &source,
        format!("#!/bin/sh\ndir='{path}'\n{FAKE_START}{body}"),
    )
    .unwrap();
    // Another test may start a process while a file is open for writing here. That process would
    // keep it open for a moment, and the system does not run such a file.
    let program = dir.0.join("yt-dlp");
    let mut install = Command::new("install");
    install.args(["-m", "755"]).args([&source, &program]);
    assert!(install.status().unwrap().success());
    YtDlp {
        program: program.into(),
        load_timeout: TIMEOUT * 2,
        first_output: TIMEOUT * 2,
        silence: TIMEOUT * 2,
        ..YtDlp::default()
    }
}

/// The processes of a fake that does [`HANG`].
#[cfg(target_os = "linux")]
struct Processes(Receiver<String>);

#[cfg(target_os = "linux")]
impl Processes {
    /// Must be called before the fake starts.
    fn new(dir: &TempDir) -> Self {
        let pipe = dir.0.join("alive");
        assert!(
            Command::new("mkfifo")
                .arg(&pipe)
                .status()
                .unwrap()
                .success()
        );
        let (sender, lines) = channel();
        thread::spawn(move || {
            // Opening waits for the fake, and reading ends when no process has the pipe open.
            for line in BufReader::new(File::open(pipe).unwrap()).lines() {
                let _ = sender.send(line.unwrap());
            }
        });
        Self(lines)
    }

    #[track_caller]
    fn wait_until_running(&self) {
        assert_eq!(self.0.recv_timeout(TIMEOUT).as_deref(), Ok("running"));
    }

    /// Checks that all of them end soon.
    #[track_caller]
    fn assert_ended(&self) {
        let end = self.0.recv_timeout(STOP_LIMIT);
        assert_eq!(end, Err(RecvTimeoutError::Disconnected));
    }
}

fn worker(dir: &TempDir, yt_dlp: YtDlp) -> (BackgroundWorker, Receiver<io::Result<Event>>) {
    let (sender, events) = channel();
    let worker = BackgroundWorker::new(dir.data_dir(), None, sender);
    (worker.with_yt_dlp(yt_dlp), events)
}

#[track_caller]
fn receive(events: &Receiver<io::Result<Event>>) -> Event {
    let event = events.recv_timeout(TIMEOUT);
    event.expect("the worker sends no event").unwrap()
}

fn download_track(id: u64, track: &str) -> Action {
    let track = track.to_owned();
    Action::DownloadTrack { id, track }
}

/// The received bytes and the total of each progress event.
type Progress = Vec<(u64, Option<u64>)>;

/// Waits for the end of the download, and returns the result after the progress events before it.
#[track_caller]
fn download_result(
    events: &Receiver<io::Result<Event>>,
) -> (Progress, Result<DownloadedFile, DownloadError>) {
    let mut progress = Vec::new();
    loop {
        match receive(events) {
            Event::DownloadProgress {
                received, total, ..
            } => progress.push((received, total)),
            Event::DownloadFinished { result, .. } => return (progress, result),
            event => panic!("{event:?}"),
        }
    }
}

/// Downloads `track` with this `yt-dlp`, and returns the result.
#[track_caller]
fn fetch(dir: &TempDir, yt_dlp: YtDlp, track: &str) -> Result<DownloadedFile, DownloadError> {
    let (mut worker, events) = worker(dir, yt_dlp);
    worker.start(download_track(1, track));
    let (_, result) = download_result(&events);
    worker.finish();
    result
}

/// Loads the titles of `source` with this `yt-dlp`.
#[cfg(target_os = "linux")]
#[track_caller]
fn titles(dir: &TempDir, yt_dlp: YtDlp, source: TrackSource) -> Result<Vec<Track>, YtDlpError> {
    let (mut worker, events) = worker(dir, yt_dlp);
    worker.start(load("u", source));
    let event = receive(&events);
    let Event::TracksLoaded { url, result } = event else {
        panic!("{event:?}");
    };
    assert_eq!(url, "u");
    worker.finish();
    result
}

#[cfg(target_os = "linux")]
fn abc() -> TrackSource {
    TrackSource::Track("abc".to_owned())
}

/// The arguments that the fake was started with.
#[cfg(target_os = "linux")]
fn arguments(dir: &TempDir) -> Vec<String> {
    let arguments = fs::read_to_string(dir.0.join("args")).unwrap();
    arguments.lines().map(str::to_owned).collect()
}

/// Checks what every call of `yt-dlp` needs, and that the last argument is a URL with this `end`.
#[cfg(target_os = "linux")]
#[track_caller]
fn assert_arguments(dir: &TempDir, end: &str) -> Vec<String> {
    let arguments = arguments(dir);
    let has = |wanted: &[&str]| arguments.windows(wanted.len()).any(|part| part == wanted);
    assert!(has(&["--ignore-config"]), "{arguments:?}");
    // Deno is allowed by default.
    assert!(has(&["--js-runtimes", "node"]), "{arguments:?}");
    assert!(!has(&["--no-js-runtimes"]), "{arguments:?}");
    let [.., separator, url] = &arguments[..] else {
        panic!("{arguments:?}");
    };
    assert_eq!(separator, "--");
    assert!(url.starts_with("https://") && url.ends_with(end), "{url}");
    // It must not take the keys of the user.
    let stdin = fs::read_to_string(dir.0.join("stdin")).unwrap();
    assert_eq!(stdin, "/dev/null\n");
    arguments
}

#[cfg(target_os = "linux")]
#[test]
fn ac_9_arguments_ask_for_stereo_aac() {
    let dir = data("ac_9", &[]);
    fetch(&dir, fake(&dir, "finish"), "-abc").unwrap();
    let arguments = assert_arguments(&dir, "/watch?v=-abc");
    let format = arguments.iter().position(|argument| argument == "-f");
    assert_eq!(arguments[format.unwrap() + 1], FORMAT);
    // What the progress lines look like is up to this argument.
    let template = "download:POC %(progress.downloaded_bytes)s %(progress.total_bytes)s \
                    %(progress.total_bytes_estimate)s";
    let template = arguments.iter().find(|argument| *argument == template);
    assert!(template.is_some(), "{arguments:?}");
}

#[cfg(target_os = "linux")]
#[test]
fn fr_4_titles_are_loaded_in_the_background() {
    let json = r#"echo '{"_type": "playlist", "entries": [
        {"id": "b", "title": "B 曲"}, {"id": "p", "title": "[Private video]"},
        {"id": "a", "title": "A"}]}'"#;
    let dir = data("fr_4", &[]);
    let source = TrackSource::Playlist("PL_1".to_owned());
    let result = titles(&dir, fake(&dir, json), source);
    assert_eq!(result, Ok(vec![track("b", "B 曲"), track("a", "A")]));
    let arguments = assert_arguments(&dir, "/playlist?list=PL_1");
    assert!(arguments.contains(&"--flat-playlist".to_owned()));

    let dir = data("fr_4_track", &[]);
    let json = r#"echo '{"id": "abc", "title": "Song"}'"#;
    let result = titles(&dir, fake(&dir, json), abc());
    assert_eq!(result, Ok(vec![track("abc", "Song")]));
    assert_arguments(&dir, "/watch?v=abc");
}

#[cfg(target_os = "linux")]
#[test]
fn ac_10_finished_file_gets_its_final_name() {
    let dir = data("ac_10", &[]);
    let body = "echo 'POC 500 1000 NA'\necho 'POC 1000 1000 NA'\nfinish";
    let (mut worker, events) = worker(&dir, fake(&dir, body));
    worker.start(download_track(1, "abc"));

    let (progress, result) = download_result(&events);
    worker.finish();

    // The worker may leave out some, but not the first one.
    assert_eq!(progress[0], (500, Some(1000)));
    let file = result.unwrap();
    assert_eq!(file.size, 5);
    assert!(file.name.ends_with(".m4a"), "{}", file.name);
    let allowed = |c| matches!(c, 'a'..='z' | '0'..='9' | '-' | '.');
    assert!(file.name.chars().all(allowed), "{}", file.name);
    assert_eq!(file_names(&media(&dir)), [file.name.as_str()]);
    let content = fs::read(media(&dir).join(&file.name)).unwrap();
    assert_eq!(content, b"audio");
}

/// `yt-dlp` replaces `%(id)s` and the like in the file name that it gets. The media directory may
/// also be gone, which must not look like a missing program.
#[cfg(target_os = "linux")]
#[test]
fn fr_7_special_characters_in_the_path_are_kept() {
    let dir = TempDir::new("fr_7_100%(id)s %% x");
    fs::create_dir_all(dir.data_dir()).unwrap();
    let file = fetch(&dir, fake(&dir, "finish"), "abc").unwrap();
    assert_eq!(file_names(&media(&dir)), [file.name]);
}

/// The output is larger than the buffer of a pipe, and not valid UTF-8.
#[cfg(target_os = "linux")]
#[test]
fn fr_7_long_or_strange_output_does_not_stop_the_download() {
    let dir = data("fr_7_output", &[]);
    let body = r"
for n in 1 2; do
    printf '\377\n'
    printf '\377\n' >&2
    head -c 200000 /dev/zero | tr '\0' x
    head -c 200000 /dev/zero | tr '\0' x >&2
done
finish";
    let file = fetch(&dir, fake(&dir, body), "abc").unwrap();
    assert_eq!(file_names(&media(&dir)), [file.name]);
}

#[cfg(target_os = "linux")]
#[test]
fn ac_11_last_error_of_yt_dlp_is_the_reason() {
    let dir = data("ac_11", &[]);
    let fail = "echo 'WARNING: x' >&2
        echo 'ERROR: [youtube] abc: Video unavailable' >&2
        exit 1";
    let body = format!(": > \"$out.ytdl\"\nprintf half > \"$part\"\n{fail}");
    let result = fetch(&dir, fake(&dir, &body), "abc");
    let expected = other("Video unavailable");
    assert_eq!(result, Err(DownloadError::YtDlp(expected.clone())));
    assert_eq!(file_names(&media(&dir)), [""; 0]);
    assert_eq!(titles(&dir, fake(&dir, fail), abc()), Err(expected));
}

#[cfg(target_os = "linux")]
#[test]
fn ac_11_exit_code_is_the_reason_without_a_message() {
    let dir = data("ac_11_code", &[]);
    for (body, code) in [("exit 3", 3), ("kill -9 $$", 137)] {
        let expected = YtDlpError::Exited(code);
        let result = fetch(&dir, fake(&dir, body), "abc");
        assert_eq!(result, Err(DownloadError::YtDlp(expected.clone())));
        assert_eq!(titles(&dir, fake(&dir, body), abc()), Err(expected));
    }

    let mut tui = open(Library::default());
    tui.send(loaded("u", Err(YtDlpError::Exited(3))));
    assert_status(&tui, "Cannot load u: yt-dlp exited with 3");
}

#[cfg(target_os = "linux")]
#[test]
fn fr_8_success_without_a_result_is_an_error() {
    let dir = data("fr_8", &[]);
    let result = fetch(&dir, fake(&dir, "exit 0"), "abc");
    assert!(result.is_err(), "{result:?}");
    let result = titles(&dir, fake(&dir, "exit 0"), abc());
    assert!(matches!(result, Err(YtDlpError::Other(_))), "{result:?}");
}

#[test]
fn ac_12_missing_yt_dlp_is_the_reason() {
    let dir = data("ac_12", &[]);
    let missing = || YtDlp {
        program: dir.0.join("missing").into(),
        load_timeout: TIMEOUT,
        first_output: TIMEOUT,
        silence: TIMEOUT,
        ..YtDlp::default()
    };
    let result = fetch(&dir, missing(), "abc");
    let expected = DownloadError::YtDlp(YtDlpError::NotInstalled);
    assert_eq!(result, Err(expected));

    let mut tui = open(Library::default());
    let actions = enter(&mut tui, WATCH);
    let (mut worker, events) = worker(&dir, missing());
    for action in actions {
        worker.start(action);
    }
    let actions = tui.send(receive(&events));
    worker.finish();

    let message = format!("Cannot load {WATCH}: {NOT_INSTALLED}");
    assert_cut_status(&tui, &message);
    assert_eq!(actions, [log(&message)]);
}

#[cfg(target_os = "linux")]
#[test]
fn ac_13_cancel_ends_every_process_and_leaves_no_file() {
    for (name, start) in [("ac_13", ""), ("ac_13_stubborn", STUBBORN)] {
        let dir = data(name, &["other.mp3"]);
        let processes = Processes::new(&dir);
        let yt_dlp = fake(&dir, &format!("{start}{HANG}"));
        let (mut worker, events) = worker(&dir, yt_dlp);
        worker.start(download_track(7, "abc"));
        processes.wait_until_running();

        worker.start(Action::CancelDownload(7));

        processes.assert_ended();
        worker.finish();
        assert_eq!(file_names(&media(&dir)), ["other.mp3"]);
        let (_, result) = download_result(&events);
        assert!(result.is_err(), "{result:?}");
        assert_eq!(file_names(&media(&dir)), ["other.mp3"]);
    }
}

/// The released program unpacks itself to a temporary directory, which it removes when it is asked
/// to end and leaves behind when it is killed.
#[cfg(target_os = "linux")]
#[test]
fn fr_12_yt_dlp_can_clean_up_when_it_is_stopped() {
    let dir = data("fr_12_clean", &[]);
    let processes = Processes::new(&dir);
    let start = "trap ': > \"$dir/cleaned\"; exit 1' TERM\n";
    let (mut worker, _events) = worker(&dir, fake(&dir, &format!("{start}{HANG}")));
    worker.start(download_track(1, "abc"));
    processes.wait_until_running();
    worker.start(Action::CancelDownload(1));
    worker.finish();
    processes.assert_ended();
    assert!(dir.0.join("cleaned").exists());
}

/// The released program leaves what it has unpacked when it is stopped too early or killed.
#[cfg(target_os = "linux")]
#[test]
fn fr_12_no_temporary_files_of_yt_dlp_are_left() {
    let unpack = "printf '%s' \"$TMPDIR\" > \"$dir/temporary\"\n\
                  mkdir \"$TMPDIR/_MEI1\" && : > \"$TMPDIR/_MEI1/file\"\n";
    for (name, end) in [("stopped", ""), ("killed", STUBBORN), ("ended", "finish\n")] {
        let dir = data(&format!("fr_12_temporary_{name}"), &[]);
        let hangs = name != "ended";
        let hang = if hangs { HANG } else { "" };
        let processes = hangs.then(|| Processes::new(&dir));
        let yt_dlp = fake(&dir, &format!("{end}{unpack}{hang}"));
        let (mut worker, events) = worker(&dir, yt_dlp);
        worker.start(download_track(1, "abc"));
        if let Some(processes) = processes {
            processes.wait_until_running();
        } else {
            download_result(&events).1.unwrap();
        }

        worker.finish();

        let used = PathBuf::from(fs::read_to_string(dir.0.join("temporary")).unwrap());
        // One of its own, so that nothing else is deleted with it.
        assert_eq!(used.parent(), Some(&*std::env::temp_dir()), "{name}");
        assert!(!used.exists(), "{name}: {used:?}");
    }
}

/// The user can quit before the app handles the end of the download that it cancels.
#[cfg(target_os = "linux")]
#[test]
fn fr_12_cancel_deletes_a_file_that_has_just_finished() {
    let dir = data("fr_12_finished", &[]);
    let (mut worker, events) = worker(&dir, fake(&dir, "finish"));
    worker.start(download_track(1, "abc"));
    download_result(&events).1.unwrap();
    assert_eq!(file_names(&media(&dir)).len(), 1);
    worker.start(Action::CancelDownload(1));
    worker.finish();
    assert_eq!(file_names(&media(&dir)), [""; 0]);
}

/// `yt-dlp` may start just when the app ends.
#[cfg(target_os = "linux")]
#[test]
fn fr_12_end_right_after_the_start_stops_yt_dlp() {
    for cancel in [true, false] {
        let dir = data(&format!("fr_12_start_{cancel}"), &[]);
        let (mut worker, events) = worker(&dir, fake(&dir, "sleep 60"));
        worker.start(download_track(1, "abc"));
        if cancel {
            worker.start(Action::CancelDownload(1));
        }
        worker.finish();
        let (_, result) = download_result(&events);
        assert!(result.is_err(), "{result:?}");
    }
}

#[cfg(target_os = "linux")]
struct FakeScreen;

#[cfg(target_os = "linux")]
impl Screen for FakeScreen {
    fn draw(&mut self, _app: &mut App) -> io::Result<()> {
        Ok(())
    }

    fn restore(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Runs the app with a real worker until `end`, which comes while `yt-dlp` runs, and checks that
/// it is stopped.
#[cfg(target_os = "linux")]
#[track_caller]
fn assert_stopped_by(dir: &TempDir, library: Library, keys: Vec<Event>, end: Event, code: u8) {
    let processes = Processes::new(dir);
    let yt_dlp = fake(dir, &format!("{STUBBORN}{HANG}"));
    let (mut worker, _events) = worker(dir, yt_dlp);
    let mut keys = keys.into_iter();
    let mut end = Some(end);
    let next_event = || {
        Ok(keys.next().unwrap_or_else(|| {
            processes.wait_until_running();
            end.take().expect("the app has not ended")
        }))
    };
    let app = App::new(Size::new(80, 24), Config::default(), library);
    let exit = run(
        app,
        &mut FakeScreen,
        &mut worker,
        next_event,
        &mut Vec::new(),
    );
    assert_eq!(exit, code);
    processes.assert_ended();
}

#[cfg(target_os = "linux")]
#[test]
fn fr_12_quitting_and_signals_stop_a_download() {
    for (name, end, code) in [
        ("quit", CTRL_C, 0),
        ("term", Event::Signal(Signal::Terminate), 143),
    ] {
        let dir = data(&format!("fr_12_{name}"), &["other.mp3"]);
        let library = with_tracks(vec![track("abc", "Song")]);
        assert_stopped_by(&dir, library, vec![key('3'), key('d')], end, code);
        // `episode-download` FR-7: the next start deletes what is left.
        prepare_media(&dir.data_dir(), &mut Library::default());
        assert_eq!(file_names(&media(&dir)), ["other.mp3"]);
    }
}

#[cfg(target_os = "linux")]
#[test]
fn fr_12_signal_stops_loading_titles() {
    let dir = data("fr_12_load", &[]);
    let mut keys = vec![key('3'), key('a')];
    keys.extend(WATCH.chars().map(key));
    keys.push(ENTER);
    let end = Event::Signal(Signal::Hangup);
    assert_stopped_by(&dir, Library::default(), keys, end, 129);
}

/// After `kill -9` of POC, the files of `yt-dlp` are still there.
#[cfg(target_os = "linux")]
#[test]
fn fr_7_start_deletes_every_unfinished_file() {
    let dir = data("fr_7_start", &["other.mp3", "my.party.mp3"]);
    // The worker cleans up after the failure, so the fake keeps a copy of what it has left.
    let body = r#"
printf half > "$part"
: > "$out.ytdl"
: > "$part-Frag1"
: > "$part-Frag1.part"
cp -r "$(dirname "$out")" "$dir/left"
exit 1"#;
    let result = fetch(&dir, fake(&dir, body), "abc");
    assert!(result.is_err(), "{result:?}");
    assert_eq!(file_names(&media(&dir)), ["my.party.mp3", "other.mp3"]);
    let left = dir.0.join("left");
    assert_eq!(file_names(&left).len(), 6);
    fs::remove_dir_all(media(&dir)).unwrap();
    fs::rename(left, media(&dir)).unwrap();

    prepare_media(&dir.data_dir(), &mut Library::default());

    assert_eq!(file_names(&media(&dir)), ["my.party.mp3", "other.mp3"]);
}

#[test]
fn fr_8_start_forgets_the_missing_file_of_a_track() {
    let dir = data("fr_8_start", &["t1.m4a"]);
    let library = with_tracks(vec![downloaded_track(1), downloaded_track(2)]);
    dir.write_library(library.to_json());
    let tui = open(restart(&dir));
    assert_rows(&tui, &[("T1", "✓ downloaded"), ("T2", "")]);
}

/// A fake that says nothing never lets a test wait for the real limits.
#[cfg(target_os = "linux")]
#[test]
fn fr_16_yt_dlp_that_hangs_is_stopped() {
    let short = Duration::from_millis(50);
    let dir = data("fr_7_first", &[]);
    let silent = YtDlp {
        first_output: short,
        ..fake(&dir, "sleep 60")
    };
    let result = fetch(&dir, silent, "abc");
    let timed_out = DownloadError::YtDlp(YtDlpError::TimedOut);
    assert_eq!(result, Err(timed_out.clone()));
    assert_eq!(file_names(&media(&dir)), [""; 0]);

    let dir = data("fr_7_silence", &[]);
    let processes = Processes::new(&dir);
    let stalled = YtDlp {
        silence: short,
        ..fake(&dir, HANG)
    };
    assert_eq!(fetch(&dir, stalled, "abc"), Err(timed_out));
    processes.wait_until_running();
    processes.assert_ended();
    assert_eq!(file_names(&media(&dir)), [""; 0]);

    let dir = data("fr_4_hang", &[]);
    let stalled = YtDlp {
        load_timeout: short,
        ..fake(&dir, "sleep 60")
    };
    assert_eq!(titles(&dir, stalled, abc()), Err(YtDlpError::TimedOut));

    let mut tui = open(Library::default());
    tui.send(loaded("u", Err(YtDlpError::TimedOut)));
    assert_status(&tui, "Cannot load u: yt-dlp timed out");
}

/// Prints a playlist with the tracks `1` to `5000`, in about 170 kB.
#[cfg(target_os = "linux")]
const LARGE_PLAYLIST: &str = r#"
printf '{"_type": "playlist", "entries": ['
seq 5000 | sed 's/.*/{"id": "&", "title": "T&"},/'
echo 'null]}'
"#;

/// Only reached when a limit that should not matter decides.
#[cfg(target_os = "linux")]
const WRONG_LIMIT: Duration = Duration::from_secs(10);

/// The output does not end when `yt-dlp` does, because another process still has it open.
#[cfg(target_os = "linux")]
#[test]
fn fr_16_titles_are_used_when_yt_dlp_ends_before_its_output() {
    let dir = data("fr_16_titles", &[]);
    let yt_dlp = YtDlp {
        load_timeout: WRONG_LIMIT,
        ..fake(&dir, &format!("{LARGE_PLAYLIST}sleep 60 &"))
    };
    let result = titles(&dir, yt_dlp, abc());
    let expected: Vec<Track> = (1..=5000)
        .map(|n| track(&n.to_string(), &format!("T{n}")))
        .collect();
    assert!(result == Ok(expected), "{:?}", result.map(|t| t.len()));
}

/// The limit on the output of loading titles is none for a download, which prints its progress as
/// long as it runs.
#[cfg(target_os = "linux")]
#[test]
fn fr_16_file_is_used_when_yt_dlp_ends_before_its_output() {
    let dir = data("fr_16_file", &[]);
    let body = "seq 5000 | sed 's/.*/POC & 5000 NA/'\nfinish\nsleep 60 &";
    let yt_dlp = YtDlp {
        first_output: WRONG_LIMIT,
        silence: WRONG_LIMIT,
        max_output: 1000,
        ..fake(&dir, body)
    };
    let file = fetch(&dir, yt_dlp, "abc").unwrap();
    assert_eq!(file_names(&media(&dir)), [file.name]);
}

#[cfg(target_os = "linux")]
#[test]
fn fr_4_too_much_output_is_a_failure() {
    let dir = data("fr_4_output", &[]);
    // Without a line break, and without an end of its own.
    let endless = "head -c 200000 /dev/zero | tr '\\0' x\nsleep 60";
    for body in [LARGE_PLAYLIST, endless] {
        let yt_dlp = YtDlp {
            load_timeout: WRONG_LIMIT,
            max_output: 100_000,
            ..fake(&dir, body)
        };
        let result = titles(&dir, yt_dlp, abc());
        let result = result.map(|tracks| tracks.len());
        assert_eq!(result, Err(other("too much output")), "{body}");
    }
}

/// `library.json` can hold anything.
#[cfg(target_os = "linux")]
#[test]
fn fr_3_invalid_id_never_reaches_the_command_line() {
    let dir = data("fr_3", &[]);
    for id in ["", "a b", "../x", "a&list=b", "a\nb"] {
        let result = fetch(&dir, fake(&dir, "finish"), id);
        assert!(result.is_err(), "{id:?}");
        assert!(!dir.0.join("args").exists(), "{id:?}");
    }
    assert_eq!(file_names(&media(&dir)), [""; 0]);
}

/// The whole way, from the URL to the saved library.
#[cfg(target_os = "linux")]
#[test]
fn fr_5_added_track_is_downloaded_by_the_real_worker() {
    let dir = data("whole", &[]);
    let body = r#"
if [ -n "$json" ]; then
    echo '{"id": "abc_-123456", "title": "Song 曲"}'
else
    finish
fi"#;
    let mut tui = open(Library::default());
    let (mut worker, events) = worker(&dir, fake(&dir, body));
    for action in enter(&mut tui, WATCH) {
        worker.start(action);
    }
    loop {
        let event = receive(&events);
        let is_end = matches!(event, Event::DownloadFinished { .. });
        for action in tui.send(event) {
            worker.start(action);
        }
        if is_end {
            break;
        }
    }
    worker.finish();

    assert_status(&tui, "Downloaded: Song 曲");
    let mut tui = open(restart(&dir));
    assert_rows(&tui, &[("Song 曲", "✓ downloaded")]);
    let actions = tui.send(ENTER);
    assert_eq!(file_names(&media(&dir)), [played(&actions).1]);
}

/// A library that is larger than the buffer of a pipe.
#[cfg(unix)]
fn large_library() -> Library {
    with_tracks(vec![track("a", &"x".repeat(1_000_000))])
}

/// Starts a save that waits until the returned file is read.
#[cfg(unix)]
fn blocked_save(dir: &Path, worker: &mut BackgroundWorker) -> File {
    let pipe = dir.join("library.json.tmp");
    assert!(
        Command::new("mkfifo")
            .arg(&pipe)
            .status()
            .unwrap()
            .success()
    );
    worker.start(Action::SaveLibrary(large_library()));
    // Waits until the save opens the pipe. Its write needs a reader.
    File::open(pipe).unwrap()
}

/// Each save fails here, so each one that is written sends an event.
#[cfg(unix)]
#[test]
fn saver_writes_only_the_newest_of_consecutive_saves() {
    let dir = data("saver", &["e1.mp3"]);
    fs::create_dir_all(dir.data_dir().join("library.json/x")).unwrap();
    let (sender, events) = channel();
    let mut worker = BackgroundWorker::new(dir.data_dir(), None, sender);
    let mut pipe = blocked_save(&dir.data_dir(), &mut worker);
    let save = || Action::SaveLibrary(Library::default());
    for _ in 0..5 {
        worker.start(save());
    }
    worker.start(Action::DeleteFile {
        title: "E1".to_owned(),
        file: "e1.mp3".to_owned(),
    });
    for _ in 0..5 {
        worker.start(save());
    }

    io::copy(&mut pipe, &mut io::sink()).unwrap();
    worker.finish();

    let events = events.try_iter().map(|event| match event.unwrap() {
        Event::SaveFailed(_) => "save",
        Event::FileDeleted { .. } => "delete",
        event => panic!("{event:?}"),
    });
    let events: Vec<&str> = events.collect();
    assert_eq!(events, ["save", "save", "delete", "save"]);
}

#[cfg(unix)]
#[test]
fn saver_writes_the_newest_library() {
    let dir = data("saver_newest", &[]);
    let (sender, events) = channel();
    let mut worker = BackgroundWorker::new(dir.data_dir(), None, sender);
    let pipe = blocked_save(&dir.data_dir(), &mut worker);
    for id in ["1", "2", "3"] {
        worker.start(Action::SaveLibrary(with_tracks(vec![track(id, id)])));
    }

    // Without a reader, the write fails. Linux also cannot sync a pipe, but macOS can.
    drop(pipe);
    worker.finish();

    // Only the save to the pipe fails.
    assert_eq!(events.try_iter().count(), 1);
    assert_eq!(worker.save_error(), None);
    let newest = with_tracks(vec![track("3", "3")]);
    assert_eq!(load_library(&dir.data_dir()), Ok(newest));
}
