//! Acceptance tests of `specs/auto-delete/requirement.md`.

mod common;

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;
use std::sync::mpsc::channel;

use common::{ENTER, TempDir, Tui, episode, file_names, key, list_row, podcast, stderr, track_row};
use poc::{
    Action, BackgroundWorker, Config, DownloadError, DownloadedFile, Event, ItemKey, ItemState,
    Library, List, PlaybackCommand, Track, Worker, load_library, prepare_media,
};

const FEED: &str = "https://a.example/feed";
/// The hints of the Podcasts tab with podcasts (easy-controls FR-2).
const HINTS: &str = " ? Help  q Quit  Enter Open or play  a Add  x Remove  r Check for updates";
const NOW: &str = "2026-12-20T10:00:00Z";
const DAYS_AGO_30: &str = "2026-11-20T10:00:00Z";
const DAYS_AGO_3: &str = "2026-12-17T10:00:00Z";
const DAYS_AGO_2: &str = "2026-12-18T10:00:00Z";
const YESTERDAY: &str = "2026-12-19T10:00:00Z";
const HOUR_AGO: &str = "2026-12-20T09:00:00Z";
/// The limit of most acceptance criteria.
const LIMIT_10: &str = "[auto_delete]\nmax_total_mb = 10\n";

/// A state with the file `file`, downloaded long ago. An empty `played` is for never.
fn state(file: &str, size: u64, played: &str) -> ItemState {
    ItemState {
        file: Some(file.to_owned()),
        size: Some(size),
        downloaded_at: Some("2026-11-01T10:00:00Z".parse().unwrap()),
        played_at: (!played.is_empty()).then(|| played.parse().unwrap()),
        ..ItemState::default()
    }
}

/// The podcast `Alpha` with `E1` to `E5`. The first ones have files `e<n>.mp3` with these sizes
/// and played times; the others are not downloaded.
fn library(files: &[(u64, &str)]) -> Library {
    let mut episodes: Vec<_> = (1..=5)
        .map(|n| episode(&format!("E{n}"), &format!("2026-12-0{}", 6 - n)))
        .collect();
    for (n, (episode, (size, played))) in (1..).zip(episodes.iter_mut().zip(files)) {
        episode.state = state(&format!("e{n}.mp3"), *size, played);
    }
    Library {
        podcasts: vec![podcast(FEED, "Alpha", episodes)],
        ..Library::default()
    }
}

/// The track `T1` with the file `t1.m4a`.
fn track(size: u64, played: &str) -> Track {
    Track {
        id: "t1".to_owned(),
        title: "T1".to_owned(),
        state: state("t1.m4a", size, played),
    }
}

fn episode_key(id: &str) -> ItemKey {
    ItemKey::Episode {
        podcast: FEED.to_owned(),
        id: id.to_owned(),
    }
}

fn list(items: Vec<ItemKey>) -> List {
    List {
        name: "L".to_owned(),
        items,
    }
}

fn started() -> Event {
    Event::Started(NOW.parse().unwrap())
}

/// The states of all items of `library`.
fn states(library: &Library) -> impl Iterator<Item = &ItemState> {
    let podcasts = library.podcasts.iter().chain(&library.kept_podcasts);
    let episodes = podcasts.flat_map(|podcast| &podcast.episodes);
    let tracks = library.tracks.iter().chain(&library.kept_tracks);
    let tracks = tracks.map(|track| &track.state);
    episodes.map(|episode| &episode.state).chain(tracks)
}

/// The app with a fake worker that keeps the names of the files on its disk.
///
/// The worker does downloads and deletions only when the test says so, and everything else at once.
struct Poc {
    tui: Tui,
    /// What was saved last.
    library: Library,
    disk: BTreeSet<String>,
    /// Files that cannot be deleted, because of the error `denied`.
    denied: Vec<&'static str>,
    /// The IDs and URLs of the running downloads.
    downloads: Vec<(u64, String)>,
    /// The running deletions, as title and file.
    deletions: Vec<(String, String)>,
    /// The files of all deletions that were requested.
    requested: Vec<String>,
    /// The files that were played.
    played: Vec<String>,
    logs: Vec<String>,
}

impl Poc {
    /// The app before its first event, with the settings `config`. The files of `library` exist.
    fn new(config: &str, library: Library) -> Self {
        let config = Config::parse(config).unwrap();
        let files = states(&library).filter_map(|state| state.file.clone());
        Self {
            disk: files.collect(),
            tui: Tui::new(80, 24, config, library.clone()),
            library,
            denied: Vec::new(),
            downloads: Vec::new(),
            deletions: Vec::new(),
            requested: Vec::new(),
            played: Vec::new(),
            logs: Vec::new(),
        }
    }

    /// The app right after its start, when no deletion has ended yet.
    fn start(config: &str, library: Library) -> Self {
        let mut poc = Self::new(config, library);
        poc.send(started());
        poc
    }

    /// The app after its start and the deletions at startup.
    fn start_and_settle(config: &str, library: Library) -> Self {
        let mut poc = Self::start(config, library);
        poc.settle(false);
        poc
    }

    #[track_caller]
    fn send(&mut self, event: Event) {
        for action in self.tui.send(event) {
            self.work(action);
        }
    }

    #[track_caller]
    fn type_text(&mut self, text: &str) {
        for c in text.chars() {
            self.send(key(c));
        }
    }

    #[track_caller]
    fn work(&mut self, action: Action) {
        match action {
            Action::SaveLibrary(library) => self.library = library,
            Action::Log(message) => self.logs.push(message),
            Action::Download { id, url } => self.downloads.push((id, url)),
            Action::DeleteFile { title, file } => {
                self.requested.push(file.clone());
                self.deletions.push((title, file));
            }
            Action::Playback(PlaybackCommand::Play { file, .. }) => {
                let deleting = self.deletions.iter().any(|(_, deleting)| *deleting == file);
                // The player opens the file after the deletion that was requested before.
                assert!(self.disk.contains(&file) && !deleting, "{file} is gone");
                self.played.push(file);
            }
            Action::Playback(_) => {}
            action => panic!("{action:?}"),
        }
    }

    /// Ends the first download with a file of `size` bytes.
    #[track_caller]
    fn finish_download(&mut self, size: u64) {
        let (id, _) = self.downloads.remove(0);
        let name = format!("new{id}.mp3");
        self.disk.insert(name.clone());
        self.send(Event::DownloadFinished {
            id,
            time: NOW.parse().unwrap(),
            result: Ok(DownloadedFile { name, size }),
        });
    }

    /// Ends the first deletion.
    #[track_caller]
    fn finish_deletion(&mut self) {
        let (title, file) = self.deletions.remove(0);
        let mut result = Ok(());
        if self.denied.contains(&file.as_str()) {
            result = Err("denied".to_owned());
        } else {
            self.disk.remove(&file);
        }
        self.send(Event::FileDeleted {
            title,
            file,
            result,
        });
    }

    /// Ends all running work, the downloads or the deletions first, and checks that every file in
    /// the saved library exists.
    #[track_caller]
    fn settle(&mut self, downloads_first: bool) {
        while !(self.downloads.is_empty() && self.deletions.is_empty()) {
            let download = !self.downloads.is_empty();
            if download && (downloads_first || self.deletions.is_empty()) {
                self.finish_download(1);
            } else {
                self.finish_deletion();
            }
        }
        for file in states(&self.library).filter_map(|state| state.file.as_ref()) {
            assert!(self.disk.contains(file), "{file} is gone");
        }
    }

    /// Downloads `E<n>` with the episode list closed. The list stays open.
    #[track_caller]
    fn request_download(&mut self, n: usize) {
        self.send(ENTER);
        self.type_text(&"k".repeat(5));
        self.type_text(&"j".repeat(n - 1));
        self.type_text("d");
        assert_eq!(
            self.downloads.last().map(|(_, url)| url.as_str()),
            Some(&*format!("https://audio.example/E{n}.mp3"))
        );
    }

    /// The state of `E<n>` in the saved library.
    fn state(&self, n: usize) -> &ItemState {
        &self.library.podcasts[0].episodes[n - 1].state
    }

    #[track_caller]
    fn assert_status(&self, row: &str) {
        assert_eq!(self.tui.row(24), row);
    }
}

#[test]
fn ac_1_file_goes_7_days_after_playing() {
    let mut poc = Poc::start_and_settle(
        "",
        library(&[(1, "2026-12-13T10:00:00Z"), (1, "2026-12-13T10:00:01Z")]),
    );

    assert_eq!(poc.requested, ["e1.mp3"]);
    assert!(poc.disk.contains("e2.mp3"));
    poc.assert_status(" Deleted played files: 1");
    poc.send(ENTER);
    assert_eq!(poc.tui.row(3), list_row("E1", "2026-12-05"));
    assert_eq!(poc.tui.row(4), list_row("E2", "✓ played  2026-12-04"));
    // FR-5: the played time stays.
    let expected = ItemState {
        played_at: Some("2026-12-13T10:00:00Z".parse().unwrap()),
        ..ItemState::default()
    };
    assert_eq!(*poc.state(1), expected);
    assert_eq!(poc.logs, [""; 0]);
}

/// FR-5: as `episode-download` FR-12.
#[test]
fn fr_5_deleted_item_can_be_downloaded_again() {
    let mut poc = Poc::start_and_settle("", library(&[(1, DAYS_AGO_30)]));
    assert_eq!(poc.requested, ["e1.mp3"]);
    poc.request_download(1);
    poc.settle(false);
    assert!(poc.state(1).file.is_some());
    poc.assert_status(" Downloaded: E1");
}

#[test]
fn ac_2_file_that_was_played_longest_ago_goes_first() {
    let files = [YESTERDAY, DAYS_AGO_3, DAYS_AGO_2].map(|played| (5_000_000, played));
    let poc = Poc::start_and_settle(LIMIT_10, library(&files));
    assert_eq!(poc.requested, ["e2.mp3"]);
    poc.assert_status(" Deleted played files: 1");
}

#[test]
fn ac_3_total_at_the_limit_fits() {
    let files = [YESTERDAY, DAYS_AGO_3, DAYS_AGO_2].map(|played| (5_000_000, played));
    let poc = Poc::start_and_settle("[auto_delete]\nmax_total_mb = 15", library(&files));
    assert_eq!(poc.requested, [""; 0]);
    poc.assert_status(HINTS);
    // The same files do not fit in less.
    let poc = Poc::start_and_settle("[auto_delete]\nmax_total_mb = 14", library(&files));
    assert_eq!(poc.requested, ["e2.mp3"]);
}

#[test]
fn ac_4_files_that_were_never_played_stay() {
    let poc = Poc::start(LIMIT_10, library(&[(5_000_001, ""); 3]));
    assert_eq!(poc.requested, [""; 0]);
    poc.assert_status(" Downloads use 16 MB, limit 10 MB");
    // It is no error message.
    assert_eq!(poc.logs, [""; 0]);
}

/// FR-7: the total is shown instead of the number of deleted files.
#[test]
fn fr_7_total_is_shown_after_deletions_that_are_not_enough() {
    let files = [(6_000_000, YESTERDAY), (10_000_001, "")];
    let mut poc = Poc::start(LIMIT_10, library(&files));
    assert_eq!(poc.requested, ["e1.mp3"]);
    // Nothing is deleted yet.
    poc.assert_status(HINTS);
    poc.settle(false);
    poc.assert_status(" Downloads use 11 MB, limit 10 MB");
}

#[test]
fn fr_7_total_is_shown_after_a_download() {
    let mut poc = Poc::start_and_settle(LIMIT_10, library(&[(6_000_000, "")]));
    poc.assert_status(HINTS);
    poc.request_download(2);
    poc.finish_download(5_000_000);
    poc.settle(false);
    assert_eq!(poc.requested, [""; 0]);
    poc.assert_status(" Downloads use 11 MB, limit 10 MB");
}

/// FR-6: the message is about the whole run, whatever the user does in the meantime.
#[test]
fn fr_6_number_is_shown_when_all_files_are_deleted() {
    let mut poc = Poc::start("", library(&[(1, DAYS_AGO_30), (1, DAYS_AGO_30)]));
    assert_eq!(poc.requested, ["e1.mp3", "e2.mp3"]);
    poc.assert_status(HINTS);
    poc.finish_deletion();
    poc.assert_status(HINTS);
    poc.type_text("2");
    poc.finish_deletion();
    poc.assert_status(" Deleted played files: 2");
    assert!(states(&poc.library).all(|state| state.file.is_none()));
}

#[test]
fn ac_5_files_of_listed_items_stay() {
    let mut library = library(&[(1, DAYS_AGO_30), (1, DAYS_AGO_30)]);
    library.tracks = vec![track(1, DAYS_AGO_30)];
    let track = ItemKey::Track {
        track: "t1".to_owned(),
    };
    library.lists = vec![list(vec![episode_key("E1"), track])];
    let poc = Poc::start_and_settle("", library.clone());
    // Only `E2` is in no list.
    assert_eq!(poc.requested, ["e2.mp3"]);
    assert!(poc.disk.contains("e1.mp3") && poc.disk.contains("t1.m4a"));

    // Also after they were removed from their tabs, and with the size rule.
    library.kept_podcasts = std::mem::take(&mut library.podcasts);
    library.kept_podcasts[0].episodes.truncate(1);
    library.kept_tracks = std::mem::take(&mut library.tracks);
    for state in [
        &mut library.kept_podcasts[0].episodes[0].state,
        &mut library.kept_tracks[0].state,
    ] {
        state.size = Some(1_000_000);
    }
    let poc = Poc::start_and_settle("[auto_delete]\nmax_total_mb = 1", library);
    assert_eq!(poc.requested, [""; 0]);
    poc.assert_status(" Downloads use 2 MB, limit 1 MB");
}

/// A track is an item like an episode.
#[test]
fn fr_2_track_is_deleted_too() {
    let library = Library {
        tracks: vec![track(1, DAYS_AGO_30)],
        ..Library::default()
    };
    let mut poc = Poc::start_and_settle("", library);
    assert_eq!(poc.requested, ["t1.m4a"]);
    poc.assert_status(" Deleted played files: 1");
    poc.type_text("3");
    assert_eq!(poc.tui.row(3), track_row("T1", ""));
}

/// `E2` was played at the same time, so it shows that auto-delete runs.
#[test]
fn ac_6_file_in_the_player_stays() {
    for pause in ["", " "] {
        let mut poc = Poc::new("", library(&[(1, DAYS_AGO_30), (1, DAYS_AGO_30)]));
        poc.send(ENTER);
        poc.send(ENTER);
        assert_eq!(poc.played, ["e1.mp3"]);
        poc.type_text(pause);
        poc.type_text("jjd");
        poc.settle(false);
        assert_eq!(poc.requested, ["e2.mp3"], "{pause:?}");
        assert!(poc.disk.contains("e1.mp3"));
        assert!(poc.state(1).file.is_some());
    }
}

#[test]
fn ac_7_finished_download_makes_room_for_itself() {
    let mut poc = Poc::start_and_settle(LIMIT_10, library(&[(6_000_000, YESTERDAY)]));
    assert_eq!(poc.requested, [""; 0]);
    poc.request_download(2);
    poc.finish_download(5_000_000);
    assert_eq!(poc.requested, ["e1.mp3"]);
    poc.settle(false);
    poc.assert_status(" Deleted played files: 1");
    assert!(poc.state(1).file.is_none());
    assert!(poc.state(2).file.is_some());
}

/// FR-1: only a finished download starts a run, and not a failed one.
#[test]
fn fr_1_failed_download_deletes_nothing() {
    let mut poc = Poc::new("", library(&[(1, DAYS_AGO_30)]));
    poc.request_download(2);
    let (id, _) = poc.downloads.remove(0);
    poc.send(Event::DownloadFinished {
        id,
        time: NOW.parse().unwrap(),
        result: Err(DownloadError::Incomplete),
    });
    assert_eq!(poc.requested, [""; 0]);
    poc.request_download(3);
    poc.settle(false);
    assert_eq!(poc.requested, ["e1.mp3"]);
}

#[test]
fn ac_8_nothing_is_deleted_when_the_rules_are_off() {
    // 400 days ago.
    let mut library = library(&[(2_000_000, "2025-11-15T10:00:00Z")]);
    let downloaded_at = &mut library.podcasts[0].episodes[0].state.downloaded_at;
    *downloaded_at = Some("2025-11-01T10:00:00Z".parse().unwrap());
    for (settings, deleted) in [
        ("", true),
        ("max_total_mb = 0", true),
        ("played_after_days = 0\nmax_total_mb = 1", true),
        ("enabled = false", false),
        ("enabled = false\nmax_total_mb = 1", false),
        ("played_after_days = 0\nmax_total_mb = 0", false),
    ] {
        let config = format!("[auto_delete]\n{settings}");
        let mut poc = Poc::start_and_settle(&config, library.clone());
        assert_eq!(!poc.requested.is_empty(), deleted, "{settings}");
        if !deleted {
            poc.assert_status(HINTS);
            poc.request_download(2);
            poc.settle(false);
            assert_eq!(poc.requested, [""; 0], "{settings}");
            poc.assert_status(" Downloaded: E2");
        }
    }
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

/// Starts the app with `library` and the real files in `dir`, and lets a real worker delete and
/// save until there is nothing left to do.
fn start_with_files(dir: &TempDir, config: &str, library: &Library) -> Tui {
    dir.write_library(library.to_json());
    let mut library = load_library(&dir.data_dir()).unwrap();
    prepare_media(&dir.data_dir(), &mut library);
    let mut tui = Tui::new(80, 24, Config::parse(config).unwrap(), library);
    let mut actions = tui.send(started());
    while !actions.is_empty() {
        let (sender, events) = channel();
        let mut worker = BackgroundWorker::new(dir.data_dir(), None, sender);
        for action in actions {
            worker.start(action);
        }
        worker.finish();
        assert_eq!(worker.save_error(), None);
        let events = events.try_iter();
        actions = events.flat_map(|event| tui.send(event.unwrap())).collect();
    }
    tui
}

#[test]
fn ac_9_files_that_are_not_in_the_library_stay() {
    let dir = data("ac_9", &["e1.mp3", "e2.mp3", "other.mp3"]);
    let before = library(&[(5, DAYS_AGO_30), (5, "")]);

    let tui = start_with_files(&dir, "", &before);

    assert_eq!(file_names(&media(&dir)), ["e2.mp3", "other.mp3"]);
    assert_eq!(tui.row(24), " Deleted played files: 1");
    let mut expected = before;
    let state = &mut expected.podcasts[0].episodes[0].state;
    (state.file, state.size, state.downloaded_at) = (None, None, None);
    assert_eq!(load_library(&dir.data_dir()), Ok(expected));
}

/// `E1` would fill the limit if its file still counted, and then `E2` would go too.
#[test]
fn fr_3_missing_file_at_startup_does_not_count() {
    let dir = data("missing", &["e2.mp3", "e3.mp3"]);
    let files = [
        (9_000_000, ""),
        (6_000_000, YESTERDAY),
        (5_000_000, DAYS_AGO_2),
    ];
    let tui = start_with_files(&dir, LIMIT_10, &library(&files));
    assert_eq!(file_names(&media(&dir)), ["e2.mp3"]);
    assert_eq!(tui.row(24), " Deleted played files: 1");
}

#[test]
fn ac_10_run_goes_on_after_a_file_that_cannot_be_deleted() {
    for (denied, deleted, title) in [("e1.mp3", "e2.mp3", "E1"), ("e2.mp3", "e1.mp3", "E2")] {
        let mut poc = Poc::new("", library(&[(1, DAYS_AGO_30), (1, DAYS_AGO_30)]));
        poc.denied = vec![denied];
        poc.send(started());
        poc.settle(false);

        let message = format!("Cannot delete {title}: denied");
        poc.assert_status(&format!(" {message}"));
        assert!(poc.disk.contains(denied));
        assert!(!poc.disk.contains(deleted));
        assert_eq!(poc.logs, [message]);
        poc.send(ENTER);
        let row = |id, text: &str, date| {
            let text = if id == title { text } else { "" };
            list_row(id, &format!("{text}{date}"))
        };
        assert_eq!(poc.tui.row(3), row("E1", "✓ played  ", "2026-12-05"));
        assert_eq!(poc.tui.row(4), row("E2", "✓ played  ", "2026-12-04"));
    }
}

/// The size rule needs another file then. It is chosen only when the failure is known.
#[test]
fn fr_8_size_rule_goes_on_with_the_next_file() {
    let files = [
        (6_000_000, DAYS_AGO_3),
        (6_000_000, YESTERDAY),
        (4_000_000, HOUR_AGO),
    ];
    let mut poc = Poc::new(LIMIT_10, library(&files[..2]));
    poc.denied = vec!["e1.mp3"];
    poc.send(started());
    assert_eq!(poc.requested, ["e1.mp3"]);
    poc.settle(false);
    assert_eq!(poc.requested, ["e1.mp3", "e2.mp3"]);
    assert!(!poc.disk.contains("e2.mp3"));
    poc.assert_status(" Cannot delete E1: denied");
    assert!(poc.state(1).file.is_some());

    // `E3` fits without `E2`.
    let mut poc = Poc::new(LIMIT_10, library(&files));
    poc.denied = vec!["e1.mp3"];
    poc.send(started());
    poc.settle(false);
    assert_eq!(poc.requested, ["e1.mp3", "e2.mp3"]);
    assert!(poc.disk.contains("e3.mp3"));
}

/// Each file is tried once, also when both rules choose it.
#[test]
fn fr_8_run_ends_when_every_file_fails() {
    let files = [
        (6_000_000, DAYS_AGO_30),
        (6_000_000, DAYS_AGO_3),
        (6_000_000, YESTERDAY),
    ];
    let library = library(&files);
    let mut poc = Poc::new("[auto_delete]\nmax_total_mb = 1", library.clone());
    poc.denied = vec!["e1.mp3", "e2.mp3", "e3.mp3"];
    poc.send(started());
    poc.settle(false);
    let mut requested = poc.requested.clone();
    requested.sort();
    assert_eq!(requested, ["e1.mp3", "e2.mp3", "e3.mp3"]);
    assert!(poc.tui.row(24).starts_with(" Cannot delete E"));
    assert_eq!(poc.logs.len(), 3);
    assert_eq!(poc.library, library);
}

/// The next file is chosen by what is loaded and listed when the failure arrives.
#[test]
fn fr_8_item_that_is_loaded_or_listed_before_the_next_choice_stays() {
    for keys in ["\n", "p\n"] {
        let files = [(6_000_000, DAYS_AGO_3), (6_000_000, YESTERDAY)];
        let mut library = library(&files);
        library.lists = vec![list(Vec::new())];
        let mut poc = Poc::new(LIMIT_10, library);
        poc.denied = vec!["e1.mp3"];
        poc.send(started());
        poc.send(ENTER);
        poc.type_text("j");
        for c in keys.chars() {
            poc.send(if c == '\n' { ENTER } else { key(c) });
        }
        assert_eq!(poc.played.len() + poc.library.lists[0].items.len(), 1);

        poc.settle(false);

        assert_eq!(poc.requested, ["e1.mp3"], "{keys:?}");
        assert!(poc.disk.contains("e2.mp3"));
        poc.assert_status(" Cannot delete E1: denied");
    }
}

/// The next run tries again.
#[test]
fn fr_8_file_that_could_not_be_deleted_is_deleted_by_a_later_run() {
    let mut poc = Poc::new("", library(&[(1, DAYS_AGO_30)]));
    poc.denied = vec!["e1.mp3"];
    poc.send(started());
    poc.settle(false);
    poc.assert_status(" Cannot delete E1: denied");

    poc.denied.clear();
    poc.request_download(2);
    poc.settle(false);

    assert_eq!(poc.requested, ["e1.mp3", "e1.mp3"]);
    poc.assert_status(" Deleted played files: 1");
    assert!(poc.state(1).file.is_none());
}

#[test]
fn ac_11_played_time_in_the_future_is_not_old() {
    let files = [(1, "2027-01-01T00:00:00Z"), (1, DAYS_AGO_30)];
    let poc = Poc::start_and_settle("", library(&files));
    assert_eq!(poc.requested, ["e2.mp3"]);
    assert!(poc.disk.contains("e1.mp3"));
}

#[test]
fn ac_12_setting_out_of_range_stops_the_start() {
    let dir = TempDir::new("ac_12");
    for (line, message) in [
        (
            "played_after_days = -1",
            "played_after_days must be 0 to 3650",
        ),
        ("max_total_mb = -1", "max_total_mb must be 0 to 10000000"),
    ] {
        let path = dir.write_config(format!("[auto_delete]\n{line}\n"));
        let expected = format!("poc: {path}:2: {message}\n");
        assert_eq!(stderr(&mut dir.poc(), 1), expected);
    }
}

#[test]
fn ac_13_file_that_was_downloaded_again_stays() {
    let mut poc = Poc::start_and_settle("", library(&[(5_000_000, DAYS_AGO_30)]));
    assert_eq!(poc.requested, ["e1.mp3"]);
    poc.request_download(1);
    poc.finish_download(5_000_000);
    poc.settle(false);
    assert_eq!(poc.requested, ["e1.mp3"]);
    // It was downloaded after it was played.
    assert!(poc.state(1).file.is_some() && poc.state(1).played_at.is_some());

    // The library goes through its file.
    let saved = Library::parse(&poc.library.to_json()).unwrap();
    let mut poc = Poc::start_and_settle("[auto_delete]\nmax_total_mb = 1", saved);
    assert_eq!(poc.requested, [""; 0]);
    poc.assert_status(" Downloads use 5 MB, limit 1 MB");
    poc.request_download(2);
    poc.settle(false);
    assert_eq!(poc.requested, [""; 0]);
}

/// The same when the clock was wrong at playing, so that the played time is after the download.
#[test]
fn ac_13_file_that_was_downloaded_again_stays_after_a_clock_change() {
    let mut library = library(&[(5_000_000, "2027-01-01T00:00:00Z")]);
    library.podcasts[0].episodes[0].state.file = None;
    let config = "[auto_delete]\nmax_total_mb = 1";
    let mut poc = Poc::start_and_settle(config, library);
    poc.request_download(1);
    poc.finish_download(5_000_000);
    poc.settle(false);
    assert!(poc.state(1).file.is_some() && poc.state(1).played_at.is_some());

    let poc = Poc::start_and_settle(config, poc.library);
    assert_eq!(poc.requested, [""; 0]);
}

/// While the file of `E1` is being deleted, a second download finishes. Everything fits without
/// `E1`, so `E3` must stay.
#[test]
fn fr_3_running_deletion_is_not_requested_or_counted_again() {
    let files = [(6_000_000, YESTERDAY), (4_000_000, HOUR_AGO)];
    let mut poc = Poc::start_and_settle(LIMIT_10, library(&files));
    poc.request_download(3);
    poc.type_text("jd");
    poc.finish_download(5_000_000);
    assert_eq!(poc.requested, ["e1.mp3"]);

    poc.finish_download(1_000_000);

    assert_eq!(poc.requested, ["e1.mp3"]);
    poc.settle(false);
    assert_eq!(poc.requested, ["e1.mp3"]);
    poc.assert_status(" Deleted played files: 1");
}

/// The same while the user deletes the file of `E1`, which keeps the message of that.
#[test]
fn fr_6_deletion_by_the_user_is_not_part_of_a_run() {
    let files = [(6_000_000, YESTERDAY), (4_000_000, HOUR_AGO)];
    let mut poc = Poc::start_and_settle(LIMIT_10, library(&files));
    poc.request_download(3);
    // The running download is on row 3 of the Downloads tab.
    poc.type_text("4j");
    assert_eq!(poc.tui.row(4), list_row("E1", "✓ 6 MB"));
    poc.type_text("xy");
    assert_eq!(poc.requested, ["e1.mp3"]);

    poc.finish_download(6_000_000);

    assert_eq!(poc.requested, ["e1.mp3"]);
    poc.settle(false);
    assert_eq!(poc.requested, ["e1.mp3"]);
    poc.assert_status(" Deleted: E1");
}

/// The file is gone when the player could open it, so `E1` is downloaded again.
#[test]
fn fr_5_item_can_be_played_while_its_file_is_being_deleted() {
    for downloads_first in [false, true] {
        let mut poc = Poc::start("", library(&[(1, DAYS_AGO_30)]));
        assert_eq!(poc.requested, ["e1.mp3"]);
        poc.send(ENTER);
        poc.send(ENTER);

        poc.settle(downloads_first);

        let file = poc.state(1).file.clone().expect("it is downloaded again");
        assert_ne!(file, "e1.mp3");
        assert_eq!(poc.played, [file]);
        // The new file was never asked to be deleted.
        assert_eq!(poc.requested, ["e1.mp3"]);
    }
}

#[test]
fn fr_5_item_can_be_downloaded_while_its_file_is_being_deleted() {
    for downloads_first in [false, true] {
        for denied in [false, true] {
            let mut poc = Poc::new("", library(&[(1, DAYS_AGO_30)]));
            poc.denied = denied.then_some("e1.mp3").into_iter().collect();
            poc.send(started());
            assert_eq!(poc.requested, ["e1.mp3"]);
            poc.send(ENTER);
            poc.type_text("d");
            poc.settle(downloads_first);
            // Now at the latest.
            poc.type_text("d");
            poc.settle(downloads_first);

            let file = poc.state(1).file.clone().expect("it has a file");
            assert!(denied || file != "e1.mp3");
            assert!(poc.requested.iter().all(|file| file == "e1.mp3"));
        }
    }
}

#[test]
fn fr_5_item_can_be_listed_while_its_file_is_being_deleted() {
    let mut library = library(&[(1, DAYS_AGO_30)]);
    library.lists = vec![list(Vec::new())];
    let mut poc = Poc::start("", library);
    assert_eq!(poc.requested, ["e1.mp3"]);
    poc.send(ENTER);
    poc.type_text("p");
    poc.send(ENTER);

    poc.settle(false);

    assert_eq!(poc.library.lists[0].items, [episode_key("E1")]);
    assert_eq!(poc.state(1).file, None);
    // It plays from the list after a new download.
    poc.type_text("2");
    poc.send(ENTER);
    poc.send(ENTER);
    poc.settle(false);
    assert_eq!(poc.played.len(), 1);
}

/// The deletion that the removed podcast leaves behind does not stop later runs.
#[test]
fn fr_5_podcast_can_be_removed_while_a_file_is_being_deleted() {
    for denied in [false, true] {
        let mut library = library(&[(1, DAYS_AGO_30)]);
        let mut other = podcast("https://b.example", "Beta", vec![episode("B1", "")]);
        other.episodes[0].audio_url = "https://audio.example/E1.mp3".to_owned();
        library.podcasts.push(other);
        library.tracks = vec![track(1, YESTERDAY)];
        let config = "[auto_delete]\nplayed_after_days = 1\nmax_total_mb = 0";
        library.tracks[0].state.downloaded_at = Some(NOW.parse().unwrap());
        let mut poc = Poc::new(config, library);
        poc.denied = denied.then_some("e1.mp3").into_iter().collect();
        poc.send(started());
        assert_eq!(poc.requested, ["e1.mp3"]);

        poc.type_text("xy");
        poc.settle(false);

        assert_eq!(poc.library.podcasts.len(), 1);
        assert_eq!(poc.library.podcasts[0].title, "Beta");
        assert_eq!(poc.disk.contains("e1.mp3"), denied);
        let before = poc.requested.len();
        poc.request_download(1);
        poc.settle(false);
        assert_eq!(poc.requested.len(), before, "{:?}", poc.requested);
        poc.assert_status(" Downloaded: B1");
    }
}

#[test]
fn c_13_messages_in_japanese_and_chinese() {
    for (language, deleted, total) in [
        (
            "ja",
            " 再生済みのファイルを削除しました: 1",
            " ダウンロードの合計 16 MB (上限 10 MB)",
        ),
        (
            "zh-CN",
            " 已删除播放过的文件: 1",
            " 下载占用 16 MB，上限 10 MB",
        ),
    ] {
        let config = format!("language = \"{language}\"\n{LIMIT_10}");
        let poc = Poc::start_and_settle(&config, library(&[(1, DAYS_AGO_30)]));
        poc.assert_status(deleted);
        let poc = Poc::start_and_settle(&config, library(&[(5_000_001, ""); 3]));
        poc.assert_status(total);
    }
}
