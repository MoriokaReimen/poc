//! Loading feeds: checking the URL, the HTTP request and reading RSS and Atom.

mod html;
mod xml;

use std::cmp::Reverse;
use std::collections::HashSet;
use std::path::Path;
use std::time::Duration;

use chrono::DateTime;
use feed_rs::model::{Entry, Feed, FeedType};
use feed_rs::parser::Builder;
use ureq::Agent;
use ureq::http::Uri;

use crate::panics::contain;
use crate::{Episode, ItemState, Podcast};

/// The largest feed that is loaded, in bytes.
const MAX_FEED_SIZE: u64 = 20_000_000;

/// The file name extensions of audio files.
const AUDIO_EXTENSIONS: [&str; 9] = [
    "mp3", "m4a", "mp4", "aac", "ogg", "oga", "opus", "flac", "wav",
];

/// Why a feed cannot be loaded.
#[derive(Clone, Debug, PartialEq)]
pub enum LoadError {
    /// The server answered with this error status.
    Status(u16),
    /// The content is neither RSS nor Atom.
    NotAFeed,
    /// The feed has no entry with an audio file.
    NoAudio,
    /// The message of the HTTP library. It may hold control characters.
    Other(String),
}

/// Returns `text` without the spaces around it when it is an `http` or `https` URL with a host.
pub(crate) fn feed_url(text: &str) -> Option<&str> {
    let url = text.trim();
    let uri: Uri = url.parse().ok()?;
    let is_http = matches!(uri.scheme_str(), Some("http" | "https"));
    let has_host = uri.host().is_some_and(|host| !host.is_empty());
    (is_http && has_host).then_some(url)
}

/// Reads a podcast from `content`, the RSS or Atom feed at `url`.
///
/// Only entries with an audio file become episodes. Of those with the same ID, only the first one
/// is kept. They are sorted as [`Podcast::episodes`] says.
///
/// # Errors
/// Returns [`LoadError::NotAFeed`] or [`LoadError::NoAudio`].
pub fn parse_feed(url: &str, content: &[u8]) -> Result<Podcast, LoadError> {
    contain(|| read_podcast(url, content)).unwrap_or(Err(LoadError::NotAFeed))
}

/// Reads the description of the episode `id` from `content`, the RSS or Atom feed at `url`.
///
/// The episode is the first entry with this ID, which is made as [`Episode::id`] says
/// (episode-description FR-9). The description is `content:encoded` or else `description` in RSS,
/// and `content` or else `summary` in Atom (FR-10).
///
/// Returns plain text (FR-11 to FR-17) with a `\n` between two rows, which are not wrapped yet, or
/// `None` when there is no such entry or no text in it.
///
/// # Errors
/// Returns [`LoadError::NotAFeed`] when `content` is neither RSS nor Atom.
pub fn parse_description(url: &str, content: &[u8], id: &str) -> Result<Option<String>, LoadError> {
    contain(|| read_description(url, content, id)).unwrap_or(Err(LoadError::NotAFeed))
}

fn read_description(url: &str, content: &[u8], id: &str) -> Result<Option<String>, LoadError> {
    let (xml, descriptions) = xml::with_descriptions(content).map_err(|_| LoadError::NotAFeed)?;
    let mut episodes = read_feed(url, &xml)?
        .entries
        .into_iter()
        .filter_map(episode);
    let index = episodes
        .find(|episode| episode.id == id)
        .and_then(|episode| episode.title.parse::<usize>().ok());
    let found = index.and_then(|index| descriptions.get(index));
    let mut texts = found
        .into_iter()
        .flatten()
        .map(|html| html::plain_text(html));
    Ok(texts.find(|text| !text.is_empty()))
}

fn read_podcast(url: &str, content: &[u8]) -> Result<Podcast, LoadError> {
    let xml = xml::needed_elements(content).map_err(|_| LoadError::NotAFeed)?;
    let feed = read_feed(url, &xml)?;
    let mut episodes: Vec<Episode> = feed.entries.into_iter().filter_map(episode).collect();
    if episodes.is_empty() {
        return Err(LoadError::NoAudio);
    }
    let mut ids = HashSet::new();
    episodes.retain(|episode| ids.insert(episode.id.clone()));
    // `None` is smaller than every date, and the sort keeps the order of equal dates.
    episodes.sort_by_key(|episode| Reverse(episode.published));
    Ok(Podcast {
        url: url.to_owned(),
        title: text_or(feed.title.map(|title| title.content), url),
        episodes,
    })
}

/// Reads the feed at `url` from `xml`, which holds only the elements that POC needs.
fn read_feed(url: &str, xml: &[u8]) -> Result<Feed, LoadError> {
    Builder::new()
        .base_uri(Some(url))
        // Keeps a missing ID empty, instead of a hash or a random ID.
        .id_generator(|_, _, _| String::new())
        .build()
        .parse(xml)
        .ok()
        .filter(|feed| feed.feed_type != FeedType::JSON)
        .ok_or(LoadError::NotAFeed)
}

/// Returns the episode of `entry`, or `None` when it has no audio file.
fn episode(entry: Entry) -> Option<Episode> {
    let audio_url = audio_url(&entry)?;
    // An Atom entry must have `updated`, but not `published`.
    let published = entry.published.or(entry.updated);
    Some(Episode {
        id: text_or(Some(entry.id), &audio_url),
        title: text_or(entry.title.map(|title| title.content), &audio_url),
        published: published
            .and_then(|date| DateTime::from_timestamp_millis(date.timestamp().as_millisecond())),
        audio_url,
        state: ItemState::default(),
    })
}

/// Returns the URL of the first audio file of `entry`.
fn audio_url(entry: &Entry) -> Option<String> {
    let contents = entry.media.iter().flat_map(|media| &media.content);
    let media = contents.filter_map(|content| {
        let media_type = content.content_type.as_ref().map(ToString::to_string);
        Some((content.url.as_ref()?.to_string(), media_type))
    });
    // The library gives RSS enclosures as media, but those of Atom as links.
    let links = entry.links.iter();
    let links = links
        .filter(|link| link.rel.as_deref() == Some("enclosure"))
        .map(|link| (link.href.clone(), link.media_type.clone()));
    media
        .chain(links)
        .find(|(url, media_type)| is_audio(url, media_type.as_deref().unwrap_or_default()))
        .map(|(url, _)| url)
}

/// Whether the file at `url` is audio by its `media_type` or, when that is vague, by its extension.
fn is_audio(url: &str, media_type: &str) -> bool {
    let media_type = media_type.to_ascii_lowercase();
    match media_type.split('/').next() {
        Some("audio") => true,
        Some("video" | "image" | "text") => false,
        _ => url.parse::<Uri>().is_ok_and(|uri| {
            let extension = Path::new(uri.path()).extension().and_then(|e| e.to_str());
            extension.is_some_and(|e| AUDIO_EXTENSIONS.iter().any(|a| a.eq_ignore_ascii_case(e)))
        }),
    }
}

/// Returns `text` without the spaces around it, or `default` when nothing is left.
fn text_or(text: Option<String>, default: &str) -> String {
    let text = text.unwrap_or_default();
    let text = text.trim();
    if text.is_empty() { default } else { text }.to_owned()
}

/// Requests the feed at `url` and reads it with [`parse_feed`]. Blocks until that is done.
///
/// # Errors
/// Returns the errors of [`parse_feed`], [`LoadError::Status`] for an error status, and
/// [`LoadError::Other`] when the request fails, when it takes longer than `timeout` in total or
/// when the feed is larger than 20 MB (20,000,000 bytes).
pub fn load_feed(url: &str, timeout: Duration) -> Result<Podcast, LoadError> {
    parse_feed(url, &request(url, timeout)?)
}

/// Requests the feed at `url` and reads the description of the episode `id` with
/// [`parse_description`]. Blocks until that is done.
///
/// # Errors
/// Returns the errors of [`parse_description`], and those of the request as [`load_feed`] does.
pub(crate) fn load_description(
    url: &str,
    id: &str,
    timeout: Duration,
) -> Result<Option<String>, LoadError> {
    parse_description(url, &request(url, timeout)?, id)
}

/// Returns the content of the feed at `url`, within the limits of [`load_feed`].
fn request(url: &str, timeout: Duration) -> Result<Vec<u8>, LoadError> {
    let agent = Agent::config_builder()
        .timeout_global(Some(timeout))
        .build()
        .new_agent();
    agent
        .get(url)
        .call()
        .and_then(|mut response| {
            let body = response.body_mut().with_config();
            body.limit(MAX_FEED_SIZE).read_to_vec()
        })
        .map_err(|error| match error {
            ureq::Error::StatusCode(status) => LoadError::Status(status),
            error => LoadError::Other(error.to_string()),
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    const URL: &str = "https://c.example/rss";

    /// An RSS feed with `title`, which is XML, and `items`.
    fn rss(title: &str, items: &str) -> String {
        format!("<rss version=\"2.0\"><channel>{title}{items}</channel></rss>")
    }

    fn enclosure(url: &str, media_type: &str) -> String {
        format!("<enclosure url=\"{url}\" length=\"1\" type=\"{media_type}\"/>")
    }

    fn item(content: &str) -> String {
        let audio = enclosure("https://c.example/1.mp3", "audio/mpeg");
        format!("<item>{content}{audio}</item>")
    }

    fn parse(text: &str) -> Podcast {
        parse_feed(URL, text.as_bytes()).unwrap()
    }

    #[test]
    fn fr_2_url_is_returned_without_the_spaces_around_it() {
        for text in [
            "http://a.example",
            "https://a.example/feed?x=1&y=2",
            "https://a.example:8443/feed",
            "http://127.0.0.1:8080/",
        ] {
            assert_eq!(feed_url(text), Some(text));
            assert_eq!(feed_url(&format!("  {text} ")), Some(text));
        }
    }

    #[test]
    fn fr_2_text_without_http_or_a_host_is_not_a_feed_url() {
        for text in [
            "",
            "  ",
            "abc",
            "a.example/feed",
            "ftp://a.example/x",
            "file:///etc/passwd",
            "http://",
            "https://",
            "https:///feed",
            "https://a b/",
        ] {
            assert_eq!(feed_url(text), None, "{text:?}");
        }
    }

    #[test]
    fn fr_5_feed_without_a_title_uses_its_url() {
        for title in ["", "<title></title>", "<title> </title>"] {
            assert_eq!(parse(&rss(title, &item(""))).title, URL, "{title:?}");
        }
    }

    #[test]
    fn fr_5_line_endings_do_not_matter() {
        let unix = rss("<title>T</title>\n", &item("<title>E</title>\n"));
        let podcast = parse(&unix);
        assert_eq!(podcast.title, "T");
        assert_eq!(podcast.url, URL);
        assert_eq!(parse(&unix.replace('\n', "\r\n")), podcast);
        assert_eq!(parse(&format!("{unix}\n")), podcast);
    }

    #[test]
    fn fr_6_entry_without_id_and_title_uses_its_audio_url() {
        let podcast = parse(&rss("", &item("")));
        assert_eq!(podcast.episodes.len(), 1);
        let episode = &podcast.episodes[0];
        assert_eq!(episode.audio_url, "https://c.example/1.mp3");
        assert_eq!(episode.id, episode.audio_url);
        assert_eq!(episode.title, episode.audio_url);
        assert_eq!(episode.published, None);
    }

    #[test]
    fn fr_6_enclosure_that_is_not_audio_is_no_episode() {
        let image = enclosure("https://c.example/1.jpg", "image/jpeg");
        let items = format!("<item><title>Image</title>{image}</item>");
        let content = rss("", &items);
        assert_eq!(parse_feed(URL, content.as_bytes()), Err(LoadError::NoAudio));

        let items = format!("{items}{}", item("<title>Audio</title>"));
        let podcast = parse(&rss("", &items));
        assert_eq!(podcast.episodes.len(), 1);
        assert_eq!(podcast.episodes[0].title, "Audio");
    }

    #[test]
    fn fr_6_relative_audio_url_belongs_to_the_feed_url() {
        let audio = enclosure("/audio/1.mp3", "AUDIO/MPEG");
        let podcast = parse(&rss("", &format!("<item>{audio}</item>")));
        let expected = "https://c.example/audio/1.mp3";
        assert_eq!(podcast.episodes[0].audio_url, expected);
    }

    #[test]
    fn fr_6_enclosure_with_a_vague_type_is_audio_by_its_url() {
        let audio_url = |url: &str, media_type: &str| {
            let content = rss(
                "",
                &format!("<item><enclosure url=\"{url}\"{media_type}/></item>"),
            );
            let podcast = parse_feed(URL, content.as_bytes()).ok()?;
            Some(podcast.episodes[0].audio_url.clone())
        };
        let url = "https://c.example/1.MP3?x=1.jpg";
        for media_type in [
            "",
            " type=\"\"",
            " type=\"mp3\"",
            " type=\"application/octet-stream\"",
            " type=\"audio/mpeg\"",
        ] {
            assert_eq!(
                audio_url(url, media_type).as_deref(),
                Some(url),
                "{media_type}"
            );
        }
        for media_type in ["video/mp4", "image/jpeg", "text/html", "Video/MP4"] {
            let attribute = format!(" type=\"{media_type}\"");
            assert_eq!(audio_url(url, &attribute), None, "{media_type}");
        }
        for extension in [
            "mp3", "m4a", "mp4", "aac", "ogg", "oga", "opus", "flac", "wav",
        ] {
            let url = format!("https://c.example/1.{extension}");
            assert_eq!(audio_url(&url, ""), Some(url));
        }
        for url in [
            "https://c.example/1.pdf",
            "https://c.example/1",
            "https://c.example/mp3",
            "https://c.example/1.pdf?file=1.mp3",
        ] {
            assert_eq!(
                audio_url(url, " type=\"application/octet-stream\""),
                None,
                "{url}"
            );
        }
    }

    #[test]
    fn fr_6_atom_enclosure_without_a_type_is_audio_by_its_url() {
        let content = "<feed xmlns=\"http://www.w3.org/2005/Atom\"><entry>\
            <link href=\"https://c.example/page.mp3\"/>\
            <link rel=\"enclosure\" href=\"https://c.example/1.mp3\"/></entry></feed>";
        assert_eq!(
            parse(content).episodes[0].audio_url,
            "https://c.example/1.mp3"
        );
    }

    #[test]
    fn fr_6_first_entry_with_an_id_is_kept() {
        let items = ["a", "b", "a"]
            .into_iter()
            .zip(1..)
            .map(|(id, day)| {
                let date = format!("<pubDate>{day} Dec 2026 08:00:00 GMT</pubDate>");
                item(&format!("<title>{id}{day}</title><guid>{id}</guid>{date}"))
            })
            .collect::<String>();
        let podcast = parse(&rss("", &items));
        let titles: Vec<&str> = podcast.episodes.iter().map(|e| e.title.as_str()).collect();
        assert_eq!(titles, ["b2", "a1"]);
    }

    /// The feed library rejects a whole feed for some values in elements that POC does not need.
    #[test]
    fn fr_7_unneeded_elements_do_not_matter() {
        for element in [
            "<podcast:person role=\"something new\" group=\"new\">A</podcast:person>",
            "<podcast:transcript url=\"t.vtt\" type=\"x\"/>",
            "<podcast:chapters url=\"c.json\" type=\"application/json+chapters\"/>",
            "<podcast:value type=\"lightning\"><podcast:valueRecipient split=\"x\"/></podcast:value>",
            "<podcast:license>cc-by-4.0</podcast:license>",
            "<podcast:unknown><title>wrong</title></podcast:unknown>",
            "<itunes:title/>",
            "<itunes:title>wrong</itunes:title>",
            "<undeclared:title>wrong</undeclared:title>",
            "<description><![CDATA[<title>wrong</title></item>]]></description>",
            "<!-- <title>wrong</title> -->",
        ] {
            let items = item(&format!("<title>E</title>{element}"));
            let content = format!(
                "<rss version=\"2.0\" xmlns:podcast=\"https://podcastindex.org/namespace/1.0\" \
                 xmlns:itunes=\"http://www.itunes.com/dtds/podcast-1.0.dtd\"><channel>\
                 <title>T &amp; <![CDATA[<b>]]></title>{element}{items}</channel></rss>"
            );
            let podcast = parse_feed(URL, content.as_bytes());
            let podcast = podcast.unwrap_or_else(|error| panic!("{element}: {error:?}"));
            assert_eq!(podcast.title, "T & <b>", "{element}");
            assert_eq!(podcast.episodes[0].title, "E", "{element}");
        }
    }

    #[test]
    fn fr_5_markup_in_a_title_is_kept() {
        let podcast = parse(&rss("<title>A <b>b</b> c</title>", &item("")));
        assert_eq!(podcast.title, "A <b>b</b> c");
    }

    #[test]
    fn fr_7_feed_in_another_encoding_is_read() {
        let feed = rss("<title>\u{e9}</title>", &item(""));
        let latin_1 = format!("<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?>{feed}")
            .chars()
            .map(|c| u8::try_from(c).unwrap())
            .collect::<Vec<u8>>();
        assert_eq!(parse_feed(URL, &latin_1).unwrap().title, "\u{e9}");
    }

    /// The XML library panics when the encoding changes after the first bytes.
    #[test]
    fn fr_7_any_xml_declaration_is_safe() {
        let short = "<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?>";
        let padding = " ".repeat(100_000);
        let long = format!("<?xml version=\"1.0\"{padding}encoding=\"ISO-8859-1\"?>");
        let feed = rss("<title>T</title>", &item(short));
        for start in ["", short, &long, "<html></html>", &padding] {
            let content = format!("{start}{short}{feed}{short}");
            assert_eq!(parse(&content).title, "T", "{start:.30}");
        }
        let wrong = feed.replace("<rss", "<?xml version=\"1.0\" encoding=\"UTF-16\"?><rss");
        assert_eq!(parse(&wrong).title, "T");
    }

    #[test]
    fn fr_7_feed_without_entries_has_no_audio() {
        let content = rss("<title>T</title>", "");
        assert_eq!(parse_feed(URL, content.as_bytes()), Err(LoadError::NoAudio));
    }

    #[test]
    fn fr_7_other_content_is_not_a_feed() {
        for content in [
            "",
            " \r\n\t",
            "text",
            "<html></html>",
            "{}",
            // The feed library also reads JSON Feed, which is neither RSS nor Atom.
            r#"{"version": "https://jsonfeed.org/version/1.1", "title": "T", "items": []}"#,
        ] {
            let result = parse_feed(URL, content.as_bytes());
            assert_eq!(result, Err(LoadError::NotAFeed), "{content:?}");
        }
    }

    #[test]
    fn fr_11_episodes_with_the_same_date_or_none_keep_the_feed_order() {
        let date = |day: u8| format!("<pubDate>{day} Dec 2026 08:00:00 GMT</pubDate>");
        let items = [
            ("a", String::new()),
            ("b", date(1)),
            ("c", date(2)),
            ("d", String::new()),
            ("e", date(2)),
        ]
        .map(|(title, date)| item(&format!("<title>{title}</title><guid>{title}</guid>{date}")))
        .concat();

        let podcast = parse(&rss("", &items));

        let titles: Vec<&str> = podcast.episodes.iter().map(|e| e.title.as_str()).collect();
        assert_eq!(titles, ["c", "e", "b", "a", "d"]);
    }

    /// An ID in `library.json` must be found again, so no library may start to replace these
    /// references, for example by a feature of `quick-xml` for HTML.
    #[test]
    fn episode_description_undeclared_references_in_an_id_and_a_title_stay() {
        let entry = item("<title>B&eacute;</title><guid>g&eacute;</guid>");
        let feed = rss("<title>A&eacute;</title>", &entry);
        let podcast = parse(&feed);
        assert_eq!(podcast.title, "A&eacute;");
        assert_eq!(podcast.episodes[0].title, "B&eacute;");
        assert_eq!(podcast.episodes[0].id, "g&eacute;");
        let feed = feed.replace("</guid>", "</guid><description>C&eacute;</description>");
        assert_eq!(description(&feed, "g&eacute;").as_deref(), Some("C\u{e9}"));
    }

    /// The description of the episode `id` in the feed `text`.
    fn description(text: &str, id: &str) -> Option<String> {
        parse_description(URL, text.as_bytes(), id).unwrap()
    }

    /// An RSS feed whose only episode is `e` with `content`.
    fn rss_entry(content: &str) -> String {
        rss(
            "<title>T</title>",
            &item(&format!("<guid>e</guid>{content}")),
        )
        .replace(
            "<rss ",
            "<rss xmlns:c=\"http://purl.org/rss/1.0/modules/content/\" ",
        )
    }

    /// An Atom feed whose only episode is `e` with `content`.
    fn atom_entry(content: &str) -> String {
        format!(
            "<feed xmlns=\"http://www.w3.org/2005/Atom\"><title>T</title><entry><id>e</id>\
             <link rel=\"enclosure\" type=\"audio/mpeg\" href=\"https://c.example/1.mp3\"/>\
             {content}</entry></feed>"
        )
    }

    #[test]
    fn episode_description_fr_9_entry_is_the_first_one_with_the_id() {
        let entry = |id: &str, text: &str| {
            item(&format!(
                "<guid>{id}</guid><description>{text}</description>"
            ))
        };
        let items = [entry("a", "1"), entry(" b ", "2"), entry("a", "3")].concat();
        let feed = rss("<description>Podcast</description>", &items);
        assert_eq!(description(&feed, "a").as_deref(), Some("1"));
        assert_eq!(description(&feed, "b").as_deref(), Some("2"));
        for id in ["", "c", "A", "Podcast"] {
            assert_eq!(description(&feed, id), None, "{id:?}");
        }
    }

    /// The first entry counts, also when only the second one has a description.
    #[test]
    fn episode_description_fr_9_first_entry_without_a_description_counts() {
        let first = item("<guid>e</guid>");
        let second = item("<guid>e</guid><description>text</description>");
        assert_eq!(description(&rss("", &(first + &second)), "e"), None);
    }

    /// The ID is then the audio URL, and a relative one belongs to the feed URL.
    #[test]
    fn episode_description_fr_9_entry_without_an_id_is_found_by_its_audio_url() {
        let audio = enclosure("/1.mp3", "audio/mpeg");
        let feed = rss(
            "",
            &format!("<item><description>text</description>{audio}</item>"),
        );
        let id = &parse(&feed).episodes[0].id;
        assert_eq!(id, "https://c.example/1.mp3");
        assert_eq!(description(&feed, id).as_deref(), Some("text"));
    }

    #[test]
    fn episode_description_fr_10_rss_uses_the_first_element_with_text() {
        let description = |content: &str| description(&rss_entry(content), "e");
        let short = "<description>short</description>";
        let long = "<c:encoded>long</c:encoded>";
        assert_eq!(
            description(&format!("{short}{long}")).as_deref(),
            Some("long")
        );
        assert_eq!(
            description(&format!("{long}{short}")).as_deref(),
            Some("long")
        );
        for empty in [
            "",
            "<c:encoded/>",
            "<c:encoded> \r\n </c:encoded>",
            "<c:encoded><![CDATA[<p> </p>]]></c:encoded>",
            "<c:encoded><![CDATA[<!-- x --><script>y</script>]]></c:encoded>",
        ] {
            let both = format!("{empty}{short}");
            assert_eq!(description(&both).as_deref(), Some("short"), "{empty}");
            assert_eq!(description(empty), None, "{empty}");
        }
        assert_eq!(description("<description/>"), None);
    }

    #[test]
    fn episode_description_fr_10_other_descriptions_are_not_used() {
        let feed = rss_entry("<itunes:summary>wrong</itunes:summary>").replace(
            "<rss ",
            "<rss xmlns:itunes=\"http://www.itunes.com/dtds/podcast-1.0.dtd\" ",
        );
        assert_eq!(description(&feed, "e"), None);
    }

    #[test]
    fn episode_description_fr_10_atom_uses_the_first_element_with_text() {
        let description = |content: &str| description(&atom_entry(content), "e");
        let summary = "<summary>short</summary>";
        for content in [
            "<content>long</content>",
            "<content type=\"html\">&lt;p&gt;long&lt;/p&gt;</content>",
            "<content type=\"xhtml\"><div xmlns=\"http://www.w3.org/1999/xhtml\">\
             <p>long</p></div></content>",
        ] {
            for both in [format!("{summary}{content}"), format!("{content}{summary}")] {
                assert_eq!(description(&both).as_deref(), Some("long"), "{both}");
            }
        }
        // The feed library rejects a whole feed for an empty text element.
        for empty in ["", "<content/>", "<content type=\"html\"> </content>"] {
            let both = format!("{empty}{summary}");
            assert_eq!(description(&both).as_deref(), Some("short"), "{empty}");
            assert_eq!(description(&format!("{empty}<summary/>")), None, "{empty}");
        }
    }

    #[test]
    fn episode_description_fr_10_xhtml_keeps_its_tags_and_characters() {
        let feed = atom_entry(
            "<content type=\"xhtml\"><div xmlns=\"http://www.w3.org/1999/xhtml\">\
             <p>A &amp; <b>B</b></p><ul><li>C</li></ul></div></content>",
        );
        assert_eq!(
            description(&feed, "e").as_deref(),
            Some("A & B\n\n\u{2022} C")
        );
    }

    /// The feed library replaces references twice in Atom when an escaped `<` is left.
    #[test]
    fn episode_description_fr_15_atom_references_are_replaced_once() {
        for content in [
            "<content type=\"html\">&amp;lt;b&amp;gt;&lt;p&gt;x&lt;/p&gt;</content>",
            "<content type=\"xhtml\"><div>&lt;b&gt;<p>x</p></div></content>",
            "<content type=\"xhtml\"><div><![CDATA[<b>]]><p>x</p></div></content>",
        ] {
            let text = description(&atom_entry(content), "e");
            assert_eq!(text.as_deref(), Some("<b>\n\nx"), "{content}");
        }
    }

    /// The feed library rejects a whole feed for these types.
    #[test]
    fn episode_description_fr_10_unknown_types_do_not_matter() {
        let feed = atom_entry("<content type=\"x\"/><summary type=\"y\">text</summary>");
        assert_eq!(description(&feed, "e").as_deref(), Some("text"));
    }

    #[test]
    fn episode_description_fr_10_description_of_the_podcast_is_not_used() {
        let items = item("<guid>e</guid>") + "<description>Podcast</description>";
        assert_eq!(description(&rss("", &items), "e"), None);
    }

    /// Markup in CDATA and escaped markup are the same description.
    #[test]
    fn episode_description_fr_10_cdata_and_escaped_text_are_equal() {
        for content in [
            "<![CDATA[<p>a &amp; b</p>c]]>",
            "&lt;p&gt;a &amp;amp; b&lt;/p&gt;c",
        ] {
            let feed = rss_entry(&format!("<description>{content}</description>"));
            assert_eq!(
                description(&feed, "e").as_deref(),
                Some("a & b\n\nc"),
                "{content}"
            );
        }
    }

    #[test]
    fn episode_description_fr_7_other_content_is_not_a_feed() {
        for content in ["", " \r\n\t", "text", "<html></html>", "{}"] {
            let result = parse_description(URL, content.as_bytes(), "e");
            assert_eq!(result, Err(LoadError::NotAFeed), "{content:?}");
        }
    }

    /// Subscribing must not depend on elements that only the description needs.
    #[test]
    fn episode_description_descriptions_do_not_matter_for_subscribing() {
        for content in [
            "<summary/>",
            "<summary type=\"x\">a</summary>",
            "<content type=\"x\"/>",
        ] {
            assert_eq!(parse(&atom_entry(content)).episodes[0].id, "e", "{content}");
        }
    }
}
