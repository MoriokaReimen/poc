//! Acceptance tests of `specs/ui-language/requirement.md`.

mod common;

use common::{
    HELP_JA, HELP_ZH_CN, MAIN, TempDir, Tui, assert_help, assert_one_line, fixture, panel_row,
    panel_top, rows, stderr,
};
use poc::{Config, Library};
use ratatui::buffer::Buffer;

const JA: &str = "language = \"ja\"";
const ZH_CN: &str = "language = \"zh-CN\"";

/// The screen after startup with `config` and after pressing `keys`.
fn screen(config: Config, width: u16, keys: &str) -> Buffer {
    let mut tui = Tui::new(width, 24, config, Library::default());
    tui.type_text(keys);
    tui.buffer().clone()
}

/// The 80x24 screen with `config` as the file content, after pressing `keys`.
#[track_caller]
fn screen_80(config: &str, keys: &str) -> Buffer {
    screen(Config::parse(config).unwrap(), 80, keys)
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

// The status line of the start screen, with the hint of the Podcasts tab without podcasts
// (easy-controls FR-2).
const STATUS_EN: &str = " ? Help  q Quit  a Add";
const STATUS_JA: &str = " ? ヘルプ  q 終了  a 追加";
const STATUS_ZH_CN: &str = " ? 帮助  q 退出  a 添加";

#[test]
fn ac_1_japanese_start_screen() {
    assert_start_screen(
        &rows(&screen_80(JA, "")),
        " 1 ポッドキャスト │ 2 マイリスト │ 3 YouTube Music │ 4 ダウンロード │ 5 情報",
        ("ポッドキャスト", "ポッドキャストはまだありません"),
        ("プレーヤー", "再生していません"),
        STATUS_JA,
    );
}

#[test]
fn ac_2_chinese_start_screen() {
    assert_start_screen(
        &rows(&screen_80(ZH_CN, "")),
        " 1 播客 │ 2 我的列表 │ 3 YouTube Music │ 4 下载 │ 5 关于",
        ("播客", "还没有播客"),
        ("播放器", "未在播放"),
        STATUS_ZH_CN,
    );
}

#[test]
fn ac_3_english_start_screen_equals_fixture() {
    assert_eq!(rows(&screen_80("language = \"en\"", "")), fixture(MAIN));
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
    assert_help(JA, "ヘルプ", &HELP_JA);
}

#[test]
fn fr_3_chinese_help() {
    assert_help(ZH_CN, "帮助", &HELP_ZH_CN);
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
    assert_one_line(
        &stderr(&mut dir.poc(), 1),
        &format!("poc: {path}:1: unknown variant `fr`"),
    );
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
