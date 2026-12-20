//! The YouTube Music tab: the tracks, and adding and removing them.

use ratatui::Frame;
use ratatui::crossterm::event::KeyCode;
use ratatui::layout::Rect;

use super::{App, Dialog, Input};
use crate::text::Texts;
use crate::widgets::{PANEL_MARGIN, clean, list, move_selection, select_up_to, track_row};
use crate::{Action, Track, TrackSource, YtDlpError};

const INSTALLATION_URL: &str = "https://github.com/yt-dlp/yt-dlp/wiki/Installation";

impl App {
    /// The track that is selected in the YouTube Music tab.
    fn selected_track(&self) -> Option<&Track> {
        self.library.tracks.get(self.tracks.selected()?)
    }

    /// The title of the selected track, or an empty text without one.
    pub(super) fn selected_title(&self) -> &str {
        self.selected_track().map_or("", |track| &track.title)
    }

    /// Handles a key of the YouTube Music tab while no dialog is open.
    pub(super) fn handle_tracks_key(&mut self, code: KeyCode) -> Vec<Action> {
        let item = self.selected_track().map(|track| track.item().key);
        match (code, item) {
            (KeyCode::Char('a'), _) => {
                self.dialog = Some(Dialog::Input(Input::Track, String::new()));
            }
            (KeyCode::Char('x'), Some(_)) => self.dialog = Some(Dialog::RemoveTrack),
            (KeyCode::Enter | KeyCode::Char('d' | 'p'), Some(item)) => {
                return self.handle_item_key(code, item, None);
            }
            _ => {
                let page = self.page();
                move_selection(&mut self.tracks, self.library.tracks.len(), page, code);
            }
        }
        Vec::new()
    }

    /// Handles `Enter` in the dialog for a YouTube URL, with the trimmed input.
    pub(super) fn submit_track_url(&mut self, url: &str) -> Vec<Action> {
        if url.is_empty() {
            return Vec::new();
        }
        let Some(source) = TrackSource::parse(url) else {
            return self.show_error(|texts| (texts.invalid_youtube_url)(url));
        };
        self.dialog = None;
        self.show(&(self.texts.loading)(url));
        vec![Action::LoadTracks {
            url: url.to_owned(),
            source,
        }]
    }

    /// Adds the tracks that were loaded from `url` and requests their downloads, or shows why there
    /// are none.
    pub(super) fn tracks_loaded(
        &mut self,
        url: &str,
        result: Result<Vec<Track>, YtDlpError>,
    ) -> Vec<Action> {
        let tracks = match result {
            Ok(tracks) => tracks,
            Err(error) => {
                return self
                    .show_error(|texts| (texts.cannot_load)(url, &yt_dlp_reason(texts, &error)));
            }
        };
        let added = self.library.add_tracks(tracks);
        self.show(&(self.texts.added_tracks)(added.len()));
        if added.is_empty() {
            return Vec::new();
        }
        let mut actions = vec![Action::SaveLibrary(self.library.clone())];
        for item in added {
            actions.extend(self.request_download(item));
        }
        actions
    }

    /// Removes the selected track with its download and file, unless it is in a list.
    pub(super) fn remove_selected_track(&mut self) -> Vec<Action> {
        let index = self.tracks.selected().unwrap_or(0);
        self.show(&(self.texts.removed)(self.selected_title()));
        let removed = self.library.remove_track(index);
        select_up_to(&mut self.tracks, index, self.library.tracks.len());
        self.discard_all(&[], removed.as_slice())
    }

    /// Draws the YouTube Music tab. There must be a track.
    pub(super) fn draw_tracks(&mut self, frame: &mut Frame, area: Rect) {
        let text_width = usize::from(area.width - PANEL_MARGIN);
        let rows = self.library.tracks.iter().map(|track| {
            let state = self.state_text(&track.item()).unwrap_or_default();
            track_row(&clean(&track.title), &state, text_width)
        });
        let list = list(self.texts.youtube_music, rows.collect(), self.theme);
        frame.render_stateful_widget(list, area, &mut self.tracks);
    }
}

/// Returns why `yt-dlp` has given no result, in the language of `texts`.
pub(super) fn yt_dlp_reason(texts: &Texts, error: &YtDlpError) -> String {
    match error {
        YtDlpError::NotInstalled => (texts.yt_dlp_not_installed)(INSTALLATION_URL),
        YtDlpError::Exited(code) => (texts.yt_dlp_exited)(*code),
        YtDlpError::TimedOut => texts.yt_dlp_timed_out.to_owned(),
        YtDlpError::Other(message) => message.clone(),
    }
}
