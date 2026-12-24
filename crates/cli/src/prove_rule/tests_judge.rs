//! What one repetition shows, over made-up reports and the key of a real case. The judgement is
//! read as it is kept, so the tests also hold the words of the results file.

use camerata_server::onboard::ScanReport;
use serde_json::{json, Value};

use super::case::{cases_root, load, Case};
use super::judge::judge;

const RULE: &str = "PYTHON-NO-BLOCKING-IO-ASYNC-1";

fn case() -> Case {
    load(&cases_root(), RULE).expect("the case reads")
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
    let (fault, right) = (read(fault), right.map(read));
    serde_json::to_value(judge(
        &case().resolved,
        RULE,
        &fault,
        right.as_ref(),
        control,
    ))
    .expect("a judgement")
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
