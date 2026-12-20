//! What the user can add from YouTube: the URLs that are accepted, and the tracks behind them.

use std::collections::HashSet;

use serde_json::{Map, Value};
use ureq::http::Uri;

use crate::feed::feed_url;
use crate::{ItemState, Track};

/// The hosts with the paths `/watch` and `/playlist`.
const HOSTS: [&str; 4] = [
    "music.youtube.com",
    "www.youtube.com",
    "youtube.com",
    "m.youtube.com",
];

/// What a YouTube URL names. The IDs contain only `A`-`Z`, `a`-`z`, `0`-`9`, `-` and `_`.
#[derive(Clone, Debug, PartialEq)]
pub enum TrackSource {
    /// One track, with the ID of its video.
    Track(String),
    /// All tracks of the playlist with this ID.
    Playlist(String),
}

impl TrackSource {
    /// Reads the URL `text`, which has no spaces around it. Returns `None` when it is not accepted.
    ///
    /// Accepted are `http` and `https` URLs of `music.youtube.com`, `www.youtube.com`,
    /// `youtube.com` and `m.youtube.com` with the path `/watch` and the parameter `v`, or with the
    /// path `/playlist` and the parameter `list`, and of `youtu.be` with a video ID as path. The
    /// scheme and the host can be in upper case. Ports, user names, fragments and other parameters
    /// are ignored. An ID with other characters, also percent-encoded ones, is not accepted.
    pub(crate) fn parse(text: &str) -> Option<Self> {
        let uri: Uri = feed_url(text)?.parse().ok()?;
        let host = uri.host()?.to_ascii_lowercase();
        let source = match host.as_str() {
            "youtu.be" => Self::Track(uri.path().strip_prefix('/')?.to_owned()),
            host if HOSTS.contains(&host) => Self::parse_page(&uri)?,
            _ => return None,
        };
        let (Self::Track(id) | Self::Playlist(id)) = &source;
        let is_valid = is_id(id);
        is_valid.then_some(source)
    }

    /// Reads a URL of one of the [`HOSTS`], without checking the ID.
    fn parse_page(uri: &Uri) -> Option<Self> {
        match uri.path() {
            "/watch" => Some(Self::Track(parameter(uri, "v")?)),
            "/playlist" => Some(Self::Playlist(parameter(uri, "list")?)),
            _ => None,
        }
    }

    /// The URL for `yt-dlp`. It holds only the ID, so nothing else that the user entered gets there.
    pub(crate) fn url(&self) -> String {
        match self {
            Self::Track(id) => format!("https://music.youtube.com/watch?v={id}"),
            Self::Playlist(id) => format!("https://music.youtube.com/playlist?list={id}"),
        }
    }
}

/// The value of the first parameter `name` in the query of `uri`, as it is written there.
fn parameter(uri: &Uri, name: &str) -> Option<String> {
    let mut parameters = uri.query()?.split('&').filter_map(|p| p.split_once('='));
    parameters
        .find(|(key, _)| *key == name)
        .map(|(_, id)| id.to_owned())
}

/// Whether `text` can be the ID of a video or playlist, see [`TrackSource`]. An empty one cannot.
///
/// Every ID is checked before it reaches a command line, also one from `library.json`.
pub(crate) fn is_id(text: &str) -> bool {
    let is_allowed = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_');
    !text.is_empty() && text.bytes().all(is_allowed)
}

/// Reads the tracks from `json`, the output of `yt-dlp --flat-playlist -J` for a track or playlist.
///
/// They are in playlist order, without any state, and each one only once. Entries that cannot be
/// downloaded are left out: those without a title, with the title `[Private video]` or
/// `[Deleted video]`, or without a valid ID.
///
/// # Errors
/// Returns the message of the JSON parser.
pub(crate) fn parse_tracks(json: &str) -> Result<Vec<Track>, String> {
    let mut output: Map<String, Value> =
        serde_json::from_str(json).map_err(|error| error.to_string())?;
    let entries = match output.remove("entries") {
        Some(Value::Array(entries)) => entries,
        _ => vec![Value::Object(output)],
    };
    let mut known = HashSet::new();
    let tracks = entries.iter().filter_map(read_track);
    Ok(tracks
        .filter(|track| known.insert(track.id.clone()))
        .collect())
}

/// Reads one entry, or returns `None` when it cannot be downloaded, see [`parse_tracks`].
fn read_track(entry: &Value) -> Option<Track> {
    let (id, title) = (entry["id"].as_str()?, entry["title"].as_str()?);
    let has_title = !matches!(title, "" | "[Private video]" | "[Deleted video]");
    (has_title && is_id(id)).then(|| Track {
        id: id.to_owned(),
        title: title.to_owned(),
        state: ItemState::default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ItemState;

    fn track(id: &str) -> Option<TrackSource> {
        Some(TrackSource::Track(id.to_owned()))
    }

    fn playlist(id: &str) -> Option<TrackSource> {
        Some(TrackSource::Playlist(id.to_owned()))
    }

    #[test]
    fn fr_2_every_host_is_accepted() {
        for host in [
            "music.youtube.com",
            "www.youtube.com",
            "youtube.com",
            "m.youtube.com",
        ] {
            for scheme in ["http", "https"] {
                let url = |rest| format!("{scheme}://{host}{rest}");
                assert_eq!(TrackSource::parse(&url("/watch?v=abc")), track("abc"));
                let source = TrackSource::parse(&url("/playlist?list=PL_1"));
                assert_eq!(source, playlist("PL_1"), "{host}");
            }
        }
        assert_eq!(TrackSource::parse("http://youtu.be/a-_9Z"), track("a-_9Z"));
    }

    #[test]
    fn ac_4_other_parts_of_the_url_are_ignored() {
        for url in [
            "https://youtu.be/abc?t=5",
            "https://youtu.be/abc?list=PL_1",
            "https://youtu.be/abc#t=5",
            "https://www.youtube.com/watch?x=1&v=abc",
            "https://www.youtube.com/watch?v=abc&x=%20a%26v%3Dx",
            "https://www.youtube.com/watch?v=abc#v=x",
            "https://www.youtube.com/watch?flag&v=abc&",
            "https://www.youtube.com:443/watch?v=abc",
            "https://me@www.youtube.com/watch?v=abc",
            "HTTPS://WWW.YouTube.COM/watch?v=abc",
            "https://YOUTU.BE/abc",
        ] {
            assert_eq!(TrackSource::parse(url), track("abc"), "{url}");
        }
        let url = "https://www.youtube.com/playlist?v=abc&list=PL_1#x";
        assert_eq!(TrackSource::parse(url), playlist("PL_1"));
    }

    #[test]
    fn fr_3_watch_url_with_a_list_is_one_track() {
        for query in ["v=abc&list=PL_1", "list=PL_1&v=abc"] {
            let url = format!("https://music.youtube.com/watch?{query}");
            assert_eq!(TrackSource::parse(&url), track("abc"), "{url}");
        }
    }

    #[test]
    fn ac_3_anything_else_is_refused() {
        for url in [
            "",
            "  ",
            "\r\n",
            "abc",
            "youtube.com/watch?v=abc",
            "//youtube.com/watch?v=abc",
            "ftp://youtube.com/watch?v=abc",
            "file:///watch?v=abc",
            "https://example.com/watch?v=abc",
            "https://music.youtube.com.example.com/watch?v=abc",
            "https://notyoutube.com/watch?v=abc",
            "https://www.youtu.be/abc",
            "https://youtube.com@example.com/watch?v=abc",
            "https://example.com/https://youtube.com/watch?v=abc",
            "https://example.com#@youtube.com/watch?v=abc",
            "https://youtu.be",
            "https://youtu.be/",
            "https://youtu.be/?v=abc",
            "https://youtu.be/a/b",
            "https://youtu.be/a$b",
            "https://youtu.be/a%62c",
            "https://www.youtube.com",
            "https://www.youtube.com/?v=abc",
            "https://www.youtube.com/watch",
            "https://www.youtube.com/watch?",
            "https://www.youtube.com/watch?v",
            "https://www.youtube.com/watch?v=",
            "https://www.youtube.com/watch?x=abc",
            "https://www.youtube.com/watch?V=abc",
            "https://www.youtube.com/watch?xv=abc",
            "https://www.youtube.com/watch#?v=abc",
            "https://www.youtube.com/watch?list=PL_1",
            "https://www.youtube.com/watch?v=a$b",
            "https://www.youtube.com/watch?v=a%62c",
            "https://www.youtube.com/watch?v=a+b",
            "https://www.youtube.com/watch?v=a b",
            "https://www.youtube.com/watch?v=日本",
            "https://www.youtube.com/playlist",
            "https://www.youtube.com/playlist?v=abc",
            "https://www.youtube.com/playlist?list=",
            "https://www.youtube.com/playlist?list=PL/1",
            "https://www.youtube.com/embed/abc",
            "https://www.youtube.com/a/watch?v=abc",
        ] {
            assert_eq!(TrackSource::parse(url), None, "{url:?}");
        }
    }

    #[test]
    fn fr_3_only_letters_digits_hyphens_and_underscores_are_an_id() {
        for id in ["a", "abc_-123456", "-abc", "--", "AZaz09"] {
            assert!(is_id(id), "{id:?}");
        }
        for id in [
            "", " ", "a b", "a\n", "a\0", "../a", "a/b", "a.b", "a&b", "%61", "é", "ａ",
        ] {
            assert!(!is_id(id), "{id:?}");
        }
    }

    /// The URL for `yt-dlp` is accepted itself, and means the same.
    #[test]
    fn fr_3_url_for_yt_dlp_holds_the_id() {
        for source in [track("-abc"), playlist("PL_1")] {
            let url = source.as_ref().unwrap().url();
            assert!(url.starts_with("https://"), "{url}");
            assert_eq!(TrackSource::parse(&url), source, "{url}");
        }
    }

    /// The IDs and titles of the tracks in `json`.
    fn tracks(json: &str) -> Vec<(String, String)> {
        let tracks = parse_tracks(json).unwrap().into_iter();
        tracks
            .map(|track| {
                assert_eq!(track.state, ItemState::default());
                (track.id, track.title)
            })
            .collect()
    }

    fn pairs(expected: &[(&str, &str)]) -> Vec<(String, String)> {
        let owned = |(id, title): &(&str, &str)| ((*id).to_owned(), (*title).to_owned());
        expected.iter().map(owned).collect()
    }

    #[test]
    fn fr_4_video_is_one_track() {
        let json = r#"{"id": "abc", "title": "Song 曲", "formats": [{"url": "x"}]}"#;
        for end in ["", "\n", "\r\n"] {
            let tracks = tracks(&format!("{json}{end}"));
            assert_eq!(tracks, pairs(&[("abc", "Song 曲")]), "{end:?}");
        }
    }

    #[test]
    fn fr_5_playlist_gives_its_entries_in_order() {
        let json = r#"{"_type": "playlist", "id": "PL_1", "title": "Mix", "entries": [
            {"id": "b", "title": "B"}, {"id": "a", "title": "A"}, {"id": "b", "title": "B"}
        ]}"#;
        assert_eq!(tracks(json), pairs(&[("b", "B"), ("a", "A")]));
    }

    #[test]
    fn fr_5_entries_that_cannot_be_downloaded_are_left_out() {
        let json = r#"{"_type": "playlist", "id": "PL_1", "title": "Mix", "entries": [
            null, {"id": "a", "title": "[Private video]"}, {"id": "b", "title": "[Deleted video]"},
            {"id": "c", "title": null}, {"id": "d"}, {"id": "e", "title": ""},
            {"title": "No ID"}, {"id": null, "title": "No ID"}, {"id": "../f", "title": "Bad ID"},
            {"id": "g", "title": "G"}
        ]}"#;
        assert_eq!(tracks(json), pairs(&[("g", "G")]));
    }

    #[test]
    fn fr_5_empty_playlist_has_no_tracks() {
        let json = r#"{"_type": "playlist", "id": "PL_1", "title": "Mix", "entries": []}"#;
        assert_eq!(tracks(json), []);
    }

    #[test]
    fn fr_6_output_that_is_not_json_is_an_error() {
        for json in ["", " \r\n", "{", "null", "[]", "WARNING: x"] {
            assert_ne!(parse_tracks(json).unwrap_err(), "", "{json:?}");
        }
    }
}
