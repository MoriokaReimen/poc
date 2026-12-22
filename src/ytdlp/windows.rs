//! A program with the processes that it starts, as a job object.

use std::any::Any;
use std::io;
use std::process::{ChildStderr, ChildStdout, Command, ExitStatus};

use process_wrap::std::{
    ChildWrapper, CommandWrap, CreationFlags, JobObject, JobObjectChild, JobObjectHandle,
    KillOnDrop,
};

/// `CREATE_NO_WINDOW`: the program gets a hidden console of its own, so that it can neither read
/// the keys nor change the mode of the console of POC.
const NO_WINDOW: u32 = 0x0800_0000;

/// Ends the processes of a [`Group`] from anywhere.
///
/// The system ends them too when the last handle is closed, also by the end of POC. So one that is
/// kept for longer than the group keeps them running.
pub(super) struct Handle(JobObjectHandle);

impl Handle {
    /// Ends every process at once, and does not wait for it. There is no way to ask.
    pub(super) fn ask_to_end(&self) {
        self.kill();
    }

    /// Ends every process at once, and does not wait for it.
    pub(super) fn kill(&self) {
        // The caller sees whether they have ended.
        let _ = self.0.terminate(1);
    }
}

/// The processes. They end when this and every [`Handle`] is dropped.
pub(super) struct Group {
    child: Box<dyn ChildWrapper>,
    job: JobObjectHandle,
}

impl Group {
    /// Starts `command` in a job of its own, which every process that it starts belongs to.
    ///
    /// # Errors
    /// Returns the error of the system, `NotFound` when there is no such program.
    pub(super) fn spawn(command: Command) -> io::Result<Self> {
        let mut command = CommandWrap::from(command);
        command.wrap(CreationFlags(NO_WINDOW)).wrap(KillOnDrop);
        // The last one, so that the result is a `JobObjectChild`.
        let child = command.wrap(JobObject).spawn()?;
        let job = (child.as_ref() as &dyn Any).downcast_ref::<JobObjectChild>();
        let job = job.ok_or_else(|| io::Error::other("no job object"))?;
        let job = job.job_handle().clone();
        Ok(Self { child, job })
    }

    pub(super) fn handle(&self) -> Handle {
        Handle(self.job.clone())
    }

    /// The process ID of the first process.
    pub(super) fn id(&self) -> u32 {
        self.child.id()
    }

    /// Takes stdout and stderr of the first process, if they are pipes.
    pub(super) fn take_output(&mut self) -> (Option<ChildStdout>, Option<ChildStderr>) {
        (self.child.stdout().take(), self.child.stderr().take())
    }

    /// Returns the exit status of the first process once it has ended, also when others still run.
    pub(super) fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        // `try_wait` of the job itself waits for all processes.
        self.child.inner_mut().try_wait()
    }

    /// Whether no process is left.
    pub(super) fn has_ended(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(Some(_)))
    }
}

/// The exit code of `status`.
pub(super) fn exit_code(status: ExitStatus) -> i32 {
    // There always is one on Windows.
    status.code().unwrap_or(1)
}
