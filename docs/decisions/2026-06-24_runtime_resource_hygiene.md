# Runtime resource hygiene is required app behavior

**Date:** 2026-06-24
**Status:** Accepted (directive)
**Context:** A scan of the running machine found **52 orphaned `osv-scanner` processes** (from dep-audits over many days) and accumulating temp scratch on disk. The app was not reaping what it spawned or cleaning what it wrote.

## Directive

Camerata manages the full lifecycle of everything it spawns or writes, and cleans up what it is no longer actively using. This is **assumed app behavior, not optional**. Two rules (to be promoted to corpus principles so they regenerate into `CONVENTIONS.md`):

### RUNTIME-SUBPROCESS-HYGIENE-1 — Spawned subprocesses are reaped, never orphaned
Every spawned subprocess (osv-scanner, cargo/clippy/ruff/semgrep, the agent CLI, git, etc.) sets `kill_on_drop(true)` on its tokio `Command`, so a dropped / timed-out / cancelled future kills the child instead of orphaning it. Children that outlive a single await (or the embedded server itself) are tracked and killed on app shutdown. A dep-audit that times out kills `osv-scanner`; closing the app leaves no surviving child.

### RUNTIME-TEMP-HYGIENE-1 — Temp files and dirs are RAII-cleaned, never leaked
Every temp file/dir the app creates (clone dirs, scan scratch, subprocess input) uses RAII auto-cleanup (`tempfile`'s `TempDir`/`NamedTempFile`, whose `Drop` removes it) or is explicitly removed when its operation ends. Running the app repeatedly does not accumulate scratch.

## Why it was happening (root cause)

`tokio::process::Command` does **not** kill the child when its future/handle is dropped unless `.kill_on_drop(true)` is set. Survey: **45 subprocess spawn sites, only 2 set `kill_on_drop`.** So a timed-out dep-audit (the 120s `timeout()` resolves and drops the child future) leaves `osv-scanner` running forever, reparented to launchd. Same shape for temp files: created but not RAII-cleaned, so they pile up. The OS cleans neither — the app must.

## Consequences (the fix — tracked in the tech-debt issue)

1. Set `kill_on_drop(true)` at every `Command::new` spawn site (45).
2. Track long-lived / detached children and kill them on app shutdown (ties into the window-close → process-exit lifecycle work).
3. Audit the 16 tempfile/tempdir sites for RAII cleanup; convert any manual temp paths to `TempDir`.
4. Promote RUNTIME-SUBPROCESS-HYGIENE-1 + RUNTIME-TEMP-HYGIENE-1 to corpus principles and regenerate `CONVENTIONS.md` (dogfood: Camerata's own scan then enforces them).
5. Immediate: `pkill -9 -f osv-scanner` to clear the current 52 orphans (must be run in a normal terminal; the sandboxed assistant can't signal them).

## Implemented (branch: fix/resource-lifecycle, 2026-06-24)

### Step 1 — kill_on_drop(true) on every tokio Command spawn site (commit bef7942)

Set `kill_on_drop(true)` at all 29 previously-unset tokio spawn sites across 10 files.
Sites set in helpers inherit to all call sites:

| Location | What changed |
|---|---|
| `checks/subprocess.rs` | `run_with_heartbeat()` helper — covers 4 callers (fmt, clippy, test, run_command) |
| `checks/manifest_runner.rs` | `run_manifest_check()`, `check_tool_version()` |
| `server/dep_audit.rs` | osv-scanner inside 120s timeout — **the root bug** |
| `server/tool_provisioning.rs` | 9 sites: semgrep, pip, eslint, npm, osv-scanner probe, go env, go install, `interpreter_available` |
| `server/workspace.rs` | `git()` helper — covers all git ops |
| `server/scan_tools.rs` | `run_capture_stdout()` helper — both branches (None + Some) |
| `fleet/lib.rs` | `run_cargo()` |
| `intake/engine.rs` | `ClaudeLeadEngineer::evaluate()` |
| `intake/review.rs` | `ClaudeRefinementReviewer::review()` |
| `agent/lib.rs` | `stream_subprocess()` — defense-in-depth (already calls `.kill()` on stall) |

`server/llm.rs` already had `kill_on_drop` on both its sites. `std::process::Command` (sync git in tests/greenfield) not applicable.

### Step 2 — dep-audit reap test (commit ac78be1)

Added `kill_on_drop_reaps_child_on_timeout` (#[cfg(unix)]) to `dep_audit::tests`. Proves two invariants:
1. `Child::drop()` with `kill_on_drop=true` kills the process (PID gone after drop + 50ms grace).
2. `tokio::time::timeout(dur, Command::new("sleep").kill_on_drop(true).output())` is cancellable — timeout fires and does not block indefinitely on an orphaned child.
Normal-exit path verified: `kill_on_drop` is a no-op when the child exits before the future drops.

### Step 3 — detached children audit (none needed)

All `tokio::spawn` blocks in the app either (a) run complete execution flows that internally `await` every subprocess call, or (b) drain I/O pipes (not subprocess owners). No truly detached subprocess handles found. No speculative reaper built.

### Step 4 — temp-file RAII audit (commit 33a2d02)

Converted every per-session and per-run scaffold temp dir to `tempfile::TempDir` RAII.

| File | What changed |
|---|---|
| `agent/session.rs` | `prepare_session()` creates `TempDir` internally; `SessionSpawn._dir` holds it |
| `fleet/orchestrator.rs` | `prepare_orchestrator_session()` same; `OrchestratorSession._dir` |
| `fleet/lib.rs` | Two callers updated (non-tiered + tiered path); tiered path holds spawns |
| `gateway/delegate.rs` | Per-delegation `session_dir` → `TempDir` |
| `server/live_fleet.rs` | Per-run root scaffold → `TempDir` (plain + tiered) |
| `server/dev_implement_run.rs` | Manual `session_dir` removed |
| `server/update_branch_run.rs` | Manual `session_dir` removed |
| `server/investigation_run.rs` | Manual `session_dir` removed; `_session_dir` held across post-run path |
| `server/pr_resolve_run.rs` | Manual `session_dir` removed |
| `cli/build_demo.rs` | Manual session dirs removed |
| `cli/live_demo.rs` | `root` param removed from `run_one()`; sandbox (demo output) left as-is |

`tempfile` promoted from `[dev-dependencies]` to `[dependencies]` in: agent, fleet, gateway, server.

`std::process::Command` sites (non-test production code): all are instant signal probes (`kill -0`) or synchronous git ops in test helpers. None are long-running; no action required.

### Step 5 — verification (commit below)

`cargo build --workspace` clean. Tests: `camerata-server` 789 passed, `camerata-checks` all passed, `camerata-agent` 56 passed. CAMERATA_DISABLE_DEP_AUDIT=1 honored throughout.

## Residual closed (#82, 2026-12-07)

### The recount, and why `kill_on_drop(true)` fell from 53 to 45

The readiness count of 53 was taken at 28ae84fe (2026-11-30); the tree had 45 by 2cfe6da3
(2026-12-05). No site lost its flag. Every one of the eight either moved into a helper or went
away with the spawn it guarded:

| Commit | Count | What happened to the sites |
|---|---|---|
| d5915c49 (#587, pinned tools) | 53 to 47 | The semgrep `--version` probe, the `python3 -m venv` step and the `pip install` step (three sites) became one helper, `python_child` in `server/pinned_tools/semgrep.rs`. The npm install became the `NpmCommand::command` helper in `server/tool_provisioning.rs`, which now also runs the npm version probe. Four spawns were deleted with the pinned, checksummed download that replaced them: the `osv-scanner --version` probe, the two `go install` fallbacks and `interpreter_available`. The eslint probe was rewritten in place. |
| 338c139b (#587, gitoxide) | 47 to 44 | Three `git` spawns (`client_source/remote.rs`, two in `onboard.rs`) were replaced by in-process gitoxide reads. No child process is left to reap. |
| 2cfe6da3 (#741) | 44 to 45 | `first_start` in `server/pinned_tools.rs`, a new flagged probe. |

### Every production tokio spawn site

A site is a function that constructs a `tokio::process::Command`. Callers of a helper are covered
by the helper's row. The agent starts (rows 1 and 2) are left as they are for #663 and #664.

| # | Function | Child | Verdict |
|---|---|---|---|
| 1 | `agent/src/generic.rs` `build_command` | the generic agent CLI | helper: `stream_subprocess` forwards to `stream_subprocess_with_stdin` (`agent/src/lib.rs`), which sets the flag |
| 2 | `agent/src/lib.rs` `build_command` | `claude` agent | helper: `stream_subprocess_with_stdin` |
| 3 | `checks/src/manifest_runner.rs` `manifest_check_command` | `sh -c <check>` | `kill_on_drop(true)` |
| 4 | `checks/src/manifest_runner.rs` `version_probe_command` | `<tool> --version` | helper: `run_version_probe` (`checks/src/version_probe.rs`, #801), which sets the flag and gives up at its deadline |
| 5 to 8 | `checks/src/subprocess.rs` `run_command`, `run_fmt_check`, `run_clippy`, `run_test` | manifest command, cargo fmt, clippy, test | helper: `run_with_heartbeat` |
| 9 | `fleet/src/lib.rs` `run_cargo` | `cargo <sub>` | `kill_on_drop(true)` |
| 10 | `intake/src/engine.rs` `build_command` | `claude -p` planning call | `kill_on_drop(true)` |
| 11 | `intake/src/review.rs` `build_command` | `claude -p` review call | `kill_on_drop(true)` |
| 12 | `llm/src/claude_version.rs` `probe` | `claude --version` | `kill_on_drop(true)` (built from the std probe command) |
| 13 | `llm/src/llm/cli_run.rs` `build_cli_command` | `claude -p` completion | `kill_on_drop(true)`, one flag for the two `match` arms that pick the program |
| 14 | `preview/src/process.rs` `PreviewServer::spawn` | `dx serve` | owner `Drop`: `kill_on_drop(false)` on purpose; `PreviewServer`'s `Drop` sends SIGTERM first (so dx stops its own cargo and rustc children), then SIGKILL |
| 15 | `preview/src/verify.rs` `cargo_check_command` | `cargo check` | was a GAP (added 2026-07-09, after the June sweep, never flagged); `kill_on_drop(true)` now, with a failing-first test |
| 16 | `server/src/client_source/delete.rs` `machine_name` | `hostname` | `kill_on_drop(true)` |
| 17 | `server/src/dep_audit.rs` `run_dep_audit_core` | `osv-scanner` | `kill_on_drop(true)`; `kill_on_drop_reaps_child_on_timeout` proves the reap |
| 18 | `server/src/pinned_tools.rs` `first_start_within` | a fresh install's `--version` | helper: `run_version_probe` |
| 19 | `server/src/pinned_tools/semgrep.rs` `python_child` | venv, pip, semgrep probe | `kill_on_drop(true)` (helper for its three callers) |
| 20 | `server/src/report_export.rs` `run_typst_within` | `typst compile` | `kill_on_drop(true)` |
| 21 | `server/src/scan_tools/invoke.rs` `tool_process_env` | every scan tool | `kill_on_drop(true)` (helper) |
| 22 | `server/src/tool_provisioning.rs` `eslint_probe` | `eslint --version` | helper: `run_version_probe` |
| 23 | `server/src/tool_provisioning.rs` `NpmCommand::command` | `npm` | `kill_on_drop(true)` (helper) |
| 24 | `server/src/workspace.rs` `git_command` | `git` | `kill_on_drop(true)` (the crate's one way to start git) |

No production site is "awaited with no drop path": every function above that is not covered by a
helper or an owner sets the flag.

### The app's server process (a `std::process` child)

`ensure_server_running` held the spawned `camerata-server` as a bare `Child` across the health
wait, so a start given up on (its future dropped) left the server running. The exit watchdog was
detached with the app's stdout and stderr, so it could hold a test harness's output pipe after the
test ended (nextest reported `spawns_real_server_waits_healthy_and_kills_on_drop` as leaky).
`ServerGuard` now owns the child from the moment it spawns and owns the watchdog, which it reaps
once the server is gone; the watchdog's standard streams are closed. On `process::exit` the guard
never drops and the watchdog still stops the server, as before.

### The guard

`crates/test-env/tests/spawn_reap_guard/` reads every crate's source with comments and literals
masked. A production function that constructs a tokio command passes when it calls
`kill_on_drop(true)` at least once per construction; otherwise it must be on the reviewed list
(`reviewed.rs`) as a helper handoff, an owner `Drop` or one flag for several `match` arms. The
list's evidence (the helper still sets the flag, the owner still has its `Drop`) is checked on
every run. A construction is a call (`Command::new(..)`, `Command::from(..)`) or the constructor
passed as a function (`.map(tokio::process::Command::new)`).

It fails closed on a `Command` it cannot place as tokio's or std's (both imported, a glob, an
import from another crate path), on a construction outside a function, on a stale entry and on
a re-export: a `pub use` or `pub type` alias with any visibility scope (`pub(crate)`,
`pub(super)`, `pub(self)`, `pub(in path)`) that names `tokio::process` or a `Command` or
`process` module the file binds to tokio's (`pub type Launch = Command;`). A private alias is
followed inside its own file.

Test code is out of scope. Only these count as test code:

- a file under a crate's own `tests/` or `benches/` folder (one directly beside a `Cargo.toml`
  inside the workspace, not a `src/tests/` module folder);
- a file whose `#![cfg(test)]` comes before its first item (one further down belongs to an
  inline module, which stays production);
- an item under `#[cfg(test)]`, `#[test]` or `#[tokio::test]`;
- a file such an item or a test-only file declares with `mod x;`.

Only a crate's own `templates` folder is skipped as data; one anywhere else is read.

Its limits:

- It counts flags, it does not pair them with commands: a function passes when it sets
  `kill_on_drop(true)` at least as many times as it constructs commands, so two flags on one
  command cover a second, unflagged command in the same function.
- It reads a construction by the path written in front of `::new` or `::from`, so a qualified
  path (`<tokio::process::Command>::new`, `<T>::new` for a generic `T`) is not seen.
- It does not see a conversion through `.into()` (only named constructions).
- It does not follow a `#[path]` child of a test module (that file stays production, the safe
  direction).

`ARCH-RESOURCE-LIFECYCLE-1` still fires on a planted spawn without the flag in a scanned project:
`camerata-check`'s `needs_review_only_findings_pass_default_gate_but_fail_strict` plants one.

### Scratch folders

Every per-run and per-session scratch folder of the app and the engine is a `tempfile::TempDir`:
agent and orchestrator sessions, delegations, live fleet roots, the PDF export, the re-fetch
scratch clone. Three kinds are kept on purpose and are not `TempDir`:

- `engine_empty_cwd` (`api-types/src/claude_cli.rs`): one empty folder per process held in a
  static, which is never dropped, so a `TempDir` would never clean it. Nothing removed it, so one
  folder per launch piled up in the temp folder. The server now removes a gone process's at start
  (`sweep_leftover_empty_cwds`, added here with a failing-first test), beside the system prompt
  sweep.
- The demo commands' output (`live-demo` sandbox, `build-demo` and `po-demo` crates): the operator
  reads it after the run (`docs/LIVE_RUN_VERIFICATION.md` lists the sandbox afterwards).
- Tool install staging folders next to their destination, so an install can be renamed into
  place atomically: removed when the install fails, and the pinned tool installer also sweeps an
  interrupted install's staging (`sweep_stale_staging`).

## The whole process tree (#867, 2026-12-11)

`kill_on_drop(true)` kills only the direct child. Its children ran on after a stop: a manifest
check's command under `sh -c`, rustc under cargo, npm's and pip's scripts, and the tools, shells and
MCP servers the `claude` command line starts. Nothing put a child in a process group of its own, so
there was no way to reach them.

### Decision

Every production tokio child starts through one leaf crate, `camerata-process-tree`
(`crates/process-tree`): `spawn_tree`, `output_tree` and `status_tree` start it as the leader of its
own process group, and its owner, `TreeChild`, signals the whole group on every stop (a dropped
owner, `kill`, `start_kill`, `terminate`). The group signal is rustix's safe `kill_process_group`;
the workspace forbids unsafe code, and rustix was already in the lock file for the command line.

Choices made here, each open to review:

- **The tree lives as long as the command.** When the child itself ends, whatever it left in its
  group is killed too, not only on a stop. A process a command leaves behind is unowned: nothing
  waits on it and nothing stops it, and one holding an output pipe kept a wait open (the scan tools
  and the agent read stdout to its end before the wait). A process that means to outlive its parent
  leaves the group itself (`setsid`); git's detached auto maintenance does.
- **When a group id is signalled.** Before the leader is reaped the id cannot be reused. After
  the reap (round 2) a signal goes only after a probe finds the group still has members, which
  keeps the id reserved (POSIX); see "Round 2" below.
- **The exits that skip destructors stop every group.** `std::process::exit` drops no owner, so
  `stop_every_tree` (a list of live groups) runs first in the server's shutdown hook, in the stop
  listener's forced exit and in the command line's default stop. After it, a start refuses.
- **The terminal's signals.** A child in its own group no longer receives the terminal's Ctrl+C,
  SIGTERM or SIGHUP; before, those reached the whole foreground group, children included. So the
  command line takes the three over in `main` (`crates/cli/src/tree_stop.rs`): the first one kills
  every child group and exits with the shell's code. The inspection's stop listener owns the
  signals once it starts (its graceful first Ctrl+C is unchanged). SIGHUP ignored at start stays
  ignored. The server's hook handles Ctrl+C and SIGTERM; a server run by hand in a terminal that
  is closed (SIGHUP) still ends without it, as before this change for its direct children.
- **Fail closed off unix.** Without process groups a start refuses with a sentence.

### What it does not reach

- A process that leaves the group on purpose (`setsid`, a daemon).
- A SIGKILL of the engine itself: no handler runs, so the groups of its children run on. Before,
  the same SIGKILL left the direct children running too.
- The app's own server stays a `std::process` child that `ServerGuard` stops with SIGTERM first.
  The server's hook then stops every group it started; its SIGKILL escalation after two seconds
  reaches only the server.
- `std::process` children outside the guard's scope (the blocking `git` reads of tests, `pbcopy`,
  the container removal started from `Drop` on purpose).

### The guard, now

The spawn reap guard holds the new rule. A production function that builds a tokio command passes
when it starts what it builds through the tree, at least as many times as it builds, and never
with a plain `.spawn()`, `.output()` or `.status()` (tokio's own starts take no argument, so other
types' `spawn(task)` does not match). The flag alone no longer passes. A reviewed entry is a helper
(re-checked: the helper, or one function of its own file it hands on to, starts through the tree
with no plain start) or a builder (re-checked: every production caller in the workspace starts
through the tree or hands the command to a production function that does, with no plain start, and
there is at least one caller). The owner verdict (`PreviewServer`) and the one flag for several
arms (`build_cli_command`) are gone: dx serve starts through the tree and `TreeChild::terminate`
gives it SIGTERM first, and `build_cli_command` now builds one command.

New limits beside the ones above (the counting, `<T>::new`, `.into()`, `#[path]`):

- A builder caller's hand off is matched by name: a caller passes when it names any production
  function that starts through the tree.
- A plain start is matched by its text, so a function that builds a tokio command and also calls
  another type's argumentless `.output()` or `.status()` fails (the safe direction).

### Round 2: stops that reach nested trees (2026-12-12)

Review round 1 found two gaps, and the EM ruled on both.

- **A child that left its group.** A group signal does not reach a child that moved into another
  group of its session (a group leader cannot start a session of its own, but it can join an
  existing group). `kill` then waited on it for good, and the agent's stall kill with it. Every
  stop now also sends SIGKILL to the child's own pid while it is unreaped.
- **Nested trees (ruling: option b).** The lead `claude` starts the gateway as its MCP server, so
  the gateway is in the lead's group, and the gateway's delegates start in groups of their own.
  A SIGKILL to the lead's group killed the gateway before it could act, so the delegates and what
  they started ran on (this was true before #867 too). Every stop now sends the group SIGTERM
  (and SIGCONT), gives the rest of it `STOP_GRACE` (2 seconds) to end, then SIGKILL. The gateway
  stops its own trees on SIGTERM and at the end of its input (`serve_until_stopped`), with the
  shorter `NESTED_STOP_GRACE` (1 second) so it is done before the outer SIGKILL. A child that
  ends on its own gets the same for what it left behind, so a lead that dies on its own (its
  owner then ends the gateway) leaves no delegate running. Delegation is one level deep, so two
  levels cover it. Not chosen, option (a): a nested process starting its children in the
  caller's group. Stopping one delegate would then signal the group it shares with the lead and
  its sibling delegates.
- **Signalling after the reap.** The grace has to know when the rest of a group has ended.
  A probe (signal 0) counts an unreaped zombie leader as a member, so the leader is reaped first
  and the group probed after. A group id is not reused while the group has members (POSIX), so a
  signal goes only after a probe finds members, and the group is forgotten once one finds none.
  The gap: the last member ends between a probe and the next signal (at most 20 ms) and the
  system gives the same number to a new group leader in that moment. With the leader unreaped,
  as in `stop_every_tree`, the grace runs to its end.
- **Terminal prompts.** In a terminal, a child in a background group that reads `/dev/tty` is
  stopped (SIGTTIN), silently (measured under a pseudo terminal: a `read < /dev/tty` and a git
  clone that needs a password both sat in state T). Every start turns off git's and ssh's
  prompts (`GIT_TERMINAL_PROMPT=0`, `SSH_ASKPASS_REQUIRE=force` with `/usr/bin/false` as the
  askpass unless the user has one), so they fail with a sentence. A command that sets one of
  these itself keeps its value. Before #867 a command line user could answer such a prompt; now
  the credential must be stored where git and ssh find it. Not reached: another program that
  opens `/dev/tty` itself; the stop's SIGCONT lets it take the SIGTERM. Ignoring SIGTTIN in the
  child (a read then fails instead of stopping) needs an unsafe call before `exec`, which the
  workspace forbids.
- **Build daemons.** Measured: the sccache server (0.21, started by `cargo build` under
  `RUSTC_WRAPPER`) and the Gradle daemon (8.14) each call `setsid`, so neither is in the group of
  the command that started it. A tree's stop never ends a daemon another build shares.
- **Grace cost.** A stop or an exit with live children takes up to 2 seconds (1 for the gateway).
  `stop_every_tree` blocks for the whole grace while a group's leader is unreaped.
