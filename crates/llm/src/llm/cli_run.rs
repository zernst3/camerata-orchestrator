use super::*;

/// Force the `claude -p` CLI into a PURE, non-agentic, single-shot completion. The
/// orchestrator's model calls reason over the prompt and return text (JSON for the audit);
/// they must never behave like an interactive coding agent. A real run derailed once — it
/// reached for the `init` skill, entered plan mode, hunted for file tools, and tried to
/// write a CLAUDE.md instead of returning findings. The old guard (`--disallowedTools` with
/// a NAME blocklist) couldn't stop that: skills, plan-mode, and any unnamed tool slipped
/// through, and `--append-system-prompt` left the full Claude Code agent identity active.
///
/// This locks it down (verified flags, claude 2.1.x):
/// - `--tools ""` — disables ALL built-in tools (an allowlist of nothing, so future/unnamed
///   tools are covered too), not a fragile blocklist.
/// - `--disable-slash-commands` — turns off skills entirely (kills the `init` reflex).
/// - `--permission-mode dontAsk` — never prompts, never enters plan mode.
/// - `--system-prompt` (REPLACE, not append) — strips the Claude Code agent scaffolding so
///   it's a plain auditor, not a coding agent. Only set when the caller supplies one.
/// - `--strict-mcp-config` (no `--mcp-config`) — loads zero MCP servers.
///
/// Deliberately NOT `--bare`: that flag forces ANTHROPIC_API_KEY-only auth and never reads
/// OAuth/keychain, which would break the subscription-based CLI the local app relies on.
/// Strip NUL bytes from a string destined for a process argument. `std::process`
/// rejects ANY argument containing a NUL ("nul byte found in provided data"), which
/// fails the spawn for EVERY CLI completion whose assembled prompt or system prompt
/// happens to contain a stray `\0` (e.g. anywhere in the chat's big system prompt).
/// Because `complete_cli_streaming` / `harden_completion` are the shared path for all bare-LLM
/// CLI calls (chat, audit, calibration, story-authoring, decompose, escalation,
/// clarification, L3), one stray NUL would break that call app-wide. Stripping is
/// safe: a NUL carries no meaning in prompt text.
pub(crate) fn nul_safe(s: &str) -> String {
    if s.contains('\0') {
        s.replace('\0', "")
    } else {
        s.to_string()
    }
}

/// Build the `claude -p` command for one completion (everything except the spawn), so the exact
/// argument list is testable without a `claude` binary. Neither the prompt nor the system prompt is
/// in the argument list, which the OS caps (macOS `ARG_MAX`, about 1 MB) and which text carrying
/// whole documents exceeds ("Argument list too long (os error 7)"): the prompt goes to stdin and
/// the system prompt to a private file named by `--system-prompt-file`. Use [`spawn_cli`] to start
/// the call with the prompt fed; the [`CliCall`] must outlive the child (it owns that file).
pub(super) struct CliCall {
    pub(super) cmd: tokio::process::Command,
    /// The prompt to write to the child's stdin.
    pub(super) prompt: String,
    /// The system prompt's file, removed when this drops.
    pub(super) system_file: Option<camerata_api_types::claude_cli::SystemPromptFile>,
}

pub(super) fn build_cli_command(
    req: &LlmRequest,
    model: &str,
    session_id: &str,
) -> std::io::Result<CliCall> {
    // The model-input chokepoint: the prompt and the system prompt go out redacted.
    let req = crate::model_input::guarded(req);
    let req = &*req;
    // The finder's clean room may name its own `claude`; otherwise the shared lookup (the
    // `CAMERATA_CLAUDE_PROGRAM` override, then `claude` on `PATH`).
    let program: std::ffi::OsString =
        match req.room_output.as_ref().and_then(|r| r.program.as_ref()) {
            Some(program) => program.into(),
            None => camerata_api_types::claude_cli::claude_program(),
        };
    let mut cmd = tokio::process::Command::new(program);
    // The command starts through the process tree ([`spawn_cli`], #867): a dropped future
    // (timeout) kills `claude` and every tool it started instead of leaving them running.
    // stdin(piped): the prompt goes in on stdin (`claude -p` with no prompt argument reads it
    // until EOF), and `spawn_cli` closes it after the last byte. It must never be inherited:
    // `claude -p` blocks until EOF on its stdin, and the desktop app's inherited stdin is an
    // open pipe that never EOFs, so the audit once hung for minutes producing nothing.
    // The Cli backend is the SUBSCRIPTION path: it must never silently bill the API because an
    // `ANTHROPIC_API_KEY` from `.env` was inherited into this subprocess.
    camerata_api_types::claude_cli::scrub_anthropic_key_env(cmd.as_std_mut());
    cmd.stdin(std::process::Stdio::piped())
        .arg("-p")
        .arg("--model")
        .arg(model)
        .arg("--output-format")
        .arg("stream-json")
        .arg("--verbose")
        .arg("--include-partial-messages")
        .arg("--session-id")
        .arg(session_id)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    harden_completion(&mut cmd, req);
    apply_prompt_cache(cmd.as_std_mut(), req.prompt_cache);
    // The system prompt REPLACES the Claude Code scaffolding (`--system-prompt-file`, the file
    // form of `--system-prompt`, listed in `claude --help`). `req` is already the redacted copy.
    let system_file = match &req.system {
        Some(system) => {
            // Not the OS error as it comes: a missing temp directory is `NotFound`, which the
            // caller would report as a missing `claude`.
            let file = camerata_api_types::claude_cli::SystemPromptFile::create(&nul_safe(system))
                .map_err(|e| {
                    std::io::Error::other(format!("could not write the system prompt file: {e}"))
                })?;
            cmd.arg("--system-prompt-file").arg(file.path());
            Some(file)
        }
        None => None,
    };
    Ok(CliCall {
        cmd,
        prompt: nul_safe(&req.prompt),
        system_file,
    })
}

/// Tell the `claude` program what this call asks of the prompt cache. The program places its own
/// marks: on the system prompt, and after the prompt that changes each time. All a caller can
/// choose is whether it marks at all and how long the entries live; these are its documented
/// settings for that (<https://code.claude.com/docs/en/prompt-caching>). An older version that
/// does not know one ignores it.
fn apply_prompt_cache(cmd: &mut std::process::Command, cache: PromptCache) {
    match cache {
        PromptCache::Transport => {}
        PromptCache::Off => {
            cmd.env("DISABLE_PROMPT_CACHING", "1");
        }
        PromptCache::Keep(CacheTtl::FiveMinutes) => {
            cmd.env("CLAUDE_CODE_PROMPT_CACHE_TTL", "5m")
                .env("FORCE_PROMPT_CACHING_5M", "1")
                .env_remove("ENABLE_PROMPT_CACHING_1H");
        }
        PromptCache::Keep(CacheTtl::OneHour) => {
            cmd.env("CLAUDE_CODE_PROMPT_CACHE_TTL", "1h")
                .env("ENABLE_PROMPT_CACHING_1H", "1")
                .env_remove("FORCE_PROMPT_CACHING_5M");
        }
    }
}

/// Start a call built by [`build_cli_command`] and feed it the prompt on stdin. The write runs
/// on its own task (see [`camerata_api_types::claude_cli::PromptWriter`]); the caller reads how it
/// ended, and dropping it aborts it.
/// Why a retryable CLI failure is retried: an overload (the word, or a 529 or 503 in the status
/// position, see [`crate::failure::mentions_status`]) or a plain network failure.
pub(crate) fn retry_reason_of(message: &str) -> crate::retry::RetryReason {
    use crate::retry::RetryReason;
    let lower = message.to_ascii_lowercase();
    if lower.contains("overloaded") || crate::failure::mentions_status(&lower, &["529", "503"]) {
        RetryReason::Overloaded
    } else {
        RetryReason::Network
    }
}

fn spawn_cli(
    call: CliCall,
) -> std::io::Result<(
    camerata_process_tree::TreeChild,
    camerata_api_types::claude_cli::PromptWriter,
    Option<camerata_api_types::claude_cli::SystemPromptFile>,
)> {
    let CliCall {
        mut cmd,
        prompt,
        system_file,
    } = call;
    let mut child = camerata_process_tree::TreeCommand::spawn_tree(&mut cmd)?;
    let stdin = child
        .take_stdin()
        .ok_or_else(|| std::io::Error::other("the claude CLI has no stdin pipe"))?;
    let writer = camerata_api_types::claude_cli::PromptWriter::start(stdin, prompt.into_bytes());
    Ok((child, writer, system_file))
}

/// The directory a `claude -p` call runs in (and whose Claude Code session folder holds its
/// session file).
pub(super) fn spawn_dir(req: &LlmRequest) -> std::path::PathBuf {
    match &req.repo_read_dir {
        Some(dir) => dir.clone(),
        None => camerata_api_types::claude_cli::engine_empty_cwd(),
    }
}

fn harden_completion(cmd: &mut tokio::process::Command, req: &LlmRequest) {
    // Isolation first: the working directory (the repo, or an empty engine-owned one, never the
    // launcher's) and the flags that keep project settings and the operator's memory out.
    match (&req.room_output, &req.repo_read_dir) {
        (Some(_), Some(dir)) => {
            camerata_api_types::claude_cli::isolate_room_call(cmd.as_std_mut(), dir);
        }
        _ => camerata_api_types::claude_cli::isolate_claude_call(
            cmd.as_std_mut(),
            req.repo_read_dir.as_deref(),
        ),
    }
    cmd.arg("--strict-mcp-config")
        .arg("--disable-slash-commands")
        .arg("--permission-mode")
        .arg("dontAsk");
    match &req.repo_read_dir {
        // ON-DEMAND REPO READ (THE INVARIANT): the model may scan the bound repo. Swap the
        // `--tools ""` lockdown for the READ-ONLY built-ins and run WITH the repo as cwd +
        // `--add-dir`. Still non-agentic: slash-commands off, NO write/exec tool offered, so
        // this grants READ only — it cannot mutate the repo, spawn, or run shell.
        Some(dir) => {
            if let Some(room) = &req.room_output {
                // A clean room reads only inside the room: each read tool is its own value of
                // the allow list (so a room path with a space stays whole), scoped to the room.
                // Under `dontAsk` a read of any other path is refused. Then the clean-room write:
                // the room's out folder and nothing wider.
                cmd.arg("--allowedTools");
                for tool in READ_ONLY_TOOLS {
                    cmd.arg(room_read_rule(tool, &room.room_dir));
                }
                cmd.arg(room_output_rule(&room.room_dir));
            } else {
                cmd.arg("--allowedTools").arg(READ_ONLY_TOOLS.join(" "));
                // The read tools are the only ones the session has, whatever the CLI ships.
                cmd.arg("--tools").arg(READ_ONLY_TOOLS.join(","));
            }
            cmd.arg("--add-dir").arg(dir);
            if req.room_output.is_some() {
                // The set of tools a room call has is closed: these and no others, so a tool
                // the program adds later is not offered either.
                cmd.arg("--tools").arg(ROOM_TOOLS.join(","));
            }
            // MULTI-REPO READ: a project has several repos. Each OTHER project-repo clone is
            // added as its own read-only `--add-dir` so a project-level model can scan across
            // all of them. READ-only — no write/exec tool is offered either way. Skip any that
            // duplicate the cwd dir.
            // A room call never takes an extra folder: it reads the room and nothing else.
            for extra in req
                .repo_read_extra_dirs
                .iter()
                .filter(|_| req.room_output.is_none())
            {
                if extra != dir {
                    cmd.arg("--add-dir").arg(extra);
                }
            }
        }
        // Pure single-shot completion (audit / decompose / escalation / API-shaped calls):
        // disable ALL built-in tools via an allowlist of nothing (covers unnamed/future
        // tools too). Unchanged from the original hardening.
        None => {
            cmd.arg("--tools").arg("");
        }
    }
    // A clean-room call (see [`RoomOutput`]): no instruction file is read, and the tools that
    // could run code, reach the web or hand the work to another agent are denied by name. The
    // bare names `Edit` and `Write` are never denied here: a deny wins over the allow rule above.
    if req.repo_read_dir.is_some() && req.room_output.is_some() {
        cmd.env("CLAUDE_CODE_DISABLE_CLAUDE_MDS", "1");
        cmd.arg("--disallowedTools").args(ROOM_DENIED_TOOLS);
        if let Some(room) = &req.room_output {
            cmd.args(room_scratch_denials(
                &room.room_dir,
                &camerata_api_types::claude_cli::claude_temp_bases(),
            ));
        }
        // The run is bounded in turns, and keeps no session file: the transport reads its trace
        // from stdout, and a client's code is not left in the operator's session folder.
        if let Some(turns) = req.room_output.as_ref().and_then(|r| r.max_turns) {
            cmd.arg("--max-turns").arg(turns.to_string());
        }
        cmd.arg("--no-session-persistence");
    }
}

/// The only tools a clean-room call is offered (`--tools`). The transport fails a piece whose
/// stream shows a successful call to any other tool (see `TodoWrite` there, which writes
/// nothing to disk).
pub const ROOM_TOOLS: &[&str] = &["Read", "Glob", "Grep", "LS", "Write", "Edit"];

/// Tools a clean-room call never has: a shell, the web, and anything that starts another agent.
const ROOM_DENIED_TOOLS: &[&str] = &["Bash", "WebFetch", "WebSearch", "Task", "Agent"];

/// The room folder a clean-room call may write into, below the room.
const OUT_FOLDER: &str = "_camerata/out";

/// The allow rule that lets the Write tool create files under `<room_dir>/_camerata/out/`.
///
/// Claude Code checks file edits against `Edit(path)` rules, and its Write tool is one of the
/// tools they cover; a rule written `Write(path)` with a path is accepted and then never
/// matches. The path is anchored with `//` (an absolute path from the filesystem root), so the
/// rule means exactly this folder whatever the working directory is, and gitignore pattern
/// characters in the room's own path are escaped so they match themselves. With the permission
/// mode `dontAsk`, anything no rule allows is refused, so a write anywhere else (the room's
/// other files, the repository, the home folder) is denied.
pub fn room_output_rule(room_dir: &std::path::Path) -> String {
    format!("Edit(/{}/{OUT_FOLDER}/**)", escaped_room_path(room_dir))
}

/// The deny rules that take Claude Code's own temp folder away from a clean-room call. It offers
/// every session a scratch folder there and lets the agent write to it without a rule, so notes on
/// the reviewed code would stay on the disk outside the room. No documented setting turns the
/// folder off; a deny rule is checked before anything that allows, so it closes it. An `Edit`
/// rule covers the Write tool too.
///
/// A room that is itself in such a folder gets no rule at all: the rule would close the room, and
/// two of the `bases` can be names of one folder (on a Mac `/tmp` is a link to `/private/tmp`).
pub fn room_scratch_denials(
    room_dir: &std::path::Path,
    bases: &[std::path::PathBuf],
) -> Vec<String> {
    let holds_the_room = |base: &std::path::PathBuf| {
        let below = room_dir.strip_prefix(base).ok();
        let first = below.and_then(|p| p.components().next());
        first.is_some_and(|c| c.as_os_str().to_string_lossy().starts_with("claude-"))
    };
    if bases.iter().any(holds_the_room) {
        return Vec::new();
    }
    bases
        .iter()
        .map(|base| format!("Edit(/{}/claude-*/**)", escaped_room_path(base)))
        .collect()
}

/// The room's path with gitignore pattern characters escaped so they match themselves, and no
/// trailing slash.
fn escaped_room_path(room_dir: &std::path::Path) -> String {
    let mut path = String::new();
    for c in room_dir.to_string_lossy().chars() {
        if matches!(c, '\\' | '*' | '?' | '[' | ']') {
            path.push('\\');
        }
        path.push(c);
    }
    path.trim_end_matches('/').to_string()
}

/// The allow rule that lets `tool` (Read, Glob, Grep or LS) work on files under `room_dir` only.
///
/// Anchored with `//` (an absolute path from the filesystem root) like the write rule, with the
/// room path escaped the same way. Under the permission mode `dontAsk`, a call on any path no
/// rule allows is refused.
pub fn room_read_rule(tool: &str, room_dir: &std::path::Path) -> String {
    format!("{tool}(/{}/**)", escaped_room_path(room_dir))
}

/// The read-only built-in tools granted on the CLI backend when a request opts into
/// on-demand repo read ([`LlmRequest::with_repo_read`]). Read-class only: these cannot
/// mutate the repo, so they add no write path. Kept in sync with
/// `camerata_agent::READONLY_BUILTINS`.
pub const READ_ONLY_TOOLS: &[&str] = &["Read", "Glob", "Grep", "LS"];

// ── In-flight subprocess registry (shutdown hook) ──────────────────────────────
// `kill_on_drop(true)` reaps subprocesses when their future is dropped (graceful runtime
// shutdown, e.g. closing the window). But a SIGNAL-driven quit (Ctrl+C from `cargo run`,
// SIGTERM) terminates the process WITHOUT running drops, which would orphan any audit
// `claude` mid-flight. This registry lets the app's signal handler reap them explicitly.

/// PIDs of currently-running `claude` subprocesses.
fn inflight_claude() -> &'static std::sync::Mutex<std::collections::HashSet<u32>> {
    static R: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<u32>>> =
        std::sync::OnceLock::new();
    R.get_or_init(|| std::sync::Mutex::new(std::collections::HashSet::new()))
}

/// RAII guard: registers a child PID on construction, removes it on drop (every exit path
/// of the spawning function — normal completion, early bail, timeout).
struct ClaudePidGuard(u32);
impl ClaudePidGuard {
    fn new(pid: u32) -> Self {
        if let Ok(mut g) = inflight_claude().lock() {
            g.insert(pid);
        }
        Self(pid)
    }
}
impl Drop for ClaudePidGuard {
    fn drop(&mut self) {
        if let Ok(mut g) = inflight_claude().lock() {
            g.remove(&self.0);
        }
    }
}

/// Kill every in-flight `claude` subprocess. Called from the app's shutdown signal handler
/// (see `serve`) so quitting never leaves audit subprocesses running. Killing an
/// already-exited PID is a harmless no-op.
pub fn kill_inflight_claude() {
    if let Ok(g) = inflight_claude().lock() {
        for &pid in g.iter() {
            kill_pid(Some(pid));
        }
    }
    // The shutdown path ends the process with `process::exit`, which runs no destructors: the
    // in-flight calls' system prompt files (client data) are removed here, not by their guards.
    camerata_api_types::claude_cli::remove_live_system_prompts();
}

/// Best-effort SIGKILL by pid, for the shutdown hook above. The CLI timeouts below kill the
/// call's whole process group instead (`TreeChild::start_kill`, #867), and the shutdown hook's
/// caller kills every group too (`camerata_process_tree::stop_every_tree`). Killing an
/// already-exited pid is a harmless no-op.
fn kill_pid(pid: Option<u32>) {
    if let Some(pid) = pid {
        let _ = std::process::Command::new("kill")
            .arg("-9")
            .arg(pid.to_string())
            .status();
    }
}

/// Parse a duration-in-seconds env var, falling back to `default` on missing/invalid/zero
/// input. Shared by every CLI subprocess timeout knob (`CAMERATA_LLM_IDLE_SECS`,
/// `CAMERATA_CLI_TIMEOUT_SECS`) so the parse-with-fallback behavior is identical across
/// both.
pub(super) fn env_secs(var: &str, default: u64) -> std::time::Duration {
    std::time::Duration::from_secs(
        std::env::var(var)
            .ok()
            .and_then(|s| s.trim().parse::<u64>().ok())
            .filter(|n| *n > 0)
            .unwrap_or(default),
    )
}

/// The hard, overall cap on a single `claude` CLI call (spawn to exit), independent of
/// any idle/progress-based stall detection. `CAMERATA_CLI_TIMEOUT_SECS` overrides the
/// 300s default. This is the backstop for the class of "the scan silently dies" bugs: a
/// hung `claude` (stuck on an auth prompt, waiting on stdin despite the null redirect,
/// or any other wedge) must always fail loudly within a bounded time rather than hang
/// the scan forever.
fn cli_overall_timeout() -> std::time::Duration {
    env_secs("CAMERATA_CLI_TIMEOUT_SECS", 300)
}

// ── W6: heartbeat-based dual timeout for the streaming CLI reader ──────────────────────
//
// Bug this fixes: a real headless run hit "Claude CLI timed out after 300s (no output)"
// on the alternative-recommendation pass even though the pass was a long-but-LIVE call, not
// a genuine hang. Root cause was in `complete_cli_streaming`'s loop below: `overall_deadline`
// used to be a FLAT instant computed once at call start and never reset — so any call
// (however actively it was streaming content) that ran past `overall_timeout` got killed and
// reported as "(no output)", which was also simply FALSE whenever real content had been
// streaming the whole time.
//
// A LATER fix completed it: `complete_cli` — the SECOND, non-streaming CLI implementation that
// `Llm::complete` dispatched to — still used one flat `cli_overall_timeout()` window from
// spawn to exit, so the AI/semantic audit pass (a `complete` caller) kept dying exactly this
// way. It could not be heartbeated in place: it waited on `.output()`, which blocks until
// process exit and therefore offers no incremental signal to distinguish "working" from
// "wedged". It was deleted and `complete` now routes through the streaming reader with a
// discarding delta callback, so there is ONE timeout implementation for the CLI backend.
//
// Fix: two independently-tracked deadlines, extracted into a small pure/testable type so the
// timing logic is exercisable without spawning a real subprocess (see the tests below).
// - `idle`: resets ONLY on real model-content progress. Tight (120s default) — this is what
//   catches a call stuck queued/rate-limited before ever producing a token.
// - `overall`: resets on ANY streamed line at all, including non-content status/keepalive
//   events. Wider (300s default) — this is the TRUE "this process is completely silent"
//   backstop. Because it resets on any activity, a long-but-live call is never killed merely
//   for running past the nominal window; only a call that goes fully silent for that long
//   trips it, so its "(no output)" message stays accurate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum HeartbeatTimeout {
    /// No output of ANY kind (not even a keepalive/status line) for the whole `overall`
    /// window — the process is genuinely silent. Maps to the actionable "stuck on auth/
    /// input" message and a hard kill.
    Silent,
    /// Real model progress absent for the whole `idle` window — a stall before/mid
    /// generation (often rate-limiting/queueing). The process is left to `kill_on_drop`.
    Stalled,
}

/// Pure decision: given the current instant and the two independently-maintained deadlines,
/// which timeout (if either) has elapsed. `Silent` takes priority when both have (it is the
/// stronger claim — total silence, not just an absence of real progress). No I/O, no
/// `Duration` state beyond what the caller already tracks — trivially unit-testable by
/// advancing `now` without any real sleeping.
pub(super) fn check_heartbeat(
    now: tokio::time::Instant,
    idle_deadline: tokio::time::Instant,
    overall_deadline: tokio::time::Instant,
) -> Option<HeartbeatTimeout> {
    if now >= overall_deadline {
        Some(HeartbeatTimeout::Silent)
    } else if now >= idle_deadline {
        Some(HeartbeatTimeout::Stalled)
    } else {
        None
    }
}

/// Build the actionable error for a heartbeat timeout — shared by both the top-of-loop check
/// and the `tokio::time::timeout` race below so the message is identical either way.
pub(super) fn heartbeat_timeout_error(
    kind: HeartbeatTimeout,
    idle: std::time::Duration,
    overall_timeout: std::time::Duration,
) -> anyhow::Error {
    let message = match kind {
        HeartbeatTimeout::Silent => format!(
            "Claude CLI timed out after {}s (no output). The `claude` process may be \
             stuck waiting for authentication or input.",
            overall_timeout.as_secs()
        ),
        HeartbeatTimeout::Stalled => format!(
            "claude produced no model output for {}s — treating as a hang (likely \
             rate-limited/queued; set CAMERATA_LLM_IDLE_SECS to tune)",
            idle.as_secs()
        ),
    };
    // A hung process is the CLI's form of an overloaded or unreachable provider: transport,
    // and worth another attempt.
    cli_failure(
        "",
        crate::failure::FailureClass::Transport,
        true,
        message,
        None,
        "",
    )
}

/// The last lines of a CLI's stderr, scrubbed and capped, for the attempt record.
fn stderr_tail(stderr: &str) -> Option<String> {
    let lines: Vec<&str> = stderr
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    if lines.is_empty() {
        return None;
    }
    let tail = lines[lines.len().saturating_sub(5)..].join(" | ");
    Some(crate::failure::scrub_message(
        &tail,
        crate::failure::MAX_RECORD_MESSAGE_CHARS,
    ))
}

/// Streamed to the listener when the CLI is run again after an attempt that had already streamed
/// text. The text before it came from the failed attempt and is superseded by what follows, so a
/// transcript that records it shows one divider instead of two answers run together. Relocated to
/// `camerata_api_types::llm`: the cockpit reads the same marker to render it as a muted note.
pub use camerata_api_types::llm::CLI_ATTEMPT_SUPERSEDED;

/// A typed CLI failure: `message` is the text the CLI path has always returned, and the one
/// attempt record carries the exit code and the stderr tail. `retryable` says whether another
/// run could help; the retry loop in [`Llm::complete_cli_streaming`] reads it.
fn cli_failure(
    model: &str,
    class: crate::failure::FailureClass,
    retryable: bool,
    message: String,
    exit_code: Option<i32>,
    stderr: &str,
) -> anyhow::Error {
    let mut record = crate::failure::AttemptRecord::new("cli", model);
    record.message =
        crate::failure::scrub_message(&message, crate::failure::MAX_RECORD_MESSAGE_CHARS);
    record.exit_code = exit_code;
    record.stderr_tail = stderr_tail(stderr);
    let mut failure = crate::failure::LlmCallFailure::new(class, message);
    failure.retryable = retryable;
    failure.attempts = vec![record];
    anyhow::Error::new(failure)
}

/// Map a `claude` CLI spawn error to a clear, actionable message. `NotFound` gets a
/// specific message: a Finder/Dock-launched app inherits a minimal PATH that typically
/// omits Homebrew's `/opt/homebrew/bin`, so the raw OS error ("No such file or
/// directory") gives no hint that the fix is a PATH problem, not a missing install.
/// Every other spawn error names the real OS error and does not blame PATH or the install
/// (a prompt too large for the OS, a permission problem and a missing interpreter all
/// land here, and none of them is fixed by reinstalling). Pure and unit-testable in
/// isolation (no process spawn required).
pub(super) fn map_spawn_error(e: std::io::Error) -> anyhow::Error {
    if e.kind() == std::io::ErrorKind::NotFound {
        anyhow::anyhow!(
            "Claude CLI (`claude`) was not found on PATH. If you launched the app from Finder \
             or the Dock it may not inherit your shell PATH where `claude` is installed (for \
             example /opt/homebrew/bin). Launch the app from a terminal, or set this project's \
             Backend to API and add an Anthropic API key."
        )
    } else {
        anyhow::anyhow!("failed to spawn `claude` CLI: {e}")
    }
}

/// Read an already-spawned `claude --output-format stream-json` child to completion under
/// the heartbeat-based DUAL timeout (see [`check_heartbeat`]), forwarding each text delta to
/// `on_delta` and assembling the final [`LlmResponse`].
///
/// This is the SINGLE CLI completion reader. It used to be the body of
/// [`Llm::complete_cli_streaming`], with a second, separate non-streaming implementation
/// (`complete_cli`, reached from [`Llm::complete`]) waiting on `.output()` under one FLAT
/// deadline. W6 fixed the flat-deadline bug here and could not fix it there — `.output()`
/// blocks until process exit, so there is no incremental signal to heartbeat on at all — and
/// the unfixed half is what silently darkened an entire 120-rule semantic audit tier: every
/// rule recorded "timed out after 300s (no output)" while the CLI was healthy and the call
/// was simply long. Extracting the loop and routing BOTH entry points through it means one
/// timeout implementation, so that bug class cannot recur on half of it.
///
/// Standalone from any `claude`-specific spawn setup so it is exercisable in a unit test
/// against ANY child process that writes stream-json lines, not just a live `claude` CLI.
#[cfg(test)]
pub(super) async fn read_cli_stream(
    child: camerata_process_tree::TreeChild,
    model: &str,
    idle: std::time::Duration,
    overall_timeout: std::time::Duration,
    on_delta: &mut (dyn FnMut(&str) + Send),
) -> anyhow::Result<LlmResponse> {
    read_cli_stream_capturing(child, model, idle, overall_timeout, on_delta, None, None).await
}

/// [`read_cli_stream`] that also hands every record of the stream except the partial-message
/// events (the assistant and user records with their tool calls and results, the system records
/// and the final result) to `capture`, as the raw line, in order. The record is handed over as it
/// arrives, so a call that is later killed or abandoned has still left what it printed.
///
/// `progress`, when given, is told every time the stream shows the model at work: the same
/// records that restart the idle window below (#984, [`crate::turn_progress`]).
pub(super) async fn read_cli_stream_capturing(
    mut child: camerata_process_tree::TreeChild,
    model: &str,
    idle: std::time::Duration,
    overall_timeout: std::time::Duration,
    on_delta: &mut (dyn FnMut(&str) + Send),
    mut capture: Option<&mut (dyn FnMut(&str) + Send)>,
    progress: Option<&crate::turn_progress::TurnProgress>,
) -> anyhow::Result<LlmResponse> {
    use tokio::io::AsyncBufReadExt;
    let stdout = child
        .take_stdout()
        .ok_or_else(|| anyhow::anyhow!("claude CLI produced no stdout pipe"))?;
    // CRITICAL: drain stderr CONCURRENTLY. `--verbose` makes `claude` write a lot to
    // stderr; if we only read stdout, stderr's OS pipe buffer (~64KB) fills, the
    // subprocess BLOCKS on its next stderr write, stops producing stdout, and this
    // read loop hangs forever (observed: an 8-minute hang after a few tokens). A
    // spawned reader keeps stderr flowing so stdout never stalls.
    let stderr_task = child.take_stderr().map(|stderr| {
        tokio::spawn(async move {
            use tokio::io::AsyncReadExt;
            let mut s = String::new();
            let _ = tokio::io::BufReader::new(stderr)
                .read_to_string(&mut s)
                .await;
            s
        })
    });
    let mut lines = tokio::io::BufReader::new(stdout).lines();

    let mut overall_deadline = tokio::time::Instant::now() + overall_timeout;
    let mut full = String::new();
    let mut cost = None;
    let mut usage_in = None;
    let mut usage_out = None;
    let mut usage_cache_read = 0u64;
    let mut usage_cache_creation = 0u64;
    // The part of the cache writes billed at the 1-hour rate, when the result splits them.
    let mut usage_cache_creation_1h: Option<u64> = None;
    // The model the CLI says answered (see [`LlmResponse::reported_model`]).
    let mut reported_model: Option<String> = None;
    // An in-band failure reported by the final `result` event, paired with whether it is
    // UNCONDITIONALLY fatal. See the `result` arm and the post-loop check below.
    let mut result_failure: Option<(anyhow::Error, bool)> = None;
    let mut deadline = tokio::time::Instant::now() + idle;
    loop {
        let now = tokio::time::Instant::now();
        if let Some(kind) = check_heartbeat(now, deadline, overall_deadline) {
            if kind == HeartbeatTimeout::Silent {
                let _ = child.start_kill();
            }
            return Err(heartbeat_timeout_error(kind, idle, overall_timeout));
        }
        let remaining = std::cmp::min(deadline, overall_deadline) - now;
        match tokio::time::timeout(remaining, lines.next_line()).await {
            Err(_) => {
                // Re-check which specific deadline actually elapsed (the race above only
                // tells us SOME timeout fired) so the message matches the real cause.
                let now = tokio::time::Instant::now();
                let kind = check_heartbeat(now, deadline, overall_deadline)
                    .unwrap_or(HeartbeatTimeout::Stalled);
                if kind == HeartbeatTimeout::Silent {
                    let _ = child.start_kill();
                }
                return Err(heartbeat_timeout_error(kind, idle, overall_timeout));
            }
            Ok(Ok(None)) => break, // EOF — the process finished
            Ok(Err(e)) => {
                return Err(cli_failure(
                    model,
                    crate::failure::FailureClass::Transport,
                    true,
                    format!("reading claude stdout: {e}"),
                    None,
                    "",
                ))
            }
            Ok(Ok(Some(line))) => {
                // W6: ANY line at all — even one that fails to parse below, or a plain
                // status/keepalive event — is proof the process is alive and writing, so
                // it resets the SILENT backstop unconditionally. Only real model progress
                // (below) resets the tighter stall window.
                overall_deadline = tokio::time::Instant::now() + overall_timeout;
                let Ok(v) = serde_json::from_str::<serde_json::Value>(&line) else {
                    continue;
                };
                if v["type"].as_str() != Some("stream_event") {
                    if let Some(capture) = capture.as_deref_mut() {
                        capture(&line);
                    }
                }
                // Real model progress extends the deadline; status/keepalive lines do not.
                let mut progressed = false;
                match v["type"].as_str() {
                    Some("stream_event") => {
                        let ev = &v["event"];
                        // Any of these mean the model is actively responding.
                        if ev["type"]
                            .as_str()
                            .is_some_and(crate::turn_progress::is_content_event)
                        {
                            progressed = true;
                        }
                        if ev["type"] == "message_start" {
                            note_reported_model(
                                &mut reported_model,
                                ev["message"]["model"].as_str(),
                            );
                        }
                        if ev["type"] == "content_block_delta"
                            && ev["delta"]["type"] == "text_delta"
                        {
                            if let Some(t) = ev["delta"]["text"].as_str() {
                                full.push_str(t);
                                on_delta(t);
                            }
                        }
                    }
                    Some("assistant") => {
                        progressed = true;
                        note_reported_model(&mut reported_model, v["message"]["model"].as_str());
                    }
                    Some("result") => {
                        progressed = true;
                        // Apply the SAME in-band failure policy the non-streaming CLI
                        // path enforced via `cli_result_text` before it was collapsed into
                        // this one. The CLI can exit 0 and still report failure through
                        // `is_error:true` (execution error, max-turns abort) or omit
                        // `result` entirely; accepting either as a successful empty
                        // completion is what turns a backend failure into a silent
                        // low-quality result — the precise class of bug this whole change
                        // exists to close.
                        match cli_result_text(&v) {
                            Ok(r) => {
                                // A later, healthy `result` event supersedes an earlier
                                // failed one (the stream is not contractually limited to a
                                // single `result`), so clear any recorded failure.
                                result_failure = None;
                                if !r.is_empty() {
                                    full = r.to_string();
                                }
                            }
                            Err(e) => {
                                // `is_error:true` is an EXPLICIT failure signal from the
                                // CLI, so it is fatal no matter what was streamed. A merely
                                // ABSENT `result` field is weaker evidence: when real
                                // content already streamed, that content IS the answer, so
                                // defer to the SALVAGE rule below rather than discard it.
                                let fatal = v["is_error"].as_bool() == Some(true) || is_refusal(&e);
                                result_failure = Some((e, fatal));
                            }
                        }
                        cost = v["total_cost_usd"].as_f64();
                        // The result keys its usage by the model that ran: the fallback when no
                        // message event named one.
                        if reported_model.is_none() {
                            if let Some(usage) = v["modelUsage"].as_object() {
                                let mut ids: Vec<&str> = usage.keys().map(String::as_str).collect();
                                ids.sort_unstable();
                                note_reported_model(&mut reported_model, Some(&ids.join(", ")));
                            }
                        }
                        let (i, o, cr, cc) = usage_tokens(&v["usage"]);
                        usage_in = i.or(usage_in);
                        usage_out = o.or(usage_out);
                        // Accumulate cache token breakdowns (they may appear in multiple
                        // stream events; take the max to avoid double-counting).
                        usage_cache_read = usage_cache_read.max(cr);
                        usage_cache_creation = usage_cache_creation.max(cc);
                        usage_cache_creation_1h = v["usage"]["cache_creation"]
                            ["ephemeral_1h_input_tokens"]
                            .as_u64()
                            .or(usage_cache_creation_1h);
                    }
                    _ => {}
                }
                if progressed {
                    deadline = tokio::time::Instant::now() + idle;
                    // The watcher hears the same progress the idle window does (#984).
                    if let Some(progress) = progress {
                        progress.note();
                    }
                }
            }
        }
    }
    let status = child.wait().await?;
    let stderr_text = match stderr_task {
        Some(t) => t.await.unwrap_or_default(),
        None => String::new(),
    };
    if let Some((e, fatal)) = result_failure {
        if fatal || full.trim().is_empty() {
            // A refusal keeps its own type (callers react to it); any other in-band failure is
            // classified from its text, so an overloaded or rate-limited answer is retried and
            // a login or billing failure is not.
            if is_refusal(&e) {
                return Err(e);
            }
            let message = e.to_string();
            let (class, retryable) = crate::failure::classify_text(&message);
            return Err(cli_failure(
                model,
                class,
                retryable,
                message,
                status.code(),
                &stderr_text,
            ));
        }
    }
    // SALVAGE: if the process exited non-zero (e.g. SIGKILL from a timeout, or an
    // external kill) but it already streamed a usable response, RETURN that text rather
    // than discarding it. The model's work is in `full`; throwing it away on a late
    // interruption is what made a fully-streamed audit collapse to "0/3 findings".
    // Only fail when there's genuinely nothing to salvage.
    if !status.success() && full.trim().is_empty() {
        // Nothing streamed and the process died: transport, retried, unless its stderr says the
        // login or the account is the problem.
        let (class, retryable) = match crate::failure::classify_text(&stderr_text) {
            (crate::failure::FailureClass::AuthOrBilling, _) => {
                (crate::failure::FailureClass::AuthOrBilling, false)
            }
            _ => (crate::failure::FailureClass::Transport, true),
        };
        return Err(cli_failure(
            model,
            class,
            retryable,
            format!(
                "claude CLI (stream) exited {status}: {}",
                stderr_text.trim()
            ),
            status.code(),
            &stderr_text,
        ));
    }
    let modeled_cost = modeled_cli_cost(
        model,
        reported_model.as_deref(),
        &CallUsage {
            input: usage_in,
            output: usage_out,
            cache_read: usage_cache_read,
            cache_creation: usage_cache_creation,
            cache_creation_1h: usage_cache_creation_1h,
        },
    );
    Ok(LlmResponse {
        reported_model,
        cli_cost_usd: cost,
        elapsed_ms: None,
        text: full,
        model: model.to_string(),
        backend: "cli".to_string(),
        // Priced by the engine from the tokens; the CLI's own figure is the fallback only when
        // the call cannot be priced (see `modeled_cli_cost`).
        cost_usd: modeled_cost.or(cost),
        input_tokens: usage_in,
        output_tokens: usage_out,
        cache_read_input_tokens: usage_cache_read,
        cache_creation_input_tokens: usage_cache_creation,
        or_cache_discount: None,
        truncated: false,
    })
}

/// The cost of a CLI call from its token counts, at the engine's own list prices.
///
/// The CLI's `total_cost_usd` prices a model id it does not know at a default (Opus-class) rate,
/// so a Haiku 5.5 call looked like Opus. The rate here is the model that answered (`reported`,
/// when it names exactly one priced model), else the one that was requested. `None` when neither
/// is priced or a token count is missing; the caller then keeps the CLI's figure rather than
/// leave the call without a cost (a spend limit that cannot cost a call admits nothing more).
fn modeled_cli_cost(requested: &str, reported: Option<&str>, usage: &CallUsage) -> Option<f64> {
    // Real-time subscription calls write the 5-minute cache unless the result says otherwise.
    let basis = PriceBasis {
        batch: false,
        cache_ttl: CacheTtl::FiveMinutes,
    };
    reported
        .and_then(|id| usage_cost_usd(id, usage, basis))
        .or_else(|| usage_cost_usd(requested, usage, basis))
}

/// Keep the first model id the CLI names (later events repeat it); blank names are ignored.
fn note_reported_model(slot: &mut Option<String>, id: Option<&str>) {
    if slot.is_none() {
        if let Some(id) = id.map(str::trim).filter(|id| !id.is_empty()) {
            *slot = Some(id.to_string());
        }
    }
}

/// Extract the completion text from a `claude -p --output-format json` object, treating an
/// in-band failure as an error. The CLI can exit 0 yet report a failure via `is_error:true`
/// (execution error, max-turns abort, etc.) or omit `result` entirely; accepting that as a
/// successful empty completion masks a backend failure as a low-quality result, so bail.
pub(super) fn cli_result_text(v: &serde_json::Value) -> anyhow::Result<&str> {
    // The CLI's `result` event carries the final `stop_reason` of the run. A model REFUSAL
    // can arrive with `is_error:false` and prose in `result`, which would parse as a clean
    // "no findings" pass; the explicit stop reason is the signal (no text heuristic).
    if v["stop_reason"].as_str() == Some("refusal") {
        return Err(anyhow::Error::new(ModelRefusal { billed: None }));
    }
    if v["is_error"].as_bool() == Some(true) {
        anyhow::bail!(
            "claude CLI returned is_error=true (subtype {}): {}",
            v["subtype"].as_str().unwrap_or("unknown"),
            v["result"].as_str().unwrap_or("<no result>")
        );
    }
    v["result"].as_str().ok_or_else(|| {
        anyhow::anyhow!(
            "claude CLI JSON has no `result` field (subtype {})",
            v["subtype"].as_str().unwrap_or("unknown")
        )
    })
}

impl Llm {
    /// THE CLI completion path — a PURE text completion, not an agentic loop. The audit
    /// hands the model the whole code digest in the prompt, so it must NOT load MCP servers
    /// (the GitHub MCP), spawn sub-agents (Task/Explore), or touch the filesystem — that was
    /// wasteful, slow, and muddied the output. `--strict-mcp-config` with no `--mcp-config`
    /// loads no MCP servers; [`harden_completion`] forbids every built-in so the model can
    /// only reason over the prompt and answer.
    ///
    /// `--output-format stream-json --include-partial-messages`: reads stdout line-by-line
    /// under the heartbeat dual timeout ([`read_cli_stream`]), calls `on_delta` with each
    /// `content_block_delta` text chunk (so the UI shows the model writing), and captures
    /// the final `result` event.
    ///
    /// This is now the ONLY CLI implementation. [`Llm::complete`] used to run a separate
    /// non-streaming `complete_cli` under a FLAT overall deadline, which is why W6's
    /// heartbeat fix covered only half the callers and the semantic audit pass (a `complete`
    /// caller) kept being killed mid-work. Non-streaming callers now come through here with
    /// a discarding `on_delta`.
    pub(super) async fn complete_cli_streaming(
        &self,
        req: &LlmRequest,
        model: &str,
        on_delta: &mut (dyn FnMut(&str) + Send),
    ) -> anyhow::Result<LlmResponse> {
        // The streaming callback is shared by every attempt, so it sits behind an async mutex the
        // attempt closure locks; one attempt runs at a time.
        let on_delta = tokio::sync::Mutex::new(on_delta);
        // Whether the attempt that just ran streamed any text. A retry then tells the listener
        // that text is superseded, so a live transcript never shows two answers run together.
        let streamed = std::sync::atomic::AtomicBool::new(false);
        let outcome = crate::retry::drive(self.sleeper(), |attempt| {
            let on_delta = &on_delta;
            let streamed = &streamed;
            async move {
                let mut guard = on_delta.lock().await;
                if attempt > 0 && streamed.swap(false, std::sync::atomic::Ordering::SeqCst) {
                    (**guard)(CLI_ATTEMPT_SUPERSEDED);
                }
                let mut counted = |text: &str| {
                    if !text.is_empty() {
                        streamed.store(true, std::sync::atomic::Ordering::SeqCst);
                    }
                    (**guard)(text);
                };
                self.cli_attempt(req, model, &mut counted).await
            }
        })
        .await;
        match outcome {
            Ok((resp, _trail)) => Ok(resp),
            Err((last, trail)) => Err(with_full_trail(last, trail)),
        }
    }

    /// ONE spawn-and-read of the `claude` CLI, reported as a retry [`crate::retry::Step`]: a
    /// missing binary or a failure waiting cannot fix stops the loop, a transport-class failure
    /// (a non-zero exit with nothing streamed, a timeout, an overloaded or rate-limited answer)
    /// asks for another run.
    async fn cli_attempt(
        &self,
        req: &LlmRequest,
        model: &str,
        on_delta: &mut (dyn FnMut(&str) + Send),
    ) -> crate::retry::Step<LlmResponse, anyhow::Error> {
        use crate::retry::Step;
        // Tag the call with an id of OUR choosing and record it BEFORE the spawn: a call that
        // times out or is killed has still written (part of) a session file, and "delete the
        // client's source" must be able to find it. Every attempt is its own session.
        let session_id = new_session_id();
        // The call stays in flight on its list until the end of this attempt, when its process
        // has exited or been killed (#1000): a delete of the list waits for it, so the session
        // file the process writes is never left behind a removed list. Declared before the child
        // so it is dropped after it.
        let mut _in_flight = None;
        if let Some(sink) = &self.sessions {
            let cwd = spawn_dir(req);
            // On the run's list on disk before the call is made (#889): when it cannot be
            // written the call does not go, because a session file nobody can find would
            // outlive "Delete source".
            match sink.try_record(ModelSession {
                session_id: session_id.clone(),
                cwd: cwd.to_string_lossy().into_owned(),
                created_at: now_rfc3339(),
            }) {
                Ok(call) => _in_flight = Some(call),
                Err(why) => {
                    // A list being deleted (#1000) needs only a second try once the delete has
                    // finished; any other cause needs the state folder made writable first.
                    let message = format!(
                        "This call was not made: {why}. Nothing was sent to the model. {}",
                        why.next_step()
                    );
                    let err = cli_failure(
                        model,
                        crate::failure::FailureClass::Io,
                        false,
                        message,
                        None,
                        "",
                    );
                    let record = crate::failure::call_failure_of(&err)
                        .and_then(|f| f.attempts.first().cloned())
                        .unwrap_or_default();
                    return Step::Stop { record, last: err };
                }
            }
        }
        // Held to the end of this attempt (success, error, timeout, kill): the system prompt's
        // file goes with it, and so does the stdin writer if the call ends before it does.
        let (child, writer, _system_file) =
            match build_cli_command(req, model, &session_id).and_then(spawn_cli) {
                Ok(parts) => parts,
                Err(e) => {
                    // A missing binary means no provider can be reached at all, so it stops the run;
                    // any other spawn failure is local.
                    let class = if e.kind() == std::io::ErrorKind::NotFound {
                        crate::failure::FailureClass::AuthOrBilling
                    } else {
                        crate::failure::FailureClass::Io
                    };
                    let message = map_spawn_error(e).to_string();
                    let err = cli_failure(model, class, false, message, None, "");
                    let record = crate::failure::call_failure_of(&err)
                        .and_then(|f| f.attempts.first().cloned())
                        .unwrap_or_default();
                    return Step::Stop { record, last: err };
                }
            };
        // Track the PID for the shutdown hook; the guard untracks on every exit path.
        let _pid_guard = child.id().map(ClaudePidGuard::new);

        // PROGRESS/STALL timeout, not a total-time cap: the wall-clock allowed since the
        // last sign of the model actually RESPONDING. It resets only on real progress
        // (message/content events), NOT on `system`/`status`/`rate_limit` keepalive lines —
        // those keep arriving while a call is queued/throttled BEFORE the first token, and
        // resetting on them was why a stalled call ran for minutes without tripping. A
        // legitimate large scan keeps emitting content and never trips; a call stuck before
        // (or mid) generation does. `CAMERATA_LLM_IDLE_SECS` overrides the 120s default.
        let idle = env_secs("CAMERATA_LLM_IDLE_SECS", 120);
        // W6: the "genuinely silent" backstop, independent of the idle/progress detector
        // above — see the `check_heartbeat`/`HeartbeatTimeout` doc comments for the full
        // rationale. `CAMERATA_CLI_TIMEOUT_SECS` overrides the 300s default. Unlike before,
        // this deadline is RESET on any streamed line, not just once at call start, so a
        // long-but-live call is never killed merely for running past this window.
        let overall_timeout = cli_overall_timeout();

        // A sink that keeps the stream gets each record as it arrives (see
        // [`SessionSink::with_stream_capture`]); everyone else reads exactly as before.
        let capture_sink = self.sessions.as_ref().filter(|s| s.captures_streams());
        let mut keep = |line: &str| {
            if let Some(sink) = capture_sink {
                sink.record_stream_line(&session_id, line);
            }
        };
        let capture: Option<&mut (dyn FnMut(&str) + Send)> = if capture_sink.is_some() {
            Some(&mut keep)
        } else {
            None
        };
        match read_cli_stream_capturing(
            child,
            model,
            idle,
            overall_timeout,
            on_delta,
            capture,
            self.turn_progress(),
        )
        .await
        {
            Ok(resp) => {
                // The answer to a prompt that did not reach the child whole is not the answer: a
                // write failure, a broken pipe (the child closing its input early) included,
                // fails the call, and is logged.
                if let Err(e) = writer.finish().await {
                    tracing::warn!("writing the prompt to the claude CLI failed: {e}");
                    let message = format!("writing the prompt to the claude CLI failed: {e}");
                    let err = cli_failure(
                        model,
                        crate::failure::FailureClass::Io,
                        false,
                        message,
                        None,
                        "",
                    );
                    let record = crate::failure::call_failure_of(&err)
                        .and_then(|f| f.attempts.first().cloned())
                        .unwrap_or_default();
                    return Step::Stop { record, last: err };
                }
                Step::Done(resp)
            }
            Err(e) => {
                let Some(failure) = crate::failure::call_failure_of(&e) else {
                    // A refusal or an error nobody typed: not worth another run.
                    let mut record = crate::failure::AttemptRecord::new("cli", model);
                    record.message = crate::failure::scrub_message(
                        &e.to_string(),
                        crate::failure::MAX_RECORD_MESSAGE_CHARS,
                    );
                    return Step::Stop { record, last: e };
                };
                let mut record = failure.attempts.first().cloned().unwrap_or_default();
                if record.model.is_empty() {
                    record.model = model.to_string();
                }
                if failure.retryable {
                    let reason = retry_reason_of(&failure.message);
                    Step::Retry {
                        reason,
                        retry_after: None,
                        record,
                        last: e,
                    }
                } else {
                    Step::Stop { record, last: e }
                }
            }
        }
    }
}
