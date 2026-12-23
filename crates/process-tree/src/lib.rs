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
//! - [`TreeChild`] owns the child. Every stop signals the whole group: dropping it (a dropped
//!   future, a timeout), [`TreeChild::kill`] and [`TreeChild::start_kill`] (a cancel) send the
//!   group SIGTERM (and SIGCONT) and the child itself SIGKILL, then give the rest of the group
//!   up to [`STOP_GRACE`] before SIGKILL. [`TreeChild::terminate`] gives the child itself the
//!   grace too. The grace is what lets a process inside the group stop trees of its own: the
//!   gateway, in the lead agent's group, stops its delegates' trees on SIGTERM
//!   ([`serve_until_stopped`]).
//! - When the child itself ends, whatever it left running in its group gets the same stop
//!   ([`TreeChild::wait`] and the other waits): a command's tree lives as long as the command.
//!   So a background process that still holds an output pipe cannot keep a wait open.
//! - [`stop_every_tree`] stops every live group at once, for the exits that skip destructors
//!   (`std::process::exit` after a stop signal). After it, a new start refuses.
//! - A child in a group of its own is in the background of a terminal: a read of `/dev/tty`
//!   stops it silently (SIGTTIN). So every start turns off the two prompts children commonly
//!   make there: git's credential prompt (`GIT_TERMINAL_PROMPT=0`) and ssh's password and host
//!   key prompts (`SSH_ASKPASS_REQUIRE=force`, with an askpass that answers nothing). Each
//!   then fails with a sentence instead of waiting for an answer no one can give.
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
mod nested;

pub use group::stop_every_tree;
use group::Group;
pub use nested::serve_until_stopped;

/// How long a stop gives the rest of a group, after SIGTERM, before SIGKILL.
pub const STOP_GRACE: Duration = Duration::from_secs(2);

/// The grace of a process that is itself inside another process's tree (the gateway, in the
/// lead agent's group) when it stops its own trees: shorter than [`STOP_GRACE`], so it is done
/// before the outer stop's SIGKILL reaches it.
pub const NESTED_STOP_GRACE: Duration = Duration::from_secs(1);

/// How often [`TreeChild::terminate`] looks whether the child has ended during its grace period.
const TERMINATE_POLL: Duration = Duration::from_millis(50);

/// The askpass program a child's ssh gets: it answers nothing and fails, so ssh fails with a
/// sentence (`Host key verification failed.`, `Permission denied`) instead of reading the
/// terminal. Present on macOS and Linux.
const NO_ASKPASS: &str = "/usr/bin/false";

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

/// A started child that leads its own process group. Dropping it stops the group.
#[derive(Debug)]
pub struct TreeChild {
    child: Child,
    /// The end of the grace of a stop already started ([`TreeChild::start_kill`]), so the wait
    /// that follows keeps the same bound.
    stop_by: Option<Instant>,
    /// The group while it may still hold processes of this tree. `None` once the group has
    /// been killed after its leader ended (or by [`TreeChild::terminate`]), so a group id the
    /// system may hand out again is never signalled.
    group: Option<Group>,
}

impl TreeChild {
    #[cfg(unix)]
    fn spawn(cmd: &mut Command) -> io::Result<Self> {
        no_terminal_prompts(cmd);
        cmd.process_group(0).kill_on_drop(true);
        let child = cmd.spawn()?;
        let group = Group::register(&child)?;
        Ok(Self {
            child,
            stop_by: None,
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

    /// Wait for the child to end, then stop whatever it left running in its group (SIGTERM, up
    /// to [`STOP_GRACE`] to end, then SIGKILL). Cancel safe: dropping this future during the
    /// grace leaves the stop to finish on its own.
    pub async fn wait(&mut self) -> io::Result<ExitStatus> {
        let status = self.child.wait().await?;
        if let Some(group) = self.group.take() {
            if let Some(done) = group.drain(self.grace_end()) {
                let _ = done.await;
            }
        }
        Ok(status)
    }

    /// Whether the child has ended, without waiting. When it has, whatever it left running in
    /// its group is stopped (in the background: this never blocks).
    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        let status = self.child.try_wait()?;
        if status.is_some() {
            if let Some(group) = self.group.take() {
                let _ = group.drain(self.grace_end());
            }
        }
        Ok(status)
    }

    /// The end of the grace: that of a stop already started, else [`STOP_GRACE`] from now.
    fn grace_end(&mut self) -> Instant {
        self.stop_by
            .take()
            .unwrap_or_else(|| Instant::now() + STOP_GRACE)
    }

    /// Read stdout and stderr (those still piped and not taken) to their end while waiting for
    /// the child. The group is stopped as soon as the child ends, so a process it left behind
    /// holding a pipe open cannot keep this waiting past the grace.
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

    /// Start a stop without waiting: SIGTERM (and SIGCONT) to the whole group and SIGKILL to the
    /// child itself, which ends it even when it has left its group. The rest of the group gets
    /// up to [`STOP_GRACE`] from now, counted by the wait that follows (or by the drop). Nothing
    /// to do once the group has ended. Returns the group signal's result.
    pub fn start_kill(&mut self) -> io::Result<()> {
        let Some(group) = &self.group else {
            return Ok(());
        };
        let sent = group.stop();
        let _ = self.child.start_kill();
        if self.stop_by.is_none() {
            self.stop_by = Some(Instant::now() + STOP_GRACE);
        }
        sent
    }

    /// [`Self::start_kill`], then wait for the child to be reaped and for the rest of the group
    /// to end (at most [`STOP_GRACE`]).
    pub async fn kill(&mut self) -> io::Result<()> {
        self.start_kill()?;
        self.wait().await.map(|_| ())
    }

    /// Stop politely: SIGTERM (and SIGCONT) to the whole group, the child itself included, and
    /// up to `grace` for it to end; then SIGKILL to the group and to the child. When the child
    /// ends within the grace, the rest of the group gets what is left of it. Blocks the calling
    /// thread for at most `grace` (for a `Drop`, where nothing can be awaited). The group is
    /// gone when this returns.
    pub fn terminate(&mut self, grace: Duration) {
        let deadline = Instant::now() + grace;
        if let Some(group) = &self.group {
            let _ = group.stop();
        }
        let mut ended = false;
        while Instant::now() < deadline {
            match self.child.try_wait() {
                Ok(Some(_)) => {
                    ended = true;
                    break;
                }
                Ok(None) => std::thread::sleep(TERMINATE_POLL),
                Err(_) => break,
            }
        }
        let group = self.group.take();
        if ended {
            if let Some(group) = group {
                group.drain_blocking(deadline);
            }
            return;
        }
        if let Some(group) = group {
            let _ = group.kill();
            group.forget();
        }
        let _ = self.child.start_kill();
    }
}

impl Drop for TreeChild {
    /// A dropped owner (a dropped future, a timeout) stops the whole group: SIGTERM to the group
    /// and SIGKILL to the child, then a background thread gives the rest of the group up to
    /// [`STOP_GRACE`] before SIGKILL. tokio's `kill_on_drop` reaps the child.
    fn drop(&mut self) {
        if let Some(group) = self.group.take() {
            let _ = group.stop();
            let _ = self.child.start_kill();
            let _ = group.drain(self.grace_end());
        }
    }
}

/// Turn off the terminal prompts a child in a background group would stop on (see the crate
/// docs), unless the caller set the variable on the command itself. A user's own askpass
/// program (`SSH_ASKPASS` in this process's environment) is kept: it needs no terminal.
fn no_terminal_prompts(cmd: &mut Command) {
    let set: Vec<std::ffi::OsString> = cmd
        .as_std()
        .get_envs()
        .map(|(name, _)| name.to_os_string())
        .collect();
    let on_command = |name: &str| set.iter().any(|k| k == name);
    if !on_command("GIT_TERMINAL_PROMPT") {
        cmd.env("GIT_TERMINAL_PROMPT", "0");
    }
    if !on_command("SSH_ASKPASS_REQUIRE") {
        cmd.env("SSH_ASKPASS_REQUIRE", "force");
    }
    if !on_command("SSH_ASKPASS") && std::env::var_os("SSH_ASKPASS").is_none() {
        cmd.env("SSH_ASKPASS", NO_ASKPASS);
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
