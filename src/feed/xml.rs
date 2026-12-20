//! Removes the elements of a feed that POC does not need.

use quick_xml::encoding::DecodingReader;
use quick_xml::events::{BytesStart, Event};
use quick_xml::name::{Namespace, ResolveResult};
use quick_xml::{NsReader, Reader, Result, Writer};

const ITUNES: ResolveResult = bound("http://www.itunes.com/dtds/podcast-1.0.dtd");
const MEDIA_RSS: ResolveResult = bound("http://search.yahoo.com/mrss/");

type XmlReader<'a> = NsReader<DecodingReader<&'a [u8]>>;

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
