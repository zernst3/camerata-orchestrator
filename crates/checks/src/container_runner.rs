//! The container check runner (#671): client install, build and tests run in a container.
//!
//! [`ContainerCheckRunner`] is a second [`CheckRunner`] beside the host runners. Where the
//! manifest runner runs `sh -c` in the worktree with the inherited environment, this one:
//!
//! 1. copies the worktree to a temporary folder ([`copy`]); the container never sees the
//!    worktree itself, and the copy is removed when the check ends;
//! 2. runs each phase of the [`ContainerJob`] (install, build, tests) in its own container on
//!    that copy, with the `run` arguments from [`command::run_args`]: no host environment ever,
//!    network only for install, memory and CPU caps from [`settings`];
//! 3. stops a phase at its timeout: the command line is killed and the container removed by
//!    name, and the run fails closed ("Could not run: timed out after N minutes.");
//! 4. keeps the tail of each phase's output within the cap and returns it through the redaction
//!    checkpoint (`camerata_secrets::model_input::redact_for_model`), because the diagnostics go
//!    into the bounce prompt.
//!
//! Every way the check cannot run (unusable settings, no container command, the engine not
//! running, the copy not visible in the container, a timeout) is an `Err` with a plain sentence,
//! never a clean outcome. A phase that runs and fails is a violation under that phase's rule
//! ([`Phase::rule`]) with its output as diagnostics; install and build failures stop the phases
//! after them.
//!
//! Which runner a run gets is [`policy::select_check_runner`] (a client run never gets the host
//! runner); whether the container tool is ready is [`policy::container_tool_ready`], probed by
//! [`process::probe_container_tool`] before any model call. Choosing this runner through the run
//! policy is #659's.

pub mod command;
pub mod copy;
pub mod policy;
pub mod process;
pub mod settings;

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use anyhow::bail;
use async_trait::async_trait;
use camerata_core::{CheckOutcome, CheckRunner, Role};
use camerata_secrets::model_input::redact_for_model;

pub use command::{
    cli_env, forbidden_arg, run_args, Phase, RunSpec, CLI_ENV_ALLOWLIST, COPY_MARKER,
    COPY_NOT_VISIBLE_EXIT, COPY_NOT_VISIBLE_LINE,
};
pub use policy::{
    container_tool_ready, select_check_runner, CheckRunnerKind, ContainerToolReadiness, Engagement,
    RunnerRefusal, HOST_REFUSED, INSTALL_SENTENCE,
};
pub use process::{
    probe_container_tool, CliInvocation, CliOutput, ContainerCli, SystemContainerCli,
};
pub use settings::{ContainerRunnerSettings, DEFAULT_OUTPUT_CAP_BYTES};

/// The exit code Docker and Podman use when the engine itself could not start the container (no
/// engine, image not found under `--pull never`, a bad option). See [`is_engine_error`].
const ENGINE_ERROR_EXIT: i32 = 125;

/// The exit code of a container killed by SIGKILL, which is what reaching the memory cap does.
const KILLED_EXIT: i32 = 137;

/// What a container check runs. The commands are shell commands run in the image's `sh`, in the
/// copy of the worktree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContainerJob {
    /// The image every phase runs in (pulled, if missing, only by the install phase).
    pub image: String,
    /// Install the dependencies (network on). `None`: no install phase.
    pub install: Option<String>,
    /// Build (no network). `None`: no build phase.
    pub build: Option<String>,
    /// Run the tests (no network).
    pub test: String,
}

impl ContainerJob {
    /// The phases this job runs, in order, with their commands.
    fn phases(&self) -> Vec<(Phase, &str)> {
        let mut phases = Vec::new();
        if let Some(install) = &self.install {
            phases.push((Phase::Install, install.as_str()));
        }
        if let Some(build) = &self.build {
            phases.push((Phase::Build, build.as_str()));
        }
        phases.push((Phase::Test, self.test.as_str()));
        phases
    }
}

/// The Layer-2 runner that checks client code in a container.
pub struct ContainerCheckRunner {
    settings: ContainerRunnerSettings,
    job: ContainerJob,
    cli: Arc<dyn ContainerCli>,
}

impl ContainerCheckRunner {
    /// A runner over the real container command line.
    pub fn new(settings: ContainerRunnerSettings, job: ContainerJob) -> Self {
        Self::with_cli(settings, job, Arc::new(SystemContainerCli))
    }

    /// A runner over the given command line (a fake, in tests).
    pub fn with_cli(
        settings: ContainerRunnerSettings,
        job: ContainerJob,
        cli: Arc<dyn ContainerCli>,
    ) -> Self {
        Self { settings, job, cli }
    }

    /// The job this runner checks.
    pub fn job(&self) -> &ContainerJob {
        &self.job
    }

    /// Run one phase. `Ok(None)` when it passed, `Ok(Some(diagnostics))` when it ran and failed,
    /// `Err` when it could not run.
    async fn run_phase(
        &self,
        phase: Phase,
        command: &str,
        copy_dir: &Path,
        pull_image: bool,
    ) -> anyhow::Result<Option<String>> {
        let program = self.settings.container_command.trim();
        let name = container_name(phase);
        let args = run_args(
            &RunSpec {
                phase,
                image: &self.job.image,
                command,
                copy_dir,
                container_name: &name,
                pull_image,
            },
            &self.settings,
        )
        .map_err(anyhow::Error::msg)?;
        if let Some(bad) = forbidden_arg(&args) {
            bail!(
                "Could not run: the container options held `{bad}`, which could carry host data \
                 into the container."
            );
        }
        let inv = CliInvocation {
            program: program.to_string(),
            args,
            env: cli_env(std::env::vars_os()),
            output_cap: self.settings.output_cap_bytes,
        };
        let timeout = phase.timeout(&self.settings);
        let out = match tokio::time::timeout(timeout, self.cli.run(&inv)).await {
            Err(_elapsed) => {
                // The wait was dropped, which kills the command line; the container may still be
                // running under the engine, so remove it by name.
                let after = match self.cli.remove(&inv, &name).await {
                    Ok(()) => format!(
                        "The {} step was stopped and its container removed.",
                        phase.label()
                    ),
                    Err(why) => format!(
                        "The {} step was stopped, but its container could not be removed ({}): \
                         remove it with `{program} rm -f {name}`.",
                        phase.label(),
                        redact_for_model(&why)
                    ),
                };
                bail!(
                    "Could not run: timed out after {}. {after}",
                    show_timeout(timeout)
                );
            }
            Ok(Err(e)) => bail!(
                "Could not run: the container command `{program}` could not be started ({e}). \
                 {INSTALL_SENTENCE}"
            ),
            Ok(Ok(out)) => out,
        };
        let redacted = redact_for_model(&out.output);
        let text = redacted.trim();
        match out.exit_code {
            Some(0) => Ok(None),
            None => bail!(
                "Could not run: the container command was stopped by a signal during the {} step.",
                phase.label()
            ),
            Some(code) if is_engine_error(code, text) => bail!(
                "Could not run: `{program}` could not start the {} container (exit {code}): {}",
                phase.label(),
                first_lines(text, 5)
            ),
            Some(COPY_NOT_VISIBLE_EXIT) if text.contains(COPY_NOT_VISIBLE_LINE) => bail!(
                "Could not run: the container could not see the copy of the worktree at `{}`. \
                 Share that folder with the container engine (Colima, for one, shares only the \
                 home folder by default).",
                copy_dir.display()
            ),
            Some(code) => {
                // The phase line goes AFTER the output: the diagnostics keep their tail, so a
                // long output would otherwise cut the line that says which phase failed.
                let mut phase_line = format!(
                    "$ {} in {} (exit {code})",
                    phase.label(),
                    self.job.image.trim()
                );
                if code == KILLED_EXIT {
                    phase_line.push_str(&format!(
                        ": killed, possibly at the memory cap of {} MiB",
                        self.settings.memory_cap_mib
                    ));
                }
                let cut = if out.truncated {
                    "[... earlier output cut to the output size cap ...]\n"
                } else {
                    ""
                };
                // The phase line names the job's own image; redact the whole text once more so no
                // part of the diagnostics skips the checkpoint.
                Ok(Some(
                    redact_for_model(&format!("{cut}{text}\n{phase_line}")).into_owned(),
                ))
            }
        }
    }
}

/// Whether a phase's exit is the engine failing to start the container rather than the job's
/// command failing in it. Exit 125 is Docker's and Podman's own error. nerdctl exits 1 on its own
/// errors, so its `level=fatal` line counts too, as does Docker's "Error response from daemon".
/// Exit 126 or 127 counts only when the runtime could not execute `sh` itself (an image with no
/// shell); a job command the shell could not find is the job's failure, which the agent can see.
/// Only the first line is read: the engine's error comes before anything the container prints.
fn is_engine_error(code: i32, text: &str) -> bool {
    if code == ENGINE_ERROR_EXIT {
        return true;
    }
    let first = text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("")
        .to_ascii_lowercase();
    if first.contains("error response from daemon") || first.contains("level=fatal") {
        return true;
    }
    matches!(code, 126 | 127) && first.contains("executable file") && first.contains("not found")
}

impl ContainerCheckRunner {
    /// Every phase of the job in order, on the copy at `copy_dir`. Only the first phase may pull
    /// the image.
    async fn run_phases(&self, copy_dir: &Path) -> anyhow::Result<CheckOutcome> {
        let mut outcome = CheckOutcome::clean();
        for (i, (phase, command)) in self.job.phases().into_iter().enumerate() {
            if let Some(diagnostics) = self.run_phase(phase, command, copy_dir, i == 0).await? {
                outcome.violated.push(phase.rule());
                outcome.push_diagnostics(&diagnostics);
                // The phases after a failed one would fail for its reason, not their own.
                break;
            }
        }
        Ok(outcome)
    }
}

/// The first `n` non-empty lines of `text`, on one line.
fn first_lines(text: &str, n: usize) -> String {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .take(n)
        .collect::<Vec<_>>()
        .join(" ")
}

/// A container name no other check on this machine uses: the process, the time, a counter and
/// the phase.
fn container_name(phase: Phase) -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!(
        "camerata-check-{}-{nanos}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed),
        phase.label()
    )
}

/// A timeout as a sentence says it: whole minutes when it is whole minutes.
pub fn show_timeout(timeout: Duration) -> String {
    let secs = timeout.as_secs();
    if timeout.subsec_nanos() != 0 {
        format!("{} ms", timeout.as_millis())
    } else if secs == 60 {
        "1 minute".to_string()
    } else if secs > 0 && secs.is_multiple_of(60) {
        format!("{} minutes", secs / 60)
    } else {
        format!("{secs} s")
    }
}

#[async_trait]
impl CheckRunner for ContainerCheckRunner {
    async fn check(&self, _role: &Role, worktree: &Path) -> anyhow::Result<CheckOutcome> {
        let problems = self.settings.problems();
        if !problems.is_empty() {
            bail!("Could not run: {}", problems.join(" "));
        }
        let copy = copy::copy_worktree_async(worktree.to_path_buf())
            .await
            .map_err(|e| {
                anyhow::anyhow!(
                    "Could not run: the worktree could not be copied for the container ({e})."
                )
            })?;
        let result = self.run_phases(copy.path()).await;
        // Deleted off the runtime threads, and a failure is logged, never silent: the copy holds
        // the client's code and what its install wrote.
        let copy_path = copy.path().to_path_buf();
        if let Err(e) = copy.close_async().await {
            tracing::warn!(
                path = %copy_path.display(),
                error = %e,
                "the container check's copy of the worktree could not be fully deleted"
            );
        }
        result
    }
}

#[cfg(test)]
#[path = "container_runner/runner_tests.rs"]
mod runner_tests;
