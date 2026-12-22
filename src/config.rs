//! The configuration file: its settings, its mistakes and its location.

use std::ffi::OsString;
use std::ops::RangeInclusive;
use std::path::PathBuf;

use ratatui::style::Color;
use serde::de::Error;
use serde::{Deserialize, Deserializer};

use crate::app_directory;

/// The default base directory of the configuration, inside the directory that `HOME` or, on
/// Windows, `APPDATA` names.
const CONFIG_HOME: &str = if cfg!(windows) { "" } else { ".config" };

/// The settings of the user.
///
/// [`Config::default`] holds the values that apply when the file or a key is missing.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// The key `theme`.
    pub theme: Theme,
    /// The key `language`.
    pub language: Language,
    /// The table `[download]`.
    pub download: DownloadConfig,
    /// The table `[update]`.
    pub update: UpdateConfig,
    /// The table `[auto_delete]`.
    pub auto_delete: AutoDeleteConfig,
    /// The table `[mcp]`.
    pub mcp: McpConfig,
}

/// The settings of the MCP server.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct McpConfig {
    /// The key `enabled`: whether the server runs.
    pub enabled: bool,
    /// The key `port`: the port on 127.0.0.1, from 1024 to 65535.
    #[serde(deserialize_with = "port")]
    pub port: u16,
}

impl Default for McpConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            port: 7625,
        }
    }
}

/// Reads [`McpConfig::port`].
fn port<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u16, D::Error> {
    whole_number(deserializer, "port", 1024..=65535)
}

/// The settings for deleting the files of played items.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct AutoDeleteConfig {
    /// The key `enabled`: whether files are deleted at all.
    pub enabled: bool,
    /// The key `played_after_days`: how many times 24 hours after playing a file is deleted, from
    /// 0 to 3650. With 0, no file is deleted because of its age.
    #[serde(deserialize_with = "played_after_days")]
    pub played_after_days: u32,
    /// The key `max_total_mb`: how large all files together may be, from 0 to 10000000. 1 MB is
    /// 1,000,000 bytes. With 0, there is no limit.
    #[serde(deserialize_with = "max_total_mb")]
    pub max_total_mb: u64,
}

impl Default for AutoDeleteConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            played_after_days: 7,
            max_total_mb: 5000,
        }
    }
}

/// Reads [`AutoDeleteConfig::played_after_days`].
fn played_after_days<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u32, D::Error> {
    whole_number(deserializer, "played_after_days", 0..=3650)
}

/// Reads [`AutoDeleteConfig::max_total_mb`].
fn max_total_mb<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u64, D::Error> {
    whole_number(deserializer, "max_total_mb", 0..=10_000_000)
}

/// The settings for checking the feeds for new episodes.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct UpdateConfig {
    /// The key `on_startup`: whether the feeds are checked when the app starts.
    pub on_startup: bool,
    /// The key `interval_minutes`: the time from the start of a check to the next one, from 0 to
    /// 10080. With 0, no check starts by time.
    #[serde(deserialize_with = "interval_minutes")]
    pub interval_minutes: u64,
}

impl Default for UpdateConfig {
    fn default() -> Self {
        Self {
            on_startup: true,
            interval_minutes: 60,
        }
    }
}

/// Reads [`UpdateConfig::interval_minutes`].
fn interval_minutes<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u64, D::Error> {
    whole_number(deserializer, "interval_minutes", 0..=10080)
}

/// The settings for downloads.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct DownloadConfig {
    /// The key `parallel`: how many downloads run at once, from 1 to 10.
    #[serde(deserialize_with = "parallel")]
    pub parallel: usize,
}

impl Default for DownloadConfig {
    fn default() -> Self {
        Self { parallel: 3 }
    }
}

/// Reads [`DownloadConfig::parallel`].
fn parallel<'de, D: Deserializer<'de>>(deserializer: D) -> Result<usize, D::Error> {
    whole_number(deserializer, "parallel", 1..=10)
}

/// Reads the whole number of the setting `key`, which must be in `range`.
///
/// # Errors
/// Returns `<key> must be <start> to <end>` for a number outside `range`, and the error of
/// `deserializer` for a value that is not a whole number.
fn whole_number<'de, D, T>(
    deserializer: D,
    key: &str,
    range: RangeInclusive<i64>,
) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: TryFrom<i64>,
{
    let number = i64::deserialize(deserializer)?;
    let allowed = range.contains(&number).then(|| T::try_from(number).ok());
    allowed.flatten().ok_or_else(|| {
        D::Error::custom(format_args!(
            "{key} must be {} to {}",
            range.start(),
            range.end()
        ))
    })
}

/// The color theme. `dark` and `light` set only the accent color; `scifi` sets every color and
/// the border characters (see `src/theme.rs`).
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    /// `"scifi"`: neon colors on a dark background, with double-line borders. The default.
    #[default]
    Scifi,
    /// `"dark"`: the accent color is cyan.
    Dark,
    /// `"light"`: the accent color is blue.
    Light,
}

impl Theme {
    /// The color of panel and dialog titles.
    pub(crate) fn accent(self) -> Color {
        match self {
            Self::Scifi => crate::theme::CYAN,
            Self::Dark => Color::Cyan,
            Self::Light => Color::Blue,
        }
    }
}

/// The language of the screen texts.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    /// `"auto"`: the locale decides, see [`Language::resolve`]. Until then it counts as English.
    #[default]
    Auto,
    /// `"en"`: English.
    En,
    /// `"ja"`: Japanese.
    Ja,
    /// `"zh-CN"`: Simplified Chinese.
    #[serde(rename = "zh-CN")]
    ZhCn,
}

impl Language {
    /// Replaces [`Language::Auto`] by the language of the locale, and returns others unchanged.
    ///
    /// `locale` holds the values of the environment variables `LC_ALL`, `LC_MESSAGES` and `LANG`,
    /// in this order. The first one that is set and not empty decides: Japanese when it starts
    /// with `ja`, Simplified Chinese when it starts with `zh`, and English otherwise.
    pub fn resolve(self, locale: [Option<OsString>; 3]) -> Self {
        if self != Self::Auto {
            return self;
        }
        let value = locale.into_iter().flatten().find(|value| !value.is_empty());
        match value.unwrap_or_default().as_encoded_bytes() {
            [b'j', b'a', ..] => Self::Ja,
            [b'z', b'h', ..] => Self::ZhCn,
            _ => Self::En,
        }
    }
}

/// A mistake in the text of a configuration file.
#[derive(Debug, PartialEq)]
pub struct ConfigError {
    /// The line of the mistake, counted from 1.
    pub line: usize,
    /// The message of the TOML parser. It may quote line breaks from the file.
    pub reason: String,
}

impl Config {
    /// Reads the settings from `text`, the content of a configuration file.
    ///
    /// A missing key gets its default value.
    ///
    /// # Errors
    /// Returns the first mistake: invalid TOML, an unknown key or a value that is not allowed.
    pub fn parse(text: &str) -> Result<Self, ConfigError> {
        toml::from_str(text).map_err(|error| {
            let start = error.span().map_or(0, |span| span.start);
            let line_breaks = text.bytes().take(start).filter(|byte| *byte == b'\n');
            ConfigError {
                line: 1 + line_breaks.count(),
                reason: error.message().to_owned(),
            }
        })
    }

    /// Returns the full path of the configuration file.
    ///
    /// The arguments are the values of the environment variables `XDG_CONFIG_HOME` and `HOME`, or on
    /// Windows `APPDATA` in place of `HOME`.
    /// An empty value counts as not set. Returns `None` when neither is set.
    pub fn path(xdg_config_home: Option<OsString>, home: Option<OsString>) -> Option<PathBuf> {
        app_directory(xdg_config_home, home, CONFIG_HOME)
            .map(|directory| directory.join("config.toml"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn theme(text: &str) -> Theme {
        Config::parse(text).unwrap().theme
    }

    #[track_caller]
    fn assert_mistake(text: &str, line: usize, reason: &str) {
        let reason = reason.to_owned();
        assert_eq!(Config::parse(text), Err(ConfigError { line, reason }));
    }

    /// The path for these values of `XDG_CONFIG_HOME` and `HOME`.
    fn path(xdg_config_home: Option<&str>, home: Option<&str>) -> Option<PathBuf> {
        Config::path(xdg_config_home.map(Into::into), home.map(Into::into))
    }

    #[test]
    fn fr_2_text_without_keys_gives_the_defaults() {
        for text in ["", "  \n\t\n", "# theme = \"light\"", "\r\n"] {
            assert_eq!(Config::parse(text), Ok(Config::default()), "{text:?}");
        }
        // scifi-theme overrides the default of config-file FR-3.
        assert_eq!(Config::default().theme, Theme::Scifi);
    }

    #[test]
    fn fr_3_theme_is_read_with_any_line_ending() {
        assert_eq!(theme("theme = \"light\""), Theme::Light);
        assert_eq!(theme("theme = \"light\"\n"), Theme::Light);
        assert_eq!(theme("# colors\r\ntheme = \"light\"\r\n"), Theme::Light);
        assert_eq!(theme("theme = \"dark\"\n"), Theme::Dark);
    }

    #[test]
    fn scifi_theme_settings_scifi_is_read_with_any_line_ending() {
        assert_eq!(theme("theme = \"scifi\""), Theme::Scifi);
        assert_eq!(theme("theme = \"scifi\"\n"), Theme::Scifi);
        assert_eq!(theme("# colors\r\ntheme = \"scifi\"\r\n"), Theme::Scifi);
        assert_eq!(theme("theme = \"light\"\r\n"), Theme::Light);
    }

    #[test]
    fn scifi_theme_settings_other_spellings_are_mistakes() {
        for value in ["", " ", "Scifi", "SCIFI", "sci-fi", "sci_fi"] {
            assert_mistake(
                &format!("theme = \"{value}\""),
                1,
                &format!("unknown variant `{value}`, expected one of `scifi`, `dark`, `light`"),
            );
        }
    }

    #[test]
    fn fr_4_unknown_theme_is_reported_with_its_line() {
        // scifi-theme AC-11 overrides the message of config-file AC-5.
        let reason = "unknown variant `blue`, expected one of `scifi`, `dark`, `light`";
        assert_mistake("theme = \"blue\"", 1, reason);
        assert_mistake("\n\ntheme = \"blue\"\n", 3, reason);
        assert_mistake("# colors\r\ntheme = \"blue\"\r\n", 2, reason);
    }

    #[test]
    fn fr_4_theme_names_are_lowercase() {
        assert_mistake(
            "theme = \"Light\"",
            1,
            "unknown variant `Light`, expected one of `scifi`, `dark`, `light`",
        );
    }

    #[test]
    fn fr_4_duplicate_key_is_reported_at_the_second_one() {
        assert_mistake("theme = \"dark\"\ntheme = \"light\"", 2, "duplicate key");
    }

    #[test]
    fn fr_4_text_that_is_not_toml_is_reported_with_its_line() {
        // The messages belong to the parser, so only the lines are checked.
        for (text, line) in [("theme", 1), ("theme =\n", 1), ("\n[theme", 2)] {
            let error = Config::parse(text).unwrap_err();
            assert_eq!(error.line, line, "{text:?}");
            assert_ne!(error.reason, "", "{text:?}");
        }
    }

    #[test]
    fn fr_5_unknown_key_is_a_mistake() {
        let error = Config::parse("theme = \"dark\"\nthme = \"light\"\n").unwrap_err();
        assert_eq!(error.line, 2);
        // Later features extend the list of known keys that follows.
        let start = "unknown field `thme`, expected ";
        assert!(error.reason.starts_with(start), "{}", error.reason);
    }

    /// The value of `[download]` `parallel` in the file `text`.
    fn parallel_downloads(text: &str) -> usize {
        Config::parse(text).unwrap().download.parallel
    }

    #[test]
    fn episode_download_default_is_3_parallel_downloads() {
        for text in ["", "[download]", "[download]\r\n", "theme = \"light\"\n"] {
            assert_eq!(parallel_downloads(text), 3, "{text:?}");
        }
        assert_eq!(Config::default().download.parallel, 3);
    }

    #[test]
    fn episode_download_parallel_is_read_with_any_line_ending() {
        assert_eq!(parallel_downloads("[download]\nparallel = 1"), 1);
        assert_eq!(parallel_downloads("[download]\r\nparallel = 10\r\n"), 10);
        assert_eq!(parallel_downloads("download.parallel = 5\n"), 5);
    }

    #[test]
    fn episode_download_ac_12_parallel_out_of_range_is_a_mistake() {
        for value in [
            "0",
            "11",
            "-1",
            "9223372036854775807",
            "-9223372036854775808",
        ] {
            let reason = "parallel must be 1 to 10";
            assert_mistake(&format!("[download]\nparallel = {value}"), 2, reason);
            let text = format!("theme = \"dark\"\r\n\r\n[download]\r\nparallel = {value}\r\n");
            assert_mistake(&text, 4, reason);
        }
    }

    #[test]
    fn episode_download_parallel_that_is_not_a_whole_number_is_a_mistake() {
        // The messages belong to the parser.
        for value in ["\"3\"", "2.5", "true", "[3]"] {
            let error = Config::parse(&format!("[download]\nparallel = {value}")).unwrap_err();
            assert_eq!(error.line, 2, "{value}");
            assert_ne!(error.reason, "", "{value}");
        }
    }

    #[test]
    fn episode_download_unknown_key_in_the_table_is_a_mistake() {
        let error = Config::parse("[download]\nparalel = 3\n").unwrap_err();
        assert_eq!(error.line, 2);
        let start = "unknown field `paralel`, expected ";
        assert!(error.reason.starts_with(start), "{}", error.reason);
    }

    /// The table `[update]` of the file `text`, as `on_startup` and `interval_minutes`.
    fn update(text: &str) -> (bool, u64) {
        let UpdateConfig {
            on_startup,
            interval_minutes,
        } = Config::parse(text).unwrap().update;
        (on_startup, interval_minutes)
    }

    #[test]
    fn feed_update_check_defaults_are_at_startup_and_every_60_minutes() {
        for text in ["", "[update]", " \r\n[update]\r\n", "theme = \"light\"\n"] {
            assert_eq!(update(text), (true, 60), "{text:?}");
        }
        assert_eq!(Config::default(), Config::parse("").unwrap());
    }

    #[test]
    fn feed_update_check_one_key_leaves_the_other_at_its_default() {
        assert_eq!(update("[update]\non_startup = false"), (false, 60));
        assert_eq!(update("[update]\r\ninterval_minutes = 0\r\n"), (true, 0));
        assert_eq!(update("update.interval_minutes = 10080\n"), (true, 10080));
    }

    #[test]
    fn feed_update_check_ac_13_interval_out_of_range_is_a_mistake() {
        for value in ["-1", "10081", "20000", "9223372036854775807"] {
            let text = format!("[update]\non_startup = true\ninterval_minutes = {value}\n");
            assert_mistake(&text, 3, "interval_minutes must be 0 to 10080");
        }
    }

    /// The table `[auto_delete]` of the file `text`, in the order of the spec.
    fn auto_delete(text: &str) -> (bool, u32, u64) {
        let AutoDeleteConfig {
            enabled,
            played_after_days,
            max_total_mb,
        } = Config::parse(text).unwrap().auto_delete;
        (enabled, played_after_days, max_total_mb)
    }

    #[test]
    fn auto_delete_defaults_are_7_days_and_5000_mb() {
        for text in ["", " \r\n\t", "[auto_delete]", "[auto_delete]\r\n"] {
            assert_eq!(auto_delete(text), (true, 7, 5000), "{text:?}");
        }
        let default = AutoDeleteConfig {
            enabled: true,
            played_after_days: 7,
            max_total_mb: 5000,
        };
        assert_eq!(Config::default().auto_delete, default);
        assert_eq!(AutoDeleteConfig::default(), default);
    }

    #[test]
    fn auto_delete_one_key_leaves_the_others_at_their_defaults() {
        for (line, expected) in [
            ("enabled = false", (false, 7, 5000)),
            ("played_after_days = 0", (true, 0, 5000)),
            ("played_after_days = 3650", (true, 3650, 5000)),
            ("max_total_mb = 0", (true, 7, 0)),
            ("max_total_mb = 10000000", (true, 7, 10_000_000)),
        ] {
            assert_eq!(auto_delete(&format!("[auto_delete]\n{line}")), expected);
            assert_eq!(
                auto_delete(&format!("[auto_delete]\r\n{line}\r\n")),
                expected
            );
        }
    }

    #[test]
    fn auto_delete_ac_12_numbers_out_of_range_are_mistakes() {
        for (key, value, range) in [
            ("played_after_days", "-1", "0 to 3650"),
            ("played_after_days", "3651", "0 to 3650"),
            ("played_after_days", "9223372036854775807", "0 to 3650"),
            ("max_total_mb", "-1", "0 to 10000000"),
            ("max_total_mb", "10000001", "0 to 10000000"),
            ("max_total_mb", "9223372036854775807", "0 to 10000000"),
        ] {
            let text = format!("[auto_delete]\nenabled = true\n{key} = {value}\n");
            assert_mistake(&text, 3, &format!("{key} must be {range}"));
        }
    }

    /// The table `[mcp]` of the file `text`, as `enabled` and `port`.
    fn mcp(text: &str) -> (bool, u16) {
        let McpConfig { enabled, port } = Config::parse(text).unwrap().mcp;
        (enabled, port)
    }

    #[test]
    fn mcp_server_fr_1_defaults_are_off_and_port_7625() {
        for text in ["", " \r\n\t", "[mcp]", "[mcp]\r\n", "theme = \"light\"\n"] {
            assert_eq!(mcp(text), (false, 7625), "{text:?}");
        }
        let default = McpConfig {
            enabled: false,
            port: 7625,
        };
        assert_eq!(Config::default().mcp, default);
        assert_eq!(McpConfig::default(), default);
    }

    #[test]
    fn mcp_server_fr_1_one_key_leaves_the_other_at_its_default() {
        assert_eq!(mcp("[mcp]\nenabled = true"), (true, 7625));
        assert_eq!(mcp("[mcp]\r\nport = 1024\r\n"), (false, 1024));
        assert_eq!(mcp("mcp.port = 65535\n"), (false, 65535));
    }

    #[test]
    fn mcp_server_ac_1_port_out_of_range_is_a_mistake() {
        for value in ["-1", "0", "80", "1023", "65536", "9223372036854775807"] {
            let reason = "port must be 1024 to 65535";
            assert_mistake(&format!("[mcp]\nport = {value}"), 2, reason);
            let text = format!("[mcp]\r\nenabled = true\r\nport = {value}\r\n");
            assert_mistake(&text, 3, reason);
        }
    }

    #[test]
    fn mcp_server_fr_1_wrong_types_and_unknown_keys_are_mistakes() {
        // The messages belong to the parser.
        for line in [
            "port = \"7625\"",
            "port = 7625.5",
            "enabled = 1",
            "prt = 7625",
        ] {
            let error = Config::parse(&format!("[mcp]\n{line}\n")).unwrap_err();
            assert_eq!(error.line, 2, "{line}");
            assert_ne!(error.reason, "", "{line}");
        }
    }

    /// The check names the key and the range that it is given, so that other settings can use it.
    #[test]
    fn whole_number_names_its_key_and_range() {
        #[derive(Debug, Deserialize)]
        struct Table {
            #[serde(deserialize_with = "days")]
            days: u32,
        }
        fn days<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u32, D::Error> {
            whole_number(deserializer, "days", 0..=3650)
        }
        let days = |value: i64| toml::from_str(&format!("days = {value}")).map(|t: Table| t.days);

        assert_eq!(days(0), Ok(0));
        assert_eq!(days(3650), Ok(3650));
        for value in [-1, 3651] {
            let error = days(value).unwrap_err();
            assert_eq!(error.message(), "days must be 0 to 3650", "{value}");
        }
    }

    /// The language of the file `text`.
    fn language(text: &str) -> Language {
        Config::parse(text).unwrap().language
    }

    /// What `auto` gives for these values of `LC_ALL`, `LC_MESSAGES` and `LANG`.
    fn auto(locale: [Option<&str>; 3]) -> Language {
        Language::Auto.resolve(locale.map(|value| value.map(Into::into)))
    }

    #[test]
    fn ui_language_fr_1_language_is_read_with_any_line_ending() {
        assert_eq!(language("language = \"auto\""), Language::Auto);
        assert_eq!(language("language = \"en\"\n"), Language::En);
        assert_eq!(language("# text\r\nlanguage = \"ja\"\r\n"), Language::Ja);
        assert_eq!(language("language = \"zh-CN\"\n"), Language::ZhCn);
    }

    #[test]
    fn ui_language_fr_1_default_is_auto() {
        assert_eq!(language(""), Language::Auto);
        assert_eq!(language("theme = \"light\""), Language::Auto);
    }

    #[test]
    fn ui_language_fr_1_other_spellings_are_mistakes() {
        for value in ["", " ", "JA", "zh", "zh-cn", "fr"] {
            assert_mistake(
                &format!("\nlanguage = \"{value}\""),
                2,
                &format!("unknown variant `{value}`, expected one of `auto`, `en`, `ja`, `zh-CN`"),
            );
        }
    }

    #[test]
    fn ui_language_fr_2_first_variable_that_is_not_empty_decides() {
        let (ja, zh) = (Some("ja_JP.UTF-8"), Some("zh_CN.UTF-8"));
        assert_eq!(auto([ja, zh, zh]), Language::Ja);
        assert_eq!(auto([None, ja, zh]), Language::Ja);
        assert_eq!(auto([Some(""), Some(""), zh]), Language::ZhCn);
        // These are set, so the later variables do not matter.
        assert_eq!(auto([Some("C"), ja, ja]), Language::En);
        assert_eq!(auto([Some(" "), ja, ja]), Language::En);
    }

    #[test]
    fn ui_language_fr_2_only_the_start_of_the_value_counts() {
        for (value, expected) in [
            ("ja", Language::Ja),
            ("zh", Language::ZhCn),
            ("zh_TW.UTF-8", Language::ZhCn),
            ("j", Language::En),
            ("en_JP.ja", Language::En),
        ] {
            assert_eq!(auto([None, None, Some(value)]), expected, "{value}");
        }
    }

    #[test]
    fn ui_language_fr_2_without_a_locale_the_language_is_english() {
        assert_eq!(auto([None, None, None]), Language::En);
        assert_eq!(auto([Some(""), Some(""), Some("")]), Language::En);
    }

    #[test]
    fn ui_language_fr_2_locale_does_not_change_a_chosen_language() {
        for language in [Language::En, Language::Ja, Language::ZhCn] {
            for value in ["ja_JP.UTF-8", "zh_CN.UTF-8", "C"] {
                let locale = [Some(value.into()), None, None];
                assert_eq!(language.resolve(locale), language, "{value}");
            }
        }
    }

    #[test]
    fn fr_1_xdg_config_home_comes_before_home() {
        let expected = Some(PathBuf::from("/xdg/poc/config.toml"));
        assert_eq!(path(Some("/xdg"), Some("/home/me")), expected);
        assert_eq!(path(Some("/xdg"), None), expected);
    }

    #[cfg(unix)]
    #[test]
    fn fr_1_home_is_used_without_xdg_config_home() {
        let expected = Some(PathBuf::from("/home/me/.config/poc/config.toml"));
        assert_eq!(path(None, Some("/home/me")), expected);
        assert_eq!(path(Some(""), Some("/home/me")), expected);
    }

    #[test]
    fn fr_7_there_is_no_path_without_a_home() {
        for (xdg_config_home, home) in [
            (None, None),
            (None, Some("")),
            (Some(""), None),
            (Some(""), Some("")),
        ] {
            assert_eq!(path(xdg_config_home, home), None);
        }
    }

    /// The second argument is the value of `APPDATA` there.
    #[cfg(windows)]
    #[test]
    fn cross_platform_fr_2_app_data_is_used_without_xdg_config_home() {
        let shown = |xdg_config_home, app_data| {
            let path = path(xdg_config_home, app_data).unwrap();
            path.display().to_string()
        };
        assert_eq!(shown(None, Some(r"C:\r")), r"C:\r\poc\config.toml");
        assert_eq!(shown(Some(""), Some(r"C:\r")), r"C:\r\poc\config.toml");
        assert_eq!(shown(Some(r"C:\x"), Some(r"C:\r")), r"C:\x\poc\config.toml");
    }
}
