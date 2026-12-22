//! The tools that the MCP server offers (mcp-server FR-15 to FR-18), as clients see them.

use std::sync::Arc;

use rmcp::model::{Tool, ToolAnnotations};
use serde_json::{Map, Value, json};

/// What a tool does to the app, which gives its hints (FR-15).
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// It changes nothing.
    Reads,
    /// It changes something, but removes nothing.
    Changes,
    /// It removes something.
    Removes,
}

/// Every tool. `src/app/mcp.rs` runs them.
pub(super) fn all() -> Vec<Tool> {
    [reading(), playback(), adding(), lists(), removing()].concat()
}

fn reading() -> Vec<Tool> {
    let read = |name, description, required, properties| {
        tool(Kind::Reads, name, description, required, properties)
    };
    vec![
        read(
            "get_status",
            "Shows what is playing (null for nothing) with its position and length in seconds, the \
             volume, mute and speed, and the message in the status line of the app. Also tells how \
             work that a tool has started went on.",
            &[],
            json!({}),
        ),
        read(
            "list_podcasts",
            "Lists the subscribed podcasts with their feed URL, title, and numbers of episodes and \
             of new episodes.",
            &[],
            json!({}),
        ),
        read(
            "list_episodes",
            "Lists the episodes of a podcast, the newest first, a page at a time. `state` is \
             none, queued, downloading, failed or downloaded; `position` is where playback goes \
             on, in seconds.",
            &["podcast"],
            paged(json!({"podcast": podcast()})),
        ),
        read(
            "list_tracks",
            "Lists the tracks from YouTube Music, a page at a time.",
            &[],
            paged(json!({})),
        ),
        read(
            "list_downloads",
            "Lists the running, queued, failed and finished downloads, a page at a time. \
             `received` and `size` are in bytes.",
            &[],
            paged(json!({})),
        ),
        read(
            "list_my_lists",
            "Lists the my lists (playlists) of the user with their numbers of items.",
            &[],
            json!({}),
        ),
        read(
            "list_my_list_items",
            "Lists the episodes and tracks in a my list in playing order, a page at a time.",
            &["list"],
            paged(json!({"list": list()})),
        ),
    ]
}

fn playback() -> Vec<Tool> {
    let change = |name, description, required, properties| {
        tool(Kind::Changes, name, description, required, properties)
    };
    vec![
        change(
            "play",
            "Plays an episode or track from where it stopped. If it is not downloaded, the \
             download starts and it plays after that. With `list`, playback goes on with the next \
             items of that my list.",
            &["item"],
            json!({
                "item": item(),
                "list": text("The name of a my list that holds the item, to go on with its next items."),
            }),
        ),
        change("pause", "Pauses the playback.", &[], json!({})),
        change("resume", "Goes on with the paused item.", &[], json!({})),
        change(
            "seek",
            "Jumps to a position in the playing or paused item.",
            &["position"],
            json!({"position": number("The position from the start, in seconds.", 0, None)}),
        ),
        change(
            "set_volume",
            "Sets the volume and unmutes.",
            &["volume"],
            json!({"volume": number("In percent, a multiple of 5.", 0, Some(100))}),
        ),
        change(
            "set_muted",
            "Mutes or unmutes the sound and keeps the volume.",
            &["muted"],
            json!({"muted": {"type": "boolean", "description": "Whether the sound is muted."}}),
        ),
        change(
            "set_speed",
            "Sets the playback speed.",
            &["speed"],
            json!({"speed": {
                "type": "number",
                "description": "1.0 is the normal speed. In steps of 0.1.",
                "minimum": 0.5,
                "maximum": 2.0,
            }}),
        ),
    ]
}

fn adding() -> Vec<Tool> {
    let change = |name, description, required, properties| {
        tool(Kind::Changes, name, description, required, properties)
    };
    vec![
        change(
            "add_podcast",
            "Subscribes to a podcast. The feed loads in the background: see list_podcasts or the \
             message of get_status for the result.",
            &["url"],
            json!({"url": text("The http or https URL of an RSS or Atom feed.")}),
        ),
        change(
            "add_tracks",
            "Adds the track or all tracks of the playlist at a YouTube URL and downloads them, in \
             the background.",
            &["url"],
            json!({"url": text("The URL of a track or playlist on YouTube Music or YouTube.")}),
        ),
        change(
            "download",
            "Downloads an episode or track in the background. See list_downloads for the progress.",
            &["item"],
            json!({"item": item()}),
        ),
        change(
            "check_updates",
            "Checks the feeds of all podcasts for new episodes, in the background.",
            &[],
            json!({}),
        ),
    ]
}

fn lists() -> Vec<Tool> {
    let change = |name, description, required, properties| {
        tool(Kind::Changes, name, description, required, properties)
    };
    vec![
        change(
            "create_list",
            "Creates an empty my list.",
            &["name"],
            json!({"name": text("The name, which no other my list has.")}),
        ),
        change(
            "rename_list",
            "Renames a my list.",
            &["name", "new_name"],
            json!({"name": list(), "new_name": text("The new name, which no other my list has.")}),
        ),
        change(
            "add_to_list",
            "Adds an episode or track at the end of a my list.",
            &["list", "item"],
            json!({"list": list(), "item": item()}),
        ),
        change(
            "move_in_list",
            "Moves an item to another place in a my list. The others keep their order.",
            &["list", "item", "position"],
            json!({
                "list": list(),
                "item": item(),
                "position": number("The new place, counted from 1.", 1, None),
            }),
        ),
    ]
}

fn removing() -> Vec<Tool> {
    let remove = |name, description, required, properties| {
        tool(Kind::Removes, name, description, required, properties)
    };
    vec![
        remove(
            "remove_from_list",
            "Removes an item from a my list. If its podcast or track was removed before and no \
             other my list holds it, its audio file is deleted for good.",
            &["list", "item"],
            json!({"list": list(), "item": item()}),
        ),
        remove(
            "remove_podcast",
            "Unsubscribes from a podcast and deletes the downloaded audio files of its episodes \
             for good, except of those in a my list. The app does not ask the user.",
            &["podcast"],
            json!({"podcast": podcast()}),
        ),
        remove(
            "remove_track",
            "Removes a track and deletes its audio file for good, unless a my list holds it. The \
             app does not ask the user.",
            &["item"],
            json!({"item": text("The `item` text of the track, as list_tracks returns it.")}),
        ),
        remove(
            "remove_list",
            "Removes a my list. Audio files that only this list kept are deleted for good. The app \
             does not ask the user.",
            &["name"],
            json!({"name": list()}),
        ),
    ]
}

/// A tool whose arguments are the object `properties`.
fn tool(
    kind: Kind,
    name: &'static str,
    description: &'static str,
    required: &[&str],
    properties: Value,
) -> Tool {
    let schema = Map::from_iter([
        ("type".to_owned(), json!("object")),
        ("properties".to_owned(), properties),
        ("required".to_owned(), json!(required)),
    ]);
    let hints = ToolAnnotations::new()
        .read_only(kind == Kind::Reads)
        .destructive(kind == Kind::Removes);
    Tool::new(name, description, Arc::new(schema)).with_annotations(hints)
}

/// `properties` with the arguments that choose a page (FR-17).
fn paged(mut properties: Value) -> Value {
    properties["offset"] = number("How many entries to skip, 0 by default.", 0, None);
    properties["limit"] = number("The most entries to return, 50 by default.", 1, Some(200));
    properties
}

fn text(description: &str) -> Value {
    json!({"type": "string", "description": description})
}

fn number(description: &str, minimum: u32, maximum: Option<u32>) -> Value {
    let mut number = json!({"type": "integer", "description": description, "minimum": minimum});
    if let Some(maximum) = maximum {
        number["maximum"] = json!(maximum);
    }
    number
}

fn podcast() -> Value {
    text("The feed URL of the podcast, as list_podcasts returns it.")
}

fn item() -> Value {
    text("The `item` text of an episode or track, exactly as a reading tool returns it.")
}

fn list() -> Value {
    text("The name of the my list, as list_my_lists returns it.")
}
