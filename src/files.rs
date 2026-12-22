//! The files of POC in its data and state directories.
//!
//! The functions block, so the app calls them at startup or on a background thread only.

use std::ffi::{OsStr, OsString};
use std::fmt::Display;
use std::fs::{self, File, TryLockError};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use chrono::{DateTime, SecondsFormat, Utc};

use crate::Library;

const LIBRARY: &str = "library.json";
const LOG: &str = "poc.log";
/// The directory of the audio files.
pub(crate) const MEDIA: &str = "media";

/// The characters that a file name in `library.json` must not contain.
const FORBIDDEN: &[char] = if cfg!(windows) {
    &['/', '\\', ':']
} else {
    &['/']
};

/// The largest log file that is kept at startup, in bytes.
const MAX_LOG_SIZE: u64 = 1_000_000;

/// Returns the directory `poc` in an XDG (Cross-Desktop Group) base directory.
///
/// `xdg` is the value of the `XDG_*` variable and `home` the one of `HOME`; an empty value counts
/// as not set. `default` is the base directory inside the home directory, such as `.local/share`.
/// On Windows, `home` is the value of `APPDATA` or `LOCALAPPDATA`, and `default` is empty.
/// Returns `None` when neither variable is set.
pub fn app_directory(
    xdg: Option<OsString>,
    home: Option<OsString>,
    default: &str,
) -> Option<PathBuf> {
    let directory =
        |value: Option<OsString>| value.filter(|value| !value.is_empty()).map(PathBuf::from);
    directory(xdg)
        .or_else(|| directory(home).map(|home| home.join(default)))
        .map(|base| base.join("poc"))
}

/// The full paths of the files of POC as the About tab shows them (about-tab FR-4, C-18).
///
/// Each one is empty when its directory cannot be determined. The default has all four empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Paths {
    /// The configuration file `config.toml`.
    pub config: String,
    /// `library.json`.
    pub library: String,
    /// The directory of the audio files, without a `/` at its end.
    pub media: String,
    /// The log file `poc.log`.
    pub log: String,
}

impl Paths {
    /// Returns the paths for these values of `XDG_CONFIG_HOME`, `XDG_DATA_HOME`,
    /// `XDG_STATE_HOME` and `HOME`, as [`app_directory`] finds the directories. An empty value
    /// counts as not set.
    #[cfg(unix)]
    pub fn new(
        xdg_config_home: Option<OsString>,
        xdg_data_home: Option<OsString>,
        xdg_state_home: Option<OsString>,
        home: Option<OsString>,
    ) -> Self {
        let path = |xdg, default, file| shown_path(app_directory(xdg, home.clone(), default), file);
        Self {
            config: path(xdg_config_home, ".config", "config.toml"),
            library: path(xdg_data_home.clone(), ".local/share", LIBRARY),
            media: path(xdg_data_home, ".local/share", MEDIA),
            log: path(xdg_state_home, ".local/state", LOG),
        }
    }

    /// Returns the paths for these values of `XDG_CONFIG_HOME`, `XDG_DATA_HOME`,
    /// `XDG_STATE_HOME`, `APPDATA` and `LOCALAPPDATA` (cross-platform FR-2 to FR-4). An empty
    /// value counts as not set.
    #[cfg(windows)]
    pub fn new(
        xdg_config_home: Option<OsString>,
        xdg_data_home: Option<OsString>,
        xdg_state_home: Option<OsString>,
        app_data: Option<OsString>,
        local_app_data: Option<OsString>,
    ) -> Self {
        let local = |xdg, file| shown_path(app_directory(xdg, local_app_data.clone(), ""), file);
        Self {
            config: shown_path(app_directory(xdg_config_home, app_data, ""), "config.toml"),
            library: local(xdg_data_home.clone(), LIBRARY),
            media: local(xdg_data_home, MEDIA),
            log: local(xdg_state_home, LOG),
        }
    }
}

/// The path of `file` in `directory` as text, or an empty text without a directory.
fn shown_path(directory: Option<PathBuf>, file: &str) -> String {
    directory.map_or_else(String::new, |directory| {
        directory.join(file).display().to_string()
    })
}

/// The lock of a data directory, which is released when it is dropped.
#[derive(Debug)]
pub struct DataLock(File);

impl Drop for DataLock {
    fn drop(&mut self) {
        // Closing the file is not enough: a process that another thread is just starting has it
        // open too for a moment, and would keep the lock.
        let _ = self.0.unlock();
    }
}

/// Creates `data_dir` if needed and locks it for this process, until the returned lock is dropped.
///
/// # Errors
/// Returns `already running` when the directory is locked, and `<path>: <reason>` when the lock
/// file cannot be used.
pub fn lock_data(data_dir: &Path) -> Result<DataLock, String> {
    let path = data_dir.join("poc.lock");
    let file = fs::create_dir_all(data_dir)
        .and_then(|()| {
            // Not emptied, because Windows may refuse that while another POC has it locked.
            let mut options = File::options();
            options.write(true).create(true).truncate(false).open(&path)
        })
        .map_err(|error| with_path(&path, error))?;
    match file.try_lock() {
        Ok(()) => Ok(DataLock(file)),
        Err(TryLockError::WouldBlock) => Err("already running".to_owned()),
        Err(TryLockError::Error(error)) => Err(with_path(&path, error)),
    }
}

/// Returns the error message `<path>: <reason>`.
fn with_path(path: &Path, reason: impl Display) -> String {
    format!("{}: {reason}", path.display())
}

/// Reads `library.json` in `data_dir`. A missing file gives the empty library.
///
/// # Errors
/// Returns `<path>: <reason>` when the file cannot be read or [`Library::parse`] fails.
pub fn load_library(data_dir: &Path) -> Result<Library, String> {
    let path = data_dir.join(LIBRARY);
    match fs::read_to_string(&path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Library::default()),
        Err(error) => Err(with_path(&path, error)),
        Ok(text) => Library::parse(&text).map_err(|reason| with_path(&path, reason)),
    }
}

/// Replaces `library.json` in the existing directory `data_dir`.
///
/// The content goes to a temporary file in the same directory, which is synced and then renamed,
/// so an interrupted write never damages the old file.
///
/// # Errors
/// Returns the error of the system. The old file is then unchanged.
pub fn save_library(data_dir: &Path, library: &Library) -> io::Result<()> {
    let temporary = data_dir.join("library.json.tmp");
    let mut file = File::create(&temporary)?;
    let result = file
        .write_all(library.to_json().as_bytes())
        .and_then(|()| file.sync_all())
        .and_then(|()| fs::rename(&temporary, data_dir.join(LIBRARY)));
    if result.is_err() {
        // The first error is the one to report.
        let _ = fs::remove_file(&temporary);
    }
    result
}

/// Prepares the directory `media` in `data_dir` at startup, before any download runs.
///
/// Creates it if needed, deletes the `.part` files in it with what `yt-dlp` leaves next to them, and removes the file, the size and the
/// download time of each item in `library` whose file is missing or whose file name is not allowed
/// (see `media_path`). Other files in the directory stay.
///
/// Errors are ignored: a later download reports them. An item keeps its file when the system
/// cannot say whether it exists, so that a temporary problem loses no data.
pub fn prepare_media(data_dir: &Path, library: &mut Library) {
    let media = data_dir.join(MEDIA);
    let _ = fs::create_dir_all(&media);
    for entry in fs::read_dir(&media).into_iter().flatten().flatten() {
        if is_unfinished(&entry.path()) {
            let _ = fs::remove_file(entry.path());
        }
    }
    for state in library.states_mut() {
        let Some(file) = &state.file else { continue };
        let path = media_path(data_dir, file);
        if path.is_none_or(|path| matches!(path.try_exists(), Ok(false))) {
            state.forget_file();
        }
    }
}

/// Whether the file at `path` is left over from a download. `yt-dlp` adds `.part`, `.ytdl` and
/// `.part-Frag<n>` to the name that it gets.
fn is_unfinished(path: &Path) -> bool {
    let ending = path.extension().and_then(OsStr::to_str);
    ending.is_some_and(|e| matches!(e, "part" | "ytdl") || e.starts_with("part-Frag"))
}

/// Returns the path of `file` in the directory `media` in `data_dir`.
///
/// Returns `None` when `file` is not a plain file name: when it is empty, contains `/` or is `.`
/// or `..`, and on Windows also when it contains `\` or `:`. It comes from `library.json`, so it
/// must never lead out of the directory.
fn media_path(data_dir: &Path, file: &str) -> Option<PathBuf> {
    let is_plain = !matches!(file, "" | "." | "..") && !file.contains(FORBIDDEN);
    is_plain.then(|| data_dir.join(MEDIA).join(file))
}

/// Deletes `file` in the directory `media` in `data_dir`. A missing file counts as deleted.
///
/// # Errors
/// Returns the error of the system, or `invalid file name` when `media_path` does not allow it.
pub(crate) fn delete_media(data_dir: &Path, file: &str) -> io::Result<()> {
    let path = media_path(data_dir, file).ok_or_else(|| io::Error::other("invalid file name"))?;
    match fs::remove_file(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

/// Creates `state_dir` if needed, and empties `poc.log` in it when it is larger than 1 MB
/// (1,000,000 bytes).
///
/// # Errors
/// Returns the error of the system. The app ignores it.
pub fn prepare_log(state_dir: &Path) -> io::Result<()> {
    fs::create_dir_all(state_dir)?;
    let path = state_dir.join(LOG);
    if fs::metadata(&path).is_ok_and(|log| log.len() > MAX_LOG_SIZE) {
        File::create(path)?;
    }
    Ok(())
}

/// Adds the line `<time> <message>` to `poc.log` in `state_dir`, with `time` in whole seconds.
///
/// # Errors
/// Returns the error of the system. The app ignores it.
pub fn append_log(state_dir: &Path, time: DateTime<Utc>, message: &str) -> io::Result<()> {
    let time = time.to_rfc3339_opts(SecondsFormat::Secs, true);
    let mut log = File::options()
        .create(true)
        .append(true)
        .open(state_dir.join(LOG))?;
    log.write_all(format!("{time} {message}\n").as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The data directory for these values of `XDG_DATA_HOME` and `HOME`.
    fn data_dir(xdg: Option<&str>, home: Option<&str>) -> Option<PathBuf> {
        app_directory(xdg.map(Into::into), home.map(Into::into), ".local/share")
    }

    /// The paths for these values of `XDG_CONFIG_HOME`, `XDG_DATA_HOME`, `XDG_STATE_HOME` and
    /// `HOME`.
    #[cfg(unix)]
    fn paths(
        config: Option<&str>,
        data: Option<&str>,
        state: Option<&str>,
        home: Option<&str>,
    ) -> Paths {
        let value = |value: Option<&str>| value.map(Into::into);
        Paths::new(value(config), value(data), value(state), value(home))
    }

    #[cfg(unix)]
    #[test]
    fn about_tab_ac_4_paths_come_from_the_xdg_variables() {
        let expected = Paths {
            config: "/c/poc/config.toml".to_owned(),
            library: "/d/poc/library.json".to_owned(),
            media: "/d/poc/media".to_owned(),
            log: "/s/poc/poc.log".to_owned(),
        };
        assert_eq!(
            paths(Some("/c"), Some("/d"), Some("/s"), Some("/h")),
            expected
        );
        assert_eq!(paths(Some("/c"), Some("/d"), Some("/s"), None), expected);
    }

    #[cfg(unix)]
    #[test]
    fn about_tab_fr_4_paths_default_to_the_home_directory() {
        let expected = Paths {
            config: "/h/.config/poc/config.toml".to_owned(),
            library: "/h/.local/share/poc/library.json".to_owned(),
            media: "/h/.local/share/poc/media".to_owned(),
            log: "/h/.local/state/poc/poc.log".to_owned(),
        };
        assert_eq!(paths(None, None, None, Some("/h")), expected);
        // C-18: an empty variable counts as not set.
        assert_eq!(paths(Some(""), Some(""), Some(""), Some("/h")), expected);
    }

    #[cfg(unix)]
    #[test]
    fn about_tab_fr_4_unknown_directories_give_empty_paths() {
        assert_eq!(paths(None, None, None, None), Paths::default());
        assert_eq!(paths(None, None, None, Some("")), Paths::default());
        let only_data = Paths {
            library: "/d/poc/library.json".to_owned(),
            media: "/d/poc/media".to_owned(),
            ..Paths::default()
        };
        assert_eq!(paths(None, Some("/d"), None, None), only_data);
    }

    #[test]
    fn episode_download_ac_11_only_a_plain_name_is_a_media_file() {
        let path = |file| media_path(Path::new("/data/poc"), file);
        for file in ["1.mp3", "1", "..mp3", "a b"] {
            let expected = Path::new("/data/poc/media").join(file);
            assert_eq!(path(file), Some(expected), "{file:?}");
        }
        for file in [
            "",
            ".",
            "..",
            "/",
            "../keep.mp3",
            "/etc/passwd",
            "a/b.mp3",
            "a/../b.mp3",
            "1.mp3/",
        ] {
            assert_eq!(path(file), None, "{file:?}");
        }
    }

    /// `\` separates directories there, and `C:x` is a file in the current directory of the drive.
    #[cfg(windows)]
    #[test]
    fn cross_platform_fr_6_backslash_and_colon_are_not_allowed() {
        for file in [
            r"..\library.json",
            r"a\b.mp3",
            r"\",
            r"1.mp3\",
            r"C:\x",
            "C:x",
            "1.mp3:x",
            ":",
        ] {
            assert_eq!(media_path(Path::new(r"C:\poc"), file), None, "{file:?}");
        }
    }

    /// The paths for these values of `XDG_CONFIG_HOME`, `XDG_DATA_HOME`, `XDG_STATE_HOME`,
    /// `APPDATA` and `LOCALAPPDATA`.
    #[cfg(windows)]
    fn windows_paths(values: [Option<&str>; 5]) -> Paths {
        let [config, data, state, app_data, local_app_data] =
            values.map(|value| value.map(Into::into));
        Paths::new(config, data, state, app_data, local_app_data)
    }

    #[cfg(windows)]
    #[test]
    fn cross_platform_fr_2_to_fr_4_xdg_variables_come_first() {
        let expected = Paths {
            config: r"C:\c\poc\config.toml".to_owned(),
            library: r"C:\d\poc\library.json".to_owned(),
            media: r"C:\d\poc\media".to_owned(),
            log: r"C:\s\poc\poc.log".to_owned(),
        };
        let xdg = [Some(r"C:\c"), Some(r"C:\d"), Some(r"C:\s")];
        let [c, d, s] = xdg;
        assert_eq!(
            windows_paths([c, d, s, Some(r"C:\r"), Some(r"C:\l")]),
            expected
        );
        assert_eq!(windows_paths([c, d, s, None, None]), expected);
    }

    #[cfg(windows)]
    #[test]
    fn cross_platform_fr_2_to_fr_4_empty_variables_count_as_not_set() {
        let expected = Paths {
            config: r"C:\r\poc\config.toml".to_owned(),
            library: r"C:\l\poc\library.json".to_owned(),
            media: r"C:\l\poc\media".to_owned(),
            log: r"C:\l\poc\poc.log".to_owned(),
        };
        let empty = Some("");
        let values = [empty, empty, empty, Some(r"C:\r"), Some(r"C:\l")];
        assert_eq!(windows_paths(values), expected);
        assert_eq!(windows_paths([None; 5]), Paths::default());
        assert_eq!(windows_paths([empty; 5]), Paths::default());
    }

    #[test]
    fn c_18_xdg_variable_comes_before_home() {
        let expected = Some(PathBuf::from("/xdg/poc"));
        assert_eq!(data_dir(Some("/xdg"), Some("/home/me")), expected);
        assert_eq!(data_dir(Some("/xdg"), None), expected);
    }

    #[cfg(unix)]
    #[test]
    fn c_18_home_is_used_without_the_xdg_variable() {
        let expected = Some(PathBuf::from("/home/me/.local/share/poc"));
        assert_eq!(data_dir(None, Some("/home/me")), expected);
        assert_eq!(data_dir(Some(""), Some("/home/me")), expected);
    }

    #[test]
    fn c_18_there_is_no_directory_without_a_home() {
        assert_eq!(data_dir(None, None), None);
        assert_eq!(data_dir(Some(""), Some("")), None);
    }
}
