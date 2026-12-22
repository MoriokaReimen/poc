//! The app: `Core` is its logic, `Ui` its screen, and [`App`] connects them.

mod about;
mod charts;
mod core;
mod description;
mod downloads;
mod help;
mod hints;
mod lists;
mod mcp;
mod mouse;
mod notice;
mod player;
mod podcasts;
mod search;
mod tab;
mod tracks;
mod ui;

use std::ops::ControlFlow;
use std::time::Duration;

use ratatui::Frame;
use ratatui::crossterm::event::{Event as TerminalEvent, KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Size;

use self::core::Core;
use self::notice::Notice;
use self::tab::Tab;
use self::ui::{Confirm, Dialog, Input, Ui, is_too_small};
use crate::text::Texts;
use crate::{Action, Config, Event, ItemKey, Library, Paths};

/// The app: its logic, its screen, and what the user does with them.
///
/// Only it sees both: it asks the screen what is selected, and changes the library with that.
pub struct App {
    core: Core,
    ui: Ui,
}

impl App {
    /// Creates the app as it is at startup, with the Podcasts tab selected.
    ///
    /// `size` is the size of the terminal. Until the first draw, it decides whether keys other than
    /// the quit keys work.
    /// `config` holds the settings of the user. [`Language::Auto`](crate::Language::Auto) gives
    /// English texts, so resolve the language first. `library` is what the last run saved.
    pub fn new(size: Size, config: Config, library: Library) -> Self {
        let parallel = config.download.parallel;
        Self {
            core: Core::new(parallel, config.update, config.auto_delete, library),
            ui: Ui::new(size, config.theme, config.language.texts()),
        }
    }

    /// Uses `paths` as the file locations that the About tab shows (about-tab FR-4). Without it,
    /// they are empty.
    #[must_use]
    pub fn with_paths(mut self, paths: Paths) -> Self {
        self.ui.about.paths = paths;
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
        actions.extend(self.core.take_save());
        if let Some(notice) = self.core.take_notice() {
            self.ui.show(&notice);
        }
        flow
    }

    fn handle_terminal_event(
        &mut self,
        event: &TerminalEvent,
    ) -> ControlFlow<Vec<Action>, Vec<Action>> {
        let actions = match *event {
            TerminalEvent::Resize(width, height) => {
                self.ui.size = Size::new(width, height);
                Vec::new()
            }
            TerminalEvent::Key(key) if key.is_press() => {
                if self.is_quit(&key) {
                    return self.quit();
                }
                self.ui.message = None;
                self.handle_key(&key)
            }
            TerminalEvent::Mouse(mouse) => self.handle_mouse(mouse),
            TerminalEvent::Paste(ref text) => {
                // C-8: the input is hidden on a small terminal, so it takes no text.
                if !is_too_small(self.ui.size) {
                    self.ui.paste(text);
                }
                Vec::new()
            }
            _ => Vec::new(),
        };
        ControlFlow::Continue(actions)
    }

    /// Ends the app, with the last actions.
    fn quit(&mut self) -> ControlFlow<Vec<Action>, Vec<Action>> {
        self.core.save_position();
        ControlFlow::Break(Vec::new())
    }

    /// Handles the result of background work or a tool call, and keeps the items selected whose
    /// rows it moves.
    fn handle_result(&mut self, event: Event) -> Vec<Action> {
        // A check for updates can move the rows of the Downloads tab and of the open episode list,
        // and a tool call those of the Downloads tab. A download that ends while another tab is
        // open leaves the selection on its row.
        let is_check = matches!(event, Event::FeedChecked { .. });
        let is_call = matches!(event, Event::ToolCalled(_));
        let follows = self.ui.tab == Tab::Downloads || is_check || is_call;
        let download = self.ui.selected_download(&self.core);
        let download = download.filter(|_| follows).map(|item| item.key);
        let episode = self.ui.selected_episode(&self.core).filter(|_| is_check);
        let actions = self.apply_result(event);
        if let Some(item) = download {
            self.ui.reselect_download(&self.core, &item);
        }
        if let Some(item) = episode {
            self.ui.reselect_episode(&self.core, &item);
        }
        actions
    }

    /// Handles `event` here if it needs the screen, and otherwise hands it to the logic.
    fn apply_result(&mut self, event: Event) -> Vec<Action> {
        match event {
            Event::ClipboardRead(result) => self.clipboard_read(result),
            Event::YtDlpVersion(result) => {
                self.ui.about.version = Some(result);
                Vec::new()
            }
            Event::DescriptionLoaded { url, id, result } => {
                self.description_loaded(url, id, result)
            }
            Event::ToolCalled(call) => self.call_tool(call),
            Event::McpStarted(result) => self.mcp_started(result),
            event => self.core.handle_result(event),
        }
    }

    /// Whether a tick at `time`, the time since the start of the program, would change the screen:
    /// only a tick in a new second does, because it moves the speed chart on (charts FR-7).
    pub fn is_new_second(&self, time: Duration) -> bool {
        self.core.is_new_second(time)
    }

    fn is_quit(&self, key: &KeyEvent) -> bool {
        match key.code {
            KeyCode::Char('c') => key.modifiers.contains(KeyModifiers::CONTROL),
            // Dialogs are not visible on a small terminal, so they do not block `q` there.
            KeyCode::Char('q') => {
                !has_command_modifier(key)
                    && (self.ui.dialog.is_none() || is_too_small(self.ui.size))
            }
            _ => false,
        }
    }

    fn handle_key(&mut self, key: &KeyEvent) -> Vec<Action> {
        if is_too_small(self.ui.size) {
            return Vec::new();
        }
        // Before the modifier check, which would drop `Ctrl+V` (url-paste FR-4).
        if self.ui.is_input_open() && is_paste_key(key) {
            return vec![Action::ReadClipboard { primary: false }];
        }
        if has_command_modifier(key) {
            return Vec::new();
        }
        self.handle_plain_key(key.code)
    }

    /// Handles a key without Ctrl or Alt, in the open dialog or else the main screen.
    fn handle_plain_key(&mut self, code: KeyCode) -> Vec<Action> {
        match self.ui.dialog {
            Some(Dialog::Help) => {
                if matches!(code, KeyCode::Char('?') | KeyCode::Esc) {
                    self.ui.dialog = None;
                }
            }
            Some(Dialog::Input(..)) => return self.handle_input_key(code),
            Some(Dialog::ChooseList { .. }) => return self.handle_choice_key(code),
            Some(Dialog::Search { .. }) => self.handle_search_key(code),
            Some(Dialog::Description { .. }) => self.handle_description_key(code),
            Some(Dialog::Confirm(_)) => return self.handle_confirmation_key(code),
            None => return self.handle_main_key(code),
        }
        Vec::new()
    }

    /// Handles a key while an input dialog is open.
    fn handle_input_key(&mut self, code: KeyCode) -> Vec<Action> {
        let Some(Dialog::Input(kind, input)) = &mut self.ui.dialog else {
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
            KeyCode::Esc => self.ui.dialog = None,
            _ => {}
        }
        Vec::new()
    }

    /// Handles a key while a confirmation dialog is open.
    fn handle_confirmation_key(&mut self, code: KeyCode) -> Vec<Action> {
        if !matches!(code, KeyCode::Char('y' | 'n') | KeyCode::Esc) {
            return Vec::new();
        }
        let dialog = self.ui.dialog.take().filter(|_| code == KeyCode::Char('y'));
        let Some(Dialog::Confirm(confirm)) = dialog else {
            return Vec::new();
        };
        match confirm {
            Confirm::RemovePodcast => self.remove_selected_podcast(),
            Confirm::DeleteFile { file, .. } => self.core.delete_file(&file),
            Confirm::RemoveList => self.remove_selected_list(),
            Confirm::RemoveItem => self.remove_selected_item(),
            Confirm::RemoveTrack => self.remove_selected_track(),
        }
    }

    /// Handles a key while no dialog is open.
    fn handle_main_key(&mut self, code: KeyCode) -> Vec<Action> {
        if let Some(actions) = self.handle_player_key(code) {
            return actions;
        }
        match code {
            KeyCode::Char('?') => self.ui.dialog = Some(Dialog::Help),
            KeyCode::Char('/') => self.ui.open_search(&self.core),
            KeyCode::Tab => self.ui.tab = self.ui.tab.next(),
            KeyCode::BackTab => self.ui.tab = self.ui.tab.previous(),
            KeyCode::Char('r') => return self.core.start_check(true),
            KeyCode::Char(digit @ '1'..='9') => {
                let tab = Tab::ALL.get(usize::from(digit as u8 - b'1'));
                self.ui.tab = tab.copied().unwrap_or(self.ui.tab);
            }
            _ => return self.handle_tab_key(code),
        }
        Vec::new()
    }

    /// Handles a key whose meaning depends on the tab.
    fn handle_tab_key(&mut self, code: KeyCode) -> Vec<Action> {
        match self.ui.tab {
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
            KeyCode::Enter => self.core.play(item, list),
            KeyCode::Char('d') => self.core.request_download(item),
            KeyCode::Char('p') => self.choose_list(item),
            KeyCode::Char('i') => self.open_description(item),
            _ => Vec::new(),
        }
    }

    /// Shows an error message, and returns the action that logs it in English.
    fn show_error(&mut self, text: impl Fn(&Texts) -> String + 'static) -> Vec<Action> {
        let (notice, log) = Notice::error(text);
        self.ui.show(&notice);
        vec![log]
    }

    /// Shows that `url` is loading.
    fn show_loading(&mut self, url: &str) {
        let url = url.to_owned();
        self.ui
            .show(&Notice::info(move |texts| (texts.loading)(&url)));
    }

    /// Applies the text read from the clipboard, or shows why it cannot be read (url-paste FR-6).
    fn clipboard_read(&mut self, result: Result<String, String>) -> Vec<Action> {
        match result {
            Ok(text) => {
                self.ui.paste(&text);
                Vec::new()
            }
            Err(reason) => self.show_error(move |texts| (texts.cannot_paste)(&reason)),
        }
    }

    /// Keeps the URL of the MCP server for the About tab, or shows why it does not run (mcp-server
    /// FR-5, FR-6).
    fn mcp_started(&mut self, result: Result<String, String>) -> Vec<Action> {
        let error = result.as_ref().err().cloned();
        self.ui.about.mcp = Some(result);
        error.map_or_else(Vec::new, |reason| {
            self.show_error(move |texts| (texts.cannot_start_mcp)(&reason))
        })
    }

    /// Draws the whole screen, or only the size message when the terminal is too small.
    pub fn draw(&mut self, frame: &mut Frame) {
        self.ui.draw(&self.core, frame);
    }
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
    use crate::Theme;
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
        let mut app = App::new(Size::new(100, 32), dark(), Library::default());
        assert!(press(&mut app, KeyCode::Char('?')).is_continue());

        let rows = rows(&mut app, 100, 32);

        // The 50x23 dialog has 25 columns free on each side, 4 rows above and 5 rows below
        // (episode-description FR-20).
        let inside = |row: usize| rows[row - 1].chars().skip(25).take(50).collect::<String>();
        assert_eq!(inside(5), format!("╭ Help {}╮", "─".repeat(42)));
        assert_eq!(inside(27), format!("╰{}╯", "─".repeat(48)));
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
        app.ui.dialog = Some(Dialog::Input(Input::Podcast, input.to_owned()));
        app
    }

    /// The text that the open input holds, or `None` without an input dialog.
    fn input(app: &App) -> Option<&str> {
        match &app.ui.dialog {
            Some(Dialog::Input(_, input)) => Some(input),
            _ => None,
        }
    }

    #[test]
    fn url_paste_fr_2_text_is_added_at_the_end() {
        let mut app = with_input("ab");
        app.ui.paste("cd");
        assert_eq!(input(&app), Some("abcd"));
    }

    #[test]
    fn url_paste_fr_2_empty_text_changes_nothing() {
        let mut app = with_input("ab");
        app.ui.paste("");
        assert_eq!(input(&app), Some("ab"));
    }

    #[test]
    fn url_paste_fr_2_only_whitespace_is_kept_as_spaces() {
        let mut app = with_input("ab");
        app.ui.paste("  \t\n");
        assert_eq!(input(&app), Some("ab    "));
    }

    /// The stored input holds the spaces, not only the drawn one (C-26 cleans only the screen).
    #[test]
    fn url_paste_fr_2_crlf_and_tab_become_spaces() {
        let mut app = with_input("ab");
        app.ui.paste("c\r\nd\te");
        assert_eq!(input(&app), Some("abc  d e"));
    }

    #[test]
    fn url_paste_fr_2_trailing_line_break_becomes_a_space() {
        let mut app = with_input("");
        app.ui.paste("https://a.example/rss\n");
        assert_eq!(input(&app), Some("https://a.example/rss "));
    }

    #[test]
    fn url_paste_fr_2_other_control_characters_become_spaces() {
        let mut app = with_input("");
        app.ui.paste("a\x1b[31mb\x7f");
        assert_eq!(input(&app), Some("a [31mb "));
    }

    #[test]
    fn url_paste_fr_3_without_a_dialog_nothing_changes() {
        let mut app = App::new(Size::new(80, 24), dark(), Library::default());
        app.ui.paste("a");
        assert!(app.ui.dialog.is_none());
    }

    #[test]
    fn url_paste_fr_3_confirmation_dialog_is_kept() {
        let mut app = App::new(Size::new(80, 24), dark(), Library::default());
        app.ui.dialog = Some(Dialog::Confirm(Confirm::RemovePodcast));
        app.ui.paste("y");
        assert!(matches!(
            app.ui.dialog,
            Some(Dialog::Confirm(Confirm::RemovePodcast))
        ));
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
