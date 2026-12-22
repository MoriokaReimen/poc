//! A program with the processes that it starts, as a process group.

use std::io;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::process::{Child, ChildStderr, ChildStdout, Command, ExitStatus};

use rustix::process::{Pid, Signal, kill_process_group, test_kill_process_group};

/// Ends the processes of a [`Group`] from anywhere.
pub(super) struct Handle(Pid);

impl Handle {
    /// Asks every process to end, and does not wait for it. It may clean up before.
    pub(super) fn ask_to_end(&self) {
        // It fails when there is no process any more.
        let _ = kill_process_group(self.0, Signal::TERM);
    }

    /// Ends every process at once, and does not wait for it.
    pub(super) fn kill(&self) {
        let _ = kill_process_group(self.0, Signal::KILL);
    }
}

/// The processes. They go on when this is dropped.
pub(super) struct Group {
    child: Child,
    id: Pid,
}

impl Group {
    /// Starts `command` in a process group of its own.
    ///
    /// # Errors
    /// Returns the error of the system, `NotFound` when there is no such program.
    pub(super) fn spawn(mut command: Command) -> io::Result<Self> {
        let child = command.process_group(0).spawn()?;
        let id = Pid::from_child(&child);
        Ok(Self { child, id })
    }

    pub(super) fn handle(&self) -> Handle {
        Handle(self.id)
    }

    /// The process ID of the first process.
    pub(super) fn id(&self) -> u32 {
        self.child.id()
    }

    /// Takes stdout and stderr of the first process, if they are pipes.
    pub(super) fn take_output(&mut self) -> (Option<ChildStdout>, Option<ChildStderr>) {
        (self.child.stdout.take(), self.child.stderr.take())
    }

    /// Returns the exit status of the first process once it has ended, also when others still run.
    pub(super) fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        self.child.try_wait()
    }

    /// Whether no process is left.
    pub(super) fn has_ended(&mut self) -> bool {
        // Until this has seen its end, the first process counts as one of the group.
        let _ = self.child.try_wait();
        test_kill_process_group(self.id).is_err()
    }
}

/// The exit code of `status`, which is 128 plus its number after a signal.
pub(super) fn exit_code(status: ExitStatus) -> i32 {
    let code = status.code();
    code.unwrap_or_else(|| 128 + status.signal().unwrap_or(0))
}
