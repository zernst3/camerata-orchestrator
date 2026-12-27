//! Patterns across services: where the services of one project differ on a rule.
//!
//! A project of several repos is inspected one repo at a time, so every finding is a statement
//! about one service. This module reads the scan's per-(rule, repo) facts side by side and notes
//! the rules that are violated in at least one service and clean in at least one other. It is an
//! OBSERVATION, never a finding:
//!
//! * no severity, nothing in any risk total or finding count, never "consolidate" advice and
//!   never a judgement about whether the difference is intended;
//! * a row appears only when the rule is [`CellState::Violated`] in at least one repo and
//!   [`CellState::Clean`] in at least one other;
//! * the other two states, [`CellState::NotApplicable`] and [`CellState::NotReviewed`], are kept
//!   in the grid as what they are and never folded into clean. A rule that is simply missing a
//!   finding for a repo is not clean: the cell comes from [`ScanLedger::cell_state`], which
//!   reads "nothing was recorded" as not reviewed.
//!
//! The cell states are the ledger's own ([`CellState`] is defined once, in `scan_ledger`); this
//! module only refines a cell with the report's findings, which can only move a cell toward
//! violated (a finding is a finding) or away from clean (a check that could not be completed is
//! not a clean check). The one move toward clean is a reviewer's: a cell whose every problem the
//! reviewer ruled out reads clean ([`RuleRows::cell`]). A cell is clean only when its service has no
//! open problem for the rule or its family, and the release gate refuses a package where one
//! says otherwise.
//!
//! An optional model pass can group the rows into themes ([`Theme`]). It sees only the rows and
//! one headline per violated cell, never code, and [`keep_valid_themes`] drops any theme that
//! cites a rule or service the matrix does not hold.

use std::collections::{BTreeMap, BTreeSet};

use camerata_api_types::audit::FindingKind;
use serde::{Deserialize, Serialize};

use super::{Finding, MergedLocation, ScanReport, SitePlace};
use crate::review_tree::{place_list, Listed, RowPlaces, Standing};
use crate::scan_ledger::{CellState, RuleLedgerEntry};

/// The sentence every pattern row is introduced with. Fixed wording: it states a difference and
/// names the two ways forward, and says nothing about which side is right.
pub fn pattern_sentence(title: &str) -> String {
    format!(
        "These services handle {title} differently. If that is intended, record it as a \
         convention; if not, a shared library or a written standard would close the gap."
    )
}

/// One service's cell in a pattern row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoRuleCell {
    pub repo: String,
    /// The ledger's cell state, flattened into the cell (`state`, plus `sites` or `reason`).
    #[serde(flatten)]
    pub state: CellState,
}

/// One rule that differs between services: a cell per service of the project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PatternRow {
    pub rule_id: String,
    pub cells: Vec<RepoRuleCell>,
}

impl PatternRow {
    /// The services where the rule is violated, with the site count.
    pub fn violated(&self) -> Vec<(&str, usize)> {
        self.cells
            .iter()
            .filter_map(|c| match &c.state {
                CellState::Violated { sites } => Some((c.repo.as_str(), *sites)),
                _ => None,
            })
            .collect()
    }

    /// The services where the rule was checked and is clean.
    pub fn clean(&self) -> Vec<&str> {
        self.cells
            .iter()
            .filter(|c| c.state == CellState::Clean)
            .map(|c| c.repo.as_str())
            .collect()
    }

    /// The cell for one service.
    pub fn cell(&self, repo: &str) -> Option<&RepoRuleCell> {
        self.cells.iter().find(|c| c.repo == repo)
    }
}

/// A group of rows a model pass found a common subject in. Every rule and service it names
/// exists in the matrix ([`keep_valid_themes`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Theme {
    pub name: String,
    pub rule_ids: Vec<String>,
    pub repos: Vec<String>,
    pub note: String,
}

/// The matrix: the services compared, the rows where they differ and the optional themes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PatternsAcrossServices {
    /// The services compared, in the order the scan listed them. Fewer than two means there was
    /// nothing to compare and the section does not exist.
    #[serde(default)]
    pub repos: Vec<String>,
    #[serde(default)]
    pub rows: Vec<PatternRow>,
    #[serde(default)]
    pub themes: Vec<Theme>,
}

impl PatternsAcrossServices {
    /// Whether the project has more than one service, so the section (and its sheet and tab)
    /// exists. A one-repo project has none.
    pub fn is_present(&self) -> bool {
        self.repos.len() > 1
    }
}

/// Whether a finding states a problem at a place: the rows of the All problems sheet. A convention
/// the service follows, a missing one and a check that could not be completed name no such place.
fn is_violation(kind: Option<&FindingKind>) -> bool {
    !kind.is_some_and(FindingKind::is_informational)
}

/// What the rows of a rule hold, in one repo or in all of them ([`RuleRows::look`]).
#[derive(Default)]
struct Seen {
    /// Where each row names a problem of the rule, for [`place_list`].
    rows: Vec<RowPlaces>,
    /// The code answers the rule in several ways and none is its convention. No place has a
    /// problem, and it is not clean either.
    no_single_way: bool,
    convention: bool,
    not_assessed: bool,
    ruled_out: bool,
}

impl Seen {
    /// The length of the list "found". A rule has no other: whether a risk was accepted is not
    /// asked here, and the list would hold it either way.
    fn places(&self) -> usize {
        place_list(&self.rows, Listed::Found).len()
    }
}

/// Whether the row itself stands under `rule_id`: its own rule id, or the rule node the review
/// tree files it under (a tool's row the mapping assigns to the native rule is in that rule's
/// family, [`crate::review_tree::family_of`]).
fn stands_under(f: &Finding, rule_id: &str) -> bool {
    f.rule_id.eq_ignore_ascii_case(rule_id)
        || f.group_path
            .get(1)
            .and_then(|node| node.strip_prefix("rule:"))
            .is_some_and(|node| node.eq_ignore_ascii_case(rule_id))
}

/// Whether a place that row `f` carries (an absorbed site in `also_locations`, or a rule in
/// `also_matches` at the row's own place) belongs to another rule or another service than the
/// row's own: the place is in a repo other than the row's, or the rule is not one the row
/// stands under ([`stands_under`]; a tool's row the review tree files under a native rule is in
/// that rule's family). The ONE definition: [`RuleRows::cell`], the unfold of a ruled-out row's
/// carried places and the release gate's backstop all ask it, so they cannot disagree about
/// which places a ruling on the row leaves open.
pub(crate) fn is_other_rules_place(f: &Finding, place_repo: &str, place_rule_id: &str) -> bool {
    f.repo != place_repo || !stands_under(f, place_rule_id)
}

/// The ledger's cell for (rule, repo), refined with the report's findings for it. Every problem
/// counts, held or not; see [`RuleRows::cell`]. The exports read it with the reviewer's
/// rulings; this is the same cell with none.
#[cfg(test)]
pub(crate) fn cell_for(report: &ScanReport, rule_id: &str, repo: &str) -> CellState {
    cell_with(report, rule_id, repo, &|_| false)
}

/// The cell of one rule in one repo ([`RuleRows::cell`]), for the tests that ask for one cell.
#[cfg(test)]
pub(crate) fn cell_with(
    report: &ScanReport,
    rule_id: &str,
    repo: &str,
    ruled_out: &dyn Fn(&Finding) -> bool,
) -> CellState {
    let fits = crate::rule_fit::fits_of(report.ledger.rule_fit());
    RuleRows::of(report, rule_id, &fits, ruled_out).cell(report, repo)
}

/// The rows of a report that say anything about one rule, picked once, so the cells of all its
/// repos are worked out without reading every finding again for each repo.
pub(crate) struct RuleRows<'a> {
    rule_id: &'a str,
    fits: &'a BTreeMap<&'a str, &'a str>,
    /// Each row with whether the reviewer ruled it out.
    rows: Vec<(&'a Finding, bool)>,
}

impl<'a> RuleRows<'a> {
    pub(crate) fn of(
        report: &'a ScanReport,
        rule_id: &'a str,
        fits: &'a BTreeMap<&'a str, &'a str>,
        ruled_out: &dyn Fn(&Finding) -> bool,
    ) -> Self {
        let mut picked = Self {
            rule_id,
            fits,
            rows: Vec::new(),
        };
        picked.rows = report
            .findings
            .iter()
            .filter(|f| picked.own(f) || picked.carried_by(f))
            .map(|f| (f, ruled_out(f)))
            .collect();
        picked
    }

    pub(crate) fn rule_id(&self) -> &str {
        self.rule_id
    }

    /// Whether `id` names the rule: its own id, or an id the finder made up that was fitted to it.
    fn names(&self, id: &str) -> bool {
        id.eq_ignore_ascii_case(self.rule_id)
            || self
                .fits
                .get(id)
                .is_some_and(|rule| rule.eq_ignore_ascii_case(self.rule_id))
    }

    fn own(&self, f: &Finding) -> bool {
        stands_under(f, self.rule_id)
            || crate::rule_fit::fitted_rule(f)
                .is_some_and(|rule| rule.eq_ignore_ascii_case(self.rule_id))
    }

    fn carried_by(&self, f: &Finding) -> bool {
        f.flagged_by.iter().any(|b| self.names(&b.rule_id))
            || f.also_matches.iter().any(|m| self.names(m))
            || f.also_locations.iter().any(|l| self.names(&l.rule_id))
    }

    /// Whether a row of `repo` says the check could not be completed there.
    pub(crate) fn not_assessed_in(&self, repo: &str) -> bool {
        self.rows.iter().any(|(f, ruled)| {
            !ruled
                && f.repo == repo
                && self.own(f)
                && matches!(f.kind, Some(FindingKind::NotAssessed(_)))
        })
    }

    /// Whether a row of `repo` records the rule as a convention the service follows.
    pub(crate) fn convention_in(&self, repo: &str) -> bool {
        self.rows.iter().any(|(f, ruled)| {
            !ruled
                && f.repo == repo
                && self.own(f)
                && matches!(f.kind, Some(FindingKind::ConventionObserved(_)))
        })
    }

    /// The ledger's entry for `repo`, and whether it is an entry that names no repo. Such an entry
    /// (a ledger saved before entries were kept by repo) speaks for every repo the rule applies to
    /// that has none of its own.
    pub(crate) fn entry<'l>(
        &self,
        report: &'l ScanReport,
        repo: &str,
    ) -> Option<(&'l RuleLedgerEntry, bool)> {
        let ledger = &report.ledger;
        match ledger.rule_for_repo(self.rule_id, repo) {
            Some(entry) => Some((entry, false)),
            None if ledger.rule_applies_to_repo(self.rule_id, repo) => ledger
                .rule_for_repo(self.rule_id, "")
                .map(|shared| (shared, true)),
            None => None,
        }
    }

    /// How many places the rule was found in, over every repo: the length of its list "found"
    /// ([`place_list`]). [`Self::cell`] says it of one repo.
    pub(crate) fn places(&self) -> usize {
        self.look(None).places()
    }

    /// What the rows say of `repo`, or of every repo.
    fn look(&self, repo: Option<&str>) -> Seen {
        let here = |of: &str| repo.is_none_or(|repo| repo == of);
        let mut seen = Seen::default();
        for (f, ruled) in &self.rows {
            let in_repo = here(&f.repo);
            let own = in_repo && self.own(f);
            let flagged = in_repo && !own && f.flagged_by.iter().any(|b| self.names(&b.rule_id));
            let also_matched =
                in_repo && !own && !flagged && f.also_matches.iter().any(|m| self.names(m));
            // A site of the row's own rule in the row's own service is the row's place; any other
            // rule's or service's site merged into the row is a problem of its own.
            let of_rule = |l: &MergedLocation| here(&l.repo) && self.names(&l.rule_id);
            let is_other = |l: &MergedLocation| is_other_rules_place(f, &l.repo, &l.rule_id);
            let is_same = |l: &MergedLocation| of_rule(l) && !is_other(l);
            let own_place = f.place();
            let merged = |which: &dyn Fn(&MergedLocation) -> bool| -> Vec<SitePlace> {
                let sites = f.also_locations.iter().filter(|l| which(l));
                sites.map(|l| l.place(&own_place)).collect()
            };
            let mut at = merged(&|l| of_rule(l) && is_other(l));
            if also_matched {
                at.push(own_place.clone());
            }
            // A ruling clears the row, its own rule's sites merged into it and the sources
            // collapsed into it (the same site). It does not rule out another rule's problem that
            // a merge happened to put on the row: that stays open until it is ruled on itself.
            let problem = is_violation(f.kind.as_ref());
            if *ruled {
                seen.ruled_out |= own || flagged || f.also_locations.iter().any(is_same);
            } else if (own && problem) || flagged {
                // At every place the row names for the rule: the lines its sources cite, and the
                // sites of the rule folded into it.
                at.extend(f.places_with(|l| problem && is_same(l)));
            } else if problem {
                at.extend(merged(&is_same));
            }
            if own && !ruled {
                match f.kind.as_ref() {
                    Some(FindingKind::ConventionObserved(_)) => seen.convention = true,
                    Some(FindingKind::NoConvention(_)) => seen.no_single_way = true,
                    Some(FindingKind::NotAssessed(_)) => seen.not_assessed = true,
                    _ => {}
                }
            }
            seen.rows.push(RowPlaces {
                at,
                standing: Standing::ToDo,
            });
        }
        seen
    }

    /// The cell of the rule in `repo`.
    ///
    /// The cell is clean only when the service has no open problem for the rule or its family: a
    /// row under the rule ([`stands_under`]), a row that carries it (a rule demoted into it by `also_matches`, or a source collapsed into it, `flagged_by`) or a site a merge
    /// absorbed under it (`also_locations`, which may sit in another repo than the row that holds
    /// it). A row that needs a decision, or that the reviewer put back after the engine threw it
    /// out, is open: nothing here reads a hold. A row the reviewer ruled out is not open, and neither are its own rule's sites
    /// merged into it or the sources collapsed into it; another rule's problem that a merge put on the
    /// row stays open until it is ruled on itself.
    ///
    /// When the service has no open problem, the ledger decides. A ledger that counted findings
    /// reads clean only when the rows account for them: a convention the service follows, or a
    /// problem the reviewer ruled out. Even then the cell says how much was checked: a rule that did
    /// not run there, or read part of the code, is never clean because its finding was ruled out
    /// ([`RuleLedgerEntry::state_beside_findings`]). A followed convention never outweighs a problem: problems are
    /// counted first and any open one makes the cell violated.
    pub(crate) fn cell(&self, report: &ScanReport, repo: &str) -> CellState {
        let entry = self.entry(report, repo);
        let seen = self.look(Some(repo));
        let sites = seen.places();
        let Seen {
            no_single_way,
            convention: convention_seen,
            not_assessed,
            ruled_out: ruled_out_seen,
            ..
        } = seen;
        if sites > 0 || no_single_way {
            return CellState::Violated { sites };
        }
        let not_completed = || CellState::NotReviewed {
            reason: "the check could not be completed on this service".to_string(),
        };
        let applies = report.ledger.rule_applies_to_repo(self.rule_id, repo);
        let base = entry.map_or_else(
            || report.ledger.cell_state(self.rule_id, repo, applies),
            |(e, _)| e.cell_state(),
        );
        match (base, entry) {
            (CellState::Violated { sites }, Some((e, shared))) => {
                // The count of a shared entry is of the whole project: a row in any repo answers
                // for it.
                let answered =
                    convention_seen || ruled_out_seen || (shared && !self.rows.is_empty());
                if not_assessed {
                    not_completed()
                } else if answered {
                    e.state_beside_findings()
                } else {
                    CellState::Violated { sites }
                }
            }
            (CellState::Clean, _) if not_assessed => not_completed(),
            (other, _) => other,
        }
    }
}

/// Build the matrix for a report. Empty (not present) for a project of fewer than two repos.
/// The dependency audit is left out: an advisory against a package is not a way of doing
/// something that one service could adopt from another.
pub fn build(report: &ScanReport) -> PatternsAcrossServices {
    build_with(report, &|_| false)
}

/// [`build`] with the rows a reviewer ruled out ([`RuleRows::cell`]). The exports call this on the
/// reviewed rows, so the section reads the same rows, holds and rulings as the rest of the
/// report rather than the rows as they stood at the seal.
pub fn build_with(
    report: &ScanReport,
    ruled_out: &dyn Fn(&Finding) -> bool,
) -> PatternsAcrossServices {
    let mut repos: Vec<String> = Vec::new();
    for repo in report
        .repos
        .iter()
        .chain(report.repos_not_inspected.iter().map(|(repo, _)| repo))
    {
        if !repo.is_empty() && !repos.contains(repo) {
            repos.push(repo.clone());
        }
    }
    if repos.len() < 2 {
        return PatternsAcrossServices::default();
    }
    let rule_ids: BTreeSet<String> = report
        .ledger
        .rules()
        .map(|e| e.rule_id.to_ascii_uppercase())
        .filter(|id| id != crate::dep_audit::DEP_AUDIT_RULE_ID)
        .collect();
    let fits = crate::rule_fit::fits_of(report.ledger.rule_fit());
    let mut rows = Vec::new();
    for rule_id in rule_ids {
        let of_rule = RuleRows::of(report, &rule_id, &fits, ruled_out);
        let cells: Vec<RepoRuleCell> = repos
            .iter()
            .map(|repo| RepoRuleCell {
                repo: repo.clone(),
                state: of_rule.cell(report, repo),
            })
            .collect();
        let violated = cells
            .iter()
            .any(|c| matches!(c.state, CellState::Violated { .. }));
        let clean = cells.iter().any(|c| c.state == CellState::Clean);
        if violated && clean {
            rows.push(PatternRow { rule_id, cells });
        }
    }
    PatternsAcrossServices {
        repos,
        rows,
        themes: Vec::new(),
    }
}

/// The themes that cite only what the matrix holds. A theme is kept when it has a name, cites at
/// least one rule and one service, every rule it cites is a row, every service it cites is a
/// service of the matrix, and the rules and services it cites are tied together by cells that
/// are violated or clean: each cited rule has such a cell for a cited service and each cited
/// service has such a cell for a cited rule. Anything else is a model's invention and is dropped.
pub fn keep_valid_themes(themes: Vec<Theme>, matrix: &PatternsAcrossServices) -> Vec<Theme> {
    themes
        .into_iter()
        .filter(|theme| theme_is_valid(theme, matrix))
        .collect()
}

fn theme_is_valid(theme: &Theme, matrix: &PatternsAcrossServices) -> bool {
    if theme.name.trim().is_empty() || theme.rule_ids.is_empty() || theme.repos.is_empty() {
        return false;
    }
    if !theme.repos.iter().all(|r| matrix.repos.contains(r)) {
        return false;
    }
    let mut rows: Vec<&PatternRow> = Vec::new();
    for id in &theme.rule_ids {
        match matrix
            .rows
            .iter()
            .find(|row| row.rule_id.eq_ignore_ascii_case(id))
        {
            Some(row) => rows.push(row),
            None => return false,
        }
    }
    let informative = |row: &PatternRow, repo: &str| {
        row.cell(repo)
            .is_some_and(|c| matches!(c.state, CellState::Violated { .. } | CellState::Clean))
    };
    rows.iter()
        .all(|row| theme.repos.iter().any(|r| informative(row, r)))
        && theme
            .repos
            .iter()
            .all(|repo| rows.iter().any(|row| informative(row, repo)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::onboard::{build_report, Finding};
    use crate::scan_ledger::RuleTier;

    const RULE: &str = "ARCH-PATTERN-TEST-1";

    fn report(repos: &[&str]) -> ScanReport {
        build_report(
            repos.iter().map(ToString::to_string).collect(),
            Vec::new(),
            0,
            Vec::new(),
        )
    }

    fn ran(r: &mut ScanReport, repo: &str, rule: &str, emitted: usize) {
        r.ledger
            .record_rule(repo, rule, RuleTier::Semantic, true, None, 5, emitted);
    }

    fn finding(repo: &str, rule: &str, kind: Option<FindingKind>) -> Finding {
        Finding {
            repo: repo.to_string(),
            path: "src/index.ts".to_string(),
            line: 3,
            rule_id: rule.to_string(),
            severity: "medium".to_string(),
            kind,
            ..Finding::default()
        }
    }

    fn state(m: &PatternsAcrossServices, rule: &str, repo: &str) -> CellState {
        m.rows
            .iter()
            .find(|r| r.rule_id == rule)
            .and_then(|r| r.cell(repo))
            .map(|c| c.state.clone())
            .unwrap_or_else(|| panic!("no cell for {rule} in {repo}"))
    }

    #[test]
    fn a_rule_violated_in_one_service_and_clean_in_another_is_one_row() {
        let mut r = report(&["acme/a", "acme/b"]);
        ran(&mut r, "acme/a", RULE, 2);
        ran(&mut r, "acme/b", RULE, 0);
        r.findings.push(finding("acme/a", RULE, None));
        r.findings.push(Finding {
            line: 9,
            ..finding("acme/a", RULE, None)
        });
        let m = build(&r);
        assert_eq!(m.rows.len(), 1);
        assert_eq!(state(&m, RULE, "acme/a"), CellState::Violated { sites: 2 });
        assert_eq!(state(&m, RULE, "acme/b"), CellState::Clean);
        assert_eq!(m.rows[0].violated(), vec![("acme/a", 2)]);
        assert_eq!(m.rows[0].clean(), vec!["acme/b"]);
    }

    #[test]
    fn a_rule_violated_in_one_service_and_not_applicable_in_another_is_no_row() {
        let mut r = report(&["acme/a", "acme/b"]);
        ran(&mut r, "acme/a", RULE, 1);
        r.findings.push(finding("acme/a", RULE, None));
        r.ledger.record_rule(
            "acme/b",
            RULE,
            RuleTier::Semantic,
            false,
            Some("no rust files matched this scan's file set".to_string()),
            0,
            0,
        );
        assert!(build(&r).rows.is_empty());
    }

    #[test]
    fn a_service_the_rule_is_not_bound_to_is_not_applicable_and_never_clean() {
        let mut r = report(&["acme/a", "acme/b", "acme/c"]);
        r.ledger
            .note_rule_scope(RULE, &["acme/a".to_string(), "acme/b".to_string()]);
        ran(&mut r, "acme/a", RULE, 1);
        ran(&mut r, "acme/b", RULE, 0);
        r.findings.push(finding("acme/a", RULE, None));
        let m = build(&r);
        assert!(matches!(
            state(&m, RULE, "acme/c"),
            CellState::NotApplicable { .. }
        ));
    }

    #[test]
    fn a_service_whose_rule_was_judged_not_a_problem_here_is_never_a_clean_cell() {
        // Violated in a; in b the model looked and judged the rule's letter unmet but harmless.
        // That is not "checked and compliant": no clean cell, so no row, and the cell says so.
        let mut r = report(&["acme/a", "acme/b"]);
        ran(&mut r, "acme/a", RULE, 1);
        r.ledger.note_not_a_problem_rule("acme/b", RULE);
        ran(&mut r, "acme/b", RULE, 0);
        r.findings.push(finding("acme/a", RULE, None));
        let m = build(&r);
        assert!(m.rows.is_empty(), "{:?}", m.rows);
        assert!(matches!(
            r.ledger.cell_state(RULE, "acme/b", true),
            CellState::NotReviewed { reason } if reason.contains("not shown")
        ));
    }

    /// #487 round 1: a row with a violated, a clean and a judged-not-a-problem cell keeps all
    /// three, and every cell's label (printed on the Patterns across services sheet and in the
    /// PDF's data) holds no word of the framework wording contract.
    #[test]
    fn every_cell_label_of_a_row_holds_no_framework_claim_word() {
        let mut r = report(&["acme/a", "acme/b", "acme/c"]);
        ran(&mut r, "acme/a", RULE, 1);
        ran(&mut r, "acme/b", RULE, 0);
        r.ledger.note_not_a_problem_rule("acme/c", RULE);
        ran(&mut r, "acme/c", RULE, 0);
        r.findings.push(finding("acme/a", RULE, None));
        let m = build(&r);
        assert_eq!(m.rows.len(), 1, "{:?}", m.rows);
        assert!(matches!(
            state(&m, RULE, "acme/a"),
            CellState::Violated { .. }
        ));
        assert_eq!(state(&m, RULE, "acme/b"), CellState::Clean);
        assert!(matches!(
            state(&m, RULE, "acme/c"),
            CellState::NotReviewed { .. }
        ));
        let registry = camerata_rules::FrameworkRegistry::bundled().expect("the registry");
        for repo in ["acme/a", "acme/b", "acme/c"] {
            let label = crate::report_export::pattern_cell_label(&state(&m, RULE, repo));
            let hits = camerata_rules::framework_claim_hits(&label, &registry);
            assert!(hits.is_empty(), "{repo}: {label:?}: {hits:?}");
        }
    }

    #[test]
    fn a_service_with_nothing_recorded_is_not_reviewed_never_clean() {
        let mut r = report(&["acme/a", "acme/b", "acme/c"]);
        ran(&mut r, "acme/a", RULE, 1);
        ran(&mut r, "acme/b", RULE, 0);
        r.findings.push(finding("acme/a", RULE, None));
        let m = build(&r);
        assert!(matches!(
            state(&m, RULE, "acme/c"),
            CellState::NotReviewed { .. }
        ));
    }

    #[test]
    fn a_missing_finding_alone_never_makes_a_clean_cell() {
        // Violated in a, and b has no ledger entry at all: no clean cell, so no row.
        let mut r = report(&["acme/a", "acme/b"]);
        ran(&mut r, "acme/a", RULE, 1);
        r.findings.push(finding("acme/a", RULE, None));
        assert!(build(&r).rows.is_empty());
        // A repo whose review failed is not reviewed, so it is no clean cell either.
        r.ledger.record_rule(
            "acme/b",
            RULE,
            RuleTier::Semantic,
            false,
            Some(format!(
                "{}: boom",
                crate::scan_ledger::AI_AUDIT_FAILED_MARKER
            )),
            0,
            0,
        );
        assert!(build(&r).rows.is_empty());
    }

    #[test]
    fn a_check_that_ran_on_part_of_the_code_is_not_reviewed() {
        let mut r = report(&["acme/a", "acme/b", "acme/c"]);
        ran(&mut r, "acme/a", RULE, 1);
        r.findings.push(finding("acme/a", RULE, None));
        ran(&mut r, "acme/b", RULE, 0);
        ran(&mut r, "acme/c", RULE, 0);
        r.ledger
            .note_partial_rule(RULE, "acme/c", "spend limit reached");
        let m = build(&r);
        assert_eq!(state(&m, RULE, "acme/b"), CellState::Clean);
        assert!(matches!(
            state(&m, RULE, "acme/c"),
            CellState::NotReviewed { .. }
        ));
    }

    #[test]
    fn a_followed_convention_is_clean_and_a_check_that_could_not_complete_is_not() {
        use camerata_api_types::audit::{
            ConventionObservedKind, NotAssessedKind, NotAssessedReason,
        };
        let mut r = report(&["acme/a", "acme/b", "acme/c"]);
        ran(&mut r, "acme/a", RULE, 1);
        r.findings.push(finding("acme/a", RULE, None));
        ran(&mut r, "acme/b", RULE, 1);
        r.findings.push(finding(
            "acme/b",
            RULE,
            Some(FindingKind::ConventionObserved(ConventionObservedKind {
                convention_option_id: "cursor".to_string(),
                convention_label: "cursor pagination".to_string(),
                standard_source: None,
                differs_from_default: None,
                other_places: 0,
                open_places: 0,
                checked_places: None,
            })),
        ));
        ran(&mut r, "acme/c", RULE, 1);
        r.findings.push(finding(
            "acme/c",
            RULE,
            Some(FindingKind::NotAssessed(NotAssessedKind {
                reason: NotAssessedReason::PassFailed,
                reason_detail: String::new(),
            })),
        ));
        let m = build(&r);
        assert_eq!(state(&m, RULE, "acme/b"), CellState::Clean);
        assert!(matches!(
            state(&m, RULE, "acme/c"),
            CellState::NotReviewed { .. }
        ));
    }

    #[test]
    fn two_problems_of_a_rule_on_one_line_are_one_place() {
        let mut r = report(&["acme/a", "acme/b"]);
        ran(&mut r, "acme/a", RULE, 2);
        ran(&mut r, "acme/b", RULE, 0);
        r.findings.push(finding("acme/a", RULE, None));
        r.findings.push(finding("acme/a", RULE, None));
        assert_eq!(
            state(&build(&r), RULE, "acme/a"),
            CellState::Violated { sites: 1 }
        );
    }

    #[test]
    fn a_missing_convention_and_the_places_of_a_followed_one_are_no_places() {
        use camerata_api_types::audit::{ConventionObservedKind, NoConventionKind};
        let mut r = report(&["acme/a", "acme/b"]);
        ran(&mut r, "acme/a", RULE, 1);
        ran(&mut r, "acme/b", RULE, 1);
        r.findings.push(finding(
            "acme/a",
            RULE,
            Some(FindingKind::NoConvention(NoConventionKind {
                observed_options: Vec::new(),
                left_to_client: false,
            })),
        ));
        let mut followed = finding(
            "acme/b",
            RULE,
            Some(FindingKind::ConventionObserved(ConventionObservedKind {
                convention_option_id: "cursor".to_string(),
                convention_label: "cursor pagination".to_string(),
                standard_source: None,
                differs_from_default: None,
                other_places: 0,
                open_places: 0,
                checked_places: None,
            })),
        );
        followed.also_locations = vec![crate::onboard::MergedLocation::site(
            "acme/b", "src/x.ts", 9, RULE, "x", false,
        )];
        r.findings.push(followed);
        let m = build(&r);
        // Not clean: the code has no one way to follow.
        assert_eq!(state(&m, RULE, "acme/a"), CellState::Violated { sites: 0 });
        assert_eq!(state(&m, RULE, "acme/b"), CellState::Clean);
    }

    #[test]
    fn a_finding_makes_a_cell_violated_even_when_the_ledger_says_clean() {
        let mut r = report(&["acme/a", "acme/b"]);
        ran(&mut r, "acme/a", RULE, 0);
        ran(&mut r, "acme/b", RULE, 0);
        r.findings.push(finding("acme/a", RULE, None));
        let m = build(&r);
        assert_eq!(state(&m, RULE, "acme/a"), CellState::Violated { sites: 1 });
    }

    #[test]
    fn a_site_absorbed_into_another_rules_row_still_counts_for_its_own_repo() {
        let mut r = report(&["acme/a", "acme/b"]);
        ran(&mut r, "acme/a", RULE, 1);
        ran(&mut r, "acme/a", "OTHER-RULE-1", 1);
        ran(&mut r, "acme/b", RULE, 0);
        let mut host = finding("acme/a", "OTHER-RULE-1", None);
        host.also_locations = vec![crate::onboard::MergedLocation::site(
            "acme/a", "src/x.ts", 9, RULE, "x", false,
        )];
        r.findings.push(host);
        let m = build(&r);
        assert_eq!(state(&m, RULE, "acme/a"), CellState::Violated { sites: 1 });
    }

    #[test]
    fn ruling_out_a_row_leaves_another_rules_absorbed_site_in_another_service_open() {
        let mut r = report(&["acme/api", "acme/web"]);
        ran(&mut r, "acme/api", "RULE-A", 1);
        ran(&mut r, "acme/web", "RULE-B", 1);
        let mut host = finding("acme/api", "RULE-A", None);
        host.also_locations = vec![crate::onboard::MergedLocation::site(
            "acme/web", "src/w.ts", 4, "RULE-B", "w", false,
        )];
        r.findings.push(host);
        let ruled = |f: &Finding| f.rule_id == "RULE-A";
        assert_eq!(
            cell_with(&r, "RULE-A", "acme/api", &ruled),
            CellState::Clean,
            "the ruled-out row's own rule is cleared"
        );
        assert_eq!(
            cell_with(&r, "RULE-B", "acme/web", &ruled),
            CellState::Violated { sites: 1 },
            "a ruling on the host does not rule out the other rule's absorbed site"
        );
    }

    #[test]
    fn ruling_out_a_row_leaves_a_rule_it_also_matches_open_but_clears_its_flagged_sources() {
        let mut r = report(&["acme/api", "acme/web"]);
        ran(&mut r, "acme/api", "RULE-A", 1);
        ran(&mut r, "acme/api", "RULE-C", 1);
        ran(&mut r, "acme/api", "RULE-D", 1);
        let mut host = finding("acme/api", "RULE-A", None);
        host.also_matches = vec!["RULE-C".to_string()];
        host.flagged_by = vec![crate::review_tree::FlaggedBy {
            rule_id: "RULE-D".to_string(),
            tool: None,
            site_key: "k".to_string(),
            path: "src/index.ts".to_string(),
            line: 3,
        }];
        r.findings.push(host);
        let ruled = |f: &Finding| f.rule_id == "RULE-A";
        assert_eq!(
            cell_with(&r, "RULE-C", "acme/api", &ruled),
            CellState::Violated { sites: 1 }
        );
        assert_eq!(
            cell_with(&r, "RULE-D", "acme/api", &ruled),
            CellState::Clean
        );
    }

    #[test]
    fn the_dependency_audit_is_not_a_pattern() {
        let mut r = report(&["acme/a", "acme/b"]);
        ran(&mut r, "acme/a", crate::dep_audit::DEP_AUDIT_RULE_ID, 1);
        ran(&mut r, "acme/b", crate::dep_audit::DEP_AUDIT_RULE_ID, 0);
        r.findings
            .push(finding("acme/a", crate::dep_audit::DEP_AUDIT_RULE_ID, None));
        assert!(build(&r).rows.is_empty());
    }

    #[test]
    fn one_repo_has_no_matrix() {
        let mut r = report(&["acme/a"]);
        ran(&mut r, "acme/a", RULE, 1);
        r.findings.push(finding("acme/a", RULE, None));
        let m = build(&r);
        assert!(!m.is_present());
        assert!(m.rows.is_empty());
    }

    fn matrix_with_one_row() -> PatternsAcrossServices {
        let mut r = report(&["acme/a", "acme/b", "acme/c"]);
        ran(&mut r, "acme/a", RULE, 1);
        r.findings.push(finding("acme/a", RULE, None));
        ran(&mut r, "acme/b", RULE, 0);
        r.ledger.record_rule(
            "acme/c",
            RULE,
            RuleTier::Semantic,
            false,
            Some("no rust files matched this scan's file set".to_string()),
            0,
            0,
        );
        build(&r)
    }

    fn theme(rules: &[&str], repos: &[&str]) -> Theme {
        Theme {
            name: "Pagination".to_string(),
            rule_ids: rules.iter().map(ToString::to_string).collect(),
            repos: repos.iter().map(ToString::to_string).collect(),
            note: "n".to_string(),
        }
    }

    #[test]
    fn a_theme_citing_only_what_the_matrix_holds_is_kept() {
        let m = matrix_with_one_row();
        let kept = keep_valid_themes(vec![theme(&[RULE], &["acme/a", "acme/b"])], &m);
        assert_eq!(kept.len(), 1);
    }

    #[test]
    fn a_theme_citing_a_rule_a_service_or_a_cell_the_matrix_lacks_is_dropped() {
        let m = matrix_with_one_row();
        // A rule that is not a row.
        assert!(keep_valid_themes(vec![theme(&["MADE-UP-1"], &["acme/a"])], &m).is_empty());
        // A service that is not in the matrix.
        assert!(keep_valid_themes(vec![theme(&[RULE], &["acme/ghost"])], &m).is_empty());
        // A service whose only cell for the rule is not applicable.
        assert!(keep_valid_themes(vec![theme(&[RULE], &["acme/c"])], &m).is_empty());
        // Nothing cited.
        assert!(keep_valid_themes(vec![theme(&[], &["acme/a"])], &m).is_empty());
        assert!(keep_valid_themes(vec![theme(&[RULE], &[])], &m).is_empty());
        // One good theme among bad ones survives alone.
        let kept = keep_valid_themes(
            vec![
                theme(&["MADE-UP-1"], &["acme/a"]),
                theme(&[RULE], &["acme/a"]),
            ],
            &m,
        );
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].rule_ids, vec![RULE.to_string()]);
    }

    #[test]
    fn the_sentence_is_the_fixed_wording_with_no_dashes_and_no_serial_comma() {
        let s = pattern_sentence("pagination");
        assert_eq!(
            s,
            "These services handle pagination differently. If that is intended, record it as a \
             convention; if not, a shared library or a written standard would close the gap."
        );
        assert!(!s.contains('\u{2014}') && !s.contains('\u{2013}'));
    }

    #[test]
    fn a_cell_serializes_with_its_state_flattened() {
        let cell = RepoRuleCell {
            repo: "acme/a".to_string(),
            state: CellState::Violated { sites: 3 },
        };
        let v = serde_json::to_value(&cell).unwrap();
        assert_eq!(v["repo"], "acme/a");
        assert_eq!(v["state"], "violated");
        assert_eq!(v["sites"], 3);
        let back: RepoRuleCell = serde_json::from_value(v).unwrap();
        assert_eq!(back, cell);
        let na = serde_json::to_value(RepoRuleCell {
            repo: "r".to_string(),
            state: CellState::NotApplicable {
                reason: "x".to_string(),
            },
        })
        .unwrap();
        assert_eq!(na["state"], "not_applicable");
        assert_eq!(na["reason"], "x");
    }
}
