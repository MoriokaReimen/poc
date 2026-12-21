//! Acceptance tests of `specs/episode-download/requirement.md`.

mod common;

use std::fs;
use std::io::{self, BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::Duration;

use common::{
    ENTER, ESC, TempDir, Tui, assert_dialog, assert_no_dialog, episode, file_names, key, list_row,
    panel_row, podcast, stderr,
};
use poc::{
    Action, BackgroundWorker, Config, DownloadConfig, DownloadError, DownloadedFile, Event,
    ItemState, Library, Worker, download, load_library, prepare_media,
};

const FEED: &str = "https://a.example/feed";
/// The hints of the Downloads tab with downloads (easy-controls FR-2).
const HINTS: &str = " ? Help  q Quit  Enter Open or play  x Remove";
const CONFIRM_KEYS: &str = "y: Yes  n: No";
const TIME: &str = "2026-12-20T10:00:00Z";

/// Longer than any step on 127.0.0.1 takes.
const TIMEOUT: Duration = Duration::from_secs(30);

/// The library of the spec.
fn library() -> Library {
    let episodes = (1..=5)
        .map(|n| episode(&format!("E{n}"), &format!("2026-12-0{}", 6 - n)))
        .collect();
    Library {
        podcasts: vec![podcast(FEED, "Alpha", episodes)],
        ..Library::default()
    }
}

/// Makes `E<n>` a downloaded episode with the file `e<n>.mp3`. A higher `n` is an older download.
fn set_downloaded(library: &mut Library, n: usize, size: u64) {
    library.podcasts[0].episodes[n - 1].state = ItemState {
        file: Some(format!("e{n}.mp3")),
        size: Some(size),
        downloaded_at: Some(format!("2026-12-1{}T10:00:00Z", 9 - n).parse().unwrap()),
        ..ItemState::default()
    };
}

/// The app with `library`, the episode list of its first podcast open, and `parallel` downloads.
fn open(library: Library, parallel: usize) -> Tui {
    let config = Config {
        download: DownloadConfig { parallel },
        ..Config::default()
    };
    let mut tui = Tui::new(80, 24, config, library);
    tui.send(ENTER);
    tui
}

/// The app of the spec, with `parallel = 3`.
fn start() -> Tui {
    open(library(), 3)
}

/// The IDs and URLs of the downloads that `actions` start.
fn downloads(actions: &[Action]) -> Vec<(u64, &str)> {
    let downloads = actions.iter().filter_map(|action| match action {
        Action::Download { id, url } => Some((*id, url.as_str())),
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

/// The libraries that `actions` save.
fn saved(actions: &[Action]) -> Vec<&Library> {
    let libraries = actions.iter().filter_map(|action| match action {
        Action::SaveLibrary(library) => Some(library),
        _ => None,
    });
    libraries.collect()
}

fn progress(id: u64, received: u64, total: Option<u64>) -> Event {
    Event::DownloadProgress {
        id,
        received,
        total,
    }
}

fn ended(id: u64, time: &str, result: Result<DownloadedFile, DownloadError>) -> Event {
    let time = time.parse().unwrap();
    Event::DownloadFinished { id, time, result }
}

fn finished(id: u64, name: &str, size: u64) -> Event {
    let name = name.to_owned();
    ended(id, TIME, Ok(DownloadedFile { name, size }))
}

fn failed(id: u64, error: DownloadError) -> Event {
    ended(id, TIME, Err(error))
}

fn delete(title: &str, file: &str) -> Action {
    Action::DeleteFile {
        title: title.to_owned(),
        file: file.to_owned(),
    }
}

fn deleted(title: &str, file: &str, result: Result<(), &str>) -> Event {
    Event::FileDeleted {
        title: title.to_owned(),
        file: file.to_owned(),
        result: result.map_err(str::to_owned),
    }
}

fn log(message: &str) -> Action {
    Action::Log(message.to_owned())
}

/// A server on 127.0.0.1 that gives every request the same answer.
struct Server {
    url: String,
    /// While this exists, the server keeps the connection open after the answer.
    hold: Option<Sender<()>>,
}

impl Server {
    /// `length` is the announced length of the `size` bytes that are sent.
    fn new(status: &str, length: Option<usize>, size: usize, hold: bool) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!(
            "http://{}/Show%20One.MP3?x=1",
            listener.local_addr().unwrap()
        );
        let length = length.map_or(String::new(), |n| format!("Content-Length: {n}\r\n"));
        let head = format!("HTTP/1.1 {status}\r\n{length}Connection: close\r\n\r\n");
        let answer = [head.as_bytes(), &audio(size)].concat();
        let (sender, released) = channel::<()>();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let request = BufReader::new(stream.try_clone().unwrap());
                // The request ends with an empty line.
                for line in request.lines() {
                    if line.map_or(true, |line| line.is_empty()) {
                        break;
                    }
                }
                // The client may close the connection before it has read everything.
                let _ = stream.write_all(&answer);
                // Returns when the test drops the sender.
                let _ = released.recv();
            }
        });
        let hold = hold.then_some(sender);
        Self { url, hold }
    }

    /// Announces and sends `size` bytes.
    fn whole(size: usize) -> Self {
        Self::new("200 OK", Some(size), size, false)
    }

    /// Announces 1000 bytes, sends 400 and then nothing more.
    fn stalled() -> Self {
        Self::new("200 OK", Some(1000), 400, true)
    }
}

/// The content that the servers send.
fn audio(size: usize) -> Vec<u8> {
    (0..=250).cycle().take(size).collect()
}

/// A new directory for the files of POC, with the media directory.
fn data(name: &str) -> TempDir {
    let dir = TempDir::new(name);
    fs::create_dir_all(media(&dir)).unwrap();
    dir
}

fn media(dir: &TempDir) -> PathBuf {
    dir.data_dir().join("media")
}

fn worker(dir: &TempDir) -> (BackgroundWorker, Receiver<io::Result<Event>>) {
    let (sender, events) = channel();
    (BackgroundWorker::new(dir.data_dir(), None, sender), events)
}

fn receive(events: &Receiver<io::Result<Event>>) -> Event {
    let event = events.recv_timeout(TIMEOUT);
    event.expect("the worker sends no event").unwrap()
}

/// Gives `actions` to a new real worker, finishes it and returns the events that it sent.
fn run_actions(dir: &TempDir, actions: Vec<Action>) -> Vec<Event> {
    let (mut worker, events) = worker(dir);
    for action in actions {
        worker.start(action);
    }
    worker.finish();
    events.try_iter().map(Result::unwrap).collect()
}

/// Runs the real download code on `server`, with the stem `s`.
fn fetch(server: &Server, media: &Path) -> Result<DownloadedFile, DownloadError> {
    let cancelled = AtomicBool::new(false);
    download(&server.url, media, "s", TIMEOUT, &cancelled, |_, _| {})
}

#[test]
fn ac_1_progress_is_shown_in_percent_or_mb() {
    let mut tui = start();
    assert_eq!(tui.row(3), list_row("E1", "2026-12-05"));

    let id = started(&tui.send(key('d')), "E1");

    assert_eq!(tui.send(progress(id, 250, Some(1000))), []);
    assert_eq!(tui.row(3), list_row("E1", "↓ 25%  2026-12-05"));
    assert_eq!(tui.send(progress(id, 2_500_000, None)), []);
    assert_eq!(tui.row(3), list_row("E1", "↓ 2 MB  2026-12-05"));
}

#[test]
fn fr_9_episode_without_a_date_shows_its_state_alone() {
    let mut library = library();
    library.podcasts[0].episodes[0].published = None;
    let mut tui = open(library, 3);
    assert_eq!(tui.row(3), list_row("E1", ""));
    let id = started(&tui.send(key('d')), "E1");
    tui.send(progress(id, 250, Some(1000)));
    assert_eq!(tui.row(3), list_row("E1", "↓ 25%"));
}

#[test]
fn ac_2_finished_download_is_saved_and_shown() {
    let mut tui = start();
    let id = started(&tui.send(key('d')), "E1");

    let actions = tui.send(finished(id, "1-2.mp3", 1000));

    assert_eq!(tui.row(3), list_row("E1", "✓ downloaded  2026-12-05"));
    assert_eq!(tui.row(24), " Downloaded: E1");
    let mut expected = library();
    expected.podcasts[0].episodes[0].state = ItemState {
        file: Some("1-2.mp3".to_owned()),
        size: Some(1000),
        downloaded_at: Some(TIME.parse().unwrap()),
        ..ItemState::default()
    };
    assert_eq!(actions, [Action::SaveLibrary(expected)]);
}

/// The whole way, with the real worker and a local server.
#[test]
fn ac_2_media_directory_holds_the_file_that_the_library_names() {
    let dir = data("ac_2");
    let server = Server::whole(300_000);
    let mut library = library();
    library.podcasts[0].episodes[0].audio_url = server.url.clone();
    let mut tui = open(library, 3);
    let (mut worker, events) = worker(&dir);

    for action in tui.send(key('d')) {
        worker.start(action);
    }
    loop {
        let event = receive(&events);
        let ended = matches!(event, Event::DownloadFinished { .. });
        for action in tui.send(event) {
            worker.start(action);
        }
        if ended {
            break;
        }
    }
    worker.finish();

    assert_eq!(tui.row(24), " Downloaded: E1");
    let files = file_names(&media(&dir));
    assert_eq!(files.len(), 1, "{files:?}");
    let name = &files[0];
    assert!(name.ends_with(".mp3"), "{name}");
    let allowed = |c| matches!(c, 'a'..='z' | '0'..='9' | '-' | '.');
    assert!(name.chars().all(allowed), "{name}");
    assert_eq!(fs::read(media(&dir).join(name)).unwrap(), audio(300_000));

    let saved = load_library(&dir.data_dir()).unwrap();
    let state = &saved.podcasts[0].episodes[0].state;
    assert_eq!(state.file.as_ref(), Some(name));
    assert_eq!(state.size, Some(300_000));
    assert!(state.downloaded_at.is_some());
}

#[test]
fn fr_3_files_of_the_same_url_have_different_names() {
    let dir = data("fr_3");
    let server = Server::whole(10);
    let (mut worker, events) = worker(&dir);
    for id in [1, 2] {
        let url = server.url.clone();
        worker.start(Action::Download { id, url });
    }
    let mut names = Vec::new();
    while names.len() < 2 {
        if let Event::DownloadFinished { result, .. } = receive(&events) {
            names.push(result.unwrap().name);
        }
    }
    names.sort();
    assert_ne!(names[0], names[1]);
    assert_eq!(file_names(&media(&dir)), names);
}

#[test]
fn fr_3_data_goes_to_a_part_file_that_is_renamed() {
    let dir = data("fr_3_part");
    let media = media(&dir);
    for (length, total) in [(Some(5000), Some(5000)), (None, None)] {
        let server = Server::new("200 OK", length, 5000, false);
        let mut last = (0, None);

        let cancelled = AtomicBool::new(false);
        let file = download(
            &server.url,
            &media,
            "1-2",
            TIMEOUT,
            &cancelled,
            |n, total| {
                assert_eq!(file_names(&media), ["1-2.part"]);
                assert!(n > last.0, "{n} after {last:?}");
                last = (n, total);
            },
        );

        let name = "1-2.mp3".to_owned();
        assert_eq!(file, Ok(DownloadedFile { name, size: 5000 }));
        assert_eq!(last, (5000, total));
        assert_eq!(file_names(&media), ["1-2.mp3"]);
        assert_eq!(fs::read(media.join("1-2.mp3")).unwrap(), audio(5000));
        fs::remove_file(media.join("1-2.mp3")).unwrap();
    }
}

#[test]
fn ac_3_three_downloads_run_and_the_others_wait() {
    let config = Config::parse("[download]\nparallel = 3").unwrap();
    for config in [Config::default(), config] {
        let mut tui = Tui::new(80, 24, config, library());
        tui.send(ENTER);

        let actions = tui.type_text("djdjdjdjd");

        let running = downloads(&actions);
        let urls: Vec<&str> = running.iter().map(|(_, url)| *url).collect();
        let expected = ["E1", "E2", "E3"].map(|id| format!("https://audio.example/{id}.mp3"));
        assert_eq!(urls, expected);
        for (id, _) in &running {
            tui.send(progress(*id, 1, Some(10)));
        }
        for (row, title, right) in [
            (3, "E1", "↓ 10%  2026-12-05"),
            (4, "E2", "↓ 10%  2026-12-04"),
            (5, "E3", "↓ 10%  2026-12-03"),
            (6, "E4", "○ queued  2026-12-02"),
            (7, "E5", "○ queued  2026-12-01"),
        ] {
            assert_eq!(tui.row(row), list_row(title, right));
        }

        started(&tui.send(finished(running[1].0, "2.mp3", 10)), "E4");
        assert_eq!(tui.row(7), list_row("E5", "○ queued  2026-12-01"));
        let error = DownloadError::Status(500);
        started(&tui.send(failed(running[0].0, error)), "E5");
    }
}

#[test]
fn ac_3_one_download_runs_with_parallel_1() {
    let config = Config::parse("[download]\nparallel = 1\n").unwrap();
    let mut tui = Tui::new(80, 24, config, library());
    tui.send(ENTER);
    let actions = tui.type_text("djdjd");
    started(&actions, "E1");
    assert_eq!(tui.row(4), list_row("E2", "○ queued  2026-12-04"));
    assert_eq!(tui.row(5), list_row("E3", "○ queued  2026-12-03"));
}

#[test]
fn ac_4_failed_download_is_reported_and_the_other_goes_on() {
    let mut tui = start();
    let first = started(&tui.send(key('d')), "E1");
    let second = started(&tui.type_text("jd"), "E2");

    let actions = tui.send(failed(first, DownloadError::Status(500)));

    assert_eq!(actions, [log("Cannot download E1: HTTP 500")]);
    assert_eq!(tui.row(24), " Cannot download E1: HTTP 500");
    assert_eq!(tui.row(3), list_row("E1", "✗ failed  2026-12-05"));
    tui.send(progress(second, 500, Some(1000)));
    assert_eq!(tui.row(4), list_row("E2", "↓ 50%  2026-12-04"));

    let third = started(&tui.type_text("kd"), "E1");
    assert_ne!(third, first);
    tui.send(progress(third, 1, Some(1000)));
    assert_eq!(tui.row(3), list_row("E1", "↓ 0%  2026-12-05"));
}

#[test]
fn ac_4_error_status_leaves_no_file() {
    let dir = data("ac_4");
    for (status, code) in [("404 Not Found", 404), ("500 Internal Server Error", 500)] {
        let server = Server::new(status, Some(100), 100, false);
        let result = fetch(&server, &media(&dir));
        assert_eq!(result, Err(DownloadError::Status(code)));
        assert_eq!(file_names(&media(&dir)), [""; 0]);
    }
}

#[test]
fn ac_5_file_that_ends_early_is_incomplete() {
    let dir = data("ac_5");
    let server = Server::new("200 OK", Some(1000), 400, false);
    let result = fetch(&server, &media(&dir));
    assert_eq!(result, Err(DownloadError::Incomplete));
    assert_eq!(file_names(&media(&dir)), [""; 0]);
}

#[test]
fn ac_5_incomplete_file_is_the_reason() {
    let mut tui = start();
    let id = started(&tui.send(key('d')), "E1");
    let actions = tui.send(failed(id, DownloadError::Incomplete));
    let message = "Cannot download E1: incomplete file";
    assert_eq!(tui.row(24), format!(" {message}"));
    assert_eq!(actions, [log(message)]);
}

#[test]
fn fr_5_message_of_the_library_or_the_system_is_the_reason() {
    let mut tui = start();
    let id = started(&tui.send(key('d')), "E1");
    tui.send(failed(id, DownloadError::Other("disk\nfull".to_owned())));
    assert_eq!(tui.row(24), " Cannot download E1: disk full");

    let is_other = |result: Result<DownloadedFile, DownloadError>| {
        let Err(DownloadError::Other(message)) = result else {
            panic!("{result:?}");
        };
        assert_ne!(message, "");
    };
    let dir = data("fr_5");
    // Nothing can be written here.
    is_other(fetch(&Server::whole(10), &dir.0.join("missing")));
    // Closes every connection without an answer.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/1.mp3", listener.local_addr().unwrap());
    thread::spawn(move || listener.incoming().for_each(drop));
    is_other(fetch(&Server { url, hold: None }, &media(&dir)));
    assert_eq!(file_names(&media(&dir)), [""; 0]);
}

/// The server never sends more, so the result does not depend on how fast the test runs.
#[test]
fn fr_6_download_without_new_data_fails() {
    let dir = data("fr_6");
    let silent = Server::new("200 OK", Some(1000), 0, true);
    // The system accepts the connection; nothing reads the request.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let no_answer = format!("http://{}/1.mp3", listener.local_addr().unwrap());
    for url in [&Server::stalled().url, &silent.url, &no_answer] {
        let silence = Duration::from_millis(50);
        let cancelled = AtomicBool::new(false);
        let result = download(url, &media(&dir), "s", silence, &cancelled, |_, _| {});
        assert!(
            matches!(&result, Err(DownloadError::Other(m)) if !m.is_empty()),
            "{result:?}"
        );
        assert_eq!(file_names(&media(&dir)), [""; 0]);
    }
}

/// `E1` is downloaded, `E2` has failed, `E3` runs at 10% and `E4` is queued. Returns the ID of `E3`.
fn with_every_state() -> (Tui, u64) {
    let mut library = library();
    set_downloaded(&mut library, 1, 1_200_000);
    let mut tui = open(library, 1);
    let e2 = started(&tui.type_text("jd"), "E2");
    tui.send(failed(e2, DownloadError::Status(500)));
    let e3 = started(&tui.type_text("jdjd"), "E3");
    tui.send(progress(e3, 100, Some(1000)));
    (tui, e3)
}

#[test]
fn ac_6_downloads_tab_lists_every_state() {
    let (mut tui, _) = with_every_state();
    assert_eq!(tui.send(key('4')), []);
    // charts FR-10: the Downloads tab shows a gauge before the percentage.
    assert_eq!(tui.row(3), list_row("E3", "↓ ▰▱▱▱▱▱▱▱▱▱ 10%"));
    assert_eq!(tui.row(4), list_row("E4", "○ queued"));
    assert_eq!(tui.row(5), list_row("E2", "✗ failed"));
    assert_eq!(tui.row(6), list_row("E1", "✓ 2 MB"));
    assert_eq!(tui.row(7), panel_row("", 80));
    assert_eq!(tui.selected_rows(), [3]);
}

#[test]
fn fr_10_newest_download_is_the_first_file() {
    let mut library = library();
    // The higher the number, the older the download.
    set_downloaded(&mut library, 3, 1);
    set_downloaded(&mut library, 5, 1);
    let mut tui = open(library, 3);
    let id = started(&tui.type_text("jjjd"), "E4");
    tui.send(finished(id, "4.mp3", 3_000_000));
    tui.send(key('4'));
    assert_eq!(tui.row(3), list_row("E4", "✓ 3 MB"));
    assert_eq!(tui.row(4), list_row("E3", "✓ 1 MB"));
    assert_eq!(tui.row(5), list_row("E5", "✓ 1 MB"));
    tui.type_text("jjj");
    assert_eq!(tui.selected_rows(), [5]);
}

#[test]
fn ac_7_x_cancels_a_running_download_at_once() {
    let mut tui = start();
    let id = started(&tui.type_text("jjd"), "E3");
    tui.send(key('4'));

    assert_eq!(tui.send(key('x')), [Action::CancelDownload(id)]);

    assert_eq!(tui.row(24), " Cancelled: E3");
    assert_no_dialog(&tui);
    assert_eq!(tui.row(3), panel_row("No downloads yet", 80));
    let before = tui.rows();
    assert_eq!(tui.send(progress(id, 1, Some(2))), []);
    assert_eq!(tui.send(failed(id, DownloadError::Incomplete)), []);
    assert_eq!(tui.rows(), before);
}

/// The download can finish just before the worker gets the cancel. Then its file is not needed.
#[test]
fn ac_7_file_that_arrives_after_the_cancel_is_deleted() {
    let mut tui = start();
    let id = started(&tui.send(key('d')), "E1");
    tui.type_text("4x");
    let before = tui.rows();

    let actions = tui.send(finished(id, "late.mp3", 5));

    assert_eq!(tui.rows(), before);
    // No episode belongs to it any more, so a message would name the file.
    assert_eq!(actions, [delete("late.mp3", "late.mp3")]);
    assert_eq!(tui.send(deleted("late.mp3", "late.mp3", Ok(()))), []);
    assert_eq!(tui.rows(), before);
}

#[test]
fn ac_7_late_result_does_not_touch_a_new_request_of_the_episode() {
    let mut tui = start();
    let old = started(&tui.send(key('d')), "E1");
    tui.type_text("4x");
    let new = started(&tui.type_text("1d"), "E1");
    assert_ne!(new, old);
    tui.send(progress(new, 1, Some(4)));
    let before = tui.rows();

    assert_eq!(tui.send(progress(old, 3, Some(4))), []);
    assert_eq!(tui.send(failed(old, DownloadError::Incomplete)), []);
    let actions = tui.send(finished(old, "old.mp3", 4));
    assert_eq!(actions, [delete("old.mp3", "old.mp3")]);
    assert_eq!(tui.send(deleted("old.mp3", "old.mp3", Ok(()))), []);
    assert_eq!(tui.rows(), before);
    assert_eq!(tui.row(3), list_row("E1", "↓ 25%  2026-12-05"));

    let actions = tui.send(finished(new, "new.mp3", 4));
    let file = &saved(&actions)[0].podcasts[0].episodes[0].state.file;
    assert_eq!(file.as_deref(), Some("new.mp3"));
}

#[test]
fn fr_11_queued_and_failed_downloads_are_forgotten() {
    let (mut tui, _) = with_every_state();
    tui.type_text("4j");
    // Neither has anything to stop.
    for title in ["E4", "E2"] {
        assert_eq!(tui.send(key('x')), []);
        assert_eq!(tui.row(24), format!(" Cancelled: {title}"));
    }
    // charts FR-10: the Downloads tab shows a gauge before the percentage.
    assert_eq!(tui.row(3), list_row("E3", "↓ ▰▱▱▱▱▱▱▱▱▱ 10%"));
    assert_eq!(tui.row(4), list_row("E1", "✓ 2 MB"));
    tui.send(key('1'));
    assert_eq!(tui.row(4), list_row("E2", "2026-12-04"));
    assert_eq!(tui.row(6), list_row("E4", "2026-12-02"));
}

#[test]
fn fr_2_next_download_starts_after_a_cancel() {
    let (mut tui, e3) = with_every_state();
    let actions = tui.type_text("4x");
    assert!(actions.contains(&Action::CancelDownload(e3)), "{actions:?}");
    started(&actions, "E4");
}

/// Starts the download of `url` on a new worker, and waits until data has arrived.
fn start_stalled(dir: &TempDir, id: u64, url: &str) -> BackgroundWorker {
    let (mut worker, events) = worker(dir);
    let url = url.to_owned();
    worker.start(Action::Download { id, url });
    let event = receive(&events);
    assert!(matches!(event, Event::DownloadProgress { .. }), "{event:?}");
    let files = file_names(&media(dir));
    assert_eq!(files.len(), 1, "{files:?}");
    assert!(files[0].ends_with(".part"), "{files:?}");
    worker
}

#[test]
fn ac_7_cancel_deletes_the_part_file_without_waiting_for_data() {
    let dir = data("ac_7");
    let mut server = Server::stalled();
    let mut worker = start_stalled(&dir, 7, &server.url);

    worker.start(Action::CancelDownload(7));
    worker.finish();

    assert_eq!(file_names(&media(&dir)), [""; 0]);
    drop(server.hold.take());
}

/// The user can quit before the app handles the end of the download that it cancels.
#[test]
fn fr_11_cancel_deletes_a_file_that_has_just_finished() {
    let dir = data("fr_11_finished");
    let server = Server::whole(10);
    let (mut worker, events) = worker(&dir);
    let url = server.url.clone();
    worker.start(Action::Download { id: 1, url });
    while !matches!(receive(&events), Event::DownloadFinished { .. }) {}
    assert_eq!(file_names(&media(&dir)).len(), 1);

    worker.start(Action::CancelDownload(1));
    worker.finish();

    assert_eq!(file_names(&media(&dir)), [""; 0]);
}

/// Otherwise `x` would cancel another download when the selected one has just finished.
#[test]
fn fr_11_selection_follows_its_download_to_another_row() {
    let mut tui = start();
    let e1 = started(&tui.send(key('d')), "E1");
    started(&tui.type_text("jd"), "E2");
    tui.send(key('4'));
    assert_eq!(tui.selected_rows(), [3]);

    tui.send(finished(e1, "1.mp3", 5));

    assert_eq!(tui.row(4), list_row("E1", "✓ 1 MB"));
    assert_eq!(tui.selected_rows(), [4]);
}

/// `E2` moves from the failed downloads to the running ones.
#[test]
fn fr_11_selection_follows_a_download_that_is_requested_again() {
    let mut tui = start();
    let first = started(&tui.send(key('d')), "E1");
    let second = started(&tui.type_text("jd"), "E2");
    tui.send(failed(first, DownloadError::Status(500)));
    tui.send(failed(second, DownloadError::Status(500)));
    tui.type_text("4j");
    assert_eq!(tui.row(4), list_row("E2", "✗ failed"));
    assert_eq!(tui.selected_rows(), [4]);

    started(&tui.send(key('d')), "E2");

    assert_eq!(tui.row(3), list_row("E2", "↓ 0 MB"));
    assert_eq!(tui.row(4), list_row("E1", "✗ failed"));
    assert_eq!(tui.selected_rows(), [3]);
}

#[test]
fn fr_11_cancelled_download_never_gets_its_final_name() {
    let dir = data("fr_11");
    let server = Server::whole(1000);
    let cancelled = AtomicBool::new(false);
    let media = media(&dir);
    let result = download(&server.url, &media, "s", TIMEOUT, &cancelled, |_, _| {
        cancelled.store(true, Ordering::SeqCst);
    });
    assert!(matches!(result, Err(DownloadError::Other(_))), "{result:?}");
    assert_eq!(file_names(&media), [""; 0]);
}

#[test]
fn fr_7_quitting_does_not_wait_for_a_download() {
    let dir = data("fr_7");
    let server = Server::stalled();
    let mut worker = start_stalled(&dir, 1, &server.url);

    worker.finish();

    // It is still there, so the worker did not wait for the end of the download.
    assert_eq!(file_names(&media(&dir)).len(), 1);
    prepare_media(&dir.data_dir(), &mut library());
    assert_eq!(file_names(&media(&dir)), [""; 0]);
}

/// The app with the downloaded `E1`, whose file exists, in the Downloads tab.
fn with_file(dir: &TempDir) -> Tui {
    fs::write(media(dir).join("e1.mp3"), "audio").unwrap();
    let mut library = library();
    set_downloaded(&mut library, 1, 5);
    let mut tui = open(library, 3);
    tui.send(key('4'));
    tui
}

#[test]
fn ac_8_confirming_deletes_the_file() {
    let dir = data("ac_8");
    let mut tui = with_file(&dir);

    assert_eq!(tui.send(key('x')), []);
    assert_dialog(
        &tui,
        "Delete file",
        "Delete the file of \"E1\"?",
        CONFIRM_KEYS,
    );

    let actions = tui.send(key('y'));
    assert_no_dialog(&tui);
    assert_eq!(actions, [delete("E1", "e1.mp3")]);
    let mut events = run_actions(&dir, actions);
    assert_eq!(events.len(), 1, "{events:?}");
    assert_eq!(file_names(&media(&dir)), [""; 0]);

    let actions = tui.send(events.remove(0));
    assert_eq!(actions, [Action::SaveLibrary(library())]);
    assert_eq!(tui.row(24), " Deleted: E1");
    assert_eq!(tui.row(3), panel_row("No downloads yet", 80));
    // The episode stays in its podcast.
    tui.send(key('1'));
    assert_eq!(tui.row(3), list_row("E1", "2026-12-05"));
}

#[test]
fn fr_12_n_and_esc_keep_the_file() {
    let dir = data("fr_12");
    for cancel in [key('n'), ESC] {
        let mut tui = with_file(&dir);
        tui.send(key('x'));
        assert_eq!(tui.send(cancel), []);
        assert_no_dialog(&tui);
        assert_eq!(tui.row(3), list_row("E1", "✓ 1 MB"));
        assert_eq!(tui.row(24), HINTS);
    }
}

/// Another download can finish while the dialog is open, which moves the rows.
#[test]
fn fr_12_dialog_deletes_the_file_that_it_names() {
    let mut library = library();
    set_downloaded(&mut library, 2, 5);
    let mut tui = open(library, 3);
    let id = started(&tui.send(key('d')), "E1");
    tui.type_text("4jx");
    tui.send(finished(id, "new.mp3", 5));
    assert_dialog(
        &tui,
        "Delete file",
        "Delete the file of \"E2\"?",
        CONFIRM_KEYS,
    );
    assert_eq!(tui.send(key('y')), [delete("E2", "e2.mp3")]);
}

#[test]
fn fr_12_selection_stays_in_the_list_after_the_last_row_is_gone() {
    let mut library = library();
    set_downloaded(&mut library, 1, 5);
    set_downloaded(&mut library, 2, 5);
    let mut tui = open(library, 3);
    let actions = tui.type_text("4jxy");
    assert_eq!(actions, [delete("E2", "e2.mp3")]);
    tui.send(deleted("E2", "e2.mp3", Ok(())));
    assert_eq!(tui.row(3), list_row("E1", "✓ 1 MB"));
    assert_eq!(tui.row(4), panel_row("", 80));
    assert_eq!(tui.selected_rows(), [3]);
}

/// The second deletion of a file that the user confirmed twice must not touch a newer file.
#[test]
fn fr_12_late_deletion_keeps_a_newer_file_of_the_episode() {
    let mut library = library();
    set_downloaded(&mut library, 1, 5);
    let mut tui = open(library, 3);
    tui.type_text("4xyxy");
    tui.send(deleted("E1", "e1.mp3", Ok(())));
    let id = started(&tui.type_text("1d"), "E1");
    tui.send(finished(id, "new.mp3", 5));
    assert_eq!(tui.send(deleted("E1", "e1.mp3", Ok(()))), []);
    assert_eq!(tui.row(3), list_row("E1", "✓ downloaded  2026-12-05"));
}

#[test]
fn fr_12_file_that_is_already_gone_counts_as_deleted() {
    let dir = data("fr_12_gone");
    let events = run_actions(&dir, vec![delete("E1", "e1.mp3")]);
    let [
        Event::FileDeleted {
            title,
            file,
            result,
        },
    ] = &events[..]
    else {
        panic!("{events:?}");
    };
    assert_eq!((title.as_str(), file.as_str()), ("E1", "e1.mp3"));
    assert_eq!(*result, Ok(()));
}

#[test]
fn ac_9_removing_a_podcast_deletes_its_files_and_downloads() {
    let dir = data("ac_9");
    let mut library = library();
    for n in [1, 2] {
        set_downloaded(&mut library, n, 5);
    }
    let mut tui = open(library, 3);
    let e3 = started(&tui.type_text("jjd"), "E3");
    let server = Server::stalled();
    let mut worker = start_stalled(&dir, e3, &server.url);
    for n in [1, 2] {
        fs::write(media(&dir).join(format!("e{n}.mp3")), "audio").unwrap();
    }
    tui.send(ESC);

    assert_eq!(tui.send(key('x')), []);
    let question = "Remove \"Alpha\" and its 2 files?";
    assert_dialog(&tui, "Remove podcast", question, CONFIRM_KEYS);
    let actions = tui.send(key('y'));

    assert_eq!(tui.row(24), " Removed: Alpha");
    assert_eq!(saved(&actions), [&Library::default()]);
    assert_eq!(downloads(&actions), []);
    for action in actions {
        worker.start(action);
    }
    worker.finish();
    assert_eq!(file_names(&media(&dir)), [""; 0]);
    assert_eq!(load_library(&dir.data_dir()), Ok(Library::default()));
    // The results of the deletions do not replace the message.
    for n in [1, 2] {
        let event = deleted(&format!("E{n}"), &format!("e{n}.mp3"), Ok(()));
        assert_eq!(tui.send(event), []);
    }
    assert_eq!(tui.row(24), " Removed: Alpha");
    tui.send(key('4'));
    assert_eq!(tui.row(3), panel_row("No downloads yet", 80));
}

/// C-25: the number of files stays visible in every language. 56 cells are free in the dialog.
#[test]
fn fr_13_long_title_does_not_hide_the_number_of_files() {
    let mut library = library();
    library.podcasts[0].title = "長".repeat(40);
    set_downloaded(&mut library, 1, 5);
    set_downloaded(&mut library, 2, 5);
    let long = |count| "長".repeat(count) + "…";
    for (language, title, question, keys) in [
        (
            "en",
            "Remove podcast",
            format!("Remove \"{}\" and its 2 files?", long(14)),
            CONFIRM_KEYS,
        ),
        (
            "ja",
            "ポッドキャストを削除",
            format!("「{}」と2個のファイルを削除しますか?", long(10)),
            "y: はい  n: いいえ",
        ),
        (
            "zh-CN",
            "删除播客",
            format!("删除“{}”和它的 2 个文件?", long(16)),
            "y: 是  n: 否",
        ),
    ] {
        let config = Config::parse(&format!("language = \"{language}\"")).unwrap();
        let mut tui = Tui::new(80, 24, config, library.clone());
        tui.send(key('x'));
        assert_dialog(&tui, title, &question, keys);
    }
}

/// C-25, for the other question of this feature.
#[test]
fn fr_12_only_the_title_in_a_long_question_is_cut() {
    let mut library = library();
    library.podcasts[0].episodes[0].title = "0123456789".repeat(7);
    set_downloaded(&mut library, 1, 5);
    let mut tui = open(library, 3);
    tui.type_text("4x");
    let title = "0123456789".repeat(3);
    let question = format!("Delete the file of \"{title}012…\"?");
    assert_dialog(&tui, "Delete file", &question, CONFIRM_KEYS);
}

#[test]
fn fr_13_podcast_without_files_has_the_short_question() {
    let mut tui = start();
    started(&tui.send(key('d')), "E1");
    tui.send(ESC);
    tui.send(key('x'));
    assert_dialog(&tui, "Remove podcast", "Remove \"Alpha\"?", CONFIRM_KEYS);
}

/// The queued downloads of the podcast go away too, and those of another one start.
#[test]
fn fr_13_only_the_downloads_of_the_podcast_are_cancelled() {
    let mut library = library();
    let beta = podcast("https://b.example/feed", "Beta", vec![episode("E1", "")]);
    library.podcasts.push(beta.clone());
    let mut tui = open(library, 1);
    let e1 = started(&tui.send(key('d')), "E1");
    assert_eq!(tui.type_text("jd"), []);
    tui.send(ESC);
    tui.send(key('j'));
    tui.send(ENTER);
    assert_eq!(tui.send(key('d')), []);
    assert_eq!(tui.row(3), list_row("E1", "○ queued"));
    tui.send(ESC);

    let actions = tui.type_text("kxy");

    assert!(actions.contains(&Action::CancelDownload(e1)), "{actions:?}");
    started(&actions, "E1");
    assert_eq!(
        saved(&actions),
        [&Library {
            podcasts: vec![beta],
            ..Library::default()
        }]
    );
    tui.send(key('4'));
    assert_eq!(tui.row(3), list_row("E1", "↓ 0 MB"));
    assert_eq!(tui.row(4), panel_row("", 80));
}

#[test]
fn ac_10_start_cleans_up_the_media_directory() {
    let dir = data("ac_10");
    for file in ["x.part", "e2.mp3", "other.mp3"] {
        fs::write(media(&dir).join(file), "audio").unwrap();
    }
    let mut content = library();
    set_downloaded(&mut content, 1, 5);
    set_downloaded(&mut content, 2, 5);
    dir.write_library(content.to_json());

    let mut library = load_library(&dir.data_dir()).unwrap();
    prepare_media(&dir.data_dir(), &mut library);

    assert_eq!(file_names(&media(&dir)), ["e2.mp3", "other.mp3"]);
    let mut tui = open(library, 3);
    assert_eq!(tui.row(3), list_row("E1", "2026-12-05"));
    assert_eq!(tui.row(4), list_row("E2", "✓ downloaded  2026-12-04"));
    tui.send(key('4'));
    assert_eq!(tui.row(3), list_row("E2", "✓ 1 MB"));
    assert_eq!(tui.row(4), panel_row("", 80));
}

#[test]
fn fr_3_start_creates_the_media_directory() {
    let dir = TempDir::new("fr_3_start");
    fs::create_dir_all(dir.data_dir()).unwrap();
    let mut library = library();
    prepare_media(&dir.data_dir(), &mut library);
    assert!(media(&dir).is_dir());
    assert_eq!(library, self::library());
}

/// A library whose `E1` names `file`, as the app has it after the start.
fn started_with_file_name(dir: &TempDir, file: &str) -> Library {
    let mut content = library();
    set_downloaded(&mut content, 1, 5);
    content.podcasts[0].episodes[0].state.file = Some(file.to_owned());
    dir.write_library(content.to_json());
    let mut library = load_library(&dir.data_dir()).unwrap();
    prepare_media(&dir.data_dir(), &mut library);
    library
}

#[test]
fn ac_11_file_outside_the_media_directory_is_never_deleted() {
    let dir = data("ac_11");
    let keep = dir.data_dir().join("keep.mp3");
    fs::write(&keep, "audio").unwrap();
    fs::create_dir(media(&dir).join("sub")).unwrap();
    fs::write(media(&dir).join("sub/keep.mp3"), "audio").unwrap();
    for file in ["../keep.mp3", keep.to_str().unwrap(), "sub/keep.mp3", ".."] {
        let library = started_with_file_name(&dir, file);
        assert_eq!(library, self::library(), "{file}");
        let mut tui = open(library, 3);
        assert_eq!(tui.row(3), list_row("E1", "2026-12-05"), "{file}");
        tui.send(ESC);
        tui.send(key('x'));
        assert_dialog(&tui, "Remove podcast", "Remove \"Alpha\"?", CONFIRM_KEYS);

        run_actions(&dir, tui.send(key('y')));

        assert!(keep.exists(), "{file}");
        assert!(media(&dir).join("sub/keep.mp3").exists(), "{file}");
    }
}

/// The worker checks the name again, whatever the app asks for.
#[test]
fn ac_11_worker_does_not_delete_outside_the_media_directory() {
    let dir = data("ac_11_worker");
    let keep = dir.data_dir().join("keep.mp3");
    fs::write(&keep, "audio").unwrap();
    for file in ["../keep.mp3", keep.to_str().unwrap()] {
        let events = run_actions(&dir, vec![delete("E1", file)]);
        assert!(
            matches!(&events[..], [Event::FileDeleted { result: Err(_), .. }]),
            "{events:?}"
        );
        assert!(keep.exists(), "{file}");
    }
}

#[test]
fn ac_12_parallel_out_of_range_stops_the_start() {
    let dir = TempDir::new("ac_12");
    for value in ["0", "11"] {
        let path = dir.write_config(format!("[download]\nparallel = {value}\n"));
        assert_eq!(
            stderr(&mut dir.poc(), 1),
            format!("poc: {path}:2: parallel must be 1 to 10\n")
        );
    }
}

#[test]
fn ac_13_second_d_does_nothing() {
    let mut tui = start();
    let id = started(&tui.type_text("dd"), "E1");
    tui.send(finished(id, "1.mp3", 5));
    assert_eq!(tui.send(key('d')), []);
    assert_eq!(tui.row(3), list_row("E1", "✓ downloaded  2026-12-05"));
}

#[test]
fn ac_13_queued_episode_is_not_requested_again() {
    let mut tui = open(library(), 1);
    let first = started(&tui.type_text("djdd"), "E1");
    let second = started(&tui.send(finished(first, "1.mp3", 5)), "E2");
    assert_eq!(tui.send(finished(second, "2.mp3", 5)).len(), 1);
}

/// C-1: `d` downloads the selected item. Only episodes can be downloaded.
#[test]
fn fr_1_d_requests_a_failed_download_again_in_the_downloads_tab_too() {
    let mut tui = Tui::with_library(library());
    for tab in ['1', '2', '3', '4'] {
        tui.send(key(tab));
        assert_eq!(tui.send(key('d')), [], "tab {tab}");
    }
    tui.send(key('1'));
    tui.send(ENTER);
    let id = started(&tui.send(key('d')), "E1");
    tui.send(failed(id, DownloadError::Incomplete));
    tui.send(key('4'));
    assert_ne!(started(&tui.send(key('d')), "E1"), id);
    assert_eq!(tui.row(3), list_row("E1", "↓ 0 MB"));
}

#[test]
fn ac_14_file_that_cannot_be_deleted_stays_listed() {
    let mut library = library();
    set_downloaded(&mut library, 1, 5);
    let mut tui = open(library, 3);
    tui.type_text("4xy");

    let actions = tui.send(deleted("E1", "e1.mp3", Err("denied")));

    assert_eq!(tui.row(24), " Cannot delete E1: denied");
    assert_eq!(actions, [log("Cannot delete E1: denied")]);
    assert_eq!(tui.row(3), list_row("E1", "✓ 1 MB"));
}

#[test]
fn fr_14_podcast_is_removed_even_if_a_file_cannot_be_deleted() {
    let mut library = library();
    set_downloaded(&mut library, 1, 5);
    let mut tui = Tui::with_library(library);
    let actions = tui.type_text("xy");
    assert_eq!(saved(&actions), [&Library::default()]);
    assert!(actions.contains(&delete("E1", "e1.mp3")), "{actions:?}");

    let actions = tui.send(deleted("E1", "e1.mp3", Err("denied")));

    assert_eq!(tui.row(24), " Cannot delete E1: denied");
    assert_eq!(actions, [log("Cannot delete E1: denied")]);
    assert_eq!(tui.row(3), panel_row("No podcasts yet", 80));
}

/// C-16: the deletion itself must fail in the worker, not only in the event of a test.
#[test]
fn fr_14_worker_reports_why_a_file_cannot_be_deleted() {
    let dir = data("fr_14");
    // A directory in place of the file.
    fs::create_dir_all(media(&dir).join("e1.mp3/x")).unwrap();
    let events = run_actions(&dir, vec![delete("E1", "e1.mp3")]);
    let [
        Event::FileDeleted {
            result: Err(reason),
            ..
        },
    ] = &events[..]
    else {
        panic!("{events:?}");
    };
    assert_ne!(reason, "");
}

/// Goes through every text, and checks them against `texts`, in the order of the table in the spec.
#[track_caller]
fn assert_texts(language: &str, confirm_keys: &str, remove_title: &str, texts: [&str; 12]) {
    let [
        queued,
        failed_state,
        downloaded,
        downloaded_message,
        not_downloaded,
        incomplete,
        cancelled,
        delete_title,
        delete_question,
        deleted_message,
        remove_question,
        not_deleted,
    ] = texts;
    let mut config = Config::parse(&format!("language = \"{language}\"")).unwrap();
    config.download.parallel = 1;
    let mut tui = Tui::new(80, 24, config, library());
    tui.send(ENTER);
    let status = |tui: &Tui, expected: &str| assert_eq!(tui.row(24), format!(" {expected}"));

    let e1 = started(&tui.type_text("djdjd"), "E1");
    let right = format!("{queued}  2026-12-04");
    assert_eq!(tui.row(4), list_row("E2", &right));
    let e2 = started(&tui.send(finished(e1, "e1.mp3", 5)), "E2");
    status(&tui, downloaded_message);
    let right = format!("{downloaded}  2026-12-05");
    assert_eq!(tui.row(3), list_row("E1", &right));
    let actions = tui.send(failed(e2, DownloadError::Incomplete));
    status(&tui, &format!("{not_downloaded}{incomplete}"));
    // C-27: the log is always in English.
    let message = log("Cannot download E2: incomplete file");
    assert!(actions.contains(&message), "{actions:?}");
    let right = format!("{failed_state}  2026-12-04");
    assert_eq!(tui.row(4), list_row("E2", &right));
    // The rows are `E3`, `E2` and `E1`.
    tui.type_text("4x");
    status(&tui, cancelled);
    tui.type_text("jx");
    assert_dialog(&tui, delete_title, delete_question, confirm_keys);
    tui.send(key('y'));
    let actions = tui.send(deleted("E1", "e1.mp3", Err("denied")));
    status(&tui, not_deleted);
    assert_eq!(actions, [log("Cannot delete E1: denied")]);
    tui.send(key('1'));
    tui.send(ESC);
    tui.send(key('x'));
    assert_dialog(&tui, remove_title, remove_question, confirm_keys);
    tui.send(ESC);
    tui.send(deleted("E1", "e1.mp3", Ok(())));
    status(&tui, deleted_message);
}

#[test]
fn c_13_japanese_texts() {
    assert_texts(
        "ja",
        "y: はい  n: いいえ",
        "ポッドキャストを削除",
        [
            "○ 待機中",
            "✗ 失敗",
            "✓ 保存済み",
            "ダウンロードしました: E1",
            "ダウンロードできません: E2: ",
            "ファイルが不完全です",
            "キャンセルしました: E3",
            "ファイルを削除",
            "「E1」のファイルを削除しますか?",
            "ファイルを削除しました: E1",
            "「Alpha」と1個のファイルを削除しますか?",
            "削除できません: E1: denied",
        ],
    );
}

#[test]
fn c_13_chinese_texts() {
    assert_texts(
        "zh-CN",
        "y: 是  n: 否",
        "删除播客",
        [
            "○ 排队中",
            "✗ 失败",
            "✓ 已下载",
            "下载完成: E1",
            "无法下载 E2: ",
            "文件不完整",
            "已取消: E3",
            "删除文件",
            "删除“E1”的文件?",
            "文件已删除: E1",
            "删除“Alpha”和它的 1 个文件?",
            "无法删除 E1: denied",
        ],
    );
}
