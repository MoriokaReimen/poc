//! Acceptance tests of `specs/my-list/requirement.md`.

mod common;

use std::fs;
use std::sync::mpsc::channel;

use common::{
    BACKSPACE, ENTER, ESC, TempDir, Tui, assert_dialog, assert_no_dialog, cells, columns, episode,
    file_names, key, list_row, panel_row, panel_top, podcast,
};
use poc::{
    Action, BackgroundWorker, Config, DownloadError, DownloadedFile, Event, ItemKey, ItemState,
    Library, List, PlayError, PlaybackCommand, PlaybackEvent, Podcast, Worker, load_library,
    prepare_media,
};
use ratatui::style::Modifier;

const URL: &str = "https://a.example/feed";
const TIME: &str = "2026-12-20T10:00:00Z";
const INPUT_KEYS: &str = "Enter: OK  Esc: Cancel";
const CONFIRM_KEYS: &str = "y: Yes  n: No";
const NOTHING: &str = "Nothing is playing";
/// The hints of the My Lists tab with lists (easy-controls FR-2), without the first space.
const LIST_HINTS: &str = "? Help  q Quit  Enter Open or play  a Add  e Rename list  x Remove";

/// The library of the spec, without a list. `E1` is the newest download.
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
        podcasts: vec![podcast(URL, "Alpha", episodes)],
        ..Library::default()
    }
}

/// A list with these episodes of `Alpha`.
fn list(name: &str, ids: &[&str]) -> List {
    let items = ids.iter().map(|id| ItemKey::Episode {
        podcast: URL.to_owned(),
        id: (*id).to_owned(),
    });
    List {
        name: name.to_owned(),
        items: items.collect(),
    }
}

fn with_lists(lists: &[List]) -> Library {
    Library {
        lists: lists.to_vec(),
        ..library()
    }
}

/// The library of the spec with the list `Morning` that holds these episodes.
fn morning(ids: &[&str]) -> Library {
    with_lists(&[list("Morning", ids)])
}

/// The library with list M.
fn list_m() -> Library {
    morning(&["E1", "E2", "E3"])
}

/// Adds `E4`, which is not downloaded and in no list, to `Alpha`.
fn with_e4(mut library: Library) -> Library {
    let episodes = &mut library.podcasts[0].episodes;
    episodes.push(episode("E4", "2026-12-02"));
    library
}

/// The podcast `Alpha` as its feed gives it.
fn feed() -> Podcast {
    let mut podcast = library().podcasts.remove(0);
    for episode in &mut podcast.episodes {
        episode.state = ItemState::default();
    }
    podcast
}

/// The app with what it has saved and asked for.
struct Poc {
    tui: Tui,
    /// The content of `library.json`.
    saved: Library,
    /// The actions since the last [`Poc::take`].
    actions: Vec<Action>,
}

impl Poc {
    /// The app after a start, with the podcast list open.
    fn new(library: Library) -> Self {
        Self::with_config(Config::default(), library)
    }

    fn with_config(config: Config, library: Library) -> Self {
        Self {
            tui: Tui::new(80, 24, config, library.clone()),
            saved: library,
            actions: Vec::new(),
        }
    }

    #[track_caller]
    fn send(&mut self, event: Event) {
        for action in self.tui.send(event) {
            if let Action::SaveLibrary(library) = &action {
                self.saved = library.clone();
            }
            self.actions.push(action);
        }
    }

    /// Presses the key of each character: `\n` is `Enter`, `\x1b` `Esc` and `\x08` `Backspace`.
    #[track_caller]
    fn keys(&mut self, keys: &str) {
        for c in keys.chars() {
            self.send(match c {
                '\n' => ENTER,
                '\x1b' => ESC,
                '\x08' => BACKSPACE,
                c => key(c),
            });
        }
    }

    fn take(&mut self) -> Vec<Action> {
        std::mem::take(&mut self.actions)
    }

    /// The files that were played and the URLs that were requested since the last `take`.
    fn started(&mut self) -> Vec<(u64, String)> {
        let actions = self.take().into_iter();
        actions
            .filter_map(|action| match action {
                Action::Playback(PlaybackCommand::Play { id, file, .. }) => Some((id, file)),
                Action::Download { id, url } => Some((id, url)),
                _ => None,
            })
            .collect()
    }

    /// Checks that playing `E<n>` is all that was started, and returns the ID of the playback.
    #[track_caller]
    fn played(&mut self, n: u8) -> u64 {
        let row = self.tui.row(22);
        assert!(row.starts_with(&format!("│ ▶ E{n} ")), "{row}");
        self.only_started(format!("e{n}.mp3"))
    }

    /// Checks that the download of `E<n>` is all that was started, and returns its ID.
    #[track_caller]
    fn requested(&mut self, n: u8) -> u64 {
        self.only_started(format!("https://audio.example/E{n}.mp3"))
    }

    #[track_caller]
    fn only_started(&mut self, expected: String) -> u64 {
        let started = self.started();
        let id = started.first().map_or(0, |(id, _)| *id);
        assert_eq!(started, [(id, expected)]);
        id
    }

    /// Checks that nothing was started and that the player is empty.
    #[track_caller]
    fn assert_silent(&mut self) {
        assert_eq!(self.started(), []);
        assert_eq!(self.tui.row(22), panel_row(NOTHING, 80));
    }

    /// Checks the rows from row 3 on, and that the row after them is empty.
    #[track_caller]
    fn assert_rows(&self, rows: &[(&str, &str)]) {
        let mut expected: Vec<String> = rows.iter().map(|(t, right)| list_row(t, right)).collect();
        expected.push(panel_row("", 80));
        assert_eq!(self.tui.rows()[2..3 + rows.len()], expected);
    }

    #[track_caller]
    fn assert_status(&self, message: &str) {
        assert_eq!(self.tui.row(24), format!(" {message}"));
    }
}

/// List M is open and plays `E<n>`. Also returns the ID of the playback.
#[track_caller]
fn playing(library: Library, n: u8) -> (Poc, u64) {
    let mut poc = Poc::new(library);
    poc.keys("2\n");
    poc.keys(&"j".repeat(usize::from(n) - 1));
    poc.keys("\n");
    let id = poc.played(n);
    (poc, id)
}

fn ended(id: u64) -> Event {
    let time = TIME.parse().unwrap();
    Event::Playback(PlaybackEvent::Ended { id, time })
}

fn play_failed(id: u64, error: PlayError) -> Event {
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

fn position(id: u64, position: u64) -> Event {
    Event::Playback(PlaybackEvent::Progress {
        id,
        seeks: 0,
        position,
        length: Some(2700),
    })
}

/// The names of the files that `actions` delete.
fn deletions(actions: &[Action]) -> Vec<&str> {
    let files = actions.iter().filter_map(|action| match action {
        Action::DeleteFile { file, .. } => Some(file.as_str()),
        _ => None,
    });
    files.collect()
}

fn cancels(actions: &[Action]) -> Vec<u64> {
    let ids = actions.iter().filter_map(|action| match action {
        Action::CancelDownload(id) => Some(*id),
        _ => None,
    });
    ids.collect()
}

const STOP: Action = Action::Playback(PlaybackCommand::Stop);

/// Checks that the player is stopped before the only deletion, the one of `file`.
#[track_caller]
fn assert_stopped_before_deletion(actions: &[Action], file: &str) {
    assert_eq!(deletions(actions), [file]);
    let stop = actions.iter().position(|action| *action == STOP);
    let delete = |action: &Action| matches!(action, Action::DeleteFile { .. });
    let delete = actions.iter().position(delete);
    assert!(stop.is_some() && stop < delete, "{actions:?}");
}

/// Rows 7 to 18 of columns 11 to 70, where the `Add to list` dialog is.
fn add_dialog(tui: &Tui) -> Vec<String> {
    (7..=18).map(|row| columns(tui, row, 11, 70)).collect()
}

/// The `Add to list` dialog that shows these lists with their numbers of items.
fn expected_add_dialog(title: &str, lists: &[(String, &str)], keys: &str) -> Vec<String> {
    let mut rows = vec![panel_top(title, 60)];
    for (name, count) in lists {
        let gap = " ".repeat(54 - cells(name) - cells(count));
        rows.push(panel_row(&format!("  {name}{gap}{count}"), 60));
    }
    rows.resize(10, panel_row("", 60));
    rows.push(panel_row(keys, 60));
    rows.push(format!("╰{}╯", "─".repeat(58)));
    rows
}

/// The columns of `row` that are in reversed video, counted from 1.
fn reversed_columns(tui: &Tui, row: u16) -> Vec<u16> {
    let buffer = tui.buffer();
    (1..=80)
        .filter(|x| {
            let cell = &buffer[(x - 1, row - 1)];
            cell.modifier.contains(Modifier::REVERSED)
        })
        .collect()
}

#[test]
fn ac_1_new_list_is_added_and_selected() {
    let mut poc = Poc::new(library());
    poc.keys("2a");
    assert_dialog(&poc.tui, "New list", "", INPUT_KEYS);
    poc.keys(" Morning ");
    assert_dialog(&poc.tui, "New list", " Morning ", INPUT_KEYS);
    poc.keys("\n");
    assert_no_dialog(&poc.tui);
    poc.assert_rows(&[("Morning", "0")]);
    assert_eq!(poc.tui.selected_rows(), [3]);
    assert_eq!(poc.saved, morning(&[]));
}

#[test]
fn fr_1_lists_are_in_the_order_they_were_created() {
    let mut poc = Poc::new(list_m());
    poc.keys("2aEvening q?\n");
    assert_eq!(poc.tui.row(2), panel_top("My Lists", 80));
    poc.assert_rows(&[("Morning", "3"), ("Evening q?", "0")]);
    assert_eq!(poc.tui.selected_rows(), [4]);
    poc.keys("k");
    assert_eq!(poc.tui.selected_rows(), [3]);
}

#[test]
fn fr_2_esc_creates_no_list() {
    let mut poc = Poc::new(library());
    poc.keys("2aMorning");
    assert_dialog(&poc.tui, "New list", "Morning", INPUT_KEYS);
    poc.keys("\x1b");
    assert_no_dialog(&poc.tui);
    assert_eq!(poc.tui.row(3), panel_row("No lists yet", 80));
    assert_eq!(poc.take(), []);
}

#[test]
fn ac_2_name_of_another_list_is_refused() {
    let mut poc = Poc::new(morning(&[]));
    poc.keys("2a Morning\n");
    poc.assert_status("List already exists: Morning");
    assert_dialog(&poc.tui, "New list", " Morning", INPUT_KEYS);
    assert_eq!(poc.saved, morning(&[]));
}

#[test]
fn ac_2_empty_name_does_nothing() {
    for input in ["", "  "] {
        let mut poc = Poc::new(morning(&[]));
        for (dialog, title) in [("2a", "New list"), ("e", "Rename list")] {
            poc.keys(dialog);
            poc.keys(&"\x08".repeat(7));
            poc.keys(input);
            poc.keys("\n");
            assert_dialog(&poc.tui, title, input, INPUT_KEYS);
            poc.assert_status(LIST_HINTS);
            poc.keys("\x1b");
        }
        assert_eq!(poc.take(), []);
    }
}

#[test]
fn ac_3_list_is_renamed() {
    let mut poc = Poc::new(list_m());
    poc.keys("2e");
    assert_dialog(&poc.tui, "Rename list", "Morning", INPUT_KEYS);
    poc.keys("\x08\x08\x08X\n");
    assert_no_dialog(&poc.tui);
    poc.assert_rows(&[("MornX", "3")]);
    assert_eq!(poc.saved, with_lists(&[list("MornX", &["E1", "E2", "E3"])]));
}

#[test]
fn fr_4_list_can_keep_its_name_but_not_take_another() {
    let lists = [list("Evening", &[]), list("Morning", &[])];
    let mut poc = Poc::new(with_lists(&lists));
    poc.keys("2je \n");
    assert_no_dialog(&poc.tui);
    poc.assert_status(LIST_HINTS);
    poc.keys("e\x08\x08\x08\x08\x08\x08\x08Evening\n");
    poc.assert_status("List already exists: Evening");
    assert_dialog(&poc.tui, "Rename list", "Evening", INPUT_KEYS);
    assert_eq!(poc.saved.lists, lists);
}

#[test]
fn ac_4_removed_list_leaves_the_files() {
    let mut poc = Poc::new(list_m());
    poc.keys("2x");
    assert_dialog(&poc.tui, "Remove list", "Remove \"Morning\"?", CONFIRM_KEYS);
    poc.keys("y");
    poc.assert_status("Removed: Morning");
    assert_eq!(poc.tui.row(3), panel_row("No lists yet", 80));
    assert_eq!(poc.take(), [Action::SaveLibrary(library())]);
}

#[test]
fn fr_5_n_and_esc_keep_the_list() {
    for cancel in ["n", "\x1b"] {
        let mut poc = Poc::new(list_m());
        poc.keys("2x");
        poc.keys(cancel);
        assert_no_dialog(&poc.tui);
        poc.assert_rows(&[("Morning", "3")]);
        assert_eq!(poc.take(), []);
    }
}

#[test]
fn fr_5_keys_for_a_list_do_nothing_without_one() {
    let mut poc = Poc::new(library());
    poc.keys("2");
    let rows = poc.tui.rows();
    poc.keys("xedJK\n\x1b");
    assert_eq!(poc.tui.rows(), rows);
    assert_eq!(poc.take(), []);
}

#[test]
fn ac_5_episode_is_added_once() {
    let mut poc = Poc::new(morning(&[]));
    poc.keys("1\np");
    let keys = "Enter: Add  Esc: Cancel";
    let expected = expected_add_dialog("Add to list", &[("Morning".to_owned(), "0")], keys);
    assert_eq!(add_dialog(&poc.tui), expected);
    assert_eq!(reversed_columns(&poc.tui, 8), (13..=68).collect::<Vec<_>>());

    poc.keys("\n");
    poc.assert_status("Added to Morning");
    assert_no_dialog(&poc.tui);
    assert_eq!(poc.saved, morning(&["E1"]));

    poc.keys("p\n");
    poc.assert_status("Already in Morning");
    assert_no_dialog(&poc.tui);
    assert_eq!(poc.saved, morning(&["E1"]));
    poc.keys("2");
    poc.assert_rows(&[("Morning", "1")]);
}

#[test]
fn fr_6_episode_is_added_at_the_end_from_the_downloads_tab() {
    let mut poc = Poc::new(morning(&["E3", "E2"]));
    poc.keys("4p\n");
    poc.assert_status("Added to Morning");
    assert_eq!(poc.saved, morning(&["E3", "E2", "E1"]));
}

#[test]
fn fr_6_item_of_an_open_list_is_added_to_another() {
    let mut poc = Poc::new(with_lists(&[list("A", &["E1", "E2"]), list("B", &[])]));
    poc.keys("2\njpj\n");
    poc.assert_status("Added to B");
    let expected = [list("A", &["E1", "E2"]), list("B", &["E2"])];
    assert_eq!(poc.saved.lists, expected);
}

#[test]
fn fr_6_esc_adds_nothing_and_other_keys_do_nothing() {
    let mut poc = Poc::new(morning(&[]));
    poc.keys("1\np");
    let rows = poc.tui.rows();
    poc.keys("q?2 dxay");
    assert_eq!(poc.tui.rows(), rows);
    poc.keys("\x1b");
    assert_no_dialog(&poc.tui);
    assert_eq!(poc.take(), []);
}

#[test]
fn fr_6_dialog_scrolls_to_the_selected_list() {
    let names: Vec<String> = (1..=12).map(|n| format!("L{n}")).collect();
    let lists: Vec<List> = names.iter().map(|name| list(name, &[])).collect();
    let mut poc = Poc::new(with_lists(&lists));
    poc.keys("1\npjjjjjjjjjjjjj");
    let shown: Vec<(String, &str)> = names[3..].iter().map(|n| (n.clone(), "0")).collect();
    let expected = expected_add_dialog("Add to list", &shown, "Enter: Add  Esc: Cancel");
    assert_eq!(add_dialog(&poc.tui), expected);
    assert_eq!(reversed_columns(&poc.tui, 16).len(), 56);
    poc.keys("k\n");
    poc.assert_status("Added to L11");
    assert_eq!(poc.saved.lists[10], list("L11", &["E1"]));
}

#[test]
fn ac_6_without_a_list_p_shows_a_message() {
    let mut poc = Poc::new(library());
    poc.keys("1\np");
    poc.assert_status("No lists yet");
    assert_no_dialog(&poc.tui);
    // It is not an error message, so it is not logged.
    assert_eq!(poc.take(), []);
}

#[test]
fn ac_7_list_shows_its_items() {
    let mut poc = Poc::new(list_m());
    poc.keys("2\n");
    assert_eq!(poc.tui.row(2), panel_top("Morning", 80));
    poc.assert_rows(&[("E1", "✓ downloaded"), ("E2", "✓ downloaded"), ("E3", "")]);
    assert_eq!(poc.tui.selected_rows(), [3]);
    poc.keys("\x1b");
    assert_eq!(poc.tui.row(2), panel_top("My Lists", 80));
    poc.assert_rows(&[("Morning", "3")]);
}

#[test]
fn ac_7_empty_list_says_so() {
    let mut poc = Poc::new(morning(&[]));
    poc.keys("2\n");
    assert_eq!(poc.tui.row(2), panel_top("Morning", 80));
    assert_eq!(poc.tui.row(3), panel_row("This list is empty", 80));
    let rows = poc.tui.rows();
    poc.keys("xdJKjk\n");
    assert_eq!(poc.tui.rows(), rows);
    assert_eq!(poc.take(), []);
}

#[test]
fn fr_9_esc_goes_back_to_the_same_list() {
    let mut poc = Poc::new(with_lists(&[list("A", &[]), list("B", &["E1"])]));
    poc.keys("2j\n");
    poc.assert_rows(&[("E1", "✓ downloaded")]);
    poc.keys("\x1b");
    assert_eq!(poc.tui.selected_rows(), [4]);
}

#[test]
fn ac_8_item_is_moved_with_its_selection() {
    let mut poc = Poc::new(list_m());
    poc.keys("2\nJ");
    poc.assert_rows(&[("E2", "✓ downloaded"), ("E1", "✓ downloaded"), ("E3", "")]);
    assert_eq!(poc.tui.selected_rows(), [4]);
    assert_eq!(poc.saved, morning(&["E2", "E1", "E3"]));
    poc.keys("KK");
    poc.assert_rows(&[("E1", "✓ downloaded"), ("E2", "✓ downloaded"), ("E3", "")]);
    assert_eq!(poc.tui.selected_rows(), [3]);
    assert_eq!(poc.saved, list_m());
}

#[test]
fn fr_10_last_item_does_not_move_down() {
    let mut poc = Poc::new(list_m());
    poc.keys("2\njjJ");
    assert_eq!(poc.tui.row(5), list_row("E3", ""));
    assert_eq!(poc.tui.selected_rows(), [5]);
    assert_eq!(poc.saved, list_m());
}

#[test]
fn ac_9_item_is_removed_from_this_list_only() {
    let other = list("Other", &["E1"]);
    let m = |ids: &[&str]| with_lists(&[list("Morning", ids), other.clone()]);
    let mut poc = Poc::new(m(&["E1", "E2", "E3"]));
    poc.keys("2\nx");
    let question = "Remove \"E1\"?";
    assert_dialog(&poc.tui, "Remove from list", question, CONFIRM_KEYS);
    poc.keys("n");
    assert_eq!(poc.take(), []);
    poc.keys("xy");
    poc.assert_rows(&[("E2", "✓ downloaded"), ("E3", "")]);
    assert_eq!(poc.tui.selected_rows(), [3]);
    assert_eq!(poc.take(), [Action::SaveLibrary(m(&["E2", "E3"]))]);
}

/// The podcast is still subscribed, so the file stays also after the last list.
#[test]
fn ac_9_file_stays_after_the_last_list() {
    let mut poc = Poc::new(list_m());
    poc.keys("2\nxy");
    assert_eq!(poc.take(), [Action::SaveLibrary(morning(&["E2", "E3"]))]);
}

#[test]
fn c_5_selection_stays_in_the_list_after_the_last_item_is_removed() {
    let mut poc = Poc::new(list_m());
    poc.keys("2\njjxy");
    poc.assert_rows(&[("E1", "✓ downloaded"), ("E2", "✓ downloaded")]);
    assert_eq!(poc.tui.selected_rows(), [4]);
}

#[test]
fn fr_12_d_downloads_an_item() {
    let mut poc = Poc::new(list_m());
    poc.keys("2\nd");
    assert_eq!(poc.take(), [], "it is downloaded");
    poc.keys("jjd");
    let id = poc.requested(3);
    assert_eq!(poc.tui.row(5), list_row("E3", "↓ 0 MB"));
    poc.send(downloaded(id, "e3.mp3"));
    poc.assert_status("Downloaded: E3");
    assert_eq!(poc.tui.row(5), list_row("E3", "✓ downloaded"));
    poc.assert_silent();
}

#[test]
fn ac_10_list_plays_to_its_end() {
    let (mut poc, e1) = playing(list_m(), 1);
    poc.send(ended(e1));
    assert_eq!(poc.tui.row(3), list_row("E1", "✓ played"));
    let e2 = poc.played(2);
    poc.send(ended(e2));
    assert_eq!(poc.tui.row(22), panel_row(NOTHING, 80));
    let e3 = poc.requested(3);
    poc.send(downloaded(e3, "e3.mp3"));
    let e3 = poc.played(3);
    poc.send(ended(e3));
    poc.assert_silent();
}

#[test]
fn fr_14_next_item_waits_for_its_turn_in_the_download_queue() {
    let mut config = Config::default();
    config.download.parallel = 1;
    let mut poc = Poc::with_config(config, with_e4(list_m()));
    poc.keys("1\njjjd");
    let e4 = poc.requested(4);
    poc.keys("2\nj\n");
    let e2 = poc.played(2);

    poc.send(ended(e2));
    poc.assert_silent();
    assert_eq!(poc.tui.row(5), list_row("E3", "○ queued"));
    poc.send(downloaded(e4, "e4.mp3"));
    let e3 = poc.requested(3);
    poc.send(downloaded(e3, "e3.mp3"));
    poc.played(3);
}

/// `audio-playback` FR-2: only `Enter` replaces the request to play `E3`.
#[test]
fn fr_14_item_that_the_user_waits_for_is_next() {
    let (mut poc, e1) = playing(list_m(), 1);
    poc.keys("jj\n");
    let e3 = poc.requested(3);
    poc.send(ended(e1));
    poc.assert_silent();
    poc.send(downloaded(e3, "e3.mp3"));
    poc.played(3);
}

#[test]
fn fr_14_removed_item_goes_on_and_nothing_follows() {
    let (mut poc, e1) = playing(list_m(), 1);
    poc.keys("xy");
    assert!(!poc.take().contains(&STOP));
    assert!(poc.tui.row(22).starts_with("│ ▶ E1 "));
    poc.send(ended(e1));
    poc.assert_silent();
}

#[test]
fn ac_11_failed_download_of_the_last_item_empties_the_player() {
    let (mut poc, e2) = playing(list_m(), 2);
    poc.send(ended(e2));
    let e3 = poc.requested(3);
    poc.send(download_failed(e3));
    poc.assert_status("Cannot download E3: HTTP 404");
    poc.assert_silent();
}

#[test]
fn ac_11_playing_from_the_episode_list_ends_the_playing_list() {
    let (mut poc, _) = playing(list_m(), 1);
    poc.keys("1\nj\n");
    let e2 = poc.played(2);
    poc.send(ended(e2));
    poc.assert_silent();
}

#[test]
fn fr_15_next_item_follows_a_failed_download() {
    let mut library = list_m();
    library.podcasts[0].episodes[0].state = ItemState::default();
    let mut poc = Poc::new(library);
    poc.keys("2\n\n");
    let e1 = poc.requested(1);
    poc.send(download_failed(e1));
    poc.assert_status("Cannot download E1: HTTP 404");
    poc.played(2);
}

/// The list goes on after the item that still played, not after the one that failed.
#[test]
fn fr_15_playing_item_goes_on_when_a_requested_one_fails() {
    let (mut poc, e1) = playing(list_m(), 1);
    poc.keys("jj\n");
    let e3 = poc.requested(3);
    poc.send(download_failed(e3));
    poc.assert_status("Cannot download E3: HTTP 404");
    assert_eq!(poc.started(), []);
    assert!(poc.tui.row(22).starts_with("│ ▶ E1 "));
    poc.send(ended(e1));
    poc.played(2);
}

#[test]
fn fr_15_list_of_items_that_all_fail_ends() {
    let (mut poc, e1) = playing(list_m(), 1);
    poc.send(play_failed(e1, PlayError::FileNotFound));
    poc.assert_status("Cannot play E1: file not found");
    let e2 = poc.played(2);
    poc.send(play_failed(e2, PlayError::UnsupportedFormat));
    poc.assert_status("Cannot play E2: unsupported format");
    let e3 = poc.requested(3);
    poc.send(downloaded(e3, "e3.mp3"));
    let e3 = poc.played(3);
    poc.send(play_failed(e3, PlayError::NoDevice));
    poc.assert_status("Cannot play E3: no audio device");
    poc.assert_silent();
}

/// Every other item would fail too.
#[test]
fn fr_15_missing_or_stopped_audio_device_ends_the_playing_list() {
    for (error, reason) in [
        (PlayError::NoDevice, "no audio device"),
        (PlayError::DeviceStopped, "the audio device has stopped"),
    ] {
        let (mut poc, e1) = playing(list_m(), 1);
        poc.send(play_failed(e1, error));
        poc.assert_status(&format!("Cannot play E1: {reason}"));
        poc.assert_silent();
    }
}

#[test]
fn fr_16_removing_the_playing_list_ends_it() {
    let (mut poc, e1) = playing(list_m(), 1);
    poc.keys("\x1bxy");
    assert!(!poc.take().contains(&STOP));
    assert!(poc.tui.row(22).starts_with("│ ▶ E1 "));
    // A new list with the same name is another list.
    poc.keys("aMorning\n1\np\njp\n");
    assert_eq!(poc.saved, morning(&["E1", "E2"]));
    poc.send(ended(e1));
    poc.assert_silent();
}

#[test]
fn fr_16_renaming_it_or_removing_another_list_does_not_end_it() {
    let lists = [list("A", &["E1"]), list("M", &["E1", "E2"])];
    let mut poc = Poc::new(with_lists(&lists));
    poc.keys("2j\n\n");
    let e1 = poc.played(1);
    poc.keys("\x1beX\nkxy");
    assert_eq!(poc.saved.lists, [list("MX", &["E1", "E2"])]);
    poc.take();
    poc.send(ended(e1));
    poc.played(2);
}

/// `audio-playback` FR-3: `Enter` on the loaded item does nothing.
#[test]
fn fr_16_enter_on_the_loaded_item_outside_the_list_does_not_end_it() {
    let (mut poc, e1) = playing(list_m(), 1);
    poc.keys("1\n\n");
    assert_eq!(poc.take(), []);
    poc.send(ended(e1));
    poc.played(2);
}

#[test]
fn fr_16_waiting_for_an_episode_outside_the_list_ends_it() {
    let (mut poc, e1) = playing(with_e4(list_m()), 1);
    poc.keys("1\njjj\n");
    let e4 = poc.requested(4);
    poc.send(ended(e1));
    poc.assert_silent();
    poc.send(downloaded(e4, "e4.mp3"));
    let e4 = poc.played(4);
    poc.send(ended(e4));
    poc.assert_silent();
}

#[test]
fn fr_13_enter_on_the_loaded_item_makes_its_list_the_playing_list() {
    let mut poc = Poc::new(list_m());
    poc.keys("1\n\n");
    let e1 = poc.played(1);
    poc.keys("2\n\n");
    assert_eq!(poc.take(), [], "it just goes on");
    poc.send(ended(e1));
    poc.played(2);
}

/// Gives the file work of `actions` to a real worker, and waits until it is done.
fn work(dir: &TempDir, actions: Vec<Action>) {
    let (sender, _events) = channel();
    let mut worker = BackgroundWorker::new(dir.data_dir(), None, sender);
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

/// The app after a restart with the files in `dir`.
fn restart(dir: &TempDir) -> Poc {
    let mut library = load_library(&dir.data_dir()).unwrap();
    prepare_media(&dir.data_dir(), &mut library);
    Poc::new(library)
}

#[test]
fn ac_12_listed_episode_survives_its_podcast_until_it_leaves_the_list() {
    let dir = TempDir::new("ac_12");
    let media = dir.data_dir().join("media");
    fs::create_dir_all(&media).unwrap();
    for file in ["e1.mp3", "e2.mp3"] {
        fs::write(media.join(file), "audio").unwrap();
    }
    let mut poc = Poc::new(morning(&["E1"]));
    poc.keys("x");
    let question = "Remove \"Alpha\" and its 1 files?";
    assert_dialog(&poc.tui, "Remove podcast", question, CONFIRM_KEYS);
    poc.keys("y");
    poc.assert_status("Removed: Alpha");
    assert_eq!(poc.tui.row(3), panel_row("No podcasts yet", 80));
    work(&dir, poc.take());

    let mut poc = restart(&dir);
    assert_eq!(file_names(&media), ["e1.mp3"]);
    assert_eq!(poc.tui.row(3), panel_row("No podcasts yet", 80));
    poc.keys("2\n");
    poc.assert_rows(&[("E1", "✓ downloaded")]);
    poc.keys("\n");
    poc.played(1);

    poc.keys("xy");
    let actions = poc.take();
    assert_stopped_before_deletion(&actions, "e1.mp3");
    poc.assert_silent();
    work(&dir, actions);
    assert_eq!(file_names(&media), [""; 0]);
    let expected = Library {
        lists: vec![list("Morning", &[])],
        ..Library::default()
    };
    assert_eq!(load_library(&dir.data_dir()), Ok(expected));
}

#[test]
fn fr_17_kept_episodes_can_be_downloaded_and_deleted() {
    let mut poc = Poc::new(list_m());
    poc.keys("x");
    // No file will be deleted.
    let question = "Remove \"Alpha\"?";
    assert_dialog(&poc.tui, "Remove podcast", question, CONFIRM_KEYS);
    poc.keys("y2\n");
    assert_eq!(deletions(&poc.take()), [""; 0]);
    poc.assert_rows(&[("E1", "✓ downloaded"), ("E2", "✓ downloaded"), ("E3", "")]);
    poc.keys("jjd");
    let e3 = poc.requested(3);
    poc.send(downloaded(e3, "e3.mp3"));
    poc.assert_status("Downloaded: E3");
    assert_eq!(poc.tui.row(5), list_row("E3", "✓ downloaded"));

    poc.keys("4");
    poc.assert_rows(&[("E3", "✓ 1 MB"), ("E1", "✓ 2 MB"), ("E2", "✓ 2 MB")]);
    poc.keys("xy");
    assert_eq!(deletions(&poc.take()), ["e3.mp3"]);
    poc.send(Event::FileDeleted {
        title: "E3".to_owned(),
        file: "e3.mp3".to_owned(),
        result: Ok(()),
    });
    poc.keys("2");
    assert_eq!(poc.tui.row(5), list_row("E3", ""));
}

#[test]
fn fr_17_kept_episodes_go_on_playing_and_downloading() {
    let (mut poc, e1) = playing(with_e4(list_m()), 1);
    poc.keys("jjd");
    let e3 = poc.requested(3);
    poc.keys("1\njjjd");
    let e4 = poc.requested(4);

    poc.keys("\x1bxy");

    let actions = poc.take();
    assert!(!actions.contains(&STOP), "{actions:?}");
    assert_eq!(cancels(&actions), [e4]);
    assert_eq!(deletions(&actions), [""; 0]);
    poc.send(downloaded(e3, "e3.mp3"));
    poc.assert_status("Downloaded: E3");
    assert_eq!(deletions(&poc.take()), [""; 0]);
    poc.send(ended(e1));
    poc.played(2);
}

#[test]
fn fr_18_file_is_deleted_with_the_last_list_that_is_removed() {
    let lists = [list("A", &["E1", "E2"]), list("B", &["E1"])];
    let mut poc = Poc::new(with_lists(&lists));
    poc.keys("xy");
    assert_eq!(deletions(&poc.take()), [""; 0]);
    poc.keys("2xy");
    poc.assert_status("Removed: A");
    assert_eq!(deletions(&poc.take()), ["e2.mp3"]);
    poc.keys("xy");
    poc.assert_status("Removed: B");
    assert_eq!(deletions(&poc.take()), ["e1.mp3"]);
    assert_eq!(poc.saved, Library::default());
}

#[test]
fn fr_18_removing_the_last_list_stops_its_episode_first() {
    let (mut poc, _) = playing(morning(&["E1", "E2"]), 1);
    poc.keys("1xy2\x1b");
    assert!(poc.tui.row(22).starts_with("│ ▶ E1 "));
    poc.take();
    poc.keys("xy");
    let actions = poc.take();
    assert_eq!(deletions(&actions), ["e1.mp3", "e2.mp3"]);
    let delete = |action: &Action| matches!(action, Action::DeleteFile { .. });
    let stop = actions.iter().position(|action| *action == STOP);
    assert!(stop.is_some() && stop < actions.iter().position(delete));
    poc.assert_silent();
}

#[test]
fn fr_18_download_is_cancelled_when_the_episode_leaves_its_last_list() {
    let mut poc = Poc::new(morning(&["E3"]));
    poc.keys("xy2\nd");
    let e3 = poc.requested(3);
    poc.keys("xy");
    assert_eq!(cancels(&poc.take()), [e3]);
    poc.keys("4");
    assert!(!poc.tui.row(3).contains("E3"));
    // It finished just before the cancel.
    poc.send(downloaded(e3, "e3.mp3"));
    assert_eq!(deletions(&poc.take()), ["e3.mp3"]);
}

/// Subscribes to `Alpha` again, whose feed now gives `podcast`.
#[track_caller]
fn subscribe_again(poc: &mut Poc, podcast: Podcast) {
    poc.keys("1a");
    poc.take();
    poc.keys(URL);
    poc.keys("\n");
    assert_eq!(poc.take(), [Action::LoadFeed(URL.to_owned())]);
    poc.send(Event::FeedLoaded {
        url: URL.to_owned(),
        result: Ok(podcast),
    });
    poc.assert_status("Subscribed: Alpha");
}

#[test]
fn fr_20_subscribing_again_connects_the_kept_episodes() {
    let mut before = list_m();
    let episodes = &mut before.podcasts[0].episodes;
    episodes[0].state.position = 30;
    episodes[1].state.played_at = Some(TIME.parse().unwrap());
    let mut poc = Poc::new(before.clone());
    poc.keys("xy");
    let removed = poc.saved.clone();
    assert_eq!(removed.podcasts, []);

    subscribe_again(&mut poc, feed());

    assert_eq!(poc.saved, before);
    poc.keys("\n");
    poc.assert_rows(&[
        ("E1", "✓ downloaded  2026-12-05"),
        ("E2", "✓ played  2026-12-04"),
        ("E3", "2026-12-03"),
    ]);
    // The podcast owns the files again.
    poc.take();
    poc.keys("2\nxy");
    assert_eq!(deletions(&poc.take()), [""; 0]);
    // Doing it all again keeps one copy.
    let mut poc = Poc::new(before);
    poc.keys("xy");
    subscribe_again(&mut poc, feed());
    poc.keys("xy");
    assert_eq!(poc.saved, removed);
}

#[test]
fn fr_20_kept_episode_that_the_feed_no_longer_has_is_listed_too() {
    let mut poc = Poc::new(morning(&["E2"]));
    poc.keys("xy");
    let mut podcast = feed();
    podcast.episodes.remove(1);
    subscribe_again(&mut poc, podcast);
    poc.keys("\n");
    poc.assert_rows(&[
        ("E1", "2026-12-05"),
        ("E2", "✓ downloaded  2026-12-04"),
        ("E3", "2026-12-03"),
    ]);
}

#[test]
fn fr_20_playing_episode_keeps_its_position_when_it_is_connected() {
    let (mut poc, e1) = playing(morning(&["E1"]), 1);
    poc.keys("1xy");
    subscribe_again(&mut poc, feed());
    assert!(!poc.take().contains(&STOP));
    poc.send(position(e1, 40));
    assert_eq!(poc.saved.podcasts[0].episodes[0].state.position, 40);
}

#[test]
fn ac_13_next_item_is_the_one_in_the_current_order() {
    let (mut poc, e1) = playing(list_m(), 1);
    poc.keys("jjK");
    poc.take();
    poc.send(ended(e1));
    let e3 = poc.requested(3);
    poc.send(downloaded(e3, "e3.mp3"));
    poc.played(3);
}

#[test]
fn ac_14_item_stays_in_the_list_without_its_file() {
    let (mut poc, _) = playing(list_m(), 1);
    poc.keys("4xy");
    assert_stopped_before_deletion(&poc.take(), "e1.mp3");
    poc.send(Event::FileDeleted {
        title: "E1".to_owned(),
        file: "e1.mp3".to_owned(),
        result: Ok(()),
    });
    poc.assert_status("Deleted: E1");
    poc.assert_silent();
    poc.keys("2");
    poc.assert_rows(&[("E1", ""), ("E2", "✓ downloaded"), ("E3", "")]);
    assert_eq!(poc.saved.lists, list_m().lists);
}

#[test]
fn c_25_long_names_are_cut() {
    let name = "a".repeat(90);
    let mut library = with_lists(&[list(&name, &["E1"])]);
    library.podcasts[0].episodes[0].title = "b\u{1b}".repeat(40);
    let mut poc = Poc::new(library);
    poc.keys("2x");
    let question = format!("Remove \"{}…\"?", "a".repeat(45));
    assert_dialog(&poc.tui, "Remove list", &question, CONFIRM_KEYS);
    poc.keys("n");
    let cut = "a".repeat(70) + "…";
    poc.assert_rows(&[(&cut, "1")]);
    poc.keys("e");
    assert_dialog(&poc.tui, "Rename list", &"a".repeat(56), INPUT_KEYS);
    poc.keys("\x1b\nx");
    let question = format!("Remove \"{}b…\"?", "b ".repeat(22));
    assert_dialog(&poc.tui, "Remove from list", &question, CONFIRM_KEYS);
    let title = format!("╭ {}… ╮", "a".repeat(75));
    assert_eq!(poc.tui.row(2), title);
}

/// Goes through every text, and checks them against `texts`, in the order of the table in the spec.
#[track_caller]
fn assert_texts(language: &str, input_keys: &str, confirm_keys: &str, texts: [&str; 10]) {
    let [
        new_list,
        rename_list,
        remove_list,
        add_to_list,
        remove_from_list,
        exists,
        added,
        already_in,
        empty,
        add_keys,
    ] = texts;
    let config = Config::parse(&format!("language = \"{language}\"")).unwrap();
    let mut poc = Poc::with_config(config, morning(&[]));
    poc.keys("2aMorning\n");
    assert_dialog(&poc.tui, new_list, "Morning", input_keys);
    poc.assert_status(exists);
    poc.keys("\x1be");
    assert_dialog(&poc.tui, rename_list, "Morning", input_keys);
    poc.keys("\x1b\n");
    assert_eq!(poc.tui.row(3), panel_row(empty, 80));
    poc.keys("1\np");
    let lists = [("Morning".to_owned(), "0")];
    let expected = expected_add_dialog(add_to_list, &lists, add_keys);
    assert_eq!(add_dialog(&poc.tui), expected);
    poc.keys("\n");
    poc.assert_status(added);
    poc.keys("p\n");
    poc.assert_status(already_in);
    poc.keys("2x");
    let question = |title: &str| match language {
        "ja" => format!("「{title}」を削除しますか?"),
        _ => format!("删除“{title}”?"),
    };
    assert_dialog(&poc.tui, remove_from_list, &question("E1"), confirm_keys);
    poc.keys("\x1b\x1bx");
    assert_dialog(&poc.tui, remove_list, &question("Morning"), confirm_keys);
}

#[test]
fn c_13_japanese_texts() {
    assert_texts(
        "ja",
        "Enter: 決定  Esc: キャンセル",
        "y: はい  n: いいえ",
        [
            "新しいリスト",
            "リスト名を変更",
            "リストを削除",
            "リストに追加",
            "リストから削除",
            "同じ名前のリストがあります: Morning",
            "追加しました: Morning",
            "すでに入っています: Morning",
            "このリストは空です",
            "Enter: 追加  Esc: キャンセル",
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
            "新建列表",
            "重命名列表",
            "删除列表",
            "加入列表",
            "从列表移除",
            "列表已存在: Morning",
            "已加入: Morning",
            "已在列表中: Morning",
            "此列表为空",
            "Enter: 添加  Esc: 取消",
        ],
    );
}
