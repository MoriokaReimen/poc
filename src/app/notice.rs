//! What the app tells the user in the status line, before it is translated.

use crate::text::Texts;
use crate::widgets::clean;
use crate::{Action, DownloadError, Language, LoadError, PlayError, YtDlpError};

const INSTALLATION_URL: &str = "https://github.com/yt-dlp/yt-dlp/wiki/Installation";

/// A message in no language yet.
pub(super) struct Notice {
    /// Makes the text, which may hold text from outside.
    text: Box<dyn Fn(&Texts) -> String>,
    pub(super) is_error: bool,
}

impl Notice {
    /// Creates a notice that is no error.
    pub(super) fn info(text: impl Fn(&Texts) -> String + 'static) -> Self {
        Self {
            text: Box::new(text),
            is_error: false,
        }
    }

    /// Creates the notice of an error, and the action that logs it in English.
    pub(super) fn error(text: impl Fn(&Texts) -> String + 'static) -> (Self, Action) {
        let notice = Self {
            text: Box::new(text),
            is_error: true,
        };
        let log = Action::Log(notice.text(Language::En.texts()));
        (notice, log)
    }

    /// The text in the language of `texts`, without control characters.
    pub(super) fn text(&self, texts: &Texts) -> String {
        clean(&(self.text)(texts))
    }
}

/// Returns why a feed cannot be loaded, in the language of `texts`.
pub(super) fn load_reason(texts: &Texts, error: &LoadError) -> String {
    match error {
        LoadError::Status(status) => format!("HTTP {status}"),
        LoadError::NotAFeed => texts.not_a_feed.to_owned(),
        LoadError::NoAudio => texts.no_audio.to_owned(),
        LoadError::Other(message) => message.clone(),
    }
}

/// Returns why a file cannot be downloaded, in the language of `texts`.
pub(super) fn download_reason(texts: &Texts, error: &DownloadError) -> String {
    match error {
        DownloadError::Status(status) => format!("HTTP {status}"),
        DownloadError::Incomplete => texts.incomplete_file.to_owned(),
        DownloadError::YtDlp(error) => yt_dlp_reason(texts, error),
        DownloadError::Other(message) => message.clone(),
    }
}

/// Returns why `yt-dlp` has given no result, in the language of `texts`.
pub(super) fn yt_dlp_reason(texts: &Texts, error: &YtDlpError) -> String {
    match error {
        YtDlpError::NotInstalled => (texts.yt_dlp_not_installed)(INSTALLATION_URL),
        YtDlpError::Exited(code) => (texts.yt_dlp_exited)(*code),
        YtDlpError::TimedOut => texts.yt_dlp_timed_out.to_owned(),
        YtDlpError::Other(message) => message.clone(),
    }
}

/// Returns why an item cannot be played, in the language of `texts`.
pub(super) fn play_reason(texts: &Texts, error: &PlayError) -> String {
    match error {
        PlayError::UnsupportedFormat => texts.unsupported_format.to_owned(),
        PlayError::FileNotFound => texts.file_not_found.to_owned(),
        PlayError::NoDevice => texts.no_audio_device.to_owned(),
        PlayError::DeviceStopped => texts.audio_device_stopped.to_owned(),
        PlayError::Other(message) => message.clone(),
    }
}
