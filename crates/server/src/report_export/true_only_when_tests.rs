//! Sentences that used to be printed whatever the inspection held.

use super::counts::ReportCounts;
use super::tests::{empty_opts, finding, report_with};
use super::*;
use crate::scan_ledger::{RuleTier, NO_WIRED_DETECTOR_REASON};
use crate::xlsx_export::vocabulary as v;

fn nothing_to_do() -> ReportCounts {
    ReportCounts::default()
}

#[test]
fn next_steps_names_no_fix_when_there_is_none() {
    for state in [ReviewState::Raw, ReviewState::Reviewed] {
        let text = counts_prose::next_steps(&nothing_to_do(), false, state, false);
        assert!(!text.contains("the fixes above"), "{text}");
        assert!(!text.contains("once the fixes are in"), "{text}");
        assert!(text.contains("leaves no fix to do"), "{text}");
    }
    let mut upgrades = nothing_to_do();
    upgrades.tasks.by_severity.high = 1;
    let text = counts_prose::next_steps(&upgrades, false, ReviewState::Reviewed, false);
    assert!(text.contains("the fixes above"), "{text}");
}

/// The reviewer can rule rows out and decide on advisories without one open place being read in
/// person. "I did not review any place" and "the engine checked every place" are false then, and
/// the Dependencies sheet of the same package says Yes under Reviewed in person.
#[test]
fn a_zero_of_open_places_never_reads_as_no_review_at_all() {
    let mut c = nothing_to_do();
    c.rows.total = 6;
    c.rows.ruled_out = 6;
    let line = counts_prose::methodology_line(&c, ReviewState::Reviewed);
    let method = ai_tier_note_for(
        ReviewState::Reviewed,
        0,
        1,
        &MethodFacts {
            finder: FinderRan::Agent,
            ..MethodFacts::default()
        },
    );
    let start = v::review_line(&c.review);
    for text in [&line, &method, &start] {
        for claim in [
            "reviewed in person.",
            "reviewed in person;",
            "any place in person;",
            "engine checked every place",
            "every place was checked by the engine",
        ] {
            assert!(!text.contains(claim), "{claim:?} in {text}");
        }
        assert!(
            text.contains(v::ALL_PROBLEMS),
            "it says which places: {text}"
        );
    }
}

#[test]
fn the_methodology_line_does_not_count_the_not_checked_sheet() {
    let line = counts_prose::methodology_line(&nothing_to_do(), ReviewState::Reviewed);
    assert!(
        !line.contains("0 not checked rows"),
        "the Not checked sheet can hold rows beside this 0: {line}"
    );
}

#[test]
fn a_draft_never_says_every_problem_is_the_models_own() {
    let facts = MethodFacts {
        finder: FinderRan::Agent,
        ..MethodFacts::default()
    };
    let text = ai_tier_note_for(ReviewState::Raw, 0, 1, &facts);
    assert!(!text.contains("the model's own"), "{text}");
}

#[test]
fn the_readme_promises_no_file_for_a_sheet_that_has_none() {
    let readme = crate::product_export_readme("acme", &Default::default(), false);
    assert!(
        !readme.contains("One file for each table of the workbook, as"),
        "{readme}"
    );
    assert!(readme.contains("full list"), "{readme}");
}

#[test]
fn a_run_without_the_deterministic_checks_never_says_they_ran() {
    let mut report = crate::release_gate::tests::scan_report();
    report.ledger.record_rule(
        "acme/portal",
        "SEC-NO-HARDCODED-SECRETS-1",
        crate::scan_ledger::RuleTier::Deterministic,
        false,
        Some(crate::scan_ledger::DETERMINISTIC_DESELECTED_REASON.to_string()),
        0,
        0,
    );
    let sealed = report.seal();
    let json = build_report_json(
        &ReviewedReport::unreviewed(&sealed, &Default::default()),
        None,
        &ReportOptions::default(),
    );
    let note = &json.methodology.deterministic_note;
    assert!(
        note.starts_with("The deterministic checks did not run in this inspection"),
        "{note}"
    );
}

const REPO: &str = "owner/repo";
const RULE: &str = "SEC-NO-HARDCODED-SECRETS-1";

fn json_of(report: crate::onboard::ScanReport) -> AuditReportJson {
    build_report_json(
        &ReviewedReport::unreviewed(&report.seal(), &Default::default()),
        None,
        &empty_opts(),
    )
}

/// An area whose status says Clean while its own row counts open problems contradicts itself.
#[test]
fn an_area_with_an_open_problem_of_any_severity_is_never_clean() {
    for (severity, status) in [
        ("critical", "Action-needed"),
        ("high", "Action-needed"),
        ("medium", "Attention"),
        ("low", "Attention"),
    ] {
        let json = json_of(report_with(
            vec![finding(RULE, "src/a.rs", 1, severity)],
            vec![RULE],
        ));
        assert_eq!(json.scorecard.rows[0].status, status, "{severity}");
    }
}

/// A rule with no file to look at also leaves a not-assessed row. That row is no reason to call
/// the area clean.
#[test]
fn an_area_with_nothing_to_check_is_never_clean() {
    let why = "no file in this inspection's file set is one this rule applies to";
    let rows = crate::ai_audit::not_assessed_findings(REPO, &[(RULE.to_string(), why.to_string())]);
    let mut report = report_with(rows, vec![RULE]);
    report.ledger.record_rule(
        REPO,
        RULE,
        RuleTier::Semantic,
        false,
        Some(why.into()),
        0,
        0,
    );
    let row = json_of(report).scorecard.rows[0].clone();
    assert_eq!(row.audited_rules, 0, "{row:?}");
    assert_ne!(row.status, "Clean", "{row:?}");
}

#[test]
fn a_rule_that_never_ran_is_not_said_to_be_reviewed_by_the_model() {
    let mut report = report_with(Vec::new(), vec![RULE]);
    report.ledger.record_rule(
        REPO,
        RULE,
        RuleTier::Architectural,
        false,
        Some(format!("has {NO_WIRED_DETECTOR_REASON}")),
        0,
        0,
    );
    let notes = json_of(report).methodology.failed_passes.join("\n");
    assert!(!notes.contains("reviewed by the model"), "{notes}");
    assert!(notes.contains("1 rule has no automatic check"), "{notes}");
}

/// The line above this list can say that many places were reviewed in person.
#[test]
fn an_empty_list_of_serious_problems_never_says_no_place_was_reviewed() {
    let template = include_str!("../../templates/audit_report.typ");
    assert!(!template.contains("No place was sent for review"));
}

#[test]
fn a_decision_on_one_place_never_says_it_covers_none() {
    let report = report_with(vec![finding(RULE, "src/a.rs", 1, "high")], vec![RULE]);
    let sealed = report.seal();
    let key = finding_key(&sealed.findings[0]);
    let store = crate::decisions::DecisionStore::new();
    let req = serde_json::from_value(serde_json::json!({
        "scope": "site", "key": key, "state": "confirmed"
    }))
    .expect("a request");
    let ctx = crate::decisions::DecisionCtx {
        run_id: "r1",
        engine_version: "0.0.0",
        now: "2026-12-01T00:00:00Z",
    };
    store.record_site("p", &req, ctx).expect("recorded");
    let reviewed = apply_overlay(&sealed, &store.list("p"), &[], &[]);
    let xlsx = crate::xlsx_export::build_workbook(&reviewed, None, &empty_opts()).expect("a book");
    let grid =
        crate::release_gate::xlsx_sheet_grid(&xlsx, v::REVIEWER_DECISIONS).expect("the sheet");
    let at = grid[0]
        .iter()
        .position(|h| h == v::H_PLACES_COVERED)
        .expect("the column");
    assert_eq!(grid[1].get(at).map(String::as_str), Some(""), "{grid:?}");
}

/// "Found no problems" is the first sentence a board reads. When rules did not run it says so.
#[test]
fn no_problems_found_says_at_once_which_rules_were_not_checked() {
    let narrative = |ran: bool| {
        let mut report = report_with(Vec::new(), vec![RULE]);
        let why = (!ran).then(|| "the inspection stopped before it ran".to_string());
        report
            .ledger
            .record_rule(REPO, RULE, RuleTier::Semantic, ran, why, 3, 0);
        json_of(report).executive_summary.narrative
    };
    assert_eq!(
        narrative(true),
        "The inspection found no problems to review in this run."
    );
    assert_eq!(
        narrative(false),
        "The inspection found no problems to review in this run. 1 rule was not fully checked, so \
         there may be problems this report does not show. The Not checked sheet names it."
    );
}

/// "Clean" is the one status that says an area was checked and nothing was found, so the chip of
/// an area that was not checked in full never looks like it.
#[test]
fn a_status_that_says_a_check_is_missing_never_has_the_clean_chip() {
    let template = include_str!("../../templates/audit_report.typ");
    let kinds = template
        .split("#let status_kind(status) = {")
        .nth(1)
        .and_then(|t| t.split("\n}").next())
        .expect("the status styles");
    let clean = kinds
        .split("{ \"clean\" }")
        .next()
        .expect("the clean style");
    for status in ["Not checked", "Partly checked", "Nothing to check"] {
        assert!(kinds.contains(status), "{status} has no style: {kinds}");
        assert!(
            !clean.contains(status),
            "{status} is styled as clean: {kinds}"
        );
    }
    let chip = template
        .split("#let chip(label, kind) = {")
        .nth(1)
        .and_then(|t| t.split("\n}").next())
        .expect("the chip");
    assert!(chip.contains("\"unchecked\""), "{chip}");
}
