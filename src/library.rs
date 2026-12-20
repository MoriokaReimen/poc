//! The library: the subscribed podcasts with their episodes, as `library.json` keeps them.

use std::cmp::Reverse;

use chrono::{DateTime, Utc};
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
}

fn is_zero(number: &u64) -> bool {
    *number == 0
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
#[derive(Clone, Debug, PartialEq)]
pub enum ItemKey {
    /// An episode of a subscribed podcast.
    Episode {
        /// The URL of the podcast.
        podcast: String,
        /// The ID of the episode, which is unique only in its podcast.
        id: String,
    },
}

/// An item of the library, with what downloads need to know about it.
pub(crate) struct Item<'a> {
    pub(crate) key: ItemKey,
    /// It may hold control characters.
    pub(crate) title: &'a str,
    /// The URL of the audio file.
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

impl Library {
    /// The item that `key` names, or `None` when it is no longer in the library.
    pub(crate) fn item(&self, key: &ItemKey) -> Option<Item<'_>> {
        let ItemKey::Episode { podcast, id } = key;
        let podcast = self.podcasts.iter().find(|p| p.url == *podcast)?;
        let episode = podcast.episodes.iter().find(|e| e.id == *id)?;
        Some(podcast.item(episode))
    }

    /// The state of the item that `key` names, see [`Library::item`].
    pub(crate) fn state_mut(&mut self, key: &ItemKey) -> Option<&mut ItemState> {
        let ItemKey::Episode { podcast, id } = key;
        let podcast = self.podcasts.iter_mut().find(|p| p.url == *podcast)?;
        let episode = podcast.episodes.iter_mut().find(|e| e.id == *id)?;
        Some(&mut episode.state)
    }

    /// The states of all items.
    pub(crate) fn states_mut(&mut self) -> impl Iterator<Item = &mut ItemState> {
        let episodes = self.podcasts.iter_mut().flat_map(|p| &mut p.episodes);
        episodes.map(|episode| &mut episode.state)
    }

    /// The downloaded items, the newest download first.
    pub(crate) fn downloaded(&self) -> Vec<Item<'_>> {
        let mut items: Vec<Item> = self
            .podcasts
            .iter()
            .flat_map(|podcast| {
                let episodes = podcast.episodes.iter();
                let downloaded = episodes.filter(|episode| episode.state.file.is_some());
                downloaded.map(|episode| podcast.item(episode))
            })
            .collect();
        items.sort_by_key(|item| Reverse(item.state.downloaded_at));
        items
    }

    /// Reads a library from `text`, the content of `library.json`.
    ///
    /// Unknown keys are ignored, and missing optional keys get their defaults.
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
        serde_json::from_str(text).map_err(|error| error.to_string())
    }

    /// Returns the content of `library.json` for this library, with `version` 1.
    ///
    /// An episode without a date has no key `published`.
    pub fn to_json(&self) -> String {
        let content = Content {
            version: VERSION,
            library: self,
        };
        // Only maps with keys that are not strings and failing `Serialize` impls give an error.
        serde_json::to_string_pretty(&content).expect("the library has only string keys")
    }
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
        }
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
}
