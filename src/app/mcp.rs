//! The tools of the MCP server (mcp-server FR-16 to FR-24): what a call of an AI client does.
//!
//! Every tool checks its arguments first, so that an error has changed nothing (FR-20).

use ratatui::widgets::ListState;
use serde_json::{Map, Value, json};

use super::App;
use super::ui::{Dialog, Input};
use crate::feed::feed_url;
use crate::library::{Item, player_format};
use crate::queue::DownloadState;
use crate::text::Texts;
use crate::widgets::{clean, select_up_to};
use crate::{Action, ItemKey, Language, PlayerSettings, ToolCall, Track, TrackSource};

type Arguments = Map<String, Value>;

/// The result of a tool with the actions that it starts, or the line of its error.
type Outcome = Result<(Value, Vec<Action>), String>;

/// The outcome of a tool that has finished its work (FR-19).
fn done(actions: Vec<Action>) -> Outcome {
    Ok((json!({"status": "done"}), actions))
}

/// The outcome of a tool whose work goes on in the background (FR-19).
fn started(actions: Vec<Action>) -> Outcome {
    Ok((json!({"status": "started"}), actions))
}

/// The texts of the error lines, which are always English.
fn english() -> &'static Texts {
    Language::En.texts()
}

impl App {
    /// Runs a tool and answers the client.
    pub(super) fn call_tool(&mut self, call: ToolCall) -> Vec<Action> {
        let outcome = self.run_tool(&call.name, &call.arguments);
        let (answer, actions) = match outcome {
            Ok((result, actions)) => (Ok(result.to_string()), actions),
            Err(line) => (Err(clean(&line)), Vec::new()),
        };
        // It fails when the client has gone, and then nobody needs the answer.
        let _ = call.reply.send(answer);
        actions
    }

    fn run_tool(&mut self, name: &str, arguments: &Arguments) -> Outcome {
        if let Some(result) = self.reading_tool(name, arguments) {
            return result.map(|result| (result, Vec::new()));
        }
        self.playback_tool(name, arguments)
            .or_else(|| self.adding_tool(name, arguments))
            .or_else(|| self.list_tool(name, arguments))
            .or_else(|| self.removing_tool(name, arguments))
            .unwrap_or_else(|| Err(format!("Unknown tool: {name}")))
    }

    /// Runs the tool `name` if it only reads (FR-16).
    fn reading_tool(&self, name: &str, arguments: &Arguments) -> Option<Result<Value, String>> {
        Some(match name {
            "get_status" => Ok(self.status()),
            "list_podcasts" => Ok(self.podcasts()),
            "list_episodes" => self.episodes(arguments),
            "list_tracks" => self.tracks(arguments),
            "list_downloads" => self.downloads(arguments),
            "list_my_lists" => Ok(self.lists()),
            "list_my_list_items" => self.list_items(arguments),
            _ => return None,
        })
    }

    fn status(&self) -> Value {
        let playing = self.core.player().loaded().map(|loaded| {
            json!({
                "item": item_text(&loaded.item),
                "title": self.core.title(&loaded.item),
                "paused": loaded.paused,
                "position": loaded.position,
                "length": loaded.length,
            })
        });
        let PlayerSettings {
            speed,
            volume,
            muted,
        } = self.core.library().player;
        json!({
            "playing": playing,
            "volume": volume,
            "muted": muted,
            "speed": f64::from(speed) / 10.0,
            "message": self.ui.message.as_ref().map(|(text, _)| text),
        })
    }

    fn podcasts(&self) -> Value {
        let podcasts = self.core.library().podcasts.iter().map(|podcast| {
            json!({
                "url": podcast.url,
                "title": podcast.title,
                "episodes": podcast.episodes.len(),
                "new": podcast.episodes.iter().filter(|e| e.state.new).count(),
            })
        });
        json!({"podcasts": podcasts.collect::<Vec<_>>()})
    }

    fn episodes(&self, arguments: &Arguments) -> Result<Value, String> {
        let podcast = &self.core.library().podcasts[self.find_podcast(arguments)?];
        let episodes = podcast.episodes.iter().collect();
        page(arguments, "episodes", episodes, |episode| {
            let mut row = self.playable(&podcast.item(episode));
            row["published"] = json!(episode.published);
            row["new"] = json!(episode.state.new);
            row
        })
    }

    fn tracks(&self, arguments: &Arguments) -> Result<Value, String> {
        let tracks = self.core.library().tracks.iter().map(Track::item);
        page(arguments, "tracks", tracks.collect(), |i| self.playable(&i))
    }

    fn downloads(&self, arguments: &Arguments) -> Result<Value, String> {
        let listed = self.core.listed_downloads();
        page(arguments, "downloads", listed, |i| self.download(&i))
    }

    fn lists(&self) -> Value {
        let lists = self.core.library().lists.iter();
        let lists = lists.map(|list| json!({"name": list.name, "items": list.items.len()}));
        json!({"lists": lists.collect::<Vec<_>>()})
    }

    fn list_items(&self, arguments: &Arguments) -> Result<Value, String> {
        let library = self.core.library();
        let list = &library.lists[self.find_list(arguments, "list")?];
        let items = list.items.iter().filter_map(|key| library.item(key));
        page(arguments, "items", items.collect(), |i| self.playable(&i))
    }

    /// The keys that every row of an item has.
    fn row(&self, item: &Item) -> Value {
        let state = match self.core.download_state(&item.key) {
            _ if item.state.file.is_some() => "downloaded",
            None => "none",
            Some(DownloadState::Queued) => "queued",
            Some(DownloadState::Running { .. }) => "downloading",
            Some(DownloadState::Failed) => "failed",
        };
        json!({"item": item_text(&item.key), "title": item.title, "state": state})
    }

    /// The row of `item` with the position where it goes on.
    fn playable(&self, item: &Item) -> Value {
        let mut row = self.row(item);
        row["position"] = json!(item.state.position);
        row
    }

    /// The row of `item` in the Downloads tab. The size is `null` while it is unknown.
    fn download(&self, item: &Item) -> Value {
        let (received, size) = match self.core.download_state(&item.key) {
            _ if item.state.file.is_some() => (item.state.size.unwrap_or(0), item.state.size),
            Some(DownloadState::Running { received, total }) => (received, total),
            _ => (0, None),
        };
        let mut row = self.row(item);
        row["received"] = json!(received);
        row["size"] = json!(size);
        row
    }

    /// Runs the tool `name` if it changes the player.
    fn playback_tool(&mut self, name: &str, arguments: &Arguments) -> Option<Outcome> {
        Some(match name {
            "play" => self.play_tool(arguments),
            "pause" => self.set_paused(true),
            "resume" => self.set_paused(false),
            "seek" => self.seek_tool(arguments),
            "set_volume" => self.set_volume_tool(arguments),
            "set_muted" => self.set_muted_tool(arguments),
            "set_speed" => self.set_speed_tool(arguments),
            _ => return None,
        })
    }

    fn play_tool(&mut self, arguments: &Arguments) -> Outcome {
        let item = self.find_item(arguments)?;
        let mut name = None;
        if arguments.get("list").is_some_and(|list| !list.is_null()) {
            let (list, _) = self.find_listed(arguments, &item)?;
            name = Some(self.core.library().lists[list].name.clone());
        }
        self.start_item(item, |app, item| app.core.play(item, name))
    }

    /// Lets `start` play or download `item`. That goes on in the background unless the item is
    /// downloaded.
    fn start_item(
        &mut self,
        item: ItemKey,
        start: impl FnOnce(&mut Self, ItemKey) -> Vec<Action>,
    ) -> Outcome {
        let found = self.core.library().item(&item);
        let is_downloaded = found.is_some_and(|item| item.state.file.is_some());
        let actions = start(self, item);
        if is_downloaded {
            done(actions)
        } else {
            started(actions)
        }
    }

    fn set_paused(&mut self, paused: bool) -> Outcome {
        let loaded = self.core.player().loaded();
        let loaded = loaded.ok_or(english().nothing_is_playing)?;
        if loaded.paused == paused {
            return done(Vec::new());
        }
        done(self.core.toggle_pause())
    }

    fn seek_tool(&mut self, arguments: &Arguments) -> Outcome {
        // More than 100 years could overflow where seconds are added later.
        let position = arguments.get("position").and_then(Value::as_u64);
        let position = position.filter(|position| u32::try_from(*position).is_ok());
        let position = position.ok_or("position must be a whole number of seconds from 0")?;
        if self.core.player().loaded().is_none() {
            return Err(english().nothing_is_playing.to_owned());
        }
        done(self.core.seek(|_| position))
    }

    fn set_volume_tool(&mut self, arguments: &Arguments) -> Outcome {
        let volume = arguments.get("volume").and_then(player_format::volume);
        let volume = volume.ok_or("volume must be 0 to 100 in steps of 5")?;
        done(self.core.set_volume(volume, false))
    }

    fn set_muted_tool(&mut self, arguments: &Arguments) -> Outcome {
        let muted = arguments.get("muted").and_then(Value::as_bool);
        let muted = muted.ok_or("muted must be true or false")?;
        let player = self.core.library().player;
        if player.muted == muted {
            return done(Vec::new());
        }
        done(self.core.set_volume(player.volume, muted))
    }

    fn set_speed_tool(&mut self, arguments: &Arguments) -> Outcome {
        let speed = arguments.get("speed").and_then(player_format::speed);
        let speed = speed.ok_or("speed must be 0.5 to 2.0 in steps of 0.1")?;
        done(self.core.set_speed(speed))
    }

    /// Runs the tool `name` if it adds or downloads something.
    fn adding_tool(&mut self, name: &str, arguments: &Arguments) -> Option<Outcome> {
        Some(match name {
            "add_podcast" => self.add_podcast_tool(arguments),
            "add_tracks" => self.add_tracks_tool(arguments),
            "download" => self.download_tool(arguments),
            "check_updates" => self.check_updates_tool(),
            _ => return None,
        })
    }

    fn add_podcast_tool(&mut self, arguments: &Arguments) -> Outcome {
        let text = text(arguments, "url")?.trim();
        let url = feed_url(text).ok_or_else(|| (english().invalid_feed_url)(text))?;
        let mut podcasts = self.core.library().podcasts.iter();
        if let Some(podcast) = podcasts.find(|podcast| podcast.url == url) {
            return Err((english().already_subscribed)(&podcast.title));
        }
        started(self.load_feed(url))
    }

    fn add_tracks_tool(&mut self, arguments: &Arguments) -> Outcome {
        let url = text(arguments, "url")?.trim();
        let source = TrackSource::parse(url);
        let source = source.ok_or_else(|| (english().invalid_youtube_url)(url))?;
        started(self.load_tracks(url, source))
    }

    fn download_tool(&mut self, arguments: &Arguments) -> Outcome {
        let item = self.find_item(arguments)?;
        self.start_item(item, |app, item| app.core.request_download(item))
    }

    fn check_updates_tool(&mut self) -> Outcome {
        if self.core.library().podcasts.is_empty() {
            return Err(english().no_podcasts.to_owned());
        }
        started(self.core.start_check(true))
    }

    /// Runs the tool `name` if it creates or changes a my list without removing anything.
    fn list_tool(&mut self, name: &str, arguments: &Arguments) -> Option<Outcome> {
        Some(match name {
            "create_list" => self.create_list_tool(arguments),
            "rename_list" => self.rename_list_tool(arguments),
            "add_to_list" => self.add_to_list_tool(arguments),
            "move_in_list" => self.move_in_list_tool(arguments),
            _ => return None,
        })
    }

    fn create_list_tool(&mut self, arguments: &Arguments) -> Outcome {
        let name = self.free_name(arguments, "name", None)?;
        // The name is free, so there is no error.
        let actions = self.core.create_list(name).err().unwrap_or_default();
        self.close_dialog();
        done(actions)
    }

    fn rename_list_tool(&mut self, arguments: &Arguments) -> Outcome {
        let list = self.find_list(arguments, "name")?;
        let name = self.free_name(arguments, "new_name", Some(list))?;
        // The name is free, so there is no error.
        let actions = self.core.rename_list(list, name).err().unwrap_or_default();
        self.close_dialog();
        done(actions)
    }

    fn add_to_list_tool(&mut self, arguments: &Arguments) -> Outcome {
        let item = self.find_item(arguments)?;
        let index = self.find_list(arguments, "list")?;
        let list = &self.core.library().lists[index];
        if list.items.contains(&item) {
            return Err((english().already_in)(&list.name));
        }
        self.core.add_to_list(item, index);
        done(Vec::new())
    }

    fn move_in_list_tool(&mut self, arguments: &Arguments) -> Outcome {
        let item = self.find_item(arguments)?;
        let (list, mut index) = self.find_listed(arguments, &item)?;
        let count = self.core.library().lists[list].items.len();
        let position = arguments.get("position").and_then(Value::as_u64);
        let position = position.and_then(|position| usize::try_from(position).ok());
        let target = position.filter(|position| (1..=count).contains(position));
        let target = target.ok_or_else(|| format!("position must be 1 to {count}"))? - 1;
        let selected = self.ui.selected_item(&self.core);
        let step = if index < target { 1 } else { -1 };
        while index != target
            && let Some(moved) = self.core.move_item(list, index, step)
        {
            index = moved;
        }
        self.reselect_item(selected);
        done(Vec::new())
    }

    /// Runs the tool `name` if it removes something.
    fn removing_tool(&mut self, name: &str, arguments: &Arguments) -> Option<Outcome> {
        Some(match name {
            "remove_podcast" => self.remove_podcast_tool(arguments),
            "remove_track" => self.remove_track_tool(arguments),
            "remove_list" => self.remove_list_tool(arguments),
            "remove_from_list" => self.remove_from_list_tool(arguments),
            _ => return None,
        })
    }

    fn remove_podcast_tool(&mut self, arguments: &Arguments) -> Outcome {
        let index = self.find_podcast(arguments)?;
        let actions = self.core.remove_podcast(index);
        if self.ui.podcasts.selected() == Some(index) {
            self.ui.episodes = None;
        }
        let count = self.core.library().podcasts.len();
        follow_removal(&mut self.ui.podcasts, index, count);
        self.close_dialog();
        done(actions)
    }

    fn remove_track_tool(&mut self, arguments: &Arguments) -> Outcome {
        let text = text(arguments, "item")?;
        let key = parse_item(text);
        let mut tracks = self.core.library().tracks.iter();
        let index = tracks.position(|track| Some(track.item().key) == key);
        let index = index.ok_or_else(|| format!("Unknown track: {text}"))?;
        let actions = self.core.remove_track(index);
        let count = self.core.library().tracks.len();
        follow_removal(&mut self.ui.tracks, index, count);
        self.close_dialog();
        done(actions)
    }

    fn remove_list_tool(&mut self, arguments: &Arguments) -> Outcome {
        let index = self.find_list(arguments, "name")?;
        let actions = self.core.remove_list(index);
        if self.ui.lists.selected() == Some(index) {
            self.ui.items = None;
        }
        let count = self.core.library().lists.len();
        follow_removal(&mut self.ui.lists, index, count);
        self.close_dialog();
        done(actions)
    }

    fn remove_from_list_tool(&mut self, arguments: &Arguments) -> Outcome {
        let item = self.find_item(arguments)?;
        let (list, _) = self.find_listed(arguments, &item)?;
        let selected = self.ui.selected_item(&self.core);
        let actions = self.core.remove_from_list(list, &item);
        self.reselect_item(selected);
        self.close_dialog();
        done(actions)
    }

    /// Selects `item` in the open my list again after its row may have moved. If it is gone, the
    /// row stays selected, as after `x`.
    fn reselect_item(&mut self, item: Option<ItemKey>) {
        let list = self.ui.selected_list(&self.core);
        if let (Some(item), Some(list), Some(state)) = (item, list, &mut self.ui.items) {
            let index = list.items.iter().position(|listed| *listed == item);
            let index = index.or(state.selected()).unwrap_or(0);
            select_up_to(state, index, list.items.len());
        }
    }

    /// Closes a dialog that asks about something in the lists, so that a key never confirms
    /// something else than it asked (FR-23).
    fn close_dialog(&mut self) {
        // No `_`, so that the compiler asks what a new dialog does.
        match self.ui.dialog {
            Some(
                Dialog::Confirm(_)
                | Dialog::ChooseList { .. }
                | Dialog::Input(Input::RenameList, _),
            ) => self.ui.dialog = None,
            Some(
                Dialog::Help
                | Dialog::Search { .. }
                | Dialog::Description { .. }
                | Dialog::Input(Input::Podcast | Input::NewList | Input::Track, _),
            )
            | None => {}
        }
    }

    /// The index of the subscribed podcast with the URL in the argument `podcast`.
    fn find_podcast(&self, arguments: &Arguments) -> Result<usize, String> {
        let url = text(arguments, "podcast")?;
        let mut podcasts = self.core.library().podcasts.iter();
        let index = podcasts.position(|podcast| podcast.url == url);
        index.ok_or_else(|| format!("Unknown podcast: {url}"))
    }

    /// The index of the my list with the name in the argument `key`.
    fn find_list(&self, arguments: &Arguments, key: &str) -> Result<usize, String> {
        let name = text(arguments, key)?;
        let mut lists = self.core.library().lists.iter();
        let index = lists.position(|list| list.name == name);
        index.ok_or_else(|| format!("Unknown list: {name}"))
    }

    /// The item of the library that the argument `item` names.
    fn find_item(&self, arguments: &Arguments) -> Result<ItemKey, String> {
        let text = text(arguments, "item")?;
        let item = parse_item(text).filter(|item| self.core.library().item(item).is_some());
        item.ok_or_else(|| format!("Unknown item: {text}"))
    }

    /// The index of the my list in the argument `list`, and the one of `item` in it.
    fn find_listed(&self, arguments: &Arguments, item: &ItemKey) -> Result<(usize, usize), String> {
        let index = self.find_list(arguments, "list")?;
        let list = &self.core.library().lists[index];
        let place = list.items.iter().position(|listed| listed == item);
        let place = place.ok_or_else(|| format!("Not in {}: {}", list.name, item_text(item)))?;
        Ok((index, place))
    }

    /// The trimmed name in the argument `key`, which no my list but the one at `own` has.
    fn free_name<'a>(
        &self,
        arguments: &'a Arguments,
        key: &str,
        own: Option<usize>,
    ) -> Result<&'a str, String> {
        let name = text(arguments, key)?.trim();
        if name.is_empty() {
            return Err("name must not be empty".to_owned());
        }
        let mut lists = self.core.library().lists.iter().enumerate();
        if lists.any(|(index, list)| list.name == name && Some(index) != own) {
            return Err((english().list_exists)(name));
        }
        Ok(name)
    }
}

/// The text in the argument `key`.
fn text<'a>(arguments: &'a Arguments, key: &str) -> Result<&'a str, String> {
    let text = arguments.get(key).and_then(Value::as_str);
    text.ok_or_else(|| format!("{key} must be a text"))
}

/// The part of `items` that the arguments `offset` and `limit` ask for, each one as `row` makes it,
/// under `key` in an object with the number of all items (FR-17).
fn page<T>(
    arguments: &Arguments,
    key: &str,
    items: Vec<T>,
    row: impl Fn(T) -> Value,
) -> Result<Value, String> {
    let number = |key, default| match arguments.get(key) {
        None | Some(Value::Null) => Some(default),
        Some(value) => usize::try_from(value.as_u64()?).ok(),
    };
    let offset = number("offset", 0).ok_or("offset must be a whole number from 0")?;
    let limit = number("limit", 50).filter(|limit| (1..=200).contains(limit));
    let limit = limit.ok_or("limit must be 1 to 200")?;
    let total = items.len();
    let rows: Vec<Value> = items
        .into_iter()
        .skip(offset)
        .take(limit)
        .map(row)
        .collect();
    Ok(json!({"total": total, key: rows}))
}

/// The text that names `item` for clients.
fn item_text(item: &ItemKey) -> String {
    match item {
        ItemKey::Episode { podcast, id } => format!("episode:{podcast} {id}"),
        ItemKey::Track { track } => format!("track:{track}"),
    }
}

/// Reads what [`item_text`] has written. A URL has no space, but the ID of an episode can have some.
fn parse_item(text: &str) -> Option<ItemKey> {
    if let Some(track) = text.strip_prefix("track:") {
        let track = track.to_owned();
        return Some(ItemKey::Track { track });
    }
    let (podcast, id) = text.strip_prefix("episode:")?.split_once(' ')?;
    let (podcast, id) = (podcast.to_owned(), id.to_owned());
    Some(ItemKey::Episode { podcast, id })
}

/// Keeps the selection of `list` on its item after the row `removed` has gone and `count` rows are
/// left. If it was the selected one, the row stays selected, as after `x`.
fn follow_removal(list: &mut ListState, removed: usize, count: usize) {
    let selected = list.selected().unwrap_or(0);
    select_up_to(list, selected - usize::from(removed < selected), count);
}

#[cfg(test)]
mod tests {
    use ratatui::layout::Size;
    use tokio::sync::oneshot;

    use super::*;
    use crate::{Config, Library};

    /// A client that disconnects while its call waits does no harm.
    #[test]
    fn mcp_server_fr_12_answer_to_a_client_that_has_gone_is_dropped() {
        let mut app = App::new(Size::new(80, 24), Config::default(), Library::default());
        let (reply, answer) = oneshot::channel();
        drop(answer);
        let actions = app.call_tool(ToolCall {
            name: "get_status".to_owned(),
            arguments: Map::new(),
            reply,
        });
        assert_eq!(actions, []);
    }

    fn episode(podcast: &str, id: &str) -> ItemKey {
        ItemKey::Episode {
            podcast: podcast.to_owned(),
            id: id.to_owned(),
        }
    }

    #[test]
    fn mcp_server_fr_16_item_texts_are_read_as_they_are_written() {
        let track = ItemKey::Track {
            track: "a-_1".to_owned(),
        };
        for (item, text) in [
            (track, "track:a-_1"),
            (episode("https://a/rss", "e1"), "episode:https://a/rss e1"),
            // The ID of an episode is any text.
            (
                episode("https://a/rss", " a  b\r\n"),
                "episode:https://a/rss  a  b\r\n",
            ),
            (
                episode("https://a/rss", "track:x"),
                "episode:https://a/rss track:x",
            ),
        ] {
            assert_eq!(item_text(&item), text);
            assert_eq!(parse_item(text), Some(item), "{text:?}");
        }
    }

    #[test]
    fn mcp_server_fr_16_other_texts_are_no_items() {
        for text in [
            "",
            " \t\r\n",
            "e1",
            "episode:",
            "episode:https://a/rss",
            "Track:a",
            " track:a",
            "podcast:https://a/rss e1",
        ] {
            assert_eq!(parse_item(text), None, "{text:?}");
        }
    }

    #[test]
    fn mcp_server_fr_17_page_has_the_asked_part_and_the_total() {
        let read = |arguments: Value| {
            let items = (0..60).collect();
            page(arguments.as_object().unwrap(), "n", items, |n: u64| {
                json!(n)
            })
        };
        let range = |start: u64, end: u64| {
            let rows: Vec<u64> = (start..end).collect();
            Ok(json!({"total": 60, "n": rows}))
        };
        assert_eq!(read(json!({})), range(0, 50));
        assert_eq!(read(json!({"offset": null, "limit": null})), range(0, 50));
        assert_eq!(read(json!({"offset": 58})), range(58, 60));
        assert_eq!(read(json!({"offset": u64::MAX, "limit": 200})), range(0, 0));
        for limit in [json!(0), json!(201), json!(1.5), json!("5")] {
            let error = Err("limit must be 1 to 200".to_owned());
            assert_eq!(read(json!({"limit": limit})), error);
        }
    }

    #[test]
    fn mcp_server_fr_22_selection_follows_a_removed_row() {
        for (selected, removed, count, expected) in [
            (2, 0, 4, 1),
            (2, 2, 4, 2),
            (2, 3, 4, 2),
            (4, 4, 4, 3),
            (0, 0, 0, 0),
        ] {
            let mut list = ListState::default().with_selected(Some(selected));
            follow_removal(&mut list, removed, count);
            assert_eq!(list.selected(), Some(expected), "{selected} {removed}");
        }
    }
}
