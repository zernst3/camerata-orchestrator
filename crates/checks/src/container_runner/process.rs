//! The process seam: the one place the container command line is started.
//!
//! [`ContainerCli`] is what the runner talks to. [`SystemContainerCli`] starts the real command
//! line; tests hand in a fake, so the runner's phases, timeout kill and redaction are tested with
//! no container. The real one:
//! - starts the command with ONLY the environment it is given (`env_clear` first), so nothing of
//!   the host's environment reaches the command line, let alone the container;
//! - closes stdin and sets `kill_on_drop`, so when the runner's timeout drops the wait, the
//!   command line is killed;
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
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;

use super::command::cli_env;
use super::policy::{
    container_tool_ready, ContainerToolProbe, ContainerToolReadiness, ProbeAnswer,
};
use super::settings::ContainerRunnerSettings;
use crate::version_probe::{run_version_probe, VersionProbeError, VERSION_PROBE_DEADLINE};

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

/// The container command line, as the runner sees it.
#[async_trait]
pub trait ContainerCli: Send + Sync {
    /// Start the command line and wait for it. Dropping the future must stop it.
    async fn run(&self, inv: &CliInvocation) -> std::io::Result<CliOutput>;

    /// Remove the container named `container_name` (stopping it first), with the program and
    /// environment of `inv`. Returns why it could not, when it could not.
    async fn remove(&self, inv: &CliInvocation, container_name: &str) -> Result<(), String>;
}

/// The real container command line.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemContainerCli;

/// The command for `program` with only `env`, stdin closed and killed when dropped.
fn bare_command(program: &str, env: &[(OsString, OsString)]) -> Command {
    let mut cmd = Command::new(program);
    cmd.env_clear()
        .envs(env.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::null())
        .kill_on_drop(true);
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
        let mut child = cmd.spawn()?;
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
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
}

/// How long to wait before asking a second time to remove a container the engine said it does
/// not have.
pub const REMOVE_RETRY_DELAY: Duration = Duration::from_secs(2);

/// One `<command> rm -f <name>`, under [`REMOVE_DEADLINE`]. `Ok(true)` when removed, `Ok(false)`
/// when the engine has no such container.
async fn remove_once(inv: &CliInvocation, container_name: &str) -> Result<bool, String> {
    let mut cmd = bare_command(&inv.program, &inv.env);
    cmd.args(["rm", "-f", container_name])
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    match tokio::time::timeout(REMOVE_DEADLINE, cmd.output()).await {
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

/// Ask the container command whether it is installed (`--version`) and whether its engine runs
/// (`info`), each under [`VERSION_PROBE_DEADLINE`], with only the command line's environment, and
/// turn the answers into the Readiness row. Starts no container and calls no model.
pub async fn probe_container_tool(settings: &ContainerRunnerSettings) -> ContainerToolReadiness {
    let program = settings.container_command.trim();
    if let Some(reason) = settings.command_problem() {
        return ContainerToolReadiness::Blocked { reason };
    }
    let env = cli_env(std::env::vars_os());
    let version = answer_from(
        run_version_probe(bare_command(program, &env), program, VERSION_PROBE_DEADLINE).await,
    );
    let engine = match &version {
        ProbeAnswer::Exited { success: true, .. } => {
            let mut cmd = bare_command(program, &env);
            cmd.arg("info");
            let answer = match tokio::time::timeout(VERSION_PROBE_DEADLINE, cmd.output()).await {
                Ok(Ok(out)) => Ok(out),
                Ok(Err(error)) => Err(VersionProbeError::CouldNotStart {
                    tool: program.to_string(),
                    error,
                }),
                Err(_) => Err(VersionProbeError::NoAnswer {
                    tool: program.to_string(),
                    deadline: VERSION_PROBE_DEADLINE,
                }),
            };
            Some(answer_from(answer))
        }
        _ => None,
    };
    container_tool_ready(program, &ContainerToolProbe { version, engine })
}

#[cfg(test)]
#[path = "process_tests.rs"]
mod tests;
