//! Removes the elements of a feed that POC does not need, and collects the descriptions.

use html_escape::decode_html_entities;
use quick_xml::encoding::DecodingReader;
use quick_xml::escape::minimal_escape;
use quick_xml::events::{BytesStart, BytesText, Event};
use quick_xml::name::{Namespace, ResolveResult};
use quick_xml::{NsReader, Reader, Result, Writer};

const ATOM: ResolveResult = bound("http://www.w3.org/2005/Atom");
const RSS_1: ResolveResult = bound("http://purl.org/rss/1.0/");
const RSS_CONTENT: ResolveResult = bound("http://purl.org/rss/1.0/modules/content/");
const ITUNES: ResolveResult = bound("http://www.itunes.com/dtds/podcast-1.0.dtd");
const MEDIA_RSS: ResolveResult = bound("http://search.yahoo.com/mrss/");

type XmlReader<'a> = NsReader<DecodingReader<&'a [u8]>>;

/// The HTML of the two descriptions that an entry may have, the preferred one first. A missing one
/// is empty.
pub(super) type Descriptions = [String; 2];

/// The entries of a feed that were read so far.
#[derive(Default)]
struct Entries {
    descriptions: Vec<Descriptions>,
    /// The name of the element of the entry that is being read, `item` or `entry`.
    open: Option<&'static str>,
}

/// Returns the XML in `content` in UTF-8, without the elements that POC does not need.
///
/// `feed_rs` rejects a whole feed for an unknown value in some of those, such as the role of a
/// `podcast:person`.
pub(super) fn needed_elements(content: &[u8]) -> Result<Vec<u8>> {
    let mut reader = xml_reader(content.trim_ascii_start())?;
    let mut writer = Writer::new(Vec::new());
    while copy_next(&mut reader, &mut writer)? {}
    Ok(writer.into_inner())
}

/// Returns the same as [`needed_elements`], but with the index of its descriptions as the title of
/// each entry, and the descriptions of all entries.
///
/// The descriptions do not go through `feed_rs`, because it rejects a whole feed for an empty or
/// unknown one, and replaces the character references in some of them twice.
pub(super) fn with_descriptions(content: &[u8]) -> Result<(Vec<u8>, Vec<Descriptions>)> {
    let mut reader = xml_reader(content.trim_ascii_start())?;
    let mut writer = Writer::new(Vec::new());
    let mut entries = Entries::default();
    while copy_next_entry_part(&mut reader, &mut writer, &mut entries)? {}
    Ok((writer.into_inner(), entries.descriptions))
}

/// Does the same as [`copy_next`] for [`with_descriptions`].
fn copy_next_entry_part(
    reader: &mut XmlReader,
    writer: &mut Writer<Vec<u8>>,
    entries: &mut Entries,
) -> Result<bool> {
    let mut buffer = Vec::new();
    let (namespace, event) = reader.read_resolved_event_into(&mut buffer)?;
    match event {
        Event::Eof => return Ok(false),
        Event::Decl(_) => {}
        Event::Start(start) => {
            let is_needed = is_needed(&namespace, &start);
            let description = entries.description(&namespace, &start);
            entries.copy_start(start, is_needed, description, reader, writer)?;
        }
        Event::End(end) => {
            entries.end(end.local_name().as_ref());
            writer.write_event(Event::End(end))?;
        }
        event => writer.write_event(event)?,
    }
    Ok(true)
}

impl Entries {
    /// Returns the index in [`Descriptions`] of the element that begins with `start`, if it is a
    /// description of the open entry (episode-description FR-10).
    fn description(&self, namespace: &ResolveResult, start: &BytesStart) -> Option<usize> {
        let names = match self.open? {
            "item" => [(&RSS_CONTENT, "encoded"), (&RSS_1, "description")],
            _ => [(&ATOM, "content"), (&ATOM, "summary")],
        };
        // Without a namespace, an element is one of the format of the feed.
        let namespace = match namespace {
            ResolveResult::Unbound => names[1].0,
            namespace => namespace,
        };
        let element = (namespace, start.local_name().into_inner());
        names.iter().position(|name| *name == element)
    }

    /// Does the same as [`copy_start`], but reads a `description` with this index, leaves out the
    /// titles, and adds an entry if one begins.
    fn copy_start(
        &mut self,
        start: BytesStart,
        is_needed: bool,
        description: Option<usize>,
        reader: &mut XmlReader,
        writer: &mut Writer<Vec<u8>>,
    ) -> Result<()> {
        if let (Some(index), Some(entry)) = (description, self.descriptions.last_mut()) {
            entry[index] = read_html(reader)?;
            return Ok(());
        }
        let is_needed = is_needed && start.local_name().as_ref() != "title";
        copy_start(start.borrow(), is_needed, reader, writer)?;
        if is_needed {
            self.start(&start, writer)?;
        }
        Ok(())
    }

    /// Closes the open entry if `name` is the one of its element.
    fn end(&mut self, name: &str) {
        self.open = self.open.filter(|open| *open != name);
    }

    /// Adds an entry if `start`, which was just copied, begins one, and writes its title.
    fn start(&mut self, start: &BytesStart, writer: &mut Writer<Vec<u8>>) -> Result<()> {
        let open = match start.local_name().as_ref() {
            "item" => "item",
            "entry" => "entry",
            _ => return Ok(()),
        };
        // With the prefix of the entry, the title is in the same namespace.
        let name = start.name();
        let prefix = name.as_ref().strip_suffix(open).unwrap_or_default();
        let index = self.descriptions.len().to_string();
        writer
            .create_element(format!("{prefix}title"))
            .write_text_content(BytesText::new(&index))?;
        self.descriptions.push(Descriptions::default());
        self.open = Some(open);
        Ok(())
    }
}

/// Returns the content of the element whose start was just read as HTML.
///
/// Usually it is one text that holds the HTML. In XHTML, the elements are part of the XML.
fn read_html(reader: &mut XmlReader) -> Result<String> {
    let mut html = String::new();
    let mut buffer = Vec::new();
    let mut depth = 0;
    loop {
        buffer.clear();
        let event = reader.read_event_into(&mut buffer)?;
        let is_xhtml = depth > 0;
        match event {
            Event::Eof => break,
            Event::End(_) if !is_xhtml => break,
            Event::Start(_) => depth += 1,
            Event::End(_) => depth -= 1,
            _ => {}
        }
        push_html(&mut html, &event, is_xhtml);
    }
    Ok(html)
}

/// Adds `event` to `html`.
fn push_html(html: &mut String, event: &Event, is_xhtml: bool) {
    match event {
        Event::Start(tag) => html.extend(["<", tag.local_name().as_ref(), ">"]),
        Event::End(tag) => html.extend(["</", tag.local_name().as_ref(), ">"]),
        Event::Text(text) => html.push_str(text),
        Event::CData(text) if is_xhtml => html.push_str(&minimal_escape(&**text)),
        Event::CData(text) => html.push_str(text),
        Event::GeneralRef(name) => push_reference(html, name, is_xhtml),
        _ => {}
    }
}

/// Adds the reference `name` to `html`. It stays in XHTML, because it is part of the HTML there.
/// Elsewhere it is part of the XML around the HTML, and becomes its character.
fn push_reference(html: &mut String, name: &str, is_xhtml: bool) {
    let reference = format!("&{name};");
    if is_xhtml {
        html.push_str(&reference);
    } else {
        html.push_str(&decode_html_entities(&reference));
    }
}

/// Copies the next part of the XML if it is needed, and returns whether there was one.
fn copy_next(reader: &mut XmlReader, writer: &mut Writer<Vec<u8>>) -> Result<bool> {
    let mut buffer = Vec::new();
    let (namespace, event) = reader.read_resolved_event_into(&mut buffer)?;
    match event {
        Event::Eof => return Ok(false),
        // The output is in UTF-8, whatever the declaration says.
        Event::Decl(_) => {}
        Event::Start(start) => {
            let is_needed = is_needed(&namespace, &start);
            copy_start(start, is_needed, reader, writer)?;
        }
        event => writer.write_event(event)?,
    }
    Ok(true)
}

/// Copies the start of a needed element, or the whole element if it is a title. Skips the whole
/// element if it is not needed.
fn copy_start(
    start: BytesStart,
    is_needed: bool,
    reader: &mut XmlReader,
    writer: &mut Writer<Vec<u8>>,
) -> Result<()> {
    if !is_needed {
        reader.read_to_end_into(start.name(), &mut Vec::new())?;
        return Ok(());
    }
    let is_title = start.local_name().as_ref() == "title";
    writer.write_event(Event::Start(start))?;
    if is_title {
        copy_to_end(reader, writer)?;
    }
    Ok(())
}

fn xml_reader(content: &[u8]) -> Result<XmlReader<'_>> {
    let mut input = DecodingReader::new(content);
    // A reader of its own finds the encoding, because `set_encoding` panics after the first bytes.
    let mut first_reader = Reader::from_reader(DecodingReader::new(content));
    if let Event::Decl(declaration) = first_reader.read_event_into(&mut Vec::new())?
        && let Some(encoding) = declaration.encoder()
        && encoding.is_ascii_compatible()
    {
        input.set_encoding(encoding);
    }
    let mut reader = NsReader::from_reader(input);
    reader.config_mut().expand_empty_elements = true;
    Ok(reader)
}

/// Copies the rest of the element whose start was just read. A title may hold any markup.
fn copy_to_end(reader: &mut XmlReader, writer: &mut Writer<Vec<u8>>) -> Result<()> {
    let mut buffer = Vec::new();
    let mut depth = 1;
    while depth > 0 {
        buffer.clear();
        let event = reader.read_event_into(&mut buffer)?;
        match event {
            Event::Eof => break,
            Event::Start(_) => depth += 1,
            Event::End(_) => depth -= 1,
            _ => {}
        }
        writer.write_event(event)?;
    }
    Ok(())
}

/// Whether [`parse_feed`](super::parse_feed) needs the element that begins with `start`, if not its content.
fn is_needed(namespace: &ResolveResult, start: &BytesStart) -> bool {
    let name = start.local_name();
    match namespace {
        // `feed_rs` would take an element with an undeclared prefix for one of RSS.
        ResolveResult::Unknown(_) => false,
        namespace if *namespace == ITUNES => false,
        namespace if *namespace == MEDIA_RSS => matches!(name.as_ref(), "group" | "content"),
        _ => matches!(
            name.as_ref(),
            "rss"
                | "RDF"
                | "feed"
                | "channel"
                | "item"
                | "entry"
                | "title"
                | "guid"
                | "id"
                | "pubDate"
                | "date"
                | "published"
                | "updated"
                | "enclosure"
                | "link"
        ),
    }
}

const fn bound(namespace: &'static str) -> ResolveResult<'static> {
    ResolveResult::Bound(Namespace(namespace))
}
