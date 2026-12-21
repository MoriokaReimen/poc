//! The player: what is loaded, and what changes it.

use chrono::{DateTime, Utc};

use super::Core;
use crate::app::notice::play_reason;
use crate::{Action, ItemKey, PlayError, PlaybackCommand, PlaybackEvent, PlayerSettings};

/// What plays, and how.
pub(in crate::app) struct Player {
    loaded: Option<Loaded>,
    /// The item to play when its download finishes.
    wanted: Option<ItemKey>,
    /// The name of the list that goes on when an item ends.
    playing_list: Option<String>,
    /// The ID of the next playback.
    next_id: u64,
}

/// The item that is playing or paused.
pub(in crate::app) struct Loaded {
    id: u64,
    pub(in crate::app) item: ItemKey,
    pub(in crate::app) paused: bool,
    /// How many seeks were asked for.
    seeks: u64,
    /// In seconds.
    pub(in crate::app) position: u64,
    /// In seconds. It is unknown until the file is open, and for some files also after that.
    pub(in crate::app) length: Option<u64>,
    /// The last band levels of the sound meter, from the first of them on (charts FR-1).
    pub(in crate::app) levels: Option<[f32; 16]>,
    /// The last samples of the waveform, empty before the first of them and while paused
    /// (player-wave FR-9).
    pub(in crate::app) wave: Vec<f32>,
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

    /// What is loaded, and where it is.
    pub(in crate::app) fn loaded(&self) -> Option<&Loaded> {
        self.loaded.as_ref()
    }

    /// The item that is playing or paused.
    pub(in crate::app) fn loaded_item(&self) -> Option<&ItemKey> {
        self.loaded.as_ref().map(|loaded| &loaded.item)
    }

    /// The loaded item if its playback has this `id`. Events of earlier ones can come late.
    fn loaded_as(&mut self, id: u64) -> Option<&mut Loaded> {
        self.loaded.as_mut().filter(|loaded| loaded.id == id)
    }
}

impl Core {
    /// Pauses or goes on with the loaded item.
    pub(in crate::app) fn toggle_pause(&mut self) -> Vec<Action> {
        let Some(loaded) = &mut self.player.loaded else {
            return Vec::new();
        };
        loaded.paused = !loaded.paused;
        loaded.wave.clear();
        if !loaded.paused {
            return vec![Action::Playback(PlaybackCommand::Resume)];
        }
        self.save_position();
        vec![Action::Playback(PlaybackCommand::Pause)]
    }

    /// Goes to the position that `target` makes of the current one, both in seconds.
    pub(in crate::app) fn seek(&mut self, target: impl Fn(u64) -> u64) -> Vec<Action> {
        let Some(loaded) = &mut self.player.loaded else {
            return Vec::new();
        };
        let position = target(loaded.position);
        loaded.seeks += 1;
        loaded.position = position.min(loaded.length.unwrap_or(u64::MAX));
        // Not the limited position: the length is rounded down, and only the player knows the end.
        vec![Action::Playback(PlaybackCommand::Seek(position))]
    }

    /// Sets the speed, in tenths.
    pub(in crate::app) fn set_speed(&mut self, speed: u8) -> Vec<Action> {
        self.library.player.speed = speed;
        self.change_loaded(PlaybackCommand::SetSpeed(speed))
    }

    /// Sets the kept level to `volume`, and mutes or unmutes.
    pub(in crate::app) fn set_volume(&mut self, volume: u8, muted: bool) -> Vec<Action> {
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
    fn change_loaded(&mut self, command: PlaybackCommand) -> Vec<Action> {
        self.request_save();
        let loaded = self.player.loaded.iter();
        loaded.map(|_| Action::Playback(command.clone())).collect()
    }

    /// Plays `item`, after its download if it is not downloaded. The loaded item just goes on.
    ///
    /// The list with the name `list` becomes the playing list. `None` ends the playing list, unless
    /// `item` is loaded.
    pub(in crate::app) fn play(&mut self, item: ItemKey, list: Option<String>) -> Vec<Action> {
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
        self.save_position();
        if state.new {
            self.request_save();
        }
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
        vec![Action::Playback(PlaybackCommand::Play {
            id,
            file,
            position: state.position,
            speed,
            volume,
        })]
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
        self.save_position();
        self.player.loaded = None;
        vec![Action::Playback(PlaybackCommand::Stop)]
    }

    /// Writes the position of the loaded item to the library, and asks to save it if it is new.
    pub(in crate::app) fn save_position(&mut self) {
        let Some(loaded) = &self.player.loaded else {
            return;
        };
        let state = self.library.state_mut(&loaded.item);
        if let Some(state) = state.filter(|state| state.position != loaded.position) {
            state.position = loaded.position;
            self.request_save();
        }
    }

    /// Handles what the audio player reports.
    pub(super) fn handle_playback_event(&mut self, event: PlaybackEvent) -> Vec<Action> {
        match event {
            PlaybackEvent::Progress {
                id,
                seeks,
                position,
                length,
            } => {
                self.playback_progress(id, seeks, position, length);
                Vec::new()
            }
            PlaybackEvent::Ended { id, time } => self.playback_ended(id, time),
            PlaybackEvent::Failed { id, error } => self.playback_failed(id, error),
            PlaybackEvent::SoundLevels { id, levels, wave } => {
                // Levels that were on their way when the user paused are not shown.
                if let Some(loaded) = self.player.loaded_as(id).filter(|l| !l.paused) {
                    loaded.levels = Some(levels);
                    loaded.wave = wave;
                }
                Vec::new()
            }
        }
    }

    /// Handles the news that the playback `id` has reached `position` after `seeks` seeks.
    fn playback_progress(&mut self, id: u64, seeks: u64, position: u64, length: Option<u64>) {
        // In 10 seconds, the position moves by the speed in tenths.
        let interval = u64::from(self.library.player.speed);
        let loaded = self.player.loaded_as(id);
        let Some(loaded) = loaded.filter(|loaded| loaded.seeks == seeks) else {
            return;
        };
        loaded.position = position;
        loaded.length = length;
        let saved = self.library.item(&loaded.item);
        let saved = saved.map_or(0, |item| item.state.position);
        if saved.abs_diff(position) >= interval {
            self.save_position();
        }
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
        self.request_save();
        self.play_next(&item)
    }

    /// Handles the failure of the playback `id`.
    fn playback_failed(&mut self, id: u64, error: PlayError) -> Vec<Action> {
        let Some(loaded) = self.player.loaded_as(id) else {
            return Vec::new();
        };
        let item = loaded.item.clone();
        self.save_position();
        self.player.loaded = None;
        let title = self.title(&item);
        if matches!(error, PlayError::NoDevice | PlayError::DeviceStopped) {
            // Every other item would fail too.
            self.player.playing_list = None;
        }
        let mut actions =
            self.fail(move |texts| (texts.cannot_play)(&title, &play_reason(texts, &error)));
        actions.extend(self.play_next(&item));
        actions
    }
}
