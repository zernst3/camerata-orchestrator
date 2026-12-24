//! What one repetition shows, over made-up reports and the key of a real case. The judgement is
//! read as it is kept, so the tests also hold the words of the results file.

use camerata_server::onboard::ScanReport;
use serde_json::{json, Value};

use super::case::{cases_root, load, Case};
use super::judge::judge;

const RULE: &str = "PYTHON-NO-BLOCKING-IO-ASYNC-1";

fn case() -> Case {
    let mut cases = load(&cases_root(), RULE).expect("the case reads");
    assert_eq!(cases.len(), 1);
    cases.remove(0)
}

/// The same case with its fault's accepted severities, each a word or empty.
fn accepting(lowest: &str, highest: &str) -> Case {
    use crate::arch_proof::key::{Expect, Severity};
    let mut case = case();
    let mut planted = case.key.cases.iter_mut();
    let planted = planted.find(|c| c.expect == Expect::Finding);
    let planted = planted.expect("a planted case");
    planted.accepted.lowest = Severity::parse(lowest);
    planted.accepted.highest = Severity::parse(highest);
    case
}

/// The first line of the planted fault, or of the look-alike.
fn line(planted: bool) -> usize {
    use crate::arch_proof::key::Expect;
    let wanted = if planted {
        Expect::Finding
    } else {
        Expect::NoFinding
    };
    let case = case();
    let found = case.resolved.cases.iter().find(|c| c.expect == wanted);
    found.expect("a place").places[0].first
}

fn row(line: usize) -> Value {
    json!({
        "repo": "acme-parcels", "path": "parcels/main.py", "line": line, "rule_id": RULE,
        "severity": "high", "snippet": "x", "detail": "Made up for the test.",
        "status": "active", "kind": "defect", "confidence": "high",
    })
}

fn with(mut row: Value, key: &str, value: Value) -> Value {
    row[key] = value;
    row
}

fn report(rows: Vec<Value>) -> Value {
    json!({
        "repos": ["acme-parcels"], "files_scanned": 1, "findings": rows, "proposed_rules": [],
        "gated": false, "message": null,
    })
}

fn read(report: Value) -> ScanReport {
    serde_json::from_value(report).expect("a report")
}

/// The judgement as it is kept.
fn judged(fault: Value, right: Option<Value>, control: bool) -> Value {
    judged_as(&case(), fault, right, control)
}

fn judged_as(case: &Case, fault: Value, right: Option<Value>, control: bool) -> Value {
    let (fault, right) = (read(fault), right.map(read));
    serde_json::to_value(judge(case, &fault, right.as_ref(), control)).expect("a judgement")
}

fn proof(fault: Vec<Value>, right: Vec<Value>) -> Value {
    judged(report(fault), Some(report(right)), false)
}

fn unverified() -> Value {
    with(
        row(line(true)),
        "captures",
        json!({"evidence_unverified": "the quoted code was not found near the line"}),
    )
}

#[test]
fn a_fault_found_and_held_for_review_is_no_pass() {
    assert_eq!(proof(vec![row(line(true))], vec![])["verdict"], "passed");

    let j = proof(vec![unverified()], vec![]);
    assert_eq!(j["verdict"], "found_but_held", "{j}");
    assert_eq!(j["held"], "the quoted code was not found near the line");
    for held in [
        with(row(line(true)), "needs_review", json!(true)),
        with(row(line(true)), "confidence", json!("needs-review")),
    ] {
        let j = proof(vec![held], vec![]);
        assert_eq!(j["verdict"], "found_but_held", "{j}");
        assert!(j["held"].as_str().unwrap().contains("needs-review"), "{j}");
    }

    // One row that is not held reports the fault.
    let j = proof(vec![unverified(), row(line(true))], vec![]);
    assert_eq!(j["verdict"], "passed", "{j}");
    assert!(j["held"].is_null(), "{j}");
}

#[test]
fn a_held_row_where_nothing_is_wrong_stays_wrong() {
    let held = |l| with(row(l), "needs_review", json!(true));
    let j = proof(vec![row(line(true)), held(line(false))], vec![]);
    assert_eq!(j["verdict"], "failed", "{j}");
    assert_eq!(j["wrong"][0]["on"], "look-alike");
    let j = proof(vec![row(line(true))], vec![held(line(true))]);
    assert_eq!(j["verdict"], "failed", "{j}");
    assert_eq!(j["wrong"][0]["side"], "right");
    // A control run asks where the row was filed, held or not.
    let j = judged(report(vec![unverified()]), None, true);
    assert_eq!(j["verdict"], "pulled_to_the_rule", "{j}");
}

#[test]
fn how_the_fault_got_to_the_rule_is_kept() {
    assert_eq!(
        proof(vec![row(line(true))], vec![])["filed_by"],
        "the_finder"
    );
    let named = with(
        with(row(line(true)), "rule_id", json!("AI-ACME-SLOW-ROUTE-1")),
        "captures",
        json!({"rule_fit": RULE}),
    );
    for (by, kept) in [("model", "the_rule_fit_judge"), ("engine", "its_name")] {
        let mut fault = report(vec![named.clone()]);
        let mut ledger = camerata_server::scan_ledger::ScanLedger::default();
        ledger.record_rule_fit(
            serde_json::from_value(json!({"decisions": [{
                "invented_id": "AI-ACME-SLOW-ROUTE-1", "outcome": "fit", "rule_id": RULE,
                "reason": "The same thing.", "by": by,
            }]}))
            .expect("a decision"),
        );
        fault["ledger"] = serde_json::to_value(ledger).expect("a ledger");
        let j = judged(fault, Some(report(vec![])), false);
        assert_eq!(j["verdict"], "passed", "{j}");
        assert_eq!(j["filed_by"], kept, "{j}");
    }
    let merged = with(
        with(row(line(true)), "rule_id", json!("SEC-NO-OPEN-REDIRECT-1")),
        "flagged_by",
        json!([{
            "rule_id": RULE, "tool": null, "site_key": "k", "path": "parcels/main.py",
            "line": line(true),
        }]),
    );
    assert_eq!(proof(vec![merged], vec![])["filed_by"], "a_merged_row");
    assert!(proof(vec![], vec![])["filed_by"].is_null());
}

#[test]
fn rows_of_the_rule_that_were_thrown_out_are_listed() {
    let thrown = |rule: &str| {
        with(
            with(row(line(true)), "rule_id", json!(rule)),
            "captures",
            json!({"engine_discarded": "its rule was judged not applicable"}),
        )
    };
    let side = || {
        let mut r = report(vec![]);
        r["discarded"] = json!([thrown(RULE), thrown("SEC-NO-OPEN-REDIRECT-1")]);
        r
    };
    let j = judged(side(), Some(side()), false);
    assert_eq!(
        j["verdict"], "failed",
        "a row that was thrown out is no find"
    );
    let listed = j["discarded"].as_array().expect("a list");
    assert_eq!(listed.len(), 2, "{j}");
    assert_eq!(listed[0]["side"], "fault");
    assert_eq!(listed[0]["on"], "planted");
    assert_eq!(listed[1]["side"], "right");
    assert_eq!(listed[1]["reason"], "its rule was judged not applicable");
}

#[test]
fn a_review_that_was_blocked_is_not_judged() {
    let mut blocked = report(vec![row(line(true))]);
    blocked["ai_blocked_reason"] = json!("no key was set");
    let j = judged(blocked, Some(report(vec![])), false);
    assert_eq!(j["verdict"], "not_judged", "{j}");
    assert!(j["not_judged"][0]
        .as_str()
        .unwrap()
        .contains("no key was set"));
}

#[test]
fn without_right_a_failure_stands_and_a_find_is_not_judged() {
    let j = judged(report(vec![]), None, false);
    assert_eq!(j["verdict"], "failed", "{j}");
    assert!(j["skipped"].as_str().unwrap().contains("right"), "{j}");
    let j = judged(report(vec![unverified()]), None, false);
    assert_eq!(j["verdict"], "found_but_held", "{j}");
    // The find alone proves nothing.
    let j = judged(report(vec![row(line(true))]), None, false);
    assert_eq!(j["verdict"], "not_judged", "{j}");
    assert!(j["skipped"].is_null(), "{j}");
    // A find in an inspection that did not finish is not judged whatever `right` shows.
    let mut blocked = report(vec![row(line(true))]);
    blocked["ai_blocked_reason"] = json!("no key was set");
    let j = judged(blocked, None, false);
    assert_eq!(j["verdict"], "not_judged", "{j}");
    assert!(!j["skipped"].is_null(), "`right` is not needed: {j}");
}

/// The fault reported at `severity`, `rated` so by the model.
fn at(severity: &str, rated: &str) -> Value {
    let verdict = json!({"real": "yes", "reason": "Made up.", "severity": rated}).to_string();
    with(
        with(row(line(true)), "severity", json!(severity)),
        "captures",
        json!({"stage1_verdict": verdict}),
    )
}

#[test]
fn a_fault_rated_below_the_lowest_severity_failed_and_is_no_miss() {
    let case = accepting("high", "");
    let shown = |fault: Vec<Value>| judged_as(&case, report(fault), Some(report(vec![])), false);
    for (severity, verdict, result) in [
        ("critical", "passed", "as_expected"),
        ("high", "passed", "as_expected"),
        ("medium", "rated_too_low", "too_low"),
        ("low", "rated_too_low", "too_low"),
        ("info", "rated_too_low", "too_low"),
    ] {
        let j = shown(vec![at(severity, severity)]);
        assert_eq!(j["verdict"], verdict, "{severity}: {j}");
        assert_eq!(j["rating"]["result"], result, "{severity}: {j}");
        assert_eq!(j["rating"]["accepted"]["lowest"], "high", "{j}");
        assert_eq!(j["found_severity"], severity, "{j}");
    }
    // Not found is not rated.
    let j = shown(vec![]);
    assert_eq!(j["verdict"], "failed", "{j}");
    assert!(j["rating"].is_null(), "{j}");
}

#[test]
fn a_fault_rated_above_the_highest_severity_is_too_severe() {
    let shown = |case: &Case, severity: &str| {
        judged_as(
            case,
            report(vec![at(severity, severity)]),
            Some(report(vec![])),
            false,
        )
    };
    let most = accepting("", "medium");
    assert_eq!(shown(&most, "medium")["verdict"], "passed");
    assert_eq!(shown(&most, "low")["verdict"], "passed");
    let j = shown(&most, "high");
    assert_eq!(j["verdict"], "rated_too_severe", "{j}");
    assert_eq!(j["rating"]["result"], "too_severe", "{j}");
    let one = accepting("high", "high");
    assert_eq!(shown(&one, "medium")["verdict"], "rated_too_low");
    assert_eq!(shown(&one, "high")["verdict"], "passed");
    assert_eq!(shown(&one, "critical")["verdict"], "rated_too_severe");
    // A key that says nothing about the severity judges none.
    let j = shown(&case(), "low");
    assert_eq!(j["verdict"], "passed", "{j}");
    assert!(j["rating"].is_null(), "{j}");
}

#[test]
fn a_wrong_report_or_a_hold_comes_before_the_severity_and_the_severity_is_still_said() {
    let case = accepting("high", "");
    let wrong = with(row(line(false)), "severity", json!("high"));
    let both = report(vec![at("medium", "medium"), wrong]);
    let j = judged_as(&case, both, Some(report(vec![])), false);
    assert_eq!(j["verdict"], "failed", "{j}");
    assert_eq!(j["rating"]["result"], "too_low", "{j}");
    let held = with(at("medium", "medium"), "needs_review", json!(true));
    let j = judged_as(
        &case,
        report(vec![held.clone()]),
        Some(report(vec![])),
        false,
    );
    assert_eq!(j["verdict"], "found_but_held", "{j}");
    assert_eq!(j["rating"]["result"], "too_low", "{j}");
    // Of two rows on the fault the most severe one that is not held counts.
    let two =
        |a: Value, b: Value| judged_as(&case, report(vec![a, b]), Some(report(vec![])), false);
    let j = two(at("medium", "medium"), at("critical", "critical"));
    assert_eq!(
        (&j["verdict"], &j["found_severity"]),
        (&json!("passed"), &json!("critical"))
    );
    let held = with(at("critical", "critical"), "needs_review", json!(true));
    let j = two(held, at("medium", "medium"));
    assert_eq!(j["verdict"], "rated_too_low", "{j}");
}

#[test]
fn the_severity_after_all_limits_counts_and_the_models_own_is_kept_beside_it() {
    let case = accepting("high", "");
    let shown = |f: Value| judged_as(&case, report(vec![f]), Some(report(vec![])), false);
    // The model was right and a limit took it down: the operator reads medium.
    let j = shown(at("medium", "high"));
    assert_eq!(j["verdict"], "rated_too_low", "{j}");
    assert_eq!(j["ai_severity"], "high", "{j}");
    // A limit raised it: triage shows high.
    let j = shown(at("high", "medium"));
    assert_eq!(j["verdict"], "passed", "{j}");
    assert_eq!(j["ai_severity"], "medium", "{j}");
}

#[test]
fn a_wrong_severity_decides_without_right_and_a_control_run_rates_nothing() {
    let case = accepting("high", "");
    let j = judged_as(&case, report(vec![at("medium", "medium")]), None, false);
    assert_eq!(j["verdict"], "rated_too_low", "{j}");
    assert!(!j["skipped"].is_null(), "`right` is not paid for: {j}");
    let j = judged_as(&case, report(vec![at("medium", "medium")]), None, true);
    assert_eq!(j["verdict"], "pulled_to_the_rule", "{j}");
    assert!(j["rating"].is_null(), "{j}");
}
