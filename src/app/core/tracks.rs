//! Adding and removing tracks.

use super::Core;
use crate::app::notice::yt_dlp_reason;
use crate::{Action, Track, YtDlpError};

impl Core {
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
                let url = url.to_owned();
                return self
                    .fail(move |texts| (texts.cannot_load)(&url, &yt_dlp_reason(texts, &error)));
            }
        };
        let added = self.library.add_tracks(tracks);
        let count = added.len();
        self.notify(move |texts| (texts.added_tracks)(count));
        if added.is_empty() {
            return Vec::new();
        }
        self.request_save();
        let downloads = added.into_iter();
        downloads
            .flat_map(|item| self.request_download(item))
            .collect()
    }

    /// Removes the track at `index` with its download and file, unless it is in a list.
    pub(in crate::app) fn remove_track(&mut self, index: usize) -> Vec<Action> {
        let track = self.library.tracks.get(index);
        let title = track.map_or_else(String::new, |track| track.title.clone());
        self.notify(move |texts| (texts.removed)(&title));
        let removed = self.library.remove_track(index);
        self.discard_all(&[], removed.as_slice())
    }
}
