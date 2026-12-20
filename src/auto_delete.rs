//! Auto-delete: which files of played items are deleted.

use std::collections::HashSet;

use chrono::{DateTime, TimeDelta, Utc};

use crate::library::Item;
use crate::{AutoDeleteConfig, ItemKey, ItemState, Library};

const MEGABYTE: u128 = 1_000_000;

/// Returns the items of `library` whose files auto-delete must delete at the time `now`, in the
/// order of the deletions.
///
/// The item that was played longest ago comes first; items that were played at the same time are
/// in the order of the library: podcasts, kept podcasts, tracks, kept tracks. First the age rule
/// applies, then the size rule to the files that are left.
///
/// Never returned are items that are in a list, were never played to the end, or whose file was
/// downloaded after that or at an unknown time, and the item `loaded` in the player. The same is
/// true for an item that shares its file with one of those, which only an edited `library.json`
/// can hold. Nothing is returned when `config` turns auto-delete off.
///
/// `deleting` holds the names of the files whose deletion was requested and has no result yet. They
/// count as gone: they are not returned again, and not part of the total size. `failed` holds the names
/// of the files that this run could not delete. They are not returned again either, but still count,
/// so that the size rule goes on with the next file.
pub(crate) fn choose<'a>(
    library: &'a Library,
    config: &AutoDeleteConfig,
    now: DateTime<Utc>,
    loaded: Option<&ItemKey>,
    deleting: &[String],
    failed: &[String],
) -> Vec<Item<'a>> {
    if !config.enabled {
        return Vec::new();
    }
    let can_go = |item: &Item| loaded != Some(&item.key) && is_unneeded(library, item);
    let (mut played, protected): (Vec<_>, Vec<_>) = files(library, deleting).partition(can_go);
    let protected_files = protected.iter().filter_map(|item| item.state.file.as_ref());
    let kept_files: HashSet<_> = protected_files.chain(failed).collect();
    let mut total = total_size(played.iter().chain(&protected));
    played.retain(|item| !item.state.file.iter().any(|file| kept_files.contains(file)));
    // The sort keeps the order of equal times.
    played.sort_by_key(|item| item.state.played_at);
    // The files for the age rule come first, so the size rule sees a total without them.
    let chosen = played.into_iter().map_while(|item| {
        let is_chosen = is_old(item.state, config, now) || is_too_large(total, config);
        total -= size(&item);
        is_chosen.then_some(item)
    });
    chosen.collect()
}

/// Returns the size of all files of `library` together in MB, rounded up, when it is larger than
/// the limit in `config`.
///
/// Returns `None` when they fit, there is no limit or auto-delete is off. `deleting` is as for
/// [`choose`].
pub(crate) fn excess(
    library: &Library,
    config: &AutoDeleteConfig,
    deleting: &[String],
) -> Option<u128> {
    let total = total_size(&files(library, deleting).collect::<Vec<_>>());
    (config.enabled && is_too_large(total, config)).then(|| total.div_ceil(MEGABYTE))
}

/// The items of `library` that have a file which is not in `deleting`.
fn files<'a>(library: &'a Library, deleting: &[String]) -> impl Iterator<Item = Item<'a>> {
    let is_left = |file: &String| !deleting.contains(file);
    let items = library.with_files();
    items.filter(move |item| item.state.file.as_ref().is_some_and(is_left))
}

/// Whether the file of `item` was played and no list holds the item.
fn is_unneeded(library: &Library, item: &Item) -> bool {
    is_played(item.state) && !library.is_listed(&item.key)
}

/// Whether the file was played to the end, and not an earlier one of the same item.
fn is_played(state: &ItemState) -> bool {
    let times = state.downloaded_at.zip(state.played_at);
    times.is_some_and(|(downloaded, played)| downloaded <= played)
}

/// Whether the age rule deletes the file of a played item.
fn is_old(state: &ItemState, config: &AutoDeleteConfig, now: DateTime<Utc>) -> bool {
    let limit = TimeDelta::days(config.played_after_days.into());
    let is_old = |played| now.signed_duration_since(played) >= limit;
    config.played_after_days > 0 && state.played_at.is_some_and(is_old)
}

/// Whether files with a size of `total` bytes are over the limit.
fn is_too_large(total: u128, config: &AutoDeleteConfig) -> bool {
    config.max_total_mb > 0 && total > u128::from(config.max_total_mb) * MEGABYTE
}

fn total_size<'a>(items: impl IntoIterator<Item = &'a Item<'a>>) -> u128 {
    items.into_iter().map(size).sum()
}

fn size(item: &Item) -> u128 {
    item.state.size.unwrap_or(0).into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Episode, ItemState, List, Podcast, Track};

    const NOW: &str = "2026-12-20T10:00:00Z";
    const MB: u64 = 1_000_000;

    fn time(text: &str) -> DateTime<Utc> {
        text.parse().unwrap()
    }

    /// A state with the file `<id>.mp3`, downloaded long ago. An empty `played` is for never.
    fn state(id: &str, size: u64, played: &str) -> ItemState {
        ItemState {
            file: Some(format!("{id}.mp3")),
            size: Some(size),
            downloaded_at: Some(time("2020-01-01T00:00:00Z")),
            played_at: (!played.is_empty()).then(|| time(played)),
            ..ItemState::default()
        }
    }

    fn podcast(name: &str, states: Vec<(&str, ItemState)>) -> Podcast {
        let episodes = states.into_iter().map(|(id, state)| Episode {
            id: id.to_owned(),
            title: id.to_owned(),
            published: None,
            audio_url: format!("https://audio.example/{id}.mp3"),
            state,
        });
        Podcast {
            url: name.to_owned(),
            title: name.to_owned(),
            episodes: episodes.collect(),
        }
    }

    fn track(id: &str, state: ItemState) -> Track {
        Track {
            id: id.to_owned(),
            title: id.to_owned(),
            state,
        }
    }

    /// The podcast `p` with an episode for each ID, size in bytes and played time.
    fn library(episodes: &[(&str, u64, &str)]) -> Library {
        let states = episodes.iter();
        let states = states.map(|&(id, size, played)| (id, state(id, size, played)));
        Library {
            podcasts: vec![podcast("p", states.collect())],
            ..Library::default()
        }
    }

    fn episode_key(id: &str) -> ItemKey {
        ItemKey::Episode {
            podcast: "p".to_owned(),
            id: id.to_owned(),
        }
    }

    fn track_key(id: &str) -> ItemKey {
        ItemKey::Track {
            track: id.to_owned(),
        }
    }

    fn config(played_after_days: u32, max_total_mb: u64) -> AutoDeleteConfig {
        AutoDeleteConfig {
            enabled: true,
            played_after_days,
            max_total_mb,
        }
    }

    /// The titles of the chosen items at [`NOW`], without a loaded item.
    fn chosen(library: &Library, days: u32, mb: u64) -> Vec<String> {
        titles(choose(
            library,
            &config(days, mb),
            time(NOW),
            None,
            &[],
            &[],
        ))
    }

    fn titles(items: Vec<Item>) -> Vec<String> {
        items.iter().map(|item| item.title.to_owned()).collect()
    }

    #[test]
    fn fr_2_file_is_deleted_from_the_exact_age_on() {
        let library = library(&[
            ("older", 1, "2026-12-13T09:59:59Z"),
            ("exact", 1, "2026-12-13T10:00:00Z"),
            ("fraction", 1, "2026-12-13T10:00:00.001Z"),
            ("second", 1, "2026-12-13T10:00:01Z"),
        ]);
        assert_eq!(chosen(&library, 7, 0), ["older", "exact"]);
        assert_eq!(chosen(&library, 8, 0), [""; 0]);
        assert_eq!(chosen(&library, 6, 0).len(), 4);
    }

    #[test]
    fn fr_2_extreme_times_and_ages_do_not_overflow() {
        let mut library = library(&[("first", 1, NOW), ("last", 1, NOW)]);
        let episodes = &mut library.podcasts[0].episodes;
        episodes[0].state.downloaded_at = Some(DateTime::<Utc>::MIN_UTC);
        episodes[0].state.played_at = Some(DateTime::<Utc>::MIN_UTC);
        episodes[1].state.played_at = Some(DateTime::<Utc>::MAX_UTC);
        for days in [1, 3650] {
            assert_eq!(chosen(&library, days, 0), ["first"]);
            let config = config(days, 0);
            let at = |now| titles(choose(&library, &config, now, None, &[], &[]));
            assert_eq!(at(DateTime::<Utc>::MIN_UTC), [""; 0]);
            assert_eq!(at(DateTime::<Utc>::MAX_UTC), ["first"]);
        }
    }

    #[test]
    fn fr_3_oldest_played_files_go_until_the_rest_fits() {
        let library = library(&[
            ("1 day", 5 * MB, "2026-12-19T10:00:00Z"),
            ("3 days", 5 * MB, "2026-12-17T10:00:00Z"),
            ("2 days", 5 * MB, "2026-12-18T10:00:00Z"),
        ]);
        assert_eq!(chosen(&library, 7, 15), [""; 0]);
        assert_eq!(chosen(&library, 7, 14), ["3 days"]);
        assert_eq!(chosen(&library, 7, 10), ["3 days"]);
        assert_eq!(chosen(&library, 7, 9), ["3 days", "2 days"]);
        assert_eq!(chosen(&library, 7, 1), ["3 days", "2 days", "1 day"]);
    }

    #[test]
    fn fr_3_limit_counts_every_byte() {
        let played = "2026-12-19T10:00:00Z";
        let total = |size| chosen(&library(&[("a", size, played)]), 7, 10);
        assert_eq!(total(10 * MB), [""; 0]);
        assert_eq!(total(10 * MB + 1), ["a"]);
    }

    /// Otherwise the size rule would delete files that fit.
    #[test]
    fn fr_3_files_of_the_age_rule_are_gone_before_the_size_rule() {
        let library = library(&[
            ("recent", 5 * MB, "2026-12-19T10:00:00Z"),
            ("old", 6 * MB, "2026-11-01T10:00:00Z"),
            ("never", 5 * MB, ""),
        ]);
        assert_eq!(chosen(&library, 7, 10), ["old"]);
        assert_eq!(chosen(&library, 7, 9), ["old", "recent"]);
    }

    #[test]
    fn fr_3_items_played_at_the_same_time_go_in_the_order_of_the_library() {
        let played = "2026-12-19T10:00:00Z";
        let mut library = library(&[("b", MB, played), ("a", MB, played)]);
        library
            .podcasts
            .push(podcast("0", vec![("c", state("c", MB, played))]));
        library.tracks = ["e", "d"].map(|id| track(id, state(id, MB, played))).into();
        assert_eq!(chosen(&library, 7, 3), ["b", "a"]);
        assert_eq!(chosen(&library, 7, 1), ["b", "a", "c", "e"]);
        assert_eq!(chosen(&library, 1, 0), ["b", "a", "c", "e", "d"]);
    }

    /// `library.json` can hold any size. A sum that stops at the largest number would look as if
    /// the rest fitted after the first deletion.
    #[test]
    fn fr_3_sum_of_huge_sizes_does_not_overflow() {
        let day = |n| format!("2026-12-1{n}T10:00:00Z");
        let library = library(&[
            ("a", u64::MAX, &day(5)),
            ("b", u64::MAX, &day(6)),
            ("c", MB, &day(7)),
        ]);
        assert_eq!(chosen(&library, 7, 10_000_000), ["a", "b"]);
        // 2 * (2^64 - 1) + 1,000,000 bytes.
        let excess = excess(&library, &config(7, 10_000_000), &[]);
        assert_eq!(excess, Some(36_893_488_147_421));
    }

    #[test]
    fn fr_4_file_that_was_never_played_stays() {
        let library = library(&[("a", 9 * MB, ""), ("b", 9 * MB, "2026-01-01T10:00:00Z")]);
        assert_eq!(chosen(&library, 1, 1), ["b"]);
    }

    /// Without a download time, nobody knows whether the user has heard this file.
    #[test]
    fn fr_4_file_that_was_downloaded_after_playing_stays() {
        let played = "2026-11-01T10:00:00Z";
        let mut library = library(&[
            ("before", MB, played),
            ("same", MB, played),
            ("after", MB, played),
            ("unknown", MB, played),
        ]);
        let episodes = &mut library.podcasts[0].episodes;
        episodes[1].state.downloaded_at = Some(time(played));
        episodes[2].state.downloaded_at = Some(time("2026-11-01T10:00:01Z"));
        episodes[3].state.downloaded_at = None;
        assert_eq!(chosen(&library, 7, 0), ["before", "same"]);
        assert_eq!(chosen(&library, 0, 1), ["before", "same"]);
    }

    /// `library.json` can hold anything. The file belongs to an item that was never played too.
    #[test]
    fn fr_4_file_that_a_protected_item_shares_stays() {
        let played = "2026-11-01T10:00:00Z";
        let mut library = library(&[("a", MB, played), ("b", MB, ""), ("c", MB, played)]);
        library.podcasts[0].episodes[1].state.file = Some("a.mp3".to_owned());
        assert_eq!(chosen(&library, 7, 1), ["c"]);
    }

    /// The protected files still count, so that the others go.
    #[test]
    fn fr_4_listed_and_kept_items_stay_and_count() {
        let played = "2026-11-01T10:00:00Z";
        let mut library = library(&[("listed", MB, played), ("free", MB, played)]);
        library.kept_podcasts = vec![podcast("q", vec![("kept", state("kept", MB, played))])];
        // An episode and a track with the same ID are different items.
        library.tracks = ["listed", "free", "song"]
            .map(|id| track(id, state(&format!("t-{id}"), MB, played)))
            .into();
        library.kept_tracks = vec![track("old song", state("t-kept", MB, played))];
        let kept = ItemKey::Episode {
            podcast: "q".to_owned(),
            id: "kept".to_owned(),
        };
        let list = |name: &str, items: &[ItemKey]| List {
            name: name.to_owned(),
            items: items.to_vec(),
        };
        library.lists = vec![
            list("Empty", &[]),
            list("L", &[episode_key("listed"), kept]),
            list("M", &[track_key("song"), track_key("old song")]),
        ];
        let files = |days, mb| -> Vec<String> {
            let items = choose(&library, &config(days, mb), time(NOW), None, &[], &[]);
            let files = items.iter().map(|item| item.state.file.clone());
            files.map(Option::unwrap).collect()
        };
        let all = ["free.mp3", "t-listed.mp3", "t-free.mp3"];
        assert_eq!(files(7, 0), all);
        assert_eq!(files(0, 1), all);
        assert_eq!(files(0, 4), all);
        assert_eq!(files(0, 5), all[..2]);
        assert_eq!(files(0, 7), [""; 0]);
    }

    #[test]
    fn fr_4_loaded_item_stays_and_counts() {
        let played = "2026-11-01T10:00:00Z";
        let mut library = library(&[("a", MB, played), ("b", MB, played)]);
        // Only the ID is the one of the episode.
        library.tracks = vec![track("a", state("t", MB, played))];
        library.tracks[0].title = "t".to_owned();
        for (loaded, expected) in [
            (episode_key("a"), ["b", "t"].as_slice()),
            (episode_key("b"), &["a", "t"]),
            (track_key("a"), &["a", "b"]),
        ] {
            for (days, mb) in [(7, 0), (0, 1)] {
                let config = config(days, mb);
                let items = choose(&library, &config, time(NOW), Some(&loaded), &[], &[]);
                assert_eq!(titles(items), expected, "{loaded:?}");
            }
        }
    }

    /// If they still counted, files would be deleted that fit after the running deletion.
    #[test]
    fn fr_3_files_that_are_being_deleted_count_as_gone() {
        let library = library(&[
            ("a", 6 * MB, "2026-12-18T10:00:00Z"),
            ("b", 5 * MB, "2026-12-19T10:00:00Z"),
        ]);
        let deleting = ["a.mp3".to_owned()];
        let choose = |days, mb| {
            let config = config(days, mb);
            titles(choose(&library, &config, time(NOW), None, &deleting, &[]))
        };
        assert_eq!(choose(7, 10), [""; 0]);
        assert_eq!(choose(7, 4), ["b"]);
        assert_eq!(choose(1, 0), ["b"]);
        assert_eq!(excess(&library, &config(7, 10), &deleting), None);
        assert_eq!(excess(&library, &config(7, 4), &deleting), Some(5));
    }

    /// They are not tried again, but the rest must still fit.
    #[test]
    fn fr_8_files_that_could_not_be_deleted_stay_and_count() {
        let library = library(&[
            ("old", 6 * MB, "2026-11-01T10:00:00Z"),
            ("a", 6 * MB, "2026-12-18T10:00:00Z"),
            ("b", 5 * MB, "2026-12-19T10:00:00Z"),
        ]);
        let choose = |mb, failed: &[&str]| {
            let failed: Vec<String> = failed.iter().map(|id| format!("{id}.mp3")).collect();
            let config = config(7, mb);
            titles(choose(&library, &config, time(NOW), None, &[], &failed))
        };
        assert_eq!(choose(11, &[]), ["old"]);
        assert_eq!(choose(11, &["old"]), ["a"]);
        assert_eq!(choose(11, &["old", "a"]), ["b"]);
        assert_eq!(choose(17, &["old"]), [""; 0]);
        assert_eq!(choose(1, &["old", "a", "b"]), [""; 0]);
    }

    /// FR-9 is only about the age rule. For the size rule, such a file is the last one.
    #[test]
    fn fr_9_played_time_in_the_future_is_not_old() {
        let library = library(&[
            ("future", 5 * MB, "2027-01-01T00:00:00Z"),
            ("yesterday", 5 * MB, "2026-12-19T10:00:00Z"),
        ]);
        assert_eq!(chosen(&library, 1, 0), ["yesterday"]);
        assert_eq!(chosen(&library, 7, 9), ["yesterday"]);
        assert_eq!(chosen(&library, 7, 4), ["yesterday", "future"]);
    }

    #[test]
    fn fr_1_nothing_is_chosen_when_the_rules_are_off() {
        let library = library(&[("a", 9 * MB, "2020-06-01T10:00:00Z")]);
        assert_eq!(chosen(&library, 7, 1), ["a"]);
        assert_eq!(chosen(&library, 0, 0), [""; 0]);
        let off = AutoDeleteConfig {
            enabled: false,
            ..config(7, 1)
        };
        assert_eq!(
            titles(choose(&library, &off, time(NOW), None, &[], &[])),
            [""; 0]
        );
        assert_eq!(excess(&library, &off, &[]), None);
        assert_eq!(excess(&library, &config(7, 0), &[]), None);
    }

    /// The old size and times can still be in `library.json`.
    #[test]
    fn fr_3_item_without_a_file_does_not_count() {
        assert_eq!(chosen(&Library::default(), 7, 1), [""; 0]);
        assert_eq!(excess(&Library::default(), &config(7, 1), &[]), None);

        let mut library = library(&[
            ("gone", 9 * MB, "2026-11-01T10:00:00Z"),
            ("here", 5 * MB, "2026-12-19T10:00:00Z"),
        ]);
        library.podcasts[0].episodes[0].state.file = None;
        assert_eq!(chosen(&library, 7, 5), [""; 0]);
        assert_eq!(excess(&library, &config(7, 5), &[]), None);
        assert_eq!(chosen(&library, 7, 4), ["here"]);
    }

    #[test]
    fn fr_7_excess_is_the_total_rounded_up() {
        for (size, mb, expected) in [
            (10 * MB, 10, None),
            (10 * MB + 1, 10, Some(11)),
            (11 * MB, 10, Some(11)),
            (15_000_003, 10, Some(16)),
            (0, 1, None),
        ] {
            let library = library(&[("a", size, "")]);
            assert_eq!(excess(&library, &config(7, mb), &[]), expected, "{size}");
        }
        let mut library = library(&[("a", MB, "")]);
        library.kept_tracks = vec![track("t", state("t", MB, ""))];
        assert_eq!(excess(&library, &config(0, 1), &[]), Some(2));
    }
}
