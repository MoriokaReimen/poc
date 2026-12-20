//! State, key handling and drawing of the app.

use std::ops::ControlFlow;

use ratatui::Frame;
use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::{Constraint, Layout, Rect, Size};
use ratatui::style::{Style, Stylize};
use ratatui::text::Line;
use ratatui::widgets::{Block, BorderType, Clear, Padding, Paragraph, Tabs};

const MIN_SIZE: Size = Size::new(80, 24);

/// The title of each tab and its text while it is empty, in the order of the keys `1` to `4`.
const TABS: [(&str, &str); 4] = [
    ("Podcasts", "No podcasts yet"),
    ("My Lists", "No lists yet"),
    ("YouTube Music", "No tracks yet"),
    ("Downloads", "No downloads yet"),
];

const HELP_SIZE: Size = Size::new(40, 8);
const HELP: &str = "\
1-4     Go to tab
Tab     Next tab
?       Open or close help
Esc     Close
q       Quit
Ctrl+C  Quit";

/// The state of the app: the selected tab, an open dialog and the terminal size.
pub struct App {
    /// Index into `TABS`.
    tab: usize,
    help_open: bool,
    size: Size,
}

impl App {
    /// Creates the app as it is at startup, with the Podcasts tab selected.
    ///
    /// `size` is the size of the terminal. It decides whether keys other than the quit keys work.
    pub fn new(size: Size) -> Self {
        Self {
            tab: 0,
            help_open: false,
            size,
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
            KeyCode::Tab => self.tab = (self.tab + 1) % TABS.len(),
            KeyCode::Char(digit @ '1'..='4') => self.tab = usize::from(digit as u8 - b'1'),
            _ => {}
        }
    }

    /// Draws the whole screen, or only the size message when the terminal is too small.
    pub fn draw(&self, frame: &mut Frame) {
        let area = frame.area();
        if is_too_small(area.as_size()) {
            let (width, height) = (area.width, area.height);
            let message = format!("Terminal too small: {width}x{height} (need {MIN_SIZE})");
            frame.render_widget(message, area);
            return;
        }

        let [tab_bar, content, player, status] = area.layout(&Layout::vertical([
            Constraint::Length(1),
            Constraint::Fill(1),
            Constraint::Length(3),
            Constraint::Length(1),
        ]));
        let labels = (1..)
            .zip(TABS)
            .map(|(key, (title, _))| format!(" {key} {title} "));
        let tabs = Tabs::new(labels)
            .padding("", "")
            .select(self.tab)
            .highlight_style(Style::new().reversed());
        frame.render_widget(tabs, tab_bar);
        let (title, text) = TABS[self.tab];
        draw_panel(frame, content, title, text);
        draw_panel(frame, player, "Player", "Nothing is playing");
        frame.render_widget(" ? Help  q Quit", status);

        if self.help_open {
            let dialog = area.centered(
                Constraint::Length(HELP_SIZE.width),
                Constraint::Length(HELP_SIZE.height),
            );
            frame.render_widget(Clear, dialog);
            draw_panel(frame, dialog, "Help", HELP);
        }
    }
}

fn is_too_small(size: Size) -> bool {
    size.width < MIN_SIZE.width || size.height < MIN_SIZE.height
}

/// Whether Ctrl or Alt is held, which makes `key` a different key from the plain one.
fn has_command_modifier(key: &KeyEvent) -> bool {
    key.modifiers
        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
}

/// Draws `text` in a bordered box with `title`, as panels and dialogs look.
fn draw_panel(frame: &mut Frame, area: Rect, title: &str, text: &str) {
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .title(Line::from(format!(" {title} ")).cyan())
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
    fn rows(app: &App, width: u16, height: u16) -> Vec<String> {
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
        let mut app = App::new(Size::new(80, 24));
        let before = rows(&app, 80, 24);

        assert!(press(&mut app, KeyCode::Esc).is_continue());

        assert_eq!(rows(&app, 80, 24), before);
    }

    #[test]
    fn c_1_keys_of_later_features_do_nothing() {
        let mut app = App::new(Size::new(80, 24));
        let before = rows(&app, 80, 24);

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
            assert_eq!(rows(&app, 80, 24), before, "{code:?}");
        }
    }

    #[test]
    fn c_1_key_releases_and_ctrl_or_alt_combinations_do_nothing() {
        let mut app = App::new(Size::new(80, 24));
        let before = rows(&app, 80, 24);

        for code in ['q', '2', '?'].map(KeyCode::Char) {
            for key in [
                KeyEvent::new(code, KeyModifiers::CONTROL),
                KeyEvent::new(code, KeyModifiers::ALT),
                KeyEvent::new_with_kind(code, KeyModifiers::NONE, KeyEventKind::Release),
            ] {
                assert!(app.handle_event(&Event::Key(key)).is_continue(), "{key:?}");
                assert_eq!(rows(&app, 80, 24), before, "{key:?}");
            }
        }
    }

    #[test]
    fn c_8_q_quits_on_a_small_terminal_with_help_open() {
        let mut app = App::new(Size::new(80, 24));
        assert!(press(&mut app, KeyCode::Char('?')).is_continue());
        assert!(app.handle_event(&Event::Resize(79, 24)).is_continue());

        assert!(press(&mut app, KeyCode::Char('q')).is_break());
    }

    #[test]
    fn fr_5_help_is_centered_on_a_larger_terminal() {
        let mut app = App::new(Size::new(100, 30));
        assert!(press(&mut app, KeyCode::Char('?')).is_continue());

        let rows = rows(&app, 100, 30);

        // The 40x8 dialog of help-80x24.txt has 30 columns and 11 rows free on each side.
        let inside = |row: usize| rows[row - 1].chars().skip(30).take(40).collect::<String>();
        assert_eq!(inside(12), format!("╭ Help {}╮", "─".repeat(32)));
        assert_eq!(inside(19), format!("╰{}╯", "─".repeat(38)));
    }

    #[test]
    fn fr_10_size_message_is_cut_off_at_the_right_edge() {
        let app = App::new(Size::new(10, 2));
        assert_eq!(rows(&app, 10, 2), ["Terminal t", ""]);
    }

    #[test]
    fn fr_10_size_message_survives_a_one_cell_terminal() {
        let app = App::new(Size::new(1, 1));
        assert_eq!(rows(&app, 1, 1), ["T"]);
    }

    #[test]
    fn fr_10_one_large_side_does_not_make_up_for_a_small_one() {
        let wide = App::new(Size::new(200, 23));
        assert_eq!(
            rows(&wide, 200, 23)[0],
            "Terminal too small: 200x23 (need 80x24)"
        );
        let tall = App::new(Size::new(79, 60));
        assert_eq!(
            rows(&tall, 79, 60)[0],
            "Terminal too small: 79x60 (need 80x24)"
        );
    }
}
