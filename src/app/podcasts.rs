//! The Podcasts tab: the podcast list, the episode list, and adding and removing podcasts.

use ratatui::Frame;
use ratatui::crossterm::event::KeyCode;
use ratatui::layout::Rect;
use ratatui::widgets::ListState;

use super::App;
use super::core::Core;
use super::ui::{Confirm, Dialog, Input, Ui};
use crate::feed::feed_url;
use crate::widgets::{
    PANEL_MARGIN, clean, cut, fit_question, list, list_row, select_up_to, visible_rows,
};
use crate::{Action, ItemKey, Podcast};

impl App {
    /// Handles a key of the Podcasts tab while no dialog is open.
    pub(super) fn handle_podcasts_key(&mut self, code: KeyCode) -> Vec<Action> {
        if self.ui.episodes.is_some() {
            return self.handle_episodes_key(code);
        }
        let has_podcast = !self.core.library().podcasts.is_empty();
        match code {
            KeyCode::Char('a') => {
                self.ui.dialog = Some(Dialog::Input(Input::Podcast, String::new()))
            }
            KeyCode::Char('x') if has_podcast => {
                self.ui.dialog = Some(Dialog::Confirm(Confirm::RemovePodcast))
            }
            KeyCode::Enter if has_podcast => {
                self.ui.episodes = Some(ListState::default().with_selected(Some(0)));
            }
            _ => self.ui.move_selection(&self.core, code),
        }
        Vec::new()
    }

    /// Handles a key while the episode list is open.
    fn handle_episodes_key(&mut self, code: KeyCode) -> Vec<Action> {
        match code {
            KeyCode::Esc => {
                self.ui.episodes = None;
                self.core
                    .remove_marks(self.ui.podcasts.selected().unwrap_or(0));
            }
            KeyCode::Enter | KeyCode::Char('d' | 'i' | 'p') => {
                let item = self.ui.selected_episode(&self.core);
                return item.map_or_else(Vec::new, |item| self.handle_item_key(code, item, None));
            }
            _ => self.ui.move_selection(&self.core, code),
        }
        Vec::new()
    }

    /// Handles `Enter` in the dialog for a feed URL, with the trimmed input.
    pub(super) fn submit_url(&mut self, text: &str) -> Vec<Action> {
        if text.is_empty() {
            return Vec::new();
        }
        let Some(url) = feed_url(text) else {
            let text = text.to_owned();
            return self.show_error(move |texts| (texts.invalid_feed_url)(&text));
        };
        self.ui.dialog = None;
        if self.core.notify_if_subscribed(url) {
            return Vec::new();
        }
        self.load_feed(url)
    }

    /// Starts loading the feed at `url`, a valid URL that is not in the library.
    pub(super) fn load_feed(&mut self, url: &str) -> Vec<Action> {
        self.show_loading(url);
        vec![Action::LoadFeed(url.to_owned())]
    }

    /// Removes the selected podcast with its downloads and files, except those that are in a list.
    pub(super) fn remove_selected_podcast(&mut self) -> Vec<Action> {
        let index = self.ui.podcasts.selected().unwrap_or(0);
        let actions = self.core.remove_podcast(index);
        let count = self.core.library().podcasts.len();
        select_up_to(&mut self.ui.podcasts, index, count);
        actions
    }
}

impl Ui {
    /// The podcast that is selected in the podcast list. Its episodes are the episode list.
    pub(super) fn selected_podcast<'a>(&self, core: &'a Core) -> Option<&'a Podcast> {
        core.library().podcasts.get(self.podcasts.selected()?)
    }

    /// The episode that is selected in the open episode list.
    pub(super) fn selected_episode(&self, core: &Core) -> Option<ItemKey> {
        let selected = self.episodes.as_ref()?.selected()?;
        let podcast = self.selected_podcast(core)?;
        Some(podcast.item(podcast.episodes.get(selected)?).key)
    }

    /// Selects `item` again after a check for updates may have moved its row.
    pub(super) fn reselect_episode(&mut self, core: &Core, item: &ItemKey) {
        let Some(podcast) = self.selected_podcast(core) else {
            return;
        };
        let mut episodes = podcast.episodes.iter();
        let index = episodes.position(|e| podcast.item(e).key == *item);
        if let (Some(episodes), Some(_)) = (&mut self.episodes, index) {
            episodes.select(index);
        }
    }

    /// The question whether to remove the selected podcast, at most `max_width` cells wide.
    pub(super) fn remove_question(&self, core: &Core, max_width: usize) -> String {
        let Some(podcast) = self.selected_podcast(core) else {
            return String::new();
        };
        let files = podcast.episodes.iter().filter(|e| e.state.file.is_some());
        let deleted = files.filter(|e| !core.library().is_listed(&podcast.item(e).key));
        let count = deleted.count();
        let question = |title: &str| match count {
            0 => (self.texts.remove_question)(title),
            count => (self.texts.remove_with_files_question)(title, count),
        };
        fit_question(question, &podcast.title, max_width)
    }

    /// Draws the open list. The library must not be empty.
    pub(super) fn draw_podcasts(&mut self, core: &Core, frame: &mut Frame, area: Rect) {
        let text_width = usize::from(area.width - PANEL_MARGIN);
        let row =
            |new: bool, title: &str, right: &str| list_row(new, &clean(title), right, text_width);
        let podcast = self.selected_podcast(core);
        let state = self.episodes.as_ref().unwrap_or(&self.podcasts);
        let (title, rows): (String, Vec<String>) = match podcast.filter(|_| self.episodes.is_some())
        {
            Some(podcast) => {
                let rows = visible_rows(&podcast.episodes, state, area.height, |episode| {
                    let date = episode.published.map(|time| time.date_naive().to_string());
                    let state = self.state_text(core, &podcast.item(episode));
                    let right: Vec<String> = state.into_iter().chain(date).collect();
                    row(episode.state.new, &episode.title, &right.join("  "))
                });
                (cut(&clean(&podcast.title), text_width), rows)
            }
            None => {
                let podcasts = &core.library().podcasts;
                let rows = visible_rows(podcasts, state, area.height, |p| {
                    let new = p.episodes.iter().any(|e| e.state.new);
                    row(new, &p.title, &p.episodes.len().to_string())
                });
                (self.texts.podcasts.to_owned(), rows)
            }
        };
        let list = list(&title, rows, self.theme);
        let state = self.episodes.as_mut().unwrap_or(&mut self.podcasts);
        frame.render_stateful_widget(list, area, state);
    }
}
