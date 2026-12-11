//! `camerata-process-tree`: start a child process so that stopping it stops everything it
//! started (#867).
//!
//! `tokio::process::Command::kill_on_drop(true)` kills only the direct child. A command under
//! `sh -c`, rustc under cargo, the children of npm and pip and the tools the `claude` command
//! line starts all live on after their parent is killed, keep running and keep billing. This
//! crate is the one way production code starts a tokio child:
//!
//! - [`TreeCommand::spawn_tree`] (and [`TreeCommand::output_tree`], [`TreeCommand::status_tree`])
//!   start the child as the leader of a process group of its own (`process_group(0)`), so every
//!   process it starts is in that group unless it leaves on purpose (`setsid`, a daemon).
//! - [`TreeChild`] owns the child. Stopping it signals the whole group: dropping it (a dropped
//!   future, a timeout), [`TreeChild::kill`] and [`TreeChild::start_kill`] (a cancel) send
//!   SIGKILL, [`TreeChild::terminate`] sends SIGTERM first and SIGKILL after a grace period.
//! - When the child itself ends, whatever it left running in its group is killed too
//!   ([`TreeChild::wait`] and the other waits): a command's tree lives as long as the command.
//!   So a background process that still holds an output pipe cannot keep a wait open.
//! - [`stop_every_tree`] kills every live group at once, for the exits that skip destructors
//!   (`std::process::exit` after a stop signal). After it, a new start refuses.
//!
//! It fails closed: on a platform without process groups (anything but unix) a start refuses
//! with a sentence instead of starting a child whose tree could not be stopped.

use std::future::Future;
use std::io;
use std::process::{ExitStatus, Output, Stdio};
use std::time::{Duration, Instant};

use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command};

mod group;

pub use group::stop_every_tree;
use group::Group;

/// How often [`TreeChild::terminate`] looks whether the child has ended during its grace period.
const TERMINATE_POLL: Duration = Duration::from_millis(50);

/// Starting a tokio command as the leader of its own process group.
pub trait TreeCommand {
    /// Start the command in a process group of its own and return its owner. Sets
    /// `kill_on_drop(true)` too, so tokio reaps the leader after a drop.
    fn spawn_tree(&mut self) -> io::Result<TreeChild>;

    /// [`Self::spawn_tree`] with stdin closed and stdout and stderr captured, then
    /// [`TreeChild::wait_with_output`]: the tree counterpart of `Command::output`. The child
    /// starts when this is called, not when the future is first polled; dropping the future
    /// stops the whole tree. A command that needs another stdin uses [`Self::spawn_tree`].
    fn output_tree(&mut self) -> impl Future<Output = io::Result<Output>> + Send + 'static;

    /// [`Self::spawn_tree`] with the stdio as set, then [`TreeChild::wait`]: the tree counterpart
    /// of `Command::status`. The child starts when this is called.
    fn status_tree(&mut self) -> impl Future<Output = io::Result<ExitStatus>> + Send + 'static;
}

impl TreeCommand for Command {
    fn spawn_tree(&mut self) -> io::Result<TreeChild> {
        TreeChild::spawn(self)
    }

    fn output_tree(&mut self) -> impl Future<Output = io::Result<Output>> + Send + 'static {
        self.stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let started = self.spawn_tree();
        async move { started?.wait_with_output().await }
    }

    fn status_tree(&mut self) -> impl Future<Output = io::Result<ExitStatus>> + Send + 'static {
        let started = self.spawn_tree();
        async move { started?.wait().await }
    }
}

/// A started child that leads its own process group. Dropping it kills the group.
#[derive(Debug)]
pub struct TreeChild {
    child: Child,
    /// The group while it may still hold processes of this tree. `None` once the group has
    /// been killed after its leader ended (or by [`TreeChild::terminate`]), so a group id the
    /// system may hand out again is never signalled.
    group: Option<Group>,
}

impl TreeChild {
    #[cfg(unix)]
    fn spawn(cmd: &mut Command) -> io::Result<Self> {
        cmd.process_group(0).kill_on_drop(true);
        let child = cmd.spawn()?;
        let group = Group::register(&child)?;
        Ok(Self {
            child,
            group: Some(group),
        })
    }

    #[cfg(not(unix))]
    fn spawn(_cmd: &mut Command) -> io::Result<Self> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "this platform has no process groups, so a child's whole process tree could not be \
             stopped; Camerata starts child processes only on macOS and Linux",
        ))
    }

    /// The leader's process id (and so the group's id), until the leader has been reaped.
    pub fn id(&self) -> Option<u32> {
        self.child.id()
    }

    /// The child's stdin, if it was piped and not taken yet.
    pub fn take_stdin(&mut self) -> Option<ChildStdin> {
        self.child.stdin.take()
    }

    /// The child's stdout, if it was piped and not taken yet.
    pub fn take_stdout(&mut self) -> Option<ChildStdout> {
        self.child.stdout.take()
    }

    /// The child's stderr, if it was piped and not taken yet.
    pub fn take_stderr(&mut self) -> Option<ChildStderr> {
        self.child.stderr.take()
    }

    /// Wait for the child to end, then kill whatever it left running in its group.
    /// Cancel safe: dropping this future changes nothing.
    pub async fn wait(&mut self) -> io::Result<ExitStatus> {
        let status = self.child.wait().await?;
        self.end_group();
        Ok(status)
    }

    /// Whether the child has ended, without waiting. When it has, whatever it left running in
    /// its group is killed.
    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        let status = self.child.try_wait()?;
        if status.is_some() {
            self.end_group();
        }
        Ok(status)
    }

    /// Read stdout and stderr (those still piped and not taken) to their end while waiting for
    /// the child. The group is killed as soon as the child ends, so a process it left behind
    /// holding a pipe open cannot keep this waiting.
    pub async fn wait_with_output(mut self) -> io::Result<Output> {
        let stdout = self.child.stdout.take();
        let stderr = self.child.stderr.take();
        let (status, stdout, stderr) =
            tokio::try_join!(self.wait(), read_all(stdout), read_all(stderr))?;
        Ok(Output {
            status,
            stdout,
            stderr,
        })
    }

    /// Kill the whole group (SIGKILL) without waiting. Nothing to do once the group has ended.
    pub fn start_kill(&mut self) -> io::Result<()> {
        match &self.group {
            Some(group) => {
                let sent = group.signal_kill();
                if sent.is_err() {
                    // The group could not be signalled: at least the leader goes.
                    let _ = self.child.start_kill();
                }
                sent
            }
            None => Ok(()),
        }
    }

    /// Kill the whole group and wait for the leader to be reaped.
    pub async fn kill(&mut self) -> io::Result<()> {
        self.start_kill()?;
        self.wait().await.map(|_| ())
    }

    /// Stop politely: SIGTERM to the whole group, then, if the leader has not ended within
    /// `grace`, SIGKILL to the group. Blocks the calling thread for at most `grace` (for a
    /// `Drop`, where nothing can be awaited). The group is gone when this returns.
    pub fn terminate(&mut self, grace: Duration) {
        if let Some(group) = &self.group {
            let _ = group.signal_term();
        }
        let deadline = Instant::now() + grace;
        while Instant::now() < deadline {
            match self.try_wait() {
                Ok(Some(_)) => return,
                Ok(None) => std::thread::sleep(TERMINATE_POLL),
                Err(_) => break,
            }
        }
        self.end_group();
    }

    /// Kill what is left of the group and forget it.
    fn end_group(&mut self) {
        if let Some(group) = self.group.take() {
            group.end();
        }
    }
}

impl Drop for TreeChild {
    /// A dropped owner (a dropped future, a timeout) kills the whole group; tokio's
    /// `kill_on_drop` then reaps the leader.
    fn drop(&mut self) {
        self.end_group();
    }
}

/// Read a piped stream to its end; an absent one is empty.
async fn read_all<R: AsyncRead + Unpin>(stream: Option<R>) -> io::Result<Vec<u8>> {
    let mut buf = Vec::new();
    if let Some(mut stream) = stream {
        stream.read_to_end(&mut buf).await?;
    }
    Ok(buf)
}
