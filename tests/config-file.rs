//! Acceptance tests of `specs/config-file/requirement.md`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use poc::{App, Config};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{Event, KeyCode};
use ratatui::layout::Size;
use ratatui::style::Color;

const MAIN: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/specs/app-shell/main-80x24.txt"
));

// Each title with its first column and its row, both from 0.
const PODCASTS: (&str, u16, u16) = ("Podcasts", 2, 1);
const PLAYER: (&str, u16, u16) = ("Player", 2, 20);
const HELP: (&str, u16, u16) = ("Help", 22, 8);

/// The 80x24 screen after startup with `config` as the file content, and after pressing `keys`.
fn screen(config: &str, keys: &str) -> Buffer {
    let mut app = App::new(Size::new(80, 24), Config::parse(config).unwrap());
    let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
    terminal.draw(|frame| app.draw(frame)).unwrap();
    for key in keys.chars() {
        let event = Event::Key(KeyCode::Char(key).into());
        assert!(app.handle_event(&event).is_continue());
        terminal.draw(|frame| app.draw(frame)).unwrap();
    }
    terminal.backend().buffer().clone()
}

/// All rows, without spaces at the end.
fn rows(buffer: &Buffer) -> Vec<String> {
    (0..buffer.area.height)
        .map(|y| {
            let row: String = (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect();
            row.trim_end().to_owned()
        })
        .collect()
}

#[track_caller]
fn assert_title(buffer: &Buffer, (title, x, y): (&str, u16, u16), color: Color) {
    for (x, letter) in (x..).zip(title.chars()) {
        assert_eq!(buffer[(x, y)].symbol(), letter.to_string());
        assert_eq!(buffer[(x, y)].fg, color, "{title}");
    }
}

#[track_caller]
fn assert_no_background(buffer: &Buffer) {
    assert!(buffer.content.iter().all(|cell| cell.bg == Color::Reset));
}

/// A new directory that is removed at the end of the test.
struct TempDir(PathBuf);

impl TempDir {
    /// `name` must be unique among the tests of this file.
    fn new(name: &str) -> Self {
        let name = format!("config-file-{}-{name}", std::process::id());
        let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
        // Left over when an earlier test process with the same ID was killed.
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    /// Writes `content` to `poc/config.toml` in this directory and returns its path.
    fn write_config(&self, content: &[u8]) -> String {
        let path = self.0.join("poc/config.toml");
        fs::create_dir(self.0.join("poc")).unwrap();
        fs::write(&path, content).unwrap();
        path.into_os_string().into_string().unwrap()
    }

    /// The built program with this directory as `XDG_CONFIG_HOME`.
    fn poc(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_poc"));
        command.env("XDG_CONFIG_HOME", &self.0);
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
fn stderr(command: &mut Command, code: i32) -> String {
    let Output {
        status,
        stdout,
        stderr,
    } = command.stdin(Stdio::piped()).output().unwrap();
    let stderr = String::from_utf8(stderr).unwrap();
    assert_eq!(String::from_utf8_lossy(&stdout), "");
    assert_eq!(status.code(), Some(code), "{stderr}");
    stderr
}

/// Checks that `text` is one whole line that starts with `start`.
#[track_caller]
fn assert_one_line(text: &str, start: &str) {
    assert!(text.starts_with(start), "{text:?}");
    assert!(text.ends_with('\n'), "{text:?}");
    assert_eq!(text.lines().count(), 1, "{text:?}");
}

#[test]
fn ac_1_empty_file_gives_cyan_titles() {
    let screen = screen("", "");
    assert_title(&screen, PODCASTS, Color::Cyan);
    assert_title(&screen, PLAYER, Color::Cyan);
}

#[test]
fn ac_2_light_theme_gives_blue_titles() {
    let screen = screen("theme = \"light\"", "");
    assert_title(&screen, PODCASTS, Color::Blue);
    assert_title(&screen, PLAYER, Color::Blue);
    let expected: Vec<&str> = MAIN.lines().map(str::trim_end).collect();
    assert_eq!(rows(&screen), expected);
    assert_no_background(&screen);
}

#[test]
fn ac_2_light_theme_gives_a_blue_help_title() {
    let screen = screen("theme = \"light\"", "?");
    assert_title(&screen, HELP, Color::Blue);
}

#[test]
fn ac_3_dark_theme_gives_cyan_titles() {
    let screen = screen("theme = \"dark\"", "");
    assert_title(&screen, PODCASTS, Color::Cyan);
    assert_title(&screen, PLAYER, Color::Cyan);
    assert_no_background(&screen);
}

#[test]
fn fr_3_themes_differ_only_in_the_accent_color() {
    let mut dark = screen("theme = \"dark\"", "?");
    for cell in &mut dark.content {
        if cell.fg == Color::Cyan {
            cell.fg = Color::Blue;
        }
    }
    assert_eq!(dark, screen("theme = \"light\"", "?"));
}

#[test]
fn ac_4_missing_file_is_not_created() {
    let dir = TempDir::new("ac_4");
    assert_eq!(stderr(&mut dir.poc(), 1), "poc: not a terminal\n");
    assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 0);
}

#[test]
fn fr_9_file_is_not_changed() {
    let dir = TempDir::new("fr_9");
    let path = dir.write_config(b"theme = \"light\"");
    assert_eq!(stderr(&mut dir.poc(), 1), "poc: not a terminal\n");
    assert_eq!(fs::read(path).unwrap(), b"theme = \"light\"");
}

#[test]
fn ac_5_unknown_theme_is_reported_with_its_line() {
    let dir = TempDir::new("ac_5");
    let path = dir.write_config(b"# colors\ntheme = \"blue\"\n");
    assert_eq!(
        stderr(&mut dir.poc(), 1),
        format!("poc: {path}:2: unknown variant `blue`, expected `dark` or `light`\n")
    );
}

#[test]
fn ac_6_duplicate_key_is_reported() {
    let dir = TempDir::new("ac_6");
    let path = dir.write_config(b"theme = \"dark\"\ntheme = \"light\"\n");
    assert_eq!(
        stderr(&mut dir.poc(), 1),
        format!("poc: {path}:2: duplicate key\n")
    );
}

#[test]
fn ac_7_unknown_key_is_reported() {
    let dir = TempDir::new("ac_7");
    let path = dir.write_config(b"theme = \"dark\"\nthme = \"light\"\n");
    assert_one_line(
        &stderr(&mut dir.poc(), 1),
        &format!("poc: {path}:2: unknown field `thme`"),
    );
}

#[cfg(target_os = "linux")]
#[test]
fn ac_8_directory_in_place_of_the_file_is_reported() {
    let dir = TempDir::new("ac_8");
    let path = dir.0.join("poc/config.toml");
    fs::create_dir_all(&path).unwrap();
    assert_eq!(
        stderr(&mut dir.poc(), 1),
        format!("poc: {}: Is a directory (os error 21)\n", path.display())
    );
}

#[test]
fn fr_6_file_that_is_not_utf_8_is_reported() {
    let dir = TempDir::new("fr_6");
    let path = dir.write_config(b"# \xff\n");
    assert_eq!(
        stderr(&mut dir.poc(), 1),
        format!("poc: {path}: stream did not contain valid UTF-8\n")
    );
}

#[test]
fn ac_9_empty_xdg_config_home_means_the_home_directory() {
    let dir = TempDir::new("ac_9");
    let path = dir.0.join(".config/poc/config.toml");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "theme = 5").unwrap();
    let mut command = dir.poc();
    command.env("XDG_CONFIG_HOME", "").env("HOME", &dir.0);
    assert_one_line(
        &stderr(&mut command, 1),
        &format!("poc: {}:1: ", path.display()),
    );
}

#[test]
fn ac_10_missing_home_is_reported() {
    let dir = TempDir::new("ac_10");
    let mut command = dir.poc();
    command.env_remove("XDG_CONFIG_HOME").env_remove("HOME");
    assert_eq!(stderr(&mut command, 1), "poc: HOME is not set\n");
}

#[test]
fn ac_11_argument_is_checked_before_the_file() {
    let dir = TempDir::new("ac_11");
    dir.write_config(b"# colors\ntheme = \"blue\"\n");
    assert_eq!(
        stderr(dir.poc().arg("foo"), 2),
        "poc: unexpected argument: foo\n"
    );
}

/// The directory and the value that the parser quotes both have a line break.
#[test]
fn c_26_line_breaks_in_the_path_and_the_reason_become_spaces() {
    let dir = TempDir::new("c_26\npath");
    let path = dir.write_config(br#"theme = "da\nrk""#).replace('\n', " ");
    assert_eq!(
        stderr(&mut dir.poc(), 1),
        format!("poc: {path}:1: unknown variant `da rk`, expected `dark` or `light`\n")
    );
}

#[test]
fn c_26_line_break_in_an_argument_becomes_a_space() {
    let dir = TempDir::new("c_26_argument");
    assert_eq!(
        stderr(dir.poc().arg("a\nb"), 2),
        "poc: unexpected argument: a b\n"
    );
}
