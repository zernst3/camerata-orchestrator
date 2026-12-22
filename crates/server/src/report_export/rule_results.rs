//! What the inspection can say about each selected rule, worked out once for every surface.
//!
//! `provenance.audited_rule_ids` lists the rules that were SELECTED. Selection is not a check: a
//! rule whose tool was missing, whose pass failed or that the spend limit stopped is on that list
//! too. The scorecard, the Start here line, the Rules checked sheet, the coverage files and the
//! counts used to read the list as "checked", so a rule that never ran was printed as checked and
//! clean beside its own row on Not checked. They all read [`rule_results`] now, which takes the
//! answer from the ledger, repo by repo, through the one cell definition
//! ([`crate::onboard::patterns_matrix::cell_with`]).

use std::collections::{BTreeMap, HashMap};

use crate::onboard::ScanReport;
use crate::scan_ledger::CellState;

/// The reason of a rule with a gap that the ledger's own list does not name.
const NOT_CHECKED_IN_FULL: &str = "Selected for this inspection and not checked in full.";

/// The result of one selected rule over every repo of the report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum RuleResult {
    /// The rule has a problem in at least one repo.
    Found,
    /// Checked everywhere it applies, with no problem.
    Clean,
    /// Checked, no problem to report, and still not shown clean: the model judged the rule's
    /// wording unmet but harmless.
    NotShownClean,
    /// Clean in at least one repo and not checked, or not in full, in another.
    PartlyChecked,
    /// Not checked in full in any repo it applies to.
    NotChecked,
    /// No repo holds anything the rule covers.
    NothingToCheck,
}

impl RuleResult {
    /// The rule was checked: it found something or was looked at everywhere it applies.
    pub(crate) fn checked(self) -> bool {
        matches!(self, Self::Found | Self::Clean | Self::NotShownClean)
    }

    /// At least one repo the rule applies to was not checked for it in full.
    pub(crate) fn has_gap(self) -> bool {
        matches!(self, Self::PartlyChecked | Self::NotChecked)
    }

    /// The word of the `result` field of the coverage files.
    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::Found => "found",
            Self::Clean => "clean",
            Self::NotShownClean => "not_shown_clean",
            Self::PartlyChecked => "partly_checked",
            Self::NotChecked => "not_checked",
            Self::NothingToCheck => "nothing_to_check",
        }
    }
}

/// The rules of each result, for the scorecard cell and the Start here line.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct ResultTally {
    pub(crate) checked: usize,
    pub(crate) found: usize,
    pub(crate) clean: usize,
    pub(crate) with_gap: usize,
    pub(crate) nothing_to_check: usize,
}

impl ResultTally {
    pub(crate) fn of(results: impl Iterator<Item = RuleResult>) -> Self {
        let mut t = Self::default();
        for r in results {
            t.checked += usize::from(r.checked());
            t.found += usize::from(r == RuleResult::Found);
            t.clean += usize::from(r == RuleResult::Clean);
            t.with_gap += usize::from(r.has_gap());
            t.nothing_to_check += usize::from(r == RuleResult::NothingToCheck);
        }
        t
    }
}

/// The cell of (rule, repo). An entry that names no repo speaks for every repo that has none of
/// its own.
fn cell_of(
    report: &ScanReport,
    rule_id: &str,
    repo: &str,
    ruled_out: &dyn Fn(&crate::onboard::Finding) -> bool,
) -> CellState {
    let cell = crate::onboard::patterns_matrix::cell_with(report, rule_id, repo, ruled_out);
    match report.ledger.rule_for_repo(rule_id, "") {
        Some(shared)
            if !matches!(cell, CellState::Violated { .. })
                && report.ledger.rule_for_repo(rule_id, repo).is_none() =>
        {
            shared.cell_state()
        }
        _ => cell,
    }
}

/// Whether the repo's entry was checked in full and judged not a problem there.
fn judged_harmless(report: &ScanReport, rule_id: &str, repo: &str) -> bool {
    report
        .ledger
        .rule_for_repo(rule_id, repo)
        .or_else(|| report.ledger.rule_for_repo(rule_id, ""))
        .is_some_and(|e| {
            e.ran
                && e.judged_not_a_problem
                && e.partial_reason.is_none()
                && e.findings_emitted == 0
                && !e.not_applicable
        })
}

fn result_of(
    report: &ScanReport,
    rule_id: &str,
    ruled_out: &dyn Fn(&crate::onboard::Finding) -> bool,
) -> RuleResult {
    let (mut clean, mut gap, mut harmless) = (false, false, false);
    for repo in &report.repos {
        match cell_of(report, rule_id, repo, ruled_out) {
            CellState::Violated { .. } => return RuleResult::Found,
            CellState::Clean => clean = true,
            CellState::NotApplicable { .. } => {}
            CellState::NotReviewed { .. } if judged_harmless(report, rule_id, repo) => {
                harmless = true;
            }
            CellState::NotReviewed { .. } => gap = true,
        }
    }
    match (clean || harmless, gap, harmless) {
        (true, true, _) => RuleResult::PartlyChecked,
        (true, false, true) => RuleResult::NotShownClean,
        (true, false, false) => RuleResult::Clean,
        (false, true, _) => RuleResult::NotChecked,
        (false, false, _) => RuleResult::NothingToCheck,
    }
}

/// The result of every selected rule, by rule id. Empty for a report whose ledger recorded no
/// rule at all (one saved before the ledger existed): its callers keep to the findings, the only
/// record it has.
pub(crate) fn rule_results(
    report: &ScanReport,
    dispositions: &HashMap<String, super::DispositionWire>,
) -> BTreeMap<String, RuleResult> {
    if report.ledger.rules().next().is_none() {
        return BTreeMap::new();
    }
    let ruled_out = |f: &crate::onboard::Finding| super::is_ruled_out(dispositions, f);
    report
        .provenance
        .audited_rule_ids
        .iter()
        .map(|id| (id.clone(), result_of(report, id, &ruled_out)))
        .collect()
}

/// One rule of the Not checked sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RuleGap {
    pub(crate) rule_id: String,
    pub(crate) reason: String,
    /// The rule ran on part of the code, so the sheet never says that it did not run.
    pub(crate) ran_in_part: bool,
}

/// The selected rules that were not checked in full, each with its reason, for the Not checked
/// sheet: the ledger's own list, then every selected rule with a gap the list does not name
/// (nothing was recorded for it). Sorted by rule id.
pub(crate) fn rules_with_a_gap(
    report: &ScanReport,
    results: &BTreeMap<String, RuleResult>,
) -> Vec<RuleGap> {
    let ran = |id: &str| report.ledger.rule(id).is_some_and(|e| e.ran);
    let mut out: BTreeMap<String, String> = report
        .ledger
        .excluded_rules()
        .into_iter()
        .map(|(id, why)| (id.to_string(), why.to_string()))
        .collect();
    for (id, _) in results.iter().filter(|(_, r)| r.has_gap()) {
        out.entry(id.clone())
            .or_insert_with(|| NOT_CHECKED_IN_FULL.to_string());
    }
    out.into_iter()
        .map(|(rule_id, reason)| RuleGap {
            ran_in_part: ran(&rule_id),
            rule_id,
            reason,
        })
        .collect()
}

/// The scorecard cell: how many rules of the area were checked, how many of those are clean and
/// how many were not checked in full or had nothing to check. A zero is left out, so an area
/// that was checked in full reads "4 checked · 4 clean".
pub(crate) fn scorecard_rules_line(checked: usize, clean: usize, tally: ResultTally) -> String {
    let mut line = format!("{checked} checked · {clean} clean");
    if tally.with_gap > 0 {
        line.push_str(&format!(" · {} not fully checked", tally.with_gap));
    }
    if tally.nothing_to_check > 0 {
        line.push_str(&format!(
            " · {} with nothing to check",
            tally.nothing_to_check
        ));
    }
    line
}
