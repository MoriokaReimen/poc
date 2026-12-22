//! The screen of the app: what is selected and open, and drawing it.

use ratatui::Frame;
use ratatui::crossterm::event::KeyCode;
use ratatui::layout::{Constraint, Layout, Rect, Size};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{ListState, Paragraph, Tabs};

use super::about::About;
use super::core::Core;
use super::mouse::{self, Hits};
use super::notice::Notice;
use super::tab::Tab;
use super::{help, hints, lists, player};
use crate::text::Texts;
use crate::theme::{BANNER, Part};
use crate::widgets::{
    DIALOG_SIZE, PANEL_MARGIN, clean, cut, draw_dialog, end, fit_question, move_selection, paint,
    panel,
};
use crate::{ItemKey, Theme};

const MIN_SIZE: Size = Size::new(80, 24);

/// The state of the screen. It reads the [`Core`] to draw it, and never changes it.
pub(super) struct Ui {
    pub(super) tab: Tab,
    pub(super) dialog: Option<Dialog>,
    /// The message in the status line, in the language of the screen, and whether it is an error.
    pub(super) message: Option<(String, bool)>,
    /// The selection in the podcast list.
    pub(super) podcasts: ListState,
    /// The selection in the episode list of the selected podcast, while that list is open.
    pub(super) episodes: Option<ListState>,
    /// The selection in the overview of the lists.
    pub(super) lists: ListState,
    /// The selection in the selected list, while it is open.
    pub(super) items: Option<ListState>,
    /// The selection in the YouTube Music tab.
    pub(super) tracks: ListState,
    /// The selection in the Downloads tab.
    pub(super) downloads: ListState,
    pub(super) about: About,
    /// The size that was last drawn or reported by a resize.
    pub(super) size: Size,
    /// Where the mouse hits what, as it was last drawn.
    pub(super) hits: Hits,
    pub(super) theme: Theme,
    pub(super) texts: &'static Texts,
}

/// An open dialog.
pub(super) enum Dialog {
    Help,
    /// Asks for a text, and holds the input.
    Input(Input, String),
    /// Asks a question that `y` confirms.
    Confirm(Confirm),
    /// Asks to which list `item` is added.
    ChooseList {
        item: ItemKey,
        selection: ListState,
    },
    /// Finds an item of the current list by its title. `selection` is the one of the matches.
    Search {
        input: String,
        selection: ListState,
    },
    /// Shows the description of the episode `item` with this title.
    Description {
        item: ItemKey,
        title: String,
        /// The rows of the text as they are shown, or `None` while it is loading. No rows mean
        /// that there is no description.
        rows: Option<Vec<String>>,
        /// The index of the first visible row.
        offset: usize,
    },
}

/// What a confirmation dialog asks.
#[derive(Clone)]
pub(super) enum Confirm {
    /// Whether to remove the selected podcast.
    RemovePodcast,
    /// Whether to delete `file`, the one of the item with this title.
    DeleteFile { title: String, file: String },
    /// Whether to remove the selected list.
    RemoveList,
    /// Whether to remove the selected item from the open list.
    RemoveItem,
    /// Whether to remove the selected track.
    RemoveTrack,
}

/// What an input dialog asks for.
#[derive(Clone, Copy)]
pub(super) enum Input {
    /// The URL of a feed to add.
    Podcast,
    /// The name of a list to create.
    NewList,
    /// The new name of the selected list.
    RenameList,
    /// The URL of a track or playlist to add.
    Track,
}

impl Input {
    /// The title of the dialog that asks for it.
    fn title(self, texts: &Texts) -> &'static str {
        match self {
            Self::Podcast => texts.add_podcast,
            Self::NewList => texts.new_list,
            Self::RenameList => texts.rename_list,
            Self::Track => texts.add_track_url,
        }
    }
}

impl Ui {
    /// Creates the screen as it is at startup, with the Podcasts tab selected.
    pub(super) fn new(size: Size, theme: Theme, texts: &'static Texts) -> Self {
        Self {
            tab: Tab::Podcasts,
            dialog: None,
            message: None,
            podcasts: ListState::default().with_selected(Some(0)),
            episodes: None,
            lists: ListState::default().with_selected(Some(0)),
            items: None,
            tracks: ListState::default().with_selected(Some(0)),
            downloads: ListState::default().with_selected(Some(0)),
            about: About::default(),
            size,
            hits: Hits::default(),
            theme,
            texts,
        }
    }

    /// Shows `notice` in the status line, in the language of the screen.
    pub(super) fn show(&mut self, notice: &Notice) {
        self.message = Some((notice.text(self.texts), notice.is_error));
    }

    /// Adds pasted `text` at the end of the open input, with a space for each line break, tab and
    /// other control character (url-paste FR-2). Without an open input or search dialog, it
    /// does nothing (FR-3). It never submits the input.
    pub(super) fn paste(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        let input = match &mut self.dialog {
            Some(Dialog::Input(_, input)) => input,
            Some(Dialog::Search { input, selection }) => {
                selection.select(Some(0));
                input
            }
            _ => return,
        };
        input.extend(text.chars().map(|c| if c.is_control() { ' ' } else { c }));
    }

    /// Whether an input or search dialog is open, the only dialogs that take pasted text.
    pub(super) fn is_input_open(&self) -> bool {
        matches!(self.dialog, Some(Dialog::Input(..) | Dialog::Search { .. }))
    }

    /// Draws the whole screen, or only the size message when the terminal is too small.
    pub(super) fn draw(&mut self, core: &Core, frame: &mut Frame) {
        self.draw_screen(core, frame);
        paint(frame, self.theme);
    }

    fn draw_screen(&mut self, core: &Core, frame: &mut Frame) {
        let area = frame.area();
        self.size = area.as_size();
        self.hits = Hits::default();
        if is_too_small(self.size) {
            frame.render_widget((self.texts.too_small)(self.size, MIN_SIZE), area);
            return;
        }

        let [tab_bar, content, player, status] = area.layout(&Layout::vertical([
            Constraint::Length(1),
            Constraint::Fill(1),
            Constraint::Length(self.player_height(core)),
            Constraint::Length(1),
        ]));
        self.draw_tab_bar(frame, tab_bar);
        self.draw_content(core, frame, content);
        let panel = panel(self.texts.player, self.theme).title_bottom(self.volume_line(core));
        let inside = panel.inner(player);
        let (text, bar) = self.player_line(core, usize::from(inside.width));
        self.hits.bar = bar.map_or_else(Rect::default, |x| player::bar_area(inside, x));
        frame.render_widget(panel, player);
        // The player row is the last row inside the panel, below the wave (player-wave FR-2, FR-3).
        let [wave, row] = inside.layout(&Layout::vertical([
            Constraint::Fill(1),
            Constraint::Length(1),
        ]));
        frame.render_widget(Paragraph::new(text), row);
        self.draw_wave(core, frame, wave);
        if let Some(meter) = self.meter_line(core) {
            // Columns `W`-19 to `W`-2 of the top border (charts FR-1).
            let x = player.right().saturating_sub(20);
            frame.render_widget(meter, Rect::new(x, player.y, 18, 1).intersection(player));
        }
        self.draw_status(core, frame, status);
        self.draw_open_dialog(core, frame);
    }

    /// Draws the tabs, and the banner of the theme after them if it fits.
    fn draw_tab_bar(&mut self, frame: &mut Frame, area: Rect) {
        let theme = self.theme;
        let labels: Vec<Line> = (1..)
            .zip(Tab::ALL)
            .map(|(key, tab)| {
                let (title, ..) = tab.texts(self.texts);
                let key = Span::styled(key.to_string(), theme.style(Part::TabNumber));
                Line::from(vec![" ".into(), key, format!(" {title} ").into()])
            })
            .collect();
        self.hits.tabs = mouse::tab_areas(&labels, area);
        // The labels, one divider between each two, without the space at the end.
        let tabs_width = labels.iter().map(Line::width).sum::<usize>() + labels.len() - 2;
        let tabs = Tabs::new(labels)
            .padding("", "")
            .select(self.tab as usize)
            .highlight_style(Style::new().reversed());
        frame.render_widget(tabs, area);
        let tabs_width = u16::try_from(tabs_width).unwrap_or(u16::MAX);
        if let Some(x) = theme.banner_x(tabs_width, area.width) {
            let banner = Span::styled(BANNER, theme.style(Part::Banner));
            let width = area.width - x;
            frame.render_widget(banner, Rect { x, width, ..area });
        }
    }

    /// Draws the message in the status line, or the key hints when there is none.
    fn draw_status(&self, core: &Core, frame: &mut Frame, area: Rect) {
        let Some((message, error)) = &self.message else {
            let max_width = usize::from(area.width - 1);
            let line = hints::hints_line(self.texts.key_hints, &self.hints(core), max_width);
            frame.render_widget(line, area);
            return;
        };
        let message = cut(message, usize::from(area.width - 1));
        let style = if *error {
            self.theme.style(Part::Error)
        } else {
            Style::new()
        };
        let line = Line::from(vec![" ".into(), Span::styled(message, style)]);
        frame.render_widget(line, area);
    }

    fn draw_content(&mut self, core: &Core, frame: &mut Frame, area: Rect) {
        // The About tab has no list, so clicks find nothing (about-tab FR-2). The rows of an empty
        // view hold no item, so clicks on them find none.
        if self.tab != Tab::About {
            self.hits.list = panel("", self.theme).inner(area);
        }
        if self.is_tab_empty(core) {
            let (title, text, guide) = self.tab.texts(self.texts);
            let panel = panel(title, self.theme);
            frame.render_widget(Paragraph::new(guided(text, guide)).block(panel), area);
            return;
        }
        match self.tab {
            Tab::Podcasts => self.draw_podcasts(core, frame, area),
            Tab::Lists => self.draw_lists(core, frame, area),
            Tab::Tracks => self.draw_tracks(core, frame, area),
            Tab::Downloads => self.draw_downloads(core, frame, area),
            Tab::About => self.draw_about(core, frame, area),
        }
    }

    /// Whether the selected tab shows only what to do first. The Downloads tab draws that itself,
    /// above its charts.
    fn is_tab_empty(&self, core: &Core) -> bool {
        match self.tab {
            Tab::Podcasts => core.library().podcasts.is_empty(),
            Tab::Lists => core.library().lists.is_empty(),
            Tab::Tracks => core.library().tracks.is_empty(),
            Tab::Downloads | Tab::About => false,
        }
    }

    fn draw_open_dialog(&mut self, core: &Core, frame: &mut Frame) {
        let (texts, theme) = (self.texts, self.theme);
        let text_width = usize::from(DIALOG_SIZE.width - PANEL_MARGIN);
        let (size, title, text) = match &mut self.dialog {
            None => return,
            Some(Dialog::Help) => (help::SIZE, texts.help, help::text(texts)),
            Some(Dialog::Input(kind, input)) => {
                let text = format!("{}\n{}", end(&clean(input), text_width), texts.input_keys);
                (DIALOG_SIZE, kind.title(texts), text)
            }
            Some(Dialog::ChooseList { selection, .. }) => {
                lists::draw_choice(frame, &core.library().lists, selection, texts, theme);
                return;
            }
            Some(Dialog::Search { .. }) => return self.draw_search(core, frame),
            Some(Dialog::Description { .. }) => return self.draw_description(frame),
            Some(Dialog::Confirm(confirm)) => {
                let confirm = confirm.clone();
                let (title, question) = self.confirmation(&confirm, core, text_width);
                let text = format!("{question}\n{}", texts.confirm_keys);
                (DIALOG_SIZE, title, text)
            }
        };
        draw_dialog(frame, size, title, &text, theme);
    }

    /// The title and the question of the dialog for `confirm`, at most `max_width` cells wide.
    fn confirmation(
        &self,
        confirm: &Confirm,
        core: &Core,
        max_width: usize,
    ) -> (&'static str, String) {
        let texts = self.texts;
        let remove = |title: &str| fit_question(texts.remove_question, title, max_width);
        match confirm {
            Confirm::RemovePodcast => (texts.remove_podcast, self.remove_question(core, max_width)),
            Confirm::DeleteFile { title, .. } => {
                let question = fit_question(texts.delete_question, title, max_width);
                (texts.delete_file, question)
            }
            Confirm::RemoveList => {
                let name = self.selected_list(core).map_or("", |list| &list.name);
                (texts.remove_list, remove(name))
            }
            Confirm::RemoveItem => {
                let item = self.selected_item(core);
                let title = item.map_or_else(String::new, |item| core.title(&item));
                (texts.remove_from_list, remove(&title))
            }
            Confirm::RemoveTrack => (texts.remove_track, remove(self.selected_title(core))),
        }
    }

    /// Moves the selection of the list that the content panel shows, if `code` is a key for that.
    pub(super) fn move_selection(&mut self, core: &Core, code: KeyCode) {
        let (count, page) = (self.current_count(core), self.page(core));
        move_selection(self.current_list(), count, page, code);
    }

    /// The selection of the list that the content panel shows.
    pub(super) fn current_list(&mut self) -> &mut ListState {
        match self.tab {
            Tab::Podcasts => self.episodes.as_mut().unwrap_or(&mut self.podcasts),
            Tab::Lists => self.items.as_mut().unwrap_or(&mut self.lists),
            Tab::Tracks => &mut self.tracks,
            // The About tab has no list, and nothing asks for one there.
            Tab::Downloads | Tab::About => &mut self.downloads,
        }
    }

    /// The number of items of the list that the content panel shows.
    pub(super) fn current_count(&self, core: &Core) -> usize {
        match self.tab {
            Tab::Podcasts => self.podcasts_count(core),
            Tab::Lists => self.lists_count(core),
            Tab::Tracks => core.library().tracks.len(),
            Tab::Downloads | Tab::About => core.listed_downloads().len(),
        }
    }

    /// The number of rows of the open episode list, or else of the podcast list.
    fn podcasts_count(&self, core: &Core) -> usize {
        match self.episodes {
            Some(_) => self.selected_podcast(core).map_or(0, |p| p.episodes.len()),
            None => core.library().podcasts.len(),
        }
    }

    /// The number of rows of the open list, or else of the overview of the lists.
    pub(super) fn lists_count(&self, core: &Core) -> usize {
        match self.items {
            Some(_) => self.selected_list(core).map_or(0, |l| l.items.len()),
            None => core.library().lists.len(),
        }
    }

    /// The number of list rows that the content panel shows, which a page key moves by.
    fn page(&self, core: &Core) -> usize {
        // The tab bar, the status line, the borders of the content panel, the player panel,
        // and in the Downloads tab the empty row and the two charts below the list (charts FR-5).
        let charts = if self.tab == Tab::Downloads { 3 } else { 0 };
        let fixed = 4 + self.player_height(core) + charts;
        usize::from(self.size.height.saturating_sub(fixed))
    }

    /// The rows of the player panel on the current screen (player-wave FR-1).
    fn player_height(&self, core: &Core) -> u16 {
        player::panel_height(self.size.height, core.player().loaded_item().is_some())
    }
}

/// The text of an empty view: `text` on its first row and `guide` on its third (easy-controls FR-5).
pub(super) fn guided(text: &str, guide: &str) -> String {
    format!("{text}\n\n{guide}")
}

/// Whether the terminal is too small to show more than its size.
pub(super) fn is_too_small(size: Size) -> bool {
    size.width < MIN_SIZE.width || size.height < MIN_SIZE.height
}
