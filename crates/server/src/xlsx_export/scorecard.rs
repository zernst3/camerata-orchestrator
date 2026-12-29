//! The area scorecard: one row for each area with its problems by severity, its rules and one word
//! for its state. The PDF, its data file and the workbook's Start here sheet print these rows, so
//! no two of them can say different things about an area (#1789).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::{kind_sheet, status_is_active, DepRow, Disposition, FindingRow, KindSheet};
use crate::dep_audit::DEP_AUDIT_RULE_ID;
use crate::report_export::rule_results::{scorecard_rules_line, ResultTally, RuleResult};
use crate::report_export::{category_for, dependency_claim, CategoryRowJson, ReviewedReport};

/// The column of a severity: critical, high, medium, low.
fn slot(severity: &str) -> usize {
    match severity {
        "critical" => 0,
        "high" => 1,
        "medium" => 2,
        _ => 3,
    }
}

/// Whether a problem still has to be dealt with. `Confirmed` is open: the reviewer established that
/// it is real, which is the opposite of it having been dealt with.
fn still_open(disposition: Option<Disposition>) -> bool {
    match disposition {
        Some(Disposition::Ignored | Disposition::BaselineAccepted | Disposition::WaivedInline) => {
            false
        }
        Some(
            Disposition::Unresolved
            | Disposition::Confirmed
            | Disposition::AwaitsClient
            | Disposition::TechDebtNow
            | Disposition::TechDebtLater,
        )
        | None => true,
    }
}

/// How many known vulnerabilities there are by severity: each row of the Dependencies sheet once.
pub(super) fn advisory_counts(deps: &[DepRow]) -> [usize; 4] {
    let mut counts = [0; 4];
    for d in deps {
        counts[slot(&d.severity)] += 1;
    }
    counts
}

/// The rules a merge folded into this row (C5-1 and H6). They fired as well as the row's own rule.
fn folded_rules(r: &FindingRow) -> impl Iterator<Item = &str> {
    let matches = r.also_match_ids.iter();
    let sites = r.also_locations.iter().map(|s| &s.rule_id);
    matches.chain(sites).map(|id| r.counted_id_of(id))
}

/// The area of every rule the scorecard and the coverage table list. It is the area the rule file
/// says. A rule whose file says none (a client's own rule) stands where its first finding stands, so
/// the rule and what it found are read together. Every rule has one area.
pub(super) struct RuleAreas<'a> {
    of_rows: HashMap<&'a str, &'a str>,
    corpus: Option<&'a camerata_rules::RuleSet>,
}

impl<'a> RuleAreas<'a> {
    pub(super) fn of(rows: &'a [FindingRow], corpus: Option<&'a camerata_rules::RuleSet>) -> Self {
        let mut of_rows = HashMap::new();
        let live = || rows.iter().filter(|r| !r.is_fp);
        let own = live().map(|r| (r.counted_rule_id(), r));
        // Then the rules that only fired inside another rule's row.
        let folded = live().flat_map(|r| folded_rules(r).map(move |id| (id, r)));
        for (rule, r) in own.chain(folded) {
            if !crate::review_tree::has_area_of_its_own(rule, corpus) {
                of_rows.entry(rule).or_insert(r.category.as_str());
            }
        }
        Self { of_rows, corpus }
    }

    pub(super) fn area(&self, rule_id: &str) -> String {
        match self.of_rows.get(rule_id) {
            Some(area) => area.to_string(),
            None => category_for(rule_id, self.corpus),
        }
    }
}

/// What is known of one area.
#[derive(Default)]
struct AreaFacts {
    /// Problems by severity, accepted ones included.
    problems: [usize; 4],
    /// Those that are open.
    open: [usize; 4],
    /// A rule of this area has an open problem that is listed under another area.
    open_elsewhere: bool,
    /// The rules that found something here, and those of this area that found something anywhere.
    fired: BTreeSet<String>,
}

/// The one word for the state of an area. "Clean" is said only of an area whose rules were checked in
/// full and that has nothing open.
fn status_word(
    facts: &AreaFacts,
    checked: usize,
    tally: &ResultTally,
    left_out: bool,
) -> &'static str {
    if facts.open[0] + facts.open[1] > 0 {
        "Action-needed"
    } else if facts.open[2] + facts.open[3] > 0 || facts.open_elsewhere {
        "Attention"
    } else if checked > 0 {
        if tally.with_gap > 0 || left_out {
            "Partly checked"
        } else {
            "Clean"
        }
    } else if tally.partly > 0 {
        "Partly checked"
    } else if tally.with_gap > 0 || left_out {
        "Not checked"
    } else {
        "Nothing to check"
    }
}

/// The rows of the scorecard, the areas that need the reader first.
///
/// Problems are counted as the All problems sheet lists them ([`super::sheets::problem_counts`]) and
/// every known vulnerability counts once in the area of the dependency check.
pub(super) fn scorecard_rows(
    reviewed: &ReviewedReport,
    rows: &[FindingRow],
    deps: &[DepRow],
    corpus: Option<&camerata_rules::RuleSet>,
) -> Vec<CategoryRowJson> {
    let report = reviewed.report();
    let outcomes = reviewed.rule_outcomes();
    let areas = RuleAreas::of(rows, corpus);
    let dependency_area = areas.area(DEP_AUDIT_RULE_ID);
    let selected = &report.provenance.audited_rule_ids;

    let mut by_area = facts_by_area(rows, &areas, |rule| {
        selected.iter().any(|s| s == rule) || corpus.is_some_and(|c| c.get_by_id(rule).is_some())
    });
    if !deps.is_empty() {
        let facts = by_area.entry(dependency_area.clone()).or_default();
        facts.fired.insert(DEP_AUDIT_RULE_ID.to_string());
        for (i, n) in advisory_counts(deps).into_iter().enumerate() {
            facts.problems[i] += n;
        }
        for d in deps {
            if status_is_active(&d.status) && still_open(d.disposition_kind) {
                facts.open[slot(&d.severity)] += 1;
            }
        }
    }
    // An area with rules and no finding gets its row too, and so does the area of a rule the engine
    // always runs when that rule was not checked.
    let unselected: Vec<(&str, RuleResult)> = outcomes.unselected_gaps().collect();
    for rid in selected.iter().map(String::as_str) {
        by_area.entry(areas.area(rid)).or_default();
    }
    for (rid, _) in &unselected {
        by_area.entry(areas.area(rid)).or_default();
    }

    let mut out: Vec<CategoryRowJson> = Vec::new();
    for (area, facts) in &by_area {
        let of_area: BTreeSet<&str> = selected
            .iter()
            .map(String::as_str)
            .filter(|rid| areas.area(rid) == *area)
            .collect();
        // Each selected rule counts by what the ledger says of it. A row under the rule (a
        // convention, or a problem a reviewer moved to another area) keeps it from reading clean
        // here. A report with no ledger has only its findings to go by.
        let result_of = |rid: &&str| {
            let has_row = facts.fired.contains(*rid);
            match outcomes.get(rid).map(|o| (o.result, o.gap)) {
                Some((RuleResult::Clean, gap)) if has_row => (RuleResult::NotShownClean, gap),
                None if has_row => (RuleResult::NotShownClean, false),
                Some(outcome) => outcome,
                None => (RuleResult::Clean, false),
            }
        };
        let tally = ResultTally::of(of_area.iter().map(result_of)).with_unselected_gaps(
            unselected
                .iter()
                .filter(|(rid, _)| areas.area(rid) == *area)
                .map(|(_, result)| *result),
        );
        // C4-P2: beside the selected rules, every other rule that found something here was checked:
        // you cannot find a violation of a rule you never checked. "Clean" is said of a selected
        // rule only.
        let others = facts.fired.iter().filter(|r| !of_area.contains(r.as_str()));
        let checked = tally.checked + others.count();
        let gaps_in_checked = of_area
            .iter()
            .map(result_of)
            .filter(|(result, gap)| *gap && result.checked())
            .count()
            + unselected
                .iter()
                .filter(|(rid, _)| areas.area(rid) == *area && facts.fired.contains(*rid))
                .count();
        let not_clean = of_area
            .iter()
            .filter(|rid| !facts.fired.contains(**rid))
            .filter(|rid| matches!(result_of(rid), (RuleResult::NotShownClean, false)))
            .count();
        let left_out = *area == dependency_area && !dependency_claim::fully_checked(report);
        let [critical, high, medium, low] = facts.problems;
        out.push(CategoryRowJson {
            category: area.clone(),
            critical,
            high,
            medium,
            low,
            status: status_word(facts, checked, &tally, left_out).to_string(),
            audited_rules: checked,
            clean_rules: tally.clean,
            rules_with_gap: tally.with_gap,
            rules_nothing_to_check: tally.nothing_to_check,
            rules_line: scorecard_rules_line(
                checked,
                tally.clean,
                not_clean,
                gaps_in_checked,
                tally,
            ),
        });
    }
    out.sort_by(|a, b| (rank(&a.status), &a.category).cmp(&(rank(&b.status), &b.category)));
    out
}

fn rank(status: &str) -> u8 {
    match status {
        "Action-needed" => 0,
        "Attention" => 1,
        "Not checked" | "Partly checked" => 2,
        _ => 3,
    }
}

/// The problems and the rules that found something, by area. A rule for which `is_ours` says yes
/// also counts in its own area when its finding is listed in another one (a reviewer moved it, or
/// a merge folded it into another rule's row), so its own area never calls it clean.
fn facts_by_area(
    rows: &[FindingRow],
    areas: &RuleAreas,
    is_ours: impl Fn(&str) -> bool,
) -> BTreeMap<String, AreaFacts> {
    let mut by_area: BTreeMap<String, AreaFacts> = BTreeMap::new();
    let live = || rows.iter().filter(|r| !r.is_fp);
    for (area, counts) in super::sheets::problem_counts(live()) {
        by_area.entry(area).or_default().problems = counts;
    }
    let open =
        |r: &FindingRow| kind_sheet(r) == KindSheet::Findings && still_open(r.disposition_kind);
    for (area, counts) in super::sheets::problem_counts(live().filter(|r| open(r))) {
        by_area.entry(area).or_default().open = counts;
    }
    for r in live() {
        let rule = r.counted_rule_id();
        let here = by_area.entry(r.category.clone()).or_default();
        here.fired.insert(rule.to_string());
        let own = is_ours(rule).then_some(rule);
        for id in own.into_iter().chain(folded_rules(r)) {
            let area = areas.area(id);
            let elsewhere = area != r.category;
            let facts = by_area.entry(area).or_default();
            facts.fired.insert(id.to_string());
            facts.open_elsewhere |= elsewhere && open(r);
        }
    }
    by_area
}
