use super::semgrep_gaps::unfinished_checks;
use super::semgrep_reach::{code_in, let_our_lists_decide, not_looked_at, record_file, Record};
use super::semgrep_run::{run_within, time_for};
use super::*;

/// The [`CoverageNote::tool`] of the note that tells the report a step executed the client's own
/// code with the operator's opt-in. Deliberately not a tool name: a note keyed by the tool's own
/// name reads as that tool having failed (see `reconcile_external_tool_ledger`).
pub const CLIENT_TOOLING_NOTE_TOOL: &str = "client-tooling";

/// The phrase every client-tooling skip note carries, so the report can tell a step withheld on
/// purpose from a tool that failed ([`is_client_tooling_skip`]).
const CLIENT_TOOLING_SKIPPED: &str =
    "this inspection does not execute repository code without an explicit opt-in";

/// The client-facing text of a client-tooling skip note for `command`.
pub(crate) fn client_tooling_skipped_message(command: &str, rules: usize) -> String {
    format!(
        "{command} was not run: it compiles the code, which runs this repository's own build \
         scripts and procedural macros, and {CLIENT_TOOLING_SKIPPED}. The {rules} selected \
         rule(s) it previews were not checked by it in this inspection."
    )
}

/// True when `note` records a step skipped by the client-tooling lock (not a tool failure).
pub fn is_client_tooling_skip(note: &CoverageNote) -> bool {
    note.message.contains(CLIENT_TOOLING_SKIPPED)
}

/// Why a tool did not produce a result when it was never actually run: withheld by policy, not
/// installed or not provisionable, or handed no rule to evaluate. A run error that is NOT this
/// type (a crash, a non-zero exit with no result document, output nobody can read) means the
/// tool was invoked and failed. See [`tool_invoked_and_failed`].
#[derive(Debug)]
struct ToolNotRun(String);

impl std::fmt::Display for ToolNotRun {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ToolNotRun {}

pub(super) fn tool_not_run(message: impl Into<String>) -> anyhow::Error {
    anyhow::Error::new(ToolNotRun(message.into()))
}

/// A scan tool that could not be provisioned DURING a run (#587, the run-integrity rule of #582).
///
/// The tool set is provisioned before the first model call
/// ([`crate::pinned_tools::provision_tool_set`]), so at scan time each tool is only verified.
/// When that verification has to provision and the provisioning fails (the tooling folder was
/// removed mid-run, a download fails, a checksum does not match), the run STOPS: the result is
/// this error, never a coverage note, so a missing tool can never read as a clean scope limit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolProvisioningStop {
    pub repo: String,
    pub tool: &'static str,
    pub reason: String,
}

impl std::fmt::Display for ToolProvisioningStop {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "the inspection stopped: {} could not be provisioned while inspecting {}: {}",
            self.tool, self.repo, self.reason
        )
    }
}

impl std::error::Error for ToolProvisioningStop {}

/// The error [`run_one_tool`] returns when provisioning its tool failed. A provisioning error
/// that says Camerata has no build of the tool for this machine is instead a [`ToolNotRun`]: it
/// was known, and listed, before the run started. So is the test-process guard
/// ([`tool_provisioning::ProvisionError::RealToolingProtected`]), which only a cargo test binary
/// can hit.
#[derive(Debug)]
pub(super) struct ProvisioningFailed(String);

impl std::fmt::Display for ProvisioningFailed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ProvisioningFailed {}

/// A tool whose install changed after Camerata installed it (#709): not run. Its text is the one
/// sentence that names the tool and the first file that differs, and it is the whole note. It is
/// a failed part, not a disclosed limit (the EM ruling on PR 1094 round 1): it locks a client
/// export, and once the operator deletes the tool's folder a resume runs the tool again.
#[derive(Debug)]
pub(super) struct InstallChangedNotRun(pub(super) String);

impl std::fmt::Display for InstallChangedNotRun {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for InstallChangedNotRun {}

fn provisioning_error(tool: ScanTool, e: tool_provisioning::ProvisionError) -> anyhow::Error {
    use tool_provisioning::ProvisionError as P;
    match e {
        // Known before the run (no build for this machine), or the guard that keeps a cargo
        // test binary out of the real per-user tooling folder (never the product).
        P::UnsupportedPlatform { .. }
        | P::NoArtifactForPlatform { .. }
        | P::RealToolingProtected { .. } => {
            tool_not_run(format!("{} provisioning: {e}", tool.name()))
        }
        P::InstallChanged { sentence, .. } => anyhow::Error::new(InstallChangedNotRun(sentence)),
        other => anyhow::Error::new(ProvisioningFailed(other.to_string())),
    }
}

/// True when `error` came from a tool that was INVOKED and then failed, as opposed to one that
/// was not run (see [`ToolNotRun`]). A program that cannot be started because it is not on the
/// machine (`NotFound`) was never run, so it is the absence case.
pub(crate) fn tool_invoked_and_failed(error: &anyhow::Error) -> bool {
    // A changed install (#709) was not started, but it is a failed part to run again, not a
    // limit of the scope: it counts with the tools that failed.
    if error.downcast_ref::<InstallChangedNotRun>().is_some() {
        return true;
    }
    if error.downcast_ref::<ToolNotRun>().is_some() {
        return false;
    }
    error
        .downcast_ref::<std::io::Error>()
        .is_none_or(|io| io.kind() != std::io::ErrorKind::NotFound)
}

/// The coverage note for `tool` skipped in a client engagement with no opt-in.
pub(super) fn client_tooling_skipped_note(tool: ScanTool, rules: usize) -> CoverageNote {
    CoverageNote {
        tool_failed: false,
        repo: None,
        tool: tool.name().to_string(),
        message: client_tooling_skipped_message(tool_command(tool), rules),
    }
}

/// The coverage note for `tool` run in a client engagement because the operator opted in.
pub(super) fn client_tooling_ran_note(tool: ScanTool) -> CoverageNote {
    CoverageNote {
        tool_failed: false,
        repo: None,
        tool: CLIENT_TOOLING_NOTE_TOOL.to_string(),
        message: format!(
            "{} ran with the operator's opt-in to run this repository's own tooling: compiling \
             the code executed the repository's build scripts and procedural macros.",
            tool_command(tool)
        ),
    }
}

/// The command a reader recognises for `tool`.
fn tool_command(tool: ScanTool) -> &'static str {
    match tool {
        ScanTool::Clippy => "cargo clippy",
        ScanTool::Ruff => "ruff",
        ScanTool::Eslint => "eslint",
        ScanTool::Semgrep => "semgrep",
    }
}

/// The `cargo clippy` argument vector: the selected lints as warnings that no `allow` in the
/// repository turns off (`--force-warn`, see [`ruff_args`]), and every lint capped at
/// `warn` so the repository's own `#![deny(warnings)]` or `[lints]` deny settings cannot turn a
/// lint into a build error. Without the cap such a repository would fail the run and every
/// finding would be lost, while every lint still reports as a warning with it.
pub(super) fn clippy_args(selectors: &[String]) -> Vec<String> {
    let mut args: Vec<String> = vec![
        "clippy".into(),
        "--message-format=json".into(),
        "--quiet".into(),
        "--".into(),
        "--cap-lints".into(),
        "warn".into(),
    ];
    for sel in selectors {
        // Selectors from the corpus are bare lint names (`unwrap_used`);
        // clippy wants the `clippy::` namespace.
        let lint = if sel.contains("::") {
            sel.clone()
        } else {
            format!("clippy::{sel}")
        };
        args.push("--force-warn".into());
        args.push(lint);
    }
    args
}

/// What `cargo clippy` gets on top of [`clippy_args`], so that no file of the repository quiets
/// it: `RUSTFLAGS` set, and empty, wins over the `rustflags` of every `.cargo/config.toml`, and
/// `CLIPPY_CONF_DIR` names the folder clippy reads its settings from in place of the package's.
/// `settings` is a folder [`clippy_settings_folder`] made.
pub(super) fn clippy_env(settings: &Path) -> Vec<(&'static str, &Path)> {
    vec![
        ("CARGO_ENCODED_RUSTFLAGS", Path::new("")),
        ("RUSTFLAGS", Path::new("")),
        ("CLIPPY_CONF_DIR", settings),
    ]
}

/// A folder of our own for clippy's settings, removed when the value is dropped. It holds an
/// empty `clippy.toml`, because clippy goes on to the folders above when it finds none.
pub(super) fn clippy_settings_folder() -> std::io::Result<tempfile::TempDir> {
    let folder = tempfile::Builder::new()
        .prefix("camerata-clippy-")
        .tempdir()?;
    std::fs::write(folder.path().join("clippy.toml"), "")?;
    Ok(folder)
}

/// `cargo clippy` builds the package in its working directory, so a repository with no
/// `Cargo.toml` there cannot be built at all. That is a tool that could not run, a disclosed limit,
/// not a build that failed (which locks a client export until resumed).
pub(super) fn clippy_without_manifest(dir: &Path) -> Option<anyhow::Error> {
    if dir.join("Cargo.toml").is_file() {
        return None;
    }
    Some(tool_not_run(
        "cargo clippy could not run: this repository has no Cargo.toml at its root to build",
    ))
}

/// How a `cargo clippy` run ended.
#[derive(Debug, PartialEq, Eq)]
pub enum ClippyBuild {
    /// The build finished: its messages are a result.
    Finished,
    /// The build did not finish for a reason that belongs to the repository (a missing library, a
    /// private registry, a path dependency outside it): a tool that could not run, with the reason
    /// named. The parser alone would report such a run as clean.
    NotFinished(String),
    /// cargo was killed by a signal (out of memory, an operator's kill): it has no exit code. A
    /// failed part, because running it again can succeed.
    Killed,
}

/// Classify the end of a `cargo clippy` run from its messages, whether it exited with status 0 and
/// its exit code (`None` for a process a signal ended).
pub fn clippy_build_state(ndjson: &str, exit_ok: bool, exit_code: Option<i32>) -> ClippyBuild {
    if !exit_ok {
        return match exit_code {
            None => ClippyBuild::Killed,
            Some(_) => ClippyBuild::NotFinished("cargo exited with an error".to_string()),
        };
    }
    let finished_failed = ndjson.lines().any(|raw| {
        serde_json::from_str::<serde_json::Value>(raw.trim()).is_ok_and(|v| {
            v.get("reason").and_then(|r| r.as_str()) == Some("build-finished")
                && v.get("success").and_then(|s| s.as_bool()) == Some(false)
        })
    });
    if finished_failed {
        ClippyBuild::NotFinished("cargo reported that the build did not succeed".to_string())
    } else {
        ClippyBuild::Finished
    }
}

/// The outcome for a clippy run whose build did not finish: a tool that could not run, with the
/// reason named, never a clean run and never a failed part. The causes are deterministic for the
/// repository, so re-running cannot clear them: the rules stay not run, a disclosed limit of the
/// scope. cargo's own stderr is NOT in this message (it can carry a home folder or a private
/// registry address, and this text reaches the client export); it goes to the operator log.
pub(super) fn clippy_not_finished(why: &str, stderr: &str) -> anyhow::Error {
    tracing::warn!(
        "cargo clippy did not finish ({why}); stderr: {}",
        stderr.trim()
    );
    tool_not_run(format!(
        "clippy did not finish building this repository ({why}), so it checked none of the \
         rules it was asked to preview."
    ))
}

/// The failure for a clippy run killed before it finished. Counted as invoked and failed.
pub(super) fn clippy_killed() -> anyhow::Error {
    anyhow::anyhow!(
        "clippy was stopped before it finished building this repository (cargo was killed, for \
         example for lack of memory), so it checked none of the rules it was asked to preview"
    )
}

// ─── tool invocation (I/O) ───────────────────────────────────────────────────

/// Run a program in `dir`, capturing stdout SEPARATELY (the parsers need clean
/// JSON, not stdout+stderr interleaved). A spawn failure (binary not on PATH)
/// returns `Err` so the caller can emit a graceful note. A non-zero exit is NOT
/// an error — linters exit non-zero when they find issues, which is the normal
/// "there are findings" signal.
///
/// # Why stderr is RETURNED, not dropped (W6 / C11)
///
/// This used to discard stderr entirely. That is how the eslint preview could
/// fail wholesale on every repo for months while the only diagnostic anyone ever
/// saw was `EOF while parsing a value at line 1 column 0` — a `serde_json` error
/// about an EMPTY stdout, which says nothing about WHY the tool produced nothing.
/// The actual explanation (`There was a problem loading formatter: …`) was written
/// to stderr and thrown away one stack frame below the code that reported the
/// useless error. A tool that exits without usable output is exactly the moment
/// its stderr becomes the only evidence that exists, so the third element of the
/// returned tuple carries it to whoever builds the failure message
/// (see [`tool_output_error`]).
///
/// When `on_progress` is `Some`, stdout is READ LINE BY LINE and the callback is
/// fired on every line received. This keeps `last_activity_ms` fresh while a tool
/// like `cargo clippy` compiles a big repo (the rivet fix): the compile phase
/// streams many output lines even before any lint result appears, so the job never
/// appears stalled mid-compile. Output is accumulated into a single `String` and
/// returned exactly as before, so all callers and parsers are unchanged.
///
/// When `on_progress` is `None` the function falls back to `.output().await`
/// (buffered, no heartbeat) — identical to the previous behaviour. This is the
/// path taken by the no-job synchronous callers.
/// The `ruff check` command line for a scan of the directory it runs in.
///
/// `--no-cache`: ruff otherwise writes `.ruff_cache/` INTO the directory it runs in, and that
/// directory is the client's checkout. The client never opted in, and it is one more copy of
/// their tree's fingerprints on disk after "delete source" (the same class of defect as the old
/// in-repo scan cache; docs/design/2026-10-24_delete-and-refetch-client-source.md, D1).
///
/// `--isolated`: ruff otherwise reads the client's own `pyproject.toml` / `ruff.toml`, which can
/// change what the preview checks and which files it skips. Camerata's rule selection is the only
/// configuration it should see.
///
/// `--ignore-noqa`: a `noqa` comment in the client's code hides nothing from an inspection. It is
/// counted and named instead ([`crate::client_suppressions`]), as is every tool's own comment.
pub(super) fn ruff_args(select: &str) -> Vec<String> {
    [
        "check",
        "--isolated",
        "--ignore-noqa",
        "--no-respect-gitignore",
        "--no-cache",
        "--output-format",
        "json",
        "--select",
        select,
        ".",
    ]
    .iter()
    .map(|a| (*a).to_string())
    .collect()
}

/// The `semgrep` command line for a scan of the directory it runs in, against the bundled
/// offline ruleset at `rules_dir`.
///
/// `--metrics=off`: semgrep's default sends anonymous usage metrics (rule ids and hashes, no
/// code) to its vendor, which a client engagement must not do (D2).
///
/// `--disable-nosem`: a `nosemgrep` comment in the client's code hides nothing (see [`ruff_args`]).
///
/// `--timeout`: the seconds one check may take on one file. The slowest check takes 3 to 5 seconds
/// for a library file of 270 to 520 KB on an idle Mac, so Semgrep's default of 5 cut it off on a
/// busy one. A check that needs more than 30 is named in a note ([`unfinished_checks`]).
///
/// `--timeout-threshold 0`: without it, Semgrep leaves out every other check for a file on which
/// three have run out of time, and says nothing about them.
///
/// `--max-target-bytes`: `read_up_to`, first the inspection's own limit
/// ([`crate::onboard::files::MAX_FILE_BYTES`]). Semgrep's is lower, and it leaves out a file between
/// the two without a word.
///
/// `--project-root`: the folder whose `.semgrepignore` counts. Without it, Semgrep takes the one of
/// a git checkout that the private copy happens to be in.
///
/// `--json-output`: what Semgrep read, which files it could not read at all and which functions a
/// check gave up on, written to `record` beside the results ([`super::semgrep_reach`]). Nothing else
/// tells it. `--time` asks for the last of the three by name. 1.185.0 writes it without that too.
pub(super) fn semgrep_args(rules_dir: &str, record: &Path, read_up_to: u64) -> Vec<String> {
    let limit = read_up_to.to_string();
    let record = format!("--json-output={}", record.to_string_lossy());
    [
        "--sarif",
        "--metrics=off",
        "--disable-nosem",
        "--no-git-ignore",
        "--timeout",
        "30",
        "--timeout-threshold",
        "0",
        "--max-target-bytes",
        &limit,
        "--project-root",
        ".",
        "--time",
        &record,
        "--config",
        rules_dir,
        "--quiet",
        ".",
    ]
    .iter()
    .map(|a| (*a).to_string())
    .collect()
}

/// The one place a scan tool process is built: working directory, arguments and the fixed
/// child environment. Every tool run goes through here so no call path can skip the semgrep
/// environment (no vendor version check, see [`camerata_core::semgrep_env`]).
#[cfg(test)]
pub(super) fn tool_process(dir: &Path, program: &str, args: &[&str]) -> tokio::process::Command {
    tool_process_env(dir, program, args, &[])
}

/// [`tool_process`] plus extra environment variables for this one tool (for example
/// `CARGO_TARGET_DIR` for `cargo clippy` on a mirror). Its callers start it through the process
/// tree (#867), so a stopped scan kills the tool and everything it started.
pub(super) fn tool_process_env(
    dir: &Path,
    program: &str,
    args: &[&str],
    envs: &[(&str, &Path)],
) -> tokio::process::Command {
    let mut cmd = tokio::process::Command::new(program);
    cmd.args(args).current_dir(dir);
    camerata_api_types::claude_cli::scrub_credentials_env(cmd.as_std_mut());
    for (key, value) in envs {
        cmd.env(key, value);
    }
    // On a scan mirror, git never looks above it for a parent repository's settings.
    if let Some(ceiling) = crate::scan_mirror::git_ceiling_for(dir) {
        cmd.env("GIT_CEILING_DIRECTORIES", ceiling);
    }
    camerata_core::apply_semgrep_env(cmd.as_std_mut());
    cmd
}

#[cfg(test)]
pub(super) async fn run_capture_stdout(
    dir: &Path,
    program: &str,
    args: &[&str],
    on_progress: Option<&HeartbeatFn>,
) -> std::io::Result<(String, bool, String)> {
    run_capture_stdout_env(dir, program, args, &[], on_progress).await
}

pub(super) async fn run_capture_stdout_env(
    dir: &Path,
    program: &str,
    args: &[&str],
    envs: &[(&str, &Path)],
    on_progress: Option<&HeartbeatFn>,
) -> std::io::Result<(String, bool, String)> {
    let (stdout, status, stderr) =
        run_capture_status_env(dir, program, args, envs, on_progress).await?;
    Ok((stdout, status.success(), stderr))
}

/// [`run_capture_stdout_env`] returning the whole exit status, so a caller can tell a process
/// that exited with a code from one that was killed by a signal (which has no code).
pub(super) async fn run_capture_status_env(
    dir: &Path,
    program: &str,
    args: &[&str],
    envs: &[(&str, &Path)],
    on_progress: Option<&HeartbeatFn>,
) -> std::io::Result<(String, std::process::ExitStatus, String)> {
    use camerata_process_tree::TreeCommand;
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};

    match on_progress {
        None => {
            // Fast path: no heartbeat needed. Buffer everything.
            let out = tool_process_env(dir, program, args, envs)
                .output_tree()
                .await?;
            let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
            let stderr =
                crate::scan_mirror::scrub_mirror_path(&String::from_utf8_lossy(&out.stderr), dir);
            Ok((stdout, out.status, stderr))
        }
        Some(cb) => {
            // Streaming path: read stdout line-by-line, firing the heartbeat on
            // every line.  Stderr is captured separately (piped, read to the end
            // beside stdout) so it doesn't interleave with the JSON stdout
            // the parsers expect but is still available as failure evidence.
            let mut child = tool_process_env(dir, program, args, envs)
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn_tree()?;

            let stdout = child.take_stdout().expect("stdout is piped");
            let mut err_pipe = child.take_stderr();
            let mut lines = BufReader::new(stdout).lines();
            let mut accumulated = String::new();
            let read_stdout = async {
                while let Ok(Some(line)) = lines.next_line().await {
                    cb();
                    accumulated.push_str(&line);
                    accumulated.push('\n');
                }
            };

            // Read stderr to EOF rather than dropping the pipe. Best-effort: a
            // read failure must never turn a successful tool run into an error,
            // so it degrades to an empty string.
            let mut stderr = String::new();
            let read_stderr = async {
                if let Some(pipe) = err_pipe.as_mut() {
                    let _ = pipe.read_to_string(&mut stderr).await;
                }
            };

            // The wait runs beside the reads: when the tool exits, whatever it left running in
            // its group is killed, so a process holding a pipe open cannot keep the reads going.
            let ((), (), status) = tokio::join!(read_stdout, read_stderr, child.wait());
            let status = status?;
            // The message is cut to a short excerpt later, so the private copy's folder is
            // removed from it now, before it can be cut in the middle.
            let stderr = crate::scan_mirror::scrub_mirror_path(&stderr, dir);
            Ok((accumulated, status, stderr))
        }
    }
}

/// The error a tool run produces when its output could not be turned into
/// findings — built so the message names the EVIDENCE rather than only the
/// symptom (W6 / C11; see [`run_capture_stdout`]'s doc comment for the failure
/// this exists to make legible).
///
/// Three cases, in the order they matter to whoever reads the resulting
/// `CoverageNote`:
///
/// 1. **Empty stdout.** The tool produced nothing at all, which is never a valid
///    "clean" result for a tool invoked with a JSON output format — every JSON
///    formatter emits at least `[]`. The parse error (`EOF while parsing a value
///    at line 1 column 0`) is a tautology here, so it is replaced with the plain
///    statement plus the first lines of stderr, which is where the real cause
///    lives.
/// 2. **Non-empty stdout that would not parse.** Report the parse error AND the
///    stderr tail: a tool can write a warning banner to stderr and still emit
///    truncated JSON.
/// 3. **Parsed fine.** Not an error; this function is never called.
///
/// `stderr` is truncated to [`STDERR_EVIDENCE_LIMIT`] bytes. The string is operator-facing: it
/// goes to the operator's views and the ledger. It never reaches a client file, because the client
/// form of a failed tool is fixed wording (`report_export::tool_coverage_disclosures`), which
/// never reads the note's message.
pub(super) fn tool_output_error(
    tool: ScanTool,
    stdout: &str,
    stderr: &str,
    parse_error: Option<&anyhow::Error>,
) -> anyhow::Error {
    let evidence = stderr.trim();
    let evidence: String = if evidence.is_empty() {
        "(the tool wrote nothing to stderr either)".to_string()
    } else {
        evidence.chars().take(STDERR_EVIDENCE_LIMIT).collect()
    };
    if stdout.trim().is_empty() {
        anyhow::anyhow!(
            "{} produced NO output at all (exit without a result document, which a JSON \
             output format never does on a successful run). Tool stderr: {evidence}",
            tool.name(),
        )
    } else {
        match parse_error {
            Some(e) => anyhow::anyhow!(
                "could not parse {} output ({e}). Tool stderr: {evidence}",
                tool.name(),
            ),
            None => anyhow::anyhow!(
                "could not parse {} output. Tool stderr: {evidence}",
                tool.name(),
            ),
        }
    }
}

/// Byte cap on the stderr excerpt embedded in a [`CoverageNote`] by
/// [`tool_output_error`]. Enough for a node/python stack-trace header (which is
/// where the cause is), short enough that a note stays readable.
const STDERR_EVIDENCE_LIMIT: usize = 600;

/// When set (to any non-empty value), the `Semgrep` arm of [`run_one_tool`] fails
/// IMMEDIATELY with a `CoverageNote`-producing error, skipping provisioning and every
/// network/process call — mirrors `crate::dep_audit::DISABLE_ENV_VAR`'s test-isolation
/// rationale, scoped to Semgrep specifically. Lets a test exercise the REAL "the
/// commodity taint pass could not run this scan" degradation path deterministically,
/// without depending on whether `semgrep` happens to be installed or network access is
/// available to `pip install` it.
///
/// Never set this variable in production code paths.
pub const DISABLE_SEMGREP_ENV_VAR: &str = "CAMERATA_DISABLE_SEMGREP";

/// Run a SINGLE tool over the repo with a Camerata-supplied config that enables
/// exactly `rules`, and parse the result into preview findings. Returns `Err`
/// (which the caller turns into a note) when the tool cannot be spawned or its
/// output cannot be parsed — never a false clean.
///
/// When `on_progress` is `Some`, two liveness signals fire for the duration of
/// this tool's execution:
///
/// 1. **Output-line signal** — `run_capture_stdout` fires the callback on every
///    stdout line received (fast for linters that stream JSON results).
///
/// 2. **Build-dir mtime probe** — a background `tokio::spawn` task polls
///    `dir/target/` every 15s and fires the callback when the mtime advances.
///    This covers `cargo clippy` cold-compiling a big repo (rocksdb/native deps,
///    8+ min) that writes to `target/` continuously but emits no stdout lines
///    until compilation finishes. The probe is aborted when the tool exits.
///
/// Both signals call the same `on_progress` callback, which the caller wires to
/// `JobStore::touch_activity`. The combined effect: even a completely quiet compile
/// keeps `last_activity_ms` updated, so the stall-detection idle counter stays low
/// and the UI banner never false-fires for a legitimately busy tool.
/// Returns `(findings, partial_gaps, left_out)`. `left_out` holds every file that the tool was not
/// given again after it took too long, of which a gap names only the first. `partial_gaps` is non-empty when the tool
/// RAN but could not cover part of what was selected — today: an eslint rule whose
/// plugin package is absent from the provisioned workspace, and an eslint run that
/// could not parse any file it read. These are disclosed as [`CoverageNote`]s by
/// the caller exactly like a whole-tool failure, because the alternative (dropping
/// them) is the silencing shape W6 exists to close: a rule that was selected,
/// withheld, and never mentioned reads as "checked and clean".
pub(super) async fn run_one_tool<'r>(
    repo: &str,
    dir: &Path,
    tool: ScanTool,
    rules: &[&SelectedRule],
    lookup: &(dyn Fn(&str) -> Option<&'r Rule> + Send + Sync),
    on_progress: Option<HeartbeatFn>,
    tools: &crate::pinned_tools::ToolEnv,
) -> anyhow::Result<(Vec<Finding>, Vec<CoverageNote>, Vec<String>)> {
    // Every provisioned tool starts with Camerata's own runtimes first on `PATH`, then the
    // operating system's base folders: never the user's `PATH` (see `crate::pinned_tools`).
    let child_path = PathBuf::from(tools.child_path());
    let path_env: [(&str, &Path); 1] = [("PATH", child_path.as_path())];
    // Start the build-dir mtime probe for the duration of this tool run.
    // Targets the `target/` subdirectory of the repo root (cargo's default output
    // dir). The probe is best-effort: if `target/` doesn't exist (non-Rust repo),
    // newest_mtime returns None and the probe just skips its ticks silently.
    let _mtime_probe = on_progress.as_ref().map(|cb| {
        let target_dir: PathBuf =
            crate::scan_mirror::cargo_target_dir_for(dir).unwrap_or_else(|| dir.join("target"));
        spawn_mtime_probe(target_dir, cb.clone(), MTIME_PROBE_INTERVAL)
    });
    // Collect the per-rule selector tokens from each rule's linter source.
    let selectors: Vec<String> = rules
        .iter()
        .filter_map(|sr| lookup(&sr.id))
        .flat_map(|rule| rule_selectors_for_tool(rule, tool))
        .collect();

    // How many bindings the codebase declares with `const`, known once eslint has read it.
    let mut const_declarations: Option<usize> = None;
    match tool {
        ScanTool::Semgrep => {
            // Test isolation (see `DISABLE_SEMGREP_ENV_VAR`'s doc comment): fail exactly as
            // a genuinely unavailable tool would (a `CoverageNote`, never a silent empty-
            // but-"ran" result) without touching provisioning or the network.
            if std::env::var(DISABLE_SEMGREP_ENV_VAR)
                .map(|v| !v.is_empty())
                .unwrap_or(false)
            {
                return Err(tool_not_run(format!(
                    "semgrep disabled via {DISABLE_SEMGREP_ENV_VAR} (test isolation)"
                )));
            }
            // Semgrep selects by config PACK, not individual ids.  Camerata
            // auto-provisions semgrep into a stable venv so the user never
            // needs to install it manually.  The preview runs against the
            // bundled offline ruleset (no network call to the semgrep registry).
            let semgrep_bin = crate::pinned_tools::ensure_semgrep(tools)
                .await
                .map_err(|e| provisioning_error(ScanTool::Semgrep, e))?;
            // The embedded rules, written into the tooling folder (never read from the
            // source tree, which an installed Camerata does not have).
            let rules_dir = tool_provisioning::semgrep_rules_dir(&tools.tooling)
                .map_err(|e| provisioning_error(ScanTool::Semgrep, e.into()))?;
            let rules_str = rules_dir.to_string_lossy().into_owned();
            let bin_str = semgrep_bin.to_string_lossy().into_owned();
            let_our_lists_decide(dir)?;
            let record = record_file(dir)?;
            // No compiled module is written into the pinned CPython or the venv (#709): see
            // `pinned_tools::semgrep`'s `python_child`.
            let semgrep_env: [(&str, &Path); 2] = [
                ("PATH", child_path.as_path()),
                ("PYTHONDONTWRITEBYTECODE", Path::new("1")),
            ];
            let limit = tools
                .semgrep_time
                .unwrap_or_else(|| time_for(code_in(dir).values().sum()));
            let run = run_within(
                limit,
                dir,
                &bin_str,
                &rules_str,
                &record,
                &semgrep_env,
                on_progress.as_ref(),
            )
            .await?;
            match parse_sarif(repo, ScanTool::Semgrep, &run.stdout) {
                Ok(fs) => {
                    let is_reported = |path: &str| is_in_repo_scope(dir, path);
                    let record = Record::read(&record.path)?;
                    let unread = record.not_read_at_all(dir);
                    let mut gaps = unfinished_checks(&run.stdout, &unread, is_reported);
                    let not_seen = not_looked_at(dir, &record, run.read_up_to, is_reported);
                    gaps.extend(not_seen.notes);
                    Ok((fs, gaps, not_seen.left_out.into_iter().collect()))
                }
                Err(e) => Err(tool_output_error(
                    ScanTool::Semgrep,
                    &run.stdout,
                    &run.stderr,
                    Some(&e),
                )),
            }
        }
        ScanTool::Ruff => {
            if selectors.is_empty() {
                return Err(tool_not_run(
                    "no ruff rule codes derived from the selection",
                ));
            }
            // The pinned ruff from Camerata's tooling folder, provisioned now if it is somehow
            // not there yet (it was provisioned before the first model call): never a `ruff`
            // from the user's `PATH`, which is how #587's inspection lost its ruff pass.
            let ruff = tools
                .ensure_ruff()
                .await
                .map_err(|e| provisioning_error(ScanTool::Ruff, e))?;
            let ruff = ruff.to_string_lossy().into_owned();
            let select = selectors.join(",");
            let args = ruff_args(&select);
            let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
            let (stdout, _ok, stderr) =
                run_capture_stdout_env(dir, &ruff, &arg_refs, &path_env, on_progress.as_ref())
                    .await?;
            match parse_ruff_json(repo, &stdout) {
                Ok(fs) => Ok((fs, Vec::new(), Vec::new())),
                Err(e) => Err(tool_output_error(
                    ScanTool::Ruff,
                    &stdout,
                    &stderr,
                    Some(&e),
                )),
            }
        }
        ScanTool::Clippy => {
            // Camerata-supplied config: warn on exactly the selected lints via
            // RUSTFLAGS-style `-W clippy::<lint>` passed after `--`. Output as JSON.
            if let Some(not_run) = clippy_without_manifest(dir) {
                return Err(not_run);
            }
            let args = clippy_args(&selectors);
            let arg_refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
            // On a scan mirror, cargo builds into the run's own folder (removed with the
            // mirror), never into a `target/` beside the checkout.
            let target = crate::scan_mirror::cargo_target_dir_for(dir);
            let settings = clippy_settings_folder()?;
            let mut envs = clippy_env(settings.path());
            envs.extend(target.iter().map(|t| ("CARGO_TARGET_DIR", t.as_path())));
            let (stdout, status, stderr) =
                run_capture_status_env(dir, "cargo", &arg_refs, &envs, on_progress.as_ref())
                    .await?;
            match clippy_build_state(&stdout, status.success(), status.code()) {
                ClippyBuild::Finished => {}
                ClippyBuild::NotFinished(why) => return Err(clippy_not_finished(&why, &stderr)),
                ClippyBuild::Killed => return Err(clippy_killed()),
            }
            match parse_clippy_json(repo, &stdout) {
                Ok(fs) => Ok((fs, Vec::new(), Vec::new())),
                Err(e) => Err(tool_output_error(
                    ScanTool::Clippy,
                    &stdout,
                    &stderr,
                    Some(&e),
                )),
            }
        }
        ScanTool::Eslint => {
            if selectors.is_empty() {
                return Err(tool_not_run(
                    "no eslint rule ids derived from the selection",
                ));
            }
            // Camerata auto-provisions eslint into a stable node_modules
            // workspace so the user never needs to install it manually. We use
            // the bundled flat config as the base and override individual rules
            // to "error" via `--rule`, with an explicit `--config` pointing at
            // the bundled flat config (eslint v9 flat-config style).
            //
            // `--format json` is eslint's BUILT-IN formatter, deliberately not an
            // npm formatter package: eslint resolves a non-built-in formatter name
            // relative to its own cwd, which here is the SCANNED REPO, so the
            // previous `--format @microsoft/eslint-formatter-sarif` could never
            // resolve and aborted every run with an empty stdout. See
            // [`parse_eslint_json`]'s doc comment for the full C11 post-mortem.
            // eslint runs on the pinned Node.js, and its packages install with that Node.js's npm.
            let node = tools
                .ensure_node()
                .await
                .map_err(|e| provisioning_error(ScanTool::Eslint, e))?;
            tool_provisioning::ensure_eslint_with(&tools.tooling, &tools.npm_command(&node))
                .await
                .map_err(|e| provisioning_error(ScanTool::Eslint, e))?;
            let tooling_dir = tools.tooling.clone();
            // Resolve the `eslint` symlink ONCE to the concrete generation directory and run
            // from those paths, so a re-provision swapping the link mid-run cannot affect us.
            let run_paths = tool_provisioning::eslint_run_paths(&tooling_dir)
                .await
                .map_err(|e| tool_not_run(format!("eslint workspace: {e}")))?;
            let workspace = run_paths.workspace;
            // `node <eslint.js>`, not the `.bin/eslint` launcher: the launcher finds `node`
            // through `PATH`; this names the pinned one.
            let node_str = node.node.to_string_lossy().into_owned();
            let script_str = run_paths.script.to_string_lossy().into_owned();
            let config_str = run_paths.config.to_string_lossy().into_owned();

            // Withhold any selector whose plugin package is absent — handing one
            // to `--rule` is fatal to the WHOLE invocation, not just that rule.
            // Each withheld selector becomes its own disclosed gap.
            let (runnable, unresolvable) = partition_eslint_selectors(&selectors, &workspace);
            let mut gaps: Vec<CoverageNote> = unresolvable
                .iter()
                .map(|(sel, pkg)| eslint_unresolvable_note(sel, pkg))
                .collect();
            if runnable.is_empty() {
                return Err(tool_not_run(format!(
                    "none of the {} selected eslint rule(s) could be resolved: every one needs \
                     a plugin package that is not installed in Camerata's eslint workspace",
                    selectors.len(),
                )));
            }

            // eslint follows a link to a file, so name every link in the repository as an ignore
            // pattern: a link that points outside the repository is never opened.
            let links = symlinks_under(dir);
            if links.len() > ESLINT_LINK_IGNORE_LIMIT {
                return Err(tool_not_run(format!(
                    "the repository holds {} symbolic links (limit {ESLINT_LINK_IGNORE_LIMIT}); \
                     eslint is not run because it would follow them",
                    links.len()
                )));
            }
            let args = eslint_args_ignoring_links(&config_str, &runnable, &links);
            let arg_refs: Vec<&str> = std::iter::once(script_str.as_str())
                .chain(args.iter().map(|s| s.as_str()))
                .collect();
            let (stdout, _ok, stderr) =
                run_capture_stdout_env(dir, &node_str, &arg_refs, &path_env, on_progress.as_ref())
                    .await?;
            match parse_eslint_json(repo, &stdout) {
                Ok((fs, shape)) => {
                    // "Read every file and could not parse a single one" is a
                    // zero-coverage run wearing a clean run's clothes — exit 0,
                    // valid JSON, no findings. Never leave it undisclosed.
                    if shape.read_nothing() {
                        gaps.push(CoverageNote {
                            tool_failed: false,
                            repo: None,
                            tool: ScanTool::Eslint.name().to_string(),
                            message: format!(
                                "eslint could not PARSE any of the {} file(s) it read, so none \
                                 of the {} selected rule(s) was actually evaluated — a parser \
                                 for this repo's sources is missing from Camerata's eslint \
                                 workspace. These rules enforce once wired into CI.",
                                shape.files_reported,
                                runnable.len(),
                            ),
                        });
                    }
                    let rows = keep_selected_eslint_findings(fs, &runnable);
                    if rows.iter().any(|f| f.rule_id == "prefer-const") {
                        const_declarations =
                            Some(count_const_declarations(&eslint_file_paths(&stdout)));
                    }
                    Ok((rows, gaps, Vec::new()))
                }
                Err(e) => Err(tool_output_error(
                    ScanTool::Eslint,
                    &stdout,
                    &stderr,
                    Some(&e),
                )),
            }
        }
    }
    // Apply the repo-scope filter uniformly across ALL tools (clippy, ruff,
    // eslint, semgrep).  This drops findings whose path resolves outside the
    // scanned repo — e.g. Rust stdlib paths like `/rustc/<hash>/…`, Cargo build
    // output under `target/`, generated files, and bundled dist directories.
    // The filter is pure and applied here once rather than per-parser so new
    // tool arms inherit it automatically.
    .map(|(mut findings, mut gaps, not_read)| {
        findings.retain(|f| is_in_repo_scope(dir, &f.path));
        // W21: normalise in the SAME uniform pass, for the reason the comment above gives for
        // filtering here — a new tool arm inherits it automatically instead of each parser
        // having to remember. Order matters: filter first, so `is_in_repo_scope` still sees
        // the absolute path it needs to judge whether the file is even inside the repo.
        for f in &mut findings {
            f.path = repo_relative_path(dir, &f.path);
        }
        // Last, because it reads each file under its repository path. Security rows the rule
        // texts call correct are held; the others make no row, and a note counts them.
        let corpus_rules: std::collections::HashMap<String, String> = rules
            .iter()
            .filter_map(|sr| lookup(&sr.id))
            .flat_map(|rule| {
                rule_selectors_for_tool(rule, tool)
                    .into_iter()
                    .map(|check| (check, rule.id.0.clone()))
            })
            .collect();
        let (mut findings, mut left_out) = fit_rows_to_rule_texts(dir, findings, &corpus_rules);
        if let Some(count) = const_declarations {
            findings = keep_const_rows_of_a_mixed_codebase(findings, count, &mut left_out);
        }
        gaps.extend(left_out.notes(&corpus_rules));
        (findings, gaps, not_read)
    })
}
