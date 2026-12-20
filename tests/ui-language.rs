//! Acceptance tests of `specs/ui-language/requirement.md`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use poc::{App, Config};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{Event, KeyCode};
use ratatui::layout::Size;
use ratatui::text::Line;

const MAIN: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/specs/app-shell/main-80x24.txt"
));

const JA: &str = "language = \"ja\"";
const ZH_CN: &str = "language = \"zh-CN\"";

/// The number of terminal cells that `text` takes.
fn cells(text: &str) -> usize {
    Line::raw(text).width()
}

/// The screen after startup with `config` and after pressing `keys`.
fn screen(config: Config, width: u16, keys: &str) -> Buffer {
    let mut app = App::new(Size::new(width, 24), config);
    let mut terminal = Terminal::new(TestBackend::new(width, 24)).unwrap();
    terminal.draw(|frame| app.draw(frame)).unwrap();
    for key in keys.chars() {
        let event = Event::Key(KeyCode::Char(key).into());
        assert!(app.handle_event(&event).is_continue());
        terminal.draw(|frame| app.draw(frame)).unwrap();
    }
    terminal.backend().buffer().clone()
}

/// The 80x24 screen with `config` as the file content, after pressing `keys`.
#[track_caller]
fn screen_80(config: &str, keys: &str) -> Buffer {
    screen(Config::parse(config).unwrap(), 80, keys)
}

/// All rows, without spaces at the end and without the cell that follows a full-width character.
///
/// So two rows with equal text also have each character at the same column.
fn rows(buffer: &Buffer) -> Vec<String> {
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

/// The top border of a panel that is `width` cells wide.
fn panel_top(title: &str, width: usize) -> String {
    format!("╭ {title} {}╮", "─".repeat(width - cells(title) - 4))
}

/// A row of text in a panel that is `width` cells wide.
fn panel_row(text: &str, width: usize) -> String {
    format!("│ {text}{}│", " ".repeat(width - cells(text) - 3))
}

/// Checks rows 1 to 3, the player panel and the status line of the start screen.
#[track_caller]
fn assert_start_screen(
    rows: &[String],
    tab_bar: &str,
    content: (&str, &str),
    player: (&str, &str),
    status: &str,
) {
    assert_eq!(rows[0], tab_bar);
    assert_eq!(rows[1], panel_top(content.0, 80));
    assert_eq!(rows[2], panel_row(content.1, 80));
    assert_eq!(rows[20], panel_top(player.0, 80));
    assert_eq!(rows[21], panel_row(player.1, 80));
    assert_eq!(rows[23], status);
}

/// Visits each tab and checks its title and its text.
#[track_caller]
fn assert_tabs(config: &str, tabs: [(&str, &str); 4]) {
    for (key, (title, text)) in ["1", "2", "3", "4"].into_iter().zip(tabs) {
        // Another tab first, so that the key `1` changes something too.
        let screen = screen_80(config, &format!("4{key}"));
        let rows = rows(&screen);
        assert_eq!(rows[1], panel_top(title, 80), "tab {key}");
        assert_eq!(rows[2], panel_row(text, 80), "tab {key}");
        assert_eq!(screen[(79, 1)].symbol(), "╮", "tab {key}");
        assert_eq!(screen[(79, 2)].symbol(), "│", "tab {key}");
    }
}

/// Opens help and checks its title and its descriptions, in the order of the English dialog.
#[track_caller]
fn assert_help(config: &str, title: &str, descriptions: [&str; 6]) {
    let screen = screen_80(config, "?");
    let keys = ["1-4", "Tab", "?", "Esc", "q", "Ctrl+C"];
    // The dialog of specs/app-shell/help-80x24.txt: 40x8 from column 21 of row 9.
    let inside: Vec<String> = keys
        .into_iter()
        .zip(descriptions)
        .map(|(key, description)| panel_row(&format!("{key:<8}{description}"), 40))
        .collect();
    let mut dialog = vec![panel_top(title, 40)];
    dialog.extend(inside);
    dialog.push(format!("╰{}╯", "─".repeat(38)));
    let margin = " ".repeat(19);
    let expected: Vec<String> = dialog
        .iter()
        .map(|row| format!("│{margin}{row}{margin}│"))
        .collect();
    assert_eq!(rows(&screen)[8..16], expected);

    for (y, description) in (9..).zip(descriptions) {
        let first = description.chars().next().unwrap().to_string();
        assert_eq!(screen[(30, y)].symbol(), first, "{description}");
    }
    let right_border: String = (8..16).map(|y| screen[(59, y)].symbol()).collect();
    assert_eq!(right_border, "╮││││││╯");
}

/// Checks the size message of a 79x24 terminal, which is the only text on it.
#[track_caller]
fn assert_size_message(config: &str, message: &str) {
    let mut expected = vec![""; 24];
    expected[0] = message;
    let screen = screen(Config::parse(config).unwrap(), 79, "");
    assert_eq!(rows(&screen), expected);
}

/// Checks the status line with `language = "auto"` and these values of `LC_ALL`, `LC_MESSAGES`
/// and `LANG`.
#[track_caller]
fn assert_auto(locale: [Option<&str>; 3], status: &str) {
    let mut config = Config::parse("language = \"auto\"").unwrap();
    config.language = config
        .language
        .resolve(locale.map(|value| value.map(Into::into)));
    assert_eq!(rows(&screen(config, 80, ""))[23], status, "{locale:?}");
}

const STATUS_EN: &str = " ? Help  q Quit";
const STATUS_JA: &str = " ? ヘルプ  q 終了";
const STATUS_ZH_CN: &str = " ? 帮助  q 退出";

/// A new directory that is removed at the end of the test.
struct TempDir(PathBuf);

impl TempDir {
    /// `name` must be unique among the tests of this file.
    fn new(name: &str) -> Self {
        let name = format!("ui-language-{}-{name}", std::process::id());
        let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
        // Left over when an earlier test process with the same ID was killed.
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    /// Writes `content` to `poc/config.toml` in this directory and returns its path.
    fn write_config(&self, content: &str) -> String {
        let path = self.0.join("poc/config.toml");
        fs::create_dir(self.0.join("poc")).unwrap();
        fs::write(&path, content).unwrap();
        path.into_os_string().into_string().unwrap()
    }

    /// The built program with its files in this directory and without a locale.
    fn poc(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_poc"));
        for variable in ["XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_STATE_HOME"] {
            command.env(variable, &self.0);
        }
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
fn stderr(command: &mut Command, code: i32) -> String {
    let output = command.stdin(Stdio::piped()).output().unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert_eq!(String::from_utf8_lossy(&output.stdout), "");
    assert_eq!(output.status.code(), Some(code), "{stderr}");
    stderr
}

#[test]
fn ac_1_japanese_start_screen() {
    assert_start_screen(
        &rows(&screen_80(JA, "")),
        " 1 ポッドキャスト │ 2 マイリスト │ 3 YouTube Music │ 4 ダウンロード",
        ("ポッドキャスト", "ポッドキャストはまだありません"),
        ("プレーヤー", "再生していません"),
        STATUS_JA,
    );
}

#[test]
fn ac_2_chinese_start_screen() {
    assert_start_screen(
        &rows(&screen_80(ZH_CN, "")),
        " 1 播客 │ 2 我的列表 │ 3 YouTube Music │ 4 下载",
        ("播客", "还没有播客"),
        ("播放器", "未在播放"),
        STATUS_ZH_CN,
    );
}

#[test]
fn ac_3_english_start_screen_equals_fixture() {
    let expected: Vec<&str> = MAIN.lines().map(str::trim_end).collect();
    assert_eq!(rows(&screen_80("language = \"en\"", "")), expected);
}

#[test]
fn ac_4_japanese_tabs() {
    assert_tabs(
        JA,
        [
            ("ポッドキャスト", "ポッドキャストはまだありません"),
            ("マイリスト", "リストはまだありません"),
            ("YouTube Music", "曲はまだありません"),
            ("ダウンロード", "ダウンロードはまだありません"),
        ],
    );
}

#[test]
fn ac_4_chinese_tabs() {
    assert_tabs(
        ZH_CN,
        [
            ("播客", "还没有播客"),
            ("我的列表", "还没有列表"),
            ("YouTube Music", "还没有曲目"),
            ("下载", "还没有下载"),
        ],
    );
}

#[test]
fn ac_5_japanese_help() {
    assert_help(
        JA,
        "ヘルプ",
        [
            "タブへ移動",
            "次のタブ",
            "ヘルプを開く・閉じる",
            "閉じる",
            "終了",
            "終了",
        ],
    );
}

#[test]
fn fr_3_chinese_help() {
    assert_help(
        ZH_CN,
        "帮助",
        [
            "转到标签页",
            "下一个标签页",
            "打开或关闭帮助",
            "关闭",
            "退出",
            "退出",
        ],
    );
}

#[test]
fn ac_6_lc_all_comes_before_lang() {
    assert_auto([Some("ja_JP.UTF-8"), None, Some("en_US.UTF-8")], STATUS_JA);
}

#[test]
fn ac_6_empty_lc_all_is_skipped() {
    assert_auto([Some(""), Some("zh_CN.UTF-8"), None], STATUS_ZH_CN);
}

#[test]
fn ac_6_lang_alone_decides() {
    assert_auto([None, None, Some("ja_JP.UTF-8")], STATUS_JA);
    assert_auto([None, None, Some("zh_TW.UTF-8")], STATUS_ZH_CN);
}

#[test]
fn ac_6_other_locales_and_no_locale_give_english() {
    assert_auto([None, None, Some("fr_FR.UTF-8")], STATUS_EN);
    assert_auto([None, None, Some("C")], STATUS_EN);
    assert_auto([None, None, None], STATUS_EN);
}

#[test]
fn ac_7_japanese_size_message() {
    assert_size_message(JA, "端末が小さすぎます: 79x24 (80x24 が必要)");
}

#[test]
fn ac_7_chinese_size_message() {
    assert_size_message(ZH_CN, "终端太小: 79x24 (需要 80x24)");
}

#[test]
fn ac_8_unknown_language_is_reported() {
    let dir = TempDir::new("ac_8");
    let path = dir.write_config("language = \"fr\"\n");
    let text = stderr(&mut dir.poc(), 1);
    let start = format!("poc: {path}:1: unknown variant `fr`");
    assert!(text.starts_with(&start), "{text:?}");
    assert!(text.ends_with('\n'), "{text:?}");
    assert_eq!(text.lines().count(), 1, "{text:?}");
}

#[test]
fn ac_9_argument_error_is_english_in_a_japanese_locale() {
    let dir = TempDir::new("ac_9");
    let mut command = dir.poc();
    command.env("LANG", "ja_JP.UTF-8").arg("foo");
    assert_eq!(stderr(&mut command, 2), "poc: unexpected argument: foo\n");
}

#[test]
fn fr_5_startup_error_is_english_with_japanese_texts() {
    let dir = TempDir::new("fr_5");
    dir.write_config(JA);
    let mut command = dir.poc();
    command.env("LANG", "ja_JP.UTF-8");
    assert_eq!(stderr(&mut command, 1), "poc: not a terminal\n");
}
