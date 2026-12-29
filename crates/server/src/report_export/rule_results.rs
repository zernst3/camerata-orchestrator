//! What the package may say about each rule, worked out once for an export.
//!
//! `provenance.audited_rule_ids` lists the rules that were SELECTED. Selection is not a check: a
//! rule whose tool was missing, whose pass failed or that the spend limit stopped is on that list
//! too. [`RuleOutcomes`] is the one place that decides, from facts nothing later overwrites: did
//! the rule run in each repo, on how much of it, what was found there and what was ruled out. The
//! result and the gap are kept apart, because a rule that found something can still have read
//! only part of the code and a ruling takes away a finding, never a gap.
//!
//! The scorecard, the Start here line, the Rules checked and Not checked sheets, the coverage
//! files, the healthy list and the counts all read it through
//! [`super::ReviewedReport::rule_outcomes`], which works it out on first use and keeps it.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::onboard::patterns_matrix::RuleRows;
use crate::onboard::ScanReport;
use crate::scan_ledger::{CellState, RuleLedgerEntry};

/// The reason of a rule with a gap that the ledger's own list does not name.
const NOT_CHECKED_IN_FULL: &str = "Selected for this inspection and not checked in full.";

/// What came of one rule over every repo of the report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum RuleResult {
    /// The rule has an open problem in at least one repo.
    Found,
    /// Checked in full everywhere it applies, with nothing to report.
    Clean,
    /// Checked in full, no problem to report, and still not shown clean: the rows record a
    /// convention, or the model judged the rule's wording unmet but harmless.
    NotShownClean,
    /// No open problem, and only part of what the rule applies to was checked.
    PartlyChecked,
    /// Not checked in any repo it applies to.
    NotChecked,
    /// No repo holds anything the rule covers.
    NothingToCheck,
}

impl RuleResult {
    /// The rule was checked: it found something or was looked at everywhere it applies.
    pub(crate) fn checked(self) -> bool {
        matches!(self, Self::Found | Self::Clean | Self::NotShownClean)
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

/// What came of one rule in one repo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RepoOutcome {
    pub(crate) repo: String,
    pub(crate) state: CellState,
    /// The rule applies to the repo and was not checked there in full.
    pub(crate) gap: bool,
    /// Of a gap: a model worked on the rule there, and the rest of its check did not run or did not
    /// finish.
    pub(crate) in_part: bool,
    /// Of those: the model read the code for the rule and only its tool did not run.
    pub(crate) read_by_model: bool,
    /// The rule was looked at in the whole repo and is neither a problem there nor clean.
    pub(crate) harmless: bool,
}

impl RepoOutcome {
    /// Why the rule is not counted as clean here although nothing is reported, in the words of
    /// the package. The remark for the operator behind the reason is not part of them.
    pub(crate) fn why_not_clean(&self) -> Option<String> {
        let CellState::NotReviewed { reason } = &self.state else {
            return None;
        };
        let why = reason.split(';').next().unwrap_or(reason).trim();
        (self.harmless && !self.gap).then(|| {
            format!(
                "{}{why}",
                crate::xlsx_export::vocabulary::NOT_COUNTED_AS_CLEAN
            )
        })
    }
}

/// What came of one rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RuleOutcome {
    /// The rule was selected for the inspection. The other rules of the ledger are always run:
    /// they are never counted as checked, and their gaps are.
    pub(crate) selected: bool,
    pub(crate) result: RuleResult,
    /// In at least one repo it applies to, the rule was not checked in full. True beside `Found`
    /// too; never beside `Clean`.
    pub(crate) gap: bool,
    /// The places with an open problem, over every repo ([`RuleRows::places`]).
    pub(crate) places: usize,
    pub(crate) by_repo: Vec<RepoOutcome>,
}

/// One rule of the Not checked sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RuleGap {
    pub(crate) rule_id: String,
    pub(crate) reason: String,
    pub(crate) kind: GapKind,
}

/// Why a rule is on the Not checked sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GapKind {
    NotRun,
    /// The rule ran on part of the code, so the sheet never says that it did not run.
    PartOfFiles,
    /// A model worked on the rule, and its tool did not run or not every candidate got an answer.
    InPart,
    /// Nothing the rule covers is in the code: listed, and not counted as a gap.
    NothingToCheck,
}

/// The outcome of every rule of a report: the selected ones, and every other rule its ledger names
/// (the ones the engine always runs). Empty for a report whose ledger recorded no rule at all (one
/// saved before the ledger existed): its readers keep to the findings, the only record it has.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct RuleOutcomes {
    rules: BTreeMap<String, RuleOutcome>,
    /// The rule rows of the Not checked sheet, by rule id.
    listed: Vec<RuleGap>,
}

impl RuleOutcomes {
    pub(crate) fn of(
        report: &ScanReport,
        dispositions: &HashMap<String, super::DispositionWire>,
    ) -> Self {
        #[cfg(test)]
        work::pass();
        let selected: BTreeSet<&str> = report
            .provenance
            .audited_rule_ids
            .iter()
            .map(String::as_str)
            .collect();
        // Every entry by rule, so an entry whose repo the report does not list is not lost.
        let mut entries: BTreeMap<&str, Vec<&RuleLedgerEntry>> = BTreeMap::new();
        for e in report.ledger.rules() {
            entries.entry(e.rule_id.as_str()).or_default().push(e);
        }
        if entries.is_empty() {
            return Self::default();
        }
        for id in &selected {
            entries.entry(id).or_default();
        }
        let fits = crate::rule_fit::fits_of(report.ledger.rule_fit());
        let ruled_out = |f: &crate::onboard::Finding| super::is_ruled_out(dispositions, f);
        let rules: BTreeMap<String, RuleOutcome> = entries
            .iter()
            .map(|(id, entries)| {
                #[cfg(test)]
                work::rule(report.findings.len());
                let rows = RuleRows::of(report, id, &fits, &ruled_out);
                let outcome = outcome_of(report, &rows, entries, selected.contains(id));
                (id.to_string(), outcome)
            })
            .collect();
        let listed = listed_rules(report, &rules);
        Self { rules, listed }
    }

    /// The outcome of a rule. `None` for every rule of a report with no ledger.
    pub(crate) fn get(&self, rule_id: &str) -> Option<&RuleOutcome> {
        self.rules.get(rule_id)
    }

    /// The rule rows of the Not checked sheet, sorted by rule id.
    pub(crate) fn listed(&self) -> &[RuleGap] {
        &self.listed
    }

    /// The rules the engine always runs that were not selected and were not checked in full. The
    /// Not checked sheet names them, so every "not fully checked" number counts them.
    pub(crate) fn unselected_gaps(&self) -> impl Iterator<Item = (&str, RuleResult)> {
        self.rules
            .iter()
            .filter(|(_, o)| o.gap && !o.selected)
            .map(|(id, o)| (id.as_str(), o.result))
    }

    /// The tally of the whole report. `None` for a report with no ledger.
    pub(crate) fn tally(&self) -> Option<ResultTally> {
        (!self.rules.is_empty()).then(|| {
            ResultTally::of(
                self.rules
                    .values()
                    .filter(|o| o.selected)
                    .map(|o| (o.result, o.gap)),
            )
            .with_unselected_gaps(self.unselected_gaps().map(|(_, result)| result))
        })
    }
}

fn outcome_of(
    report: &ScanReport,
    rows: &RuleRows<'_>,
    entries: &[&RuleLedgerEntry],
    selected: bool,
) -> RuleOutcome {
    let (mut found, mut ran, mut harmless) = (false, false, false);
    let (mut clean, mut convention) = (false, false);
    let by_repo: Vec<RepoOutcome> = report
        .repos
        .iter()
        .map(|repo| {
            let state = rows.cell(report, repo);
            let entry = rows.entry(report, repo).map(|(e, _)| e);
            // The whole repo was looked at and the rule judged not a problem in it, or an earlier
            // inspection did not count it as clean in the files that were not read again.
            let judged_harmless = entry.is_some_and(RuleLedgerEntry::looked_at_and_not_clean)
                && !rows.not_assessed_in(repo);
            let not_reviewed = matches!(state, CellState::NotReviewed { .. });
            let gap = match entry {
                Some(e) => e.not_checked_in_full() || (not_reviewed && !judged_harmless),
                // Nothing recorded: a gap of a rule that was asked for, also beside a finding.
                None => selected && report.ledger.rule_applies_to_repo(rows.rule_id(), repo),
            };
            // An open problem and a row that says the check could not be completed here: the entry
            // only says that the check ran. With no open problem the state says it already, and a
            // rule with nothing to look at in the repo has no gap.
            let gap =
                gap || (matches!(state, CellState::Violated { .. }) && rows.not_assessed_in(repo));
            let applies = !matches!(state, CellState::NotApplicable { .. });
            found |= matches!(state, CellState::Violated { .. });
            clean |= state == CellState::Clean;
            harmless |= not_reviewed && judged_harmless;
            convention |= rows.convention_in(repo);
            let in_part = gap && entry.is_some_and(|e| e.checked_in_part_by_a_model());
            ran |= in_part || ((applies || gap) && entry.is_some_and(|e| e.ran));
            RepoOutcome {
                repo: repo.clone(),
                state,
                gap,
                in_part,
                read_by_model: in_part && entry.is_some_and(|e| e.only_a_model_read_it()),
                harmless: not_reviewed && judged_harmless,
            }
        })
        .collect();
    // An entry for a repo the report does not list still says what was not checked.
    let elsewhere = entries
        .iter()
        .filter(|e| !e.repo.is_empty() && !report.repos.contains(&e.repo))
        .any(|e| e.not_checked_in_full());
    let gap = elsewhere || by_repo.iter().any(|r| r.gap);
    let result = if found {
        RuleResult::Found
    } else if gap && ran {
        RuleResult::PartlyChecked
    } else if gap {
        RuleResult::NotChecked
    } else if harmless || (clean && convention) {
        RuleResult::NotShownClean
    } else if clean {
        RuleResult::Clean
    } else {
        RuleResult::NothingToCheck
    };
    RuleOutcome {
        selected,
        result,
        gap,
        places: rows.places(),
        by_repo,
    }
}

/// The ledger's own list of rules that did not run or ran on part of the code, then every other
/// rule with a gap (nothing was recorded for it in a repo it applies to).
fn listed_rules(report: &ScanReport, rules: &BTreeMap<String, RuleOutcome>) -> Vec<RuleGap> {
    let mut reasons: BTreeMap<&str, &str> = report.ledger.excluded_rules().into_iter().collect();
    for (id, _) in rules.iter().filter(|(_, o)| o.gap) {
        reasons.entry(id).or_insert(NOT_CHECKED_IN_FULL);
    }
    reasons
        .into_iter()
        .map(|(rule_id, reason)| {
            let ran_somewhere = report.ledger.rule(rule_id).is_some_and(|e| e.ran);
            let gaps = || {
                let by_repo = rules.get(rule_id).into_iter().flat_map(|o| &o.by_repo);
                by_repo.filter(|r| r.gap)
            };
            let kind = if !rules.get(rule_id).is_some_and(|o| o.gap) {
                GapKind::NothingToCheck
            } else if gaps().any(|r| r.in_part) {
                GapKind::InPart
            } else if ran_somewhere {
                GapKind::PartOfFiles
            } else {
                GapKind::NotRun
            };
            // Where the rule ran for another repo the ledger's own text names each repo.
            let read: Vec<&str> = gaps()
                .filter(|r| r.read_by_model && !ran_somewhere)
                .map(|r| r.repo.as_str())
                .collect();
            let reason = if read.is_empty() {
                super::tool_not_run::client_reason(reason)
            } else if read.len() == gaps().count() {
                super::tool_not_run::read_by_a_model_only(&[], reason)
            } else {
                super::tool_not_run::read_by_a_model_only(&read, reason)
            };
            RuleGap {
                rule_id: rule_id.to_string(),
                reason,
                kind,
            }
        })
        .collect()
}

/// The rules of each result, for the scorecard cell and the Start here line.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct ResultTally {
    pub(crate) checked: usize,
    pub(crate) found: usize,
    pub(crate) clean: usize,
    /// Every rule not checked in full, those that found something included.
    pub(crate) with_gap: usize,
    /// The rules of `with_gap` that found something. The selected ones are in `checked` too.
    pub(crate) found_with_gap: usize,
    /// The rules of `with_gap` that ran on part of the code and have no open problem.
    pub(crate) partly: usize,
    pub(crate) nothing_to_check: usize,
}

impl ResultTally {
    /// The tally of rules given as (result, gap).
    pub(crate) fn of(rules: impl Iterator<Item = (RuleResult, bool)>) -> Self {
        let mut t = Self::default();
        for (r, gap) in rules {
            t.checked += usize::from(r.checked());
            t.found += usize::from(r == RuleResult::Found);
            t.clean += usize::from(r == RuleResult::Clean);
            t.with_gap += usize::from(gap);
            t.found_with_gap += usize::from(gap && r == RuleResult::Found);
            t.partly += usize::from(r == RuleResult::PartlyChecked);
            t.nothing_to_check += usize::from(r == RuleResult::NothingToCheck);
        }
        t
    }

    /// This tally with the rules not checked in full that were not selected, by their results.
    pub(crate) fn with_unselected_gaps(
        mut self,
        results: impl Iterator<Item = RuleResult>,
    ) -> Self {
        for result in results {
            self.with_gap += 1;
            self.found_with_gap += usize::from(result == RuleResult::Found);
        }
        self
    }
}

/// The problems of every area together: more than the scorecard's total when a problem stands in
/// several areas.
pub(crate) fn problems_of_all_areas(rows: &[super::CategoryRowJson]) -> usize {
    rows.iter()
        .map(|r| r.critical + r.high + r.medium + r.low)
        .sum()
}

/// The scorecard cell: every rule of the area once, by what came of it, so the parts add up to the
/// number in front: "14 rules: 4 clean, 4 with something reported, 6 with nothing to check". A zero
/// is left out. `gaps_in_checked` are the rules not checked in full that are among `checked`
/// because they reported something: they stand in brackets behind those. `not_clean` are the rules
/// among `checked` that reported nothing and are not counted as clean, as Rules checked says.
pub(crate) fn scorecard_rules_line(
    checked: usize,
    clean: usize,
    not_clean: usize,
    gaps_in_checked: usize,
    tally: ResultTally,
) -> String {
    let reported = checked.saturating_sub(clean + not_clean);
    let gaps_in_checked = gaps_in_checked.min(reported).min(tally.with_gap);
    let gaps_beside = tally.with_gap - gaps_in_checked;
    let mut parts = Vec::new();
    let mut part = |n: usize, what: &str| {
        if n > 0 {
            parts.push(format!("{n} {what}"));
        }
    };
    part(clean, "clean");
    if gaps_in_checked > 0 {
        part(
            reported,
            &format!("with something reported ({gaps_in_checked} not fully checked)"),
        );
    } else {
        part(reported, "with something reported");
    }
    part(not_clean, "not counted as clean");
    part(gaps_beside, "not fully checked");
    part(tally.nothing_to_check, "with nothing to check");
    let all = checked + gaps_beside + tally.nothing_to_check;
    let rules = super::counts_prose::noun(all, "rule", "rules");
    if parts.is_empty() {
        rules
    } else {
        format!("{rules}: {}", parts.join(", "))
    }
}

/// How much work the outcomes took, for the test that holds an export to one pass.
#[cfg(test)]
pub(crate) mod work {
    use std::cell::Cell;
    thread_local! {
        /// Passes over the rules, rules worked out and rows read for them.
        static SEEN: Cell<(usize, usize, usize)> = const { Cell::new((0, 0, 0)) };
    }

    pub(super) fn pass() {
        SEEN.with(|s| s.set((s.get().0 + 1, s.get().1, s.get().2)));
    }

    pub(super) fn rule(rows: usize) {
        SEEN.with(|s| s.set((s.get().0, s.get().1 + 1, s.get().2 + rows)));
    }

    /// Count what a thread that helped this one has `seen`.
    pub(crate) fn add(seen: (usize, usize, usize)) {
        SEEN.with(|s| {
            let now = s.get();
            s.set((now.0 + seen.0, now.1 + seen.1, now.2 + seen.2));
        });
    }

    pub(crate) fn reset() {
        SEEN.with(|s| s.set((0, 0, 0)));
    }

    pub(crate) fn seen() -> (usize, usize, usize) {
        SEEN.with(Cell::get)
    }
}
