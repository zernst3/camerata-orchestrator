//! The one object that holds every count of the client package (single counts, work order A).
//!
//! Three units, never mixed: a row (one line the engine produced), a place (one repo, file and
//! line; "problem" in a client sentence is a place with a problem) and a fix (one cause, one
//! change). [`report_counts`] works every number out once from the final reviewed rows, after
//! every decision, merge, hold and severity bound is applied. The names are the client words of
//! `docs/glossary-operator.md`.
//!
//! The five identities hold by construction and are asserted in debug builds:
//!
//! 1. `rows.total = dependency + ruled_out + problem + convention + not_checked`
//! 2. `problems.total = needs_decision + for_action + accepted + information_only`
//! 3. `rows.problem + problems.beside_ruled_out = problems.total + rows.folded`
//! 4. `for_action = first + next + later`
//! 5. `problems.total = critical + high + medium + low`
//! 6. `fixes.to_do = fixes.by_severity.critical + high + medium + low`
//! 7. `fixes.to_do = tasks.total - tasks.of_several_fixes + tasks.fixes_in_those`: every Fix to do
//!    is in exactly one Task (#690)
//! 8. `tasks.total = tasks.by_severity.critical + high + medium + low`
//!
//! A place of another rule that a ruled-out row carries and that no problem row already holds
//! (`open_beside_ruled_out`) is a problem that needs a decision (fail closed): it has no row of
//! its own, so `problems.beside_ruled_out` counts it, at the severity of the ruled-out row that
//! carries it (the host's), never at the lowest.
//!
//! A place needs a decision when ANY row there is held (fail closed); "information only" is its
//! own class, apart from needs a decision. A place whose rows are accepted and information only
//! counts as information only: nobody has settled it.

use serde::{Deserialize, Serialize};

use super::ReportOptions;
use crate::review_tree::{place_key, places_of, FixClass};
use crate::xlsx_export::{CountKind, CountingView};

/// Every count of the package. Serialised whole as `counts` in the PDF data and `json/inspection.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportCounts {
    pub rows: RowCounts,
    pub problems: ProblemCounts,
    pub fixes: FixCounts,
    /// The Tasks: the things to do, each addressing one or more Fixes (#690).
    #[serde(default)]
    pub tasks: TaskCounts,
    pub other: OtherCounts,
    /// What was read in person, and the review budget.
    #[serde(default)]
    pub review: ReviewCounts,
}

/// What a person read, and the review budget that bounds it. The PDF and the workbook print these
/// words from here ([`crate::xlsx_export::vocabulary::review_line`]).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewCounts {
    /// Places (problems) where any row was reviewed in person: the number of "Reviewed in
    /// person" cells marked on the All problems sheet.
    pub reviewed_in_person: usize,
    /// How many places the review budget allows a person to read: from the review tree. `None`
    /// for a report with no review tree.
    pub review_budget: Option<usize>,
    /// No major finding (shown at critical or high severity, #1133) and no finding the finder was
    /// unsure of lacks a reviewer's decision of its own. Renamed from
    /// `every_critical_and_unsure_decided` when the highs came in; the old key is still read. The
    /// release gate refuses a package where this is false, so a client package states what a person
    /// read only when it is true ([`crate::release_gate::needs_decision`]).
    ///
    /// Worked out from the rows the package prints: it is also false while any row the package
    /// calls unsure (`needs_review`, or on Needs a decision) has no decision, whatever
    /// made it unsure.
    #[serde(alias = "every_critical_and_unsure_decided")]
    pub every_major_and_unsure_decided: bool,
    /// Places (problems) that wait for a reviewer's decision: the rows of the Needs a decision
    /// sheet.
    #[serde(default)]
    pub waiting_for_a_decision: usize,
    /// What the reviewer proposes to accept as a risk and the client has not confirmed, by what it
    /// is. All of it is open: it is in the counts of what is left to do as well.
    #[serde(default)]
    pub waiting_for_the_client: UndecidedCounts,
    /// What nobody decided or edited, by what it is.
    #[serde(default)]
    pub not_individually_reviewed: UndecidedCounts,
    /// What the reviewer edited and did not decide, by what it is. Nothing is in both counts.
    #[serde(default)]
    pub edited_not_decided: UndecidedCounts,
}

/// What of the package is in one undecided state: each stands in every file in the words of
/// `state`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UndecidedCounts {
    /// Places with a problem where at least one rule is undecided. Where the reviewer edited one
    /// of them and not another, the place counts as not individually reviewed.
    pub problems: usize,
    /// Dependency advisories.
    pub dependencies: usize,
    /// Conventions, followed or missing.
    pub conventions: usize,
    /// What the state is called in every file, and what it means: for a reader of the JSON alone.
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub meaning: String,
}

impl UndecidedCounts {
    /// The counts of what nobody decided or edited, with the words that explain them.
    pub fn of(problems: usize, dependencies: usize, conventions: usize) -> Self {
        use crate::xlsx_export::vocabulary as v;
        Self {
            problems,
            dependencies,
            conventions,
            state: v::NOT_INDIVIDUALLY_REVIEWED.to_string(),
            meaning: v::NOT_INDIVIDUALLY_REVIEWED_MEANING.to_string(),
        }
    }

    /// The counts of what waits for the client's confirmation, with the words that explain them.
    pub fn for_the_client(problems: usize, dependencies: usize, conventions: usize) -> Self {
        use crate::xlsx_export::vocabulary as v;
        Self {
            state: v::NEEDS_CLIENT_CONFIRMATION.to_string(),
            meaning: v::NEEDS_CLIENT_CONFIRMATION_MEANING.to_string(),
            ..Self::of(problems, dependencies, conventions)
        }
    }

    /// The counts of what the reviewer edited and did not decide, with the words that explain them.
    pub fn edited(problems: usize, dependencies: usize, conventions: usize) -> Self {
        use crate::xlsx_export::vocabulary as v;
        Self {
            state: v::EDITED_NOT_DECIDED.to_string(),
            meaning: v::EDITED_NOT_DECIDED_MEANING.to_string(),
            ..Self::of(problems, dependencies, conventions)
        }
    }
}

/// Rows: for the reconciliation line and the tool files only, never a client headline.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RowCounts {
    /// Every row of the reviewed report, dependency advisories included.
    pub total: usize,
    /// Rows of the dependency rule.
    pub dependency: usize,
    /// Rows a reviewer or the engine ruled out.
    pub ruled_out: usize,
    /// Defect and departure rows not ruled out.
    pub problem: usize,
    /// Problem rows that are not the head of their place.
    pub folded: usize,
    /// Convention and no convention rows not ruled out.
    pub convention: usize,
    /// Rows for a rule that could not be completed, not ruled out.
    pub not_checked: usize,
    /// Rows found by an outside tool, not reviewed by the model (not ruled out).
    pub tool_preview: usize,
}

/// Problems by the worst severity at the place.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeverityCounts {
    pub critical: usize,
    pub high: usize,
    pub medium: usize,
    pub low: usize,
}

/// Places (a problem is a place with at least one problem row).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProblemCounts {
    pub total: usize,
    pub by_severity: SeverityCounts,
    /// Problems where ANY row is held for a reviewer.
    pub needs_decision: usize,
    /// Problems not needing a decision with at least one row First, Next or Later.
    pub for_action: usize,
    pub first: usize,
    pub next: usize,
    pub later: usize,
    /// Problems whose every row is accepted risk.
    pub accepted: usize,
    /// Problems with no row to act on and none held, at least one information only.
    pub information_only: usize,
    /// Problems where any row was sent for review in person.
    pub escalated: usize,
    /// Problems that need a decision, by the worst severity at the place (they add up to
    /// `needs_decision`). The grid names them when it leaves them out.
    #[serde(default)]
    pub needs_decision_by_severity: SeverityCounts,
    /// Problems that are information only, by the worst severity at the place.
    #[serde(default)]
    pub information_only_by_severity: SeverityCounts,
    /// Problems with no row of their own: a place of another rule that a ruled-out row carries
    /// and that stays open. Each is also counted in `needs_decision`.
    #[serde(default)]
    pub beside_ruled_out: usize,
    /// Problems whose severity depends on a check nobody has made yet: places with at least one
    /// such row. Absent when there is none.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub depend_on_a_check: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FixCounts {
    /// Every fix.
    pub total: usize,
    /// Fixes with at least one place or advisory still to change: the Fix plan rows.
    pub to_do: usize,
    /// The Fixes to do (the Fix plan rows, `to_do`, including those that wait for a decision) by
    /// the severity the plan prints for each: the worst of its places still to fix (#626). This is what the cover, the narrative and the
    /// Start here sheet state as the headline: a package upgrade that covers 2,500 advisories is
    /// one Fix, so one critical, not 2,500. A row in no Fix (a report with no review tree) is in
    /// no Fix count, as it is on no plan row.
    #[serde(default)]
    pub by_severity: SeverityCounts,
    /// Fixes with a problem and nothing left to do: every problem is accepted as risk or covered
    /// by a baseline record or a waiver. They are not plan rows, so they are stated apart.
    #[serde(default)]
    pub accepted: usize,
}

/// Tasks (#690). A Task is one thing a developer needs to do: it covers one or more Fixes and is
/// one ticket of `csv/tickets.csv`. Every Fix to do is in exactly one Task, so the Tasks never
/// change a count of Fixes: `fixes.to_do = tasks.total - tasks.of_several_fixes +
/// tasks.fixes_in_those`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskCounts {
    /// Every Task: the tickets, and the rows of the Tasks sheet.
    pub total: usize,
    /// The Tasks by severity, each once at the highest severity among its Fixes. This is what the
    /// cover, the narrative and the Start here sheet state as the headline.
    pub by_severity: SeverityCounts,
    /// Tasks that cover several Fixes.
    pub of_several_fixes: usize,
    /// The Fixes those Tasks cover, together.
    pub fixes_in_those: usize,
}

/// How many places of client exceptions `json/inspection.json` lists; the rest is a number.
pub const PLACES_LISTED: usize = 100;

fn is_zero(n: &usize) -> bool {
    *n == 0
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OtherCounts {
    pub files_scanned: usize,
    pub repositories: usize,
    /// Rules the inspection declared it checked.
    pub rules_checked: usize,
    /// Selected rules the ledger shows as not checked in full somewhere they apply. "Found no
    /// problems" is never said without this number beside it.
    #[serde(default)]
    pub rules_with_gap: usize,
    /// Distinct rules with at least one problem row.
    pub rules_with_problems: usize,
    /// Waiver comments and baseline entries found in the client's repository and not honoured
    /// by a first inspection. The problems they cover are open.
    #[serde(default)]
    pub client_suppressions_found: usize,
    /// The first [`PLACES_LISTED`] places of those, named by path, line and kind.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub client_suppression_places: Vec<String>,
    /// How many places there are beyond the ones listed.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub client_suppression_places_not_listed: usize,
}

/// The one rule for where a problem's severity lands in the counts and in the severity-by-effort
/// grid: critical, high and medium stand for themselves and anything else (low, and a confirmed
/// info row) is low. The counts and the grid both call this, so they cannot disagree.
pub(crate) fn tier_of(severity: &str) -> &'static str {
    match severity {
        "critical" => "critical",
        "high" => "high",
        "medium" => "medium",
        _ => "low",
    }
}

/// The rank of a severity tier, worst first: 0 critical, 1 high, 2 medium, 3 low.
pub(crate) fn tier_rank(severity: &str) -> usize {
    match tier_of(severity) {
        "critical" => 0,
        "high" => 1,
        "medium" => 2,
        _ => 3,
    }
}

impl SeverityCounts {
    /// One more problem of `severity` (anything but critical, high and medium is low).
    pub fn add(&mut self, severity: &str) {
        match tier_of(severity) {
            "critical" => self.critical += 1,
            "high" => self.high += 1,
            "medium" => self.medium += 1,
            _ => self.low += 1,
        }
    }

    /// One more of the tier at `rank` (0 critical to 3 low).
    pub fn add_rank(&mut self, rank: usize) {
        match rank {
            0 => self.critical += 1,
            1 => self.high += 1,
            2 => self.medium += 1,
            _ => self.low += 1,
        }
    }

    /// The sum of the four.
    pub fn sum(&self) -> usize {
        self.critical + self.high + self.medium + self.low
    }
}

impl ReportCounts {
    /// The identities, as the list of those that do not hold (empty when all hold).
    pub fn identity_failures(&self) -> Vec<&'static str> {
        let (r, p) = (&self.rows, &self.problems);
        let mut out = Vec::new();
        if r.total != r.dependency + r.ruled_out + r.problem + r.convention + r.not_checked {
            out.push("source rows are not dependency + ruled out + problem + convention + not checked rows");
        }
        if p.total != p.needs_decision + p.for_action + p.accepted + p.information_only {
            out.push(
                "problems are not needs a decision + for action + accepted + information only",
            );
        }
        if r.problem + p.beside_ruled_out != p.total + r.folded {
            out.push(
                "problem rows and places beside a ruled out row are not problems + rows at a shared place",
            );
        }
        if p.for_action != p.first + p.next + p.later {
            out.push("for action is not first + next + later");
        }
        if self.fixes.by_severity.sum() != self.fixes.to_do {
            out.push("Fixes by severity do not add up to the Fixes to do");
        }
        let t = &self.tasks;
        if t.total + t.fixes_in_those != self.fixes.to_do + t.of_several_fixes
            || t.of_several_fixes > t.total
            || t.fixes_in_those < 2 * t.of_several_fixes
        {
            out.push("the Fixes to do are not each in exactly one Task");
        }
        if t.by_severity.sum() != t.total {
            out.push("Tasks by severity do not add up to the Tasks");
        }
        if p.total
            != p.by_severity.critical
                + p.by_severity.high
                + p.by_severity.medium
                + p.by_severity.low
        {
            out.push("problems are not critical + high + medium + low");
        }
        out
    }
}

/// The counts of `reviewed`, worked out once (see the module doc).
pub fn report_counts(
    reviewed: &crate::report_export::ReviewedReport,
    corpus: Option<&camerata_rules::RuleSet>,
    opts: &ReportOptions,
) -> ReportCounts {
    let view =
        crate::xlsx_export::counting_view(reviewed, corpus, &opts.chosen_options, opts.internal);
    let report = reviewed.report();
    let fixes = crate::review_tree::FixIndex::new(report.tree.as_ref(), &report.findings);
    let fixes_total = fixes.fixes().len();
    let fixes_to_do = fixes
        .fixes()
        .iter()
        .filter(|f| view.fix_ids_to_do.contains(&f.id))
        .count();
    let (rules_checked, rules_with_gap) = checked_and_gaps(reviewed);
    let mut counts = counts_of(
        &view,
        FixCounts {
            total: fixes_total,
            to_do: fixes_to_do,
            ..FixCounts::default()
        },
        OtherCounts {
            files_scanned: report.files_scanned,
            repositories: report.repos.len(),
            rules_checked,
            rules_with_gap,
            rules_with_problems: 0,
            client_suppressions_found: report.ledger.client_suppressions_found(),
            client_suppression_places: report
                .ledger
                .client_suppression_places()
                .take(PLACES_LISTED)
                .map(|p| p.named(report.repos.len() > 1))
                .collect(),
            client_suppression_places_not_listed: report
                .ledger
                .client_suppression_places_found()
                .saturating_sub(
                    report
                        .ledger
                        .client_suppression_places()
                        .take(PLACES_LISTED)
                        .count(),
                ),
        },
    );
    counts.review.review_budget = report.tree.as_ref().map(|t| t.budget.budget);
    counts.review.every_major_and_unsure_decided =
        crate::release_gate::needs_decision::undecided(&report.findings, reviewed)
            .next()
            .is_none()
            && !view
                .rows
                .iter()
                .any(|r| !r.ruled_out && r.unsure && r.undecided);
    counts
}

/// How many selected rules the ledger shows as checked and how many rules have a gap: the rule rows
/// of the Not checked sheet. A report with no ledger counts the selection, the only record it has.
fn checked_and_gaps(reviewed: &crate::report_export::ReviewedReport) -> (usize, usize) {
    reviewed.rule_outcomes().tally().map_or_else(
        || {
            let selected = &reviewed.report().provenance.audited_rule_ids;
            (selected.len(), 0)
        },
        |tally| (tally.checked, tally.with_gap),
    )
}

/// The counts of a counting view; split from [`report_counts`] so the arithmetic is testable on
/// plain rows.
pub(crate) fn counts_of(
    view: &CountingView,
    fixes: FixCounts,
    mut other: OtherCounts,
) -> ReportCounts {
    let live = || view.rows.iter().filter(|r| !r.ruled_out);
    let problem_rows: Vec<_> = live().filter(|r| r.kind == CountKind::Problem).collect();
    let places = places_of(problem_rows.iter().copied());

    let mut rows = RowCounts {
        dependency: view.dependency_rows,
        ruled_out: view.rows.iter().filter(|r| r.ruled_out).count(),
        problem: problem_rows.len(),
        convention: live().filter(|r| r.kind == CountKind::Convention).count(),
        not_checked: live().filter(|r| r.kind == CountKind::NotChecked).count(),
        tool_preview: live().filter(|r| r.tool_preview).count(),
        ..RowCounts::default()
    };
    rows.total = view.rows.len() + view.dependency_rows;
    rows.folded = places.iter().map(|p| p.members.len() - 1).sum();

    let mut p = ProblemCounts {
        total: places.len(),
        ..ProblemCounts::default()
    };
    let undecided = UndecidedCounts::of(
        places
            .iter()
            .filter(|p| p.members.iter().any(|m| m.undecided && !m.edited))
            .count(),
        view.dependencies_undecided,
        live()
            .filter(|r| r.kind == CountKind::Convention && r.undecided && !r.edited)
            .count(),
    );
    let edited_not_decided = UndecidedCounts::edited(
        places
            .iter()
            .filter(|p| p.members.iter().any(|m| m.undecided))
            .filter(|p| p.members.iter().all(|m| m.edited || !m.undecided))
            .count(),
        view.dependencies_edited,
        live()
            .filter(|r| r.kind == CountKind::Convention && r.undecided && r.edited)
            .count(),
    );
    let waiting_for_the_client = UndecidedCounts::for_the_client(
        places
            .iter()
            .filter(|p| p.members.iter().any(|m| m.waits_for_the_client))
            .count(),
        view.dependencies_waiting_for_the_client,
        live()
            .filter(|r| r.kind == CountKind::Convention && r.waits_for_the_client)
            .count(),
    );
    let reviewed_in_person = places
        .iter()
        .filter(|place| place.members.iter().any(|m| m.reviewed_in_person))
        .count();
    for place in &places {
        p.by_severity.add(&place.head.severity);
        match place.class {
            FixClass::NeedsDecision => {
                p.needs_decision += 1;
                p.needs_decision_by_severity.add(&place.head.severity);
            }
            FixClass::Order(order) => {
                p.for_action += 1;
                match order {
                    crate::review_tree::FixOrder::First => p.first += 1,
                    crate::review_tree::FixOrder::Next => p.next += 1,
                    crate::review_tree::FixOrder::Later => p.later += 1,
                }
            }
            FixClass::InformationOnly => {
                p.information_only += 1;
                p.information_only_by_severity.add(&place.head.severity);
            }
            FixClass::AcceptedRisk => p.accepted += 1,
        }
        if place.members.iter().any(|m| m.escalated) {
            p.escalated += 1;
        }
        if place.members.iter().any(|m| m.open_check) {
            p.depend_on_a_check += 1;
        }
    }
    // Fail closed: an open place a ruled-out row carries, that no problem row already holds, is
    // a problem that needs a decision.
    let held_places: std::collections::HashSet<_> = places
        .iter()
        .map(|pl| {
            place_key(
                &pl.head.repo,
                &pl.head.path,
                pl.head.line,
                &pl.head.rule_id,
                &pl.head.place_subject,
            )
        })
        .collect();
    let mut beside: std::collections::HashSet<_> = std::collections::HashSet::new();
    for site in &view.open_beside_ruled_out {
        let key = place_key(
            &site.repo,
            &site.path,
            site.line,
            &site.rule_id,
            &site.place_subject,
        );
        if !held_places.contains(&key) && beside.insert(key) {
            p.total += 1;
            p.needs_decision += 1;
            p.by_severity.add(&site.severity);
            p.needs_decision_by_severity.add(&site.severity);
            p.beside_ruled_out += 1;
        }
    }
    // A row fitted to a library rule counts under that rule (#696), as the gate recounts it.
    let distinct_rules: std::collections::BTreeSet<&str> =
        problem_rows.iter().map(|r| r.counted_rule_id()).collect();
    other.rules_with_problems = distinct_rules.len();

    let waiting_for_a_decision = p.needs_decision - p.beside_ruled_out;

    let mut fixes = fixes;
    for rank in &view.fix_severities_to_do {
        fixes.by_severity.add_rank(*rank);
    }
    fixes.accepted = view.fixes_accepted;
    let several = || view.tasks.iter().map(|(n, _)| *n).filter(|n| *n > 1);
    let mut tasks = TaskCounts {
        total: view.tasks.len(),
        of_several_fixes: several().count(),
        fixes_in_those: several().sum(),
        ..TaskCounts::default()
    };
    for (_, rank) in &view.tasks {
        tasks.by_severity.add_rank(*rank);
    }
    let counts = ReportCounts {
        rows,
        problems: p,
        fixes,
        tasks,
        other,
        review: ReviewCounts {
            reviewed_in_person,
            waiting_for_a_decision,
            waiting_for_the_client,
            not_individually_reviewed: undecided,
            edited_not_decided,
            ..ReviewCounts::default()
        },
    };
    debug_assert!(
        counts.identity_failures().is_empty(),
        "report counts break an identity: {:?}",
        counts.identity_failures()
    );
    counts
}
