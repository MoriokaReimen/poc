//! Acceptance tests of `specs/cross-platform/requirement.md`.
//!
//! AC-1 is covered by the other test files.

mod common;

use std::fs;
use std::sync::mpsc::channel;

use common::TempDir;
use poc::start_mcp;

// AC-7

#[test]
fn ac_7_new_token_has_64_hexadecimal_digits() {
    let dir = TempDir::new("ac_7");

    start_mcp(&dir.0, 0, channel().0).unwrap();

    let path = dir.0.join("mcp-token");
    let token = fs::read_to_string(&path).unwrap();
    let token = token.trim();
    assert_eq!(token.len(), 64, "{token:?}");
    assert!(token.bytes().all(|b| b.is_ascii_hexdigit()), "{token:?}");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;

        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}

#[cfg(windows)]
mod windows {
    use std::fs::{self, File};
    use std::io;
    use std::path::Path;
    use std::sync::mpsc::{Receiver, channel};
    use std::thread;
    use std::time::{Duration, Instant};

    use poc::{
        Action, BackgroundWorker, DownloadError, Event, ItemState, Library, Paths, Track, Worker,
        YtDlp, YtDlpError, load_library, prepare_media,
    };

    use crate::common::{TempDir, Tui, assert_one_line, file_names, key, panel_row, stderr};

    /// Longer than the fake `yt-dlp` takes to start, and shorter than it runs.
    const TIMEOUT: Duration = Duration::from_secs(30);

    // AC-2

    #[test]
    fn ac_2_empty_xdg_config_home_means_app_data() {
        let dir = TempDir::new("ac_2");
        let base = dir.0.display();
        fs::create_dir_all(dir.0.join("poc")).unwrap();
        fs::write(dir.0.join("poc").join("config.toml"), "theme = 5").unwrap();
        let mut command = dir.poc();
        command.env("XDG_CONFIG_HOME", "").env("APPDATA", &dir.0);
        assert_one_line(
            &stderr(&mut command, 1),
            &format!(r"poc: {base}\poc\config.toml:1: "),
        );
    }

    #[test]
    fn ac_2_missing_app_data_is_reported() {
        let dir = TempDir::new("ac_2_missing");
        let mut command = dir.poc();
        command.env_remove("XDG_CONFIG_HOME").env_remove("APPDATA");
        // FR-5: `HOME` is not used.
        command.env("HOME", &dir.0);
        assert_eq!(stderr(&mut command, 1), "poc: APPDATA is not set\n");
        // FR-2: an empty value counts as not set.
        command.env("XDG_CONFIG_HOME", "").env("APPDATA", "");
        assert_eq!(stderr(&mut command, 1), "poc: APPDATA is not set\n");
    }

    // AC-3

    #[test]
    fn ac_3_empty_xdg_data_home_means_local_app_data() {
        let dir = TempDir::new("ac_3");
        let base = dir.0.display();
        fs::create_dir_all(dir.0.join("poc")).unwrap();
        fs::write(dir.0.join("poc").join("library.json"), "x").unwrap();
        let mut command = dir.poc();
        command.env("XDG_DATA_HOME", "").env("LOCALAPPDATA", &dir.0);
        assert_one_line(
            &stderr(&mut command, 1),
            &format!(r"poc: {base}\poc\library.json: "),
        );
    }

    #[test]
    fn ac_3_missing_local_app_data_is_reported() {
        let dir = TempDir::new("ac_3_missing");
        let mut command = dir.poc();
        command
            .env_remove("XDG_DATA_HOME")
            .env_remove("LOCALAPPDATA");
        command.env("HOME", &dir.0);
        assert_eq!(stderr(&mut command, 1), "poc: LOCALAPPDATA is not set\n");
        command.env("XDG_DATA_HOME", "").env("LOCALAPPDATA", "");
        assert_eq!(stderr(&mut command, 1), "poc: LOCALAPPDATA is not set\n");
    }

    // AC-4

    #[test]
    fn ac_4_about_tab_shows_the_paths_of_windows() {
        let paths = Paths::new(None, None, None, Some(r"C:\r".into()), Some(r"C:\l".into()));
        let Tui { app, terminal } = Tui::with_library(Library::default());
        let app = app.with_paths(paths);
        let mut tui = Tui { app, terminal };
        tui.send(key('5'));
        let labeled = |label: &str, value: &str| panel_row(&format!("{label:<11}{value}"), 80);
        assert_eq!(tui.row(6), labeled("Config", r"C:\r\poc\config.toml"));
        assert_eq!(tui.row(7), labeled("Library", r"C:\l\poc\library.json"));
        assert_eq!(tui.row(8), labeled("Media", r"C:\l\poc\media"));
        assert_eq!(tui.row(9), labeled("Log", r"C:\l\poc\poc.log"));
    }

    // AC-5

    #[test]
    fn ac_5_file_outside_the_media_directory_is_forgotten_and_not_deleted() {
        for (name, file) in [("ac_5_parent", r"..\library.json"), ("ac_5_drive", "C:x")] {
            let dir = TempDir::new(name);
            let media = dir.data_dir().join("media");
            fs::create_dir_all(&media).unwrap();
            fs::write(media.join("other.mp3"), "audio").unwrap();
            let track = Track {
                id: "abc".to_owned(),
                title: "Song".to_owned(),
                state: ItemState {
                    file: Some(file.to_owned()),
                    size: Some(5),
                    downloaded_at: Some("2026-12-19T10:00:00Z".parse().unwrap()),
                    ..ItemState::default()
                },
            };
            let library = Library {
                tracks: vec![track],
                ..Library::default()
            };
            let path = dir.write_library(library.to_json());
            let mut library = load_library(&dir.data_dir()).unwrap();

            prepare_media(&dir.data_dir(), &mut library);

            assert_eq!(library.tracks[0].state, ItemState::default(), "{file}");
            assert!(Path::new(&path).exists(), "{file}");
            assert_eq!(file_names(&media), ["other.mp3"], "{file}");
        }
    }

    // AC-6

    /// Starts a second `cmd` that reports progress and waits, and waits for it.
    ///
    /// Both have the file `alive` open as stderr from before the progress until their end, and so
    /// has `ping`. `cmd` opens it so that nobody else can open it for writing.
    const FAKE: &str = "@echo off\r\n\
        (cmd /d /c \"echo POC 500 1000 NA& ping -n 60 127.0.0.1 >nul\") 2>\"%~dp0alive\"\r\n";

    fn worker(dir: &TempDir) -> (BackgroundWorker, Receiver<io::Result<Event>>) {
        let program = dir.0.join("yt-dlp.cmd");
        fs::write(&program, FAKE).unwrap();
        let (sender, events) = channel();
        let worker = BackgroundWorker::new(dir.data_dir(), None, sender);
        let yt_dlp = YtDlp {
            program: program.into(),
            first_output: TIMEOUT * 2,
            silence: TIMEOUT * 2,
            ..YtDlp::default()
        };
        (worker.with_yt_dlp(yt_dlp), events)
    }

    fn is_alive(dir: &TempDir) -> bool {
        let path = dir.0.join("alive");
        assert!(path.exists(), "the fake has not started");
        File::options().write(true).open(path).is_err()
    }

    /// Fails if a process still has its file open after a time much shorter than `ping` runs.
    ///
    /// Windows may close the files of an ended process shortly after the job counts it as ended.
    #[track_caller]
    fn assert_ended(dir: &TempDir) {
        let start = Instant::now();
        while is_alive(dir) {
            let elapsed = start.elapsed();
            assert!(elapsed < Duration::from_secs(5), "alive after {elapsed:?}");
            thread::sleep(Duration::from_millis(10));
        }
    }

    /// Starts a download, and waits until both processes run.
    #[track_caller]
    fn start_download(worker: &mut BackgroundWorker, events: &Receiver<io::Result<Event>>) {
        let track = "abc".to_owned();
        worker.start(Action::DownloadTrack { id: 1, track });
        let event = events.recv_timeout(TIMEOUT).unwrap().unwrap();
        assert!(matches!(event, Event::DownloadProgress { .. }), "{event:?}");
    }

    /// Waits until the download reports its end, and returns why it failed.
    #[track_caller]
    fn download_error(events: &Receiver<io::Result<Event>>) -> DownloadError {
        loop {
            match events.recv_timeout(TIMEOUT).unwrap().unwrap() {
                Event::DownloadProgress { .. } => {}
                Event::DownloadFinished { result, .. } => return result.unwrap_err(),
                event => panic!("{event:?}"),
            }
        }
    }

    #[test]
    fn ac_6_cancel_ends_yt_dlp_and_the_process_that_it_started() {
        let dir = TempDir::new("ac_6");
        let (mut worker, events) = worker(&dir);
        start_download(&mut worker, &events);
        assert!(is_alive(&dir));

        worker.start(Action::CancelDownload(1));

        download_error(&events);
        assert_ended(&dir);
        worker.finish();
    }

    #[test]
    fn fr_7_timeout_ends_yt_dlp_and_the_process_that_it_started() {
        let dir = TempDir::new("fr_7_timeout");
        let (worker, events) = worker(&dir);
        let mut worker = worker.with_yt_dlp(YtDlp {
            program: dir.0.join("yt-dlp.cmd").into(),
            first_output: TIMEOUT * 2,
            silence: Duration::from_millis(500),
            ..YtDlp::default()
        });
        start_download(&mut worker, &events);

        let error = download_error(&events);

        assert_eq!(error, DownloadError::YtDlp(YtDlpError::TimedOut));
        assert_ended(&dir);
        worker.finish();
    }

    #[test]
    fn fr_7_quitting_ends_yt_dlp_and_the_process_that_it_started() {
        let dir = TempDir::new("fr_7_quit");
        let (mut worker, events) = worker(&dir);
        start_download(&mut worker, &events);
        assert!(is_alive(&dir));

        worker.finish();

        assert_ended(&dir);
    }

    // AC-8

    /// Looks for the icon group: its header with the type 1 and the count 6, then 14 bytes for each
    /// icon, which start with the width. 0 stands for 256.
    #[test]
    fn ac_8_program_has_the_icon_in_six_sizes() {
        let program = fs::read(env!("CARGO_BIN_EXE_poc")).unwrap();

        let found = program.windows(6 + 6 * 14).any(|group| {
            group.starts_with(&[0, 0, 1, 0, 6, 0])
                && group[6..].iter().step_by(14).eq(&[0, 128, 64, 48, 32, 16])
        });

        assert!(found);
    }
}
