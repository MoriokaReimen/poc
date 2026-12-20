//! The Podcasts tab: the podcast list, the episode list, and adding and removing podcasts.

use ratatui::Frame;
use ratatui::crossterm::event::KeyCode;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::widgets::{List, ListState};

use super::{App, Dialog};
use crate::feed::feed_url;
use crate::text::Texts;
use crate::widgets::{PANEL_MARGIN, clean, cut, list_row, panel};
use crate::{Action, LoadError, Podcast};

impl App {
    /// The podcast that is selected in the podcast list. Its episodes are the episode list.
    pub(super) fn selected_podcast(&self) -> Option<&Podcast> {
        self.library.podcasts.get(self.podcasts.selected()?)
    }

    /// Handles a key of the Podcasts tab while no dialog is open.
    pub(super) fn handle_podcasts_key(&mut self, code: KeyCode) {
        let episode_count = self
            .selected_podcast()
            .map(|podcast| podcast.episodes.len());
        match (&mut self.episodes, code) {
            (Some(_), KeyCode::Esc) => self.episodes = None,
            (Some(episodes), _) => move_selection(episodes, episode_count.unwrap_or(0), code),
            (None, KeyCode::Char('a')) => self.dialog = Some(Dialog::AddPodcast(String::new())),
            (None, KeyCode::Char('x')) if episode_count.is_some() => {
                self.dialog = Some(Dialog::RemovePodcast);
            }
            (None, KeyCode::Enter) if episode_count.is_some() => {
                self.episodes = Some(ListState::default().with_selected(Some(0)));
            }
            (None, _) => move_selection(&mut self.podcasts, self.library.podcasts.len(), code),
        }
    }

    /// Handles a key while the dialog for a feed URL is open.
    pub(super) fn handle_input_key(&mut self, code: KeyCode) -> Vec<Action> {
        let Some(Dialog::AddPodcast(input)) = &mut self.dialog else {
            return Vec::new();
        };
        match code {
            KeyCode::Char(c) => input.push(c),
            KeyCode::Backspace => {
                input.pop();
            }
            KeyCode::Enter => {
                let input = input.clone();
                return self.submit_url(input.trim());
            }
            KeyCode::Esc => self.dialog = None,
            _ => {}
        }
        Vec::new()
    }

    fn submit_url(&mut self, text: &str) -> Vec<Action> {
        if text.is_empty() {
            return Vec::new();
        }
        let Some(url) = feed_url(text) else {
            return self.show_error(|texts| (texts.invalid_feed_url)(text));
        };
        self.dialog = None;
        if self.show_if_subscribed(url) {
            return Vec::new();
        }
        self.show(&(self.texts.loading)(url));
        vec![Action::LoadFeed(url.to_owned())]
    }

    /// Returns whether the feed at `url` is in the library, and shows a message if so.
    fn show_if_subscribed(&mut self, url: &str) -> bool {
        let podcasts = &self.library.podcasts;
        let podcast = podcasts.iter().find(|podcast| podcast.url == url);
        let message = podcast.map(|podcast| (self.texts.already_subscribed)(&podcast.title));
        if let Some(message) = &message {
            self.show(message);
        }
        message.is_some()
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
                return self.show_error(|texts| (texts.cannot_load)(url, &reason(texts, &error)));
            }
        };
        // The user may have added the URL again while it was loading.
        if self.show_if_subscribed(url) {
            return Vec::new();
        }
        self.show(&(self.texts.subscribed)(&podcast.title));
        self.library.podcasts.push(podcast);
        vec![Action::SaveLibrary(self.library.clone())]
    }

    /// Handles a key while the dialog that asks whether to remove a podcast is open.
    pub(super) fn handle_confirmation_key(&mut self, code: KeyCode) -> Vec<Action> {
        match code {
            KeyCode::Char('y') => {
                self.dialog = None;
                self.remove_selected_podcast()
            }
            KeyCode::Char('n') | KeyCode::Esc => {
                self.dialog = None;
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    fn remove_selected_podcast(&mut self) -> Vec<Action> {
        let podcasts = &mut self.library.podcasts;
        let selected = self.podcasts.selected();
        let Some(index) = selected.filter(|&index| index < podcasts.len()) else {
            return Vec::new();
        };
        let podcast = podcasts.remove(index);
        let last = podcasts.len().saturating_sub(1);
        self.podcasts.select(Some(index.min(last)));
        self.show(&(self.texts.removed)(&podcast.title));
        vec![Action::SaveLibrary(self.library.clone())]
    }

    /// Draws the open list. The library must not be empty.
    pub(super) fn draw_podcasts(&mut self, frame: &mut Frame, area: Rect) {
        let text_width = usize::from(area.width - PANEL_MARGIN);
        let row = |title: &str, right: &str| list_row(false, &clean(title), right, text_width);
        let podcast = self.selected_podcast();
        let (title, rows): (String, Vec<String>) = match podcast.filter(|_| self.episodes.is_some())
        {
            Some(podcast) => {
                let rows = podcast.episodes.iter().map(|episode| {
                    let date = episode.published.map(|time| time.date_naive().to_string());
                    row(&episode.title, &date.unwrap_or_default())
                });
                (cut(&clean(&podcast.title), text_width), rows.collect())
            }
            None => {
                let rows = self.library.podcasts.iter();
                let rows = rows.map(|p| row(&p.title, &p.episodes.len().to_string()));
                (self.texts.podcasts.to_owned(), rows.collect())
            }
        };
        let list = List::new(rows)
            .block(panel(&title, self.theme.accent()))
            .highlight_style(Style::new().reversed());
        let state = self.episodes.as_mut().unwrap_or(&mut self.podcasts);
        frame.render_stateful_widget(list, area, state);
    }
}

/// Moves the selection of a list with `count` items when `code` is a key for that.
fn move_selection(list: &mut ListState, count: usize, code: KeyCode) {
    let selected = list.selected().unwrap_or(0);
    let selected = match code {
        KeyCode::Char('j') | KeyCode::Down => (selected + 1).min(count.saturating_sub(1)),
        KeyCode::Char('k') | KeyCode::Up => selected.saturating_sub(1),
        _ => return,
    };
    list.select(Some(selected));
}

/// Returns why a feed cannot be loaded, in the language of `texts`.
fn reason(texts: &Texts, error: &LoadError) -> String {
    match error {
        LoadError::Status(status) => format!("HTTP {status}"),
        LoadError::NotAFeed => texts.not_a_feed.to_owned(),
        LoadError::NoAudio => texts.no_audio.to_owned(),
        LoadError::Other(message) => message.clone(),
    }
}
