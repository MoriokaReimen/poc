//! The built program on a pseudo-terminal. It needs `setsid` and the behaviour of Linux.

use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::process::{Child, Command, ExitStatus};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::thread;
use std::time::{Duration, Instant};

use rustix::fs::OFlags;
use rustix::process::{Pid, Signal, kill_process};
use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};
use rustix::termios::{Winsize, tcsetwinsize};

use super::TempDir;

/// How the test ends the program once its first screen is drawn.
pub enum End {
    Key(u8),
    Signal(Signal),
}

/// How long a test waits for the program before it fails.
const PATIENCE: Duration = Duration::from_secs(30);

/// The built program in a new session on an 80x24 pseudo-terminal. It is killed at the end of the
/// test if it still runs.
pub struct Pty {
    child: Child,
    master: File,
    /// What the program writes. A thread reads it, so that waiting for it has an end.
    chunks: Receiver<Vec<u8>>,
    output: Vec<u8>,
}

impl Pty {
    /// Starts the program with its files in `dir`.
    pub fn start(dir: &TempDir) -> Self {
        let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).unwrap();
        grantpt(&master).unwrap();
        unlockpt(&master).unwrap();
        let size = Winsize {
            ws_row: 24,
            ws_col: 80,
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        tcsetwinsize(&master, size).unwrap();
        let path = ptsname(&master, Vec::new()).unwrap();
        let slave = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(OFlags::NOCTTY.bits().cast_signed())
            .open(path.to_str().unwrap())
            .unwrap();

        let child = {
            let template = dir.poc();
            // A session of its own, so that the terminal of the test run is not the program's.
            let mut command = Command::new("setsid");
            command.arg(template.get_program());
            for (variable, value) in template.get_envs() {
                match value {
                    Some(value) => command.env(variable, value),
                    None => command.env_remove(variable),
                };
            }
            command
                .stdin(slave.try_clone().unwrap())
                .stdout(slave.try_clone().unwrap())
                .stderr(slave);
            // The command keeps its copies of the terminal until it is dropped here.
            command.spawn().unwrap()
        };

        let master = File::from(master);
        let mut reader = master.try_clone().unwrap();
        let (sender, chunks) = channel();
        thread::spawn(move || {
            let mut buffer = [0; 4096];
            loop {
                match reader.read(&mut buffer) {
                    Ok(0) => return,
                    Ok(count) => drop(sender.send(buffer[..count].to_vec())),
                    Err(error) if error.kind() == ErrorKind::Interrupted => {}
                    // Linux reports the end of the other side as EIO.
                    Err(_) => return,
                }
            }
        });
        Self {
            child,
            master,
            chunks,
            output: Vec::new(),
        }
    }

    /// The process ID of the program.
    pub fn id(&self) -> u32 {
        self.child.id()
    }

    /// Waits until the program has written `text`, in one piece, since its start.
    #[track_caller]
    pub fn wait_for(&mut self, text: &str) {
        let text = text.as_bytes();
        // A deadline, because the running program never stops drawing.
        let deadline = Instant::now() + PATIENCE;
        while !self.output.windows(text.len()).any(|w| w == text) {
            match self
                .chunks
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            {
                Ok(chunk) => self.output.extend(chunk),
                Err(error) => panic!(
                    "no {:?}: {error}: {:?}",
                    String::from_utf8_lossy(text),
                    String::from_utf8_lossy(&self.output)
                ),
            }
        }
    }

    /// Types `keys`. Does nothing when the program has already ended, which later checks show.
    pub fn send(&mut self, keys: &[u8]) {
        drop(self.master.write_all(keys));
    }

    /// Waits for the end of the program, and returns all that it wrote and its status.
    #[track_caller]
    pub fn finish(mut self) -> (String, ExitStatus) {
        let deadline = Instant::now() + PATIENCE;
        loop {
            match self
                .chunks
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            {
                Ok(chunk) => self.output.extend(chunk),
                Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => panic!("the program does not end"),
            }
        }
        let status = self.child.wait().unwrap();
        (String::from_utf8_lossy(&self.output).into_owned(), status)
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Runs the built program in a [`Pty`], ends it with `end` once the status line of its first screen
/// is drawn, and returns all that it wrote and its status.
pub fn run_in_pty(name: &str, end: End) -> (String, ExitStatus) {
    let dir = TempDir::new(name);
    let mut pty = Pty::start(&dir);
    pty.wait_for("Quit");
    match end {
        End::Key(key) => pty.send(&[key]),
        End::Signal(signal) => kill_process(Pid::from_child(&pty.child), signal).unwrap(),
    }
    pty.finish()
}
