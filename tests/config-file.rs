//! Acceptance tests of `specs/config-file/requirement.md`.

mod common;

use std::fs;

use common::{MAIN, TempDir, Tui, assert_one_line, fixture, rows, stderr};
use poc::{Config, Library};
use ratatui::buffer::Buffer;
use ratatui::style::Color;

// Each title with its first column and its row, both from 0.
const PODCASTS: (&str, u16, u16) = ("Podcasts", 2, 1);
const PLAYER: (&str, u16, u16) = ("Player", 2, 20);
const HELP: (&str, u16, u16) = ("Help", 17, 0);

/// The 80x24 screen after startup with `config` as the file content, and after pressing `keys`.
fn screen(config: &str, keys: &str) -> Buffer {
    let mut tui = Tui::themed(80, 24, Config::parse(config).unwrap(), Library::default());
    tui.type_text(keys);
    tui.buffer().clone()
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

/// scifi-theme makes `scifi` the default, so the titles have its cyan.
#[test]
fn ac_1_empty_file_gives_scifi_titles() {
    let screen = screen("", "");
    assert_title(&screen, PODCASTS, Color::Rgb(0, 229, 255));
    assert_title(&screen, PLAYER, Color::Rgb(0, 229, 255));
}

#[test]
fn ac_2_light_theme_gives_blue_titles() {
    let screen = screen("theme = \"light\"", "");
    assert_title(&screen, PODCASTS, Color::Blue);
    assert_title(&screen, PLAYER, Color::Blue);
    assert_eq!(rows(&screen), fixture(MAIN));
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
    assert_eq!(fs::read_dir(dir.0.join("config")).unwrap().count(), 0);
}

#[test]
fn fr_9_file_is_not_changed() {
    let dir = TempDir::new("fr_9");
    let path = dir.write_config(b"theme = \"light\"");
    assert_eq!(stderr(&mut dir.poc(), 1), "poc: not a terminal\n");
    assert_eq!(fs::read(path).unwrap(), b"theme = \"light\"");
}

#[test]
/// scifi-theme AC-11 overrides the message.
fn ac_5_unknown_theme_is_reported_with_its_line() {
    let dir = TempDir::new("ac_5");
    let path = dir.write_config(b"# colors\ntheme = \"blue\"\n");
    assert_eq!(
        stderr(&mut dir.poc(), 1),
        format!(
            "poc: {path}:2: unknown variant `blue`, expected one of `scifi`, `dark`, `light`\n"
        )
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
    let path = dir.0.join("config/poc/config.toml");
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

#[cfg(unix)]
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

#[cfg(unix)]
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
#[cfg(unix)]
#[test]
fn c_26_line_breaks_in_the_path_and_the_reason_become_spaces() {
    let dir = TempDir::new("c_26\npath");
    let path = dir.write_config(br#"theme = "da\nrk""#).replace('\n', " ");
    assert_eq!(
        stderr(&mut dir.poc(), 1),
        format!(
            "poc: {path}:1: unknown variant `da rk`, expected one of `scifi`, `dark`, `light`\n"
        )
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
