//! The reviewer overlay (review-tree design section 5, amendments A1, A2b, A10 and A12).
//!
//! The sealed report is the engine's answer and never changes. What the reviewer did on top of it
//! (decisions, edits, findings added, sites merged or moved to another sub-group, findings put
//! back after the engine threw them out) is stored beside it and applied here, at read time and
//! at every export:
//!
//! ```text
//! ReviewedReport = apply_overlay(sealed, decisions, edits, added)
//! ```
//!
//! The overlay runs after the seal and before the release gate. Every exporter, the release gate
//! and the review screen's inspection fetch read the [`ReviewedReport`] and nothing else, so they
//! cannot disagree about which rows exist or what they say.
//!
//! # What it does, in order
//!
//! 1. A thrown-out finding the reviewer restored returns to the kept rows
//!    ([`crate::onboard::ScanReport::reinstate_restored`]), marked
//!    [`crate::engine_discard::ENGINE_RESTORED_CAPTURE`] and held until it is decided.
//! 2. Added findings join the rows with `provenance: reviewer` in `captures`.
//! 3. Edits are applied in the order they were written; the later edit on a field wins. An edit
//!    whose site is gone, or whose rule and snippet no longer match the fingerprint it was made
//!    against, is STALE: it is returned beside its old value and not applied (D10).
//! 4. A merge ([`DecisionState::MergedInto`]) marks the merged row with a pointer; the row stays.
//! 5. The review tree is rebuilt when a change could move a row, and a split moves sites to a
//!    sub-group of their own as a post-pass over the built tree.
//!
//! A row with an applied edit carries `reviewer_edited` and the ids of its edits in every export.
//! Those ids are the only trace of an edit in client output: the reason and the reviewer's name
//! stay internal.

use std::collections::{HashMap, HashSet};

use camerata_api_types::decisions::{
    effective_by_key, restored_keys, restored_undecided_keys, Decision, DecisionState,
};
use camerata_api_types::edits::{Edit, EditField};
use camerata_api_types::review::ReviewLevel;

mod raised;

use super::{client_prose, DispositionWire};
use crate::decisions::StoreDecisions;
use crate::edits::AddedFinding;
use crate::engine_discard::RestoredKeys;
use crate::onboard::{Finding, SealedReport};
use crate::release_gate::evidence::ReviewerDecisions;
use crate::review_tree::{NodeLevel, ReviewTree, TextSource, TreeNode};

/// The `captures` key holding the ids of the edits applied to a row, comma separated, in the
/// order they were applied. A bookkeeping key.
pub const REVIEWER_EDITED_CAPTURE: &str = "reviewer_edited";
/// The `captures` key listing which fields those edits changed (the fields' wire names, comma
/// separated). The exporters read it so a reviewer's severity, headline, detail, category or
/// fix type is not overwritten by a corpus template or a bound. A bookkeeping key.
pub const REVIEWER_FIELDS_CAPTURE: &str = "reviewer_edited_fields";
/// The reviewer's headline, when they edited it.
pub const REVIEWER_HEADLINE_CAPTURE: &str = "reviewer_headline";
/// The reviewer's detail, when they edited it.
pub const REVIEWER_DETAIL_CAPTURE: &str = "reviewer_detail";
/// The reason the reviewer gave when they changed the severity, empty when they gave none. A
/// bookkeeping key: it names no object.
pub const REVIEWER_SEVERITY_REASON_CAPTURE: &str = "reviewer_severity_reason";
/// The `captures` key that says who produced a row. A bookkeeping key.
pub const PROVENANCE_CAPTURE: &str = "provenance";
/// The [`PROVENANCE_CAPTURE`] value of a finding the reviewer added.
pub const REVIEWER_PROVENANCE: &str = "reviewer";
/// The `captures` key on a merged row: the site key of the row it was merged into.
pub const MERGED_INTO_CAPTURE: &str = "merged_into";
/// The `captures` key on a merged row: the client-facing pointer ("Merged into src/b.rs:20").
pub const MERGED_LABEL_CAPTURE: &str = "merged_into_label";

/// The answer of a check somebody has made, in the client's words: the note beside a severity it did
/// not have to change ([`ReviewedReport::with_checks`]).
pub const CHECKED_CAPTURE: &str = "checked_answer";

/// Every capture the overlay writes. Listed once so the engine's merge stages treat them as
/// bookkeeping (`ai_audit::BOOKKEEPING_CAPTURE_KEYS`) and the tests can check none leaks.
pub const OVERLAY_CAPTURE_KEYS: [&str; 11] = [
    REVIEWER_EDITED_CAPTURE,
    REVIEWER_FIELDS_CAPTURE,
    REVIEWER_HEADLINE_CAPTURE,
    REVIEWER_DETAIL_CAPTURE,
    PROVENANCE_CAPTURE,
    MERGED_INTO_CAPTURE,
    MERGED_LABEL_CAPTURE,
    crate::engine_discard::ENGINE_RESTORED_CAPTURE,
    super::unfold::UNFOLDED_FROM_CAPTURE,
    crate::conventions::CONVENTION_PLACE_CAPTURE,
    CHECKED_CAPTURE,
];

/// One edit that was applied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppliedEdit {
    pub id: String,
    pub key: String,
    pub field: EditField,
    /// The reviewer wrote a reason with the edit. The reason itself stays in the store.
    pub has_reason: bool,
}

/// One edit that was not applied because its site is gone or changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StaleEditNote {
    /// The edit, with `stale` set.
    pub edit: Edit,
    /// What the site's field holds now, so the reviewer can compare it with `edit.old`. Blank
    /// when the site is gone.
    pub current_value: String,
}

/// A finding the reviewer added whose site key an engine row now holds (a rerun found the same
/// place). The engine's row is shown; the reviewer's text is kept here, never dropped and never
/// applied silently, so the UI can offer to reapply it as edits or discard it.
#[derive(Debug, Clone, PartialEq)]
pub struct SupersededNote {
    /// The finding as the reviewer added it (headline, detail and fix in `finding`, and `reason`).
    pub added: AddedFinding,
    /// The site key of the engine row that took its key.
    pub engine_key: String,
}

/// One merge: the merged row, the row it points to and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeNote {
    pub key: String,
    pub target: String,
    pub reason: String,
}

/// The sealed report with the reviewer's overlay applied. The report inside is a COPY; the sealed
/// report it came from is unchanged.
#[derive(Debug, Clone)]
pub struct ReviewedReport {
    report: SealedReport,
    dispositions: HashMap<String, DispositionWire>,
    decided: StoreDecisions,
    records: Vec<Decision>,
    /// The record in force on each site key, as its place in `records`. Worked out once, with the
    /// records: the checks ask it for every row of the report, and the map costs all the records
    /// (#683).
    in_force: HashMap<String, usize>,
    /// The ids of the live records made on a Fix or a rule group.
    on_fixes: HashSet<String>,
    history: Vec<Decision>,
    applied: Vec<AppliedEdit>,
    stale: Vec<StaleEditNote>,
    /// The text each node field held in the reviewed tree before any node text edit: the model's
    /// text for a sealed node, the split's own text for a node a split made. A node text edit's
    /// `fingerprint_at_edit` is the hash of this text (review UI spec U4).
    base_node_texts: HashMap<(String, EditField), String>,
    superseded: Vec<SupersededNote>,
    merges: Vec<MergeNote>,
    /// How closely each row was reviewed, by site key (design 3B item 3). Computed in
    /// [`apply_overlay`] and nowhere else; a row with no entry is held for a ruling and cannot
    /// ship to a client.
    levels: HashMap<String, ReviewLevel>,
    /// Dispositions that came from an export request rather than the store (an older client
    /// while the store is empty). They answer the gate's question too.
    legacy: bool,
    /// The live rulings on the standard of rules with options this overlay was applied with.
    standards: Vec<camerata_api_types::decisions::StandardRuling>,
    /// What the Engine Check store holds about this run, attached by the caller that has the
    /// store ([`Self::with_engine_check`]). Nothing recorded holds nothing.
    engine_check: crate::engine_check::EngineCheckEvidence,
    /// The check that stands on each row, by site key ([`Self::with_checks`]).
    checks: HashMap<String, crate::checks::standing::RowCheck>,
    /// Every check of the project, for the ones that wait with a stale decision.
    all_checks: Vec<camerata_api_types::checks::record::CheckRecord>,
    /// The changes of a severity one check made on the rows of a group: nobody made them row by row.
    group_edits: HashSet<String>,
    /// What the reviewer decided about texts a client reads ([`Self::with_client_texts`]).
    client_texts: crate::client_wording::ClientTexts,
    /// What came of each rule, worked out on first use ([`Self::rule_outcomes`]).
    rule_outcomes: std::sync::OnceLock<super::rule_results::RuleOutcomes>,
}

impl ReviewedReport {
    /// What the package may say about each rule. Worked out once: every surface of an export
    /// reads this one answer.
    pub(crate) fn rule_outcomes(&self) -> &super::rule_results::RuleOutcomes {
        self.rule_outcomes.get_or_init(|| {
            super::rule_results::RuleOutcomes::of(self.report.as_scan_report(), &self.dispositions)
        })
    }

    /// The live rulings on a standard the overlay was applied with.
    pub fn standards(&self) -> &[camerata_api_types::decisions::StandardRuling] {
        &self.standards
    }

    /// The rows an export reads: the sealed set with the overlay applied.
    pub fn report(&self) -> &SealedReport {
        &self.report
    }

    /// This reviewed report with the text a run saved before PR 1123 in today's words
    /// ([`SealedReport::in_todays_words`]) and the places of the problems the AI names by its own
    /// numbers ([`crate::client_wording::put_problem_places`]). Decisions, edits and keys are
    /// unchanged, and so is every text the reviewer wrote.
    pub(crate) fn in_todays_words(&self) -> ReviewedReport {
        ReviewedReport {
            report: self.printed(),
            // The reasons it holds are text of the report, so it is worked out again.
            rule_outcomes: std::sync::OnceLock::new(),
            ..self.clone()
        }
    }

    /// The rows as an export prints their texts ([`Self::in_todays_words`]).
    pub(crate) fn printed(&self) -> SealedReport {
        self.report.in_todays_words().overlaid(|r| {
            crate::client_wording::put_problem_places(r, &self.client_texts);
            crate::client_wording::drop_engine_words(r);
        })
    }

    /// This report and `options` with the names a client knows its repositories by
    /// ([`super::repo_names`]). `None` when every repository is on GitHub, the common case. The
    /// decisions are filed under the keys of the rows, which keep the full name.
    pub(crate) fn with_client_repo_names(
        &self,
        options: &super::ReportOptions,
    ) -> anyhow::Result<Option<(ReviewedReport, super::ReportOptions)>> {
        use super::repo_names::{client_repo_name, has_other_names, renamed};
        if !has_other_names(&self.report) {
            return Ok(None);
        }
        let mut report = self.report.as_scan_report().clone();
        let paths = crate::client_wording::names_of_files(&report);
        for f in &mut report.findings {
            f.site_key = super::finding_key(f);
        }
        let named: crate::onboard::ScanReport = renamed(&report, &paths)?;
        let report = self.report.overlaid(|r| {
            *r = named;
            // The ledger's count of these rows is worked out and never saved.
            restate_not_reviewed_rows(r, &self.dispositions);
        });
        let options = super::ReportOptions {
            chosen_options: options
                .chosen_options
                .iter()
                .map(|(key, option)| (client_repo_name(key).to_string(), option.clone()))
                .collect(),
            ..options.clone()
        };
        let reviewed = ReviewedReport {
            report,
            standards: renamed(&self.standards, &paths)?,
            rule_outcomes: std::sync::OnceLock::new(),
            ..self.clone()
        };
        Ok(Some((reviewed, options)))
    }

    /// What the reviewer decided about texts that would sound like a certificate.
    pub(crate) fn client_texts(&self) -> &crate::client_wording::ClientTexts {
        &self.client_texts
    }

    /// This report with the texts the reviewer wrote for the client in place, and the ones they
    /// accepted remembered. Applied last: whatever rebuilds a text would undo it. The reasons of
    /// decisions are changed before the overlay ([`crate::client_wording::with_client_reasons`]).
    #[must_use]
    pub(crate) fn with_client_texts(mut self, records: &[crate::edits::ClientText]) -> Self {
        if records.is_empty() {
            return self;
        }
        let texts = crate::client_wording::ClientTexts::of(records);
        self.report =
            crate::client_wording::with_written_texts(&self.report, &self.printed(), &texts);
        self.rule_outcomes = std::sync::OnceLock::new();
        self.client_texts = texts;
        self
    }

    /// What the Engine Check store holds about this run: the release gate holds every site the
    /// Engine Check said No to until it is corrected.
    pub fn engine_check(&self) -> &crate::engine_check::EngineCheckEvidence {
        &self.engine_check
    }

    /// This report with the Engine Check's evidence attached. Every caller that holds the store
    /// attaches it before the gate or the read model looks at the report.
    #[must_use]
    pub fn with_engine_check(mut self, evidence: crate::engine_check::EngineCheckEvidence) -> Self {
        self.engine_check = evidence;
        self
    }

    /// This report with the export re-check's recorded holds marked on the rows they name
    /// ([`crate::export_recheck::mark_rows`]) and the review levels worked out again: a held row
    /// is not "engine verified". Every caller that holds the hold store applies it before the gate
    /// or the read model looks at the report, so the review screens, the export panel, the batch
    /// exclusion and the gate all see the same holds.
    #[must_use]
    pub fn with_recheck_holds(
        self,
        holds: &std::collections::BTreeMap<String, crate::export_recheck::HoldRecord>,
    ) -> Self {
        self.marked_with(holds, crate::export_recheck::mark_rows)
    }

    /// [`Self::with_recheck_holds`] for the export of an earlier inspection: the holds that export
    /// found, which no decision releases ([`crate::export_recheck::mark_rows_of_earlier`]).
    #[must_use]
    pub fn with_recheck_holds_of_earlier(
        self,
        holds: &std::collections::BTreeMap<String, crate::export_recheck::HoldRecord>,
    ) -> Self {
        self.marked_with(holds, crate::export_recheck::mark_rows_of_earlier)
    }

    fn marked_with(
        mut self,
        holds: &std::collections::BTreeMap<String, crate::export_recheck::HoldRecord>,
        mark: fn(
            &mut [Finding],
            &std::collections::BTreeMap<String, crate::export_recheck::HoldRecord>,
        ),
    ) -> Self {
        if holds.is_empty() {
            return self;
        }
        self.report = self.report.overlaid(|r| mark(&mut r.findings, holds));
        // Worked out from the rows, which change here.
        self.rule_outcomes = std::sync::OnceLock::new();
        self.levels = self.levels_now(self.legacy);
        self
    }

    /// How closely each row was reviewed, from what the report holds now.
    fn levels_now(&self, legacy: bool) -> HashMap<String, ReviewLevel> {
        let legacy = legacy.then_some(&self.dispositions);
        let report = self.report.as_scan_report();
        if self.group_edits.is_empty() {
            return compute_levels(report, &self.records, &self.applied, legacy);
        }
        let by_row: Vec<AppliedEdit> = self
            .applied
            .iter()
            .filter(|e| !self.group_edits.contains(&e.id))
            .cloned()
            .collect();
        compute_levels(report, &self.records, &by_row, legacy)
    }

    /// The checks `checks` of the project, each on the row it still says something of
    /// ([`crate::checks::standing`]).
    ///
    /// The severity a check set on a whole group is that group's decision: its rows keep the level a
    /// decision on the group gives them. An answer is the reason of the severity from then on, so the
    /// note that it depends on a check goes. It goes too when the answer ruled the finding out, and
    /// when a later decision closed the check: the severity depends on nothing then.
    #[must_use]
    pub fn with_checks(
        mut self,
        checks: &[camerata_api_types::checks::record::CheckRecord],
    ) -> Self {
        if checks.is_empty() {
            return self;
        }
        self.all_checks = checks.to_vec();
        self.checks = crate::checks::standing::of_rows(checks, |key| self.record_in_force(key));
        let answered: HashMap<String, String> = self
            .checks
            .values()
            .filter_map(|c| {
                let answer = c.answer().filter(|a| a.result.severity().is_some())?;
                Some((
                    c.record.key.clone(),
                    client_prose(&camerata_api_types::checks::checked(&answer.answer)),
                ))
            })
            .collect();
        let closed: std::collections::HashSet<&str> = checks
            .iter()
            .map(|c| c.key.as_str())
            .filter(|key| {
                self.checks
                    .get(*key)
                    .is_none_or(crate::checks::standing::RowCheck::rules_out)
            })
            .collect();
        if !answered.is_empty() || !closed.is_empty() {
            let depends = camerata_api_types::checks::SEVERITY_DEPENDS;
            self.report = self.report.overlaid(|r| {
                for f in &mut r.findings {
                    let reason = f.captures.get(REVIEWER_SEVERITY_REASON_CAPTURE);
                    if closed.contains(f.site_key.as_str()) && reason.is_some_and(|r| r == depends)
                    {
                        f.captures.remove(REVIEWER_SEVERITY_REASON_CAPTURE);
                    }
                    let Some(note) = answered.get(&f.site_key) else {
                        continue;
                    };
                    match f.captures.get_mut(REVIEWER_SEVERITY_REASON_CAPTURE) {
                        // Changed since for a reason of its own: that one stands.
                        Some(reason) if reason != depends => {}
                        Some(reason) => reason.clone_from(note),
                        None => {
                            f.captures.insert(CHECKED_CAPTURE.to_string(), note.clone());
                        }
                    }
                }
            });
            self.rule_outcomes = std::sync::OnceLock::new();
        }
        self.group_edits = checks
            .iter()
            .filter(|c| c.group.is_some())
            .flat_map(|c| {
                let answers = c.answers_given.iter().filter_map(|a| a.parts.as_ref());
                c.parts.iter().chain(answers)
            })
            .filter_map(|parts| parts.edit.clone())
            .collect();
        if !self.group_edits.is_empty() {
            self.levels = self.levels_now(self.legacy);
        }
        self
    }

    /// The check that stands on the row `key`.
    pub fn check_on(&self, key: &str) -> Option<&crate::checks::standing::RowCheck> {
        self.checks.get(key)
    }

    /// The check that waits with the stale decision `decision`.
    pub fn check_waiting_with(
        &self,
        decision: &str,
    ) -> Option<&camerata_api_types::checks::record::CheckRecord> {
        crate::checks::standing::waiting_with(&self.all_checks, decision)
    }

    /// The open check of `f`, as the client's files print it.
    pub fn open_check(&self, f: &Finding) -> Option<&crate::checks::standing::RowCheck> {
        self.check_on(&f.site_key).filter(|c| c.is_open())
    }

    /// The reviewer's decisions as the exporters read them, by site key.
    pub fn dispositions(&self) -> &HashMap<String, DispositionWire> {
        &self.dispositions
    }

    /// The live decision records the overlay was applied with (revoked ones are left out).
    pub fn records(&self) -> &[Decision] {
        &self.records
    }

    /// The record in force on the site `key` ([`effective_by_key`] of [`Self::records`]).
    pub(crate) fn record_in_force(&self, key: &str) -> Option<&Decision> {
        self.in_force.get(key).map(|&at| &self.records[at])
    }

    /// Whether `id` is a live record made on a Fix or a rule group.
    pub(crate) fn is_decision_on_a_fix(&self, id: &str) -> bool {
        self.on_fixes.contains(id)
    }

    /// Every decision record the overlay was given, revoked ones included. The release gate
    /// reads it to tell a site whose record was undone from a site that never had one.
    pub fn all_records(&self) -> &[Decision] {
        &self.history
    }

    /// The edits that were applied, in the order they were applied.
    pub fn applied_edits(&self) -> &[AppliedEdit] {
        &self.applied
    }

    /// The edits that were NOT applied because their site is gone or changed.
    pub fn stale_edits(&self) -> &[StaleEditNote] {
        &self.stale
    }

    /// The base text a tree node field held in the reviewed tree before any node text edit: the
    /// model's text for a sealed node, the split's own text for a node a split made. `None` when
    /// the reviewed tree has no such node.
    pub fn node_base_text(&self, key: &str, field: EditField) -> Option<&str> {
        self.base_node_texts
            .get(&(key.to_string(), field))
            .map(String::as_str)
    }

    /// The reviewer-added findings an engine row took the key of. Not in the rows; kept here.
    pub fn superseded(&self) -> &[SupersededNote] {
        &self.superseded
    }

    /// The merges applied.
    pub fn merges(&self) -> &[MergeNote] {
        &self.merges
    }

    /// How closely `f` was reviewed. `None` for a row held for a ruling it has not had (evidence
    /// not verified, junk text, put back by the reviewer): such a row is not `engine_verified`
    /// and nobody has reviewed it, so the claim is not made, and the release gate refuses it
    /// until it is decided.
    pub fn review_level(&self, f: &Finding) -> Option<&ReviewLevel> {
        self.levels.get(&f.site_key)
    }

    /// The overlay of nothing: the sealed rows with `dispositions` as the decisions. The one
    /// way a caller that holds no stores (the headless `camerata inspect`, the sample generator,
    /// a test) goes through the overlay.
    pub fn unreviewed(
        sealed: &SealedReport,
        dispositions: &HashMap<String, DispositionWire>,
    ) -> Self {
        apply_overlay(sealed, &[], &[], &[]).with_legacy_dispositions(dispositions.clone())
    }

    /// This report with `dispositions` (an older client's export request) as the decisions. Used
    /// only while the decision store holds no record for the project.
    #[must_use]
    pub fn with_legacy_dispositions(self, dispositions: HashMap<String, DispositionWire>) -> Self {
        self.with_legacy(dispositions, true)
    }

    fn with_legacy(mut self, dispositions: HashMap<String, DispositionWire>, unfold: bool) -> Self {
        self.dispositions = dispositions;
        // Worked out from the decisions and the rows, which both change here.
        self.rule_outcomes = std::sync::OnceLock::new();
        self.legacy = true;
        // An older client's rulings unfold the places they leave open, like the store's.
        let ruled_out: HashSet<String> = self
            .dispositions
            .iter()
            .filter(|(_, d)| d.state == "FalsePositive")
            .map(|(key, _)| key.clone())
            .collect();
        if unfold && !ruled_out.is_empty() {
            self.report = self.report.overlaid(|r| {
                let unfolded = super::unfold::unfold_ruled_out(r, &|f| {
                    ruled_out
                        .contains(&super::finding_key(f))
                        .then_some(super::unfold::RuledOut::Legacy)
                });
                if unfolded > 0 {
                    r.attach_tree();
                }
            });
        }
        // #937: these rulings are the decisions now, so the Not reviewed rows about findings from
        // another check count the rows they leave. Copied only when the report has such a row.
        if carries_not_reviewed_rows(&self.report) {
            let dispositions = &self.dispositions;
            self.report = self
                .report
                .overlaid(|r| restate_not_reviewed_rows(r, dispositions));
        }
        // The levels are worked out again here, in this module, with the older client's decisions
        // among the evidence of who looked at what.
        self.levels = self.levels_now(true);
        self
    }
}

impl ReviewerDecisions for ReviewedReport {
    fn has_decision(&self, finding: &Finding) -> bool {
        self.decided.has_decision(finding)
            || (self.legacy && self.dispositions.has_decision(finding))
    }

    fn has_decision_since(&self, finding: &Finding, since: &str) -> bool {
        self.decided.has_decision_since(finding, since)
            || (self.legacy && self.dispositions.has_decision_since(finding, since))
    }
}

/// The sealed report with the escalation line marked again from the project's CURRENT settings,
/// over the stored candidates: no model call, no candidate added or dropped. The budget, the
/// candidates' marks and the rows' escalation columns are rewritten on the copy
/// ([`crate::review_tree::ReviewTree::re_mark`]); the stored inspection is untouched.
///
/// This is THE place the line moves. The review screens, every export of the app and the command
/// line's export and recheck pass the report through it (`review_of`, `reviewed_for_export`,
/// `release_product_export`, before [`apply_overlay`]), so the queue the reviewer works from and
/// the escalations, review levels and PDF a client receives are marked by the same line.
///
/// `rules` are the rules the inspection ran with, which the line needs to read an uncited
/// AI finding or a missing fix as a hold; without them only the hold a row carries by itself is
/// read. With them every row first gets the severity its rule allows, so a row the reviewer put
/// back, or a report saved by an older build, is marked at the severity the package will show. A
/// report with no tree has no line to mark.
pub fn re_mark_line(
    sealed: &SealedReport,
    settings: &camerata_api_types::project::ReviewSettings,
    rules: Option<&camerata_rules::RuleSet>,
) -> SealedReport {
    sealed.overlaid(|report| {
        let code_lines = report.code_lines;
        let test_file_count = report.test_file_count;
        let settled = crate::severity_bounds::settle::settle_rows(&mut report.findings, rules);
        if settled && report.tree.is_some() {
            report.attach_tree();
        }
        let Some(tree) = report.tree.as_mut() else {
            return;
        };
        let counted_lines = Some(tree.budget.counted_lines)
            .filter(|n| *n > 0)
            .unwrap_or(code_lines);
        tree.re_mark_with(
            &crate::review_tree::RankSettings {
                rate_per_kloc: settings.escalation_rate_per_kloc,
                floor: settings.escalation_floor,
                counted_lines,
                over_budget_reasons: settings.over_budget_reasons.clone(),
            },
            &mut report.findings,
            super::HoldContext {
                corpus: rules,
                test_file_count,
            },
        );
        // The ledger's over-budget set is the one the line is marked with now, so the rows it
        // counts as risen on a hold alone (`derived_from_tree`) are counted under the same set
        // the marks were made with, and not the set the scan recorded.
        if let Some(mut block) = report.ledger.escalation().cloned() {
            block.over_budget_reasons = settings
                .over_budget_reasons
                .iter()
                .map(|r| r.as_str().to_string())
                .collect();
            block.over_budget_set_recorded = true;
            report.ledger.record_escalation(block);
        }
    })
}

/// Apply the reviewer's overlay to a sealed report (design 5.1). `decisions` may include revoked
/// records; they are ignored. `edits` may include discarded ones; they are ignored. The sealed
/// report is not changed.
pub fn apply_overlay(
    sealed: &SealedReport,
    decisions: &[Decision],
    edits: &[Edit],
    added: &[AddedFinding],
) -> ReviewedReport {
    apply_overlay_with_standards(sealed, decisions, edits, added, &[])
}

/// [`apply_overlay`] with the reviewer's rulings on the standard of rules with options (convention
/// model design 2026-11-20, section 5). `standards` are the rulings of THIS inspection, the
/// withdrawn ones too ([`crate::conventions::rulings_ever_for_run`]): those are not applied, they
/// only say what the rows were before. A ruling never applies to another inspection. Only a rule
/// that has a ruling is touched, so an inspection nobody ruled on is unchanged.
pub fn apply_overlay_with_standards(
    sealed: &SealedReport,
    decisions: &[Decision],
    edits: &[Edit],
    added: &[AddedFinding],
    standards: &[camerata_api_types::decisions::StandardRuling],
) -> ReviewedReport {
    apply_overlay_under_rules(sealed, decisions, edits, added, standards, None)
}

/// [`apply_overlay_with_standards`] with the rules the inspection ran with. What the overlay
/// itself changes (a row split out of a ruled out one, a departure row a ruling made, a row whose
/// rule the reviewer changed) then gets the severity its rule allows here, so the table shows what
/// the package will show. A severity the reviewer set is never moved.
pub fn apply_overlay_under_rules(
    sealed: &SealedReport,
    decisions: &[Decision],
    edits: &[Edit],
    added: &[AddedFinding],
    standards: &[camerata_api_types::decisions::StandardRuling],
    rules: Option<&camerata_rules::RuleSet>,
) -> ReviewedReport {
    let records: Vec<Decision> = decisions
        .iter()
        .filter(|d| d.is_active())
        .cloned()
        .collect();
    let restored = RestoredKeys::from_keys(restored_keys(&records));
    let every_edit = edits;
    let edits: Vec<&Edit> = edits.iter().filter(|e| e.is_active()).collect();
    // A summary edit is about a tree node and not a row; it is applied to the tree below.
    let (summary_edits, edits): (Vec<&Edit>, Vec<&Edit>) =
        edits.into_iter().partition(|e| e.field.is_node_scope());

    let mut applied: Vec<AppliedEdit> = Vec::new();
    let mut stale: Vec<StaleEditNote> = Vec::new();
    let mut merges: Vec<MergeNote> = Vec::new();
    let mut superseded: Vec<SupersededNote> = Vec::new();
    let mut base_node_texts: HashMap<(String, EditField), String> = HashMap::new();
    let dispositions = crate::decisions::wire_dispositions(&records);

    let report = sealed.overlaid(|r| {
        let reinstated = r.reinstate_restored(&restored);
        // A row a rerun brought back (never thrown out this time) is still the reviewer's
        // restore: it carries the mark that holds it until it is decided.
        for f in r.findings.iter_mut().filter(|f| restored.covers(f)) {
            f.captures
                .entry(crate::engine_discard::ENGINE_RESTORED_CAPTURE.to_string())
                .or_insert_with(|| "restored by the reviewer".to_string());
        }
        // The reviewer's rulings on a standard: the departure rows and information rows they ask
        // for are made before the reviewer's own findings, so a key is never taken twice.
        let mut raises = raised::Raises::new(r, every_edit, standards);
        let mut conventions = std::mem::take(&mut r.conventions);
        let set_aside = r.discarded.clone();
        let ruled = crate::conventions::resolve_with_discarded(
            &mut r.findings,
            &mut conventions,
            standards,
            &set_aside,
        );
        r.conventions = conventions;
        let (added_rows, taken) = add_findings(&mut r.findings, added);
        superseded = taken;
        // A ruling on a row does not rule out the places of other rules it carries: each becomes
        // a row of its own, held, before edits and merges so a reviewer can work on it.
        // A record that says what it is about rules out that and nothing else (False positive or
        // Ignored); a record from before the field existed is read as it always was (False
        // positive only, every carried rule unfolded).
        let ruled_out: HashMap<String, super::unfold::RuledOut> = effective_by_key(&records)
            .into_iter()
            .filter_map(|(key, d)| {
                use super::unfold::RuledOut;
                use camerata_api_types::decisions::RulingScope;
                let mode = match (&d.state, d.ruling_scope) {
                    (DecisionState::FalsePositive, None) => RuledOut::Legacy,
                    (
                        DecisionState::FalsePositive | DecisionState::Ignored,
                        Some(RulingScope::ThisRule),
                    ) => RuledOut::ThisRule,
                    (
                        DecisionState::FalsePositive | DecisionState::Ignored,
                        Some(RulingScope::WholePlace),
                    ) => RuledOut::WholePlace,
                    _ => return None,
                };
                Some((key.to_string(), mode))
            })
            .collect();
        let unfolded =
            super::unfold::unfold_ruled_out(r, &|f| ruled_out.get(&super::finding_key(f)).copied());

        raises.before_the_edits(&r.findings);
        let outcome = apply_edits(&mut r.findings, &edits);
        applied = outcome.applied;
        stale = outcome.stale;
        // After the edits, so a severity the reviewer set is known as theirs.
        let settled = crate::severity_bounds::settle::settle_rows(&mut r.findings, rules);
        // A decision made on a group before this work raised a row did not show it that severe.
        raises.mark(&mut r.findings, rules);
        let multi_repo = r.repos.len() > 1;
        merges = mark_merges(&mut r.findings, &records, multi_repo);

        // The tree is rebuilt only when a change could have moved a row: building it again for
        // an overlay of nothing would change a report the reviewer never touched.
        let settled = settled && r.tree.is_some();
        if reinstated > 0
            || added_rows > 0
            || unfolded > 0
            || outcome.moves_rows
            || ruled.changed
            || settled
        {
            r.attach_tree();
        }
        if !outcome.splits.is_empty() {
            if let Some(tree) = r.tree.as_mut() {
                apply_splits(tree, &mut r.findings, &outcome.splits);
                // A split moves rows between sub-groups, so the Fixes are worked out again from
                // the tree as it now stands.
                let block = tree.refresh_fixes(&r.findings);
                r.ledger.record_fix_merge(block);
                let places = tree.refresh_places(&r.findings);
                r.ledger.record_place_merge(places);
            }
        }
        // A tree stored before the split by repository (#612) holds a Fix over several repositories.
        // The Fixes are worked out again here, so the app (which reads this overlay) and the export
        // agree: one Fix for each repository.
        if let Some(tree) = r.tree.as_mut() {
            if tree.fixes_span_repos() {
                let block = tree.refresh_fixes(&r.findings);
                r.ledger.record_fix_merge(block);
                let places = tree.refresh_places(&r.findings);
                r.ledger.record_place_merge(places);
            }
        }
        // A tree sealed before the per-rule key of a whole-file place stores places the rows no
        // longer give. They are worked out again, so the cockpit (which reads the stored places)
        // and the export (which counts by the one place rule) agree.
        if let Some(tree) = r.tree.as_mut() {
            if tree.places_are_stale(&r.findings) {
                let block = tree.refresh_places(&r.findings);
                r.ledger.record_place_merge(block);
            }
        }
        // The reviewer's node summaries replace the model's, after the tree is in its final
        // shape (a rebuild or a split would otherwise carry the model's text over them). The base
        // text is the tree's text before any node text edit.
        base_node_texts = r.tree.as_ref().map_or_else(HashMap::new, node_base_texts);
        if !summary_edits.is_empty() {
            let (done, old) =
                apply_summary_edits(r.tree.as_mut(), &summary_edits, &base_node_texts);
            applied.extend(done);
            stale.extend(old);
        }
        // The ledger's escalation block is worked out again from the tree being exported, not
        // copied from what stage 2 recorded: a row thrown out after stage 2 is no longer one of
        // the escalations (wave 5 follow-up).
        if let (Some(block), Some(tree)) = (r.ledger.escalation().cloned(), r.tree.as_ref()) {
            let derived = block.derived_from_tree(tree, &r.findings);
            r.ledger.record_escalation(derived);
        }
        // #937: last, once every row is in its final place, the Not reviewed rows about findings
        // from another check count the rows the export reads.
        restate_not_reviewed_rows(r, &dispositions);
    });

    let levels = compute_levels(report.as_scan_report(), &records, &applied, None);
    let place_of: HashMap<*const Decision, usize> = records
        .iter()
        .enumerate()
        .map(|(at, d)| (std::ptr::from_ref(d), at))
        .collect();
    let in_force = effective_by_key(&records)
        .into_iter()
        .map(|(key, d)| (key.to_string(), place_of[&std::ptr::from_ref(d)]))
        .collect();
    let on_fixes = records
        .iter()
        .filter(|d| {
            d.is_active()
                && matches!(&d.scope, camerata_api_types::decisions::Scope::Node(node)
                    if crate::release_gate::needs_decision::is_fix_scope(node))
        })
        .map(|d| d.id.clone())
        .collect();
    ReviewedReport {
        report,
        dispositions,
        decided: StoreDecisions::from_records(&records),
        records,
        in_force,
        on_fixes,
        history: decisions.to_vec(),
        applied,
        stale,
        base_node_texts,
        superseded,
        merges,
        levels,
        legacy: false,
        standards: standards
            .iter()
            .filter(|r| r.is_active())
            .cloned()
            .collect(),
        engine_check: crate::engine_check::EngineCheckEvidence::default(),
        checks: HashMap::new(),
        all_checks: Vec::new(),
        group_edits: HashSet::new(),
        client_texts: crate::client_wording::ClientTexts::default(),
        rule_outcomes: std::sync::OnceLock::new(),
    }
}

// ── the Not reviewed rows (#937) ──────────────────────────────────────────────────────────

/// Write the Not reviewed rows about findings from another check again from the rows `r` holds,
/// leaving out every row `dispositions` rules out (False positive: the rows the counts call ruled
/// out). See [`crate::onboard::ScanReport::restate_not_reviewed_rows`].
fn restate_not_reviewed_rows(
    r: &mut crate::onboard::ScanReport,
    dispositions: &HashMap<String, DispositionWire>,
) {
    r.restate_not_reviewed_rows(&|f| !is_ruled_out(dispositions, f));
}

/// Whether `dispositions` rule `f` out: the same reading as the export's rows (`is_fp`).
fn is_ruled_out(dispositions: &HashMap<String, DispositionWire>, f: &Finding) -> bool {
    dispositions
        .get(&super::finding_key(f))
        .is_some_and(|d| d.state == "FalsePositive")
}

/// Whether any Not reviewed row about findings from another check is on `report`, in the ledger
/// or in a pass disclosure.
fn carries_not_reviewed_rows(report: &SealedReport) -> bool {
    use camerata_api_types::not_checked::is_not_reviewed_row;
    report
        .ledger
        .rules()
        .any(|e| e.skip_reason.as_deref().is_some_and(is_not_reviewed_row))
        || report.failed_passes.iter().any(|f| {
            f.reason
                .split_once(": ")
                .is_some_and(|(_, text)| is_not_reviewed_row(text))
        })
}

// ── how closely each row was reviewed ─────────────────────────────────────────────────────

/// The review level of every row (design 3B item 3), the ONE place it is worked out.
///
/// - [`ReviewLevel::PersonallyReviewed`]: a site-scope decision, an applied edit, or a decision of
///   any kind on a row the group reviewer escalated.
/// - [`ReviewLevel::ReviewedAsPattern`]: a decision the row inherited from a tree node; the node
///   is the one the reviewer decided.
/// - [`ReviewLevel::EngineVerified`]: no decision, and nothing holds the row.
///
/// A row held for a ruling it has not had (evidence not verified, junk text, put back by the
/// reviewer) has no level: it is not engine verified, and nobody has reviewed it. `legacy` is an
/// older client's dispositions; each is a site-scope ruling.
fn compute_levels(
    report: &crate::onboard::ScanReport,
    records: &[Decision],
    applied: &[AppliedEdit],
    legacy: Option<&HashMap<String, DispositionWire>>,
) -> HashMap<String, ReviewLevel> {
    use camerata_api_types::decisions::Scope;
    use camerata_api_types::review::EscalationState;

    let effective = effective_by_key(records);
    let node_of: HashMap<&str, &str> = records
        .iter()
        .filter_map(|d| match &d.scope {
            Scope::Node(node) => Some((d.id.as_str(), node.as_str())),
            Scope::Site => None,
        })
        .collect();
    let edited: HashSet<&str> = applied.iter().map(|e| e.key.as_str()).collect();
    let mut out = HashMap::with_capacity(report.findings.len());
    for f in &report.findings {
        let key = f.site_key.as_str();
        let record = effective.get(key).copied();
        let legacy_decided = legacy.is_some_and(|d| d.has_decision(f));
        let level = if let Some(parent) = record.and_then(|d| d.inherited_from.as_deref()) {
            let escalated = f.review.escalation_state == EscalationState::Escalated;
            if escalated || edited.contains(key) {
                Some(ReviewLevel::PersonallyReviewed)
            } else {
                match node_of.get(parent) {
                    Some(node) => {
                        // A decision made on a Fix before it was split by repository (#612) is
                        // the pattern of the Fix the row is in now.
                        let now = report
                            .tree
                            .as_ref()
                            .filter(|t| t.is_split_origin(node))
                            .zip(f.group_path.get(2))
                            .and_then(|(t, sub)| t.fix_of_row(sub, &f.repo))
                            .map(|fx| fx.node_id());
                        Some(ReviewLevel::ReviewedAsPattern(
                            now.unwrap_or_else(|| (*node).to_string()),
                        ))
                    }
                    // An inherited record whose node record is missing is not a pattern the
                    // reviewer decided: the release gate reports it. The site still has a ruling.
                    None => Some(ReviewLevel::PersonallyReviewed),
                }
            }
        } else if record.is_some() || legacy_decided || edited.contains(key) {
            Some(ReviewLevel::PersonallyReviewed)
        } else if is_held_for_a_ruling(f) {
            None
        } else {
            Some(ReviewLevel::EngineVerified)
        };
        if let Some(level) = level {
            out.insert(f.site_key.clone(), level);
        }
    }
    out
}

/// Whether a mark on the row holds it until the reviewer rules on it.
fn is_held_for_a_ruling(f: &Finding) -> bool {
    [
        crate::onboard::evidence_check::EVIDENCE_UNVERIFIED_CAPTURE,
        crate::junk_finding::JUNK_CONTENT_CAPTURE,
        crate::engine_discard::ENGINE_RESTORED_CAPTURE,
        super::unfold::UNFOLDED_FROM_CAPTURE,
    ]
    .iter()
    .any(|capture| f.captures.contains_key(*capture))
}

// ── added findings ────────────────────────────────────────────────────────────────────────

/// Add the reviewer's findings to `rows`. A finding whose key a row already has (the engine
/// found it too, since, or it was added twice) is not added again; the engine's case is returned
/// as a [`SupersededNote`] so nothing the reviewer wrote is lost. A finding with no key yet gets
/// the normal one. Returns how many were added and the superseded ones.
fn add_findings(rows: &mut Vec<Finding>, added: &[AddedFinding]) -> (usize, Vec<SupersededNote>) {
    let engine: HashSet<String> = rows.iter().map(|f| f.site_key.clone()).collect();
    let mut have = engine.clone();
    let mut count = 0;
    let mut superseded = Vec::new();
    for a in added {
        let mut f = a.finding.clone();
        f.captures.insert(
            PROVENANCE_CAPTURE.to_string(),
            REVIEWER_PROVENANCE.to_string(),
        );
        if f.site_key.is_empty() {
            f.site_key = free_site_key(&f, &have);
        } else if have.contains(&f.site_key) {
            // An engine row took the key (a rerun found the same place): the engine's row is
            // shown and the reviewer's finding is reported beside it, never dropped. A finding
            // added twice is only a duplicate.
            if engine.contains(&f.site_key) {
                superseded.push(SupersededNote {
                    engine_key: f.site_key.clone(),
                    added: a.clone(),
                });
            }
            continue;
        }
        f.group_path.clear();
        have.insert(f.site_key.clone());
        rows.push(f);
        count += 1;
    }
    (count, superseded)
}

/// The first site key for `f` (lowest ordinal) that is not in `taken`.
fn free_site_key(f: &Finding, taken: &HashSet<String>) -> String {
    (0..)
        .map(|ordinal| {
            camerata_api_types::site_key::site_key(
                &f.repo, &f.path, &f.rule_id, &f.snippet, ordinal,
            )
        })
        .find(|k| !taken.contains(k))
        .unwrap_or_default()
}

/// The site key a finding added to a report holding `rows` gets: the normal key, with the lowest
/// ordinal no row has. Used when the finding is added, so its key is stable from then on.
pub fn key_for_added(rows: &[Finding], f: &Finding) -> String {
    let taken: HashSet<String> = rows.iter().map(|r| r.site_key.clone()).collect();
    free_site_key(f, &taken)
}

// ── edits ─────────────────────────────────────────────────────────────────────────────────

/// One site moved to a sub-group by a Subgroup edit.
#[derive(Debug, Clone)]
struct SplitMove {
    key: String,
    /// The name as the reviewer typed it: the group's id is made from it.
    typed: String,
    /// The name as the client's files print it.
    label: String,
}

struct EditOutcome {
    applied: Vec<AppliedEdit>,
    stale: Vec<StaleEditNote>,
    splits: Vec<SplitMove>,
    /// An applied edit changed what decides a row's place in the tree.
    moves_rows: bool,
}

fn apply_edits(rows: &mut [Finding], edits: &[&Edit]) -> EditOutcome {
    let index: HashMap<String, usize> = rows
        .iter()
        .enumerate()
        .map(|(i, f)| (f.site_key.clone(), i))
        .collect();
    // The fingerprint an edit was made against is the SEALED row's, so it is taken before any
    // edit changes the rule.
    let sealed_fp: Vec<String> = rows
        .iter()
        .map(|f| camerata_api_types::fingerprint::fingerprint(&f.rule_id, &f.snippet))
        .collect();

    let mut out = EditOutcome {
        applied: Vec::new(),
        stale: Vec::new(),
        splits: Vec::new(),
        moves_rows: false,
    };
    let mut ids: HashMap<usize, Vec<String>> = HashMap::new();
    let mut fields: HashMap<usize, Vec<&'static str>> = HashMap::new();
    // Only an edit applied here may leave the marks that say a row was edited: the release gate
    // reads them as the reviewer's decision, so a mark a sealed row already carries (forged, or
    // copied from another row by a merge) must never count.
    for f in rows.iter_mut() {
        f.captures.remove(REVIEWER_EDITED_CAPTURE);
        f.captures.remove(REVIEWER_FIELDS_CAPTURE);
        f.captures.remove(REVIEWER_SEVERITY_REASON_CAPTURE);
        f.captures.remove(CHECKED_CAPTURE);
    }

    for e in edits {
        let hit = index
            .get(&e.key)
            .copied()
            .filter(|&i| sealed_fp[i] == e.fingerprint_at_edit);
        let Some(i) = hit else {
            let mut edit = (*e).clone();
            edit.stale = true;
            out.stale.push(StaleEditNote {
                current_value: index
                    .get(&e.key)
                    .map(|&i| current_value(&rows[i], e.field))
                    .unwrap_or_default(),
                edit,
            });
            continue;
        };
        let f = &mut rows[i];
        match e.field {
            EditField::Subgroup => {
                // The name is printed in the client's files. The store keeps what was typed.
                let label = client_prose(e.new.trim());
                // A name of nothing but a dash, saved before it was refused: the place stays
                // where it is, or the package would print a Fix without a name.
                if label.trim().is_empty() {
                    continue;
                }
                out.splits.push(SplitMove {
                    key: e.key.clone(),
                    typed: e.new.clone(),
                    label,
                });
            }
            field => {
                apply_field(f, field, &e.new);
                if matches!(field, EditField::RuleId | EditField::Category) {
                    out.moves_rows = true;
                    f.group_path.clear();
                    f.group_role = crate::review_tree::GroupRole::Primary;
                }
                if matches!(field, EditField::Severity | EditField::Kind) {
                    out.moves_rows = true;
                }
                if field == EditField::Severity {
                    // The later edit's reason stands, also when it is none.
                    f.captures.insert(
                        REVIEWER_SEVERITY_REASON_CAPTURE.to_string(),
                        client_prose(e.reason.trim()),
                    );
                }
            }
        }
        ids.entry(i).or_default().push(e.id.clone());
        let list = fields.entry(i).or_default();
        if !list.contains(&e.field.wire_name()) {
            list.push(e.field.wire_name());
        }
        out.applied.push(AppliedEdit {
            id: e.id.clone(),
            key: e.key.clone(),
            field: e.field,
            has_reason: !e.reason.trim().is_empty(),
        });
    }
    for (i, edit_ids) in ids {
        let f = &mut rows[i];
        f.captures
            .insert(REVIEWER_EDITED_CAPTURE.to_string(), edit_ids.join(","));
        f.captures.insert(
            REVIEWER_FIELDS_CAPTURE.to_string(),
            fields.remove(&i).unwrap_or_default().join(","),
        );
    }
    out
}

/// The base text of every node field in `tree`: the text the tree holds before any node text edit.
fn node_base_texts(tree: &ReviewTree) -> HashMap<(String, EditField), String> {
    tree.nodes
        .iter()
        .flat_map(|n| {
            [
                (EditField::Summary, n.summary.clone()),
                (EditField::WhyBusiness, n.why_business.clone()),
                (EditField::WhyTechnical, n.why_technical.clone()),
            ]
            .into_iter()
            .map(|(field, text)| ((n.id.clone(), field), text.unwrap_or_default()))
            .collect::<Vec<_>>()
        })
        .collect()
}

/// The fingerprint a node text edit is made against: the hash of the base text of the node field
/// in the reviewed tree before any node text edit (review UI spec U4): the model's text for a
/// sealed node, the split's own text for a node a split made. A rerun that writes a different
/// summary for the node changes it, so the edit loads as stale like any other.
pub fn summary_fingerprint(text: &str) -> String {
    camerata_api_types::fingerprint::fingerprint("node-summary", text)
}

/// Apply the reviewer's node text edits to the tree (spec U4). An edit applies only while the base
/// text of its node field hashes to its `fingerprint_at_edit`: the text the reviewed tree held
/// before any node text edit (the model's text for a sealed node, the split's own text for a node
/// a split made). A rerun that wrote a different summary leaves it stale, shown beside the base
/// text and not applied. Edits are applied in the order written and the later one wins; each is
/// judged against that base text, so an earlier edit never makes a later one stale.
fn apply_summary_edits(
    tree: Option<&mut ReviewTree>,
    edits: &[&Edit],
    base: &HashMap<(String, EditField), String>,
) -> (Vec<AppliedEdit>, Vec<StaleEditNote>) {
    let mut applied = Vec::new();
    let mut stale = Vec::new();
    let Some(tree) = tree else {
        // No tree, no node: every summary edit is stale.
        for e in edits {
            let mut edit = (*e).clone();
            edit.stale = true;
            stale.push(StaleEditNote {
                edit,
                current_value: String::new(),
            });
        }
        return (applied, stale);
    };
    for e in edits {
        let current = base.get(&(e.key.clone(), e.field));
        let matches =
            current.is_some_and(|text| summary_fingerprint(text) == e.fingerprint_at_edit);
        if !matches {
            let mut edit = (*e).clone();
            edit.stale = true;
            stale.push(StaleEditNote {
                edit,
                current_value: current.cloned().unwrap_or_default(),
            });
            continue;
        }
        if let Some(node) = tree.nodes.iter_mut().find(|n| n.id == e.key) {
            let new = Some(e.new.trim().to_string());
            // The client reasons are client text: cleaned like the site business edit.
            let client = || Some(client_prose(e.new.trim()));
            match e.field {
                EditField::WhyBusiness => node.why_business = client(),
                EditField::WhyTechnical => node.why_technical = client(),
                _ => {
                    node.summary = new;
                    node.summary_source = TextSource::Reviewer;
                }
            }
            applied.push(AppliedEdit {
                id: e.id.clone(),
                key: e.key.clone(),
                field: e.field,
                has_reason: !e.reason.trim().is_empty(),
            });
        }
    }
    (applied, stale)
}

/// What `field` holds on `f` now, in the text an edit's `old` and `new` use.
pub fn current_value(f: &Finding, field: EditField) -> String {
    match field {
        EditField::Headline => crate::ai_audit::finding_headline(f),
        EditField::Detail => split_detail(&f.detail).1.to_string(),
        EditField::Fix => f.fix_specific.clone().unwrap_or_default(),
        EditField::FixType => {
            if f.captures
                .get(super::FIX_SOURCE_CAPTURE)
                .is_some_and(|v| v == super::STANDARD_FIX)
                || f.fix_specific.is_none()
            {
                super::STANDARD_FIX_LABEL.to_string()
            } else {
                super::TAILORED_FIX_LABEL.to_string()
            }
        }
        EditField::Severity => f.severity.clone(),
        EditField::RuleId => f.rule_id.clone(),
        EditField::Kind => serde_json::to_string(&f.kind).unwrap_or_default(),
        EditField::Category => f.category.clone().unwrap_or_default(),
        EditField::Subgroup => f.group_path.get(2).cloned().unwrap_or_default(),
        // A node's texts belong to a tree node, not to a row.
        EditField::Summary | EditField::WhyBusiness | EditField::WhyTechnical => String::new(),
        EditField::Business => f
            .captures
            .get(crate::ai_audit::agent_finder::reply::FINDER_BUSINESS_CAPTURE)
            .cloned()
            .unwrap_or_default(),
    }
}

/// The title and the explanation of a detail (the text before and after the headline separator;
/// a detail with no separator is all explanation).
fn split_detail(detail: &str) -> (&str, &str) {
    match detail.split_once(crate::ai_audit::HEADLINE_SEP) {
        Some((title, body)) => (title, body),
        None => ("", detail),
    }
}

fn apply_field(f: &mut Finding, field: EditField, new: &str) {
    let new = new.trim();
    match field {
        EditField::Headline => {
            let title = new.replace(crate::ai_audit::HEADLINE_SEP, " - ");
            let body = split_detail(&f.detail).1.to_string();
            f.detail = format!("{title}{}{body}", crate::ai_audit::HEADLINE_SEP);
            f.captures
                .insert(REVIEWER_HEADLINE_CAPTURE.to_string(), title);
        }
        EditField::Detail => {
            let title = split_detail(&f.detail).0.to_string();
            f.detail = if title.is_empty() {
                new.to_string()
            } else {
                format!("{title}{}{new}", crate::ai_audit::HEADLINE_SEP)
            };
            f.captures
                .insert(REVIEWER_DETAIL_CAPTURE.to_string(), new.to_string());
        }
        EditField::Fix => {
            f.fix_specific = Some(new.to_string());
            // Written by the reviewer for this code: not the rule's standard guidance.
            f.captures.remove(super::FIX_SOURCE_CAPTURE);
        }
        EditField::FixType => {
            if new == super::STANDARD_FIX_LABEL {
                f.captures.insert(
                    super::FIX_SOURCE_CAPTURE.to_string(),
                    super::STANDARD_FIX.to_string(),
                );
            } else {
                f.captures.remove(super::FIX_SOURCE_CAPTURE);
            }
        }
        EditField::Severity => {
            f.severity = new.to_ascii_lowercase();
            // A dependency row lowered for a development-only package says so in its detail;
            // the reviewer's severity replaces that one, so the sentence would no longer be true.
            if f.rule_id == crate::dep_audit::DEP_AUDIT_RULE_ID {
                crate::dep_scope::drop_lowered_sentence(f);
            }
        }
        EditField::RuleId => f.rule_id = new.to_string(),
        EditField::Kind => {
            if let Some(kind) = crate::edits::parse_kind(new) {
                f.kind = Some(kind);
            }
        }
        EditField::Category => {
            f.category = (!new.is_empty()).then(|| new.to_string());
        }
        EditField::Business => {
            let text = client_prose(new);
            f.captures.insert(
                crate::ai_audit::agent_finder::reply::FINDER_BUSINESS_CAPTURE.to_string(),
                text,
            );
        }
        // Applied to the tree, not the row.
        EditField::Subgroup
        | EditField::Summary
        | EditField::WhyBusiness
        | EditField::WhyTechnical => {}
    }
}

// ── the exporters' reading of an edit ─────────────────────────────────────────────────────

/// Whether the reviewer's edit of `field` is on this row. The exporters check it before they
/// let a corpus template, a bound or a rule's own category overwrite the reviewer's value.
pub(crate) fn reviewer_edited_field(f: &Finding, field: EditField) -> bool {
    f.captures
        .get(REVIEWER_FIELDS_CAPTURE)
        .is_some_and(|list| list.split(',').any(|n| n == field.wire_name()))
}

/// Why the row's severity is the reviewer's, for the client: the reason of their edit, or that they
/// changed it. `None` for a severity they did not change.
pub(crate) fn severity_reason(f: &Finding) -> Option<String> {
    reviewer_edited_field(f, EditField::Severity).then(|| {
        f.captures
            .get(REVIEWER_SEVERITY_REASON_CAPTURE)
            .map(|reason| reason.trim())
            .filter(|reason| !reason.is_empty())
            .unwrap_or(crate::xlsx_export::vocabulary::SEVERITY_CHANGED_BY_REVIEWER)
            .to_string()
    })
}

/// Whether the reviewer added this row themselves ([`PROVENANCE_CAPTURE`]).
pub(crate) fn is_added_by_reviewer(f: &Finding) -> bool {
    f.captures
        .get(PROVENANCE_CAPTURE)
        .is_some_and(|v| v == REVIEWER_PROVENANCE)
}

/// The reviewer's headline or detail for this row, when they edited it.
pub(crate) fn reviewer_text(f: &Finding, field: EditField) -> Option<&str> {
    let key = match field {
        EditField::Headline => REVIEWER_HEADLINE_CAPTURE,
        EditField::Detail => REVIEWER_DETAIL_CAPTURE,
        _ => return None,
    };
    f.captures.get(key).map(String::as_str)
}

/// Whether any edit of the reviewer's is applied to this row.
pub fn is_reviewer_edited(f: &Finding) -> bool {
    f.captures.contains_key(REVIEWER_EDITED_CAPTURE)
}

/// The ids of the edits applied to this row, in the order they were applied.
pub fn edit_ids_of(f: &Finding) -> Vec<String> {
    f.captures
        .get(REVIEWER_EDITED_CAPTURE)
        .map(|ids| ids.split(',').map(str::to_string).collect())
        .unwrap_or_default()
}

/// The site key of the row this one was merged into, when the reviewer merged it.
pub(crate) fn merged_target(f: &Finding) -> Option<&str> {
    f.captures.get(MERGED_INTO_CAPTURE).map(String::as_str)
}

/// The pointer a merged row exports with ("Merged into src/b.rs:20"), when the row was merged.
pub(crate) fn merged_label(f: &Finding) -> Option<&str> {
    f.captures.get(MERGED_LABEL_CAPTURE).map(String::as_str)
}

// ── merges ────────────────────────────────────────────────────────────────────────────────

/// Mark every row the reviewer merged into another with a pointer to it. No row is removed.
fn mark_merges(rows: &mut [Finding], records: &[Decision], multi_repo: bool) -> Vec<MergeNote> {
    let effective = effective_by_key(records);
    let places: HashMap<String, String> = rows
        .iter()
        .map(|f| {
            let place = if f.line > 0 {
                format!("{}:{}", f.path, f.line)
            } else {
                f.path.clone()
            };
            // A project of several repos names the repo: `src/a.rs:10` is a place in each.
            let place = if multi_repo && !f.repo.is_empty() {
                format!("{place} in {}", f.repo)
            } else {
                place
            };
            (f.site_key.clone(), place)
        })
        .collect();
    let mut notes = Vec::new();
    for f in rows.iter_mut() {
        let Some(d) = effective.get(f.site_key.as_str()) else {
            continue;
        };
        let DecisionState::MergedInto(target) = &d.state else {
            continue;
        };
        let label = match places.get(target) {
            Some(place) => format!("Merged into {place}"),
            None => "Merged into another finding".to_string(),
        };
        f.captures
            .insert(MERGED_INTO_CAPTURE.to_string(), target.clone());
        f.captures.insert(MERGED_LABEL_CAPTURE.to_string(), label);
        notes.push(MergeNote {
            key: f.site_key.clone(),
            target: target.clone(),
            reason: d.reason.clone(),
        });
    }
    notes
}

/// The keys of the rows held for a ruling of their own that have no decision yet because the
/// reviewer restored them after the engine threw them out.
pub fn restored_undecided(records: &[Decision]) -> Vec<String> {
    let mut keys: Vec<String> = restored_undecided_keys(records)
        .into_iter()
        .map(str::to_string)
        .collect();
    keys.sort();
    keys
}

// ── splits ────────────────────────────────────────────────────────────────────────────────

/// Move the split sites to sub-groups of their own, as a post-pass over the built tree. One new
/// sub-group per (rule node, name): its members are the moved sites, it keeps the kind of the
/// sub-group they left, and its cause is its label (the reviewer's reason stays on the edit
/// record and reaches no output). A sub-group left with no site is
/// removed. No site is lost or added.
fn apply_splits(tree: &mut ReviewTree, rows: &mut [Finding], moves: &[SplitMove]) {
    // The later split of a site wins.
    let mut last: HashMap<&str, &SplitMove> = HashMap::new();
    for m in moves {
        last.insert(m.key.as_str(), m);
    }
    let mut keys: Vec<&str> = last.keys().copied().collect();
    keys.sort_unstable();
    for key in keys {
        let m = last[key];
        let Some(from_at) = tree
            .nodes
            .iter()
            .position(|n| n.level == NodeLevel::Subgroup && n.members.iter().any(|k| k == key))
        else {
            continue;
        };
        let from = tree.nodes[from_at].clone();
        let Some(parent) = from.parent.clone() else {
            continue;
        };
        let id = split_subgroup_id(&parent, &m.typed);
        if id == from.id {
            continue;
        }
        if let Some(n) = tree.nodes.iter_mut().find(|n| n.id == from.id) {
            n.members.retain(|k| k != key);
            n.outliers.retain(|o| o.key != key);
        }
        let moved_outliers: Vec<_> = from
            .outliers
            .iter()
            .filter(|o| o.key == key)
            .cloned()
            .collect();
        match tree.nodes.iter_mut().find(|n| n.id == id) {
            Some(existing) => {
                existing.members.push(key.to_string());
                existing.members.sort();
                existing.outliers.extend(moved_outliers);
            }
            None => {
                let at = tree
                    .nodes
                    .iter()
                    .rposition(|n| n.parent.as_deref() == Some(parent.as_str()))
                    .map_or(from_at + 1, |p| p + 1);
                tree.nodes.insert(
                    at,
                    TreeNode {
                        id: id.clone(),
                        level: NodeLevel::Subgroup,
                        parent: Some(parent.clone()),
                        label: m.label.clone(),
                        rule_ids: from.rule_ids.clone(),
                        kind: from.kind,
                        // The label, never the reviewer's reason: a sub-group's cause is read by whoever reads
                        // the tree (and exported), and the reason stays on the edit record.
                        cause: Some(m.label.clone()),
                        members: vec![key.to_string()],
                        outliers: moved_outliers,
                        summary: None,
                        summary_source: TextSource::Reviewer,
                        why_business: None,
                        why_technical: None,
                        escalations: Vec::new(),
                        flags: Vec::new(),
                    },
                );
            }
        }
        if let Some(row) = rows.iter_mut().find(|f| f.site_key == key) {
            if row.group_path.len() >= 3 {
                row.group_path[2].clone_from(&id);
            }
        }
        // A sub-group the split emptied goes; the rule above it stays.
        tree.nodes
            .retain(|n| !(n.id == from.id && n.members.is_empty()));
    }
}

/// The sub-group id a split to `label` makes under the rule node `rule_node_id`. `label` is the
/// name as it was typed, never as a file prints it, so a decision saved on the group keeps its id.
pub(crate) fn split_subgroup_id(rule_node_id: &str, label: &str) -> String {
    let rule_part = rule_node_id.strip_prefix("rule:").unwrap_or(rule_node_id);
    format!("sub:{rule_part}/split:{}", slug(label.trim()))
}

/// A node-id-safe form of a sub-group name.
fn slug(label: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for c in label.chars() {
        if c.is_alphanumeric() {
            if dash && !out.is_empty() {
                out.push('-');
            }
            dash = false;
            out.extend(c.to_lowercase());
        } else {
            dash = true;
        }
    }
    if out.is_empty() {
        "group".to_string()
    } else {
        out
    }
}

#[cfg(test)]
impl ReviewedReport {
    /// A reviewed report whose rulings never went through the unfold, for the tests of the
    /// backstops that catch a report the overlay did not unfold.
    pub(crate) fn unreviewed_without_unfold(
        sealed: &SealedReport,
        dispositions: &HashMap<String, DispositionWire>,
    ) -> Self {
        apply_overlay(sealed, &[], &[], &[]).with_legacy(dispositions.clone(), false)
    }
}

#[cfg(test)]
mod tests;
