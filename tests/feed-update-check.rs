//! Acceptance tests of `specs/feed-update-check/requirement.md`.

mod common;

use std::fs;
use std::net::TcpListener;
use std::sync::mpsc::channel;
use std::time::Duration;

use common::{
    ENTER, ESC, TempDir, Tui, cells, episode, key, panel_row, panel_top, podcast, stderr,
};
use poc::{
    Action, BackgroundWorker, Config, DownloadedFile, Event, ItemKey, ItemState, Library, List,
    LoadError, PlaybackCommand, Podcast, Worker,
};

const ALPHA: &str = "https://a.example/feed";
const BETA: &str = "https://b.example/feed";
/// The hints of the Podcasts tab with podcasts (easy-controls FR-2).
const HINTS: &str = " ? Help  q Quit  Enter Open or play  a Add  x Remove  r Check for updates";
/// The hints of the Podcasts tab without podcasts.
const EMPTY_HINTS: &str = " ? Help  q Quit  a Add";
const CHECKING: &str = " Checking for updates";

/// No check starts by itself.
const OFF: &str = "[update]\non_startup = false\ninterval_minutes = 0";
/// A check starts every 60 minutes, but not at startup.
const HOURLY: &str = "[update]\non_startup = false";

/// `Alpha` with the episodes `ids`, the newest first. `E1` is always of the same day.
fn alpha(ids: &[&str]) -> Podcast {
    let episode = |id: &&str| episode(id, &format!("2026-12-0{}", &id[1..]));
    podcast(ALPHA, "Alpha", ids.iter().map(episode).collect())
}

/// `Beta` with the episodes `ids`, the newest first.
fn beta(ids: &[&str]) -> Podcast {
    podcast(BETA, "Beta", alpha(ids).episodes)
}

/// The library of the spec.
fn library() -> Library {
    Library {
        podcasts: vec![alpha(&["E1"]), beta(&["B1"])],
        ..Library::default()
    }
}

/// Podcasts `P0`, `P1` and so on, each with the episode `E1`.
fn numbered(count: usize) -> Library {
    let podcast = |n| {
        let url = format!("https://{n}.example/feed");
        podcast(&url, &format!("P{n}"), vec![episode("E1", "2026-12-01")])
    };
    Library {
        podcasts: (0..count).map(podcast).collect(),
        ..Library::default()
    }
}

/// Makes the first episode of `podcast` a downloaded one, and returns its state.
fn downloaded(podcast: &mut Podcast) -> &mut ItemState {
    let state = &mut podcast.episodes[0].state;
    *state = ItemState {
        file: Some("e1.mp3".to_owned()),
        size: Some(1_200_000),
        downloaded_at: Some("2026-12-19T10:00:00Z".parse().unwrap()),
        ..ItemState::default()
    };
    state
}

/// A whole row of the screen with a list item.
fn row(new: bool, title: &str, right: &str) -> String {
    let marker = if new { '●' } else { ' ' };
    let gap = " ".repeat(74 - cells(title) - cells(right));
    panel_row(&format!("{marker} {title}{gap}{right}"), 80)
}

/// The app with the loads that it has asked for and the library that it has saved.
struct Poc {
    tui: Tui,
    /// The content of `library.json`.
    saved: Library,
    /// How often the library was saved.
    saves: usize,
    /// The ID and the URL of each load of a check that has no result yet.
    loading: Vec<(u64, String)>,
    /// All IDs of loads so far.
    ids: Vec<u64>,
}

impl Poc {
    fn new(config: &str, library: Library) -> Self {
        Self {
            tui: Tui::new(80, 24, Config::parse(config).unwrap(), library.clone()),
            saved: library,
            saves: 0,
            loading: Vec::new(),
            ids: Vec::new(),
        }
    }

    /// Returns the actions other than loads of a check and saves.
    #[track_caller]
    fn send(&mut self, event: Event) -> Vec<Action> {
        let mut others = Vec::new();
        for action in self.tui.send(event) {
            match action {
                Action::CheckFeed { id, url } => {
                    assert!(!self.ids.contains(&id), "{id} is used again");
                    self.ids.push(id);
                    self.loading.push((id, url));
                }
                Action::SaveLibrary(library) => {
                    self.saved = library;
                    self.saves += 1;
                }
                action => others.push(action),
            }
        }
        others
    }

    /// Presses the key of each character: `\n` is `Enter` and `\x1b` is `Esc`.
    #[track_caller]
    fn keys(&mut self, keys: &str) -> Vec<Action> {
        let mut actions = Vec::new();
        for c in keys.chars() {
            actions.extend(self.send(match c {
                '\n' => ENTER,
                '\x1b' => ESC,
                c => key(c),
            }));
        }
        actions
    }

    /// Lets the time since the start become `minutes`.
    #[track_caller]
    fn tick(&mut self, minutes: u64) {
        let actions = self.send(Event::Tick(Duration::from_secs(60 * minutes)));
        assert_eq!(actions, []);
    }

    /// The URLs that are loading, sorted.
    fn urls(&self) -> Vec<&str> {
        let mut urls: Vec<&str> = self.loading.iter().map(|(_, url)| url.as_str()).collect();
        urls.sort_unstable();
        urls
    }

    /// Delivers the result of the load of `url`, and returns the other actions.
    #[track_caller]
    fn answer(&mut self, url: &str, result: Result<Podcast, LoadError>) -> Vec<Action> {
        let index = self.loading.iter().position(|(_, loading)| loading == url);
        let index = index.unwrap_or_else(|| panic!("{url} is not loading"));
        let (id, _) = self.loading.remove(index);
        self.send(Event::FeedChecked { id, result })
    }

    /// Delivers the podcasts of both feeds.
    #[track_caller]
    fn answer_both(&mut self, alpha: Podcast, beta: Podcast) {
        assert_eq!(self.answer(ALPHA, Ok(alpha)), []);
        assert_eq!(self.answer(BETA, Ok(beta)), []);
    }

    /// Ends a check that finds nothing.
    #[track_caller]
    fn answer_nothing(&mut self) {
        self.answer_both(alpha(&["E1"]), beta(&["B1"]));
        assert_eq!(self.urls(), [""; 0]);
    }

    #[track_caller]
    fn assert_both_requested(&self) {
        assert_eq!(self.urls(), [ALPHA, BETA]);
    }

    /// Checks the rows from row 3 on, and that the row after them is empty.
    #[track_caller]
    fn assert_rows(&self, rows: &[(bool, &str, &str)]) {
        let mut expected: Vec<String> = rows.iter().map(|&(n, t, r)| row(n, t, r)).collect();
        expected.push(panel_row("", 80));
        assert_eq!(self.tui.rows()[2..3 + rows.len()], expected);
    }

    #[track_caller]
    fn assert_status(&self, status: &str) {
        assert_eq!(self.tui.row(24), status);
    }
}

/// The app after AC-1: `r` has found `E2`.
#[track_caller]
fn with_e2() -> Poc {
    let mut poc = Poc::new(OFF, library());
    assert_eq!(poc.keys("r"), []);
    poc.answer_both(alpha(&["E2", "E1"]), beta(&["B1"]));
    poc
}

#[test]
fn ac_1_r_checks_all_feeds_and_shows_the_number_of_new_episodes() {
    let mut poc = Poc::new(OFF, library());
    assert_eq!(poc.keys("r"), []);
    poc.assert_both_requested();
    poc.assert_status(CHECKING);
    assert_eq!(poc.answer(ALPHA, Ok(alpha(&["E2", "E1"]))), []);
    assert_eq!(poc.answer(BETA, Ok(beta(&["B1"]))), []);
    poc.assert_status(" New episodes: 1");
}

#[test]
fn fr_9_new_episodes_of_all_feeds_are_counted() {
    let mut poc = Poc::new(OFF, library());
    poc.keys("r");
    poc.answer_both(alpha(&["E3", "E2", "E1"]), beta(&["B2", "B1"]));
    poc.assert_status(" New episodes: 3");
}

#[test]
fn fr_1_r_works_in_every_tab_and_open_list() {
    let mut library = library();
    library.lists.push(List {
        name: "Morning".to_owned(),
        items: Vec::new(),
    });
    for keys in ["1", "2", "3", "4", "1\n", "2\n"] {
        let mut poc = Poc::new(OFF, library.clone());
        poc.keys(keys);
        poc.keys("r");
        poc.assert_both_requested();
        poc.assert_status(CHECKING);
    }
}

/// C-2, C-3: in an input, `r` is text.
#[test]
fn fr_1_r_does_nothing_while_a_dialog_is_open() {
    for keys in ["?", "a", "x"] {
        let mut poc = Poc::new(OFF, library());
        poc.keys(keys);
        poc.keys("r");
        assert_eq!(poc.urls(), [""; 0], "{keys}");
        poc.assert_status(HINTS);
    }
}

#[test]
fn fr_2_without_podcasts_nothing_happens() {
    let mut poc = Poc::new("", Library::default());
    poc.tick(0);
    poc.keys("r");
    poc.tick(60);
    assert_eq!(poc.ids, [0; 0]);
    assert_eq!(poc.saves, 0);
    poc.assert_status(EMPTY_HINTS);
}

/// `my-list` FR-17 keeps episodes of removed podcasts. Their feeds are not checked.
#[test]
fn fr_1_kept_podcasts_are_not_checked() {
    let mut library = library();
    library.kept_podcasts = vec![library.podcasts.remove(0)];
    library.lists.push(List {
        name: "Morning".to_owned(),
        items: vec![ItemKey::Episode {
            podcast: ALPHA.to_owned(),
            id: "E1".to_owned(),
        }],
    });
    let mut poc = Poc::new(OFF, library);
    poc.keys("r");
    assert_eq!(poc.urls(), [BETA]);
}

#[test]
fn ac_2_new_episode_and_its_podcast_are_marked() {
    let mut poc = with_e2();
    poc.assert_rows(&[(true, "Alpha", "2"), (false, "Beta", "1")]);
    poc.keys("\n");
    poc.assert_rows(&[(true, "E2", "2026-12-02"), (false, "E1", "2026-12-01")]);
}

/// FR-7 does not name a list, so the marker is in every list that shows the episode.
#[test]
fn fr_7_new_episode_is_marked_in_the_other_tabs_too() {
    let mut library = library();
    downloaded(&mut library.podcasts[0]).new = true;
    library.lists.push(List {
        name: "Morning".to_owned(),
        items: vec![ItemKey::Episode {
            podcast: ALPHA.to_owned(),
            id: "E1".to_owned(),
        }],
    });
    let mut poc = Poc::new(OFF, library);
    poc.keys("2\n");
    poc.assert_rows(&[(true, "E1", "✓ downloaded")]);
    poc.keys("4");
    poc.assert_rows(&[(true, "E1", "✓ 2 MB")]);
}

#[test]
fn ac_3_esc_removes_the_marks_of_the_podcast() {
    let mut poc = with_e2();
    poc.keys("\n\x1b");
    let rows = [(false, "Alpha", "2"), (false, "Beta", "1")];
    poc.assert_rows(&rows);

    let restarted = Poc::new(OFF, Library::parse(&poc.saved.to_json()).unwrap());
    restarted.assert_rows(&rows);
}

#[test]
fn ac_3_marks_survive_a_restart_until_then() {
    let poc = with_e2();
    let mut restarted = Poc::new(OFF, Library::parse(&poc.saved.to_json()).unwrap());
    restarted.assert_rows(&[(true, "Alpha", "2"), (false, "Beta", "1")]);
    // Going to another tab and closing a dialog do not leave the episode list.
    restarted.keys("\n21?\x1b");
    restarted.assert_rows(&[(true, "E2", "2026-12-02"), (false, "E1", "2026-12-01")]);
}

#[test]
fn fr_8_esc_keeps_the_marks_of_other_podcasts() {
    let mut poc = Poc::new(OFF, library());
    poc.keys("r");
    poc.answer_both(alpha(&["E2", "E1"]), beta(&["B2", "B1"]));
    poc.keys("j\n\x1b");
    poc.assert_rows(&[(true, "Alpha", "2"), (false, "Beta", "2")]);
    let saves = poc.saves;
    poc.keys("k\n\x1b");
    poc.assert_rows(&[(false, "Alpha", "2"), (false, "Beta", "2")]);
    assert_eq!(poc.saves, saves + 1);
    // Without marks, there is nothing to save.
    poc.keys("\n\x1b");
    assert_eq!(poc.saves, saves + 1);
}

/// The files that `actions` play.
fn played(actions: &[Action]) -> Vec<&str> {
    let files = actions.iter().filter_map(|action| match action {
        Action::Playback(PlaybackCommand::Play { file, .. }) => Some(file.as_str()),
        _ => None,
    });
    files.collect()
}

#[test]
fn fr_8_mark_of_an_episode_is_removed_when_it_starts_to_play() {
    let mut library = library();
    library.podcasts[0] = alpha(&["E2", "E1"]);
    downloaded(&mut library.podcasts[0]).new = true;
    library.podcasts[0].episodes[1].state.new = true;
    let mut poc = Poc::new(OFF, library);

    assert_eq!(played(&poc.keys("\n\n")), ["e1.mp3"]);

    poc.assert_rows(&[
        (false, "E2", "✓ downloaded  2026-12-02"),
        (true, "E1", "2026-12-01"),
    ]);
    let episodes = &poc.saved.podcasts[0].episodes;
    assert!(!episodes[0].state.new);
    assert!(episodes[1].state.new);
}

#[test]
fn fr_8_mark_stays_until_the_download_before_playing_is_finished() {
    let mut poc = with_e2();
    let actions = poc.keys("\n\n");
    let [Action::Download { id, .. }] = actions[..] else {
        panic!("{actions:?}");
    };
    poc.assert_rows(&[
        (true, "E2", "↓ 0 MB  2026-12-02"),
        (false, "E1", "2026-12-01"),
    ]);

    let actions = poc.send(Event::DownloadFinished {
        id,
        time: "2026-12-20T10:00:00Z".parse().unwrap(),
        result: Ok(DownloadedFile {
            name: "e2.mp3".to_owned(),
            size: 5,
        }),
    });

    assert_eq!(played(&actions), ["e2.mp3"]);
    poc.assert_rows(&[
        (false, "E2", "✓ downloaded  2026-12-02"),
        (false, "E1", "2026-12-01"),
    ]);
    assert!(!poc.saved.podcasts[0].episodes[0].state.new);
}

#[test]
fn ac_4_feeds_are_checked_at_startup() {
    let mut poc = Poc::new("[update]\non_startup = true", library());
    poc.tick(0);
    poc.assert_both_requested();
    poc.assert_status(HINTS);
}

#[test]
fn ac_4_feeds_are_not_checked_at_startup_when_it_is_off() {
    let mut poc = Poc::new(HOURLY, library());
    poc.tick(0);
    assert_eq!(poc.ids, [0; 0]);
    poc.assert_status(HINTS);
}

#[test]
fn fr_1_startup_check_comes_once_and_starts_the_interval() {
    let mut poc = Poc::new("", library());
    poc.tick(0);
    poc.answer_nothing();
    poc.tick(1);
    poc.tick(59);
    assert_eq!(poc.ids.len(), 2);
    poc.tick(60);
    poc.assert_both_requested();
}

#[test]
fn ac_5_feeds_are_checked_after_the_interval() {
    let mut poc = Poc::new(HOURLY, library());
    poc.tick(0);
    poc.tick(59);
    assert_eq!(poc.ids, [0; 0]);
    poc.tick(60);
    poc.assert_both_requested();
    poc.assert_status(HINTS);
}

#[test]
fn ac_5_interval_0_turns_the_timer_off() {
    let mut poc = Poc::new(OFF, library());
    for hours in 0..=24 {
        poc.tick(60 * hours);
    }
    assert_eq!(poc.ids, [0; 0]);
}

#[test]
fn fr_1_interval_counts_from_the_start_of_the_last_check() {
    let mut poc = Poc::new(HOURLY, library());
    poc.tick(30);
    poc.keys("r");
    poc.tick(40);
    poc.answer_nothing();
    poc.tick(60);
    poc.tick(89);
    assert_eq!(poc.ids.len(), 2);
    poc.tick(90);
    poc.assert_both_requested();
}

#[test]
fn fr_1_long_gap_gives_one_check_only() {
    let mut poc = Poc::new(HOURLY, library());
    poc.tick(0);
    poc.tick(1000);
    poc.answer_nothing();
    poc.tick(1001);
    poc.tick(1059);
    assert_eq!(poc.ids.len(), 2);
    poc.tick(1060);
    poc.assert_both_requested();
}

#[test]
fn ac_6_no_other_check_starts_while_one_is_running() {
    let mut poc = Poc::new(HOURLY, library());
    poc.keys("r");
    poc.keys("r");
    poc.tick(60);
    assert_eq!(poc.ids.len(), 2);
    poc.answer(ALPHA, Ok(alpha(&["E1"])));
    poc.keys("r");
    poc.tick(120);
    assert_eq!(poc.ids.len(), 2);
    // Once it has ended, the timer and the key work again.
    poc.answer(BETA, Ok(beta(&["B1"])));
    poc.tick(240);
    poc.assert_both_requested();
    poc.answer_nothing();
    poc.keys("r");
    poc.assert_both_requested();
}

#[test]
fn ac_7_check_by_key_that_finds_nothing_says_so() {
    let mut poc = Poc::new(OFF, library());
    poc.keys("r");
    poc.answer_nothing();
    poc.assert_status(" New episodes: 0");
    assert_eq!(poc.saves, 0);
    poc.assert_rows(&[(false, "Alpha", "1"), (false, "Beta", "1")]);
}

#[test]
fn ac_7_automatic_check_that_finds_nothing_changes_no_message() {
    let mut poc = Poc::new(HOURLY, library());
    poc.tick(60);
    poc.assert_both_requested();
    poc.assert_status(HINTS);
    poc.answer_nothing();
    poc.assert_status(HINTS);

    // Another message stays too.
    poc.keys("ax\n");
    poc.assert_status(" Invalid feed URL: x");
    poc.tick(120);
    poc.assert_status(" Invalid feed URL: x");
    poc.answer_nothing();
    poc.assert_status(" Invalid feed URL: x");
    assert_eq!(poc.saves, 0);
}

#[test]
fn fr_10_automatic_check_shows_the_number_of_new_episodes() {
    let mut poc = Poc::new(HOURLY, library());
    poc.tick(60);
    poc.answer_both(alpha(&["E2", "E1"]), beta(&["B1"]));
    poc.assert_status(" New episodes: 1");
}

/// The running check was not started with `r`.
#[test]
fn fr_10_r_does_not_change_the_messages_of_an_automatic_check() {
    let mut poc = Poc::new(HOURLY, library());
    poc.tick(60);
    poc.keys("r");
    poc.assert_status(HINTS);
    poc.answer_nothing();
    poc.assert_status(HINTS);
}

#[test]
fn ac_8_failed_feed_is_reported_and_the_other_goes_on() {
    let logged = [Action::Log("Cannot update Alpha: HTTP 500".to_owned())];
    let error = || Err(LoadError::Status(500));
    // In both orders, and also for an automatic check.
    for (start, alpha_first) in [("r", true), ("r", false), ("", true), ("", false)] {
        let mut poc = Poc::new(HOURLY, library());
        poc.keys(start);
        poc.tick(60);
        if alpha_first {
            assert_eq!(poc.answer(ALPHA, error()), logged);
        }
        assert_eq!(poc.answer(BETA, Ok(beta(&["B2", "B1"]))), []);
        if !alpha_first {
            assert_eq!(poc.answer(ALPHA, error()), logged);
        }
        poc.assert_status(" Cannot update Alpha: HTTP 500");
        poc.assert_rows(&[(false, "Alpha", "1"), (true, "Beta", "2")]);
        assert_eq!(poc.saved.podcasts[0], alpha(&["E1"]));
        assert!(poc.saved.podcasts[1].episodes[0].state.new);
    }
}

/// FR-11 is about one check. FR-6: a feed without audio changes nothing.
#[test]
fn fr_11_next_check_starts_without_the_failure() {
    let mut poc = Poc::new(OFF, library());
    poc.keys("r");
    poc.answer(BETA, Ok(beta(&["B1"])));
    poc.answer(ALPHA, Err(LoadError::NoAudio));
    poc.assert_status(" Cannot update Alpha: no audio episodes");
    assert_eq!(poc.saves, 0);
    poc.assert_rows(&[(false, "Alpha", "1"), (false, "Beta", "1")]);
    poc.keys("r");
    poc.answer_nothing();
    poc.assert_status(" New episodes: 0");
}

#[test]
fn ac_9_known_episode_is_updated_and_keeps_its_file_and_position() {
    let mut library = library();
    downloaded(&mut library.podcasts[0]).position = 30;
    let state = library.podcasts[0].episodes[0].state.clone();
    let mut poc = Poc::new(OFF, library);
    let mut feed = alpha(&["E1"]);
    feed.title = "Alpha 2".to_owned();
    feed.episodes[0].title = "E1 fixed".to_owned();
    feed.episodes[0].audio_url = "https://audio.example/fixed.mp3".to_owned();
    poc.keys("r");
    poc.answer_both(feed.clone(), beta(&["B1"]));

    poc.assert_status(" New episodes: 0");
    poc.assert_rows(&[(false, "Alpha 2", "1"), (false, "Beta", "1")]);
    poc.keys("\n");
    poc.assert_rows(&[(false, "E1 fixed", "✓ downloaded  2026-12-01")]);
    feed.episodes[0].state = state;
    assert_eq!(poc.saved.podcasts[0], feed);
}

#[test]
fn ac_9_episode_that_the_feed_no_longer_has_stays() {
    let mut poc = Poc::new(OFF, library());
    poc.keys("r");
    poc.answer_both(alpha(&["E2"]), beta(&["B1"]));
    poc.keys("\n");
    poc.assert_rows(&[(true, "E2", "2026-12-02"), (false, "E1", "2026-12-01")]);
}

#[test]
fn ac_10_selection_stays_on_its_episode() {
    // Also when another tab is shown meanwhile.
    for (before, after) in [("", ""), ("2", "1")] {
        let mut poc = Poc::new(OFF, library());
        poc.keys("\nr");
        assert_eq!(poc.tui.selected_rows(), [3]);
        poc.keys(before);
        poc.answer_both(alpha(&["E2", "E1"]), beta(&["B1"]));
        poc.keys(after);
        assert_eq!(poc.tui.row(3), row(true, "E2", "2026-12-02"));
        assert_eq!(poc.tui.row(4), row(false, "E1", "2026-12-01"));
        assert_eq!(poc.tui.selected_rows(), [4]);
    }
}

#[test]
fn fr_12_selection_stays_on_its_episode_in_a_scrolled_list() {
    let day = |n: usize| format!("2026-11-{n:02}");
    let mut library = library();
    let episodes = (1..=28).rev().map(|n| episode(&format!("E{n}"), &day(n)));
    library.podcasts[0].episodes = episodes.collect();
    let mut feed = library.podcasts[0].clone();
    for n in 1..=5 {
        feed.episodes
            .push(episode(&format!("N{n}"), &format!("2026-12-0{n}")));
    }
    let mut poc = Poc::new(OFF, library);
    poc.keys("\nr");
    poc.keys(&"j".repeat(22));
    poc.answer_both(feed, beta(&["B1"]));

    let selected = poc.tui.selected_rows();
    assert_eq!(selected.len(), 1, "{selected:?}");
    let selected = poc.tui.row(selected[0].into());
    assert_eq!(selected, row(false, "E6", "2026-11-06"));
}

#[test]
fn fr_12_selection_stays_on_its_podcast() {
    let mut poc = Poc::new(OFF, library());
    poc.keys("jr");
    poc.answer_both(alpha(&["E2", "E1"]), beta(&["B2", "B1"]));
    assert_eq!(poc.tui.selected_rows(), [4]);
    poc.keys("\n");
    assert_eq!(poc.tui.row(2), panel_top("Beta", 80));
}

/// Files with the same time are listed in the order of the episodes, which a check can change.
#[test]
fn fr_12_selection_stays_on_its_episode_in_the_downloads_tab() {
    for (before, after) in [("", ""), ("1", "4")] {
        let mut library = library();
        library.podcasts[0] = alpha(&["E2", "E1"]);
        let state = downloaded(&mut library.podcasts[0]).clone();
        library.podcasts[0].episodes[1].state = ItemState {
            file: Some("other.mp3".to_owned()),
            ..state
        };
        let mut poc = Poc::new(OFF, library);
        poc.keys("4jr");
        poc.assert_rows(&[(false, "E2", "✓ 2 MB"), (false, "E1", "✓ 2 MB")]);
        assert_eq!(poc.tui.selected_rows(), [4]);
        poc.keys(before);
        let mut feed = alpha(&["E2", "E1"]);
        feed.episodes[1].published = Some("2026-12-09T08:00:00Z".parse().unwrap());
        poc.answer_both(feed, beta(&["B1"]));
        poc.keys(after);
        poc.assert_rows(&[(false, "E1", "✓ 2 MB"), (false, "E2", "✓ 2 MB")]);
        assert_eq!(poc.tui.selected_rows(), [3]);
    }
}

#[test]
fn ac_11_result_for_a_removed_podcast_is_ignored() {
    // Neither new episodes nor a failure count.
    for result in [Ok(alpha(&["E2", "E1"])), Err(LoadError::Status(500))] {
        let mut poc = Poc::new(OFF, library());
        poc.keys("rxy");
        poc.assert_status(" Removed: Alpha");
        assert_eq!(poc.answer(ALPHA, result), []);
        poc.assert_rows(&[(false, "Beta", "1")]);
        poc.answer(BETA, Ok(beta(&["B1"])));
        poc.assert_status(" New episodes: 0");
        assert_eq!(poc.saved.podcasts, [beta(&["B1"])]);
    }
}

/// The old result must not count for the new subscription.
#[test]
fn fr_13_result_is_ignored_after_the_feed_was_added_again() {
    let mut poc = Poc::new(OFF, library());
    poc.keys("rxy");
    let actions = poc.keys(&format!("a{ALPHA}\n"));
    // `feed-subscription` FR-4 does not wait for the check.
    assert_eq!(actions, [Action::LoadFeed(ALPHA.to_owned())]);
    let actions = poc.send(Event::FeedLoaded {
        url: ALPHA.to_owned(),
        result: Ok(alpha(&["E1"])),
    });
    assert_eq!(actions, []);

    assert_eq!(poc.answer(ALPHA, Ok(alpha(&["E2", "E1"]))), []);
    poc.assert_rows(&[(false, "Beta", "1"), (false, "Alpha", "1")]);
    poc.answer(BETA, Ok(beta(&["B1"])));
    poc.assert_status(" New episodes: 0");
    assert_eq!(poc.saved.podcasts, [beta(&["B1"]), alpha(&["E1"])]);
    poc.keys("r");
    poc.assert_both_requested();
}

/// A repeated or unknown answer is not one of the running check.
#[test]
fn fr_13_result_with_an_old_id_is_ignored() {
    let mut poc = Poc::new(OFF, library());
    poc.keys("r");
    let id = poc.loading[0].0;
    poc.answer_nothing();
    poc.keys("r");
    let result = Ok(alpha(&["E2", "E1"]));
    assert_eq!(poc.send(Event::FeedChecked { id, result }), []);
    poc.assert_status(CHECKING);
    poc.assert_rows(&[(false, "Alpha", "1"), (false, "Beta", "1")]);
    poc.answer_nothing();
    poc.assert_status(" New episodes: 0");
}

/// Answers the load of `url` in a library of [`numbered`] podcasts with a new episode.
#[track_caller]
fn answer_with_e2(poc: &mut Poc, url: &str) {
    let podcasts = &poc.saved.podcasts;
    let title = podcasts.iter().find(|p| p.url == url).map(|p| &p.title);
    let title = title.map_or("Removed", String::as_str);
    let episodes = alpha(&["E2", "E1"]).episodes;
    let feed = podcast(url, title, episodes);
    assert_eq!(poc.answer(url, Ok(feed)), []);
}

#[test]
fn ac_12_at_most_four_feeds_are_loaded_at_once() {
    let mut poc = Poc::new(OFF, numbered(10));
    poc.keys("r");
    assert_eq!(poc.loading.len(), 4);
    let mut done = Vec::new();
    // Not in the order of the requests.
    while let Some((_, url)) = poc.loading.last().cloned() {
        answer_with_e2(&mut poc, &url);
        done.push(url);
        assert_eq!(poc.loading.len(), 4.min(10 - done.len()));
    }
    done.sort_unstable();
    let urls: Vec<String> = numbered(10).podcasts.into_iter().map(|p| p.url).collect();
    assert_eq!(done, urls);
    poc.assert_status(" New episodes: 10");
}

#[test]
fn fr_11_failing_feeds_do_not_stop_the_check() {
    let mut poc = Poc::new(OFF, numbered(10));
    poc.keys("r");
    for _ in 0..10 {
        let url = poc.loading[0].1.clone();
        let logged = poc.answer(&url, Err(LoadError::NotAFeed));
        let title = format!(
            "P{}",
            url.trim_start_matches("https://")
                .split('.')
                .next()
                .unwrap()
        );
        let message = format!("Cannot update {title}: not an RSS or Atom feed");
        assert_eq!(logged, [Action::Log(message)]);
    }
    assert_eq!(poc.ids.len(), 10);
    assert_eq!(poc.saves, 0);
    poc.keys("r");
    assert_eq!(poc.loading.len(), 4);
}

/// The first podcast is loading when it is removed, and the last one waits.
#[test]
fn fr_13_removed_podcasts_do_not_stall_the_check() {
    let mut poc = Poc::new(OFF, numbered(6));
    poc.keys("r");
    let waiting: Vec<usize> = (0..6)
        .filter(|n| {
            !poc.urls()
                .contains(&format!("https://{n}.example/feed").as_str())
        })
        .collect();
    let removed = poc.loading[0].1.clone();
    let index = numbered(6).podcasts.iter().position(|p| p.url == removed);
    // The last row first, so that it does not move.
    let mut rows = [waiting[1], index.unwrap()];
    rows.sort_unstable();
    for row in rows.into_iter().rev() {
        poc.keys(&("k".repeat(6) + &"j".repeat(row) + "xy"));
    }
    assert_eq!(poc.saved.podcasts.len(), 4);
    // The load still runs, so no other one can start.
    assert_eq!(poc.loading.len(), 4);

    let gone = format!("https://{}.example/feed", waiting[1]);
    let mut count = 0;
    while let Some((_, url)) = poc.loading.first().cloned() {
        assert_ne!(url, gone, "it was removed before its load");
        answer_with_e2(&mut poc, &url);
        count += 1;
    }
    assert_eq!(count, 5);
    assert_eq!(poc.saved.podcasts.len(), 4);
    poc.assert_status(" New episodes: 4");
}

#[test]
fn fr_3_new_subscription_does_not_wait_for_the_check() {
    let mut poc = Poc::new(OFF, numbered(5));
    poc.keys("r");
    let actions = poc.keys(&format!("a{ALPHA}\n"));
    assert_eq!(actions, [Action::LoadFeed(ALPHA.to_owned())]);
    poc.send(Event::FeedLoaded {
        url: ALPHA.to_owned(),
        result: Ok(alpha(&["E1"])),
    });
    poc.assert_status(" Subscribed: Alpha");
    assert_eq!(poc.loading.len(), 4);
    while let Some((_, url)) = poc.loading.first().cloned() {
        answer_with_e2(&mut poc, &url);
    }
    poc.assert_status(" New episodes: 5");
    assert_eq!(poc.tui.row(8), row(false, "Alpha", "1"));
}

#[test]
fn ac_13_interval_out_of_range_stops_the_start() {
    let dir = TempDir::new("ac_13");
    let path = dir.write_config("[update]\ninterval_minutes = 20000\n");
    assert_eq!(
        stderr(&mut dir.poc(), 1),
        format!("poc: {path}:2: interval_minutes must be 0 to 10080\n")
    );
}

#[test]
fn fr_3_worker_checks_a_feed_in_the_background() {
    let dir = TempDir::new("fr_3");
    fs::create_dir_all(dir.data_dir()).unwrap();
    // Nothing listens on the port any more, so the request fails.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/feed", listener.local_addr().unwrap());
    drop(listener);
    let (sender, events) = channel();
    let mut worker = BackgroundWorker::new(dir.data_dir(), None, sender);

    worker.start(Action::CheckFeed { id: 7, url });

    let event = events.recv().unwrap().unwrap();
    let Event::FeedChecked { id, result } = event else {
        panic!("{event:?}");
    };
    assert_eq!(id, 7);
    assert!(matches!(result, Err(LoadError::Other(_))), "{result:?}");
}

/// Checks the three messages, and that the log is in English (C-27).
#[track_caller]
fn assert_texts(language: &str, checking: &str, found: &str, failed: &str) {
    let mut poc = Poc::new(&format!("language = \"{language}\"\n{OFF}"), library());
    poc.keys("r");
    poc.assert_status(&format!(" {checking}"));
    poc.answer_both(alpha(&["E2", "E1"]), beta(&["B1"]));
    poc.assert_status(&format!(" {found}"));
    poc.keys("r");
    let actions = poc.answer(ALPHA, Err(LoadError::Status(404)));
    poc.assert_status(&format!(" {failed}"));
    let message = "Cannot update Alpha: HTTP 404".to_owned();
    assert_eq!(actions, [Action::Log(message)]);
}

#[test]
fn c_13_japanese_texts() {
    assert_texts(
        "ja",
        "更新を確認しています",
        "新しいエピソード: 1",
        "更新できません: Alpha: HTTP 404",
    );
}

#[test]
fn c_13_chinese_texts() {
    assert_texts(
        "zh-CN",
        "正在检查更新",
        "新节目: 1",
        "无法更新 Alpha: HTTP 404",
    );
}
