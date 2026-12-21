//! The player: what is loaded, and its keys.

mod view;

use chrono::{DateTime, Utc};
use ratatui::crossterm::event::KeyCode;

use self::view::BAR_WIDTH;
use super::App;
use crate::text::Texts;
use crate::{Action, Event, ItemKey, PlayError, PlaybackCommand, PlayerSettings};

pub(super) use self::view::{bar_area, panel_height};

/// What plays, and how.
pub(super) struct Player {
    loaded: Option<Loaded>,
    /// The item to play when its download finishes.
    wanted: Option<ItemKey>,
    /// The name of the list that goes on when an item ends.
    playing_list: Option<String>,
    /// The ID of the next playback.
    next_id: u64,
}

/// The item that is playing or paused.
struct Loaded {
    id: u64,
    item: ItemKey,
    paused: bool,
    /// How many seeks were asked for.
    seeks: u64,
    /// In seconds.
    position: u64,
    /// In seconds. It is unknown until the file is open, and for some files also after that.
    length: Option<u64>,
    /// The last band levels of the sound meter, from the first of them on (charts FR-1).
    levels: Option<[f32; 16]>,
    /// The last samples of the waveform, empty before the first of them and while paused
    /// (player-wave FR-9).
    wave: Vec<f32>,
}

impl Player {
    /// Creates a player without a loaded item.
    pub(super) fn new() -> Self {
        Self {
            loaded: None,
            wanted: None,
            playing_list: None,
            next_id: 0,
        }
    }

    /// Follows the list `name` to its `new` name, or ends it as the playing list when it has none
    /// because it was removed.
    pub(super) fn list_renamed(&mut self, name: &str, new: Option<&str>) {
        if self.playing_list.as_deref() == Some(name) {
            self.playing_list = new.map(str::to_owned);
        }
    }

    /// Whether an item is loaded and not paused (about-tab FR-10).
    pub(super) fn is_playing(&self) -> bool {
        self.loaded.as_ref().is_some_and(|loaded| !loaded.paused)
    }

    /// The item that is playing or paused.
    pub(super) fn loaded_item(&self) -> Option<&ItemKey> {
        self.loaded.as_ref().map(|loaded| &loaded.item)
    }

    /// The loaded item if its playback has this `id`. Events of earlier ones can come late.
    fn loaded_as(&mut self, id: u64) -> Option<&mut Loaded> {
        self.loaded.as_mut().filter(|loaded| loaded.id == id)
    }
}

impl App {
    /// Handles `code` if it is a key of the player, and otherwise returns `None`.
    pub(super) fn handle_player_key(&mut self, code: KeyCode) -> Option<Vec<Action>> {
        Some(match code {
            KeyCode::Char(' ') => self.toggle_pause(),
            KeyCode::Char('h') | KeyCode::Left => self.seek(|position| position.saturating_sub(10)),
            KeyCode::Char('l') | KeyCode::Right => self.seek(|position| position + 30),
            _ => return self.handle_sound_key(code),
        })
    }

    /// Handles `code` if it is a key for the speed or the volume, which also work without an item.
    fn handle_sound_key(&mut self, code: KeyCode) -> Option<Vec<Action>> {
        let PlayerSettings {
            speed,
            volume,
            muted,
        } = self.library.player;
        Some(match code {
            KeyCode::Char('<') => self.set_speed((speed - 1).max(5)),
            KeyCode::Char('>') => self.set_speed((speed + 1).min(20)),
            KeyCode::Char('-') => self.set_volume(volume.saturating_sub(5), false),
            KeyCode::Char('+') => self.set_volume((volume + 5).min(100), false),
            KeyCode::Char('m') => self.set_volume(volume, !muted),
            _ => return None,
        })
    }

    fn toggle_pause(&mut self) -> Vec<Action> {
        let Some(loaded) = &mut self.player.loaded else {
            return Vec::new();
        };
        loaded.paused = !loaded.paused;
        loaded.wave.clear();
        if !loaded.paused {
            return vec![Action::Playback(PlaybackCommand::Resume)];
        }
        let mut actions = vec![Action::Playback(PlaybackCommand::Pause)];
        actions.extend(self.save_position());
        actions
    }

    /// Goes to the position that `target` makes of the current one, both in seconds.
    fn seek(&mut self, target: impl Fn(u64) -> u64) -> Vec<Action> {
        let Some(loaded) = &mut self.player.loaded else {
            return Vec::new();
        };
        let position = target(loaded.position);
        loaded.seeks += 1;
        loaded.position = position.min(loaded.length.unwrap_or(u64::MAX));
        // Not the limited position: the length is rounded down, and only the player knows the end.
        vec![Action::Playback(PlaybackCommand::Seek(position))]
    }

    fn set_speed(&mut self, speed: u8) -> Vec<Action> {
        self.library.player.speed = speed;
        self.change_loaded(PlaybackCommand::SetSpeed(speed))
    }

    /// Sets the kept level to `volume`, and mutes or unmutes.
    fn set_volume(&mut self, volume: u8, muted: bool) -> Vec<Action> {
        self.library.player.volume = volume;
        self.library.player.muted = muted;
        self.change_loaded(PlaybackCommand::SetVolume(self.sound_volume()))
    }

    /// The volume that the player gets: 0 while muted.
    fn sound_volume(&self) -> u8 {
        let PlayerSettings { volume, muted, .. } = self.library.player;
        if muted { 0 } else { volume }
    }

    /// Sends `command` if an item is loaded, and saves the changed player settings (FR-5).
    fn change_loaded(&self, command: PlaybackCommand) -> Vec<Action> {
        let loaded = self.player.loaded.iter();
        let mut actions: Vec<Action> = loaded.map(|_| Action::Playback(command.clone())).collect();
        actions.push(Action::SaveLibrary(self.library.clone()));
        actions
    }

    /// Plays `item`, after its download if it is not downloaded. The loaded item just goes on.
    ///
    /// The list with the name `list` becomes the playing list. `None` ends the playing list, unless
    /// `item` is loaded.
    pub(super) fn play(&mut self, item: ItemKey, list: Option<String>) -> Vec<Action> {
        self.player.wanted = None;
        let is_loaded = self.is_loaded(&item);
        if list.is_some() || !is_loaded {
            self.player.playing_list = list;
        }
        if is_loaded {
            return Vec::new();
        }
        self.download_and_play(item)
    }

    /// Plays the item after `item`, which has ended or failed, in the playing list.
    ///
    /// Does nothing while another item is loaded or waits for its download.
    pub(super) fn play_next(&mut self, item: &ItemKey) -> Vec<Action> {
        if self.player.loaded.is_some() || self.player.wanted.is_some() {
            return Vec::new();
        }
        let next = self.next_item(item).cloned();
        next.map_or_else(Vec::new, |next| self.download_and_play(next))
    }

    /// The item after `item` in the playing list.
    fn next_item(&self, item: &ItemKey) -> Option<&ItemKey> {
        let name = self.player.playing_list.as_ref()?;
        let list = self.library.lists.iter().find(|l| l.name == *name)?;
        let index = list.items.iter().position(|i| i == item)?;
        list.items.get(index + 1)
    }

    /// Plays `item`, which is not loaded, after its download if it is not downloaded.
    fn download_and_play(&mut self, item: ItemKey) -> Vec<Action> {
        let state = self.library.item(&item).map(|item| item.state);
        if state.is_some_and(|state| state.file.is_none()) {
            self.player.wanted = Some(item.clone());
            return self.request_download(item);
        }
        self.start_playing(item)
    }

    fn is_loaded(&self, item: &ItemKey) -> bool {
        self.player.loaded_item() == Some(item)
    }

    /// Plays `item` instead of the loaded one, if it is downloaded.
    fn start_playing(&mut self, item: ItemKey) -> Vec<Action> {
        let Some(state) = self.library.item(&item).map(|item| item.state.clone()) else {
            return Vec::new();
        };
        let Some(file) = state.file else {
            return Vec::new();
        };
        if let Some(state) = self.library.state_mut(&item) {
            state.new = false;
        }
        let save = self.save_position();
        let save = save.or_else(|| state.new.then(|| Action::SaveLibrary(self.library.clone())));
        let mut actions: Vec<Action> = save.into_iter().collect();
        let (speed, volume) = (self.library.player.speed, self.sound_volume());
        let player = &mut self.player;
        let id = player.next_id;
        player.next_id += 1;
        player.loaded = Some(Loaded {
            id,
            item,
            paused: false,
            seeks: 0,
            position: state.position,
            length: None,
            levels: None,
            wave: Vec::new(),
        });
        actions.push(Action::Playback(PlaybackCommand::Play {
            id,
            file,
            position: state.position,
            speed,
            volume,
        }));
        actions
    }

    /// Plays `item`, whose download has just finished, if that was the last request to play.
    pub(super) fn play_if_wanted(&mut self, item: ItemKey) -> Vec<Action> {
        if self.player.wanted.as_ref() != Some(&item) {
            return Vec::new();
        }
        self.player.wanted = None;
        self.start_playing(item)
    }

    /// Forgets the request to play `item` after its download, because there is none any more.
    ///
    /// Returns whether there was such a request.
    pub(super) fn forget_wanted(&mut self, item: &ItemKey) -> bool {
        let wanted = self.player.wanted.take_if(|wanted| wanted == item);
        wanted.is_some()
    }

    /// Stops `item` if it is loaded, and saves its position if it is still in the library.
    pub(super) fn stop(&mut self, item: &ItemKey) -> Vec<Action> {
        if !self.is_loaded(item) {
            return Vec::new();
        }
        let save = self.save_position();
        self.player.loaded = None;
        let stop = Action::Playback(PlaybackCommand::Stop);
        [stop].into_iter().chain(save).collect()
    }

    /// Writes the position of the loaded item to the library, and returns the action that saves it
    /// unless it is already saved.
    pub(super) fn save_position(&mut self) -> Option<Action> {
        let loaded = self.player.loaded.as_ref()?;
        let state = self.library.state_mut(&loaded.item)?;
        if state.position == loaded.position {
            return None;
        }
        state.position = loaded.position;
        Some(Action::SaveLibrary(self.library.clone()))
    }

    /// Handles what the audio player reports. Other events do nothing.
    pub(super) fn handle_playback_event(&mut self, event: Event) -> Vec<Action> {
        match event {
            Event::PlaybackProgress {
                id,
                seeks,
                position,
                length,
            } => self.playback_progress(id, seeks, position, length),
            Event::PlaybackEnded { id, time } => self.playback_ended(id, time),
            Event::PlaybackFailed { id, error } => self.playback_failed(id, &error),
            Event::SoundLevels { id, levels, wave } => {
                // Levels that were on their way when the user paused are not shown.
                if let Some(loaded) = self.player.loaded_as(id).filter(|l| !l.paused) {
                    loaded.levels = Some(levels);
                    loaded.wave = wave;
                }
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    /// Handles the news that the playback `id` has reached `position` after `seeks` seeks.
    fn playback_progress(
        &mut self,
        id: u64,
        seeks: u64,
        position: u64,
        length: Option<u64>,
    ) -> Vec<Action> {
        // In 10 seconds, the position moves by the speed in tenths.
        let interval = u64::from(self.library.player.speed);
        let loaded = self.player.loaded_as(id);
        let Some(loaded) = loaded.filter(|loaded| loaded.seeks == seeks) else {
            return Vec::new();
        };
        loaded.position = position;
        loaded.length = length;
        let saved = self.library.item(&loaded.item);
        let saved = saved.map_or(0, |item| item.state.position);
        if saved.abs_diff(position) < interval {
            return Vec::new();
        }
        self.save_position().into_iter().collect()
    }

    /// Handles the end of the file of the playback `id` at `time`.
    fn playback_ended(&mut self, id: u64, time: DateTime<Utc>) -> Vec<Action> {
        if self.player.loaded_as(id).is_none() {
            return Vec::new();
        }
        let Some(Loaded { item, .. }) = self.player.loaded.take() else {
            return Vec::new();
        };
        let Some(state) = self.library.state_mut(&item) else {
            return Vec::new();
        };
        state.position = 0;
        state.played_at = Some(time);
        let mut actions = vec![Action::SaveLibrary(self.library.clone())];
        actions.extend(self.play_next(&item));
        actions
    }

    /// Handles the failure of the playback `id`.
    fn playback_failed(&mut self, id: u64, error: &PlayError) -> Vec<Action> {
        let Some(loaded) = self.player.loaded_as(id) else {
            return Vec::new();
        };
        let item = loaded.item.clone();
        let save = self.save_position();
        self.player.loaded = None;
        let title = self.title(&item);
        let mut actions =
            self.show_error(|texts| (texts.cannot_play)(&title, &reason(texts, error)));
        actions.extend(save);
        if matches!(error, PlayError::NoDevice | PlayError::DeviceStopped) {
            // Every other item would fail too.
            self.player.playing_list = None;
        }
        actions.extend(self.play_next(&item));
        actions
    }

    /// Seeks to the share of the length that the cell at `column` of the progress bar stands for
    /// (easy-controls FR-13). Does nothing with an unknown length.
    pub(super) fn click_bar(&mut self, column: u16) -> Vec<Action> {
        let cell = u64::from(column.saturating_sub(self.hits.bar.x));
        let length = self.player.loaded.as_ref().and_then(|loaded| loaded.length);
        match bar_seek(cell, length) {
            Some(position) => self.seek(|_| position),
            None => Vec::new(),
        }
    }
}

/// Returns why an item cannot be played, in the language of `texts`.
fn reason(texts: &Texts, error: &PlayError) -> String {
    match error {
        PlayError::UnsupportedFormat => texts.unsupported_format.to_owned(),
        PlayError::FileNotFound => texts.file_not_found.to_owned(),
        PlayError::NoDevice => texts.no_audio_device.to_owned(),
        PlayError::DeviceStopped => texts.audio_device_stopped.to_owned(),
        PlayError::Other(message) => message.clone(),
    }
}

/// Returns the position in seconds that a click on the cell `cell` of the progress bar seeks to
/// (easy-controls FR-13): `cell / 20` of `length`, with the cells counted from 0 at the left and
/// the result rounded down. Returns `None` when the length is unknown.
fn bar_seek(cell: u64, length: Option<u64>) -> Option<u64> {
    let seconds = u128::from(length?) * u128::from(cell) / u128::from(BAR_WIDTH);
    // At most `length`, because `cell` is below `BAR_WIDTH`.
    u64::try_from(seconds).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn easy_controls_fr_13_click_seeks_to_the_share_of_its_cell() {
        for (cell, length, expected) in [
            (5, 2700, 675),
            (0, 2700, 0),
            (1, 2700, 135),
            (19, 2700, 2565),
            // 945.35 and 0.95 seconds, rounded down.
            (7, 2701, 945),
            (19, 1, 0),
            (10, 1, 0),
            (10, 2, 1),
            (19, u64::MAX, u64::MAX / 20 * 19 + 15 * 19 / 20),
        ] {
            assert_eq!(
                bar_seek(cell, Some(length)),
                Some(expected),
                "{cell}/{length}"
            );
        }
    }

    #[test]
    fn easy_controls_fr_13_click_does_nothing_without_a_length() {
        for cell in [0, 5, 19] {
            assert_eq!(bar_seek(cell, None), None, "{cell}");
        }
    }
}
