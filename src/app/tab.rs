//! The tabs: their order, and what each one is called.

use crate::text::Texts;

/// A tab of the main screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tab {
    Podcasts,
    Lists,
    Tracks,
    Downloads,
    About,
}

impl Tab {
    /// Every tab, in the order of the enum, the tab bar and the keys `1` to `5`.
    pub(super) const ALL: [Self; 5] = [
        Self::Podcasts,
        Self::Lists,
        Self::Tracks,
        Self::Downloads,
        Self::About,
    ];

    /// The tab after this one; the first one after the last.
    pub(super) fn next(self) -> Self {
        Self::ALL[(self as usize + 1) % Self::ALL.len()]
    }

    /// The tab before this one; the last one before the first.
    pub(super) fn previous(self) -> Self {
        Self::ALL[(self as usize + Self::ALL.len() - 1) % Self::ALL.len()]
    }

    /// The title of the tab, its text while it is empty and what to do first then.
    pub(super) fn texts(self, texts: &Texts) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Podcasts => (texts.podcasts, texts.no_podcasts, texts.podcasts_guide),
            Self::Lists => (texts.my_lists, texts.no_lists, texts.lists_guide),
            Self::Tracks => (texts.youtube_music, texts.no_tracks, texts.tracks_guide),
            Self::Downloads => (texts.downloads, texts.no_downloads, texts.downloads_guide),
            // The About tab is never empty.
            Self::About => (texts.about, "", ""),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `next`, `previous` and the tab bar use the position in the enum as the one in `ALL`.
    #[test]
    fn all_has_the_order_of_the_enum() {
        for (index, tab) in Tab::ALL.into_iter().enumerate() {
            assert_eq!(tab as usize, index, "{tab:?}");
        }
    }
}
