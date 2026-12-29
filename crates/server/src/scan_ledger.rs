//! W1 — the pipeline-integrity ledger.
//!
//! Two real defects motivated this module, both found on an unseen repo scan:
//!
//! 1. Rules that never ran were reported as "verified clean" / "excluded from this audit"
//!    while the selector's own evidence text described the violation. Six corpus rules
//!    declared `enforcement = "mechanical"` with NO wired detector at all, and were counted
//!    as checked anyway — because "was this rule selected" and "did this rule actually run"
//!    were the SAME boolean everywhere in the pipeline (see `onboard::ScanProvenance::
//!    audited_rule_ids`, which lists every SELECTED rule, never checking execution).
//! 2. The semantic/AI tier emitted zero rows for a repo and nothing noticed — a total pass
//!    failure was indistinguishable from a genuinely clean codebase.
//!
//! Both are SILENT KNOWLEDGE LOSS between pipeline stages. This module makes that
//! impossible to hide: a [`ScanLedger`] accumulated during a scan records, per rule, whether
//! it ACTUALLY ran (never inferred from mere selection), and, per pipeline stage, a
//! reconciled row count — `rows_in == rows_out + accounted`, where `accounted` is an
//! explicit breakdown (merged away, routed to held, routed to informational, deduped, or
//! genuinely unaccounted). An `unaccounted > 0` stage is an integrity violation.
//!
//! ## Runtime vs. test-time
//!
//! At RUNTIME this ledger never drops a row and never refuses an export — an integrity
//! violation is surfaced as a [`crate::ai_audit::FailedPass`]-style disclosure (see
//! [`stage_disclosure`] / [`rule_disclosure`]), which rides the EXISTING `failed_passes`
//! mechanism into the report's methodology and executive summary. At TEST time, the
//! consolidated `export_invariants_gate` (`report_export.rs`) and this module's own unit
//! tests assert zero unaccounted rows and fail the build otherwise — see
//! `crate::mechanical_gate` for the companion corpus-level build gate (item 4 of the W1
//! plan), which closes the SOURCE of the six-phantom-rule defect rather than just detecting
//! its symptom at scan time.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

/// Which engine a rule's evaluation belongs to. Drives nothing structurally today (the
/// invariants below are tier-agnostic) but lets a report or operator ask "how much of my
/// coverage is deterministic vs. model-judged" honestly, straight from the ledger.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleTier {
    /// Camerata's own code: the content floor (`onboard::audit_files`) — the always-on
    /// platform/floor regex set run unconditionally over every file.
    Deterministic,
    /// Camerata's own code: the deterministic architectural engine — a registered
    /// `ArchChecker` or the gateway's own rule registry arm (`onboard::audit_architectural`).
    /// Split out from [`RuleTier::Deterministic`] (CLI-inspect ledger-summary work) so a
    /// human-readable family breakdown can tell "the content floor ran" apart from "the
    /// architectural engine ran" instead of folding both into one undifferentiated bucket.
    Architectural,
    /// A third-party static-analysis tool (Semgrep, Bandit, gosec, …) Camerata shells out to.
    ExternalTool,
    /// The LLM-judged semantic audit tier.
    Semantic,
    /// W13 — the ONE member of this enum that is not an engine: a corpus file that did not
    /// PARSE, so no engine was ever chosen for it.
    ///
    /// # Why this is its own member rather than folded into one of the four engines
    ///
    /// Every other variant answers "which thing evaluated this rule". A rule file that failed
    /// to load was evaluated by nothing, and there is no way to find out which engine it would
    /// have belonged to: the tier is derived from the rule's `enforcement` field, which is
    /// exactly the content the loader could not read. Recording it under
    /// [`RuleTier::Deterministic`] (or any other) would be a false claim about an engine, which
    /// is the A3 lesson one level down — see [`RuleTier::family_label`]'s doc comment on why a
    /// label that promises membership the tier does not control is a defect in itself.
    ///
    /// It is deliberately LAST in [`RuleTier::all`], so every existing display order is
    /// unchanged and the new line appears at the bottom of a coverage summary. On a healthy
    /// scan that line reads `recorded=0 ran=0`, which is the POSITIVE disclosure "no rule file
    /// failed to load this scan" — the one tier for which recording nothing is the good state.
    Unloaded,
}

impl RuleTier {
    /// Human-readable family label for this tier, used by `camerata inspect`'s ledger summary
    /// (`crates/cli/src/inspect_cmd.rs::render_ledger_summary`) to group rules the way an
    /// operator actually reasons about coverage ("did the taint pass run at all?") rather than
    /// by raw enum name.
    ///
    /// # Every label names an ENGINE, never a rule family (Pass-1 W4, finding A3)
    ///
    /// [`RuleTier`] is an ENGINE axis — "which thing evaluated this rule" — so a label that
    /// reads as a rule-family name is a false claim about the rows underneath it.
    /// `RuleTier::Architectural` used to be labelled "Architectural checks", which a reader
    /// inevitably takes as "the `ARCH-*` rules". It is not: membership is decided purely by
    /// `mechanical_gate::detector_channel` resolving to `arch_checker` or
    /// `gateway_rule_registry`, and on every benchmark repo that resolved to eight Supabase
    /// migration-replay rules (`SUPABASE-RLS-*`, `SUPABASE-FUNC-SEARCH-PATH-1`) which the
    /// external grader scores as *security* findings — while the four genuine `ARCH-*` static
    /// analysers were switched off for want of a `.camerata/architecture.toml` (finding A4,
    /// fixed separately). So the family header claimed an architecture-coverage story the rows
    /// could not support.
    ///
    /// Fixed by naming the engine: "Deterministic static-analysis / migration-replay
    /// checkers". `req_a3_no_tier_family_label_borrows_a_corpus_rule_family_name` is the gate
    /// — no word in any tier label may be (or begin with) a corpus rule-id family prefix, so
    /// the next label that reaches for a rule family's name fails the build.
    pub fn family_label(&self) -> &'static str {
        match self {
            RuleTier::Deterministic => "Deterministic platform/floor checks",
            RuleTier::Architectural => "Deterministic static-analysis / migration-replay checkers",
            RuleTier::ExternalTool => "External-tool / taint (Semgrep, etc.)",
            RuleTier::Semantic => "Semantic / advisory tier",
            RuleTier::Unloaded => "Rule files that failed to load",
        }
    }

    /// Every family, in the fixed display order the ledger summary renders them — so a family
    /// with ZERO recorded rules still gets its own line instead of being silently omitted (see
    /// `render_ledger_summary`'s doc comment).
    pub fn all() -> [RuleTier; 5] {
        [
            RuleTier::Deterministic,
            RuleTier::Architectural,
            RuleTier::ExternalTool,
            RuleTier::Semantic,
            // W13, deliberately last — see `RuleTier::Unloaded`'s doc comment.
            RuleTier::Unloaded,
        ]
    }
}

/// One rule's outcome for this scan. The load-bearing invariant the rest of the pipeline
/// must respect: a rule is "verified clean" ONLY when `ran && findings_emitted == 0`. A rule
/// with `ran == false` is "not run (reason)" — NEVER clean, NEVER silently folded into
/// "excluded from this audit" without a reason attached.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleLedgerEntry {
    pub rule_id: String,
    /// The repo this entry is about (`owner/repo`), so a rule that ran on one repo of a scan and
    /// did not run on another is two facts, never one. Empty for an entry that belongs to no
    /// single repo: a rule whose file would not load, a ledger written before entries were
    /// kept per repo, or a caller that scans one unnamed source. The entry the ledger hands
    /// out by rule id alone ([`ScanLedger::rule`]) is the merged view across repos and has an
    /// empty repo too.
    #[serde(default)]
    pub repo: String,
    pub tier: RuleTier,
    pub ran: bool,
    /// Why this rule did not run: "not armed for this repo", "no matching files", "tool
    /// absent", "gated off", or (the W1-item-4 defect) "declares mechanical/architectural
    /// enforcement but has no wired detector". `None` when `ran` is true, or (rare) when a
    /// rule was recorded as not-run without a caller-supplied reason — the ledger still
    /// refuses to call it clean either way.
    pub skip_reason: Option<String>,
    pub files_evaluated: usize,
    pub findings_emitted: usize,
    /// An honest, ADDITIVE disclosure that survives regardless of `ran`/`skip_reason` — unlike
    /// `skip_reason` (which only ever means "why this rule did NOT run" and is cleared the
    /// moment `ran` becomes true), this field exists for a rule that DOES have a registered
    /// checker but did not get a credited deterministic verdict for THIS repo (today: a
    /// config-gated architectural checker — `ARCH-STRICT-LAYERING-1`,
    /// `ARCH-NO-CROSS-BOUNDARY-IMPORTS-1` — with no
    /// `.camerata/architecture.toml` present). Set via [`ScanLedger::note_config_gated_rule`]
    /// BEFORE the rule's `ran` fact is known (the semantic phase settles that later), so a
    /// reader of a "ran=true, Semantic tier, healthy" row still learns this was really a
    /// mechanical/architectural rule that only ever got a model's semantic read, not the
    /// deterministic check its enforcement tier promised — never silently indistinguishable
    /// from an ordinary prose-only rule. `None` for every rule this doesn't apply to (the
    /// overwhelming majority).
    #[serde(default)]
    pub coverage_note: Option<String>,
    /// Pass-1 W2 (A5.4): `true` when the alternatives pass judged this rule's underlying
    /// concern NOT APPLICABLE to this codebase at all (no evidence it exists here — e.g. no
    /// pagination anywhere, no API versioning anywhere), requiring POSITIVE evidence to set
    /// (`RuleRecommendation::applicable == false`, which `parse_alternative_recommendations`
    /// already only ever produces from an explicit model claim or an absent-evidence
    /// correction — never a default). This is its OWN outcome, distinct from "ran and found
    /// nothing" — see [`Self::verified_clean`]'s doc comment for why `findings_emitted == 0`
    /// alone is not enough to call a not-applicable rule healthy. Set via
    /// [`ScanLedger::note_not_applicable_rule`] the same way [`Self::coverage_note`] is: queued
    /// before the entry exists, consumed on every subsequent [`ScanLedger::record_rule`] call
    /// for the same id. `false` for the overwhelming majority of rules (the ordinary "ran,
    /// genuinely looked, found nothing" case).
    #[serde(default)]
    pub not_applicable: bool,
    /// Set when every answer the agent finder gave for this rule on this repo was "not a problem
    /// here" (or "not applicable", with at least one of the former): the model looked and judged
    /// the letter of the rule unmet but harmless. That is not "checked and compliant", so the
    /// rule is never [`Self::verified_clean`]; it is not a problem row and not judged not
    /// applicable either. Set via [`ScanLedger::note_not_a_problem_rule`]. `serde(default)` so a
    /// ledger written before it existed still loads.
    #[serde(default)]
    pub judged_not_a_problem: bool,
    /// Set when the rule ran on SOME of the code and the scan was stopped before it ran on the
    /// rest (today: the spend limit). The rule did run (`ran` is true, its findings are real),
    /// but it was NOT checked everywhere, so it is never [`Self::verified_clean`], the
    /// integrity gate fails on it as incomplete coverage, and the export lists it with this
    /// reason. Distinct from `ran == false`, which means it did not run at all. Set via
    /// [`ScanLedger::note_partial_rule`].
    #[serde(default)]
    pub partial_reason: Option<String>,
    /// What comparing the app with its server, or with its database, left open on this repo (#1776):
    /// what could not be compared, parts without a list, differences nobody checked yet. The rule ran, so this is
    /// no failed part and does not hold the release, but it is never [`Self::verified_clean`]. Set
    /// via [`ScanLedger::note_app_server_open`]. Written only when there is something open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_server_open: Option<String>,
    /// A Semgrep check of the rule that ran out of time or stopped on a file of this repo: which
    /// check and which files, one sentence for each check. The check ran on all the other files,
    /// so this is no failed part and does not hold the release. But a problem in that file has no
    /// row, so the rule is not checked in full there and never [`Self::verified_clean`]. Set via
    /// [`ScanLedger::note_unfinished_check`]. Written only when a check did not finish, so a
    /// ledger saved before it was kept reads as before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unfinished_check: Option<String>,
    /// On the merged view ([`ScanLedger::rule`]): the repos of a multi-repo scan this rule was
    /// NOT run for, though it ran for others (a repo whose whole AI review failed, a repo that
    /// could not be read). Derived from the per-repo entries, which is why it is also set on the
    /// merged entry's [`Self::partial_reason`], so every reader treats the rule as incomplete.
    /// A repo the rule was skipped for because the repo holds nothing the rule covers (no file in
    /// its language) is not listed. Empty on a per-repo entry.
    #[serde(default)]
    pub repos_not_run: Vec<String>,
    /// On the merged view: the reason the first repo in [`Self::repos_not_run`] was not run.
    #[serde(default)]
    pub not_run_reason: Option<String>,
    /// How many of the files its repos handed the audit this rule was checked against, when its
    /// scope (the language its id names, or a declared `applies_to`) held some back. Summed over
    /// the repos of the scan. Not a gap: the rule is complete for what it covers, so the
    /// integrity gate does not read it. It is a statement the client is owed, because a rule
    /// that looked at 16 of 50 files is not a rule that found nothing in the other 34. Set via
    /// [`ScanLedger::note_scope_subset`]; `None` for a rule that saw every file.
    #[serde(default)]
    pub scope_coverage: Option<ScopeCoverage>,
    /// True for a rule whose scope is the repo as a whole rather than files (set with
    /// [`ScanLedger::mark_repo_level_rule`]). Only such a rule may be clean having evaluated no
    /// file: for every other deterministic rule, zero files in scope means it had nothing to
    /// look at, not that it found nothing ([`Self::cell_state`]).
    #[serde(default)]
    pub repo_level: bool,
    /// #999: the pass of an external tool rule that did not run, and why, as the engine decided it
    /// ([`PassNotRun`]). The Not reviewed text of a rule with no finding left names the reason
    /// ("Not reviewed: <pass> did not run because <reason>."), and a rule with no finding at the
    /// preview pass that later gets one (a rule fit row) moves to the #911 text through it. Set
    /// via [`ScanLedger::note_pass_not_run`]. Additive: absent on a ledger saved before #999, which
    /// still loads and reads "did not run." as before; left out of the JSON when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pass_not_run: Option<PassNotRun>,
    /// #1772: whether a model took part in checking a rule whose [`Self::tier`] is not the model's:
    /// it decided which of the candidates our own code found are real, or it read the code for the
    /// rule too. `Some(false)` when it did not, from the entry's first record on: also for a rule a
    /// model would have judged, when there was no candidate, so code alone settled it, or no answer
    /// came back, and then [`Self::ran`] is false. `None` for a rule of the model's own tier, and in
    /// a ledger saved before the field was kept. Set by [`ScanLedger::record_rule`] and
    /// [`ScanLedger::note_model_took_part`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_took_part: Option<bool>,
    /// #1798: the earlier judgment the entry rests on for the files that were not read again, on
    /// an inspection of changes. Written only on such an entry, so an older ledger still loads.
    /// Set by [`ScanLedger::carry_judgment`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub carried: Option<CarriedJudgment>,
}

/// The pass of a rule that did not run and the engine's own reason (#999). Never the tool's own
/// words: they can carry a path or a value, and the reason reaches the client package.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PassNotRun {
    /// The pass as the client reads it ("commodity taint pass").
    pub pass: String,
    /// Why it did not run.
    pub why: camerata_api_types::not_checked::PassNotRunWhy,
}

/// The reason every one of `entries` saved for `pass` (#999), or `None` when one saved none, one
/// saved another pass or two differ: a row, an entry or a line that joins several repositories
/// names a reason only when it is true of all of them (PR 1029 round 1). Decided by the saved
/// [`PassNotRun`] of every entry passed in, never by the form of its row's text: an entry that
/// had no finding at the preview pass keeps "<pass> did not run: <reason>" and is still joined.
fn shared_why(
    entries: &[&RuleLedgerEntry],
    pass: &str,
) -> Option<camerata_api_types::not_checked::PassNotRunWhy> {
    shared_pass_not_run(entries.iter().copied())
        .filter(|saved| saved.pass == pass)
        .map(|saved| saved.why)
}

/// The [`PassNotRun`] every one of `entries` saved, the same pass and the same reason, or `None`
/// when there is no entry, one saved none or two differ.
fn shared_pass_not_run<'a>(
    entries: impl IntoIterator<Item = &'a RuleLedgerEntry>,
) -> Option<&'a PassNotRun> {
    let mut saved = entries.into_iter().map(|e| e.pass_not_run.as_ref());
    let first = saved.next()??;
    saved.all(|s| s == Some(first)).then_some(first)
}

/// The files a scoped rule was checked against, over every repo of the scan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScopeCoverage {
    /// Files the rule was checked against.
    pub checked: usize,
    /// Files its repos handed the audit.
    pub of: usize,
    /// `language` (the rule id names a language) or `declared` (the rule declares `applies_to`).
    pub kind: String,
    /// True when some repo's count is over the files changed since an earlier inspection (an
    /// incremental run hands the audit only those), so `of` is not the repo's file count.
    #[serde(default)]
    pub changed_files_only: bool,
}

/// What one (rule, repo) cell says. The one definition every reader of the ledger shares: the
/// merge below ([`merge_rule_entries`], whose merged entry the integrity gate then reads) and
/// the patterns-across-services matrix, which calls [`ScanLedger::cell_state`] directly.
/// Serializable because the matrix ships it to the report JSON and the cockpit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum CellState {
    /// The rule ran on the repo and found something. `sites` is the number of findings emitted.
    Violated { sites: usize },
    /// The rule ran on the repo, found nothing and was checked everywhere on it. It does NOT
    /// require files evaluated: a repo whose result was carried from an earlier inspection
    /// (nothing changed, nothing re-read) ran the rule on zero fresh files and is still clean.
    Clean,
    /// The rule has nothing to check on the repo: its concern was judged absent there, or the
    /// repo holds nothing in the rule's scope (no file in its language, not armed for it), or
    /// the rule is not selected for the repo at all.
    NotApplicable { reason: String },
    /// The rule should have been checked on the repo and was not, or not everywhere: it did not
    /// run, the spend limit stopped it, the review failed, the repo could not be read, or it
    /// ran on part of the code only. Never to be read as clean.
    NotReviewed { reason: String },
}

/// Opens the reason of a [`CellState::NotReviewed`] cell of a rule a model did work on: its label
/// says that instead of "Not reviewed" (`report_export::pattern_cell_label`).
pub(crate) use camerata_api_types::not_checked::NOT_FULLY_CHECKED;
/// Stands before the reason a tool did not run, for a rule whose code the model read.
pub(crate) const A_MODEL_READ_IT: &str = "a model read the code for this rule. ";

impl RuleLedgerEntry {
    /// This entry's [`CellState`], decided in this order: findings first (a rule that found
    /// something is violated whatever else is true of it), then a judged-not-applicable rule,
    /// then a skip because the repo holds nothing the rule covers ([`is_out_of_scope_skip`]),
    /// then every other way of not being checked (did not run, partial coverage), and clean
    /// only after all of those are ruled out.
    pub fn cell_state(&self) -> CellState {
        if self.ran && self.findings_emitted > 0 {
            return CellState::Violated {
                sites: self.findings_emitted,
            };
        }
        self.state_beside_findings()
    }

    /// What the entry says once its findings are answered for elsewhere (each is a followed
    /// convention or was ruled out by the reviewer). A ruling changes what was found, never how
    /// much was checked: a rule that read part of the code is still a rule that read part of it.
    pub(crate) fn state_beside_findings(&self) -> CellState {
        if self.not_applicable {
            return CellState::NotApplicable {
                reason: "judged not applicable: no evidence the concern exists here".to_string(),
            };
        }
        if !self.ran {
            let reason = self
                .skip_reason
                .clone()
                .unwrap_or_else(|| NOT_RUN_PLACEHOLDER.to_string());
            return if is_out_of_scope_skip(self.skip_reason.as_deref()) {
                CellState::NotApplicable { reason }
            } else {
                // A reason that already says "Not reviewed: " (#911) loses it here: the state
                // says it, and the cell's label adds it back once.
                let reason = reason
                    .strip_prefix(camerata_api_types::not_checked::NOT_REVIEWED_PREFIX)
                    .map(str::to_string)
                    .unwrap_or(reason);
                let reason = if self.only_a_model_read_it() {
                    format!("{NOT_FULLY_CHECKED}{A_MODEL_READ_IT}{reason}")
                } else if self.checked_in_part_by_a_model() {
                    format!("{NOT_FULLY_CHECKED}{reason}")
                } else {
                    reason
                };
                CellState::NotReviewed { reason }
            };
        }
        if let Some(why) = &self.partial_reason {
            return CellState::NotReviewed {
                reason: why.clone(),
            };
        }
        if let Some(why) = &self.app_server_open {
            return CellState::NotReviewed {
                reason: why.clone(),
            };
        }
        if let Some(why) = &self.unfinished_check {
            return CellState::NotReviewed {
                reason: why.clone(),
            };
        }
        if let Some(reason) = self.carried.as_ref().and_then(CarriedJudgment::sentence) {
            return CellState::NotReviewed { reason };
        }
        // The agent finder looked and judged the rule's letter unmet but harmless. That is not
        // "checked and compliant", so the cell is never clean; and it is not a problem or an
        // absent concern either. The closest state the matrix and its release-gate check already
        // know is not reviewed ("never to be read as clean"), with a reason that says what
        // happened. The model's own lines are in the operator's "Judged not a problem here" list.
        if self.judged_not_a_problem {
            return CellState::NotReviewed {
                reason: "the model judged the rule's wording unmet here but not a problem; not \
                         shown clean (see the operator's notes)"
                    .to_string(),
            };
        }
        // A deterministic architectural rule that evaluated no file in scope had nothing to look
        // at on this repo. That is not a clean result, and in the patterns matrix it must not
        // read as "this service handles the rule differently" against a service that violates
        // it. (Carried results and the semantic tier legitimately evaluate no FRESH file and
        // stay clean; a repo-level rule has no files by design.)
        if self.tier == RuleTier::Architectural
            && self.files_evaluated == 0
            && self.findings_emitted == 0
            && !self.repo_level
        {
            return CellState::NotApplicable {
                reason: "no files in scope".to_string(),
            };
        }
        CellState::Clean
    }

    /// A model worked on the rule here, and the rest of its check did not run or did not finish
    /// (#1772): an outside tool that did not run, or candidates without an answer. "Not run" is
    /// not what happened.
    pub(crate) fn checked_in_part_by_a_model(&self) -> bool {
        !self.ran && self.model_took_part == Some(true)
    }

    /// Of those, a rule whose code the model read: the other ones judge candidates of our own code
    /// ([`RuleTier::Architectural`]), and their reason says how far they came.
    pub(crate) fn only_a_model_read_it(&self) -> bool {
        self.checked_in_part_by_a_model() && self.tier != RuleTier::Architectural
    }

    /// The entry's own record that its repo was not checked in full: the rule did not run there
    /// though it should have, or it ran on part of the code. Findings and rulings do not enter.
    pub(crate) fn not_checked_in_full(&self) -> bool {
        self.partial_reason.is_some()
            || self.unfinished_check.is_some()
            || self.not_recorded_before()
            || (!self.ran
                && !self.not_applicable
                && !is_out_of_scope_skip(self.skip_reason.as_deref()))
    }

    /// The one predicate every "what's healthy" / scorecard "Clean" derivation must use
    /// instead of inferring cleanliness from mere selection.
    ///
    /// Pass-1 W2 (A5.4): a rule judged [`Self::not_applicable`] is NEVER verified-clean, even
    /// when `ran && findings_emitted == 0` — "this rule's concern doesn't exist in this
    /// codebase" is a DIFFERENT, honest claim from "this rule was checked and the codebase
    /// complies with it," and folding the two together is exactly the silencing shape this
    /// whole W2 pass exists to close (a `not_applicable` determination must never be
    /// indistinguishable from a rule that genuinely ran and found nothing to report).
    pub fn verified_clean(&self) -> bool {
        self.ran
            && self.findings_emitted == 0
            && !self.not_applicable
            && !self.judged_not_a_problem
            && self.partial_reason.is_none()
            && self.app_server_open.is_none()
            && self.unfinished_check.is_none()
            && self.carried_open().is_none()
    }
}

/// One finding that was absorbed into another row during a merge stage, with the id of the
/// row it was merged INTO — the "merged-into (with target)" breakdown entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MergedRow {
    pub rule_id: String,
    pub target_rule_id: String,
}

/// The explicit disposition breakdown a stage instrumentation site supplies for every row
/// that did NOT survive as its own output row. Any row not covered by one of these buckets
/// becomes `unaccounted` in the resulting [`StageLedgerEntry`] — see
/// [`ScanLedger::record_stage`].
///
/// W1 (Pass-1 seal fix): a stage can also GAIN rows (the scan-time external-tool preview
/// merge, the dependency audit, the evidence-of-violation gate all APPEND findings rather
/// than remove them) — `added` is the symmetric counterpart of `other` for that direction:
/// `(label, count)` naming honestly WHY `rows_out` exceeds `rows_in`. Before this, the ledger
/// could only account for row LOSSES (`rows_in >= rows_out` was baked into every call site
/// that reduces a `Vec<Finding>`); a stage that added rows had nowhere to disclose them, so
/// the two real injection points this fixes (the preview merge in `merge_scan_preview`, and
/// the evidence gate in `report_export::apply_evidence_gate`) ran OUTSIDE the ledger's view
/// entirely. See [`ScanLedger::record_stage`]'s doc comment for the now-bidirectional
/// reconciliation this enables.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct StageAccounting {
    pub merged_into: Vec<MergedRow>,
    pub routed_held: usize,
    pub routed_informational: usize,
    pub deduped: usize,
    /// Escape hatch for a stage-specific disposition that doesn't fit the four named buckets
    /// above (e.g. report_export's "excluded as a false positive" or "carved out to the
    /// dependency snapshot") — `(label, count)`. Still fully counted toward `accounted()`, so
    /// using this never masks a real integrity gap; it just names the bucket honestly instead
    /// of forcing it into a wrong-shaped one.
    pub other: Vec<(String, usize)>,
    /// `(label, count)` of rows this stage ADDED (`rows_out > rows_in`) — e.g.
    /// `("external_tool_preview_findings", 6)` or `("evidence_gate_synthesized", 2)`. Counted
    /// toward [`Self::added_total`], never [`Self::accounted`] (the two totals reconcile
    /// opposite directions — see [`ScanLedger::record_stage`]).
    #[serde(default)]
    pub added: Vec<(String, usize)>,
}

impl StageAccounting {
    /// Total of every named REMOVAL-side disposition — reconciles against `rows_in -
    /// rows_out` (a stage that shrank the row set).
    pub fn accounted(&self) -> usize {
        self.merged_into.len()
            + self.routed_held
            + self.routed_informational
            + self.deduped
            + self.other.iter().map(|(_, n)| n).sum::<usize>()
    }

    /// Total of every named ADDITION-side disposition — reconciles against `rows_out -
    /// rows_in` (a stage that grew the row set). See [`Self::added`]'s doc comment.
    pub fn added_total(&self) -> usize {
        self.added.iter().map(|(_, n)| n).sum::<usize>()
    }

    pub fn push_merge(&mut self, rule_id: impl Into<String>, target_rule_id: impl Into<String>) {
        self.merged_into.push(MergedRow {
            rule_id: rule_id.into(),
            target_rule_id: target_rule_id.into(),
        });
    }

    /// Disclose `count` rows this stage ADDED under `label` — the addition-side counterpart
    /// of `other`'s escape hatch. See [`Self::added`]'s doc comment.
    pub fn push_added(&mut self, label: impl Into<String>, count: usize) {
        self.added.push((label.into(), count));
    }
}

/// One pipeline stage's row-accounting for a single instrumented pass. The invariant (now
/// bidirectional — W1 Pass-1 seal fix):
/// `rows_in + added_total == rows_out + accounted_total + unaccounted`,
/// i.e. a stage may EITHER shrink the row set (`rows_in > rows_out`, explained by
/// `merged_into`/`routed_held`/`routed_informational`/`deduped`/`other`) OR grow it
/// (`rows_out > rows_in`, explained by `added`) — never both reconciling loosely. `unaccounted`
/// is computed by [`ScanLedger::record_stage`] as the remainder in WHICHEVER direction applies
/// — never supplied directly — so an instrumentation site cannot accidentally claim a clean
/// reconciliation it didn't actually prove.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StageLedgerEntry {
    pub stage: String,
    /// The repo this stage ran over, for a stage that runs once per repo (the merge and the
    /// stack-exception filter). Empty for a stage that runs over the whole scan, or a ledger
    /// written before stages named their repo. A disclosure for a stage that does not add up
    /// names this repo, not the whole project.
    #[serde(default)]
    pub repo: String,
    pub rows_in: usize,
    pub rows_out: usize,
    pub merged_into: Vec<MergedRow>,
    pub routed_held: usize,
    pub routed_informational: usize,
    pub deduped: usize,
    pub other: Vec<(String, usize)>,
    /// See [`StageAccounting::added`]'s doc comment. `#[serde(default)]` so a persisted
    /// pre-W1-Pass-1 ledger (no stage ever recorded an addition) still deserializes.
    #[serde(default)]
    pub added: Vec<(String, usize)>,
    pub unaccounted: usize,
    /// The model this stage ran on, resolved (never the caller's raw pick), for a stage that makes
    /// model calls: stage 1 calibration records it here. `None` for a stage with no model call or
    /// a ledger written before stages named their model. `serde(default)` for older ledgers.
    #[serde(default)]
    pub model: Option<String>,
}

impl StageLedgerEntry {
    pub fn is_integral(&self) -> bool {
        self.unaccounted == 0
    }

    /// The repo label a disclosure for this stage carries: the repo the stage ran over, or
    /// `fallback` (every repo of the scan, joined) for a stage that runs over the whole scan.
    pub fn disclosure_label<'a>(&'a self, fallback: &'a str) -> &'a str {
        if self.repo.is_empty() {
            fallback
        } else {
            &self.repo
        }
    }

    /// W2: the total of every NAMED REMOVAL-side disposition this entry recorded (merged +
    /// held + informational + deduped + the `other` escape-hatch buckets) — i.e. `rows_in -
    /// rows_out` minus whatever `unaccounted` already had to absorb, when this stage shrank the
    /// row set. Mirrors [`StageAccounting::accounted`] but over the already-reconciled,
    /// persisted entry, so a caller (or test) can state the `rows_in == rows_out +
    /// accounted_total() + unaccounted` identity explicitly instead of only checking
    /// `unaccounted == 0`. Zero (not meaningful) for a stage that grew the row set instead —
    /// see [`Self::added_total`] for that direction.
    pub fn accounted_total(&self) -> usize {
        self.merged_into.len()
            + self.routed_held
            + self.routed_informational
            + self.deduped
            + self.other.iter().map(|(_, n)| n).sum::<usize>()
    }

    /// The ADDITION-side counterpart of [`Self::accounted_total`]: the total of every named
    /// reason this stage's `rows_out` exceeded its `rows_in` (e.g. the external-tool preview
    /// merge's net-new findings, or the evidence gate's synthesized advisory rows). Zero for a
    /// stage that shrank or left the row set unchanged.
    pub fn added_total(&self) -> usize {
        self.added.iter().map(|(_, n)| n).sum::<usize>()
    }
}

/// How many places the ledger names for each repository and kind of exception.
pub const PLACES_KEPT: usize = 50;

/// How many exceptions of one kind one client repository holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SuppressionTotal {
    pub repo: String,
    pub kind: crate::client_suppressions::SuppressionKind,
    /// Exceptions; a baseline file holds many in one place.
    pub entries: usize,
    /// Places, those not listed included.
    pub places: usize,
}

/// An external tool that ran on one repository.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreviewToolRan {
    pub repo: String,
    pub tool: String,
}

/// One dependency file (a manifest or a lockfile) the dependency audit was given.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditedDependencyFile {
    pub repo: String,
    /// Repo-relative, `/`-separated.
    pub path: String,
    /// The file sits inside a folder of bundled outside code such as `vendor/`.
    pub vendored: bool,
}

/// One file that a tool did not read because it took too long.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeftOutFile {
    pub repo: String,
    /// Repo-relative, `/`-separated.
    pub path: String,
}

/// The scan-wide evaluation ledger: per-rule execution facts + per-stage row accounting,
/// accumulated during a scan (see `onboard::audit_repos`, `ai_audit::audit_repo`) and carried
/// into the report build (`report_export::build_report_json`). See the module doc comment.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ScanLedger {
    /// One entry per (rule id, repo): a rule that ran on one repo of a multi-repo scan and was
    /// skipped on another is two entries, so neither can hide the other. Kept as a list on disk
    /// (a tuple cannot be a JSON key); a ledger written before entries were per repo (a map of
    /// rule id to entry) still loads, with every entry attributed to no repo.
    #[serde(default, with = "rules_serde")]
    rules: BTreeMap<(String, String), RuleLedgerEntry>,
    /// The rules as one entry each, merged over their repos (see [`merge_rule_entries`]). Built
    /// on first read and dropped by every method that changes `rules`, so the readers that want
    /// the old, project-wide shape ([`Self::rule`], [`Self::healthy_rule_ids`], ...) borrow it.
    #[serde(skip)]
    merged: OnceLock<BTreeMap<String, RuleLedgerEntry>>,
    /// #937: for each (rule id, repo) entry whose Not reviewed row says its findings came from
    /// another check, how many findings sit under the rule in the final rows, as
    /// [`Self::restate_not_reviewed_rows`] last counted them. The merged rows read it to write
    /// their text from the same count. Worked out at the seal and again at every export, so it is
    /// never persisted; an entry not counted yet reads its `findings_emitted`.
    #[serde(skip)]
    final_findings_under_rule: BTreeMap<(String, String), usize>,
    stages: Vec<StageLedgerEntry>,
    /// The run's settings turned the deterministic checks off. A flag of its own, because the
    /// model review records the same rules after it and clears the reason on their entries.
    #[serde(default)]
    deterministic_deselected: bool,
    /// The keyed digests of every key value the secret search found (#924,
    /// [`crate::key_values`]): every export is checked against them. A ledger saved before they
    /// were recorded loads as `SavedBeforeRecording`, and a record that does not load as
    /// `Unreadable`; both refuse every export.
    #[serde(
        default = "crate::key_values::KeyValueRecord::saved_before_recording",
        deserialize_with = "crate::key_values::lenient"
    )]
    key_values: crate::key_values::KeyValueRecord,
    /// Rule ids queued for [`RuleLedgerEntry::coverage_note`] via
    /// [`Self::note_config_gated_rule`], consumed by every subsequent [`Self::record_rule`]
    /// call for the same id. Transient scan-time plumbing only — a rule's settled
    /// `coverage_note` lives on its [`RuleLedgerEntry`] once recorded, so this queue is never
    /// meaningful to persist across a (de)serialize round-trip.
    #[serde(skip)]
    config_gated_pending: BTreeSet<(String, String)>,
    /// Rule ids queued for [`INCOMPLETE_SCAN_NOTE`] via [`Self::note_incomplete_scan_rule`],
    /// consumed exactly like `config_gated_pending`; the incomplete-scan note wins when both
    /// are queued. Transient scan-time plumbing only.
    #[serde(skip)]
    incomplete_scan_pending: BTreeSet<(String, String)>,
    /// Rule ids queued for [`ADVISORY_UNAVAILABLE_NOTE`] via
    /// [`Self::note_advisory_unavailable_rule`]: a clone-based rule whose deterministic pass
    /// found candidates but whose reviewed judgment did not run. Transient scan-time plumbing.
    #[serde(skip)]
    advisory_unavailable_pending: BTreeSet<(String, String)>,
    /// Rule ids queued for [`ADVISORY_PARTIAL_NOTE`] via [`Self::note_advisory_partial_rule`]:
    /// a clone-based rule whose judgment ran but left candidates undecided. Transient.
    #[serde(skip)]
    advisory_partial_pending: BTreeSet<(String, String)>,
    /// Rule ids queued for [`RuleLedgerEntry::not_applicable`] via [`Self::
    /// note_not_applicable_rule`], consumed by every subsequent [`Self::record_rule`] call for
    /// the same id — same queue-then-settle shape as `config_gated_pending`, for the same
    /// reason (the rule's `ran` fact is settled later than the not-applicable determination).
    /// Transient scan-time plumbing only.
    #[serde(skip)]
    not_applicable_pending: BTreeSet<(String, String)>,
    /// Rule ids queued for [`RuleLedgerEntry::judged_not_a_problem`]; same shape as
    /// `not_applicable_pending`. Transient.
    #[serde(skip)]
    not_a_problem_pending: BTreeSet<(String, String)>,
    /// The agent finder's "judged not a problem here" notes, one line each (rule, place, reason),
    /// for the operator. Never in an export. `serde(default)` so an older ledger still loads.
    #[serde(default)]
    not_a_problem_notes: Vec<String>,
    /// What this scan was actually FED. See [`ScanInputFacts`].
    #[serde(default)]
    input: ScanInputFacts,
    /// Whether the sealed rows' paths are really paths. See [`PathHygiene`].
    #[serde(default)]
    path_hygiene: PathHygiene,
    /// M5: how many rows had their quoted evidence opened and checked against the scanned file.
    /// See [`EvidenceCheck`].
    #[serde(default)]
    evidence: EvidenceCheck,
    /// M4: how many sealed rows were read for real junk (held) and for wording judgments (flagged).
    /// See [`crate::junk_finding::ContentCheck`].
    #[serde(default)]
    content: crate::junk_finding::ContentCheck,
    /// A10: the rows the engine threw out and kept, by reason. The report's `discarded` rows
    /// reconcile against this ([`crate::onboard::ScanReport::discarded_reconciles`]).
    #[serde(default)]
    discarded: DiscardTally,
    /// The escalation formula's outcome (design 4.7): the group reviewer's model, the budget, how
    /// many sites were escalated, how many of those are past the budget and why, and how many
    /// sites no sub-group named. `None` until the group reviewer has run.
    #[serde(default)]
    escalation: Option<EscalationBlock>,
    /// The Fix merge (item #1): how many sub-groups went in, how many Fixes came out and which
    /// sub-groups were folded into which. A block rather than a row stage because it counts
    /// sub-groups, not rows, so the row arithmetic of the stages stays as it was. `None` for a
    /// ledger written before Fixes existed.
    #[serde(default)]
    fix_merge: Option<crate::review_tree::FixMergeBlock>,
    /// The place merge (D2): how many problem rows went in, how many places came out and how many
    /// rows are carried by another row at their place. A block, like the Fix merge, because the
    /// carrying removes no row. `None` for a ledger written before places existed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    place_merge: Option<crate::review_tree::PlaceMergeBlock>,
    /// The convention model's accounting (design 2026-11-20, section 5 step 6): for each rule
    /// with options, the finder rows citing it split into departures, conforming and unknown,
    /// plus the places recorded and the departure rows made. `None` for a ledger written before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    conventions: Option<ConventionsBlock>,
    /// The run's sites and groups for the estimate's fit; see [`GroupReviewCounts`]. Set with the
    /// escalation block. `None` until the group reviewer has run, and for a ledger written
    /// before the record existed.
    #[serde(default)]
    group_review: Option<GroupReviewCounts>,
    /// Per-stage token and cost telemetry for the scan (operator-only; see
    /// [`crate::stage_telemetry`]). Not an integrity fact: no gate reads it and no exporter
    /// renders it. `None` for a scan that made no model call or a ledger written before this
    /// field existed.
    #[serde(default)]
    stage_telemetry: Option<crate::stage_telemetry::StageTelemetry>,
    /// Which model each model stage ran on, and in which mode (#584): the client-facing copy of
    /// the models and modes in [`Self::stage_telemetry`], with no cost or timing figure. The
    /// client report's list of stages and models reads this and nothing else. An empty record is
    /// a run that made no model call; `None` is a ledger written before the record existed (the
    /// export then says "not recorded" for each stage it cannot name).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    model_stages: Option<crate::stage_models::RecordedStageModels>,
    /// The question this scan's AI findings answered (model, prompt version, rule text). The
    /// delta rescan rebuilds its prior manifest from a stored inspection, and the inspection
    /// carries this ledger, so this is how the rebuilt prior proves its carried findings still
    /// answer today's question. `None` for a ledger written before the key existed; the rescan
    /// then re-scans in full. Operator-only, like [`Self::stage_telemetry`].
    #[serde(default)]
    ai_key: Option<crate::scan_cache::AiScanKey>,
    /// Which token-efficiency measures were on for this scan ([`crate::efficiency`]), so a cost
    /// or behavior change between two runs can be traced to a switch. Operator-only. `None`
    /// for a ledger written before the switches existed.
    #[serde(default)]
    efficiency: Option<crate::efficiency::EfficiencyConfig>,
    /// What the `--max-cost-usd` spend cap did, when one was set: actual spend and everything
    /// it stopped. Operator-only (it carries dollar figures); the export gets only a
    /// "capped" fact. See [`crate::cost_cap`].
    #[serde(default)]
    cost_cap: Option<crate::cost_cap::CostCapRecord>,
    /// What an outage stop left undone, when the run stopped because the model provider could not
    /// be reached (see [`crate::run_health`]). Operator-only. `None` when the run never stopped.
    #[serde(default)]
    outage: Option<crate::run_health::OutageRecord>,
    /// The engagement the scan ran under: client engagement or not, the backend, provider and
    /// models, and whether the client's own tooling was allowed to run (see
    /// [`crate::client_lock`]). Operator-only. `None` for a ledger written before the record
    /// existed, or by a caller that does not record one.
    #[serde(default)]
    engagement: Option<crate::client_lock::EngagementRecord>,
    /// The option each rule ran with in each repository, where it is not the rule's default. The
    /// exports read them ([`crate::run_options`]). `None` for a ledger written before the record
    /// existed; an empty list means that every rule ran with its default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    rule_options: Option<Vec<crate::run_options::RunOption>>,
    /// The rules this inspection left out because their language was switched off (#1787). None
    /// for a ledger written before there was a switch, which left nothing out.
    #[serde(
        default,
        skip_serializing_if = "crate::parked_rules::ParkedRules::is_none"
    )]
    parked_rules: crate::parked_rules::ParkedRules,
    /// Set when this ledger came from a rerun of a saved run's deterministic stages on another
    /// build (#588): the build that made the model work and the build that ran the checks. The
    /// report's "How this was done" names both. `None` for every other run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    rerun: Option<crate::run_store::engine_pin::RerunRecord>,
    /// The dependency files (manifests and lockfiles) the dependency audit was given, per repo,
    /// with those inside a bundled-code folder marked vendored. Disclosed in the dependency
    /// section of every export. `serde(default)` so an older ledger still loads.
    #[serde(default)]
    audited_dependency_files: Vec<AuditedDependencyFile>,
    /// Every file that Semgrep was not given again after a run that took too long. The coverage
    /// notes and the reasons of the rules name only the first of them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    left_out_for_time: Vec<LeftOutFile>,
    /// H11: set when this run re-audited only the files that changed since an earlier
    /// inspection and carried the rest of that inspection's findings forward. The exporters
    /// state it on the cover, so a reader never takes a partial re-audit for a full one.
    /// `None` for a full scan.
    #[serde(default)]
    incremental: Option<IncrementalCarry>,
    /// #1839: the AI review's rows that a check's row took in, for the next "Rescan changes".
    /// Operator only. Empty for a ledger written before they were kept: the rescan then has the
    /// files with such rows read again.
    #[serde(default, skip_serializing_if = "JoinedRows::is_empty")]
    joined: JoinedRows,
    /// Waivers and baseline entries an older ledger counted, before the count was kept for each
    /// repository. New ledgers leave it at zero and use `client_suppression_totals`.
    #[serde(default)]
    client_suppressions_found: usize,
    /// Waiver comments, tool comments and baseline entries found in the client's repositories,
    /// one row for each repository and kind. Complete, whatever the list of places leaves out.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    client_suppression_totals: Vec<SuppressionTotal>,
    /// Where those were found, in the order the files were read: at most [`PLACES_KEPT`] for each
    /// repository and kind.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    client_suppression_places: Vec<crate::client_suppressions::SuppressionPlace>,
    /// The external tools with at least one rule that really ran, for each repository. A comment
    /// written for a tool that did not run was not overruled by this inspection.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    preview_tools_ran: Vec<PreviewToolRan>,
    /// The repos each selected rule is bound to, by upper-cased rule id. An empty list is a
    /// project-level rule, which applies to every repo. A rule with no record here is read as
    /// applying everywhere, so a repo with nothing recorded for it is "not reviewed", never
    /// "not applicable". Set via [`Self::note_rule_scope`]; used by
    /// [`Self::rule_applies_to_repo`] to tell a rule that is not bound to a repo from one that
    /// should have been checked there and was not.
    #[serde(default)]
    rule_scopes: BTreeMap<String, Vec<String>>,
    /// What the batch runner told the operator about spend it cannot count: a batch the provider
    /// no longer has, a submission that may have been accepted and orphaned, a batch that could
    /// not be cancelled. Kept whether or not a spend limit was set (the cap record's copy exists
    /// only under a limit), so provider spend outside the ledger is never disclosed on stderr
    /// alone. Operator-only. Empty for a ledger written before the field existed.
    #[serde(default)]
    runner_notes: Vec<String>,
    /// The agent finder's coverage block: for each piece of code one agent reviewed, how many of
    /// its files were read in full, read in part, sent again or not reviewed (from the agent's
    /// tool trace, never from what it said). Empty for a run of the other finder.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    finder_coverage: Vec<FinderRepoCoverage>,
    /// The agent finder's rule index figures (#787, #885), one record for each repository: the
    /// rules asked, the answers that stood as not applicable and those given from the index line
    /// alone.
    /// Operator only, like the coverage block. Empty with the rule index off, for a run of the
    /// other finder and for a ledger written before the field existed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    finder_rule_index: Vec<FinderRuleIndexRecord>,
    /// What the possible-duplicate check's model said about each candidate pair of rows at one
    /// place, and why there is none when the check did not run. Operator-only: the review view and
    /// the internal exports read it, no client package carries it, and no gate reads it. Empty for
    /// a ledger written before the check existed.
    #[serde(
        default,
        skip_serializing_if = "crate::possible_duplicate::check::DuplicateChecks::is_empty"
    )]
    duplicate_checks: crate::possible_duplicate::check::DuplicateChecks,
    /// The rule fit decisions (#616): for each finder-named id, the library rule it fits, no fit,
    /// or not judged. Operator-only; a ledger saved before rule fit existed has none.
    #[serde(
        default,
        skip_serializing_if = "crate::rule_fit::RuleFitBlock::is_empty"
    )]
    rule_fit: crate::rule_fit::RuleFitBlock,
}

/// The agent finder's coverage for one repository: one record for each piece.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FinderRepoCoverage {
    pub repo: String,
    pub pieces: Vec<FinderPieceCoverage>,
}

/// How one repository's pieces answered their rules with the agent finder's rule index on
/// (#787). The share of `not_applicable` answers given from the index line alone is what graded
/// runs judge the index on.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FinderRuleIndexRecord {
    pub repo: String,
    /// Rules on the pieces' checklists, one for each piece that owed the rule an answer.
    pub rules_asked: usize,
    /// Of those, the answers that stood as `not_applicable`.
    pub not_applicable: usize,
    /// Of those, the ones given without a whole read of the rule's file.
    pub not_applicable_from_index: usize,
    /// Of those, the rules whose text was not given to the agent (no whole read of the rule's
    /// file), whatever their answer. A ledger saved before the field existed reads as zero.
    #[serde(default)]
    pub rules_text_not_given: usize,
}

/// One piece's coverage, taken from the tool trace only.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FinderPieceCoverage {
    /// The piece's key (unit, number and a digest of its file list).
    pub piece: String,
    /// Files the piece owes a full review.
    pub files_owed: usize,
    pub read_in_full: usize,
    pub read_in_part: usize,
    pub sent_again: usize,
    pub not_reviewed: usize,
    /// Files outside the piece that were read (this covers nothing).
    pub context_files_read: usize,
    /// Whether the agent's own list of unread files matched the trace; `None` when it wrote none.
    pub agent_list_matched: Option<bool>,
    /// The files left not reviewed or read only in part, in path order.
    pub not_reviewed_files: Vec<String>,
    /// The files the piece owes, in path order. Empty in a ledger saved before the field existed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
    /// The rules the agent answered "clean" for this piece, after the checks. Read by rule fit
    /// ([`ScanLedger::finder_answered_clean`]). Empty in a ledger saved before the field existed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub clean_rules: Vec<String>,
}

impl FinderPieceCoverage {
    /// Whether every file the piece owes was read in full or sent again in full.
    pub fn complete(&self) -> bool {
        self.not_reviewed == 0 && self.read_in_part == 0
    }
}

/// What the escalation formula did in one run (design 4.4 and 4.7). The counts are the tree's,
/// never the model's.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct EscalationBlock {
    /// The group reviewer's resolved model.
    #[serde(default)]
    pub model: Option<String>,
    pub rate_per_kloc: f32,
    pub floor: usize,
    pub counted_lines: usize,
    /// `max(floor, ceil(counted_lines / 1000 * rate))`.
    pub budget: usize,
    /// Every site the group reviewer wanted to escalate, above and below the line.
    pub candidates: usize,
    /// Candidates in the architect's queue: the budget's worth plus the ones past it.
    pub escalated: usize,
    /// The rows behind `candidates` (a site can hold several nominated rows). Zero in a run
    /// saved before the block stated both units.
    #[serde(default)]
    pub candidate_rows: usize,
    /// The rows behind `escalated`. Zero in a run saved before the block stated both units.
    #[serde(default)]
    pub escalated_rows: usize,
    /// `escalated - budget` when positive.
    pub over_budget: usize,
    /// The sites in the report, so the share below is checkable.
    pub total_sites: usize,
    /// `escalated / total_sites`.
    pub share_escalated: f64,
    /// Escalated sites by reason (wire name).
    #[serde(default)]
    pub by_reason: BTreeMap<String, usize>,
    /// The escalated sites past the budget, by the reason that allowed it.
    #[serde(default)]
    pub over_budget_by_reason: BTreeMap<String, usize>,
    /// Of [`Self::over_budget_by_reason`], the rows past the budget only because they are held
    /// for a decision at high or critical with a security reason
    /// ([`camerata_api_types::review::EscalationCandidate::rises_when_held`]): their reason at
    /// their severity alone would have kept them below the line. Empty in a run saved before the
    /// rule existed.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub over_budget_held: BTreeMap<String, usize>,
    /// The reasons that were allowed past the budget in this run (wire names, in priority order):
    /// the project's effective set, so a set the engine upgraded on load is on record.
    #[serde(default)]
    pub over_budget_reasons: Vec<String>,
    /// The list above is the set the line was marked with, whatever it holds: an empty list then
    /// means no reason may pass the budget, and not the default set. False in a block saved
    /// before the set was recorded, whose empty list reads as the default.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub over_budget_set_recorded: bool,
    /// Sites the group reviewer's sub-groups did not name; they sit in the rule's `unplaced`
    /// sub-group, and are listed by site key.
    #[serde(default)]
    pub unplaced: Vec<String>,
    /// Rules the group reviewer read.
    #[serde(default)]
    pub rules_reviewed: usize,
    /// Rules it could not read (each is a failed part of the report).
    #[serde(default)]
    pub rules_failed: usize,
}

impl EscalationBlock {
    /// This block as the reviewed tree states it, for an export (WO9, wave 5 follow-up).
    ///
    /// Stage 2 records the block when it runs. A later step can change what it counted: the seal
    /// throws a row out, so an escalated site is no longer a site of the report, and the tree is
    /// re-counted ([`crate::review_tree::build_tree`]) while this block is not. An export therefore
    /// never copies the recorded counts. It takes the candidates and the budget from the tree it
    /// is exporting, keeps only the candidates whose site is still a row, and carries over what the
    /// tree cannot know (the model, the rate, the floor and the groups the reviewer read).
    pub fn derived_from_tree(
        &self,
        tree: &crate::review_tree::ReviewTree,
        rows: &[crate::onboard::Finding],
    ) -> Self {
        let keys: std::collections::HashSet<&str> =
            rows.iter().map(|f| f.site_key.as_str()).collect();
        let candidates: Vec<_> = tree
            .candidates
            .iter()
            .filter(|c| keys.contains(c.key.as_str()))
            .collect();
        // The budget counts slots: rows at one site share one (R-1).
        let (slots, escalated) =
            camerata_api_types::review::count_slots(candidates.iter().copied());
        let escalated_rows = candidates.iter().filter(|c| c.escalated).count();
        let budget = tree.budget.budget;
        let mut by_reason: BTreeMap<String, usize> = BTreeMap::new();
        let mut over_by_reason: BTreeMap<String, usize> = BTreeMap::new();
        for c in candidates.iter().filter(|c| c.escalated) {
            *by_reason.entry(c.reason.as_str().to_string()).or_default() += 1;
            if let Some(why) = c.over_budget_reason {
                *over_by_reason.entry(why.as_str().to_string()).or_default() += 1;
            }
        }
        let total = rows.len();
        Self {
            model: self.model.clone(),
            rate_per_kloc: tree.budget.rate_per_kloc,
            floor: tree.budget.floor,
            counted_lines: tree.budget.counted_lines,
            budget,
            candidates: slots,
            escalated,
            candidate_rows: candidates.len(),
            escalated_rows,
            over_budget: escalated.saturating_sub(budget),
            total_sites: total,
            share_escalated: if total == 0 {
                0.0
            } else {
                escalated as f64 / total as f64
            },
            by_reason,
            over_budget_by_reason: over_by_reason,
            over_budget_held: Self::held_over_budget_rows(
                candidates.iter().copied(),
                &self.allowed_reasons(),
            ),
            over_budget_reasons: self.over_budget_reasons.clone(),
            over_budget_set_recorded: self.over_budget_set_recorded,
            unplaced: self
                .unplaced
                .iter()
                .filter(|k| keys.contains(k.as_str()))
                .cloned()
                .collect(),
            rules_reviewed: self.rules_reviewed,
            rules_failed: self.rules_failed,
        }
    }

    /// The escalated rows past the budget that only a hold lifted, by reason
    /// ([`Self::over_budget_held`]), under the over-budget set `allowed`. A site goes past the
    /// budget as a whole (R-1), so a row is counted here when a row at its site rises on its hold
    /// and no row there may pass the budget for its own reason at its own severity: its whole
    /// site rose on the hold.
    pub fn held_over_budget_rows<'a>(
        candidates: impl IntoIterator<Item = &'a camerata_api_types::review::EscalationCandidate>,
        allowed: &[camerata_api_types::review::EscalationReason],
    ) -> BTreeMap<String, usize> {
        // The rows past the budget by site; a candidate stored before slots existed (slot 0) is
        // a site of its own.
        let mut sites: BTreeMap<
            (bool, usize),
            Vec<&camerata_api_types::review::EscalationCandidate>,
        > = BTreeMap::new();
        for (at, c) in candidates.into_iter().enumerate() {
            if c.escalated && c.over_budget_reason.is_some() {
                let site = if c.slot == 0 {
                    (false, at)
                } else {
                    (true, c.slot as usize)
                };
                sites.entry(site).or_default().push(c);
            }
        }
        let mut out: BTreeMap<String, usize> = BTreeMap::new();
        for rows in sites.values() {
            let by_reason = rows
                .iter()
                .any(|c| c.reason.may_exceed_budget(c.ordering_severity(), allowed));
            let by_hold = rows.iter().any(|c| c.rises_when_held().is_some());
            if by_reason || !by_hold {
                continue;
            }
            for over in rows.iter().filter_map(|c| c.over_budget_reason) {
                *out.entry(over.as_str().to_string()).or_default() += 1;
            }
        }
        out
    }

    /// [`Self::over_budget_reasons`] read back as reasons; a name that is not one is left out.
    /// A block saved before the set was recorded (an empty list) reads as the default set.
    fn allowed_reasons(&self) -> Vec<camerata_api_types::review::EscalationReason> {
        if self.over_budget_reasons.is_empty() && !self.over_budget_set_recorded {
            return camerata_api_types::review::EscalationReason::default_over_budget_set();
        }
        self.over_budget_reasons
            .iter()
            .filter_map(|n| camerata_api_types::review::EscalationReason::parse(n))
            .collect()
    }

    /// The sentence the methodology section and the ledger state: "Escalated 347 of a budget of
    /// 300 (47 over, all unauthenticated reach or secret exposure at high or critical)".
    pub fn sentence(&self) -> String {
        use camerata_api_types::review::EscalationReason;
        if self.over_budget == 0 {
            return format!(
                "Escalated {} of a budget of {} (none over)",
                self.escalated, self.budget
            );
        }
        // A reason is named at the severity it may pass the budget at only when some row passed it
        // that way; the rows a hold alone lifted are named by the hold, never by a severity they
        // may not have.
        let mut reasons: Vec<EscalationReason> = self
            .over_budget_by_reason
            .iter()
            .filter(|(name, n)| **n > self.over_budget_held.get(*name).copied().unwrap_or(0))
            .filter_map(|(name, _)| EscalationReason::parse(name))
            .collect();
        reasons.sort_by_key(|r| r.rank());
        // A reason is past the budget at high or critical, a major problem (#1133). Unverified
        // evidence is past it at any severity.
        let at_major: Vec<&str> = reasons
            .iter()
            .filter(|r| **r != EscalationReason::EvidenceUnverified)
            .map(|r| r.phrase())
            .collect();
        let mut parts: Vec<String> = Vec::new();
        if !at_major.is_empty() {
            parts.push(format!("{} at high or critical", at_major.join(" or ")));
        }
        if reasons.contains(&EscalationReason::EvidenceUnverified) {
            parts.push(format!(
                "{} at any severity",
                EscalationReason::EvidenceUnverified.phrase()
            ));
        }
        if self.over_budget_held.values().any(|n| *n > 0) {
            parts.push(
                "rows held for a decision at high or critical with a security reason".to_string(),
            );
        }
        if parts.is_empty() {
            return format!(
                "Escalated {} of a budget of {} ({} over)",
                self.escalated, self.budget, self.over_budget
            );
        }
        format!(
            "Escalated {} of a budget of {} ({} over, all {})",
            self.escalated,
            self.budget,
            self.over_budget,
            parts.join(", and ")
        )
    }
}

/// H11: what an incremental run re-audited and what it carried forward unchanged.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct IncrementalCarry {
    /// Files re-audited this run (the ones that changed).
    #[serde(default)]
    pub changed: usize,
    /// Files not re-audited, whose earlier findings were carried forward.
    #[serde(default)]
    pub carried_files: usize,
    /// Findings carried forward from the earlier inspection.
    #[serde(default)]
    pub carried_findings: usize,
    /// The commit of the earlier inspection the carried findings came from, when known.
    #[serde(default)]
    pub prior_sha: Option<String>,
    /// #791: of the files re-audited, how many did not change and were read because they import
    /// a changed file (**Also read files that import a changed file**). 0 when not ticked.
    #[serde(default)]
    pub importers_read: usize,
    /// #1798: the judgments of the rules came along with the findings. False on a run saved
    /// before they did: what it says of a rule in a repository with unchanged files is then no
    /// more than a guess, and a rescan of it does not carry it on.
    #[serde(default)]
    pub judgments_carried: bool,
    /// #1839: the places counted for each way of a rule came along too. False on a run saved
    /// before they did: its records count the files read again only.
    #[serde(default)]
    pub conventions_carried: bool,
}

/// One rule's convention accounting: the finder rows citing it, split into three parts that add
/// up to the total, and the recorded places with the departure rows made from them.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ConventionLedgerRule {
    pub repo: String,
    pub rule_id: String,
    /// Finder rows citing the rule.
    pub finder_rows: usize,
    /// Of those, departures from the standard.
    pub departures: usize,
    /// Of those, conforming (including places that follow the rule's default).
    pub conforming: usize,
    /// Of those, with no standard or an option that could not be worked out.
    pub unknown: usize,
    /// Places the scan recorded across the rule's options.
    pub recorded_places: usize,
    /// Departure rows the standard asked for beside the finder's own.
    pub departure_rows: usize,
}

impl ConventionLedgerRule {
    /// The three parts add up to the total.
    pub fn reconciles(&self) -> bool {
        self.departures + self.conforming + self.unknown == self.finder_rows
    }
}

/// The convention accounting of a run, one entry per (repo, rule with options).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ConventionsBlock {
    pub rules: Vec<ConventionLedgerRule>,
    /// Finder rows the records counted that are in neither the final rows nor the rows set aside
    /// (lost between tagging and the report). Worked out from the final rows by
    /// [`Self::check_finder_rows_kept`]; zero until that check runs.
    #[serde(default)]
    pub lost_finder_rows: usize,
}

impl ConventionsBlock {
    /// Built from the convention records and the rows they ask for.
    pub fn from_records(
        records: &[camerata_api_types::audit::RuleConvention],
        rows: &[crate::onboard::Finding],
    ) -> Self {
        use camerata_api_types::audit::PlaceStatus;
        let rules = records
            .iter()
            .map(|c| {
                let count = |f: &dyn Fn(PlaceStatus) -> bool| {
                    c.finder_rows.iter().filter(|r| f(r.status)).count()
                };
                ConventionLedgerRule {
                    repo: c.repo.clone(),
                    rule_id: c.rule_id.clone(),
                    finder_rows: c.finder_rows.len(),
                    departures: count(&|s| s == PlaceStatus::Departs),
                    conforming: count(&|s| {
                        matches!(s, PlaceStatus::Conforms | PlaceStatus::FollowsRuleDefault)
                    }),
                    unknown: count(&|s| s == PlaceStatus::NoStandard),
                    recorded_places: c.options.iter().map(|o| o.places.len()).sum(),
                    departure_rows: rows
                        .iter()
                        .filter(|f| {
                            f.repo == c.repo
                                && f.rule_id.eq_ignore_ascii_case(&c.rule_id)
                                && f.captures
                                    .contains_key(crate::conventions::CONVENTION_PLACE_CAPTURE)
                        })
                        .count(),
                }
            })
            .collect();
        Self {
            rules,
            lost_finder_rows: 0,
        }
    }

    /// The independent check (design section 5, step 6): every finder row a record counted is
    /// still in the final rows (as a row, or as a place absorbed into one) or in the rows set
    /// aside. The three-part sum above is true by construction; this is what catches a row lost
    /// in a merge or a dedup after it was tagged. Rows match by site key when they have one, else
    /// by their place (repo, path, line). Returns the rows that are gone, and records how many.
    pub fn check_finder_rows_kept(
        &mut self,
        records: &[camerata_api_types::audit::RuleConvention],
        rows: &[crate::onboard::Finding],
        discarded: &[crate::onboard::Finding],
    ) -> Vec<(String, String, usize)> {
        let keys: std::collections::HashSet<&str> = rows
            .iter()
            .chain(discarded)
            .map(|f| f.site_key.as_str())
            .chain(
                rows.iter()
                    .flat_map(|f| f.flagged_by.iter().map(|s| s.site_key.as_str())),
            )
            .filter(|k| !k.is_empty())
            .collect();
        let same = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
        // Only a FINAL row's `flagged_by` accounts for a folded row (the owner's ruling).
        let is_final = |f: &crate::onboard::Finding| rows.iter().any(|r| std::ptr::eq(r, f));
        let place = |repo: &str, path: &str, line: usize, rule: &str| {
            let path = path.trim_start_matches("./");
            rows.iter().chain(discarded).any(|f| {
                (f.repo == repo
                    && f.path.trim_start_matches("./") == path
                    && f.line == line
                    && same(&f.rule_id, rule))
                    || f.also_locations.iter().any(|l| {
                        l.repo == repo
                            && l.path.trim_start_matches("./") == path
                            && l.line == line
                            && same(&l.rule_id, rule)
                    })
                    // A row the collapse folded into another stays on the survivor's
                    // `flagged_by` at its own place, under its own rule id: merged, not lost.
                    || (f.repo == repo
                        && is_final(f)
                        && f.flagged_by.iter().any(|s| {
                            s.path.trim_start_matches("./") == path
                                && s.line == line
                                && same(&s.rule_id, rule)
                        }))
            })
        };
        let mut lost = Vec::new();
        for c in records {
            for r in &c.finder_rows {
                let kept = (!r.site_key.is_empty() && keys.contains(r.site_key.as_str()))
                    || place(&c.repo, &r.path, r.line, &r.keyed_rule_id);
                if !kept {
                    lost.push((c.rule_id.clone(), r.path.clone(), r.line));
                }
            }
        }
        self.lost_finder_rows = lost.len();
        lost
    }

    /// Every rule's three parts add up to its total, and no finder row was lost.
    pub fn reconciles(&self) -> bool {
        self.lost_finder_rows == 0 && self.rules.iter().all(ConventionLedgerRule::reconciles)
    }
}

/// The facts about a scan's INPUT, recorded so the integrity gate can judge them.
///
/// # Why the gate needed this, and why it lives on the ledger
///
/// Every family the gate had asked a question about the MACHINERY: did the tier run, was the
/// skip justified, do the stages reconcile. All of them were satisfied on 2026-10-16 by a
/// hearth scan whose audit prompt was **63% Camerata's own prior output** — the engine had
/// written `.camerata-scan-cache.json` into the scanned repo and collected it back as source
/// on the next run, displacing real code until `code_chars` went from 103,307 to 277,543 at
/// an unchanged 88 files. Twelve rules then "found nothing", the gate passed, and the defect
/// was caught only by an external grader reading a shipped client report.
///
/// No output-side check could have caught that honestly. A regression floor comparing this
/// export against a previous one would have reported twelve rule regressions and sent
/// somebody to read twelve rule definitions — which is exactly what happened, twice, before
/// the input was measured. **The question "did we feed it the right thing" is cheaper, is
/// decidable, and is the one that was never asked.**
///
/// These live on the LEDGER rather than being passed alongside it because
/// `camerata integrity-gate --ledger <path>` evaluates a ledger read from disk, often on a
/// different machine or days later. A fact the gate cannot find in that file is a fact the
/// standalone gate cannot check at all.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanInputFacts {
    /// Files admitted into the scan, after noise pruning.
    #[serde(default)]
    pub files_scanned: usize,
    /// Files pruned as build/dep/cache/generated noise before scanning.
    #[serde(default)]
    pub files_excluded: usize,
    /// Characters of code across the admitted files — the honest size of the digest the model
    /// was shown.
    #[serde(default)]
    pub code_chars: usize,
    /// Files admitted whose path matched the engine's own reserved `.camerata-` prefix
    /// (`onboard::files::is_engine_artifact`).
    ///
    /// **This must be zero.** Any other value means Camerata audited its own output, which is
    /// the 2026-10-16 defect exactly. Counted at collection time, where the predicate already
    /// runs, so recording it costs nothing and needs no new instrumentation — a gate that
    /// needs new instrumentation to work is a gate that silently passes until somebody
    /// remembers to instrument.
    #[serde(default)]
    pub engine_artifacts_admitted: usize,
    /// The model the audit pass actually used, as resolved rather than as requested.
    ///
    /// `None` means NOT RECORDED, which is not the same as "no model ran" — the resolution
    /// chain falls through to the built-in default, and only an
    /// explicit caller pick used to be written down. That gap made every before/after
    /// comparison in the 2026-10-16 sweep unfalsifiable: the baseline recorded
    /// `claude-sonnet-5` and both later runs recorded nothing, so "the engine regressed" could
    /// be neither confirmed nor refuted. A graded run must not repeat that.
    #[serde(default)]
    pub audit_model: Option<String>,
    /// Auditable files the scan did NOT read, by path and reason (over the size cap, or past
    /// the file cap). H4: listed under Coverage in the report and `json/inspection.json` so a skipped
    /// file is named, never silently absent. `serde(default)` so an older ledger still loads.
    #[serde(default)]
    pub skipped_files: Vec<SkippedFile>,
    /// Skipped files NOT named in `skipped_files`, because the list holds at most
    /// [`SKIPPED_FILES_LISTED_PER_REASON`] paths per reason. Every renderer states it as "and K
    /// more", so a bounded list never reads as the whole list. `serde(default)` for older ledgers.
    #[serde(default)]
    pub skipped_beyond_cap_total: usize,
    /// How many files were skipped for each reason, over ALL of them: the named list is bounded,
    /// these counts are not. The Coverage summary prints them. `serde(default)` for older ledgers.
    #[serde(default)]
    pub skipped_totals: SkippedTotals,
    /// Each repo that reached the file limit, with how many of its files the scan did not read.
    /// `serde(default)` for older ledgers.
    #[serde(default)]
    pub file_cap_hits: Vec<FileCapHit>,
    /// Each type of file nothing reads or lists, per repo, with how many files of it the walk met
    /// (#855): Coverage names each as "File type not recognized (.zzz, 2 files)", or an image,
    /// font or other binary type under its own group, "Images, fonts and other binary files (not
    /// code) (.png, 2 files)" (#861, binary types first in each repo), counted over every file,
    /// named in `skipped_files` or not. `serde(default)` for older ledgers.
    #[serde(default)]
    pub unrecognized_types: Vec<UnrecognizedTypeCount>,
}

/// One type of file nothing reads or lists in one repo (#855), with how many files of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnrecognizedTypeCount {
    /// The repo (`owner/repo`).
    pub repo: String,
    /// The extension with a dot (".zzz"), or the whole name of a file with none.
    pub extension: String,
    pub files: usize,
    /// Whether the type is an image, a font or another binary file (#861), named under that
    /// group in Coverage. Recorded when the run is saved, never derived again from the extension,
    /// so an inspection saved before #861 (where it is absent, and so false) still names its types
    /// as its rows do: "File type not recognized". Left out of the JSON when false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub binary: bool,
    /// Whether the type is compiled code or a packaged build (#996), named under that group in
    /// Coverage. Recorded when the run is saved, as `binary` is, so an inspection saved before
    /// #996 (where it is absent, and so false) still names its types as its rows do. Left out of
    /// the JSON when false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub compiled: bool,
}

impl UnrecognizedTypeCount {
    /// The Not read group the type was recorded under.
    pub fn group(&self) -> crate::onboard::files::NotReadTypeGroup {
        use crate::onboard::files::NotReadTypeGroup;
        if self.binary {
            NotReadTypeGroup::Binary
        } else if self.compiled {
            NotReadTypeGroup::Compiled
        } else {
            NotReadTypeGroup::Unrecognized
        }
    }
}

/// Files skipped, counted per [`SkipReason`] over every file, named or not.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkippedTotals {
    #[serde(default)]
    pub oversize: usize,
    #[serde(default)]
    pub beyond_file_cap: usize,
    #[serde(default)]
    pub not_text: usize,
    /// Files the project's exclusion list names: not read, by agreement.
    #[serde(default)]
    pub excluded_by_agreement: usize,
    /// Files with a line longer than the room's read page: not read.
    #[serde(default)]
    pub long_line: usize,
    /// TOML files nested deeper than the parsers can read safely (#990): not read.
    #[serde(default)]
    pub too_deeply_nested: usize,
    /// Files that declare themselves generated: not read, billed or counted; the secret checks
    /// searched each. The one stated exception to read equals billed.
    #[serde(default)]
    pub generated: usize,
    /// Generated files the secret checks did NOT search (the floor was off, the file is over the
    /// secret search ceiling or is not text): not read, billed or counted either.
    #[serde(default)]
    pub generated_unsearched: usize,
    /// Hand-written files of a type the inspection does not read yet
    /// (`onboard::files::NOT_INSPECTED_TYPES`): not read, billed or searched for secrets.
    #[serde(default)]
    pub not_inspected_type: usize,
    /// The same, for the files the engine still opens to read their declared runtime or package
    /// versions ([`SkipReason::NotInspectedVersionsOnly`]): not billed or searched for secrets.
    #[serde(default)]
    pub not_inspected_versions_only: usize,
    /// Smart contract files ([`SkipReason::SmartContract`]): not read, billed or searched for
    /// secrets.
    #[serde(default)]
    pub smart_contract: usize,
    /// Files of a type nothing reads or lists ([`SkipReason::UnrecognizedType`]): not read,
    /// billed or searched for secrets.
    #[serde(default)]
    pub unrecognized_type: usize,
    /// Images, fonts and other binary files ([`SkipReason::BinaryFile`], #861): not read, billed
    /// or searched for secrets.
    #[serde(default)]
    pub binary_file: usize,
    /// Compiled code and packaged builds ([`SkipReason::CompiledBuild`], #996): not read, billed
    /// or searched for secrets.
    #[serde(default)]
    pub compiled_build: usize,
    /// Symbolic links: never followed, so what one points to is not read through it.
    #[serde(default)]
    pub symlink: usize,
    /// Git submodules that were not fetched: none of their files were there to read.
    #[serde(default)]
    pub submodule: usize,
    /// Tracked files whose NAME is not UTF-8 text: the file is not read, and its contents were
    /// never looked at.
    #[serde(default)]
    pub name_not_text: usize,
    /// Patterns in Excluded by agreement that match only files never read anyway. Patterns, not
    /// files: each is counted once per run, however many repos it was recorded for.
    #[serde(default)]
    pub excluded_never_read: usize,
    /// True when the deterministic floor ran its secret checks over the contents of files that
    /// were not read for the inspection (over the file size limit, or with a long line). The
    /// three counts below mean nothing when this is false. Not part of [`Self::total`].
    #[serde(default)]
    pub secret_search_ran: bool,
    /// Files not read for the inspection whose contents were still searched for secrets.
    #[serde(default)]
    pub secret_searched: usize,
    /// Files over the secret search ceiling (`onboard::files::MAX_SECRET_SCAN_BYTES`): file-name
    /// checks only. These are also counted in `oversize`.
    #[serde(default)]
    pub secret_over_ceiling: usize,
    /// Files over the file size limit and under the ceiling that are not text this scan can
    /// decode: file-name checks only. These are also counted in `oversize`.
    #[serde(default)]
    pub secret_oversize_not_text: usize,
    /// Files over the file size limit and under the ceiling that the run's total secret search
    /// budget (`onboard::files::MAX_SECRET_SEARCH_TOTAL_BYTES`) left unsearched: file-name checks
    /// only. These are also counted in `oversize`.
    #[serde(default)]
    pub secret_over_budget: usize,
    /// Files that are never read, billed or counted but whose contents the secret checks search
    /// (generated by name or folder, vendored code, lockfiles), per class. Not part of
    /// [`Self::total`]: these files are in the "excluded as build, dependency or generated
    /// noise" figure, not in the files-not-read list.
    #[serde(default)]
    pub secret_only: SecretOnlyTotals,
}

/// What the secret search did over one class of file that is never read for the inspection.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClassSearch {
    /// Files of the class the walk met (text, not binary), searched or not.
    #[serde(default)]
    pub files: usize,
    /// Files whose contents the secret checks opened and searched.
    #[serde(default)]
    pub searched: usize,
}

impl ClassSearch {
    /// Files of the class the contents search did not open (over the per-file ceiling, not text,
    /// over the class's total byte budget, or past its file limit): checked by name only.
    pub fn unsearched(&self) -> usize {
        self.files.saturating_sub(self.searched)
    }

    pub fn add(&mut self, other: ClassSearch) {
        self.files += other.files;
        self.searched += other.searched;
    }
}

/// [`ClassSearch`] for each class of file the secret search reaches without reading it for the
/// inspection (`onboard::secret_only::SecretOnlyClass`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecretOnlyTotals {
    /// Generated by name or folder: `dist/`, `build/`, minified bundles, source maps, codegen.
    #[serde(default)]
    pub generated: ClassSearch,
    /// Vendored code and installed dependencies: `node_modules/`, `vendor/` and the like.
    #[serde(default)]
    pub vendored: ClassSearch,
    /// Lockfiles.
    #[serde(default)]
    pub lockfile: ClassSearch,
    /// True when the secret checks ran over these three classes at all (the floor was on), even
    /// if the repositories held none. A run saved by a build without the search reads false, which
    /// is how `--recheck-saved` knows to run it.
    #[serde(default)]
    pub ran: bool,
    /// Files met that are generated code the architectural check may be given as reference text
    /// (not `dist/`, minified bundles or source maps). Coverage states the reference-text
    /// exception only when this is above zero.
    #[serde(default)]
    pub reference_files: usize,
}

impl SecretOnlyTotals {
    pub fn any(&self) -> bool {
        self.generated.files + self.vendored.files + self.lockfile.files > 0
    }

    pub fn add(&mut self, other: SecretOnlyTotals) {
        self.generated.add(other.generated);
        self.vendored.add(other.vendored);
        self.lockfile.add(other.lockfile);
        self.ran |= other.ran;
        self.reference_files += other.reference_files;
    }

    /// Files opened and searched, all three classes.
    pub fn searched(&self) -> usize {
        self.generated.searched + self.vendored.searched + self.lockfile.searched
    }
}

/// Secret rows by class of file, for the recheck's plan and its record.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecretOnlyRows {
    #[serde(default)]
    pub generated: usize,
    #[serde(default)]
    pub vendored: usize,
    #[serde(default)]
    pub lockfile: usize,
}

impl SecretOnlyRows {
    pub fn total(&self) -> usize {
        self.generated + self.vendored + self.lockfile
    }
}

impl SkippedTotals {
    /// Files skipped for `reason`.
    pub fn of(&self, reason: SkipReason) -> usize {
        match reason {
            SkipReason::Oversize => self.oversize,
            SkipReason::BeyondFileCap => self.beyond_file_cap,
            SkipReason::NotText => self.not_text,
            SkipReason::ExcludedByAgreement => self.excluded_by_agreement,
            SkipReason::LongLine => self.long_line,
            SkipReason::TooDeeplyNested => self.too_deeply_nested,
            SkipReason::Generated => self.generated,
            SkipReason::GeneratedUnsearched => self.generated_unsearched,
            SkipReason::NotInspectedType => self.not_inspected_type,
            SkipReason::NotInspectedVersionsOnly => self.not_inspected_versions_only,
            SkipReason::SmartContract => self.smart_contract,
            SkipReason::UnrecognizedType => self.unrecognized_type,
            SkipReason::BinaryFile => self.binary_file,
            SkipReason::CompiledBuild => self.compiled_build,
            SkipReason::ExcludedNeverRead => self.excluded_never_read,
            SkipReason::Symlink => self.symlink,
            SkipReason::Submodule => self.submodule,
            SkipReason::NameNotText => self.name_not_text,
        }
    }

    /// Files skipped for any reason. Patterns that removed nothing (`excluded_never_read`) are
    /// not files and are not in it.
    pub fn total(&self) -> usize {
        self.oversize
            + self.beyond_file_cap
            + self.not_text
            + self.excluded_by_agreement
            + self.long_line
            + self.too_deeply_nested
            + self.generated
            + self.generated_unsearched
            + self.not_inspected_type
            + self.not_inspected_versions_only
            + self.smart_contract
            + self.unrecognized_type
            + self.binary_file
            + self.compiled_build
            + self.symlink
            + self.submodule
            + self.name_not_text
    }

    fn add(&mut self, reason: SkipReason) {
        *self.count_of(reason) += 1;
    }

    /// Take one file off `reason`'s count (a file a later stage names under another reason).
    fn remove(&mut self, reason: SkipReason) {
        let count = self.count_of(reason);
        *count = count.saturating_sub(1);
    }

    /// The count `reason` adds to.
    fn count_of(&mut self, reason: SkipReason) -> &mut usize {
        match reason {
            SkipReason::Oversize => &mut self.oversize,
            SkipReason::BeyondFileCap => &mut self.beyond_file_cap,
            SkipReason::NotText => &mut self.not_text,
            SkipReason::ExcludedByAgreement => &mut self.excluded_by_agreement,
            SkipReason::LongLine => &mut self.long_line,
            SkipReason::TooDeeplyNested => &mut self.too_deeply_nested,
            SkipReason::Generated => &mut self.generated,
            SkipReason::GeneratedUnsearched => &mut self.generated_unsearched,
            SkipReason::NotInspectedType => &mut self.not_inspected_type,
            SkipReason::NotInspectedVersionsOnly => &mut self.not_inspected_versions_only,
            SkipReason::SmartContract => &mut self.smart_contract,
            SkipReason::UnrecognizedType => &mut self.unrecognized_type,
            SkipReason::BinaryFile => &mut self.binary_file,
            SkipReason::CompiledBuild => &mut self.compiled_build,
            SkipReason::ExcludedNeverRead => &mut self.excluded_never_read,
            SkipReason::Symlink => &mut self.symlink,
            SkipReason::Submodule => &mut self.submodule,
            SkipReason::NameNotText => &mut self.name_not_text,
        }
    }
}

/// A repo whose walk reached the file limit (`onboard::files::HARD_CAP_FILES`): the scan read the
/// first files in path order and did not read `not_scanned` more.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileCapHit {
    /// The repo (`owner/repo`).
    pub repo: String,
    /// Auditable files past the limit, none of which was read.
    pub not_scanned: usize,
    /// The file limit that was in effect for this walk. 0 on a ledger written before it was
    /// recorded, which is read as the production limit.
    #[serde(default)]
    pub limit: usize,
}

/// What the group reviewer was asked, in the terms the pre-flight estimate is made in, recorded
/// with the run so the estimate can be refitted from saved runs
/// (`camerata_ui_core::scan::GROUP_REVIEW_SATURATION_K`). Set by [`ScanLedger::record_escalation`]
/// from the ledger's own stages and rules.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupReviewCounts {
    /// The sites stage 1 calibrated: what the estimate's site count predicts.
    pub stage1_sites: usize,
    /// The sites stage 2 read (stage 1's, plus the rows the merge, the previews and the evidence
    /// check added).
    pub sites: usize,
    /// The rules stage 2 was asked about: the ones it read and the ones it could not.
    pub groups: usize,
    /// The rules that ran, the ceiling on the groups.
    pub rules_in_play: usize,
    /// The files the scan read: what the estimate's site count is sized from
    /// (`camerata_ui_core::scan::RUN_FIT`), recorded beside the sites it predicts so the next fit
    /// reads them from one place. 0 on a ledger written before it was recorded.
    #[serde(default)]
    pub files: usize,
}

/// A10: how many rows the engine threw out and kept, by reason (`engine_discard`). Every one of
/// them is a row of `ScanReport::discarded`; none was deleted.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscardTally {
    /// Rows thrown out, by the reason written on the row.
    #[serde(default)]
    pub by_reason: std::collections::BTreeMap<String, usize>,
}

impl DiscardTally {
    /// Every row thrown out.
    pub fn total(&self) -> usize {
        self.by_reason.values().sum()
    }
}

/// M5: the tally of the evidence check, which opens each row's file and looks for the quoted
/// snippet near the cited line (`onboard::evidence_check`).
///
/// Every row is in exactly one bucket: `exempt` (the check does not apply to its kind, see
/// `evidence_check::Exempt`), or checked, and a checked row is either `verified` or
/// `unverified`. So `checked == verified + unverified` and `checked + exempt` is the number of
/// rows the check saw ([`Self::reconciles`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvidenceCheck {
    /// Rows whose snippet was looked for in the file.
    #[serde(default)]
    pub checked: usize,
    /// Checked rows whose snippet was found within the window around the cited line.
    #[serde(default)]
    pub verified: usize,
    /// Checked rows whose snippet was not found there. Each is held for review.
    #[serde(default)]
    pub unverified: usize,
    /// Rows the check does not apply to, by kind.
    #[serde(default)]
    pub exempt: usize,
    /// Absorbed sites (`Finding::also_locations`) whose snippet was looked for in their own file,
    /// counted apart from the rows. A site that is a consequence of the row's root cause (its
    /// snippet describes an impact, not a line) is not checked and not counted.
    #[serde(default)]
    pub site_checked: usize,
    /// Absorbed sites the check does not apply to: a consequence of the row's root cause (its
    /// snippet describes an impact), a site in another repository, a site with no snippet or no
    /// line, and every site of a row exempt by kind. `site_checked + site_exempt` is every
    /// absorbed site the check saw.
    #[serde(default)]
    pub site_exempt: usize,
    /// Checked absorbed sites whose snippet was found near their own line.
    #[serde(default)]
    pub site_verified: usize,
    /// Checked absorbed sites whose snippet was not found. Each holds its row.
    #[serde(default)]
    pub site_unverified: usize,
}

impl EvidenceCheck {
    /// Every absorbed site the check saw.
    pub fn sites_seen(&self) -> usize {
        self.site_checked + self.site_exempt
    }

    /// Every row the check saw.
    pub fn rows_seen(&self) -> usize {
        self.checked + self.exempt
    }

    /// Whether the counts agree with each other: every checked row is verified or unverified.
    pub fn reconciles(&self) -> bool {
        self.checked == self.verified + self.unverified
            && self.site_checked == self.site_verified + self.site_unverified
    }

    /// Add another tally (a second repo's) to this one.
    pub fn add(&mut self, other: EvidenceCheck) {
        self.checked += other.checked;
        self.verified += other.verified;
        self.unverified += other.unverified;
        self.exempt += other.exempt;
        self.site_checked += other.site_checked;
        self.site_exempt += other.site_exempt;
        self.site_verified += other.site_verified;
        self.site_unverified += other.site_unverified;
    }
}

/// How many skipped paths are named per reason. A huge repository can have tens of thousands of
/// files past the file cap; a report that listed them all would bury the rest of Coverage, so
/// the first paths (in walk order) are named and the remainder is counted.
pub const SKIPPED_FILES_LISTED_PER_REASON: usize = 1_000;

/// Collects skipped files while honouring [`SKIPPED_FILES_LISTED_PER_REASON`]. Pure, so the
/// bound is testable without a real tree.
#[derive(Debug, Default)]
pub struct SkippedFileList {
    listed: Vec<SkippedFile>,
    listed_per_reason: std::collections::HashMap<SkipReason, usize>,
    beyond_cap_total: usize,
    totals: SkippedTotals,
    file_cap_hits: Vec<FileCapHit>,
    unrecognized_types: Vec<UnrecognizedTypeCount>,
    /// Never-read patterns already recorded, so a project-wide wildcard pattern is one row.
    never_read_seen: std::collections::HashSet<String>,
}

/// What one repo's walk skipped, as the walk reports it (`onboard::files::ExtractedRepo`).
pub struct RepoSkips<'a> {
    /// Files over `onboard::files::MAX_FILE_BYTES`.
    pub oversize: Vec<String>,
    /// Files past `onboard::files::HARD_CAP_FILES`.
    pub beyond_cap: Vec<String>,
    /// Files that are not text this scan can decode.
    pub not_text: Vec<String>,
    /// Files the project's exclusion list names (`onboard::scope`): not read, by agreement.
    pub excluded_by_agreement: Vec<String>,
    /// Files with a line longer than the room's read page.
    pub long_line: Vec<String>,
    /// TOML files nested deeper than the parsers can read safely
    /// (`onboard::files::too_deep_label`, #990).
    pub too_deeply_nested: Vec<String>,
    /// Files that declare themselves generated (`onboard::files::declares_generated`) and whose
    /// contents the secret checks searched.
    pub generated: Vec<String>,
    /// Files that declare themselves generated and were NOT searched for secrets (floor off, over
    /// the secret search ceiling, or not text).
    pub generated_unsearched: Vec<String>,
    /// Hand-written files of a type the inspection does not read yet
    /// (`onboard::files::NOT_INSPECTED_TYPES`), smart contract files among them.
    pub not_inspected_type: Vec<String>,
    /// Files of a type nothing reads or lists (`onboard::files::ExtractedRepo::unrecognized`),
    /// images, fonts and other binary files among them (split off here, #861).
    pub unrecognized: Vec<String>,
    /// The same files counted by type, as the walk tallied them
    /// (`ExtractedRepo::unclassified_types`).
    pub unrecognized_types: Vec<(String, usize)>,
    /// Excluded by agreement patterns that match only files never read anyway: listed by the
    /// pattern, so the client sees the exclusion removed nothing that would have been read.
    pub excluded_never_read: Vec<String>,
    /// Symbolic links (`onboard::files::symlink_label`): never followed, so never read through.
    pub symlink: Vec<String>,
    /// Git submodules that were not fetched (`onboard::files::submodule_label`), by path.
    pub submodule: Vec<String>,
    /// Tracked paths whose name is not UTF-8 text (`onboard::files::name_not_text_label`), shown
    /// with each invalid byte as a hex escape: the file is not read.
    pub name_not_text: Vec<String>,
    /// The size in bytes of each skipped file the walk could measure, by path.
    pub sizes: &'a std::collections::HashMap<String, u64>,
    /// The file limit the walk applied.
    pub file_cap: usize,
}

impl SkippedFileList {
    /// Record one skipped file of unknown size: named while its reason is under the bound,
    /// counted after.
    pub fn push(&mut self, repo: &str, path: String, reason: SkipReason) {
        self.push_sized(repo, path, reason, None);
    }

    /// [`Self::push`] with the file's size in bytes, when known. Every file is counted in the
    /// per-reason totals, named or not.
    pub fn push_sized(&mut self, repo: &str, path: String, reason: SkipReason, bytes: Option<u64>) {
        self.totals.add(reason);
        let seen = self.listed_per_reason.entry(reason).or_insert(0);
        if *seen < SKIPPED_FILES_LISTED_PER_REASON {
            *seen += 1;
            self.listed.push(SkippedFile {
                repo: repo.to_string(),
                path,
                reason,
                bytes,
            });
        } else {
            self.beyond_cap_total += 1;
        }
    }

    /// Record everything one repo's walk skipped, with sizes, and note the repo if it reached the
    /// file limit. The one call the scan makes per repo.
    pub fn record_repo(&mut self, repo: &str, skips: RepoSkips<'_>) {
        let not_scanned = skips.beyond_cap.len();
        // The files of a type not inspected yet that the engine still opens for declared
        // versions carry their own reason: never plainly "not read".
        let (not_inspected_plain, not_inspected_versions, smart_contract) =
            crate::onboard::files::split_not_inspected(&skips.not_inspected_type);
        // Images, fonts and other binary files (#861) and compiled code and packaged builds
        // (#996) are their own groups, and their types come in group order in this repo's lines
        // so no group's lines are split by another's.
        let split = crate::onboard::files::split_unrecognized(&skips.unrecognized);
        let mut types = skips.unrecognized_types;
        crate::onboard::files::types_in_group_order(&mut types, |(extension, _)| extension);
        self.unrecognized_types
            .extend(
                types
                    .into_iter()
                    .map(|(extension, files)| UnrecognizedTypeCount {
                        repo: repo.to_string(),
                        binary: crate::onboard::files::is_binary_type_key(&extension),
                        compiled: crate::onboard::files::is_compiled_type_key(&extension),
                        extension,
                        files,
                    }),
            );
        for (paths, reason) in [
            (skips.oversize, SkipReason::Oversize),
            (skips.beyond_cap, SkipReason::BeyondFileCap),
            (skips.not_text, SkipReason::NotText),
            (skips.excluded_by_agreement, SkipReason::ExcludedByAgreement),
            (skips.long_line, SkipReason::LongLine),
            (skips.too_deeply_nested, SkipReason::TooDeeplyNested),
            (skips.generated, SkipReason::Generated),
            (skips.generated_unsearched, SkipReason::GeneratedUnsearched),
            (not_inspected_plain, SkipReason::NotInspectedType),
            (not_inspected_versions, SkipReason::NotInspectedVersionsOnly),
            (smart_contract, SkipReason::SmartContract),
            (skips.excluded_never_read, SkipReason::ExcludedNeverRead),
            (skips.symlink, SkipReason::Symlink),
            (skips.submodule, SkipReason::Submodule),
            (skips.name_not_text, SkipReason::NameNotText),
            // Last in the repo; `finish` also moves these rows after every other repo's rows.
            (split.binary, SkipReason::BinaryFile),
            (split.compiled, SkipReason::CompiledBuild),
            (split.unrecognized, SkipReason::UnrecognizedType),
        ] {
            for path in paths {
                if reason == SkipReason::ExcludedNeverRead
                    && !self.never_read_seen.insert(path.clone())
                {
                    continue;
                }
                let bytes = skips.sizes.get(&path).copied();
                self.push_sized(repo, path, reason, bytes);
            }
        }
        if not_scanned > 0 {
            self.file_cap_hits.push(FileCapHit {
                repo: repo.to_string(),
                not_scanned,
                limit: skips.file_cap,
            });
        }
    }

    /// The count of every skipped file per reason. Read before [`Self::finish`].
    pub fn totals(&self) -> SkippedTotals {
        self.totals
    }

    /// Record what the secret checks did over the files not read for the inspection: `searched`
    /// had their contents searched, `over_ceiling`, `not_text` and `over_budget` (over-limit files)
    /// got file-name checks only. Called once per repo when the deterministic floor ran.
    pub fn record_secret_search(
        &mut self,
        searched: usize,
        over_ceiling: usize,
        not_text: usize,
        over_budget: usize,
    ) {
        self.totals.secret_over_budget += over_budget;
        self.totals.secret_search_ran = true;
        self.totals.secret_searched += searched;
        self.totals.secret_over_ceiling += over_ceiling;
        self.totals.secret_oversize_not_text += not_text;
    }

    /// Record what the secret checks did over the files that are never read for the inspection
    /// (generated by name or folder, vendored, lockfiles). Called once per repo when the floor ran.
    pub fn record_secret_only(&mut self, totals: SecretOnlyTotals) {
        self.totals.secret_search_ran = true;
        self.totals.secret_only.add(totals);
    }

    /// The repos that reached the file limit. Read before [`Self::finish`].
    pub fn file_cap_hits(&self) -> Vec<FileCapHit> {
        self.file_cap_hits.clone()
    }

    /// Each type of file nothing reads or lists, per repo, in record order (#855). Read before
    /// [`Self::finish`].
    pub fn unrecognized_types(&self) -> Vec<UnrecognizedTypeCount> {
        self.unrecognized_types.clone()
    }

    /// The named files and the count of those not named.
    pub fn finish(self) -> (Vec<SkippedFile>, usize) {
        // Binary files (#861), compiled code and packaged builds (#996) and files of a type
        // nothing recognizes come after every other row of every repo (#855 review round 2), so
        // one repo full of images never pushes another repo's skipped files out of the PDF's
        // capped list. The types nobody has listed come first (they may be hand-written code),
        // then the compiled rows (code, but never readable here), then the binary rows last, so
        // images never push either out of the list (#861 review round 1). Every other row keeps
        // its order.
        let (mut listed, last): (Vec<SkippedFile>, Vec<SkippedFile>) =
            self.listed.into_iter().partition(|f| {
                !matches!(
                    f.reason,
                    SkipReason::BinaryFile
                        | SkipReason::CompiledBuild
                        | SkipReason::UnrecognizedType
                )
            });
        let rank = |reason: SkipReason| match reason {
            SkipReason::UnrecognizedType => 0,
            SkipReason::CompiledBuild => 1,
            _ => 2,
        };
        let mut last = last;
        // A stable sort: each group keeps its order.
        last.sort_by_key(|f| rank(f.reason));
        listed.extend(last);
        (listed, self.beyond_cap_total)
    }
}

/// One auditable file the scan did not read. See [`ScanInputFacts::skipped_files`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkippedFile {
    /// The repo (`owner/repo`).
    pub repo: String,
    /// Repo-relative, forward-slashed path.
    pub path: String,
    pub reason: SkipReason,
    /// The file's size in bytes, when the walk could measure it. `serde(default)` so an older
    /// ledger still loads.
    #[serde(default)]
    pub bytes: Option<u64>,
}

/// Why a file was not read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkipReason {
    /// Larger than `onboard::files::MAX_FILE_BYTES` (1 MB).
    Oversize,
    /// Past `onboard::files::HARD_CAP_FILES` (20,000 files) in its repo.
    BeyondFileCap,
    /// Not text this scan can decode: a binary key store, or a file in a legacy code page (H9).
    /// UTF-16 with a byte order mark is decoded and read, so it is not in this class.
    NotText,
    /// Named by the project's exclusion list (`onboard::scope`): the client and the operator
    /// agreed it is not part of the inspection, so it is not read, counted or billed.
    ExcludedByAgreement,
    /// A line longer than the room's read page: the file cannot be read in full.
    LongLine,
    /// A TOML file nested deeper than its parser can read on a runtime worker's stack
    /// (`camerata_ai_detect::toml_guard::MAX_TOML_NESTING`, #990): refused before any parser
    /// reads it, so a hostile manifest cannot abort the inspection. The secret checks still
    /// search its text.
    TooDeeplyNested,
    /// The file declares itself generated in a comment near its top (a tool's own marker): it is
    /// not read for the inspection, billed or counted, but the secret checks searched it.
    Generated,
    /// A generated file the secret checks did not search: the deterministic floor was off, the
    /// file is over the secret search ceiling, or it is not text.
    GeneratedUnsearched,
    /// A hand-written file of a type the inspection does not read yet
    /// (`onboard::files::NOT_INSPECTED_TYPES`, GitHub #338): never opened, so not read, billed or
    /// searched for secrets. Listed so Coverage is never silent about a hand-written file.
    NotInspectedType,
    /// A file of a type not inspected yet that the engine still opens to read its declared runtime
    /// or package versions (a project file, a `Gemfile`): not billed or searched for secrets, and
    /// never called plainly not read.
    NotInspectedVersionsOnly,
    /// Smart contract source (Solidity, Vyper, Move, Cairo; `onboard::files::SMART_CONTRACT_TYPES`,
    /// #855): never opened, so not read, billed or searched for secrets. Smart contract auditing
    /// is outside this inspection.
    SmartContract,
    /// A file of a type nothing reads or lists (#855): never opened, so not read, billed or
    /// searched for secrets. Listed so no type is only the operator's tally.
    UnrecognizedType,
    /// An image, a font or another binary file (`onboard::files::BINARY_TYPES`, #861): never
    /// opened, so not read, billed or searched for secrets. Its own group, so
    /// [`SkipReason::UnrecognizedType`] is left for types nobody has listed.
    BinaryFile,
    /// Compiled code or a packaged build (`onboard::files::COMPILED_TYPES`, #996): never opened,
    /// so not read, billed or searched for secrets. Code, so never under
    /// [`SkipReason::BinaryFile`]; its own group, so [`SkipReason::UnrecognizedType`] is left for
    /// types nobody has listed.
    CompiledBuild,
    /// An Excluded by agreement pattern that matches only files Camerata never reads anyway: the
    /// exclusion removed nothing that would have been read or billed.
    ExcludedNeverRead,
    /// A symbolic link: never followed, so the file or folder it points to (inside the repository,
    /// outside it, or nothing) is not read, billed or counted through it.
    Symlink,
    /// A Git submodule that was not fetched: its folder holds no file, so none of its code was
    /// read, billed or searched for secrets.
    Submodule,
    /// A tracked file whose NAME is not UTF-8 text: the file is not read (its contents were
    /// never looked at), and the name is shown with each invalid byte as a hex escape.
    NameNotText,
}

impl SkipReason {
    /// The client-facing reason, as the Coverage section states it.
    pub fn label(self) -> String {
        match self {
            SkipReason::Oversize => format!(
                "over the {} file size limit",
                crate::onboard::files::max_file_label()
            ),
            SkipReason::BeyondFileCap => "beyond the 20,000-file limit".to_string(),
            SkipReason::NotText => "not UTF-8 text".to_string(),
            SkipReason::ExcludedByAgreement => "excluded by agreement".to_string(),
            SkipReason::LongLine => crate::onboard::files::long_line_label(),
            SkipReason::TooDeeplyNested => crate::onboard::files::too_deep_label(),
            SkipReason::Generated => crate::onboard::files::generated_label(),
            SkipReason::GeneratedUnsearched => crate::onboard::files::generated_unsearched_label(),
            SkipReason::NotInspectedType => crate::onboard::files::not_inspected_label(),
            SkipReason::NotInspectedVersionsOnly => {
                crate::onboard::files::not_inspected_versions_label()
            }
            SkipReason::SmartContract => crate::onboard::files::smart_contract_label(),
            SkipReason::UnrecognizedType => crate::onboard::files::unrecognized_type_label(),
            SkipReason::BinaryFile => crate::onboard::files::binary_label(),
            SkipReason::CompiledBuild => crate::onboard::files::compiled_label(),
            SkipReason::ExcludedNeverRead => {
                "excluded by agreement; nothing here is read by default".to_string()
            }
            SkipReason::Symlink => crate::onboard::files::symlink_label(),
            SkipReason::Submodule => crate::onboard::files::submodule_label(),
            SkipReason::NameNotText => crate::onboard::files::name_not_text_label(),
        }
    }
}

/// W21 — whether every row's `path` is actually a repository-relative FILE PATH.
///
/// # The two shapes this counts, both measured in a shipped export
///
/// On the clean 2026-10-18 hearth export, 42 of 237 rows carried something other than a path
/// in the field a client reads as one:
///
/// - **32 absolute paths**, every one from the ESLint preview tier, of the form
///   `/Users/auditor/Documents/Repos/.../app/admin/page.tsx`. That discloses the auditor's
///   username and directory habits, and it is useless to the client, who cannot open a path
///   rooted on a machine they have no access to.
/// - **10 prose paths**, where an unparseable evidence citation put the whole sentence in the
///   field: `"app/api/bookings/route.ts:15-39 — booking insert, payment insert, and slot
///   update execute as three separate awaits with no transaction boundary"`, 180 characters
///   rendered as a file path in the PDF and the workbook.
///
/// Both sources are fixed. This counts what reaches the SEALED row set anyway, because a
/// future tier can reintroduce either and neither source fix can see that happen.
///
/// # Why it is computed at the seal point
///
/// [`crate::onboard::ScanReport::seal`] is the documented moment the row set becomes final —
/// every row-adding pass has run and no exporter can mutate it afterwards. That is the only
/// place where "every row" is a complete and stable statement, and it is upstream of all
/// three exporters, so one audit covers the PDF, the workbook and the JSON rather than
/// needing a check per renderer.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PathHygiene {
    /// Rows examined.
    #[serde(default)]
    pub rows_total: usize,
    /// Rows whose `path` is absolute — a POSIX leading `/` or a Windows `C:\` / `C:/` drive
    /// prefix. Always wrong in an artifact: the client's checkout is somewhere else.
    #[serde(default)]
    pub absolute: usize,
    /// Rows whose `path` contains a backslash separator. Wrong even on Windows, because the
    /// artifacts and the client's own tooling both address files with forward slashes.
    #[serde(default)]
    pub backslash: usize,
    /// Rows whose `path` is prose rather than a path: it carries an em/en-dash note
    /// separator, joins several locations with `, `, or exceeds any plausible path length.
    #[serde(default)]
    pub prose: usize,
    /// One offending value, truncated, so a failure names something instead of only counting.
    /// A gate that reports "7 bad paths" sends somebody grepping; one that quotes the worst
    /// row sends them to the right file.
    #[serde(default)]
    pub worst_example: Option<String>,
    /// Distinct rows failing at least one axis. Tracked rather than derived, because the
    /// three counts overlap unpredictably: 32 absolute plus 10 prose is 42 bad rows when the
    /// sets are disjoint and 32 when prose is a subset, and a max() or a sum would be wrong
    /// in opposite directions.
    #[serde(default)]
    pub offending_rows: usize,
}

impl PathHygiene {
    /// Classify one row's `path`. Returns `(absolute, backslash, prose)`.
    ///
    /// The prose signals are deliberately narrow and drawn from the measured defect rather
    /// than from what prose could look like in principle. A real repository path may contain
    /// spaces (the hearth fixture lives under a folder whose name has one), so spaces alone prove
    /// nothing; `" - "` is excluded too, despite the citation parser splitting on it, because
    /// a hyphen with spaces is plausible enough in a path that flagging it would cry wolf.
    /// What a path never contains is an em-dash note separator, a `, ` joining two locations,
    /// or 200 characters.
    pub fn classify(path: &str) -> (bool, bool, bool) {
        let bytes = path.as_bytes();
        let absolute = path.starts_with('/')
            || (bytes.len() > 2
                && bytes[0].is_ascii_alphabetic()
                && bytes[1] == b':'
                && (bytes[2] == b'\\' || bytes[2] == b'/'));
        let backslash = path.contains('\\');
        let prose =
            path.contains(" — ") || path.contains(" – ") || path.contains(", ") || path.len() > 200;
        (absolute, backslash, prose)
    }

    /// `true` when nothing is wrong.
    pub fn is_clean(&self) -> bool {
        self.absolute == 0 && self.backslash == 0 && self.prose == 0
    }

    /// Audit a whole row set. `paths` is every sealed row's `path`.
    pub fn audit<'a>(paths: impl Iterator<Item = &'a str>) -> Self {
        let mut h = Self::default();
        for path in paths {
            h.rows_total += 1;
            if path.is_empty() {
                // An intentionally unlocated row (W21: an unparseable citation now yields an
                // empty path rather than prose). Absence is correct here, not a defect.
                continue;
            }
            let (absolute, backslash, prose) = Self::classify(path);
            if absolute {
                h.absolute += 1;
            }
            if backslash {
                h.backslash += 1;
            }
            if prose {
                h.prose += 1;
            }
            if absolute || backslash || prose {
                h.offending_rows += 1;
                // Keep the LONGEST offender: prose paths are the hardest to recognise from a
                // count alone, and they are the long ones.
                if h.worst_example
                    .as_ref()
                    .is_none_or(|w| w.len() < path.len())
                {
                    h.worst_example = Some(path.chars().take(160).collect());
                }
            }
        }
        h
    }
}

impl ScanLedger {
    pub fn new() -> Self {
        Self::default()
    }

    /// The key values the run's secret search found (#924).
    pub fn key_values(&self) -> &crate::key_values::KeyValueRecord {
        &self.key_values
    }

    /// Record the key values the run's secret search found (#924).
    pub fn record_key_values(&mut self, record: crate::key_values::KeyValueRecord) {
        self.key_values = record;
    }

    pub fn is_empty(&self) -> bool {
        self.rules.is_empty() && self.stages.is_empty()
    }

    /// Drop the merged view; every method that changes `rules` calls this.
    fn invalidate_merged(&mut self) {
        self.merged = OnceLock::new();
    }

    /// The ledger's saved text in today's words ([`crate::saved_words`]): each rule's skip reason
    /// and coverage note, and the notes it keeps for the reader. The export reads a run saved
    /// before PR 1123 through this; the stored run is never rewritten.
    pub(crate) fn put_saved_texts_in_todays_words(&mut self) {
        for entry in self.rules.values_mut() {
            for text in [&mut entry.skip_reason, &mut entry.coverage_note]
                .into_iter()
                .flatten()
            {
                crate::saved_words::put_in_todays_words(text);
            }
        }
        for text in self
            .runner_notes
            .iter_mut()
            .chain(self.not_a_problem_notes.iter_mut())
        {
            crate::saved_words::put_in_todays_words(text);
        }
        self.merged = OnceLock::new();
    }

    /// The rules merged over their repos, one entry per rule id. See [`merge_rule_entries`].
    fn merged_rules(&self) -> &BTreeMap<String, RuleLedgerEntry> {
        self.merged.get_or_init(|| {
            let mut out: BTreeMap<String, RuleLedgerEntry> = BTreeMap::new();
            // `rules` is ordered by rule id, then repo, so one rule's entries sit together.
            let mut group: Vec<&RuleLedgerEntry> = Vec::new();
            for entry in self.rules.values() {
                if group.first().is_some_and(|g| g.rule_id != entry.rule_id) {
                    let merged = merge_rule_entries(&group, &self.final_findings_under_rule);
                    out.insert(merged.rule_id.clone(), merged);
                    group.clear();
                }
                group.push(entry);
            }
            if !group.is_empty() {
                let merged = merge_rule_entries(&group, &self.final_findings_under_rule);
                out.insert(merged.rule_id.clone(), merged);
            }
            out
        })
    }

    /// Record what this scan was fed. See [`ScanInputFacts`].
    ///
    /// Called once, at the point the file collection and the model resolution are both
    /// settled. Overwrites rather than accumulates: these are facts about one scan, not a
    /// running total, and a second call means a second scan that should have its own ledger.
    pub fn record_input(&mut self, input: ScanInputFacts) {
        self.input = input;
    }

    /// Record the possible-duplicate check's answers. Overwrites: one scan, one record.
    pub fn record_duplicate_checks(
        &mut self,
        checks: crate::possible_duplicate::check::DuplicateChecks,
    ) {
        self.duplicate_checks = checks;
    }

    /// The possible-duplicate check's stored answers (empty when it did not run).
    pub fn duplicate_checks(&self) -> &crate::possible_duplicate::check::DuplicateChecks {
        &self.duplicate_checks
    }

    /// The rule ledger's entry for `rule_id` in `repo`, when the repository was checked for it.
    pub fn rule_in_repo(&self, rule_id: &str, repo: &str) -> Option<&RuleLedgerEntry> {
        self.rules.get(&(rule_id.to_string(), repo.to_string()))
    }

    /// Record the rule fit decisions (#616). Overwrites: one run, one record.
    pub fn record_rule_fit(&mut self, block: crate::rule_fit::RuleFitBlock) {
        self.rule_fit = block;
    }

    /// The rule fit decisions (empty when rule fit never ran).
    pub fn rule_fit(&self) -> &crate::rule_fit::RuleFitBlock {
        &self.rule_fit
    }

    /// Record the scan's per-stage cost telemetry. Overwrites: one scan, one record.
    pub fn record_stage_telemetry(&mut self, telemetry: crate::stage_telemetry::StageTelemetry) {
        self.stage_telemetry = Some(telemetry);
    }

    /// Record which model each model stage ran on. Overwrites: one scan, one record.
    pub fn record_model_stages(&mut self, stages: crate::stage_models::RecordedStageModels) {
        self.model_stages = Some(stages);
    }

    /// Record the question this scan's AI findings answered. See [`Self::ai_key`].
    pub fn record_ai_key(&mut self, key: crate::scan_cache::AiScanKey) {
        self.ai_key = Some(key);
    }

    /// Record which efficiency measures were on. Overwrites: one scan, one record.
    pub fn record_efficiency(&mut self, efficiency: crate::efficiency::EfficiencyConfig) {
        self.efficiency = Some(efficiency);
    }

    /// The efficiency measures that were on, when the scan recorded them.
    pub fn efficiency(&self) -> Option<&crate::efficiency::EfficiencyConfig> {
        self.efficiency.as_ref()
    }

    /// Record what the spend cap did. Overwrites: one scan, one record.
    pub fn record_cost_cap(&mut self, record: crate::cost_cap::CostCapRecord) {
        self.cost_cap = Some(record);
    }

    /// Append the notes the batch runner kept on the run's meter (see [`Self::runner_notes`]).
    /// Appends: the scan and the group review each run on a meter of their own.
    pub fn record_runner_notes(&mut self, notes: Vec<String>) {
        self.runner_notes.extend(notes);
    }

    /// What the batch runner told the operator about spend this ledger cannot count, oldest
    /// first, with or without a spend limit.
    pub fn runner_notes(&self) -> &[String] {
        &self.runner_notes
    }

    /// Record the agent finder's coverage of `repo`, one record for each piece (replacing an
    /// earlier record of the same repository).
    pub fn record_finder_coverage(
        &mut self,
        repo: &str,
        pieces: impl IntoIterator<Item = FinderPieceCoverage>,
    ) {
        self.finder_coverage.retain(|r| r.repo != repo);
        self.finder_coverage.push(FinderRepoCoverage {
            repo: repo.to_string(),
            pieces: pieces.into_iter().collect(),
        });
    }

    /// The agent finder's coverage block, one entry for each repository. Empty for a run of the
    /// other finder.
    pub fn finder_coverage(&self) -> &[FinderRepoCoverage] {
        &self.finder_coverage
    }

    /// Whether the agent finder, in the piece of `repo` that holds `path`, answered that the code
    /// follows `rule_id`. False when nothing says so (another finder, an older ledger).
    pub fn finder_answered_clean(&self, repo: &str, path: &str, rule_id: &str) -> bool {
        self.finder_coverage
            .iter()
            .filter(|r| r.repo == repo)
            .flat_map(|r| &r.pieces)
            .any(|p| {
                p.files.iter().any(|f| f == path)
                    && p.clean_rules
                        .iter()
                        .any(|r| r.eq_ignore_ascii_case(rule_id))
            })
    }

    /// Record the agent finder's rule index figures for one repository (replacing an earlier
    /// record of the same repository).
    pub fn record_finder_rule_index(&mut self, record: FinderRuleIndexRecord) {
        self.finder_rule_index.retain(|r| r.repo != record.repo);
        self.finder_rule_index.push(record);
    }

    /// The agent finder's rule index figures, one entry for each repository. Empty with the
    /// rule index off.
    pub fn finder_rule_index(&self) -> &[FinderRuleIndexRecord] {
        &self.finder_rule_index
    }

    /// Record that the run stopped on an outage. Overwrites: one scan, one record.
    pub fn record_outage(&mut self, record: crate::run_health::OutageRecord) {
        self.outage = Some(record);
    }

    /// What the outage stop left undone, when the run stopped.
    pub fn outage(&self) -> Option<&crate::run_health::OutageRecord> {
        self.outage.as_ref()
    }

    /// True when the run stopped on an outage, so the inspection is incomplete.
    pub fn is_outage_stopped(&self) -> bool {
        self.outage.is_some()
    }

    /// Add the dependency files one repo's audit was given.
    pub fn record_audited_dependency_files(&mut self, files: Vec<AuditedDependencyFile>) {
        self.audited_dependency_files.extend(files);
    }

    /// The dependency files the audit was given, across repos, in the order recorded.
    pub fn audited_dependency_files(&self) -> &[AuditedDependencyFile] {
        &self.audited_dependency_files
    }

    /// Record the files of `repo` that a tool did not read because it took too long, in the place of
    /// what an earlier pass over it recorded.
    pub fn record_left_out_for_time(&mut self, repo: &str, files: Vec<String>) {
        self.left_out_for_time.retain(|f| f.repo != repo);
        let files = files.into_iter().map(|path| LeftOutFile {
            repo: repo.to_string(),
            path,
        });
        self.left_out_for_time.extend(files);
    }

    /// The files that a tool did not read because it took too long, across repos.
    pub fn left_out_for_time(&self) -> &[LeftOutFile] {
        &self.left_out_for_time
    }

    /// Record the engagement this scan ran under. Overwrites: one scan, one record.
    pub fn record_engagement(&mut self, record: crate::client_lock::EngagementRecord) {
        self.engagement = Some(record);
    }

    /// Add the options one repository's rules ran with ([`crate::run_options::recorded`]). An empty
    /// list is a record too: that repository ran with every default.
    pub fn record_rule_options(&mut self, options: Vec<crate::run_options::RunOption>) {
        self.rule_options
            .get_or_insert_with(Vec::new)
            .extend(options);
    }

    /// Record the rules this inspection leaves out for their language. Overwrites.
    pub fn record_parked_rules(&mut self, parked: crate::parked_rules::ParkedRules) {
        self.parked_rules = parked;
    }

    /// Add selected rules the engine was not handed, as [`Self::record_parked_rules`] records the
    /// ones it was.
    pub fn add_parked_rules(
        &mut self,
        selected: &[crate::onboard::SelectedRule],
        corpus: Option<&camerata_rules::RuleSet>,
    ) {
        let more = crate::parked_rules::ParkedRules::of_run(selected, corpus);
        self.parked_rules.not_run.extend(more.not_run);
    }

    /// The rules this inspection left out for their language.
    pub fn parked_rules(&self) -> &crate::parked_rules::ParkedRules {
        &self.parked_rules
    }

    /// The options the rules ran with, when the run recorded them.
    pub fn rule_options(&self) -> Option<&[crate::run_options::RunOption]> {
        self.rule_options.as_deref()
    }

    /// Record that this ledger came from a rerun of the deterministic stages (#588). Overwrites.
    pub fn record_rerun(&mut self, rerun: crate::run_store::engine_pin::RerunRecord) {
        self.rerun = Some(rerun);
    }

    /// The rerun this ledger came from, when it did.
    pub fn rerun(&self) -> Option<&crate::run_store::engine_pin::RerunRecord> {
        self.rerun.as_ref()
    }

    /// Add to the count an older ledger holds, which names no repository.
    #[cfg(test)]
    pub fn add_client_suppressions(&mut self, found: usize) {
        self.client_suppressions_found += found;
    }

    /// Record what `repo` held, count and places, in place of what was recorded for it before: a
    /// repository looked at again holds what it holds now, not both. Every place of `places` is
    /// one of `repo`.
    pub fn record_client_suppressions(
        &mut self,
        repo: &str,
        places: Vec<crate::client_suppressions::SuppressionPlace>,
    ) {
        self.client_suppression_totals.retain(|t| t.repo != repo);
        self.client_suppression_places.retain(|p| p.repo != repo);
        let mut totals: Vec<SuppressionTotal> = Vec::new();
        for place in places {
            let at = totals.iter().position(|t| t.kind == place.kind);
            let at = at.unwrap_or_else(|| {
                totals.push(SuppressionTotal {
                    repo: repo.to_string(),
                    kind: place.kind,
                    entries: 0,
                    places: 0,
                });
                totals.len() - 1
            });
            let total = &mut totals[at];
            total.entries += place.entries;
            total.places += 1;
            if total.places <= PLACES_KEPT {
                self.client_suppression_places.push(place);
            }
        }
        self.client_suppression_totals.extend(totals);
    }

    /// Record which external tools ran on which repository, in place of what was recorded before.
    pub fn record_preview_tools_ran(&mut self, ran: Vec<PreviewToolRan>) {
        self.preview_tools_ran = ran;
    }

    /// True when the check that `kind` of exception speaks to ran on `repo`: always for Camerata's
    /// own two, for osv-scanner when it was given a file and for the rest when the tool ran.
    fn overruled(&self, repo: &str, kind: crate::client_suppressions::SuppressionKind) -> bool {
        match kind.tool() {
            None => true,
            Some(tool) if tool == crate::dep_audit::TOOL_NAME => {
                self.audited_dependency_files.iter().any(|f| f.repo == repo)
            }
            Some(tool) => self
                .preview_tools_ran
                .iter()
                .any(|r| r.repo == repo && r.tool == tool),
        }
    }

    /// Where the waivers, tool comments and baseline entries of the client were found, for the
    /// checks that ran. At most [`PLACES_KEPT`] for each repository and kind; see
    /// [`Self::client_suppression_places_found`] for how many there are.
    pub fn client_suppression_places(
        &self,
    ) -> impl Iterator<Item = &crate::client_suppressions::SuppressionPlace> {
        self.client_suppression_places
            .iter()
            .filter(|p| self.overruled(&p.repo, p.kind))
    }

    /// How many places there are, those the ledger does not name included, for the checks that ran.
    pub fn client_suppression_places_found(&self) -> usize {
        self.overruled_totals().map(|t| t.places).sum()
    }

    /// Waivers and baseline entries found in the client's repositories and not honoured, for the
    /// checks that ran.
    pub fn client_suppressions_found(&self) -> usize {
        self.client_suppressions_found + self.overruled_totals().map(|t| t.entries).sum::<usize>()
    }

    fn overruled_totals(&self) -> impl Iterator<Item = &SuppressionTotal> {
        self.client_suppression_totals
            .iter()
            .filter(|t| self.overruled(&t.repo, t.kind))
    }

    /// Record that this run was incremental (H11). Overwrites: one scan, one record.
    pub fn record_incremental(&mut self, carry: IncrementalCarry) {
        self.incremental = Some(carry);
    }

    /// What this run carried forward from an earlier inspection, when it was incremental.
    /// #791: how many of the re-audited files were read because they import a changed file. A
    /// run that carried nothing (a full scan) read every file and records nothing.
    pub fn note_importers_read(&mut self, files: usize) {
        if let Some(carry) = self.incremental.as_mut() {
            carry.importers_read = files;
        }
    }

    pub fn incremental(&self) -> Option<&IncrementalCarry> {
        self.incremental.as_ref()
    }

    /// The engagement this scan ran under, when it recorded one.
    pub fn engagement(&self) -> Option<&crate::client_lock::EngagementRecord> {
        self.engagement.as_ref()
    }

    /// What the spend cap did, when one was set.
    pub fn cost_cap(&self) -> Option<&crate::cost_cap::CostCapRecord> {
        self.cost_cap.as_ref()
    }

    /// True when the spend cap stopped part of this scan, so the inspection is incomplete.
    pub fn is_cost_capped(&self) -> bool {
        self.cost_cap
            .as_ref()
            .is_some_and(crate::cost_cap::CostCapRecord::stopped_the_run)
    }

    /// The question this scan's AI findings answered, when it recorded one.
    pub fn ai_key(&self) -> Option<&crate::scan_cache::AiScanKey> {
        self.ai_key.as_ref()
    }

    /// The scan's per-stage cost telemetry, when it recorded any.
    pub fn stage_telemetry(&self) -> Option<&crate::stage_telemetry::StageTelemetry> {
        self.stage_telemetry.as_ref()
    }

    /// Which model each model stage of the scan ran on, when the scan recorded it. See
    /// [`crate::stage_models`].
    pub fn model_stages(&self) -> Option<&crate::stage_models::RecordedStageModels> {
        self.model_stages.as_ref()
    }

    /// What this scan was fed. Default (all zero, no model) when nothing recorded it — which
    /// the gate treats as unproven rather than clean, since a scan that did not say what it
    /// read cannot be shown to have read the right thing.
    pub fn input(&self) -> &ScanInputFacts {
        &self.input
    }

    /// Name a file a stage after the walk read from disk and refused for its TOML depth
    /// (`camerata_ai_detect::toml_guard`, #990): the runtime audit's version files and the
    /// dependency scope's Cargo files, which can sit where the walk never names a file (a
    /// lockfile, a vendored or build folder). Never silent, and never twice:
    ///
    /// - a file already named keeps its row, except one named as a file whose declared versions
    ///   are checked, which is then not true: its row moves to [`SkipReason::TooDeeplyNested`];
    /// - a new file is counted, and named while the reason is under
    ///   [`SKIPPED_FILES_LISTED_PER_REASON`] (after the rows of every repo, before the
    ///   unrecognized-type, compiled-build and binary rows, as `SkippedFileList::finish` orders
    ///   them), counted as one more not named after.
    ///
    /// A file past the list's bound under another reason is not visible here, so it could be
    /// counted twice; the bound is a thousand files per reason.
    pub fn record_too_deep_read(&mut self, repo: &str, path: &str, bytes: Option<u64>) {
        let input = &mut self.input;
        if let Some(row) = input
            .skipped_files
            .iter_mut()
            .find(|s| s.repo == repo && s.path == path)
        {
            if row.reason == SkipReason::NotInspectedVersionsOnly {
                input.skipped_totals.remove(row.reason);
                input.skipped_totals.add(SkipReason::TooDeeplyNested);
                row.reason = SkipReason::TooDeeplyNested;
            }
            return;
        }
        input.skipped_totals.add(SkipReason::TooDeeplyNested);
        let named = input
            .skipped_files
            .iter()
            .filter(|s| s.reason == SkipReason::TooDeeplyNested)
            .count();
        if named >= SKIPPED_FILES_LISTED_PER_REASON {
            input.skipped_beyond_cap_total += 1;
            return;
        }
        let at = input
            .skipped_files
            .iter()
            .position(|s| {
                matches!(
                    s.reason,
                    SkipReason::BinaryFile
                        | SkipReason::CompiledBuild
                        | SkipReason::UnrecognizedType
                )
            })
            .unwrap_or(input.skipped_files.len());
        input.skipped_files.insert(
            at,
            SkippedFile {
                repo: repo.to_string(),
                path: path.to_string(),
                reason: SkipReason::TooDeeplyNested,
                bytes,
            },
        );
    }

    /// Record the sealed row set's path hygiene. Called from
    /// [`crate::onboard::ScanReport::seal`], the one point the row set is final.
    pub fn record_path_hygiene(&mut self, hygiene: PathHygiene) {
        self.path_hygiene = hygiene;
    }

    /// Whether the sealed rows' paths are really paths. See [`PathHygiene`].
    pub fn path_hygiene(&self) -> &PathHygiene {
        &self.path_hygiene
    }

    /// M5: add one repo's evidence-check counts to the scan's total. Adds rather than
    /// overwrites, because a multi-repo scan checks each repo separately.
    pub fn record_evidence_check(&mut self, counts: EvidenceCheck) {
        self.evidence.add(counts);
    }

    /// M5: the scan's evidence-check counts. See [`EvidenceCheck`].
    pub fn evidence_check(&self) -> &EvidenceCheck {
        &self.evidence
    }

    /// M4: record the content check of the sealed rows. Overwrites: the check reads the whole
    /// final row set each time the report is sealed.
    pub fn record_content_check(&mut self, check: crate::junk_finding::ContentCheck) {
        self.content = check;
    }

    /// A10: add `rows`, rows the engine threw out and kept, to the tally of discards by reason.
    pub fn record_discarded(&mut self, rows: &[crate::onboard::Finding]) {
        for (reason, n) in crate::engine_discard::tally(rows) {
            *self.discarded.by_reason.entry(reason).or_insert(0) += n;
        }
    }

    /// A10: replace the discard tally with the count of `rows` (used when a rescan replaces some
    /// of the stored discarded rows, so the tally and the rows stay the same set).
    pub fn set_discarded(&mut self, rows: &[crate::onboard::Finding]) {
        self.discarded = DiscardTally {
            by_reason: crate::engine_discard::tally(rows),
        };
    }

    /// Record the escalation formula's outcome for the run, replacing an earlier one.
    pub fn record_escalation(&mut self, block: EscalationBlock) {
        let rows_in = |stage: &str| -> usize {
            self.stages
                .iter()
                .filter(|s| s.stage == stage)
                .map(|s| s.rows_in)
                .sum()
        };
        self.group_review = Some(GroupReviewCounts {
            stage1_sites: rows_in("ai-calibration"),
            sites: rows_in(crate::ai_audit::group_review::STAGE_SAMPLE_NAME),
            groups: block.rules_reviewed + block.rules_failed,
            rules_in_play: self.merged_rules().values().filter(|r| r.ran).count(),
            files: self.input.files_scanned,
        });
        self.escalation = Some(block);
    }

    /// Record the Fix merge, replacing an earlier one (the tree is built again after an edit).
    pub fn record_fix_merge(&mut self, block: crate::review_tree::FixMergeBlock) {
        self.fix_merge = Some(block);
    }

    /// Record the place merge, replacing an earlier one (the tree is built again after an edit).
    pub fn record_place_merge(&mut self, block: crate::review_tree::PlaceMergeBlock) {
        self.place_merge = Some(block);
    }

    /// Record the convention accounting, replacing an earlier one.
    pub fn record_conventions(&mut self, block: ConventionsBlock) {
        self.conventions = Some(block);
    }

    /// Settle a clone-based rule's entry for `repo` after its clone check was redone on a saved
    /// run (the recheck of an incomplete inspection): the rows the check emitted are added to the
    /// entry's count, and when every candidate now has a verdict (`fully`) the rule is recorded
    /// as having run, with the not-assessed disclosure taken off. Otherwise the entry keeps the
    /// partial disclosure and `skip_reason` says what is left. Returns false when the ledger holds
    /// no entry for the rule on that repo (nothing is changed then).
    pub fn settle_clone_rule(
        &mut self,
        repo: &str,
        rule_id: &str,
        fully: bool,
        skip_reason: Option<String>,
        new_rows: usize,
    ) -> bool {
        let Some(entry) = self.rules.get_mut(&(rule_id.to_string(), repo.to_string())) else {
            return false;
        };
        entry.findings_emitted += new_rows;
        if fully {
            entry.ran = true;
            entry.skip_reason = None;
            if entry.coverage_note.as_deref().is_some_and(is_advisory_note) {
                entry.coverage_note = None;
            }
        } else {
            if !entry.ran {
                entry.skip_reason = skip_reason;
            }
            entry.coverage_note = Some(ADVISORY_PARTIAL_NOTE.to_string());
        }
        self.advisory_partial_pending
            .remove(&(repo.to_string(), rule_id.to_string()));
        self.invalidate_merged();
        true
    }

    /// Add `new_rows` to the count of rows rule `rule_id` emitted in `repo`: the recheck's secret
    /// search puts rows on the report after the scan recorded its counts, so the rule's count
    /// follows the rows. A rule the scan never recorded for the repo gets an entry, so a row is
    /// never in the report without its rule's count (the entry says the rule ran and emitted it).
    pub fn add_rule_rows(&mut self, repo: &str, rule_id: &str, new_rows: usize) {
        if let Some(entry) = self.rules.get_mut(&(rule_id.to_string(), repo.to_string())) {
            entry.findings_emitted += new_rows;
            self.invalidate_merged();
        } else {
            self.record_rule(
                repo,
                rule_id,
                RuleTier::Deterministic,
                true,
                None,
                0,
                new_rows,
            );
        }
    }

    /// Record that the secret checks ran over build output, vendored code and lockfiles on a
    /// recheck: the per-class counts join the saved totals, and the run now says it was searched.
    pub fn record_secret_only_recheck(&mut self, totals: SecretOnlyTotals) {
        self.input.skipped_totals.secret_search_ran = true;
        self.input.skipped_totals.secret_only.add(totals);
    }

    /// The convention accounting of the run.
    pub fn conventions(&self) -> Option<&ConventionsBlock> {
        self.conventions.as_ref()
    }

    /// The place merge of the run, once the tree has been built.
    pub fn place_merge(&self) -> Option<&crate::review_tree::PlaceMergeBlock> {
        self.place_merge.as_ref()
    }

    /// The Fix merge of the run, once the tree has been built.
    pub fn fix_merge(&self) -> Option<&crate::review_tree::FixMergeBlock> {
        self.fix_merge.as_ref()
    }

    /// The sites and groups of the run, once the group reviewer has run.
    pub fn group_review_counts(&self) -> Option<&GroupReviewCounts> {
        self.group_review.as_ref()
    }

    /// The escalation formula's outcome, once the group reviewer has run.
    pub fn escalation(&self) -> Option<&EscalationBlock> {
        self.escalation.as_ref()
    }

    /// A10: the discard tally. See [`DiscardTally`].
    pub fn discarded(&self) -> &DiscardTally {
        &self.discarded
    }

    /// M4: the content check of the sealed rows. See [`crate::junk_finding::ContentCheck`].
    pub fn content_check(&self) -> &crate::junk_finding::ContentCheck {
        &self.content
    }

    /// Queue the honest "config-gated, reviewed semantically instead" disclosure for
    /// `rule_id`, consumed by [`Self::record_rule`] on every call (past or future) for the
    /// same id. Called from `onboard::audit_repos`'s deterministic-phase loop for a CI-tier
    /// rule that [`camerata_checks::arch_checker::any_registered_checker_answers`] confirms
    /// has a REAL registered checker, but whose checker produced no credited deterministic
    /// verdict for THIS repo (missing `.camerata/architecture.toml`) — see
    /// [`CONFIG_GATED_NOTE`]. Called BEFORE the rule's `ran` fact is known (the semantic-phase
    /// recording further down `audit_repos`'s loop settles that), which is why this queues the
    /// note rather than writing it directly onto an entry that may not exist yet.
    pub fn note_config_gated_rule(&mut self, repo: &str, rule_id: impl Into<String>) {
        self.config_gated_pending
            .insert((repo.to_string(), rule_id.into()));
    }

    /// Queue the [`INCOMPLETE_SCAN_NOTE`] disclosure for a rule the scan WITHHELD because it
    /// reasons from the absence of a reference and the scan stopped at its file limit. Same
    /// queue-then-settle shape as [`Self::note_config_gated_rule`].
    pub fn note_incomplete_scan_rule(&mut self, repo: &str, rule_id: impl Into<String>) {
        self.incomplete_scan_pending
            .insert((repo.to_string(), rule_id.into()));
    }

    /// Queue the [`ADVISORY_UNAVAILABLE_NOTE`] disclosure for a clone-based rule (Wave C) whose
    /// deterministic pass found candidate sites but whose reviewed judgment did not run this
    /// scan (no model, deterministic-only, compliance block). Same queue-then-settle shape as
    /// [`Self::note_incomplete_scan_rule`].
    pub fn note_advisory_unavailable_rule(&mut self, repo: &str, rule_id: impl Into<String>) {
        self.advisory_unavailable_pending
            .insert((repo.to_string(), rule_id.into()));
    }

    /// Queue the [`ADVISORY_PARTIAL_NOTE`] disclosure for a clone-based rule whose judgment ran
    /// but left candidate sites undecided (over the per-scan limit, `unsure`, no verdict, or a
    /// failed batch).
    pub fn note_advisory_partial_rule(&mut self, repo: &str, rule_id: impl Into<String>) {
        self.advisory_partial_pending
            .insert((repo.to_string(), rule_id.into()));
    }

    /// The coverage note queued for `rule_id`. Precedence: the incomplete-scan note, then the
    /// advisory-unavailable note, then the advisory-partial note, then config-gated.
    fn pending_coverage_note(&self, repo: &str, rule_id: &str) -> Option<String> {
        let key = (repo.to_string(), rule_id.to_string());
        if self.incomplete_scan_pending.contains(&key) {
            Some(INCOMPLETE_SCAN_NOTE.to_string())
        } else if self.advisory_unavailable_pending.contains(&key) {
            Some(ADVISORY_UNAVAILABLE_NOTE.to_string())
        } else if self.advisory_partial_pending.contains(&key) {
            Some(ADVISORY_PARTIAL_NOTE.to_string())
        } else {
            self.config_gated_pending
                .contains(&key)
                .then(|| CONFIG_GATED_NOTE.to_string())
        }
    }

    /// Pass-1 W2 (A5.4): queue the "judged not applicable" disclosure for `rule_id`, consumed
    /// by [`Self::record_rule`] on every call (past or future) for the same id — same
    /// queue-then-settle shape as [`Self::note_config_gated_rule`]. Called from `onboard::
    /// audit_repos`'s semantic-phase recording for every rule id a repo's `RuleRecommendation`
    /// marked `applicable == false`, BEFORE the rule's `ran` fact is known for this call.
    pub fn note_not_applicable_rule(&mut self, repo: &str, rule_id: impl Into<String>) {
        self.not_applicable_pending
            .insert((repo.to_string(), rule_id.into()));
    }

    /// Queue the "judged not a problem here" fact for `rule_id` on `repo` (see
    /// [`RuleLedgerEntry::judged_not_a_problem`]); consumed by [`Self::record_rule`] like
    /// [`Self::note_not_applicable_rule`].
    pub fn note_not_a_problem_rule(&mut self, repo: &str, rule_id: impl Into<String>) {
        self.not_a_problem_pending
            .insert((repo.to_string(), rule_id.into()));
    }

    /// Append the finder's "judged not a problem here" lines for the operator.
    pub fn record_not_a_problem_notes(&mut self, notes: Vec<String>) {
        self.not_a_problem_notes.extend(notes);
    }

    /// What the agent finder judged not a problem here, one line each. Operator only.
    pub fn not_a_problem_notes(&self) -> &[String] {
        &self.not_a_problem_notes
    }

    /// Record (or, for a rule already seen for this repo this scan, ACCUMULATE) one rule's
    /// outcome for `repo`. The entry is kept per (rule, repo): a rule that ran on one repo and
    /// was skipped on another is two entries, and the merged view ([`Self::rule`]) says so
    /// instead of reading "ran". Accumulation within one repo: `ran` is OR'd, `skip_reason` is
    /// kept from the first not-run observation and cleared the moment the rule actually ran
    /// there, and the usage counters sum. `repo` is the spec the scan names the repo by
    /// (`owner/repo`); pass `""` only for a source that has no name.
    ///
    /// If [`Self::note_config_gated_rule`] was ever called for this `(repo, rule_id)` (in this
    /// call or an earlier one), the resulting entry's `coverage_note` is set to
    /// [`CONFIG_GATED_NOTE`] and stays set regardless of `ran` — see
    /// [`RuleLedgerEntry::coverage_note`]'s doc comment for why this is deliberately independent
    /// of the `ran`/`skip_reason` accumulation rules. Likewise, if
    /// [`Self::note_not_applicable_rule`] was ever called for it, the entry's `not_applicable` is
    /// `true` and stays `true` for the rest of this scan. A determination that a rule's concern
    /// is absent from one repo is a finding about THAT repo only: the merged view still never
    /// reads such a rule as verified clean, but the other repos' entries are untouched.
    #[allow(clippy::too_many_arguments)] // one flat ledger fact: the repo and rule, then what happened
    pub fn record_rule(
        &mut self,
        repo: &str,
        rule_id: impl Into<String>,
        tier: RuleTier,
        ran: bool,
        skip_reason: Option<String>,
        files_evaluated: usize,
        findings_emitted: usize,
    ) -> &RuleLedgerEntry {
        let rule_id = rule_id.into();
        self.deterministic_deselected |=
            skip_reason.as_deref() == Some(DETERMINISTIC_DESELECTED_REASON);
        let coverage_note = self.pending_coverage_note(repo, &rule_id);
        let not_applicable = self
            .not_applicable_pending
            .contains(&(repo.to_string(), rule_id.clone()));
        let judged_not_a_problem = self
            .not_a_problem_pending
            .contains(&(repo.to_string(), rule_id.clone()));
        let key = (rule_id.clone(), repo.to_string());
        self.rules
            .entry(key.clone())
            .and_modify(|e| {
                // The entry keeps its first tier, so what the model did beside it is kept here.
                if ran && tier == RuleTier::Semantic && e.tier != RuleTier::Semantic {
                    e.model_took_part = Some(true);
                }
                e.ran = e.ran || ran;
                if e.ran {
                    e.skip_reason = None;
                } else if e.skip_reason.is_none() {
                    e.skip_reason.clone_from(&skip_reason);
                }
                e.files_evaluated += files_evaluated;
                e.findings_emitted += findings_emitted;
                if coverage_note.is_some() {
                    e.coverage_note.clone_from(&coverage_note);
                }
                e.not_applicable = e.not_applicable || not_applicable;
                e.judged_not_a_problem = e.judged_not_a_problem || judged_not_a_problem;
            })
            .or_insert(RuleLedgerEntry {
                rule_id,
                repo: repo.to_string(),
                tier,
                ran,
                skip_reason,
                files_evaluated,
                findings_emitted,
                coverage_note,
                not_applicable,
                judged_not_a_problem,
                partial_reason: None,
                app_server_open: None,
                unfinished_check: None,
                repos_not_run: Vec::new(),
                not_run_reason: None,
                scope_coverage: None,
                repo_level: false,
                pass_not_run: None,
                // Known from the first record on, so a missing answer is an older run's.
                model_took_part: (tier != RuleTier::Semantic).then_some(false),
                carried: None,
            });
        self.invalidate_merged();
        self.rules.get(&key).expect("just inserted")
    }

    /// Record whether a model took part in checking `rule_id` on `repo`
    /// ([`RuleLedgerEntry::model_took_part`]). A model that did is never taken back. A rule with no
    /// entry for the repo is left alone.
    pub fn note_model_took_part(&mut self, repo: &str, rule_id: &str, took_part: bool) {
        if let Some(entry) = self.rules.get_mut(&(rule_id.to_string(), repo.to_string())) {
            entry.model_took_part = entry.model_took_part.max(Some(took_part));
            self.invalidate_merged();
        }
    }

    /// Whether this run turned the deterministic checks off. False on a ledger saved before the
    /// flag was kept.
    pub fn deterministic_deselected(&self) -> bool {
        self.deterministic_deselected
    }

    /// Mark a rule that [`Self::record_rule`] already recorded for `repo` as having run on only
    /// PART of that repo's code (see [`RuleLedgerEntry::partial_reason`]). Reasons from different
    /// stages are listed together. A (rule, repo) the ledger has no entry for is ignored: there
    /// is nothing to qualify.
    pub fn note_partial_rule(&mut self, rule_id: &str, repo: &str, reason: impl Into<String>) {
        let Some(entry) = self.rules.get_mut(&(rule_id.to_string(), repo.to_string())) else {
            return;
        };
        let reason: String = reason.into();
        match entry.partial_reason.as_mut() {
            None => entry.partial_reason = Some(reason),
            // The same reason is never listed twice.
            Some(existing) if !existing.contains(&reason) => {
                existing.push_str("; ");
                existing.push_str(&reason);
            }
            Some(_) => {}
        }
        self.invalidate_merged();
    }

    /// Record what comparing the app with its server left open on `repo` (see
    /// [`RuleLedgerEntry::app_server_open`]); a later call replaces it. A (rule, repo) the ledger
    /// has no entry for is ignored: the rule was not part of the inspection.
    pub fn note_app_server_open(&mut self, rule_id: &str, repo: &str, why: String) {
        let key = (rule_id.to_string(), repo.to_string());
        if let Some(entry) = self.rules.get_mut(&key) {
            entry.app_server_open = Some(why);
            self.invalidate_merged();
        }
    }

    /// Record which check of `rule_id` did not finish on `repo`, and on which files (see
    /// [`RuleLedgerEntry::unfinished_check`]); a later call replaces it. An entry that names no
    /// repo speaks for each of them. A rule the ledger has no entry for is ignored: it was not
    /// part of the inspection, and the note of the check stands by itself.
    pub fn note_unfinished_check(&mut self, rule_id: &str, repo: &str, why: String) {
        let of = |repo: &str| (rule_id.to_string(), repo.to_string());
        let key = if self.rules.contains_key(&of(repo)) {
            of(repo)
        } else {
            of("")
        };
        if let Some(entry) = self.rules.get_mut(&key) {
            entry.unfinished_check = Some(why);
            self.invalidate_merged();
        }
    }

    /// H10: record that `rule_id` was checked against `checked` of the `of` files `repo` handed
    /// the audit, because its scope (the language its id names, or the `applies_to` it declares)
    /// holds the rest back. Call it for every repo the rule ran in, even when `checked == of`:
    /// the merged view sums the counts, so the total is over all repos and a repo where the rule
    /// saw every file counts toward it. This is a disclosure, not a gap: a Rust rule has no
    /// business in a `.ts` file, so the rule is still complete for what it covers and the
    /// integrity gate does not fail it (that is what [`RuleLedgerEntry::partial_reason`] is for).
    /// Kept apart from [`RuleLedgerEntry::coverage_note`], which another stage may already have
    /// set. The first `kind` is kept.
    pub fn note_scope_subset(
        &mut self,
        rule_id: &str,
        repo: &str,
        checked: usize,
        of: usize,
        kind: &str,
        changed_files_only: bool,
    ) {
        let Some(entry) = self.rules.get_mut(&(rule_id.to_string(), repo.to_string())) else {
            return;
        };
        let scope = entry.scope_coverage.get_or_insert_with(|| ScopeCoverage {
            checked: 0,
            of: 0,
            kind: kind.to_string(),
            changed_files_only: false,
        });
        scope.checked += checked;
        scope.of += of;
        scope.changed_files_only |= changed_files_only;
        self.invalidate_merged();
    }

    /// The rules whose scope held files back, as `(rule id, coverage)`, sorted by rule id: the
    /// ones with `checked < of` once every repo is summed.
    pub fn scope_limited_rules(&self) -> Vec<(&str, &ScopeCoverage)> {
        self.merged_rules()
            .values()
            .filter_map(|r| {
                r.scope_coverage
                    .as_ref()
                    .filter(|s| s.checked < s.of)
                    .map(|s| (r.rule_id.as_str(), s))
            })
            .collect()
    }

    /// W13 — record a rule whose CORPUS FILE could not be parsed, so the rule never entered
    /// this scan's universe at all.
    ///
    /// # The defect this closes
    ///
    /// `camerata_rules::load_corpus_lenient` returns `(RuleSet, Vec<(PathBuf, RulesError)>)` and
    /// every production call site bound the second element to `_errs`. A rule file with a
    /// typo'd enum value therefore failed to parse, vanished from every scan, and NOTHING
    /// reported it: not this ledger, not the coverage sheet, not `camerata integrity-gate`, not
    /// a log line. That is a second route to the H1 outcome the mechanical build gate exists to
    /// prevent ("a rule that could never run for ANY stack is a DEFECT"), and it is strictly
    /// worse than the first, because a rule that never LOADED is not even a skip — it is absent
    /// from the ledger's universe, so the gate could not see it even in principle.
    ///
    /// This method is the fix's entry point into the ledger: it makes the absent rule PRESENT
    /// as `ran = false` with [`CORPUS_LOAD_FAILED_REASON`], using the ledger's own existing
    /// vocabulary rather than a parallel channel. Everything downstream then works unchanged:
    /// [`Self::excluded_rules`] lists it (so both the report JSON and the workbook disclose it),
    /// [`Self::healthy_rule_ids`] excludes it (it can never read as verified-clean), and
    /// [`crate::integrity_gate::SkipClass::classify`] maps the reason to its own
    /// `corpus_load_failed` class, which fails the gate.
    ///
    /// `rule_id` is derived from the file STEM by the caller
    /// (`camerata_server::rule_id_from_corpus_path`) — the id inside the file is unreadable by
    /// definition, and in this corpus the stem IS the lowercased rule id for every file.
    ///
    /// # Why this is NOT just a [`Self::record_rule`] call
    ///
    /// It was, in the first cut, and the e2e harness caught it immediately. `record_rule`
    /// ACCUMULATES: it keeps the `skip_reason` from the FIRST not-run observation. By the time
    /// this runs, `audit_repos` has usually already recorded every SELECTED rule — and a
    /// selection can still name a rule whose file has since broken (selections are persisted
    /// per project; the corpus moves underneath them). So the ledger already held
    /// `skip_reason: "AI/semantic review not requested this run"`, and `record_rule` dropped
    /// the real reason on the floor. That is worse than the defect being fixed: the ledger
    /// AFFIRMATIVELY CLAIMED a justified scope choice for a rule that did not exist, which
    /// classifies as [`crate::integrity_gate::SkipClass::ScopedOut`] and PASSES the gate.
    ///
    /// Three cases, each handled by what is actually true rather than by one blanket rule:
    ///
    /// 1. **No prior entry** (the dominant production shape — the selection is derived FROM the
    ///    corpus, so a rule missing from the corpus is normally never selected). Insert at
    ///    [`RuleTier::Unloaded`] with [`CORPUS_LOAD_FAILED_REASON`].
    /// 2. **A prior entry that did NOT run.** The corpus-load reason WINS: any other recorded
    ///    reason is incidental (derived from a selection list, not from the corpus) while "its
    ///    file would not parse" is the dominant, root cause. `tier` and the counters are
    ///    PRESERVED, deliberately — retiering would silently move the rule out of whichever
    ///    engine's bucket the gate's `dark_tier` / `tier_absent` arithmetic counted it in.
    /// 3. **A prior entry that DID run.** Reachable: the always-on content floor
    ///    (`onboard::AUDIT_RULES`) keys on hardcoded rule IDS, not on corpus content, so its
    ///    detector can genuinely evaluate a rule whose `.toml` is broken. `ran`, the counters
    ///    and `skip_reason` are left EXACTLY as they stand — walking `ran` back to `false`
    ///    would be a false claim, and zeroing `findings_emitted` would erase real findings from
    ///    the ledger's own accounting.
    ///
    /// In all three cases [`RuleLedgerEntry::coverage_note`] is set to
    /// [`CORPUS_LOAD_FAILED_NOTE`]. That field exists for precisely this shape — an "honest,
    /// ADDITIVE disclosure that survives regardless of `ran`/`skip_reason`" — and it gives the
    /// integrity gate ONE uniform trigger that works in case 3, where there is no skip reason
    /// to classify. A rule that ran without its authored text still produced a degraded report
    /// (no authored remediation, no severity bounds, no options), so it must still fail the
    /// gate.
    pub fn record_corpus_load_failure(&mut self, rule_id: impl Into<String>) -> &RuleLedgerEntry {
        let rule_id = rule_id.into();
        // A rule file belongs to the project, not to a repo, so every repo's entry for the rule
        // gets the same treatment; a rule no repo recorded gets one entry of its own.
        let mut found = false;
        for entry in self.rules.values_mut().filter(|e| e.rule_id == rule_id) {
            found = true;
            if !entry.ran {
                entry.skip_reason = Some(CORPUS_LOAD_FAILED_REASON.to_string());
            }
            entry.coverage_note = Some(CORPUS_LOAD_FAILED_NOTE.to_string());
        }
        if !found {
            self.rules.insert(
                (rule_id.clone(), String::new()),
                RuleLedgerEntry {
                    rule_id: rule_id.clone(),
                    repo: String::new(),
                    tier: RuleTier::Unloaded,
                    ran: false,
                    skip_reason: Some(CORPUS_LOAD_FAILED_REASON.to_string()),
                    files_evaluated: 0,
                    findings_emitted: 0,
                    coverage_note: Some(CORPUS_LOAD_FAILED_NOTE.to_string()),
                    not_applicable: false,
                    judged_not_a_problem: false,
                    partial_reason: None,
                    app_server_open: None,
                    unfinished_check: None,
                    repos_not_run: Vec::new(),
                    not_run_reason: None,
                    scope_coverage: None,
                    repo_level: false,
                    pass_not_run: None,
                    model_took_part: None,
                    carried: None,
                },
            );
        }
        self.invalidate_merged();
        self.rule(&rule_id).expect("just recorded")
    }

    /// Record one stage's row accounting, computing `unaccounted` as the remainder NOT
    /// explained by `accounting`, in WHICHEVER direction `rows_in`/`rows_out` actually moved:
    /// `rows_in > rows_out` (a stage that shrank the row set) reconciles against
    /// `accounting.accounted()` exactly as before; `rows_out > rows_in` (a stage that GREW the
    /// row set — W1 Pass-1 seal fix) reconciles against `accounting.added_total()` instead. A
    /// stage can never owe both directions at once (one of `rows_in.saturating_sub(rows_out)` /
    /// `rows_out.saturating_sub(rows_in)` is always zero), so `unaccounted` is simply whichever
    /// side's shortfall is nonzero. Multiple entries for the SAME stage name are allowed (e.g.
    /// one per repo in a multi-repo scan) — each is reconciled independently. Returns the
    /// freshly-pushed entry so the caller can immediately check `is_integral()` / build a
    /// runtime disclosure (see [`stage_disclosure`]).
    pub fn record_stage(
        &mut self,
        stage: impl Into<String>,
        rows_in: usize,
        rows_out: usize,
        accounting: StageAccounting,
    ) -> &StageLedgerEntry {
        self.record_stage_for_repo("", stage, rows_in, rows_out, accounting)
    }

    /// [`Self::record_stage`] for a stage that ran over one repo's rows: the entry names the repo
    /// so a stage that does not add up is disclosed against that repo, not the whole project.
    pub fn record_stage_for_repo(
        &mut self,
        repo: &str,
        stage: impl Into<String>,
        rows_in: usize,
        rows_out: usize,
        accounting: StageAccounting,
    ) -> &StageLedgerEntry {
        let lost = rows_in.saturating_sub(rows_out);
        let gained = rows_out.saturating_sub(rows_in);
        let accounted = accounting.accounted();
        let added_total = accounting.added_total();
        let unaccounted_loss = lost.saturating_sub(accounted);
        let unaccounted_gain = gained.saturating_sub(added_total);
        let unaccounted = unaccounted_loss + unaccounted_gain;
        self.stages.push(StageLedgerEntry {
            stage: stage.into(),
            repo: repo.to_string(),
            rows_in,
            rows_out,
            merged_into: accounting.merged_into,
            routed_held: accounting.routed_held,
            routed_informational: accounting.routed_informational,
            deduped: accounting.deduped,
            other: accounting.other,
            added: accounting.added,
            unaccounted,
            model: None,
        });
        self.stages.last().expect("just pushed")
    }

    /// Every per-repo entry, ordered by rule id and then repo. A rule scanned over three repos
    /// appears three times. Readers that want one entry per rule use [`Self::rules_merged`].
    pub fn rules(&self) -> impl Iterator<Item = &RuleLedgerEntry> {
        self.rules.values()
    }

    /// #937: write every Not reviewed row that says its findings came from another check again
    /// from the final rows. `findings_under` gives, for a rule id and a repo (empty for a row of
    /// no single repo, which covers every repo), how many findings sit under the rule in the rows
    /// an export reads. Each such entry's `skip_reason` is written again by
    /// [`camerata_api_types::not_checked::not_reviewed_row_for_final_rows`] with that count, and
    /// the count is kept for the merged rows. Every other entry is left as it is. Returns how many
    /// entries carry the text.
    pub(crate) fn restate_not_reviewed_rows(
        &mut self,
        findings_under: impl Fn(&str, &str) -> usize,
    ) -> usize {
        use camerata_api_types::not_checked as nc;
        self.invalidate_merged();
        self.final_findings_under_rule.clear();
        for (key, entry) in &mut self.rules {
            let written = entry
                .skip_reason
                .as_deref()
                .and_then(nc::pass_of_not_reviewed_row)
                .map(str::to_string);
            let findings = match (&written, &entry.pass_not_run) {
                (Some(_), _) => findings_under(&entry.rule_id, &entry.repo),
                // #999, the mirror case: a rule that did not run with no finding at the preview
                // pass keeps its not run reason until a finding is filed under it (a rule fit
                // row), then reads the #911 text as a rule with findings at the preview pass does.
                (None, Some(_)) if !entry.ran => {
                    let findings = findings_under(&entry.rule_id, &entry.repo);
                    if findings == 0 {
                        continue;
                    }
                    findings
                }
                _ => continue,
            };
            let why = entry.pass_not_run.as_ref().map(|p| p.why);
            let pass = match written {
                Some(pass) => pass,
                None => entry
                    .pass_not_run
                    .as_ref()
                    .map(|p| p.pass.clone())
                    .unwrap_or_default(),
            };
            entry.skip_reason = Some(nc::not_reviewed_row_for_final_rows_because(
                &pass, findings, why,
            ));
            self.final_findings_under_rule.insert(key.clone(), findings);
        }
        self.final_findings_under_rule.len()
    }

    /// One entry per rule id, merged over its repos, ordered by rule id: the project-wide shape
    /// the ledger had before entries were kept per repo. See [`merge_rule_entries`] for how the
    /// per-repo facts combine; the short version is that the merged entry says `ran` when any
    /// repo ran the rule but names the repos that did not, and is never verified clean while
    /// one of them is outstanding.
    pub fn rules_merged(&self) -> impl Iterator<Item = &RuleLedgerEntry> {
        self.merged_rules().values()
    }

    /// The distinct repos the ledger holds entries for, sorted. An entry with no repo is not
    /// listed.
    pub fn repos(&self) -> Vec<&str> {
        let set: BTreeSet<&str> = self
            .rules
            .values()
            .map(|e| e.repo.as_str())
            .filter(|r| !r.is_empty())
            .collect();
        set.into_iter().collect()
    }

    /// Run `redact` over the free text of every rule entry (`skip_reason`, `coverage_note`, `partial_reason`) so no
    /// secret value is persisted in the ledger; `redact` returns how many values it replaced.
    pub(crate) fn redact_text(&mut self, redact: &mut dyn FnMut(&mut String) -> usize) -> usize {
        let mut count = 0;
        self.invalidate_merged();
        for entry in self.rules.values_mut() {
            if let Some(reason) = entry.skip_reason.as_mut() {
                count += redact(reason);
            }
            if let Some(note) = entry.coverage_note.as_mut() {
                count += redact(note);
            }
            // The partial reason carries the raw error text of a failed AI review, which can
            // name a secret or a path on the machine that ran the scan. Both go before it ships.
            if let Some(why) = entry.partial_reason.as_mut() {
                count += redact(why);
                *why = crate::dep_audit::scrub_local_paths(why, std::path::Path::new(""));
            }
            // A failed AI review leaves the raw error text as the skip reason, and the merged
            // view quotes it, so it gets the same treatment as the partial reason.
            if let Some(why) = entry.skip_reason.as_mut() {
                *why = crate::dep_audit::scrub_local_paths(why, std::path::Path::new(""));
            }
        }
        count
    }

    /// Forcibly OVERWRITE a rule's `ran`/`skip_reason`/`findings_emitted` facts — unlike
    /// [`record_rule`](Self::record_rule) (which OR-accumulates `ran` across repos within a
    /// scan, appropriate for a multi-repo run), this REPLACES whatever was recorded.
    ///
    /// # Why this exists (W3)
    ///
    /// The scan-time external-tool pass (`crate::merge_scan_preview` / `scan_tools::run_scan_tools`)
    /// runs in a SEPARATE, later stage than the one that first populates the ledger
    /// (`onboard::audit_repos`'s CI-tier rule loop, which optimistically records a
    /// semgrep-mapped rule as `ran = true, findings_emitted = 0` on the strength of "a semgrep
    /// rule EXISTS for this corpus rule," before the tool has actually run for this scan).
    /// That optimism is sometimes wrong — the tool can be absent, fail to provision, or error
    /// out entirely — and by the time the real pass's result is known, `record_rule`'s
    /// OR-accumulate semantics can no longer walk `ran` back to `false` (by design: it must
    /// never let a later "it didn't run here" silently erase an earlier real "it ran there").
    /// This method is the narrow, explicit escape hatch for that one correction: the caller
    /// (`crate::reconcile_external_tool_ledger`) uses it ONLY after the external-tool pass has
    /// actually completed, to replace a speculative pre-pass entry with the real outcome —
    /// never to downgrade a rule that genuinely ran somewhere.
    ///
    /// Preserves the existing entry's `tier`/`files_evaluated`/`coverage_note` when one is
    /// already present (there usually is, from the pre-pass optimistic record); defaults to
    /// [`RuleTier::ExternalTool`] / `0` / `None` for a rule_id the ledger hasn't seen at all
    /// yet. Also applies [`Self::note_config_gated_rule`]'s queued note, same as
    /// [`record_rule`](Self::record_rule), for consistency even though no external-tool rule
    /// is config-gated today.
    pub fn correct_rule_after_external_pass(
        &mut self,
        repo: &str,
        rule_id: impl Into<String>,
        ran: bool,
        skip_reason: Option<String>,
        findings_emitted: usize,
    ) -> &RuleLedgerEntry {
        let rule_id = rule_id.into();
        let key = (rule_id.clone(), repo.to_string());
        let (tier, files_evaluated, existing_note, existing_not_applicable) = self
            .rules
            .get(&key)
            .map(|e| {
                (
                    e.tier,
                    e.files_evaluated,
                    e.coverage_note.clone(),
                    e.not_applicable,
                )
            })
            .unwrap_or((RuleTier::ExternalTool, 0, None, false));
        let coverage_note = existing_note.or_else(|| self.pending_coverage_note(repo, &rule_id));
        let not_applicable = existing_not_applicable
            || self
                .not_applicable_pending
                .contains(&(repo.to_string(), rule_id.clone()));
        let model_took_part = match self.rules.get(&key) {
            // The model read the code for the rule before the tool's result came in.
            Some(e) if e.ran && e.tier == RuleTier::Semantic => Some(true),
            Some(e) => e.model_took_part,
            None => Some(false),
        };
        // A tool that ran says nothing of the model's part, which the earlier judgment is.
        let carried = self.rules.get(&key).and_then(|e| e.carried.clone());
        let judged_not_a_problem = self.rules.get(&key).is_some_and(|e| e.judged_not_a_problem)
            || self
                .not_a_problem_pending
                .contains(&(repo.to_string(), rule_id.clone()));
        self.rules.insert(
            key.clone(),
            RuleLedgerEntry {
                rule_id,
                repo: repo.to_string(),
                tier,
                ran,
                skip_reason,
                files_evaluated,
                findings_emitted,
                coverage_note,
                not_applicable,
                judged_not_a_problem,
                partial_reason: None,
                app_server_open: None,
                unfinished_check: None,
                repos_not_run: Vec::new(),
                not_run_reason: None,
                scope_coverage: None,
                repo_level: false,
                pass_not_run: None,
                model_took_part,
                carried,
            },
        );
        self.invalidate_merged();
        self.rules.get(&key).expect("just inserted")
    }

    /// Save the pass of a rule that did not run on `repo` and why (#999, [`PassNotRun`]). Called
    /// by the preview pass's reconciliation after it corrects the row; a rule with no row for the
    /// repo is left alone.
    pub(crate) fn note_pass_not_run(&mut self, repo: &str, rule_id: &str, not_run: PassNotRun) {
        if let Some(entry) = self.rules.get_mut(&(rule_id.to_string(), repo.to_string())) {
            entry.pass_not_run = Some(not_run);
            self.invalidate_merged();
        }
    }

    /// The saved pass and reason (#999) of `rule_id` on `repo`, or, when `repo` names no single
    /// entry (a disclosure that names several repos), the one every repo the rule did not run on
    /// saved alike, `None` when they differ.
    pub(crate) fn pass_not_run(&self, rule_id: &str, repo: &str) -> Option<&PassNotRun> {
        self.rules
            .get(&(rule_id.to_string(), repo.to_string()))
            .and_then(|e| e.pass_not_run.as_ref())
            .or_else(|| {
                // Joined over several repositories: only a reason true of every repository the
                // rule did not run on (PR 1029 round 1).
                shared_pass_not_run(
                    self.rules
                        .values()
                        .filter(|e| e.rule_id == rule_id && !e.ran),
                )
            })
    }

    /// The rule as one entry merged over its repos (see [`Self::rules_merged`]), or `None` when
    /// no repo recorded it.
    ///
    /// An id from before a merge of rules finds the entry of the rule that covers it now, unless
    /// this record is from before the merge as well.
    pub fn rule(&self, rule_id: &str) -> Option<&RuleLedgerEntry> {
        let rules = self.merged_rules();
        rules
            .get(rule_id)
            .or_else(|| rules.get(camerata_rules::merged_ids::current_id(rule_id)))
    }

    /// The state of the (rule, repo) cell. A repo with no entry for the rule is
    /// [`CellState::NotApplicable`] only when the rule does not apply to it
    /// (`rule_applies_to_repo` is false: it is bound to other repos), and
    /// [`CellState::NotReviewed`] when it does apply and nothing was recorded, since a missing
    /// record never counts as clean. See [`RuleLedgerEntry::cell_state`].
    pub fn cell_state(&self, rule_id: &str, repo: &str, rule_applies_to_repo: bool) -> CellState {
        match self.rule_for_repo(rule_id, repo) {
            Some(entry) => entry.cell_state(),
            None if rule_applies_to_repo => CellState::NotReviewed {
                reason: "nothing was recorded for this repo".to_string(),
            },
            None => CellState::NotApplicable {
                reason: "the rule does not apply to this repo".to_string(),
            },
        }
    }

    /// Mark the (repo, rule) entry as repo-level: its scope is the repo as a whole, so it may be
    /// clean having evaluated no file. The scope comes from the rule (a checker with no file
    /// globs), never from a fixture.
    pub fn mark_repo_level_rule(&mut self, repo: &str, rule_id: &str) {
        if let Some(entry) = self.rules.get_mut(&(rule_id.to_string(), repo.to_string())) {
            entry.repo_level = true;
        }
    }

    /// Record which repos a selected rule is bound to (`repos` empty: a project-level rule that
    /// applies to every repo). Called once per selected rule when a scan starts.
    pub fn note_rule_scope(&mut self, rule_id: &str, repos: &[String]) {
        self.rule_scopes
            .insert(rule_id.to_ascii_uppercase(), repos.to_vec());
    }

    /// Whether the rule is bound to `repo`. True for a project-level rule and for a rule whose
    /// scope was never recorded (see [`Self::note_rule_scope`]).
    pub fn rule_applies_to_repo(&self, rule_id: &str, repo: &str) -> bool {
        match self.rule_scopes.get(&rule_id.to_ascii_uppercase()) {
            Some(repos) if !repos.is_empty() => repos.iter().any(|r| r == repo),
            _ => true,
        }
    }

    /// The rule's entry for one repo. Use `""` for an entry that names no repo.
    pub fn rule_for_repo(&self, rule_id: &str, repo: &str) -> Option<&RuleLedgerEntry> {
        self.rules.get(&(rule_id.to_string(), repo.to_string()))
    }

    pub fn stages(&self) -> &[StageLedgerEntry] {
        &self.stages
    }

    /// The model stage 1 calibration ran on, resolved: the model an `ai-calibration` stage
    /// recorded, which it records only when it asked a model. `None` when calibration made no
    /// model call (no finding to rate, the spend limit stopped it, or the agent finder rated its
    /// own problems), so the provenance never names a model that did not run (#568).
    pub fn calibration_model_that_ran(&self) -> Option<&str> {
        self.stages
            .iter()
            .filter(|s| s.stage == "ai-calibration")
            .find_map(|s| s.model.as_deref())
    }

    /// Rows the scan dropped as repeats of another row at the same location, summed over every
    /// stage that recorded a `deduped` count. These rows never reach review, so nothing
    /// downstream (the triage log included) can count them.
    pub fn deduped_total(&self) -> usize {
        self.stages.iter().map(|s| s.deduped).sum()
    }

    /// Rule ids that genuinely ran and emitted zero findings — the ONLY honest definition of
    /// "verified clean" / "What's healthy". Sorted for stable output.
    pub fn healthy_rule_ids(&self) -> Vec<String> {
        self.merged_rules()
            .values()
            .filter(|r| r.verified_clean())
            .map(|r| r.rule_id.clone())
            .collect()
    }

    /// Pass-1 W2 (A5.4): rule ids judged NOT APPLICABLE to this codebase (positive evidence
    /// the concern is absent, never the default) — its OWN outcome bucket, distinct from
    /// [`Self::healthy_rule_ids`] (which a `not_applicable` rule is EXCLUDED from — see
    /// [`RuleLedgerEntry::verified_clean`]). Sorted for stable output.
    pub fn not_applicable_rule_ids(&self) -> Vec<String> {
        self.merged_rules()
            .values()
            .filter(|r| r.not_applicable)
            .map(|r| r.rule_id.clone())
            .collect()
    }

    /// Rule ids that did NOT run this scan, or ran on only part of the code, each with its
    /// reason — the "excluded from this audit" section. Sorted by rule id for stable output.
    pub fn excluded_rules(&self) -> Vec<(&str, &str)> {
        self.merged_rules()
            .values()
            .filter(|r| {
                !r.ran
                    || r.partial_reason.is_some()
                    || r.unfinished_check.is_some()
                    || r.not_recorded_before()
            })
            .map(|r| {
                (
                    r.rule_id.as_str(),
                    // A rule that ran on part of the code is listed with WHY it is incomplete.
                    r.partial_reason
                        .as_deref()
                        .or(r.skip_reason.as_deref())
                        .or(r.unfinished_check.as_deref())
                        .or(r.not_recorded_before().then_some(carried::NOT_RECORDED))
                        .unwrap_or(NOT_RUN_PLACEHOLDER),
                )
            })
            .collect()
    }

    /// Every rule id that emitted at least one finding this scan — a category/scorecard
    /// badge may never read "Clean" for a rule in this set, regardless of whether that
    /// finding survived as its own row or was folded into another row's `also_matches` by a
    /// later merge stage (findings are counted here at DETECTION time, before any merge).
    pub fn fired_rule_ids(&self) -> HashSet<String> {
        self.merged_rules()
            .values()
            .filter(|r| r.findings_emitted > 0)
            .map(|r| r.rule_id.clone())
            .collect()
    }

    /// Sum of every stage's `unaccounted` count — zero on a fully-reconciled scan.
    pub fn total_unaccounted(&self) -> usize {
        self.stages.iter().map(|s| s.unaccounted).sum()
    }
}

/// Convenience for the common "this stage only ever adds rows, all under ONE label" shape —
/// e.g. the scan-time external-tool preview merge (`crate::merge_scan_preview`) and the
/// dependency audit, both of which strictly APPEND findings and never remove any. Equivalent to
/// building a [`StageAccounting`] with a single `push_added(label, rows_out - rows_in)` and
/// calling [`ScanLedger::record_stage`] directly. Deliberately a NO-OP (records nothing) when
/// `rows_out <= rows_in` — the common case when a pass finds nothing new this run — so a scan
/// with no additions doesn't accumulate a zero-sized stage entry for every repo it touches.
pub fn record_addition_stage(
    ledger: &mut ScanLedger,
    stage: impl Into<String>,
    rows_in: usize,
    rows_out: usize,
    label: &str,
) {
    if rows_out <= rows_in {
        return;
    }
    let mut acc = StageAccounting::default();
    acc.push_added(label, rows_out - rows_in);
    ledger.record_stage(stage, rows_in, rows_out, acc);
}

/// The start of every pipeline integrity disclosure's pass name: the failed passes the final
/// checks make, which a recheck of a saved run replaces with the current build's result of the
/// same checks.
pub const INTEGRITY_PASS_PREFIX: &str = "pipeline integrity (";

/// The pass name of a pipeline integrity disclosure about `what` (a stage name, or `convention
/// accounting`).
pub fn integrity_pass_name(what: &str) -> String {
    format!("{INTEGRITY_PASS_PREFIX}{what})")
}

/// The disclosure for finder rows the convention accounting lost (`lost`: rule id, path, line of
/// each), or `None` when none was. One producer for the scan and for the recheck of a saved run, so
/// the two can never word the same failure differently.
pub fn convention_accounting_failure(
    repo_label: &str,
    lost: &[(String, String, usize)],
) -> Option<crate::ai_audit::FailedPass> {
    let first = lost.first()?;
    Some(crate::ai_audit::FailedPass {
        repo: repo_label.to_string(),
        pass: integrity_pass_name("convention accounting"),
        reason: format!(
            "{} finder row(s) counted for rules with options are in neither the final rows nor \
             the rows set aside (first: {} at {}:{})",
            lost.len(),
            first.0,
            first.1,
            first.2,
        ),
        files_not_reviewed: 0,
        class: crate::ai_audit::FailureClass::Content,
        files: Vec::new(),
        attempts: Vec::new(),
        scope_note: false,
    })
}

/// A runtime disclosure for one stage's integrity gap, or `None` when the stage reconciled
/// cleanly. Rides the EXISTING `FailedPass` mechanism (`crate::ai_audit::FailedPass`) into
/// the report's methodology/executive-summary disclosure list — never a refused export, never
/// a dropped row, just an honest statement that something didn't add up.
pub fn stage_disclosure(
    repo_label: &str,
    stage: &StageLedgerEntry,
) -> Option<crate::ai_audit::FailedPass> {
    if stage.unaccounted == 0 {
        return None;
    }
    Some(crate::ai_audit::FailedPass {
        repo: repo_label.to_string(),
        pass: integrity_pass_name(&stage.stage),
        reason: format!(
            "{} of {} row(s) entering this stage have no recorded disposition (rows_out={}, \
             merged={}, held={}, informational={}, deduped={})",
            stage.unaccounted,
            stage.rows_in,
            stage.rows_out,
            stage.merged_into.len(),
            stage.routed_held,
            stage.routed_informational,
            stage.deduped,
        ),
        files_not_reviewed: 0,
        class: crate::ai_audit::FailureClass::Content,
        files: Vec::new(),
        attempts: Vec::new(),
        scope_note: false,
    })
}

/// The exact substring [`rule_disclosure`] keys on to recognize the W1-item-4 "declared
/// mechanical/architectural enforcement but nothing ever evaluates it" defect shape.
///
/// W3 hardening: this used to be a bare string literal duplicated at the call site
/// (`onboard::audit_repos`'s skip-reason constructor) and the check site (`rule_disclosure`
/// below) — a future wording edit to either copy would silently decouple the two and the
/// disclosure would stop firing with no test failure pointing at why. Every producer of a
/// "no detector" skip reason MUST embed this constant verbatim (not retype the phrase), and
/// `rule_disclosure` checks against the SAME constant, so the two can never drift apart.
pub const NO_WIRED_DETECTOR_REASON: &str = "no wired detector";

/// W13 — the exact `skip_reason` recorded for a rule whose CORPUS FILE could not be parsed,
/// and the substring [`crate::integrity_gate::SkipClass::classify`] keys on to recognise that
/// shape. Same producer/checker-share-one-constant discipline as
/// [`NO_WIRED_DETECTOR_REASON`]: every producer must embed this constant verbatim rather than
/// retype the phrase, so a wording edit cannot silently decouple the recording site from the
/// gate that fails on it.
///
/// # Why the wording is this bare
///
/// This string is CLIENT-FACING. A `skip_reason` flows straight into the report JSON's
/// `rules_not_run` section and the workbook's "Rules not run this scan" sheet, so it may never
/// carry the thing an operator actually needs — the file path and the parser's own message.
/// Those live in the `tracing::error!` line and the internal [`crate::onboard::CoverageNote`]
/// that `camerata_server::record_corpus_load_failures` writes alongside this entry; neither
/// reaches a client artifact (only `osv-scanner` notes are exported, see
/// `report_export::build_report_json`'s `dep_coverage_notes`). This is the W6 precedent held
/// the right way round: the detail is KEPT, just not in the deliverable.
pub const CORPUS_LOAD_FAILED_REASON: &str = "rule file could not be loaded";

/// W13 — the ADDITIVE [`RuleLedgerEntry::coverage_note`] text set on every rule whose corpus
/// file would not parse, and the marker [`crate::integrity_gate`] keys on to fail the gate.
///
/// Why a second constant rather than only [`CORPUS_LOAD_FAILED_REASON`]: `skip_reason` only
/// ever means "why this rule did NOT run", and the content floor
/// (`crate::onboard::AUDIT_RULES`) keys on hardcoded rule IDS rather than corpus content, so a
/// rule with a broken `.toml` can still genuinely RUN. In that case there is no skip reason to
/// classify, and `coverage_note` is the field designed to survive regardless of `ran` — so the
/// gate reads THIS, giving it one uniform trigger across all three cases
/// [`ScanLedger::record_corpus_load_failure`] documents.
///
/// Unlike `CORPUS_LOAD_FAILED_REASON` this is OPERATOR-facing (a `coverage_note` reaches the
/// persisted ledger and the UI, never a client artifact — only `skip_reason` is exported), so
/// it may explain the consequence. It still carries no PATH: the ledger is diffed across
/// machines, and the path belongs in the `tracing::error!` line and the per-file
/// `crate::onboard::CoverageNote`.
pub const CORPUS_LOAD_FAILED_NOTE: &str =
    "rule file could not be loaded: this rule's corpus file failed to parse, so none of its \
     authored text was available this scan (no directive, no remediation, no severity bounds, \
     no options). Any evaluation recorded for it came from a hardcoded detector, never from \
     the rule as authored.";

/// The honest [`RuleLedgerEntry::coverage_note`] text for a CI-tier rule whose registered
/// architectural checker is CONFIG-GATED and could not produce a deterministic verdict for
/// this repo because `.camerata/architecture.toml` is absent —
/// `ARCH-STRICT-LAYERING-1`, `ARCH-NO-CROSS-BOUNDARY-IMPORTS-1` today. This
/// is NOT the `NO_WIRED_DETECTOR_REASON` shape — a real checker exists and is registered
/// (`camerata_checks::arch_checker::any_registered_checker_answers` confirms it); it just
/// didn't run for THIS repo. Set via [`ScanLedger::note_config_gated_rule`] /
/// [`ScanLedger::record_rule`]; never a `skip_reason` (which only ever describes why a rule
/// did NOT run — this rule, as of the W4 fix, still reaches and is genuinely evaluated by the
/// semantic/AI pass).
pub const CONFIG_GATED_NOTE: &str =
    "config-gated: no architecture config present (.camerata/architecture.toml); the \
     registered architectural checker produced no deterministic verdict for this repo — \
     reviewed semantically instead of mechanically";

/// The honest [`RuleLedgerEntry::coverage_note`] text for a rule whose deterministic check was
/// WITHHELD because the scan stopped at its file limit: a check that reports a file as unused
/// cannot be trusted when an importer may be among the files that were dropped. Not a
/// configuration problem, so it must not read as [`CONFIG_GATED_NOTE`].
pub const INCOMPLETE_SCAN_NOTE: &str =
    "withheld: the scan stopped at its file limit, so the deterministic check, which reports \
     what nothing references, was not run for this repo (an importer may be among the files \
     that were not read) — reviewed semantically instead of mechanically";

/// The honest [`RuleLedgerEntry::coverage_note`] (and, when the rule did not run at all, the
/// `skip_reason`) for a clone-based rule (Wave C) whose deterministic pass found candidate
/// sites but whose reviewed judgment did not run this scan. The candidates are never promoted:
/// the rule is reported as not assessed, one `not_assessed` row per rule with the count.
pub const ADVISORY_UNAVAILABLE_NOTE: &str =
    "withheld: the deterministic pass found candidate sites but the reviewed judgment that \
     decides which are real did not run in this inspection, so the rule is reported as not \
     assessed rather than clean";

/// [`ADVISORY_UNAVAILABLE_NOTE`] as runs saved before #1129 carry it (client text says
/// "inspection", never "scan"). Every reader takes it as the same note: the expand half of an
/// expand-then-contract change, so a saved run classifies as it did. Drop it once no saved run
/// carries it.
pub const ADVISORY_UNAVAILABLE_NOTE_BEFORE_1129: &str =
    "withheld: the deterministic pass found candidate sites but the reviewed judgment that \
     decides which are real did not run this scan, so the rule is reported as not assessed \
     rather than clean";

/// The honest [`RuleLedgerEntry::coverage_note`] for a clone-based rule whose judgment ran but
/// left some candidate sites undecided.
pub const ADVISORY_PARTIAL_NOTE: &str =
    "partly assessed: the deterministic pass found candidate sites that the reviewed judgment \
     did not decide in this inspection (the limit for an inspection, an undecided verdict or a \
     failed batch), so the rule is reported as not fully assessed rather than clean";

/// [`ADVISORY_PARTIAL_NOTE`] as runs saved before #1129 carry it, read as the same note (see
/// [`ADVISORY_UNAVAILABLE_NOTE_BEFORE_1129`]).
pub const ADVISORY_PARTIAL_NOTE_BEFORE_1129: &str =
    "partly assessed: the deterministic pass found candidate sites that the reviewed judgment \
     did not decide this scan (the per-scan limit, an undecided verdict or a failed batch), so \
     the rule is reported as not fully assessed rather than clean";

/// Whether `note` is the clone advisory's partial or unavailable note, in today's words or in
/// the words a run saved before #1129 carries.
pub fn is_advisory_note(note: &str) -> bool {
    [
        ADVISORY_PARTIAL_NOTE,
        ADVISORY_UNAVAILABLE_NOTE,
        ADVISORY_PARTIAL_NOTE_BEFORE_1129,
        ADVISORY_UNAVAILABLE_NOTE_BEFORE_1129,
    ]
    .contains(&note)
}

/// The skip reason of a deterministic rule the run's settings deselected. Matched by the
/// integrity gate through its word "deselected", which both this and the words runs saved
/// before #1129 carry ("deterministic scan deselected for this run") hold.
pub const DETERMINISTIC_DESELECTED_REASON: &str = "deterministic check deselected for this run";

/// What the workbook and the ledger summary say for a rule that did not run and recorded no
/// reason. Written at export, never saved.
pub const NOT_RUN_PLACEHOLDER: &str = "did not run in this inspection";

/// A runtime disclosure for a rule that declared mechanical/architectural enforcement but has
/// no wired detector (the W1-item-4 defect, closed at build time by `crate::mechanical_gate`
/// for the known corpus — this is the scan-time symptom-level backstop for any rule that
/// slips through, e.g. a future corpus addition before the next build-gate run). Deliberately
/// NOT raised for every not-run rule — an ordinary, honestly-scoped skip ("AI review not
/// requested this run", "deterministic scan deselected") is not a pipeline defect, just a
/// disclosed scope choice already reflected in "excluded from this audit"; only the
/// no-detector case is a genuine integrity gap worth its own alarm.
pub fn rule_disclosure(
    repo_label: &str,
    rule: &RuleLedgerEntry,
) -> Option<crate::ai_audit::FailedPass> {
    if rule.ran {
        return None;
    }
    let reason = rule.skip_reason.as_deref().unwrap_or("");
    if !reason.contains(NO_WIRED_DETECTOR_REASON) {
        return None;
    }
    Some(crate::ai_audit::FailedPass {
        repo: repo_label.to_string(),
        pass: "mechanical-enforcement coverage".to_string(),
        reason: format!("{} {}", rule.rule_id, reason),
        files_not_reviewed: 0,
        class: crate::ai_audit::FailureClass::Content,
        files: Vec::new(),
        attempts: Vec::new(),
        scope_note: false,
    })
}

/// One stage/merge call site's before/after sample, packaged for a caller (e.g.
/// `ai_audit::audit_repo`) that cannot hold a live `&mut ScanLedger` across an API boundary
/// without a disruptive signature change — the caller returns a `Vec<StageSample>` alongside
/// its normal result, and the orchestrator folds each sample into its own ledger via
/// [`ScanLedger::record_stage_sample`]. Mirrors the existing `FailedPass` accumulation
/// pattern (`Vec<FailedPass>` returned alongside findings) already used throughout
/// `ai_audit.rs` for the identical reason.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StageSample {
    pub stage: String,
    pub rows_in: usize,
    pub rows_out: usize,
    pub accounting: StageAccounting,
    /// The resolved model the stage ran on, when it made model calls (see
    /// [`StageLedgerEntry::model`]).
    #[serde(default)]
    pub model: Option<String>,
}

impl ScanLedger {
    pub fn record_stage_sample(&mut self, sample: StageSample) -> &StageLedgerEntry {
        let model = sample.model;
        self.record_stage(
            sample.stage,
            sample.rows_in,
            sample.rows_out,
            sample.accounting,
        );
        let entry = self.stages.last_mut().expect("just pushed");
        entry.model = model;
        entry
    }
}

/// How [`ScanLedger`] keeps its per-repo rule entries on disk: as a list of entries, each
/// carrying its repo. A ledger written before entries were per repo held a map of rule id to
/// entry; it still loads, with every entry attributed to no repo.
mod rules_serde {
    use super::RuleLedgerEntry;
    use serde::de::{MapAccess, SeqAccess, Visitor};
    use serde::{Deserializer, Serializer};
    use std::collections::BTreeMap;

    pub fn serialize<S: Serializer>(
        rules: &BTreeMap<(String, String), RuleLedgerEntry>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(rules.values())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<BTreeMap<(String, String), RuleLedgerEntry>, D::Error> {
        struct EntriesVisitor;

        impl<'de> Visitor<'de> for EntriesVisitor {
            type Value = BTreeMap<(String, String), RuleLedgerEntry>;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a list of rule ledger entries, or a map of rule id to entry")
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                let mut out = BTreeMap::new();
                while let Some(entry) = seq.next_element::<RuleLedgerEntry>()? {
                    out.insert((entry.rule_id.clone(), entry.repo.clone()), entry);
                }
                Ok(out)
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut out = BTreeMap::new();
                while let Some((rule_id, mut entry)) =
                    map.next_entry::<String, RuleLedgerEntry>()?
                {
                    entry.repo = String::new();
                    out.insert((rule_id, String::new()), entry);
                }
                Ok(out)
            }
        }

        deserializer.deserialize_any(EntriesVisitor)
    }
}

/// Whether a not-run reason says the repo holds nothing the rule covers (no file in its
/// language, the rule is not armed for the repo) rather than that the check could not be made.
/// A repo skipped for this reason does not count against a rule the other repos ran: there was
/// nothing there to check. Anything not recognised counts as a gap, so a reason this function
/// does not know can only make a rule look less covered, never more.
pub(crate) fn is_out_of_scope_skip(reason: Option<&str>) -> bool {
    let Some(reason) = reason else {
        return false;
    };
    // A failure carries the text of the error that caused it, and that text can say anything,
    // "not applicable" included. The marker the failure site wrote decides first.
    if is_failure_reason(reason) {
        return false;
    }
    let lower = reason.to_ascii_lowercase();
    // The router's own notes for a language or declared scope that matched no file.
    // Runs saved before #1129 carry "this scan's file set"; today's notes say "this
    // inspection's file set" (`ai_audit::no_files_note`). Both are read alike.
    [
        "files matched this inspection's file set",
        "no file in this inspection's file set",
        "files matched this scan's file set",
        "no file in this scan's file set",
    ]
    .iter()
    .any(|note| lower.contains(note))
        || crate::integrity_gate::SkipClass::classify(Some(reason))
            == crate::integrity_gate::SkipClass::NotApplicableToStack
}

/// Why the AI review checked no rule in a repository without a single file it could read: an empty
/// one, or one where every file was left out. Not one of the reasons [`is_out_of_scope_skip`]
/// knows: nobody saw what the repository holds, so the rule is "not checked" there.
pub const NO_READABLE_FILE_REASON: &str =
    "not checked: this repository has no file that the inspection could read";

/// The start of the skip reason written when a repo's whole AI review failed. The error text
/// follows it, and is never read for meaning.
pub const AI_AUDIT_FAILED_MARKER: &str = "AI/semantic audit pass failed for this repo";

/// The start of the skip reason written for a repo that could not be read at all.
pub const REPO_UNREADABLE_MARKER: &str = "repository could not be read";

/// Whether a skip reason was written by a failure site, found by the marker it starts with.
pub(crate) fn is_failure_reason(reason: &str) -> bool {
    let reason = reason.trim_start();
    reason.starts_with(AI_AUDIT_FAILED_MARKER) || reason.starts_with(REPO_UNREADABLE_MARKER)
}

/// The repo as a reader of a sentence would name it.
fn repo_label(repo: &str) -> &str {
    if repo.is_empty() {
        "the project"
    } else {
        repo
    }
}

/// #911 across repositories (PR 933 round 2): when a rule ran on no repository and any of its
/// rows says its findings came from another check, the merged row says so for the findings of
/// every not reviewed repository added up, written again by the shared builder. The first row's
/// own text would miss it (that repository had none) or give the wrong count.
///
/// #937: the count is the final rows' ([`other_check_findings`]), so the form is chosen from the
/// rows an export reads, and zero reads the row that claims no finding.
fn merged_findings_from_other_checks(
    entries: &[&RuleLedgerEntry],
    final_counts: &BTreeMap<(String, String), usize>,
) -> Option<String> {
    use camerata_api_types::not_checked as nc;
    let not_reviewed: Vec<&RuleLedgerEntry> = entries
        .iter()
        .copied()
        .filter(|e| !e.ran && matches!(e.cell_state(), CellState::NotReviewed { .. }))
        .collect();
    let pass = not_reviewed.iter().find_map(|e| {
        e.skip_reason
            .as_deref()
            .and_then(nc::pass_of_not_reviewed_row)
    })?;
    Some(nc::not_reviewed_row_for_final_rows_because(
        pass,
        other_check_findings(&not_reviewed, pass, final_counts),
        shared_why(&not_reviewed, pass),
    ))
}

/// How many findings from another check sit under the rule across `entries` (#937): the entries
/// whose Not reviewed row names `pass`, each counted from the final rows when the export has
/// counted them, else from its `findings_emitted`. A row of no single repo covers the findings of
/// every repo, so when one is among them it is the count, never added to the repos' own rows
/// beside it (PR 933 round 2: a ledger with both would count twice).
fn other_check_findings(
    entries: &[&RuleLedgerEntry],
    pass: &str,
    final_counts: &BTreeMap<(String, String), usize>,
) -> usize {
    use camerata_api_types::not_checked as nc;
    let named: Vec<&RuleLedgerEntry> = entries
        .iter()
        .copied()
        .filter(|e| {
            e.skip_reason
                .as_deref()
                .and_then(nc::pass_of_not_reviewed_row)
                == Some(pass)
        })
        .collect();
    let count = |e: &RuleLedgerEntry| {
        final_counts
            .get(&(e.rule_id.clone(), e.repo.clone()))
            .copied()
            .unwrap_or(e.findings_emitted)
    };
    match named.iter().find(|e| e.repo.is_empty()) {
        Some(project) => count(project),
        None => named.iter().map(|e| count(e)).sum(),
    }
}

/// Why `gap`, one of the repos a partly checked rule did not run for (`gaps`), missed it, as the
/// merged row writes it: its own skip reason, `None` when it has none. A Not reviewed row about
/// findings from another check is written again with the findings of every gap that names the
/// same pass (#937), so the repos it is listed with are counted together.
fn gap_reason(
    gap: &RuleLedgerEntry,
    gaps: &[&&RuleLedgerEntry],
    final_counts: &BTreeMap<(String, String), usize>,
) -> Option<String> {
    use camerata_api_types::not_checked as nc;
    let reason = gap.skip_reason.as_deref()?;
    Some(match nc::pass_of_not_reviewed_row(reason) {
        Some(pass) => {
            let gaps: Vec<&RuleLedgerEntry> = gaps.iter().map(|e| **e).collect();
            nc::not_reviewed_row_for_final_rows_because(
                pass,
                other_check_findings(&gaps, pass, final_counts),
                shared_why(&gaps, pass),
            )
        }
        None => reason.to_string(),
    })
}

/// Opens the repos a partly checked rule did not run for.
pub(crate) const NOT_RUN_FOR: &str = "not run for ";
/// Opens the repos where only a model worked on it.
pub(crate) const IN_PART_ON: &str = "checked in part, by a model, on ";

/// What each entry says in one of its fields, with its repo when there are `several`.
fn of_every_repo(
    entries: &[&RuleLedgerEntry],
    several: bool,
    said: impl Fn(&RuleLedgerEntry) -> Option<&str>,
) -> Option<String> {
    let all: Vec<String> = entries
        .iter()
        .filter_map(|e| Some((e, said(e)?)))
        .map(|(e, why)| match several {
            true => format!("{}: {why}", repo_label(&e.repo)),
            false => why.to_string(),
        })
        .collect();
    (!all.is_empty()).then(|| all.join("; "))
}

/// Merge one rule's per-repo entries into the entry the project-wide readers see.
///
/// This is where "ran on one repo" stops reading as "ran". The merged entry is `ran` when any
/// repo ran the rule (a rule that ran nowhere keeps its skip reason), but a repo that did not
/// run it, for a reason other than having nothing to check, is named in `repos_not_run` and in
/// `partial_reason`, so the merged entry is never [`RuleLedgerEntry::verified_clean`], the
/// integrity gate fails it as incomplete coverage and the export lists it as excluded with the
/// repos it missed. A repo the rule ran in and that found nothing, beside a repo with
/// nothing the rule covers, is still clean. Counters sum; a coverage note, a not-applicable
/// finding or a partial reason from any repo is kept.
fn merge_rule_entries(
    entries: &[&RuleLedgerEntry],
    final_counts: &BTreeMap<(String, String), usize>,
) -> RuleLedgerEntry {
    let first = entries[0];
    let any_ran = entries.iter().any(|e| e.ran);
    let named_repos: BTreeSet<&str> = entries
        .iter()
        .map(|e| e.repo.as_str())
        .filter(|r| !r.is_empty())
        .collect();
    let several = named_repos.len() > 1;
    let tier = entries
        .iter()
        .find(|e| e.ran)
        .map_or(first.tier, |e| e.tier);

    // The repos the rule was not run for, when it ran for others.
    let gaps: Vec<&&RuleLedgerEntry> = if any_ran {
        entries
            .iter()
            .filter(|e| !e.ran && matches!(e.cell_state(), CellState::NotReviewed { .. }))
            .collect()
    } else {
        Vec::new()
    };
    let skip_reason = if any_ran {
        None
    } else {
        merged_findings_from_other_checks(entries, final_counts).or_else(|| {
            entries
                .iter()
                .find(|e| matches!(e.cell_state(), CellState::NotReviewed { .. }) && !e.ran)
                .or_else(|| entries.iter().find(|e| e.skip_reason.is_some()))
                .and_then(|e| e.skip_reason.clone())
        })
    };

    let mut parts: Vec<String> = Vec::new();
    for e in entries {
        if let Some(why) = e.partial_reason.as_deref() {
            let part = if several && !e.repo.is_empty() {
                format!("{}: {why}", e.repo)
            } else {
                why.to_string()
            };
            if !parts.contains(&part) {
                parts.push(part);
            }
        }
    }
    if !gaps.is_empty() {
        let ran_on: Vec<&str> = entries
            .iter()
            .filter(|e| e.ran)
            .map(|e| repo_label(&e.repo))
            .collect();
        // Repos that missed the rule for the same reason are listed together. Repos whose
        // findings came from another check share one text with the findings of all of them
        // (#937: two repos with one finding each read the plural, never "The finding").
        // A repo whose code a model read did have a check: it is never "not run for" (#1772).
        let mut by_reason: Vec<(bool, String, Vec<&str>)> = Vec::new();
        for e in &gaps {
            let reason = gap_reason(e, &gaps, final_counts)
                .unwrap_or_else(|| NOT_RUN_PLACEHOLDER.to_string());
            let in_part = e.checked_in_part_by_a_model();
            // The model did review it there, so its reason never says "Not reviewed".
            let reason =
                match reason.strip_prefix(camerata_api_types::not_checked::NOT_REVIEWED_PREFIX) {
                    Some(rest) if in_part => rest.to_string(),
                    _ => reason,
                };
            match by_reason
                .iter_mut()
                .find(|(p, r, _)| *p == in_part && *r == reason)
            {
                Some((_, _, repos)) => repos.push(repo_label(&e.repo)),
                None => by_reason.push((in_part, reason, vec![repo_label(&e.repo)])),
            }
        }
        let missed = by_reason
            .iter()
            .map(|(in_part, reason, repos)| {
                let how = if *in_part { IN_PART_ON } else { NOT_RUN_FOR };
                format!("{how}{}: {reason}", repos.join(", "))
            })
            .collect::<Vec<_>>()
            .join("; ");
        // "Only" would contradict the repos a model worked on.
        let only = if by_reason.iter().any(|(in_part, ..)| *in_part) {
            ""
        } else {
            " only"
        };
        parts.push(format!("checked on {}{only}; {missed}", ran_on.join(", ")));
    }

    let scope_coverage = entries
        .iter()
        .filter_map(|e| e.scope_coverage.as_ref())
        .fold(None::<ScopeCoverage>, |acc, s| match acc {
            None => Some(s.clone()),
            Some(mut a) => {
                a.checked += s.checked;
                a.of += s.of;
                a.changed_files_only |= s.changed_files_only;
                Some(a)
            }
        });

    RuleLedgerEntry {
        rule_id: first.rule_id.clone(),
        repo: String::new(),
        tier,
        ran: any_ran,
        skip_reason,
        files_evaluated: entries.iter().map(|e| e.files_evaluated).sum(),
        findings_emitted: entries.iter().map(|e| e.findings_emitted).sum(),
        coverage_note: entries.iter().find_map(|e| e.coverage_note.clone()),
        not_applicable: {
            // Judged not applicable only when every repo the rule applies to said so. A repo
            // with nothing in the rule's scope does not count either way; one repo's judgment
            // never speaks for another (each repo's own value stays on its entry).
            let applying: Vec<&&RuleLedgerEntry> = entries
                .iter()
                .filter(|e| e.ran || !is_out_of_scope_skip(e.skip_reason.as_deref()))
                .collect();
            !applying.is_empty() && applying.iter().all(|e| e.not_applicable)
        },
        // Any repo that judged the rule not a problem here keeps the merged rule from reading
        // verified clean: it is not checked and compliant everywhere.
        judged_not_a_problem: entries.iter().any(|e| e.judged_not_a_problem),
        partial_reason: (!parts.is_empty()).then(|| parts.join("; ")),
        app_server_open: of_every_repo(entries, several, |e| e.app_server_open.as_deref()),
        unfinished_check: of_every_repo(entries, several, |e| e.unfinished_check.as_deref()),
        repos_not_run: gaps
            .iter()
            .filter(|e| !e.repo.is_empty())
            .map(|e| e.repo.clone())
            .collect(),
        not_run_reason: gaps
            .first()
            .and_then(|e| gap_reason(e, &gaps, final_counts)),
        scope_coverage,
        // A merged entry is read by rule id, never for a cell.
        repo_level: entries.iter().all(|e| e.repo_level),
        // The reason every repo the rule did not run on saved alike, none when they differ (PR
        // 1029 round 1): the merged entry speaks for all of them.
        pass_not_run: shared_pass_not_run(entries.iter().copied().filter(|e| !e.ran)).cloned(),
        // True when a model took part for any repo.
        model_took_part: entries.iter().filter_map(|e| e.model_took_part).max(),
        carried: CarriedJudgment::merged(entries.iter().copied()),
    }
}

mod carried;
mod joined;
pub use carried::{CarriedJudgment, CarriedOpen, RuleJudgment};
pub(crate) use joined::{BeforeCollapse, JoinedRows};

#[cfg(test)]
mod scope_tests;

#[cfg(test)]
mod too_deep_read_tests;

#[cfg(test)]
mod finder_rule_index_tests;

#[cfg(test)]
mod saved_words_tests;

#[cfg(test)]
mod tests {
    use super::*;

    // ── Per-repo rule entries ────────────────────────────────────────────────────────────
    //
    // A rule that ran on one repo and did not run on another is two facts. The merged view
    // (what `rule`, `healthy_rule_ids` and `excluded_rules` read) must never turn them into "ran".

    const RULE: &str = "ARCH-X-1";

    fn ran(ledger: &mut ScanLedger, repo: &str, findings: usize) {
        ledger.record_rule(repo, RULE, RuleTier::Semantic, true, None, 10, findings);
    }

    fn not_run(ledger: &mut ScanLedger, repo: &str, why: &str) {
        ledger.record_rule(
            repo,
            RULE,
            RuleTier::Semantic,
            false,
            Some(why.to_string()),
            0,
            0,
        );
    }

    #[test]
    fn a_rule_skipped_on_one_repo_and_clean_on_another_is_not_verified_clean() {
        let mut ledger = ScanLedger::new();
        ran(&mut ledger, "acme/one", 0);
        not_run(
            &mut ledger,
            "acme/two",
            "AI/semantic audit pass failed for this repo: timed out",
        );
        assert!(ledger.healthy_rule_ids().is_empty(), "not clean everywhere");
        let merged = ledger.rule(RULE).unwrap();
        assert!(merged.ran, "it did run on acme/one");
        assert!(!merged.verified_clean());
        assert_eq!(merged.repos_not_run, vec!["acme/two".to_string()]);
        let why = merged.partial_reason.as_deref().unwrap();
        assert!(why.contains("checked on acme/one only"), "{why}");
        assert!(why.contains("not run for acme/two"), "{why}");
        assert!(ledger.excluded_rules().iter().any(|(id, _)| *id == RULE));
    }

    #[test]
    fn a_rule_clean_on_every_repo_is_verified_clean() {
        let mut ledger = ScanLedger::new();
        ran(&mut ledger, "acme/one", 0);
        ran(&mut ledger, "acme/two", 0);
        assert_eq!(ledger.healthy_rule_ids(), vec![RULE.to_string()]);
    }

    #[test]
    fn a_repo_with_nothing_the_rule_covers_does_not_count_against_it() {
        let mut ledger = ScanLedger::new();
        ran(&mut ledger, "acme/rust", 0);
        not_run(
            &mut ledger,
            "acme/web",
            "no rust files matched this scan's file set",
        );
        assert_eq!(ledger.healthy_rule_ids(), vec![RULE.to_string()]);
        assert!(ledger.rule(RULE).unwrap().repos_not_run.is_empty());
    }

    #[test]
    fn one_repos_findings_do_not_hide_in_the_others_clean_run() {
        let mut ledger = ScanLedger::new();
        ran(&mut ledger, "acme/one", 0);
        ran(&mut ledger, "acme/two", 3);
        assert!(ledger.healthy_rule_ids().is_empty());
        assert!(ledger.fired_rule_ids().contains(RULE));
        assert_eq!(
            ledger
                .rule_for_repo(RULE, "acme/one")
                .unwrap()
                .findings_emitted,
            0
        );
        assert_eq!(
            ledger
                .rule_for_repo(RULE, "acme/two")
                .unwrap()
                .findings_emitted,
            3
        );
        assert_eq!(ledger.rule(RULE).unwrap().findings_emitted, 3);
    }

    #[test]
    fn a_rule_not_run_on_any_repo_keeps_the_reason_that_is_a_failure() {
        let mut ledger = ScanLedger::new();
        not_run(
            &mut ledger,
            "acme/one",
            "no rust files matched this scan's file set",
        );
        not_run(
            &mut ledger,
            "acme/two",
            "AI/semantic audit pass failed for this repo: x",
        );
        let merged = ledger.rule(RULE).unwrap();
        assert!(!merged.ran);
        let reason = merged.skip_reason.as_deref().unwrap();
        assert!(reason.contains("audit pass failed"), "{reason}");
    }

    #[test]
    fn a_rule_judged_not_applicable_on_one_repo_only_keeps_each_repos_own_value() {
        let mut ledger = ScanLedger::new();
        ledger.note_not_applicable_rule("acme/one", RULE);
        ran(&mut ledger, "acme/one", 0);
        ran(&mut ledger, "acme/two", 0);
        assert!(
            ledger
                .rule_for_repo(RULE, "acme/one")
                .unwrap()
                .not_applicable
        );
        assert!(
            !ledger
                .rule_for_repo(RULE, "acme/two")
                .unwrap()
                .not_applicable
        );
        // One repo's judgment does not speak for the other: the merged entry is not "not
        // applicable", and the rule stands as checked and clean where it applies.
        assert!(!ledger.rule(RULE).unwrap().not_applicable);
        assert!(ledger.not_applicable_rule_ids().is_empty());
        assert_eq!(ledger.healthy_rule_ids(), vec![RULE.to_string()]);
    }

    #[test]
    fn a_rule_judged_not_applicable_on_every_repo_it_applies_to_is_not_applicable() {
        let mut ledger = ScanLedger::new();
        ledger.note_not_applicable_rule("acme/one", RULE);
        ledger.note_not_applicable_rule("acme/two", RULE);
        ran(&mut ledger, "acme/one", 0);
        ran(&mut ledger, "acme/two", 0);
        not_run(
            &mut ledger,
            "acme/web",
            "no rust files matched this scan's file set",
        );
        assert!(ledger.rule(RULE).unwrap().not_applicable);
        assert_eq!(ledger.not_applicable_rule_ids(), vec![RULE.to_string()]);
        assert!(ledger.healthy_rule_ids().is_empty());
    }

    // ── the cell state every reader shares ────────────────────────────────────────────────

    #[test]
    fn a_cell_is_violated_clean_not_applicable_or_not_reviewed() {
        let mut ledger = ScanLedger::new();
        ran(&mut ledger, "acme/violated", 4);
        ran(&mut ledger, "acme/clean", 0);
        ledger.note_not_applicable_rule("acme/judged", RULE);
        ran(&mut ledger, "acme/judged", 0);
        not_run(
            &mut ledger,
            "acme/web",
            "no rust files matched this scan's file set",
        );
        not_run(
            &mut ledger,
            "acme/failed",
            "AI/semantic audit pass failed for this repo: x",
        );
        ran(&mut ledger, "acme/partial", 0);
        ledger.note_partial_rule(RULE, "acme/partial", "checked on part of the code only");
        let state = |repo: &str| ledger.cell_state(RULE, repo, true);
        assert_eq!(state("acme/violated"), CellState::Violated { sites: 4 });
        assert_eq!(state("acme/clean"), CellState::Clean);
        assert!(matches!(
            state("acme/judged"),
            CellState::NotApplicable { .. }
        ));
        assert!(matches!(state("acme/web"), CellState::NotApplicable { .. }));
        assert!(matches!(
            state("acme/failed"),
            CellState::NotReviewed { .. }
        ));
        assert!(matches!(
            state("acme/partial"),
            CellState::NotReviewed { .. }
        ));
    }

    /// A finding or decision saved under the id of a rule merged since asks for the entry of the
    /// rule that covers it. A record from before the merge still answers under its own id.
    #[test]
    fn an_id_from_before_a_merge_finds_the_rule_that_covers_it() {
        let old = "PYTHON-FLASK-PARAMETERIZED-SQL-1";
        let now = "SEC-NO-RAW-SQL-CONCAT-1";
        let mut today = ScanLedger::new();
        today.record_rule("acme/one", now, RuleTier::Semantic, true, None, 1, 0);
        assert_eq!(today.rule(old).expect("the covering rule").rule_id, now);
        assert!(today.rule("NOT-A-RULE-1").is_none());

        let mut before = ScanLedger::new();
        before.record_rule("acme/one", old, RuleTier::Semantic, true, None, 1, 0);
        assert_eq!(before.rule(old).expect("its own entry").rule_id, old);
    }

    #[test]
    fn a_fully_cached_repo_with_no_files_evaluated_is_still_clean() {
        let mut ledger = ScanLedger::new();
        ledger.record_rule("acme/one", RULE, RuleTier::Semantic, true, None, 0, 0);
        assert_eq!(ledger.cell_state(RULE, "acme/one", true), CellState::Clean);
    }

    #[test]
    fn a_repo_with_no_entry_is_not_applicable_only_when_the_rule_does_not_apply_to_it() {
        let mut ledger = ScanLedger::new();
        ran(&mut ledger, "acme/one", 0);
        assert!(matches!(
            ledger.cell_state(RULE, "acme/two", false),
            CellState::NotApplicable { .. }
        ));
        assert!(matches!(
            ledger.cell_state(RULE, "acme/two", true),
            CellState::NotReviewed { .. }
        ));
    }

    #[test]
    fn findings_make_a_cell_violated_even_when_the_rule_was_partial() {
        let mut ledger = ScanLedger::new();
        ran(&mut ledger, "acme/one", 2);
        ledger.note_partial_rule(RULE, "acme/one", "checked on part of the code only");
        assert_eq!(
            ledger.cell_state(RULE, "acme/one", true),
            CellState::Violated { sites: 2 }
        );
    }

    #[test]
    fn error_text_that_says_not_applicable_does_not_turn_a_failure_into_a_scope_skip() {
        let failure = format!(
            "{AI_AUDIT_FAILED_MARKER}: the model replied that this rule is not applicable \
             and no matching files were found"
        );
        assert!(!is_out_of_scope_skip(Some(&failure)));
        assert!(!is_out_of_scope_skip(Some(NO_READABLE_FILE_REASON)));
        let mut ledger = ScanLedger::new();
        ran(&mut ledger, "acme/one", 0);
        not_run(&mut ledger, "acme/two", &failure);
        assert!(matches!(
            ledger.cell_state(RULE, "acme/two", true),
            CellState::NotReviewed { .. }
        ));
        let merged = ledger.rule(RULE).unwrap();
        assert_eq!(merged.repos_not_run, vec!["acme/two".to_string()]);
        assert!(ledger.healthy_rule_ids().is_empty());
        let unreadable = format!("{REPO_UNREADABLE_MARKER}: no matching files");
        assert!(!is_out_of_scope_skip(Some(&unreadable)));
    }

    #[test]
    fn a_partial_reason_on_one_repo_names_that_repo_in_the_merged_entry() {
        let mut ledger = ScanLedger::new();
        ran(&mut ledger, "acme/one", 0);
        ran(&mut ledger, "acme/two", 0);
        ledger.note_partial_rule(RULE, "acme/two", "checked on part of the code only");
        let merged = ledger.rule(RULE).unwrap();
        assert_eq!(
            merged.partial_reason.as_deref(),
            Some("acme/two: checked on part of the code only")
        );
        assert!(ledger.healthy_rule_ids().is_empty());
    }

    #[test]
    fn scope_counts_add_up_across_repos() {
        let mut ledger = ScanLedger::new();
        ran(&mut ledger, "acme/one", 0);
        ran(&mut ledger, "acme/two", 0);
        ledger.note_scope_subset(RULE, "acme/one", 6, 40, "language", false);
        ledger.note_scope_subset(RULE, "acme/two", 10, 10, "language", true);
        let scope = ledger.rule(RULE).unwrap().scope_coverage.clone().unwrap();
        assert_eq!((scope.checked, scope.of), (16, 50));
        assert!(scope.changed_files_only);
    }

    #[test]
    fn config_gated_notes_are_kept_for_the_repo_they_were_raised_for() {
        let mut ledger = ScanLedger::new();
        ledger.note_config_gated_rule("acme/one", RULE);
        ran(&mut ledger, "acme/one", 0);
        ran(&mut ledger, "acme/two", 0);
        assert!(ledger
            .rule_for_repo(RULE, "acme/one")
            .unwrap()
            .coverage_note
            .is_some());
        assert!(ledger
            .rule_for_repo(RULE, "acme/two")
            .unwrap()
            .coverage_note
            .is_none());
    }

    #[test]
    fn the_ledger_round_trips_through_json_and_loads_the_old_map_shape() {
        let mut ledger = ScanLedger::new();
        ran(&mut ledger, "acme/one", 1);
        not_run(
            &mut ledger,
            "acme/two",
            "AI/semantic audit pass failed for this repo: x",
        );
        let json = serde_json::to_string(&ledger).unwrap();
        let back: ScanLedger = serde_json::from_str(&json).unwrap();
        assert_eq!(back.rules().count(), 2);
        assert!(back.rule_for_repo(RULE, "acme/two").is_some());
        assert!(!back.rule(RULE).unwrap().verified_clean());

        // A ledger saved before entries were per repo: a map of rule id to entry.
        let old = serde_json::json!({
            "rules": {
                "OLD-1": {
                    "rule_id": "OLD-1", "tier": "semantic", "ran": true, "skip_reason": null,
                    "files_evaluated": 4, "findings_emitted": 0
                }
            },
            "stages": []
        });
        let loaded: ScanLedger = serde_json::from_value(old).unwrap();
        let entry = loaded.rule("OLD-1").unwrap();
        assert!(entry.ran && entry.repo.is_empty());
        assert_eq!(loaded.healthy_rule_ids(), vec!["OLD-1".to_string()]);
    }

    #[test]
    fn the_merged_view_follows_every_change_to_the_ledger() {
        let mut ledger = ScanLedger::new();
        ran(&mut ledger, "acme/one", 0);
        // Read once so the merged view is built, then change the ledger.
        assert_eq!(ledger.healthy_rule_ids().len(), 1);
        not_run(
            &mut ledger,
            "acme/two",
            "AI/semantic audit pass failed for this repo: x",
        );
        assert!(ledger.healthy_rule_ids().is_empty());
        ledger.record_corpus_load_failure(RULE);
        assert!(ledger
            .rule(RULE)
            .unwrap()
            .coverage_note
            .as_deref()
            .unwrap()
            .contains("could not be loaded"));
    }

    #[test]
    fn a_stage_that_does_not_add_up_is_disclosed_against_its_own_repo() {
        let mut ledger = ScanLedger::new();
        ledger.record_stage_for_repo(
            "acme/two",
            "cross-family-merge",
            5,
            2,
            StageAccounting::default(),
        );
        let stage = ledger.stages().last().unwrap();
        let label = stage.disclosure_label("acme/one, acme/two");
        assert_eq!(label, "acme/two");
        let disclosure = stage_disclosure(label, stage).expect("it does not reconcile");
        assert_eq!(disclosure.repo, "acme/two");
        // A stage over the whole scan keeps the joined label.
        ledger.record_stage("report-build-partition", 3, 1, StageAccounting::default());
        let whole = ledger.stages().last().unwrap();
        assert_eq!(
            whole.disclosure_label("acme/one, acme/two"),
            "acme/one, acme/two"
        );
    }

    #[test]
    fn a_stage_for_one_repo_names_that_repo() {
        let mut ledger = ScanLedger::new();
        let entry = ledger
            .record_stage_for_repo(
                "acme/one",
                "cross-family-merge",
                3,
                1,
                StageAccounting::default(),
            )
            .clone();
        assert_eq!(entry.repo, "acme/one");
        assert_eq!(entry.unaccounted, 2);
        let whole = ledger
            .record_stage("report-build-partition", 1, 1, StageAccounting::default())
            .clone();
        assert!(whole.repo.is_empty());
    }

    // ── Batch B: the failure text is redacted before it ships ────────────────────────────

    #[test]
    fn partial_reason_is_redacted_and_loses_local_paths_before_it_ships() {
        let mut ledger = ScanLedger::new();
        ran(&mut ledger, "acme/web", 0);
        not_run(
            &mut ledger,
            "acme/api",
            "AI/semantic audit pass failed for this repo: could not open \
             /Users/auditor/clones/api/.env: token=SECRETVALUE",
        );
        let mut redact = |text: &mut String| {
            if text.contains("SECRETVALUE") {
                *text = text.replace("SECRETVALUE", "[redacted]");
                1
            } else {
                0
            }
        };
        let replaced = ledger.redact_text(&mut redact);
        assert_eq!(replaced, 1);
        let why = ledger.rule(RULE).unwrap().partial_reason.clone().unwrap();
        assert!(!why.contains("SECRETVALUE"), "{why}");
        assert!(!why.contains("/Users/auditor"), "{why}");
        assert!(why.contains(".env"), "the file name is kept: {why}");
        assert!(why.contains("acme/api"), "{why}");
    }

    #[test]
    fn repos_that_missed_a_rule_for_the_same_reason_are_listed_together() {
        let mut ledger = ScanLedger::new();
        ran(&mut ledger, "acme/one", 0);
        not_run(
            &mut ledger,
            "acme/two",
            "AI/semantic audit pass failed for this repo: a",
        );
        not_run(
            &mut ledger,
            "acme/three",
            "AI/semantic audit pass failed for this repo: a",
        );
        let why = ledger.rule(RULE).unwrap().partial_reason.clone().unwrap();
        assert_eq!(why.matches("not run for").count(), 1, "{why}");
        assert!(why.contains("acme/three, acme/two"), "{why}");
    }

    #[test]
    fn a_second_reason_is_added_beside_one_that_already_exists() {
        let mut ledger = ScanLedger::new();
        ran(&mut ledger, "acme/one", 0);
        ledger.note_partial_rule(RULE, "acme/one", "checked on part of the code only");
        not_run(
            &mut ledger,
            "acme/two",
            "AI/semantic audit pass failed for this repo: a",
        );
        ledger.note_partial_rule(RULE, "acme/one", "a later stage");
        ledger.note_partial_rule(RULE, "acme/one", "a later stage");
        let why = ledger.rule(RULE).unwrap().partial_reason.clone().unwrap();
        assert_eq!(why.matches("a later stage").count(), 1, "{why}");
        assert_eq!(
            why.matches("checked on part of the code only").count(),
            1,
            "{why}"
        );
        assert!(why.contains("not run for acme/two"), "{why}");
        assert!(!why.contains("; ;"), "{why}");
    }

    // ── req_a3: a tier family label names an ENGINE, never a rule family ─────────────────
    //
    // `RuleTier` is an engine axis, so a label that reads as a rule-family name is a false
    // claim about the rows underneath it. "Architectural checks" read as "the ARCH-* rules"
    // while in practice resolving to eight Supabase migration-replay rules the grader scores
    // as security (finding A3). The gate below is mechanical: no word in any tier label may be
    // (or begin with) a corpus rule-id family prefix.

    /// Every rule-id FAMILY PREFIX in the real shipped corpus — the token before the first
    /// `-`, uppercased (`ARCH`, `SEC`, `SUPABASE`, `RUST`, `ORCH`, `PROC`, `TESTING`, ...).
    /// Returns `None` when the bundled corpus isn't checked out so the gate skips rather than
    /// fails, matching the other corpus-backed gates.
    async fn corpus_rule_family_prefixes() -> Option<std::collections::BTreeSet<String>> {
        let path = camerata_rules::corpus_path();
        if !path.exists() {
            return None;
        }
        let (set, _errs) = camerata_rules::load_corpus_lenient(&path).await;
        Some(
            set.iter()
                .filter_map(|r| r.id.0.split('-').next().map(str::to_ascii_uppercase))
                .filter(|p| p.len() >= 2)
                .collect(),
        )
    }

    /// req_a3 (Pass-1 W4): no [`RuleTier::family_label`] may borrow a corpus rule-id family
    /// name. A tier groups by WHICH ENGINE RAN, so a family header naming a rule family
    /// promises membership the tier does not control and, in the shipped case, did not have.
    ///
    /// FAILS BEFORE THE FIX: `RuleTier::Architectural`'s label was "Architectural checks", and
    /// `ARCHITECTURAL` begins with the corpus family prefix `ARCH` — the assertion reported
    /// `Architectural ("Architectural checks"): word "Architectural" borrows rule family
    /// "ARCH"`. Verified by running this test against the pre-rename label.
    #[tokio::test]
    async fn req_a3_no_tier_family_label_borrows_a_corpus_rule_family_name() {
        let Some(prefixes) = corpus_rule_family_prefixes().await else {
            return;
        };
        let mut offenders: Vec<String> = Vec::new();
        for tier in RuleTier::all() {
            let label = tier.family_label();
            for word in label.split(|c: char| !c.is_ascii_alphabetic()) {
                if word.len() < 2 {
                    continue;
                }
                let upper = word.to_ascii_uppercase();
                if let Some(hit) = prefixes.iter().find(|p| upper.starts_with(p.as_str())) {
                    offenders.push(format!(
                        "{tier:?} ({label:?}): word {word:?} borrows rule family {hit:?}"
                    ));
                }
            }
        }
        assert!(
            offenders.is_empty(),
            "A3: a RuleTier family label groups by ENGINE and must not read as a rule family — \
             the rows under it are decided by detector_channel, not by rule id: {offenders:#?}"
        );
    }

    /// req_a3 (the fact that made the old label a lie, pinned so it cannot change silently):
    /// the rule ids a registered `ArchChecker` answers are NOT predominantly `ARCH-*`. If a
    /// future pass makes the `ARCH-*` static analysers the bulk of this tier, this test is
    /// where that shows up and the label can be revisited deliberately rather than by vibe.
    #[test]
    fn req_a3_the_architectural_tier_is_not_populated_only_by_arch_rules() {
        let ids = camerata_checks::arch_checker::all_checker_rule_ids();
        assert!(!ids.is_empty(), "sanity: checkers are registered");
        let non_arch: Vec<&&str> = ids.iter().filter(|id| !id.starts_with("ARCH-")).collect();
        assert!(
            !non_arch.is_empty(),
            "A3: if EVERY registered checker rule id became ARCH-*, the old \
             \"Architectural checks\" label would finally be true and this test should be \
             revisited together with family_label: {ids:?}"
        );
    }

    // ── Rule-level ───────────────────────────────────────────────────────────────────────

    #[test]
    fn a_rule_that_ran_with_zero_findings_is_healthy() {
        let mut ledger = ScanLedger::new();
        ledger.record_rule(
            "",
            "SEC-NO-HARDCODED-SECRETS-1",
            RuleTier::Deterministic,
            true,
            None,
            10,
            0,
        );
        assert_eq!(
            ledger.healthy_rule_ids(),
            vec!["SEC-NO-HARDCODED-SECRETS-1".to_string()]
        );
        assert!(ledger.excluded_rules().is_empty());
        assert!(ledger.fired_rule_ids().is_empty());
    }

    #[test]
    fn a_rule_that_did_not_run_is_excluded_with_a_reason_never_healthy() {
        let mut ledger = ScanLedger::new();
        ledger.record_rule(
            "",
            "ARCH-NO-PAN-STORAGE-1",
            RuleTier::Deterministic,
            false,
            Some("declares mechanical enforcement but has no wired detector".to_string()),
            0,
            0,
        );
        assert!(ledger.healthy_rule_ids().is_empty());
        let excluded = ledger.excluded_rules();
        assert_eq!(excluded.len(), 1);
        assert_eq!(excluded[0].0, "ARCH-NO-PAN-STORAGE-1");
        assert!(excluded[0].1.contains("no wired detector"));
    }

    /// W4 (root-cause fix) regression: a corpus rule that declares `mechanical` enforcement
    /// but ships NO deterministic detector is, as of W4, ALWAYS routed to the semantic/AI pass
    /// (see `onboard::semantic_rule_ids_for_repo`). This mirrors the EXACT `record_rule` call
    /// sequence `onboard::audit_repos`'s loop makes for that case: NOTHING is recorded during
    /// the deterministic phase (no detector channel matched, so that loop skips it entirely —
    /// see its doc comment), and the semantic phase records it directly as `RuleTier::Semantic`
    /// with the model's real finding count once the AI pass actually runs. The rule must land
    /// as genuinely FIRED (not healthy), and it must NEVER be recorded as excluded/not-run —
    /// the old defect this whole fix closes was exactly a no-detector rule ending up "checked"
    /// in name only; the new behavior is that it is checked for real, by the model.
    #[test]
    fn a_mechanical_rule_with_no_detector_that_the_model_evaluated_is_recorded_as_fired_semantic_never_excluded(
    ) {
        let mut ledger = ScanLedger::new();
        // The semantic-phase recording `onboard::audit_repos` makes once `audit_repo` returns:
        // one real finding for this id, at the Semantic tier.
        ledger.record_rule(
            "",
            "RUBY-FROZEN-STRING-LITERAL-1",
            RuleTier::Semantic,
            true,
            None,
            3, // files_evaluated
            1, // the model's one real finding
        );
        let entry = ledger
            .rule("RUBY-FROZEN-STRING-LITERAL-1")
            .expect("just recorded");
        assert!(entry.ran, "the semantic pass genuinely ran this rule");
        assert_eq!(entry.tier, RuleTier::Semantic);
        assert!(
            !entry.verified_clean(),
            "a rule that fired must never read as verified clean"
        );
        assert!(
            ledger.excluded_rules().is_empty(),
            "a rule the model actually ran must never appear as excluded/not-run"
        );
        assert!(
            ledger
                .fired_rule_ids()
                .contains("RUBY-FROZEN-STRING-LITERAL-1"),
            "the rule must be recorded as genuinely fired"
        );
    }

    /// The companion zero-findings case: the SAME no-detector mechanical rule, model-reviewed,
    /// came back clean this run. It is honestly healthy (the model looked and found nothing —
    /// a true claim), tagged `RuleTier::Semantic` (never silently implied to be a mechanical
    /// check), and critically still NEVER appears in `excluded_rules()`.
    #[test]
    fn a_mechanical_rule_with_no_detector_that_the_model_reviewed_clean_is_healthy_via_semantic_tier(
    ) {
        let mut ledger = ScanLedger::new();
        ledger.record_rule(
            "",
            "RUBY-FROZEN-STRING-LITERAL-1",
            RuleTier::Semantic,
            true,
            None,
            3,
            0,
        );
        let entry = ledger
            .rule("RUBY-FROZEN-STRING-LITERAL-1")
            .expect("just recorded");
        assert_eq!(entry.tier, RuleTier::Semantic);
        assert!(entry.verified_clean());
        assert!(ledger
            .healthy_rule_ids()
            .contains(&"RUBY-FROZEN-STRING-LITERAL-1".to_string()));
        assert!(ledger.excluded_rules().is_empty());
    }

    #[test]
    fn a_rule_that_fired_is_never_healthy_and_counts_as_fired() {
        let mut ledger = ScanLedger::new();
        ledger.record_rule(
            "",
            "ARCH-STRICT-LAYERING-1",
            RuleTier::Deterministic,
            true,
            None,
            5,
            2,
        );
        assert!(ledger.healthy_rule_ids().is_empty());
        assert!(ledger.excluded_rules().is_empty());
        assert!(ledger.fired_rule_ids().contains("ARCH-STRICT-LAYERING-1"));
    }

    /// A rule absorbed into another row's `also_matches` by a merge stage still genuinely
    /// fired — the ledger records `findings_emitted` at DETECTION time (before any merge), so
    /// it stays in `fired_rule_ids` / out of `healthy_rule_ids` regardless of what a later
    /// merge stage does to the finding's surviving shape. Mirrors the C5-1 regression this
    /// generalizes (`report_export.rs`'s `matched_rule_ids_by_category` doc comment).
    #[test]
    fn a_merged_away_rule_still_counts_as_fired_never_healthy() {
        let mut ledger = ScanLedger::new();
        // Detected at the semantic tier before merge absorbs it into the deterministic primary.
        ledger.record_rule("", "AI-SITE-DEFECT-1", RuleTier::Semantic, true, None, 3, 1);
        // The merge stage itself: one row in, one row out (absorbed into the primary).
        let mut acc = StageAccounting::default();
        acc.push_merge("AI-SITE-DEFECT-1", "SEC-DETERMINISTIC-SITE-1");
        ledger.record_stage("cross-family-merge", 2, 1, acc);
        assert!(
            ledger.fired_rule_ids().contains("AI-SITE-DEFECT-1"),
            "a merged-away rule must still count as fired"
        );
        assert!(!ledger
            .healthy_rule_ids()
            .contains(&"AI-SITE-DEFECT-1".to_string()));
    }

    // ── Pass-1 W2 (A5.4): "judged not applicable" is its own outcome ───────────────────────
    // (the audit findings tracker)

    /// req_a5_4: a rule recorded with `ran && findings_emitted == 0` AFTER
    /// `note_not_applicable_rule` was queued for it is NEVER verified-clean / healthy — this is
    /// its own outcome ("judged not applicable"), honestly distinct from "ran, genuinely
    /// looked, found nothing."
    ///
    /// FAILS BEFORE THE FIX: before `not_applicable`/`note_not_applicable_rule` existed,
    /// `verified_clean()` was exactly `ran && findings_emitted == 0` — this EXACT call sequence
    /// (queue, then record with zero findings) would have made `healthy_rule_ids()` include the
    /// rule, which is the silencing shape A5.4 closes: "no evidence this concern exists here"
    /// read as "checked and compliant."
    #[test]
    fn req_a5_4_a_rule_judged_not_applicable_is_never_healthy_even_with_zero_findings() {
        let mut ledger = ScanLedger::new();
        ledger.note_not_applicable_rule("", "ARCH-API-VERSIONING-1");
        ledger.record_rule(
            "",
            "ARCH-API-VERSIONING-1",
            RuleTier::Semantic,
            true,
            None,
            5,
            0,
        );
        let entry = ledger.rule("ARCH-API-VERSIONING-1").expect("recorded");
        assert!(
            entry.ran,
            "the alternatives pass DID genuinely run and judge this rule"
        );
        assert_eq!(entry.findings_emitted, 0);
        assert!(entry.not_applicable);
        assert!(
            !entry.verified_clean(),
            "not_applicable must never read as verified-clean, even at zero findings"
        );
        assert!(
            !ledger
                .healthy_rule_ids()
                .contains(&"ARCH-API-VERSIONING-1".to_string()),
            "must never appear in the healthy/what's-healthy bucket"
        );
        assert!(
            ledger
                .not_applicable_rule_ids()
                .contains(&"ARCH-API-VERSIONING-1".to_string()),
            "must appear in its own not_applicable outcome bucket"
        );
    }

    /// A rule the agent finder judged only "not a problem here" is never verified clean, and sits
    /// in no other bucket either (not not-applicable, not excluded). An older ledger without the
    /// mark still loads and reads as before.
    #[test]
    fn a_rule_judged_only_not_a_problem_here_is_in_no_outcome_bucket() {
        let mut ledger = ScanLedger::new();
        ledger.note_not_a_problem_rule("", "ARCH-X-1");
        for rule in ["ARCH-X-1", "ARCH-Y-1"] {
            ledger.record_rule("", rule, RuleTier::Semantic, true, None, 5, 0);
        }
        let entry = ledger.rule("ARCH-X-1").expect("recorded");
        assert!(entry.judged_not_a_problem && !entry.verified_clean());
        assert_eq!(ledger.healthy_rule_ids(), vec!["ARCH-Y-1".to_string()]);
        assert!(ledger.not_applicable_rule_ids().is_empty());
        assert!(ledger.excluded_rules().is_empty());
        let mut old = serde_json::to_value(entry).expect("serializes");
        old.as_object_mut()
            .expect("object")
            .remove("judged_not_a_problem");
        let loaded: RuleLedgerEntry = serde_json::from_value(old).expect("an older entry loads");
        assert!(!loaded.judged_not_a_problem && loaded.verified_clean());
    }

    /// The positive twin: a rule recorded with `ran && findings_emitted == 0` WITHOUT ever
    /// being queued as not-applicable is the ordinary, honest "genuinely ran and found
    /// nothing" case — still verified-clean/healthy, proving the new field doesn't change
    /// behavior for every rule that was never judged not-applicable at all (the overwhelming
    /// majority).
    #[test]
    fn req_a5_4_a_rule_never_judged_not_applicable_with_zero_findings_stays_healthy() {
        let mut ledger = ScanLedger::new();
        ledger.record_rule(
            "",
            "ARCH-API-VERSIONING-1",
            RuleTier::Semantic,
            true,
            None,
            5,
            0,
        );
        let entry = ledger.rule("ARCH-API-VERSIONING-1").expect("recorded");
        assert!(!entry.not_applicable);
        assert!(entry.verified_clean());
        assert!(ledger
            .healthy_rule_ids()
            .contains(&"ARCH-API-VERSIONING-1".to_string()));
        assert!(ledger.not_applicable_rule_ids().is_empty());
    }

    #[test]
    fn accumulates_across_repos_ran_wins_and_counters_sum() {
        let mut ledger = ScanLedger::new();
        ledger.record_rule(
            "",
            "UI-UTC-DATES-1",
            RuleTier::Deterministic,
            false,
            Some("no matching files".to_string()),
            0,
            0,
        );
        ledger.record_rule(
            "",
            "UI-UTC-DATES-1",
            RuleTier::Deterministic,
            true,
            None,
            7,
            1,
        );
        let entry = ledger.rule("UI-UTC-DATES-1").unwrap();
        assert!(
            entry.ran,
            "one repo running it is enough to call it run overall"
        );
        assert_eq!(
            entry.skip_reason, None,
            "ran clears any earlier skip reason"
        );
        assert_eq!(entry.files_evaluated, 7);
        assert_eq!(entry.findings_emitted, 1);
    }

    // ── Stage-level ──────────────────────────────────────────────────────────────────────

    #[test]
    fn a_fully_explained_stage_has_zero_unaccounted() {
        let mut ledger = ScanLedger::new();
        let mut acc = StageAccounting::default();
        acc.push_merge("AI-FOO-1", "ARCH-BAR-1");
        acc.routed_held = 2;
        acc.routed_informational = 1;
        acc.deduped = 1;
        // rows_in=10, rows_out=5 -> 5 lost, and 1+2+1+1=5 accounted.
        let entry = ledger.record_stage("test-stage", 10, 5, acc);
        assert_eq!(entry.unaccounted, 0);
        assert!(entry.is_integral());
        assert_eq!(ledger.total_unaccounted(), 0);
    }

    /// The core integrity check: a stage that loses a row with NO recorded disposition for it
    /// must produce `unaccounted > 0`, never silently reconcile.
    #[test]
    fn a_stage_that_loses_a_row_with_no_disposition_is_unaccounted() {
        let mut ledger = ScanLedger::new();
        let acc = StageAccounting::default(); // nothing explained
        let entry = ledger.record_stage("lossy-stage", 10, 8, acc); // 2 rows vanished
        assert_eq!(entry.unaccounted, 2);
        assert!(!entry.is_integral());
        assert_eq!(ledger.total_unaccounted(), 2);
    }

    // ── req_c1: additions are accounted exactly as deletions already are ───────────────────
    // (the audit findings tracker, requirement C1 — the ledger used to be
    // able to represent ONLY a stage that shrinks the row set; a stage that APPENDS findings
    // (the scan-time external-tool preview merge, the evidence-of-violation gate) had no bucket
    // at all, so the two real defects this fixes ran entirely outside the ledger's view. These
    // tests pin the new, symmetric `added`/`added_total` machinery directly, independent of the
    // scan-pipeline/export-level req_c1 integration test in `report_export.rs`.)

    /// A stage that GROWS the row set with every added row disclosed via `push_added` must
    /// reconcile to zero unaccounted — the direct mirror of
    /// `a_fully_explained_stage_has_zero_unaccounted` for the addition direction.
    #[test]
    fn req_c1_a_stage_that_adds_rows_with_a_disclosed_reason_is_fully_accounted() {
        let mut ledger = ScanLedger::new();
        let mut acc = StageAccounting::default();
        acc.push_added("external_tool_preview_findings", 6);
        // 40 rows in, 46 out: 6 NEW rows, all disclosed.
        let entry = ledger.record_stage("external-tool-preview-merge", 40, 46, acc);
        assert_eq!(
            entry.unaccounted, 0,
            "every added row must be accounted: {entry:?}"
        );
        assert!(entry.is_integral());
        assert_eq!(entry.added_total(), 6);
        assert_eq!(ledger.total_unaccounted(), 0);
    }

    /// The core integrity check for the addition direction: a stage whose `rows_out` exceeds
    /// `rows_in` with NO disclosed reason must produce `unaccounted > 0` — the exact shape of
    /// the shipped defect (rows appended after the row set should have been final, with nothing
    /// in the ledger ever noticing).
    #[test]
    fn req_c1_a_stage_that_adds_rows_with_no_disclosed_reason_is_unaccounted() {
        let mut ledger = ScanLedger::new();
        let acc = StageAccounting::default(); // nothing explained
        let entry = ledger.record_stage("evidence-gate-synthesis", 40, 42, acc); // 2 rows appeared
        assert_eq!(entry.unaccounted, 2);
        assert!(!entry.is_integral());
        assert_eq!(entry.added_total(), 0);
        assert_eq!(ledger.total_unaccounted(), 2);
    }

    /// A stage can only owe ONE direction at a time: a stage recorded as a pure addition never
    /// has removal-side accounting (`accounted_total`) nonzero, and vice versa — pinning that
    /// the two totals are genuinely independent, not aliases of each other.
    #[test]
    fn req_c1_added_total_and_accounted_total_are_independent_axes() {
        let mut ledger = ScanLedger::new();
        let mut acc = StageAccounting::default();
        acc.push_added("evidence_gate_synthesized", 3);
        let entry = ledger.record_stage("evidence-gate-synthesis", 10, 13, acc);
        assert_eq!(entry.added_total(), 3);
        assert_eq!(
            entry.accounted_total(),
            0,
            "an addition-only stage must not also report removal-side accounting"
        );
        assert_eq!(entry.unaccounted, 0);
    }

    /// W2: the semantic/AI tier's own accounting identity, stated as an explicit arithmetic
    /// check (not just `unaccounted == 0`) over BOTH real ai-tier stages
    /// (`ai_audit::audit_repo` records `"ai-location-merge"` and `"ai-calibration"` by these
    /// exact names): `rows_in == rows_out + accounted` for every stage a Semantic-tier rule's
    /// findings pass through. This is the regression contract for the zero-row collapse at the
    /// ledger level — a scan with `rows_in > 0` for the semantic tier can never reconcile to
    /// `rows_out == 0` with nothing accounting for the rest.
    #[test]
    fn semantic_tier_advisory_rows_reconcile_rows_out_plus_accounted_equals_rows_in() {
        let mut ledger = ScanLedger::new();
        ledger.record_rule(
            "",
            "AI-CONFIG-HANDLER-DEFECT-1",
            RuleTier::Semantic,
            true,
            None,
            2,
            3,
        );

        // ai-location-merge: 3 raw findings in, 1 deduped away, 2 location-merged into 1 row.
        let mut location_acc = StageAccounting {
            deduped: 1,
            ..StageAccounting::default()
        };
        location_acc.push_merge("AI-DUP-NAME-1", "AI-CONFIG-HANDLER-DEFECT-1");
        let location_entry = ledger.record_stage("ai-location-merge", 3, 1, location_acc);
        assert_eq!(
            location_entry.rows_in,
            location_entry.rows_out + location_entry.accounted_total(),
            "ai-location-merge must reconcile exactly"
        );
        assert_eq!(location_entry.unaccounted, 0);

        // ai-calibration: never drops a row on its own (see `audit_repo`'s doc comment) — the
        // ONE row from above passes straight through.
        let calibration_entry =
            ledger.record_stage("ai-calibration", 1, 1, StageAccounting::default());
        assert_eq!(
            calibration_entry.rows_in,
            calibration_entry.rows_out + calibration_entry.accounted_total(),
            "ai-calibration must reconcile exactly"
        );
        assert_eq!(calibration_entry.unaccounted, 0);

        // The scan-wide identity holds across every stage the semantic tier's rows touched.
        assert_eq!(
            ledger.total_unaccounted(),
            0,
            "a semantic-tier scan with rows_in > 0 must never leave any row unaccounted: {:#?}",
            ledger.stages()
        );
        assert!(
            ledger
                .fired_rule_ids()
                .contains("AI-CONFIG-HANDLER-DEFECT-1"),
            "the rule that produced these rows must be recorded as fired, never silently clean"
        );
    }

    #[test]
    fn stage_disclosure_is_none_when_integral_and_some_when_not() {
        let mut ledger = ScanLedger::new();
        let clean = ledger
            .record_stage("clean-stage", 5, 5, StageAccounting::default())
            .clone();
        assert!(stage_disclosure("acme/app", &clean).is_none());

        let lossy = ledger
            .record_stage("lossy-stage", 5, 3, StageAccounting::default())
            .clone();
        let fp = stage_disclosure("acme/app", &lossy).expect("must disclose a lossy stage");
        assert_eq!(fp.repo, "acme/app");
        assert!(fp.pass.contains("lossy-stage"));
        assert!(
            fp.reason.contains('2'),
            "must name the unaccounted count: {}",
            fp.reason
        );
    }

    #[test]
    fn rule_disclosure_fires_only_for_the_no_detector_reason() {
        let mut ledger = ScanLedger::new();
        ledger.record_rule(
            "",
            "RUBY-RAILS-NO-STRING-SQL-1",
            RuleTier::Deterministic,
            false,
            Some("declares mechanical enforcement but has no wired detector".to_string()),
            0,
            0,
        );
        ledger.record_rule(
            "",
            "SEC-NO-HARDCODED-SECRETS-1",
            RuleTier::Deterministic,
            false,
            Some("deterministic scan deselected for this run".to_string()),
            0,
            0,
        );
        let phantom = ledger.rule("RUBY-RAILS-NO-STRING-SQL-1").unwrap();
        let ordinary_skip = ledger.rule("SEC-NO-HARDCODED-SECRETS-1").unwrap();
        assert!(rule_disclosure("acme/app", phantom).is_some());
        assert!(
            rule_disclosure("acme/app", ordinary_skip).is_none(),
            "an ordinary, honestly-scoped skip is not a pipeline-integrity alarm"
        );
    }

    #[test]
    fn empty_ledger_has_no_unaccounted_rows() {
        let ledger = ScanLedger::new();
        assert!(ledger.is_empty());
        assert_eq!(ledger.total_unaccounted(), 0);
        assert!(ledger.healthy_rule_ids().is_empty());
        assert!(ledger.excluded_rules().is_empty());
    }

    // ── Config-gated architectural rules (the five-rule misclassification) ─────────────
    //
    // `ARCH-STRICT-LAYERING-1` and `ARCH-NO-CROSS-BOUNDARY-IMPORTS-1` each have a REGISTERED checker
    // (`camerata_checks::arch_checker::any_registered_checker_answers` confirms it), but that
    // checker is config-gated and produces nothing without `.camerata/architecture.toml`. The
    // real `onboard::audit_repos` sequence for one of these on an unconfigured repo is:
    // `note_config_gated_rule` during the deterministic-phase loop (no detector channel this
    // repo), then a LATER `record_rule` call once the semantic phase settles `ran`/
    // `findings_emitted`. These tests drive exactly that two-call sequence.

    const CONFIG_GATED: [&str; 2] = ["ARCH-STRICT-LAYERING-1", "ARCH-NO-CROSS-BOUNDARY-IMPORTS-1"];

    #[test]
    fn a_config_gated_rule_the_model_evaluated_is_healthy_with_an_accurate_note_never_a_no_detector_alarm(
    ) {
        let mut ledger = ScanLedger::new();
        // Deterministic phase: no detector channel for this repo, but a real checker exists.
        ledger.note_config_gated_rule("", "ARCH-STRICT-LAYERING-1");
        // Semantic phase settles it later: the model reviewed it and found nothing this run.
        ledger.record_rule(
            "",
            "ARCH-STRICT-LAYERING-1",
            RuleTier::Semantic,
            true,
            None,
            5,
            0,
        );
        let entry = ledger.rule("ARCH-STRICT-LAYERING-1").expect("recorded");
        assert!(entry.ran, "the semantic pass genuinely reviewed it");
        assert_eq!(entry.tier, RuleTier::Semantic);
        assert!(
            entry.verified_clean(),
            "reviewed and found nothing — honestly healthy"
        );
        assert_eq!(
            entry.coverage_note.as_deref(),
            Some(CONFIG_GATED_NOTE),
            "must carry the honest config-gated disclosure even though it ran and is healthy"
        );
        assert!(
            ledger.excluded_rules().is_empty(),
            "a rule the model actually ran must never appear as excluded/not-run"
        );
        assert!(
            rule_disclosure("acme/app", entry).is_none(),
            "a rule that genuinely reached the semantic pass is not a pipeline-integrity alarm, \
             regardless of its coverage_note"
        );
    }

    #[test]
    fn a_config_gated_rule_the_model_flagged_is_fired_with_an_accurate_note_tier_stays_semantic() {
        let mut ledger = ScanLedger::new();
        ledger.note_config_gated_rule("", "ARCH-STRICT-LAYERING-1");
        ledger.record_rule(
            "",
            "ARCH-STRICT-LAYERING-1",
            RuleTier::Semantic,
            true,
            None,
            5,
            2,
        );
        let entry = ledger.rule("ARCH-STRICT-LAYERING-1").expect("recorded");
        assert!(!entry.verified_clean());
        assert!(ledger.fired_rule_ids().contains("ARCH-STRICT-LAYERING-1"));
        assert_eq!(entry.coverage_note.as_deref(), Some(CONFIG_GATED_NOTE));
        assert_eq!(entry.tier, RuleTier::Semantic);
    }

    #[test]
    fn a_config_gated_rule_never_reviewed_at_all_keeps_its_ordinary_skip_reason_and_the_note_but_is_not_a_no_detector_alarm(
    ) {
        let mut ledger = ScanLedger::new();
        ledger.note_config_gated_rule("", "ARCH-NO-CROSS-BOUNDARY-IMPORTS-1");
        // AI review was off this run too — the ONLY possible route also didn't run.
        ledger.record_rule(
            "",
            "ARCH-NO-CROSS-BOUNDARY-IMPORTS-1",
            RuleTier::Semantic,
            false,
            Some("AI/semantic review not requested this run".to_string()),
            0,
            0,
        );
        let entry = ledger
            .rule("ARCH-NO-CROSS-BOUNDARY-IMPORTS-1")
            .expect("recorded");
        assert!(!entry.ran);
        assert_eq!(
            entry.skip_reason.as_deref(),
            Some("AI/semantic review not requested this run")
        );
        assert_eq!(
            entry.coverage_note.as_deref(),
            Some(CONFIG_GATED_NOTE),
            "the config-gated disclosure must survive even when the fallback route also didn't \
             run this time"
        );
        let excluded = ledger.excluded_rules();
        assert_eq!(excluded.len(), 1);
        assert_eq!(excluded[0].0, "ARCH-NO-CROSS-BOUNDARY-IMPORTS-1");
        assert!(
            rule_disclosure("acme/app", entry).is_none(),
            "an ordinary, honestly-scoped skip is not the W1-item-4 'no wired detector' alarm, \
             even for a config-gated rule"
        );
    }

    #[test]
    fn note_config_gated_rule_called_before_any_record_rule_call_still_attaches_on_first_insert() {
        // The real call order in `onboard::audit_repos`: `note_config_gated_rule` always runs
        // BEFORE the entry exists at all (the deterministic-phase loop queues it; the
        // semantic-phase loop further down is what actually inserts the entry). This pins that
        // ordering explicitly rather than relying on the other tests' incidental sequencing.
        let mut ledger = ScanLedger::new();
        assert!(ledger.rule("ARCH-NO-CROSS-BOUNDARY-IMPORTS-1").is_none());
        ledger.note_config_gated_rule("", "ARCH-NO-CROSS-BOUNDARY-IMPORTS-1");
        assert!(
            ledger.rule("ARCH-NO-CROSS-BOUNDARY-IMPORTS-1").is_none(),
            "queuing a note must not fabricate an entry before the rule's real outcome is known"
        );
        ledger.record_rule(
            "",
            "ARCH-NO-CROSS-BOUNDARY-IMPORTS-1",
            RuleTier::Semantic,
            true,
            None,
            3,
            0,
        );
        assert_eq!(
            ledger
                .rule("ARCH-NO-CROSS-BOUNDARY-IMPORTS-1")
                .unwrap()
                .coverage_note
                .as_deref(),
            Some(CONFIG_GATED_NOTE)
        );
    }

    /// Per-rule unit assertion for all four config-gated rules at once: every one of them, run
    /// through the exact queue-then-settle sequence, ends up healthy/fired as appropriate, with
    /// the honest note, and NEVER with the `NO_WIRED_DETECTOR_REASON` substring anywhere in its
    /// `skip_reason` — the literal misclassification the real scan exhibited.
    #[test]
    fn none_of_the_four_config_gated_rules_ever_classify_as_no_wired_detector() {
        for id in CONFIG_GATED {
            let mut ledger = ScanLedger::new();
            ledger.note_config_gated_rule("", id);
            ledger.record_rule("", id, RuleTier::Semantic, true, None, 4, 0);
            let entry = ledger
                .rule(id)
                .unwrap_or_else(|| panic!("{id} must be recorded"));
            assert_eq!(
                entry.coverage_note.as_deref(),
                Some(CONFIG_GATED_NOTE),
                "{id} must carry the config-gated disclosure"
            );
            if let Some(reason) = &entry.skip_reason {
                assert!(
                    !reason.contains(NO_WIRED_DETECTOR_REASON),
                    "{id} must never be classified as '{NO_WIRED_DETECTOR_REASON}': {reason}"
                );
            }
            assert!(rule_disclosure("acme/app", entry).is_none());
        }
    }

    /// `ARCH-RESOURCE-LIFECYCLE-1` is the fifth rule, but a DIFFERENT shape from the other
    /// four: its checker is not config-gated at all (it is unconditionally advisory-coexisting
    /// by design), so the FIXED pipeline credits it directly at the Architectural tier — it
    /// never goes through `note_config_gated_rule` at all. This pins that it is genuinely
    /// healthy/fired via a real deterministic run, with NO coverage_note (there is nothing to
    /// disclose — the checker really did run), distinguishing it from the four config-gated
    /// siblings above.
    #[test]
    fn resource_lifecycle_is_credited_directly_as_architectural_never_needs_a_config_gated_note() {
        let mut ledger = ScanLedger::new();
        ledger.record_rule(
            "",
            "ARCH-RESOURCE-LIFECYCLE-1",
            RuleTier::Architectural,
            true,
            None,
            6,
            1,
        );
        let entry = ledger.rule("ARCH-RESOURCE-LIFECYCLE-1").unwrap();
        assert_eq!(entry.tier, RuleTier::Architectural);
        assert!(entry.coverage_note.is_none());
        assert!(ledger
            .fired_rule_ids()
            .contains("ARCH-RESOURCE-LIFECYCLE-1"));
        assert!(ledger.excluded_rules().is_empty());
    }

    // ── req_w13: a rule whose CORPUS FILE would not parse ────────────────────────────────
    //
    // The ledger half. Every production corpus load discarded `load_corpus_lenient`'s error
    // list, so a rule file with a typo'd enum value vanished from the scan and the ledger —
    // the honest record of what ran — had no entry for it at all. Absent is strictly worse
    // than skipped: a skip is at least visible to `excluded_rules()` and the integrity gate.

    /// req_w13: an unloadable rule is recorded as NOT RUN, can never read as verified clean,
    /// and reaches the "rules not run this scan" surface every artifact renders from.
    #[test]
    fn req_w13_a_corpus_load_failure_is_recorded_as_not_run_and_never_verified_clean() {
        let mut ledger = ScanLedger::new();
        // A healthy rule beside it, so this is not passing merely because nothing is credited.
        ledger.record_rule(
            "",
            "SEC-NO-RAW-SQL-CONCAT-1",
            RuleTier::Deterministic,
            true,
            None,
            3,
            0,
        );
        ledger.record_corpus_load_failure("SEC-NO-SILENT-CORPUS-DROP-1");

        let entry = ledger.rule("SEC-NO-SILENT-CORPUS-DROP-1").expect(
            "the ledger must carry an entry for a rule file that would not parse — \
                    ABSENT is the defect",
        );
        assert!(!entry.ran, "a rule that never loaded never ran");
        assert!(
            !entry.verified_clean(),
            "an unloadable rule must never read as verified clean"
        );
        assert_eq!(entry.tier, RuleTier::Unloaded);
        assert_eq!(entry.findings_emitted, 0);
        assert_eq!(entry.files_evaluated, 0);

        assert!(
            !ledger
                .healthy_rule_ids()
                .contains(&"SEC-NO-SILENT-CORPUS-DROP-1".to_string()),
            "it must be excluded from What's healthy: {:?}",
            ledger.healthy_rule_ids()
        );
        assert!(
            ledger
                .healthy_rule_ids()
                .contains(&"SEC-NO-RAW-SQL-CONCAT-1".to_string()),
            "anti-vacuity: the genuinely clean rule is still credited"
        );

        let excluded = ledger.excluded_rules();
        let hit = excluded
            .iter()
            .find(|(id, _)| *id == "SEC-NO-SILENT-CORPUS-DROP-1")
            .expect(
                "it must appear in `excluded_rules()`, which is what the report JSON's \
                    `rules_not_run` and the workbook's coverage sheet both render from",
            );
        assert_eq!(
            hit.1, CORPUS_LOAD_FAILED_REASON,
            "the reason must be the shared constant verbatim, so the gate's classifier cannot \
             decouple from this producer"
        );
    }

    /// req_w13: the recorded reason is CLIENT-SAFE. It flows straight into the report JSON's
    /// `rules_not_run` and the workbook's "Rules not run this scan" sheet, so it may not carry
    /// a filesystem path, a file extension, or TOML/parser vocabulary. The operator detail
    /// lives in the `tracing::error!` line and the internal `CoverageNote` instead — the W6
    /// precedent (`run_capture_stdout` discarding stderr) held the right way round: the detail
    /// is KEPT, just not in the deliverable.
    #[test]
    fn req_w13_the_recorded_reason_is_client_safe_and_carries_no_operator_detail() {
        let mut ledger = ScanLedger::new();
        ledger.record_corpus_load_failure("SEC-NO-SILENT-CORPUS-DROP-1");
        let reason = ledger
            .rule("SEC-NO-SILENT-CORPUS-DROP-1")
            .and_then(|e| e.skip_reason.clone())
            .expect("a reason must be recorded");

        for leak in [
            ".toml",
            "/",
            "\\",
            "TOML",
            "toml",
            "parse error",
            "expected",
        ] {
            assert!(
                !reason.contains(leak),
                "the client-facing reason must not contain {leak:?}: {reason}"
            );
        }
        assert!(
            reason.len() < 60,
            "G3 concision: this is a cell in a client's coverage sheet, not a diagnostic dump \
             ({} chars): {reason}",
            reason.len()
        );
        // And it is one line, never a multi-line error rendering.
        assert_eq!(reason.lines().count(), 1, "exactly one line: {reason}");
    }

    /// req_w13, CASE 2 — the one the e2e harness caught in the first cut of this fix. When the
    /// ledger ALREADY holds a not-run entry for the rule (a persisted project selection can
    /// still name a rule whose file has since broken), the corpus-load reason must WIN.
    ///
    /// `record_rule`'s accumulate semantics keep the FIRST not-run reason, so a naive
    /// implementation left `skip_reason: "AI/semantic review not requested this run"` in
    /// place — which is WORSE than the defect being fixed. That reason classifies as
    /// `ScopedOut`, i.e. JUSTIFIED, so the ledger affirmatively claimed a legitimate scope
    /// choice for a rule that did not exist, and the gate PASSED.
    #[test]
    fn req_w13_the_corpus_load_reason_overrides_an_incidental_skip_reason() {
        let mut ledger = ScanLedger::new();
        // Exactly what `audit_repos` records for a selected rule on a no-AI-review scan.
        ledger.record_rule(
            "",
            "SUPABASE-RLS-ENABLED-1",
            RuleTier::Semantic,
            false,
            Some("AI/semantic review not requested this run".to_string()),
            0,
            0,
        );
        ledger.record_corpus_load_failure("SUPABASE-RLS-ENABLED-1");

        let entry = ledger.rule("SUPABASE-RLS-ENABLED-1").unwrap();
        assert_eq!(
            entry.skip_reason.as_deref(),
            Some(CORPUS_LOAD_FAILED_REASON),
            "the ROOT cause must win over the incidental one — otherwise the ledger claims a \
             justified scope choice for a rule that does not exist"
        );
        assert_eq!(
            entry.coverage_note.as_deref(),
            Some(CORPUS_LOAD_FAILED_NOTE)
        );
        assert_eq!(
            entry.tier,
            RuleTier::Semantic,
            "the tier is PRESERVED: retiering would move the rule out of the bucket the gate's \
             dark_tier / tier_absent arithmetic already counted it in"
        );
    }

    /// req_w13, CASE 3 — a rule can RUN while its own corpus file is unparseable, because the
    /// always-on content floor (`onboard::AUDIT_RULES`) keys on hardcoded rule IDS rather than
    /// on corpus content. Its execution facts must be left alone (walking `ran` back to
    /// `false` would be a false claim; zeroing `findings_emitted` would erase real findings
    /// from the ledger's own accounting), and the disclosure must ride the ADDITIVE
    /// `coverage_note` instead — which is what the gate reads in this case.
    #[test]
    fn req_w13_a_rule_that_ran_despite_a_broken_file_keeps_its_execution_facts() {
        let mut ledger = ScanLedger::new();
        ledger.record_rule(
            "",
            "SEC-NO-RAW-SQL-CONCAT-1",
            RuleTier::Deterministic,
            true,
            None,
            7,
            3,
        );
        ledger.record_corpus_load_failure("SEC-NO-RAW-SQL-CONCAT-1");

        let entry = ledger.rule("SEC-NO-RAW-SQL-CONCAT-1").unwrap();
        assert!(
            entry.ran,
            "a rule that genuinely ran must not be downgraded"
        );
        assert_eq!(
            entry.findings_emitted, 3,
            "real findings must not be erased"
        );
        assert_eq!(entry.files_evaluated, 7);
        assert_eq!(entry.tier, RuleTier::Deterministic);
        assert!(
            entry.skip_reason.is_none(),
            "`skip_reason` only ever means 'why it did NOT run'; this rule ran"
        );
        assert_eq!(
            entry.coverage_note.as_deref(),
            Some(CORPUS_LOAD_FAILED_NOTE),
            "the additive disclosure is the ONLY honest channel here, and is what the gate \
             reads for this case"
        );
        // Still credited as fired, so no accounting elsewhere silently shifts.
        assert!(ledger.fired_rule_ids().contains("SEC-NO-RAW-SQL-CONCAT-1"));
    }

    /// req_w13: the `Unloaded` tier is the one member of `RuleTier` that is not an engine, so
    /// pin the two properties that keep it honest — it is LAST in `all()` (every pre-existing
    /// display order is unchanged) and its label still obeys the A3 rule that no tier label may
    /// borrow a corpus rule-id family name. The A3 gate itself
    /// (`req_a3_no_tier_family_label_borrows_a_corpus_rule_family_name`) covers the label
    /// against the real corpus; this pins the ordering the A3 gate cannot see.
    #[test]
    fn req_w13_the_unloaded_tier_is_last_and_does_not_disturb_the_existing_display_order() {
        let all = RuleTier::all();
        assert_eq!(
            all.last().copied(),
            Some(RuleTier::Unloaded),
            "Unloaded must be last so no existing coverage summary reorders"
        );
        assert_eq!(
            &all[..4],
            &[
                RuleTier::Deterministic,
                RuleTier::Architectural,
                RuleTier::ExternalTool,
                RuleTier::Semantic,
            ],
            "the four ENGINE tiers keep their order and their positions"
        );
        assert_eq!(
            RuleTier::Unloaded.family_label(),
            "Rule files that failed to load",
            "pinned: this label is rendered into `camerata inspect`'s coverage summary and the \
             integrity gate's report"
        );
    }

    #[test]
    fn an_incomplete_scan_note_is_distinct_from_the_config_gated_note_and_wins_over_it() {
        let mut ledger = ScanLedger::new();
        ledger.note_config_gated_rule("", "ARCH-DEAD-CODE-1");
        ledger.note_incomplete_scan_rule("", "ARCH-DEAD-CODE-1");
        ledger.record_rule("", "ARCH-DEAD-CODE-1", RuleTier::Semantic, true, None, 5, 0);
        let entry = ledger.rule("ARCH-DEAD-CODE-1").expect("recorded");
        assert_eq!(entry.coverage_note.as_deref(), Some(INCOMPLETE_SCAN_NOTE));
        assert!(INCOMPLETE_SCAN_NOTE.contains("stopped at its file limit"));
        assert!(!INCOMPLETE_SCAN_NOTE.contains("config-gated"));
        assert!(!INCOMPLETE_SCAN_NOTE.contains("architecture.toml"));

        // A rule that only had the config-gated note keeps it.
        let mut other = ScanLedger::new();
        other.note_config_gated_rule("", "ARCH-STRICT-LAYERING-1");
        other.record_rule(
            "",
            "ARCH-STRICT-LAYERING-1",
            RuleTier::Semantic,
            true,
            None,
            5,
            0,
        );
        assert_eq!(
            other
                .rule("ARCH-STRICT-LAYERING-1")
                .and_then(|e| e.coverage_note.as_deref()),
            Some(CONFIG_GATED_NOTE)
        );
    }
    /// The run's sites and groups are recorded with the escalation block, in the terms the
    /// pre-flight estimate is made in, so the estimate can be refitted from saved runs.
    #[test]
    fn the_group_review_counts_of_a_run_are_recorded_with_its_escalation_block() {
        let mut ledger = ScanLedger::new();
        ledger.record_rule("acme/api", "SEC-A-1", RuleTier::Semantic, true, None, 5, 3);
        ledger.record_rule("acme/api", "SEC-B-1", RuleTier::Semantic, true, None, 5, 0);
        ledger.record_rule(
            "acme/api",
            "SEC-C-1",
            RuleTier::Semantic,
            false,
            Some("off".to_string()),
            0,
            0,
        );
        ledger.record_input(ScanInputFacts {
            files_scanned: 36,
            ..ScanInputFacts::default()
        });
        ledger.record_stage("ai-calibration", 3, 3, StageAccounting::default());
        ledger.record_stage("ai-group-review", 5, 5, StageAccounting::default());
        assert!(
            ledger.group_review_counts().is_none(),
            "nothing before stage 2 ran"
        );
        ledger.record_escalation(EscalationBlock {
            total_sites: 5,
            rules_reviewed: 1,
            rules_failed: 1,
            ..EscalationBlock::default()
        });
        let counts = ledger
            .group_review_counts()
            .expect("recorded with the block");
        assert_eq!(counts.stage1_sites, 3, "what stage 1 calibrated");
        assert_eq!(counts.sites, 5, "what stage 2 read");
        assert_eq!(
            counts.groups, 2,
            "rule groups read, and the one that failed"
        );
        assert_eq!(counts.rules_in_play, 2, "rules that ran");
        assert_eq!(counts.files, 36, "the files the estimate's sites follow");
        // It survives the file.
        let back: ScanLedger =
            serde_json::from_str(&serde_json::to_string(&ledger).unwrap()).unwrap();
        assert_eq!(back.group_review_counts(), ledger.group_review_counts());
    }

    // ── Item 31: "excluded by agreement" is a skip reason like the others ───────────────────

    /// #855 review round 2: one repo's files of a type nothing recognizes come after every other
    /// repo's skipped files, so the PDF's capped list never loses another repo's over-limit file
    /// to a repo full of images.
    #[test]
    fn unrecognized_files_come_after_every_repos_other_skipped_files() {
        let sizes: std::collections::HashMap<String, u64> = std::collections::HashMap::new();
        let skips = |oversize: Vec<String>, unrecognized: Vec<String>| RepoSkips {
            oversize,
            beyond_cap: Vec::new(),
            not_text: Vec::new(),
            excluded_by_agreement: Vec::new(),
            long_line: Vec::new(),
            too_deeply_nested: Vec::new(),
            generated: Vec::new(),
            generated_unsearched: Vec::new(),
            not_inspected_type: Vec::new(),
            excluded_never_read: Vec::new(),
            symlink: Vec::new(),
            submodule: Vec::new(),
            name_not_text: Vec::new(),
            sizes: &sizes,
            file_cap: 20_000,
            unrecognized,
            unrecognized_types: Vec::new(),
        };
        let mut list = SkippedFileList::default();
        list.record_repo(
            "acme/a",
            skips(
                vec!["data/a.json".to_string()],
                vec!["img/1.png".to_string(), "img/2.png".to_string()],
            ),
        );
        list.record_repo("acme/b", skips(vec!["data/b.json".to_string()], Vec::new()));
        let (listed, _) = list.finish();
        let order: Vec<(&str, &str)> = listed
            .iter()
            .map(|f| (f.repo.as_str(), f.path.as_str()))
            .collect();
        assert_eq!(
            order,
            [
                ("acme/a", "data/a.json"),
                ("acme/b", "data/b.json"),
                ("acme/a", "img/1.png"),
                ("acme/a", "img/2.png"),
            ]
        );
    }

    #[test]
    fn a_file_excluded_by_agreement_is_recorded_named_counted_and_worded() {
        let mut list = SkippedFileList::default();
        let sizes: std::collections::HashMap<String, u64> =
            [("seeds/data.js".to_string(), 6_100_000u64)].into();
        list.record_repo(
            "acme/app",
            RepoSkips {
                oversize: Vec::new(),
                beyond_cap: Vec::new(),
                not_text: Vec::new(),
                excluded_by_agreement: vec!["seeds/data.js".to_string()],
                long_line: Vec::new(),
                too_deeply_nested: Vec::new(),
                generated: Vec::new(),
                generated_unsearched: Vec::new(),
                not_inspected_type: Vec::new(),
                excluded_never_read: Vec::new(),
                symlink: Vec::new(),
                submodule: Vec::new(),
                name_not_text: Vec::new(),
                sizes: &sizes,
                file_cap: 20_000,
                unrecognized: Vec::new(),
                unrecognized_types: Vec::new(),
            },
        );
        let totals = list.totals();
        assert_eq!(totals.excluded_by_agreement, 1);
        assert_eq!(totals.total(), 1);
        assert_eq!(totals.of(SkipReason::ExcludedByAgreement), 1);
        let (listed, more) = list.finish();
        assert_eq!(more, 0);
        assert_eq!(
            listed,
            [SkippedFile {
                repo: "acme/app".to_string(),
                path: "seeds/data.js".to_string(),
                reason: SkipReason::ExcludedByAgreement,
                bytes: Some(6_100_000),
            }]
        );
        assert_eq!(
            SkipReason::ExcludedByAgreement.label(),
            "excluded by agreement"
        );
        assert_eq!(
            serde_json::to_value(SkipReason::ExcludedByAgreement).unwrap(),
            "excluded_by_agreement"
        );
    }

    #[test]
    fn an_older_ledger_without_the_new_total_still_loads() {
        let old: SkippedTotals =
            serde_json::from_str(r#"{"oversize":2,"beyond_file_cap":1,"not_text":0}"#).unwrap();
        assert_eq!(old.excluded_by_agreement, 0);
        assert_eq!(old.total(), 3);
    }

    #[test]
    fn the_oversize_label_takes_its_number_from_the_read_limit() {
        assert_eq!(
            SkipReason::Oversize.label(),
            format!(
                "over the {} file size limit",
                crate::onboard::files::max_file_label()
            )
        );
    }
}

#[cfg(test)]
#[path = "scan_ledger/later_notes_tests.rs"]
mod later_notes_tests;
