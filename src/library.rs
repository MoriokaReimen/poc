//! The library: the subscribed podcasts with their episodes, as `library.json` keeps them.

use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap};
use std::mem;

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

const VERSION: i64 = 1;

/// The part of `library.json` that every version has.
#[derive(Deserialize)]
struct Header {
    version: i64,
}

/// The whole `library.json`.
#[derive(Serialize)]
struct Content<'a> {
    version: i64,
    #[serde(flatten)]
    library: &'a Library,
}

/// Everything that POC keeps between runs. The default is the empty library.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Library {
    /// The subscribed podcasts, in the order they were added.
    pub podcasts: Vec<Podcast>,
    /// Removed podcasts with only those of their episodes that are in a list. None of them has the
    /// URL of a subscribed podcast.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub kept_podcasts: Vec<Podcast>,
    /// The tracks from YouTube, in the order they were added. No two have the same ID.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tracks: Vec<Track>,
    /// Removed tracks that are in a list. None of them is also in `tracks`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub kept_tracks: Vec<Track>,
    /// The lists of the user, in the order they were created.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub lists: Vec<List>,
    /// The volume, mute and speed of the player (volume-control FR-5). In `library.json` as
    /// `"player"`, left out while all three have their defaults; invalid values give the
    /// defaults (FR-6).
    #[serde(
        skip_serializing_if = "PlayerSettings::is_default",
        with = "player_format"
    )]
    pub player: PlayerSettings,
    /// The listening time of each local date in whole seconds (about-tab FR-10). In
    /// `library.json` as `"listening": { "<YYYY-MM-DD>": <seconds> }`, left out while empty.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub listening: BTreeMap<NaiveDate, u64>,
}

/// The settings of the player that are kept between runs. The default is 100 %, not muted, 1.0x.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayerSettings {
    /// In percent, a multiple of 5 from 0 to 100. While muted, the level to go back to.
    pub volume: u8,
    /// Whether the sound is muted.
    pub muted: bool,
    /// In tenths, from 5 (0.5x) to 20 (2.0x), as in `PlaybackCommand::SetSpeed`.
    pub speed: u8,
}

impl Default for PlayerSettings {
    fn default() -> Self {
        Self {
            volume: 100,
            muted: false,
            speed: 10,
        }
    }
}

impl PlayerSettings {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// `"player"` in `library.json`: the speed as a number such as 1.3, and each value checked on its
/// own, so that a wrong one gives its default and never stops the library from loading (FR-6).
pub(crate) mod player_format {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use std::collections::HashMap;

    use serde_json::Value;
    use serde_json::value::RawValue;

    use super::PlayerSettings;

    pub(super) fn serialize<S: Serializer>(
        player: &PlayerSettings,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        // A struct, not `json!`, to keep the order of the keys of the spec.
        #[derive(Serialize)]
        struct Saved {
            volume: u8,
            muted: bool,
            speed: f64,
        }
        let speed = f64::from(player.speed) / 10.0;
        let (volume, muted) = (player.volume, player.muted);
        Saved {
            volume,
            muted,
            speed,
        }
        .serialize(serializer)
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<PlayerSettings, D::Error> {
        // Raw first: serde_json only skips over it, so even a number such as 1e400, which does not
        // fit in an f64, cannot stop the library from loading. It just gives its default.
        let raw = Box::<RawValue>::deserialize(deserializer)?;
        let entries: HashMap<String, Box<RawValue>> =
            serde_json::from_str(raw.get()).unwrap_or_default();
        let value = |key: &str| {
            let raw = entries.get(key);
            raw.and_then(|raw| serde_json::from_str::<Value>(raw.get()).ok())
                .unwrap_or_default()
        };
        let default = PlayerSettings::default();
        Ok(PlayerSettings {
            volume: volume(&value("volume")).unwrap_or(default.volume),
            muted: value("muted").as_bool().unwrap_or(default.muted),
            speed: speed(&value("speed")).unwrap_or(default.speed),
        })
    }

    /// A volume in percent, if `value` is a multiple of 5 from 0 to 100.
    pub(crate) fn volume(value: &Value) -> Option<u8> {
        let volume = value.as_u64().filter(|v| *v <= 100 && v % 5 == 0)?;
        u8::try_from(volume).ok()
    }

    /// A speed in tenths, if `value` is a multiple of 0.1 from 0.5 to 2.0.
    pub(crate) fn speed(value: &Value) -> Option<u8> {
        let tenths = value.as_f64()? * 10.0;
        // Tenths such as 1.3 are not exact in binary, so allow for a tiny error.
        let exact = (tenths - tenths.round()).abs() < 1e-6 && (5.0..=20.0).contains(&tenths);
        exact.then(|| tenths.round() as u8)
    }
}

/// A list of the user.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct List {
    /// The name that the user gave it. No two lists of a library have the same.
    pub name: String,
    /// The items in playing order. Each one is in the library, and in the list only once.
    pub items: Vec<ItemKey>,
}

/// A subscribed feed.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Podcast {
    /// The URL of the feed, as the user entered it. No two podcasts of a library have the same.
    pub url: String,
    /// The title from the feed, or the URL when the feed has none. It may hold control characters.
    pub title: String,
    /// The episodes, newest first; those without a date come last, in feed order.
    pub episodes: Vec<Episode>,
}

/// An entry of a feed that has an audio file.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Episode {
    /// The ID of the entry, or the audio URL when it has none.
    pub id: String,
    /// The title of the entry, or the audio URL when it has none. It may hold control characters.
    pub title: String,
    /// When the episode was published, if the feed says so.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub published: Option<DateTime<Utc>>,
    /// The URL of the audio file.
    pub audio_url: String,
    /// What POC knows about the audio file of the episode.
    #[serde(flatten)]
    pub state: ItemState,
}

/// A track from YouTube.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Track {
    /// The ID of the video.
    pub id: String,
    /// The title from YouTube. It may hold control characters.
    pub title: String,
    /// What POC knows about the audio file of the track.
    #[serde(flatten)]
    pub state: ItemState,
}

/// What POC keeps about an item that can be downloaded. Its keys are part of the item in
/// `library.json`; a key without a value is left out.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct ItemState {
    /// The name of the finished file in the media directory, or `None` when it is not downloaded.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// The size of the file in bytes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    /// When the download finished.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub downloaded_at: Option<DateTime<Utc>>,
    /// Where to go on playing, in seconds. It is 0 at the start and after playing to the end.
    #[serde(skip_serializing_if = "is_zero")]
    pub position: u64,
    /// When the item was last played to its end.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub played_at: Option<DateTime<Utc>>,
    /// Whether a check for updates found the item, and the user has not seen or played it since.
    #[serde(skip_serializing_if = "is_false")]
    pub new: bool,
}

fn is_zero(number: &u64) -> bool {
    *number == 0
}

fn is_false(value: &bool) -> bool {
    !value
}

impl ItemState {
    /// Makes the item one that is not downloaded.
    pub(crate) fn forget_file(&mut self) {
        self.file = None;
        self.size = None;
        self.downloaded_at = None;
    }
}

/// Names an item of the library that can be downloaded.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(untagged)]
pub enum ItemKey {
    /// An episode of a subscribed podcast, or of a removed one when it is in a list.
    Episode {
        /// The URL of the podcast.
        podcast: String,
        /// The ID of the episode, which is unique only in its podcast.
        id: String,
    },
    /// A track from YouTube, also a removed one when it is in a list.
    Track {
        /// The ID of the video.
        track: String,
    },
}

/// An item of the library, with what downloads need to know about it.
pub(crate) struct Item<'a> {
    pub(crate) key: ItemKey,
    /// It may hold control characters.
    pub(crate) title: &'a str,
    /// The URL of the audio file, or the ID of the track.
    pub(crate) url: &'a str,
    pub(crate) state: &'a ItemState,
}

impl Podcast {
    /// Returns `episode`, which must be one of this podcast, as an item.
    pub(crate) fn item<'a>(&self, episode: &'a Episode) -> Item<'a> {
        Item {
            key: ItemKey::Episode {
                podcast: self.url.clone(),
                id: episode.id.clone(),
            },
            title: &episode.title,
            url: &episode.audio_url,
            state: &episode.state,
        }
    }
}

impl Track {
    /// Returns the track as an item.
    pub(crate) fn item(&self) -> Item<'_> {
        Item {
            key: ItemKey::Track {
                track: self.id.clone(),
            },
            title: &self.title,
            url: &self.id,
            state: &self.state,
        }
    }
}

impl Library {
    /// Adds `seconds` to the listening time of `date`. The sum stops at [`u64::MAX`].
    pub(crate) fn add_listening(&mut self, date: NaiveDate, seconds: u64) {
        let total = self.listening.entry(date).or_default();
        *total = total.saturating_add(seconds);
    }

    /// Removes the listening times of the days that are more than 30 days before `today`
    /// (about-tab FR-11).
    pub(crate) fn prune_listening(&mut self, today: NaiveDate) {
        self.listening
            .retain(|date, _| today.signed_duration_since(*date).num_days() <= 30);
    }

    /// The item that `key` names, or `None` when it is no longer in the library.
    pub(crate) fn item(&self, key: &ItemKey) -> Option<Item<'_>> {
        let (podcast, id) = match key {
            ItemKey::Episode { podcast, id } => (podcast, id),
            ItemKey::Track { track } => {
                let mut tracks = self.tracks.iter().chain(&self.kept_tracks);
                return tracks.find(|t| t.id == *track).map(Track::item);
            }
        };
        let mut podcasts = self.podcasts.iter().chain(&self.kept_podcasts);
        let podcast = podcasts.find(|p| p.url == *podcast)?;
        let episode = podcast.episodes.iter().find(|e| e.id == *id)?;
        Some(podcast.item(episode))
    }

    /// The state of the item that `key` names, see [`Library::item`].
    pub(crate) fn state_mut(&mut self, key: &ItemKey) -> Option<&mut ItemState> {
        let (podcast, id) = match key {
            ItemKey::Episode { podcast, id } => (podcast, id),
            ItemKey::Track { track } => {
                let mut tracks = self.tracks.iter_mut().chain(&mut self.kept_tracks);
                return tracks.find(|t| t.id == *track).map(|t| &mut t.state);
            }
        };
        let mut podcasts = self.podcasts.iter_mut().chain(&mut self.kept_podcasts);
        let podcast = podcasts.find(|p| p.url == *podcast)?;
        let episode = podcast.episodes.iter_mut().find(|e| e.id == *id)?;
        Some(&mut episode.state)
    }

    /// The states of all items.
    pub(crate) fn states_mut(&mut self) -> impl Iterator<Item = &mut ItemState> {
        let podcasts = self.podcasts.iter_mut().chain(&mut self.kept_podcasts);
        let episodes = podcasts.flat_map(|p| &mut p.episodes);
        let tracks = self.tracks.iter_mut().chain(&mut self.kept_tracks);
        let tracks = tracks.map(|track| &mut track.state);
        episodes.map(|episode| &mut episode.state).chain(tracks)
    }

    /// The items that have a file, in the order of the library: podcasts, kept podcasts, tracks,
    /// kept tracks.
    pub(crate) fn with_files(&self) -> impl Iterator<Item = Item<'_>> {
        let podcasts = self.podcasts.iter().chain(&self.kept_podcasts);
        let episodes = podcasts.flat_map(|podcast| {
            let episodes = podcast.episodes.iter();
            let downloaded = episodes.filter(|episode| episode.state.file.is_some());
            downloaded.map(|episode| podcast.item(episode))
        });
        let tracks = self.tracks.iter().chain(&self.kept_tracks);
        let tracks = tracks.filter(|track| track.state.file.is_some());
        episodes.chain(tracks.map(Track::item))
    }

    /// The downloaded items, the newest download first.
    pub(crate) fn downloaded(&self) -> Vec<Item<'_>> {
        let mut items: Vec<Item> = self.with_files().collect();
        items.sort_by_key(|item| Reverse(item.state.downloaded_at));
        items
    }

    /// Whether a list holds the item that `key` names.
    pub(crate) fn is_listed(&self, key: &ItemKey) -> bool {
        self.lists.iter().any(|list| list.items.contains(key))
    }

    /// Adds `podcast`, whose URL must be new, at the end of the podcasts.
    ///
    /// Episodes that were kept from this podcast become its episodes again with their state, also
    /// when the feed no longer has them. The order stays the one of [`Podcast::episodes`].
    pub(crate) fn add_podcast(&mut self, mut podcast: Podcast) {
        let index = self.kept_podcasts.iter().position(|p| p.url == podcast.url);
        let kept = index.map(|index| self.kept_podcasts.remove(index));
        let known = kept.map_or_else(Vec::new, |podcast| podcast.episodes);
        merge_episodes(&mut podcast.episodes, known);
        self.podcasts.push(podcast);
    }

    /// Updates the subscribed podcast with the URL of `feed`, which a check has just loaded.
    ///
    /// Episodes with a new ID are added and marked as new. Known ones get the title, the date and
    /// the audio URL of the feed, and keep their state. Those that the feed no longer has stay. The
    /// order is the one of [`Podcast::episodes`]. The title is updated too, unless the feed has
    /// none, so that its title is empty or its URL.
    ///
    /// Returns the number of added episodes, or `None` when nothing has changed, also because no
    /// such podcast is subscribed. Kept podcasts are never changed.
    pub(crate) fn merge_feed(&mut self, feed: Podcast) -> Option<usize> {
        let mut podcasts = self.podcasts.iter_mut();
        let podcast = podcasts.find(|podcast| podcast.url == feed.url)?;
        let has_title = !feed.title.is_empty() && feed.title != feed.url;
        let title = if has_title {
            &feed.title
        } else {
            &podcast.title
        };
        let title = title.clone();
        let mut episodes = feed.episodes;
        for episode in &mut episodes {
            episode.state.new = true;
        }
        let added = merge_episodes(&mut episodes, podcast.episodes.clone());
        if title == podcast.title && episodes == podcast.episodes {
            return None;
        }
        podcast.title = title;
        podcast.episodes = episodes;
        Some(added)
    }

    /// Splits `podcast` into one with its episodes that are in a list, and one with the others.
    fn split(&self, mut podcast: Podcast) -> (Podcast, Podcast) {
        let episodes = mem::take(&mut podcast.episodes).into_iter();
        let (listed, others) = episodes.partition(|e| self.is_listed(&podcast.item(e).key));
        let listed = Podcast {
            episodes: listed,
            ..podcast.clone()
        };
        podcast.episodes = others;
        (listed, podcast)
    }

    /// Removes the podcast at `index`, but keeps its episodes that are in a list.
    ///
    /// Returns the podcast with the other episodes, which are no longer in the library, or `None`
    /// when there is no such podcast.
    pub(crate) fn remove_podcast(&mut self, index: usize) -> Option<Podcast> {
        if index >= self.podcasts.len() {
            return None;
        }
        let podcast = self.podcasts.remove(index);
        let (listed, others) = self.split(podcast);
        if !listed.episodes.is_empty() {
            self.kept_podcasts.push(listed);
        }
        Some(others)
    }

    /// Removes the kept episodes that are no longer in any list, and returns them under their
    /// podcasts. The caller must discard their files.
    pub(crate) fn remove_unlisted(&mut self) -> Vec<Podcast> {
        let kept = mem::take(&mut self.kept_podcasts).into_iter();
        let (mut listed, mut others): (Vec<_>, Vec<_>) = kept.map(|p| self.split(p)).unzip();
        listed.retain(|podcast| !podcast.episodes.is_empty());
        others.retain(|podcast| !podcast.episodes.is_empty());
        self.kept_podcasts = listed;
        others
    }

    /// Adds those of `tracks` that are new at the end of the tracks, and returns their keys in order.
    ///
    /// A track that was kept becomes one of the tracks again: it counts as new, and gets the new
    /// title but keeps its state.
    pub(crate) fn add_tracks(&mut self, tracks: Vec<Track>) -> Vec<ItemKey> {
        let mut added = Vec::new();
        for mut track in tracks {
            if self.tracks.iter().any(|known| known.id == track.id) {
                continue;
            }
            let kept = self.kept_tracks.iter().position(|kept| kept.id == track.id);
            if let Some(index) = kept {
                track.state = self.kept_tracks.remove(index).state;
            }
            added.push(track.item().key);
            self.tracks.push(track);
        }
        added
    }

    /// Removes the track at `index`, but keeps it for the lists if one of them holds it.
    ///
    /// Returns the track when it is no longer in the library, so that the caller must discard its
    /// file. Returns `None` when it is kept or there is no such track.
    pub(crate) fn remove_track(&mut self, index: usize) -> Option<Track> {
        if index >= self.tracks.len() {
            return None;
        }
        let track = self.tracks.remove(index);
        if self.is_listed(&track.item().key) {
            self.kept_tracks.push(track);
            return None;
        }
        Some(track)
    }

    /// Removes the kept tracks that are no longer in any list, and returns them. The caller must
    /// discard their files.
    pub(crate) fn remove_unlisted_tracks(&mut self) -> Vec<Track> {
        let kept = mem::take(&mut self.kept_tracks).into_iter();
        let (listed, others) = kept.partition(|track| self.is_listed(&track.item().key));
        self.kept_tracks = listed;
        others
    }

    /// Reads a library from `text`, the content of `library.json`.
    ///
    /// Unknown keys are ignored, and missing optional keys get their defaults. Items of a list that
    /// are not in the library or that the list already has are left out.
    ///
    /// # Errors
    /// Returns the reason in English: `unsupported version <n>` when `version` is not 1, whatever
    /// the rest looks like, and otherwise the message of the JSON parser.
    pub fn parse(text: &str) -> Result<Self, String> {
        // First, because a later version may use other types for the same keys.
        let header: Header = serde_json::from_str(text).map_err(|error| error.to_string())?;
        if header.version != VERSION {
            return Err(format!("unsupported version {}", header.version));
        }
        let mut library: Self = serde_json::from_str(text).map_err(|error| error.to_string())?;
        let mut lists = mem::take(&mut library.lists);
        for list in &mut lists {
            for item in mem::take(&mut list.items) {
                if library.item(&item).is_some() && !list.items.contains(&item) {
                    list.items.push(item);
                }
            }
        }
        library.lists = lists;
        Ok(library)
    }

    /// Returns the content of `library.json` for this library, with `version` 1.
    ///
    /// An episode without a date has no key `published`.
    #[expect(clippy::missing_panics_doc, reason = "it never panics, see below")]
    pub fn to_json(&self) -> String {
        let content = Content {
            version: VERSION,
            library: self,
        };
        // Only maps with keys that are not strings and failing `Serialize` impls give an error.
        serde_json::to_string_pretty(&content).expect("the library has only string keys")
    }
}

/// Adds the `known` episodes to `episodes`, which come from the feed, in the order of
/// [`Podcast::episodes`]. Of an episode in both, only the state of the known one is kept.
///
/// Returns how many of `episodes` were not known.
fn merge_episodes(episodes: &mut Vec<Episode>, known: Vec<Episode>) -> usize {
    let ids = episodes.iter().map(|episode| episode.id.clone());
    let mut unknown: HashMap<String, usize> = ids.zip(0..).collect();
    for old in known {
        match unknown.remove(&old.id) {
            Some(index) => episodes[index].state = old.state,
            None => episodes.push(old),
        }
    }
    // The sort keeps the feed order of equal dates, and `None` is the smallest.
    episodes.sort_by_key(|episode| Reverse(episode.published));
    unknown.len()
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    /// The example of the spec.
    fn example() -> Value {
        json!({
            "version": 1,
            "podcasts": [{
                "url": "https://example.com/feed.xml",
                "title": "Example Show",
                "episodes": [{
                    "id": "ep-2",
                    "title": "Second",
                    "published": "2026-12-02T08:00:00Z",
                    "audio_url": "https://example.com/2.mp3"
                }]
            }]
        })
    }

    fn library() -> Library {
        Library {
            podcasts: vec![Podcast {
                url: "https://example.com/feed.xml".to_owned(),
                title: "Example Show".to_owned(),
                episodes: vec![Episode {
                    id: "ep-2".to_owned(),
                    title: "Second".to_owned(),
                    published: Some("2026-12-02T08:00:00Z".parse().unwrap()),
                    audio_url: "https://example.com/2.mp3".to_owned(),
                    state: ItemState::default(),
                }],
            }],
            ..Library::default()
        }
    }

    fn date(text: &str) -> NaiveDate {
        text.parse().unwrap()
    }

    fn listening(days: &[(&str, u64)]) -> BTreeMap<NaiveDate, u64> {
        days.iter()
            .map(|&(day, seconds)| (date(day), seconds))
            .collect()
    }

    #[test]
    fn about_tab_file_format_has_the_listening_times() {
        let mut library = library();
        library.listening = listening(&[("2026-12-19", 2400), ("2026-12-08", 525)]);
        let mut expected = example();
        expected["listening"] = json!({ "2026-12-08": 525, "2026-12-19": 2400 });

        let text = library.to_json();

        assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), expected);
        assert_eq!(Library::parse(&text), Ok(library));
    }

    #[test]
    fn about_tab_file_format_leaves_out_empty_listening_times() {
        let json: Value = serde_json::from_str(&library().to_json()).unwrap();
        assert_eq!(json.get("listening"), None);
        // A file without the key has no listening times.
        let parsed = Library::parse(&example().to_string()).unwrap();
        assert!(parsed.listening.is_empty());
    }

    #[test]
    fn about_tab_fr_10_listening_times_add_up_and_saturate() {
        let mut library = Library::default();
        library.add_listening(date("2026-12-20"), 30);
        library.add_listening(date("2026-12-20"), 90);
        library.add_listening(date("2026-12-19"), 5);
        assert_eq!(
            library.listening,
            listening(&[("2026-12-19", 5), ("2026-12-20", 120)])
        );

        library.add_listening(date("2026-12-20"), u64::MAX);
        assert_eq!(library.listening[&date("2026-12-20")], u64::MAX);
    }

    #[test]
    fn about_tab_ac_10_days_more_than_30_days_ago_are_removed() {
        let mut library = Library {
            listening: listening(&[
                ("2026-11-19", 1),
                ("2026-11-20", 2),
                ("2026-12-20", 3),
                ("2026-12-21", 4),
            ]),
            ..Library::default()
        };
        library.prune_listening(date("2026-12-20"));
        let expected = listening(&[("2026-11-20", 2), ("2026-12-20", 3), ("2026-12-21", 4)]);
        assert_eq!(library.listening, expected);
    }

    #[test]
    fn about_tab_fr_11_pruning_counts_days_across_a_year() {
        let mut library = Library {
            listening: listening(&[("2026-12-01", 1), ("2026-12-02", 2)]),
            ..Library::default()
        };
        library.prune_listening(date("2027-01-01"));
        assert_eq!(library.listening, listening(&[("2026-12-02", 2)]));

        let mut empty = Library::default();
        empty.prune_listening(date("2026-12-20"));
        assert!(empty.listening.is_empty());
    }

    #[test]
    fn fr_15_library_is_read_with_any_line_ending() {
        let text = serde_json::to_string_pretty(&example()).unwrap();
        assert_eq!(Library::parse(&text), Ok(library()));
        assert_eq!(Library::parse(&format!("{text}\n")), Ok(library()));
        let text = text.replace('\n', "\r\n");
        assert_eq!(Library::parse(&text), Ok(library()));
    }

    #[test]
    fn fr_14_library_is_written_in_the_format_of_the_spec() {
        let json: Value = serde_json::from_str(&library().to_json()).unwrap();
        assert_eq!(json, example());
    }

    #[test]
    fn fr_14_episode_without_a_date_has_no_published_key() {
        let mut library = library();
        library.podcasts[0].episodes[0].published = None;
        let mut expected = example();
        let episode = &mut expected["podcasts"][0]["episodes"][0];
        episode.as_object_mut().unwrap().remove("published");

        let text = library.to_json();

        assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), expected);
        assert_eq!(Library::parse(&text), Ok(library));
    }

    #[test]
    fn episode_download_file_format_is_the_one_of_the_spec() {
        let mut library = library();
        library.podcasts[0].episodes[0].state = ItemState {
            file: Some("1.mp3".to_owned()),
            size: Some(1_200_000),
            downloaded_at: Some("2026-12-20T10:00:00Z".parse().unwrap()),
            ..ItemState::default()
        };
        let mut expected = example();
        let episode = &mut expected["podcasts"][0]["episodes"][0];
        episode["file"] = json!("1.mp3");
        episode["size"] = json!(1_200_000);
        episode["downloaded_at"] = json!("2026-12-20T10:00:00Z");

        let text = library.to_json();

        assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), expected);
        assert_eq!(Library::parse(&text), Ok(library));
    }

    #[test]
    fn audio_playback_file_format_is_the_one_of_the_spec() {
        let mut library = library();
        let state = &mut library.podcasts[0].episodes[0].state;
        state.position = 754;
        state.played_at = Some("2026-12-20T10:00:00Z".parse().unwrap());
        let mut expected = example();
        let episode = &mut expected["podcasts"][0]["episodes"][0];
        episode["position"] = json!(754);
        episode["played_at"] = json!("2026-12-20T10:00:00Z");

        let text = library.to_json();

        assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), expected);
        assert_eq!(Library::parse(&text), Ok(library));
    }

    /// `auto-delete` needs the played time of a deleted file.
    #[test]
    fn audio_playback_fr_11_position_and_played_time_stay_without_a_file() {
        let mut state = ItemState {
            file: Some("1.mp3".to_owned()),
            position: 5,
            played_at: Some("2026-12-20T10:00:00Z".parse().unwrap()),
            ..ItemState::default()
        };
        let expected = ItemState {
            file: None,
            ..state.clone()
        };
        state.forget_file();
        assert_eq!(state, expected);
    }

    #[test]
    fn fr_14_control_characters_survive_a_round_trip() {
        let mut library = library();
        library.podcasts[0].title = "a\u{1b}\n\"日本語\\".to_owned();
        assert_eq!(Library::parse(&library.to_json()), Ok(library));
    }

    #[test]
    fn fr_15_unknown_keys_are_ignored_and_podcasts_are_optional() {
        let text = r#"{"version": 1, "later": {"a": [1]}}"#;
        assert_eq!(Library::parse(text), Ok(Library::default()));

        let mut value = example();
        value["podcasts"][0]["later"] = json!(1);
        value["podcasts"][0]["episodes"][0]["later"] = json!("x");
        assert_eq!(Library::parse(&value.to_string()), Ok(library()));
    }

    #[test]
    fn fr_16_other_versions_are_not_supported() {
        for (text, version) in [
            (r#"{"version": 2}"#, 2),
            (r#"{"version": 0, "podcasts": []}"#, 0),
            // A later version may use another format for the same key.
            (r#"{"podcasts": 5, "version": 3}"#, 3),
        ] {
            let reason = format!("unsupported version {version}");
            assert_eq!(Library::parse(text), Err(reason), "{text}");
        }
    }

    #[test]
    fn fr_16_text_that_is_not_a_library_is_an_error() {
        for text in [
            "",
            " \r\n\t",
            "{",
            "[]",
            "{}",
            r#"{"version": "1"}"#,
            r#"{"version": 1, "podcasts": [{"title": "no URL"}]}"#,
        ] {
            // The messages belong to the parser.
            assert_ne!(Library::parse(text).unwrap_err(), "", "{text:?}");
        }
    }

    /// The podcast `https://<name>.example` with these episodes, each with the file `<name>-<id>`.
    fn podcast(name: &str, ids: &[&str]) -> Podcast {
        let episodes = ids.iter().zip((1..=28).rev()).map(|(id, day)| Episode {
            id: (*id).to_owned(),
            title: (*id).to_owned(),
            published: Some(format!("2026-12-{day:02}T08:00:00Z").parse().unwrap()),
            audio_url: format!("https://{name}.example/{id}.mp3"),
            state: ItemState {
                file: Some(format!("{name}-{id}")),
                position: 5,
                ..ItemState::default()
            },
        });
        Podcast {
            url: format!("https://{name}.example"),
            title: name.to_owned(),
            episodes: episodes.collect(),
        }
    }

    fn key(podcast: &str, id: &str) -> ItemKey {
        ItemKey::Episode {
            podcast: format!("https://{podcast}.example"),
            id: id.to_owned(),
        }
    }

    fn list(name: &str, items: &[ItemKey]) -> List {
        List {
            name: name.to_owned(),
            items: items.to_vec(),
        }
    }

    /// The podcast with only the episodes `ids`.
    fn only(mut podcast: Podcast, ids: &[&str]) -> Podcast {
        podcast.episodes.retain(|e| ids.contains(&e.id.as_str()));
        podcast
    }

    /// The podcast as its feed gives it, without any state.
    fn fresh(mut podcast: Podcast) -> Podcast {
        for episode in &mut podcast.episodes {
            episode.state = ItemState::default();
        }
        podcast
    }

    /// The podcasts `a` (`1` to `3`) and `b` (`1`), and two lists.
    fn with_lists() -> Library {
        Library {
            podcasts: vec![podcast("a", &["1", "2", "3"]), podcast("b", &["1"])],
            lists: vec![
                list("L", &[key("a", "3"), key("a", "1")]),
                list("M", &[key("a", "1")]),
            ],
            ..Library::default()
        }
    }

    /// The library of [`with_lists`] after removing `a`.
    fn with_kept() -> Library {
        Library {
            podcasts: vec![podcast("b", &["1"])],
            kept_podcasts: vec![only(podcast("a", &["1", "2", "3"]), &["1", "3"])],
            ..with_lists()
        }
    }

    #[test]
    fn my_list_file_format_has_the_lists_and_survives_a_round_trip() {
        let library = with_kept();
        let text = library.to_json();
        let json: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(json["lists"][0]["name"], "L");
        assert_eq!(json["lists"][0]["items"].as_array().unwrap().len(), 2);
        assert_eq!(Library::parse(&text), Ok(library));
    }

    #[test]
    fn my_list_references_to_nothing_are_dropped_when_loading() {
        let expected = with_kept();
        let mut broken = with_kept();
        broken.lists[0].items.insert(1, key("a", "2"));
        broken.lists[0].items.push(key("none", "1"));
        broken.lists[1].items.insert(0, key("b", "3"));
        assert_eq!(Library::parse(&broken.to_json()), Ok(expected));

        broken.lists = vec![list("Empty", &[key("none", "1")])];
        let lists = Library::parse(&broken.to_json()).unwrap().lists;
        assert_eq!(lists, [list("Empty", &[])]);
    }

    /// Episode IDs are unique only in their podcast.
    #[test]
    fn my_list_fr_8_item_is_listed_when_any_list_holds_it() {
        let library = with_lists();
        assert!(library.is_listed(&key("a", "1")));
        assert!(library.is_listed(&key("a", "3")));
        assert!(!library.is_listed(&key("a", "2")));
        assert!(!library.is_listed(&key("b", "1")));
        assert!(!Library::default().is_listed(&key("a", "1")));
    }

    #[test]
    fn my_list_fr_17_removed_podcast_keeps_its_listed_episodes() {
        let mut library = with_lists();
        let removed = library.remove_podcast(0);
        assert_eq!(removed, Some(only(podcast("a", &["1", "2", "3"]), &["2"])));
        assert_eq!(library, with_kept());
    }

    #[test]
    fn my_list_fr_17_podcast_without_listed_episodes_leaves_nothing() {
        let mut library = with_lists();
        assert_eq!(library.remove_podcast(1), Some(podcast("b", &["1"])));
        assert_eq!(library.kept_podcasts, []);
        assert_eq!(library.remove_podcast(1), None);
        assert_eq!(library.podcasts.len(), 1);
    }

    #[test]
    fn my_list_fr_17_kept_episodes_are_items_of_the_library() {
        let mut library = with_kept();
        let item = library.item(&key("a", "3")).expect("it is kept");
        assert_eq!(
            (item.key.clone(), item.title, item.url),
            (key("a", "3"), "3", "https://a.example/3.mp3")
        );
        assert!(library.item(&key("a", "2")).is_none());
        let files: Vec<_> = library.downloaded().iter().map(|i| i.key.clone()).collect();
        assert_eq!(files.len(), 3);
        assert!(files.contains(&key("a", "1")), "{files:?}");
        assert_eq!(library.states_mut().count(), 3);
        library.state_mut(&key("a", "3")).unwrap().position = 9;
        assert_eq!(library.item(&key("a", "3")).unwrap().state.position, 9);
    }

    #[test]
    fn my_list_fr_18_kept_episode_goes_with_its_last_list() {
        let mut library = with_kept();
        assert_eq!(library.remove_unlisted(), []);
        assert_eq!(library, with_kept());

        // `1` is still in `M`.
        library.lists.remove(0);
        let all = podcast("a", &["1", "2", "3"]);
        assert_eq!(library.remove_unlisted(), [only(all.clone(), &["3"])]);
        assert_eq!(library.kept_podcasts, [only(all.clone(), &["1"])]);

        library.lists.clear();
        assert_eq!(library.remove_unlisted(), [only(all, &["1"])]);
        assert_eq!(library.kept_podcasts, []);
        assert_eq!(library.podcasts, [podcast("b", &["1"])]);
    }

    #[test]
    fn my_list_fr_20_kept_episodes_return_to_their_podcast() {
        let mut library = with_kept();
        library.add_podcast(fresh(podcast("a", &["1", "2", "3"])));
        let mut expected = with_lists();
        expected.podcasts.reverse();
        expected.podcasts[1].episodes[1].state = ItemState::default();
        assert_eq!(library, expected);
    }

    #[test]
    fn my_list_fr_20_kept_episode_that_the_feed_lost_takes_its_place_by_date() {
        for (lost, left) in [("1", ["2", "3"]), ("3", ["1", "2"])] {
            let mut library = with_kept();
            let feed = fresh(podcast("a", &["1", "2", "3"]));
            library.add_podcast(only(feed, &left));
            let episodes = &library.podcasts[1].episodes;
            let ids: Vec<&str> = episodes.iter().map(|e| e.id.as_str()).collect();
            assert_eq!(ids, ["1", "2", "3"], "without {lost}");
            let state = library.item(&key("a", lost)).unwrap().state;
            assert_eq!(state.file, Some(format!("a-{lost}")));
            assert_eq!(library.kept_podcasts, []);
        }
    }

    #[test]
    fn my_list_fr_20_other_kept_podcasts_stay() {
        let mut library = with_kept();
        library.add_podcast(fresh(podcast("c", &["1"])));
        assert_eq!(library.kept_podcasts, with_kept().kept_podcasts);
        assert_eq!(library.podcasts[1], fresh(podcast("c", &["1"])));
    }

    /// `feed-update-check`: an episode that is not new has no key.
    #[test]
    fn feed_update_check_file_format_is_the_one_of_the_spec() {
        let mut library = library();
        assert_eq!(library.to_json().matches("\"new\"").count(), 0);
        library.podcasts[0].episodes[0].state.new = true;
        let mut expected = example();
        expected["podcasts"][0]["episodes"][0]["new"] = json!(true);

        let text = library.to_json();

        assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), expected);
        assert_eq!(Library::parse(&text), Ok(library));
    }

    /// The titles of the episodes of the first podcast, each with whether it is new.
    fn marks(library: &Library) -> Vec<(&str, bool)> {
        let episodes = library.podcasts[0].episodes.iter();
        episodes.map(|e| (e.title.as_str(), e.state.new)).collect()
    }

    #[test]
    fn feed_update_check_fr_4_unknown_episodes_are_added_by_date_and_marked() {
        let mut library = Library {
            podcasts: vec![only(podcast("a", &["1", "2", "3"]), &["2"])],
            ..Library::default()
        };
        let feed = fresh(podcast("a", &["1", "2", "3"]));
        assert_eq!(library.merge_feed(feed), Some(2));
        assert_eq!(marks(&library), [("1", true), ("2", false), ("3", true)]);
        let state = &library.podcasts[0].episodes[1].state;
        assert_eq!(state.file.as_deref(), Some("a-2"));
    }

    #[test]
    fn feed_update_check_fr_4_episodes_without_a_date_come_last_in_feed_order() {
        let undated = |mut podcast: Podcast| {
            for episode in &mut podcast.episodes[1..] {
                episode.published = None;
            }
            podcast
        };
        let mut library = Library {
            podcasts: vec![undated(podcast("a", &["1", "3"]))],
            ..Library::default()
        };
        let feed = fresh(undated(podcast("a", &["1", "2", "3"])));
        assert_eq!(library.merge_feed(feed), Some(1));
        assert_eq!(marks(&library), [("1", false), ("2", true), ("3", false)]);
    }

    /// The file, the position, the played time and the mark stay.
    #[test]
    fn feed_update_check_fr_5_known_episode_is_updated_and_keeps_its_state() {
        let mut library = with_lists();
        let state = &mut library.podcasts[0].episodes[0].state;
        state.new = true;
        state.played_at = Some("2026-12-20T10:00:00Z".parse().unwrap());
        let mut expected = library.clone();
        let episodes = &mut expected.podcasts[0].episodes;
        episodes[0].title = "fixed".to_owned();
        episodes[0].audio_url = "https://a.example/new.mp3".to_owned();
        episodes[0].published = Some("2026-11-01T08:00:00Z".parse().unwrap());
        let feed = fresh(expected.podcasts[0].clone());
        // It is now the oldest one.
        expected.podcasts[0].episodes.rotate_left(1);

        assert_eq!(library.merge_feed(feed), Some(0));
        assert_eq!(library, expected);
    }

    #[test]
    fn feed_update_check_fr_6_episodes_that_the_feed_lost_stay() {
        let mut library = with_lists();
        let feed = only(fresh(podcast("a", &["1", "2", "3"])), &["2"]);
        assert_eq!(library.merge_feed(feed), None);
        assert_eq!(library, with_lists());
    }

    #[test]
    fn feed_update_check_fr_6_title_is_updated_unless_the_feed_has_none() {
        let mut library = with_lists();
        // `parse_feed` gives a feed without a title its URL.
        for title in ["", "https://a.example"] {
            let mut feed = fresh(podcast("a", &["1", "2", "3"]));
            feed.title = title.to_owned();
            assert_eq!(library.merge_feed(feed), None, "{title:?}");
            assert_eq!(library, with_lists(), "{title:?}");
        }
        let mut feed = fresh(podcast("a", &["1", "2", "3"]));
        feed.title = "New title".to_owned();
        assert_eq!(library.merge_feed(feed), Some(0));
        assert_eq!(library.podcasts[0].title, "New title");
    }

    /// Only subscribed podcasts are checked, so one that was removed is not added again.
    #[test]
    fn feed_update_check_fr_13_feed_of_a_removed_podcast_changes_nothing() {
        let mut library = with_kept();
        let feed = fresh(podcast("a", &["0", "1", "2", "3"]));
        assert_eq!(library.merge_feed(feed), None);
        assert_eq!(library, with_kept());
    }

    /// Such a list would repeat the item for ever.
    #[test]
    fn my_list_fr_8_second_reference_to_an_item_is_dropped_when_loading() {
        let mut broken = with_lists();
        broken.lists[0].items.insert(1, key("a", "3"));
        broken.lists[0].items.push(key("a", "1"));
        broken.lists[0].items.push(key("a", "3"));
        // `1` is also in the other list, and stays in both.
        assert_eq!(Library::parse(&broken.to_json()), Ok(with_lists()));
    }

    fn track(id: &str) -> Track {
        Track {
            id: id.to_owned(),
            title: format!("Song {id}"),
            state: ItemState::default(),
        }
    }

    /// The track with the file `t-<id>` and a position.
    fn with_state(mut track: Track) -> Track {
        track.state = ItemState {
            file: Some(format!("t-{}", track.id)),
            position: 5,
            ..ItemState::default()
        };
        track
    }

    fn track_key(id: &str) -> ItemKey {
        ItemKey::Track {
            track: id.to_owned(),
        }
    }

    /// The tracks `a` to `c` with a state, and a list with `b` and an episode with the same ID.
    fn with_tracks() -> Library {
        Library {
            podcasts: vec![podcast("a", &["b"])],
            tracks: ["a", "b", "c"].map(|id| with_state(track(id))).into(),
            lists: vec![list("L", &[key("a", "b"), track_key("b")])],
            ..Library::default()
        }
    }

    /// The library of [`with_tracks`] after removing `b`.
    fn with_kept_track() -> Library {
        Library {
            tracks: ["a", "c"].map(|id| with_state(track(id))).into(),
            kept_tracks: vec![with_state(track("b"))],
            ..with_tracks()
        }
    }

    #[test]
    fn youtube_music_download_file_format_is_the_one_of_the_spec() {
        let mut library = Library {
            tracks: vec![track("a-_1"), track("b")],
            ..Library::default()
        };
        library.tracks[1].state.file = Some("1.m4a".to_owned());
        let text = library.to_json();
        let json: Value = serde_json::from_str(&text).unwrap();
        let expected = json!([
            {"id": "a-_1", "title": "Song a-_1"},
            {"id": "b", "title": "Song b", "file": "1.m4a"}
        ]);
        assert_eq!(json["tracks"], expected);
        assert_eq!(Library::parse(&text), Ok(library));
    }

    #[test]
    fn youtube_music_download_list_with_tracks_survives_a_round_trip() {
        for library in [with_tracks(), with_kept_track()] {
            assert_eq!(Library::parse(&library.to_json()), Ok(library));
        }
        let mut broken = with_tracks();
        broken.lists[0].items.push(track_key("none"));
        broken.lists[0].items.push(track_key("b"));
        assert_eq!(Library::parse(&broken.to_json()), Ok(with_tracks()));
    }

    #[test]
    fn youtube_music_download_fr_14_tracks_are_items_of_the_library() {
        let mut library = with_kept_track();
        for id in ["a", "b"] {
            let item = library.item(&track_key(id)).expect("it is there");
            assert_eq!(
                (item.key, item.title),
                (track_key(id), &*format!("Song {id}"))
            );
            library.state_mut(&track_key(id)).unwrap().position = 9;
            assert_eq!(library.item(&track_key(id)).unwrap().state.position, 9);
        }
        assert!(library.item(&track_key("none")).is_none());
        assert!(library.state_mut(&track_key("none")).is_none());
        // The episode with the same ID is another item.
        assert_eq!(library.item(&key("a", "b")).unwrap().state.position, 5);
        assert_eq!(library.states_mut().count(), 4);
    }

    #[test]
    fn youtube_music_download_fr_7_downloaded_tracks_are_sorted_with_the_episodes() {
        let mut library = with_kept_track();
        for (item, day) in [
            (track_key("a"), 11),
            (key("a", "b"), 12),
            (track_key("b"), 13),
            (track_key("c"), 14),
        ] {
            let time = format!("2026-12-{day}T10:00:00Z").parse().unwrap();
            library.state_mut(&item).unwrap().downloaded_at = Some(time);
        }
        library.state_mut(&track_key("c")).unwrap().forget_file();
        let keys: Vec<_> = library.downloaded().into_iter().map(|i| i.key).collect();
        assert_eq!(keys, [track_key("b"), key("a", "b"), track_key("a")]);
    }

    #[test]
    fn youtube_music_download_fr_5_only_new_tracks_are_added() {
        let mut library = with_tracks();
        let new = ["d", "b", "e", "d"].map(track);
        assert_eq!(
            library.add_tracks(new.into()),
            [track_key("d"), track_key("e")]
        );
        let mut expected = with_tracks();
        expected.tracks.extend([track("d"), track("e")]);
        assert_eq!(library, expected);
        assert_eq!(library.add_tracks(Vec::new()), []);
    }

    #[test]
    fn youtube_music_download_fr_15_kept_track_returns_with_its_state() {
        let mut library = with_kept_track();
        let mut new = track("b");
        new.title = "New title".to_owned();
        assert_eq!(library.add_tracks(vec![new]), [track_key("b")]);
        assert_eq!(library.kept_tracks, []);
        let mut expected = with_state(track("b"));
        expected.title = "New title".to_owned();
        assert_eq!(library.tracks[2], expected);
    }

    #[test]
    fn youtube_music_download_fr_15_removed_track_stays_for_its_lists() {
        let mut library = with_tracks();
        assert_eq!(library.remove_track(1), None);
        assert_eq!(library, with_kept_track());
        assert_eq!(library.remove_track(1), Some(with_state(track("c"))));
        assert_eq!(library.remove_track(1), None);
        assert_eq!(library.tracks, [with_state(track("a"))]);
    }

    #[test]
    fn youtube_music_download_fr_15_kept_track_goes_with_its_last_list() {
        let mut library = with_kept_track();
        assert_eq!(library.remove_unlisted_tracks(), []);
        assert_eq!(library, with_kept_track());
        library.lists.clear();
        assert_eq!(library.remove_unlisted_tracks(), [with_state(track("b"))]);
        assert_eq!(library.kept_tracks, []);
        assert_eq!(library.tracks, with_kept_track().tracks);
    }

    // volume-control

    fn settings(volume: u8, muted: bool, speed: u8) -> PlayerSettings {
        PlayerSettings {
            volume,
            muted,
            speed,
        }
    }

    /// The example of the spec with `player` as the value of the key `"player"`.
    fn with_player(player: Value) -> String {
        let mut value = example();
        value["player"] = player;
        value.to_string()
    }

    /// The player settings of the example with `player`, which must load.
    #[track_caller]
    fn loaded_player(player: Value) -> PlayerSettings {
        let text = with_player(player.clone());
        let library = Library::parse(&text).unwrap_or_else(|e| panic!("{player}: {e}"));
        assert_eq!(library.podcasts, self::library().podcasts, "{player}");
        library.player
    }

    #[test]
    fn volume_control_fr_5_defaults_are_100_percent_unmuted_and_1x() {
        assert_eq!(PlayerSettings::default(), settings(100, false, 10));
        assert_eq!(Library::default().player, settings(100, false, 10));
    }

    #[test]
    fn volume_control_ac_8_defaults_leave_out_the_player_key() {
        let json: Value = serde_json::from_str(&library().to_json()).unwrap();
        assert_eq!(json, example());
    }

    #[test]
    fn volume_control_ac_6_player_is_written_in_the_format_of_the_spec() {
        let mut library = library();
        library.player = settings(60, true, 13);
        let mut expected = example();
        expected["player"] = json!({"volume": 60, "muted": true, "speed": 1.3});

        let text = library.to_json();

        assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), expected);
        assert_eq!(Library::parse(&text), Ok(library));
    }

    /// All three keys are written as soon as one of them differs from its default.
    #[test]
    fn volume_control_fr_5_player_is_written_whole_when_one_value_differs() {
        for (player, expected) in [
            (
                settings(100, true, 10),
                json!({"volume": 100, "muted": true, "speed": 1.0}),
            ),
            (
                settings(0, false, 10),
                json!({"volume": 0, "muted": false, "speed": 1.0}),
            ),
            (
                settings(100, false, 20),
                json!({"volume": 100, "muted": false, "speed": 2.0}),
            ),
        ] {
            let mut library = library();
            library.player = player;
            let json: Value = serde_json::from_str(&library.to_json()).unwrap();
            assert_eq!(json["player"], expected, "{player:?}");
            assert_eq!(Library::parse(&library.to_json()), Ok(library));
        }
    }

    #[test]
    fn volume_control_fr_5_every_speed_and_volume_survives_a_round_trip() {
        for speed in 5..=20 {
            for volume in (0..=100).step_by(5) {
                for muted in [false, true] {
                    let mut library = library();
                    library.player = settings(volume, muted, speed);
                    assert_eq!(Library::parse(&library.to_json()), Ok(library));
                }
            }
        }
    }

    #[test]
    fn volume_control_fr_5_saved_values_are_read() {
        let player = json!({"volume": 60, "muted": true, "speed": 1.3});
        assert_eq!(loaded_player(player), settings(60, true, 13));
        // The limits, and speeds written without a fraction.
        let player = json!({"volume": 0, "muted": false, "speed": 0.5});
        assert_eq!(loaded_player(player), settings(0, false, 5));
        let player = json!({"volume": 100, "muted": false, "speed": 2});
        assert_eq!(loaded_player(player), settings(100, false, 20));
        let player = json!({"volume": 5, "muted": true, "speed": 1});
        assert_eq!(loaded_player(player), settings(5, true, 10));
    }

    /// Speeds such as 1.3 are not exact in binary.
    #[test]
    fn volume_control_fr_5_every_tenth_of_speed_is_read() {
        for tenths in 5..=20u8 {
            let speed = f64::from(tenths) / 10.0;
            let player = json!({"volume": 100, "muted": false, "speed": speed});
            assert_eq!(loaded_player(player).speed, tenths, "{speed}");
        }
        let text = with_player(json!({"volume": 100, "muted": false, "speed": 1.3}));
        let text = text.replace("1.3", "1.30");
        assert_eq!(Library::parse(&text).unwrap().player.speed, 13);
    }

    #[test]
    fn volume_control_fr_5_missing_keys_get_their_defaults() {
        assert_eq!(loaded_player(json!({})), settings(100, false, 10));
        assert_eq!(
            loaded_player(json!({"volume": 60})),
            settings(60, false, 10)
        );
        assert_eq!(
            loaded_player(json!({"muted": true})),
            settings(100, true, 10)
        );
        assert_eq!(
            loaded_player(json!({"speed": 0.7})),
            settings(100, false, 7)
        );
        assert_eq!(
            loaded_player(json!({"volume": 60, "later": 1})),
            settings(60, false, 10)
        );
        assert_eq!(Library::parse(&example().to_string()), Ok(library()));
    }

    #[test]
    fn volume_control_ac_7_invalid_volume_and_speed_give_the_defaults() {
        let player = json!({"volume": 63, "muted": false, "speed": 7});
        assert_eq!(loaded_player(player), settings(100, false, 10));
    }

    /// Each value is checked on its own; the others stay.
    #[test]
    fn volume_control_fr_6_invalid_volume_gives_100_percent() {
        for volume in [
            json!(63),
            json!(1),
            json!(99),
            json!(101),
            json!(105),
            json!(255),
            json!(256),
            json!(1000),
            json!(-5),
            json!(2.5),
            json!(50.5),
            json!("50"),
            json!(null),
            json!(true),
        ] {
            let player = json!({"volume": volume, "muted": true, "speed": 1.3});
            assert_eq!(loaded_player(player), settings(100, true, 13), "{volume}");
        }
    }

    #[test]
    fn volume_control_fr_6_invalid_speed_gives_1x() {
        for speed in [
            json!(7),
            json!(0),
            json!(0.4),
            json!(0.45),
            json!(2.1),
            json!(1.25),
            json!(1.05),
            json!(-1),
            json!(20),
            json!("1.3"),
            json!(null),
            json!(false),
        ] {
            let player = json!({"volume": 60, "muted": true, "speed": speed});
            assert_eq!(loaded_player(player), settings(60, true, 10), "{speed}");
        }
    }

    /// Numbers that do not fit in an f64 are ignored like other wrong values, wherever they are.
    #[test]
    fn volume_control_fr_6_numbers_out_of_range_give_the_defaults() {
        for number in ["1e400", "-1e400"] {
            let cases = [
                (
                    format!(r#"{{"volume": {number}, "muted": true, "speed": 1.3}}"#),
                    settings(100, true, 13),
                ),
                (
                    format!(r#"{{"volume": 60, "muted": true, "speed": {number}}}"#),
                    settings(60, true, 10),
                ),
                (
                    format!(r#"{{"volume": 60, "later": {number}, "speed": 1.3}}"#),
                    settings(60, false, 13),
                ),
                (
                    format!(r#"{{"volume": 60, "later": [{{"x": {number}}}]}}"#),
                    settings(60, false, 10),
                ),
            ];
            for (player, expected) in cases {
                let text = with_player(json!("PLAYER")).replace(r#""PLAYER""#, &player);
                let library = Library::parse(&text).unwrap_or_else(|e| panic!("{player}: {e}"));
                assert_eq!(library.player, expected, "{player}");
                assert_eq!(library.podcasts, self::library().podcasts, "{player}");
            }
        }
    }

    /// A `player` that is not an object gives the defaults.
    #[test]
    fn volume_control_fr_6_player_that_is_not_an_object_gives_the_defaults() {
        for player in [
            json!(60),
            json!("x"),
            json!(null),
            json!([60, true, 1.3]),
            json!(1e300),
        ] {
            assert_eq!(
                loaded_player(player.clone()),
                PlayerSettings::default(),
                "{player}"
            );
        }
        let text = with_player(json!("PLAYER")).replace(r#""PLAYER""#, "1e400");
        assert_eq!(
            Library::parse(&text).unwrap().player,
            PlayerSettings::default()
        );
    }

    #[test]
    fn volume_control_fr_6_player_is_read_with_any_line_ending() {
        let mut value = example();
        value["player"] = json!({"volume": 60, "muted": true, "speed": 1.3});
        let text = serde_json::to_string_pretty(&value).unwrap();
        for text in [
            text.clone(),
            format!("{text}\n"),
            text.replace('\n', "\r\n"),
        ] {
            let library = Library::parse(&text).unwrap();
            assert_eq!(library.player, settings(60, true, 13), "{text:?}");
        }
    }
}
