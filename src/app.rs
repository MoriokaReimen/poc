//! State, key handling and drawing of the app.

use std::ops::ControlFlow;

use ratatui::Frame;
use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::{Constraint, Layout, Rect, Size};
use ratatui::style::{Color, Style};
use ratatui::text::Line;
use ratatui::widgets::{Block, BorderType, Clear, Padding, Paragraph, Tabs};

use crate::text::Texts;
use crate::{Config, Theme};

const MIN_SIZE: Size = Size::new(80, 24);

const TAB_COUNT: usize = 4;

const HELP_SIZE: Size = Size::new(40, 8);
/// The cells from the start of a key name to its description.
const HELP_KEY_WIDTH: usize = 8;

/// The state of the app: the selected tab, an open dialog and the terminal size.
pub struct App {
    /// Index into the result of `tabs`.
    tab: usize,
    help_open: bool,
    /// The size that was last drawn or reported by a resize.
    size: Size,
    theme: Theme,
    texts: &'static Texts,
}

impl App {
    /// Creates the app as it is at startup, with the Podcasts tab selected.
    ///
    /// `size` is the size of the terminal. Until the first draw, it decides whether keys other than
    /// the quit keys work.
    /// `config` holds the settings of the user. [`Language::Auto`](crate::Language::Auto) gives
    /// English texts, so resolve the language first.
    pub fn new(size: Size, config: Config) -> Self {
        Self {
            tab: 0,
            help_open: false,
            size,
            theme: config.theme,
            texts: config.language.texts(),
        }
    }

    /// Applies a key press or a resize to the state.
    ///
    /// Returns [`ControlFlow::Break`] when the user quits.
    pub fn handle_event(&mut self, event: &Event) -> ControlFlow<()> {
        match event {
            Event::Resize(width, height) => self.size = Size::new(*width, *height),
            Event::Key(key) if key.is_press() => {
                if self.is_quit(key) {
                    return ControlFlow::Break(());
                }
                self.handle_key(key);
            }
            _ => {}
        }
        ControlFlow::Continue(())
    }

    fn is_quit(&self, key: &KeyEvent) -> bool {
        match key.code {
            KeyCode::Char('c') => key.modifiers.contains(KeyModifiers::CONTROL),
            // Help is not visible on a small terminal, so it does not block `q` there.
            KeyCode::Char('q') => {
                !has_command_modifier(key) && (!self.help_open || is_too_small(self.size))
            }
            _ => false,
        }
    }

    fn handle_key(&mut self, key: &KeyEvent) {
        if is_too_small(self.size) || has_command_modifier(key) {
            return;
        }
        match key.code {
            KeyCode::Char('?') => self.help_open = !self.help_open,
            KeyCode::Esc => self.help_open = false,
            _ if self.help_open => {}
            KeyCode::Tab => self.tab = (self.tab + 1) % TAB_COUNT,
            KeyCode::Char(digit @ '1'..='4') => self.tab = usize::from(digit as u8 - b'1'),
            _ => {}
        }
    }

    /// Draws the whole screen, or only the size message when the terminal is too small.
    pub fn draw(&mut self, frame: &mut Frame) {
        let area = frame.area();
        self.size = area.as_size();
        if is_too_small(self.size) {
            frame.render_widget((self.texts.too_small)(self.size, MIN_SIZE), area);
            return;
        }

        let [tab_bar, content, player, status] = area.layout(&Layout::vertical([
            Constraint::Length(1),
            Constraint::Fill(1),
            Constraint::Length(3),
            Constraint::Length(1),
        ]));
        let texts = self.texts;
        let panels = tabs(texts);
        let labels = (1..)
            .zip(panels)
            .map(|(key, (title, _))| format!(" {key} {title} "));
        let tabs = Tabs::new(labels)
            .padding("", "")
            .select(self.tab)
            .highlight_style(Style::new().reversed());
        frame.render_widget(tabs, tab_bar);
        let accent = self.theme.accent();
        let (title, text) = panels[self.tab];
        draw_panel(frame, content, title, text, accent);
        draw_panel(
            frame,
            player,
            texts.player,
            texts.nothing_is_playing,
            accent,
        );
        frame.render_widget(texts.key_hints, status);

        if self.help_open {
            let dialog = area.centered(
                Constraint::Length(HELP_SIZE.width),
                Constraint::Length(HELP_SIZE.height),
            );
            frame.render_widget(Clear, dialog);
            draw_panel(frame, dialog, texts.help, &help(texts), accent);
        }
    }
}

/// The title of each tab and its text while it is empty, in the order of the keys `1` to `4`.
fn tabs(texts: &Texts) -> [(&'static str, &'static str); TAB_COUNT] {
    [
        (texts.podcasts, texts.no_podcasts),
        (texts.my_lists, texts.no_lists),
        (texts.youtube_music, texts.no_tracks),
        (texts.downloads, texts.no_downloads),
    ]
}

/// The text of the help dialog: one row per key, with the descriptions at the same column.
fn help(texts: &Texts) -> String {
    [
        ("1-4", texts.go_to_tab),
        ("Tab", texts.next_tab),
        ("?", texts.toggle_help),
        ("Esc", texts.close),
        ("q", texts.quit),
        ("Ctrl+C", texts.quit),
    ]
    .map(|(key, description)| {
        let gap = HELP_KEY_WIDTH.saturating_sub(Line::raw(key).width());
        format!("{key}{}{description}", " ".repeat(gap))
    })
    .join("\n")
}

fn is_too_small(size: Size) -> bool {
    size.width < MIN_SIZE.width || size.height < MIN_SIZE.height
}

/// Whether Ctrl or Alt is held, which makes `key` a different key from the plain one.
fn has_command_modifier(key: &KeyEvent) -> bool {
    key.modifiers
        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
}

/// Draws `text` in a bordered box with `title` in the color `accent`, as panels and dialogs look.
fn draw_panel(frame: &mut Frame, area: Rect, title: &str, text: &str, accent: Color) {
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .title(Line::styled(format!(" {title} "), accent))
        .padding(Padding::horizontal(1));
    frame.render_widget(Paragraph::new(text).block(block), area);
}

#[cfg(test)]
mod tests {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::crossterm::event::KeyEventKind;

    use super::*;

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

    fn press(app: &mut App, code: KeyCode) -> ControlFlow<()> {
        app.handle_event(&Event::Key(code.into()))
    }

    #[test]
    fn fr_6_esc_without_a_dialog_does_nothing() {
        let mut app = App::new(Size::new(80, 24), Config::default());
        let before = rows(&mut app, 80, 24);

        assert!(press(&mut app, KeyCode::Esc).is_continue());

        assert_eq!(rows(&mut app, 80, 24), before);
    }

    #[test]
    fn c_1_keys_of_later_features_do_nothing() {
        let mut app = App::new(Size::new(80, 24), Config::default());
        let before = rows(&mut app, 80, 24);

        for code in [
            KeyCode::Char('0'),
            KeyCode::Char('5'),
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
        let mut app = App::new(Size::new(80, 24), Config::default());
        let before = rows(&mut app, 80, 24);

        for code in ['q', '2', '?'].map(KeyCode::Char) {
            for key in [
                KeyEvent::new(code, KeyModifiers::CONTROL),
                KeyEvent::new(code, KeyModifiers::ALT),
                KeyEvent::new_with_kind(code, KeyModifiers::NONE, KeyEventKind::Release),
            ] {
                assert!(app.handle_event(&Event::Key(key)).is_continue(), "{key:?}");
                assert_eq!(rows(&mut app, 80, 24), before, "{key:?}");
            }
        }
    }

    #[test]
    fn c_8_q_quits_on_a_small_terminal_with_help_open() {
        let mut app = App::new(Size::new(80, 24), Config::default());
        assert!(press(&mut app, KeyCode::Char('?')).is_continue());
        assert!(app.handle_event(&Event::Resize(79, 24)).is_continue());

        assert!(press(&mut app, KeyCode::Char('q')).is_break());
    }

    /// The terminal may be resized between reading its size and the first event.
    #[test]
    fn fr_10_keys_follow_the_size_that_was_last_drawn() {
        let mut app = App::new(Size::new(79, 24), Config::default());
        rows(&mut app, 80, 24);
        assert!(press(&mut app, KeyCode::Char('2')).is_continue());
        assert!(rows(&mut app, 80, 24)[1].starts_with("╭ My Lists ─"));

        rows(&mut app, 79, 24);
        assert!(press(&mut app, KeyCode::Char('3')).is_continue());
        assert!(rows(&mut app, 80, 24)[1].starts_with("╭ My Lists ─"));
    }

    #[test]
    fn fr_5_help_is_centered_on_a_larger_terminal() {
        let mut app = App::new(Size::new(100, 30), Config::default());
        assert!(press(&mut app, KeyCode::Char('?')).is_continue());

        let rows = rows(&mut app, 100, 30);

        // The 40x8 dialog of help-80x24.txt has 30 columns and 11 rows free on each side.
        let inside = |row: usize| rows[row - 1].chars().skip(30).take(40).collect::<String>();
        assert_eq!(inside(12), format!("╭ Help {}╮", "─".repeat(32)));
        assert_eq!(inside(19), format!("╰{}╯", "─".repeat(38)));
    }

    #[test]
    fn fr_10_size_message_is_cut_off_at_the_right_edge() {
        let mut app = App::new(Size::new(10, 2), Config::default());
        assert_eq!(rows(&mut app, 10, 2), ["Terminal t", ""]);
    }

    #[test]
    fn fr_10_size_message_survives_a_one_cell_terminal() {
        let mut app = App::new(Size::new(1, 1), Config::default());
        assert_eq!(rows(&mut app, 1, 1), ["T"]);
    }

    #[test]
    fn fr_10_one_large_side_does_not_make_up_for_a_small_one() {
        let mut wide = App::new(Size::new(200, 23), Config::default());
        assert_eq!(
            rows(&mut wide, 200, 23)[0],
            "Terminal too small: 200x23 (need 80x24)"
        );
        let mut tall = App::new(Size::new(79, 60), Config::default());
        assert_eq!(
            rows(&mut tall, 79, 60)[0],
            "Terminal too small: 79x60 (need 80x24)"
        );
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
            let mut app = App::new(Size::new(width, 1), config.clone());
            let row = rows(&mut app, width, 1).remove(0);
            // The cell after each full-width character is a space.
            assert_eq!(row.replace(' ', ""), expected, "{width}");
        }
    }
}
