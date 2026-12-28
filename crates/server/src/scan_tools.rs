//! Scan-time deterministic PREVIEW pass (CI-security Part B).
//!
//! At onboarding scan, for each SELECTED mechanical rule that can run locally,
//! Camerata runs the rule's underlying tool ITSELF with a Camerata-supplied
//! config that enables exactly those rules, parses the output, and folds the
//! findings into triage as **preview findings**. This works EVEN IF the rule is
//! not yet wired into the repo's gate — you select it, you see findings.
//!
//! # Why preview is decoupled from the gate
//!
//! The repo is the source of truth for the GATE (layer-2/3, authoritative,
//! repo-pinned, no drift). The SCAN is an advisory preview — so it does NOT need
//! to be repo-sourced. A preview finding is NOT enforcement: the CI story still
//! must wire the rule for the gate to block on it. See
//! `docs/decisions/2026-06-22_ci_security_rules_and_scan_time_preview.md` and
//! `docs/decisions/2026-06-22_ci_scan_preview_partB.md`.
//!
//! # Deterministic, not AI
//!
//! These findings carry STABLE rule-ids (the tool's own ids), so triage treats
//! them like the deterministic floor — NOT the AI-advisory bucket. They stay OUT
//! of the LLM review entirely (no tokens). The mechanical/CI rules are already
//! dropped from the AI scan; this pass runs the deterministic tool for them.
//!
//! # The one exception
//!
//! `layer3_only` rules (CodeQL — heavy whole-program DB build) and the paid cloud
//! tiers are story-only: they NEVER preview. The caller excludes them before
//! calling [`run_scan_tools`]; this module also defends against them.
//!
//! # Honesty stance (no false clean)
//!
//! Mirrors the layer-2 runners' fail-closed posture, adapted for an ADVISORY
//! pass: a missing tool or an unrunnable rule must NEVER be reported as a clean
//! preview. Instead the pass emits a benign NOTE finding (a tool that failed says so; a rule
//! no tool checks and no ledger entry shows as run is named in an "unrouted" note). A preview uses Camerata's tool version, which may differ
//! from what the repo eventually pins — the preview is indicative, the gate is
//! authoritative.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use camerata_agent::{spawn_mtime_probe, HeartbeatFn, MTIME_PROBE_INTERVAL};

use crate::onboard::{CoverageNote, Finding, SelectedRule};
use crate::tool_provisioning;
use camerata_rules::Rule;

pub(crate) mod code_line;
mod eslint;
mod invoke;
mod languages;
mod parsers;
mod routing;
mod rule_text;
mod semgrep_gaps;
mod semgrep_reach;
mod semgrep_run;

pub use eslint::*;
pub use invoke::*;
pub use languages::*;
pub use parsers::*;
pub use routing::*;
pub(crate) use rule_text::*;
#[cfg(test)]
pub(crate) use semgrep_gaps::notes_for_test as semgrep_notes_for_test;
pub(crate) use semgrep_gaps::{
    id_of_bundled, unfinished_checks_of, unfinished_reason, FILE_LISTS as UNFINISHED_FILE_LISTS,
    FILE_LIST_ENDS as UNFINISHED_FILE_LIST_ENDS, UNFINISHED_CHECK_NOTE_TOOL,
};

/// The deterministic tools the scan preview can drive. Each maps to a known
/// invocation + output parser. Tools we don't fully wire degrade gracefully (a
/// NOTE finding), they don't silently vanish.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ScanTool {
    /// Rust — `cargo clippy --message-format=json` with `-W <lint>` per rule.
    Clippy,
    /// Python — `ruff check --output-format json --select <code>`.
    Ruff,
    /// JS/TS — `eslint` with a SARIF formatter, rules forced on via `--rule`.
    Eslint,
    /// Polyglot — `semgrep --sarif --config <config>`.
    Semgrep,
}

impl ScanTool {
    /// The lowercase tool name carried on a preview finding's `preview_tool`.
    pub fn name(self) -> &'static str {
        match self {
            ScanTool::Clippy => "clippy",
            ScanTool::Ruff => "ruff",
            ScanTool::Eslint => "eslint",
            ScanTool::Semgrep => "semgrep",
        }
    }

    /// True when running this tool executes code the scanned repository controls, so a client
    /// engagement skips it unless the operator opted in ([`crate::client_lock`]).
    ///
    /// - `cargo clippy` COMPILES the crate: that runs the repository's `build.rs` scripts and
    ///   procedural macros, and honours its `.cargo/config.toml` (a `rustc-wrapper` there is a
    ///   command of the repository's choosing). True.
    /// - `ruff` and `semgrep` read the source as data, with Camerata's own rule selection and
    ///   bundled rules. False.
    /// - `eslint` runs with an explicit `--config` pointing at Camerata's bundled flat config
    ///   ([`eslint_args`]), which turns off eslint's lookup of the repository's own
    ///   `eslint.config.*` (JavaScript that would otherwise be imported), and resolves plugins
    ///   and parsers from Camerata's provisioned workspace. False.
    pub fn executes_repo_code(self) -> bool {
        matches!(self, ScanTool::Clippy)
    }
}

/// Run the SCAN-TIME deterministic preview pass for ONE repo: group the selected
/// mechanical rules by tool, run each tool ONCE with a Camerata-supplied config
/// enabling exactly those rules, parse the output into preview findings, and
/// return them. Graceful throughout: a missing tool / unparseable output yields a
/// benign NOTE finding, never a false clean.
///
/// `repo` is the `owner/repo` spec (tagged onto each finding); `dir` is the local
/// working tree. `selected` is the SELECTED set (the caller passes the mechanical
/// scan-runnable subset — but this fn re-checks `is_ci_enforced` + `layer3_only`
/// defensively via [`group_by_tool`]).
///
/// `present_languages` — when `Some`, stack-gates each tool: a tool whose required
/// language is absent is omitted from the run AND from the pre-declared count (so
/// a Rust-only repo never runs eslint, even if a JS rule was selected). When `None`,
/// no gating (all tools run). Callers should pass
/// `Some(&languages_from_files(&files))` for the repo's actual file set.
///
/// `progress` — when `Some`, the pass reports PER-TOOL progress into the job
/// (`(store, job_id)`): each tool registers (`starting`), is marked `running` before
/// it executes, and `done` with its findings count when it finishes — mirroring how the
/// AI passes stream progress. `None` runs silently (the synchronous path that has no job).
///
/// Returns `(findings, coverage_notes, attempted_tools, left_out)`. `left_out` is every file that a
/// tool did not read because it took too long. `attempted_tools` is the set
/// of tool names THIS call actually invoked (i.e. `by_tool`'s keys, computed before any
/// tool runs) — regardless of whether each one then succeeded or failed. A caller
/// (`merge_scan_preview` / `reconcile_external_tool_ledger`) needs this to distinguish
/// "the tool ran and genuinely found nothing" (ran = true) from "the tool was never
/// even invoked this scan" (ran = false + disclosure) — a distinction a `CoverageNote`
/// alone cannot make, since a tool nothing routed to emits no note at all (see
/// [`tool_for_rule`]'s doc comment for the exact wiring gap this closes).
#[allow(clippy::too_many_arguments)] // one scan pass's inputs, read in the order the pass uses them
pub async fn run_scan_tools<'r>(
    repo: &str,
    dir: &Path,
    selected: &[SelectedRule],
    lookup: &(dyn Fn(&str) -> Option<&'r Rule> + Send + Sync),
    present_languages: Option<&HashSet<String>>,
    progress: Option<(&crate::jobs::JobStore, &str)>,
    // Whether a tool that executes the repository's code may run (see
    // [`ScanTool::executes_repo_code`]). A skipped tool still counts as attempted and is
    // disclosed with a note keyed by its own name, so the ledger records it as not run.
    tooling: crate::client_lock::ClientTooling,
    // True when the scan covers more than one repo. The job's tool progress is then keyed by
    // repo and tool, so one repo's result for a tool is never written over another's.
    multi_repo: bool,
    // Where the pinned tools live and where a missing one is downloaded from.
    tools: &crate::pinned_tools::ToolEnv,
) -> Result<ScanToolsOutcome, ToolProvisioningStop> {
    run_scan_tools_telling(
        repo,
        dir,
        selected,
        lookup,
        present_languages,
        progress,
        tooling,
        multi_repo,
        tools,
        None,
    )
    .await
}

/// Told the rows of each tool as it ends, so the live view can show them.
pub type RowsOfTool<'a> = &'a (dyn Fn(&[Finding]) + Send + Sync);

/// [`run_scan_tools`], which also hands the rows of each tool to `on_rows` when that tool ends.
#[allow(clippy::too_many_arguments)] // the pass's inputs, and who is told its rows
pub async fn run_scan_tools_telling<'r>(
    repo: &str,
    dir: &Path,
    selected: &[SelectedRule],
    lookup: &(dyn Fn(&str) -> Option<&'r Rule> + Send + Sync),
    present_languages: Option<&HashSet<String>>,
    progress: Option<(&crate::jobs::JobStore, &str)>,
    tooling: crate::client_lock::ClientTooling,
    multi_repo: bool,
    tools: &crate::pinned_tools::ToolEnv,
    on_rows: Option<RowsOfTool<'_>>,
) -> Result<ScanToolsOutcome, ToolProvisioningStop> {
    let progress_key = |tool: &str| crate::jobs::progress_tool_key(repo, tool, multi_repo);
    let (by_tool, ungrouped) = group_by_tool(selected, lookup, present_languages);
    let attempted: HashSet<&'static str> = by_tool.keys().map(|t| t.name()).collect();
    let mut findings = Vec::new();
    let mut coverage_notes: Vec<CoverageNote> = Vec::new();
    let mut left_out = Vec::new();

    // Pre-register every tool we know we'll drive so the progress denominator is accurate
    // from the start (the UI shows the full set of tools queued, not one-at-a-time growth).
    if let Some((jstore, jid)) = progress {
        for tool in by_tool.keys() {
            jstore.det_register_tool(jid, &progress_key(tool.name()));
        }
        if !ungrouped.is_empty() {
            jstore.det_register_tool(jid, &progress_key("unrouted"));
        }
    }

    // Note any selected mechanical rule we couldn't route to a driven tool, so a
    // preview gap is visible rather than a silent clean.
    if let Some((jstore, jid)) = progress {
        if !ungrouped.is_empty() {
            jstore.det_tool_running(jid, &progress_key("unrouted"));
        }
    }
    for sr in &ungrouped {
        coverage_notes.push(unrouted_note(&sr.id));
    }
    if let Some((jstore, jid)) = progress {
        if !ungrouped.is_empty() {
            // These rules have no tool here, so nothing checked them: the count is of rules, not
            // findings, and the panel must not read it as findings (#198).
            jstore.det_tool_not_checked(
                jid,
                &progress_key("unrouted"),
                unrouted_progress_reason(ungrouped.len()),
            );
        }
    }

    // Build a HeartbeatFn that ticks `last_activity_ms` on the job whenever a
    // scan tool emits a stdout line OR the build-dir mtime advances (the rivet
    // fix). When there is no progress context (silent synchronous path), this is
    // `None` and both signals are disabled — identical to the previous behaviour.
    let on_progress: Option<HeartbeatFn> = progress.map(|(jstore, jid)| {
        let store = jstore.clone();
        let id = jid.to_string();
        Arc::new(move || store.touch_activity(&id)) as HeartbeatFn
    });

    for (tool, rules) in by_tool {
        if tool.executes_repo_code() && !tooling.allowed() {
            let note = client_tooling_skipped_note(tool, rules.len());
            if let Some((jstore, jid)) = progress {
                // It did not run: never zero findings on the panel (#198).
                jstore.det_tool_not_checked(jid, &progress_key(tool.name()), note.message.as_str());
            }
            coverage_notes.push(note);
            continue;
        }
        if tool.executes_repo_code() && tooling.client_engagement {
            coverage_notes.push(client_tooling_ran_note(tool));
        }
        if let Some((jstore, jid)) = progress {
            jstore.det_tool_running(jid, &progress_key(tool.name()));
        }
        let produced = match run_one_tool(
            repo,
            dir,
            tool,
            &rules,
            lookup,
            on_progress.clone(),
            tools,
        )
        .await
        {
            Ok((mut fs, mut gaps, mut files)) => {
                left_out.append(&mut files);
                let n = fs.len();
                if let Some(tell) = on_rows {
                    tell(&fs);
                }
                findings.append(&mut fs);
                // A tool can RUN and still have covered less than was selected —
                // disclose those partial gaps alongside the findings rather than
                // letting a withheld rule read as checked-and-clean. See
                // `run_one_tool`'s doc comment.
                coverage_notes.append(&mut gaps);
                n
            }
            Err(e) if e.downcast_ref::<ProvisioningFailed>().is_some() => {
                if let Some((jstore, jid)) = progress {
                    jstore.det_tool_not_checked(jid, &progress_key(tool.name()), e.to_string());
                }
                return Err(ToolProvisioningStop {
                    repo: repo.to_string(),
                    tool: tool.name(),
                    reason: e.to_string(),
                });
            }
            Err(e) => {
                let message = match e.downcast_ref::<InstallChangedNotRun>() {
                    // #709: the sentence is the whole reason the rules read as not assessed.
                    Some(changed) => changed.0.clone(),
                    None => format!(
                        "Could not preview {} rule(s) with {}: {e}. It enforces once wired into CI.",
                        rules.len(),
                        tool.name()
                    ),
                };
                let note = CoverageNote {
                    tool_failed: tool_invoked_and_failed(&e),
                    repo: None,
                    tool: tool.name().to_string(),
                    message,
                };
                // It checked nothing: never zero findings on the panel (#198).
                if let Some((jstore, jid)) = progress {
                    jstore.det_tool_not_checked(
                        jid,
                        &progress_key(tool.name()),
                        note.message.as_str(),
                    );
                }
                coverage_notes.push(note);
                continue;
            }
        };
        if let Some((jstore, jid)) = progress {
            jstore.det_tool_done(jid, &progress_key(tool.name()), produced);
        }
    }

    // Every note names the repo it is about, so the ledger can tell a tool that failed on this
    // repo from the same tool running on another.
    for note in &mut coverage_notes {
        if note.repo.is_none() {
            note.repo = Some(repo.to_string());
        }
    }

    Ok((findings, coverage_notes, attempted, left_out))
}

/// What [`run_scan_tools`] returns for one repo: `(findings, coverage_notes, attempted_tools,
/// left_out)`.
pub type ScanToolsOutcome = (
    Vec<Finding>,
    Vec<CoverageNote>,
    HashSet<&'static str>,
    Vec<String>,
);

#[cfg(test)]
pub(crate) mod live_semgrep;
#[cfg(test)]
mod provisioned_tools_tests;
#[cfg(test)]
mod redaction_tests;

#[cfg(test)]
mod rule_text_tests;
#[cfg(test)]
mod tests_parsers;
#[cfg(test)]
mod tests_routing;
#[cfg(test)]
mod tests_run;
#[cfg(test)]
mod tests_unrouted;
