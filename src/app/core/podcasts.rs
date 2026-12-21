//! Adding and removing podcasts.

use std::mem;

use super::Core;
use crate::app::notice::load_reason;
use crate::{Action, LoadError, Podcast};

impl Core {
    /// Removes the marks of the new episodes of the podcast at `index`, and saves the library if
    /// there were any.
    pub(in crate::app) fn remove_marks(&mut self, index: usize) {
        let podcast = self.library.podcasts.get_mut(index);
        let episodes = podcast.into_iter().flat_map(|p| &mut p.episodes);
        let marks = episodes.filter_map(|e| mem::take(&mut e.state.new).then_some(()));
        if marks.count() > 0 {
            self.request_save();
        }
    }

    /// Returns whether the feed at `url` is in the library, and tells the user if so.
    pub(in crate::app) fn notify_if_subscribed(&mut self, url: &str) -> bool {
        let mut podcasts = self.library.podcasts.iter();
        let Some(podcast) = podcasts.find(|podcast| podcast.url == url) else {
            return false;
        };
        let title = podcast.title.clone();
        self.notify(move |texts| (texts.already_subscribed)(&title));
        true
    }

    /// Adds the podcast that was loaded from `url`, or shows why there is none.
    pub(super) fn feed_loaded(
        &mut self,
        url: &str,
        result: Result<Podcast, LoadError>,
    ) -> Vec<Action> {
        let podcast = match result {
            Ok(podcast) => podcast,
            Err(error) => {
                let url = url.to_owned();
                return self
                    .fail(move |texts| (texts.cannot_load)(&url, &load_reason(texts, &error)));
            }
        };
        // The user may have added the URL again while it was loading.
        if self.notify_if_subscribed(url) {
            return Vec::new();
        }
        let title = podcast.title.clone();
        self.notify(move |texts| (texts.subscribed)(&title));
        self.library.add_podcast(podcast);
        self.request_save();
        Vec::new()
    }

    /// Removes the podcast at `index` with its downloads and files, except those that are in a list.
    pub(in crate::app) fn remove_podcast(&mut self, index: usize) -> Vec<Action> {
        let Some(podcast) = self.library.remove_podcast(index) else {
            return Vec::new();
        };
        self.updates.podcast_removed(&podcast.url);
        let title = podcast.title.clone();
        self.notify(move |texts| (texts.removed)(&title));
        self.discard_all(&[podcast], &[])
    }
}
