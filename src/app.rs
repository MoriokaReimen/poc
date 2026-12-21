//! State, key handling and drawing of the app.

mod about;
mod charts;
mod deletions;
mod downloads;
mod help;
mod hints;
mod lists;
mod mouse;
mod player;
mod podcasts;
mod tab;
mod tracks;
mod updates;

use std::ops::ControlFlow;
use std::time::Duration;

use ratatui::Frame;
use ratatui::crossterm::event::{Event as TerminalEvent, KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::{Constraint, Layout, Rect, Size};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{ListState, Paragraph, Tabs};

use self::about::About;
use self::charts::SpeedHistory;
use self::deletions::Deletions;
use self::mouse::Hits;
use self::player::Player;
use self::tab::Tab;
use self::updates::Updates;
use crate::queue::Queue;
use crate::text::Texts;
use crate::theme::{BANNER, Part};
use crate::widgets::{
    DIALOG_SIZE, PANEL_MARGIN, clean, cut, draw_dialog, end, fit_question, paint, panel,
};
use crate::{Action, Config, Event, ItemKey, Language, Library, Paths, Theme};

const MIN_SIZE: Size = Size::new(80, 24);

/// The state of the app: the library, what is selected and open, and the terminal size.
pub struct App {
    tab: Tab,
    dialog: Option<Dialog>,
    /// The message in the status line, in the language of the screen, and whether it is an error.
    message: Option<(String, bool)>,
    /// The selection in the podcast list.
    podcasts: ListState,
    /// The selection in the episode list of the selected podcast, while that list is open.
    episodes: Option<ListState>,
    /// The selection in the overview of the lists.
    lists: ListState,
    /// The selection in the selected list, while it is open.
    items: Option<ListState>,
    /// The selection in the YouTube Music tab.
    tracks: ListState,
    /// The selection in the Downloads tab.
    downloads: ListState,
    queue: Queue,
    player: Player,
    updates: Updates,
    deletions: Deletions,
    /// The bytes that the downloads received in the last seconds.
    speeds: SpeedHistory,
    about: About,
    /// The size that was last drawn or reported by a resize.
    size: Size,
    /// Where the mouse hits what, as it was last drawn.
    hits: Hits,
    theme: Theme,
    texts: &'static Texts,
    library: Library,
    /// Whether the event that is being handled has asked to save the library.
    save_requested: bool,
}

enum Dialog {
    Help,
    /// Asks for a text, and holds the input.
    Input(Input, String),
    /// Asks whether to remove the selected podcast.
    RemovePodcast,
    /// Asks whether to delete `file`, the one of the item with this title.
    DeleteFile {
        title: String,
        file: String,
    },
    /// Asks whether to remove the selected list.
    RemoveList,
    /// Asks whether to remove the selected item from the open list.
    RemoveItem,
    /// Asks whether to remove the selected track.
    RemoveTrack,
    /// Asks to which list `item` is added.
    ChooseList {
        item: ItemKey,
        selection: ListState,
    },
}

/// What an input dialog asks for.
#[derive(Clone, Copy)]
enum Input {
    /// The URL of a feed to add.
    Podcast,
    /// The name of a list to create.
    NewList,
    /// The new name of the selected list.
    RenameList,
    /// The URL of a track or playlist to add.
    Track,
}

impl App {
    /// Creates the app as it is at startup, with the Podcasts tab selected.
    ///
    /// `size` is the size of the terminal. Until the first draw, it decides whether keys other than
    /// the quit keys work.
    /// `config` holds the settings of the user. [`Language::Auto`](crate::Language::Auto) gives
    /// English texts, so resolve the language first. `library` is what the last run saved.
    pub fn new(size: Size, config: Config, library: Library) -> Self {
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
            queue: Queue::new(config.download.parallel),
            player: Player::new(),
            updates: Updates::new(config.update),
            deletions: Deletions::new(config.auto_delete),
            speeds: SpeedHistory::new(),
            about: About::default(),
            size,
            hits: Hits::default(),
            theme: config.theme,
            texts: config.language.texts(),
            library,
            save_requested: false,
        }
    }

    /// Uses `paths` as the file locations that the About tab shows (about-tab FR-4). Without it,
    /// they are empty.
    #[must_use]
    pub fn with_paths(mut self, paths: Paths) -> Self {
        self.about.paths = paths;
        self
    }

    /// Applies `event`, such as a key press or the result of background work, to the state.
    ///
    /// Returns [`ControlFlow::Break`] when the user quits or a signal arrives, and otherwise
    /// [`ControlFlow::Continue`]. Both hold the actions to start, in this order. At most one of them
    /// saves the library, and it is the last one: a file that no item needs any more is deleted
    /// before the library forgets it, so that none is left when the program is killed in between.
    pub fn handle_event(&mut self, event: Event) -> ControlFlow<Vec<Action>, Vec<Action>> {
        let mut flow = match event {
            Event::Terminal(event) => self.handle_terminal_event(&event),
            Event::Signal(_) => self.quit(),
            event => ControlFlow::Continue(self.handle_result(event)),
        };
        let (ControlFlow::Break(actions) | ControlFlow::Continue(actions)) = &mut flow;
        actions.extend(self.take_save());
        flow
    }

    /// Asks to save the library after the current event. Every change that must be kept calls it;
    /// the listening time does not, because it is only saved along with other changes (about-tab
    /// FR-11).
    fn request_save(&mut self) {
        self.save_requested = true;
    }

    /// Returns the action that saves the library if the current event has asked for it.
    fn take_save(&mut self) -> Option<Action> {
        if !std::mem::take(&mut self.save_requested) {
            return None;
        }
        let mut library = self.library.clone();
        // Until its deletion has succeeded, a file may stay, and then the library must know it.
        self.deletions.undo_all(&mut library);
        Some(Action::SaveLibrary(library))
    }

    fn handle_terminal_event(
        &mut self,
        event: &TerminalEvent,
    ) -> ControlFlow<Vec<Action>, Vec<Action>> {
        let actions = match *event {
            TerminalEvent::Resize(width, height) => {
                self.size = Size::new(width, height);
                Vec::new()
            }
            TerminalEvent::Key(key) if key.is_press() => {
                if self.is_quit(&key) {
                    return self.quit();
                }
                self.message = None;
                self.handle_key(&key)
            }
            TerminalEvent::Mouse(mouse) => self.handle_mouse(mouse),
            TerminalEvent::Paste(ref text) => {
                // C-8: the input is hidden on a small terminal, so it takes no text.
                if !is_too_small(self.size) {
                    self.paste(text);
                }
                Vec::new()
            }
            _ => Vec::new(),
        };
        ControlFlow::Continue(actions)
    }

    /// Ends the app, with the last actions.
    fn quit(&mut self) -> ControlFlow<Vec<Action>, Vec<Action>> {
        self.save_position();
        ControlFlow::Break(Vec::new())
    }

    /// Handles the result of background work, and keeps the selected item of the Downloads tab.
    fn handle_result(&mut self, event: Event) -> Vec<Action> {
        // A download that ends while another tab is open leaves the selection on its row.
        let follows = self.tab == Tab::Downloads || matches!(event, Event::FeedChecked { .. });
        let selected = self.selected_download().filter(|_| follows);
        let selected = selected.map(|item| item.key);
        let actions = self.apply_result(event);
        if let Some(item) = selected {
            self.reselect_download(&item);
        }
        actions
    }

    fn apply_result(&mut self, event: Event) -> Vec<Action> {
        match event {
            Event::FeedLoaded { url, result } => self.feed_loaded(&url, result),
            Event::TracksLoaded { url, result } => self.tracks_loaded(&url, result),
            Event::Tick(time) => {
                self.speeds.tick(time);
                self.count_listening(time);
                self.tick(time)
            }
            Event::FeedChecked { id, result } => self.feed_checked(id, result),
            Event::SaveFailed(reason) => self.save_failed(&reason),
            Event::ClipboardRead(result) => self.clipboard_read(result),
            Event::Started(_)
            | Event::DownloadProgress { .. }
            | Event::DownloadFinished { .. }
            | Event::FileDeleted { .. } => self.handle_file_event(event),
            event => self.handle_other_event(event),
        }
    }

    fn handle_other_event(&mut self, event: Event) -> Vec<Action> {
        match event {
            Event::LocalTime(now) => self.set_local_time(now),
            Event::YtDlpVersion(result) => self.about.version = Some(result),
            Event::Playback(event) => return self.handle_playback_event(event),
            _ => {}
        }
        Vec::new()
    }

    /// Whether a tick at `time`, the time since the start of the program, would change the screen:
    /// only a tick in a new second does, because it moves the speed chart on (charts FR-7).
    pub fn is_new_second(&self, time: Duration) -> bool {
        self.speeds.ends_second(time)
    }

    fn save_failed(&mut self, reason: &str) -> Vec<Action> {
        self.show_error(|texts| (texts.cannot_save_library)(reason))
    }

    fn is_quit(&self, key: &KeyEvent) -> bool {
        match key.code {
            KeyCode::Char('c') => key.modifiers.contains(KeyModifiers::CONTROL),
            // Dialogs are not visible on a small terminal, so they do not block `q` there.
            KeyCode::Char('q') => {
                !has_command_modifier(key) && (self.dialog.is_none() || is_too_small(self.size))
            }
            _ => false,
        }
    }

    fn handle_key(&mut self, key: &KeyEvent) -> Vec<Action> {
        if is_too_small(self.size) {
            return Vec::new();
        }
        // Before the modifier check, which would drop `Ctrl+V` (url-paste FR-4).
        if self.is_input_open() && is_paste_key(key) {
            return vec![Action::ReadClipboard { primary: false }];
        }
        if has_command_modifier(key) {
            return Vec::new();
        }
        self.handle_plain_key(key.code)
    }

    /// Handles a key without Ctrl or Alt, in the open dialog or else the main screen.
    fn handle_plain_key(&mut self, code: KeyCode) -> Vec<Action> {
        match self.dialog {
            Some(Dialog::Help) => {
                if matches!(code, KeyCode::Char('?') | KeyCode::Esc) {
                    self.dialog = None;
                }
            }
            Some(Dialog::Input(..)) => return self.handle_input_key(code),
            Some(Dialog::ChooseList { .. }) => return self.handle_choice_key(code),
            Some(_) => return self.handle_confirmation_key(code),
            None => return self.handle_main_key(code),
        }
        Vec::new()
    }

    /// Handles a key while an input dialog is open.
    fn handle_input_key(&mut self, code: KeyCode) -> Vec<Action> {
        let Some(Dialog::Input(kind, input)) = &mut self.dialog else {
            return Vec::new();
        };
        match code {
            KeyCode::Char(c) => input.push(c),
            KeyCode::Backspace => {
                input.pop();
            }
            KeyCode::Enter => {
                let (kind, input) = (*kind, input.clone());
                let input = input.trim();
                return match kind {
                    Input::Podcast => self.submit_url(input),
                    Input::NewList => self.create_list(input),
                    Input::RenameList => self.rename_list(input),
                    Input::Track => self.submit_track_url(input),
                };
            }
            KeyCode::Esc => self.dialog = None,
            _ => {}
        }
        Vec::new()
    }

    /// Handles a key while a confirmation dialog is open.
    fn handle_confirmation_key(&mut self, code: KeyCode) -> Vec<Action> {
        if !matches!(code, KeyCode::Char('y' | 'n') | KeyCode::Esc) {
            return Vec::new();
        }
        let dialog = self.dialog.take().filter(|_| code == KeyCode::Char('y'));
        match dialog {
            Some(Dialog::RemovePodcast) => self.remove_selected_podcast(),
            Some(Dialog::DeleteFile { file, .. }) => self.delete_file(&file),
            Some(Dialog::RemoveList) => self.remove_selected_list(),
            Some(Dialog::RemoveItem) => self.remove_selected_item(),
            Some(Dialog::RemoveTrack) => self.remove_selected_track(),
            _ => Vec::new(),
        }
    }

    /// Handles a key while no dialog is open.
    fn handle_main_key(&mut self, code: KeyCode) -> Vec<Action> {
        if let Some(actions) = self.handle_player_key(code) {
            return actions;
        }
        match code {
            KeyCode::Char('?') => self.dialog = Some(Dialog::Help),
            KeyCode::Tab => self.tab = self.tab.next(),
            KeyCode::BackTab => self.tab = self.tab.previous(),
            KeyCode::Char('r') => return self.start_check(true),
            KeyCode::Char(digit @ '1'..='9') => {
                let tab = Tab::ALL.get(usize::from(digit as u8 - b'1'));
                self.tab = tab.copied().unwrap_or(self.tab);
            }
            _ => return self.handle_tab_key(code),
        }
        Vec::new()
    }

    /// Handles a key whose meaning depends on the tab.
    fn handle_tab_key(&mut self, code: KeyCode) -> Vec<Action> {
        match self.tab {
            Tab::Podcasts => self.handle_podcasts_key(code),
            Tab::Lists => self.handle_lists_key(code),
            Tab::Tracks => self.handle_tracks_key(code),
            Tab::Downloads => self.handle_downloads_key(code),
            Tab::About => Vec::new(),
        }
    }

    /// Handles a key that does the same with the selected `item` in every tab.
    ///
    /// `list` is the name of the list in which it is selected, if it is in one.
    fn handle_item_key(
        &mut self,
        code: KeyCode,
        item: ItemKey,
        list: Option<String>,
    ) -> Vec<Action> {
        match code {
            KeyCode::Enter => self.play(item, list),
            KeyCode::Char('d') => self.request_download(item),
            KeyCode::Char('p') => self.choose_list(item),
            _ => Vec::new(),
        }
    }

    /// Shows a message in the status line. It may hold text from outside.
    fn show(&mut self, message: &str) {
        self.message = Some((clean(message), false));
    }

    /// Shows an error message like [`App::show`], and returns the action that logs it in English.
    fn show_error(&mut self, message: impl Fn(&Texts) -> String) -> Vec<Action> {
        self.message = Some((clean(&message(self.texts)), true));
        vec![Action::Log(clean(&message(Language::En.texts())))]
    }

    /// Adds pasted `text` at the end of the open input, with a space for each line break, tab and
    /// other control character (url-paste FR-2). Without an open input dialog, it does nothing
    /// (FR-3). It never submits the input.
    fn paste(&mut self, text: &str) {
        if let Some(Dialog::Input(_, input)) = &mut self.dialog {
            input.extend(text.chars().map(|c| if c.is_control() { ' ' } else { c }));
        }
    }

    /// Whether an input dialog is open, the only dialog that takes pasted text.
    fn is_input_open(&self) -> bool {
        matches!(self.dialog, Some(Dialog::Input(..)))
    }

    /// Applies the text read from the clipboard, or shows why it cannot be read (url-paste FR-6).
    fn clipboard_read(&mut self, result: Result<String, String>) -> Vec<Action> {
        match result {
            Ok(text) => {
                self.paste(&text);
                Vec::new()
            }
            Err(reason) => self.show_error(|texts| (texts.cannot_paste)(&reason)),
        }
    }

    /// Draws the whole screen, or only the size message when the terminal is too small.
    pub fn draw(&mut self, frame: &mut Frame) {
        self.draw_screen(frame);
        paint(frame, self.theme);
    }

    fn draw_screen(&mut self, frame: &mut Frame) {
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
            Constraint::Length(self.player_height()),
            Constraint::Length(1),
        ]));
        self.draw_tab_bar(frame, tab_bar);
        self.draw_content(frame, content);
        let panel = panel(self.texts.player, self.theme).title_bottom(self.volume_line());
        let inside = panel.inner(player);
        let (text, bar) = self.player_line(usize::from(inside.width));
        self.hits.bar = bar.map_or_else(Rect::default, |x| player::bar_area(inside, x));
        frame.render_widget(panel, player);
        // The player row is the last row inside the panel, below the wave (player-wave FR-2, FR-3).
        let [wave, row] = inside.layout(&Layout::vertical([
            Constraint::Fill(1),
            Constraint::Length(1),
        ]));
        frame.render_widget(Paragraph::new(text), row);
        self.draw_wave(frame, wave);
        if let Some(meter) = self.meter_line() {
            // Columns `W`-19 to `W`-2 of the top border (charts FR-1).
            let x = player.right().saturating_sub(20);
            frame.render_widget(meter, Rect::new(x, player.y, 18, 1).intersection(player));
        }
        self.draw_status(frame, status);
        self.draw_open_dialog(frame);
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
    fn draw_status(&self, frame: &mut Frame, area: Rect) {
        let Some((message, error)) = &self.message else {
            let max_width = usize::from(area.width - 1);
            let line = hints::hints_line(self.texts.key_hints, &self.hints(), max_width);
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

    fn draw_content(&mut self, frame: &mut Frame, area: Rect) {
        // The About tab has no list, so clicks find nothing (about-tab FR-2). The rows of an empty
        // view hold no item, so clicks on them find none.
        if self.tab != Tab::About {
            self.hits.list = panel("", self.theme).inner(area);
        }
        if self.is_tab_empty() {
            let (title, text, guide) = self.tab.texts(self.texts);
            let panel = panel(title, self.theme);
            frame.render_widget(Paragraph::new(guided(text, guide)).block(panel), area);
            return;
        }
        match self.tab {
            Tab::Podcasts => self.draw_podcasts(frame, area),
            Tab::Lists => self.draw_lists(frame, area),
            Tab::Tracks => self.draw_tracks(frame, area),
            Tab::Downloads => self.draw_downloads(frame, area),
            Tab::About => self.draw_about(frame, area),
        }
    }

    /// Whether the selected tab shows only what to do first. The Downloads tab draws that itself,
    /// above its charts.
    fn is_tab_empty(&self) -> bool {
        match self.tab {
            Tab::Podcasts => self.library.podcasts.is_empty(),
            Tab::Lists => self.library.lists.is_empty(),
            Tab::Tracks => self.library.tracks.is_empty(),
            Tab::Downloads | Tab::About => false,
        }
    }

    fn draw_open_dialog(&mut self, frame: &mut Frame) {
        let (texts, theme) = (self.texts, self.theme);
        let text_width = usize::from(DIALOG_SIZE.width - PANEL_MARGIN);
        let (size, title, text) = match &mut self.dialog {
            None => return,
            Some(Dialog::Help) => (help::SIZE, texts.help, help::text(texts)),
            Some(Dialog::Input(kind, input)) => {
                let title = match kind {
                    Input::Podcast => texts.add_podcast,
                    Input::NewList => texts.new_list,
                    Input::RenameList => texts.rename_list,
                    Input::Track => texts.add_track_url,
                };
                let text = format!("{}\n{}", end(&clean(input), text_width), texts.input_keys);
                (DIALOG_SIZE, title, text)
            }
            Some(Dialog::ChooseList { selection, .. }) => {
                lists::draw_choice(frame, &self.library.lists, selection, texts, theme);
                return;
            }
            Some(_) => {
                let (title, question) = self.confirmation(text_width);
                let text = format!("{question}\n{}", texts.confirm_keys);
                (DIALOG_SIZE, title, text)
            }
        };
        draw_dialog(frame, size, title, &text, theme);
    }

    /// The title and the question of the open confirmation dialog, at most `max_width` cells wide.
    fn confirmation(&self, max_width: usize) -> (&'static str, String) {
        let texts = self.texts;
        let remove = |title: &str| fit_question(texts.remove_question, title, max_width);
        match &self.dialog {
            Some(Dialog::RemovePodcast) => (texts.remove_podcast, self.remove_question(max_width)),
            Some(Dialog::DeleteFile { title, .. }) => {
                let question = fit_question(texts.delete_question, title, max_width);
                (texts.delete_file, question)
            }
            Some(Dialog::RemoveList) => {
                let name = self.selected_list().map_or("", |list| &list.name);
                (texts.remove_list, remove(name))
            }
            Some(Dialog::RemoveItem) => {
                let item = self.selected_item();
                let title = item.map_or_else(String::new, |item| self.title(&item));
                (texts.remove_from_list, remove(&title))
            }
            Some(Dialog::RemoveTrack) => (texts.remove_track, remove(self.selected_title())),
            _ => ("", String::new()),
        }
    }
}

/// The text of an empty view: `text` on its first row and `guide` on its third (easy-controls FR-5).
fn guided(text: &str, guide: &str) -> String {
    format!("{text}\n\n{guide}")
}

impl App {
    /// The number of list rows that the content panel shows, which a page key moves by.
    fn page(&self) -> usize {
        // The tab bar, the status line, the borders of the content panel, the player panel,
        // and in the Downloads tab the empty row and the two charts below the list (charts FR-5).
        let charts = if self.tab == Tab::Downloads { 3 } else { 0 };
        let fixed = 4 + self.player_height() + charts;
        usize::from(self.size.height.saturating_sub(fixed))
    }

    /// The rows of the player panel on the current screen (player-wave FR-1).
    fn player_height(&self) -> u16 {
        player::panel_height(self.size.height, self.player.loaded_item().is_some())
    }
}

fn is_too_small(size: Size) -> bool {
    size.width < MIN_SIZE.width || size.height < MIN_SIZE.height
}

/// Whether `key` is `Ctrl+V` or `Shift+Insert`, which paste the clipboard (url-paste FR-4).
fn is_paste_key(key: &KeyEvent) -> bool {
    match key.code {
        KeyCode::Char('v') => key.modifiers == KeyModifiers::CONTROL,
        KeyCode::Insert => key.modifiers == KeyModifiers::SHIFT,
        _ => false,
    }
}

/// Whether Ctrl or Alt is held, which makes `key` a different key from the plain one.
fn has_command_modifier(key: &KeyEvent) -> bool {
    key.modifiers
        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
}

#[cfg(test)]
mod tests {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::crossterm::event::KeyEventKind;

    use super::*;
    use crate::{Episode, ItemState, PlaybackEvent, Podcast};

    /// The rows of the screen that `app` draws, without spaces at the end.
    fn rows(app: &mut App, width: u16, height: u16) -> Vec<String> {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| app.draw(frame)).unwrap();
        let buffer = terminal.backend().buffer();
        (0..height)
            .map(|y| {
                let row: String = (0..width).map(|x| buffer[(x, y)].symbol()).collect();
                row.trim_end().to_owned()
            })
            .collect()
    }

    /// The default settings with the `dark` theme, whose borders the expectations show.
    fn dark() -> Config {
        Config {
            theme: Theme::Dark,
            ..Config::default()
        }
    }

    fn press(app: &mut App, code: KeyCode) -> ControlFlow<Vec<Action>, Vec<Action>> {
        app.handle_event(Event::Terminal(TerminalEvent::Key(code.into())))
    }

    #[test]
    fn fr_6_esc_without_a_dialog_does_nothing() {
        let mut app = App::new(Size::new(80, 24), Config::default(), Library::default());
        let before = rows(&mut app, 80, 24);

        assert!(press(&mut app, KeyCode::Esc).is_continue());

        assert_eq!(rows(&mut app, 80, 24), before);
    }

    #[test]
    fn c_1_keys_of_later_features_do_nothing() {
        let mut app = App::new(Size::new(80, 24), Config::default(), Library::default());
        let before = rows(&mut app, 80, 24);

        for code in [
            KeyCode::Char('0'),
            KeyCode::Char('6'),
            KeyCode::Char('c'),
            KeyCode::Char('j'),
            KeyCode::Char(' '),
            KeyCode::Enter,
            KeyCode::Down,
        ] {
            assert!(press(&mut app, code).is_continue(), "{code:?}");
            assert_eq!(rows(&mut app, 80, 24), before, "{code:?}");
        }
    }

    #[test]
    fn c_1_key_releases_and_ctrl_or_alt_combinations_do_nothing() {
        let mut app = App::new(Size::new(80, 24), Config::default(), Library::default());
        let before = rows(&mut app, 80, 24);

        for code in ['q', '2', '?'].map(KeyCode::Char) {
            for key in [
                KeyEvent::new(code, KeyModifiers::CONTROL),
                KeyEvent::new(code, KeyModifiers::ALT),
                KeyEvent::new_with_kind(code, KeyModifiers::NONE, KeyEventKind::Release),
            ] {
                assert!(
                    app.handle_event(Event::Terminal(TerminalEvent::Key(key)))
                        .is_continue(),
                    "{key:?}"
                );
                assert_eq!(rows(&mut app, 80, 24), before, "{key:?}");
            }
        }
    }

    #[test]
    fn c_8_q_quits_on_a_small_terminal_with_help_open() {
        let mut app = App::new(Size::new(80, 24), Config::default(), Library::default());
        assert!(press(&mut app, KeyCode::Char('?')).is_continue());
        assert!(
            app.handle_event(Event::Terminal(TerminalEvent::Resize(79, 24)))
                .is_continue()
        );

        assert!(press(&mut app, KeyCode::Char('q')).is_break());
    }

    /// The terminal may be resized between reading its size and the first event.
    #[test]
    fn fr_10_keys_follow_the_size_that_was_last_drawn() {
        let mut app = App::new(Size::new(79, 24), dark(), Library::default());
        rows(&mut app, 80, 24);
        assert!(press(&mut app, KeyCode::Char('2')).is_continue());
        assert!(rows(&mut app, 80, 24)[1].starts_with("╭ My Lists ─"));

        rows(&mut app, 79, 24);
        assert!(press(&mut app, KeyCode::Char('3')).is_continue());
        assert!(rows(&mut app, 80, 24)[1].starts_with("╭ My Lists ─"));
    }

    #[test]
    fn fr_5_help_is_centered_on_a_larger_terminal() {
        let mut app = App::new(Size::new(100, 31), dark(), Library::default());
        assert!(press(&mut app, KeyCode::Char('?')).is_continue());

        let rows = rows(&mut app, 100, 31);

        // The 50x21 dialog has 25 columns and 5 rows free on each side.
        let inside = |row: usize| rows[row - 1].chars().skip(25).take(50).collect::<String>();
        assert_eq!(inside(6), format!("╭ Help {}╮", "─".repeat(42)));
        assert_eq!(inside(26), format!("╰{}╯", "─".repeat(48)));
    }

    #[test]
    fn fr_10_size_message_is_cut_off_at_the_right_edge() {
        let mut app = App::new(Size::new(10, 2), Config::default(), Library::default());
        assert_eq!(rows(&mut app, 10, 2), ["Terminal t", ""]);
    }

    #[test]
    fn fr_10_size_message_survives_a_one_cell_terminal() {
        let mut app = App::new(Size::new(1, 1), Config::default(), Library::default());
        assert_eq!(rows(&mut app, 1, 1), ["T"]);
    }

    #[test]
    fn fr_10_one_large_side_does_not_make_up_for_a_small_one() {
        let mut wide = App::new(Size::new(200, 23), Config::default(), Library::default());
        assert_eq!(
            rows(&mut wide, 200, 23)[0],
            "Terminal too small: 200x23 (need 80x24)"
        );
        let mut tall = App::new(Size::new(79, 60), Config::default(), Library::default());
        assert_eq!(
            rows(&mut tall, 79, 60)[0],
            "Terminal too small: 79x60 (need 80x24)"
        );
    }

    /// The app with the episodes `E1` and `E2`, both downloaded, new and played on 2026-12-01.
    fn with_episodes() -> App {
        let time = "2026-12-01T10:00:00Z".parse().ok();
        let episode = |id: &str| Episode {
            id: id.to_owned(),
            title: id.to_owned(),
            published: None,
            audio_url: String::new(),
            state: ItemState {
                file: Some(format!("{id}.mp3")),
                size: Some(1),
                downloaded_at: time,
                played_at: time,
                new: true,
                ..ItemState::default()
            },
        };
        let podcast = Podcast {
            url: "a".to_owned(),
            title: "A".to_owned(),
            episodes: ["E1", "E2"].map(episode).into(),
        };
        let library = Library {
            podcasts: vec![podcast],
            ..Library::default()
        };
        App::new(Size::new(80, 24), dark(), library)
    }

    fn actions(app: &mut App, event: Event) -> Vec<Action> {
        let (ControlFlow::Break(actions) | ControlFlow::Continue(actions)) =
            app.handle_event(event);
        actions
    }

    fn key(code: KeyCode) -> Event {
        Event::Terminal(TerminalEvent::Key(code.into()))
    }

    /// The files of the episodes in the library that `actions` save.
    fn saved_files(actions: &[Action]) -> Vec<Option<&str>> {
        let Some(Action::SaveLibrary(library)) = actions.last() else {
            panic!("{actions:?}");
        };
        let episodes = library.podcasts[0].episodes.iter();
        episodes.map(|e| e.state.file.as_deref()).collect()
    }

    #[test]
    fn an_event_with_several_changes_saves_once_and_last() {
        let mut app = with_episodes();
        actions(&mut app, key(KeyCode::Enter));
        actions(&mut app, key(KeyCode::Enter));
        let progress = Event::Playback(PlaybackEvent::Progress {
            id: 0,
            seeks: 0,
            position: 5,
            length: None,
        });
        assert_eq!(actions(&mut app, progress), []);
        actions(&mut app, key(KeyCode::Down));

        // Saves the position of `E1` and removes the mark of `E2`.
        let actions = actions(&mut app, key(KeyCode::Enter));

        let [Action::Playback(_), Action::SaveLibrary(library)] = &actions[..] else {
            panic!("{actions:?}");
        };
        let episodes = &library.podcasts[0].episodes;
        assert_eq!(episodes[0].state.position, 5);
        assert!(!episodes[1].state.new);
    }

    /// Otherwise the file would stay without an item if the deletion fails and the program ends.
    #[test]
    fn a_saved_library_has_a_file_until_its_deletion_succeeds() {
        let mut app = with_episodes();
        let started = Event::Started("2026-12-20T10:00:00Z".parse().unwrap());
        assert_eq!(actions(&mut app, started).len(), 2);
        let both = [Some("E1.mp3"), Some("E2.mp3")];
        assert_eq!(
            saved_files(&actions(&mut app, key(KeyCode::Char('-')))),
            both
        );

        let ended = |file: &str, result| Event::FileDeleted {
            title: String::new(),
            file: file.to_owned(),
            result,
        };
        let deleted = actions(&mut app, ended("E1.mp3", Ok(())));
        assert_eq!(saved_files(&deleted), [None, both[1]]);
        actions(&mut app, ended("E2.mp3", Err("denied".to_owned())));
        let changed = actions(&mut app, key(KeyCode::Char('-')));
        assert_eq!(saved_files(&changed), [None, both[1]]);
    }

    /// The app with the `Add podcast` input open, holding `input`.
    fn with_input(input: &str) -> App {
        let mut app = App::new(Size::new(80, 24), dark(), Library::default());
        app.dialog = Some(Dialog::Input(Input::Podcast, input.to_owned()));
        app
    }

    /// The text that the open input holds, or `None` without an input dialog.
    fn input(app: &App) -> Option<&str> {
        match &app.dialog {
            Some(Dialog::Input(_, input)) => Some(input),
            _ => None,
        }
    }

    #[test]
    fn url_paste_fr_2_text_is_added_at_the_end() {
        let mut app = with_input("ab");
        app.paste("cd");
        assert_eq!(input(&app), Some("abcd"));
    }

    #[test]
    fn url_paste_fr_2_empty_text_changes_nothing() {
        let mut app = with_input("ab");
        app.paste("");
        assert_eq!(input(&app), Some("ab"));
    }

    #[test]
    fn url_paste_fr_2_only_whitespace_is_kept_as_spaces() {
        let mut app = with_input("ab");
        app.paste("  \t\n");
        assert_eq!(input(&app), Some("ab    "));
    }

    /// The stored input holds the spaces, not only the drawn one (C-26 cleans only the screen).
    #[test]
    fn url_paste_fr_2_crlf_and_tab_become_spaces() {
        let mut app = with_input("ab");
        app.paste("c\r\nd\te");
        assert_eq!(input(&app), Some("abc  d e"));
    }

    #[test]
    fn url_paste_fr_2_trailing_line_break_becomes_a_space() {
        let mut app = with_input("");
        app.paste("https://a.example/rss\n");
        assert_eq!(input(&app), Some("https://a.example/rss "));
    }

    #[test]
    fn url_paste_fr_2_other_control_characters_become_spaces() {
        let mut app = with_input("");
        app.paste("a\x1b[31mb\x7f");
        assert_eq!(input(&app), Some("a [31mb "));
    }

    #[test]
    fn url_paste_fr_3_without_a_dialog_nothing_changes() {
        let mut app = App::new(Size::new(80, 24), dark(), Library::default());
        app.paste("a");
        assert!(app.dialog.is_none());
    }

    #[test]
    fn url_paste_fr_3_confirmation_dialog_is_kept() {
        let mut app = App::new(Size::new(80, 24), dark(), Library::default());
        app.dialog = Some(Dialog::RemovePodcast);
        app.paste("y");
        assert!(matches!(app.dialog, Some(Dialog::RemovePodcast)));
    }

    /// C-11: a full-width character that does not fit is left out, not cut in half.
    #[test]
    fn ui_language_fr_4_size_message_is_cut_between_full_width_characters() {
        let config = Config {
            language: crate::Language::Ja,
            ..Config::default()
        };
        for (width, expected) in [(10, "端末が小さ"), (9, "端末が小"), (2, "端"), (1, "")]
        {
            let mut app = App::new(Size::new(width, 1), config.clone(), Library::default());
            let row = rows(&mut app, width, 1).remove(0);
            // The cell after each full-width character is a space.
            assert_eq!(row.replace(' ', ""), expected, "{width}");
        }
    }
}
