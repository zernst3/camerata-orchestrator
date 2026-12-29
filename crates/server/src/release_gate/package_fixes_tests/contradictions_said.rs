//! No two statements of a package contradict each other: a convention and its departures, a healthy
//! line and a problem in the same matter, the scorecard and its total, the version a dependency Fix
//! is named by and the version of its example.

use camerata_api_types::audit::{
    ConventionObservedKind, DeviationKind, FindingKind, StandardSource,
};

use super::super::contradictions::contradictions;
use super::*;

/// One convention with all seven counted places following it, and one place found to depart by
/// another check.
fn followed_and_departed_from() -> ScanReport {
    let mut follows = row("SYN-A-1", "src/list.ts", 4, "info", "");
    follows.detail = crate::conventions::followed_sentence("Named exports", "SYN-A-1", 7, 0);
    follows.kind = Some(FindingKind::ConventionObserved(ConventionObservedKind {
        convention_option_id: "named".to_string(),
        convention_label: "Named exports".to_string(),
        standard_source: Some(StandardSource::Observed),
        differs_from_default: None,
        other_places: 0,
        open_places: 0,
        checked_places: Some(7),
    }));
    let mut departs = row("SYN-A-1", "src/page.ts", 9, "low", "A default export");
    departs.kind = Some(FindingKind::Deviation(DeviationKind {
        convention_option_id: Some("named".to_string()),
        convention_label: "Named exports".to_string(),
        standard_source: Some(StandardSource::Observed),
        differs_from_default: None,
        assessed_sites: Some(7),
        following_sites: Some(7),
        deviating_sites: 1,
    }));
    report_of(vec![follows, departs])
}

#[test]
fn a_convention_with_a_departure_never_reads_as_followed_without_exception() {
    let (entries, json) = written(followed_and_departed_from(), &HashMap::new());
    let conventions = sheet(&entries, v::YOUR_CONVENTIONS);
    assert_eq!(
        column(&conventions, v::H_HOW_CONSISTENTLY),
        [crate::xlsx_export::CONVENTION_STATUS_WITH_EXCEPTIONS]
    );
    let detail = &column(&conventions, v::H_MORE_DETAIL)[0];
    assert!(
        !detail.contains("consistently")
            && !detail.contains("Zero violations")
            && detail.contains("1 place departs from it"),
        "{detail}"
    );
    let departures = sheet(&entries, v::DEPARTURES);
    assert_eq!(
        column(&departures, v::H_CONVENTION_SOURCE),
        ["Observed in your code at 7 places. 1 place departs."]
    );
    assert!(
        json.conventions
            .followed_line
            .contains("followed with exceptions")
            && !json.conventions.followed_line.contains("consistently"),
        "{}",
        json.conventions.followed_line
    );
    agrees(&entries, &json);
}

#[tokio::test]
async fn a_healthy_line_names_the_problem_of_its_neighbour() {
    // The library's two rules on things that arrive twice: one is clean, one found a problem.
    let clean = "ARCH-IDEMPOTENCY-KEYS-1";
    let found = "ARCH-WEBHOOK-EVENT-DEDUP-1";
    let mut report = report_of(vec![row(
        found,
        "src/hook.ts",
        9,
        "high",
        "An event that comes twice is booked twice",
    )]);
    report.provenance.audited_rule_ids = vec![clean.to_string(), found.to_string()];
    let (entries, mut json) = written_with_the_library(report, &HashMap::new()).await;
    let line = &json.whats_healthy.rules[0];
    assert_eq!(line.rule_id, clean);
    assert!(
        line.beside_line
            .starts_with("A related rule did report a problem: ")
            && line.beside_line.contains(found),
        "{line:?}"
    );
    agrees(&entries, &json);
    json.whats_healthy.rules[0].beside_line.clear();
    let said = messages(&contradictions(&entries, &json));
    assert!(
        said.contains(found) && said.contains("is praised"),
        "{said}"
    );
}

#[test]
fn the_scorecard_says_why_its_areas_add_up_to_more_than_its_total() {
    // One line, two rules of two areas: one problem in both.
    let mut report = report_of(vec![
        row(
            "SEC-SYN-1",
            "src/a.ts",
            5,
            "high",
            "The query is built from text",
        ),
        row(
            "ARCH-SYN-1",
            "src/a.ts",
            5,
            "high",
            "The page reads the table itself",
        ),
        row(
            "SEC-SYN-1",
            "src/b.ts",
            9,
            "high",
            "The query is built from text",
        ),
    ]);
    report.findings[0].category = Some("Security".to_string());
    report.findings[1].category = Some("Architecture".to_string());
    let (entries, json) = written(report, &HashMap::new());
    let areas = crate::report_export::rule_results::problems_of_all_areas(&json.scorecard.rows);
    assert_eq!(
        (areas, json.counts.problems.total),
        (3, 2),
        "{:?}",
        json.scorecard
    );
    let why =
        "The areas add up to 3 and the total is 2, because a problem in several areas counts \
               once in the total.";
    assert!(
        json.scorecard.footnote.contains(why),
        "{}",
        json.scorecard.footnote
    );
    let start = sheet(&entries, v::START_HERE);
    assert!(start.iter().any(|r| r.first().is_some_and(|c| c == why)));
    agrees(&entries, &json);
    assert_eq!(v::areas_add_up_line(2, 2), "");
}

#[test]
fn the_rules_of_an_area_add_up() {
    use crate::report_export::rule_results::{scorecard_rules_line, ResultTally};
    let tally = |with_gap, nothing_to_check| ResultTally {
        with_gap,
        nothing_to_check,
        ..ResultTally::default()
    };
    for (line, wanted) in [
        (
            scorecard_rules_line(8, 4, 0, 0, tally(0, 6)),
            "14 rules: 4 clean, 4 with something reported, 6 with nothing to check",
        ),
        (
            scorecard_rules_line(6, 4, 1, 0, tally(0, 0)),
            "6 rules: 4 clean, 1 with something reported, 1 not counted as clean",
        ),
        (
            scorecard_rules_line(3, 1, 0, 1, tally(2, 0)),
            "4 rules: 1 clean, 2 with something reported (1 not fully checked), 1 not fully checked",
        ),
        (scorecard_rules_line(1, 1, 0, 0, tally(0, 0)), "1 rule: 1 clean"),
        (scorecard_rules_line(0, 0, 0, 0, tally(0, 0)), "0 rules"),
    ] {
        assert_eq!(line, wanted);
    }
}

/// Two advisories of one package with two fixed versions: the Fix has one version, the higher.
#[test]
fn a_dependency_fix_names_one_version() {
    let advisory = |id: &str, fixed: &str| {
        let mut f = row(
            crate::dep_audit::DEP_AUDIT_RULE_ID,
            "package-lock.json",
            0,
            "high",
            id,
        );
        f.snippet = "lodash@4.17.0".to_string();
        f.captures.insert("advisory".to_string(), id.to_string());
        f.captures
            .insert("osv_fixed_version".to_string(), fixed.to_string());
        f
    };
    let report = report_of(vec![
        advisory("SYN-ADV-1", "4.17.21"),
        advisory("SYN-ADV-2", "4.18.0"),
    ]);
    let (entries, json) = written(report, &HashMap::new());
    let plan = sheet(&entries, v::FIX_PLAN);
    let texts = [
        column(&plan, v::H_WHAT_TO_DO)[0].clone(),
        column(&plan, v::H_GENERAL_ADVICE)[0].clone(),
        tickets(&entries)[0]["Description"].clone(),
    ];
    assert!(texts[0].contains(">= 4.18.0"), "{texts:?}");
    assert!(texts.iter().all(|t| !t.contains("4.17.21")), "{texts:?}");
    agrees(&entries, &json);
}
