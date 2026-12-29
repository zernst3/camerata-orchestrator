//! Brownfield onboarding: scan a repo, audit it against the content rules, and
//! propose a starter ruleset (ADR brownfield_onboarding_flow).
//!
//! The audit reuses the GATE'S OWN rule arms (`camerata_gateway::lookup_arm`) over
//! the repo's existing files, so "what the gate would deny on a new write" and
//! "what's already wrong in your repo" are the SAME check — no second
//! implementation to drift. This is the real-now half the ADR calls out: the
//! content rules (hardcoded secrets, raw-SQL-concat, secrets-in-URL) are pure
//! functions over file content, so they audit an existing repo today. The
//! AST-level architecture rules are the future half and are not scanned here.
//!
//! Everything in this module is pure (files in -> report out); fetching the files
//! from GitHub lives in `repo_reader` and needs the token.
//!
//! The implementation is split into submodules for readability; all public items
//! are re-exported here so `crate::onboard::X` paths remain stable.

// ── Submodules ──────────────────────────────────────────────────────────────────
pub mod ai_call_map;
pub mod architectural;
pub mod audit;
pub mod clone_advisory;
pub mod count;
pub mod credential_cross_ref;
pub(crate) mod earlier_rules;
pub mod evidence_check;
pub mod files;
pub mod finding_context;
pub mod finding_context_batch;
pub mod greenfield;
pub mod left_out_names;
mod not_reviewed_rows;
mod one_way;
pub mod patterns_matrix;
pub mod placeholder_paths;
pub mod propose;
pub(crate) mod redact;
pub mod report;
pub mod scope;
pub mod secret_only;
pub mod selection;
pub mod self_ref;
pub mod source_file;
mod submodules;
pub mod symbol_refs;
mod symbol_search;

#[cfg(test)]
mod app_server_saved_tests;
#[cfg(test)]
mod binary_types_tests;
#[cfg(test)]
mod compiled_types_tests;
#[cfg(test)]
mod floor_text_fit_tests;
#[cfg(test)]
mod git_reads_tests;
#[cfg(test)]
mod system_map_saved_tests;
#[cfg(test)]
mod well_known_docs_tests;

// ── Re-exports (keep crate::onboard::X paths stable) ────────────────────────────
pub use architectural::{arch_violation_to_finding, audit_architectural, ARCH_PREVIEW_TOOL};
pub use audit::{audit_content, audit_files};
pub use files::{read_local_repo_files, ExtractedRepo};
pub use greenfield::{scaffold_greenfield_blocking, GreenfieldResult};
pub use propose::{
    detect_stack, detect_stack_with_ai_manifests, propose_corpus_rules,
    propose_corpus_rules_parked, propose_rules, propose_rules_from_library,
};
#[allow(unused_imports)]
pub(crate) use report::csv_escape;
pub use report::{
    build_report, create_issue, create_tech_debt_ticket, tech_debt_csv, tech_debt_issue_body,
};
pub use selection::curated_rule_selection;
pub(crate) use selection::library_default_directive;
pub use self_ref::{
    corpus_texts_from_ruleset, is_governance_or_corpus_artifact, is_self_referential_snippet,
    suppress_self_referential,
};

// Pull private/crate-internal helpers into scope for the orchestration functions and
// test module (via `use super::*`).
#[cfg(test)]
pub(crate) use audit::classify_repo_findings;
pub(crate) use audit::{
    build_rule_alternatives, is_ci_tier_rule, is_semantic_multi_option_rule,
    record_first_inspection,
};
// Re-export camerata_gateway test-scope primitives so the test module's `use super::*`
// can reach them directly (they're used in inline test assertions).
#[allow(unused_imports)]
pub(crate) use camerata_gateway::{
    is_in_test_scope, is_test_or_fixture_path, test_scope_line_ranges, TEST_PATH_NOTE,
    TEST_PATH_SEVERITY,
};
// `has_code_ext`, `is_noise_path`, and `extra_exclude_dirs` are used only in `#[cfg(test)]`
// from root's perspective (the root orchestration functions call files::* directly via
// the submodule). The re-export is needed so `use super::*` in the test module reaches them.
#[allow(unused_imports)]
pub(crate) use files::{
    extra_exclude_dirs, has_code_ext, is_admissible_text, is_engine_artifact, is_noise_path,
    ENGINE_ARTIFACT_PREFIX, HARD_CAP_FILES,
};
pub(crate) use propose::domains_for_stack;
pub(crate) use report::merge_deep_reports;

use serde::{Deserialize, Serialize};

/// The content rules the brownfield audit runs (the ones that are pure functions
/// over file content). Path-based rules (GOV-1 forbidden paths, SEC-NO-PATH-ESCAPE-1)
/// govern WRITE TARGETS, not existing content, so they are not part of the audit.
pub const AUDIT_RULES: &[&str] = &[
    "SEC-NO-HARDCODED-SECRETS-1",
    "SEC-NO-RAW-SQL-CONCAT-1",
    "ARCH-NO-SECRETS-IN-URL-1",
    "SEC-NO-PRIVATE-KEY-1",
    "SEC-NO-VENDOR-TOKEN-1",
    // SEC-NO-SECRET-FILE-1 is path-based (not content-based). content_match_lines returns
    // empty for it, so it produces no line-numbered scan finding. It is included here for
    // completeness (brownfield path-level audit visibility) — its primary home is the gate.
    "SEC-NO-SECRET-FILE-1",
    "SEC-NO-DISABLED-TLS-1",
    "SEC-NO-UNSAFE-DESERIALIZATION-1",
];

/// Whether `f` is a failed part a recheck of the saved run redoes (`camerata inspect
/// --recheck-saved`): a rule fit judge call that failed without stopping the run (the recheck
/// asks again with `--judge-rule-fits`), or a clone check part whose reply could not be used (the
/// recheck reads the stored reply again, or asks again with `--reask-failed-judge`). Neither is
/// missing work of a repository, so neither holds back a stage that reads across repos
/// ([`ScanReport::cross_repo_stage_refusal`]). An outage or a spend limit stop of either is the
/// run's stop and is not one of these.
pub fn is_redone_by_a_recheck(f: &crate::ai_audit::FailedPass) -> bool {
    use crate::ai_audit::FailureClass;
    if matches!(f.class, FailureClass::OutageStop | FailureClass::SpendLimit) {
        return false;
    }
    crate::rule_fit::judge::is_failed_pass(f)
        || (f.pass == clone_advisory::FAILED_PASS_NAME && f.class == FailureClass::Content)
}

/// The `Finding::captures` key recording which kind of producer made a finding: `semantic` for
/// the language-model review, `deterministic` for the content floor. The incremental delta rescan
/// carries the model's findings forward for unchanged files and recomputes the deterministic ones,
/// and it must decide that from who produced the finding, not from the tier its rule id was first
/// recorded under: the model can report under a floor rule id (H12). Absent on a finding saved
/// before this existed, which the rescan then classifies by its rule's ledger tier as before.
pub const PRODUCED_TIER_CAPTURE: &str = "produced_tier";

// The `captures` keys that are bookkeeping about a finding, not names of objects it is about,
// are listed once, in `crate::ai_audit::BOOKKEEPING_CAPTURE_KEYS`.
//
// Captured VALUES are an identity signal: the merge stages treat two findings that share a
// captured value of three or more characters as the same root cause, even across files. A value
// like `semantic`, or the commit every carried finding names, would fuse unrelated findings into
// one row. So these keys are held aside across the merge stages (`BookkeepingCaptures`) and put
// back on the surviving rows.
use crate::ai_audit::BOOKKEEPING_CAPTURE_KEYS;

/// The `captures` key holding a secret finding's commit-history status.
pub const HISTORY_STATUS_CAPTURE: &str = "history-status";

/// Bookkeeping captures taken off findings before the merge stages and restored after them, keyed
/// by what identifies a row there (repo, path, rule and snippet; not the line, which a merge may
/// move).
#[derive(Debug, Default)]
struct BookkeepingCaptures {
    held: std::collections::HashMap<RowIdentity, Vec<HeldCapture>>,
}

/// One capture that is held aside, with the problem of the finder and the kind of row it was taken
/// from.
#[derive(Debug)]
struct HeldCapture {
    problem: Option<FinderProblem>,
    /// The place the row stands for, when the finder wrote about the places of its problem apart
    /// (`FINDER_PLACE_CAPTURE`), with the row's line.
    place: Option<(String, usize)>,
    speaks: SpeaksOf,
    key: String,
    value: String,
}

/// Whose value a [`HeldCapture`] is, seen from a row with the same [`RowIdentity`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum HeldFrom {
    ThisRow,
    /// A row that was folded into this one.
    FoldedRow,
    /// The row of another place of the same problem.
    AnotherPlace,
}

/// The piece and the number of a finder's problem. Two problems on one line under one rule can share
/// a [`RowIdentity`], so what is held for one must not be put on the other.
type FinderProblem = (Option<String>, String);

/// What a row is about. The engine's note on a departing place and a problem of the finder stay two
/// rows, and can share a [`RowIdentity`] too.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SpeaksOf {
    Way,
    Problem,
    Neither,
}

/// What identifies a row across the merge stages: repo, path, rule id and snippet.
type RowIdentity = (String, String, String, String);

impl BookkeepingCaptures {
    fn key(f: &Finding) -> RowIdentity {
        (
            f.repo.clone(),
            f.path.clone(),
            f.rule_id.clone(),
            f.snippet.clone(),
        )
    }

    fn problem(f: &Finding) -> Option<FinderProblem> {
        use crate::ai_audit::agent_finder::reply::{FINDER_PIECE_CAPTURE, FINDER_PROBLEM_CAPTURE};
        let number = f.captures.get(FINDER_PROBLEM_CAPTURE)?.clone();
        Some((f.captures.get(FINDER_PIECE_CAPTURE).cloned(), number))
    }

    fn place(f: &Finding) -> Option<(String, usize)> {
        use crate::ai_audit::agent_finder::reply::FINDER_PLACE_CAPTURE;
        Some((f.captures.get(FINDER_PLACE_CAPTURE)?.clone(), f.line))
    }

    /// Places of one problem can share a [`RowIdentity`]. What the finder wrote about one of them
    /// goes to its own row, or to the row that took it in.
    fn held_from(held: &HeldCapture, f: &Finding) -> HeldFrom {
        let Some((place, line)) = &held.place else {
            return HeldFrom::ThisRow;
        };
        let own = Self::place(f).map(|(own, _)| own);
        if own.as_ref() == Some(place) && Self::problem(f) == held.problem {
            return HeldFrom::ThisRow;
        }
        let was_here = |by: &crate::review_tree::FlaggedBy| (&by.path, by.line) == (&f.path, *line);
        if f.flagged_by.iter().any(was_here) {
            HeldFrom::FoldedRow
        } else {
            HeldFrom::AnotherPlace
        }
    }

    fn speaks(f: &Finding) -> SpeaksOf {
        if crate::conventions::is_engine_departure(f) {
            SpeaksOf::Way
        } else if crate::conventions::is_the_finders_problem(f) {
            SpeaksOf::Problem
        } else {
            SpeaksOf::Neither
        }
    }

    /// Remove the bookkeeping keys from `findings`, remembering them.
    fn take(&mut self, findings: &mut [Finding]) {
        for f in findings {
            let speaks = Self::speaks(f);
            let problem = Self::problem(f);
            let place = Self::place(f);
            let mut taken = Vec::new();
            for key in BOOKKEEPING_CAPTURE_KEYS {
                // The review flags stay on the row: they are not identity (`object_captures`
                // excludes every bookkeeping key), and a flag a later stage writes would
                // otherwise replace the held list on restore and lose the earlier flags.
                if *key == crate::review_flags::REVIEW_FLAGS_CAPTURE {
                    continue;
                }
                // Stage 1's verdict and outlier reasons stay too: the collapse that follows
                // moves them from a collapsed row to its survivor. Held aside, they would be
                // restored by the identity of a row that no longer exists, and the group
                // reviewer would read "not rated" for a site stage 1 rated. Neither names an
                // object (both are bookkeeping keys), so they cannot fuse two rows.
                if *key == crate::ai_audit::STAGE1_CAPTURE
                    || *key == crate::ai_audit::OUTLIER_REASONS_CAPTURE
                {
                    continue;
                }
                // Which problem of which part a row is of stays too: grouping reads it, so the
                // rows of one problem reported at several places are one cause. Neither names
                // an object (both are bookkeeping keys), so they cannot fuse two rows.
                if *key == crate::ai_audit::agent_finder::reply::FINDER_PIECE_CAPTURE
                    || *key == crate::ai_audit::agent_finder::reply::FINDER_PROBLEM_CAPTURE
                    || *key == crate::ai_audit::agent_finder::reply::FINDER_PLACE_CAPTURE
                {
                    continue;
                }

                // The lines a reviewer's row covers and what it says beside its text stay too: the
                // collapse reads the lines to find the check's row about the same thing, and
                // moves both to the row that is left.
                if crate::review_tree::REVIEWER_WORDS_CAPTURES.contains(key) {
                    continue;
                }

                // The line a moved row was named at stays: the collapse that follows reads it, so
                // two rows that only stand at one line since the move are not made one.
                if *key == evidence_check::QUOTE_MOVED_FROM_CAPTURE {
                    continue;
                }

                // The birth mark of a model-written row stays: the evidence check reads it after
                // this step, and held aside it would restore by row identity onto a floor row that
                // shares the identity (#546).
                if *key == evidence_check::MODEL_WRITTEN_CAPTURE {
                    continue;
                }

                // The mark of the engine's row about a departing place stays: the collapse reads it,
                // so such a row takes in no problem of the finder.
                if *key == crate::conventions::CONVENTION_PLACE_CAPTURE {
                    continue;
                }

                if let Some(value) = f.captures.remove(*key) {
                    taken.push(HeldCapture {
                        problem: problem.clone(),
                        place: place.clone(),
                        speaks,
                        key: (*key).to_string(),
                        value,
                    });
                }
            }
            if !taken.is_empty() {
                self.held.entry(Self::key(f)).or_default().extend(taken);
            }
        }
    }

    /// Put the remembered keys back on the rows that survived. A key a row already carries is
    /// left alone, except the severity adjustments, which are one sentence per line: the ones
    /// held come first and any a later stage added after them are kept, so none is lost.
    fn restore(&self, findings: &mut [Finding]) {
        for f in findings {
            let Some(held) = self.held.get(&Self::key(f)) else {
                continue;
            };
            let own = Self::problem(f);
            let own_speaks = Self::speaks(f);
            let mut held: Vec<(HeldFrom, &HeldCapture)> =
                held.iter().map(|h| (Self::held_from(h, f), h)).collect();
            held.retain(|(from, _)| *from != HeldFrom::AnotherPlace);
            // The first value counts, so the row's own ones come first.
            held.sort_by_key(|(from, _)| *from);
            for (_, held) in held {
                let HeldCapture {
                    problem,
                    speaks,
                    key,
                    value,
                    ..
                } = held;
                // A check's row takes what the finder said about its place, and the other way round.
                if own.is_some() && problem.is_some() && own != *problem {
                    continue;
                }
                if matches!(
                    (own_speaks, speaks),
                    (SpeaksOf::Way, SpeaksOf::Problem) | (SpeaksOf::Problem, SpeaksOf::Way)
                ) {
                    continue;
                }
                let slot = f.captures.entry(key.clone()).or_default();
                if key == crate::severity_bounds::SEVERITY_ADJUSTMENTS_CAPTURE {
                    let mut lines: Vec<String> = Vec::new();
                    for line in value.lines().chain(slot.lines()) {
                        if !line.trim().is_empty() && !lines.iter().any(|l| l == line) {
                            lines.push(line.to_string());
                        }
                    }
                    *slot = lines.join("\n");
                } else if slot.is_empty() {
                    slot.clone_from(value);
                }
            }
        }
    }
}

/// The last merge of an inspection over the rows of one repository, for the tests of what goes in.
#[cfg(test)]
pub(crate) fn merged_as_in_an_inspection(
    mut rows: Vec<Finding>,
    files: &[(String, String)],
) -> Vec<Finding> {
    let mut held = BookkeepingCaptures::default();
    held.take(&mut rows);
    let tools = crate::review_tree::ToolMap::builtin();
    let mut rows = crate::review_tree::collapse_identical_in(rows, &tools, files).rows;
    held.restore(&mut rows);
    rows
}

/// One violation already present in the repo.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Finding {
    /// Which repo this finding is in (`owner/repo`). Lets a multi-repo scan group
    /// and filter findings by repo.
    pub repo: String,
    /// File path within the repo.
    pub path: String,
    /// 1-based line number.
    pub line: usize,
    /// The rule id that fired (a gate rule).
    pub rule_id: String,
    /// `high` | `medium` — for grouping/sorting in the findings table.
    pub severity: String,
    /// The offending line, trimmed and length-capped.
    pub snippet: String,
    /// The gate's own explanation of the violation.
    pub detail: String,
    /// Status: `active` (open; a row from a tool in preview is `active` with `preview` set),
    /// `waived-inline` (a `camerata:allow` comment) or `carried-baseline` (a baseline record
    /// Cantus wrote). See [`crate::finding_status`]; sealed reports with the old
    /// `suppressed-*` words are mapped on read.
    #[serde(default = "default_status")]
    pub status: String,
    /// Other rule ids this SAME code location also violates, demoted here when several
    /// findings at one `(path, line)` were merged into this single row (the primary in
    /// `rule_id`). Empty for an un-merged finding. Lets one row honestly read "violates
    /// layering + DI + entities-chain" instead of emitting five near-duplicate rows.
    #[serde(default)]
    pub also_matches: Vec<String>,
    /// PREVIEW flag (CI-security Part B). `true` when this finding came from the
    /// SCAN-TIME deterministic preview pass ([`crate::scan_tools::run_scan_tools`]):
    /// Camerata ran the rule's underlying tool itself with a supplied config, even
    /// though the rule is not yet wired into the repo's gate. A preview finding is
    /// ADVISORY-but-deterministic: stable rule-id (treated like the floor, NOT the
    /// AI bucket), but NOT enforcement — the CI story must still wire it for the gate
    /// to block on it. The UI labels these "preview — not enforced until wired".
    /// Defaults to `false` (back-compatible: an absent field = a normal finding).
    #[serde(default)]
    pub preview: bool,
    /// For a preview finding, the tool that produced it (`clippy` | `ruff` | `eslint`
    /// | `semgrep`), or a graceful note's source. `None` for non-preview findings.
    /// Surfaced in the UI badge tooltip and the CSV. Carried so a preview is honest
    /// about which tool/version generated it (the gate may pin a different version).
    #[serde(default)]
    pub preview_tool: Option<String>,
    /// What the outside tool that found this row said about its own automatic fix: `Some(true)`
    /// when the tool offered a fix its own auto-fix applies (an ESLint message's `fix` object or a
    /// Ruff fix marked safe or a Clippy suggestion marked machine applicable) and the rule is not
    /// one of the linter's security checks, `Some(false)` when the tool offered none it applies by
    /// itself or the rule is a security check (never tool-fixable, even when the tool offered a
    /// safe fix), and `None` when no outside tool found the row or the row was saved before the
    /// scan recorded the tool's word. The Task rule reads it in place of its fixed table of rules
    /// ([`crate::xlsx_export::tasks`]); a row with `None` keeps the table.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_fixable: Option<bool>,
    /// True when this finding is in a test/fixture scope (inline `#[cfg(test)]` block
    /// or a test-path file). A test-scoped finding is down-ranked to `low` and
    /// `needs_review = true` is set. False for production findings.
    #[serde(default)]
    pub in_test: bool,
    /// True when this finding's applicability warrants manual verification — either
    /// because it is in test/fixture code (`in_test = true`) or the calibration pass
    /// flagged it with `[needs review]`. False for clear-cut production findings.
    #[serde(default)]
    pub needs_review: bool,
    /// Structured calibration confidence: `"high"` (clear, concrete violation) or
    /// `"needs-review"` (the calibration pass flagged it as debatable / theoretical /
    /// under-evidenced). `None` for findings calibration never saw (the deterministic
    /// floor, preview findings) — those have no calibrated opinion to report.
    /// Promoted out of the string-embedded `[needs review: reason]` `detail` suffix
    /// (`apply_verdicts`, ai_audit.rs) so a report can show a confidence chip without
    /// regex-parsing prose. The `detail` tag is KEPT for one release for UI back-compat
    /// (`split_needs_review`, ui-core/src/rules.rs).
    #[serde(default)]
    pub confidence: Option<String>,
    /// Structured remediation-effort estimate: `"low"` | `"medium"` | `"high"`, emitted
    /// by the calibration pass's verdict JSON (it already reads the finding's
    /// path/snippet/detail). `None` for findings calibration never saw, or when the
    /// model's verdict omitted/mis-shaped the field (fail-soft — effort is advisory,
    /// never load-bearing).
    #[serde(default)]
    pub effort: Option<String>,
    /// Semantic category from a closed taxonomy (`authorization`, `rls-policy`,
    /// `transport-security`, `arch-conformance`, `testing-style`, …). Drives the SECOND,
    /// cross-family merge pass ([`crate::review_tree::group_semantic`]): two findings only
    /// collapse when they share a category. `None` when no source or heuristic could classify
    /// the rule — a `None`-category finding is NEVER semantically merged (fail-open to
    /// over-telling). Assigned from the deterministic rule-id token map or the calibration
    /// verdict's `category` field. Back-compatible (serde-defaulted).
    #[serde(default)]
    pub category: Option<String>,
    /// Whether this finding's snippet was resolved to REAL code present in the file (a
    /// presence-type violation) vs an absence/architectural observation whose snippet is a
    /// description, not code (`located == false`). Computed in [`crate::review_tree::collapse_identical`]
    /// and reused (rather than recomputed) by the informational-bucketing predicate — an
    /// absence-type stance finding is the noise Item 2 down-buckets. Deterministic floor/checker
    /// findings cite real lines, so this defaults to `true` (back-compatible serde default).
    #[serde(default = "default_located")]
    pub located: bool,
    /// Detector-supplied placeholder bindings used to instantiate the rule's authored
    /// `RuleOption::remediation` text for THIS specific finding: token name WITHOUT angle
    /// brackets (e.g. `"table"`, `"function-name"`, `"bucket"`) → the concrete object name the
    /// detector matched (e.g. `"profiles"`, `"send-invite"`, `"avatars"`). Consumed by
    /// `report_export::resolve_fix`, which substitutes `<table>` etc. in the remediation text
    /// from this map and falls back to a readable generic ("the affected table") for any token
    /// not present here. Empty for findings whose detector doesn't cheaply know the object
    /// (most AI/semantic findings) — those simply get the generic fallback throughout; this is
    /// NOT a required field to populate, only an enrichment.
    #[serde(default)]
    pub captures: std::collections::BTreeMap<String, String>,
    /// For a MULTI-OPTION semantic rule (see `docs/design/2026-09-22_audit-integrated-
    /// alternatives.md`), the option id this finding's violation was judged AGAINST — the
    /// AI's recommended option for the main scan, or the operator's forced choice for a
    /// targeted `rescan-alternatives` call. `None` for a single-option rule, a mechanical/
    /// deterministic-floor finding, or any finding predating this field (back-compatible
    /// serde default). Consumed by `report_export::resolve_fix` so the report's Fix text
    /// matches the option the finding was actually evaluated under, never a stale default.
    #[serde(default)]
    pub evaluated_option_id: Option<String>,
    /// Evidence sites ABSORBED from other findings merged into this one during cross-tier /
    /// cross-file dedup ([`crate::review_tree::collapse_identical`] /
    /// [`crate::review_tree::group_semantic`], P1 — the deduplication + cross-tier merge
    /// design). A finding that survives a merge as the cluster's PRIMARY keeps its own
    /// `repo`/`path`/`line`/`snippet` as before, but every OTHER cluster member's own evidence
    /// site is preserved here instead of being silently discarded — a merged row still
    /// discloses every location the underlying defect touches. Empty for an un-merged finding
    /// (back-compatible serde default).
    #[serde(default)]
    pub also_locations: Vec<MergedLocation>,
    /// The other place this row's own place was compared with: the server's side of a call (#1776).
    /// Shown in every output and counted in none, so it is no entry of [`Self::also_locations`],
    /// which becomes a row of its own on load.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compared_with: Option<camerata_api_types::app_server::ComparedWith>,
    /// Set for a row that stands for every call of its kind between an app and one other end
    /// (#1776). Its site key is made of these.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub all_calls: Option<camerata_api_types::site_key::AllCalls>,
    /// A codebase-specific fix for THIS finding — names the actual file/symbol/column from
    /// this finding's own evidence, and points at the repo's own correct pattern elsewhere
    /// when one exists ("use `safeInternalPath` from lib/redirect.ts, as
    /// app/auth/signout/route.ts does"). Generated by
    /// [`crate::ai_audit::generate_fix_specifics`] (P2) — a dedicated AI pass, run AFTER
    /// calibration/merge, over every non-dependency finding, with a bounded
    /// validate-and-regenerate self-check (identifier grounding + non-contradiction; see that
    /// module's doc comment). `None` until that pass runs (back-compatible serde default) OR
    /// when generation still fails its self-check after retries. C3-1b: that failure is a
    /// PIPELINE gap, not a confidence judgement — it is only logged (stderr), and NEVER sets
    /// `needs_review` or writes anything into `detail`; bucket placement stays driven purely
    /// by severity/effort/disposition. Read directly by `report_export::build_report_json`
    /// into `CuratedSiteJson::fix_for_this_finding` (rendered ABOVE the rule's generic `fix`
    /// in both the PDF and the xlsx — this is the PRIMARY remediation text when present; the
    /// rule's authored `remediation` renders as the fix regardless, so a failed generation
    /// still ships a usable fix) — never re-generated at report-export time, since that layer
    /// is pure/synchronous with no model access.
    #[serde(default)]
    pub fix_specific: Option<String>,
    /// A short, deterministic explanation of WHY this finding's severity was floored/adjusted by
    /// [`crate::ai_audit::apply_severity_calibration_rules`] (D5 — severity calibration rules of
    /// thumb): unauthenticated access / full-account compromise is always Critical; an
    /// authenticated cross-tenant read floors at High (Critical when the data class escalates —
    /// payment, credentials/secrets, sensitive PII); an access-control/injection finding is never
    /// under-rated on an "RLS probably contains it" rationale. `None` when none of these rules of
    /// thumb apply to this finding (back-compatible serde default). Recorded so the calibrated
    /// severity is auditable — the SAME input yields the SAME severity and a human can see why,
    /// rather than it being a per-run model whim.
    #[serde(default)]
    pub calibration_rationale: Option<String>,
    /// Pass-1 W3 (A5.6): what this row IS — the five-kind taxonomy
    /// ([`camerata_api_types::audit::FindingKind`]: `defect` / `deviation` /
    /// `convention_observed` / `no_convention` / `not_assessed`), set EXPLICITLY by whatever
    /// produced the row (the deterministic floor, the architectural checkers, tool previews,
    /// the dependency audit, and every `crate::ai_audit` emission path), never derived
    /// downstream from prose. Flattened: the wire carries one flat `"kind"` discriminator plus
    /// the variant's payload fields as siblings of this struct's own fields. `None` ONLY for a
    /// report persisted before this field existed (serde back-compat) or an emission path the
    /// backfill missed — exporters surface that as the explicit `"unspecified"` tag
    /// ([`camerata_api_types::audit::UNSPECIFIED_KIND_TAG`]), NEVER as a silent `defect`.
    #[serde(default, flatten)]
    pub kind: Option<camerata_api_types::audit::FindingKind>,
    /// W31 — the engine's read on whether this state might be DELIBERATE, as a flag rather
    /// than as prose.
    ///
    /// # The problem this solves
    ///
    /// Some faults are indistinguishable from a deliberate choice by reading code alone. A
    /// public storage bucket is the canonical case: nothing in a repository separates a
    /// catalog-photo bucket that is public on purpose from a user-document bucket that is
    /// public by accident, and inferring it from the bucket's NAME is exactly the
    /// prose-matching this effort has been removing everywhere else.
    ///
    /// The engine already knew this and said so — in `detail` prose, as "very likely
    /// intentional". No renderer, no severity pass and no ranker can read prose, so three
    /// such rows shipped at HIGH, held, each carrying text that undercut its own severity.
    ///
    /// # Why a third axis rather than a `FindingKind` variant
    ///
    /// Three orthogonal questions, and collapsing any two of them loses information:
    ///
    /// * [`Self::kind`] — what KIND of statement this row is (defect, deviation, convention…).
    /// * this flag — the ENGINE's read on whether the author meant it.
    /// * the disposition — what the CURATOR decided.
    ///
    /// A flagged row is capped at INFO/LOW until a curator marks it a real violation, at
    /// which point it takes its authored severity. That cap is the whole mechanical point:
    /// it removes the "HIGH, held, detail says probably fine" contradiction by construction
    /// rather than by asking a renderer to notice.
    ///
    /// # The client-facing consequence
    ///
    /// Today a finding is an accusation or it is absent. This adds a third outcome: "we found
    /// this, it may well be deliberate, your call." An untriaged flagged row ships in that
    /// voice rather than holding sign-off (owner's ruling, 2026-10-16) — the client-visible
    /// result is honest either way, and holding sign-off would punish the curator for the
    /// engine's uncertainty.
    #[serde(default)]
    pub could_be_intentional: bool,
    /// The stable name of this row across reruns: repo, path, the fingerprint of rule id plus
    /// snippet, and an ordinal for repeats ([`camerata_api_types::site_key`]). Never contains
    /// the line, so an edit above the site does not rename it. Empty until
    /// [`crate::inspections::backfill_site_keys`] assigns it (when an inspection is recorded
    /// and when one is loaded from disk); [`crate::report_export::finding_key`] reads it, and
    /// falls back to the ordinal-0 key while it is empty.
    #[serde(default)]
    pub site_key: String,
    /// Where this row sits in the review tree: `[category node id, rule node id, sub-group node
    /// id]` (for example `["cat:authorization", "rule:SEC-RLS-1", "sub:SEC-RLS-1/3"]`). Empty
    /// until grouping runs; see [`crate::review_tree`]. Placement only: it never changes
    /// whether the row exists.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub group_path: Vec<String>,
    /// This row's standing in its sub-group. The primary orders the sub-group and has no power
    /// over the others.
    #[serde(
        default,
        skip_serializing_if = "crate::review_tree::GroupRole::is_primary"
    )]
    pub group_role: crate::review_tree::GroupRole,
    /// What the group reviewer (stage 2) said about this site, as columns: why it is or is not an
    /// escalation candidate and where it stands against the line, why it is an outlier, the
    /// sub-group and cause it was placed in, and any disagreement with stage 1. Internal: no
    /// client export reads it. Empty until the group reviewer has read the site's rule.
    #[serde(
        default,
        skip_serializing_if = "camerata_api_types::review::SiteReview::is_empty"
    )]
    pub review: camerata_api_types::review::SiteReview,
    /// The sources collapsed into this row because they were mechanically identical to it
    /// (same repo and file, same rule family, same place). Each keeps its own path, line and
    /// site key. Empty for a row nothing was collapsed into.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub flagged_by: Vec<crate::review_tree::FlaggedBy>,
    /// A pointer to a higher-ranked row this one may duplicate. Written by the grouping pass for
    /// every similarity that is not mechanical identity; never changes a row count or a
    /// severity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub possible_duplicate_of: Option<crate::review_tree::DuplicateLink>,
}

impl Finding {
    /// What its site key is made of beside the repository and the rule: the path and the code, or
    /// for a row about all calls of a kind, what they lie between and their fingerprint. A question of a
    /// rescan that went to another line has its words in it, so that it is no other finding of that line
    /// ([`crate::app_server::earlier::LINE_CAPTURE`]).
    pub(crate) fn key_parts(&self) -> (&str, &str) {
        match &self.all_calls {
            Some(all) => (&all.between, &all.fingerprint),
            None => {
                let line = self.captures.get(crate::app_server::earlier::LINE_CAPTURE);
                (&self.path, line.unwrap_or(&self.snippet))
            }
        }
    }

    /// The site key it has when nothing else in the run is like it.
    pub(crate) fn first_site_key(&self) -> String {
        let (place, code) = self.key_parts();
        camerata_api_types::site_key::site_key(&self.repo, place, &self.rule_id, code, 0)
    }
}

/// One evidence site absorbed into a merged finding's [`Finding::also_locations`] during
/// cross-tier / cross-file dedup. Mirrors the subset of `Finding` fields needed to render the
/// site as its own evidence row (repo/path/line/rule id/snippet) without duplicating the whole
/// `Finding` (severity/detail/citations etc. belong to the surviving primary, not to each site).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MergedLocation {
    /// `owner/repo` this site lives in — may differ from the primary's `repo` in a
    /// multi-repo scan (a cross-file merge can span two repos in the same scan set).
    pub repo: String,
    /// File path within `repo`.
    pub path: String,
    /// 1-based line number.
    pub line: usize,
    /// The rule id this site was originally flagged under (before being absorbed).
    pub rule_id: String,
    /// The offending line/description this site cited, trimmed and length-capped.
    pub snippet: String,
    /// True when this site is a pure CONSEQUENCE of the primary's root cause — it has no
    /// independently-fixable code of its own (the general signal: the absorbed finding's own
    /// `located == false`, i.e. it cited a description/impact rather than a presence-type
    /// violation at its own site — see `Finding::located`) — rather than an additional site
    /// that shares the SAME fix as the primary. A report renders a consequence site under
    /// "also affects" instead of listing it as a peer evidence location.
    pub consequence: bool,
    /// The severity this site carried before it was absorbed. A merged row keeps ONE severity
    /// (see `ai_audit::merged_severity`); an absorbed member's own severity is kept here so a
    /// higher rating is never hidden by the merge. Empty for a record that predates the field
    /// (back-compatible serde default); renderers show it only when present.
    #[serde(default)]
    pub severity: String,
    /// The absorbed member's own one-line headline (its title), kept for the same reason as
    /// `severity`. Empty when the member had none or the record predates the field.
    #[serde(default)]
    pub headline: String,
}

impl MergedLocation {
    /// An absorbed site with no rating or headline recorded. Every construction goes through
    /// this (and [`Self::with_rating`]) so a new field never breaks a caller.
    pub fn site(
        repo: impl Into<String>,
        path: impl Into<String>,
        line: usize,
        rule_id: impl Into<String>,
        snippet: impl Into<String>,
        consequence: bool,
    ) -> Self {
        Self {
            repo: repo.into(),
            path: path.into(),
            line,
            rule_id: rule_id.into(),
            snippet: snippet.into(),
            consequence,
            severity: String::new(),
            headline: String::new(),
        }
    }

    /// The same site, recording the severity and headline the absorbed finding carried.
    pub fn with_rating(mut self, severity: impl Into<String>, headline: impl Into<String>) -> Self {
        self.severity = severity.into();
        self.headline = headline.into();
        self
    }

    /// Where this site is, beside the place of the row that carries it: at the row's own file and
    /// line it is the row's place. One that names no repo is in the row's.
    pub fn place(&self, row: &SitePlace) -> SitePlace {
        let repo = if self.repo.is_empty() {
            &row.0
        } else {
            &self.repo
        };
        if (repo, &self.path, self.line) == (&row.0, &row.1, row.2) {
            return row.clone();
        }
        site_place(repo, &self.path, self.line, &self.rule_id, &self.snippet)
    }
}

/// A place in the code, told apart by the one key ([`crate::review_tree::place_key`]): repo, path
/// and line, and for a problem about a whole file (line 0) its rule and package.
pub type SitePlace = (String, String, usize, String);

/// See [`SitePlace`].
pub fn site_place(repo: &str, path: &str, line: usize, rule_id: &str, snippet: &str) -> SitePlace {
    let subject = crate::review_tree::place_subject_of(rule_id, line, snippet);
    let (repo, path, line, rule) =
        crate::review_tree::place_key(repo, path, line, rule_id, subject);
    (repo.to_string(), path.to_string(), line, rule.into_owned())
}

impl Finding {
    /// This finding's own place in the code.
    pub fn place(&self) -> SitePlace {
        site_place(
            &self.repo,
            &self.path,
            self.line,
            &self.rule_id,
            &self.snippet,
        )
    }

    /// Every place this row names, each once: its own, then those of the sources collapsed into it
    /// that cite another line, then the sites merged into it. What is merged at the row's own line
    /// is the same place, and reads as "also flagged here".
    pub fn places(&self) -> Vec<SitePlace> {
        self.places_with(|_| true)
    }

    /// [`Self::places`] with only the merged sites that `keep` picks.
    pub fn places_with(&self, keep: impl Fn(&MergedLocation) -> bool) -> Vec<SitePlace> {
        let own = self.place();
        let sources = self
            .flagged_by
            .iter()
            .filter(|b| b.path != self.path || b.line != self.line)
            .map(|b| site_place(&self.repo, &b.path, b.line, &b.rule_id, ""));
        let sites = self.also_locations.iter().filter(|l| keep(l));
        crate::review_tree::distinct_places(
            std::iter::once(own.clone())
                .chain(sources)
                .chain(sites.map(|l| l.place(&own))),
        )
    }
}

/// A finding is presumed presence-type (`located = true`) unless the AI merge pass proves its
/// snippet is a description rather than code present in the file.
fn default_located() -> bool {
    true
}

/// Findings default to `active` (enforced) until classified against suppressions.
fn default_status() -> String {
    "active".to_string()
}

impl Default for Finding {
    /// A blank finding with sensible defaults — `status = "active"`, `preview = false`.
    /// Lets call sites (and the scan-tools preview pass) build a finding with
    /// `..Finding::default()` instead of spelling out every field, so adding a new
    /// field doesn't break every literal.
    fn default() -> Self {
        Self {
            could_be_intentional: false,
            site_key: String::new(),
            group_path: Vec::new(),
            group_role: crate::review_tree::GroupRole::Primary,
            review: Default::default(),
            flagged_by: Vec::new(),
            possible_duplicate_of: None,
            repo: String::new(),
            path: String::new(),
            line: 0,
            rule_id: String::new(),
            severity: String::new(),
            snippet: String::new(),
            detail: String::new(),
            status: default_status(),
            also_matches: Vec::new(),
            preview: false,
            preview_tool: None,
            tool_fixable: None,
            in_test: false,
            needs_review: false,
            confidence: None,
            effort: None,
            category: None,
            located: default_located(),
            captures: std::collections::BTreeMap::new(),
            evaluated_option_id: None,
            also_locations: Vec::new(),
            compared_with: None,
            all_calls: None,
            fix_specific: None,
            calibration_rationale: None,
            // A blank finding has no producer yet, so it has no kind yet — every PRODUCTION
            // emission path must set one explicitly (A5.6's backfill rule); `None` surviving
            // to an export surfaces as the explicit "unspecified" tag, never a silent defect.
            kind: None,
        }
    }
}

/// One alternative the architect can codify for a proposed rule.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RuleOptionView {
    /// Stable option id (what gets codified as the choice).
    pub id: String,
    /// Human label.
    pub label: String,
    /// The concrete directive this alternative codifies.
    pub directive: String,
    /// Why this alternative — the rationale shown in the rule-detail view.
    #[serde(default)]
    pub why: String,
    /// Pass-1 W2 (A5.4): mirrors [`camerata_rules::RuleOption::violates`] — `true` when
    /// choosing this option describes the absence/degenerate form of the rule's requirement.
    /// Carried through to the alternatives-pass view (`crate::ai_audit::RuleAlternatives`) so
    /// `audit_repo` can tell a genuine alternative apart from the defect wearing the same
    /// `[[option]]` shape. Absent/default `false` for every pre-existing construction site.
    #[serde(default)]
    pub violates: bool,
}

/// One authoritative source backing a rule's grounding, mirrored from
/// [`camerata_rules::RuleSource`] for the wire/UI. Lets the UI link out to the
/// standard or linter rule a proposed rule is grounded in.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RuleSourceView {
    /// Canonical URL of the source (style-guide section, standard, linter docs).
    pub url: String,
    /// Human-readable title of the source.
    pub title: String,
    /// Enforcing tool + rule id when this is a real linter rule; `None` for a
    /// style-guide / documentation-only source.
    #[serde(default)]
    pub linter: Option<String>,
}

/// One rule proposed for the starter ruleset, classified by SCOPE and PLACEMENT so
/// brownfielding decides, up front, where each rule and its mechanical gate live.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProposedRule {
    /// The rule id.
    pub id: String,
    /// Human description (from the gate registry).
    pub title: String,
    /// `mechanical` (deterministic check exists) | `review` (human-judged).
    pub kind: String,
    /// The corpus enforcement level: `prose` | `structured` | `mechanical`. Drives
    /// where arm emits the rule (prose -> AGENTS.md, the rest -> CONVENTIONS.md),
    /// matching camerata-ai's emit partitioning.
    #[serde(default)]
    pub enforcement: String,
    /// The alternatives the architect chooses among. Empty for mechanical rules
    /// with no variants (the content/security rules).
    #[serde(default)]
    pub options: Vec<RuleOptionView>,
    /// The default option id, or `None` when the architect MUST choose one.
    #[serde(default)]
    pub default_option: Option<String>,
    /// Provenance / verification status: `draft` | `grounded` | `verified`
    /// (the grounding ladder from camerata-rules). `draft` = AI-designed, not
    /// yet grounded (not shippable); `grounded` = mapped to a cited source /
    /// real linter rule; `verified` = a human confirmed it. Defaults to `draft`
    /// so un-grounded rules are visibly so in the UI. See
    /// `docs/decisions/2026-06-20_rule_provenance_schema.md`.
    pub verification: String,
    /// Authoritative sources backing the rule's grounding (empty for `draft`).
    #[serde(default)]
    pub sources: Vec<RuleSourceView>,
    /// The decision this rule frames (`[decision].question`) — what the architect is choosing
    /// between. None for rules with no decision block (content/security rules).
    #[serde(default)]
    pub decision_question: Option<String>,
    /// The rationale for the adopted default (`[decision].why`), when present.
    #[serde(default)]
    pub decision_why: Option<String>,
    /// Scope: `repo-local` (applies within each repo), `cross-repo` (spans the
    /// repo set, e.g. API contracts), or `process` (VCS-workflow, per account).
    pub scope: String,
    /// The corpus domain this rule belongs to (`sql`, `api-layer`, `ui`, `security`,
    /// `architecture`, `*` universal, …). Drives group-by-domain in the rules table.
    #[serde(default)]
    pub domain: String,
    /// Which gate enforces it: `content` (Layer 1/2), `integration` (cross-agent
    /// tier), or `vcs-action` (commit/PR metadata).
    pub enforcement_point: String,
    /// The repos this rule binds to (repo-local) or spans (cross-repo); the full
    /// set for process rules.
    pub repos: Vec<String>,
    /// Where the mechanical gate is installed — the placement decision.
    pub placement: String,
    /// How many existing violations this rule found in the scan.
    pub finding_count: usize,
    /// Whether it is recommended for the starter set.
    pub recommended: bool,
    /// Whether this rule should be PRE-CHECKED (auto-selected) in the onboarding
    /// scan proposal. True iff the rule is `grounded` or `verified` — i.e. it is
    /// backed by a cited authoritative source that was verified at some level.
    /// `draft` and `needs_recheck` rules are listed but NOT pre-checked: the
    /// architect must explicitly opt in. Absent on rules built inline (the
    /// deterministic-floor rules), where it defaults to `false`.
    #[serde(default)]
    pub is_auto_recommended: bool,
}

/// The detected tech stack for one repo (languages from extensions, frameworks
/// from manifests). Drives the stack-specific rule proposals (Approach B).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct RepoStack {
    /// `owner/repo`.
    pub repo: String,
    /// Languages detected from file extensions (e.g. `TypeScript`, `Python`).
    pub languages: Vec<String>,
    /// Frameworks detected from manifest contents (e.g. `React`, `ASP.NET`).
    pub frameworks: Vec<String>,
    /// Why the `AI app` framework was set (#370, #723): every piece of evidence, one per file,
    /// library and kind, in the order the inspection setup shows them (dependencies first, then
    /// imports, then provider hosts; by file within a kind). Empty exactly when `frameworks`
    /// has no `AI app`. Left out of the JSON when empty, so a stack without AI use serializes as
    /// before, and a report saved before this field existed reads back with none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ai_signals: Vec<AiSignal>,
    /// The blockchain client libraries a manifest names (#856 story 1), sorted: why the
    /// `Blockchain client` framework was set, shown with it ("Blockchain client (ethers)",
    /// `camerata_ui_core::scan::chain_stack::framework_display`). Empty exactly when `frameworks`
    /// has no `Blockchain client`; left out of the JSON then, so older stacks read the same.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chain_libraries: Vec<String>,
}

pub use ai_call_map::{AiCallMap, RepoAiMap, RepoAiMapState};
/// One piece of evidence that a repo builds on a model API, and its kind (#370, #723). Defined in
/// the pure `camerata-ai-detect` crate, which stack detection calls for every file; re-exported
/// here so the JSON shape of `RepoStack::ai_signals` and every caller stay the same.
pub use camerata_ai_detect::{AiSignal, AiSignalKind};

/// Real code-volume for one language (P6, 2026-09-29): non-blank source lines counted from the
/// exact files the scan read, after the same noise-pruning `code_chars`/`files_excluded` already
/// apply — never a synthetic average-bytes-per-line guess. See
/// `propose::count_source_lines`, which produces the totals this is built from, and
/// `report_export::CoverJson::code_lines_by_language`, which renders it (hidden entirely when
/// the total is zero, per the "never render 0" cover rule).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct LanguageVolume {
    pub language: String,
    pub lines: usize,
}

/// The size of one repo of a multi-repo scan: the files read and the non-blank source lines in
/// them. [`ScanReport::code_lines`] is the sum over the repos; this keeps the parts, so a report
/// about several services can say how large each one is.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct RepoVolume {
    pub repo: String,
    pub files: usize,
    pub lines: usize,
}

/// Turn a `language -> line count` accumulator (merged across every repo in the scan) into the
/// sorted `Vec<LanguageVolume>` the report carries: highest line count first, language name as
/// the tiebreak so output is deterministic.
pub(crate) fn finalize_language_breakdown(
    by_lang: std::collections::BTreeMap<String, usize>,
) -> Vec<LanguageVolume> {
    let mut v: Vec<LanguageVolume> = by_lang
        .into_iter()
        .map(|(language, lines)| LanguageVolume { language, lines })
        .collect();
    v.sort_by(|a, b| {
        b.lines
            .cmp(&a.lines)
            .then_with(|| a.language.cmp(&b.language))
    });
    v
}

/// A scan-coverage note: a tool that was skipped or could not run during the
/// preview pass. This is informational (not a violation). The UI renders these
/// in a separate "Scan coverage" section, distinct from the violations table.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CoverageNote {
    /// The tool or source that generated this note (e.g. `ruff`, `eslint`, `unrouted`).
    pub tool: String,
    /// Human-readable explanation of why this tool/rule was skipped or failed.
    pub message: String,
    /// The repo (`owner/repo`) the note is about, for a tool that ran once per repo. `None` for a
    /// note about the whole scan, or one written before notes named their repo. A tool that
    /// failed on one repo and ran on another is two facts; this is what keeps them apart when
    /// the ledger is reconciled. The reconciliation reads a `None` note for every repo, so the
    /// preview pass stamps each tool note with its repo before it joins the report
    /// (`merge_scan_preview`, PR 1150 review).
    #[serde(default)]
    pub repo: Option<String>,
    /// True when the tool was INVOKED and then failed (it crashed, exited non-zero without a
    /// result, or wrote output nobody could read). False for a tool that was not run: withheld
    /// by policy, not installed or not provisionable, or given no rule to run. The first is a
    /// failed part (it locks a client export and can be resumed); the second is a disclosed limit
    /// of the scope. `serde(default)` (false) so a report persisted before this loads unchanged.
    #[serde(default)]
    pub tool_failed: bool,
}

/// The pass name a repo that could not be read is recorded under. Stable: a persisted report
/// carries it.
pub const REPOSITORY_READ_PASS: &str = camerata_api_types::failed_part::REPOSITORY_READ;

/// The pass name a git read of an inspected repository that failed is recorded under (#587): the
/// repository is there, but gitoxide could not read part of it. Stable: a persisted report
/// carries it.
pub const GIT_READ_PASS: &str = "git read";

/// Split a repo's generated files into the ones the secret checks searched and the ones they did
/// not: with the floor off `searched` is empty, and a file over the search ceiling or not text
/// never got into it. Coverage words each group for what actually ran.
pub(crate) fn split_generated_by_search(
    generated: Vec<String>,
    searched: &std::collections::HashSet<String>,
) -> (Vec<String>, Vec<String>) {
    generated.into_iter().partition(|p| searched.contains(p))
}

/// What a repo that could not be inspected leaves behind: see
/// [`ScanReport::note_repo_not_inspected`]. Split into its three destinations so the scan loop,
/// which holds them as separate locals, and the report method share one implementation.
fn record_repo_not_inspected(
    ledger: &mut crate::scan_ledger::ScanLedger,
    failed_passes: &mut Vec<crate::ai_audit::FailedPass>,
    not_inspected: &mut Vec<(String, String)>,
    spec: &str,
    reason: &str,
    selected: &[SelectedRule],
    corpus: Option<&camerata_rules::RuleSet>,
) {
    if not_inspected.iter().any(|(repo, _)| repo == spec) {
        return;
    }
    not_inspected.push((spec.to_string(), reason.to_string()));
    failed_passes.push(crate::ai_audit::FailedPass {
        repo: spec.to_string(),
        pass: REPOSITORY_READ_PASS.to_string(),
        reason: reason.to_string(),
        files_not_reviewed: 0,
        class: crate::ai_audit::FailureClass::Io,
        files: Vec::new(),
        attempts: Vec::new(),
        scope_note: false,
    });
    // Every rule that would have run on this repo is on record as not run, so none of them can
    // read as "checked, found nothing" for it, and the rules that did run on other repos are
    // listed as incomplete with this repo named.
    let skip = format!("{}: {reason}", crate::scan_ledger::REPO_UNREADABLE_MARKER);
    for rid in AUDIT_RULES {
        ledger.record_rule(
            spec,
            *rid,
            crate::scan_ledger::RuleTier::Deterministic,
            false,
            Some(skip.clone()),
            0,
            0,
        );
    }
    for rule in selected.iter().filter(|r| r.applies_to(spec)) {
        // A rule left out for its language would not have run on a readable repo either (#1787).
        if AUDIT_RULES.contains(&rule.id.as_str())
            || crate::parked_rules::is_parked(corpus, &rule.id)
        {
            continue;
        }
        let tier = if is_ci_tier_rule(&rule.id, corpus) {
            crate::scan_ledger::RuleTier::Architectural
        } else {
            crate::scan_ledger::RuleTier::Semantic
        };
        ledger.record_rule(spec, rule.id.clone(), tier, false, Some(skip.clone()), 0, 0);
    }
}

/// The git identity of ONE audited source dir at the moment it was scanned: exactly
/// what code was read, so a report can state without ambiguity what state the
/// audited tree was in. Captured via `git rev-parse HEAD` + `git status --porcelain`
/// (mirrors `workspace::checkout_status`'s pattern). A dirty tree never blocks the
/// scan — it is only disclosed, here.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct AuditedRef {
    /// `owner/repo` (matches `ScanReport::repos` / `Finding::repo`).
    pub repo: String,
    /// Full commit SHA (`git rev-parse HEAD`). `None` when the source dir is not a
    /// git repo or the command failed — fail-soft, never blocks the scan.
    #[serde(default)]
    pub sha: Option<String>,
    /// Current branch name (`git rev-parse --abbrev-ref HEAD`). `None` on detached
    /// HEAD or when the command failed.
    #[serde(default)]
    pub branch: Option<String>,
    /// True when `git status --porcelain` reported uncommitted changes at scan time.
    #[serde(default)]
    pub dirty: bool,
    /// `git config --get remote.origin.url` as observed at scan time (tokenless by
    /// construction: Camerata's own clone path scrubs it, and a hand-made clone's URL is the
    /// operator's own). `None` on a non-git folder or when there is no origin. Informational,
    /// for the deletion record and the renamed-origin report: the remote-match guard compares
    /// `owner/repo` identities and never this string.
    #[serde(default)]
    pub origin_url: Option<String>,
    /// The origin's default branch (`git symbolic-ref refs/remotes/origin/HEAD`, as `main` /
    /// `master`); `None` when the clone has no such ref. Lets re-fetch name "latest from main".
    #[serde(default)]
    pub default_branch: Option<String>,
}

/// Provenance stamp on a `ScanReport`: exactly what was audited, with what
/// models/config, so the report can be forwarded to a client or board without an
/// asterisk. Additive — see `ScanReport::provenance`'s `#[serde(default)]` — so
/// previously-persisted reports still deserialize (with an empty/default stamp).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct ScanProvenance {
    /// Git identity of every source dir audited (see [`AuditedRef`]).
    pub audited_refs: Vec<AuditedRef>,
    /// The model resolved for the Phase-2 AI audit (`onboard_audit_start`). `None`
    /// on a floor-only / Phase-1 scan that never resolved an audit model.
    pub audit_model: Option<String>,
    /// The model resolved for the calibration pass. `None` when calibration never ran.
    pub calibration_model: Option<String>,
    /// The model the group reviewer (stage 2) ran on, resolved. `None` when it never ran (no AI
    /// review, no findings, or a report from before the group reviewer existed).
    #[serde(default)]
    pub group_review_model: Option<String>,
    /// The model the clone-candidate judge (`clone_advisory`, Wave C) ran on, resolved by
    /// `resolve_clone_judge_model`: the explicit pick, else
    /// the fast tier's built-in primary (Haiku 5.5). `None` when the judge never made a model call this scan (no
    /// clone rule armed, no candidates, or no model available), so a before/after comparison
    /// can attribute a change in the clone rules' findings to the judge.
    #[serde(default)]
    pub clone_judge_model: Option<String>,
    /// The execution mode (`parallel` | `sequential`).
    pub mode: String,
    /// Whether thorough (multi-pass consensus) calibration was requested (#51).
    pub thorough: bool,
    /// Whether the opt-in deep compliance & security tier ran (#55).
    pub deep: bool,
    /// Fingerprint of the rule selection actually audited (already computed for the
    /// incremental-scan cache; stamped here so the report states exactly which rule
    /// SET produced these findings).
    pub rules_fingerprint: String,
    /// The rule ids ACTUALLY audited this run (the `selected` set passed to
    /// `audit_repos` — NOT `proposed_rules`, which is only the starter-set proposal).
    /// Powers "what's healthy" (audited rules with zero findings).
    pub audited_rule_ids: Vec<String>,
    /// Camerata's own version (`env!("CARGO_PKG_VERSION")`) at scan time.
    pub camerata_version: String,
    /// The osv-scanner version used for the dependency-vulnerability pass, when the
    /// deterministic floor (and therefore dep-audit) ran. `None` when
    /// `run_deterministic` was false (dep-audit never ran).
    pub osv_scanner_version: Option<String>,
    /// "Vulnerability data as of": how current the CISA KEV, FIRST EPSS and OSV data behind the
    /// dependency findings was, or plainly that a feed was not checked (see
    /// [`crate::vuln_intel`]). `None` when no dependency audit ran (or the report predates the
    /// stamp); the export then states every feed as not checked. `serde(default)` so a
    /// previously persisted report still loads.
    #[serde(default)]
    pub vulnerability_data: Option<crate::vuln_intel::VulnDataStamp>,
    /// RFC3339 timestamp when this audit run started.
    pub started_at: String,
    /// RFC3339 timestamp when this audit run finished.
    pub finished_at: String,
    /// The Claude Code sessions this run's model calls created on the `Cli` backend (one per
    /// `claude -p` spawn; empty on the `Api` backend). Each persists its prompt, which carries
    /// client source, under `~/.claude/projects/`, so source deletion needs the ids to remove
    /// exactly those files. Copied onto the persisted inspection entry. `serde(default)` so a
    /// previously persisted report still loads.
    #[serde(default)]
    pub model_sessions: Vec<crate::llm::ModelSession>,
    /// The build this inspection was scanned with: version, commit, dirty flag and rule library,
    /// filled from the run's pin at scan time (issue #341). An export made later, by a newer
    /// build, states it as saved and never recomputes it. `None` for a report saved before it was
    /// recorded; the package then says "Scanned with: not recorded".
    #[serde(default)]
    pub scanned_with: Option<ScanBuild>,
    /// When the inspection started, RFC 3339 in UTC (#780): the one instant every surface of the
    /// package dates the inspection by ([`crate::report_export::scan_instant`]). Filled by the
    /// caller from the saved run ([`crate::run_store::stamp_inspection_date`]), so a resume on a
    /// later day states the day the run started, not the day it finished. `None` for a report
    /// saved before it was recorded, which keeps the date it always stated (its finish time, else
    /// its start time).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inspection_started_at: Option<String>,
    /// The Batch highlight budget per file this run's deterministic checkers read each file
    /// within, in seconds (#1023), so a Not assessed row that names the budget can be checked
    /// against the run's own record. `None` when the deterministic checks did not run, or for a
    /// report saved before it was recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub batch_highlight_budget_seconds: Option<u64>,
}

pub use crate::run_store::engine_pin::ScanBuild;

/// The full scan result across one or more repos. Brownfield onboarding treats a
/// SET of inter-related repos (e.g. a .NET API + a Python worker + a React app) as
/// one unit: findings and the proposed ruleset aggregate across all of them, each
/// finding tagged with its repo.
///
/// Reading a saved one corrects what an earlier build stored wrong: see the `Deserialize` below.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(remote = "Self")]
pub struct ScanReport {
    /// The repos scanned (`owner/repo`).
    pub repos: Vec<String>,
    /// The detected stack per repo (languages + frameworks).
    #[serde(default)]
    pub stacks: Vec<RepoStack>,
    /// Number of files scanned across all repos.
    pub files_scanned: usize,
    /// How many of `files_scanned` are test/fixture files (`is_test_or_fixture_path`). Drives
    /// the style-family minimum-corpus gate (Bug 4 §2d): a repo below `MIN_STYLE_CORPUS_FILES`
    /// test files has no established test corpus, so `testing-style` deviations are conventions,
    /// not defects. Additive/`serde(default)` so prior persisted reports still load.
    #[serde(default)]
    pub test_file_count: usize,
    /// Scannable files (code extension) PRUNED as build/dep/cache/generated noise before the
    /// scan. Surfaced so the filter's effect is visible ("N scanned, M excluded as noise").
    #[serde(default)]
    pub files_excluded: usize,
    /// Non-blank lines in the files counted in `files_excluded`, read at scan time through
    /// `count::excluded_noise_lines`, the function `camerata count` uses, so the export can state
    /// the full quote basis (counted lines plus what was excluded as noise) without the source
    /// on disk. `None` for a report from before this was recorded, or from a path that read no
    /// local files: an honest absence in the manifest, never a fabricated zero.
    #[serde(default)]
    pub excluded_noise_lines: Option<usize>,
    /// Total characters of scannable code across all repos (after noise pruning). Drives the
    /// pre-audit cost estimate: the digest the model sees is built from this, so it's the
    /// honest token base before chunk/batch multipliers.
    #[serde(default)]
    pub code_chars: usize,
    /// Non-blank source lines across every scannable file this run actually read (same
    /// noise-pruned file set `code_chars` sums), computed alongside it in `scan_repos`/
    /// `audit_repos` via `propose::count_source_lines`. P6 (2026-09-29): the cover's "code
    /// volume" row renders THIS (a real SLOC count), not `code_chars`. 0 when genuinely no
    /// local file was read this run (e.g. a compliance-blocked AI-only request) — the cover
    /// must hide the code-volume field entirely rather than render a zero.
    #[serde(default)]
    pub code_lines: usize,
    /// `code_lines` broken out by language (via `propose::lang_for_ext`), sorted by line count
    /// descending then language name. Files with an unrecognized extension still count toward
    /// `code_lines` (matching `code_chars`'s all-files scope) but are not attributed to any
    /// language here — exactly like `stacks.languages` already leaves them out of the
    /// language list. Empty whenever `code_lines` is 0.
    #[serde(default)]
    pub code_lines_by_language: Vec<LanguageVolume>,
    /// Rule ids EXCLUDED from this code-only audit because they're MECHANICAL — enforced in
    /// CI from build/runtime/DB context (query-plan inspection, migration audit, AST lint),
    /// not judgeable from a static code digest. They're wired into `.camerata/ci-checks.json`
    /// instead. Surfaced (like `files_excluded`) so the re-tiering is visible, not silent.
    #[serde(default)]
    pub excluded_mechanical_rules: Vec<String>,
    /// Every violation found, across all repos (each tagged with its repo).
    #[serde(deserialize_with = "crate::finding_status::de_findings")]
    pub findings: Vec<Finding>,
    /// The proposed starter ruleset (aggregated over all repos).
    pub proposed_rules: Vec<ProposedRule>,
    /// True when no scan was performed because GitHub is not connected.
    pub gated: bool,
    /// True when the scan was REFUSED by the compliance backend gate — a project on the `Api`
    /// backend with no Anthropic key configured, i.e. a
    /// [`crate::llm::BackendResolution::Blocked`]. Distinct from `gated` (the GitHub-connect
    /// gate): both mean "no scan ran", but this is the compliance block, so the UI renders it
    /// under its own "Scan blocked" heading with a key/CLI hint rather than inferring the
    /// state from the report's shape. See `docs/design/2026-09-22_per-project-backend.md`.
    #[serde(default)]
    pub blocked: bool,
    /// Set when the compliance backend gate resolved to `Blocked` (API-only project, no
    /// Anthropic key) for this run, but the scan was NOT aborted because a local pass
    /// (the deterministic floor, and/or preview linters / dep-audit) was requested and
    /// ran anyway. Distinct from `blocked`: `blocked` means "nothing ran at all"; this
    /// field means "the AI review specifically did not run, but you are still looking at
    /// a real (partial) result, not a silent empty table". Also set (alongside `blocked`)
    /// when the request was AI-only and therefore nothing local could run either — see
    /// `audit_repos`'s gate-handling doc comment. `#[serde(default)]` so a report
    /// persisted before this field existed still deserializes as `None`.
    #[serde(default)]
    pub ai_blocked_reason: Option<String>,
    /// Set when the AI review was REQUESTED (compliance gate did not block it) but every
    /// pass failed with a real error (bad model id, an API/CLI transport error, an auth
    /// failure, …) so the AI review produced no findings. Carries the first such error's
    /// text, verbatim, so the operator sees the actual reason rather than a silent empty
    /// table. Never set on the happy path (some passes succeeding is not an error, even
    /// if a minority failed). `#[serde(default)]` for the same back-compat reason as
    /// `ai_blocked_reason`.
    #[serde(default)]
    pub ai_error: Option<String>,
    /// A human message (e.g. the connect-GitHub gate, a per-repo error, or a cap).
    pub message: Option<String>,
    /// REAL token usage + cost for the Phase-2 audit (every pass + calibration), when the
    /// backend reported it. Drives the actual-vs-estimated readout. None on a Phase-1 scan.
    #[serde(default)]
    pub actual_usage: Option<crate::ai_audit::ActualUsage>,
    /// The OPT-IN deep compliance & security tier output (#55): SOC-2 gap analysis + deep
    /// security audit + threat model. `None` unless the audit request set `deep` — the
    /// standard scan never populates this. Everything inside is ADVISORY + model-inferred
    /// (#62); the tier carries its own honesty disclaimer.
    #[serde(default)]
    pub deep: Option<crate::ai_audit::DeepReport>,
    /// Coverage notes from the scan-time preview pass: tools that were skipped or
    /// unavailable. These are scan-COVERAGE information, not violations — they must
    /// not appear in the findings/violations table. Use [`CoverageNote`] entries.
    #[serde(default)]
    pub coverage_notes: Vec<CoverageNote>,
    /// What was actually audited: git refs (sha/branch/dirty) per repo, the
    /// models/mode/rule-selection used, and the tool versions involved. The
    /// board-forwardable report's credibility backbone — see [`ScanProvenance`].
    /// Additive (`#[serde(default)]`) so previously-persisted reports still load,
    /// with an empty/default stamp.
    #[serde(default)]
    pub provenance: ScanProvenance,
    /// Per-rule recommendation for every MULTI-OPTION semantic rule this scan evaluated —
    /// keyed by rule id (uppercased). Surfaced alongside `findings` so the UI can render the
    /// "Evaluated against: <option> (AI recommended) · Why? · Change" control per rule,
    /// including rules with zero violations (the review panel lists every multi-option rule
    /// in scope, not just the ones with findings). Populated across ALL scanned repos; when a
    /// project-level rule is scanned in more than one repo the LAST repo processed wins (a
    /// rule's recommendation is expected to converge across repos in the common case — this
    /// is a documented simplification, not a per-repo store). A targeted `rescan-alternatives`
    /// call updates the entries for exactly the rules it re-evaluated, marking them
    /// `operator_chosen`. See `docs/design/2026-09-22_audit-integrated-alternatives.md`.
    #[serde(default)]
    pub recommendations: std::collections::HashMap<String, crate::ai_audit::RuleRecommendation>,
    /// Every recommendation the scan made, one per (rule, repo): each names its repo, so a
    /// convention one service follows is never stated for another. [`Self::recommendations`] is
    /// the by-rule view kept for readers that want one entry per rule; this is the list a
    /// report that speaks per repo reads. `#[serde(default)]` so an older report still loads.
    #[serde(default)]
    pub recommendations_by_repo: Vec<crate::ai_audit::RuleRecommendation>,
    /// One convention record for each (repo, rule with options) the agent finder judged: the
    /// options, the places recorded for each, the standard and the finder rows that cite the
    /// rule (see [`crate::conventions`]). Empty for a report saved before the convention model;
    /// [`crate::conventions::upgrade`] builds it from the recommendations when one is loaded.
    #[serde(default)]
    pub conventions: Vec<camerata_api_types::audit::RuleConvention>,
    /// Where services of one project differ on a rule: the rules violated in at least one repo
    /// and clean in at least one other, as an observation, never a finding (see
    /// [`patterns_matrix`]). Empty for a project of one repo. Rebuilt from the ledger and the
    /// findings by [`Self::refresh_patterns_across_services`] whenever a report is stored or
    /// sealed, so it can never disagree with them.
    #[serde(default)]
    pub patterns_across_services: patterns_matrix::PatternsAcrossServices,
    /// What the app is made of and how the parts connect (#1674), all repos together. `None` for an
    /// inspection from before the map existed, which is never the same as a map with nothing in it
    /// (see [`camerata_api_types::system_map`]). Never a finding and never counted as one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system_map: Option<camerata_api_types::system_map::SystemMap>,
    /// The main paths that were followed over the map (#1675). `None` for an inspection without
    /// that review.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub architecture_review: Option<camerata_api_types::system_map::ArchitectureReview>,
    /// The calls the app makes and the addresses its server answers (#1776), by repository.
    /// `None` when the comparison was not switched on, which is never the same as lists with
    /// nothing in them. Never a finding and never counted as one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_server: Option<camerata_api_types::app_server::AppServer>,
    /// The queries of the app and the schema of its database (#1776), by repository, and their
    /// comparison. `None` when it was not switched on. For the operator only: nothing in it is a
    /// finding or part of an export.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_database: Option<camerata_api_types::app_database::AppDatabase>,
    /// The files and source lines of each repo read, in scan order. [`Self::code_lines`] and
    /// [`Self::files_scanned`] are the totals over these.
    #[serde(default)]
    pub volume_by_repo: Vec<RepoVolume>,
    /// The repos the scan was asked to inspect and could not: `(repo, reason)`. A folder that
    /// is gone, a repo whose files could not be read. Such a repo is also in
    /// [`Self::failed_passes`] (pass `repository read`) and has not-run rows in the ledger, but
    /// this is the one list that says the deliverable covers fewer repos than the project, and
    /// the release gate refuses a package while it is not empty. Empty on a scan that read every
    /// repo.
    #[serde(default)]
    pub repos_not_inspected: Vec<(String, String)>,
    /// W6: every audit pass that FAILED or timed out during this scan (e.g. the alternative-
    /// recommendation pass hitting the CLI hang timeout), never silently swallowed. The
    /// export (`report_export::build_report_json`) turns each entry into an explicit
    /// disclosure line in BOTH the methodology and the executive summary — a scan must never
    /// ship a report that quietly omits a pass's output. Empty on the happy path (no pass
    /// failed). `#[serde(default)]` so a report persisted before this field existed still
    /// deserializes as empty rather than failing to load.
    #[serde(default)]
    pub failed_passes: Vec<crate::ai_audit::FailedPass>,
    /// The saved run this scan is (see [`crate::run_store`]); `camerata inspect --resume` and the
    /// cockpit's "Run what remains" button run what is left of it. `None` when the run could not
    /// be saved, and for a report written before runs were saved.
    #[serde(default)]
    pub run_id: Option<String>,
    /// The review tree: category, rule, sub-group, then the sites ([`crate::review_tree`]). Built
    /// from the rows wherever a report becomes final ([`Self::assign_site_keys`]), so it is
    /// sealed with them and stored in the inspection entry. `None` only on a report that never
    /// passed through there.
    #[serde(default)]
    pub tree: Option<crate::review_tree::ReviewTree>,
    /// A10: the rows the engine threw out and kept (`engine_discard`), each marked with its
    /// reason. They are not in [`Self::findings`], so every exporter leaves them out by default,
    /// and they never hold or block an export. Additive/`serde(default)` so older reports load.
    #[serde(default)]
    pub discarded: Vec<Finding>,
    /// W1: the pipeline-integrity ledger — per-rule "did it actually run" facts and
    /// per-stage row accounting, accumulated during this scan. `report_export::
    /// build_report_json` derives "What's healthy" / "excluded from this audit" / the
    /// scorecard's "Clean" badge FROM this ledger rather than from mere rule selection, and
    /// adds its own report-build-time partition stage before deriving them. Empty (not
    /// `None`) on any pre-W1 code path that hasn't been updated to populate it yet — an empty
    /// ledger is the documented back-compat signal `build_report_json` falls back on.
    /// `#[serde(default)]` so a report persisted before this field existed still deserializes.
    #[serde(default)]
    pub ledger: crate::scan_ledger::ScanLedger,
    /// The AI call map of every repo the inspection read, with the file kinds it does not read
    /// (#1132). Additive: a report saved before the map existed loads as
    /// [`ai_call_map::AiCallMap::NotBuilt`], which reads as "the map was not built", never as "no
    /// model calls".
    #[serde(default)]
    pub ai_call_map: ai_call_map::AiCallMap,
}

impl Serialize for ScanReport {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        // The writer `#[serde(remote = "Self")]` makes for the fields.
        ScanReport::serialize(self, serializer)
    }
}

impl<'de> Deserialize<'de> for ScanReport {
    /// Every reader of a saved inspection comes through here, so the review screens, a recheck and
    /// every export see the same corrected rows. The saved file is not written.
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        // The reader `#[serde(remote = "Self")]` makes for the fields.
        let mut report = ScanReport::deserialize(deserializer)?;
        crate::dep_upgrade_groups::correct_saved_versions(&mut report);
        Ok(report)
    }
}

impl ScanReport {
    /// Whether the AI review covered every file it was handed: no fatal AI error, no scan pass
    /// that failed over files (`files_not_reviewed > 0`), and the spend limit did not stop the
    /// run. The ONE completeness predicate: a scan manifest's `ai_covered` and the delta rescan's
    /// reading of a saved inspection both use it, so neither can carry the absent findings of an
    /// unreviewed file forward as "reviewed, found nothing". A failed pass that is not over
    /// files (recommendations, fix text, the clone judge) leaves every file's review intact and
    /// does not count. This does not say whether the review was on at all; callers add that.
    pub fn ai_review_complete(&self) -> bool {
        self.ai_error.is_none()
            && self.failed_passes.iter().all(|f| f.files_not_reviewed == 0)
            && !self.ledger.is_cost_capped()
            && !self.ledger.is_outage_stopped()
            && self.repos_not_inspected.is_empty()
    }

    /// Whether the AI review reviewed something: it asked a model, or it had nothing to ask
    /// because no file changed since the inspection whose review it carries on (#1839). `None` as
    /// the audit model alone cannot say which. An inspection with the AI review off or blocked
    /// carries nothing on, so it is neither.
    pub fn ai_review_ran_or_had_no_file_to_read(&self) -> bool {
        let every_file_is_carried = self.ledger.incremental().is_some_and(|c| {
            // A repository that is read in full counts in the files alone.
            c.changed == 0 && c.carried_files >= self.ledger.input().files_scanned
        });
        self.provenance.audit_model.is_some() || every_file_is_carried
    }

    /// Why this inspection is not a complete run, in plain words for the operator; empty when it
    /// is complete. A client export is refused, and a package that records any of these is
    /// refused by the release gate, while this is not empty (Zach, 2026-10-28: "We can't ship a
    /// product to anyone that didn't fully run end-to-end properly."). Counts every failed pass,
    /// every part that did not run (spend limit or outage stop), a fatal AI error and any repo
    /// not inspected. Files left out as scope (vendored, generated, binary, over the size limit)
    /// are not failures and are not counted here.
    ///
    /// A finder-named id recorded not judged counts too (#616, PO ruling on #695): the findings
    /// under it may belong to a library rule, and nothing ships to a client until a recheck has
    /// had them judged ([`crate::rule_fit::hold_reason_for`] names the way: the app's resume for an
    /// app run, the command line's recheck otherwise).
    ///
    /// An id with no decision at all is counted only when nothing else holds the run (#742 round
    /// 1): a run stopped before rule fit (spend limit, outage, a repository not inspected) is
    /// already held, and its resume runs rule fit before this hold could be the last reason, so a
    /// recheck is never named as the way on for it. An id recorded not judged is always counted.
    pub fn incomplete_reasons(&self) -> Vec<String> {
        use crate::rule_fit::HoldWay;
        let mut out = self.incomplete_reasons_besides_rule_fit();
        let block = self.ledger.rule_fit();
        let held_already = !out.is_empty();
        let ids: Vec<String> = crate::rule_fit::not_judged_ids(self)
            .into_iter()
            .filter(|id| block.of(id).is_some() || !held_already)
            .collect();
        let way = if block.app_run {
            HoldWay::App
        } else if ids.iter().all(|id| block.of(id).is_none()) {
            HoldWay::Either
        } else {
            HoldWay::CommandLine
        };
        out.extend(crate::rule_fit::hold_reason_by(ids.len(), way));
        out
    }

    /// [`Self::incomplete_reasons`] without the hold for finder-named ids not judged: what would
    /// still be unfinished once a recheck has had every id judged. A failed rule fit judge call
    /// is a failed part and is still counted here; a caller that redoes it leaves it out of
    /// `failed_passes` first.
    pub fn incomplete_reasons_besides_rule_fit(&self) -> Vec<String> {
        self.incomplete_reasons_over(|_| true)
    }

    /// [`Self::incomplete_reasons_besides_rule_fit`], counting only the failed parts `counts`
    /// keeps.
    fn incomplete_reasons_over(
        &self,
        counts: impl Fn(&crate::ai_audit::FailedPass) -> bool,
    ) -> Vec<String> {
        use crate::ai_audit::FailureClass;
        let mut out: Vec<String> = Vec::new();
        if let Some(e) = &self.ai_error {
            out.push(format!("the AI review failed: {e}"));
        }
        if !self.repos_not_inspected.is_empty() {
            let names: Vec<&str> = self
                .repos_not_inspected
                .iter()
                .map(|(repo, _)| repo.as_str())
                .collect();
            out.push(format!(
                "{} repositor{} not inspected: {}",
                names.len(),
                if names.len() == 1 {
                    "y was"
                } else {
                    "ies were"
                },
                names.join(", ")
            ));
        }
        // A disclosed limit of the scope (a tool not run by policy) is not a failed part.
        let parts = || {
            self.failed_passes
                .iter()
                .filter(|f| !f.scope_note && counts(f))
        };
        let did_not_run = parts()
            .filter(|f| matches!(f.class, FailureClass::SpendLimit | FailureClass::OutageStop))
            .count();
        let failed: Vec<&crate::ai_audit::FailedPass> = parts()
            .filter(|f| !matches!(f.class, FailureClass::SpendLimit | FailureClass::OutageStop))
            .collect();
        if !failed.is_empty() {
            let mut names: Vec<String> = failed
                .iter()
                .take(3)
                .map(|f| format!("{}, {}", f.repo, f.pass))
                .collect();
            if failed.len() > 3 {
                names.push(format!("and {} more", failed.len() - 3));
            }
            out.push(format!(
                "{} part{} failed ({})",
                failed.len(),
                if failed.len() == 1 { "" } else { "s" },
                names.join("; ")
            ));
        }
        if did_not_run > 0 || self.ledger.is_outage_stopped() || self.ledger.is_cost_capped() {
            // The stop record's own cause (a rate limit, billing, the network), the same words
            // the stop line prints.
            let outage_cause = self
                .ledger
                .outage()
                .map(|o| format!("the run stopped because {}", o.trigger.phrase()));
            let cause = if let Some(outage_cause) = &outage_cause {
                outage_cause.as_str()
            } else if self.ledger.is_cost_capped() {
                match self.ledger.cost_cap() {
                    Some(c) if c.cost_unknown => {
                        "the spend limit could not be enforced (a call's cost could not be \
                         determined) and stopped the run"
                    }
                    Some(c) if c.checkpoint.as_ref().is_some_and(|cp| cp.stopped) => {
                        crate::cost_checkpoint::CAUSE_PROJECTED
                    }
                    _ => "the spend limit stopped the run",
                }
            } else {
                "the spend limit or an outage stopped the run"
            };
            out.push(format!(
                "{cause}; {did_not_run} part{} did not run and {} never checked",
                if did_not_run == 1 { "" } else { "s" },
                if did_not_run == 1 { "was" } else { "were" }
            ));
        }
        out
    }

    /// The operator note for one of the scan's deterministic merges (the preview checks, the
    /// runtime pass, the dependency audit) when it must not run on this report; `None` when it
    /// may. After an outage stop nothing later runs (#582 lists "the merges"): a merge would add
    /// rows to an inspection that is exported to nobody, and the dependency audit and the runtime
    /// pass reach out to the network. A resume runs them over the whole inspection. Every caller
    /// (the command line and the app's job) asks this one function.
    pub fn scan_merges_refusal(&self, what: &str) -> Option<String> {
        let outage = self.ledger.outage()?;
        Some(format!(
            "{what}: not run, because the run stopped ({}); a resume runs it",
            outage.trigger.phrase()
        ))
    }

    /// Record `note` once among the run notes.
    pub fn note_once(&mut self, note: String) {
        if !self.ledger.runner_notes().contains(&note) {
            self.ledger.record_runner_notes(vec![note]);
        }
    }

    /// Why a stage that reads across repos (the group reviewer, the possible-duplicate check) must
    /// not start on this report, in plain words for the operator; `None` when it may.
    ///
    /// Owner ruling (#582): "A failure stops/pauses the scan, period." Such a stage reads every
    /// repo's rows and fix text at once, so over a partial row set it would spend on a review
    /// that the resume has to throw away and redo, and its output would describe an inspection
    /// that never happened. It refuses while any part failed or did not run
    /// ([`Self::incomplete_reasons`]) and while the run is outage-stopped. The outage stop is
    /// named on its own although `incomplete_reasons` already counts it: the stage must never
    /// start after a stop, whatever a later change to that list does.
    ///
    /// A failed part a recheck of the saved run redoes ([`is_redone_by_a_recheck`]) does not hold
    /// such a stage back: it is not missing work of a repository, the stage reads the rows either
    /// way, and a recheck that finishes the run must find the stage's work there. Held back by it,
    /// the stage would never run, and the recheck would finish a run without it.
    pub fn cross_repo_stage_refusal(&self) -> Option<String> {
        // A pipeline integrity disclosure is the final checks' finding about the run's own
        // bookkeeping, not missing work: every repository's findings are there, and a recheck on
        // a newer build replaces it (#588). It does not hold back a stage that spans repos.
        let reasons = self.incomplete_reasons_over(|f| {
            !f.pass
                .starts_with(crate::scan_ledger::INTEGRITY_PASS_PREFIX)
                && !is_redone_by_a_recheck(f)
        });
        if !reasons.is_empty() {
            return Some(reasons.join("; "));
        }
        if let Some(outage) = self.ledger.outage() {
            return Some(format!(
                "the run stopped because {}",
                outage.trigger.phrase()
            ));
        }
        None
    }

    /// Record a repo the scan was asked to inspect and could not (a folder that is gone, files
    /// that could not be read): a failed `repository read` pass, a not-run ledger row for every
    /// rule that applies to it, and an entry in [`Self::repos_not_inspected`]. The repo is never
    /// listed in [`Self::repos`], so nothing downstream reads it as inspected, and the release
    /// gate refuses a package while the list is not empty.
    pub fn note_repo_not_inspected(
        &mut self,
        spec: &str,
        reason: &str,
        selected: &[SelectedRule],
        corpus: Option<&camerata_rules::RuleSet>,
    ) {
        record_repo_not_inspected(
            &mut self.ledger,
            &mut self.failed_passes,
            &mut self.repos_not_inspected,
            spec,
            reason,
            selected,
            corpus,
        );
    }

    /// Redact every finding and every report-level string in place; returns how many secret
    /// values had to be replaced. Zero on a healthy pipeline (every producer redacts at
    /// construction), so a non-zero count is a missed producer. Idempotent.
    pub(crate) fn redact_before_seal(&mut self) -> usize {
        redact::redact_findings(&mut self.findings) + redact::redact_report_text(self)
    }

    /// Belt and braces for secret redaction (docs/design/2026-10-23_secret-redaction-and-
    /// release-gate.md section 4.1): every producer redacts its own rows at construction, so a
    /// non-zero count here means a producer is missing `redact_finding`. Redact anyway (the row
    /// set is final and every consumer reads it), and say so loudly, never silently. Run by
    /// [`Self::seal`] and by anything else that persists the report before it is sealed.
    pub(crate) fn sweep_secrets_before_seal(&mut self) {
        let missed = self.redact_before_seal();
        if missed > 0 {
            tracing::warn!(
                missed,
                "{missed} secret value(s) reached seal unredacted; a producer is missing \
                 redact_finding (see docs/design/2026-10-23_secret-redaction-and-release-gate.md)"
            );
        }
    }

    /// The connect-GitHub gate result: no scan performed.
    pub fn gated(repos: &[String]) -> Self {
        Self {
            run_id: None,
            tree: None,
            repos: repos.to_vec(),
            stacks: Vec::new(),
            files_scanned: 0,
            test_file_count: 0,
            files_excluded: 0,
            excluded_noise_lines: None,
            excluded_mechanical_rules: Vec::new(),
            code_chars: 0,
            code_lines: 0,
            code_lines_by_language: Vec::new(),
            findings: Vec::new(),
            proposed_rules: Vec::new(),
            gated: true,
            blocked: false,
            ai_blocked_reason: None,
            ai_error: None,
            actual_usage: None,
            deep: None,
            message: Some(
                "Connect GitHub (set CAMERATA_GITHUB_TOKEN) so Camerata can read the repo(s)."
                    .to_string(),
            ),
            coverage_notes: Vec::new(),
            provenance: ScanProvenance::default(),
            recommendations: std::collections::HashMap::new(),
            repos_not_inspected: Vec::new(),
            recommendations_by_repo: Vec::new(),
            conventions: Vec::new(),
            patterns_across_services: patterns_matrix::PatternsAcrossServices::default(),
            system_map: None,
            architecture_review: None,
            app_server: None,
            app_database: None,
            volume_by_repo: Vec::new(),
            failed_passes: Vec::new(),
            discarded: Vec::new(),
            ledger: crate::scan_ledger::ScanLedger::new(),
            ai_call_map: Default::default(),
        }
    }

    /// A scan that never produced a real result because the pipeline crashed (a caught
    /// panic) rather than returning cleanly or via [`Self::gated`] / the compliance
    /// `blocked` gate. Deliberately shaped like an AI-review failure (`ai_error` set,
    /// `gated`/`blocked` false) so it renders through the SAME "AI review failed" banner
    /// the UI already has for `ai_error` — a crash must never look like a silent, clean,
    /// zero-findings scan.
    pub fn crashed(repos: &[String], message: String) -> Self {
        Self {
            run_id: None,
            tree: None,
            repos: repos.to_vec(),
            stacks: Vec::new(),
            files_scanned: 0,
            test_file_count: 0,
            files_excluded: 0,
            excluded_noise_lines: None,
            excluded_mechanical_rules: Vec::new(),
            code_chars: 0,
            code_lines: 0,
            code_lines_by_language: Vec::new(),
            findings: Vec::new(),
            proposed_rules: Vec::new(),
            gated: false,
            blocked: false,
            ai_blocked_reason: None,
            ai_error: Some(message.clone()),
            actual_usage: None,
            deep: None,
            message: Some(message),
            coverage_notes: Vec::new(),
            provenance: ScanProvenance::default(),
            recommendations: std::collections::HashMap::new(),
            repos_not_inspected: Vec::new(),
            recommendations_by_repo: Vec::new(),
            conventions: Vec::new(),
            patterns_across_services: patterns_matrix::PatternsAcrossServices::default(),
            system_map: None,
            architecture_review: None,
            app_server: None,
            app_database: None,
            volume_by_repo: Vec::new(),
            failed_passes: Vec::new(),
            discarded: Vec::new(),
            ledger: crate::scan_ledger::ScanLedger::new(),
            ai_call_map: Default::default(),
        }
    }

    /// Fold a targeted rescan's picks into the stored report. A pick replaces the stored one for
    /// its (rule, repo) in [`Self::recommendations_by_repo`], the list the multi-repo workbook's
    /// "Rules applied" rows and the evidence gate read, and the by-rule view takes it as the
    /// rule's latest pick. A pick that names no repo updates the by-rule view only. Every other
    /// service's pick is left as it was.
    pub fn fold_rescan_recommendations(&mut self, picks: Vec<crate::ai_audit::RuleRecommendation>) {
        for pick in picks {
            if !pick.repo.is_empty() {
                self.recommendations_by_repo
                    .retain(|r| !(r.rule_id == pick.rule_id && r.repo == pick.repo));
                self.recommendations_by_repo.push(pick.clone());
            }
            self.recommendations.insert(pick.rule_id.clone(), pick);
        }
    }

    /// Give every finding its stable site key ([`Finding::site_key`]). Call it wherever a report
    /// becomes final and is handed out (the sealed export report, the report an audit job
    /// returns, the one stored as the last scan), so no consumer ever sees an unkeyed row.
    ///
    /// It is also where the review tree is made: every row is keyed, a possible-duplicate link
    /// follows its target to the target's final key, and the tree is rebuilt from the rows
    /// ([`Self::attach_tree`]). Safe to call again.
    pub fn assign_site_keys(&mut self) {
        let before: Vec<String> = self
            .findings
            .iter()
            .map(|f| {
                #[cfg(test)]
                crate::review_tree::work_count::tick(crate::review_tree::work_count::Site::Keying);
                f.site_key.clone()
            })
            .collect();
        crate::inspections::backfill_site_keys(&mut self.findings);
        // A10: the rows the engine threw out are addressable too (a later decision, the Engine
        // Check), so they carry a site key of their own.
        crate::inspections::backfill_site_keys(&mut self.discarded);
        let moved: std::collections::HashMap<String, String> = before
            .iter()
            .zip(&self.findings)
            .filter(|(old, f)| {
                #[cfg(test)]
                crate::review_tree::work_count::tick(crate::review_tree::work_count::Site::Keying);
                !old.is_empty() && **old != f.site_key
            })
            .map(|(old, f)| (old.clone(), f.site_key.clone()))
            .collect();
        if !moved.is_empty() {
            for f in &mut self.findings {
                #[cfg(test)]
                crate::review_tree::work_count::tick(crate::review_tree::work_count::Site::Keying);
                if let Some(link) = f.possible_duplicate_of.as_mut() {
                    if let Some(new_key) = moved.get(&link.key) {
                        link.key.clone_from(new_key);
                    }
                }
            }
        }
        self.attach_tree();
    }

    /// What a report stored by an older engine needs when it is loaded: the sites an older merge
    /// folded into another row are promoted to rows of their own
    /// ([`crate::review_tree::unfold_also_locations`]), then every row is keyed and the tree is
    /// built ([`Self::assign_site_keys`]). Idempotent; a report made by the current engine passes
    /// through unchanged.
    pub fn normalize_loaded(&mut self) {
        let rows_in = self.findings.len();
        let added = crate::review_tree::unfold_also_locations(&mut self.findings);
        if added > 0 {
            // The unfold is its own ledger stage, so rows in plus what it added equals rows out
            // and the report's row arithmetic still closes: rows exported + collapsed - unfolded
            // additions == rows detected.
            let mut acc = crate::scan_ledger::StageAccounting::default();
            acc.push_added("also_locations_unfolded", added);
            self.ledger.record_stage(
                crate::review_tree::UNFOLD_STAGE,
                rows_in,
                self.findings.len(),
                acc,
            );
        }
        self.assign_site_keys();
    }

    /// Fold a targeted rescan's rows into the stored report. `refreshed` lists, per repo whose
    /// audit returned Ok, the rule ids that were re-evaluated there; only the old rows (shipped
    /// and thrown out) of those `(rule, repo)` pairs are replaced. A repo whose rescan failed, or
    /// that the rule does not apply to, keeps every old row: nothing is lost to a failure, which
    /// the caller discloses.
    pub fn fold_rescan_rows(
        &mut self,
        refreshed: &[(String, Vec<String>)],
        rows: Vec<Finding>,
        discarded: Vec<Finding>,
    ) {
        let replaced = |f: &Finding| {
            refreshed.iter().any(|(repo, ids)| {
                *repo == f.repo && ids.iter().any(|id| id.eq_ignore_ascii_case(&f.rule_id))
            })
        };
        self.findings.retain(|f| !replaced(f));
        self.findings.extend(rows);
        self.discarded.retain(|f| !replaced(f));
        self.discarded.extend(discarded);
        self.ledger.set_discarded(&self.discarded);
        // The stored report is handed out as it is (the rescan route only sweeps secrets), so the
        // new rows are keyed and the tree is rebuilt now, not at the next seal.
        self.assign_site_keys();
    }

    /// A10: whether the rows the engine threw out and kept ([`Self::discarded`]) are the rows the
    /// ledger counted, by reason, and each carries its mark.
    pub fn discarded_reconciles(&self) -> bool {
        self.discarded
            .iter()
            .all(crate::engine_discard::is_discarded)
            && crate::engine_discard::tally(&self.discarded) == self.ledger.discarded().by_reason
    }

    /// Put the rows the reviewer restored back among the kept rows: each leaves
    /// [`Self::discarded`], loses its mark and carries
    /// [`crate::engine_discard::ENGINE_RESTORED_CAPTURE`]. The ledger's discarded tally is
    /// brought back in step, so the report still reconciles. Returns how many rows were put
    /// back. Rows that were never thrown out are untouched.
    pub fn reinstate_restored(&mut self, restored: &crate::engine_discard::RestoredKeys) -> usize {
        if restored.is_empty() || self.discarded.is_empty() {
            return 0;
        }
        let thrown = std::mem::take(&mut self.discarded);
        let (stay, back) = crate::engine_discard::reinstate(thrown, restored);
        self.discarded = stay;
        let count = back.len();
        for mut f in back {
            // It was never in the tree: it is placed again with the rows around it.
            f.group_path.clear();
            f.group_role = crate::review_tree::GroupRole::Primary;
            self.findings.push(f);
        }
        if count > 0 {
            self.ledger.set_discarded(&self.discarded);
        }
        count
    }

    /// Rebuild [`Self::tree`] from the rows: every row in exactly one sub-group, nodes above them.
    /// A node that is still there keeps what the previous tree knew about it. The rows' own
    /// `group_path` and `group_role` are rewritten to agree with the tree.
    pub fn attach_tree(&mut self) {
        let prev = self.tree.take();
        let run_id = self.run_id.clone().unwrap_or_default();
        self.tree = Some(crate::review_tree::build_tree(
            &mut self.findings,
            &mut self.discarded,
            prev.as_ref(),
            &crate::review_tree::ToolMap::builtin(),
            &run_id,
        ));
        if let Some(tree) = self.tree.as_ref() {
            self.ledger.record_fix_merge(tree.fix_merge_block());
            self.ledger
                .record_place_merge(tree.place_merge_block(&self.findings));
        }
    }

    /// Rebuild [`Self::patterns_across_services`] from the ledger and the findings. Called by
    /// [`Self::seal`] and wherever a report is stored for the cockpit, after the last change to
    /// either. The themes a model grouped the rows into are kept only while the rows they cite
    /// still exist.
    pub fn refresh_patterns_across_services(&mut self) {
        let themes = std::mem::take(&mut self.patterns_across_services.themes);
        let mut fresh = patterns_matrix::build(self);
        fresh.themes = patterns_matrix::keep_valid_themes(themes, &fresh);
        self.patterns_across_services = fresh;
    }

    /// THE sealing point (Pass-1 W1 — see
    /// the audit findings tracker, requirement C1: "every row the
    /// engine produces reaches the reader; nothing may be added to the report after the point
    /// where the row set is final"). Consumes `self` — the ONLY way to produce a
    /// [`SealedReport`]. Call this exactly once, as the LAST step of a scan pipeline, strictly
    /// AFTER every row-adding pass has already run against `self.findings`: the deterministic
    /// floor, the architectural engine, the semantic/AI tier and its cross-family/structural
    /// merges (all inside [`audit_repos`]), the results of the external tools and the dependency
    /// audit, which ran before all that ([`crate::tool_phase`]), and the evidence-of-violation gate
    /// (`crate::report_export::apply_evidence_gate`) — see each of those call sites in
    /// `lib.rs`'s `start_audit_job` and `camerata-cli`'s
    /// `run_inspect_with_key_presence` for the exact order.
    ///
    /// This is a type-level guarantee, not a convention: [`crate::report_export::
    /// build_report_json`], [`crate::xlsx_export::build_workbook`], and
    /// [`crate::xlsx_export::build_findings_export`] all take `&SealedReport`, never
    /// `&ScanReport`. [`SealedReport`] only implements `Deref` (read-only) — there is no way to
    /// obtain a `&mut Vec<Finding>` out of one, so a future change that tries to inject a
    /// finding into an exporter's input (the exact shape of the shipped defect: the evidence
    /// gate appended to a private clone INSIDE `build_report_json` while the xlsx/JSON siblings
    /// read the un-injected original) fails to compile instead of silently reintroducing the
    /// row-set divergence.
    pub fn seal(self) -> SealedReport {
        self.seal_with_restored(&crate::engine_discard::RestoredKeys::default())
    }

    /// [`Self::seal`] for a project whose reviewer has put thrown-out findings back
    /// ([`crate::decisions::DecisionState::EngineRestored`]): a row the reviewer restored is
    /// never thrown out again by the safety net below, and a restored row that an earlier step
    /// already moved to [`Self::discarded`] is put back first ([`Self::reinstate_restored`]).
    /// With nothing restored it is exactly [`Self::seal`].
    pub fn seal_with_restored(
        mut self,
        restored: &crate::engine_discard::RestoredKeys,
    ) -> SealedReport {
        // A reviewer's restore first: a row an earlier step moved aside comes back before the
        // safety net below looks at the rows.
        self.reinstate_restored(restored);
        // A10: the safety net behind the engine's own throw-out steps. A row that reached the seal
        // marked thrown out, or as a row that is not a finding (a carried row from an older run),
        // is moved aside, kept, and counted. Nothing is deleted.
        let thrown = crate::junk_finding::take_thrown_out(&mut self.findings, restored);
        if !thrown.is_empty() {
            self.ledger.record_discarded(&thrown);
            self.discarded.extend(thrown);
        }
        self.sweep_secrets_before_seal();
        // The ledger is complete here. An unrouted note says its rule was not checked, so a rule
        // the ledger shows as run in its repo loses the note: the app and the export then carry
        // the same notes.
        self.coverage_notes =
            crate::scan_tools::notes_the_ledger_backs(&self.coverage_notes, &self.ledger);
        self.refresh_patterns_across_services();
        // W21: audit every row's `path` HERE, because this is the one moment "every row" is
        // a complete and stable statement, and it is upstream of all three exporters — so
        // one audit covers the PDF, the workbook and the JSON rather than needing a check
        // per renderer. Recorded into the ledger so `camerata integrity-gate` can judge it
        // from a ledger read off disk, days later and elsewhere.
        let hygiene =
            crate::scan_ledger::PathHygiene::audit(self.findings.iter().map(|f| f.path.as_str()));
        self.ledger.record_path_hygiene(hygiene);
        // After the secret sweep, so a key is made from the text the report ships.
        self.assign_site_keys();
        // M4: real junk is marked (and so held) and wording judgments are flagged, on the rows
        // that ship. A mark is recomputed here, so a carried row never keeps a stale one.
        let content = crate::junk_finding::mark_rows(&mut self.findings);
        self.ledger.record_content_check(content);
        // #937: the Not reviewed rows about findings from another check are written again from
        // the rows that ship, after every engine stage that adds, merges or fits a row.
        self.restate_not_reviewed_rows(&|_| true);
        SealedReport(self)
    }
}

/// A [`ScanReport`] whose row set is FINAL. See [`ScanReport::seal`]'s doc comment for the full
/// rationale and the exact pipeline position this must be called from.
///
/// Deliberately `Deref`-only (never `DerefMut`, no public mutable accessor to the wrapped
/// value): every READ an exporter needs (`sealed.findings.iter()`, `sealed.provenance`, field
/// access, and passing `&sealed` anywhere a `&ScanReport` is expected via deref coercion) keeps
/// working unchanged, but nothing can mutate `.findings` through a `&SealedReport` — that
/// asymmetry IS the compile-time enforcement this type exists for.
#[derive(Debug, Clone, Serialize)]
pub struct SealedReport(ScanReport);

impl std::ops::Deref for SealedReport {
    type Target = ScanReport;
    fn deref(&self) -> &ScanReport {
        &self.0
    }
}

impl SealedReport {
    /// Borrow the wrapped report directly. Equivalent to `&*sealed` / relying on `Deref`
    /// coercion at a call site that takes `&ScanReport` — spelled out for the (rare) place that
    /// reads more clearly with an explicit method call.
    pub fn as_scan_report(&self) -> &ScanReport {
        &self.0
    }

    /// A COPY of this report with the reviewer's overlay applied by `change`, wrapped as sealed
    /// again WITHOUT re-sealing. The original is untouched. Only the overlay
    /// ([`crate::report_export::apply_overlay`]) calls this: the copy's row set is the sealed set
    /// plus the reviewer's own changes, which is the final set an export reads, and re-running the
    /// seal over it would throw a restored row out again.
    pub(crate) fn overlaid(&self, change: impl FnOnce(&mut ScanReport)) -> SealedReport {
        let mut copy = self.0.clone();
        change(&mut copy);
        SealedReport(copy)
    }

    /// A COPY of this report with the text a run saved before PR 1123 in today's words
    /// ([`crate::saved_words`]), wrapped as sealed again WITHOUT re-sealing: only engine-written
    /// sentences change, never a row, a count or a key. The package builder reads this copy, so
    /// every member of an export prints today's words.
    pub(crate) fn in_todays_words(&self) -> SealedReport {
        let mut copy = self.0.clone();
        crate::saved_words::put_report_in_todays_words(&mut copy);
        SealedReport(copy)
    }

    /// Unwrap back into an owned [`ScanReport`]. Only ever needed by code that must hand the
    /// report to something requiring ownership (e.g. storing it back into a cache keyed by
    /// project id) — never use this to regain a mutable findings vector and keep adding to it
    /// as though still unsealed within the same export call.
    pub fn into_inner(self) -> ScanReport {
        self.0
    }
}

/// One rule the architect selected for the Phase-2 audit, with its per-repo binding.
///
/// A SelectedRule with an EMPTY `repos` is PROJECT-LEVEL: it applies to every repo in the
/// scan. A SelectedRule with a NON-EMPTY `repos` applies ONLY to those repos. So the
/// effective LLM rule set for any one repo is `(project-level rules) ∪ (rules bound to that
/// repo)` — matching the onboarding decision that project-level rules scan across the board
/// while per-repo selections are additive on top. This is what makes a multi-repo scan run
/// each repo against ITS OWN chosen rules instead of every rule across the board.
#[derive(Debug, Clone)]
pub struct SelectedRule {
    /// The rule id.
    pub id: String,
    /// The chosen directive text the audit prompt is parameterized by.
    pub directive: String,
    /// Repos this rule is scoped to. EMPTY = project-level (applies to all repos).
    pub repos: Vec<String>,
}

impl SelectedRule {
    /// Does this selected rule apply to `repo`? Project-level rules (empty `repos`) apply to
    /// every repo; a repo-scoped rule applies only when `repo` is in its set.
    pub fn applies_to(&self, repo: &str) -> bool {
        self.repos.is_empty() || self.repos.iter().any(|r| r == repo)
    }
}

/// W16. The SCAN SET: every rule in `selected` the corpus says the scan can actually assess.
///
/// # What this removes, and why it is not a second prefix gate
///
/// A rule the corpus declares `inspectable = false` is **emitted, never scanned**. Its subject
/// is the AUTHORING PROCESS (how an agent decides, which model tier ran, what a commit message
/// says) or lives outside the repository entirely, so no amount of reading the file tree can
/// establish compliance. Before W16 every such rule armed on every unattended scan, reached
/// the semantic pass, returned nothing from the model — correctly; there is nothing to find —
/// and was then recorded `RuleLedgerEntry::verified_clean()`, because that predicate is
/// `ran && findings_emitted == 0 && !not_applicable` and nothing ever marked them otherwise.
/// 14 of the 23 agentic rules carry an external source URL, so they resolved GROUNDED
/// citations and sorted FIRST into the PDF's ten-slot "What's healthy" list. A paid client
/// deliverable could open with "`ORCH-MODEL-TIERING-1`: verified clean" — a claim about how we
/// run our agents, presented as a verified property of their codebase.
///
/// This NARROWS the W4 ruling recorded on [`semantic_rule_ids_for_repo`]; it does not reverse
/// it. W4 was right that the old `ORCH-`/`SPIRIT-`/`PROC-` LEXICAL gate over-excluded — every
/// one of those families is mixed, and `SPIRIT-FILE-SIZE-1`, `PROC-PR-CONCURRENCY-1`,
/// `PROC-HIDE-DEAD-END-1` and the four pipeline-config `ORCH-*` rules all stay scannable here.
/// The distinction is per-rule, declared in the rule's own TOML where its author can see it,
/// and this function reads that declaration rather than re-deriving it from an id.
///
/// # Why HERE, before arming, rather than filtering findings afterwards
///
/// `audit_repos` calls this on its very first line, so an emit-only rule is gone before:
///
/// - `scan_cache::rules_fingerprint` (it must not perturb the incremental cache key's meaning
///   beyond the one-time invalidation this change causes),
/// - `ScanProvenance::audited_rule_ids` — which is what the Coverage sheet's per-rule rows and
///   the G3 "we checked N rules" line are built from, and the pre-ledger fallback source for
///   "What's healthy",
/// - `repo_selected_ids`, so the deterministic architectural engine never arms for it either
///   (none of the excluded rules has a registered checker, but the exclusion must be total
///   rather than true-by-coincidence),
/// - [`semantic_rule_ids_for_repo`], so it never enters the model prompt, and
/// - every `ScanLedger::record_rule` call, all of which iterate one of the two sets above.
///
/// Suppressing its FINDINGS instead would leave the rule armed and recorded as having run with
/// zero findings — which is precisely the defect, re-spelled. A rule that armed and was then
/// silenced still pollutes the ledger's accounting.
///
/// # Degradation
///
/// `corpus == None` (a test fixture, or a checkout with no corpus) returns `selected`
/// unchanged — today's behavior. So does a rule the corpus does not know, and a rule that does
/// not declare the field (`Rule::is_inspectable` resolves an undeclared rule to `true`; the
/// corpus-load gate `camerata_rules::rules_missing_inspectable` is what refuses those, at
/// build time). The fail-safe direction throughout is KEEP SCANNING: a missing declaration
/// must never silently delete coverage.
///
/// # Languages that are switched off (#1787)
///
/// A rule whose language the library was loaded without ([`camerata_rules::RuleSet::parking`])
/// leaves the scan set here too, for the same reason: nothing downstream may arm it, price it or
/// record it as having run. What was left out is on the ledger ([`crate::parked_rules`]).
pub fn inspectable_rules_for_scan(
    selected: &[SelectedRule],
    corpus: Option<&camerata_rules::RuleSet>,
) -> Vec<SelectedRule> {
    let Some(corpus) = corpus else {
        return selected.to_vec();
    };
    selected
        .iter()
        .filter(|r| {
            corpus
                .get_by_id(&r.id)
                .map(|rule| rule.is_inspectable() && corpus.parked_language(rule).is_none())
                .unwrap_or(true)
        })
        .cloned()
        .collect()
}

/// What decides whether the AI findings of a file that did not change may be kept: the
/// fingerprint of `scan_rules` (which rules, each with its content in `corpus`) and the question
/// the AI review answers. A prior manifest is reused only when both match
/// ([`crate::scan_cache::ScanManifest::is_reusable_baseline`]). The engine decides with it, and
/// **Rescan changes** uses it to say what the engine will do (#1635). `scan_rules` is the
/// selection after [`inspectable_rules_for_scan`].
pub(crate) fn reuse_keys(
    scan_rules: &[SelectedRule],
    corpus: Option<&camerata_rules::RuleSet>,
    model: Option<&str>,
    calibration_model: Option<&str>,
    efficiency: &crate::efficiency::EfficiencyConfig,
) -> (String, crate::scan_cache::AiScanKey) {
    let rules_fp = crate::scan_cache::rules_fingerprint_with_content(scan_rules.iter().map(|r| {
        (
            r.id.as_str(),
            r.repos.as_slice(),
            corpus
                .and_then(|c| c.get_by_id(&r.id))
                .map(camerata_rules::Rule::content_hash),
        )
    }));
    let ai_key = crate::scan_cache::AiScanKey::new(
        &crate::ai_audit::resolve_audit_model(model),
        calibration_model,
        scan_rules,
    )
    .with_terse_output(efficiency.terse_output)
    .with_applies_to_routing(efficiency.applies_to_routing);
    (rules_fp, ai_key)
}

/// [`semantic_rule_ids_for_repo`] for callers outside this crate (the W16 end-to-end test,
/// which drives the real arming → prompt → ledger → export chain link by link). Same function,
/// same no-filter contract; exported separately so the internal one keeps its `pub(crate)`
/// visibility and its call sites stay unchanged.
pub fn semantic_rule_ids_for_repo_public(
    selected: &[SelectedRule],
    spec: &str,
) -> Vec<(String, String)> {
    semantic_rule_ids_for_repo(selected, spec)
}

/// The SEMANTIC (LLM-audited) rule set `audit_repos` hands to `ai_audit::audit_repo` for one
/// repo: EVERY rule in `selected` that applies to `spec`. No other filter, of any kind.
///
/// W16 note: the rules this sees have ALREADY had the corpus's `inspectable = false` set
/// removed, by [`inspectable_rules_for_scan`] at the top of `audit_repos` — not here. This
/// function's "no filter of any kind" contract is intact and deliberate: the scan-vs-emit
/// decision belongs at the point the scan set is CHOSEN, not at the point the prompt is built,
/// so every downstream consumer (the ledger, provenance, the architectural engine) sees the
/// same set this one does.
///
/// # Why there are no exclusions left (Pass-1 W4)
///
/// Zach, 2026-10-09: *"Every single rule should be included in the AI semantic scan, even if
/// they're deterministic. It gets a second pair of eyes on the deterministic scans."* Three
/// separate exclusions have been removed from this function over two passes, each of which had
/// a plausible-sounding rationale and each of which silently produced rules that NOTHING
/// evaluated:
///
/// 1. **CI-tier enforcement** (removed earlier in W4) — "a `mechanical`/`architectural`
///    declaration means a deterministic gate already covers it" conflated "deterministically
///    checkable IN PRINCIPLE" with "actually checked on THIS repo". A rule like strict layering
///    needs a repo-specific layer map no generic detector ships with, so declaring it
///    `mechanical` bought it no detector AND no model read either.
/// 2. **An existing gate arm / registered architectural checker** (removed earlier in W4) —
///    same error one level down, and it is also the exact coverage the owner's "second pair of
///    eyes" instruction asks for: a detector answering one facet of a rule is not a reason to
///    stop looking at the others.
/// 3. **Governance/process id prefixes** `ORCH-`/`SPIRIT-`/`PROC-` (removed here, finding A8)
///    — this one was a blanket LEXICAL gate, and it is why `SPIRIT-FILE-SIZE-1` was doubly
///    disarmed: excluded from selection by `verification = "policy"` AND, had it ever been
///    selected, excluded from the only tier that could evaluate it by its id prefix. File size
///    is a plain observable fact about source files; so is "the PR template asks for a
///    concurrency story" (`PROC-PR-CONCURRENCY-1`, whose subject IS a file in the repo), and so
///    is a UI rendering an action the viewer cannot perform (`PROC-HIDE-DEAD-END-1`). Calling
///    all 32 of them "not code" because of three id prefixes was never true, and the cost of
///    being wrong was total: a prefix-excluded rule with no detector was checked by nothing at
///    all while the report called it clean.
///
/// A rule whose subject genuinely leaves no trace in the file set (e.g. a commit-message
/// convention) returns nothing from the model. That is the CORRECT outcome and it is cheap —
/// not a reason to pre-emptively ban a whole prefix. Token cost of removing exclusion 3,
/// measured against the real corpus for a TypeScript/React/Next/Supabase stack: the selected
/// rule list goes from 153 to 185 rules, ~19.7k → ~23.6k prompt tokens (+3.9k, +20% of the
/// rule-list section and far less of the whole prompt, which also carries file contents). No
/// batching is needed, and none was introduced — see the W4 report for the full arithmetic.
///
/// `is_code_auditable_rule` still exists and is still used, by `is_semantic_multi_option_rule`
/// — "should the model be asked to pick among this rule's directive WORDINGS" is a different
/// question from "should the model look at this rule at all", and the answer to the first can
/// legitimately stay no.
///
/// Kept as its own pure, independently-testable function (rather than inline in `audit_repos`'s
/// per-repo loop) specifically so the regression tests can assert each removed exclusion
/// directly.
pub(crate) fn semantic_rule_ids_for_repo(
    selected: &[SelectedRule],
    spec: &str,
) -> Vec<(String, String)> {
    selected
        .iter()
        .filter(|r| r.applies_to(spec))
        .map(|r| (r.id.clone(), r.directive.clone()))
        .collect()
}

/// Split one repo's fresh AI findings into what the ledger needs: how many findings each rule
/// FIRED (`NotAssessed` rows excluded, so an honesty row never counts as a detection) and which
/// rules were NOT ASSESSED, with the reason. A rule in the second map was armed but nothing was
/// judged against it.
pub(crate) fn split_fired_and_not_assessed(
    findings: &[Finding],
) -> (
    std::collections::HashMap<String, usize>,
    std::collections::HashMap<String, String>,
) {
    use camerata_api_types::audit::FindingKind;
    let mut fired: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let mut not_assessed: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();
    for f in findings {
        match &f.kind {
            Some(FindingKind::NotAssessed(n)) => {
                not_assessed.insert(f.rule_id.clone(), n.reason_detail.clone());
            }
            _ => *fired.entry(f.rule_id.clone()).or_insert(0) += 1,
        }
    }
    (fired, not_assessed)
}

/// Queue the honest disclosure for a rule that has a registered checker but got no credited
/// deterministic verdict for this repo: "the scan was incomplete" when the checker was withheld
/// for that reason, "config-gated" otherwise (the architecture config it needs is absent).
fn note_unanswered_checker_rule(
    ledger: &mut crate::scan_ledger::ScanLedger,
    repo: &str,
    rule_id: &str,
    scan_incomplete: bool,
) {
    if scan_incomplete && architectural::is_withheld_on_incomplete_scan(rule_id) {
        ledger.note_incomplete_scan_rule(repo, rule_id);
    } else {
        ledger.note_config_gated_rule(repo, rule_id);
    }
}

// ── Orchestration functions ───────────────────────────────────────────────────────
pub async fn suppression_registry(
    sources: &[(String, std::path::PathBuf)],
    scope: &scope::ScanScope,
) -> Vec<crate::suppression::SuppressionRecord> {
    use crate::suppression::{parse_inline_waivers, registry, Baseline, FindingRef};
    let mut out = Vec::new();
    for (spec, dir) in sources {
        let spec = spec.as_str();
        let dir = dir.clone();
        let repo_scope = scope.for_repo(spec);
        let Ok(Ok(extracted)) =
            tokio::task::spawn_blocking(move || read_local_repo_files(&dir, &repo_scope)).await
        else {
            continue;
        };
        let files = extracted.files;
        let mut inline = Vec::new();
        for (path, content) in &files {
            inline.extend(parse_inline_waivers(path, content));
        }
        let baseline = files
            .iter()
            .find(|(p, _)| p == ".camerata/baseline.json")
            .and_then(|(_, c)| serde_json::from_str::<Baseline>(c).ok())
            .unwrap_or_default();
        let findings: Vec<FindingRef> = audit_files(spec, &files)
            .into_iter()
            .map(|f| FindingRef {
                rule_id: f.rule_id,
                path: f.path,
                line: f.line,
                snippet: f.snippet,
            })
            .collect();
        // Tag each record with its repo so the registry view can show which repo it came from.
        let mut recs = registry(&inline, &baseline, &findings);
        for r in &mut recs {
            r.repo = spec.to_string();
        }
        out.extend(recs);
    }
    out
}
pub async fn scan_repos(
    sources: &[(String, std::path::PathBuf)],
    notes: Vec<String>,
    scope: &scope::ScanScope,
) -> ScanReport {
    let parking = crate::parked_rules::operator_parking();
    scan_repos_parked(sources, notes, scope, parking).await
}

/// [`scan_repos`] with the languages whose rules are off, which it does not propose.
pub async fn scan_repos_parked(
    sources: &[(String, std::path::PathBuf)],
    extra_notes: Vec<String>,
    scope: &scope::ScanScope,
    parking: crate::feature_flags::LanguageParking,
) -> ScanReport {
    let mut stacks = Vec::new();
    let mut files_total = 0usize;
    let mut files_excluded = 0usize;
    let mut code_chars = 0usize;
    let mut code_lines = 0usize;
    let mut lang_lines: std::collections::BTreeMap<String, usize> =
        std::collections::BTreeMap::new();
    let mut repos_ok = Vec::new();
    let mut notes = extra_notes;

    for (spec, dir) in sources {
        let spec = spec.trim();
        if spec.is_empty() {
            continue;
        }
        let dir = dir.clone();
        let repo_scope = scope.for_repo(spec);
        // The dependency files the walk named for AI detection only are opened in the same
        // blocking task, for stack detection and nothing else (#370).
        match tokio::task::spawn_blocking(move || {
            read_local_repo_files(&dir, &repo_scope).map(|extracted| {
                let ai_manifests = files::read_for_ai_detection(&dir, &extracted.ai_detection_only);
                (extracted, ai_manifests)
            })
        })
        .await
        {
            Ok(Ok((extracted, ai_manifests))) => {
                let ExtractedRepo {
                    files,
                    truncated,
                    excluded_noise,
                    ..
                } = extracted;
                files_total += files.len();
                files_excluded += excluded_noise;
                code_chars += files.iter().map(|(_, c)| c.len()).sum::<usize>();
                let (repo_lines, repo_lang_lines) = propose::count_source_lines(&files);
                code_lines += repo_lines;
                for (lang, n) in repo_lang_lines {
                    *lang_lines.entry(lang).or_insert(0) += n;
                }
                stacks.push(detect_stack_with_ai_manifests(spec, &files, &ai_manifests));
                repos_ok.push(spec.to_string());
                if truncated {
                    notes.push(format!(
                        "{spec}: more than {HARD_CAP_FILES} files; truncated at the safety limit"
                    ));
                }
            }
            Ok(Err(e)) => notes.push(format!("{spec}: scan failed ({e})")),
            Err(e) => notes.push(format!(
                "{spec}: scan task failed ({})",
                crate::crash_text::of_join(&e)
            )),
        }
    }

    let repo_domains: Vec<(String, Vec<String>)> = stacks
        .iter()
        .map(|s| (s.repo.clone(), domains_for_stack(s)))
        .collect();
    let mut report = build_report(repos_ok, stacks, files_total, Vec::new());
    report.code_chars = code_chars;
    report.code_lines = code_lines;
    report.code_lines_by_language = finalize_language_breakdown(lang_lines);
    report.files_excluded = files_excluded;
    report
        .ledger
        .record_parked_rules(crate::parked_rules::ParkedRules {
            languages: parking.groups(),
            not_run: Vec::new(),
        });
    report.proposed_rules = propose_corpus_rules_parked(&repo_domains, parking).await;
    if !notes.is_empty() {
        report.message = Some(notes.join(" · "));
    }
    report
}
/// Build the real `Llm` for an AI audit / rescan on the given transport, with the Anthropic key
/// read from `creds` RIGHT NOW (`credentials::anthropic_api_key`: the key saved in the app
/// first, the `ANTHROPIC_API_KEY` env var only as the fallback). Never cached: every audit
/// builds a fresh client, so a key saved or replaced in the app is used by the next one with no
/// restart. The one constructor both the audit and the rescan go through.
pub fn build_llm(
    creds: &dyn crate::credentials::CredentialStore,
    backend: crate::llm::Backend,
    ledger: Option<std::sync::Arc<crate::usage_ledger::UsageLedger>>,
) -> crate::llm::Llm {
    let api_key = crate::credentials::anthropic_api_key(creds);
    match ledger {
        Some(l) => crate::llm::Llm::for_backend_and_ledger(backend, api_key, l),
        None => crate::llm::Llm::for_backend(backend, api_key),
    }
}

/// The production entry point of the brownfield audit: builds the real `Llm` for the resolved
/// transport (with the cockpit's cumulative usage ledger attached when given) and runs
/// [`audit_repos_with_llm`].
///
/// `creds` is the credential store the Anthropic key is read from AT THE MOMENT the `Llm` is
/// built here ([`crate::credentials::anthropic_api_key`]: the key saved in the app first, the
/// `ANTHROPIC_API_KEY` env var only as the fallback), so a key saved or replaced in the app
/// takes effect on the next audit with no restart. The server passes its live store and the
/// CLI passes the real Keychain store.
#[allow(clippy::too_many_arguments)]
pub async fn audit_repos_controlled(
    creds: &dyn crate::credentials::CredentialStore,
    sources: &[(String, std::path::PathBuf)],
    selected: &[SelectedRule],
    extra_notes: Vec<String>,
    model: Option<&str>,
    calibration_model: Option<&str>,
    mode: crate::ai_audit::ScanMode,
    thorough: bool,
    feedback: Option<(&crate::transcript::TranscriptStore, &str)>,
    job: Option<(&crate::jobs::JobStore, &str)>,
    incremental_prior: Option<&crate::scan_cache::ScanManifest>,
    deep: bool,
    soc2_enabled: bool,
    run_ai_review: bool,
    run_deterministic: bool,
    ledger: Option<std::sync::Arc<crate::usage_ledger::UsageLedger>>,
    backend_resolution: crate::llm::BackendResolution,
    corpus: Option<&camerata_rules::RuleSet>,
    chosen_options: &std::collections::HashMap<String, String>,
    // How this run executes: efficiency switches and the spend cap (see
    // [`crate::cost_cap::RunControls`]).
    controls: crate::cost_cap::RunControls,
) -> (ScanReport, crate::scan_cache::ScanManifest) {
    // The transport this run's `Llm` is built with: EXACTLY the resolution's Cli/Api choice,
    // never re-derived from env. `Blocked` never reaches a model call (`run_ai_review` is forced
    // off for it inside); `Cli` is supplied defensively so the `Llm` still constructs.
    let llm_backend = match &backend_resolution {
        crate::llm::BackendResolution::Api => crate::llm::Backend::Api,
        crate::llm::BackendResolution::Cli => crate::llm::Backend::Cli,
        crate::llm::BackendResolution::Blocked { .. } => crate::llm::Backend::Cli,
    };
    // Every `claude -p` this run spawns persists its prompt (client source) in a Claude Code
    // session file; the sink remembers each session id so source deletion can remove exactly
    // those files. The Api backend never spawns `claude`, so it records nothing.
    // This entry point has no run folder and no project, so its sessions have no list on disk to
    // keep (#889): a caller that can reach the Claude Code backend through it must keep its own
    // list instead (`camerata repeatability` builds its model with a saved run's list, #907).
    let sessions = crate::llm::SessionSink::new();
    let llm = build_llm(creds, llm_backend, ledger).with_session_sink(sessions.clone());
    let (mut report, manifest) = audit_repos_with_llm_controlled(
        &llm,
        sources,
        selected,
        extra_notes,
        model,
        calibration_model,
        mode,
        thorough,
        feedback,
        job,
        incremental_prior,
        deep,
        soc2_enabled,
        run_ai_review,
        run_deterministic,
        backend_resolution,
        corpus,
        chosen_options,
        controls,
    )
    .await;
    report.provenance.model_sessions = sessions.snapshot();
    (report, manifest)
}

/// [`audit_repos_controlled`] with the default controls: every efficiency measure on unless the
/// environment ([`crate::efficiency::EFFICIENCY_ENV`]) says otherwise, and no spend cap.
#[allow(clippy::too_many_arguments)]
pub async fn audit_repos(
    creds: &dyn crate::credentials::CredentialStore,
    sources: &[(String, std::path::PathBuf)],
    selected: &[SelectedRule],
    extra_notes: Vec<String>,
    model: Option<&str>,
    calibration_model: Option<&str>,
    mode: crate::ai_audit::ScanMode,
    thorough: bool,
    feedback: Option<(&crate::transcript::TranscriptStore, &str)>,
    job: Option<(&crate::jobs::JobStore, &str)>,
    incremental_prior: Option<&crate::scan_cache::ScanManifest>,
    deep: bool,
    soc2_enabled: bool,
    run_ai_review: bool,
    run_deterministic: bool,
    ledger: Option<std::sync::Arc<crate::usage_ledger::UsageLedger>>,
    backend_resolution: crate::llm::BackendResolution,
    corpus: Option<&camerata_rules::RuleSet>,
    chosen_options: &std::collections::HashMap<String, String>,
) -> (ScanReport, crate::scan_cache::ScanManifest) {
    audit_repos_controlled(
        creds,
        sources,
        selected,
        extra_notes,
        model,
        calibration_model,
        mode,
        thorough,
        feedback,
        job,
        incremental_prior,
        deep,
        soc2_enabled,
        run_ai_review,
        run_deterministic,
        ledger,
        backend_resolution,
        corpus,
        chosen_options,
        crate::cost_cap::RunControls::from_env(),
    )
    .await
}

/// [`audit_repos_with_llm_controlled`] with the default controls (see [`audit_repos`]).
#[allow(clippy::too_many_arguments)]
pub async fn audit_repos_with_llm(
    llm: &dyn crate::llm::LlmPort,
    sources: &[(String, std::path::PathBuf)],
    selected: &[SelectedRule],
    extra_notes: Vec<String>,
    model: Option<&str>,
    calibration_model: Option<&str>,
    mode: crate::ai_audit::ScanMode,
    thorough: bool,
    feedback: Option<(&crate::transcript::TranscriptStore, &str)>,
    job: Option<(&crate::jobs::JobStore, &str)>,
    incremental_prior: Option<&crate::scan_cache::ScanManifest>,
    deep: bool,
    soc2_enabled: bool,
    run_ai_review: bool,
    run_deterministic: bool,
    backend_resolution: crate::llm::BackendResolution,
    corpus: Option<&camerata_rules::RuleSet>,
    chosen_options: &std::collections::HashMap<String, String>,
) -> (ScanReport, crate::scan_cache::ScanManifest) {
    audit_repos_with_llm_controlled(
        llm,
        sources,
        selected,
        extra_notes,
        model,
        calibration_model,
        mode,
        thorough,
        feedback,
        job,
        incremental_prior,
        deep,
        soc2_enabled,
        run_ai_review,
        run_deterministic,
        backend_resolution,
        corpus,
        chosen_options,
        crate::cost_cap::RunControls::from_env(),
    )
    .await
}

/// The brownfield audit over an injected model. [`audit_repos`] is this with the real `Llm`; a
/// test passes a scripted [`crate::llm::LlmPort`] so the WHOLE pipeline (floor, architectural
/// checkers, the clone advisory seam, the semantic pass, calibration) runs with no network and
/// no spend. Everything about the audit is documented on the parameters below and in the body.
#[allow(clippy::too_many_arguments)]
pub async fn audit_repos_with_llm_controlled(
    llm: &dyn crate::llm::LlmPort,
    sources: &[(String, std::path::PathBuf)],
    selected: &[SelectedRule],
    extra_notes: Vec<String>,
    model: Option<&str>,
    calibration_model: Option<&str>,
    mode: crate::ai_audit::ScanMode,
    thorough: bool,
    feedback: Option<(&crate::transcript::TranscriptStore, &str)>,
    job: Option<(&crate::jobs::JobStore, &str)>,
    // The project's prior scan manifest, when incremental scanning is on. `None` = a full scan
    // (no cache, or the user forced it). Returned alongside the report is the FRESH manifest to
    // persist, so the next scan can go incremental.
    incremental_prior: Option<&crate::scan_cache::ScanManifest>,
    // OPT-IN deep compliance & security tier (#55). When true, AFTER the standard audit the
    // three deep lenses (SOC-2 gap analysis, deep security audit, threat model) run over each
    // repo on the same model; their output is attached to the report's `deep` field. ADVISORY
    // + model-inferred (#62). When false the behavior is unchanged — the most expensive tier
    // never runs by default.
    deep: bool,
    // Feature flag: whether the SOC-2 gap-analysis lens in the deep tier is enabled. When
    // false, ONLY the soc2 lens is skipped inside `run_deep_tier`; the other two lenses still
    // run. Pass `true` to restore full three-lens behaviour (the old default).
    soc2_enabled: bool,
    // Scan-type selector (Part C). `run_ai_review` gates the LLM architectural passes (the
    // semantic per-repo audit AND the deep tier) — false skips ALL model calls / tokens.
    // `run_deterministic` gates the always-on security floor (`audit_files`). Both default
    // true (today's behaviour) at the request layer; if BOTH arrive false the caller forces
    // them back to true (never a no-op scan). The external tools are gated by the caller
    // (`crate::tool_phase`) on the same `run_deterministic` flag.
    run_ai_review: bool,
    run_deterministic: bool,
    // The compliance-safety backend gate (see
    // `docs/design/2026-09-22_per-project-backend.md`). The caller resolves this from the
    // project's `backend` setting + key presence via `crate::llm::resolve_backend` BEFORE
    // calling in, so this function never has to reach for settings/credentials itself — it
    // only has to ACT on the resolution (both to decide whether the AI review runs at all,
    // and to pick the transport the `Llm` below is built with).
    backend_resolution: crate::llm::BackendResolution,
    // The loaded rule corpus, when available — joined against each repo's `semantic` rule ids
    // to build the multi-option [`crate::ai_audit::RuleAlternatives`] set for the audit-
    // integrated alternative-recommendation feature (see `build_rule_alternatives`). `None`
    // degrades to today's behavior (no recommendations — every rule keeps its pre-resolved
    // directive), exactly like every other corpus-optional join in this module.
    corpus: Option<&camerata_rules::RuleSet>,
    // Each rule's PROJECT-level chosen option (uppercased rule id -> option id), read from
    // `RuleSelection.chosen_option` by the caller. Used as the "currently selected" marker in
    // the recommendation prompt and as the fallback when the model's answer can't be trusted.
    chosen_options: &std::collections::HashMap<String, String>,
    // How this run executes: efficiency switches and the spend cap.
    mut controls: crate::cost_cap::RunControls,
) -> (ScanReport, crate::scan_cache::ScanManifest) {
    // The live preview streams findings into the job as passes complete, BEFORE the final dedup,
    // calibration and bounds. Hand the job the corpus up front so every streamed batch (the
    // floor, the architectural checkers, carried-forward findings, each AI pass, dep-audit) is
    // bounded by the same chain the report will be, and the preview never shows a severity the
    // scan cannot end with. See `JobStore::add_findings`.
    if let Some((jstore, jid)) = job {
        jstore.set_preview_corpus(jid, corpus);
    }
    // THE GATE: resolved before anything else — no file read, no deterministic tool, no
    // model call, UNLESS a local (non-AI) pass was actually requested. A `Blocked` project
    // must never make an AI/model call — that part of the gate is absolute — but it must
    // NOT ALSO kill the free, token-free deterministic security floor: that used to be a
    // second, unintended bug riding along with the (correct) AI block. So:
    //
    //   * `run_ai_review` is forced off below whenever the gate is `Blocked` — no model
    //     call happens for this run, full stop.
    //   * When NOTHING local was requested either (`run_deterministic == false`, which also
    //     covers the "AI-only" request shape `run_ai_review && !run_deterministic`), there
    //     is truly nothing this call can do, so it aborts immediately exactly as before —
    //     reusing `ScanReport::gated`'s zero-stats shape, with the EXPLICIT `blocked` flag
    //     (not `gated`, which means the GitHub-connect gate) so the UI renders the compliance
    //     block unambiguously rather than inferring it from the report's shape. The prior
    //     manifest (if any) is preserved rather than wiped, so a later, unblocked scan can
    //     still go incremental.
    //   * Otherwise (`run_deterministic == true`) the rest of this function runs as normal —
    //     floor, architectural checkers, preview linters, dep-audit — with `run_ai_review`
    //     forced false, and the block reason stashed into `ai_blocked_reason` on the final
    //     report so a no-key scan is a real (partial) result, never a silent empty table.
    //
    // #1159: the block is recorded only for an AI review that was ASKED FOR. A deterministic only
    // run on a project with no key asked for no review, so nothing was blocked and nothing failed:
    // it plans no AI part, carries no block reason and ends complete. A run that did ask for the
    // review still records the block and fails closed (a failed "AI review (all passes)" part).
    let ai_review_requested = run_ai_review;
    let mut run_ai_review = run_ai_review;
    let mut ai_blocked_reason: Option<String> = None;
    if let crate::llm::BackendResolution::Blocked { message } = &backend_resolution {
        if !run_deterministic {
            let repos: Vec<String> = sources.iter().map(|(spec, _)| spec.clone()).collect();
            let mut report = ScanReport::gated(&repos);
            report.gated = false;
            report.blocked = true;
            report.message = Some(message.clone());
            report.ai_blocked_reason = Some(message.clone());
            return (report, incremental_prior.cloned().unwrap_or_default());
        }
        if ai_review_requested {
            ai_blocked_reason = Some(message.clone());
        }
        run_ai_review = false;
    }
    // W16: THE SCAN SET. Every rule the corpus declares `inspectable = false` is dropped
    // HERE, before anything in this function has looked at it — before the rule fingerprint,
    // before `audited_rule_ids`, before `repo_selected_ids`, before the semantic prompt,
    // before any `record_rule` call. See `inspectable_rules_for_scan`'s doc comment for why
    // this is the right seam and why the exclusion must happen before arming rather than by
    // filtering findings afterwards. The EMIT path (`crate::arm`) is a separate flow over the
    // project's selected rules and is deliberately untouched: an emit-only rule is still
    // installed into the client's AGENTS.md/CONVENTIONS.md as a directive.
    let parked_rules = crate::parked_rules::ParkedRules::of_run(selected, corpus);
    let scan_rules = inspectable_rules_for_scan(selected, corpus);
    let selected: &[SelectedRule] = &scan_rules;
    // SPEND LIMIT, enforceability: with a limit set, every model this run will call must have a
    // list price, or its calls would add nothing to the spend the limit counts. Refused here,
    // before any file is read or any model is called.
    if run_ai_review {
        let ids: Vec<&str> = selected.iter().map(|r| r.id.as_str()).collect();
        let models = crate::cost_cap::models_the_run_will_use(
            model,
            calibration_model,
            deep,
            &ids,
            &controls,
        );
        if let Some(why) = controls.refuse_if_cap_unenforceable(&models) {
            let repos: Vec<String> = sources.iter().map(|(spec, _)| spec.clone()).collect();
            let mut report = ScanReport::gated(&repos);
            report.gated = false;
            report.blocked = true;
            report.message = Some(why.clone());
            report.ai_blocked_reason = Some(why);
            return (report, incremental_prior.cloned().unwrap_or_default());
        }
    }
    // Provenance (P1): stamp the start time now, before any I/O, so `finished_at -
    // started_at` reflects the whole run including the git-ref capture below.
    // Read through the run clock (#780), so a test can fix it.
    let started_at = crate::run_clock::now().to_rfc3339();
    // Fingerprint the rule selection so a change to it invalidates the incremental cache
    // (carried findings must always reflect the CURRENT rules). A prior manifest is only usable
    // if its rule fingerprint matches. Also stamped onto the report's provenance below (P1) so
    // the report states exactly which rule SET produced these findings.
    // Each rule's corpus content hash is part of it (when the corpus is loaded), so a corpus
    // edit to a rule (its scope, its options) forces a full rescan rather than reusing findings
    // produced under the old rule. ([`reuse_keys`], below, computes it.)
    // The set ACTUALLY audited this run (NOT `proposed_rules`, which is only the starter-set
    // proposal) — powers the "what's healthy" (audited rules with zero findings) derivation.
    let audited_rule_ids: Vec<String> = selected.iter().map(|r| r.id.clone()).collect();
    // A prior manifest is only a usable AI baseline when it ALSO records that the AI actually
    // ran and completed on the scan that produced it (`ai_covered`). A manifest from an AI-off,
    // blocked, or AI-errored run carries an empty/stale-shaped `findings` set that must never be
    // mistaken for "the AI looked and found nothing" — so it is filtered out here exactly like a
    // rule-set mismatch is, and every file is treated as changed (a full AI audit) below.
    //
    // It must ALSO have answered the same question: the key covers the resolved audit model, the
    // calibration model, the prompt-schema version and every selected rule's directive text. A
    // changed model, prompt or directive re-scans instead of reusing the stale answer.
    let (rules_fp, ai_key) = reuse_keys(
        selected,
        corpus,
        model,
        calibration_model,
        &controls.efficiency,
    );
    // Rank 5 `result_cache`: OFF forces a full AI re-scan (the same as `--full`), whatever the
    // prior manifest holds.
    let effective_prior = incremental_prior
        .filter(|_| controls.efficiency.result_cache)
        .filter(|m| m.is_reusable_baseline(&rules_fp, &ai_key));
    let mut manifest_builder = crate::scan_cache::ManifestBuilder::new()
        .with_rules_fingerprint(rules_fp.clone())
        .with_ai_key(ai_key.clone());
    let mut all_findings = Vec::new();
    // The review tree's sub-groups, formed repo by repo as the rows are grouped; the tree is
    // assembled from them and the rows once the report is built.
    let mut sub_allocator = crate::review_tree::SubgroupAllocator::new();
    let mut tree_sub_nodes: Vec<crate::review_tree::TreeNode> = Vec::new();
    let mut stacks = Vec::new();
    let mut files_total = 0usize;
    let mut test_files_total = 0usize;
    // P6 (2026-09-29): real code-volume figures for the cover — this function (the full audit
    // path that actually produces the report the PDF export reads) used to discard
    // `excluded_noise` and never accumulate `code_chars`/`code_lines` at all, so the exported
    // cover's "Code volume" row always rendered a hardcoded-looking "0 characters" no matter
    // how large the repo was. `scan_repos` (the lighter phase-1 preview) already did this
    // correctly; this mirrors that logic over the SAME `files` this loop already reads.
    let mut files_excluded_total = 0usize;
    // 22c: the non-blank lines in those excluded files, for the manifest's quote basis.
    let mut excluded_noise_lines_total = 0usize;
    let mut any_repo_read = false;
    let mut engine_artifacts_total = 0usize;
    // H4: every auditable file the walk did not read (over the size cap or past the file cap),
    // by path, for the Coverage section.
    // Bounded: the first paths per reason are named, the rest counted (`SkippedFileList`).
    let mut skipped_files_total = crate::scan_ledger::SkippedFileList::default();
    // Per repo whose floor ran: (files searched for secrets only, over the secret search ceiling,
    // over the size limit but not text). Recorded into the ledger beside the skipped files.
    // The fourth figure is the files the run's secret search budget left unsearched.
    let mut secret_search_totals: Vec<(usize, usize, usize, usize)> = Vec::new();
    // Bytes of over-limit files the secret search has opened so far in this run, all repos.
    let mut secret_search_bytes_used: u64 = 0;
    // The same for the files the inspection prunes (build output, vendored code, lockfiles),
    // which have their own budget and their own per-repo totals.
    let mut secret_only_bytes_used: u64 = 0;
    let mut secret_only_totals: Vec<crate::scan_ledger::SecretOnlyTotals> = Vec::new();
    let mut code_chars_total = 0usize;
    let mut code_lines_total = 0usize;
    let mut lang_lines_total: std::collections::BTreeMap<String, usize> =
        std::collections::BTreeMap::new();
    let mut volume_by_repo: Vec<RepoVolume> = Vec::new();
    // #1132: the AI call map of each repo read, saved on the report.
    let mut ai_repo_maps: Vec<RepoAiMap> = Vec::new();
    let mut repos_ok = Vec::new();
    let mut notes = extra_notes;
    // Per-rule alternative recommendations, accumulated across every repo this scan touches
    // (see `ScanReport::recommendations`'s doc comment for the last-repo-wins simplification
    // when a project-level rule is scanned in more than one repo).
    // Kept per (rule, repo): each repo is assessed on its own, so the convention found in one
    // repo is never overwritten by, or stated for, another.
    let mut recommendations: std::collections::BTreeMap<
        (String, String),
        crate::ai_audit::RuleRecommendation,
    > = std::collections::BTreeMap::new();
    // Repos the scan could not read: see `ScanReport::repos_not_inspected`.
    let mut repos_not_inspected: Vec<(String, String)> = Vec::new();
    // The convention records of every repo the agent finder judged.
    let mut all_conventions: Vec<camerata_api_types::audit::RuleConvention> = Vec::new();
    // Before the first repository is reviewed, because its agents are asked for the lists. An app
    // without a server, or without any call, has nothing to compare and pays for no list.
    let mut nothing_to_compare = false;
    if run_ai_review && controls.compares_app_and_server() {
        let signs = crate::app_server::Signs::of_sources(sources, &controls.scope).await;
        if !signs.both() {
            nothing_to_compare = true;
            controls.compare_app_and_server = false;
            let why = format!("{}.", crate::app_server::NOTHING_TO_COMPARE);
            controls.operator_lines.add("App and server", vec![why]);
        }
    }
    let mut app_server = (run_ai_review && controls.compares_app_and_server())
        .then(camerata_api_types::app_server::AppServer::default);
    // The code of every repository whose calls are compared: the reviewer reads it again there.
    let mut app_server_code: Vec<crate::two_ends::in_scan::Inspected> = Vec::new();
    // The same for the app and its database: code reads both sides, so only the check of what
    // differs needs a review.
    let mut app_database = (controls.compare_app_and_database)
        .then(camerata_api_types::app_database::AppDatabase::default);
    let mut app_database_code: Vec<crate::two_ends::in_scan::Inspected> = Vec::new();
    // The repositories whose messages are compared, once all are read (#1808).
    let mut message_code: Vec<(String, crate::more_ends::Repo)> = Vec::new();
    let more_ends = controls.more_ends;
    // The code the open questions are traced through, once every repository is reviewed.
    let mut trace_code: Vec<(String, crate::more_ends::Repo)> = Vec::new();
    let traces_open_questions = controls.traces_open_questions();
    // How many repos had a whole-repo AI failure, beyond the first.
    let mut ai_error_repos = 0usize;
    // W6: any pass that failed/timed out for a repo, across the whole scan — see
    // `ScanReport::failed_passes`'s doc comment. Never omitted from the export.
    let mut all_failed_passes: Vec<crate::ai_audit::FailedPass> = Vec::new();
    // A10: the rows the engine threw out. Kept, marked with the reason, and apart from the rows
    // that ship: they become `ScanReport::discarded`.
    let mut all_discarded: Vec<Finding> = Vec::new();
    // W1: the pipeline-integrity ledger for this scan — see `crate::scan_ledger`'s module
    // doc. Named `pipeline_ledger` (not `ledger`) to avoid colliding with this function's own
    // `ledger: Option<Arc<UsageLedger>>` parameter above, which is a completely different
    // thing (cumulative token-usage accounting, not pipeline row/rule integrity).
    let mut pipeline_ledger = crate::scan_ledger::ScanLedger::new();
    // #924: the keyed digests of every key value the secret search finds, from every file this
    // run reads or searches, in every mode; every export is checked against them.
    let mut key_values = crate::key_values::RunKeyValues::start();
    // What the AI-only value search has opened, by its two byte budgets ([`key_values::
    // record_unread_files`]).
    let mut key_values_unread_used = (0u64, 0u64);
    // Which repos each selected rule is bound to, so the patterns matrix can tell a rule that is
    // not bound to a repo (not applicable there) from one that should have run and did not.
    for rule in selected {
        pipeline_ledger.note_rule_scope(&rule.id, &rule.repos);
    }
    // Provenance (P1): the git identity of every source dir this run touched (sha/branch/
    // dirty), captured unconditionally per source — even a repo whose file-read later fails
    // still gets its ref recorded, since the dir is what was attempted. A dirty tree never
    // blocks the scan; it is only disclosed here.
    let mut audited_refs: Vec<AuditedRef> = Vec::new();
    // Git reads of a repository that is there but could not be read (#587): (repo, what failed
    // and why), each a coverage note on the report, never a silent gap.
    let mut git_read_notes: Vec<(String, String)> = Vec::new();
    // #1639: the coverage lines for a setting whose default could not be determined.
    let mut version_default_notes: Vec<CoverageNote> = Vec::new();
    // When the deep tier is on, the WHOLE file set per repo is captured here (the deep lenses
    // read the full repo, not just the incrementally-changed files) and run after the standard
    // audit completes. Empty / unused when `deep` is false.
    let mut deep_inputs: Vec<(String, Vec<(String, String)>)> = Vec::new();
    // The FIRST fatal AI-review error across every repo this run touched (a bad model id,
    // an API/CLI transport error, an auth failure, …) — i.e. `audit_repo` returning `Err`
    // because every one of its passes failed. Surfaced on the final report as `ai_error` so
    // the operator sees the real error text instead of a silent empty findings table. Only
    // the FIRST is kept (matching `ai_blocked_reason`'s single-reason shape); it is still
    // also folded into `notes` below so it is not lost from the human-readable message either.
    let mut first_ai_error: Option<String> = None;
    // H11: what the incremental run re-audited and carried forward, summed over every repo, for
    // the one `IncrementalCarry` record the exporters read.
    let mut incremental_carry = crate::scan_cache::CarryTally::default();
    // #1839: what the earlier inspection found between an app and its server, for a rescan to ask.
    let mut earlier_differences: Vec<crate::app_server::earlier::Earlier> = Vec::new();
    // How many of them the report still asks about.
    let mut earlier_questions = 0;
    // Producer and carried-from marks held aside while the merge stages run (see
    // [`BookkeepingCaptures`]), restored once the whole scan's rows are final.
    let mut bookkeeping = BookkeepingCaptures::default();
    // Aggregates REAL usage across every repo's audit (passes + calibration) for the
    // actual-vs-estimated readout.
    // The model the fix stage calls (rank 10): resolved once, from the same controls the
    // spend-limit check above listed it from, to the same id (never left for the transport's
    // process default to fill in; see `ai_audit::stage_model`).
    let fix_model: Option<String> = Some(crate::ai_audit::resolve_audit_model(
        controls.fix_model_for(model, calibration_model),
    ));
    let meter = std::sync::Arc::new(crate::ai_audit::UsageMeter::with_controls(controls.clone()));
    // The cost checkpoint reaches the job state the UI polls.
    // Every call the meter records also counts as activity on the job, so the stall warning
    // reads the run's real progress, the agent finder's included (#195), and the calls that skip
    // the shared model client reach the app's usage meter (#197).
    if let Some((jobs, id)) = job {
        meter.follow_job(jobs, id);
    }
    // Wave C: the clone-candidate judge's verdict cache. Seeded from the prior manifest even when
    // that manifest is not usable as an AI baseline (verdicts are keyed by the content of the
    // question, so a changed rule set or an AI-off prior scan does not invalidate them); a
    // forced full scan passes no prior manifest and so re-asks. Carried into the fresh manifest.
    let mut clone_verdicts = incremental_prior
        .map(|m| m.clone_verdicts.clone())
        .unwrap_or_default();
    // The model the clone judge actually ran on, when it made at least one call this scan.
    let mut clone_judge_model_used: Option<String> = None;

    // A re-run must start from a clean transcript: drop the prior audit's per-agent
    // prompts/output so the Agent-activity drawer shows THIS run, not the last one.
    if let Some((store, key)) = feedback {
        store.clear(key);
    }

    // EVERY selected, code-auditable rule reaches the model (W4 / root-cause fix).
    //
    // The pipeline used to ROUTE BY ENGINE: a rule with a deterministic gate arm, a
    // registered architectural checker, or a declared CI-tier (`mechanical`/
    // `architectural`) `enforcement` was withheld from the LLM prompt entirely, on the
    // theory that "mechanical" meant a deterministic CI gate already covered it so a
    // model pass would be redundant at best. That theory conflated two different things:
    // "deterministically checkable IN PRINCIPLE, once someone builds a repo-specific CI
    // gate" is not the same as "actually checked, on THIS unseen repo, right now". A
    // strict-layering rule depends on a repo-specific layer map no generic detector ships
    // with the product — on a repo Camerata has never seen, no gate exists for it yet.
    // The old filter withheld such rules from the model AND they had no shipped
    // detector, so they were checked by NOTHING while the report called them clean. On a
    // benchmark run this silently lost a large share of the planted architectural
    // defects. See `crate::mechanical_gate` and `crate::scan_ledger` for the build-time
    // and scan-time halves of the fix.
    //
    // The fix is additive, not a reshuffle: the deterministic engines below (the content
    // floor, the native architectural checkers, the gateway rule registry, the scan-time
    // linter preview) are UNCHANGED — they still run exactly the rules they always did.
    // The model is now ALSO handed the full selected ruleset, including rules that
    // already have a deterministic detector, as a deliberate second pair of eyes; a
    // model finding that duplicates a deterministic one at the same site collapses back
    // into a single row (`crate::review_tree::group_semantic`), never doubling a row.
    //
    // NO exclusion remains here.
    //
    // **Correction, 2026-10-20.** This said "ONE exclusion remains ... GOVERNANCE / PROCESS /
    // ORCHESTRATION rules are dropped from the CODE audit ... only the AI code-audit prompt
    // is filtered (`is_code_auditable_rule`)". That is no longer true and had not been for
    // some time. `semantic_rule_ids_for_repo`'s own contract is "EVERY rule in `selected`
    // that applies to `spec`. No other filter, of any kind", and `is_code_auditable_rule`'s
    // only live consumer is now `is_semantic_multi_option_rule` — it gates the ALTERNATIVES
    // pass, not the code audit. `mechanical_gate.rs:330` already recorded that the old filter
    // "NO LONGER EXISTS"; these two comments were simply never updated to match.
    //
    // The evidence was sitting in plain sight the whole time: `is_code_auditable_rule` is
    // imported at the top of this file and never called in it, which the compiler has been
    // reporting as an unused import. That warning is now resolved by deleting the import.
    //
    // The consequence of believing the stale version is real: `ORCH-*`/`PROC-*` rules with
    // `inspectable = true` DO reach the model's conformance prompt today, so an auditor
    // reasoning from these comments would wrongly conclude a whole family is out of scope.
    //
    // Scope by REPO: which rules reach a given repo's LLM audit is decided PER REPO
    // inside the loop, from each `SelectedRule`'s binding — so a multi-repo scan runs
    // each repo against its own chosen rules ∪ the project-level set, never the whole
    // selection across the board.

    // The tool progress shown for the job is keyed by repo and tool when there is more than one
    // repo, so each repo's floor and architectural results are rows of their own.
    let multi_repo = sources.len() > 1;
    for (spec, dir) in sources {
        let spec = spec.trim();
        if spec.is_empty() {
            continue;
        }
        // Provenance (P1): capture THIS source dir's git identity before anything else —
        // unconditional, so even a repo whose subsequent file-read fails still gets its ref
        // recorded (the dir is what was attempted).
        let (stamp, stamp_problems) = capture_audited_ref(spec, dir).await;
        audited_refs.push(stamp);
        git_read_notes.extend(
            stamp_problems
                .into_iter()
                .map(|why| (spec.to_string(), why)),
        );
        // The rule ids actually SELECTED for this repo (bound to it, or project-level) —
        // reused both by the semantic (LLM) filter below and by the architectural-engine
        // call further down, so the two engines agree on "what applies to this repo".
        let repo_selected_ids: std::collections::HashSet<&str> = selected
            .iter()
            .filter(|r| r.applies_to(spec))
            .map(|r| r.id.as_str())
            .collect();
        // P4: a separately-named clone, taken BEFORE the `dir` shadow below moves its own
        // clone into `spawn_blocking`, so the repo's local checkout root is still reachable
        // later in this iteration for `attach_secret_history_capture`'s git plumbing.
        let repo_root_for_history = dir.clone();
        // Clone `dir` for spawn_blocking (which moves it); the outer `dir` ref
        // comes from the loop binding and is the PathBuf we're iterating.
        let dir = dir.clone();
        // The project's exclusion list, bound to this repo: the walk never reads a file on it.
        let repo_scope = controls.scope.for_repo(spec);
        let compares_app_and_server = app_server.is_some();
        // The excluded-noise line count (22c) is read in the same blocking task, through the
        // function `camerata count` uses (`count::excluded_noise_lines`).
        match tokio::task::spawn_blocking(move || {
            read_local_repo_files(&dir, &repo_scope).map(|extracted| {
                let noise_lines =
                    count::excluded_noise_lines(&dir, &extracted.excluded_noise_paths);
                // Opened for stack detection only (#370): never read, billed or counted.
                let ai_manifests = files::read_for_ai_detection(&dir, &extracted.ai_detection_only);
                // #1776: the files no agent will list, each a gap in the server's addresses.
                let not_listed = if compares_app_and_server {
                    crate::app_server::NotListed::of_walk(&dir, &extracted)
                } else {
                    Default::default()
                };
                let names = left_out_names::LeftOutNames::of(&extracted);
                // #1808: what the other comparisons of two ends see.
                let ends = (!more_ends.is_off() || traces_open_questions)
                    .then(|| crate::more_ends::Repo::read(&dir, &extracted));
                (
                    extracted,
                    noise_lines,
                    ai_manifests,
                    not_listed,
                    names,
                    ends,
                )
            })
        })
        .await
        .unwrap_or_else(|e| {
            Err(anyhow::anyhow!(
                "scan task failed: {}",
                crate::crash_text::of_join(&e)
            ))
        }) {
            Ok((
                ExtractedRepo {
                    files,
                    reference_files,
                    truncated,
                    reference_truncated,
                    skipped_oversize,
                    secret_searchable,
                    skipped_beyond_cap,
                    skipped_unreadable,
                    skipped_long_line,
                    long_line_contents,
                    skipped_too_deep,
                    too_deep_contents,
                    too_deep_on_disk,
                    skipped_sizes,
                    matched_patterns,
                    file_cap,
                    excluded_noise,
                    excluded_noise_paths: _,
                    // Named for the finder in `names_left_out`.
                    lockfiles: _,
                    excluded_by_agreement,
                    // The key-value check's too: Coverage lists them with the files.
                    excluded_submodules: _,
                    generated,
                    not_inspected,
                    ai_detection_only: _,
                    symlinks,
                    submodules,
                    names_not_text,
                    // Named in Coverage by type (#855); the operator tally is unchanged.
                    unclassified_types,
                    unrecognized,
                    secret_only,
                    secret_only_unnamed,
                    // The key-value check's (#1005); a run searches what the walk names.
                    secret_only_left_out: _,
                    git_read_failure,
                },
                noise_lines,
                ai_manifests,
                mut not_listed,
                names_left_out,
                ends,
            )) => {
                // A row of such a file is not gone (#1839).
                let not_read: std::collections::HashSet<String> = [
                    &skipped_oversize,
                    &skipped_beyond_cap,
                    &skipped_unreadable,
                    &skipped_long_line,
                    &skipped_too_deep,
                ]
                .into_iter()
                .flatten()
                .cloned()
                .collect();
                // #1132: the files the walk named and did not hand over, for the AI call map's
                // coverage statement. Counted here, before any of the lists is consumed.
                let walk_skipped_for_map = skipped_oversize.len()
                    + skipped_beyond_cap.len()
                    + skipped_unreadable.len()
                    + skipped_long_line.len()
                    + skipped_too_deep.len()
                    + too_deep_on_disk.len()
                    + excluded_by_agreement.len()
                    + generated.len()
                    + excluded_noise
                    + not_inspected.len()
                    + unrecognized.len()
                    + names_not_text.len()
                    + symlinks.len();
                if let Some(both) = &mut app_database {
                    let left_out = crate::app_database::LeftOut {
                        files: [
                            ("it is too large to read", &skipped_oversize),
                            ("over the limit on the number of files", &skipped_beyond_cap),
                            ("it could not be read as text", &skipped_unreadable),
                            ("a line in it is too long", &skipped_long_line),
                            ("excluded by agreement", &excluded_by_agreement),
                            ("it says that it is generated", &generated),
                            ("links are not followed", &symlinks),
                        ],
                    };
                    let read =
                        crate::app_database::of_repo(&files, &reference_files, &left_out).await;
                    both.repos.insert(spec.to_string(), read);
                }
                // The step that traces open questions looks for suppliers in the same files.
                if let Some(ends) = ends.as_ref().filter(|_| traces_open_questions) {
                    trace_code.push((spec.to_string(), ends.clone()));
                }
                if let Some(ends) = ends.filter(|_| !more_ends.is_off()) {
                    let budget = controls.highlight_budget();
                    let lines = &controls.operator_lines;
                    let kept =
                        crate::more_ends::of_repo(more_ends, spec, ends, budget, lines).await;
                    message_code.extend(kept.map(|repo| (spec.to_string(), repo)));
                }
                // #924: every file read for the inspection, the reference files and the long-line
                // files: what a model can be shown.
                key_values.record_files(spec, &files);
                key_values.record_files(spec, &reference_files);
                key_values.record_files(spec, &long_line_contents);
                key_values.record_files(spec, &too_deep_contents);
                // The tree is dirty only for files the inspection read (#559).
                if let Some(audited) = audited_refs.last_mut() {
                    let admitted: std::collections::HashSet<&str> = files
                        .iter()
                        .map(|(p, _)| p.as_str())
                        .chain(long_line_contents.iter().map(|(p, _)| p.as_str()))
                        .chain(secret_searchable.iter().map(String::as_str))
                        .collect();
                    settle_dirty(&repo_root_for_history, audited, &admitted).await;
                }
                if let Some(why) = git_read_failure {
                    git_read_notes.push((
                        spec.to_string(),
                        format!(
                            "The list of committed files could not be read ({why}). Files a \
                             .gitignore hides were not added to the inspection, so a committed \
                             secret in one of them may be missing."
                        ),
                    ));
                }
                // H9: the path-only floor rules still run over every file the walk named but
                // could not read: a 2 MB `.pem` or a binary `.p12` is a secret file by its name.
                // A long-line file is not here: `long_line_contents` carries its text (and
                // `too_deep_contents` a TOML file nested too deep to parse, #990), and the
                // secret-shaped rules (path included) run over it below, so it is scanned once.
                //
                // A file over the file size limit and not over the secret search ceiling is
                // opened here, one at a time, for the secret-shaped rules only: never read for
                // the inspection, sent to a model, billed or counted, and never kept. One that
                // is searched is not in `unread_paths` (the secret pass includes the path rules,
                // so it would be reported twice); one that is not text stays name-only.
                let mut secret_searched_oversize: std::collections::HashSet<String> =
                    std::collections::HashSet::new();
                let mut oversize_secret_findings: Vec<Finding> = Vec::new();
                let mut oversize_not_text = 0usize;
                let mut oversize_grown = 0usize;
                if run_deterministic {
                    // A file that declares itself generated is searched the same way: its
                    // contents are never read for the inspection, but a key baked into it is
                    // a normal finding. Both kinds spend the run's one byte budget, in path
                    // order; what does not fit is checked by name only.
                    let candidates: Vec<String> = secret_searchable
                        .iter()
                        .chain(&generated)
                        .cloned()
                        .collect();
                    let (to_search, over_budget) = files::plan_secret_search(
                        &candidates,
                        &skipped_sizes,
                        &mut secret_search_bytes_used,
                        files::MAX_SECRET_SEARCH_TOTAL_BYTES,
                    );
                    // The ledger's over-budget count is over-limit files; a generated file left
                    // unsearched is counted by its own line (`split_generated_by_search`).
                    let oversize_over_budget = over_budget
                        .iter()
                        .filter(|p| secret_searchable.contains(p))
                        .count();
                    for rel in &to_search {
                        let (root, path) = (repo_root_for_history.clone(), rel.clone());
                        let repo_name = spec.to_string();
                        let mut part = key_values.part();
                        let read =
                            tokio::task::spawn_blocking(
                                move || match files::read_for_secret_search(&root, &path) {
                                    files::SecretRead::Text(text) => {
                                        if let Some(part) = part.as_mut() {
                                            part.record_file(
                                                &path,
                                                &text,
                                                &format!("{repo_name}: {path}"),
                                            );
                                        }
                                        Ok((
                                            audit::secret_findings_in(&repo_name, &path, &text),
                                            part,
                                        ))
                                    }
                                    other => Err(other),
                                },
                            )
                            .await
                            .unwrap_or_else(|_| {
                                // #924: the file's values are unknown, so no export may pass.
                                key_values.fail(format!(
                                    "the secret search of an over-limit file in {spec} stopped \
                                     before it finished"
                                ));
                                Err(files::SecretRead::NotText)
                            });
                        let read = read.map(|(found, part)| {
                            key_values.merge(part);
                            found
                        });
                        match read {
                            Ok(mut found) => {
                                audit::enrich_secret_context(&mut found, &files);
                                oversize_secret_findings.extend(found);
                                secret_searched_oversize.insert(rel.clone());
                            }
                            // Grew past the ceiling after the walk: name-only, like the rest.
                            Err(files::SecretRead::OverCeiling) => oversize_grown += 1,
                            Err(_) => oversize_not_text += 1,
                        }
                    }
                    secret_search_totals.push((
                        secret_searched_oversize.len()
                            + skipped_long_line.len()
                            + skipped_too_deep.len(),
                        skipped_oversize.len() - secret_searchable.len() + oversize_grown,
                        oversize_not_text,
                        oversize_over_budget,
                    ));
                    // Build output, vendored code and lockfiles: never read, billed or counted,
                    // searched for secrets by the same pattern checks, on their own byte budget.
                    // No model call.
                    let (root, repo_name) = (repo_root_for_history.clone(), spec.to_string());
                    let spent_before = secret_only_bytes_used;
                    let mut used = spent_before;
                    let part = key_values.part();
                    let joined = tokio::task::spawn_blocking(move || {
                        let mut part = part;
                        let r = secret_only::search_recording(
                            &root,
                            &repo_name,
                            &secret_only,
                            &secret_only_unnamed,
                            &mut used,
                            secret_only::MAX_SECRET_ONLY_TOTAL_BYTES,
                            part.as_mut(),
                        );
                        ((r, part), used)
                    })
                    .await;
                    // #924: a search that stopped before it finished left values unknown; the
                    // record is then unreadable, so every export refuses.
                    let joined = match joined {
                        Ok(((r, part), used)) => {
                            key_values.merge(part);
                            Ok((r, used))
                        }
                        Err(e) => {
                            key_values.fail(format!(
                                "the secret search over build output, vendored code and \
                                 lockfiles in {spec} stopped before it finished"
                            ));
                            Err(e)
                        }
                    };
                    let (mut result, used, failure) =
                        secret_only::settle_join(joined, spent_before);
                    secret_only_bytes_used = used;
                    if let Some(reason) = failure {
                        all_failed_passes.push(secret_only::failed_pass(spec, reason));
                    } else {
                        audit::enrich_secret_context(&mut result.findings, &files);
                        oversize_secret_findings.extend(result.findings);
                        secret_only_totals.push(result.totals);
                    }
                } else {
                    // #924: an AI-only run makes no secret rows, but a model's file tools can open
                    // the files the inspection does not read, so their key values are recorded
                    // by the same reader, ceilings and budgets, and nothing else is.
                    let candidates: Vec<String> = secret_searchable
                        .iter()
                        .chain(&generated)
                        .cloned()
                        .collect();
                    let (root, repo_name) = (repo_root_for_history.clone(), spec.to_string());
                    let sizes = skipped_sizes.clone();
                    let mut used = key_values_unread_used;
                    let part = key_values.part();
                    match tokio::task::spawn_blocking(move || {
                        let mut part = part;
                        if let Some(p) = part.as_mut() {
                            crate::key_values::record_unread_files(
                                p,
                                &root,
                                &repo_name,
                                &candidates,
                                &sizes,
                                &secret_only,
                                &mut used,
                            );
                        }
                        (part, used)
                    })
                    .await
                    {
                        Ok((part, used)) => {
                            key_values.merge(part);
                            key_values_unread_used = used;
                        }
                        Err(_) => key_values.fail(format!(
                            "the key value search of the files {spec} does not read stopped \
                             before it finished"
                        )),
                    }
                }
                let unread_paths: Vec<String> = skipped_oversize
                    .iter()
                    .filter(|p| !secret_searched_oversize.contains(*p))
                    .chain(
                        generated
                            .iter()
                            .filter(|p| !secret_searched_oversize.contains(*p)),
                    )
                    .chain(&skipped_beyond_cap)
                    .chain(&skipped_unreadable)
                    .cloned()
                    .collect();
                files_total += files.len();
                files_excluded_total += excluded_noise;
                excluded_noise_lines_total += noise_lines;
                any_repo_read = true;
                // A pattern for this repo that matched nothing because its folder is never read
                // is listed by the pattern, marked as having removed nothing read or billed.
                let never_read_patterns: Vec<String> = controls
                    .scope
                    .patterns()
                    .iter()
                    .enumerate()
                    .filter(|(i, p)| {
                        !matched_patterns.contains(i)
                            && (scope::names_any_repo(p)
                                || scope::target_repo(p, std::slice::from_ref(&spec.to_string()))
                                    .is_some())
                            && scope::never_read_folder(p, std::slice::from_ref(&spec.to_string()))
                                .is_some()
                    })
                    .map(|(_, p)| p.clone())
                    .collect();
                // A generated file is "searched" only when the secret pass opened it; with the
                // floor off, over the search ceiling or not text it is named, not searched.
                let (generated, generated_unsearched) =
                    split_generated_by_search(generated, &secret_searched_oversize);
                skipped_files_total.record_repo(
                    spec,
                    crate::scan_ledger::RepoSkips {
                        generated_unsearched,
                        not_inspected_type: not_inspected,
                        unrecognized,
                        unrecognized_types: unclassified_types,
                        excluded_never_read: never_read_patterns,
                        oversize: skipped_oversize,
                        beyond_cap: skipped_beyond_cap,
                        not_text: skipped_unreadable,
                        excluded_by_agreement,
                        long_line: skipped_long_line,
                        too_deeply_nested: skipped_too_deep
                            .into_iter()
                            .chain(too_deep_on_disk)
                            .collect(),
                        generated,
                        symlink: symlinks,
                        submodule: submodules,
                        name_not_text: names_not_text,
                        sizes: &skipped_sizes,
                        file_cap,
                    },
                );
                // W19: must stay zero. Non-zero means Camerata admitted its own artifacts as
                // source — the 2026-10-16 defect. Fed to the integrity gate below.
                engine_artifacts_total += files
                    .iter()
                    .filter(|(path, _)| files::is_engine_artifact(path))
                    .count();
                code_chars_total += files.iter().map(|(_, c)| c.len()).sum::<usize>();
                let (repo_lines, repo_lang_lines) = propose::count_source_lines(&files);
                code_lines_total += repo_lines;
                volume_by_repo.push(RepoVolume {
                    repo: spec.to_string(),
                    files: files.len(),
                    lines: repo_lines,
                });
                for (lang, n) in repo_lang_lines {
                    *lang_lines_total.entry(lang).or_insert(0) += n;
                }
                test_files_total += files
                    .iter()
                    .filter(|(p, _)| is_test_or_fixture_path(p))
                    .count();
                // The SEMANTIC (LLM-audited) rule set for THIS repo: every rule bound to it
                // (or project-level), with NO family exclusion — see the correction above;
                // `is_code_auditable_rule` gates the alternatives pass, not this. As of the W4
                // root-cause fix, this NO LONGER excludes a rule just because it has a
                // deterministic gate arm, a registered architectural checker, or a declared
                // CI-tier (`mechanical`/`architectural`) `enforcement`: see this function's
                // top-level doc comment for why that exclusion was wrong (it starved a rule
                // with no SHIPPED detector of the only pass that could ever evaluate it,
                // while the report still called it clean). `repo_selected_ids` below still
                // feeds the deterministic architectural engine's arming gate exactly as
                // before — this is purely additive, the model now reviews the same full set.
                //
                // `ledger_checker_rule_ids` is computed HERE (not before the file read)
                // because it's PER-REPO CONFIG-AWARE (D3) — it needs this repo's actual files
                // to know whether `.camerata/architecture.toml` is present. It is used below to
                // classify each CI-tier rule's detector channel for the pipeline-integrity
                // ledger — specifically `ledger_detector_rule_ids_for_repo`, NOT the sibling
                // `checker_rule_ids_for_repo` (that one answers a different question, "should
                // this id be subtracted from the LLM-advisory prompt", and deliberately
                // excludes an `advisory_coexisting` checker's ids for that purpose; reusing it
                // here was an accounting bug — see that function's doc comment — because it
                // made `ARCH-RESOURCE-LIFECYCLE-1`'s unconditionally-real checker misclassify
                // as "no wired detector" the moment the semantic phase didn't also flag it).
                let repo_view = camerata_checks::arch_checker::RepoView {
                    spec,
                    files: &files,
                    highlight_budget: controls.highlight_budget(),
                };
                // A scan that stopped at a file limit (code or reference text) cannot prove a
                // file is unreferenced, so rules that reason from absence are withheld: not run
                // below, and not credited here, which sends them to the config-gated
                // disclosure instead of "verified clean".
                let scan_incomplete = truncated || reference_truncated;
                let ledger_checker_rule_ids = architectural::withhold_on_incomplete_scan(
                    &camerata_checks::arch_checker::ledger_detector_rule_ids_for_repo(&repo_view),
                    scan_incomplete,
                );
                let semantic: Vec<(String, String)> = semantic_rule_ids_for_repo(selected, spec);
                // The options this repository runs with: the project's saved ones, and over them
                // the ones picked for this inspection. Everything below reads these, and the
                // ledger keeps them for the exports.
                let chosen_here = match corpus {
                    Some(c) => crate::choice_rules::chosen_with_picks(
                        chosen_options,
                        semantic.iter().map(|(id, d)| (id.as_str(), d.as_str())),
                        c,
                    ),
                    None => chosen_options.clone(),
                };
                pipeline_ledger.record_rule_options(crate::run_options::recorded(
                    spec,
                    &chosen_here,
                    corpus,
                ));
                // Multi-option semantic rules in THIS repo's `semantic` set (audit-integrated
                // alternative recommendation — see `build_rule_alternatives`'s doc comment).
                // Empty when the corpus isn't loaded or none of this repo's semantic rules
                // offer alternatives; `audit_repo` treats that as a no-op (today's behavior).
                let alternatives: Vec<crate::ai_audit::RuleAlternatives> = corpus
                    .map(|c| {
                        build_rule_alternatives(
                            c,
                            semantic.iter().map(|(id, _)| id.as_str()),
                            &chosen_here,
                        )
                    })
                    .unwrap_or_default();
                // Capture the WHOLE file set for the deep tier (it reads the full repo, not the
                // incremental subset). Only when the deep tier is on, to avoid the clone otherwise.
                if deep && run_ai_review {
                    deep_inputs.push((spec.to_string(), files.clone()));
                }
                // Kept as a local (not just pushed into `stacks`) so the stack-exception filter
                // below (P7) can read `repo_stack.frameworks` for THIS repo specifically.
                let repo_stack = detect_stack_with_ai_manifests(spec, &files, &ai_manifests);
                stacks.push(repo_stack.clone());
                // #1132: the AI call map of this repo, built from the same files and the same
                // stack detection, with no model call. Whatever the scan type: it is token free.
                ai_repo_maps.push(ai_call_map::for_repo(
                    spec,
                    &files,
                    &repo_stack,
                    walk_skipped_for_map,
                    controls.highlight_budget(),
                ));
                // Rules a database library brings that a project saved before does not hold (#1735).
                if let Some(library) = corpus {
                    let chosen = selected
                        .iter()
                        .filter(|r| r.repos.is_empty() || r.repos.iter().any(|x| x == spec))
                        .map(|r| r.id.trim().to_ascii_uppercase())
                        .collect();
                    notes.extend(propose::newly_offered_database_rules(
                        &repo_stack,
                        &chosen,
                        library,
                    ));
                }
                // Deterministic security floor (always-on, every repo): ENFORCED findings.
                // This is the non-deselectable critical floor, so it is NOT repo-scoped —
                // hardcoded secrets / raw-SQL concat are unsafe in any code repo. It is
                // token-free, so it ALWAYS runs over the whole tree (never incremental) —
                // the floor must never go stale.
                //
                // Scan-type selector (Part C): the floor is the DETERMINISTIC pass. When the
                // user deselects deterministic scans (`run_deterministic == false`) the floor
                // is skipped. It also emits PER-TOOL progress into the job (tool name `floor`,
                // running → done with its findings count) so the cockpit's deterministic
                // progress view has live state even in deterministic-only mode.
                // Shared by both branches below: which detector channel (if any) answers each
                // CI-tier rule id deterministically — needed whether or not `run_deterministic`
                // is on, so a rule WITH a real detector is correctly recorded as "deterministic
                // scan deselected" (turning the toggle back on fixes it) while a rule with NO
                // detector is correctly left for the semantic-phase ledger recording further
                // down to account for (see that recording's doc comment).
                let semgrep_ids = crate::mechanical_gate::semgrep_covered_rule_ids();
                let mut repo_findings = Vec::new();
                if run_deterministic {
                    if let Some((jstore, jid)) = job {
                        jstore.det_tool_running(
                            jid,
                            &crate::jobs::progress_tool_key(spec, "floor", multi_repo),
                        );
                    }
                    let mut floor = audit_files(spec, &files);
                    floor.extend(audit::audit_unread_paths(spec, &unread_paths, &files));
                    floor.extend(audit::audit_long_line_secrets(
                        spec,
                        &long_line_contents,
                        &files,
                    ));
                    // The same pattern checks (no parser) over a TOML file too deep to parse.
                    floor.extend(audit::audit_long_line_secrets(
                        spec,
                        &too_deep_contents,
                        &files,
                    ));
                    floor.extend(oversize_secret_findings);
                    // P4: the ONE context fact that needs real git plumbing (whether a
                    // committed secret also appears in an EARLIER commit) rather than just
                    // the already-fetched file set `audit_files` works from — see
                    // `attach_secret_history_capture`'s doc comment for why it lives here,
                    // in the impure orchestration layer, instead of `onboard::audit`.
                    if let Some(why) =
                        attach_secret_history_capture(&mut floor, &repo_root_for_history).await
                    {
                        git_read_notes.push((
                            spec.to_string(),
                            format!(
                                "How many earlier commits hold each secret could not be read \
                                 ({why}), so those findings have no history line."
                            ),
                        ));
                    }
                    if let Some((jstore, jid)) = job {
                        jstore.det_tool_done(
                            jid,
                            &crate::jobs::progress_tool_key(spec, "floor", multi_repo),
                            floor.len(),
                        );
                        jstore.add_findings(jid, floor.clone());
                    }
                    // W1: the content floor runs AUDIT_RULES unconditionally over every file
                    // in this repo whenever `run_deterministic` is on — record each as
                    // genuinely ran, with its real per-rule finding count, so "verified
                    // clean" below means exactly that.
                    for rid in AUDIT_RULES {
                        let emitted = floor.iter().filter(|f| f.rule_id == *rid).count();
                        pipeline_ledger.record_rule(
                            spec,
                            *rid,
                            crate::scan_ledger::RuleTier::Deterministic,
                            true,
                            None,
                            files.len(),
                            emitted,
                        );
                    }
                    for f in &mut floor {
                        f.captures
                            .entry(PRODUCED_TIER_CAPTURE.to_string())
                            .or_insert_with(|| "deterministic".to_string());
                    }
                    repo_findings = floor;

                    // Deterministic architectural engine (Pass 1 — the scan surface only;
                    // see `onboard::architectural`): migration-timeline replay checkers
                    // (Supabase RLS, function search_path today) run as the THIRD
                    // deterministic route beside the floor, gated on the SAME
                    // `run_deterministic` flag. A checker only fires when at least one of
                    // its rule ids is armed for THIS repo (`repo_selected_ids`, computed
                    // above) AND at least one of its `interest_globs` files exists — never a
                    // false "clean" on a repo with no `supabase/` directory.
                    if let Some((jstore, jid)) = job {
                        jstore.det_tool_running(
                            jid,
                            &crate::jobs::progress_tool_key(spec, "architectural", multi_repo),
                        );
                    }
                    // Reference text (generated code) is handed to the architectural
                    // tier ONLY, and only when an armed rule needs it: the AI digest and the
                    // secrets floor above and below keep reading `files` alone.
                    let arch_armed = architectural::withhold_on_incomplete_scan(
                        &repo_selected_ids,
                        scan_incomplete,
                    );
                    let arch_input =
                        architectural::architectural_input(&files, &reference_files, &arch_armed);
                    let arch = audit_architectural(
                        spec,
                        &arch_input,
                        &arch_armed,
                        controls.highlight_budget(),
                    );
                    if let Some((jstore, jid)) = job {
                        jstore.det_tool_done(
                            jid,
                            &crate::jobs::progress_tool_key(spec, "architectural", multi_repo),
                            arch.len(),
                        );
                        jstore.add_findings(jid, arch.clone());
                    }
                    // W1 / W4: classify every CI-tier (mechanical/architectural) rule SELECTED
                    // for this repo into the SAME four detector channels the build-time corpus
                    // gate checks (`crate::mechanical_gate`) — a rule answered by a registered
                    // ArchChecker or the gate's own rule registry genuinely ran deterministically
                    // here. A rule with NO channel is NOT a defect anymore (W4 — see this
                    // function's top-level doc comment): it is simply NOT recorded in THIS loop
                    // at all. It is `semantic` now (nothing excludes it from the model prompt),
                    // so the semantic-phase ledger recording further down (which iterates the
                    // SAME `semantic` set `audit_repo` was actually handed) is the one and only
                    // place its `ran`/`findings_emitted` facts get recorded — `RuleTier::Semantic`,
                    // never silently "verified clean" via mere selection, and never double-counted
                    // here as an Architectural not-run.
                    for rid in repo_selected_ids
                        .iter()
                        .filter(|r| is_ci_tier_rule(r, corpus))
                    {
                        let emitted = architectural::emitted_count(&arch, rid);
                        match crate::mechanical_gate::detector_channel(
                            rid,
                            &ledger_checker_rule_ids,
                            &semgrep_ids,
                            corpus,
                        ) {
                            Some("arch_checker") => {
                                // The files the rule's checker actually matched, not every file
                                // the repo handed the audit: a rule with no file in scope had
                                // nothing to look at, which is not a clean result.
                                let scope = architectural::files_in_scope(rid, &files);
                                let evaluated = match scope {
                                    architectural::RuleScopeFiles::Files(n) => n,
                                    architectural::RuleScopeFiles::RepoLevel
                                    | architectural::RuleScopeFiles::Unknown => files.len(),
                                };
                                pipeline_ledger.record_rule(
                                    spec,
                                    *rid,
                                    crate::scan_ledger::RuleTier::Architectural,
                                    true,
                                    None,
                                    evaluated,
                                    emitted,
                                );
                                if scope == architectural::RuleScopeFiles::RepoLevel {
                                    pipeline_ledger.mark_repo_level_rule(spec, rid);
                                }
                            }
                            Some("gateway_rule_registry") => {
                                pipeline_ledger.record_rule(
                                    spec,
                                    *rid,
                                    crate::scan_ledger::RuleTier::Architectural,
                                    true,
                                    None,
                                    0,
                                    0,
                                );
                            }
                            Some("semgrep") => {
                                pipeline_ledger.record_rule(
                                    spec,
                                    *rid,
                                    crate::scan_ledger::RuleTier::ExternalTool,
                                    true,
                                    None,
                                    files.len(),
                                    0,
                                );
                            }
                            Some("scan_preview_linter") => {
                                pipeline_ledger.record_rule(
                                    spec,
                                    *rid,
                                    crate::scan_ledger::RuleTier::ExternalTool,
                                    true,
                                    None,
                                    files.len(),
                                    0,
                                );
                            }
                            // Wave C: the clone-based rules have a candidate producer, not a
                            // verdict, so whether they ran is decided by the advisory seam
                            // (`clone_advisory`), which records them once per repo right after
                            // this loop. Recording them here too would credit a run that the
                            // judgment has not made.
                            Some(crate::mechanical_gate::CLONE_ADVISORY_CHANNEL) => {}
                            // W4: NO channel is no longer recorded here at all — this rule has
                            // no shipped deterministic detector, so its only possible route is
                            // the semantic pass. It is in `semantic` (nothing excludes it
                            // anymore), and the semantic-phase recording further down is the
                            // single source of truth for its `ran`/`findings_emitted` facts.
                            // Recording a not-run entry here too would just be overwritten by
                            // the OR-accumulate semantics of `record_rule`, but would also pin
                            // `tier` to `Architectural` forever (tier is set on first insert
                            // only) instead of `Semantic` — so it is correctly left unrecorded
                            // here, full stop.
                            //
                            // W5: that silence is honest ONLY when nothing was ever shipped for
                            // this id. A rule a REAL checker answers but that didn't produce a
                            // credited verdict for THIS repo (config-gated,
                            // `.camerata/architecture.toml` absent — `ARCH-STRICT-LAYERING-1`,
                            // `ARCH-NO-CROSS-BOUNDARY-IMPORTS-1` today) must NOT silently read
                            // the same as an ordinary prose-only rule once the semantic phase
                            // records it `ran=true` — queue the honest disclosure now, before
                            // that later recording settles `ran`, so it lands on whichever entry
                            // results (see `ScanLedger::note_config_gated_rule`'s doc comment).
                            _ => {
                                if camerata_checks::arch_checker::any_registered_checker_answers(
                                    rid,
                                ) {
                                    note_unanswered_checker_rule(
                                        &mut pipeline_ledger,
                                        spec,
                                        rid,
                                        scan_incomplete,
                                    );
                                }
                            }
                        }
                    }
                    repo_findings.extend(arch);

                    // Wave C: the clone-based rules. Candidates are deterministic (found here,
                    // token-free); a closed model judgment decides which candidates ship, so the
                    // judge is gated on `run_ai_review` exactly like every other model pass. With
                    // no model the rule is reported as not assessed, never as clean. See
                    // `clone_advisory` for the verdict classes and the cost controls.
                    let clone_armed: std::collections::HashSet<&str> = repo_selected_ids
                        .iter()
                        .copied()
                        .filter(|id| camerata_checks::clone_rules::RULE_IDS.contains(id))
                        .collect();
                    if !clone_armed.is_empty() {
                        let set = camerata_checks::clone_rules::candidates(&files, &clone_armed);
                        let judge_model = controls.clone_judge_model_for();
                        // SPEND CAP: the judge is a stage like any other; past the cap it does not
                        // start and is recorded as NOT RUN.
                        let clone_blocked = run_ai_review
                            && meter.stage_blocked_unless_stored(
                                spec,
                                crate::ai_audit::STAGE_CLONE_JUDGE,
                                meter.is_resume(),
                            );
                        let unavailable = if clone_blocked {
                            format!("{} before the judge ran", meter.stop_cause())
                        } else {
                            ai_blocked_reason.clone().unwrap_or_else(|| {
                                clone_advisory::DETERMINISTIC_ONLY_REASON.to_string()
                            })
                        };
                        let outcome = clone_advisory::judge_clone_candidates(
                            (run_ai_review && !clone_blocked).then_some(llm),
                            clone_advisory::JudgeRequest {
                                repo: spec,
                                files: &files,
                                set,
                                judge_model: &judge_model,
                                corpus,
                                unavailable_reason: &unavailable,
                            },
                            &mut clone_verdicts,
                            Some(&meter),
                            feedback,
                        )
                        .await;
                        clone_advisory::record_in_ledger(&mut pipeline_ledger, spec, &outcome);
                        if outcome.judge_model.is_some() {
                            clone_judge_model_used.clone_from(&outcome.judge_model);
                        }
                        all_failed_passes.extend(outcome.failed.iter().cloned());
                        let mut produced = outcome.findings.clone();
                        produced.extend(outcome.not_assessed.iter().cloned());
                        if let Some((jstore, jid)) = job {
                            jstore.add_findings(jid, produced.clone());
                        }
                        repo_findings.extend(produced);
                    }
                } else {
                    // W1: an honestly-disclosed scope choice, not a pipeline defect — every
                    // rule the floor/architectural engine would otherwise have evaluated is
                    // recorded as not-run WITH a reason, so it can never be miscounted as
                    // "verified clean" just because it was selected.
                    for rid in AUDIT_RULES {
                        pipeline_ledger.record_rule(
                            spec,
                            *rid,
                            crate::scan_ledger::RuleTier::Deterministic,
                            false,
                            Some(crate::scan_ledger::DETERMINISTIC_DESELECTED_REASON.to_string()),
                            0,
                            0,
                        );
                    }
                    // W4: only record "deterministic scan deselected" for a CI-tier rule that
                    // actually HAS a wired detector channel — turning `run_deterministic` back
                    // on genuinely fixes those. A CI-tier rule with NO detector channel was
                    // never going to run deterministically regardless of this toggle; its only
                    // possible route is the semantic pass, so it is deliberately left
                    // unrecorded here too and accounted for entirely by the semantic-phase
                    // recording further down (which correctly reports "AI/semantic review not
                    // requested" when `run_ai_review` is also off, or a real semantic result
                    // otherwise).
                    for rid in repo_selected_ids
                        .iter()
                        .filter(|r| is_ci_tier_rule(r, corpus))
                    {
                        let has_detector = crate::mechanical_gate::detector_channel(
                            rid,
                            &ledger_checker_rule_ids,
                            &semgrep_ids,
                            corpus,
                        )
                        .is_some();
                        if has_detector {
                            pipeline_ledger.record_rule(
                                spec,
                                *rid,
                                crate::scan_ledger::RuleTier::Architectural,
                                false,
                                Some(
                                    crate::scan_ledger::DETERMINISTIC_DESELECTED_REASON.to_string(),
                                ),
                                0,
                                0,
                            );
                        } else if camerata_checks::arch_checker::any_registered_checker_answers(rid)
                        {
                            // W5: same honest disclosure as the `run_deterministic == true`
                            // branch above — this id has a real, registered, config-gated
                            // checker that still would not have answered it even if the toggle
                            // were on, since the config it needs is absent for this repo.
                            note_unanswered_checker_rule(
                                &mut pipeline_ledger,
                                spec,
                                rid,
                                scan_incomplete,
                            );
                        }
                    }
                }

                // ── Incremental: only the AI audit (the token cost) is short-circuited. ──
                // Partition the repo's files into changed vs unchanged against the prior
                // manifest; AI-audit only the CHANGED set, and carry forward cached findings
                // for unchanged, still-present files. The AI audit still receives the WHOLE
                // file set as repo-map context (cheap symbol list) so cross-file rules keep
                // their architectural view even when only changed bodies are sent.
                let part = crate::scan_cache::partition(effective_prior, spec, &files);
                // The way chosen for each rule with options, for the repository as a whole.
                let mut ways_chosen: Vec<crate::ai_audit::RuleRecommendation> = Vec::new();
                if let (Some(prior), None) = (incremental_prior, effective_prior) {
                    // The prior matched on schema, rule selection and AI coverage, so what
                    // differs is the question it answered (model, prompt, rule wording).
                    let rules_match = prior.is_current() && prior.matches_rules(&rules_fp);
                    let question_changed = rules_match && prior.ai_covered;
                    notes.push(if !controls.efficiency.result_cache {
                        format!("{spec}: result cache switched off (full re-scan)")
                    } else if run_ai_review && rules_match && !prior.ai_covered {
                        // H3: the earlier scan left files unreviewed (a failed pass, a spend
                        // stop, an AI error or no AI at all). Its fingerprints are not evidence
                        // that those files were looked at, so the review runs over everything.
                        format!(
                            "{spec}: prior scan incomplete, full AI review re-run (full re-scan)"
                        )
                    } else if rules_match && !prior.ai_covered {
                        // The AI review is off in this run, so nothing is re-run in full: the
                        // earlier scan has no complete AI review to reuse, and that is all this
                        // run can say about it.
                        format!(
                            "{spec}: prior scan had no complete AI review, so nothing is reused (full re-scan)"
                        )
                    } else if question_changed {
                        format!(
                            "{spec}: model, prompt or rule wording changed since last scan (full re-scan)"
                        )
                    } else {
                        format!("{spec}: rule selection changed since last scan (full re-scan)")
                    });
                }
                if effective_prior.is_some() && part.unchanged_count > 0 {
                    notes.push(format!(
                        "{spec}: incremental — {} changed, {} reused from cache",
                        part.changed.len(),
                        part.unchanged_count
                    ));
                }
                // The AI findings that apply to this repo after the scan: carried-forward
                // (unchanged files) ∪ freshly audited (changed files).
                //
                // Scan-type selector (Part C): the ENTIRE AI review is gated on
                // `run_ai_review`. When it's false we make NO model calls — no carried
                // findings (those are AI results from a prior run), no per-repo audit, no
                // tokens. A deterministic-only scan therefore never touches the LLM.
                let mut ai_for_repo: Vec<Finding> = Vec::new();
                // The calls and addresses the agents listed (#1776).
                let mut repo_lists = None;
                // Set when none of this repo's files was reviewed by the AI pass (the spend limit
                // had already stopped the run, or the whole review failed). The incremental cache
                // must not record those files as audited.
                let mut ai_all_unreviewed = false;
                if run_ai_review && meter.repo_blocked(spec) {
                    // The spend limit stopped the run before this repo: its model work is not
                    // started (no digests built, no calls), its rules are on record as not run
                    // and it is named as unfinished. Its token-free checks above still ran.
                    ai_all_unreviewed = true;
                    notes.push(if meter.outage_stopped() {
                        format!(
                            "{spec}: AI review not run (the run stopped because the model \
                             provider could not be reached)"
                        )
                    } else {
                        format!("{spec}: AI review not run ({})", meter.stop_cause())
                    });
                    for (rid, _) in &semantic {
                        pipeline_ledger.record_rule(
                            spec,
                            rid.clone(),
                            crate::scan_ledger::RuleTier::Semantic,
                            false,
                            Some(if meter.outage_stopped() {
                                "not run: the run stopped because the model provider could not \
                                 be reached, before any pass checked it"
                                    .to_string()
                            } else {
                                format!(
                                    "not run: {} before any pass checked it",
                                    meter.stop_cause()
                                )
                            }),
                            0,
                            0,
                        );
                    }
                    all_failed_passes.push(crate::ai_audit::FailedPass {
                        repo: spec.to_string(),
                        pass: crate::report_export::coverage_gaps::AI_REVIEW_ALL_PASSES.to_string(),
                        reason: if meter.outage_stopped() {
                            "NOT RUN: the run stopped because the model provider could not be \
                             reached before this repository was reviewed. This inspection is \
                             incomplete."
                                .to_string()
                        } else {
                            format!(
                                "NOT RUN: {} before this repository was reviewed. This \
                                 inspection is incomplete.",
                                meter.stop_cause()
                            )
                        },
                        files_not_reviewed: files.len(),
                        class: if meter.outage_stopped() {
                            crate::ai_audit::FailureClass::OutageStop
                        } else {
                            crate::ai_audit::FailureClass::SpendLimit
                        },
                        files: Vec::new(),
                        attempts: Vec::new(),
                        scope_note: false,
                    });
                } else if run_ai_review {
                    // H11: every carried finding names the commit it was last found at, so a
                    // reader can tell it was not re-audited this run. A finding carried on from
                    // an earlier incremental run keeps the commit it was last actually audited at.
                    let prior_commit = effective_prior.and_then(|m| m.commits.get(spec)).cloned();
                    let mut carried = part.carried.clone();
                    crate::scan_cache::mark_carried(&mut carried, prior_commit.as_deref());
                    // The rules that settle a severity are code, not a question to the model, so a
                    // kept row takes what they give it today (#1839).
                    let counted = effective_prior
                        .and_then(|m| m.conventions_of(spec))
                        .unwrap_or_default();
                    let mut settled =
                        crate::ai_audit::settle_kept_rows(&mut carried, corpus, counted);
                    incremental_carry.add_repo(
                        part.changed.len(),
                        part.unchanged_count,
                        carried.len(),
                        prior_commit.clone(),
                    );
                    if !(part.compared.is_empty() && part.compared_to_look_for.is_empty()) {
                        let mut rows = part.compared.clone();
                        let mut to_look_for = part.compared_to_look_for.clone();
                        for rows in [&mut rows, &mut to_look_for] {
                            crate::scan_cache::mark_carried(rows, prior_commit.as_deref());
                        }
                        earlier_differences.push(crate::app_server::earlier::Earlier {
                            repo: crate::two_ends::in_scan::Inspected {
                                repo: spec.to_string(),
                                files: files.clone(),
                                root: repo_root_for_history.clone(),
                            },
                            rows,
                            to_look_for,
                            changed: part.changed.iter().map(|(path, _)| path.clone()).collect(),
                            not_read: not_read.clone(),
                        });
                    }
                    ai_for_repo = carried.clone();
                    // #1798: the rows that name no file, and what was made of each rule.
                    let mut about_the_repo = part.about_the_repo.clone();
                    crate::scan_cache::mark_carried(
                        &mut about_the_repo,
                        effective_prior
                            .and_then(|m| m.commits.get(spec))
                            .map(String::as_str),
                    );
                    settled +=
                        crate::ai_audit::settle_kept_rows(&mut about_the_repo, corpus, counted);
                    if settled > 0 {
                        let findings = if settled == 1 { "finding" } else { "findings" };
                        notes.push(format!(
                            "{spec}: {settled} {findings} kept from the earlier inspection took \
                             the severity that today's rules give"
                        ));
                    }
                    let earlier = earlier_rules::EarlierRules::of(effective_prior, spec, &part);
                    // #1839: what was counted of each rule's ways.
                    let ways = one_way::EarlierWays::of(effective_prior, spec, &files, &part);
                    if let Some((jstore, jid)) = job {
                        // Carried findings are real results for this run — surface them in the
                        // live preview alongside the floor.
                        jstore.add_findings(jid, carried);
                    }
                    // AI audit parameterized by THIS repo's SEMANTIC rules only: ADVISORY
                    // findings. Skipped when nothing changed (a fully-cached repo costs zero
                    // tokens).
                    if part.changed.is_empty() {
                        if effective_prior.is_some() && !files.is_empty() {
                            notes.push(format!(
                                "{spec}: no changes — AI audit skipped (fully cached)"
                            ));
                        }
                        // W1: nothing fresh ran this turn, but a carried-forward result IS
                        // real evidence from a prior scan of the SAME files: each rule is
                        // recorded as that scan left it (0 files freshly evaluated), rather than
                        // left to default-"clean" via mere selection. #1798: a rule that was not
                        // clean, did not apply or was checked on part of the code stays that.
                        if let Some(earlier) = &earlier {
                            // A file can be gone, which can change what is said of a way.
                            let mut about_the_ways = Vec::new();
                            if let Some(ways) = &ways {
                                all_conventions.extend(ways.join(
                                    corpus,
                                    Vec::new(),
                                    one_way::Rows {
                                        fresh: &mut about_the_ways,
                                        kept: &mut ai_for_repo,
                                        about_the_repo: &mut about_the_repo,
                                    },
                                ));
                            }
                            ai_for_repo.extend(about_the_repo);
                            for f in &mut about_the_ways {
                                f.captures
                                    .insert(PRODUCED_TIER_CAPTURE.to_string(), "semantic".into());
                            }
                            ai_for_repo.extend(about_the_ways);
                            earlier.keep(&mut pipeline_ledger, &semantic, &ai_for_repo);
                            earlier_rules::note_files_checked(
                                &mut pipeline_ledger,
                                spec,
                                &crate::scan_routing::audit_rules(&semantic, corpus),
                                controls.efficiency.applies_to_routing,
                                &files,
                                &part.changed,
                                Some(earlier),
                            );
                            if let Some(ways) = &ways {
                                ways_chosen = ways.recommendations(
                                    Vec::new(),
                                    &records_of(&all_conventions, spec),
                                    &ai_for_repo,
                                );
                            }
                        } else {
                            // No file at all in the repository: nothing was checked, and nothing
                            // may read as clean.
                            notes.push(format!(
                                "{spec}: no file could be read, so the AI review checked no rule \
                                 there"
                            ));
                            for (rid, _) in &semantic {
                                pipeline_ledger.record_rule(
                                    spec,
                                    rid.clone(),
                                    crate::scan_ledger::RuleTier::Semantic,
                                    false,
                                    Some(crate::scan_ledger::NO_READABLE_FILE_REASON.to_string()),
                                    0,
                                    0,
                                );
                            }
                        }
                    } else {
                        // The rules with the `applies_to` scope the corpus declares for
                        // each (rank 7): `audit_repo` routes on it when the switch is on.
                        let audit_rules = crate::scan_routing::audit_rules(&semantic, corpus);
                        // `forced` is always empty on the main scan — nothing is
                        // operator-forced here; that's exclusively the targeted
                        // `rescan-alternatives` endpoint's job.
                        let no_forced = std::collections::HashMap::new();
                        // H5: with the consensus option on, the whole audit runs three times
                        // and only what two runs agree on comes back (see `crate::consensus`).
                        // `--finder agent` replaces everything inside `audit_repo` with one
                        // agent for each piece of code; what comes back has the same shape, so
                        // everything after this call is unchanged. The finder's extras (coverage,
                        // rules left partial) are recorded with the rules below.
                        let mut finder_extras: Option<
                            crate::ai_audit::agent_finder::run::FinderExtras,
                        > = None;
                        // On a rescan the unchanged files are not shown either.
                        let names_left_out = names_left_out.and_unchanged(&files, &part.changed);
                        let audited = if controls.finder
                            == crate::ai_audit::agent_finder::FinderChoice::Agent
                        {
                            match Box::pin(
                                crate::ai_audit::agent_finder::run::with_finder_activity(
                                    feedback.map(|(store, key)| {
                                        crate::ai_audit::agent_finder::run::FinderActivity::new(
                                            store.clone(),
                                            key,
                                        )
                                        .counting(job)
                                    }),
                                    crate::ai_audit::agent_finder::run::find_repo_for_run(
                                        llm,
                                        spec,
                                        &part.changed,
                                        &names_left_out,
                                        &audit_rules,
                                        corpus,
                                        &controls,
                                        &chosen_here,
                                        &backend_resolution,
                                        Some(&meter),
                                    ),
                                ),
                            )
                            .await
                            {
                                Ok((found, rules, recs, failed_parts, samples, mut extras)) => {
                                    repo_lists = extras.app_server.take();
                                    finder_extras = Some(extras);
                                    Ok((found, rules, recs, failed_parts, samples))
                                }
                                Err(e) => Err(e),
                            }
                        } else {
                            crate::consensus::run_audit_passes(spec, controls.consensus, || {
                                crate::ai_audit::audit_repo(
                                    llm,
                                    spec,
                                    &part.changed,
                                    &audit_rules,
                                    &alternatives,
                                    &no_forced,
                                    model,
                                    calibration_model,
                                    mode,
                                    thorough,
                                    feedback,
                                    job,
                                    Some(&meter),
                                    Some(&files),
                                )
                            })
                            .await
                        };
                        match audited {
                            Ok((
                                mut ai_findings,
                                _ai_rules,
                                repo_recs,
                                repo_failed_passes,
                                repo_stage_samples,
                            )) => {
                                // A10: rows the audit threw out come back marked; keep them apart
                                // from the rows that go on, and count them by reason.
                                let (thrown_out, kept) =
                                    crate::engine_discard::split_discarded(ai_findings);
                                ai_findings = kept;
                                pipeline_ledger.record_discarded(&thrown_out);
                                all_discarded.extend(thrown_out);
                                let mut records = finder_extras
                                    .as_mut()
                                    .map(|extras| std::mem::take(&mut extras.conventions))
                                    .unwrap_or_default();
                                if let Some(ways) = &ways {
                                    records = ways.join(
                                        corpus,
                                        records,
                                        one_way::Rows {
                                            fresh: &mut ai_findings,
                                            kept: &mut ai_for_repo,
                                            about_the_repo: &mut about_the_repo,
                                        },
                                    );
                                }
                                all_conventions.extend(records);
                                // H12: whoever the rule id belongs to, these came from the model.
                                for f in &mut ai_findings {
                                    f.captures
                                        .entry(PRODUCED_TIER_CAPTURE.to_string())
                                        .or_insert_with(|| "semantic".to_string());
                                }
                                for sample in repo_stage_samples {
                                    pipeline_ledger.record_stage_sample(sample);
                                }
                                // W1: every PRE-DECLARED semantic rule id for this repo
                                // genuinely ran this turn (the model was asked to judge the
                                // whole set in one pass) — record its real finding count,
                                // counted at DETECTION time (before any later merge stage can
                                // fold it into another row's `also_matches`), so a rule that
                                // fires and is later merged away still counts as fired (never
                                // "verified clean"). An AD HOC `AI-`-prefixed id the model
                                // invented (never pre-declared — it only exists because it
                                // fired) is recorded as its own new entry, same tier.
                                let (mut ai_counts, not_assessed) =
                                    split_fired_and_not_assessed(&ai_findings);
                                // Pass-1 W2 (A5.4): a rule this repo's alternatives pass judged
                                // NOT APPLICABLE (positive evidence the concern is absent here)
                                // must be recorded as its OWN outcome, never folded into
                                // "verified clean" just because `emitted` below happens to be
                                // zero (it always is — `audit_repo`'s P7 hard filter already
                                // strips any finding under a not-applicable rule id). Queued
                                // BEFORE the `record_rule` loop immediately below, which is
                                // what actually settles `ran`/`findings_emitted` for each id —
                                // same queue-then-settle ordering `note_config_gated_rule`
                                // already uses, for the same reason.
                                for rec in &repo_recs {
                                    if !rec.applicable {
                                        pipeline_ledger.note_not_applicable_rule(
                                            spec,
                                            rec.rule_id.to_ascii_uppercase(),
                                        );
                                    }
                                }
                                // The agent finder: rules every piece found not applicable are
                                // queued before the rules are recorded, like the ones above.
                                if let Some(extras) = &finder_extras {
                                    extras.note_before_rules(&mut pipeline_ledger, spec);
                                    // A rule a problem was cited to has a problem, even when
                                    // the merged row of that problem sits under another rule.
                                    extras.add_rules_with_problems(&mut ai_counts);
                                }
                                // SPEND CAP: a rule the cap left unchecked on part of the code
                                // is NOT recorded as having run, so the integrity ledger cannot
                                // read "ran, found nothing" for code that was never looked at.
                                let cap_record = meter.cost_cap_record();
                                for (rid, _) in &semantic {
                                    // A rule the router found no file for was never run: record
                                    // it as not run with the reason, never as "ran, found
                                    // nothing" (that would read as verified clean).
                                    if let Some(note) = not_assessed.get(rid) {
                                        pipeline_ledger.record_rule(
                                            spec,
                                            rid.clone(),
                                            crate::scan_ledger::RuleTier::Semantic,
                                            false,
                                            Some(note.clone()),
                                            0,
                                            0,
                                        );
                                        continue;
                                    }
                                    let emitted = ai_counts.remove(rid).unwrap_or(0);
                                    let coverage = cap_record
                                        .as_ref()
                                        .map(|c| c.rule_coverage(spec, rid))
                                        .unwrap_or(crate::cost_cap::RuleCoverage::Complete);
                                    if coverage == crate::cost_cap::RuleCoverage::NotRun {
                                        pipeline_ledger.record_rule(
                                            spec,
                                            rid.clone(),
                                            crate::scan_ledger::RuleTier::Semantic,
                                            false,
                                            Some(format!(
                                                "not run: {} before any pass checked it",
                                                cap_record
                                                    .as_ref()
                                                    .map(crate::cost_cap::CostCapRecord::cause)
                                                    .unwrap_or(
                                                        crate::cost_cap::CAUSE_LIMIT_REACHED
                                                    )
                                            )),
                                            0,
                                            emitted,
                                        );
                                        continue;
                                    }
                                    pipeline_ledger.record_rule(
                                        spec,
                                        rid.clone(),
                                        crate::scan_ledger::RuleTier::Semantic,
                                        true,
                                        None,
                                        files.len(),
                                        emitted,
                                    );
                                    if coverage == crate::cost_cap::RuleCoverage::Partial {
                                        pipeline_ledger.note_partial_rule(
                                            rid,
                                            spec,
                                            format!(
                                                "checked on part of the code only: {} before \
                                                 the rest was checked",
                                                cap_record
                                                    .as_ref()
                                                    .map(crate::cost_cap::CostCapRecord::cause)
                                                    .unwrap_or(
                                                        crate::cost_cap::CAUSE_LIMIT_REACHED
                                                    )
                                            ),
                                        );
                                    }
                                }
                                for (rid, emitted) in ai_counts {
                                    pipeline_ledger.record_rule(
                                        spec,
                                        rid,
                                        crate::scan_ledger::RuleTier::Semantic,
                                        true,
                                        None,
                                        files.len(),
                                        emitted,
                                    );
                                }
                                // The agent finder's coverage block, and the rules it could not
                                // complete (a rule with no answer, a file nobody reviewed): marked
                                // partial now that their entries exist, so none reads clean.
                                if let Some(extras) = &finder_extras {
                                    extras.note_after_rules(&mut pipeline_ledger, spec);
                                    for note in &extras.notes {
                                        meter.record_note(format!("{spec}: {note}"));
                                    }
                                    // What the model judged not a problem here: the operator's
                                    // own list, kept even when nothing failed.
                                    pipeline_ledger.record_not_a_problem_notes(
                                        extras
                                            .not_a_problem_notes
                                            .iter()
                                            .map(|n| format!("{spec}: {n}"))
                                            .collect(),
                                    );
                                    meter.record_note(format!(
                                        "{spec}: the agent finder wrote {} problems, {} of them citing no rule",
                                        extras.problems_total, extras.problems_without_rule
                                    ));
                                }
                                if let Some(earlier) = &earlier {
                                    earlier.join(
                                        &mut pipeline_ledger,
                                        &semantic,
                                        &mut ai_findings,
                                        &mut ai_for_repo,
                                        about_the_repo,
                                    );
                                }
                                // H10: a rule whose scope held back part of the files says so. The
                                // routing is recomputed there from the same rules and files the
                                // audit was handed; `audit_repo` is not changed to report it.
                                earlier_rules::note_files_checked(
                                    &mut pipeline_ledger,
                                    spec,
                                    &audit_rules,
                                    controls.efficiency.applies_to_routing,
                                    &files,
                                    &part.changed,
                                    earlier.as_ref(),
                                );
                                ai_for_repo.extend(ai_findings);
                                ways_chosen = match &ways {
                                    Some(ways) => ways.recommendations(
                                        repo_recs,
                                        &records_of(&all_conventions, spec),
                                        &ai_for_repo,
                                    ),
                                    None => repo_recs,
                                };
                                // W6: a sub-pass (e.g. alternative recommendations) can fail
                                // without failing the whole audit_repo call — never let that
                                // be silent. Accumulated across every repo into the report.
                                all_failed_passes.extend(repo_failed_passes);
                            }
                            Err(e) => {
                                // W1 (closes the "semantic tier emitted zero rows and nothing
                                // noticed" defect): a total pass failure for this repo must
                                // NEVER be indistinguishable from "genuinely clean" — every
                                // rule this repo would have been audited against is recorded
                                // as NOT RUN, with the real error, rather than left to default
                                // to "verified clean" via mere selection.
                                for (rid, _) in &semantic {
                                    pipeline_ledger.record_rule(
                                        spec,
                                        rid.clone(),
                                        crate::scan_ledger::RuleTier::Semantic,
                                        false,
                                        Some(format!(
                                            "{}: {e}",
                                            crate::scan_ledger::AI_AUDIT_FAILED_MARKER
                                        )),
                                        0,
                                        0,
                                    );
                                }
                                // H4: a whole-repo failure is a failed pass over every file of
                                // the repo, so Coverage lists it and the methodology never claims
                                // the advisory tier ran here. The pass name is the one the
                                // exporters read (`coverage_gaps::AI_REVIEW_ALL_PASSES`).
                                all_failed_passes.push(crate::ai_audit::FailedPass {
                                    repo: spec.to_string(),
                                    pass: crate::report_export::coverage_gaps::AI_REVIEW_ALL_PASSES
                                        .to_string(),
                                    reason: e.to_string(),
                                    files_not_reviewed: files.len(),
                                    class: crate::ai_audit::classify_pass_error(&e),
                                    files: Vec::new(),
                                    attempts: camerata_llm::failure::attempts_of(&e),
                                    scope_note: false,
                                });
                                ai_all_unreviewed = true;
                                let msg = format!("{spec}: AI audit skipped ({e})");
                                if first_ai_error.is_none() {
                                    first_ai_error = Some(msg.clone());
                                } else {
                                    ai_error_repos += 1;
                                }
                                notes.push(msg);
                            }
                        }
                    }
                } else if !files.is_empty() {
                    notes.push(format!("{spec}: AI review deselected — deterministic only"));
                    // H4: a compliance block is not a choice to skip the review. The block
                    // reason is the skip reason, and the repo's files are listed as unreviewed
                    // by the AI pass, like any other whole-repo failure.
                    let skip_reason = ai_blocked_reason.as_ref().map_or_else(
                        || "AI/semantic review not requested this run".to_string(),
                        |why| format!("AI/semantic review blocked: {why}"),
                    );
                    for (rid, _) in &semantic {
                        pipeline_ledger.record_rule(
                            spec,
                            rid.clone(),
                            crate::scan_ledger::RuleTier::Semantic,
                            false,
                            Some(skip_reason.clone()),
                            0,
                            0,
                        );
                    }
                    if let Some(why) = &ai_blocked_reason {
                        all_failed_passes.push(crate::ai_audit::FailedPass {
                            repo: spec.to_string(),
                            pass: crate::report_export::coverage_gaps::AI_REVIEW_ALL_PASSES
                                .to_string(),
                            reason: why.clone(),
                            files_not_reviewed: files.len(),
                            class: crate::ai_audit::FailureClass::AuthOrBilling,
                            files: Vec::new(),
                            attempts: Vec::new(),
                            scope_note: false,
                        });
                    }
                }

                // Record this repo into the fresh manifest: fingerprints of EVERY current file
                // (so next run can tell what changed) + the repo's AI findings (carried ∪ fresh).
                //
                // A file the AI pass did not review is not recorded: the next scan then treats it
                // as changed and audits it, instead of carrying it on as reviewed and clean. That
                // is every file of a repo the spend limit never reached or whose review failed
                // outright, and the files of each chunk the limit refused.
                let unreviewed: std::collections::HashSet<String> = if ai_all_unreviewed {
                    files.iter().map(|(path, _)| path.clone()).collect()
                } else {
                    meter
                        .cost_cap_record()
                        .map(|cap| {
                            cap.unreviewed_files()
                                .into_iter()
                                .filter(|(repo, _)| repo == spec)
                                .map(|(_, path)| path)
                                .collect()
                        })
                        .unwrap_or_default()
                };
                manifest_builder.record_repo_except(spec, &files, &ai_for_repo, &unreviewed);
                manifest_builder.record_judgments(
                    spec,
                    earlier_rules::judgments_of(
                        &pipeline_ledger,
                        spec,
                        semantic.iter().map(|(rid, _)| rid.as_str()),
                        &ai_for_repo,
                        |_| true,
                    ),
                );
                // A dirty tree is not the commit: recording HEAD would name a state that was not audited.
                let commit = audited_refs
                    .last()
                    .filter(|r| !r.dirty)
                    .and_then(|r| r.sha.as_deref());
                let counted = records_of(&all_conventions, spec);
                if counted.iter().any(|c| c.places_recorded) {
                    manifest_builder.record_conventions(spec, counted);
                }
                if let Some(sha) = commit {
                    manifest_builder.record_commit(spec, sha);
                }
                for rec in &mut ways_chosen {
                    rec.repo = spec.to_string();
                }
                manifest_builder.record_recommendations(spec, ways_chosen.clone());
                for rec in ways_chosen {
                    recommendations.insert((rec.rule_id.clone(), spec.to_string()), rec);
                }
                if let Some(lists) = &mut app_server {
                    let unchanged = files.len().saturating_sub(part.changed.len());
                    not_listed.count("unchanged since the last inspection", unchanged);
                    lists.repos.insert(
                        spec.to_string(),
                        crate::app_server::of_repo(repo_lists, &not_listed, commit),
                    );
                    app_server_code.push(crate::two_ends::in_scan::Inspected {
                        repo: spec.to_string(),
                        files: files.clone(),
                        root: repo_root_for_history.clone(),
                    });
                }
                if app_database.is_some() {
                    let read = files.iter().chain(&reference_files);
                    app_database_code.push(crate::two_ends::in_scan::Inspected {
                        repo: spec.to_string(),
                        files: read.cloned().collect(),
                        root: repo_root_for_history.clone(),
                    });
                }

                repo_findings.extend(ai_for_repo);
                // P7: drop any finding whose rule carries a stack exception that applies to
                // THIS repo's detected stack + the finding's own path (e.g. monolith-first vs.
                // a Supabase Edge Functions directory) — the finding names an idiomatic
                // platform pattern, not a violation. General over the whole corpus (works for
                // any rule/stack pair a `[[stack_exception]]` block declares), so this runs
                // unconditionally whenever a corpus is loaded, not just for the one wired rule.
                if let Some(c) = corpus {
                    let rows_in = repo_findings.len();
                    repo_findings = crate::ai_audit::apply_stack_exceptions(
                        repo_findings,
                        &repo_stack.frameworks,
                        c,
                    );
                    // A10: an excepted finding is kept, marked, and apart from the rows that go on.
                    let (excepted, kept) =
                        crate::engine_discard::split_discarded(std::mem::take(&mut repo_findings));
                    repo_findings = kept;
                    pipeline_ledger.record_discarded(&excepted);
                    all_discarded.extend(excepted);
                    let rows_out = repo_findings.len();
                    // W1: a stack exception TAKES a finding out of the rows that ship (it names
                    // an idiomatic platform pattern, not a violation) — the one stage in this
                    // loop that reduces the row count without a merge target, so it gets its own
                    // explicit `other` bucket rather than silently vanishing into
                    // "unaccounted". The row itself is kept (A10): see `ScanReport::discarded`.
                    if rows_in != rows_out {
                        let mut acc = crate::scan_ledger::StageAccounting::default();
                        acc.other
                            .push(("stack_exception_excluded".to_string(), rows_in - rows_out));
                        pipeline_ledger.record_stage_for_repo(
                            spec,
                            "stack-exception-filter",
                            rows_in,
                            rows_out,
                            acc,
                        );
                    }
                }
                // #1639: a row that says a line is missing where the project's own version has the
                // setting on by default, or may have. Needs no corpus, only the checkout.
                repo_findings = crate::version_defaults::settle(
                    repo_findings,
                    spec,
                    &repo_root_for_history,
                    &mut pipeline_ledger,
                    &mut all_discarded,
                    &mut version_default_notes,
                );
                // Bug 3, now without absorption: the COMBINED floor + arch + AI set is first
                // collapsed on mechanical identity only (the same rule family, the same file, the
                // same place; every collapsed source stays on the survivor in `flagged_by`), then
                // grouped. Grouping writes each row's place in the review tree and links rows
                // that may describe the same thing; it returns every row it was given. Runs
                // BEFORE suppression classification so a waiver still sees the grouped row.
                //
                // Ledger: `collapse-identical` reconciles `rows_in == rows_out + collapsed`;
                // `group` reconciles `rows_in == rows_out` with nothing to account for.
                let before = crate::scan_ledger::BeforeCollapse::of(&repo_findings);
                bookkeeping.take(&mut repo_findings);
                let tool_map = crate::review_tree::ToolMap::from_corpus(corpus);
                let rows_in = repo_findings.len();
                let collapse =
                    crate::review_tree::collapse_identical_in(repo_findings, &tool_map, &files);
                pipeline_ledger.record_joined(before.joined(&collapse));
                let acc = collapse.accounting();
                let rows_out = collapse.rows.len();
                pipeline_ledger.record_stage_for_repo(
                    spec,
                    "collapse-identical",
                    rows_in,
                    rows_out,
                    acc,
                );
                let rows_in = rows_out;
                let (mut repo_findings, repo_sub_nodes) = crate::review_tree::group_semantic(
                    collapse.rows,
                    &files,
                    &tool_map,
                    &mut sub_allocator,
                );
                tree_sub_nodes.extend(repo_sub_nodes);
                pipeline_ledger.record_stage_for_repo(
                    spec,
                    "group",
                    rows_in,
                    repo_findings.len(),
                    crate::scan_ledger::StageAccounting::default(),
                );
                // Zach's ruling: a first inspection does not honour a baseline file or waiver
                // comments found in the client's repository. The rows stay open and the package
                // prints how many it found.
                record_first_inspection(&mut repo_findings, spec, &files, &mut pipeline_ledger);
                // Corpus-authored severity bounds (`min_severity` floor, `max_severity` ceiling,
                // `deviation_ceiling`), applied to the LIVE findings so the triage view shows
                // the same severity the PDF/xlsx will bill. Before this, the bounds ran only at
                // export, so the two disagreed on every bounded rule. No corpus loaded still
                // gets the deviation ceiling's `medium` default, exactly as the exporters apply
                // it, which `apply_scan_severity_bounds` preserves. See `severity_bounds`.
                crate::severity_bounds::apply_scan_severity_bounds(&mut repo_findings, corpus);
                // P2: generate a codebase-specific `fix_specific` for every finding in this
                // repo (deterministic floor + architectural + AI alike — see the design
                // doc's "for EVERY curated finding"). This is itself a model call over
                // client code, so it is gated on `run_ai_review` exactly like every other
                // AI pass above: a deterministic-only scan (`run_ai_review == false`) makes
                // ZERO model calls anywhere in this loop, `fix_specific` generation
                // included — those findings simply keep the rule's generic `fix` in the
                // report until a later AI-reviewed scan fills this in. Uses the SAME
                // already-resolved `llm` (built from `backend_resolution` above) and folds
                // usage into the SAME `meter` as calibration/audit, so its spend is never
                // invisible to the actual-vs-estimated readout.
                if run_ai_review
                    && !repo_findings.is_empty()
                    && !meter.stage_blocked_unless_stored(
                        spec,
                        crate::ai_audit::STAGE_FIX,
                        crate::checkpoint::stage_has_stored_work(&format!("fix_{spec}")),
                    )
                {
                    let (fixed_findings, fix_failed_passes) =
                        crate::ai_audit::generate_fix_specifics_in(
                            llm,
                            spec,
                            repo_findings,
                            &files,
                            fix_model.as_deref(),
                            Some(&meter),
                            corpus,
                            // The options this repository ran with: a rule's remediation in the
                            // fix prompt is the one the export shows for it (#595).
                            Some(&chosen_here),
                            // A batch run sends the fix rounds as batches too (chosen per
                            // round); a real-time run stays real time.
                            crate::ai_audit::stage_batch::StageRoute {
                                batch: mode == crate::ai_audit::ScanMode::Batch,
                                job,
                                feedback,
                            },
                        )
                        .await;
                    repo_findings = fixed_findings;
                    // C6-B3: same disclosure mechanism as the alternative-recommendation and
                    // hour-estimation sub-passes above — a per-finding fix-generation give-up
                    // is never silent.
                    all_failed_passes.extend(fix_failed_passes);
                }
                // M5: open each row's file and look for the quoted snippet near its line. A row
                // where it is not found is marked and held, never dropped or reworded; the counts
                // go to the ledger. The last step on a repo's rows before they join the report.
                evidence_check::verify_and_record(
                    &mut pipeline_ledger,
                    &mut repo_findings,
                    &files,
                    Some(&repo_root_for_history),
                );
                all_findings.extend(repo_findings);
                repos_ok.push(spec.to_string());
                if truncated {
                    notes.push(format!(
                        "{spec}: more than {HARD_CAP_FILES} files; truncated at the safety limit"
                    ));
                }
            }
            Err(e) => {
                notes.push(format!("{spec}: audit failed ({e})"));
                // A repo that cannot be read is not silently left out: it is a failed pass, a
                // not-run row for every rule that applies to it, and a line on the report.
                record_repo_not_inspected(
                    &mut pipeline_ledger,
                    &mut all_failed_passes,
                    &mut repos_not_inspected,
                    spec,
                    &e.to_string(),
                    selected,
                    corpus,
                );
            }
        }
    }

    // ── OPT-IN deep compliance & security tier (#55) ──────────────────────────────────
    // Runs AFTER the standard audit, only when requested. Each repo gets the three lenses;
    // results are merged into one tier-level report and attached. Spend folds into the same
    // meter (so the actual-vs-estimated readout includes the deep tier). It is the most
    // expensive tier — that is why it is opt-in and never default (#62).
    // Deep tier is three LLM lenses — part of the AI review. When AI review is deselected it
    // never runs, even if `deep` was somehow set (the UI hides the deep toggle in that mode).
    let deep_report = if run_ai_review && deep && !deep_inputs.is_empty() {
        let mut per_repo = Vec::new();
        for (spec, files) in &deep_inputs {
            // A resume starts the deep tier whatever its spend: a lens the run store holds is
            // replayed, and each fresh lens is admitted (or refused) on its own.
            if meter.stage_blocked_unless_stored(
                spec,
                crate::ai_audit::STAGE_DEEP,
                meter.is_resume(),
            ) {
                continue;
            }
            let dr = crate::ai_audit::run_deep_tier(
                llm,
                spec,
                files,
                model,
                mode,
                feedback,
                Some(&meter),
                soc2_enabled,
            )
            .await;
            all_failed_passes.extend(dr.failed_passes(spec));
            per_repo.push(dr);
        }
        Some(merge_deep_reports(per_repo))
    } else {
        None
    };

    // P7 used to collapse the needs-review STRUCTURAL rows of one rule into a single grouped row
    // here, absorbing the rest. Nothing is absorbed any more: every one of those rows stays a row
    // and the review tree holds them together (a rule node of routine rows, decided as a batch).
    bookkeeping.restore(&mut all_findings);
    // The app against its server and its database (#1776), once every repository was reviewed. Like
    // every stage that spans repositories the reviewer does not start while a part is missing: what
    // stands there would be reported as not in the code.
    // When every file was read again, the comparison has seen all there is.
    if !incremental_carry.is_partial() {
        earlier_differences.clear();
    }
    if app_server.is_some()
        || app_database.is_some()
        || !earlier_differences.is_empty()
        || traces_open_questions
    {
        let mut so_far = build_report(repos_ok.clone(), Vec::new(), 0, Vec::new());
        so_far.failed_passes.clone_from(&all_failed_passes);
        so_far.repos_not_inspected.clone_from(&repos_not_inspected);
        so_far.ai_error.clone_from(&first_ai_error);
        let may_ask =
            run_ai_review && so_far.cross_repo_stage_refusal().is_none() && !meter.outage_stopped();
        let mut in_scan = crate::two_ends::in_scan::InScan {
            run: crate::ai_audit::agent_finder::run::compare::OfRun {
                llm,
                controls: &controls,
                backend: &backend_resolution,
                meter: &meter,
            },
            corpus,
            findings: &mut all_findings,
            ledger: &mut pipeline_ledger,
            failed: &mut all_failed_passes,
            nodes: &mut tree_sub_nodes,
            groups: &mut sub_allocator,
        };
        if let Some(lists) = app_server.as_mut().filter(|_| may_ask) {
            Box::pin(crate::app_server::in_scan::compare(
                lists,
                app_server_code,
                &mut in_scan,
            ))
            .await;
        }
        if let Some(both) = app_database
            .as_mut()
            .filter(|_| repos_not_inspected.is_empty())
        {
            crate::app_database::compare(both);
            // Only the agent finder has a reviewer that reads on its own.
            if may_ask && controls.finder == crate::ai_audit::agent_finder::FinderChoice::Agent {
                Box::pin(crate::app_database::in_scan::look_again(
                    both,
                    &app_database_code,
                    &mut in_scan,
                ))
                .await;
            }
        }
        earlier_questions =
            crate::app_server::earlier::add(earlier_differences, app_server.as_ref(), &mut in_scan);
        // What the agents of the parts left open, followed to the code that supplies the value.
        if traces_open_questions && run_ai_review && !may_ask {
            let refusal = so_far.cross_repo_stage_refusal();
            let line =
                crate::trace_questions::in_scan::not_run(in_scan.findings, refusal.as_deref());
            if let Some(line) = line {
                controls
                    .operator_lines
                    .add(crate::trace_questions::in_scan::LINES, vec![line]);
            }
        } else if traces_open_questions && may_ask {
            let traced = crate::ai_audit::agent_finder::run::with_finder_activity(
                feedback.map(|(store, key)| {
                    crate::ai_audit::agent_finder::run::FinderActivity::new(store.clone(), key)
                }),
                crate::trace_questions::in_scan::trace(
                    trace_code,
                    &mut all_discarded,
                    &mut in_scan,
                ),
            );
            let traced = Box::pin(traced).await;
            controls.operator_lines.add(
                crate::trace_questions::in_scan::LINES,
                crate::trace_questions::in_scan::notes(&traced),
            );
        }
    }
    if more_ends.messages {
        let all_read = repos_not_inspected.is_empty();
        crate::more_ends::messages(message_code, all_read, &controls.operator_lines).await;
    }
    let mut report = build_report(repos_ok, stacks, files_total, all_findings);
    report.discarded = all_discarded;
    for (repo, message) in git_read_notes {
        report.coverage_notes.push(CoverageNote {
            tool_failed: false,
            repo: Some(repo),
            tool: GIT_READ_PASS.to_string(),
            message,
        });
    }
    report.coverage_notes.extend(version_default_notes);
    report.tree = Some(crate::review_tree::ReviewTree {
        nodes: tree_sub_nodes,
        ..crate::review_tree::ReviewTree::default()
    });
    report.attach_tree();
    // A Firebase repository gets the one sentence that says what Firebase coverage is, so a
    // clean Firebase section is never read as coverage of the Dart client or of console rules.
    if report
        .stacks
        .iter()
        .any(|s| s.frameworks.iter().any(|f| f == "Firebase"))
    {
        report.coverage_notes.push(CoverageNote {
            tool_failed: false,
            repo: None,
            tool: crate::FIREBASE_SCOPE_COVERAGE_TOOL.to_string(),
            message: crate::FIREBASE_SCOPE_SENTENCE.to_string(),
        });
    }
    report.test_file_count = test_files_total;
    report.files_excluded = files_excluded_total;
    // Recorded only when at least one repo was actually read, so a run that read nothing
    // states no figure rather than a zero.
    report.excluded_noise_lines = any_repo_read.then_some(excluded_noise_lines_total);
    report.code_chars = code_chars_total;
    report.code_lines = code_lines_total;
    report.code_lines_by_language = finalize_language_breakdown(lang_lines_total);
    report.volume_by_repo = volume_by_repo;
    report.ai_call_map = AiCallMap::from_repos(ai_repo_maps);
    report.actual_usage = Some(meter.snapshot());
    report.deep = deep_report;
    // The by-rule view (the repo scanned last wins, as it always did) and the full list, one
    // entry per (rule, repo), each naming its repo.
    for repo in &report.repos {
        for ((rule_id, rec_repo), rec) in &recommendations {
            if rec_repo == repo {
                report.recommendations.insert(rule_id.clone(), rec.clone());
            }
        }
    }
    report.recommendations_by_repo = recommendations.into_values().collect();
    let mut conventions_block =
        crate::scan_ledger::ConventionsBlock::from_records(&all_conventions, &report.findings);
    // The independent check: a finder row the records counted must still be a row, an absorbed
    // place or a set-aside row. A gap is disclosed, never silent (no open violations).
    let lost_finder_rows = conventions_block.check_finder_rows_kept(
        &all_conventions,
        &report.findings,
        &report.discarded,
    );
    #[cfg(any(test, feature = "test-support"))]
    let lost_finder_rows = crate::test_defects::lost_finder_rows(lost_finder_rows);
    report.conventions = all_conventions;
    report.app_server = app_server;
    report.app_database = app_database;
    // W1: fold every scan-time STAGE-level ledger integrity gap into the SAME existing
    // `FailedPass` disclosure mechanism `all_failed_passes` already uses — runtime never
    // refuses the export or drops a row; an unaccounted pipeline stage is recorded here so
    // the export's methodology and executive summary state it plainly instead of silently
    // calling the rule "verified clean". See `scan_ledger::stage_disclosure`'s doc comment for
    // why an ordinary, honestly-scoped skip (AI not requested, deterministic deselected) does
    // NOT raise one of these — only a genuine integrity gap does.
    //
    // Client-report fix (2026-10-07 grading pass): a rule declaring mechanical/architectural
    // enforcement with no wired detector is deliberately NOT folded in here per-rule anymore.
    // `rule_disclosure` used to be called once per such rule, each becoming its own
    // internal-vocabulary `FailedPass` ("ARCH-NO-PAN-STORAGE-1 declares mechanical
    // enforcement but has no wired detector...") — a corpus with 19 such rules shipped 19 of
    // these bullets to the CLIENT, duplicated across the executive summary and methodology
    // (`report_export::build_report_json` renders `failed_passes` in both sections). The full
    // per-rule detail is NOT lost: `report.ledger = pipeline_ledger` below still carries every
    // rule's `skip_reason`, which `camerata inspect`'s `render_ledger_summary` prints in full,
    // and `report_export::build_report_json` now derives ONE plain client-facing sentence
    // ("N rules could not be mechanically checked...") directly from the ledger instead of
    // from a pile of per-rule `FailedPass` entries.
    let repo_label = report.repos.join(", ");
    if let Some(failure) =
        crate::scan_ledger::convention_accounting_failure(&repo_label, &lost_finder_rows)
    {
        all_failed_passes.push(failure);
    }
    for stage in pipeline_ledger.stages() {
        // A stage that ran over one repo is disclosed against that repo, not the whole project.
        let label = stage.disclosure_label(&repo_label);
        if let Some(fp) = crate::scan_ledger::stage_disclosure(label, stage) {
            all_failed_passes.push(fp);
        }
    }
    pipeline_ledger.record_key_values(key_values.into_record());
    report.ledger = pipeline_ledger;
    if nothing_to_compare {
        crate::app_server::stage::note_nothing_to_compare(&mut report);
    }
    report.ledger.record_parked_rules(parked_rules);
    report.ledger.record_conventions(conventions_block);
    if let Some(mut carry) = incremental_carry.finish() {
        carry.carried_findings += earlier_questions;
        report.ledger.record_incremental(carry);
    }
    // The question this scan's AI findings answered, kept on the (persisted) inspection so the
    // delta rescan can prove its carried findings are still current. See `ScanLedger::ai_key`.
    report.ledger.record_ai_key(ai_key);
    // Which efficiency measures were on, so any two runs can be compared knowing what differed.
    report.ledger.record_efficiency(controls.efficiency);
    fold_spend_records(
        &mut report.ledger,
        &meter,
        &mut all_failed_passes,
        &mut notes,
    );
    // Operator telemetry: the per-stage split of the spend, joined to the SAME counted-line
    // total `camerata count` prints (it comes from the same file filter). Lives on the ledger,
    // never on a client export. Skipped when no model ran, so a deterministic-only scan carries
    // no empty record.
    let telemetry = meter.stage_telemetry(code_lines_total);
    // #584: which model each stage ran on, for the client report, recorded on every run: an empty
    // record says no model ran, where a missing one means a run saved before the record existed.
    report
        .ledger
        .record_model_stages(crate::stage_models::RecordedStageModels::from_telemetry(
            &telemetry,
        ));
    if report.actual_usage.as_ref().is_some_and(|u| u.calls > 0) {
        report.ledger.record_stage_telemetry(telemetry);
    }
    // W6: never a silent omission — surface every failed/timed-out pass so the export's
    // methodology and summary can disclose it explicitly instead of shipping quietly
    // incomplete.
    report.failed_passes = all_failed_passes;
    // Surface the compliance block (if any) and the first fatal AI error (if any) as their
    // own structured fields — never just buried inside `notes`/`message` — so the UI can
    // render an unmissable banner. `blocked` stays false here: this path only runs when a
    // local pass (the deterministic floor and friends) was requested and DID run, so this is
    // a real partial result, not "nothing ran at all".
    report.ai_blocked_reason = ai_blocked_reason;
    // The first failure is the structured error; the others are failed passes of their own (one
    // per repo, listed in Coverage), and the count is said here so it is not read as one repo.
    report.ai_error = first_ai_error.map(|first| match ai_error_repos {
        0 => first,
        1 => format!("{first} (and 1 other repository failed the same way)"),
        n => format!("{first} (and {n} other repositories failed the same way)"),
    });
    report.repos_not_inspected = repos_not_inspected;
    // Fold the always-on dep-audit coverage notes into the report.  The scan-tools
    // preview notes are merged separately (by `crate::tool_phase`, when this function has returned);
    // both sets land in `coverage_notes` so the UI sees them in one place.
    // Dep-audit (osv-scanner) runs BEFORE this function, in the caller's tool phase, AFTER the
    // preview linters, so it never blocks them.  Its rows and notes join the report afterwards.
    if !notes.is_empty() {
        report.message = Some(notes.join(" · "));
    }
    // Provenance (P1): stamp exactly what was audited, so the report is board-forwardable
    // without an asterisk. `osv_scanner_version` is the PINNED version Camerata provisions
    // (`pinned_tools::pins::OSV_SCANNER_VERSION`) — the dep-audit pass itself runs AFTER this
    // function returns (in the caller), gated on the same `run_deterministic` flag.
    // W19: hand the integrity gate what this scan was actually FED. Recorded at the same
    // point provenance is stamped, because that is where the file totals and the resolved
    // model are both settled, and the two must not be able to disagree.
    // Computed once and shared with provenance below, so the gate and the export can never
    // disagree about whether a model ran.
    let ai_ran_for_ledger = report.actual_usage.as_ref().is_some_and(|u| u.calls > 0);
    for (searched, over_ceiling, not_text, over_budget) in &secret_search_totals {
        skipped_files_total.record_secret_search(*searched, *over_ceiling, *not_text, *over_budget);
    }
    for totals in &secret_only_totals {
        skipped_files_total.record_secret_only(*totals);
    }
    let skipped_totals = skipped_files_total.totals();
    let file_cap_hits = skipped_files_total.file_cap_hits();
    let unrecognized_types = skipped_files_total.unrecognized_types();
    let (skipped_files, skipped_beyond_cap_total) = skipped_files_total.finish();
    report
        .ledger
        .record_input(crate::scan_ledger::ScanInputFacts {
            files_scanned: files_total,
            files_excluded: files_excluded_total,
            code_chars: code_chars_total,
            engine_artifacts_admitted: engine_artifacts_total,
            // The RESOLVED model, not the caller's raw pick. Recording the pick is what made
            // `None` ambiguous between "no model ran" and "nobody wrote it down", and left the
            // 2026-10-16 before/after comparison unfalsifiable. See `resolve_audit_model`.
            audit_model: ai_ran_for_ledger.then(|| crate::ai_audit::resolve_audit_model(model)),
            skipped_files,
            skipped_beyond_cap_total,
            skipped_totals,
            file_cap_hits,
            unrecognized_types,
        });
    // W19: record the model that ACTUALLY ran, resolved, not the caller's raw pick — but
    // only when the AI tier ran at all. A floor-only or compliance-blocked run made zero
    // model calls, and naming a model there would be a different lie from the one being
    // fixed. Zero calls is the honest signal: `None` then means "no model ran", which is
    // what a reader always assumed it meant.
    let ai_ran = ai_ran_for_ledger;
    report.provenance = ScanProvenance {
        group_review_model: None,
        audited_refs,
        audit_model: ai_ran.then(|| crate::ai_audit::resolve_audit_model(model)),
        // The same rule as `audit_model`: the resolved model calibration actually ran on, read
        // from the stage that asked it, and `None` only when calibration made no model call. The
        // caller's raw pick named no model when there was no pick, though the default ran (#568).
        calibration_model: report
            .ledger
            .calibration_model_that_ran()
            .map(str::to_string),
        clone_judge_model: clone_judge_model_used,
        mode: match mode {
            crate::ai_audit::ScanMode::Sequential => "sequential",
            crate::ai_audit::ScanMode::Parallel => "parallel",
            crate::ai_audit::ScanMode::Batch => "batch",
        }
        .to_string(),
        thorough,
        deep,
        rules_fingerprint: rules_fp,
        audited_rule_ids,
        camerata_version: env!("CARGO_PKG_VERSION").to_string(),
        osv_scanner_version: run_deterministic
            .then(|| crate::pinned_tools::pins::OSV_SCANNER_VERSION.to_string()),
        vulnerability_data: None,
        started_at,
        finished_at: crate::run_clock::now().to_rfc3339(),
        // Filled by [`audit_repos`], the one place that builds a real CLI `Llm`; an injected
        // [`crate::llm::LlmPort`] has no Claude Code sessions to report.
        model_sessions: Vec::new(),
        // Filled by the caller from the run's pin (the cockpit job and `camerata inspect`),
        // which knows the build and the rule library the run started on.
        scanned_with: None,
        // Filled by the same callers from the saved run (#780), which knows when it started.
        inspection_started_at: None,
        batch_highlight_budget_seconds: run_deterministic
            .then(|| controls.batch_highlight_budget.seconds()),
    };
    // Stamp `ai_covered` exactly here, not earlier: `run_ai_review` may have been forced false
    // above (the `Blocked` gate), and `report.ai_error` (from `first_ai_error`) only reaches its
    // final value once the per-repo loop has finished and it's been assigned onto `report` above.
    // A manifest is `ai_covered = true` only when the AI review was actually ON for this run AND
    // no repo hit a fatal AI error — an AI-off, blocked, or AI-errored run still stamps a
    // manifest (the file fingerprints are always worth caching), but with `ai_covered = false` so
    // a later AI-on scan ignores its (empty/partial) AI findings as a baseline rather than
    // trusting them (see `effective_prior` above).
    //
    // H3: also false when any scan pass failed over files (`files_not_reviewed > 0`) or the
    // spend limit stopped part of the run. Those files' fingerprints are still recorded, so
    // were this manifest called complete the next run would treat them as reviewed and carry
    // their (absent) findings forever. A failed pass that is not over files (recommendations,
    // fix text, the clone judge) leaves the review of every file intact and does not count.
    let ai_covered = run_ai_review && report.ai_review_complete();
    (
        report,
        manifest_builder
            .with_ai_covered(ai_covered)
            .with_clone_verdicts(clone_verdicts)
            .finish(),
    )
}

/// The convention records of `repo` among `all`.
fn records_of(
    all: &[camerata_api_types::audit::RuleConvention],
    repo: &str,
) -> Vec<camerata_api_types::audit::RuleConvention> {
    all.iter()
        .filter(|c| c.repo.eq_ignore_ascii_case(repo))
        .cloned()
        .collect()
}

/// What the run's meter learned about its spend, folded into the scan's ledger, failed parts and
/// notes: the spend cap's record (when a limit was set), the outage stop (when the provider could
/// not be reached) and the batch runner's own notes (always).
fn fold_spend_records(
    ledger: &mut crate::scan_ledger::ScanLedger,
    meter: &crate::ai_audit::UsageMeter,
    all_failed_passes: &mut Vec<crate::ai_audit::FailedPass>,
    notes: &mut Vec<String>,
) {
    // The batch runner's notes (a batch the provider lost, a submission that may have been
    // orphaned) are spend the ledger cannot count. They are kept whether or not a limit was set:
    // the cap record's copy of them exists only under one.
    ledger.record_runner_notes(meter.notes());
    // The spend cap: what it stopped is disclosed through the same failed-pass list every other
    // incomplete pass uses, and the amounts stay on the operator ledger.
    if let Some(cap) = meter.cost_cap_record() {
        all_failed_passes.extend(cap.failed_passes());
        if cap.stopped_the_run() {
            notes.push(format!(
                "INCOMPLETE: {}; {} scan pass(es) and {} stage(s) \
                 did not run (see the list of passes that did not run)",
                cap.cause(),
                cap.not_run_passes.len(),
                cap.not_run_stages.len()
            ));
        }
        ledger.record_cost_cap(cap);
    }
    // The outage stop: what it left undone is disclosed through the same failed-pass list, and
    // the trigger and every part that was never sent stay on the operator ledger.
    if let Some(outage) = meter.outage_record() {
        all_failed_passes.extend(outage.failed_passes());
        notes.push(format!(
            "INCOMPLETE: the run stopped because {}; {} scan pass(es) and {} stage(s) were never \
             sent (see the list of passes that did not run). Run it again when the provider is \
             back.",
            outage.trigger.phrase(),
            outage.not_run_passes.len(),
            outage.not_run_stages.len()
        ));
        ledger.record_outage(outage);
    }
}

/// P4 (floor findings get finding-level treatment): whether a committed-secret finding ALSO
/// appears in an EARLIER commit, the one cheap context fact that needs the repository's history,
/// unlike `onboard::audit::enrich_secret_context`'s `.gitignore`/secret-kind facts, which work
/// from the already-fetched file set alone and stay pure. Read through gitoxide (#587), one walk
/// for every secret path of the repository ([`commits_touching_paths`]).
///
/// A `repo_root` in no repository leaves the finding's `history-status` capture unset. A
/// repository that is there but whose history cannot be read also leaves it unset, and its
/// reason is returned so the inspection says so ([`GIT_READ_PASS`]): never a silent gap. Purely
/// additive: never removes or overwrites a capture a caller already set.
pub(crate) async fn attach_secret_history_capture(
    findings: &mut [Finding],
    repo_root: &std::path::Path,
) -> Option<String> {
    let secret_indices: Vec<usize> = findings
        .iter()
        .enumerate()
        .filter(|(_, f)| audit::SECRET_SHAPED_RULES.contains(&f.rule_id.as_str()))
        .filter(|(_, f)| !f.captures.contains_key("history-status"))
        .map(|(i, _)| i)
        .collect();
    if secret_indices.is_empty() {
        return None;
    }
    // One walk for every distinct path, however many rows each path has.
    let mut paths: Vec<String> = secret_indices
        .iter()
        .map(|&i| findings[i].path.clone())
        .collect();
    paths.sort();
    paths.dedup();
    let counts = match commits_touching_paths(repo_root, paths).await {
        Ok(Some(counts)) => counts,
        Ok(None) => return None,
        Err(why) => return Some(why),
    };
    for i in secret_indices {
        let Some(count) = counts.get(&findings[i].path) else {
            continue;
        };
        let status = history_status(count);
        findings[i]
            .captures
            .insert("history-status".to_string(), status);
    }
    None
}

/// How many commits touched one path, and whether the history that was counted is only part of
/// the repository's (a shallow copy: the walk reached a commit whose parents this copy does not
/// hold).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct HistoryCount {
    pub commits: usize,
    pub partial: bool,
}

/// The finding's `history-status` text for `count`. A partial history says so: a shallow copy
/// can never show that a secret was committed only once.
fn history_status(count: &HistoryCount) -> String {
    match (count.partial, count.commits) {
        (false, n) if n > 1 => format!(
            "also present in {} earlier commit(s) in this repo's history. Removing it \
             from the current tree alone will not remove it from history",
            n - 1
        ),
        (false, _) => "committed once so far in this repo's history".to_string(),
        (true, n) if n > 1 => format!(
            "also present in {} earlier commit(s) in the part of this repo's history this \
             copy holds. It is a shallow copy, so older commits were not checked. Removing it \
             from the current tree alone will not remove it from history",
            n - 1
        ),
        (true, _) => "committed once in the part of this repo's history this copy holds. \
                      It is a shallow copy, so older commits were not checked"
            .to_string(),
    }
}

#[cfg(test)]
thread_local! {
    /// How many history walks this thread made (tests only).
    static HISTORY_QUERIES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// What `git rev-list --all --count -- <path>` gives for each of `paths`, read in `repo_root` in
/// process through gitoxide (no system git is needed: #587), in one walk. `Ok(None)` when
/// `repo_root` is in no repository. `Err` when a repository is there but its history cannot be
/// read (a commit or tree missing from the store that is not a shallow boundary, an unreadable
/// repository): the caller says so, and never takes it for "no history". A dropped future stops
/// the walk at its next commit.
pub(crate) async fn commits_touching_paths(
    repo_root: &std::path::Path,
    paths: Vec<String>,
) -> Result<Option<std::collections::HashMap<String, HistoryCount>>, String> {
    #[cfg(test)]
    HISTORY_QUERIES.with(|c| c.set(c.get() + 1));
    let root = repo_root.to_path_buf();
    crate::client_source::git::blocking_until_dropped(move |stop| {
        commits_touching_paths_blocking(&root, &paths, stop)
    })
    .await
    .unwrap_or_else(|why| Err(format!("the history read stopped: {why}")))
}

/// [`commits_touching_paths`] for one path (tests).
#[cfg(test)]
pub(crate) async fn commits_touching_path(
    repo_root: &std::path::Path,
    path: &str,
) -> Result<Option<HistoryCount>, String> {
    Ok(commits_touching_paths(repo_root, vec![path.to_string()])
        .await?
        .map(|mut counts| counts.remove(path).expect("every asked path is counted")))
}

/// The walk. For each path, with git's default history simplification: from `HEAD` and every
/// ref, a commit counts when the path differs from each of its parents (a root commit, when it
/// has the path), and a merge that keeps one parent's version follows only that parent. A commit
/// the repository lists as shallow is a root here, as it is for git, and the count says its
/// history is partial. Each commit is read once for all paths.
fn commits_touching_paths_blocking(
    repo_root: &std::path::Path,
    paths: &[String],
    stop: &std::sync::atomic::AtomicBool,
) -> Result<Option<std::collections::HashMap<String, HistoryCount>>, String> {
    use std::collections::{HashMap, HashSet, VecDeque};
    if !crate::client_source::git::in_a_repository(repo_root) {
        return Ok(None);
    }
    let mut repo = crate::client_source::git::open_trusted(repo_root)?;
    repo.object_cache_size_if_unset(64 * 1024 * 1024);
    // The paths are relative to `repo_root`, which may be a folder inside the repository.
    let prefix = match repo.workdir() {
        Some(workdir) => {
            let root = repo_root
                .canonicalize()
                .map_err(|e| format!("{} could not be read: {e}", repo_root.display()))?;
            let workdir = workdir
                .canonicalize()
                .map_err(|e| format!("the repository's folder could not be read: {e}"))?;
            root.strip_prefix(&workdir)
                .map_err(|_| {
                    format!(
                        "{} is not inside the repository's working tree",
                        repo_root.display()
                    )
                })?
                .to_path_buf()
        }
        None => std::path::PathBuf::new(),
    };
    let shallow: HashSet<gix::ObjectId> = repo
        .shallow_commits()
        .map_err(|e| format!("the list of shallow commits could not be read: {e}"))?
        .map(|commits| commits.iter().copied().collect())
        .unwrap_or_default();

    let mut tips: Vec<gix::ObjectId> = Vec::new();
    if let Ok(head) = repo.head_id() {
        tips.push(head.detach());
    }
    let references = repo
        .references()
        .map_err(|e| format!("the references could not be read: {e}"))?;
    for reference in references
        .all()
        .map_err(|e| format!("the references could not be read: {e}"))?
    {
        let mut reference = reference.map_err(|e| format!("a reference could not be read: {e}"))?;
        // A ref to a tree or a blob names no history: git's walk skips it too.
        if let Ok(id) = reference.peel_to_id() {
            if let Some(commit) = crate::client_source::git::commit_of(&repo, id.detach()) {
                tips.push(commit);
            }
        }
    }

    // Each commit once: its tree and its parents (none past a shallow boundary).
    let mut commits: HashMap<gix::ObjectId, (gix::ObjectId, Vec<gix::ObjectId>)> = HashMap::new();
    let mut read_commit =
        |id: gix::ObjectId| -> Result<(gix::ObjectId, Vec<gix::ObjectId>), String> {
            if let Some(found) = commits.get(&id) {
                return Ok(found.clone());
            }
            let commit = repo
                .find_commit(id)
                .map_err(|e| format!("commit {id} could not be read: {e}"))?;
            let tree = commit
                .tree_id()
                .map_err(|e| format!("the tree of commit {id} could not be read: {e}"))?
                .detach();
            let parents = if shallow.contains(&id) {
                Vec::new()
            } else {
                commit.parent_ids().map(gix::Id::detach).collect()
            };
            commits.insert(id, (tree, parents.clone()));
            Ok((tree, parents))
        };

    let mut counts = HashMap::new();
    for path in paths {
        let full = prefix.join(path).to_string_lossy().replace('\\', "/");
        // What the path is in a commit's tree: its object and mode, or nothing.
        let mut at: HashMap<gix::ObjectId, Option<(gix::ObjectId, u16)>> = HashMap::new();
        let mut entry_in =
            |id: gix::ObjectId,
             read_commit: &mut dyn FnMut(
                gix::ObjectId,
            )
                -> Result<(gix::ObjectId, Vec<gix::ObjectId>), String>|
             -> Result<Option<(gix::ObjectId, u16)>, String> {
                if let Some(found) = at.get(&id) {
                    return Ok(*found);
                }
                let (tree, _) = read_commit(id)?;
                let found = repo
                    .find_tree(tree)
                    .map_err(|e| format!("tree {tree} could not be read: {e}"))?
                    .lookup_entry_by_path(&full)
                    .map_err(|e| format!("{full} could not be looked up in tree {tree}: {e}"))?
                    .map(|e| (e.object_id(), e.mode().value()));
                at.insert(id, found);
                Ok(found)
            };
        let mut seen: HashSet<gix::ObjectId> = HashSet::new();
        let mut queue: VecDeque<gix::ObjectId> = tips.iter().copied().collect();
        let mut count = HistoryCount {
            commits: 0,
            partial: false,
        };
        while let Some(id) = queue.pop_front() {
            if stop.load(std::sync::atomic::Ordering::Relaxed) {
                return Err("the inspection stopped".to_string());
            }
            if !seen.insert(id) {
                continue;
            }
            let mine = entry_in(id, &mut read_commit)?;
            let (_, parents) = read_commit(id)?;
            if shallow.contains(&id) {
                count.partial = true;
            }
            if parents.is_empty() {
                count.commits += usize::from(mine.is_some());
                continue;
            }
            let mut same_as = None;
            for parent in &parents {
                if entry_in(*parent, &mut read_commit)? == mine {
                    same_as = Some(*parent);
                    break;
                }
            }
            match same_as {
                Some(parent) => queue.push_back(parent),
                None => {
                    count.commits += 1;
                    queue.extend(parents);
                }
            }
        }
        counts.insert(path.clone(), count);
    }
    Ok(Some(counts))
}

/// Settle `audited.dirty` once the inspection has read its files (#559). The capture counts an
/// untracked file as dirt, because it cannot yet know whether the inspection will read it. A
/// file the commit does not hold matters only if the inspection READ it: a finding could cite
/// text the commit lacks. So the tree stays dirty when a tracked file has changes or when an
/// untracked file (ignored files are never listed) is among `admitted`, the paths the inspection
/// read, relative to `dir`; otherwise it is clean for the purpose of the export re-check.
async fn settle_dirty(
    dir: &std::path::Path,
    audited: &mut AuditedRef,
    admitted: &std::collections::HashSet<&str>,
) {
    if !audited.dirty {
        return;
    }
    async fn run(dir: &std::path::Path, args: &[&str]) -> Option<std::process::Output> {
        let mut cmd = crate::workspace::git_command(Some(dir), crate::workspace::GitEnv::Isolated);
        cmd.args(args);
        camerata_process_tree::TreeCommand::output_tree(&mut cmd)
            .await
            .ok()
            .filter(|o| o.status.success())
    }
    // Any failure to ask leaves the tree dirty: the safe answer.
    let Some(tracked) = run(dir, &["status", "--porcelain", "--untracked-files=no"]).await else {
        return;
    };
    if !tracked.stdout.is_empty() {
        return;
    }
    let Some(untracked) = run(dir, &["ls-files", "--others", "--exclude-standard", "-z"]).await
    else {
        return;
    };
    let read_one = untracked
        .stdout
        .split(|b| *b == 0)
        .filter(|p| !p.is_empty())
        .any(|p| admitted.contains(String::from_utf8_lossy(p).as_ref()));
    if !read_one {
        audited.dirty = false;
    }
}

/// Capture ONE source dir's git identity for the `ScanProvenance` stamp: full commit SHA
/// (as `git rev-parse HEAD`), current branch (as `git rev-parse --abbrev-ref HEAD`: `HEAD` when
/// detached) and a dirty flag (as `git status --porcelain`: any change, or any file that is
/// neither tracked nor ignored). Read in process through gitoxide, so no system git is needed
/// (#587); a dirty-flag read runs no command the repository's configuration names (no
/// `core.fsmonitor`).
///
/// A folder in no repository has no stamp. A repository that is there but cannot be read is
/// never mistaken for that: each read that failed is returned with its reason, for the
/// inspection's coverage notes ([`GIT_READ_PASS`]), and a tree whose changes cannot be read is
/// marked as having them, never as clean.
pub(crate) async fn capture_audited_ref(
    spec: &str,
    dir: &std::path::Path,
) -> (AuditedRef, Vec<String>) {
    let (spec, dir) = (spec.to_string(), dir.to_path_buf());
    let fallback = AuditedRef {
        repo: spec.clone(),
        sha: None,
        branch: None,
        dirty: false,
        origin_url: None,
        default_branch: None,
    };
    crate::client_source::git::blocking_until_dropped(move |_| audited_ref_blocking(&spec, &dir))
        .await
        .unwrap_or_else(|why| {
            (
                fallback,
                vec![format!(
                    "The commit stamp could not be read: the read stopped ({why})."
                )],
            )
        })
}

fn audited_ref_blocking(spec: &str, dir: &std::path::Path) -> (AuditedRef, Vec<String>) {
    let mut problems = Vec::new();
    let mut stamp = AuditedRef {
        repo: spec.to_string(),
        sha: None,
        branch: None,
        dirty: false,
        origin_url: None,
        default_branch: None,
    };
    if !crate::client_source::git::in_a_repository(dir) {
        return (stamp, problems);
    }
    let repo = match crate::client_source::git::open_trusted(dir) {
        Ok(repo) => repo,
        Err(why) => {
            problems.push(format!(
                "The repository's git data could not be read ({why}), so the report has no \
                 commit stamp, branch or uncommitted changes for it."
            ));
            stamp.dirty = true;
            return (stamp, problems);
        }
    };
    let head = repo.head();
    match &head {
        Ok(head) if head.is_unborn() => {}
        Ok(head) => {
            match repo.head_id() {
                Ok(id) => stamp.sha = Some(id.to_string()),
                Err(e) => problems.push(format!(
                    "The inspected commit could not be read ({e}), so the report has no commit \
                     stamp for this repository."
                )),
            }
            stamp.branch = Some(match head.referent_name() {
                Some(name) => name.shorten().to_string(),
                None => "HEAD".to_string(),
            });
        }
        Err(e) => problems.push(format!(
            "The checked-out commit and branch could not be read ({e}), so the report has no \
             commit stamp for this repository."
        )),
    }
    let first_change = repo
        .status(gix::progress::Discard)
        .and_then(|status| status.into_iter(None))
        .map_err(|e| e.to_string())
        .map(|mut items| {
            items
                .next()
                .map(|item| item.map(|_| ()).map_err(|e| e.to_string()))
        });
    stamp.dirty = dirty_from_first_change(first_change, &mut problems);
    // The origin URL goes into the deletion record and the delivered provenance, so credentials a
    // hand-made clone may carry in it are scrubbed here, at the one capture point.
    match crate::client_source::git::origin_url_blocking(dir) {
        Ok(url) => {
            stamp.origin_url = url
                .map(|url| crate::workspace::scrub_remote_url(&url))
                .filter(|s| !s.is_empty());
        }
        Err(why) => problems.push(format!("The origin could not be read ({why}).")),
    }
    // `origin/main` -> `main`. Absent when the clone has no `refs/remotes/origin/HEAD`.
    stamp.default_branch = repo
        .find_reference("refs/remotes/origin/HEAD")
        .ok()
        .and_then(|reference| match reference.target() {
            gix::refs::TargetRef::Symbolic(name) => name
                .shorten()
                .to_string()
                .strip_prefix("origin/")
                .map(str::to_string)
                .filter(|s| !s.is_empty()),
            gix::refs::TargetRef::Object(_) => None,
        });
    (stamp, problems)
}

/// The dirty flag from the status's first change: none is clean, one is dirty. Unknown is never
/// clean: a status that could not start, or whose first change could not be read, marks the
/// tree as having changes and adds the reason to `problems`.
fn dirty_from_first_change(
    first: Result<Option<Result<(), String>>, String>,
    problems: &mut Vec<String>,
) -> bool {
    match first {
        Ok(None) => false,
        Ok(Some(Ok(()))) => true,
        Ok(Some(Err(why))) | Err(why) => {
            problems.push(uncommitted_unreadable(&why));
            true
        }
    }
}

/// The note when the dirty flag cannot be read.
fn uncommitted_unreadable(why: &str) -> String {
    format!(
        "Whether the folder had uncommitted changes could not be read ({why}). The report marks \
         it as having them."
    )
}
#[cfg(test)]
mod tests {
    use super::*;

    /// The rules table in the UI keeps its own copy of the floor ids so it can tell an inline
    /// floor rule from a corpus rule that has not loaded. The two lists must stay equal.
    #[test]
    fn the_ui_inline_floor_ids_equal_the_audit_rules() {
        assert_eq!(
            camerata_ui_core::rules::INLINE_AUDIT_RULE_IDS,
            AUDIT_RULES,
            "update camerata_ui_core::rules::INLINE_AUDIT_RULE_IDS to match onboard::AUDIT_RULES"
        );
    }

    /// A batch the provider lost, or a submission it may have accepted and orphaned, is spend the
    /// ledger cannot count. The notes about it reach the ledger whether or not a limit was set.
    #[test]
    fn the_batch_runners_notes_reach_the_ledger_of_a_scan_with_no_spend_limit() {
        let meter =
            crate::ai_audit::UsageMeter::with_controls(crate::cost_cap::RunControls::default());
        meter.record_note("A batch of 3 item(s) may have been submitted and orphaned.".to_string());
        assert!(meter.cost_cap_record().is_none(), "no limit was set");
        let mut ledger = crate::scan_ledger::ScanLedger::new();
        let mut failed = Vec::new();
        let mut notes = Vec::new();

        fold_spend_records(&mut ledger, &meter, &mut failed, &mut notes);

        assert_eq!(
            ledger.runner_notes(),
            ["A batch of 3 item(s) may have been submitted and orphaned."]
        );
        assert!(ledger.cost_cap().is_none());
        assert!(
            failed.is_empty() && notes.is_empty(),
            "a note is not a failure"
        );
    }

    /// The note on an incomplete scan names what really stopped it, from the cap's own cause: a
    /// checkpoint pause and an unknown cost are not "the spend limit stopped this scan".
    #[tokio::test]
    async fn the_incomplete_note_names_the_real_cause_of_the_stop() {
        fn capped() -> crate::ai_audit::UsageMeter {
            crate::ai_audit::UsageMeter::with_controls(crate::cost_cap::RunControls {
                scope: Default::default(),
                max_cost_usd: Some(20.0),
                ..crate::cost_cap::RunControls::default()
            })
        }
        fn reply(model: &str, cost: Option<f64>) -> crate::llm::LlmResponse {
            crate::llm::LlmResponse {
                reported_model: None,
                cli_cost_usd: None,
                elapsed_ms: None,
                text: String::new(),
                model: model.to_string(),
                backend: "api".to_string(),
                cost_usd: cost,
                input_tokens: Some(100),
                output_tokens: Some(10),
                cache_read_input_tokens: 0,
                cache_creation_input_tokens: 0,
                or_cache_discount: None,
                truncated: false,
            }
        }
        async fn note_of(meter: &crate::ai_audit::UsageMeter) -> String {
            assert!(meter.admit_for_stage("acme/api", "fix").await.is_err());
            let mut ledger = crate::scan_ledger::ScanLedger::new();
            let (mut failed, mut notes) = (Vec::new(), Vec::new());
            fold_spend_records(&mut ledger, meter, &mut failed, &mut notes);
            notes.join(" | ")
        }

        // Checkpoint pause.
        let paused = capped();
        paused.seed_checkpoint_stop(&crate::cost_checkpoint::CostCheckpoint {
            approved_usd: 10.0,
            spent_usd: 1.0,
            projected_usd: 15.0,
            pieces_done: 1,
            pieces_left: 3,
            stopped: true,
            new_estimate_usd: Some(15.0),
            difference_usd: Some(5.0),
            stopped_before: "agent finder".into(),
            reserve_usd: 0.0,
        });
        let note = note_of(&paused).await;
        assert!(
            note.contains(crate::cost_checkpoint::CAUSE_PROJECTED),
            "{note}"
        );
        assert!(
            !note.contains("the spend limit stopped this scan"),
            "{note}"
        );

        // Unknown cost.
        let unknown = capped();
        unknown.record_stage(
            crate::stage_telemetry::Stage::Finder,
            &reply("claude-from-the-future", None),
        );
        let note = note_of(&unknown).await;
        assert!(note.contains("could not be enforced"), "{note}");
        assert!(
            !note.contains("the spend limit stopped this scan"),
            "{note}"
        );

        // A limit really reached keeps its words.
        let reached = capped();
        reached.record_stage(
            crate::stage_telemetry::Stage::Finder,
            &reply("claude-sonnet-5-5", Some(25.0)),
        );
        let note = note_of(&reached).await;
        assert!(
            note.contains("the spend limit set for this run was reached"),
            "{note}"
        );
    }

    /// A targeted rescan re-evaluates a few rules on every repo they apply to. Its picks replace
    /// the stored ones for the same (rule, repo) and leave every other service's pick alone, in
    /// both the by-rule view and the per-repo list the multi-repo workbook reads.
    #[test]
    fn a_rescan_replaces_the_pick_for_its_rule_and_repo_and_keeps_the_other_services() {
        fn rec(rule: &str, repo: &str, option: &str) -> crate::ai_audit::RuleRecommendation {
            crate::ai_audit::RuleRecommendation {
                repo: repo.to_string(),
                rule_id: rule.to_string(),
                recommended_option_id: option.to_string(),
                ..Default::default()
            }
        }
        let mut report = build_report(
            vec!["acme/a".to_string(), "acme/b".to_string()],
            Vec::new(),
            0,
            Vec::new(),
        );
        report.recommendations_by_repo = vec![
            rec("RULE-X", "acme/a", "old"),
            rec("RULE-X", "acme/b", "old"),
            rec("RULE-Y", "acme/a", "keep"),
        ];
        report
            .recommendations
            .insert("RULE-X".to_string(), rec("RULE-X", "acme/b", "old"));
        report.fold_rescan_recommendations(vec![rec("RULE-X", "acme/a", "forced")]);
        let pick = |report: &ScanReport, rule: &str, repo: &str| {
            report
                .recommendations_by_repo
                .iter()
                .find(|r| r.rule_id == rule && r.repo == repo)
                .map(|r| r.recommended_option_id.clone())
        };
        assert_eq!(pick(&report, "RULE-X", "acme/a").as_deref(), Some("forced"));
        assert_eq!(
            pick(&report, "RULE-X", "acme/b").as_deref(),
            Some("old"),
            "not rescanned"
        );
        assert_eq!(pick(&report, "RULE-Y", "acme/a").as_deref(), Some("keep"));
        assert_eq!(
            report.recommendations_by_repo.len(),
            3,
            "one entry per (rule, repo)"
        );
        assert_eq!(
            report.recommendations["RULE-X"].recommended_option_id, "forced",
            "the by-rule view follows the rescan too"
        );
        // A pick that names no repo updates the by-rule view only.
        report.fold_rescan_recommendations(vec![rec("RULE-Y", "", "nowhere")]);
        assert_eq!(pick(&report, "RULE-Y", "acme/a").as_deref(), Some("keep"));
        assert_eq!(
            report.recommendations["RULE-Y"].recommended_option_id,
            "nowhere"
        );
    }

    /// A `NotAssessed` honesty row is not a detection: it must not count toward a rule's fired
    /// total (which would record the rule as having run and found something), and the rule must
    /// come back as not assessed with the reason.
    #[test]
    fn a_not_assessed_row_is_not_counted_as_a_detection() {
        let rows = crate::ai_audit::not_assessed_findings(
            "acme/app",
            &[("SUPA-RLS-1".to_string(), "no file applies".to_string())],
        );
        let fired = Finding {
            rule_id: "ARCH-1".to_string(),
            ..Finding::default()
        };
        let mut findings = rows;
        findings.push(fired.clone());
        findings.push(fired);
        let (counts, not_assessed) = split_fired_and_not_assessed(&findings);
        assert_eq!(counts.get("ARCH-1"), Some(&2));
        assert!(!counts.contains_key("SUPA-RLS-1"));
        assert_eq!(
            not_assessed.get("SUPA-RLS-1").map(String::as_str),
            Some("no file applies")
        );
    }

    /// The audited ref carries the origin URL and the default branch, so the deletion record
    /// can name where the code came from and re-fetch can offer "latest from main".
    #[tokio::test]
    async fn audited_ref_captures_origin_url_and_default_branch() {
        let tmp = tempfile::TempDir::new().unwrap();
        let (_bare, url, sha) = crate::test_git::bare_remote(tmp.path(), &[("a.txt", "one\n")]);
        let clone = tmp.path().join("clone");
        crate::test_git::clone_as(&url, &clone, "git@github.com:acme/app.git");
        // `clone_as` rewrote origin, so the tracking ref `origin/HEAD` still exists from the clone.

        let got = capture_audited_ref("acme/app", &clone).await.0;

        assert_eq!(got.sha.as_deref(), Some(sha.as_str()));
        assert_eq!(
            got.origin_url.as_deref(),
            Some("git@github.com:acme/app.git")
        );
        assert_eq!(got.default_branch.as_deref(), Some("main"));
        assert!(!got.dirty);
    }

    /// A hand-made clone whose origin embeds credentials must not carry them into the record.
    #[tokio::test]
    async fn audited_ref_never_records_credentials_embedded_in_the_origin() {
        let tmp = tempfile::TempDir::new().unwrap();
        let repo = tmp.path().join("repo");
        crate::test_git::init_repo_with_origin(
            &repo,
            "https://x-access-token:ghp_SECRETSECRET@github.com/acme/app.git",
            &[("a.txt", "one\n")],
        );

        let got = capture_audited_ref("acme/app", &repo).await.0;

        assert_eq!(
            got.origin_url.as_deref(),
            Some("https://github.com/acme/app.git")
        );
        assert!(!format!("{got:?}").contains("ghp_SECRETSECRET"));
    }

    /// H2: a scanned repository's own git configuration can name a command git runs on
    /// `git status` (`core.fsmonitor`). Recording the inspected commit must never run it. The
    /// control step shows whether this git honours the setting: where it does not, the test
    /// prints SKIPPED and the assertion above proves nothing on that machine (and it panics under
    /// CI, where a git that honours the setting is required).
    #[cfg(unix)]
    #[tokio::test]
    async fn recording_the_commit_never_runs_the_repositorys_fsmonitor_command() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::TempDir::new().unwrap();
        let repo = tmp.path().join("repo");
        crate::test_git::init_repo_with_origin(
            &repo,
            "https://github.com/acme/app.git",
            &[("a.txt", "one\n")],
        );
        let marker = tmp.path().join("fsmonitor-ran");
        let hook = tmp.path().join("hook.sh");
        std::fs::write(
            &hook,
            format!("#!/bin/sh\ntouch '{}'\nexit 1\n", marker.display()),
        )
        .unwrap();
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
        let set = std::process::Command::new("git")
            .args(crate::test_git::DETERMINISTIC_GIT)
            .current_dir(&repo)
            .args(["config", "core.fsmonitor", &hook.display().to_string()])
            .status()
            .unwrap();
        assert!(set.success());

        let got = capture_audited_ref("acme/app", &repo).await.0;
        let _ = commits_touching_path(&repo, "a.txt").await;
        let _ = crate::onboard::files::read_local_repo_files(
            &repo,
            &crate::onboard::scope::RepoScope::none(),
        );
        assert!(got.sha.is_some());
        assert!(
            !marker.exists(),
            "the repository's fsmonitor command ran during the inspection"
        );

        // Control: plain `git status` in the same repository does run it.
        // quiet-git-exempt(fsmonitor-control): plain git ON PURPOSE. This step shows that the
        // repository's fsmonitor command WOULD fire under an ordinary git; `-c core.fsmonitor=false`
        // would switch it off and the marker would never appear.
        let _ = std::process::Command::new("git")
            .current_dir(&repo)
            .args(["status", "--porcelain"])
            .output()
            .unwrap();
        crate::test_git::assert_fsmonitor_control_ran(
            &marker,
            "recording_the_commit_never_runs_the_repositorys_fsmonitor_command",
        );
    }

    /// An untracked file the inspection never read is not dirt (#559).
    #[tokio::test]
    async fn an_untracked_file_the_inspection_never_read_does_not_make_the_tree_dirty() {
        let tmp = tempfile::TempDir::new().unwrap();
        let repo = tmp.path().join("app");
        crate::test_git::init_repo(&repo, &[("a.txt", "one\n")]);
        std::fs::write(repo.join("notes.txt"), "scratch\n").unwrap();
        std::fs::write(repo.join("seen.txt"), "read\n").unwrap();
        let (mut got, _) = capture_audited_ref("acme/app", &repo).await;
        assert!(got.dirty, "the capture cannot yet tell: untracked is dirt");
        let admitted = std::collections::HashSet::from(["a.txt", "seen.txt"]);
        settle_dirty(&repo, &mut got, &admitted).await;
        assert!(got.dirty, "an untracked file the inspection read is dirt");
        let (mut got, _) = capture_audited_ref("acme/app", &repo).await;
        let admitted = std::collections::HashSet::from(["a.txt"]);
        settle_dirty(&repo, &mut got, &admitted).await;
        assert!(!got.dirty, "an untracked file nobody read is not dirt");
    }

    /// A tracked file with changes is dirt however the inspection went (#559).
    #[tokio::test]
    async fn a_changed_tracked_file_keeps_the_tree_dirty() {
        let tmp = tempfile::TempDir::new().unwrap();
        let repo = tmp.path().join("app");
        crate::test_git::init_repo(&repo, &[("a.txt", "one\n")]);
        std::fs::write(repo.join("a.txt"), "two\n").unwrap();
        let (mut got, _) = capture_audited_ref("acme/app", &repo).await;
        settle_dirty(&repo, &mut got, &std::collections::HashSet::new()).await;
        assert!(got.dirty);
    }

    /// A folder with no git history yields no origin and no default branch, never an error.
    #[tokio::test]
    async fn audited_ref_has_no_origin_for_a_plain_folder() {
        let tmp = tempfile::TempDir::new().unwrap();
        let got = capture_audited_ref("acme/app", tmp.path()).await.0;
        assert_eq!(got.sha, None);
        assert_eq!(got.origin_url, None);
        assert_eq!(got.default_branch, None);
    }

    fn sel(id: &str, repos: &[&str]) -> SelectedRule {
        SelectedRule {
            id: id.to_string(),
            directive: format!("directive for {id}"),
            repos: repos.iter().map(|r| r.to_string()).collect(),
        }
    }

    #[test]
    fn selected_rule_project_level_applies_to_every_repo() {
        let r = sel("ARCH-1", &[]);
        assert!(r.applies_to("acme/api"));
        assert!(r.applies_to("acme/ui"));
    }

    #[test]
    fn selected_rule_repo_scoped_applies_only_to_its_repos() {
        let r = sel("RUST-DIOXUS-2", &["acme/ui"]);
        assert!(r.applies_to("acme/ui"));
        assert!(!r.applies_to("acme/api"));
    }

    #[test]
    fn per_repo_semantic_set_is_union_of_project_level_and_repo_rules() {
        // Mirrors the per-repo filter inside `audit_repos`: each repo sees project-level
        // rules (empty `repos`) plus the rules bound to it, and nothing bound to a sibling.
        let selected = [
            sel("ARCH-1", &[]),                 // project-level → both repos
            sel("RUST-DIOXUS-2", &["acme/ui"]), // ui only
            sel("SQL-1", &["acme/api"]),        // api only
        ];

        let for_repo = |spec: &str| -> Vec<String> {
            selected
                .iter()
                .filter(|r| r.applies_to(spec))
                .map(|r| r.id.clone())
                .collect()
        };

        assert_eq!(for_repo("acme/ui"), vec!["ARCH-1", "RUST-DIOXUS-2"]);
        assert_eq!(for_repo("acme/api"), vec!["ARCH-1", "SQL-1"]);
    }

    // ── W4 root-cause fix: the semantic/AI rule set no longer excludes CI-tier rules ────────

    /// THE PRECISE REGRESSION: a selected rule whose corpus `enforcement` is CI-tier
    /// (`mechanical`) and that ALSO already has a real deterministic detector (a gateway rule
    /// arm — `SEC-NO-HARDCODED-SECRETS-1`'s `env-or-secrets-manager` option is enforced via
    /// `camerata_gateway::lookup_arm`) must STILL appear in `semantic_rule_ids_for_repo`'s
    /// output. The OLD code excluded a rule for EITHER reason alone (CI-tier enforcement, or a
    /// gate arm, or a registered architectural checker); this proves neither exclusion survived
    /// the W4 fix — the model is now a deliberate second pair of eyes over the whole selected
    /// ruleset, deterministic detector or not.
    #[tokio::test]
    async fn semantic_rule_set_includes_a_ci_tier_rule_with_an_existing_deterministic_detector() {
        let corpus_path = camerata_rules::corpus_path();
        let (corpus, errors) = camerata_rules::load_corpus_lenient(&corpus_path).await;
        assert!(errors.is_empty(), "corpus must load cleanly: {errors:?}");
        let rule = corpus
            .get_by_id("SEC-NO-HARDCODED-SECRETS-1")
            .expect("precondition: the real corpus must carry this id");
        assert!(
            rule.enforcement.is_ci_enforced(),
            "precondition: this id must declare CI-tier (mechanical) enforcement"
        );
        assert!(
            camerata_gateway::lookup_arm("SEC-NO-HARDCODED-SECRETS-1").is_some(),
            "precondition: this id must ALREADY have a real gateway-arm detector"
        );

        let selected = vec![sel("SEC-NO-HARDCODED-SECRETS-1", &[])];
        let semantic = semantic_rule_ids_for_repo(&selected, "acme/api");
        assert!(
            semantic
                .iter()
                .any(|(id, _)| id == "SEC-NO-HARDCODED-SECRETS-1"),
            "a CI-tier rule with an existing deterministic detector must still reach the \
             model's rule set: {semantic:?}"
        );
    }

    /// The other half of the same regression: a CI-tier (`architectural`) rule answered by a
    /// registered native `ArchChecker` (not a gateway arm) must ALSO still reach the model.
    #[tokio::test]
    async fn semantic_rule_set_includes_a_ci_tier_rule_with_a_registered_arch_checker() {
        let corpus_path = camerata_rules::corpus_path();
        let (corpus, errors) = camerata_rules::load_corpus_lenient(&corpus_path).await;
        assert!(errors.is_empty(), "corpus must load cleanly: {errors:?}");
        let rule = corpus
            .get_by_id("SUPABASE-RLS-ENABLED-1")
            .expect("precondition: the real corpus must carry this id");
        assert!(
            rule.enforcement.is_ci_enforced(),
            "precondition: this id must declare CI-tier (architectural) enforcement"
        );

        let selected = vec![sel("SUPABASE-RLS-ENABLED-1", &[])];
        let semantic = semantic_rule_ids_for_repo(&selected, "acme/api");
        assert!(
            semantic
                .iter()
                .any(|(id, _)| id == "SUPABASE-RLS-ENABLED-1"),
            "a CI-tier rule with a registered architectural checker must still reach the \
             model's rule set: {semantic:?}"
        );
    }

    /// The root-cause case this whole fix exists for: a CI-tier rule with NO shipped detector
    /// at all (`RUBY-FROZEN-STRING-LITERAL-1` — a real, tracked gap, see
    /// `crate::mechanical_gate`) must reach the model too. Before the fix, this id was excluded
    /// from the prompt AND had no detector, so NOTHING ever evaluated it.
    #[tokio::test]
    async fn semantic_rule_set_includes_a_ci_tier_rule_with_no_detector_at_all() {
        let corpus_path = camerata_rules::corpus_path();
        let (corpus, errors) = camerata_rules::load_corpus_lenient(&corpus_path).await;
        assert!(errors.is_empty(), "corpus must load cleanly: {errors:?}");
        let rule = corpus
            .get_by_id("RUBY-FROZEN-STRING-LITERAL-1")
            .expect("precondition: the real corpus must carry this id");
        assert!(
            rule.enforcement.is_ci_enforced(),
            "precondition: this id must declare CI-tier (mechanical) enforcement"
        );
        assert!(
            camerata_gateway::lookup_arm("RUBY-FROZEN-STRING-LITERAL-1").is_none(),
            "precondition: no gateway-arm detector"
        );

        let selected = vec![sel("RUBY-FROZEN-STRING-LITERAL-1", &[])];
        let semantic = semantic_rule_ids_for_repo(&selected, "acme/api");
        assert!(
            semantic
                .iter()
                .any(|(id, _)| id == "RUBY-FROZEN-STRING-LITERAL-1"),
            "a CI-tier rule with no detector must still reach the model's rule set — this is \
             its ONLY possible route to ever being evaluated: {semantic:?}"
        );
    }

    /// req_a8 / "every rule reaches the AI scan" (Pass-1 W4): the LAST exclusion is gone too.
    /// A governance/process rule (`ORCH-`/`SPIRIT-`/`PROC-`) now reaches the code-audit prompt
    /// alongside everything else.
    ///
    /// SUPERSEDES the previous expectation of this test (which asserted the prefix exclusion
    /// survived, on the "auditing source against a fleet-process rule is a category error"
    /// reasoning). Zach, 2026-10-09: *"Every single rule should be included in the AI semantic
    /// scan, even if they're deterministic. It gets a second pair of eyes on the deterministic
    /// scans."* The old reasoning was also factually wrong for the rules it banned —
    /// `SPIRIT-FILE-SIZE-1` is about file sizes and `PROC-PR-CONCURRENCY-1` is about a file in
    /// `.github/` — and it was the second half of finding A8's double disarm.
    #[test]
    fn req_a8_semantic_rule_set_no_longer_excludes_governance_process_rules() {
        let selected = vec![
            sel("ORCH-TRACK-AI-SPEND-1", &[]),
            sel("SPIRIT-FILE-SIZE-1", &[]),
            sel("PROC-PR-CONCURRENCY-1", &[]),
            sel("ARCH-STRICT-LAYERING-1", &[]),
        ];
        let semantic = semantic_rule_ids_for_repo(&selected, "acme/api");
        for id in [
            "ORCH-TRACK-AI-SPEND-1",
            "SPIRIT-FILE-SIZE-1",
            "PROC-PR-CONCURRENCY-1",
            "ARCH-STRICT-LAYERING-1",
        ] {
            assert!(
                semantic.iter().any(|(got, _)| got == id),
                "{id} must reach the model's rule set — no prefix may exclude a rule from the \
                 only tier that can evaluate it: {semantic:?}"
            );
        }
    }

    /// Two problems of the finder can stand on one line under one rule with the same quote. What
    /// was held aside for one is never put on the other.
    #[test]
    fn two_problems_on_one_line_get_their_own_words_back() {
        use crate::ai_audit::agent_finder::reply as f;
        let row = |n: &str, fix: &str| {
            let mut row = Finding {
                repo: "acme/app".into(),
                path: "src/a.rs".into(),
                line: 2,
                rule_id: "ACME-REQUESTS-1".into(),
                snippet: "fn item_2() { run(2); }".into(),
                ..Finding::default()
            };
            for (key, value) in [
                (f::FINDER_PIECE_CAPTURE, "acme/app#1"),
                (f::FINDER_PROBLEM_CAPTURE, n),
                (f::FINDER_FIX_CAPTURE, fix),
            ] {
                row.captures.insert(key.to_string(), value.to_string());
            }
            row
        };
        let rows = vec![row("1", "Call the service."), row("2", "Filter by owner.")];
        for order in [[0, 1], [1, 0]] {
            let mut after: Vec<Finding> = order.map(|i| rows[i].clone()).to_vec();
            let mut held = BookkeepingCaptures::default();
            held.take(&mut after);
            assert!(after
                .iter()
                .all(|r| !r.captures.contains_key(f::FINDER_FIX_CAPTURE)));
            held.restore(&mut after);
            assert_eq!(after, order.map(|i| rows[i].clone()).to_vec());
        }
        // The engine's note on the place beside a fault that the rule's text names.
        let mut fault = row("1", "Call the service.");
        let named = (f::FINDER_NAMED_FAULT_CAPTURE, "ACME-REQUESTS-1");
        let mut note = row("1", "");
        note.captures.clear();
        let place = (crate::conventions::CONVENTION_PLACE_CAPTURE, "components");
        let carried = (crate::report_export::CARRIED_FROM_CAPTURE, "abc123");
        for (on, (key, value)) in [(&mut fault, named), (&mut note, place)] {
            on.captures.insert(key.to_string(), value.to_string());
        }
        note.captures
            .insert(carried.0.to_string(), carried.1.to_string());
        // One whose fault the text does not name is a problem of its own just the same.
        let unnamed = row("1", "Call the service.");
        for before in [
            vec![unnamed.clone(), note.clone()],
            vec![note.clone(), unnamed],
        ] {
            let mut after = before.clone();
            let mut held = BookkeepingCaptures::default();
            held.take(&mut after);
            held.restore(&mut after);
            assert_eq!(after, before);
        }
        for before in [
            vec![fault.clone(), note.clone()],
            vec![note.clone(), fault.clone()],
        ] {
            let mut after = before.clone();
            let mut held = BookkeepingCaptures::default();
            held.take(&mut after);
            // The two marks stay on the rows, because the merge between reads them.
            assert_eq!(
                after
                    .iter()
                    .filter(|r| r.captures.contains_key(named.0) || r.captures.contains_key(place.0))
                    .count(),
                2
            );
            held.restore(&mut after);
            assert_eq!(after, before);
        }
        // The keys of the two rows differ, so a decision on one is not a decision on the other.
        let keys = crate::inspections::site_keys_of(&rows);
        assert_ne!(keys[0], keys[1]);
    }

    /// Which problem of which part a row is of stays on the row through the merge stages, so
    /// grouping can put the rows of one problem in one sub-group; so does the line it was named at.
    #[test]
    fn the_finder_problem_captures_stay_on_the_rows_when_bookkeeping_is_held_aside() {
        let mut f = Finding::default();
        for (k, v) in [
            (
                crate::ai_audit::agent_finder::reply::FINDER_PIECE_CAPTURE,
                "acme/app#1",
            ),
            (
                crate::ai_audit::agent_finder::reply::FINDER_PROBLEM_CAPTURE,
                "3",
            ),
            (
                crate::ai_audit::agent_finder::reply::FINDER_FIX_CAPTURE,
                "Fix it.",
            ),
            (evidence_check::QUOTE_MOVED_FROM_CAPTURE, "24"),
            (
                crate::ai_audit::agent_finder::reply::FINDER_START_LINE_CAPTURE,
                "24",
            ),
        ] {
            f.captures.insert(k.to_string(), v.to_string());
        }
        let mut rows = vec![f];
        BookkeepingCaptures::default().take(&mut rows);
        assert!(rows[0]
            .captures
            .contains_key(crate::ai_audit::agent_finder::reply::FINDER_PIECE_CAPTURE));
        assert!(rows[0]
            .captures
            .contains_key(crate::ai_audit::agent_finder::reply::FINDER_PROBLEM_CAPTURE));
        // The collapse after it reads the line a moved row was named at.
        assert_eq!(crate::ai_audit::told_line(&rows[0]), 24);
        // And the first line of all the lines such a row covers.
        rows[0].line = 30;
        assert_eq!(crate::conventions::row_range(&rows[0]), (24, 30));
        assert!(
            !rows[0]
                .captures
                .contains_key(crate::ai_audit::agent_finder::reply::FINDER_FIX_CAPTURE),
            "the others are still held aside"
        );
    }

    /// The lines a reviewer's row covers reach the collapse of a scan: held aside before it, they
    /// were gone when it looked for the check's row about the same thing.
    #[test]
    fn a_reviewers_row_that_covers_the_checks_line_is_joined_after_the_held_aside_step() {
        use crate::ai_audit::agent_finder::reply::FINDER_END_LINE_CAPTURE;
        let check = Finding {
            repo: "acme/api".to_string(),
            path: "src/report.py".to_string(),
            line: 17,
            rule_id: "SEC-NO-RAW-SQL-CONCAT-1".to_string(),
            severity: "critical".to_string(),
            snippet: "cursor.execute(sql + city)".to_string(),
            ..Finding::default()
        };
        let mut reviewers = check.clone();
        reviewers.line = 10;
        reviewers.snippet = "def report(city):".to_string();
        reviewers.confidence = Some("high".to_string());
        for (key, value) in [
            (evidence_check::MODEL_WRITTEN_CAPTURE, "1"),
            (FINDER_END_LINE_CAPTURE, "19"),
        ] {
            reviewers
                .captures
                .insert(key.to_string(), value.to_string());
        }
        let mut rows = vec![check, reviewers];
        let mut held = BookkeepingCaptures::default();
        held.take(&mut rows);
        let tools = crate::review_tree::ToolMap::builtin();
        let text: String = (1..=20)
            .map(|n| match n {
                10 => "def report(city):\n",
                17 => "    cursor.execute(sql + city)\n",
                _ => "    pass\n",
            })
            .collect();
        let files = [("src/report.py".to_string(), text)];
        let mut rows = crate::review_tree::collapse_identical_in(rows, &tools, &files).rows;
        held.restore(&mut rows);
        assert_eq!(rows.len(), 1, "{rows:#?}");
        assert_eq!((rows[0].line, rows[0].flagged_by[0].line), (17, 10));
    }

    /// #546: the birth mark of a model-written row survives the held-aside step, so the evidence
    /// check that follows it (as the scan calls it) still knows the row is model-written, even
    /// under a floor rule id the ledger lists as deterministic.
    #[test]
    fn a_model_row_under_a_floor_rule_id_is_still_held_by_the_check_after_the_held_aside_step() {
        let dir =
            std::env::temp_dir().join(format!("camerata-pipeline-546-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("src/excluded.rs"), "fn a() { db.execute(q); }\n").unwrap();
        let mut row = Finding {
            repo: "acme/shop".to_string(),
            path: "src/excluded.rs".to_string(),
            line: 0,
            rule_id: "SEC-NO-RAW-SQL-CONCAT-1".to_string(),
            snippet: "db.execute(q);".to_string(),
            ..Finding::default()
        };
        row.captures.insert(
            evidence_check::MODEL_WRITTEN_CAPTURE.to_string(),
            "1".to_string(),
        );
        let mut ledger = crate::scan_ledger::ScanLedger::default();
        ledger.record_rule(
            "acme/shop",
            "SEC-NO-RAW-SQL-CONCAT-1",
            crate::scan_ledger::RuleTier::Deterministic,
            true,
            None,
            1,
            1,
        );
        let mut rows = vec![row];
        BookkeepingCaptures::default().take(&mut rows);
        assert!(rows[0]
            .captures
            .contains_key(evidence_check::MODEL_WRITTEN_CAPTURE));
        let admitted = vec![("src/a.rs".to_string(), "fn b() {}\n".to_string())];
        evidence_check::verify_and_record(&mut ledger, &mut rows, &admitted, Some(&dir));
        assert!(
            rows[0]
                .captures
                .contains_key(evidence_check::EVIDENCE_UNVERIFIED_CAPTURE),
            "{:?}",
            rows[0].captures
        );
    }

    /// A capture that records bookkeeping (a severity-adjustment sentence, a history status, the
    /// producer, the carried-from commit) must not read as "the same captured object": two
    /// unrelated findings in different files that share one stay separate rows through the merge
    /// stages, and get their bookkeeping back afterwards.
    #[test]
    fn bookkeeping_captures_do_not_fuse_unrelated_findings_and_are_restored() {
        let adjusted = |path: &str, snippet: &str| {
            let mut f = Finding {
                repo: "acme/api".to_string(),
                path: path.to_string(),
                line: 3,
                rule_id: "SEC-NO-HARDCODED-SECRETS-1".to_string(),
                severity: "high".to_string(),
                snippet: snippet.to_string(),
                detail: format!("a secret in {path}"),
                ..Finding::default()
            };
            f.captures.insert(
                crate::severity_bounds::SEVERITY_ADJUSTMENTS_CAPTURE.to_string(),
                "severity lowered from critical to high: the rule's authored ceiling".to_string(),
            );
            f.captures.insert(
                "history-status".to_string(),
                "committed once so far in this repository's history".to_string(),
            );
            f
        };
        let findings = vec![
            adjusted("src/a.ts", "const a = loadSettings();"),
            adjusted("deploy/b.py", "B = read_config()"),
        ];

        let mut guarded = findings;
        let mut held = BookkeepingCaptures::default();
        held.take(&mut guarded);
        assert!(guarded.iter().all(|f| f.captures.is_empty()), "{guarded:?}");
        let mut merged = crate::review_tree::test_support::cluster_heads(guarded, &[]);
        assert_eq!(
            merged.len(),
            2,
            "unrelated findings stay separate: {merged:?}"
        );
        // A stage that runs after the merge adds its own sentence to the first row.
        merged[0].captures.insert(
            crate::severity_bounds::SEVERITY_ADJUSTMENTS_CAPTURE.to_string(),
            "severity lowered from high to medium: a later bound".to_string(),
        );
        held.restore(&mut merged);
        let notes = crate::severity_bounds::recorded_adjustments(&merged[0]);
        assert_eq!(notes.len(), 2, "both sentences are kept: {notes:?}");
        assert!(notes[0].contains("authored ceiling") && notes[1].contains("later bound"));
        for f in &merged {
            assert_eq!(f.captures.len(), 2, "{f:?}");
            assert!(f
                .captures
                .contains_key(crate::severity_bounds::SEVERITY_ADJUSTMENTS_CAPTURE));
            assert!(f.captures.contains_key("history-status"));
        }
    }

    /// The scan holds bookkeeping aside, collapses, and puts it back by row identity. A collapsed
    /// source's identity is gone by then, so stage 1's verdict on a source must travel to the
    /// survivor through the collapse itself: the held-aside step leaves it on the rows.
    #[test]
    fn the_stage_1_verdict_of_a_collapsed_row_survives_take_collapse_and_restore() {
        let mut deterministic = Finding {
            repo: "acme/api".to_string(),
            path: "db/0005_rpc.sql".to_string(),
            line: 2,
            rule_id: "SEC-NO-RAW-SQL-CONCAT-1".to_string(),
            severity: "high".to_string(),
            snippet: "create function enrollment_summary() security definer".to_string(),
            detail: "a definer function".to_string(),
            ..Finding::default()
        };
        deterministic.confidence = None;
        let mut model = deterministic.clone();
        model.confidence = Some("high".to_string());
        // A different snippet: the two rows have different identities, as they do in a scan.
        model.snippet.push_str(" -- granted to authenticated");
        model.captures.insert(
            crate::ai_audit::STAGE1_CAPTURE.to_string(),
            serde_json::json!({"real": "yes", "reason": "no caller test"}).to_string(),
        );
        let mut rows = vec![model, deterministic];
        let mut held = BookkeepingCaptures::default();
        held.take(&mut rows);
        let tools = crate::review_tree::ToolMap::builtin();
        let mut collapsed = crate::review_tree::collapse_identical(rows, &tools).rows;
        held.restore(&mut collapsed);
        assert_eq!(collapsed.len(), 1);
        let stage1 = crate::ai_audit::stage1_of(&collapsed[0]);
        assert_eq!(
            stage1.map(|s| s.real.as_str().to_string()),
            Some("yes".to_string())
        );
    }

    /// M4 fix (a): a second review flag written after the bookkeeping was held aside does not
    /// replace the first. The detail flag and the fix flag both survive the take and restore.
    #[test]
    fn a_second_review_flag_does_not_overwrite_the_first_through_take_and_restore() {
        use crate::review_flags::{flags_of, set_stage_flags, FlagStage};
        let mut f = Finding {
            repo: "acme/api".to_string(),
            path: "src/a.ts".to_string(),
            rule_id: "AI-X-1".to_string(),
            snippet: "const a = 1;".to_string(),
            ..Finding::default()
        };
        set_stage_flags(&mut f, FlagStage::Detail, vec!["precondition_added".into()]);
        let mut rows = vec![f];
        let mut held = BookkeepingCaptures::default();
        held.take(&mut rows);
        // A stage that runs while the keys are held aside adds the fix flag.
        set_stage_flags(&mut rows[0], FlagStage::Fix, vec!["fix_ungrounded".into()]);
        held.restore(&mut rows);
        assert_eq!(
            flags_of(&rows[0]),
            vec![
                "fix_ungrounded".to_string(),
                "precondition_added".to_string()
            ]
        );
    }

    /// req_a8 (the general statement): `semantic_rule_ids_for_repo` applies NO filter other
    /// than per-repo applicability. Asserted over a deliberately adversarial selection drawn
    /// from every id family in the corpus, so a future "small, obviously safe" exclusion
    /// (another prefix, an enforcement tier, a detector check) fails here instead of silently
    /// re-creating the A8 shape.
    #[test]
    fn req_a8_semantic_rule_set_filters_on_nothing_but_repo_applicability() {
        let ids = [
            "ORCH-MODEL-TIERING-1",
            "SPIRIT-ROBUSTNESS-1",
            "PROC-HIDE-DEAD-END-1",
            "PROCESS-BRANCH-NAMING-1",
            "SEC-NO-HARDCODED-SECRETS-1",
            "SUPABASE-RLS-ENABLED-1",
            "ARCH-STRICT-LAYERING-1",
            "UI-UTC-DATES-1",
            "RUBY-FROZEN-STRING-LITERAL-1",
        ];
        let selected: Vec<SelectedRule> = ids.iter().map(|id| sel(id, &[])).collect();
        let semantic = semantic_rule_ids_for_repo(&selected, "acme/api");
        assert_eq!(
            semantic.len(),
            ids.len(),
            "every applicable selected rule must reach the model: got {semantic:?}"
        );

        // The ONE filter that is real: a rule bound to a sibling repo does not apply here.
        let scoped = vec![sel("SPIRIT-FILE-SIZE-1", &["acme/other"])];
        assert!(
            semantic_rule_ids_for_repo(&scoped, "acme/api").is_empty(),
            "per-repo binding is still honored"
        );
    }

    // ── W1 ledger fix: pipeline-integrity accounting for merge stages ──────────────────────

    #[test]
    fn read_local_pulls_code_files_and_prunes_noise() {
        use std::fs;

        // A real on-disk working tree: a .git marker, a code file, a non-code file, and a
        // noise dir. The reader keeps only the auditable code and never descends node_modules.
        let base =
            std::env::temp_dir().join(format!("camerata_localreader_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join(".git")).unwrap(); // marks it a local clone
        fs::create_dir_all(base.join("src")).unwrap();
        fs::create_dir_all(base.join("node_modules/x")).unwrap();
        fs::write(base.join("src/main.rs"), "fn main() {}\n").unwrap();
        fs::write(base.join("logo.png"), "# readme").unwrap(); // not an inspected type -> skipped
        fs::write(base.join("node_modules/x/index.js"), "noise").unwrap(); // noise dir -> skipped

        let extracted =
            read_local_repo_files(&base, &crate::onboard::scope::RepoScope::none()).unwrap();
        let files = extracted.files;
        let _ = fs::remove_dir_all(&base);

        assert!(!extracted.truncated);
        assert_eq!(files.len(), 1, "only the .rs file is auditable: {files:?}");
        assert_eq!(files[0].0, "src/main.rs");
        assert_eq!(files[0].1, "fn main() {}\n");
    }

    #[test]
    fn domains_for_stack_does_not_map_sqlx_to_seaorm() {
        // #52: a sqlx repo must NOT be proposed SeaORM/entity rules — only the generic SQL +
        // migration-hygiene domains. SeaORM is the only data layer that maps to `rust:seaorm`.
        let sqlx = RepoStack {
            repo: "me/budget".into(),
            languages: vec!["Rust".into()],
            frameworks: vec!["sqlx".into()],
            ai_signals: Vec::new(),
            chain_libraries: Vec::new(),
        };
        let d = domains_for_stack(&sqlx);
        assert!(
            !d.contains(&"rust:seaorm".to_string()),
            "sqlx must not get SeaORM rules: {d:?}"
        );
        assert!(
            d.contains(&"sql".to_string()),
            "sqlx still gets generic SQL rules: {d:?}"
        );
        assert!(
            d.contains(&"ci-cd".to_string()),
            "sqlx still gets migration-hygiene rules: {d:?}"
        );

        // SeaORM DOES map to the SeaORM-specific domain.
        let seaorm = RepoStack {
            repo: "me/api".into(),
            languages: vec!["Rust".into()],
            frameworks: vec!["SeaORM".into()],
            ai_signals: Vec::new(),
            chain_libraries: Vec::new(),
        };
        assert!(domains_for_stack(&seaorm).contains(&"rust:seaorm".to_string()));
    }

    #[test]
    fn domains_for_stack_includes_parent_of_child_domain() {
        // Next.js => javascript:next, and the parent `javascript` must come along.
        let s = RepoStack {
            repo: "me/web".into(),
            languages: vec!["JavaScript".into()],
            frameworks: vec!["Next.js".into()],
            ai_signals: Vec::new(),
            chain_libraries: Vec::new(),
        };
        let domains = domains_for_stack(&s);
        assert!(domains.contains(&"javascript:next".to_string()));
        assert!(
            domains.contains(&"javascript".to_string()),
            "child domain must pull in its parent: {domains:?}"
        );
    }

    #[test]
    fn domains_for_stack_maps_ts_react_express_to_javascript_family() {
        // A TypeScript + React + Express repo (e.g. agora-mono) should auto-suggest the
        // javascript:typescript / :react / :express domains, and `javascript` via the
        // child→parent expansion — not just generic fullstack/api-layer/ui.
        let s = RepoStack {
            repo: "acme/app".into(),
            languages: vec!["TypeScript".into()],
            frameworks: vec!["React".into(), "Express".into()],
            ai_signals: Vec::new(),
            chain_libraries: Vec::new(),
        };
        let domains = domains_for_stack(&s);
        for want in [
            "javascript",
            "javascript:typescript",
            "javascript:react",
            "javascript:express",
        ] {
            assert!(
                domains.contains(&want.to_string()),
                "expected {want} in {domains:?}"
            );
        }
    }

    #[test]
    fn detect_stack_recognizes_python_and_its_frameworks() {
        // #48: a Python repo with a FastAPI + SQLAlchemy + Pydantic manifest is detected
        // as the Python language plus those three frameworks (Pydantic / SQLAlchemy were
        // previously undetected).
        let files = vec![
            ("app/main.py".to_string(), "def main(): ...\n".to_string()),
            (
                "requirements.txt".to_string(),
                "fastapi==0.110\nsqlalchemy==2.0\npydantic==2.6\n".to_string(),
            ),
        ];
        let stack = detect_stack("me/svc", &files);
        assert!(
            stack.languages.contains(&"Python".to_string()),
            ".py maps to Python: {stack:?}"
        );
        for fw in ["FastAPI", "SQLAlchemy", "Pydantic"] {
            assert!(
                stack.frameworks.contains(&fw.to_string()),
                "expected {fw} detected: {stack:?}"
            );
        }
    }

    #[test]
    fn domains_for_stack_maps_python_fastapi_to_python_family() {
        // #48: a Python + FastAPI + SQLAlchemy repo must surface the `python` baseline,
        // the `python:fastapi` child domain, and the cross-language api-layer / sql
        // domains — not just the generic api-layer fallback Python used to hit.
        let s = RepoStack {
            repo: "me/svc".into(),
            languages: vec!["Python".into()],
            frameworks: vec!["FastAPI".into(), "SQLAlchemy".into()],
            ai_signals: Vec::new(),
            chain_libraries: Vec::new(),
        };
        let domains = domains_for_stack(&s);
        for want in ["python", "python:fastapi", "api-layer", "sql"] {
            assert!(
                domains.contains(&want.to_string()),
                "expected {want} in {domains:?}"
            );
        }
        // The child→parent expansion must pull `python` in from `python:fastapi`.
        assert!(
            domains.contains(&"python".to_string()),
            "child domain must pull in its parent: {domains:?}"
        );
        // A backend api-layer always implies the permissions rules.
        assert!(domains.contains(&"permissions".to_string()), "{domains:?}");
    }

    #[test]
    fn code_ext_filter() {
        assert!(has_code_ext("src/main.rs"));
        assert!(has_code_ext("a/b/config.YAML"));
        assert!(!has_code_ext("logo.png"));
        // Dockerfile is a CODE_BASENAMES match (like Jenkinsfile) — it commonly carries
        // hardcoded ARG/ENV secrets, and its build steps are real audit signal.
        assert!(has_code_ext("Dockerfile"));
        assert!(!has_code_ext("README"));
    }

    #[test]
    fn has_code_ext_covers_rules_and_dart() {
        assert!(has_code_ext("firestore.rules"));
        assert!(has_code_ext("rules/firestore.prod.rules"));
        assert!(has_code_ext("lib/main.dart"));
        assert!(has_code_ext("lib/MAIN.DART"));
        assert!(!has_code_ext("lib/rules"));
    }

    /// The pin rule excepts the steps GitHub's workflow lockfile lists, so the lockfile is read
    /// with the workflows. No other `.lock` file is.
    #[test]
    fn the_workflow_lockfile_is_read_with_the_workflows() {
        assert!(has_code_ext(".github/workflows/actions.lock"));
        assert!(is_admissible_text(
            "services/api/.github/workflows/actions.lock"
        ));
        assert!(!is_noise_path(".github/workflows/actions.lock", &[]));
        for other in [
            "actions.lock",
            ".github/actions.lock",
            "x.github/workflows/actions.lock",
        ] {
            assert!(!has_code_ext(other), "{other}");
        }
    }

    #[test]
    fn admissible_text_covers_code_plus_config_plus_dotfiles() {
        // Every has_code_ext path is still admissible.
        assert!(is_admissible_text("src/main.rs"));
        assert!(is_admissible_text("Dockerfile"));
        // Newly-admitted non-code config extensions.
        assert!(is_admissible_text("app.conf"));
        assert!(is_admissible_text("config/app.properties"));
        assert!(is_admissible_text("notes.txt"));
        assert!(is_admissible_text("certs/server.pem"));
        // The structural bug this fix targets: a dotenv VARIANT whose naive "extension" (the
        // substring after the LAST dot) is the environment name, not `env`.
        assert!(is_admissible_text(".env.production"));
        assert!(is_admissible_text(".env.local"));
        assert!(is_admissible_text(".env"));
        // Other dotfiles that carry real committed-secret risk (npm/netrc auth tokens).
        assert!(is_admissible_text(".npmrc"));
        assert!(is_admissible_text(".netrc"));
        // Still excluded: no extension AND not a dotfile AND not a CODE_BASENAMES match, or a
        // genuinely non-text extension.
        assert!(!is_admissible_text("logo.png"));
        assert!(!is_admissible_text("bin/some-binary"));
    }

    #[test]
    fn noise_paths_are_pruned() {
        let none: &[String] = &[];
        // Build / dep / cache dirs at any depth.
        assert!(is_noise_path("node_modules/react/index.js", none));
        assert!(is_noise_path("apps/web/node_modules/x/y.ts", none));
        assert!(is_noise_path(".turbo/cache/abc-manifest.json", none));
        assert!(is_noise_path("target/debug/build/x.rs", none));
        assert!(is_noise_path("apps/ui/.next/server/page.js", none));
        // Lockfiles + minified + maps.
        assert!(is_noise_path("package-lock.json", none));
        assert!(is_noise_path("apps/api/Cargo.lock", none));
        assert!(is_noise_path("public/app.min.js", none));
        assert!(is_noise_path("dist/bundle.js.map", none));
        // Generated / codegen output.
        assert!(is_noise_path("src/api/client.gen.ts", none));
        assert!(is_noise_path("proto/service.pb.go", none));
        assert!(is_noise_path("src/__generated__/schema.ts", none));
        assert!(is_noise_path("components/__snapshots__/Btn.test.tsx", none));
        assert!(is_noise_path("models/user.freezed.dart", none));
        // Real source survives.
        assert!(!is_noise_path("crates/api/src/handlers.rs", none));
        assert!(!is_noise_path("apps/ui/src/page.tsx", none));
        assert!(!is_noise_path("migrations/001_init.sql", none));
        // Project-specific extra exclusions (a dir not in the default set).
        let extra = vec!["fixtures".to_string()];
        assert!(is_noise_path("test/fixtures/big.ts", &extra));
        assert!(!is_noise_path("test/fixtures/big.ts", none));
    }

    /// W20 — the engine's own output is never audit input.
    ///
    /// On 2026-10-16 two runs of the SAME engine over the SAME hearth commit produced digests
    /// of 103,307 and 277,543 chars, at 88 files both times with `files_excluded = 0`. The
    /// +174,236 was `.camerata-scan-cache.json`, written to the scanned repo's own root by
    /// `camerata_cli::inspect_cmd::manifest_cache_path` and then collected as a dotfile. The
    /// run shipped a CRITICAL located at `.camerata-scan-cache.json:1778` at queue position #1
    /// — the engine re-detecting a snippet quoted inside its own cache.
    #[test]
    fn engine_written_artifacts_are_never_scanned() {
        let none: &[String] = &[];

        // The exact file and finding location from the 2026-10-16 export.
        assert!(is_noise_path(".camerata-scan-cache.json", none));
        assert!(is_noise_path(".camerata-scan-ledger.json", none));

        // Three of the five are DIRECTORIES. Excluding the directory entry while admitting
        // everything inside it would be the larger problem for a cargo target or a venv.
        assert!(is_noise_path(
            ".camerata-shared-target/debug/build/x.rs",
            none
        ));
        assert!(is_noise_path(
            ".camerata-venv/lib/python3.12/site-packages/x.py",
            none
        ));
        assert!(is_noise_path(
            ".camerata-worktrees/agent-3/src/main.rs",
            none
        ));

        // Not only at the repo root — a nested checkout writes these too.
        assert!(is_noise_path("vendor/sub/.camerata-scan-cache.json", none));

        // The fix must not overreach. The dotfile admission in `is_admissible_text` exists
        // because committed-credential incidents concentrate in exactly that file class, and
        // W20 must not undo it: these are dotfiles, they are NOT engine artifacts, and they
        // must still reach the secrets floor.
        assert!(!is_noise_path(".env.production", none));
        assert!(!is_noise_path(".npmrc", none));
        assert!(!is_noise_path(".netrc", none));
        assert!(!is_noise_path(".github/workflows/ci.yml", none));
        // A client file that merely MENTIONS the vendor name is not ours.
        assert!(!is_noise_path("docs/camerata-setup.md", none));
        assert!(!is_noise_path("src/camerata_client.rs", none));
    }

    /// The durable half of W20: the exclusion is keyed on a reserved PREFIX, and this test
    /// derives the artifact list from the source tree rather than restating it.
    ///
    /// Two entries in `NOISE_FILES` would have closed the 2026-10-16 instance and left the
    /// mechanism intact — the next artifact would be admitted identically and found again only
    /// by an external grader reading a shipped client report. So the assertion that matters is
    /// not "these five are excluded" but "every `.camerata-*` literal anywhere in the
    /// workspace is excluded", which a newly-introduced artifact joins automatically.
    #[test]
    fn every_engine_artifact_literal_in_the_workspace_is_excluded() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(|p| p.parent())
            .expect("workspace root is two levels above crates/server")
            .join("crates");
        // Fail CLOSED: a test that silently finds no sources is a test that always passes.
        assert!(
            root.is_dir(),
            "cannot locate crates/ at {} — this test must never pass by finding nothing",
            root.display()
        );

        let mut found: std::collections::BTreeSet<String> = Default::default();
        let mut stack = vec![root];
        while let Some(dir) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let name = entry.file_name().to_string_lossy().to_string();
                if path.is_dir() {
                    // Never descend into build output; it contains copies of our own sources.
                    if name != "target" && !name.starts_with('.') {
                        stack.push(path);
                    }
                } else if name.ends_with(".rs") {
                    let Ok(text) = std::fs::read_to_string(&path) else {
                        continue;
                    };
                    // Pull every `".camerata-…"` string literal out of the source.
                    for (idx, _) in text.match_indices(ENGINE_ARTIFACT_PREFIX) {
                        let tail = &text[idx..];
                        let Some(end) = tail.find('"') else { continue };
                        let literal = &tail[..end];
                        if !literal.is_empty()
                            && literal
                                .chars()
                                .all(|c| c.is_ascii_alphanumeric() || "-_./".contains(c))
                        {
                            found.insert(literal.to_string());
                        }
                    }
                }
            }
        }

        assert!(
            found.len() >= 2,
            "expected to discover the engine's own artifact literals in the source; found {found:?}"
        );
        for literal in &found {
            assert!(
                is_noise_path(literal, &[]),
                "`{literal}` is written by the engine but is NOT excluded from scanning. \
                 Every artifact Camerata writes into a scanned tree must start with \
                 `{ENGINE_ARTIFACT_PREFIX}` so `is_engine_artifact` catches it; if this one \
                 legitimately cannot, it needs its own exclusion AND a note on why the prefix \
                 convention did not hold."
            );
            assert!(
                is_engine_artifact(literal),
                "`{literal}` must match the prefix rule"
            );
        }
    }

    #[test]
    fn audit_flags_a_hardcoded_secret_with_line_severity_and_repo() {
        // A GitHub PAT literal fires SEC-NO-HARDCODED-SECRETS-1 and SEC-NO-VENDOR-TOKEN-1.
        let content = "let cfg = load();\nconst TOKEN = \"ghp_0123456789012345678901234567890123456\";\nok();";
        let findings = audit_content("me/api", "src/config.rs", content);
        // The ghp_ token matches both the generic secrets rule and the vendor-token rule.
        let f = findings
            .iter()
            .find(|f| f.rule_id == "SEC-NO-HARDCODED-SECRETS-1")
            .expect("SEC-NO-HARDCODED-SECRETS-1 must fire: {findings:?}");
        assert_eq!(f.repo, "me/api", "finding tagged with its repo");
        assert_eq!(f.line, 2, "finding on the right line");
        assert_eq!(f.rule_id, "SEC-NO-HARDCODED-SECRETS-1");
        assert_eq!(
            f.severity, "critical",
            "exploitable security defects rank critical"
        );
        assert!(f.path == "src/config.rs");
    }

    #[test]
    fn audit_is_clean_on_clean_content() {
        let content = "fn add(a: i32, b: i32) -> i32 { a + b }\n// nothing to see here";
        assert!(audit_content("me/api", "src/math.rs", content).is_empty());
    }

    #[test]
    fn audit_floor_flags_python_secret_and_fstring_sql() {
        // #48 acceptance: the language-agnostic deterministic floor must fire on Python
        // idioms — a hardcoded secret and a raw-SQL-via-f-string — on a .py fixture.
        let secret_py = "import os\nTOKEN = \"ghp_0123456789012345678901234567890123456\"\n";
        let sec = audit_content("me/svc", "app/config.py", secret_py);
        assert!(
            sec.iter()
                .any(|f| f.rule_id == "SEC-NO-HARDCODED-SECRETS-1"),
            "Python hardcoded secret must be flagged: {sec:?}"
        );

        let sql_py = "def get(uid):\n    cur.execute(f\"SELECT * FROM users WHERE id = {uid}\")\n";
        let sql = audit_content("me/svc", "app/db.py", sql_py);
        assert!(
            sql.iter().any(|f| f.rule_id == "SEC-NO-RAW-SQL-CONCAT-1"),
            "Python f-string SQL must be flagged: {sql:?}"
        );
    }

    #[test]
    fn propose_rules_classifies_by_scope_and_placement() {
        let content =
            "const T = \"ghp_0123456789012345678901234567890123456\";\nconst U = \"ghp_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\";";
        let findings = audit_content("me/api", "a.rs", content);
        // Single repo: content rules (repo-local) + a process rule, no cross-repo.
        let single = propose_rules(&findings, &["me/api".to_string()]);
        let secrets = single
            .iter()
            .find(|r| r.id == "SEC-NO-HARDCODED-SECRETS-1")
            .unwrap();
        // finding_count is per-rule (2 ghp_ tokens → 2 SEC-NO-HARDCODED-SECRETS-1 findings);
        // findings.len() is total across all rules (same tokens also fire SEC-NO-VENDOR-TOKEN-1).
        let secrets_finding_count = findings
            .iter()
            .filter(|f| f.rule_id == "SEC-NO-HARDCODED-SECRETS-1")
            .count();
        assert_eq!(secrets.finding_count, secrets_finding_count);
        assert_eq!(secrets.scope, "repo-local");
        assert_eq!(secrets.enforcement_point, "content");
        assert_eq!(
            secrets.repos,
            vec!["me/api".to_string()],
            "universal -> all scanned repos"
        );
        assert!(secrets.placement.contains("every repo"));
        assert!(single.iter().any(|r| r.scope == "process"));
        assert!(
            !single.iter().any(|r| r.scope == "cross-repo"),
            "no cross-repo rule for a single repo"
        );

        // Multi-repo: a cross-repo contract rule appears, spanning the set.
        let multi = propose_rules(&findings, &["me/api".to_string(), "me/web".to_string()]);
        let xrepo = multi
            .iter()
            .find(|r| r.scope == "cross-repo")
            .expect("multi-repo set proposes a cross-repo rule");
        assert_eq!(xrepo.enforcement_point, "integration");
        assert_eq!(xrepo.repos.len(), 2, "spans both repos");
    }

    #[test]
    fn build_report_aggregates_findings_across_repos() {
        // Two repos: a secret in one, clean in the other. The ghp_ token fires both
        // SEC-NO-HARDCODED-SECRETS-1 and SEC-NO-VENDOR-TOKEN-1, so we get 2 findings.
        let mut findings = audit_files(
            "me/api",
            &[(
                "a.rs".to_string(),
                "const T = \"ghp_0123456789012345678901234567890123456\";".to_string(),
            )],
        );
        findings.extend(audit_files(
            "me/web",
            &[(
                "b.tsx".to_string(),
                "export const ok = () => 1;".to_string(),
            )],
        ));
        let report = build_report(
            vec!["me/api".to_string(), "me/web".to_string()],
            vec![],
            2,
            findings,
        );
        assert_eq!(report.repos.len(), 2);
        // All findings are from the me/api repo (the ghp_ token fires 2 rules).
        assert!(!report.findings.is_empty());
        assert!(report.findings.iter().all(|f| f.repo == "me/api"));
        assert!(!report.gated);
    }

    #[test]
    fn detect_stack_finds_languages_and_frameworks() {
        let files = vec![
            ("src/App.tsx".to_string(), "export default App".to_string()),
            (
                "package.json".to_string(),
                r#"{ "dependencies": { "react": "18", "@reduxjs/toolkit": "2", "express": "4" } }"#
                    .to_string(),
            ),
            ("api/Program.cs".to_string(), "class Program {}".to_string()),
            (
                "api/Api.csproj".to_string(),
                "<Project><PackageReference Include=\"Microsoft.AspNetCore.App\"/></Project>"
                    .to_string(),
            ),
        ];
        let stack = detect_stack("acme/app", &files);
        assert!(stack.languages.contains(&"TypeScript".to_string()));
        assert!(stack.languages.contains(&"C#".to_string()));
        assert!(stack.frameworks.contains(&"React".to_string()));
        assert!(stack.frameworks.contains(&"Redux".to_string()));
        assert!(stack.frameworks.contains(&"Express".to_string()));
        assert!(stack.frameworks.contains(&".NET".to_string()));
        assert!(stack.frameworks.contains(&"ASP.NET".to_string()));
    }

    #[test]
    fn detect_stack_finds_terraform_and_github_actions() {
        let files = vec![
            (
                "infra/main.tf".to_string(),
                "resource \"aws_s3_bucket\" \"b\" {}".to_string(),
            ),
            (
                ".github/workflows/ci.yml".to_string(),
                "name: CI\non: [push]\njobs: {}".to_string(),
            ),
        ];
        let stack = detect_stack("acme/infra", &files);
        assert!(stack.frameworks.contains(&"Terraform".to_string()));
        assert!(stack.frameworks.contains(&"GitHub Actions".to_string()));
        // ...and those map to the iac / ci-cd corpus domains.
        let domains = domains_for_stack(&stack);
        assert!(domains.contains(&"iac".to_string()), "{domains:?}");
        assert!(domains.contains(&"ci-cd".to_string()), "{domains:?}");
    }

    #[test]
    fn detect_stack_finds_non_github_ci_and_non_terraform_iac() {
        // CI/IaC tooling beyond GitHub Actions + Terraform must still map to ci-cd / iac.
        let cases: &[(&str, &str, &str)] = &[
            (".gitlab-ci.yml", "stages: [test]", "GitLab CI"),
            (".circleci/config.yml", "version: 2.1", "CircleCI"),
            ("azure-pipelines.yml", "trigger: [main]", "Azure Pipelines"),
            ("Jenkinsfile", "pipeline { agent any }", "Jenkins"),
            (
                "infra/main.bicep",
                "resource sa 'Microsoft.Storage'",
                "Bicep",
            ),
            (
                "live/terragrunt.hcl",
                "include { path = \"x\" }",
                "Terragrunt",
            ),
            (
                "infra/Pulumi.yaml",
                "name: my-stack\nruntime: nodejs",
                "Pulumi",
            ),
            (
                "cfn/stack.yaml",
                "AWSTemplateFormatVersion: '2010-09-09'",
                "CloudFormation",
            ),
        ];
        for (path, content, fw) in cases {
            // has_code_ext must keep the file so detection can see it.
            assert!(has_code_ext(path), "{path} should be extracted");
            let stack = detect_stack("acme/infra", &[(path.to_string(), content.to_string())]);
            assert!(
                stack.frameworks.contains(&fw.to_string()),
                "{path} -> {fw}: {stack:?}"
            );
            let domains = domains_for_stack(&stack);
            let expect = if ["Jenkins", "GitLab CI", "CircleCI", "Azure Pipelines"].contains(fw) {
                "ci-cd"
            } else {
                "iac"
            };
            assert!(
                domains.contains(&expect.to_string()),
                "{path} -> {expect}: {domains:?}"
            );
        }
    }

    #[test]
    fn detect_stack_recognizes_supabase_from_config_migrations_and_dependency() {
        // Regression guard: a Supabase repo (CLI config.toml + a SQL migration under
        // supabase/migrations/ + the @supabase/supabase-js client dependency) was
        // previously invisible to detect_frameworks entirely — the "Supabase" marker
        // never appeared, so none of the 17 supabase:* corpus rules could ever be
        // suggested no matter how obviously the repo used Supabase.
        let files = vec![
            (
                "supabase/config.toml".to_string(),
                "project_id = \"acme\"\n[db]\nport = 54322\n".to_string(),
            ),
            (
                "supabase/migrations/20240101000000_init.sql".to_string(),
                "create table public.widgets (id uuid primary key);\n".to_string(),
            ),
            (
                "package.json".to_string(),
                r#"{ "dependencies": { "@supabase/supabase-js": "^2.0.0" } }"#.to_string(),
            ),
        ];
        let stack = detect_stack("acme/app", &files);
        assert!(
            stack.frameworks.contains(&"Supabase".to_string()),
            "Supabase must be detected: {stack:?}"
        );
        // ...and maps to every supabase:* child domain in the corpus, plus sql.
        let domains = domains_for_stack(&stack);
        for want in [
            "supabase",
            "supabase:rls",
            "supabase:auth",
            "supabase:secrets",
            "supabase:storage",
            "supabase:database-functions",
            "supabase:exposure",
            "supabase:realtime",
            "sql",
        ] {
            assert!(
                domains.contains(&want.to_string()),
                "expected {want} in {domains:?}"
            );
        }
    }

    #[test]
    fn detect_stack_recognizes_supabase_from_config_toml_alone() {
        // The CLI config marker alone (no migrations, no JS dependency) is sufficient —
        // a repo can point at a Supabase Postgres instance without any JS client at all.
        let files = vec![(
            "supabase/config.toml".to_string(),
            "project_id = \"acme\"\n".to_string(),
        )];
        let stack = detect_stack("acme/app", &files);
        assert!(
            stack.frameworks.contains(&"Supabase".to_string()),
            "config.toml alone must trigger Supabase detection: {stack:?}"
        );
    }

    #[test]
    fn detect_stack_recognizes_supabase_from_a_json_settings_file_alone() {
        // `supabase init` writes config.jsonc since command line version 3.4.0 (#1638).
        for path in [
            "supabase/config.jsonc",
            "supabase/config.json",
            "apps/web/supabase/config.jsonc",
        ] {
            let files = vec![(
                path.to_string(),
                "{ \"project_id\": \"acme\" }\n".to_string(),
            )];
            let stack = detect_stack("acme/app", &files);
            assert!(
                stack.frameworks.contains(&"Supabase".to_string()),
                "{path}: {stack:?}"
            );
        }
        let other = vec![("app/config.jsonc".to_string(), "{}".to_string())];
        assert!(!detect_stack("acme/app", &other)
            .frameworks
            .contains(&"Supabase".to_string()));
    }

    #[test]
    fn detect_stack_recognizes_supabase_from_migration_alone() {
        // A migration file under supabase/migrations/ alone (no config.toml checked in,
        // no JS dependency) is also sufficient.
        let files = vec![(
            "supabase/migrations/20240101000000_init.sql".to_string(),
            "create table public.widgets (id uuid primary key);\n".to_string(),
        )];
        let stack = detect_stack("acme/app", &files);
        assert!(
            stack.frameworks.contains(&"Supabase".to_string()),
            "a migration file alone must trigger Supabase detection: {stack:?}"
        );
    }

    #[tokio::test]
    async fn propose_corpus_rules_proposes_all_32_supabase_rules_for_a_supabase_repo() {
        // The end-to-end regression guard for the reported bug: given a repo whose stack
        // is unambiguously Supabase, the REAL onboarding path (detect_stack ->
        // domains_for_stack -> propose_corpus_rules against the real corpus) must
        // actually propose the supabase:* rules, not just compute the right domain
        // strings in isolation.
        let files = vec![
            (
                "supabase/config.toml".to_string(),
                "project_id = \"acme\"\n".to_string(),
            ),
            (
                "supabase/migrations/20240101000000_init.sql".to_string(),
                "create table public.widgets (id uuid primary key);\n".to_string(),
            ),
            (
                "package.json".to_string(),
                r#"{ "dependencies": { "@supabase/supabase-js": "^2.0.0" } }"#.to_string(),
            ),
        ];
        let stack = detect_stack("acme/app", &files);
        let domains = domains_for_stack(&stack);
        let repo_domains = vec![("acme/app".to_string(), domains)];
        let proposed = propose_corpus_rules(&repo_domains).await;

        // Representative rule ids, one from each of the 6 supabase corpus areas.
        let expected_ids = [
            "SUPABASE-RLS-ENABLED-1",
            "SUPABASE-RLS-NO-POLICY-1",
            "SUPABASE-RLS-INITPLAN-1",
            "SUPABASE-RLS-PERMISSIVE-TRUE-1",
            "SUPABASE-RLS-USER-METADATA-1",
            "SUPABASE-RLS-VIEW-INVOKER-1",
            "SUPABASE-AUTH-EDGE-JWT-1",
            "SUPABASE-AUTH-GETSESSION-SERVER-1",
            "SUPABASE-AUTH-SERVICE-ROLE-BYPASS-1",
            "SUPABASE-AUTH-USERS-EXPOSED-1",
            "SUPABASE-KEY-SERVICE-ROLE-CLIENT-1",
            "SUPABASE-STORAGE-OBJECT-POLICY-1",
            "SUPABASE-STORAGE-PUBLIC-BUCKET-1",
            "SUPABASE-STORAGE-KEY-SANITIZATION-1",
            "SUPABASE-STORAGE-UPLOAD-CONSTRAINTS-1",
            "SUPABASE-STORAGE-SIGNED-URL-1",
            "SUPABASE-STORAGE-DOWNLOAD-OWNERSHIP-1",
            "SUPABASE-FUNC-SEARCH-PATH-1",
            "SUPABASE-FUNC-DYNAMIC-SQL-INJECTION-1",
            "SUPABASE-FUNC-PRIVILEGED-NO-AUTHZ-1",
            "SUPABASE-FUNC-DEFINER-CROSS-TENANT-READ-1",
            "SUPABASE-EXPOSURE-MATVIEW-1",
            "SUPABASE-EXPOSURE-SCHEMAS-1",
            "SUPABASE-AUTH-ANON-SIGNIN-1",
            "SEC-SIGNIN-RETURN-ADDRESS-EXACT-1",
            "SUPABASE-AUTH-SESSION-LIFETIME-1",
            "SUPABASE-AUTH-EMAIL-CONFIRMATION-1",
            "SUPABASE-AUTH-PASSWORD-POLICY-1",
            "SUPABASE-AUTH-MFA-PRIVILEGED-1",
            "SUPABASE-REALTIME-AUTHORIZATION-1",
            "SUPABASE-REALTIME-CHANNEL-SCOPE-1",
            "SUPABASE-REALTIME-PAYLOAD-EXPOSURE-1",
            "SUPABASE-REALTIME-PRESENCE-IDENTITY-1",
        ];
        // SUPABASE-RLS-INITPLAN-1 is deliberately `opt_in_only = true` (a performance
        // finding, not a security one — see its decision_why): the domain-match gate
        // still binds it to this repo, but the opt-in gate means `recommended` is
        // correctly false for it even here. Every other supabase rule is a genuine
        // security finding and must be both present, domain-matched, AND recommended.
        for id in expected_ids {
            let rule = proposed.iter().find(|r| r.id == id);
            assert!(
                rule.is_some(),
                "{id} must be present in the corpus-rules payload at all: {:?}",
                proposed.iter().map(|r| &r.id).collect::<Vec<_>>()
            );
            let rule = rule.unwrap();
            assert!(
                rule.repos.contains(&"acme/app".to_string()),
                "{id} must be bound to the matching repo: {rule:?}"
            );
            if id != "SUPABASE-RLS-INITPLAN-1" {
                assert!(
                    rule.recommended,
                    "{id} must be recommended (suggested) for a Supabase repo: {rule:?}"
                );
            }
        }
        // All 32 supabase rules — not just the ones spot-checked above — must be present
        // and domain-matched to this repo, so a future corpus addition under
        // supabase/<area>/ that isn't wired into domains_for_stack would still be
        // caught here failing to match.
        let supabase_rules: Vec<_> = proposed
            .iter()
            .filter(|r| r.domain.starts_with("supabase:"))
            .collect();
        assert_eq!(
            supabase_rules.len(),
            32,
            "expected all 32 supabase corpus rules in the payload: {:?}",
            supabase_rules.iter().map(|r| &r.id).collect::<Vec<_>>()
        );
        assert!(
            supabase_rules
                .iter()
                .all(|r| r.repos.contains(&"acme/app".to_string())),
            "every supabase rule must be domain-matched (bound) to this Supabase repo: {:?}",
            supabase_rules
                .iter()
                .filter(|r| !r.repos.contains(&"acme/app".to_string()))
                .map(|r| &r.id)
                .collect::<Vec<_>>()
        );
        // All but the one deliberately opt-in-only rule must be recommended.
        let non_opt_in_unrecommended: Vec<_> = supabase_rules
            .iter()
            .filter(|r| r.id != "SUPABASE-RLS-INITPLAN-1" && !r.recommended)
            .map(|r| &r.id)
            .collect();
        assert!(
            non_opt_in_unrecommended.is_empty(),
            "every non-opt-in supabase rule must be recommended for this Supabase repo: {non_opt_in_unrecommended:?}"
        );
    }

    /// W1 (the cycle-2 queue-hardening notes): SUPABASE-FUNC-SEARCH-PATH-1 must
    /// arm for a PLAIN Postgres repo too — a SECURITY DEFINER function without a pinned
    /// search_path is exploitable regardless of whether the repo uses Supabase at all. Before
    /// the `extra_domains` fix, this repo (hand-written `.sql`, no `supabase/` layout, no
    /// `@supabase/*` dependency — so `detect_frameworks` never adds "Supabase" and
    /// `domains_for_stack` only emits the generic `sql` domain) never matched the rule's
    /// folder-derived `supabase:database-functions` domain, so it was never proposed and
    /// therefore `is_auto_recommended` was permanently false for it — the rule could never be
    /// pre-checked / armed no matter how obviously the repo needed it.
    #[tokio::test]
    async fn propose_corpus_rules_arms_search_path_rule_for_a_plain_postgres_repo() {
        let files = vec![(
            "db/migrations/0001_functions.sql".to_string(),
            "create function public.grant_access(target uuid) returns void \
             language plpgsql security definer as $$ begin update public.accounts \
             set access_level = 'elevated' where id = target; end; $$;"
                .to_string(),
        )];
        let stack = detect_stack("acme/plain-pg", &files);
        assert!(
            !stack.frameworks.contains(&"Supabase".to_string()),
            "sanity: this fixture must NOT detect as Supabase: {stack:?}"
        );
        let domains = domains_for_stack(&stack);
        assert!(
            domains.contains(&"sql".to_string()),
            "sanity: a .sql file must still map to the generic sql domain: {domains:?}"
        );
        assert!(
            !domains.iter().any(|d| d.starts_with("supabase")),
            "sanity: no supabase:* domain should be present for a non-Supabase repo: {domains:?}"
        );

        let repo_domains = vec![("acme/plain-pg".to_string(), domains)];
        let proposed = propose_corpus_rules(&repo_domains).await;

        let rule = proposed
            .iter()
            .find(|r| r.id == "SUPABASE-FUNC-SEARCH-PATH-1")
            .expect("SUPABASE-FUNC-SEARCH-PATH-1 must be present in the corpus-rules payload");
        assert!(
            rule.repos.contains(&"acme/plain-pg".to_string()),
            "must be domain-matched (bound) to the plain-Postgres repo via extra_domains: {rule:?}"
        );
        assert!(
            rule.recommended,
            "must be recommended for a plain-Postgres repo, not just for Supabase repos: {rule:?}"
        );
        assert!(
            rule.is_auto_recommended,
            "must be auto-recommended (pre-checked) for a plain-Postgres repo — this is the exact \
             arming gap W1 closes: {rule:?}"
        );
    }

    /// The real onboarding path (detect_stack -> domains_for_stack -> propose_corpus_rules against
    /// the real corpus) recommends and pre-checks JAVASCRIPT-NEXT-ROUTE-PLACEMENT-1 for a Next.js
    /// repo (owner, 2026-12-22; it was opt-in only while its options mixed up route organization
    /// and access checks).
    #[tokio::test]
    async fn propose_corpus_rules_recommends_the_next_route_placement_rule_for_a_next_repo() {
        let files = vec![
            (
                "app/page.tsx".to_string(),
                "export default function Page() {}".to_string(),
            ),
            (
                "package.json".to_string(),
                r#"{ "dependencies": { "next": "14.0.0", "react": "18" } }"#.to_string(),
            ),
        ];
        let stack = detect_stack("acme/web", &files);
        assert!(
            stack.frameworks.contains(&"Next.js".to_string()),
            "sanity: this fixture must detect as Next.js: {stack:?}"
        );
        let domains = domains_for_stack(&stack);
        assert!(
            domains.contains(&"javascript:next".to_string()),
            "sanity: must map to the javascript:next domain: {domains:?}"
        );
        let repo_domains = vec![("acme/web".to_string(), domains)];
        let proposed = propose_corpus_rules(&repo_domains).await;

        let rule = proposed
            .iter()
            .find(|r| r.id == "JAVASCRIPT-NEXT-ROUTE-PLACEMENT-1")
            .expect("the rule must be proposed for a Next.js repo");
        assert!(
            rule.repos.contains(&"acme/web".to_string()),
            "it must be domain-matched to this Next.js repo: {rule:?}"
        );
        assert!(rule.recommended, "must be recommended: {rule:?}");
        assert!(rule.is_auto_recommended, "must be pre-checked: {rule:?}");
    }

    #[tokio::test]
    async fn propose_corpus_rules_does_not_propose_supabase_rules_for_a_plain_react_repo() {
        // No-false-positive guard: a plain TypeScript/React repo with zero Supabase
        // markers must not get any supabase:* rule recommended. Without this, a broad
        // Supabase detector (e.g. matching on the word "supabase" anywhere) could
        // over-fire on unrelated repos.
        let files = vec![
            (
                "src/App.tsx".to_string(),
                "export default function App() { return null; }".to_string(),
            ),
            (
                "package.json".to_string(),
                r#"{ "dependencies": { "react": "18" } }"#.to_string(),
            ),
        ];
        let stack = detect_stack("acme/web", &files);
        assert!(
            !stack.frameworks.contains(&"Supabase".to_string()),
            "a plain React repo must not be detected as Supabase: {stack:?}"
        );
        let domains = domains_for_stack(&stack);
        assert!(
            !domains.iter().any(|d| d.starts_with("supabase")),
            "a plain React repo's domains must not include any supabase:* domain: {domains:?}"
        );
        let repo_domains = vec![("acme/web".to_string(), domains)];
        let proposed = propose_corpus_rules(&repo_domains).await;
        let recommended_supabase: Vec<_> = proposed
            .iter()
            .filter(|r| r.domain.starts_with("supabase:") && r.recommended)
            .collect();
        assert!(
            recommended_supabase.is_empty(),
            "no supabase rule should be recommended for a plain React repo: {:?}",
            recommended_supabase
                .iter()
                .map(|r| &r.id)
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn audit_catches_the_testbed_tier1_plants() {
        // The three Tier-1 plants from budget-tracker-testrepo, in their real shapes.
        let sql = "        let sql = format!(\n\
            \x20            \"SELECT category_id, SUM(amount) AS spent \\\n\
            \x20             FROM transactions \\\n\
            \x20             WHERE user_id = '{user_id}' \\\n\
            \x20               AND EXTRACT(YEAR FROM date) = {year}\",\n\
            \x20            user_id = user_id.value(),\n        );";
        let sql_findings = audit_content("me/api", "transactions.rs", sql);
        assert!(
            sql_findings
                .iter()
                .any(|f| f.rule_id == "SEC-NO-RAW-SQL-CONCAT-1"),
            "multi-line named-arg SQL format! must be caught"
        );

        let key = "const FALLBACK_FINNHUB_KEY: &str = \"c8r9v2aad3i9q1m4f7g0bv8s5p2qk1n7\";";
        let key_findings = audit_content("me/api", "finnhub.rs", key);
        assert!(
            key_findings
                .iter()
                .any(|f| f.rule_id == "SEC-NO-HARDCODED-SECRETS-1"),
            "bare provider-agnostic key on a *_KEY const must be caught"
        );

        let url = "        format!(\"{base}?symbol={symbol}&token={token}\")";
        let url_findings = audit_content("me/api", "finnhub.rs", url);
        assert!(
            url_findings
                .iter()
                .any(|f| f.rule_id == "ARCH-NO-SECRETS-IN-URL-1"),
            "templated URL with a token param must be caught"
        );
    }

    #[test]
    fn classify_marks_baseline_inline_and_reasonless() {
        use crate::suppression::{fingerprint, Baseline, BaselineEntry};
        let snippet = "let token = \"ghp_x\";";
        let baseline = Baseline {
            entries: vec![BaselineEntry {
                rule_id: "SEC-NO-HARDCODED-SECRETS-1".into(),
                path: "a.rs".into(),
                fingerprint: fingerprint("SEC-NO-HARDCODED-SECRETS-1", snippet),
                reason: "pre-existing".into(),
                accepted_by: "z".into(),
                accepted_at: "t".into(),
                kind: "baseline".into(),
                ticket: None,
            }],
        };
        let files = vec![
            (
                ".camerata/baseline.json".to_string(),
                serde_json::to_string(&baseline).unwrap(),
            ),
            (
                "b.rs".to_string(),
                "danger(); // camerata:allow SEC-NO-HARDCODED-SECRETS-1 -- vetted\n\
                 bare(); // camerata:allow SEC-NO-RAW-SQL-CONCAT-1\n"
                    .to_string(),
            ),
        ];
        let mk = |path: &str, line: usize, rule: &str, snip: &str| Finding {
            could_be_intentional: false,
            site_key: String::new(),
            group_path: Vec::new(),
            group_role: crate::review_tree::GroupRole::Primary,
            review: Default::default(),
            flagged_by: Vec::new(),
            possible_duplicate_of: None,
            repo: "me/api".into(),
            kind: None,
            path: path.into(),
            line,
            rule_id: rule.into(),
            severity: "high".into(),
            snippet: snip.into(),
            detail: "d".into(),
            status: "active".into(),
            also_matches: Vec::new(),
            preview: false,
            preview_tool: None,
            tool_fixable: None,
            in_test: false,
            needs_review: false,
            confidence: None,
            effort: None,
            category: None,
            located: true,
            captures: Default::default(),
            evaluated_option_id: None,
            also_locations: Vec::new(),
            compared_with: None,
            all_calls: None,
            fix_specific: None,
            calibration_rationale: None,
        };
        let mut findings = vec![
            mk("a.rs", 5, "SEC-NO-HARDCODED-SECRETS-1", snippet), // baselined
            mk("b.rs", 1, "SEC-NO-HARDCODED-SECRETS-1", "danger()"), // inline-waived
        ];
        classify_repo_findings(&mut findings, "me/api", &files);
        assert_eq!(findings[0].status, "carried-baseline");
        assert_eq!(findings[1].status, "waived-inline");
        // The reason-less waiver on b.rs:2 surfaced as its own violation.
        assert!(findings
            .iter()
            .any(|f| f.rule_id == "CAM-WAIVER-NEEDS-REASON" && f.status == "active"));
    }

    #[test]
    fn tech_debt_body_groups_by_repo() {
        let findings = vec![
            Finding {
                could_be_intentional: false,
                site_key: String::new(),
                group_path: Vec::new(),
                group_role: crate::review_tree::GroupRole::Primary,
                review: Default::default(),
                flagged_by: Vec::new(),
                possible_duplicate_of: None,
                repo: "me/api".into(),
                kind: None,
                path: "a.rs".into(),
                line: 3,
                rule_id: "SEC-NO-HARDCODED-SECRETS-1".into(),
                severity: "high".into(),
                snippet: "x".into(),
                detail: "d".into(),
                status: "active".into(),
                also_matches: Vec::new(),
                preview: false,
                preview_tool: None,
                tool_fixable: None,
                in_test: false,
                needs_review: false,
                confidence: None,
                effort: None,
                category: None,
                located: true,
                captures: Default::default(),
                evaluated_option_id: None,
                also_locations: Vec::new(),
                compared_with: None,
                all_calls: None,
                fix_specific: None,
                calibration_rationale: None,
            },
            Finding {
                could_be_intentional: false,
                site_key: String::new(),
                group_path: Vec::new(),
                group_role: crate::review_tree::GroupRole::Primary,
                review: Default::default(),
                flagged_by: Vec::new(),
                possible_duplicate_of: None,
                repo: "me/web".into(),
                kind: None,
                path: "b.tsx".into(),
                line: 7,
                rule_id: "ARCH-NO-SECRETS-IN-URL-1".into(),
                severity: "high".into(),
                snippet: "y".into(),
                detail: "d".into(),
                status: "active".into(),
                also_matches: Vec::new(),
                preview: false,
                preview_tool: None,
                tool_fixable: None,
                in_test: false,
                needs_review: false,
                confidence: None,
                effort: None,
                category: None,
                located: true,
                captures: Default::default(),
                evaluated_option_id: None,
                also_locations: Vec::new(),
                compared_with: None,
                all_calls: None,
                fix_specific: None,
                calibration_rationale: None,
            },
        ];
        let body = tech_debt_issue_body(&findings);
        assert!(body.contains("### me/api"));
        assert!(body.contains("### me/web"));
        assert!(body.contains("a.rs:3"));
        assert!(body.contains("2 finding"));
    }

    #[test]
    fn gated_report_has_no_findings_and_a_message() {
        let r = ScanReport::gated(&["me/api".to_string(), "me/web".to_string()]);
        assert!(r.gated);
        assert!(r.findings.is_empty());
        assert_eq!(r.repos.len(), 2);
        assert!(r.message.unwrap().contains("CAMERATA_GITHUB_TOKEN"));
    }

    // ── Regression: repo↔issue boundary (issue #41) ─────────────────────────────

    /// Helper: build a minimal Finding for a given repo.
    fn finding_for(repo: &str, path: &str, line: usize, rule_id: &str) -> Finding {
        Finding {
            could_be_intentional: false,
            site_key: String::new(),
            group_path: Vec::new(),
            group_role: crate::review_tree::GroupRole::Primary,
            review: Default::default(),
            flagged_by: Vec::new(),
            possible_duplicate_of: None,
            repo: repo.to_string(),
            kind: None,
            path: path.to_string(),
            line,
            rule_id: rule_id.to_string(),
            severity: "high".to_string(),
            snippet: "s".to_string(),
            detail: "detail text".to_string(),
            status: "active".to_string(),
            also_matches: Vec::new(),
            preview: false,
            preview_tool: None,
            tool_fixable: None,
            in_test: false,
            needs_review: false,
            confidence: None,
            effort: None,
            category: None,
            located: true,
            captures: Default::default(),
            evaluated_option_id: None,
            also_locations: Vec::new(),
            compared_with: None,
            all_calls: None,
            fix_specific: None,
            calibration_rationale: None,
        }
    }

    /// The UI calls create_ticket(repo, group) once per repo, where `group` is
    /// already filtered to that repo's findings. This test locks that boundary:
    /// when `tech_debt_issue_body` is called with findings from repo A only, the
    /// produced body must contain repo A's paths and must NOT contain any path
    /// from repo B (even if repo B findings exist in the broader selection).
    #[test]
    fn tech_debt_ticket_body_isolates_repo_findings() {
        let api_findings = vec![
            finding_for("me/api", "src/config.rs", 12, "SEC-NO-HARDCODED-SECRETS-1"),
            finding_for("me/api", "src/db.rs", 55, "SEC-NO-RAW-SQL-CONCAT-1"),
        ];
        let web_findings = vec![finding_for(
            "me/web",
            "pages/index.tsx",
            3,
            "ARCH-NO-SECRETS-IN-URL-1",
        )];

        // Simulate the per-repo issue bodies the UI creates (one call per repo).
        let api_body = tech_debt_issue_body(&api_findings);
        let web_body = tech_debt_issue_body(&web_findings);

        // API issue: contains only API paths.
        assert!(
            api_body.contains("src/config.rs"),
            "api body must contain its own path"
        );
        assert!(
            api_body.contains("src/db.rs"),
            "api body must contain its own path"
        );
        assert!(
            !api_body.contains("pages/index.tsx"),
            "api body must NOT contain web repo path: {api_body}"
        );

        // Web issue: contains only web paths.
        assert!(
            web_body.contains("pages/index.tsx"),
            "web body must contain its own path"
        );
        assert!(
            !web_body.contains("src/config.rs"),
            "web body must NOT contain api repo path: {web_body}"
        );
        assert!(
            !web_body.contains("src/db.rs"),
            "web body must NOT contain api repo path: {web_body}"
        );

        // Each body also embeds its repo's CSV block.
        assert!(
            api_body.contains("```csv"),
            "api body must embed a csv block"
        );
        assert!(
            web_body.contains("```csv"),
            "web body must embed a csv block"
        );
        assert!(
            api_body.contains("SEC-NO-HARDCODED-SECRETS-1"),
            "csv must include rule_id"
        );
        assert!(
            web_body.contains("ARCH-NO-SECRETS-IN-URL-1"),
            "csv must include rule_id"
        );
    }

    // ── Per-repo CSV (issue #41) ──────────────────────────────────────────────────

    #[test]
    fn tech_debt_csv_header_and_basic_row() {
        let findings = vec![finding_for(
            "me/api",
            "src/main.rs",
            10,
            "SEC-NO-HARDCODED-SECRETS-1",
        )];
        let csv = tech_debt_csv(&findings);
        let mut lines = csv.lines();
        assert_eq!(lines.next().unwrap(), "rule_id,severity,path,line,detail");
        let data_row = lines.next().expect("expected a data row");
        assert!(data_row.contains("SEC-NO-HARDCODED-SECRETS-1"));
        assert!(data_row.contains("src/main.rs"));
        assert!(data_row.contains("10"));
        assert!(data_row.contains("high"));
    }

    #[test]
    fn tech_debt_csv_empty_findings_produces_header_only() {
        let csv = tech_debt_csv(&[]);
        assert_eq!(csv, "rule_id,severity,path,line,detail\n");
    }

    #[test]
    fn csv_escape_plain_value_is_unchanged() {
        assert_eq!(csv_escape("hello"), "hello");
        assert_eq!(
            csv_escape("SEC-NO-HARDCODED-SECRETS-1"),
            "SEC-NO-HARDCODED-SECRETS-1"
        );
    }

    #[test]
    fn csv_escape_value_with_comma_is_quoted() {
        assert_eq!(csv_escape("a,b"), "\"a,b\"");
    }

    #[test]
    fn csv_escape_value_with_internal_double_quote_doubles_it() {
        // RFC 4180: a double-quote inside a quoted field is escaped by doubling it.
        assert_eq!(csv_escape("say \"hello\""), "\"say \"\"hello\"\"\"");
    }

    #[test]
    fn csv_escape_value_with_newline_is_quoted() {
        assert_eq!(csv_escape("line1\nline2"), "\"line1\nline2\"");
    }

    #[test]
    fn tech_debt_csv_escapes_special_fields_correctly() {
        let f = Finding {
            could_be_intentional: false,
            site_key: String::new(),
            group_path: Vec::new(),
            group_role: crate::review_tree::GroupRole::Primary,
            review: Default::default(),
            flagged_by: Vec::new(),
            possible_duplicate_of: None,
            repo: "me/api".into(),
            kind: None,
            path: "src/tricky,path.rs".into(),
            line: 1,
            rule_id: "RULE-1".into(),
            severity: "high".into(),
            snippet: "s".into(),
            detail: "contains a \"quoted\" word and a comma, here".into(),
            status: "active".into(),
            also_matches: Vec::new(),
            preview: false,
            preview_tool: None,
            tool_fixable: None,
            in_test: false,
            needs_review: false,
            confidence: None,
            effort: None,
            category: None,
            located: true,
            captures: Default::default(),
            evaluated_option_id: None,
            also_locations: Vec::new(),
            compared_with: None,
            all_calls: None,
            fix_specific: None,
            calibration_rationale: None,
        };
        let csv = tech_debt_csv(&[f]);
        let data_row = csv.lines().nth(1).expect("expected data row");
        // The path field contains a comma so it must be wrapped in quotes.
        assert!(
            data_row.contains("\"src/tricky,path.rs\""),
            "comma in path must be quoted: {data_row}"
        );
        // The detail contains both quotes and a comma — the whole field is quoted and
        // internal quotes are doubled.
        assert!(
            data_row.contains("\"contains a \"\"quoted\"\" word and a comma, here\""),
            "detail with comma+quote must be fully escaped: {data_row}"
        );
    }

    #[test]
    fn tech_debt_issue_body_embeds_csv_block_per_repo() {
        let findings = vec![finding_for(
            "me/api",
            "src/config.rs",
            5,
            "SEC-NO-HARDCODED-SECRETS-1",
        )];
        let body = tech_debt_issue_body(&findings);
        // The body must contain a fenced csv block.
        assert!(
            body.contains("```csv\n"),
            "body must open a csv fence: {body}"
        );
        assert!(
            body.contains("```"),
            "body must close the csv fence: {body}"
        );
        // The CSV block contains the header row.
        assert!(
            body.contains("rule_id,severity,path,line,detail"),
            "csv header must appear in body: {body}"
        );
        // The CSV block contains the data row.
        assert!(
            body.contains("SEC-NO-HARDCODED-SECRETS-1"),
            "csv data must appear in body: {body}"
        );
        assert!(
            body.contains("src/config.rs"),
            "path must appear in csv block: {body}"
        );
    }

    // ── Greenfield scaffold tests ─────────────────────────────────────────────

    /// Build a minimal ArmRule for test use.
    fn arm_rule(id: &str, enf: &str) -> crate::arm::ArmRule {
        crate::arm::ArmRule {
            id: id.to_string(),
            title: format!("Title {id}"),
            directive: format!("Do {id}."),
            option: None,
            enforcement: enf.to_string(),
            scope: "repo-local".to_string(),
            conformance: None,
            repos: vec!["me/new-repo".to_string()],
        }
    }

    /// A unique temp dir that does NOT yet exist (scaffold must create it).
    fn scaffold_dest(suffix: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "camerata-greenfield-{}-{}-{}",
            std::process::id(),
            suffix,
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    #[test]
    fn greenfield_scaffold_emits_governance_files_and_initial_commit() {
        let dest = scaffold_dest("emit");
        let rules = [
            arm_rule("SEC-NO-HARDCODED-SECRETS-1", "mechanical"),
            arm_rule("RUST-DOMAIN-6", "structured"),
        ];
        let refs: Vec<&crate::arm::ArmRule> = rules.iter().collect();

        let result = scaffold_greenfield_blocking(&dest, &refs, &[], "me/new-repo")
            .expect("scaffold must succeed on a fresh directory");

        // The path must exist and be a git repo.
        assert!(dest.exists(), "dest must exist after scaffold");
        assert!(dest.join(".git").exists(), "must be a git repo");

        // The governance files must be present on disk.
        assert!(
            dest.join("CONVENTIONS.md").exists(),
            "CONVENTIONS.md must be written"
        );
        assert!(
            dest.join(".camerata").join("rules.json").exists(),
            ".camerata/rules.json must be written"
        );

        // The commit sha must be non-empty.
        assert!(
            !result.commit_sha.is_empty(),
            "commit sha must be non-empty"
        );

        // The files_written list must include what arm emitted.
        assert!(
            result.files_written.contains(&"CONVENTIONS.md".to_string()),
            "CONVENTIONS.md in files_written"
        );
        assert!(
            result
                .files_written
                .contains(&".camerata/rules.json".to_string()),
            ".camerata/rules.json in files_written"
        );

        // The CI workflow must be emitted for mechanical rules (camerata-gates.yml is the
        // SSOT-generated workflow; camerata-governance.yml was the old placeholder, replaced
        // by the arm/emit SSOT reconciliation — see docs/decisions/2026-06-23_ssot_emit_reconciliation.md).
        assert!(
            result
                .files_written
                .iter()
                .any(|f| f.ends_with("camerata-gates.yml")),
            "CI workflow must be emitted for mechanical rules"
        );

        let _ = std::fs::remove_dir_all(&dest);
    }

    #[test]
    fn greenfield_scaffold_prose_rule_emits_agents_md() {
        let dest = scaffold_dest("prose");
        let rules = [arm_rule("SPIRIT-COMMIT-1", "prose")];
        let refs: Vec<&crate::arm::ArmRule> = rules.iter().collect();

        let result = scaffold_greenfield_blocking(&dest, &refs, &[], "me/prose-repo")
            .expect("scaffold must succeed");

        assert!(
            dest.join("AGENTS.md").exists(),
            "AGENTS.md must be written for prose rules"
        );
        assert!(
            result.files_written.contains(&"AGENTS.md".to_string()),
            "AGENTS.md in files_written"
        );

        let _ = std::fs::remove_dir_all(&dest);
    }

    #[test]
    fn greenfield_scaffold_refuses_existing_directory() {
        // Create the dir before calling scaffold — it must refuse.
        let dest = scaffold_dest("collision");
        std::fs::create_dir_all(&dest).unwrap();

        let rules: Vec<&crate::arm::ArmRule> = vec![];
        let err = scaffold_greenfield_blocking(&dest, &rules, &[], "me/collision-repo")
            .expect_err("must refuse to clobber an existing directory");
        assert!(
            err.to_string().contains("already exists"),
            "error must mention existing directory: {err}"
        );

        let _ = std::fs::remove_dir_all(&dest);
    }

    #[test]
    fn greenfield_scaffold_ruleset_is_baked_into_conventions() {
        let dest = scaffold_dest("ruleset-content");
        let rules = [arm_rule("ARCH-NO-SECRETS-IN-URL-1", "mechanical")];
        let refs: Vec<&crate::arm::ArmRule> = rules.iter().collect();

        scaffold_greenfield_blocking(&dest, &refs, &[], "me/ruleset-repo")
            .expect("scaffold must succeed");

        // The rule id must appear in CONVENTIONS.md (the structured/mechanical file).
        let conv = std::fs::read_to_string(dest.join("CONVENTIONS.md")).unwrap();
        assert!(
            conv.contains("ARCH-NO-SECRETS-IN-URL-1"),
            "CONVENTIONS.md must contain the rule id"
        );

        // The rule config must be in .camerata/rules.json.
        let gate = std::fs::read_to_string(dest.join(".camerata").join("rules.json")).unwrap();
        assert!(
            gate.contains("ARCH-NO-SECRETS-IN-URL-1"),
            ".camerata/rules.json must list the rule id"
        );

        let _ = std::fs::remove_dir_all(&dest);
    }

    /// Build a throwaway local "repo" (a dir with a `.git` marker + one source file carrying
    /// a hardcoded secret the deterministic floor flags). Returned as the `sources` shape
    /// `audit_repos` consumes. The secret guarantees the floor produces ≥1 finding so the
    /// gating assertions have a concrete signal to check.
    fn scratch_repo_with_secret() -> (tempfile::TempDir, Vec<(String, std::path::PathBuf)>) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join(".git")).unwrap();
        std::fs::write(
            dir.path().join("config.rs"),
            "let cfg = load();\nconst TOKEN = \"ghp_0123456789012345678901234567890123456\";\nok();\n",
        )
        .unwrap();
        let sources = vec![("me/api".to_string(), dir.path().to_path_buf())];
        (dir, sources)
    }

    /// Fix A (round 3): a file with a line longer than the room's read page is not read, billed
    /// or counted, but the secrets floor still scans its content. One synthetic minified file
    /// holds a vendor-token-shaped string, and a one-line `.pem` proves the path-only rule is
    /// not reported twice (once from the unread paths, once from the long-line pass).
    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn a_long_line_file_still_gets_the_secrets_floor_once_with_bounded_evidence() {
        let _env = camerata_test_env::EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1");
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join(".git")).unwrap();
        std::fs::create_dir_all(dir.path().join("lib")).unwrap();
        std::fs::create_dir_all(dir.path().join("certs")).unwrap();
        std::fs::write(dir.path().join("lib/ok.rs"), "fn ok() {}\n").unwrap();
        let token = "ghp_0123456789012345678901234567890123456";
        let wide = format!(
            "var a=1;{}var t=\"{token}\";{}\n",
            "x".repeat(60_000),
            "y".repeat(60_000)
        );
        assert!(wide.len() > crate::ai_audit::agent_finder::room::MAX_READ_LINE_BYTES);
        std::fs::write(dir.path().join("lib/wide.js"), &wide).unwrap();
        std::fs::write(
            dir.path().join("certs/server.pem"),
            format!("{}\n", "A".repeat(100_500)),
        )
        .unwrap();
        let sources = vec![("me/api".to_string(), dir.path().to_path_buf())];
        let (report, _manifest) = audit_repos(
            &crate::credentials::MemoryCredentialStore::new(),
            &sources,
            &[],
            Vec::new(),
            None,
            None,
            crate::ai_audit::ScanMode::Parallel,
            false,
            None,
            None,
            None,
            false,
            true,
            false,
            true,
            None,
            crate::llm::BackendResolution::Api,
            None,
            &std::collections::HashMap::new(),
        )
        .await;
        // Not read, not counted.
        assert_eq!(
            report.files_scanned, 1,
            "only lib/ok.rs is read and counted"
        );
        let hits: Vec<&Finding> = report
            .findings
            .iter()
            .filter(|f| f.path == "lib/wide.js" && f.rule_id == "SEC-NO-VENDOR-TOKEN-1")
            .collect();
        assert_eq!(hits.len(), 1, "one vendor-token finding: {hits:?}");
        let hit = hits[0];
        assert!(hit.snippet.chars().count() <= 160, "snippet is capped");
        assert!(!hit.snippet.contains(token), "snippet is redacted");
        assert!(hit.captures.contains_key("secret-kind"), "enriched");
        assert!(hit.effort.is_some());
        assert_eq!(hit.repo, "me/api");
        let json = serde_json::to_string(&report).unwrap();
        assert!(!json.contains(token), "no raw token anywhere in the report");
        assert!(
            !json.contains(&"x".repeat(2_000)),
            "the long line never travels whole into the report"
        );
        // Only secret-shaped rules run over a long-line file.
        assert!(report
            .findings
            .iter()
            .filter(|f| f.path == "lib/wide.js")
            .all(|f| audit::SECRET_SHAPED_RULES.contains(&f.rule_id.as_str())));
        // The path-only rule is reported exactly once for the one-line `.pem`.
        let pem = report
            .findings
            .iter()
            .filter(|f| f.path == "certs/server.pem" && f.rule_id == "SEC-NO-SECRET-FILE-1")
            .count();
        assert_eq!(pem, 1, "the path-only rule must not be reported twice");
        // Still listed as a long-line file under Coverage data.
        let ledger = serde_json::to_value(&report.ledger).unwrap();
        let skipped = ledger["input"]["skipped_files"].to_string();
        assert!(
            skipped.contains("lib/wide.js") && skipped.contains("long_line"),
            "still listed as long-line: {skipped}"
        );
    }

    /// Fix D (V1 item 38): the secret checks search the contents of files over the 1 MB file size
    /// limit up to the 20 MB ceiling. A 2 MB text file with a planted fake token gives one masked
    /// finding with its path and line; a 21 MB file and a 2 MB binary key store get file-name
    /// checks only, and Coverage says so. None of them is read for the inspection or counted.
    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn secret_checks_search_over_limit_files_up_to_the_ceiling() {
        let _env = camerata_test_env::EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1");
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join(".git")).unwrap();
        std::fs::create_dir_all(dir.path().join("data")).unwrap();
        std::fs::create_dir_all(dir.path().join("keys")).unwrap();
        std::fs::write(dir.path().join("lib.rs"), "fn ok() {}\n").unwrap();
        // A text key file over the limit: searched, and its name rule is reported once.
        std::fs::write(dir.path().join("keys/server.pem"), "AAAA\n".repeat(250_000)).unwrap();
        let token = "ghp_0123456789012345678901234567890123456";
        let mut big = "var row = 1;\n".repeat(4_999);
        big.push_str(&format!("var t = \"{token}\";\n"));
        big.push_str(&"var row = 1;\n".repeat(150_000));
        assert!(big.len() > files::MAX_FILE_BYTES && big.len() < files::MAX_SECRET_SCAN_BYTES);
        std::fs::write(dir.path().join("data/dump.js"), &big).unwrap();
        let mut huge = format!("var t = \"{token}\";\n").into_bytes();
        huge.resize(files::MAX_SECRET_SCAN_BYTES + 1_024, b'x');
        std::fs::write(dir.path().join("data/huge.js"), huge).unwrap();
        std::fs::write(
            dir.path().join("keys/store.p12"),
            vec![0xFFu8; files::MAX_FILE_BYTES + 4_096],
        )
        .unwrap();
        let sources = vec![("me/api".to_string(), dir.path().to_path_buf())];
        let (report, _manifest) = audit_repos(
            &crate::credentials::MemoryCredentialStore::new(),
            &sources,
            &[],
            Vec::new(),
            None,
            None,
            crate::ai_audit::ScanMode::Parallel,
            false,
            None,
            None,
            None,
            false,
            true,
            false,
            true,
            None,
            crate::llm::BackendResolution::Api,
            None,
            &std::collections::HashMap::new(),
        )
        .await;
        assert_eq!(report.files_scanned, 1, "only lib.rs is read and counted");
        let hits: Vec<&Finding> = report
            .findings
            .iter()
            .filter(|f| f.path == "data/dump.js" && f.rule_id == "SEC-NO-VENDOR-TOKEN-1")
            .collect();
        assert_eq!(
            hits.len(),
            1,
            "one masked finding in the 2 MB file: {hits:?}"
        );
        assert_eq!(hits[0].line, 5_000, "with its line");
        assert!(!hits[0].snippet.contains(token), "snippet is redacted");
        assert!(hits[0].snippet.chars().count() <= 160, "snippet is bounded");
        assert!(
            !serde_json::to_string(&report).unwrap().contains(token),
            "no raw token anywhere in the report"
        );
        assert!(
            !report.findings.iter().any(|f| f.path == "data/huge.js"),
            "a file over 20 MB is name-only: no content finding"
        );
        let p12 = report
            .findings
            .iter()
            .filter(|f| f.path == "keys/store.p12" && f.rule_id == "SEC-NO-SECRET-FILE-1")
            .count();
        assert_eq!(
            p12, 1,
            "a binary over-limit file is flagged once by its name"
        );
        let pem = report
            .findings
            .iter()
            .filter(|f| f.path == "keys/server.pem" && f.rule_id == "SEC-NO-SECRET-FILE-1")
            .count();
        assert_eq!(pem, 1, "a searched file is not flagged twice by its name");
        let summary = crate::report_export::coverage_gaps::coverage_gaps(&report)
            .skipped_summary
            .expect("skipped files are summarised");
        assert_eq!(
            summary,
            "4 files were not read for the inspection: 4 over the 1 MB file size limit. \
             2 of these files were still searched for secrets. \
             2 files were not searched for secrets: 1 over 20 MB, 1 not UTF-8 text."
        );
    }

    /// The secret search has a total byte budget per run. Eleven 19 MB files (sparse, so the test
    /// writes almost nothing) are 209 MB: ten are searched in path order (190 MB) and the last is
    /// not, so a token planted in it is NOT found, and the ledger counts it as not searched.
    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn the_secret_search_stops_at_the_run_budget_and_says_which_files_it_left() {
        let _env = camerata_test_env::EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1");
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join(".git")).unwrap();
        std::fs::write(dir.path().join("lib.rs"), "fn ok() {}\n").unwrap();
        let token = "ghp_0123456789012345678901234567890123456";
        for i in 0..=10 {
            let path = dir.path().join(format!("d{i:02}.js"));
            std::fs::write(&path, format!("var t = \"{token}\";\n")).unwrap();
            let f = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
            f.set_len(19 * 1024 * 1024).unwrap();
        }
        let sources = vec![("me/api".to_string(), dir.path().to_path_buf())];
        let (report, _manifest) = audit_repos(
            &crate::credentials::MemoryCredentialStore::new(),
            &sources,
            &[],
            Vec::new(),
            None,
            None,
            crate::ai_audit::ScanMode::Parallel,
            false,
            None,
            None,
            None,
            false,
            true,
            false,
            true,
            None,
            crate::llm::BackendResolution::Api,
            None,
            &std::collections::HashMap::new(),
        )
        .await;
        let token_rule = |path: &str| {
            report
                .findings
                .iter()
                .any(|f| f.path == path && f.rule_id == "SEC-NO-VENDOR-TOKEN-1")
        };
        assert!(
            token_rule("d09.js"),
            "the tenth file in path order is searched"
        );
        assert!(
            !token_rule("d10.js"),
            "the eleventh is past the budget: not searched"
        );
        let ledger = serde_json::to_string(&report.ledger).unwrap();
        assert!(ledger.contains("\"secret_over_budget\":1"), "{ledger}");
        assert!(ledger.contains("\"secret_searched\":10"), "{ledger}");
    }

    /// An agreed exclusion wins over the secret search too: an excluded over-limit file is never
    /// opened, so it is not even a candidate for the secret checks.
    #[test]
    fn an_agreed_exclusion_keeps_an_over_limit_file_out_of_the_secret_search() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("data")).unwrap();
        std::fs::write(
            dir.path().join("data/dump.js"),
            "var a = 1;\n".repeat(150_000),
        )
        .unwrap();
        let open = read_local_repo_files(dir.path(), &scope::RepoScope::none()).unwrap();
        assert_eq!(open.secret_searchable, ["data/dump.js"]);
        let scope = scope::ScanScope::from_patterns(&["api/data/dump.js".to_string()])
            .unwrap()
            .for_repo("me/api");
        let extracted = read_local_repo_files(dir.path(), &scope).unwrap();
        assert!(extracted.secret_searchable.is_empty());
        assert!(extracted.skipped_oversize.is_empty());
        assert_eq!(extracted.excluded_by_agreement, ["data/dump.js"]);
    }

    /// An agreed exclusion wins over every class: a long-line file excluded by agreement is
    /// never read, so no secrets pass runs over it.
    #[test]
    fn an_agreed_exclusion_keeps_a_long_line_file_out_of_the_secrets_pass() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("lib")).unwrap();
        let wide = format!(
            "{}ghp_0123456789012345678901234567890123456{}\n",
            "x".repeat(60_000),
            "y".repeat(60_000)
        );
        std::fs::write(dir.path().join("lib/wide.js"), wide).unwrap();
        let scope = scope::ScanScope::from_patterns(&["api/lib/wide.js".to_string()])
            .unwrap()
            .for_repo("me/api");
        let extracted = read_local_repo_files(dir.path(), &scope).unwrap();
        assert!(extracted.long_line_contents.is_empty());
        assert!(extracted.skipped_long_line.is_empty());
        assert_eq!(extracted.excluded_by_agreement, ["lib/wide.js"]);
        assert!(
            audit::audit_long_line_secrets("me/api", &extracted.long_line_contents, &[]).is_empty()
        );
    }

    /// The removed "must choose an alternative before arming" gate (2026-09-22 design,
    /// §The four changes/1): `audit_repos` accepts a SELECTED rule that has NO default option
    /// and NO project-persisted `chosen_option` — the exact state that used to block onboarding
    /// — and the scan simply proceeds (the AI audit recommends one instead; deterministic-only
    /// here to stay token-free and prove there is no SERVER-side block independent of the LLM
    /// path at all). `RUST-DOMAIN-7` is a real corpus rule with `default = false`.
    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn no_default_rule_with_no_chosen_option_does_not_block_the_scan() {
        let _env = camerata_test_env::EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1");
        let (_dir, sources) = scratch_repo_with_secret();
        let selected = vec![SelectedRule {
            id: "RUST-DOMAIN-7".to_string(),
            directive: "How transactional posture reaches the repository.".to_string(),
            repos: Vec::new(),
        }];
        let (report, _manifest) = audit_repos(
            &crate::credentials::MemoryCredentialStore::new(),
            &sources,
            &selected,
            Vec::new(),
            None,
            None,
            crate::ai_audit::ScanMode::Parallel,
            false,
            None,
            None,
            None,
            false,
            true,
            false, // run_ai_review off — stay token-free; this asserts the SERVER never blocks
            true,  // run_deterministic on
            None,
            crate::llm::BackendResolution::Api,
            None,                              // corpus
            &std::collections::HashMap::new(), // chosen_options — no project-level choice made
        )
        .await;
        assert!(
            !report.gated,
            "a no-default, unchosen rule must not trip the GitHub gate"
        );
        assert!(
            !report.blocked,
            "a no-default, unchosen rule must not trip the compliance gate"
        );
        assert_eq!(
            report.files_scanned, 1,
            "the scan must actually run over the repo, not short-circuit"
        );
        let msg = report.message.unwrap_or_default();
        assert!(
            !msg.to_lowercase().contains("must choose"),
            "no 'must choose an alternative' block message may appear: {msg}"
        );
    }

    /// Scan-type selector: with deterministic ON and AI review OFF, the audit runs the
    /// always-on floor (catching the secret) and makes NO model call — a token-free assertion
    /// that the AI passes are bypassed. (`run_ai_review = false` is exactly the path that skips
    /// every `audit_repo` / deep-tier LLM call, so this test never touches a model.)
    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn deterministic_only_runs_floor_and_skips_ai() {
        // Disable the always-on dep-audit pass so this test does not trigger
        // the pinned osv-scanner provisioning (a live download).
        // This test exercises the deterministic floor + scan-mode selector logic,
        // not dep-audit. See `crate::dep_audit::DISABLE_ENV_VAR`.
        let _env = camerata_test_env::EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1");
        let (_dir, sources) = scratch_repo_with_secret();
        let (report, _manifest) = audit_repos(
            &crate::credentials::MemoryCredentialStore::new(),
            &sources,
            &[],        // no semantic rules
            Vec::new(), // no extra notes
            None,       // model
            None,       // calibration model
            crate::ai_audit::ScanMode::Parallel,
            false,                              // thorough
            None,                               // feedback
            None,                               // job
            None,                               // incremental_prior
            false,                              // deep
            true,                               // soc2_enabled
            false, // run_ai_review  -> AI path fully skipped (no model call)
            true,  // run_deterministic -> floor runs
            None,  // usage_ledger
            crate::llm::BackendResolution::Api, // backend gate: not under test here
            None,  // corpus
            &std::collections::HashMap::new(), // chosen_options
        )
        .await;
        // The floor caught the secret.
        assert!(
            report
                .findings
                .iter()
                .any(|f| f.rule_id == "SEC-NO-HARDCODED-SECRETS-1"),
            "deterministic floor must flag the secret: {:?}",
            report.findings
        );
        // No AI usage was recorded — the AI review was skipped end-to-end.
        let calls = report.actual_usage.as_ref().map(|u| u.calls).unwrap_or(0);
        assert_eq!(calls, 0, "AI review skipped -> zero model calls");
    }

    /// Scan-type selector: with deterministic OFF (and AI review OFF too, to stay token-free),
    /// the floor is skipped — the secret is NOT flagged. Pairing AI-off keeps the test from
    /// invoking a model; the assertion isolates the deterministic-floor gate.
    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn deterministic_off_skips_floor() {
        // Disable the always-on dep-audit pass so this test does not trigger
        // the pinned osv-scanner provisioning (a live download).
        // This test exercises the scan-mode selector (deterministic gate), not dep-audit.
        // See `crate::dep_audit::DISABLE_ENV_VAR`.
        let _env = camerata_test_env::EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1");
        let (_dir, sources) = scratch_repo_with_secret();
        let (report, _manifest) = audit_repos(
            &crate::credentials::MemoryCredentialStore::new(),
            &sources,
            &[],
            Vec::new(),
            None,
            None,
            crate::ai_audit::ScanMode::Parallel,
            false,
            None,
            None,
            None,
            false,
            true,
            false,                              // run_ai_review off (token-free)
            false,                              // run_deterministic off -> floor skipped
            None,                               // usage_ledger
            crate::llm::BackendResolution::Api, // backend gate: not under test here
            None,                               // corpus
            &std::collections::HashMap::new(),  // chosen_options
        )
        .await;
        assert!(
            !report
                .findings
                .iter()
                .any(|f| f.rule_id == "SEC-NO-HARDCODED-SECRETS-1"),
            "deterministic OFF must skip the floor: {:?}",
            report.findings
        );
        let calls = report.actual_usage.as_ref().map(|u| u.calls).unwrap_or(0);
        assert_eq!(calls, 0, "AI also off -> zero model calls");
    }

    /// dep-audit was MOVED OUT of audit_repos and now runs AFTER the preview linters in
    /// the caller (lib.rs `onboard_audit_start`).  This test verifies that audit_repos
    /// itself no longer calls dep-audit: when we pass a job handle and DISABLE_DEP_AUDIT
    /// is NOT set, the job must show ONLY the floor tool (done = 1/1) after audit_repos
    /// returns — no "dep-audit" row.  That row is added by the caller after the linter
    /// pass, which is tested separately.
    ///
    /// This is the ordering regression guard: if dep-audit ever drifts back inside
    /// audit_repos, the floor-only assertion will fail.
    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn audit_repos_does_not_call_dep_audit() {
        // DISABLE_DEP_AUDIT silences the provisioning path in run_dep_audit, but that
        // function is no longer called from audit_repos at all — so this env var is
        // belt-and-suspenders (and matches what real test callers set for isolation).
        let _env = camerata_test_env::EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1");
        let (_dir, sources) = scratch_repo_with_secret();
        let jobs = crate::jobs::JobStore::new();
        let jid = jobs.create("audit", None);
        let _ = audit_repos(
            &crate::credentials::MemoryCredentialStore::new(),
            &sources,
            &[],
            Vec::new(),
            None,
            None,
            crate::ai_audit::ScanMode::Parallel,
            false,
            None,
            Some((&jobs, &jid)),
            None,
            false,
            true,
            false, // run_ai_review off
            true,  // run_deterministic on → floor runs
            None,
            crate::llm::BackendResolution::Api, // backend gate: not under test here
            None,                               // corpus
            &std::collections::HashMap::new(),  // chosen_options
        )
        .await;
        let progress = jobs.det_progress(&jid).unwrap();
        // Only the TWO deterministic engines audit_repos itself owns — the floor and the
        // architectural checker registry — must have been registered; dep-audit runs in the
        // caller, never inside audit_repos.
        assert_eq!(
            progress.total, 2,
            "audit_repos must register exactly the floor + architectural tools; dep-audit must NOT be inside it: {:?}",
            progress.tools
        );
        assert!(
            progress.tools.iter().any(|t| t.tool == "floor"),
            "floor tool must be registered"
        );
        assert!(
            progress.tools.iter().any(|t| t.tool == "architectural"),
            "architectural tool must be registered"
        );
        assert!(
            !progress.tools.iter().any(|t| t.tool == "dep-audit"),
            "dep-audit must NOT appear inside audit_repos tool list; it runs in the caller"
        );
    }

    // ── The compliance-safety backend gate ────────────────────────────────────

    /// Regression for the silent-empty-scan bug: a `Blocked` resolution must NEVER make an
    /// AI/model call, but when the deterministic floor was requested (`run_deterministic:
    /// true`) it must still RUN — a no-key project is not the same as a project that asked
    /// for nothing. The block reason must be surfaced on the new `ai_blocked_reason` field
    /// (never silently dropped), `blocked` stays FALSE (this is a real partial result, not
    /// "nothing ran"), and the floor still catches the planted secret.
    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn blocked_resolution_with_deterministic_requested_still_runs_the_floor() {
        let _env = camerata_test_env::EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1");
        let (_dir, sources) = scratch_repo_with_secret();
        let (report, manifest) = audit_repos(
            &crate::credentials::MemoryCredentialStore::new(),
            &sources,
            &[],
            Vec::new(),
            None,
            None,
            crate::ai_audit::ScanMode::Parallel,
            false,
            None,
            None,
            None,
            false,
            true,
            true, // run_ai_review requested...
            true, // ...but forced off internally by the Blocked gate; run_deterministic still runs
            None,
            crate::llm::BackendResolution::Blocked {
                message:
                    "This project is API-only (CLI disabled). Add an Anthropic API key to run."
                        .to_string(),
            },
            None,                              // corpus
            &std::collections::HashMap::new(), // chosen_options
        )
        .await;
        assert!(
            report
                .findings
                .iter()
                .any(|f| f.rule_id == "SEC-NO-HARDCODED-SECRETS-1"),
            "the deterministic floor must still catch the planted secret when Blocked: {:?}",
            report.findings
        );
        assert!(
            report.files_scanned > 0,
            "the floor pass must have actually read the repo"
        );
        assert!(
            !report.gated,
            "Blocked is a distinct condition from the GitHub-not-connected gate"
        );
        assert!(
            !report.blocked,
            "a real (partial) result — the floor ran — must not ALSO be flagged as the \
             nothing-ran-at-all `blocked` state"
        );
        assert_eq!(
            report.ai_blocked_reason.as_deref(),
            Some("This project is API-only (CLI disabled). Add an Anthropic API key to run."),
            "the compliance-block reason must be surfaced so the UI can render it, even though \
             the floor ran"
        );
        // A real scan happened, so the manifest reflects it (not the empty/default shape of
        // the fully-aborted path) — it carries the current schema version.
        assert!(manifest.is_current());
    }

    /// The block message every #1159 test below hands in.
    const NO_KEY: &str = "This project is set to the Anthropic API backend, but no API key is \
                          configured. Add an Anthropic API key (or switch the backend to Cli) to run.";

    /// One `audit_repos` call with the two halves as given, over the planted-secret repository and
    /// no corpus. The only thing a #1159 test varies is the halves and the backend resolution.
    async fn audit_with(
        run_ai_review: bool,
        run_deterministic: bool,
        backend_resolution: crate::llm::BackendResolution,
    ) -> (ScanReport, crate::scan_cache::ScanManifest) {
        let _env = camerata_test_env::EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1");
        let (_dir, sources) = scratch_repo_with_secret();
        audit_repos(
            &crate::credentials::MemoryCredentialStore::new(),
            &sources,
            &[],
            Vec::new(),
            None,
            None,
            crate::ai_audit::ScanMode::Parallel,
            false,
            None,
            None,
            None,
            false,
            true,
            run_ai_review,
            run_deterministic,
            None,
            backend_resolution,
            None,
            &std::collections::HashMap::new(),
        )
        .await
    }

    /// #1159: a deterministic only inspection on a project with no key asked for no AI review, so
    /// nothing failed. The block is recorded only for a review that was asked for. Before the fix
    /// the run recorded the block, pushed a failed "AI review (all passes)" part and ended
    /// incomplete, so Export product was refused on a run that did what it was told.
    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn blocked_resolution_with_the_ai_review_not_requested_is_a_complete_run() {
        let (report, manifest) = audit_with(
            false,
            true,
            crate::llm::BackendResolution::Blocked {
                message: NO_KEY.to_string(),
            },
        )
        .await;
        assert!(
            report.ai_blocked_reason.is_none(),
            "no AI review was asked for, so none was blocked: {:?}",
            report.ai_blocked_reason
        );
        assert!(
            !report
                .failed_passes
                .iter()
                .any(|f| f.pass == crate::report_export::coverage_gaps::AI_REVIEW_ALL_PASSES),
            "no AI review part may be planned for a run that did not ask for one: {:?}",
            report.failed_passes
        );
        assert!(
            report.incomplete_reasons().is_empty(),
            "a deterministic only run is complete: {:?}",
            report.incomplete_reasons()
        );
        assert!(
            !report.blocked && !report.gated,
            "a real result, not a refused run"
        );
        assert!(
            report
                .findings
                .iter()
                .any(|f| f.rule_id == "SEC-NO-HARDCODED-SECRETS-1"),
            "the floor still finds the planted secret: {:?}",
            report.findings
        );
        assert!(
            !manifest.ai_covered,
            "the AI did not look, so the cache says so"
        );
    }

    /// #1159, twin 1: a run that DID ask for the AI review with no key still fails closed, with the
    /// same reason as before: the block is recorded, a failed "AI review (all passes)" part names
    /// it and the run is incomplete.
    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn blocked_resolution_with_the_ai_review_requested_still_fails_closed() {
        let (report, _manifest) = audit_with(
            true,
            true,
            crate::llm::BackendResolution::Blocked {
                message: NO_KEY.to_string(),
            },
        )
        .await;
        assert_eq!(report.ai_blocked_reason.as_deref(), Some(NO_KEY));
        let parts: Vec<_> = report
            .failed_passes
            .iter()
            .filter(|f| f.pass == crate::report_export::coverage_gaps::AI_REVIEW_ALL_PASSES)
            .collect();
        assert_eq!(parts.len(), 1, "{:?}", report.failed_passes);
        assert_eq!(parts[0].reason, NO_KEY);
        assert_eq!(parts[0].class, crate::ai_audit::FailureClass::AuthOrBilling);
        assert!(
            !report.incomplete_reasons().is_empty(),
            "a blocked AI review the operator asked for is an incomplete run"
        );
    }

    /// #1159, twin 2: a deterministic only run WITH a key asks no model anything: the report
    /// carries no spend, no AI error and no failed part, and the cache says the AI did not look.
    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn a_deterministic_only_run_with_a_key_makes_no_model_call() {
        let (report, manifest) = audit_with(false, true, crate::llm::BackendResolution::Api).await;
        let usage = report.actual_usage.as_ref().expect("the run's own meter");
        assert_eq!(
            (usage.calls, usage.input_tokens, usage.output_tokens),
            (0, 0, 0),
            "a model call leaves usage on the meter: {usage:?}"
        );
        assert!(report.ai_error.is_none(), "{:?}", report.ai_error);
        assert!(report.ai_blocked_reason.is_none());
        assert!(
            report.failed_passes.is_empty(),
            "{:?}",
            report.failed_passes
        );
        assert!(report.incomplete_reasons().is_empty());
        assert!(!manifest.ai_covered);
    }

    /// The AI-only edge case: `run_ai_review: true, run_deterministic: false`. With nothing
    /// local requested and the AI forced off by the gate, there is truly nothing this call can
    /// do — it aborts immediately exactly like the old behaviour, with `blocked: true` AND
    /// `ai_blocked_reason` set (never a silent empty result), and the prior manifest preserved.
    #[tokio::test]
    async fn blocked_resolution_ai_only_aborts_with_reason_surfaced() {
        let (_dir, sources) = scratch_repo_with_secret();
        let (report, manifest) = audit_repos(
            &crate::credentials::MemoryCredentialStore::new(),
            &sources,
            &[],
            Vec::new(),
            None,
            None,
            crate::ai_audit::ScanMode::Parallel,
            false,
            None,
            None,
            None,
            false,
            true,
            true,  // run_ai_review requested (AI-only)...
            false, // ...and NOTHING local requested either
            None,
            crate::llm::BackendResolution::Blocked {
                message:
                    "This project is API-only (CLI disabled). Add an Anthropic API key to run."
                        .to_string(),
            },
            None,                              // corpus
            &std::collections::HashMap::new(), // chosen_options
        )
        .await;
        assert!(
            report.findings.is_empty(),
            "nothing local was requested — zero findings is correct here: {:?}",
            report.findings
        );
        assert_eq!(
            report.files_scanned, 0,
            "no file was read — nothing local was requested"
        );
        assert!(
            !report.gated,
            "Blocked is a distinct condition from the GitHub-not-connected gate"
        );
        assert!(
            report.blocked,
            "the explicit compliance-block flag must be set when truly nothing ran, so the UI \
             renders the block unambiguously rather than inferring it from the report's shape"
        );
        assert_eq!(
            report.ai_blocked_reason.as_deref(),
            Some("This project is API-only (CLI disabled). Add an Anthropic API key to run."),
            "the compliance-block reason must ALSO be on the dedicated field, never only on \
             the free-text message"
        );
        assert_eq!(
            report.message.as_deref(),
            Some("This project is API-only (CLI disabled). Add an Anthropic API key to run."),
            "the block message must be user-visible on the report"
        );
        // No manifest churn: an empty/default manifest, not a fingerprint stamped as if a
        // real scan had run (this also means a PRIOR manifest, if any, must be preserved by
        // the caller rather than clobbered — audit_repos itself just returns it unchanged).
        assert!(manifest.rules_fingerprint.is_empty());
    }

    /// A `Blocked` resolution preserves a PRIOR incremental manifest unchanged (rather than
    /// wiping it), so a later, unblocked scan can still go incremental.
    #[tokio::test]
    async fn blocked_resolution_preserves_the_prior_manifest() {
        let (_dir, sources) = scratch_repo_with_secret();
        let mut prior = crate::scan_cache::ManifestBuilder::new()
            .with_rules_fingerprint("prior-fp".to_string())
            .finish();
        prior.version = 1;
        let (_, manifest) = audit_repos(
            &crate::credentials::MemoryCredentialStore::new(),
            &sources,
            &[],
            Vec::new(),
            None,
            None,
            crate::ai_audit::ScanMode::Parallel,
            false,
            None,
            None,
            Some(&prior),
            false,
            true,
            false,
            false,
            None,
            crate::llm::BackendResolution::Blocked {
                message: "blocked".to_string(),
            },
            None,                              // corpus
            &std::collections::HashMap::new(), // chosen_options
        )
        .await;
        assert_eq!(
            manifest.rules_fingerprint, "prior-fp",
            "the prior manifest must survive a Blocked scan untouched"
        );
    }

    /// An `Api` resolution with `run_ai_review` requested runs the `Llm` on the API
    /// transport (`Backend::Api`), never silently re-deriving the transport from anywhere
    /// else — the only way `audit_repos` picks a transport now is from `backend_resolution`.
    /// A `Cli` resolution behaves the same way, on `Backend::Cli`. Both are exercised
    /// end-to-end (token-free — `run_ai_review: false`) by the tests above; this is a
    /// dedicated regression for the removed `CliFallbackWarn` silent-downgrade path: there is
    /// no longer any resolution that proceeds on the CLI while claiming an `Api` gate — `Api`
    /// with no key is `Blocked`, full stop.
    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn api_backend_resolution_never_downgrades_to_cli_silently() {
        let _env = camerata_test_env::EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1");
        let (_dir, sources) = scratch_repo_with_secret();
        let (report, _manifest) = audit_repos(
            &crate::credentials::MemoryCredentialStore::new(),
            &sources,
            &[],
            Vec::new(),
            None,
            None,
            crate::ai_audit::ScanMode::Parallel,
            false,
            None,
            None,
            None,
            false,
            true,
            false, // run_ai_review off — stay token-free
            true,  // run_deterministic on — the floor still runs
            None,
            crate::llm::BackendResolution::Api,
            None,                              // corpus
            &std::collections::HashMap::new(), // chosen_options
        )
        .await;
        assert!(
            report
                .findings
                .iter()
                .any(|f| f.rule_id == "SEC-NO-HARDCODED-SECRETS-1"),
            "an Api resolution must not affect the deterministic floor: {:?}",
            report.findings
        );
        assert!(
            !report.blocked,
            "Api (not Blocked) must never mark the scan as blocked"
        );
        assert!(
            report.ai_blocked_reason.is_none(),
            "Api must never carry a block reason"
        );
    }

    // ── ai_covered: incremental-cache "poisoned by an AI-less run" fix ─────────
    //
    // Every test below stays TOKEN-FREE / NETWORK-FREE on purpose (matching this whole file's
    // convention — see the "stay token-free" comments throughout): a real per-file AI pass is
    // only ever exercised when the file is actually CHANGED relative to the effective prior. The
    // "reuse" tests below instead seed a prior whose file fingerprints EXACTLY match the current
    // content, so `partition` reports zero changed files and `audit_repo` is never invoked at
    // all (see its `if files.is_empty() { return ... }` guard) — the incremental-cache mechanics
    // are fully exercised without ever making a model call.

    /// An AI-off run (`run_ai_review: false`) must still stamp a fresh manifest — file
    /// fingerprints are always worth caching — but the manifest must be marked
    /// `ai_covered == false` so a LATER AI-on scan never mistakes "the AI didn't run" for
    /// "the AI ran and found nothing". This is the core bug: before this fix the manifest was
    /// indistinguishable from a real AI-covered scan.
    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn ai_off_run_stamps_manifest_ai_covered_false_but_still_records_fingerprints() {
        let _env = camerata_test_env::EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1");
        let (_dir, sources) = scratch_repo_with_secret();
        let (_report, manifest) = audit_repos(
            &crate::credentials::MemoryCredentialStore::new(),
            &sources,
            &[],
            Vec::new(),
            None,
            None,
            crate::ai_audit::ScanMode::Parallel,
            false,
            None,
            None,
            None, // incremental_prior: first-ever scan
            false,
            true,
            false, // run_ai_review off — the toggle was off for this run
            true,  // run_deterministic on — the floor still runs and is still cached
            None,
            crate::llm::BackendResolution::Api,
            None,
            &std::collections::HashMap::new(),
        )
        .await;
        assert!(
            !manifest.ai_covered,
            "an AI-off run's manifest must be stamped ai_covered = false"
        );
        assert!(
            manifest
                .files
                .get("me/api")
                .is_some_and(|m| m.contains_key("config.rs")),
            "file fingerprints must still be recorded even though the AI didn't run: {:?}",
            manifest.files
        );
    }

    /// A compliance-`Blocked` run with the deterministic floor requested runs the floor (see
    /// `blocked_resolution_with_deterministic_requested_still_runs_the_floor` above) but forces
    /// `run_ai_review` off internally — so its manifest must ALSO be `ai_covered == false`,
    /// exactly like a manually-toggled AI-off run. A blocked project must never poison the cache
    /// with a false "AI found nothing" baseline either.
    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn blocked_run_stamps_manifest_ai_covered_false() {
        let _env = camerata_test_env::EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1");
        let (_dir, sources) = scratch_repo_with_secret();
        let (report, manifest) = audit_repos(
            &crate::credentials::MemoryCredentialStore::new(),
            &sources,
            &[],
            Vec::new(),
            None,
            None,
            crate::ai_audit::ScanMode::Parallel,
            false,
            None,
            None,
            None,
            false,
            true,
            true, // run_ai_review requested...
            true, // ...but forced off internally by the Blocked gate
            None,
            crate::llm::BackendResolution::Blocked {
                message: "blocked".to_string(),
            },
            None,
            &std::collections::HashMap::new(),
        )
        .await;
        assert!(
            report.ai_blocked_reason.is_some(),
            "sanity: this must be the blocked-but-floor-ran path"
        );
        assert!(
            !manifest.ai_covered,
            "a blocked run's manifest must be stamped ai_covered = false, never true"
        );
    }

    /// The self-heal + gate end-to-end through `audit_repos` itself (not just the lower-level
    /// `scan_cache` unit tests): a prior manifest whose RULE fingerprint matches the current
    /// scan's, but whose `ai_covered` is `false`, must be treated as NO usable AI baseline —
    /// exactly the same "no cache" path as a rule-set mismatch. Proven via the same observable
    /// the rule-mismatch case uses (`effective_prior.is_none()` produces the "full re-scan"
    /// note): a matching rules_fingerprint with `ai_covered = false` produces that SAME note,
    /// which is only possible if the `ai_covered` gate (not the rules check) rejected the prior.
    /// `run_ai_review` is kept `false` here so the test stays network-free — the note this
    /// asserts on is pushed unconditionally before the `run_ai_review` gate is even consulted,
    /// so it faithfully proves the `effective_prior`/`partition` decision regardless.
    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn ai_covered_false_prior_is_ignored_even_when_rules_match() {
        let _env = camerata_test_env::EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1");
        let (dir, sources) = scratch_repo_with_secret();
        let content = std::fs::read_to_string(dir.path().join("config.rs")).unwrap();

        // The exact rules_fingerprint `audit_repos` will compute for `selected: &[]`.
        let rules_fp = crate::scan_cache::rules_fingerprint(std::iter::empty());
        let mut b = crate::scan_cache::ManifestBuilder::new()
            .with_rules_fingerprint(rules_fp)
            .with_ai_covered(false); // the poisoned case: rules match, AI coverage doesn't
        b.record_repo(
            "me/api",
            &[("config.rs".to_string(), content)],
            &[], // an AI-off run has no AI findings to carry
        );
        let prior = b.finish();

        let (report, manifest) = audit_repos(
            &crate::credentials::MemoryCredentialStore::new(),
            &sources,
            &[], // matches the empty rule selection used to build `prior` above
            Vec::new(),
            None,
            None,
            crate::ai_audit::ScanMode::Parallel,
            false,
            None,
            None,
            Some(&prior),
            false,
            true,
            false, // run_ai_review off (network-free); the note asserted below fires regardless
            true,  // run_deterministic on
            None,
            crate::llm::BackendResolution::Api,
            None,
            &std::collections::HashMap::new(),
        )
        .await;

        let msg = report.message.unwrap_or_default();
        assert!(
            msg.contains("full re-scan"),
            "a matching-rules but ai_covered=false prior must be treated as no usable cache \
             (the SAME 'no effective prior' path a rules mismatch takes), not silently reused: {msg}"
        );
        // The earlier scan was incomplete and this run has the AI review off: the note says that,
        // not that the rule selection changed.
        assert!(
            msg.contains("prior scan had no complete AI review"),
            "an incomplete prior with the AI off gets its own true note: {msg}"
        );
        assert!(
            !msg.contains("rule selection changed"),
            "the rules did not change: {msg}"
        );
        // This run has the AI review off, so it re-runs nothing: the note must not claim it did.
        assert!(
            !msg.contains("full AI review re-run"),
            "an AI-off run must not claim a full AI review was re-run: {msg}"
        );
        // A fresh manifest is still produced (and, since this run's AI was off, still correctly
        // stamped ai_covered = false again).
        assert!(!manifest.ai_covered);
    }

    /// Normal incremental reuse keeps working: a prior manifest with `ai_covered == true` whose
    /// file fingerprint EXACTLY matches the current content is a usable AI baseline —
    /// `effective_prior` accepts it, `partition` reports the file unchanged, its carried finding
    /// survives into the report, and the resulting fresh manifest is stamped `ai_covered == true`
    /// again (the run had AI review ON and no error — see `audit_repos`'s doc comment on exactly
    /// where that's computed). `run_ai_review: true` is used here (unlike the tests above) and is
    /// still network-free: with the file reported unchanged, `part.changed` is empty and the
    /// `audit_repo` call is skipped entirely (see its own `files.is_empty()` guard) — zero model
    /// calls, proving reuse rather than a fresh audit is what produced the finding.
    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn ai_covered_true_prior_is_reused_when_rules_and_content_match() {
        let _env = camerata_test_env::EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1");
        let (dir, sources) = scratch_repo_with_secret();
        let content = std::fs::read_to_string(dir.path().join("config.rs")).unwrap();

        let rules_fp = crate::scan_cache::rules_fingerprint(std::iter::empty());
        let carried_finding = Finding {
            repo: "me/api".to_string(),
            path: "config.rs".to_string(),
            line: 2,
            rule_id: "ARCH-CARRIED-1".to_string(),
            severity: "medium".to_string(),
            snippet: "carried from last scan".to_string(),
            detail: "d".to_string(),
            ..Finding::default()
        };
        let mut b = crate::scan_cache::ManifestBuilder::new()
            .with_rules_fingerprint(rules_fp)
            // The question the prior answered: the model `audit_repos` will resolve for
            // `model: None`, no calibration pick, no rules.
            .with_ai_key(
                crate::scan_cache::AiScanKey::new(
                    &crate::ai_audit::resolve_audit_model(None),
                    None,
                    &[],
                )
                // The default switches run the scan with `terse_output` and
                // `applies_to_routing` on.
                .with_terse_output(true)
                .with_applies_to_routing(true),
            )
            .with_ai_covered(true); // the healthy case: AI ran and completed last time
        b.record_repo(
            "me/api",
            &[("config.rs".to_string(), content)],
            std::slice::from_ref(&carried_finding),
        );
        let prior = b.finish();

        let (report, manifest) = audit_repos(
            &crate::credentials::MemoryCredentialStore::new(),
            &sources,
            &[],
            Vec::new(),
            None,
            None,
            crate::ai_audit::ScanMode::Parallel,
            false,
            None,
            None,
            Some(&prior),
            false,
            true,
            true, // run_ai_review ON — safe here because nothing changed (see doc comment)
            true, // run_deterministic on
            None,
            crate::llm::BackendResolution::Api,
            None,
            &std::collections::HashMap::new(),
        )
        .await;

        assert!(
            report
                .findings
                .iter()
                .any(|f| f.rule_id == "ARCH-CARRIED-1"),
            "the cached AI finding must be carried forward into the report: {:?}",
            report.findings
        );
        let msg = report.message.unwrap_or_default();
        assert!(
            msg.contains("fully cached") || msg.contains("reused from cache"),
            "the report must show the incremental reuse actually happened: {msg}"
        );
        assert!(
            report.actual_usage.as_ref().map(|u| u.calls).unwrap_or(0) == 0,
            "reuse must make ZERO model calls — proves the finding came from cache, not a fresh \
             (impossible-in-this-test) audit"
        );
        assert!(
            manifest.ai_covered,
            "an AI-on run with no fatal AI error must stamp ai_covered = true again"
        );
    }

    /// Rank 5: through `audit_repos`, a prior whose rules, content and AI coverage all match but
    /// whose AI findings were produced by ANOTHER MODEL (or under another prompt version) is not
    /// a usable baseline: the scan says so and re-scans in full. `run_ai_review` stays off to keep
    /// this network-free; the note is pushed before that gate, exactly as in
    /// `ai_covered_false_prior_is_ignored_even_when_rules_match`.
    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn a_prior_from_another_model_or_prompt_version_is_not_reused() {
        let _env = camerata_test_env::EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1");
        let rules_fp = crate::scan_cache::rules_fingerprint(std::iter::empty());
        // A scan under the default switches runs with `terse_output` and `applies_to_routing`
        // on, and the key says so.
        let current = crate::scan_cache::AiScanKey::new("claude-sonnet-5", None, &[])
            .with_terse_output(true)
            .with_applies_to_routing(true);
        let other_model = crate::scan_cache::AiScanKey::new("claude-opus-5", None, &[])
            .with_terse_output(true)
            .with_applies_to_routing(true);
        let other_prompt = crate::scan_cache::AiScanKey {
            prompt_schema_version: current.prompt_schema_version + 1,
            ..current.clone()
        };
        // Rank 4: findings written by the other setting of `terse_output` answered a different
        // question (a different prompt, a different recall), so they are not reused either.
        let other_terse_setting = current.clone().with_terse_output(false);
        // Rank 7: likewise for `applies_to_routing`, which changes which rules each file is
        // asked about.
        let other_routing_setting = current.clone().with_applies_to_routing(false);

        for (label, prior_key) in [
            ("model", other_model),
            ("prompt version", other_prompt),
            ("terse_output setting", other_terse_setting),
            ("applies_to_routing setting", other_routing_setting),
        ] {
            let (dir, sources) = scratch_repo_with_secret();
            let content = std::fs::read_to_string(dir.path().join("config.rs")).unwrap();
            let mut b = crate::scan_cache::ManifestBuilder::new()
                .with_rules_fingerprint(rules_fp.clone())
                .with_ai_key(prior_key)
                .with_ai_covered(true);
            b.record_repo("me/api", &[("config.rs".to_string(), content)], &[]);
            let prior = b.finish();

            let (report, manifest) = audit_repos(
                &crate::credentials::MemoryCredentialStore::new(),
                &sources,
                &[],
                Vec::new(),
                Some("claude-sonnet-5"),
                None,
                crate::ai_audit::ScanMode::Parallel,
                false,
                None,
                None,
                Some(&prior),
                false,
                true,
                false,
                true,
                None,
                crate::llm::BackendResolution::Api,
                None,
                &std::collections::HashMap::new(),
            )
            .await;

            let msg = report.message.unwrap_or_default();
            assert!(
                msg.contains("model, prompt or rule wording changed")
                    && msg.contains("full re-scan"),
                "a prior from another {label} must not be reused: {msg}"
            );
            assert!(
                !msg.contains("reused from cache"),
                "nothing may be served from the stale prior ({label}): {msg}"
            );
            // The fresh manifest is stamped with TODAY's question.
            assert_eq!(manifest.ai_key, current, "{label}");
        }
    }

    /// The self-heal in practice, exercised through `audit_repos`: a manifest deserialized from
    /// LEGACY JSON that predates the `ai_covered` field (no such key at all) must be treated
    /// identically to an explicit `ai_covered: false` manifest — ignored as an AI baseline, full
    /// re-scan — with no migration step. `run_ai_review` stays off to keep this network-free; see
    /// `ai_covered_false_prior_is_ignored_even_when_rules_match` for why that note still proves
    /// the gate fired.
    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn legacy_manifest_json_self_heals_through_audit_repos() {
        let _env = camerata_test_env::EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1");
        let (dir, sources) = scratch_repo_with_secret();
        let content = std::fs::read_to_string(dir.path().join("config.rs")).unwrap();
        let fp = crate::scan_cache::content_fingerprint(&content);
        let rules_fp = crate::scan_cache::rules_fingerprint(std::iter::empty());

        // Hand-built JSON with NO "ai_covered" key — simulates a manifest written before the
        // field existed.
        let legacy_json = format!(
            r#"{{
                "version": 1,
                "rules_fingerprint": "{rules_fp}",
                "files": {{"me/api": {{"config.rs": "{fp}"}}}},
                "findings": []
            }}"#
        );
        let legacy: crate::scan_cache::ScanManifest =
            serde_json::from_str(&legacy_json).expect("legacy manifest JSON must still parse");
        assert!(
            !legacy.ai_covered,
            "sanity: self-heals to false at the deserialize step"
        );

        let (report, manifest) = audit_repos(
            &crate::credentials::MemoryCredentialStore::new(),
            &sources,
            &[],
            Vec::new(),
            None,
            None,
            crate::ai_audit::ScanMode::Parallel,
            false,
            None,
            None,
            Some(&legacy),
            false,
            true,
            false, // network-free
            true,
            None,
            crate::llm::BackendResolution::Api,
            None,
            &std::collections::HashMap::new(),
        )
        .await;

        let msg = report.message.unwrap_or_default();
        assert!(
            msg.contains("full re-scan"),
            "a self-healed (ai_covered=false) legacy manifest must be ignored as a baseline: {msg}"
        );
        assert!(!manifest.ai_covered);
    }

    // ── corpus-rules wire payload carries full content ────────────────────────
    // The Applied/Project Rules modal joins each ruleset selection against the
    // `/api/corpus-rules` payload (which is `propose_corpus_rules(&[])`). This test
    // proves the SERVER side: a real corpus rule (RUST-DIOXUS-12) is present in that
    // payload WITH its full content — decision question + multiple options — so the
    // UI has everything it needs to render the real modal (not a stub). If this
    // regresses, the modal can only ever show a stub no matter what the UI does.
    #[tokio::test]
    async fn propose_corpus_rules_includes_rust_dioxus_12_with_full_content() {
        let proposed = propose_corpus_rules(&[]).await;
        assert!(
            !proposed.is_empty(),
            "the corpus must load at least one rule (CARGO_MANIFEST_DIR-relative principles dir)"
        );
        let rule = proposed
            .iter()
            .find(|r| r.id == "RUST-DIOXUS-12")
            .expect("RUST-DIOXUS-12 must be present in the corpus-rules payload");
        // Full content the modal renders: a decision question and a multi-option set.
        assert!(
            rule.decision_question
                .as_deref()
                .map(|q| !q.trim().is_empty())
                .unwrap_or(false),
            "RUST-DIOXUS-12 must carry a non-empty decision_question on the wire: {:?}",
            rule.decision_question
        );
        assert!(
            rule.options.len() >= 2,
            "RUST-DIOXUS-12 must carry its alternatives (it has 4): got {}",
            rule.options.len()
        );
        // Title is the human description shown at the top of the modal.
        assert!(
            !rule.title.trim().is_empty(),
            "RUST-DIOXUS-12 must carry a non-empty title"
        );
        // It is a real corpus rule, so it must NOT look like a single-variant stub.
        assert!(
            !rule.options.is_empty(),
            "a real corpus rule must not have empty options (that is the stub the bug showed)"
        );
    }

    // ── opt_in_only gate: recommended + is_auto_recommended ───────────────────
    // These tests verify that opt_in_only rules (e.g. CICD-CODEQL-SECURITY-SCAN-1,
    // CICD-SEMGREP-SECURITY-SCAN-1) yield BOTH `recommended = false` AND
    // `is_auto_recommended = false` in the proposed payload, even when they are
    // grounded and stack-relevant. They also verify that a normal grounded,
    // stack-relevant, non-opt-in-only rule yields both = true.
    //
    // The test builds a Rule directly and replicates the `recommended` /
    // `is_auto_recommended` computation from `propose_corpus_rules`, making this a
    // regression guard for the onboard.rs side of the fix.

    fn make_ci_security_rule(opt_in_only: bool) -> camerata_rules::Rule {
        // Shapes like CICD-CODEQL-SECURITY-SCAN-1 / CICD-SEMGREP-SECURITY-SCAN-1:
        // grounded, ci-cd domain (mechanical), opt_in_only: <varies>.
        camerata_rules::Rule {
            id: camerata_core::RuleId("CICD-TEST-SECURITY-SCAN-1".to_string()),
            title: "Test CI security scan".to_string(),
            enforcement: camerata_rules::EnforcementKind::Mechanical,
            domain: "ci-cd".to_string(),
            summary: "A CI security scanning rule.".to_string(),
            decision_question: None,
            decision_why: None,
            options: Vec::new(),
            default_option: None,
            cwe: Vec::new(),
            asvs: Vec::new(),
            superseded_since: None,
            current_recommendation: None,
            version: None,
            last_reviewed: None,
            applies_to: None,
            candidates: None,
            frameworks: Vec::new(),
            verification: camerata_rules::Verification::Grounded,
            sources: Vec::new(),
            verified: None,
            opt_in_only,
            layer3_only: false,
            security: false,
            stack_exceptions: Vec::new(),
            extra_domains: Vec::new(),
            kind: None,
            inspectable: None,
            max_severity: None,
            min_severity: None,
            deviation_ceiling: None,
            note_only: false,
        }
    }

    /// A synthetic rule shaped to be eligible for the alternatives pass on every axis EXCEPT
    /// `kind`: >= 2 options, `Structured` (not CI-tier) enforcement, no registered gateway arm
    /// (a synthetic id never matches one), and a code-auditable id (no `ORCH-`/`SPIRIT-`/
    /// `PROC-` prefix). Used to isolate the `kind`-based exclusion (A5.4) from the three
    /// PRE-EXISTING exclusions `is_semantic_multi_option_rule` already had.
    fn make_multi_option_rule(
        id: &str,
        kind: Option<camerata_rules::RuleKind>,
    ) -> camerata_rules::Rule {
        let opt = |oid: &str| camerata_rules::RuleOption {
            id: oid.to_string(),
            label: oid.to_string(),
            directive: format!("do it the {oid} way"),
            why: "why".to_string(),
            remediation: None,
            finding_headline: None,
            finding_detail: None,
            escalation: None,
            effort: None,
            violates: false,
        };
        camerata_rules::Rule {
            id: camerata_core::RuleId(id.to_string()),
            title: "Test multi-option rule".to_string(),
            enforcement: camerata_rules::EnforcementKind::Structured,
            domain: "test-fixture".to_string(),
            summary: "A test rule with two options.".to_string(),
            decision_question: None,
            decision_why: None,
            options: vec![opt("opt-a"), opt("opt-b")],
            default_option: Some("opt-a".to_string()),
            cwe: Vec::new(),
            asvs: Vec::new(),
            superseded_since: None,
            current_recommendation: None,
            version: None,
            last_reviewed: None,
            applies_to: None,
            candidates: None,
            frameworks: Vec::new(),
            verification: camerata_rules::Verification::Grounded,
            sources: Vec::new(),
            verified: None,
            opt_in_only: false,
            layer3_only: false,
            security: false,
            stack_exceptions: Vec::new(),
            extra_domains: Vec::new(),
            kind,
            inspectable: None,
            max_severity: None,
            min_severity: None,
            deviation_ceiling: None,
            note_only: false,
        }
    }

    /// req_a5_4: a `defect`-kind rule must NEVER enter the alternatives pass, regardless of its
    /// option count — "no acceptable alternative anywhere" (A5.1) means there is nothing to
    /// decide among, so offering the model a choice is never correct for this kind.
    ///
    /// FAILS BEFORE THE FIX: before `RuleKind`/`Rule::is_defect_kind` existed,
    /// `is_semantic_multi_option_rule` had no way to exclude a rule on this basis at all — ANY
    /// rule with >= 2 options, not gate-armed, not CI-tier, and code-auditable was eligible,
    /// defect-kind or not; `make_multi_option_rule`'s shape (two options, `Structured`
    /// enforcement, a synthetic unregistered id) would have returned `true` regardless of
    /// `kind`. The positive twin (a `decision`-kind rule, same shape otherwise) proves this is
    /// a `kind`-specific exclusion, not an accidental tightening that also excludes legitimate
    /// multi-option rules.
    #[test]
    fn req_a5_4_defect_kind_rule_is_excluded_from_the_alternatives_pass() {
        let defect_rule =
            make_multi_option_rule("TEST-DEFECT-1", Some(camerata_rules::RuleKind::Defect));
        assert!(
            !is_semantic_multi_option_rule(&defect_rule),
            "a defect-kind rule must never be eligible for the alternatives pass"
        );

        let decision_rule =
            make_multi_option_rule("TEST-DECISION-1", Some(camerata_rules::RuleKind::Decision));
        assert!(
            is_semantic_multi_option_rule(&decision_rule),
            "the identical shape, decision-kind instead, must still be eligible — the \
             exclusion is kind-specific, not an accidental broader tightening"
        );
    }

    /// Replicate the proposed-rule mapping logic for a single Rule + a single repo
    /// that has the matching domain in its stack. Returns (recommended, is_auto_recommended).
    fn compute_proposed_flags(r: &camerata_rules::Rule, is_suggested: bool) -> (bool, bool) {
        let recommended = (is_suggested || r.domain == "agentic") && !r.is_opt_in_only();
        let is_auto_recommended = (is_suggested || r.domain == "agentic")
            && r.is_auto_recommended()
            && !r.is_opt_in_only();
        (recommended, is_auto_recommended)
    }

    /// A grounded, stack-relevant, opt_in_only rule must yield recommended=false AND
    /// is_auto_recommended=false. This directly guards against
    /// CICD-CODEQL-SECURITY-SCAN-1 / CICD-SEMGREP-SECURITY-SCAN-1 being pre-checked
    /// or badged "✓ Recommended" in the onboarding proposal.
    #[test]
    fn opt_in_only_grounded_stack_relevant_yields_both_false() {
        let r = make_ci_security_rule(true /* opt_in_only */);
        let (recommended, is_auto_recommended) =
            compute_proposed_flags(&r, true /* is_suggested = stack-relevant */);
        assert!(
            !recommended,
            "opt_in_only rule must not be recommended (no '✓ Recommended' badge)"
        );
        assert!(
            !is_auto_recommended,
            "opt_in_only rule must not be auto-recommended (no pre-check)"
        );
    }

    /// A grounded, stack-relevant, non-opt-in-only rule must yield both true —
    /// it gets the "✓ Recommended" badge AND is pre-checked. This is the
    /// counterpart positive case.
    #[test]
    fn normal_grounded_stack_relevant_rule_yields_both_true() {
        let r = make_ci_security_rule(false /* not opt_in_only */);
        let (recommended, is_auto_recommended) =
            compute_proposed_flags(&r, true /* is_suggested = stack-relevant */);
        assert!(
            recommended,
            "normal grounded stack-relevant rule must be recommended"
        );
        assert!(
            is_auto_recommended,
            "normal grounded stack-relevant rule must be auto-recommended (pre-checked)"
        );
    }

    /// A stack-relevant opt_in_only rule also stays false when NOT stack-relevant.
    #[test]
    fn opt_in_only_not_stack_relevant_also_false() {
        let r = make_ci_security_rule(true /* opt_in_only */);
        let (recommended, is_auto_recommended) =
            compute_proposed_flags(&r, false /* not stack-relevant */);
        assert!(
            !recommended,
            "not stack-relevant + opt_in_only must not be recommended"
        );
        assert!(
            !is_auto_recommended,
            "not stack-relevant + opt_in_only must not be auto-recommended"
        );
    }

    // ── is_test_or_fixture_path ───────────────────────────────────────────────

    #[test]
    fn test_path_classifier_false_cases() {
        // Production paths must not be classified as test paths.
        assert!(
            !is_test_or_fixture_path("src/auth.rs"),
            "src/auth.rs is production"
        );
        assert!(
            !is_test_or_fixture_path("src/config.rs"),
            "src/config.rs is production"
        );
        assert!(
            !is_test_or_fixture_path("crates/api/src/handlers.rs"),
            "nested production path"
        );
        assert!(
            !is_test_or_fixture_path("apps/ui/src/page.tsx"),
            "JS production file"
        );
        assert!(
            !is_test_or_fixture_path("migrations/001_init.sql"),
            "migrations are production"
        );
        assert!(!is_test_or_fixture_path("lib/utils.py"), "plain Python lib");
        assert!(
            !is_test_or_fixture_path("app.rs"),
            "bare filename with no test indicators"
        );
        // GATE-F7: examples are shipped/executed code — NOT test scope.
        assert!(
            !is_test_or_fixture_path("examples/demo.rs"),
            "examples/ is production (GATE-F7)"
        );
    }

    #[test]
    fn test_path_classifier_true_cases() {
        // Directory-segment matches.
        assert!(
            is_test_or_fixture_path("tests/auth_test.rs"),
            "tests/ segment"
        );
        assert!(is_test_or_fixture_path("test/helpers.ts"), "test/ segment");
        assert!(
            is_test_or_fixture_path("testdata/sample.json"),
            "testdata/ segment"
        );
        assert!(
            is_test_or_fixture_path("fixtures/keys.env"),
            "fixtures/ segment"
        );
        assert!(
            is_test_or_fixture_path("crates/x/src/fixtures/keys.py"),
            "nested fixtures/"
        );
        assert!(
            is_test_or_fixture_path("__tests__/auth.test.ts"),
            "__tests__/ segment"
        );
        // GATE-F7: `examples/` is NO LONGER test scope — example code is shipped/executed,
        // so the brownfield audit classifies it as production (asserted in the false-cases test).
        assert!(
            is_test_or_fixture_path("benches/bench.rs"),
            "benches/ segment"
        );

        // Filename-pattern matches.
        assert!(
            is_test_or_fixture_path("tests/auth_test.rs"),
            "*_test.rs (Rust/Go style)"
        );
        assert!(
            is_test_or_fixture_path("src/auth_test.go"),
            "*_test.go in production dir"
        );
        assert!(
            is_test_or_fixture_path("app.test.ts"),
            "*.test.ts (JS/TS style)"
        );
        assert!(
            is_test_or_fixture_path("app.spec.ts"),
            "*.spec.ts (JS/TS style)"
        );
        assert!(is_test_or_fixture_path("src/auth.spec.tsx"), "*.spec.tsx");
        assert!(
            is_test_or_fixture_path("test_secrets.py"),
            "test_*.py (Python unittest)"
        );
        assert!(
            is_test_or_fixture_path("conftest.py"),
            "conftest.py (pytest)"
        );

        // Case-insensitive segment match.
        assert!(
            is_test_or_fixture_path("Tests/config.rs"),
            "Tests/ (capital T)"
        );
        assert!(
            is_test_or_fixture_path("FIXTURES/creds.json"),
            "FIXTURES/ (all caps)"
        );
    }

    #[test]
    fn floor_finding_on_test_path_is_low_with_note() {
        // A GitHub PAT inside a tests/ directory must be down-ranked to "low" and
        // annotated, not critical — it's overwhelmingly a detection-fixture value.
        // The ghp_ token fires both SEC-NO-HARDCODED-SECRETS-1 and SEC-NO-VENDOR-TOKEN-1;
        // check the SEC-NO-HARDCODED-SECRETS-1 finding specifically.
        let secret = "const TOKEN = \"ghp_0123456789012345678901234567890123456\";";
        let findings = audit_content("me/api", "tests/auth_test.rs", secret);
        assert!(!findings.is_empty(), "finding still visible: {findings:?}");
        // All findings in a test path must be down-ranked.
        let f = findings
            .iter()
            .find(|f| f.rule_id == "SEC-NO-HARDCODED-SECRETS-1")
            .expect("SEC-NO-HARDCODED-SECRETS-1 must fire");
        assert_eq!(
            f.severity, TEST_PATH_SEVERITY,
            "test-path finding must be down-ranked to {TEST_PATH_SEVERITY}"
        );
        assert!(
            f.detail.contains("test/fixture code"),
            "detail must contain the test-path note: {:?}",
            f.detail
        );
        assert!(
            f.detail.contains("verify"),
            "note must tell the architect to verify: {:?}",
            f.detail
        );
    }

    #[test]
    fn floor_finding_on_production_path_stays_critical() {
        // The SAME secret on a production path must remain critical — no down-rank.
        // The ghp_ token fires both SEC-NO-HARDCODED-SECRETS-1 and SEC-NO-VENDOR-TOKEN-1.
        let secret = "const TOKEN = \"ghp_0123456789012345678901234567890123456\";";
        let findings = audit_content("me/api", "src/config.rs", secret);
        assert!(!findings.is_empty(), "finding still visible: {findings:?}");
        let f = findings
            .iter()
            .find(|f| f.rule_id == "SEC-NO-HARDCODED-SECRETS-1")
            .expect("SEC-NO-HARDCODED-SECRETS-1 must fire");
        assert_eq!(
            f.severity, "critical",
            "production-path finding must stay critical"
        );
        assert!(
            !f.detail.contains("test/fixture code"),
            "production finding must NOT carry the test-path note: {:?}",
            f.detail
        );
    }

    #[test]
    fn floor_finding_on_fixture_subdir_is_low() {
        // `crates/x/src/fixtures/keys.py` contains a secret the floor would normally
        // flag critical — but fixtures/ makes it a test context.
        let secret = "API_KEY = \"ghp_0123456789012345678901234567890123456\"\n";
        let findings = audit_content("me/svc", "crates/x/src/fixtures/keys.py", secret);
        assert!(
            findings.iter().all(|f| f.severity == TEST_PATH_SEVERITY),
            "all findings in fixture subdir must be down-ranked: {findings:?}"
        );
    }

    #[test]
    fn test_scope_line_ranges_finds_cfg_test_mod() {
        let content = r#"
fn production_fn() {
    // normal code
}

#[cfg(test)]
mod tests {
    #[test]
    fn it_works() {
        let secret = "fake-secret";
    }
}
"#;
        let ranges = test_scope_line_ranges("src/foo.rs", content);
        assert!(!ranges.is_empty(), "should find at least one test scope");
        // The #[cfg(test)] mod must be in a range
        let cfg_line = content
            .lines()
            .enumerate()
            .find(|(_, l)| l.contains("#[cfg(test)]"))
            .map(|(i, _)| i + 1)
            .unwrap();
        assert!(
            is_in_test_scope(cfg_line, &ranges),
            "cfg(test) line must be in scope"
        );
        // Production fn lines must NOT be in any test scope
        let prod_line = content
            .lines()
            .enumerate()
            .find(|(_, l)| l.contains("production_fn"))
            .map(|(i, _)| i + 1)
            .unwrap();
        assert!(
            !is_in_test_scope(prod_line, &ranges),
            "production fn must not be in test scope"
        );
    }

    #[test]
    fn test_scope_line_ranges_not_fooled_by_braces_in_strings_comments() {
        let content = r#"
fn production() {
    let s = "{ this brace is in a string }";
    // { this is in a comment }
}

#[cfg(test)]
mod tests {
    fn fake() {
        let x = 1;
    }
}
"#;
        let ranges = test_scope_line_ranges("src/foo.rs", content);
        // The production function must NOT be in any test scope
        let prod_line = content
            .lines()
            .enumerate()
            .find(|(_, l)| l.contains("production()"))
            .map(|(i, _)| i + 1)
            .unwrap();
        assert!(
            !is_in_test_scope(prod_line, &ranges),
            "production must not be in test scope"
        );
    }

    #[test]
    fn audit_content_production_secret_stays_critical_beside_inline_test_block() {
        let content = concat!(
            "// production code\n",
            "const REAL_TOKEN: &str = \"ghp_0123456789012345678901234567890123456\";\n", // line 2
            "\n",
            "fn do_thing() {}\n",
            "\n",
            "#[cfg(test)]\n", // line 6
            "mod tests {\n",
            "    #[test]\n",
            "    fn test_detection() {\n",
            "        // This fake token must be low/in_test\n",
            "        let fake = \"ghp_9999999999999999999999999999999999999999\";\n", // line 11
            "        assert!(fake.len() > 10);\n",
            "    }\n",
            "}\n",
        );
        let findings = audit_content("me/repo", "src/auth.rs", content);
        assert!(!findings.is_empty(), "must find something");

        let prod_findings: Vec<_> = findings.iter().filter(|f| !f.in_test).collect();
        let test_findings: Vec<_> = findings.iter().filter(|f| f.in_test).collect();

        assert!(!prod_findings.is_empty(), "must find the production secret");
        assert!(!test_findings.is_empty(), "must find the test-block secret");

        for f in &prod_findings {
            assert_eq!(
                f.severity, "critical",
                "production secret must be critical: {:?}",
                f
            );
            assert!(
                !f.in_test,
                "production finding must have in_test=false: {:?}",
                f
            );
            assert!(
                !f.needs_review,
                "production finding must have needs_review=false: {:?}",
                f
            );
        }
        for f in &test_findings {
            assert_eq!(
                f.severity, TEST_PATH_SEVERITY,
                "test finding must be low: {:?}",
                f
            );
            assert!(f.in_test, "test finding must have in_test=true: {:?}", f);
            assert!(
                f.needs_review,
                "test finding must have needs_review=true: {:?}",
                f
            );
        }
    }

    #[test]
    fn finding_flags_serialize_and_production_has_false_defaults() {
        let f = Finding {
            repo: "me/repo".to_string(),
            path: "src/main.rs".to_string(),
            line: 5,
            rule_id: "SEC-NO-HARDCODED-SECRETS-1".to_string(),
            severity: "critical".to_string(),
            snippet: "secret".to_string(),
            detail: "Hardcoded secret".to_string(),
            in_test: false,
            needs_review: false,
            ..Finding::default()
        };
        let json = serde_json::to_string(&f).unwrap();
        let back: Finding = serde_json::from_str(&json).unwrap();
        assert!(!back.in_test, "production finding: in_test must be false");
        assert!(
            !back.needs_review,
            "production finding: needs_review must be false"
        );

        // Back-compat: old serialized finding without the new fields deserializes with false defaults
        let legacy = r#"{"repo":"r","path":"p","line":1,"rule_id":"X","severity":"high","snippet":"s","detail":"d","status":"active"}"#;
        let f2: Finding = serde_json::from_str(legacy).unwrap();
        assert!(!f2.in_test);
        assert!(!f2.needs_review);
    }

    // ── Structured confidence + effort (Part 1 §3) ────────────────────────────
    // Wire-contract sync: this pins the JSON SHAPE `apply_verdicts` (ai_audit.rs) emits onto
    // `Finding`, which `crates/ui/src/cockpit/scan.rs`'s `FindingView` mirror must also accept
    // (see `finding_view_mirrors_server_confidence_and_effort_shape` there).
    #[test]
    fn finding_confidence_and_effort_serialize_and_round_trip() {
        let f = Finding {
            repo: "me/repo".to_string(),
            path: "src/main.rs".to_string(),
            line: 5,
            rule_id: "AI-LAYERING".to_string(),
            severity: "medium".to_string(),
            snippet: "s".to_string(),
            detail: "d".to_string(),
            confidence: Some("needs-review".to_string()),
            effort: Some("high".to_string()),
            ..Finding::default()
        };
        let json = serde_json::to_string(&f).unwrap();
        assert!(
            json.contains(r#""confidence":"needs-review""#),
            "json={json}"
        );
        assert!(json.contains(r#""effort":"high""#), "json={json}");
        let back: Finding = serde_json::from_str(&json).unwrap();
        assert_eq!(back.confidence.as_deref(), Some("needs-review"));
        assert_eq!(back.effort.as_deref(), Some("high"));

        // Back-compat: a pre-P3 persisted finding (no confidence/effort keys) still loads,
        // defaulting both to None.
        let legacy = r#"{"repo":"r","path":"p","line":1,"rule_id":"X","severity":"high","snippet":"s","detail":"d","status":"active"}"#;
        let legacy_f: Finding = serde_json::from_str(legacy).unwrap();
        assert_eq!(legacy_f.confidence, None);
        assert_eq!(legacy_f.effort, None);
    }

    // ── ScanProvenance (Part 1 §1) ─────────────────────────────────────────────

    #[test]
    fn scan_provenance_round_trip_including_dirty_flag() {
        let prov = ScanProvenance {
            group_review_model: None,
            audited_refs: vec![
                AuditedRef {
                    repo: "me/api".to_string(),
                    sha: Some("a".repeat(40)),
                    branch: Some("main".to_string()),
                    dirty: true,
                    origin_url: Some("git@github.com:me/api.git".to_string()),
                    default_branch: Some("main".to_string()),
                },
                AuditedRef {
                    repo: "me/web".to_string(),
                    sha: None,
                    branch: None,
                    dirty: false,
                    origin_url: None,
                    default_branch: None,
                },
            ],
            audit_model: Some("claude-sonnet-5".to_string()),
            calibration_model: Some("claude-haiku-4-5".to_string()),
            clone_judge_model: None,
            mode: "parallel".to_string(),
            thorough: true,
            deep: false,
            rules_fingerprint: "fp-abc123".to_string(),
            audited_rule_ids: vec![
                "SEC-NO-HARDCODED-SECRETS-1".to_string(),
                "ARCH-1".to_string(),
            ],
            camerata_version: env!("CARGO_PKG_VERSION").to_string(),
            osv_scanner_version: Some("v1.9.2".to_string()),
            vulnerability_data: None,
            started_at: "2026-07-23T00:00:00+00:00".to_string(),
            finished_at: "2026-07-23T00:05:00+00:00".to_string(),
            model_sessions: vec![crate::llm::ModelSession {
                session_id: "9d1c0000-0000-4000-8000-000000000000".to_string(),
                cwd: "/work/me/api".to_string(),
                created_at: "2026-07-23T00:01:00Z".to_string(),
            }],
            scanned_with: None,
            inspection_started_at: None,
            batch_highlight_budget_seconds: None,
        };
        let json = serde_json::to_string(&prov).unwrap();
        let back: ScanProvenance = serde_json::from_str(&json).unwrap();
        assert_eq!(
            back, prov,
            "ScanProvenance must round-trip byte-for-byte via serde"
        );
        // The dirty flag specifically — the doc's explicit callout ("a dirty tree does NOT
        // block the scan, only disclosed") depends on this surviving the wire.
        assert!(back.audited_refs[0].dirty);
        assert!(!back.audited_refs[1].dirty);
    }

    #[test]
    fn scan_provenance_default_is_empty_for_gated_reports() {
        let r = ScanReport::gated(&["me/api".to_string()]);
        assert!(r.provenance.audited_refs.is_empty());
        assert_eq!(r.provenance.audit_model, None);
        assert_eq!(r.provenance.rules_fingerprint, "");
    }

    // ── Gitignore-aware walk tests (Feature: scan-hygiene) ────────────────

    /// Helper: run `git init` in `dir` and return the path as a string.
    fn git_init(dir: &std::path::Path) {
        let status = std::process::Command::new("git")
            .args(crate::test_git::DETERMINISTIC_GIT)
            .args(["init"])
            .current_dir(dir)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .expect("git init failed");
        assert!(status.success(), "git init must succeed");
    }

    /// Helper: `git add` the given repo-relative paths in `dir` — stages them into the index
    /// so `git ls-files` reports them as tracked WITHOUT requiring a commit (no `user.name`/
    /// `user.email` config needed in a sandboxed test environment).
    fn git_add(dir: &std::path::Path, paths: &[&str]) {
        let status = std::process::Command::new("git")
            .args(crate::test_git::DETERMINISTIC_GIT)
            .arg("add")
            .args(paths)
            .current_dir(dir)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .expect("git add failed");
        assert!(status.success(), "git add must succeed for {paths:?}");
    }

    #[test]
    fn gitignore_walk_skips_gitignored_file() {
        // A secrets.env listed in .gitignore must NOT appear in the extracted files.
        // Note: the file is untracked but gitignored — the `ignore` crate respects the
        // .gitignore file regardless of git-index state.
        let dir = tempfile::TempDir::new().expect("tempdir");
        let root = dir.path();
        git_init(root);

        // Write .gitignore so secrets.env is gitignored.
        std::fs::write(root.join(".gitignore"), "secrets.env\n").expect("write .gitignore");
        // Write the secret file — gitignored, so should NOT appear in output.
        // Split token across concat!() so the scanner (if it were run) can't see the literal.
        let secret_content = concat!("TOKEN=", "ghp_00000000000000000000000000000000000000\n");
        std::fs::write(root.join("secrets.env"), secret_content).expect("write secrets.env");
        // Write a normal source file that SHOULD appear.
        std::fs::create_dir_all(root.join("src")).expect("mkdir src");
        std::fs::write(root.join("src/main.rs"), "fn main() {}\n").expect("write main.rs");

        let extracted = read_local_repo_files(root, &crate::onboard::scope::RepoScope::none())
            .expect("scan ok");
        let paths: Vec<&str> = extracted.files.iter().map(|(p, _)| p.as_str()).collect();
        assert!(
            !paths.iter().any(|p| p.contains("secrets.env")),
            "gitignored secrets.env must not appear in scan: {paths:?}"
        );
        assert!(
            paths.iter().any(|p| p.contains("main.rs")),
            "src/main.rs must appear in scan: {paths:?}"
        );
    }

    /// Run `git add -f` for `paths` (a gitignored link is staged on purpose).
    fn git_add_force(dir: &std::path::Path, paths: &[&str]) {
        let status = std::process::Command::new("git")
            .args(crate::test_git::DETERMINISTIC_GIT)
            .args(["add", "-f"])
            .args(paths)
            .current_dir(dir)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .expect("git add failed");
        assert!(status.success(), "git add -f must succeed for {paths:?}");
    }

    /// A tracked symbolic link is never read through: not to a file in the repository, not to a
    /// folder, not to a file outside the repository, not to nothing. Each is listed as a symbolic
    /// link, and the line total counts only the real files.
    #[cfg(unix)]
    #[test]
    fn a_tracked_symlink_is_listed_and_never_read_or_counted() {
        use std::os::unix::fs::symlink;
        let base = tempfile::TempDir::new().expect("tempdir");
        let outside = base.path().join("acme-outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("secret.rs"), "fn leaked_outside() {}\n").unwrap();
        let root = base.path().join("acme-repo");
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::create_dir_all(root.join("lib")).unwrap();
        git_init(&root);
        std::fs::write(root.join(".gitignore"), "ignored-link.rs\n").unwrap();
        std::fs::write(root.join("src/real.rs"), "fn real() {}\n").unwrap();
        std::fs::write(root.join("lib/a.rs"), "fn lib_a() {}\n").unwrap();
        symlink("real.rs", root.join("src/inside-link.rs")).unwrap();
        symlink(outside.join("secret.rs"), root.join("src/outside-link.rs")).unwrap();
        symlink("../lib", root.join("src/folder-link")).unwrap();
        symlink(
            base.path().join("acme-nothing.rs"),
            root.join("src/dangling.rs"),
        )
        .unwrap();
        symlink(outside.join("secret.rs"), root.join("ignored-link.rs")).unwrap();
        git_add(
            &root,
            &[
                ".gitignore",
                "src/real.rs",
                "lib/a.rs",
                "src/inside-link.rs",
                "src/outside-link.rs",
                "src/folder-link",
                "src/dangling.rs",
            ],
        );
        git_add_force(&root, &["ignored-link.rs"]);

        let extracted =
            read_local_repo_files(&root, &crate::onboard::scope::RepoScope::none()).expect("scan");
        let mut paths: Vec<&str> = extracted.files.iter().map(|(p, _)| p.as_str()).collect();
        paths.sort_unstable();
        assert_eq!(
            paths,
            [".gitignore", "lib/a.rs", "src/real.rs"],
            "only real files are read"
        );
        assert!(
            extracted
                .files
                .iter()
                .all(|(_, c)| !c.contains("leaked_outside")),
            "a file outside the repository must not be read through a link"
        );
        assert_eq!(
            extracted.symlinks,
            [
                "ignored-link.rs",
                "src/dangling.rs",
                "src/folder-link",
                "src/inside-link.rs",
                "src/outside-link.rs"
            ],
            "every link is listed, none dropped"
        );
        let real: Vec<(String, String)> = extracted
            .files
            .iter()
            .filter(|(p, _)| p.ends_with(".rs"))
            .cloned()
            .collect();
        let (lines, _) = propose::count_source_lines(&real);
        assert_eq!(lines, 2, "a link's target is never counted");
        // It reaches Coverage under its own reason, with the client-facing label.
        let mut list = crate::scan_ledger::SkippedFileList::default();
        list.push(
            "acme/repo",
            "src/inside-link.rs".to_string(),
            crate::scan_ledger::SkipReason::Symlink,
        );
        assert_eq!(list.totals().symlink, 1);
        assert_eq!(
            crate::scan_ledger::SkipReason::Symlink.label(),
            "a symbolic link; what it points to is not read through it"
        );
    }

    /// A tracked file whose folder is now a link (a dirty tree) is read through neither a link to
    /// a folder outside the repository nor one inside it: each is listed as a symbolic link.
    #[cfg(unix)]
    #[test]
    fn a_tracked_file_under_a_folder_swapped_for_a_link_is_not_read_through_it() {
        use std::os::unix::fs::symlink;
        let base = tempfile::TempDir::new().expect("tempdir");
        let outside = base.path().join("acme-outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("a.rs"), "fn leaked_outside() {}\n").unwrap();
        let root = base.path().join("acme-repo");
        std::fs::create_dir_all(root.join("dirout")).unwrap();
        std::fs::create_dir_all(root.join("dirin")).unwrap();
        std::fs::create_dir_all(root.join("lib")).unwrap();
        git_init(&root);
        std::fs::write(root.join("dirout/a.rs"), "fn first() {}\n").unwrap();
        std::fs::write(root.join("dirin/b.rs"), "fn second() {}\n").unwrap();
        std::fs::write(root.join("lib/b.rs"), "fn lib_b() {}\n").unwrap();
        git_add(&root, &["dirout/a.rs", "dirin/b.rs", "lib/b.rs"]);
        // The tree is now dirty: both tracked folders became links.
        std::fs::remove_dir_all(root.join("dirout")).unwrap();
        std::fs::remove_dir_all(root.join("dirin")).unwrap();
        symlink(&outside, root.join("dirout")).unwrap();
        symlink(root.join("lib"), root.join("dirin")).unwrap();

        let extracted =
            read_local_repo_files(&root, &crate::onboard::scope::RepoScope::none()).expect("scan");
        let paths: Vec<&str> = extracted.files.iter().map(|(p, _)| p.as_str()).collect();
        assert_eq!(
            paths,
            ["lib/b.rs"],
            "only the real file is read, under its own name"
        );
        assert!(extracted
            .files
            .iter()
            .all(|(_, c)| !c.contains("leaked_outside")));
        for listed in ["dirout/a.rs", "dirin/b.rs"] {
            assert!(
                extracted.symlinks.iter().any(|p| p == listed),
                "{listed} must be listed: {:?}",
                extracted.symlinks
            );
        }
    }

    /// The one check every reader of a repository file uses: a regular file whose real path is
    /// the repository's path for it.
    #[cfg(unix)]
    #[test]
    fn a_regular_file_inside_is_told_from_a_link_or_a_file_under_a_linked_folder() {
        use std::os::unix::fs::symlink;
        let base = tempfile::TempDir::new().expect("tempdir");
        let root = base.path().join("acme-repo");
        let outside = base.path().join("acme-outside");
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(root.join("src/real.rs"), "x\n").unwrap();
        std::fs::write(outside.join("o.rs"), "x\n").unwrap();
        symlink(root.join("src/real.rs"), root.join("src/link.rs")).unwrap();
        symlink(&outside, root.join("linked")).unwrap();
        use files::is_regular_file_inside as inside;
        assert!(inside(&root, &root.join("src/real.rs")));
        assert!(!inside(&root, &root.join("src/link.rs")));
        assert!(!inside(&root, &root.join("linked/o.rs")));
        assert!(!inside(&root, &root.join("src/missing.rs")));
        assert!(!inside(&root, &outside.join("o.rs")));
        assert!(matches!(
            files::read_for_secret_search(&root, "src/link.rs"),
            files::SecretRead::NotText
        ));
    }

    /// A path spelled differently from the disk only in case, or in the Unicode form of a name,
    /// is the same file on a filesystem that folds them (macOS): it is read, not called a link.
    /// The checks are skipped where the filesystem does not fold the spelling.
    #[test]
    fn a_spelling_that_differs_from_disk_is_a_file_not_a_link() {
        let base = tempfile::TempDir::new().expect("tempdir");
        let root = base.path().join("acme-repo");
        std::fs::create_dir_all(root.join("Src")).unwrap();
        std::fs::write(root.join("Src/Real.rs"), "x\n").unwrap();
        let composed = "caf\u{e9}.rs";
        let decomposed = "cafe\u{301}.rs";
        std::fs::write(root.join(composed), "x\n").unwrap();
        let mut checked = 0;
        if root.join("src/real.rs").exists() {
            checked += 1;
            assert!(
                files::is_regular_file_inside(&root, &root.join("src/real.rs")),
                "a case-only difference is the same file"
            );
        }
        if root.join(decomposed).exists() {
            checked += 1;
            assert!(
                files::is_regular_file_inside(&root, &root.join(decomposed)),
                "a decomposed name is the same file"
            );
        }
        eprintln!("spelling checks run: {checked}");
    }

    #[test]
    fn gitignore_walk_scans_tracked_env() {
        // A .env file that is NOT in .gitignore (committed/tracked) must still be scanned.
        // `.env` has extension `env` which is in CODE_EXTS, so has_code_ext passes.
        let dir = tempfile::TempDir::new().expect("tempdir");
        let root = dir.path();
        git_init(root);

        // No .gitignore (or .gitignore that does not mention .env) → .env is NOT ignored.
        std::fs::write(root.join(".gitignore"), "# nothing here\n")
            .expect("write empty .gitignore");
        // Write a .env with detectable content. Split so the scanner doesn't fire on the test.
        let env_content = concat!("DATABASE_URL=postgres://user:", "hunter2@localhost/db\n");
        std::fs::write(root.join(".env"), env_content).expect("write .env");
        // A clean Rust file so there are multiple files.
        std::fs::create_dir_all(root.join("src")).expect("mkdir src");
        std::fs::write(root.join("src/lib.rs"), "pub fn lib() {}\n").expect("write lib.rs");

        let extracted = read_local_repo_files(root, &crate::onboard::scope::RepoScope::none())
            .expect("scan ok");
        let paths: Vec<&str> = extracted.files.iter().map(|(p, _)| p.as_str()).collect();
        // The .env is NOT in .gitignore → must be scanned.
        assert!(
            paths.contains(&".env"),
            "tracked .env must be scanned when not gitignored: {paths:?}"
        );
    }

    /// Helper: `git commit` in `dir` with an inline identity (no global `user.name`/
    /// `user.email` config needed in a sandboxed test environment).
    fn git_commit(dir: &std::path::Path, message: &str) {
        let status = std::process::Command::new("git")
            .args(crate::test_git::DETERMINISTIC_GIT)
            .args([
                "-c",
                "user.name=test",
                "-c",
                "user.email=test@example.com",
                "commit",
                "-m",
                message,
            ])
            .current_dir(dir)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .expect("git commit failed");
        assert!(status.success(), "git commit must succeed");
    }

    // ── P4: attach_secret_history_capture ───────────────────────────────────────

    #[tokio::test]
    async fn attach_secret_history_capture_flags_a_secret_present_in_an_earlier_commit() {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let root = dir.path();
        git_init(root);
        std::fs::write(root.join(".env"), "SECRET=first\n").expect("write .env v1");
        git_add(root, &[".env"]);
        git_commit(root, "add secret v1");
        std::fs::write(root.join(".env"), "SECRET=second\n").expect("write .env v2");
        git_add(root, &[".env"]);
        git_commit(root, "rotate secret v2");

        let mut findings = vec![Finding {
            repo: "me/api".to_string(),
            path: ".env".to_string(),
            rule_id: "SEC-NO-SECRET-FILE-1".to_string(),
            ..Finding::default()
        }];
        let _ = attach_secret_history_capture(&mut findings, root).await;
        let status = findings[0]
            .captures
            .get("history-status")
            .expect("history-status must be set: a real git repo with 2 commits touching .env");
        assert!(
            status.contains("earlier commit"),
            "expected an earlier-commit note, got: {status:?}"
        );
    }

    /// Two rows on one path ask git about that path once, not once per row.
    #[tokio::test]
    async fn attach_secret_history_capture_asks_git_once_per_path() {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let root = dir.path();
        git_init(root);
        std::fs::write(root.join(".env"), "SECRET=first\n").expect("write");
        git_add(root, &[".env"]);
        git_commit(root, "add");
        let row = |rule: &str| Finding {
            repo: "me/api".to_string(),
            path: ".env".to_string(),
            rule_id: rule.to_string(),
            ..Finding::default()
        };
        let mut findings = vec![row("SEC-NO-SECRET-FILE-1"), row("SEC-NO-VENDOR-TOKEN-1")];
        let before = HISTORY_QUERIES.with(std::cell::Cell::get);
        let _ = attach_secret_history_capture(&mut findings, root).await;
        assert_eq!(HISTORY_QUERIES.with(std::cell::Cell::get) - before, 1);
        assert!(findings
            .iter()
            .all(|f| f.captures.contains_key("history-status")));
    }

    #[tokio::test]
    async fn attach_secret_history_capture_is_a_noop_without_a_git_repo() {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let root = dir.path(); // no git_init — not a git repo at all
        let mut findings = vec![Finding {
            repo: "me/api".to_string(),
            path: ".env".to_string(),
            rule_id: "SEC-NO-SECRET-FILE-1".to_string(),
            ..Finding::default()
        }];
        let _ = attach_secret_history_capture(&mut findings, root).await;
        assert!(
            !findings[0].captures.contains_key("history-status"),
            "no git repo — must degrade gracefully, never fabricate a history status"
        );
    }

    #[tokio::test]
    async fn attach_secret_history_capture_ignores_non_secret_shaped_findings() {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let root = dir.path();
        git_init(root);
        std::fs::write(root.join("a.py"), "x = 1\n").unwrap();
        git_add(root, &["a.py"]);
        git_commit(root, "init");
        let mut findings = vec![Finding {
            repo: "me/api".to_string(),
            path: "a.py".to_string(),
            rule_id: "SEC-NO-DISABLED-TLS-1".to_string(),
            ..Finding::default()
        }];
        let _ = attach_secret_history_capture(&mut findings, root).await;
        assert!(
            !findings[0].captures.contains_key("history-status"),
            "a structural (non-secret-shaped) rule must never get a history-status capture"
        );
    }

    #[test]
    fn gitignore_walk_still_scans_a_tracked_file_later_added_to_gitignore() {
        // The highest-value case: a secret was committed, then someone tried to "fix" it by
        // adding the file to .gitignore going forward — the file is STILL tracked (still in
        // the index / git history), so the ignore-crate's gitignore-only walk would silently
        // drop it. read_local_repo_files must union git_tracked_files back in.
        let dir = tempfile::TempDir::new().expect("tempdir");
        let root = dir.path();
        git_init(root);

        let secret_content = concat!(
            "NEXT_PUBLIC_SUPABASE_SERVICE_ROLE_KEY=sb_secret_",
            "FAKE_DO_NOT_USE\n"
        );
        std::fs::write(root.join(".env.production"), secret_content)
            .expect("write .env.production");
        git_add(root, &[".env.production"]);

        // NOW gitignore it — a real (if mistaken) attempt to stop tracking it going forward.
        // The file remains in the index; git status would show it as still-tracked-but-
        // matches-gitignore, not untracked.
        std::fs::write(root.join(".gitignore"), ".env.production\n").expect("write .gitignore");

        std::fs::create_dir_all(root.join("src")).expect("mkdir src");
        std::fs::write(root.join("src/lib.rs"), "pub fn lib() {}\n").expect("write lib.rs");

        let extracted = read_local_repo_files(root, &crate::onboard::scope::RepoScope::none())
            .expect("scan ok");
        let paths: Vec<&str> = extracted.files.iter().map(|(p, _)| p.as_str()).collect();
        assert!(
            paths.contains(&".env.production"),
            "a git-tracked file must still be scanned even after being added to .gitignore: {paths:?}"
        );
        let (_, content) = extracted
            .files
            .iter()
            .find(|(p, _)| p == ".env.production")
            .expect("file present");
        assert!(
            content.contains("sb_secret_"),
            "the union'd file must carry real content, not a stub"
        );
    }

    #[test]
    fn gitignore_walk_does_not_resurrect_an_untracked_gitignored_file() {
        // Companion negative case to the test above: an UNTRACKED file that matches
        // .gitignore must still be excluded — the union only pulls in git-TRACKED paths, it
        // must never turn "ignored and never committed" into "scanned".
        let dir = tempfile::TempDir::new().expect("tempdir");
        let root = dir.path();
        git_init(root);

        std::fs::write(root.join(".gitignore"), "local-only.env\n").expect("write .gitignore");
        std::fs::write(root.join("local-only.env"), "LOCAL_SECRET=whatever\n")
            .expect("write local-only.env");
        // Deliberately never `git add`ed — stays untracked.
        std::fs::create_dir_all(root.join("src")).expect("mkdir src");
        std::fs::write(root.join("src/lib.rs"), "pub fn lib() {}\n").expect("write lib.rs");

        let extracted = read_local_repo_files(root, &crate::onboard::scope::RepoScope::none())
            .expect("scan ok");
        let paths: Vec<&str> = extracted.files.iter().map(|(p, _)| p.as_str()).collect();
        assert!(
            !paths.iter().any(|p| p.contains("local-only.env")),
            "an untracked gitignored file must stay excluded: {paths:?}"
        );
    }

    #[test]
    fn collector_admits_and_finds_secrets_in_non_env_committed_config_files() {
        // GENERAL regression guard (not fixture-specific): a committed secret in a `.yaml`,
        // `.json`, or `.properties` file — none of them named `.env*` — must be found. Proves
        // the fix is a genuine file-type-policy broadening, not a `.env.production` band-aid.
        // Also covers `.env.staging` (a DIFFERENT dotenv variant than the benchmark fixture's
        // `.env.production`) to prove the dotfile fix generalizes across the whole family.
        let dir = tempfile::TempDir::new().expect("tempdir");
        let root = dir.path();
        git_init(root);

        // AKIA-shaped secret (matches SEC-NO-VENDOR-TOKEN-1 regardless of quoting/format), so
        // this test is independent of the `.env`-specific sb_secret_ pattern extension.
        let akia = concat!("AKIA", "IOSFODNN7EXAMPLE");

        std::fs::create_dir_all(root.join("k8s")).expect("mkdir k8s");
        std::fs::write(
            root.join("k8s/deploy.yaml"),
            format!("env:\n  - name: AWS_ACCESS_KEY_ID\n    value: \"{akia}\"\n"),
        )
        .expect("write deploy.yaml");

        std::fs::write(
            root.join("secrets.json"),
            format!("{{\"awsAccessKeyId\": \"{akia}\"}}\n"),
        )
        .expect("write secrets.json");

        std::fs::create_dir_all(root.join("config")).expect("mkdir config");
        std::fs::write(
            root.join("config/app.properties"),
            format!("aws.access.key.id={akia}\n"),
        )
        .expect("write app.properties");

        std::fs::write(
            root.join(".env.staging"),
            format!("AWS_ACCESS_KEY_ID={akia}\n"),
        )
        .expect("write .env.staging");

        let extracted = read_local_repo_files(root, &crate::onboard::scope::RepoScope::none())
            .expect("scan ok");
        let findings = audit_files("test/repo", &extracted.files);

        for path in [
            "k8s/deploy.yaml",
            "secrets.json",
            "config/app.properties",
            ".env.staging",
        ] {
            assert!(
                extracted.files.iter().any(|(p, _)| p == path),
                "{path} must be admitted into the scanned file list: {:?}",
                extracted.files.iter().map(|(p, _)| p).collect::<Vec<_>>()
            );
            assert!(
                findings
                    .iter()
                    .any(|f| f.path == path && f.rule_id == "SEC-NO-VENDOR-TOKEN-1"),
                "expected a SEC-NO-VENDOR-TOKEN-1 finding in {path}: {:?}",
                findings
                    .iter()
                    .filter(|f| f.path == path)
                    .collect::<Vec<_>>()
            );
        }
    }

    #[test]
    fn collector_broadening_produces_no_noise_on_benign_config_files() {
        // Negative control: a normal repo with ordinary, secret-free config/text files must
        // produce ZERO findings from those files — neither from the deterministic secrets
        // floor NOR from the architectural/style checkers (even maximally armed). This proves
        // the broadening feeds the secrets floor WITHOUT flooding style-rule noise onto
        // config files, and that ordinary config content isn't a false-positive magnet.
        let dir = tempfile::TempDir::new().expect("tempdir");
        let root = dir.path();
        git_init(root);

        std::fs::write(
            root.join(".editorconfig"),
            "root = true\n[*]\nindent_style = space\n",
        )
        .expect("write .editorconfig");
        std::fs::write(
            root.join("app.conf"),
            "listen_port = 8080\nlog_level = info\n",
        )
        .expect("write app.conf");
        std::fs::write(
            root.join("notes.txt"),
            "TODO: rename this module someday.\n",
        )
        .expect("write notes.txt");
        std::fs::write(root.join(".npmrc"), "save-exact=true\nengine-strict=true\n")
            .expect("write .npmrc");
        std::fs::create_dir_all(root.join("config")).expect("mkdir config");
        std::fs::write(
            root.join("config/app.properties"),
            "server.port=8080\nspring.application.name=demo\n",
        )
        .expect("write app.properties");

        // Noise that must still be excluded even though the admission gate broadened.
        let nm = root.join("node_modules/react");
        std::fs::create_dir_all(&nm).expect("mkdir node_modules");
        std::fs::write(nm.join("index.js"), "module.exports = {};\n").expect("write noise");

        let extracted = read_local_repo_files(root, &crate::onboard::scope::RepoScope::none())
            .expect("scan ok");
        let admitted_paths: Vec<&str> = extracted.files.iter().map(|(p, _)| p.as_str()).collect();

        // File-count sanity: the benign config files WERE admitted (so an empty-findings
        // result below is a genuine "scanned clean", not "silently skipped").
        for path in [
            ".editorconfig",
            "app.conf",
            "notes.txt",
            ".npmrc",
            "config/app.properties",
        ] {
            assert!(
                admitted_paths.contains(&path),
                "{path} must be admitted: {admitted_paths:?}"
            );
        }
        // node_modules must still be excluded despite the broadened admission gate.
        assert!(
            !admitted_paths.iter().any(|p| p.contains("node_modules")),
            "node_modules must remain excluded as noise: {admitted_paths:?}"
        );

        let floor_findings = audit_files("test/repo", &extracted.files);
        let config_paths = [
            ".editorconfig",
            "app.conf",
            "notes.txt",
            ".npmrc",
            "config/app.properties",
        ];
        let floor_noise: Vec<_> = floor_findings
            .iter()
            .filter(|f| config_paths.contains(&f.path.as_str()))
            .collect();
        assert!(
            floor_noise.is_empty(),
            "benign config files must produce zero secrets-floor findings: {floor_noise:?}"
        );

        // Maximally arm EVERY architectural/style checker rule id and confirm none of them
        // fire on the config files either — proves the broadening doesn't leak into the
        // AST/style tier, which self-scopes by interest_globs but is worth asserting directly.
        let all_rule_ids = camerata_checks::arch_checker::all_checker_rule_ids();
        let arch_findings = audit_architectural(
            "test/repo",
            &extracted.files,
            &all_rule_ids,
            camerata_checks::extract::highlight_budget::HighlightBudget::unhurried(),
        );
        let arch_noise: Vec<_> = arch_findings
            .iter()
            .filter(|f| config_paths.contains(&f.path.as_str()))
            .collect();
        assert!(
            arch_noise.is_empty(),
            "benign config files must produce zero architectural/style findings: {arch_noise:?}"
        );
    }

    #[test]
    fn non_git_dir_falls_back_to_noise_denylist() {
        // A directory without .git must not error; it should fall back to the
        // noise-denylist walk and prune standard noise dirs like node_modules/.
        let dir = tempfile::TempDir::new().expect("tempdir");
        let root = dir.path();
        // No git init → no .git directory.

        // Write a file inside node_modules (noise dir — must be pruned).
        let nm = root.join("node_modules");
        std::fs::create_dir_all(&nm).expect("mkdir node_modules");
        std::fs::write(nm.join("foo.ts"), "export const x = 1;\n")
            .expect("write node_modules/foo.ts");
        // Write a clean source file (must be included).
        std::fs::create_dir_all(root.join("src")).expect("mkdir src");
        std::fs::write(root.join("src/main.rs"), "fn main() {}\n").expect("write main.rs");

        let extracted = read_local_repo_files(root, &crate::onboard::scope::RepoScope::none())
            .expect("non-git fallback ok");
        let paths: Vec<&str> = extracted.files.iter().map(|(p, _)| p.as_str()).collect();
        assert!(
            !paths.iter().any(|p| p.contains("node_modules")),
            "node_modules must be pruned by noise denylist: {paths:?}"
        );
        assert!(
            paths.iter().any(|p| p.contains("main.rs")),
            "src/main.rs must be included: {paths:?}"
        );
    }

    // ── Self-reference suppression tests (Feature: scan-hygiene) ─────────

    #[test]
    fn governance_artifact_detected_by_header() {
        let content =
            "<!-- Generated by Camerata. Edit the rule selection, not this file. -->\n\n# AGENTS.md\n";
        assert!(
            is_governance_or_corpus_artifact("AGENTS.md", content),
            "AGENTS.md with Generated-by header must be detected"
        );
        assert!(
            is_governance_or_corpus_artifact("CONVENTIONS.md", content),
            "CONVENTIONS.md with Generated-by header must be detected"
        );
    }

    #[test]
    fn governance_artifact_detected_by_camerata_dir() {
        assert!(
            is_governance_or_corpus_artifact(".camerata/baseline.json", "{}"),
            ".camerata/ prefix must be detected"
        );
        assert!(
            is_governance_or_corpus_artifact("project/.camerata/rules.json", "{}"),
            "nested /.camerata/ segment must be detected"
        );
    }

    #[test]
    fn governance_artifact_detected_by_principles_toml() {
        assert!(
            is_governance_or_corpus_artifact(
                "crates/rules/principles/rust/foo.toml",
                "[package]\n"
            ),
            "principles/ segment + .toml extension must be detected"
        );
        assert!(
            is_governance_or_corpus_artifact("principles/api-layer/bar.toml", "..."),
            "top-level principles/ must be detected"
        );
        // A .toml that is NOT under any principles/ segment is NOT a corpus artifact.
        assert!(
            !is_governance_or_corpus_artifact("Cargo.toml", "[package]\nname = \"x\"\n"),
            "Cargo.toml at root is not a corpus artifact"
        );
    }

    #[test]
    fn ordinary_source_file_not_a_governance_artifact() {
        assert!(
            !is_governance_or_corpus_artifact("src/main.rs", "fn main() {}"),
            "ordinary Rust source must not be a governance artifact"
        );
        assert!(
            !is_governance_or_corpus_artifact("app/config.py", "SECRET_KEY = 'abc'"),
            "ordinary Python source must not be a governance artifact"
        );
    }

    #[test]
    fn self_referential_snippet_matched() {
        let texts = vec!["verify=False disables TLS certificate validation".to_string()];
        assert!(
            is_self_referential_snippet("verify=False", &texts),
            "exact substring must match"
        );
        assert!(
            is_self_referential_snippet("  verify=False  ", &texts),
            "whitespace-padded snippet must match after trim"
        );
    }

    #[test]
    fn self_referential_snippet_no_match() {
        let texts = vec!["verify=False disables TLS".to_string()];
        // A real credential is not in any rule description.
        assert!(
            !is_self_referential_snippet("ghp_actual_secret_here", &texts),
            "non-corpus string must not match"
        );
        // Empty snippet must never match, regardless of corpus.
        assert!(
            !is_self_referential_snippet("", &texts),
            "empty snippet must never match"
        );
        assert!(
            !is_self_referential_snippet("   ", &texts),
            "whitespace-only snippet must never match"
        );
    }

    #[test]
    fn suppress_self_referential_marks_governance_corpus_findings() {
        // A CONVENTIONS.md with a Generated-by header. One finding matches the rule
        // description (suppress it); one finding is a real credential (keep it active).
        let conventions_content = concat!(
            "<!-- Generated by Camerata. Edit the rule selection, not this file. -->\n\n",
            "## SEC-NO-DISABLED-TLS-1\n\n",
            "Do not set verify=False in TLS configuration.\n",
            "\nAnd here is a planted real credential: ghp_",
            "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA\n"
        );
        let files = vec![(
            "CONVENTIONS.md".to_string(),
            conventions_content.to_string(),
        )];
        // The corpus describes "verify=False" in a rule summary.
        let corpus_texts = vec!["Do not set verify=False in TLS configuration.".to_string()];

        let mut findings = vec![
            Finding {
                repo: "me/repo".to_string(),
                path: "CONVENTIONS.md".to_string(),
                line: 4,
                rule_id: "SEC-NO-DISABLED-TLS-1".to_string(),
                severity: "high".to_string(),
                snippet: "Do not set verify=False in TLS configuration.".to_string(),
                detail: "TLS verification disabled".to_string(),
                ..Finding::default()
            },
            Finding {
                repo: "me/repo".to_string(),
                path: "CONVENTIONS.md".to_string(),
                line: 6,
                rule_id: "SEC-NO-VENDOR-TOKEN-1".to_string(),
                severity: "critical".to_string(),
                // Split the token so the scan can't fire on this test file itself.
                snippet: concat!("ghp_", "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA").to_string(),
                detail: "Vendor token detected".to_string(),
                ..Finding::default()
            },
        ];
        suppress_self_referential(&mut findings, &files, &corpus_texts);
        // The rule-description finding must become suppressed-self-reference.
        assert_eq!(
            findings[0].status, "suppressed-self-reference",
            "rule-description snippet must be suppressed: {:?}",
            findings[0]
        );
        assert!(
            findings[0].detail.contains("self-referential"),
            "suppressed detail must mention self-referential"
        );
        // The real credential must stay active.
        assert_eq!(
            findings[1].status, "active",
            "real credential must stay active: {:?}",
            findings[1]
        );
    }

    #[test]
    fn suppress_self_referential_never_touches_ordinary_files() {
        // Even if the snippet matches corpus text, an ordinary source file must never
        // be suppressed — only governance/corpus artifacts are in scope.
        let files = vec![(
            "app/config.py".to_string(),
            "verify=False  # disable TLS\n".to_string(),
        )];
        let corpus_texts = vec!["verify=False disables TLS".to_string()];
        let mut findings = vec![Finding {
            repo: "me/repo".to_string(),
            path: "app/config.py".to_string(),
            line: 1,
            rule_id: "SEC-NO-DISABLED-TLS-1".to_string(),
            severity: "high".to_string(),
            snippet: "verify=False  # disable TLS".to_string(),
            detail: "TLS verification disabled".to_string(),
            ..Finding::default()
        }];
        suppress_self_referential(&mut findings, &files, &corpus_texts);
        assert_eq!(
            findings[0].status, "active",
            "ordinary file finding must stay active even if snippet matches corpus"
        );
    }
}
