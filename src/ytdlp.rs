//! Running the external program `yt-dlp`.

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

use std::collections::BTreeMap;
use std::env;
use std::ffi::OsString;
use std::fs::{self, DirBuilder, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel, sync_channel};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

#[cfg(unix)]
use unix::{Group, Handle, exit_code};
#[cfg(windows)]
use windows::{Group, Handle, exit_code};

use crate::download::{check, part_name};
use crate::youtube::{is_id, parse_tracks};
use crate::{DownloadError, DownloadedFile, Track, TrackSource, YtDlpError};

/// Stereo AAC in an M4A file, which POC can play without a conversion.
const FORMAT: &str = "ba[ext=m4a][acodec^=mp4a.40.2][audio_channels<=2]";
/// Gives the lines for [`parse_progress`].
const PROGRESS_TEMPLATE: &str = "download:POC %(progress.downloaded_bytes)s \
                                 %(progress.total_bytes)s %(progress.total_bytes_estimate)s";
/// How often a running `yt-dlp` is checked for a cancel and for its end.
const POLL_INTERVAL: Duration = Duration::from_millis(50);
/// How long `yt-dlp` may take to clean up after it was asked to end, before it is killed.
const GRACE: Duration = Duration::from_secs(1);
/// The longest part of a line of output that is kept, in bytes.
const MAX_LINE: usize = 10_000;
/// How much output is read at once, in bytes.
const CHUNK: usize = 65_536;
/// How many chunks of output can wait. Then `yt-dlp` waits too, so that the memory stays bounded.
const WAITING_CHUNKS: usize = 16;

/// All `yt-dlp` that run, by their process ID.
static RUNNING: Mutex<BTreeMap<u32, Handle>> = Mutex::new(BTreeMap::new());

/// How to start `yt-dlp`, and how long to wait for it. The default is what the program uses.
#[derive(Clone, Debug, PartialEq)]
pub struct YtDlp {
    /// The program: a name that is looked up in `PATH`, or a path. The default is `yt-dlp`.
    pub program: OsString,
    /// How long loading titles may take in total, because it has no output before its end.
    pub load_timeout: Duration,
    /// How long a download may take until its first output. `yt-dlp` says nothing while it
    /// looks for the audio file.
    pub first_output: Duration,
    /// How long a download may take without any output after that.
    pub silence: Duration,
    /// How many bytes of output loading titles may give. More is the failure `too much output`, so
    /// that the memory stays bounded. It is no limit for the whole output of a download.
    pub max_output: usize,
    /// How long `yt-dlp --version` may take before its version counts as unknown (about-tab
    /// FR-5). The default is 20 s.
    pub version_timeout: Duration,
}

impl Default for YtDlp {
    fn default() -> Self {
        Self {
            program: "yt-dlp".into(),
            load_timeout: Duration::from_mins(5),
            first_output: Duration::from_mins(3),
            silence: Duration::from_secs(30),
            max_output: 64_000_000,
            version_timeout: Duration::from_secs(20),
        }
    }
}

impl YtDlp {
    /// Loads the titles of `source`, as [`parse_tracks`] returns them. Blocks until that is done.
    ///
    /// # Errors
    /// Returns why there are none, also soon after `cancelled` is set.
    pub(crate) fn load(
        &self,
        source: &TrackSource,
        cancelled: &AtomicBool,
    ) -> Result<Vec<Track>, YtDlpError> {
        let mut command = self.command();
        command.args(["--flat-playlist", "-J", "--", &source.url()]);
        let mut json = Vec::new();
        let on_output = |output: &[u8]| {
            if json.len() + output.len() > self.max_output {
                return Err(YtDlpError::Other("too much output".to_owned()));
            }
            json.extend_from_slice(output);
            Ok(())
        };
        run(command, cancelled, self.load_timeout, None, on_output)?;
        parse_tracks(&String::from_utf8_lossy(&json)).map_err(YtDlpError::Other)
    }

    /// Downloads the audio of `track` to the directory `media_dir`, which is created if needed.
    ///
    /// Blocks until that is done. Otherwise it is like [`crate::download()`], and the file gets the
    /// name [`track_file_name`].
    ///
    /// # Errors
    /// Returns why there is no file, also soon after `cancelled` is set. Then no process runs any
    /// more and every unfinished file is deleted.
    pub(crate) fn download(
        &self,
        track: &str,
        media_dir: &Path,
        stem: &str,
        cancelled: &AtomicBool,
        progress: impl FnMut(u64, Option<u64>),
    ) -> Result<DownloadedFile, DownloadError> {
        if !is_id(track) {
            return Err(DownloadError::Other("invalid track ID".to_owned()));
        }
        fs::create_dir_all(media_dir)?;
        let result = self
            .fetch(track, media_dir, stem, cancelled, progress)
            .and_then(|()| finish(media_dir, stem, cancelled));
        if result.is_err() {
            delete_unfinished(media_dir, stem);
        }
        result
    }

    /// Lets `yt-dlp` write the audio of `track` to the `.part` file of `stem`.
    fn fetch(
        &self,
        track: &str,
        media_dir: &Path,
        stem: &str,
        cancelled: &AtomicBool,
        mut progress: impl FnMut(u64, Option<u64>),
    ) -> Result<(), DownloadError> {
        let mut command = self.command();
        // A relative name, because `yt-dlp` would replace `%(id)s`, `$HOME` and the like in a path.
        command.current_dir(media_dir);
        command.args(["-q", "--newline", "--progress"]);
        command.args(["--progress-template", PROGRESS_TEMPLATE]);
        // Otherwise the result would depend on whether there is an `ffmpeg`.
        command.args(["--fixup", "never"]);
        command.args(["-f", FORMAT, "-o", &part_name(stem)]);
        command.args(["--", &TrackSource::Track(track.to_owned()).url()]);
        let silence = Some(self.silence);
        let mut lines = Lines::default();
        let on_output = |output: &[u8]| {
            lines.add(output, |line| {
                if let Some((received, total)) = parse_progress(line) {
                    progress(received, total);
                }
            });
            Ok(())
        };
        Ok(run(
            command,
            cancelled,
            self.first_output,
            silence,
            on_output,
        )?)
    }

    /// Runs exactly `yt-dlp --version` and returns the first line of its output (about-tab FR-5).
    /// Blocks until that is done.
    ///
    /// # Errors
    /// [`YtDlpVersionError::NotFound`] when the program cannot be started, and
    /// [`YtDlpVersionError::Unknown`] when it fails, takes longer than
    /// [`YtDlp::version_timeout`], writes no version, or `cancelled` is set.
    pub(crate) fn version(&self, cancelled: &AtomicBool) -> Result<String, YtDlpVersionError> {
        let mut command = Command::new(&self.program);
        command.arg("--version");
        let process = Process::start(command).map_err(|_| YtDlpVersionError::NotFound)?;
        let mut output = Vec::new();
        let on_output = |chunk: &[u8]| {
            // Only the first line is needed, so the memory stays bounded.
            let free = MAX_LINE.saturating_sub(output.len());
            output.extend_from_slice(&chunk[..chunk.len().min(free)]);
            Ok(())
        };
        run_started(process, cancelled, self.version_timeout, None, on_output)
            .map_err(|_| YtDlpVersionError::Unknown)?;
        version_line(&String::from_utf8_lossy(&output)).ok_or(YtDlpVersionError::Unknown)
    }

    /// The program with the arguments that every call needs.
    fn command(&self) -> Command {
        let mut command = Command::new(&self.program);
        // Deno is allowed by default.
        command.args(["--ignore-config", "--js-runtimes", "node"]);
        command
    }
}

/// The final name of the file of a track, whose format is always the same.
pub(crate) fn track_file_name(stem: &str) -> String {
    format!("{stem}.m4a")
}

/// Gives the complete file its final name, unless the download was cancelled.
fn finish(
    media_dir: &Path,
    stem: &str,
    cancelled: &AtomicBool,
) -> Result<DownloadedFile, DownloadError> {
    let part = media_dir.join(part_name(stem));
    // Windows syncs only a file that is open for writing.
    let file = File::options().write(true).open(&part)?;
    file.sync_all()?;
    let size = file.metadata()?.len();
    check(cancelled)?;
    let name = track_file_name(stem);
    fs::rename(part, media_dir.join(&name))?;
    Ok(DownloadedFile { name, size })
}

/// Deletes every file that `yt-dlp` has left for the download `stem`.
fn delete_unfinished(media_dir: &Path, stem: &str) {
    let start = part_name(stem);
    for entry in fs::read_dir(media_dir).into_iter().flatten().flatten() {
        if entry.file_name().to_string_lossy().starts_with(&start) {
            // The next start deletes what cannot be deleted now.
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// Output that arrives in pieces, as lines. At most [`MAX_LINE`] bytes of each line are kept.
#[derive(Default)]
struct Lines {
    /// The start of the line that has not ended yet.
    line: Vec<u8>,
}

impl Lines {
    /// Adds the next piece of the output, and calls `on_line` with each line that ends in it.
    fn add(&mut self, output: &[u8], mut on_line: impl FnMut(&str)) {
        for part in output.split_inclusive(|byte| *byte == b'\n') {
            let text = part.strip_suffix(b"\n").unwrap_or(part);
            let free = MAX_LINE - self.line.len();
            self.line.extend_from_slice(&text[..text.len().min(free)]);
            if text.len() < part.len() {
                on_line(&String::from_utf8_lossy(&self.line));
                self.line.clear();
            }
        }
    }
}

/// Calls `on_output` with each piece of `stream`, until that returns `false` or the stream ends.
fn read_output(mut stream: impl Read, mut on_output: impl FnMut(&[u8]) -> bool) {
    let mut chunk = vec![0; CHUNK];
    loop {
        match stream.read(&mut chunk) {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            // What arrived before an error is still of use.
            Ok(0) | Err(_) => return,
            Ok(length) if on_output(&chunk[..length]) => {}
            Ok(_) => return,
        }
    }
}

/// Reads `stderr` to its end, and returns its last line that starts with `ERROR:`, or an empty text.
fn last_error(stderr: impl Read) -> String {
    let (mut lines, mut error) = (Lines::default(), String::new());
    let mut add = |output: &[u8]| {
        lines.add(output, |line| {
            if line.starts_with("ERROR:") {
                line.clone_into(&mut error);
            }
        });
        true
    };
    read_output(stderr, &mut add);
    // The last line may have no line break.
    add(b"\n");
    error
}

/// Why `yt-dlp --version` has given no version (about-tab FR-5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum YtDlpVersionError {
    /// The program cannot be started, for any reason.
    NotFound,
    /// It ended with an exit code other than 0, took longer than [`YtDlp::version_timeout`], or
    /// wrote no version.
    Unknown,
}

/// Returns the version in `output`, the stdout of `yt-dlp --version`: its first line without the
/// white space around it, or `None` when that is empty.
pub(crate) fn version_line(output: &str) -> Option<String> {
    let line = output.lines().next()?.trim();
    (!line.is_empty()).then(|| line.to_owned())
}

/// Runs `command`, a `yt-dlp`, until it ends, and calls `on_output` with each piece of its stdout.
///
/// `first` is how long it may take until the first output, and `silence` how long it may have none
/// later; without `silence`, `first` is for the whole run. When this returns, no process of it is
/// left.
///
/// # Errors
/// Returns why `yt-dlp` failed, or that it was stopped because it took too long, `cancelled` is set
/// or `on_output` returned an error.
fn run(
    command: Command,
    cancelled: &AtomicBool,
    first: Duration,
    silence: Option<Duration>,
    on_output: impl FnMut(&[u8]) -> Result<(), YtDlpError>,
) -> Result<(), YtDlpError> {
    run_started(
        Process::start(command)?,
        cancelled,
        first,
        silence,
        on_output,
    )
}

/// The part of [`run`] after the start of `process`.
fn run_started(
    mut process: Process,
    cancelled: &AtomicBool,
    first: Duration,
    silence: Option<Duration>,
    mut on_output: impl FnMut(&[u8]) -> Result<(), YtDlpError>,
) -> Result<(), YtDlpError> {
    let status = process.wait(cancelled, first, silence, &mut on_output);
    // Other processes may still have the output open. Without them it ends, and what is left in it
    // can be read to the end.
    process.stop();
    let status = status?;
    process.read_rest(&mut on_output)?;
    process.result(status)
}

/// Returns the error that stops a running `yt-dlp`, if there is a reason to stop it now.
fn check_limits(cancelled: &AtomicBool, deadline: Instant) -> Result<(), YtDlpError> {
    if cancelled.load(Ordering::SeqCst) {
        return Err(YtDlpError::Other("cancelled".to_owned()));
    }
    if Instant::now() >= deadline {
        return Err(YtDlpError::TimedOut);
    }
    Ok(())
}

/// A new directory for the temporary files of one `yt-dlp`, which is deleted when it is dropped.
///
/// The released program unpacks itself to such files at every start. It leaves them behind when it is
/// killed, or stopped in any way before it has unpacked them all.
struct TemporaryDir(PathBuf);

impl TemporaryDir {
    /// Creates the directory, which only the user can open. On Windows, it gets the access rights of
    /// the one that it is in.
    fn new() -> io::Result<Self> {
        let name = format!("poc-{:016x}", getrandom::u64()?);
        let path = env::temp_dir().join(name);
        #[cfg_attr(windows, expect(unused_mut, reason = "only Unix has a mode"))]
        let mut builder = DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.create(&path)?;
        Ok(Self(path))
    }
}

impl Drop for TemporaryDir {
    fn drop(&mut self) {
        // There is nowhere to report a failure, and the files do no harm.
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A `yt-dlp` with the processes that it starts. They are a [`Group`] of their own.
struct Process {
    group: Group,
    /// The pieces of stdout, until it is closed.
    output: Receiver<Vec<u8>>,
    /// The result of [`last_error`], once stderr is closed.
    error: Receiver<String>,
    /// Kept until the processes have ended. `None` when it could not be created, and then they use
    /// the directory of the system.
    _temporary: Option<TemporaryDir>,
}

impl Process {
    /// Starts `command` without access to the terminal, and reads its output on threads.
    fn start(mut command: Command) -> Result<Self, YtDlpError> {
        command.stdin(Stdio::null());
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
        let temporary = TemporaryDir::new().ok();
        if let Some(TemporaryDir(path)) = &temporary {
            // The first one is for Unix, the others are for Windows.
            command.envs(["TMPDIR", "TMP", "TEMP"].map(|variable| (variable, path)));
        }
        // Locked until the group is in it, so that `stop_every_yt_dlp` misses none.
        let mut running = running();
        let mut group = Group::spawn(command).map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => YtDlpError::NotInstalled,
            _ => YtDlpError::Other(error.to_string()),
        })?;
        running.insert(group.id(), group.handle());
        drop(running);

        // Both are there, because they are pipes and nothing else has taken them.
        let (stdout, stderr) = group.take_output();
        let stdout = stdout.expect("stdout is a pipe");
        let stderr = stderr.expect("stderr is a pipe");
        let (output_sender, output) = sync_channel(WAITING_CHUNKS);
        thread::spawn(move || {
            read_output(stdout, |chunk| output_sender.send(chunk.to_vec()).is_ok());
        });
        let (error_sender, error) = channel();
        thread::spawn(move || {
            let _ = error_sender.send(last_error(stderr));
        });
        Ok(Self {
            group,
            output,
            error,
            _temporary: temporary,
        })
    }

    /// Waits for the end of the first process, and returns its exit status. The arguments and the
    /// errors are those of [`run`].
    fn wait(
        &mut self,
        cancelled: &AtomicBool,
        first: Duration,
        silence: Option<Duration>,
        on_output: &mut impl FnMut(&[u8]) -> Result<(), YtDlpError>,
    ) -> Result<ExitStatus, YtDlpError> {
        let mut deadline = Instant::now() + first;
        loop {
            let status = self.group.try_wait();
            if let Some(status) = status.map_err(|error| YtDlpError::Other(error.to_string()))? {
                return Ok(status);
            }
            check_limits(cancelled, deadline)?;
            if let Some(output) = self.next_output() {
                on_output(&output)?;
                deadline = silence.map_or(deadline, |silence| Instant::now() + silence);
            }
        }
    }

    /// Waits a short time for the next piece of stdout.
    fn next_output(&self) -> Option<Vec<u8>> {
        let output = self.output.recv_timeout(POLL_INTERVAL);
        if output == Err(RecvTimeoutError::Disconnected) {
            // It has closed its stdout, but still runs.
            thread::sleep(POLL_INTERVAL);
        }
        output.ok()
    }

    /// Reads what is left in stdout after [`Process::stop`].
    ///
    /// Only a process that has left the group can still have it open, so this soon gives up.
    fn read_rest(
        &self,
        on_output: &mut impl FnMut(&[u8]) -> Result<(), YtDlpError>,
    ) -> Result<(), YtDlpError> {
        let deadline = Instant::now() + GRACE;
        while Instant::now() < deadline {
            let Ok(output) = self.output.recv_timeout(GRACE) else {
                break;
            };
            on_output(&output)?;
        }
        Ok(())
    }

    /// Returns whether it has succeeded, from its exit status.
    fn result(&self, status: ExitStatus) -> Result<(), YtDlpError> {
        if status.success() {
            return Ok(());
        }
        let error = self.error.recv_timeout(GRACE).unwrap_or_default();
        Err(failure(&error, exit_code(status)))
    }

    /// Ends every process that is left: first politely, because the released program deletes its
    /// temporary directory then.
    fn stop(&mut self) {
        let handle = self.group.handle();
        for end in [Handle::ask_to_end, Handle::kill] {
            end(&handle);
            if self.ends_within(GRACE) {
                break;
            }
        }
        running().remove(&self.group.id());
    }

    /// Waits for the end of all processes, and returns whether it came within `limit`.
    fn ends_within(&mut self, limit: Duration) -> bool {
        let deadline = Instant::now() + limit;
        loop {
            if self.group.has_ended() {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            thread::sleep(Duration::from_millis(10));
        }
    }
}

fn running() -> MutexGuard<'static, BTreeMap<u32, Handle>> {
    RUNNING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Asks every process of `yt-dlp` that POC has started to end, and does not wait for it.
///
/// Only for a panic hook that ends the program. [`Worker::finish`](crate::Worker::finish) is the
/// normal way.
pub fn stop_every_yt_dlp() {
    for group in running().values() {
        group.ask_to_end();
    }
}

/// Returns why `yt-dlp` failed, from what it wrote to stderr and its exit code.
///
/// The reason is the last line that starts with `ERROR:`, without `ERROR: ` and without a
/// `[<extractor>] <id>: ` after it. Without such a line, it is [`YtDlpError::Exited`].
pub(crate) fn failure(stderr: &str, code: i32) -> YtDlpError {
    let mut lines = stderr.lines().rev();
    let Some(message) = lines.find_map(|line| line.strip_prefix("ERROR:")) else {
        return YtDlpError::Exited(code);
    };
    let message = message.trim();
    YtDlpError::Other(without_source(message).unwrap_or(message).to_owned())
}

/// Returns `message` without the `[<extractor>] <id>: ` at its start, or `None` without one.
fn without_source(message: &str) -> Option<&str> {
    let (_, rest) = message.strip_prefix('[')?.split_once("] ")?;
    let (id, reason) = rest.split_once(": ")?;
    is_id(id).then_some(reason)
}

/// Reads a line `POC <received> <total> <estimated total>` of the progress of a download.
///
/// Returns the received bytes and the total, or the rounded down estimate when the total is
/// unknown. An unknown number is `NA`. Returns `None` for any other line.
pub(crate) fn parse_progress(line: &str) -> Option<(u64, Option<u64>)> {
    let mut parts = line.strip_prefix("POC ")?.split_whitespace();
    let received = parts.next()?.parse().ok()?;
    let total = parts.next()?.parse().ok();
    let estimate = parts.next().and_then(|part| part.parse::<f64>().ok());
    Some((received, total.or(estimate.map(|bytes| bytes as u64))))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn other(message: &str) -> YtDlpError {
        YtDlpError::Other(message.to_owned())
    }

    #[test]
    fn fr_9_program_comes_from_path() {
        assert_eq!(YtDlp::default().program, "yt-dlp");
    }

    #[test]
    fn about_tab_fr_5_version_check_waits_20_seconds() {
        assert_eq!(YtDlp::default().version_timeout, Duration::from_secs(20));
    }

    #[test]
    fn about_tab_fr_5_version_is_the_first_line() {
        assert_eq!(version_line("2026.12.12\n"), Some("2026.12.12".to_owned()));
        assert_eq!(
            version_line("2026.12.12\nsecond\n"),
            Some("2026.12.12".to_owned())
        );
        // No trailing newline.
        assert_eq!(version_line("2026.12.12"), Some("2026.12.12".to_owned()));
        // CRLF line endings.
        assert_eq!(
            version_line("2026.12.12\r\nsecond\r\n"),
            Some("2026.12.12".to_owned())
        );
        assert_eq!(
            version_line("  2026.12.12 \t\n"),
            Some("2026.12.12".to_owned())
        );
    }

    #[test]
    fn about_tab_fr_5_no_version_without_text() {
        for output in ["", "\n", "  \t ", "\r\n", " \nsecond\n"] {
            assert_eq!(version_line(output), None, "{output:?}");
        }
    }

    /// C-26: control characters are cleaned when the version is shown, not here.
    #[test]
    fn about_tab_fr_5_control_characters_are_kept() {
        assert_eq!(version_line("1\x1b[31m2\n"), Some("1\x1b[31m2".to_owned()));
    }

    #[test]
    fn fr_16_waiting_times_are_those_of_the_spec() {
        let default = YtDlp::default();
        assert_eq!(default.load_timeout, Duration::from_secs(300));
        assert_eq!(default.first_output, Duration::from_secs(180));
        assert_eq!(default.silence, Duration::from_secs(30));
    }

    /// An entry of a playlist takes about 1 to 2 kB.
    #[test]
    fn fr_4_titles_of_a_playlist_with_many_thousand_tracks_fit_in() {
        let max_output = YtDlp::default().max_output;
        assert!((20_000_000..=500_000_000).contains(&max_output));
    }

    #[test]
    fn fr_11_reason_is_the_last_error_line() {
        for (stderr, reason) in [
            (
                "ERROR: [youtube] abc: Video unavailable",
                "Video unavailable",
            ),
            (
                "WARNING: x\nERROR: [youtube] abc: Video unavailable\n",
                "Video unavailable",
            ),
            (
                "WARNING: x\r\nERROR: [youtube] abc: Video unavailable\r\n",
                "Video unavailable",
            ),
            (
                "ERROR: [youtube] a: first\nERROR: [youtube] -b_: last\nWARNING: x\n",
                "last",
            ),
            (
                "ERROR: [youtube:tab] PL_1: Private playlist: sign in",
                "Private playlist: sign in",
            ),
            (
                "ERROR: unable to write data: disk full",
                "unable to write data: disk full",
            ),
            // No ID follows the brackets.
            (
                "ERROR: [generic] Unable to download webpage: timed out",
                "[generic] Unable to download webpage: timed out",
            ),
        ] {
            assert_eq!(failure(stderr, 1), other(reason), "{stderr:?}");
        }
    }

    #[test]
    fn fr_11_exit_code_is_the_reason_without_an_error_line() {
        for stderr in [
            "",
            "  ",
            "\r\n",
            "WARNING: x\n",
            "an ERROR: x\n",
            " ERROR: x",
        ] {
            assert_eq!(failure(stderr, 3), YtDlpError::Exited(3), "{stderr:?}");
        }
    }

    #[test]
    fn fr_7_progress_line_has_the_bytes_and_the_total() {
        for (line, expected) in [
            ("POC 1024 30767611 NA", (1024, Some(30_767_611))),
            ("POC 1024 30767611 5.5", (1024, Some(30_767_611))),
            ("POC 1024 NA 2048.9", (1024, Some(2048))),
            ("POC 1024 NA 2048", (1024, Some(2048))),
            ("POC 1024 NA NA", (1024, None)),
            ("POC 1024 NA NA\r\n", (1024, None)),
            ("POC 0 0 NA", (0, Some(0))),
        ] {
            assert_eq!(parse_progress(line), Some(expected), "{line:?}");
        }
    }

    #[test]
    fn fr_7_other_lines_are_no_progress() {
        for line in [
            "",
            "  ",
            "\r\n",
            "POC",
            "POC NA NA NA",
            "POC x 1 1",
            "POC -1 1 1",
            "[download] 5 10 NA",
        ] {
            assert_eq!(parse_progress(line), None, "{line:?}");
        }
    }
}
