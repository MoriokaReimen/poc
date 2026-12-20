//! The Podcasts tab: the podcast list, the episode list, and adding and removing podcasts.

use ratatui::Frame;
use ratatui::crossterm::event::KeyCode;
use ratatui::layout::Rect;
use ratatui::widgets::ListState;

use super::{App, Dialog};
use crate::feed::feed_url;
use crate::text::Texts;
use crate::widgets::{PANEL_MARGIN, clean, cut, fit_question, list, list_row, move_selection};
use crate::{Action, ItemKey, LoadError, Podcast};

impl App {
    /// The podcast that is selected in the podcast list. Its episodes are the episode list.
    pub(super) fn selected_podcast(&self) -> Option<&Podcast> {
        self.library.podcasts.get(self.podcasts.selected()?)
    }

    /// Handles a key of the Podcasts tab while no dialog is open.
    pub(super) fn handle_podcasts_key(&mut self, code: KeyCode) -> Vec<Action> {
        if self.episodes.is_some() {
            return self.handle_episodes_key(code);
        }
        let count = self.library.podcasts.len();
        match code {
            KeyCode::Char('a') => self.dialog = Some(Dialog::AddPodcast(String::new())),
            KeyCode::Char('x') if count > 0 => self.dialog = Some(Dialog::RemovePodcast),
            KeyCode::Enter if count > 0 => {
                self.episodes = Some(ListState::default().with_selected(Some(0)));
            }
            _ => move_selection(&mut self.podcasts, count, code),
        }
        Vec::new()
    }

    /// Handles a key while the episode list is open.
    fn handle_episodes_key(&mut self, code: KeyCode) -> Vec<Action> {
        let count = self.selected_podcast().map_or(0, |p| p.episodes.len());
        match (&mut self.episodes, code) {
            (_, KeyCode::Esc) => self.episodes = None,
            (_, KeyCode::Char('d')) => {
                let item = self.selected_episode();
                return item.map_or_else(Vec::new, |item| self.request_download(item));
            }
            (_, KeyCode::Enter) => {
                let item = self.selected_episode();
                return item.map_or_else(Vec::new, |item| self.play(item));
            }
            (Some(episodes), _) => move_selection(episodes, count, code),
            (None, _) => {}
        }
        Vec::new()
    }

    /// The episode that is selected in the open episode list.
    fn selected_episode(&self) -> Option<ItemKey> {
        let selected = self.episodes.as_ref()?.selected()?;
        let podcast = self.selected_podcast()?;
        Some(podcast.item(podcast.episodes.get(selected)?).key)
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

    /// Removes the selected podcast with its downloads and files.
    pub(super) fn remove_selected_podcast(&mut self) -> Vec<Action> {
        let podcasts = &mut self.library.podcasts;
        let selected = self.podcasts.selected();
        let Some(index) = selected.filter(|&index| index < podcasts.len()) else {
            return Vec::new();
        };
        let podcast = podcasts.remove(index);
        let last = podcasts.len().saturating_sub(1);
        self.podcasts.select(Some(index.min(last)));
        self.show(&(self.texts.removed)(&podcast.title));
        let items = podcast.episodes.iter().map(|e| podcast.item(e));
        let mut actions: Vec<Action> = items.flat_map(|item| self.discard(&item)).collect();
        actions.push(Action::SaveLibrary(self.library.clone()));
        actions.extend(self.start_downloads());
        actions
    }

    /// The question whether to remove the selected podcast, at most `max_width` cells wide.
    pub(super) fn remove_question(&self, max_width: usize) -> String {
        let Some(podcast) = self.selected_podcast() else {
            return String::new();
        };
        let files = podcast.episodes.iter().filter(|e| e.state.file.is_some());
        let count = files.count();
        let question = |title: &str| match count {
            0 => (self.texts.remove_question)(title),
            count => (self.texts.remove_with_files_question)(title, count),
        };
        fit_question(question, &podcast.title, max_width)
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
                    let state = self.state_text(&podcast.item(episode));
                    let right: Vec<String> = state.into_iter().chain(date).collect();
                    row(&episode.title, &right.join("  "))
                });
                (cut(&clean(&podcast.title), text_width), rows.collect())
            }
            None => {
                let rows = self.library.podcasts.iter();
                let rows = rows.map(|p| row(&p.title, &p.episodes.len().to_string()));
                (self.texts.podcasts.to_owned(), rows.collect())
            }
        };
        let list = list(&title, rows, self.theme.accent());
        let state = self.episodes.as_mut().unwrap_or(&mut self.podcasts);
        frame.render_stateful_widget(list, area, state);
    }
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
