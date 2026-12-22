//! Helpers that the integration tests share.
#![allow(dead_code, reason = "each test file uses only some of the helpers")]

use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::ops::ControlFlow;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::thread;
use std::time::{Duration, Instant};

use poc::{Action, App, Config, Episode, Event, ItemState, Library, Podcast, Theme, Worker};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::buffer::{Buffer, CellWidth};
use ratatui::crossterm::event::{
    Event as TerminalEvent, KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent,
    MouseEventKind,
};
use ratatui::layout::Size;
use ratatui::style::{Modifier, Style};
use ratatui::text::Line;
use rustix::fs::OFlags;
use rustix::process::{Pid, Signal, kill_process};
use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};
use rustix::termios::{Winsize, tcsetwinsize};

/// `specs/about-tab/main-80x24.txt`, which replaces `specs/easy-controls/main-80x24.txt`, and
/// with it those of `volume-control` and `app-shell`.
pub const MAIN: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/specs/about-tab/main-80x24.txt"
));
/// `specs/episode-description/help-80x24.txt`, which replaces `specs/list-search/help-80x24.txt`,
/// and with it those of `about-tab`, `easy-controls`, `volume-control` and `feed-subscription`.
pub const HELP: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/specs/episode-description/help-80x24.txt"
));

pub const TAB: Event = press(KeyCode::Tab);
pub const ESC: Event = press(KeyCode::Esc);
pub const ENTER: Event = press(KeyCode::Enter);
pub const BACKSPACE: Event = press(KeyCode::Backspace);
pub const CTRL_C: Event = Event::Terminal(TerminalEvent::Key(KeyEvent::new(
    KeyCode::Char('c'),
    KeyModifiers::CONTROL,
)));

/// The event of pressing the key `code`.
pub const fn press(code: KeyCode) -> Event {
    Event::Terminal(TerminalEvent::Key(KeyEvent::new(code, KeyModifiers::NONE)))
}

pub const fn key(c: char) -> Event {
    press(KeyCode::Char(c))
}

/// `Shift+Tab` as crossterm reports it.
pub const SHIFT_TAB: Event = Event::Terminal(TerminalEvent::Key(KeyEvent::new(
    KeyCode::BackTab,
    KeyModifiers::SHIFT,
)));

/// A mouse event of `kind` on the cell at `column` and `row`, both counted from 1 as in the specs.
pub const fn mouse(kind: MouseEventKind, column: u16, row: u16) -> Event {
    Event::Terminal(TerminalEvent::Mouse(MouseEvent {
        kind,
        column: column - 1,
        row: row - 1,
        modifiers: KeyModifiers::NONE,
    }))
}

/// One step of the mouse wheel down, over the cell at `column` and `row`, counted from 1.
pub const fn wheel_down(column: u16, row: u16) -> Event {
    mouse(MouseEventKind::ScrollDown, column, row)
}

/// One step of the mouse wheel up, over the cell at `column` and `row`, counted from 1.
pub const fn wheel_up(column: u16, row: u16) -> Event {
    mouse(MouseEventKind::ScrollUp, column, row)
}

/// The rows of a fixture with a whole 80x24 screen, without spaces at the end.
pub fn fixture(text: &str) -> Vec<&str> {
    let rows: Vec<&str> = text.lines().map(str::trim_end).collect();
    assert_eq!(rows.len(), 24);
    rows
}

/// The number of terminal cells that `text` takes when ratatui draws it, one grapheme at a time.
pub fn cells(text: &str) -> usize {
    let line = Line::raw(text);
    let graphemes = line.styled_graphemes(Style::new());
    graphemes.map(|g| usize::from(g.symbol.cell_width())).sum()
}

/// The top border of a panel or dialog that is `width` cells wide.
pub fn panel_top(title: &str, width: usize) -> String {
    format!("╭ {title} {}╮", "─".repeat(width - cells(title) - 4))
}

/// A row of text in a panel or dialog that is `width` cells wide.
pub fn panel_row(text: &str, width: usize) -> String {
    format!("│ {text}{}│", " ".repeat(width - cells(text) - 3))
}

/// A whole row of an 80 cells wide screen with a list item that has no marker.
pub fn list_row(title: &str, right: &str) -> String {
    marked_row(' ', title, right)
}

/// A whole row of an 80 cells wide screen with a track, whose marker is `♪` (scifi-theme FR-9).
pub fn track_row(title: &str, right: &str) -> String {
    marked_row('♪', title, right)
}

/// A whole row of an 80 cells wide screen with a list item that has `marker` at column 3.
pub fn marked_row(marker: char, title: &str, right: &str) -> String {
    let gap = " ".repeat(74 - cells(title) - cells(right));
    panel_row(&format!("{marker} {title}{gap}{right}"), 80)
}

/// The app on an in-memory screen that is redrawn after each event.
pub struct Tui {
    pub app: App,
    pub terminal: Terminal<TestBackend>,
}

impl Tui {
    /// The app with `config`, but with the `dark` theme in place of `scifi`.
    ///
    /// The acceptance criteria of the features before `scifi-theme` describe the `dark` theme
    /// (scifi-theme, "Effect on existing tests"), so the default theme becomes `dark` here. A
    /// test of the `scifi` theme uses [`Tui::themed`].
    pub fn new(width: u16, height: u16, mut config: Config, library: Library) -> Self {
        if config.theme == Theme::Scifi {
            config.theme = Theme::Dark;
        }
        Self::themed(width, height, config, library)
    }

    /// The app with `config` as it is, theme included.
    pub fn themed(width: u16, height: u16, config: Config, library: Library) -> Self {
        let mut tui = Self {
            app: App::new(Size::new(width, height), config, library),
            terminal: Terminal::new(TestBackend::new(width, height)).unwrap(),
        };
        tui.draw();
        tui
    }

    /// An 80x24 screen in English.
    pub fn with_library(library: Library) -> Self {
        Self::new(80, 24, Config::default(), library)
    }

    fn draw(&mut self) {
        // ratatui relies on the terminal to blank the second half of an overwritten full-width
        // character. `TestBackend` does not do that, so every frame starts on an empty screen.
        self.terminal.clear().unwrap();
        self.terminal.draw(|frame| self.app.draw(frame)).unwrap();
    }

    /// Sends an event that must not end the app, and returns the actions that it starts.
    #[track_caller]
    pub fn send(&mut self, event: Event) -> Vec<Action> {
        let name = format!("{event:?}");
        let ControlFlow::Continue(actions) = self.app.handle_event(event) else {
            panic!("{name} ended the app");
        };
        self.draw();
        actions
    }

    /// Presses the key of each character, and returns the actions of them all.
    #[track_caller]
    pub fn type_text(&mut self, text: &str) -> Vec<Action> {
        text.chars().flat_map(|c| self.send(key(c))).collect()
    }

    /// Clicks with `button` on the cell at `column` and `row`, counted from 1: the button goes
    /// down and up again, as a terminal reports a click. Returns the actions of both events.
    #[track_caller]
    pub fn click_with(&mut self, button: MouseButton, column: u16, row: u16) -> Vec<Action> {
        let mut actions = self.send(mouse(MouseEventKind::Down(button), column, row));
        actions.extend(self.send(mouse(MouseEventKind::Up(button), column, row)));
        actions
    }

    /// A left click, see [`Tui::click_with`].
    #[track_caller]
    pub fn click(&mut self, column: u16, row: u16) -> Vec<Action> {
        self.click_with(MouseButton::Left, column, row)
    }

    /// The column, counted from 1, of the first cell of `text` in `row`, as the screen shows it.
    #[track_caller]
    pub fn find(&self, row: u16, text: &str) -> u16 {
        let buffer = self.buffer();
        let mut shown = String::new();
        let mut starts = Vec::new();
        let mut x = 0;
        while x < buffer.area.width {
            let symbol = buffer[(x, row - 1)].symbol();
            starts.push((shown.len(), x + 1));
            shown.push_str(symbol);
            x += cells(symbol).max(1) as u16;
        }
        let index = shown
            .find(text)
            .unwrap_or_else(|| panic!("{text:?} is not in row {row}: {shown:?}"));
        let (_, column) = starts.iter().rfind(|&&(start, _)| start <= index).unwrap();
        *column
    }

    pub fn resize(&mut self, width: u16, height: u16) {
        self.terminal.backend_mut().resize(width, height);
        self.send(Event::Terminal(TerminalEvent::Resize(width, height)));
    }

    pub fn buffer(&self) -> &Buffer {
        self.terminal.backend().buffer()
    }

    /// All rows, see [`rows`].
    pub fn rows(&self) -> Vec<String> {
        rows(self.buffer())
    }

    /// One row, counted from 1 as in the specs.
    pub fn row(&self, row: usize) -> String {
        self.rows().swap_remove(row - 1)
    }

    /// The rows of the content panel that are in reversed video, counted from 1.
    ///
    /// Checks that the reversed video covers columns 3 to `W`-2.
    #[track_caller]
    pub fn selected_rows(&self) -> Vec<u16> {
        let buffer = self.buffer();
        let (width, height) = (buffer.area.width, buffer.area.height);
        let reversed = |x, y| buffer[(x, y)].modifier.contains(Modifier::REVERSED);
        let mut selected = Vec::new();
        for y in 1..height - 4 {
            let columns: Vec<u16> = (0..width).filter(|&x| reversed(x, y)).collect();
            if !columns.is_empty() {
                let all: Vec<u16> = (2..width - 2).collect();
                assert_eq!(columns, all, "reversed columns (from 0) of row {}", y + 1);
                selected.push(y + 1);
            }
        }
        selected
    }
}

/// All rows, without spaces at the end and without the cell that follows a full-width character.
///
/// So two rows with equal text also have each character at the same column.
pub fn rows(buffer: &Buffer) -> Vec<String> {
    (0..buffer.area.height)
        .map(|y| {
            let mut row = String::new();
            let mut x = 0;
            while x < buffer.area.width {
                let symbol = buffer[(x, y)].symbol();
                row.push_str(symbol);
                x += cells(symbol).max(1) as u16;
            }
            row.trim_end().to_owned()
        })
        .collect()
}

/// The key names of the help dialog, in order.
pub const HELP_KEYS: [&str; 21] = [
    "1-5", "Tab", "j/k", "Enter", "Esc", "a", "x", "d", "Space", "h/l", "-/+ m", "</>", "p", "J/K",
    "e", "r", "/", "i", "?", "q", "Ctrl+C",
];
pub const HELP_JA: [&str; 21] = [
    "タブへ移動",
    "次のタブ",
    "下へ/上へ移動",
    "開く・再生",
    "閉じる・戻る",
    "追加",
    "削除",
    "ダウンロード",
    "一時停止・再開",
    "10秒戻る/30秒進む",
    "音量・ミュート",
    "速度",
    "リストに追加",
    "項目を下へ/上へ",
    "リスト名を変更",
    "更新を確認",
    "検索",
    "エピソードの説明",
    "ヘルプを開く・閉じる",
    "終了",
    "終了",
];
pub const HELP_ZH_CN: [&str; 21] = [
    "转到标签页",
    "下一个标签页",
    "向下/向上移动",
    "打开或播放",
    "关闭或返回",
    "添加",
    "删除",
    "下载",
    "暂停或继续",
    "后退10秒/前进30秒",
    "音量、静音",
    "速度",
    "加入列表",
    "下移/上移项目",
    "重命名列表",
    "检查更新",
    "搜索",
    "单集简介",
    "打开或关闭帮助",
    "退出",
    "退出",
];

/// Opens help on the start screen with `config` as file content, and checks the whole dialog:
/// columns 16 to 65 of rows 1 to 23 (episode-description FR-20).
#[track_caller]
pub fn assert_help(config: &str, title: &str, descriptions: [&str; 21]) {
    let config = Config::parse(config).unwrap();
    let mut tui = Tui::new(80, 24, config, Library::default());
    tui.send(key('?'));

    let mut expected = vec![panel_top(title, 50)];
    for (key, description) in HELP_KEYS.into_iter().zip(descriptions) {
        expected.push(panel_row(&format!("{key:<8}{description}"), 50));
    }
    expected.push(format!("╰{}╯", "─".repeat(48)));
    let dialog: Vec<String> = (1..=23).map(|row| columns(&tui, row, 16, 65)).collect();
    assert_eq!(dialog, expected);
    // A full-width character at column 15 would cover the left border.
    for y in 0..23 {
        assert_eq!(cells(tui.buffer()[(14, y)].symbol()), 1, "row {}", y + 1);
    }
}

/// The text in columns `first` to `last` of `row`, all counted from 1.
pub fn columns(tui: &Tui, row: u16, first: u16, last: u16) -> String {
    let buffer = tui.buffer();
    let mut text = String::new();
    let mut x = first - 1;
    while x < last {
        let symbol = buffer[(x, row - 1)].symbol();
        text.push_str(symbol);
        x += cells(symbol).max(1) as u16;
    }
    text
}

/// Checks rows 11 to 14, with a dialog in columns 11 to 70 over an empty part of the panel.
#[track_caller]
pub fn assert_dialog(tui: &Tui, title: &str, first_row: &str, keys: &str) {
    let margin = " ".repeat(9);
    let expected = [
        panel_top(title, 60),
        panel_row(first_row, 60),
        panel_row(keys, 60),
        format!("╰{}╯", "─".repeat(58)),
    ]
    .map(|row| format!("│{margin}{row}{margin}│"));
    assert_eq!(tui.rows()[10..14], expected);
}

#[track_caller]
pub fn assert_no_dialog(tui: &Tui) {
    let side = format!("│{}│", " ".repeat(78));
    assert_eq!(tui.rows()[10..14], [side.as_str(); 4]);
}

/// The names of the files in `dir`, sorted.
pub fn file_names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

/// An episode with `id` as title too. `date` is `YYYY-MM-DD`, or empty for none.
pub fn episode(id: &str, date: &str) -> Episode {
    Episode {
        id: id.to_owned(),
        title: id.to_owned(),
        published: (!date.is_empty()).then(|| format!("{date}T08:00:00Z").parse().unwrap()),
        audio_url: format!("https://audio.example/{id}.mp3"),
        state: ItemState::default(),
    }
}

pub fn podcast(url: &str, title: &str, episodes: Vec<Episode>) -> Podcast {
    Podcast {
        url: url.to_owned(),
        title: title.to_owned(),
        episodes,
    }
}

/// Records the actions and how often the worker was finished.
#[derive(Default)]
pub struct FakeWorker {
    pub actions: Vec<Action>,
    pub finished: usize,
}

impl Worker for FakeWorker {
    fn start(&mut self, action: Action) {
        assert_eq!(self.finished, 0, "{action:?} after the end");
        self.actions.push(action);
    }

    fn finish(&mut self) {
        self.finished += 1;
    }
}

/// A new directory that is removed at the end of the test.
pub struct TempDir(pub PathBuf);

impl TempDir {
    /// `name` must be unique among the tests of one file.
    pub fn new(name: &str) -> Self {
        let name = format!("{}-{name}", std::process::id());
        let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
        // Left over when an earlier test process with the same ID was killed.
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(path.join("config")).unwrap();
        Self(path)
    }

    /// The directory that the program of [`TempDir::poc`] uses for `library.json`.
    pub fn data_dir(&self) -> PathBuf {
        self.0.join("data/poc")
    }

    /// Writes `content` to the configuration file and returns its path.
    pub fn write_config(&self, content: impl AsRef<[u8]>) -> String {
        self.write("config/poc/config.toml", content)
    }

    /// Writes `content` to `library.json` and returns its path.
    pub fn write_library(&self, content: impl AsRef<[u8]>) -> String {
        self.write("data/poc/library.json", content)
    }

    fn write(&self, file: &str, content: impl AsRef<[u8]>) -> String {
        let path = self.0.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, content).unwrap();
        path.into_os_string().into_string().unwrap()
    }

    /// The built program with all its files in this directory and without a locale.
    pub fn poc(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_poc"));
        command
            .env("XDG_CONFIG_HOME", self.0.join("config"))
            .env("XDG_DATA_HOME", self.0.join("data"))
            .env("XDG_STATE_HOME", self.0.join("state"));
        for variable in ["LC_ALL", "LC_MESSAGES", "LANG"] {
            command.env_remove(variable);
        }
        command
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Runs the program with pipes, and returns stderr after checking stdout and the exit code.
#[track_caller]
pub fn stderr(command: &mut Command, code: i32) -> String {
    let output = command.stdin(Stdio::piped()).output().unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert_eq!(String::from_utf8_lossy(&output.stdout), "");
    assert_eq!(output.status.code(), Some(code), "{stderr}");
    stderr
}

/// Checks that `text` is one whole line that starts with `start`.
#[track_caller]
pub fn assert_one_line(text: &str, start: &str) {
    assert!(text.starts_with(start), "{text:?}");
    assert!(text.ends_with('\n'), "{text:?}");
    assert_eq!(text.lines().count(), 1, "{text:?}");
}

/// How the test ends the program once its first screen is drawn.
pub enum End {
    Key(u8),
    Signal(Signal),
}

/// How long a test waits for the program before it fails.
const PATIENCE: Duration = Duration::from_secs(30);

/// The built program in a new session on an 80x24 pseudo-terminal. It is killed at the end of the
/// test if it still runs.
pub struct Pty {
    child: Child,
    master: File,
    /// What the program writes. A thread reads it, so that waiting for it has an end.
    chunks: Receiver<Vec<u8>>,
    output: Vec<u8>,
}

impl Pty {
    /// Starts the program with its files in `dir`.
    pub fn start(dir: &TempDir) -> Self {
        let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).unwrap();
        grantpt(&master).unwrap();
        unlockpt(&master).unwrap();
        let size = Winsize {
            ws_row: 24,
            ws_col: 80,
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        tcsetwinsize(&master, size).unwrap();
        let path = ptsname(&master, Vec::new()).unwrap();
        let slave = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(OFlags::NOCTTY.bits() as i32)
            .open(path.to_str().unwrap())
            .unwrap();

        let child = {
            let template = dir.poc();
            // A session of its own, so that the terminal of the test run is not the program's.
            let mut command = Command::new("setsid");
            command.arg(template.get_program());
            for (variable, value) in template.get_envs() {
                match value {
                    Some(value) => command.env(variable, value),
                    None => command.env_remove(variable),
                };
            }
            command
                .stdin(slave.try_clone().unwrap())
                .stdout(slave.try_clone().unwrap())
                .stderr(slave);
            // The command keeps its copies of the terminal until it is dropped here.
            command.spawn().unwrap()
        };

        let master = File::from(master);
        let mut reader = master.try_clone().unwrap();
        let (sender, chunks) = channel();
        thread::spawn(move || {
            let mut buffer = [0; 4096];
            loop {
                match reader.read(&mut buffer) {
                    Ok(0) => return,
                    Ok(count) => drop(sender.send(buffer[..count].to_vec())),
                    Err(error) if error.kind() == ErrorKind::Interrupted => {}
                    // Linux reports the end of the other side as EIO.
                    Err(_) => return,
                }
            }
        });
        Self {
            child,
            master,
            chunks,
            output: Vec::new(),
        }
    }

    /// The process ID of the program.
    pub fn id(&self) -> u32 {
        self.child.id()
    }

    /// Waits until the program has written `text`, in one piece, since its start.
    #[track_caller]
    pub fn wait_for(&mut self, text: &str) {
        let text = text.as_bytes();
        // A deadline, because the running program never stops drawing.
        let deadline = Instant::now() + PATIENCE;
        while !self.output.windows(text.len()).any(|w| w == text) {
            match self
                .chunks
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            {
                Ok(chunk) => self.output.extend(chunk),
                Err(error) => panic!(
                    "no {:?}: {error}: {:?}",
                    String::from_utf8_lossy(text),
                    String::from_utf8_lossy(&self.output)
                ),
            }
        }
    }

    /// Types `keys`. Does nothing when the program has already ended, which later checks show.
    pub fn send(&mut self, keys: &[u8]) {
        drop(self.master.write_all(keys));
    }

    /// Waits for the end of the program, and returns all that it wrote and its status.
    #[track_caller]
    pub fn finish(mut self) -> (String, ExitStatus) {
        let deadline = Instant::now() + PATIENCE;
        loop {
            match self
                .chunks
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            {
                Ok(chunk) => self.output.extend(chunk),
                Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => panic!("the program does not end"),
            }
        }
        let status = self.child.wait().unwrap();
        (String::from_utf8_lossy(&self.output).into_owned(), status)
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Runs the built program in a [`Pty`], ends it with `end` once the status line of its first screen
/// is drawn, and returns all that it wrote and its status.
pub fn run_in_pty(name: &str, end: End) -> (String, ExitStatus) {
    let dir = TempDir::new(name);
    let mut pty = Pty::start(&dir);
    pty.wait_for("Quit");
    match end {
        End::Key(key) => pty.send(&[key]),
        End::Signal(signal) => kill_process(Pid::from_child(&pty.child), signal).unwrap(),
    }
    pty.finish()
}
