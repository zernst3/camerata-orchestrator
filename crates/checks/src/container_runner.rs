//! The container check runner (#671): client install, build and tests run in a container.
//!
//! [`ContainerCheckRunner`] is a second [`CheckRunner`] beside the host runners. Where the
//! manifest runner runs `sh -c` in the worktree with the inherited environment, this one:
//!
//! 1. copies the worktree to a temporary folder ([`copy`]); the container never sees the
//!    worktree itself and files that are secret by convention stay out (each named, with its
//!    rule, in the [`ContainerRunRecord`]; a job can opt a named file back in and the record
//!    lists it); the copy is deleted when the check ends, and, for a check that is dropped, only
//!    after its container has been removed;
//! 2. runs each phase of the [`ContainerJob`] (install, build, tests) in its own container on
//!    that copy, with the `run` arguments from [`command::run_args`]: no host environment ever,
//!    network only for install, memory, CPU and process limits from [`settings`];
//! 3. stops a phase at its timeout, or when the copy grows past the copy size cap: the command
//!    line is killed and the container removed by name; the run fails closed ("Could not run:
//!    timed out after N minutes."). The output so far goes to the operator's record, never into
//!    the sentence. A check dropped mid-phase (a stop, or a quit that drops it) or a panic removes the
//!    container too, by starting the `rm -f` command line right in `Drop` (`stop.rs`);
//! 4. keeps the tail of each phase's output within the cap and returns it through the redaction
//!    checkpoint (`camerata_secrets::model_input::redact_for_model`), because the diagnostics go
//!    into the bounce prompt.
//!
//! Every way the check cannot run (unusable settings, no container command, a container command
//! that is not an engine (it must answer with an engine version before any check), the engine not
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
pub mod record;
pub mod settings;
mod stop;

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::bail;
use async_trait::async_trait;
use camerata_core::{CheckOutcome, CheckRunner, Role};
use camerata_secrets::model_input::redact_for_model;

pub use command::{
    cli_env, forbidden_arg, run_args, Phase, RunSpec, CLI_ENV_ALLOWLIST, COPY_MARKER,
    COPY_NOT_VISIBLE_EXIT, COPY_NOT_VISIBLE_LINE,
};
pub use copy::{CopyOptions, ExclusionRule, LeftOutFile};
pub use policy::{
    container_tool_ready, engine_answer, engine_version_of, select_check_runner, CheckRunnerKind,
    ContainerToolReadiness, Engagement, RunnerRefusal, HOST_REFUSED, INSTALL_SENTENCE,
};
pub use process::{
    ask_engine, probe_container_tool, probe_container_tool_with, CliInvocation, CliOutput,
    ContainerCli, LiveTail, PendingRemoval, SystemContainerCli, ENGINE_PROBES,
};
pub use record::ContainerRunRecord;
pub use settings::{ContainerRunnerSettings, DEFAULT_OUTPUT_CAP_BYTES};

/// The exit code Docker and Podman use when the engine itself could not start the container (no
/// engine, image not found under `--pull never`, a bad option). See [`is_engine_error`].
const ENGINE_ERROR_EXIT: i32 = 125;

/// The exit code of a container killed by SIGKILL, which is what reaching the memory cap does.
const KILLED_EXIT: i32 = 137;

/// What a container check runs. The commands are shell commands run in the image's `sh`, in the
/// copy of the worktree, mounted at `/workspace`.
///
/// **The per-phase contract.** Each phase runs in a NEW container, started with `--rm`, so it is
/// removed when the phase ends. The only thing one phase hands the next is `/workspace` (the copy
/// of the worktree). So `install` must write what build and tests need UNDER `/workspace`:
/// `npm ci` does (`node_modules`), but `pip install` into the image's site-packages, `cargo
/// fetch` into `~/.cargo`, Go modules, Maven's `~/.m2`, Bundler's gem home and `apt-get` do not,
/// and build and tests would then fail as the client's code failing. Point the tool at the
/// project folder (`pip install --target /workspace/.deps` with `PYTHONPATH`, `CARGO_HOME=
/// /workspace/.cargo`, `GOMODCACHE=/workspace/.gomod`, `mvn -Dmaven.repo.local=/workspace/.m2`,
/// `bundle config set path /workspace/vendor/bundle`), or use an image that already holds the
/// dependencies. Whether the phases share one container whose network is removed after install
/// is decided in #659.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContainerJob {
    /// The image every phase runs in (pulled, if missing, only by the install phase).
    pub image: String,
    /// Install the dependencies (network on), under `/workspace` (see the per-phase contract
    /// above). `None`: no install phase.
    pub install: Option<String>,
    /// Build (no network). `None`: no build phase.
    pub build: Option<String>,
    /// Run the tests (no network).
    pub test: String,
    /// Files to copy into the container although a rule leaves them out: a private registry's
    /// `.npmrc` or `.yarnrc.yml`, a fixture a test reads. Each entry is a path from the worktree
    /// root (`web/.npmrc`) or a bare file name (`.npmrc`, at any depth). Empty by default,
    /// because such files often hold a token and install has network; the run record lists every
    /// file the job opted in.
    pub opt_in_files: Vec<String>,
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
    /// How often the copy's size is measured while a phase runs.
    copy_size_poll: Duration,
    /// The record of the last check this runner ran (see [`ContainerCheckRunner::last_record`]).
    /// Shared with the check's copy guard, which records a cleanup warning after the check has
    /// been dropped.
    last_record: Arc<Mutex<Option<ContainerRunRecord>>>,
    /// How a copy is deleted (a test makes it fail).
    copy_deleter: stop::Deleter,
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
        Self {
            settings,
            job,
            cli,
            copy_size_poll: stop::COPY_SIZE_POLL,
            last_record: Arc::new(Mutex::new(None)),
            copy_deleter: stop::real_deleter(),
        }
    }

    /// The same runner, deleting its copies with `deleter` (a test makes the deletion fail).
    #[cfg(test)]
    fn with_copy_deleter(mut self, deleter: stop::Deleter) -> Self {
        self.copy_deleter = deleter;
        self
    }

    /// The same runner, measuring the copy's size every `poll` (tests use a short one).
    #[cfg(test)]
    fn with_copy_size_poll(mut self, poll: Duration) -> Self {
        self.copy_size_poll = poll;
        self
    }

    /// The operator's record of the last check this runner ran: every file left out of the copy
    /// with the rule that matched, every file the job opted in, the engine command and version,
    /// the output tail of a phase that was stopped and any cleanup warning. `None` before the
    /// first check, and cleared when the next one starts (a check that fails before it copies
    /// the worktree must not show the one before it). A runner is built per job, so one check at
    /// a time writes it.
    pub fn last_record(&self) -> Option<ContainerRunRecord> {
        self.last_record
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    /// The job this runner checks.
    pub fn job(&self) -> &ContainerJob {
        &self.job
    }

    /// Run one phase. `Ok(None)` when it passed, `Ok(Some(diagnostics))` when it ran and failed,
    /// `Err` when it could not run. A phase stopped early (its timeout, the copy size cap) leaves
    /// its redacted output tail in `record`, never in the sentence.
    async fn run_phase(
        &self,
        phase: Phase,
        command: &str,
        copy_dir: &Path,
        pull_image: bool,
        removals: &stop::Removals,
        record: &mut ContainerRunRecord,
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
                 into the container or lift one of its limits."
            );
        }
        let inv = CliInvocation {
            program: program.to_string(),
            args,
            env: cli_env(std::env::vars_os()),
            output_cap: self.settings.output_cap_bytes,
            live: LiveTail::new(self.settings.output_cap_bytes),
        };
        let timeout = phase.timeout(&self.settings);
        let cap = self.settings.copy_size_cap_bytes();
        // Armed until the phase's command line ends on its own: a check dropped mid-phase still
        // removes its container.
        let mut guard = stop::RemoveOnDrop::new(
            self.cli.clone(),
            inv.clone(),
            name.clone(),
            removals.clone(),
        );
        let ended = tokio::select! {
            // A phase that finished wins over a stop that came due at the same moment.
            biased;
            out = self.cli.run(&inv) => Ended::Ran(out),
            () = tokio::time::sleep(timeout) => {
                Ended::Stopped(format!("timed out after {}", show_timeout(timeout)))
            }
            size = stop::watch_copy_size(copy_dir.to_path_buf(), cap, self.copy_size_poll) => {
                Ended::Stopped(match size {
                    stop::SizeStop::Over(bytes) => format!(
                        "the {} step wrote past the copy size cap of {} (the copy held {})",
                        phase.label(),
                        settings::show_mib(self.settings.copy_size_cap_mib),
                        settings::show_mib(bytes.div_ceil(1024 * 1024))
                    ),
                    stop::SizeStop::Unreadable(why) => format!(
                        "the size of the copy could not be read during the {} step ({})",
                        phase.label(),
                        redact_for_model(&why)
                    ),
                })
            }
        };
        let out = match ended {
            Ended::Stopped(reason) => {
                // The wait was dropped, which kills the command line; the container may still be
                // running under the engine, so remove it by name. The guard stays armed until
                // the removal has answered, in case the check is dropped meanwhile.
                let removed = self.cli.remove(&inv, &name).await;
                guard.disarm();
                let after = match removed {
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
                // The output so far is the operator's: the client sentence never quotes it.
                let tail = redact_for_model(&inv.live.text()).trim().to_string();
                tracing::warn!(
                    phase = phase.label(),
                    reason = %reason,
                    tail = %tail,
                    "a container check phase was stopped before it ended"
                );
                record.stopped_phase = Some(phase);
                record.stopped_phase_tail = Some(tail);
                bail!("Could not run: {reason}. {after}");
            }
            Ended::Ran(out) => {
                guard.disarm();
                out
            }
        };
        let out = match out {
            Err(e) => bail!(
                "Could not run: the container command `{program}` could not be started ({e}). \
                 {INSTALL_SENTENCE}"
            ),
            Ok(out) => out,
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

/// How a phase's wait ended.
enum Ended {
    /// The command line ended on its own.
    Ran(std::io::Result<CliOutput>),
    /// The runner stopped it, for this reason (a sentence fragment).
    Stopped(String),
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
    async fn run_phases(
        &self,
        copy_dir: &Path,
        removals: &stop::Removals,
        record: &mut ContainerRunRecord,
    ) -> anyhow::Result<CheckOutcome> {
        let mut outcome = CheckOutcome::clean();
        for (i, (phase, command)) in self.job.phases().into_iter().enumerate() {
            if let Some(diagnostics) = self
                .run_phase(phase, command, copy_dir, i == 0, removals, record)
                .await?
            {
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
        // The record of the check before this one must not outlive it, whatever stops this one.
        *self.last_record.lock().unwrap_or_else(|p| p.into_inner()) = None;
        let problems = self.settings.problems();
        if !problems.is_empty() {
            bail!("Could not run: {}", problems.join(" "));
        }
        // Fail closed before anything is copied or started: the container command must answer
        // as an engine does. `true` or `echo` would exit 0 for every phase and "pass" a check
        // that never ran.
        let program = self.settings.container_command.trim();
        let engine_version = engine_answer(
            program,
            &ask_engine(&*self.cli, program, &cli_env(std::env::vars_os())).await,
        )
        .map_err(|reason| anyhow::anyhow!("Could not run: {reason}"))?;
        let options = CopyOptions {
            opt_in: self.job.opt_in_files.clone(),
        };
        let copy = copy::copy_worktree_async(worktree.to_path_buf(), options)
            .await
            .map_err(|e| {
                anyhow::anyhow!(
                    "Could not run: the worktree could not be copied for the container ({e})."
                )
            })?;
        let mut record = ContainerRunRecord {
            left_out: copy.left_out().to_vec(),
            opted_in: copy.opted_in().to_vec(),
            opt_in_unmatched: copy.opt_in_unmatched().to_vec(),
            engine_command: program.to_string(),
            engine_version,
            ..ContainerRunRecord::default()
        };
        for line in record.opt_in_unmatched_lines() {
            tracing::warn!("{line}");
        }
        if !record.left_out.is_empty() || !record.opted_in.is_empty() {
            tracing::info!(
                left_out = %record.left_out_lines().join("; "),
                opted_in = %record.opted_in_lines().join("; "),
                "the container check's copy left files out or took opted-in files in"
            );
        }
        // From here the copy is guarded: a check dropped mid-phase removes its container first,
        // then deletes the copy (`stop.rs`), and records what it could not clean up.
        *self.last_record.lock().unwrap_or_else(|p| p.into_inner()) = Some(record.clone());
        let removals = stop::Removals::default();
        let mut copy = stop::CopyGuard::new(
            copy,
            removals.clone(),
            self.copy_deleter.clone(),
            self.last_record.clone(),
        );
        let mut result = self.run_phases(copy.path(), &removals, &mut record).await;
        if let Ok(outcome) = &mut result {
            // The agent sees what was left out when a phase fails: a test that reads a file the
            // copy left out fails for that reason, not its code's.
            if !outcome.violated.is_empty() && !record.left_out.is_empty() {
                let note = redact_for_model(&record.left_out_lines().join("\n")).into_owned();
                outcome.push_diagnostics(&note);
            }
            // A package manifest or lockfile the weaker folder rule left out likely broke the
            // phase: say so plainly and name the opt-in, last and bounded so the diagnostics cap
            // keeps it (#1004, #1064; review round 1 on PR 1015).
            let failed = Phase::ALL
                .into_iter()
                .find(|phase| outcome.violated.contains(&phase.rule()));
            // The record keeps the full note; the diagnostics and the log get the bounded form,
            // so the cap never cuts the why, the opt-in or the phase's output.
            if let Some(phase) = failed {
                if let (Some(full), Some(summary)) = (
                    record.manifest_break_note(phase),
                    record.manifest_break_summary(phase),
                ) {
                    let summary = redact_for_model(&summary).into_owned();
                    tracing::warn!("{summary}");
                    outcome.push_diagnostics(&summary);
                    record.manifest_break_note = Some(redact_for_model(&full).into_owned());
                }
                // A source file a name rule left out likely broke it the same way (#1026).
                if let (Some(full), Some(summary)) = (
                    record.source_break_note(phase),
                    record.source_break_summary(phase),
                ) {
                    let summary = redact_for_model(&summary).into_owned();
                    tracing::warn!("{summary}");
                    outcome.push_diagnostics(&summary);
                    record.source_break_note = Some(redact_for_model(&full).into_owned());
                }
            }
        }
        // Deleted off the runtime threads, and a failure is logged and recorded, never silent:
        // the copy holds the client's code and what its install wrote.
        if let Some(warning) = copy.finish().await {
            record.cleanup_warnings.push(warning);
        }
        *self.last_record.lock().unwrap_or_else(|p| p.into_inner()) = Some(record);
        result
    }
}

#[cfg(test)]
mod test_support;

#[cfg(test)]
#[path = "container_runner/runner_tests.rs"]
mod runner_tests;

#[cfg(test)]
#[path = "container_runner/runner_stop_tests.rs"]
mod runner_stop_tests;
