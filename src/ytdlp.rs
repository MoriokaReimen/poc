//! Running the external program `yt-dlp`.

use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read};
use std::ops::ControlFlow;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use rustix::process::{Pid, Signal, kill_process_group, test_kill_process_group};

use crate::download::{check, part_name};
use crate::youtube::{is_id, parse_tracks};
use crate::{DownloadError, DownloadedFile, Track, TrackSource};

/// Stereo AAC in an M4A file, which POC can play without a conversion.
const FORMAT: &str = "ba[ext=m4a][acodec^=mp4a.40.2][audio_channels<=2]";
/// Gives the lines for [`parse_progress`].
const PROGRESS_TEMPLATE: &str = "download:POC %(progress.downloaded_bytes)s \
                                 %(progress.total_bytes)s %(progress.total_bytes_estimate)s";
/// How often a running `yt-dlp` is checked for a cancel and for its end.
const POLL_INTERVAL: Duration = Duration::from_millis(50);
/// How long `yt-dlp` may take to clean up after it was asked to end, before it is killed.
const GRACE: Duration = Duration::from_secs(1);

/// The process groups of all `yt-dlp` that run.
static RUNNING: Mutex<Vec<Pid>> = Mutex::new(Vec::new());

/// How to start `yt-dlp`, and how long to wait for it. The default is what the program uses.
#[derive(Clone, Debug, PartialEq)]
pub struct YtDlp {
    /// The program: a name that is looked up in `PATH`, or a path. The default is `yt-dlp`.
    pub program: OsString,
    /// How long loading titles may take in total, because it has no output before its end.
    pub load_timeout: Duration,
    /// How long a download may take until the first line of output. `yt-dlp` says nothing while it
    /// looks for the audio file.
    pub first_output: Duration,
    /// How long a download may take from one line of output to the next.
    pub silence: Duration,
}

impl Default for YtDlp {
    fn default() -> Self {
        Self {
            program: "yt-dlp".into(),
            load_timeout: Duration::from_secs(5 * 60),
            first_output: Duration::from_secs(3 * 60),
            silence: Duration::from_secs(30),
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
        let mut json = String::new();
        run(&mut command, cancelled, self.load_timeout, None, |line| {
            json.push_str(line);
            json.push('\n');
        })?;
        parse_tracks(&json).map_err(YtDlpError::Other)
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
        let on_line = |line: &str| {
            if let Some((received, total)) = parse_progress(line) {
                progress(received, total);
            }
        };
        Ok(run(
            &mut command,
            cancelled,
            self.first_output,
            silence,
            on_line,
        )?)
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
    let file = File::open(&part)?;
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

/// Runs `command`, a `yt-dlp`, until it ends, and calls `on_line` with each line of its stdout.
///
/// `first` is how long it may take until the first line, and `silence` from each line to the next;
/// without `silence`, `first` is for the whole run. When this returns, no process of it is left.
///
/// # Errors
/// Returns why `yt-dlp` failed, or that it was stopped because it took too long or `cancelled` is
/// set.
fn run(
    command: &mut Command,
    cancelled: &AtomicBool,
    first: Duration,
    silence: Option<Duration>,
    mut on_line: impl FnMut(&str),
) -> Result<(), YtDlpError> {
    let mut process = Process::start(command)?;
    let mut deadline = Instant::now() + first;
    let result = loop {
        if cancelled.load(Ordering::SeqCst) {
            break Err(YtDlpError::Other("cancelled".to_owned()));
        }
        if Instant::now() >= deadline {
            break Err(YtDlpError::TimedOut);
        }
        match process.next_line() {
            ControlFlow::Continue(Some(line)) => {
                on_line(&line);
                deadline = silence.map_or(deadline, |silence| Instant::now() + silence);
            }
            ControlFlow::Continue(None) => {}
            ControlFlow::Break(result) => break result,
        }
    };
    process.stop();
    result
}

/// A `yt-dlp` with the processes that it starts. They are a process group of their own.
struct Process {
    child: Child,
    group: Pid,
    /// The lines of stdout, until it is closed.
    lines: Receiver<String>,
    /// The whole stderr, once it is closed.
    errors: Receiver<String>,
}

impl Process {
    /// Starts `command` without access to the terminal, and reads its output on threads.
    fn start(command: &mut Command) -> Result<Self, YtDlpError> {
        command.process_group(0).stdin(Stdio::null());
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
        // Locked until the group is in it, so that `stop_every_yt_dlp` misses none.
        let mut running = running();
        let mut child = command.spawn().map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => YtDlpError::NotInstalled,
            _ => YtDlpError::Other(error.to_string()),
        })?;
        let group = Pid::from_child(&child);
        running.push(group);
        drop(running);

        // Both are there, because they are pipes and nothing else has taken them.
        let stdout = child.stdout.take().expect("stdout is a pipe");
        let mut stderr = child.stderr.take().expect("stderr is a pipe");
        let (line_sender, lines) = channel();
        thread::spawn(move || {
            for line in BufReader::new(stdout).split(b'\n').map_while(Result::ok) {
                let line = String::from_utf8_lossy(&line).into_owned();
                if line_sender.send(line).is_err() {
                    return;
                }
            }
        });
        let (error_sender, errors) = channel();
        thread::spawn(move || {
            let mut text = Vec::new();
            // What arrived before an error is still of use.
            let _ = stderr.read_to_end(&mut text);
            let _ = error_sender.send(String::from_utf8_lossy(&text).into_owned());
        });
        Ok(Self {
            child,
            group,
            lines,
            errors,
        })
    }

    /// Waits a short time for the next line or the end, and returns the line or the result.
    fn next_line(&mut self) -> ControlFlow<Result<(), YtDlpError>, Option<String>> {
        match self.lines.recv_timeout(POLL_INTERVAL) {
            Ok(line) => return ControlFlow::Continue(Some(line)),
            Err(RecvTimeoutError::Timeout) => return ControlFlow::Continue(None),
            Err(RecvTimeoutError::Disconnected) => {}
        }
        match self.child.try_wait() {
            Ok(Some(status)) => ControlFlow::Break(self.result(status)),
            Ok(None) => {
                thread::sleep(POLL_INTERVAL);
                ControlFlow::Continue(None)
            }
            Err(error) => ControlFlow::Break(Err(YtDlpError::Other(error.to_string()))),
        }
    }

    /// Returns whether it has succeeded, from its exit status.
    fn result(&self, status: ExitStatus) -> Result<(), YtDlpError> {
        if status.success() {
            return Ok(());
        }
        let code = status.code();
        let code = code.unwrap_or_else(|| 128 + status.signal().unwrap_or(0));
        let stderr = self.errors.recv_timeout(GRACE).unwrap_or_default();
        Err(failure(&stderr, code))
    }

    /// Ends every process that is left: first politely, because the released program deletes its
    /// temporary directory then.
    fn stop(mut self) {
        for signal in [Signal::TERM, Signal::KILL] {
            // It fails when there is no process any more.
            let _ = kill_process_group(self.group, signal);
            if self.ends_within(GRACE) {
                break;
            }
        }
        running().retain(|group| *group != self.group);
    }

    /// Waits for the end of all processes, and returns whether it came within `limit`.
    fn ends_within(&mut self, limit: Duration) -> bool {
        let deadline = Instant::now() + limit;
        loop {
            // Until this has seen its end, the first process counts as one of the group.
            let _ = self.child.try_wait();
            if test_kill_process_group(self.group).is_err() {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            thread::sleep(Duration::from_millis(10));
        }
    }
}

fn running() -> MutexGuard<'static, Vec<Pid>> {
    RUNNING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Asks every process of `yt-dlp` that POC has started to end, and does not wait for it.
///
/// Only for a panic hook that ends the program. [`Worker::finish`](crate::Worker::finish) is the
/// normal way.
pub fn stop_every_yt_dlp() {
    for group in running().iter() {
        let _ = kill_process_group(*group, Signal::TERM);
    }
}

/// Why `yt-dlp` has given no result.
#[derive(Clone, Debug, PartialEq)]
pub enum YtDlpError {
    /// There is no such program.
    NotInstalled,
    /// It ended with this exit code and without a message. After a signal, it is 128 plus the
    /// number of the signal.
    Exited(i32),
    /// It was stopped because it took longer than a limit of [`YtDlp`].
    TimedOut,
    /// The message of `yt-dlp` or of the system. It may hold control characters.
    Other(String),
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
    fn fr_16_waiting_times_are_those_of_the_spec() {
        let default = YtDlp::default();
        assert_eq!(default.load_timeout, Duration::from_secs(300));
        assert_eq!(default.first_output, Duration::from_secs(180));
        assert_eq!(default.silence, Duration::from_secs(30));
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
