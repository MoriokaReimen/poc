//! Downloading one audio file over HTTP.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use ureq::http::{Response, Uri};
use ureq::{Agent, Body};

/// The endings of audio files that a file name may take over from a URL.
const ENDINGS: [&str; 8] = ["mp3", "m4a", "mp4", "aac", "ogg", "flac", "wav", "opus"];

/// A finished download.
#[derive(Clone, Debug, PartialEq)]
pub struct DownloadedFile {
    /// The name of the file in the media directory.
    pub name: String,
    /// Its size in bytes.
    pub size: u64,
}

/// Why a file cannot be downloaded.
#[derive(Clone, Debug, PartialEq)]
pub enum DownloadError {
    /// The server answered with this error status.
    Status(u16),
    /// Fewer bytes arrived than the server announced.
    Incomplete,
    /// `yt-dlp` could not download the track.
    YtDlp(YtDlpError),
    /// The message of the HTTP library or the system. It may hold control characters.
    Other(String),
}

/// Why `yt-dlp` has given no result, for a download or a load of titles.
#[derive(Clone, Debug, PartialEq)]
pub enum YtDlpError {
    /// There is no such program.
    NotInstalled,
    /// It ended with this exit code and without a message. After a signal, it is 128 plus the
    /// number of the signal.
    Exited(i32),
    /// It was stopped because it took longer than its time limit.
    TimedOut,
    /// The message of `yt-dlp` or of the system. It may hold control characters.
    Other(String),
}

impl From<YtDlpError> for DownloadError {
    fn from(error: YtDlpError) -> Self {
        Self::YtDlp(error)
    }
}

impl From<io::Error> for DownloadError {
    fn from(error: io::Error) -> Self {
        Self::Other(error.to_string())
    }
}

/// Downloads the file at `url` to the existing directory `media_dir`. Blocks until that is done.
///
/// The data goes to `<stem>.part`. The complete file is synced and then renamed to `<stem>` with
/// the ending of `url`, if that is a known one. `stem` must be unique in the directory.
///
/// `progress` is called after each piece of data with the bytes so far and the size that the server
/// announced. `cancelled` is checked after each piece and before the rename, so a download that
/// was cancelled while `progress` ran never gets its final name. A caller that cancels can delete
/// the `.part` file itself to not wait for the next piece.
///
/// # Errors
/// Returns [`DownloadError::Status`] for an error status, [`DownloadError::Incomplete`] when the
/// connection ends too early, and otherwise [`DownloadError::Other`]: also when `cancelled` is
/// set, and when no data arrives for `silence`, before or after the start of the answer. There is
/// no limit on the total time. The `.part` file is deleted after every error.
pub fn download(
    url: &str,
    media_dir: &Path,
    stem: &str,
    silence: Duration,
    cancelled: &AtomicBool,
    progress: impl FnMut(u64, Option<u64>),
) -> Result<DownloadedFile, DownloadError> {
    let part = media_dir.join(part_name(stem));
    let name = file_name(stem, url);
    let result = receive(url, &part, silence, cancelled, progress).and_then(|size| {
        check(cancelled)?;
        fs::rename(&part, media_dir.join(&name))?;
        Ok(DownloadedFile { name, size })
    });
    if result.is_err() {
        // The first error is the one to report.
        let _ = fs::remove_file(&part);
    }
    result
}

/// Writes the file at `url` to the new file `part`, syncs it and returns its size, see
/// [`download`].
fn receive(
    url: &str,
    part: &Path,
    silence: Duration,
    cancelled: &AtomicBool,
    mut progress: impl FnMut(u64, Option<u64>),
) -> Result<u64, DownloadError> {
    let mut response = request(url, silence)?;
    let total = response.body().content_length();
    let mut file = File::create(part)?;
    let mut body = response.body_mut().as_reader();
    let size = copy(&mut body, &mut file, cancelled, |n| progress(n, total))?;
    file.sync_all()?;
    Ok(size)
}

/// Requests `url`, and returns the answer when its status is not an error.
fn request(url: &str, silence: Duration) -> Result<Response<Body>, DownloadError> {
    let silence = Some(silence);
    let agent = Agent::config_builder()
        .timeout_resolve(silence)
        .timeout_connect(silence)
        .timeout_per_read(silence)
        .timeout_per_write(silence)
        // Compressed audio would hide the announced size.
        .accept_encoding("identity")
        .build()
        .new_agent();
    agent.get(url).call().map_err(|error| match error {
        ureq::Error::StatusCode(status) => DownloadError::Status(status),
        error => DownloadError::Other(error.to_string()),
    })
}

/// Copies `body` to `file`, calls `progress` with the bytes so far after each piece, and returns
/// their number.
fn copy(
    body: &mut impl Read,
    file: &mut File,
    cancelled: &AtomicBool,
    mut progress: impl FnMut(u64),
) -> Result<u64, DownloadError> {
    let mut buffer = vec![0; 64 * 1024];
    let mut received = 0;
    loop {
        // Also before the first piece: a cancel may have come before the file existed.
        check(cancelled)?;
        let count = body.read(&mut buffer).map_err(|error| match error.kind() {
            io::ErrorKind::UnexpectedEof => DownloadError::Incomplete,
            _ => error.into(),
        })?;
        if count == 0 {
            return Ok(received);
        }
        file.write_all(&buffer[..count])?;
        received += count as u64;
        progress(received);
    }
}

/// Returns an error when the download was cancelled.
pub(crate) fn check(cancelled: &AtomicBool) -> Result<(), DownloadError> {
    if cancelled.load(Ordering::SeqCst) {
        return Err(DownloadError::Other("cancelled".to_owned()));
    }
    Ok(())
}

/// Returns the name of the file that holds the data until it is complete.
pub(crate) fn part_name(stem: &str) -> String {
    format!("{stem}.part")
}

/// Returns the final name of the file from `url`: `stem`, and the ending of the path in `url` in
/// lower case if it is one of [`ENDINGS`]. Nothing else of `url` gets into the name.
pub(crate) fn file_name(stem: &str, url: &str) -> String {
    let uri: Option<Uri> = url.parse().ok();
    let ending = uri.and_then(|uri| {
        let (_, ending) = uri.path().rsplit_once('.')?;
        ENDINGS
            .into_iter()
            .find(|known| known.eq_ignore_ascii_case(ending))
    });
    ending.map_or_else(|| stem.to_owned(), |ending| format!("{stem}.{ending}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fr_3_known_ending_of_the_url_is_kept_in_lower_case() {
        for ending in ["mp3", "m4a", "mp4", "aac", "ogg", "flac", "wav", "opus"] {
            let url = format!("https://c.example/a/Show%20{ending}.{ending}");
            assert_eq!(file_name("1-2", &url), format!("1-2.{ending}"));
        }
        for url in [
            "https://c.example/1.MP3",
            "https://c.example/1.mp3?file=x.wav",
            "http://127.0.0.1:80/1.jpg.mp3",
        ] {
            assert_eq!(file_name("1-2", url), "1-2.mp3", "{url}");
        }
    }

    #[test]
    fn fr_3_other_text_of_the_url_never_gets_into_the_name() {
        for url in [
            "",
            "  ",
            "https://c.example",
            "https://c.mp3",
            "https://c.example/",
            "https://c.example/mp3",
            "https://c.example/1.oga",
            "https://c.example/1.exe",
            "https://c.example/1.mp3.exe",
            "https://c.example/1.mp3/",
            "https://c.example/1.mp3/../../x",
            "https://c.example/1?file=1.mp3",
            "https://c.example/1.part",
            "https://c.example/1.",
        ] {
            assert_eq!(file_name("1-2", url), "1-2", "{url:?}");
        }
    }
}
