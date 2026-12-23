//! The process seam: the one place the container command line is started.
//!
//! [`ContainerCli`] is what the runner talks to. [`SystemContainerCli`] starts the real command
//! line; tests hand in a fake, so the runner's phases, timeout kill and redaction are tested with
//! no container. The real one:
//! - starts the command with ONLY the environment it is given (`env_clear` first), so nothing of
//!   the host's environment reaches the command line, let alone the container;
//! - closes stdin and starts the command line through the process tree (#867), so when the
//!   runner's timeout drops the wait, the command line and everything it started are killed;
//! - keeps only the tail of each stream ([`TailBuffer`]) while still draining it, so a test that
//!   floods its output cannot fill memory or stall on a full pipe.
//!
//! - pushes the output to the invocation's [`LiveTail`] as it arrives, so a phase the runner
//!   stops early still leaves its tail for the operator.
//!
//! Killing the command line does not stop a container an engine is running on its behalf, so a
//! phase that ends early also calls [`ContainerCli::remove`] (`<command> rm -f <name>`): see
//! `container_runner/stop.rs`.

use std::ffi::OsString;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use camerata_process_tree::TreeCommand;
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;

use super::command::cli_env;
use super::policy::{
    container_tool_ready, engine_answer, ContainerToolProbe, ContainerToolReadiness, ProbeAnswer,
};
use super::settings::ContainerRunnerSettings;
use crate::version_probe::{VersionProbeError, VERSION_PROBE_DEADLINE};

/// How long removing a stopped container may take before it is given up on.
pub const REMOVE_DEADLINE: Duration = Duration::from_secs(30);

/// One start of the container command line.
#[derive(Debug, Clone)]
pub struct CliInvocation {
    /// The container command (`docker`, `podman`, `nerdctl` or a path).
    pub program: String,
    /// Its arguments (`run ...`).
    pub args: Vec<String>,
    /// The ONLY environment it starts with.
    pub env: Vec<(OsString, OsString)>,
    /// How many bytes of output to keep (the tail).
    pub output_cap: usize,
    /// The output as it arrives, so a phase stopped before it ends (its timeout, the copy size
    /// cap) still leaves its tail for the operator.
    pub live: LiveTail,
}

/// The tail of a running command's output, shared between the seam that reads the output and the
/// runner that may stop the command. Cloning shares the same buffer.
#[derive(Debug, Clone)]
pub struct LiveTail(Arc<Mutex<TailBuffer>>);

impl LiveTail {
    /// An empty tail that keeps the last `cap` bytes.
    pub fn new(cap: usize) -> Self {
        Self(Arc::new(Mutex::new(TailBuffer::new(cap))))
    }

    /// Append `bytes` as they arrive.
    pub fn push(&self, bytes: &[u8]) {
        // A poisoned lock means a reader panicked mid-push; the bytes are still usable.
        let mut buf = self.0.lock().unwrap_or_else(|p| p.into_inner());
        buf.push(bytes);
    }

    /// What has arrived so far (the tail within the cap), as text.
    pub fn text(&self) -> String {
        let buf = self.0.lock().unwrap_or_else(|p| p.into_inner());
        buf.text()
    }
}

/// What one start of the command line returned.
#[derive(Debug, Clone)]
pub struct CliOutput {
    /// The exit code; `None` when it was ended by a signal.
    pub exit_code: Option<i32>,
    /// stdout then stderr, the tail kept within the cap.
    pub output: String,
    /// Whether earlier output was cut to keep within the cap.
    pub truncated: bool,
}

/// A removal that is already running: [`ContainerCli::start_remove`] started its command line, and
/// [`PendingRemoval::wait`] collects how it ended.
pub trait PendingRemoval: Send {
    /// Wait (blocking) for the removal to end. `Err` says why the container may still be there.
    fn wait(self: Box<Self>) -> Result<(), String>;
}

/// The container command line, as the runner sees it.
#[async_trait]
pub trait ContainerCli: Send + Sync {
    /// Start the command line and wait for it. Dropping the future must stop it.
    async fn run(&self, inv: &CliInvocation) -> std::io::Result<CliOutput>;

    /// Remove the container named `container_name` (stopping it first), with the program and
    /// environment of `inv`. Returns why it could not, when it could not.
    async fn remove(&self, inv: &CliInvocation, container_name: &str) -> Result<(), String>;

    /// Start removing the container named `container_name` NOW and return without waiting: the
    /// `rm -f` command line is started before this returns, so it is already running when the
    /// caller's thread or the whole app goes away (a started child process outlives its
    /// parent). Used from `Drop`, where nothing can be awaited. Never blocks and never panics.
    fn start_remove(&self, inv: &CliInvocation, container_name: &str) -> Box<dyn PendingRemoval>;

    /// Run `<program> <args>` with only `env` for a short answer (the readiness probes), under
    /// [`VERSION_PROBE_DEADLINE`], and say how it ended.
    async fn probe(
        &self,
        program: &str,
        args: &[&str],
        env: &[(OsString, OsString)],
    ) -> ProbeAnswer;
}

/// The real container command line.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemContainerCli;

/// The command for `program` with only `env` and stdin closed. Its callers start it through the
/// process tree, so a dropped wait kills it and everything it started.
fn bare_command(program: &str, env: &[(OsString, OsString)]) -> Command {
    let mut cmd = Command::new(program);
    cmd.env_clear()
        .envs(env.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::null());
    cmd
}

/// Read `stream` to its end, keeping its last `cap` bytes, and pushing each chunk to `live` as
/// it arrives.
async fn read_tail<R: AsyncRead + Unpin>(
    stream: Option<R>,
    cap: usize,
    live: &LiveTail,
) -> (String, bool) {
    let mut buf = TailBuffer::new(cap);
    if let Some(mut stream) = stream {
        let mut chunk = [0u8; 8192];
        loop {
            match stream.read(&mut chunk).await {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    buf.push(&chunk[..n]);
                    live.push(&chunk[..n]);
                }
            }
        }
    }
    let truncated = buf.truncated();
    (buf.into_text(), truncated)
}

#[async_trait]
impl ContainerCli for SystemContainerCli {
    async fn run(&self, inv: &CliInvocation) -> std::io::Result<CliOutput> {
        let mut cmd = bare_command(&inv.program, &inv.env);
        cmd.args(&inv.args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = cmd.spawn_tree()?;
        let stdout = child.take_stdout();
        let stderr = child.take_stderr();
        let ((out, out_cut), (err, err_cut), status) = tokio::join!(
            read_tail(stdout, inv.output_cap, &inv.live),
            read_tail(stderr, inv.output_cap, &inv.live),
            child.wait()
        );
        let status = status?;
        let (output, truncated) = combine(out, out_cut, err, err_cut, inv.output_cap);
        Ok(CliOutput {
            exit_code: status.code(),
            output,
            truncated,
        })
    }

    async fn remove(&self, inv: &CliInvocation, container_name: &str) -> Result<(), String> {
        remove_with_retry(inv, container_name, REMOVE_RETRY_DELAY).await
    }

    fn start_remove(&self, inv: &CliInvocation, container_name: &str) -> Box<dyn PendingRemoval> {
        match spawn_remove(inv, container_name) {
            Ok(child) => Box::new(SystemRemoval {
                child,
                inv: inv.clone(),
                name: container_name.to_string(),
            }),
            Err(why) => Box::new(FailedRemoval(why)),
        }
    }

    async fn probe(
        &self,
        program: &str,
        args: &[&str],
        env: &[(OsString, OsString)],
    ) -> ProbeAnswer {
        let mut cmd = bare_command(program, env);
        cmd.args(args);
        // On the deadline the `output_tree()` future is dropped, which kills the child's group.
        answer_from(
            match tokio::time::timeout(VERSION_PROBE_DEADLINE, cmd.output_tree()).await {
                Ok(Ok(out)) => Ok(out),
                Ok(Err(error)) => Err(VersionProbeError::CouldNotStart {
                    tool: program.to_string(),
                    error,
                }),
                Err(_) => Err(VersionProbeError::NoAnswer {
                    tool: program.to_string(),
                    deadline: VERSION_PROBE_DEADLINE,
                }),
            },
        )
    }
}

/// Start `<command> rm -f <name>` as a plain child process, now, and do not wait for it. The
/// child is not killed when the handle is dropped (`std::process::Child` never is), so it runs on
/// when the app exits.
fn spawn_remove(inv: &CliInvocation, container_name: &str) -> Result<std::process::Child, String> {
    std::process::Command::new(&inv.program)
        .env_clear()
        .envs(inv.env.iter().map(|(k, v)| (k, v)))
        .args(["rm", "-f", container_name])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("the removal could not be started: {e}"))
}

/// A removal [`spawn_remove`] started.
struct SystemRemoval {
    child: std::process::Child,
    inv: CliInvocation,
    name: String,
}

impl PendingRemoval for SystemRemoval {
    fn wait(self: Box<Self>) -> Result<(), String> {
        let Self {
            child, inv, name, ..
        } = *self;
        if finish_remove(child)? {
            return Ok(());
        }
        // Not there yet: the killed command line's create request may still have been in flight
        // (see `remove_with_retry`). Ask once more.
        std::thread::sleep(REMOVE_RETRY_DELAY);
        let again = spawn_remove(&inv, &name)?;
        finish_remove(again).map(|_| ())
    }
}

/// A removal that could not even start.
struct FailedRemoval(String);

impl PendingRemoval for FailedRemoval {
    fn wait(self: Box<Self>) -> Result<(), String> {
        Err(self.0)
    }
}

/// Wait for a started `rm -f` under [`REMOVE_DEADLINE`]; killed past it. `Ok(true)` removed,
/// `Ok(false)` the engine has no such container.
fn finish_remove(mut child: std::process::Child) -> Result<bool, String> {
    let deadline = std::time::Instant::now() + REMOVE_DEADLINE;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if std::time::Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!(
                    "it did not answer within {} s",
                    REMOVE_DEADLINE.as_secs()
                ));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(e) => return Err(e.to_string()),
        }
    };
    if status.success() {
        return Ok(true);
    }
    let mut stderr = String::new();
    if let Some(mut pipe) = child.stderr.take() {
        let _ = std::io::Read::read_to_string(&mut pipe, &mut stderr);
    }
    let stderr = stderr.trim().to_string();
    if names_no_such_container(&stderr) {
        Ok(false)
    } else {
        Err(stderr)
    }
}

/// How long to wait before asking a second time to remove a container the engine said it does
/// not have.
pub const REMOVE_RETRY_DELAY: Duration = Duration::from_secs(2);

/// One `<command> rm -f <name>`, under [`REMOVE_DEADLINE`]. `Ok(true)` when removed, `Ok(false)`
/// when the engine has no such container.
async fn remove_once(inv: &CliInvocation, container_name: &str) -> Result<bool, String> {
    let mut cmd = bare_command(&inv.program, &inv.env);
    // stdout is captured and dropped (output_tree captures both streams).
    cmd.args(["rm", "-f", container_name]);
    match tokio::time::timeout(REMOVE_DEADLINE, cmd.output_tree()).await {
        Ok(Ok(out)) if out.status.success() => Ok(true),
        Ok(Ok(out)) => {
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            if names_no_such_container(&stderr) {
                Ok(false)
            } else {
                Err(stderr)
            }
        }
        Ok(Err(e)) => Err(e.to_string()),
        Err(_) => Err(format!(
            "it did not answer within {} s",
            REMOVE_DEADLINE.as_secs()
        )),
    }
}

/// Remove `container_name`. When the engine says it has no such container, the command line may
/// have been killed while its create request was still in flight, and the engine may create the
/// container a moment later (never started, so `--rm` would not clean it up). So it asks once
/// more after `retry_after`; no such container both times counts as removed.
pub async fn remove_with_retry(
    inv: &CliInvocation,
    container_name: &str,
    retry_after: Duration,
) -> Result<(), String> {
    if remove_once(inv, container_name).await? {
        return Ok(());
    }
    tokio::time::sleep(retry_after).await;
    remove_once(inv, container_name).await.map(|_| ())
}

/// Whether `rm -f`'s error says the container does not exist (Docker and nerdctl: "No such
/// container"; Podman: "no container with name or ID ... found").
pub fn names_no_such_container(stderr: &str) -> bool {
    let lower = stderr.to_ascii_lowercase();
    lower.contains("no such container") || lower.contains("no container with name or id")
}

/// The last `cap` bytes written to it, and whether anything earlier was dropped.
#[derive(Debug)]
pub struct TailBuffer {
    cap: usize,
    bytes: std::collections::VecDeque<u8>,
    truncated: bool,
}

impl TailBuffer {
    pub fn new(cap: usize) -> Self {
        Self {
            cap,
            bytes: std::collections::VecDeque::new(),
            truncated: false,
        }
    }

    /// Append `bytes`, dropping the oldest past the cap.
    pub fn push(&mut self, bytes: &[u8]) {
        let keep = &bytes[bytes.len().saturating_sub(self.cap)..];
        if keep.len() < bytes.len() {
            self.truncated = true;
        }
        self.bytes.extend(keep);
        let over = self.bytes.len().saturating_sub(self.cap);
        if over > 0 {
            self.truncated = true;
            self.bytes.drain(..over);
        }
    }

    pub fn truncated(&self) -> bool {
        self.truncated
    }

    /// The kept bytes as text. A character cut at the front by the cap is dropped, and any other
    /// invalid byte is replaced, so the text is always valid.
    pub fn into_text(self) -> String {
        self.text()
    }

    /// [`TailBuffer::into_text`] without giving the buffer up.
    pub fn text(&self) -> String {
        let bytes: Vec<u8> = self.bytes.iter().copied().collect();
        // Skip continuation bytes left at the front by the cut (at most three).
        let start = if self.truncated {
            bytes
                .iter()
                .take(3)
                .take_while(|b| (**b & 0b1100_0000) == 0b1000_0000)
                .count()
        } else {
            0
        };
        String::from_utf8_lossy(&bytes[start..]).into_owned()
    }
}

/// stdout, then stderr, held to `cap` bytes (the tail kept, on a character boundary).
pub fn combine(
    out: String,
    out_cut: bool,
    err: String,
    err_cut: bool,
    cap: usize,
) -> (String, bool) {
    let mut text = match (out.is_empty(), err.is_empty()) {
        (true, _) => err,
        (_, true) => out,
        _ => format!("{out}\n{err}"),
    };
    let mut truncated = out_cut || err_cut;
    if text.len() > cap {
        truncated = true;
        let mut cut = text.len() - cap;
        while !text.is_char_boundary(cut) {
            cut += 1;
        }
        text = text.split_off(cut);
    }
    (text, truncated)
}

/// The answer of one probe as [`ProbeAnswer`].
fn answer_from(result: Result<std::process::Output, VersionProbeError>) -> ProbeAnswer {
    match result {
        Ok(out) => ProbeAnswer::Exited {
            success: out.status.success(),
            output: format!(
                "{}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            ),
        },
        Err(VersionProbeError::CouldNotStart { .. }) => ProbeAnswer::CouldNotStart,
        Err(VersionProbeError::NoAnswer { deadline, .. }) => {
            ProbeAnswer::NoAnswer { after: deadline }
        }
    }
}

/// The questions only a container engine answers with a version, tried in order: Docker and
/// nerdctl answer the first, Podman the second. A program that is not an engine (`echo`, `true`,
/// a wrapper that drops the answer) gives neither a version, so it is refused before any check
/// ([`policy::engine_answer`]).
pub const ENGINE_PROBES: &[&[&str]] = &[
    &["info", "--format", "{{.ServerVersion}}"],
    &["version", "--format", "{{.Server.Version}}"],
];

/// Ask `program` the [`ENGINE_PROBES`] and return the first answer that holds a version, or else
/// the first answer given (so a stopped engine reads as stopped).
pub async fn ask_engine(
    cli: &dyn ContainerCli,
    program: &str,
    env: &[(OsString, OsString)],
) -> ProbeAnswer {
    let mut first: Option<ProbeAnswer> = None;
    for args in ENGINE_PROBES {
        let answer = cli.probe(program, args, env).await;
        if engine_answer(program, &answer).is_ok() {
            return answer;
        }
        first.get_or_insert(answer);
    }
    first.unwrap_or(ProbeAnswer::CouldNotStart)
}

/// Ask the container command whether it is installed (`--version`) and whether an engine stands
/// behind it (its server version), each under [`VERSION_PROBE_DEADLINE`], with only the command
/// line's environment, and turn the answers into the Readiness row. Starts no container and
/// calls no model.
pub async fn probe_container_tool(settings: &ContainerRunnerSettings) -> ContainerToolReadiness {
    probe_container_tool_with(&SystemContainerCli, settings).await
}

/// [`probe_container_tool`] over the given command line (a fake, in tests).
pub async fn probe_container_tool_with(
    cli: &dyn ContainerCli,
    settings: &ContainerRunnerSettings,
) -> ContainerToolReadiness {
    let program = settings.container_command.trim();
    if let Some(reason) = settings.command_problem() {
        return ContainerToolReadiness::Blocked { reason };
    }
    let env = cli_env(std::env::vars_os());
    let version = cli.probe(program, &["--version"], &env).await;
    let engine = match &version {
        ProbeAnswer::Exited { success: true, .. } => Some(ask_engine(cli, program, &env).await),
        _ => None,
    };
    container_tool_ready(program, &ContainerToolProbe { version, engine })
}

#[cfg(test)]
#[path = "process_tests.rs"]
mod tests;
