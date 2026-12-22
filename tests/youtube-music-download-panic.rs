//! FR-12 of `specs/youtube-music-download/requirement.md` for a panic. It has a file of its own,
//! because it stops every `yt-dlp` of the test process.
#![cfg(target_os = "linux")]

mod common;

use std::fs;
use std::process::Command;
use std::sync::mpsc::channel;
use std::time::Duration;

use common::TempDir;
use poc::{
    Action, BackgroundWorker, DownloadError, Event, Worker, YtDlp, YtDlpError, stop_every_yt_dlp,
};

/// Longer than it takes to start a fake `yt-dlp`, and shorter than it runs.
const TIMEOUT: Duration = Duration::from_secs(30);

#[test]
fn fr_12_panic_hook_stops_yt_dlp() {
    let dir = TempDir::new("fr_12_panic");
    let (source, program) = (dir.0.join("yt-dlp.sh"), dir.0.join("yt-dlp"));
    fs::write(&source, "#!/bin/sh\necho 'POC 1 2 NA'\nexec sleep 60\n").unwrap();
    let mut install = Command::new("install");
    install.args(["-m", "755"]).args([&source, &program]);
    assert!(install.status().unwrap().success());
    let (sender, events) = channel();
    let mut worker = BackgroundWorker::new(dir.data_dir(), None, sender).with_yt_dlp(YtDlp {
        program: program.into(),
        ..YtDlp::default()
    });
    let track = "abc".to_owned();
    worker.start(Action::DownloadTrack { id: 1, track });
    let progress = events.recv_timeout(TIMEOUT).unwrap().unwrap();
    assert!(matches!(progress, Event::DownloadProgress { .. }));

    stop_every_yt_dlp();

    let end = events.recv_timeout(TIMEOUT).unwrap().unwrap();
    let Event::DownloadFinished { result, .. } = end else {
        panic!("{end:?}");
    };
    // 128 plus the number of SIGTERM.
    assert_eq!(result, Err(DownloadError::YtDlp(YtDlpError::Exited(143))));
    worker.finish();
}
