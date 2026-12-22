//! The YouTube Music tab: the tracks, and adding and removing them.

use ratatui::Frame;
use ratatui::crossterm::event::KeyCode;
use ratatui::layout::Rect;

use super::App;
use super::core::Core;
use super::ui::{Confirm, Dialog, Input, Ui};
use crate::widgets::{PANEL_MARGIN, clean, list, select_up_to, track_row, visible_rows};
use crate::{Action, Track, TrackSource};

impl App {
    /// Handles a key of the YouTube Music tab while no dialog is open.
    pub(super) fn handle_tracks_key(&mut self, code: KeyCode) -> Vec<Action> {
        let item = self
            .ui
            .selected_track(&self.core)
            .map(|track| track.item().key);
        match (code, item) {
            (KeyCode::Char('a'), _) => {
                self.ui.dialog = Some(Dialog::Input(Input::Track, String::new()));
            }
            (KeyCode::Char('x'), Some(_)) => {
                self.ui.dialog = Some(Dialog::Confirm(Confirm::RemoveTrack));
            }
            (KeyCode::Enter | KeyCode::Char('d' | 'p'), Some(item)) => {
                return self.handle_item_key(code, item, None);
            }
            _ => self.ui.move_selection(&self.core, code),
        }
        Vec::new()
    }

    /// Handles `Enter` in the dialog for a YouTube URL, with the trimmed input.
    pub(super) fn submit_track_url(&mut self, url: &str) -> Vec<Action> {
        if url.is_empty() {
            return Vec::new();
        }
        let Some(source) = TrackSource::parse(url) else {
            let url = url.to_owned();
            return self.show_error(move |texts| (texts.invalid_youtube_url)(&url));
        };
        self.ui.dialog = None;
        self.load_tracks(url, source)
    }

    /// Starts loading the tracks of `source`, which `url` names.
    pub(super) fn load_tracks(&mut self, url: &str, source: TrackSource) -> Vec<Action> {
        self.show_loading(url);
        vec![Action::LoadTracks {
            url: url.to_owned(),
            source,
        }]
    }

    /// Removes the selected track with its download and file, unless it is in a list.
    pub(super) fn remove_selected_track(&mut self) -> Vec<Action> {
        let index = self.ui.tracks.selected().unwrap_or(0);
        let actions = self.core.remove_track(index);
        select_up_to(&mut self.ui.tracks, index, self.core.library().tracks.len());
        actions
    }
}

impl Ui {
    /// The track that is selected in the YouTube Music tab.
    fn selected_track<'a>(&self, core: &'a Core) -> Option<&'a Track> {
        core.library().tracks.get(self.tracks.selected()?)
    }

    /// The title of the selected track, or an empty text without one.
    pub(super) fn selected_title<'a>(&self, core: &'a Core) -> &'a str {
        self.selected_track(core).map_or("", |track| &track.title)
    }

    /// Draws the YouTube Music tab. There must be a track.
    pub(super) fn draw_tracks(&mut self, core: &Core, frame: &mut Frame, area: Rect) {
        let text_width = usize::from(area.width - PANEL_MARGIN);
        let tracks = &core.library().tracks;
        let rows = visible_rows(tracks, &self.tracks, area.height, |track| {
            let state = self.state_text(core, &track.item()).unwrap_or_default();
            track_row(&clean(&track.title), &state, text_width)
        });
        let list = list(self.texts.youtube_music, rows, self.theme);
        frame.render_stateful_widget(list, area, &mut self.tracks);
    }
}
