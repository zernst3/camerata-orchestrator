use super::*;
use crate::scan_ledger::{CellState, RuleTier};
use serde_json::{json, Value};

const WEB: &str = "acme/web";
const API: &str = "acme/api";

fn call(line: usize, address: &str) -> Value {
    json!({
        "kind": "call", "method": "GET", "address": address, "base": { "setting": "API_URL" },
        "path": "src/api.ts", "line": line, "end_line": line,
        "sends": { "names": [], "all": true }, "reads": { "names": [], "all": true },
    })
}

fn route(line: usize, address: &str) -> Value {
    json!({
        "kind": "route", "method": "GET", "address": address, "on": "server",
        "path": "server.js", "line": line, "end_line": line,
        "needs": { "names": [], "all": true }, "gives": { "names": [], "all": true },
    })
}

/// A finished inspection of an app that calls `called` and its server, with the rule run clean.
fn report(called: &[&str]) -> ScanReport {
    let mut report = ScanReport::gated(&[WEB.to_string(), API.to_string()]);
    let calls: Vec<Value> = (1..).zip(called).map(|(n, a)| call(n, a)).collect();
    let routes: Vec<Value> = (1..)
        .zip(["/a", "/b", "/c", "/d"])
        .map(|(n, a)| route(n, a))
        .collect();
    let block = |entries: Vec<Value>| json!({ "format": 1, "entries": entries });
    let lists = json!({ "repos": { WEB: block(calls), API: block(routes) } });
    report.app_server = Some(serde_json::from_value(lists).unwrap());
    for repo in [WEB, API] {
        report
            .ledger
            .record_rule(repo, RULE, RuleTier::Semantic, true, None, 1, 0);
    }
    report
}

/// Compare the lists, as the inspection did before the report was put together, and note what is
/// left.
fn compared(report: &mut ScanReport) -> Option<String> {
    let lists = report.app_server.as_mut().unwrap();
    lists.comparison = Some(Saved::Read(super::super::pair::compare(&lists.repos)));
    note_in_scan(report)
}

fn state(report: &ScanReport, repo: &str) -> CellState {
    report.ledger.cell_state(RULE, repo, true)
}

fn comparison(report: &ScanReport) -> &Comparison {
    let lists = report.app_server.as_ref().unwrap();
    lists.comparison.as_ref().unwrap().read().unwrap()
}

#[test]
fn a_run_without_lists_is_left_as_it_was() {
    let mut without = report(&[]);
    without.app_server = None;
    let before = serde_json::to_value(&without).unwrap();
    assert_eq!(note_in_scan(&mut without), None);
    assert_eq!(serde_json::to_value(&without).unwrap(), before);
}

#[test]
fn an_app_that_agrees_reads_clean_and_no_row_is_added() {
    let mut r = report(&["/a", "/b", "/c", "/d"]);
    let line = compared(&mut r).unwrap();
    assert!(line.contains("4 calls listed, 4 compared"), "{line}");
    assert!(r.findings.is_empty());
    assert_eq!(state(&r, WEB), CellState::Clean);
    assert!(r.ledger.rule(RULE).unwrap().verified_clean());
}

#[test]
fn a_call_that_is_left_over_or_differs_keeps_the_rule_from_reading_clean() {
    for (called, words) in [
        (vec!["/a", "/b"], "2 calls could not be compared"),
        (
            vec!["/a", "/b", "/c", "/a/nothing"],
            "1 difference between the app and its server was not checked",
        ),
    ] {
        let mut r = report(&called);
        compared(&mut r);
        let CellState::NotReviewed { reason } = state(&r, WEB) else {
            panic!("{called:?} reads clean");
        };
        assert!(reason.contains(words), "{reason}");
        assert_eq!(state(&r, API), CellState::Clean, "nothing is open there");
        let merged = r.ledger.rule(RULE).unwrap();
        assert!(!merged.verified_clean());
        assert_eq!(merged.partial_reason, None, "it is no failed part");
        assert!(
            r.findings.is_empty(),
            "nothing is reported before it is checked"
        );
        assert_eq!(comparison(&r).calls, called.len());
    }
}

#[test]
fn names_that_were_not_compared_keep_the_rule_from_reading_clean() {
    let mut r = report(&["/a", "/b", "/c", "/d"]);
    let mut lists = serde_json::to_value(r.app_server.take().unwrap()).unwrap();
    for entry in lists["repos"][WEB]["entries"].as_array_mut().unwrap() {
        entry["sends"] = json!({ "not_shown": "a helper adds them" });
        entry["reads"] = json!({ "not_shown": "a helper reads them" });
    }
    r.app_server = Some(serde_json::from_value(lists).unwrap());
    compared(&mut r);
    let CellState::NotReviewed { reason } = state(&r, WEB) else {
        panic!("it reads clean");
    };
    assert_eq!(reason, "4 calls have names that could not all be compared");
    assert_eq!(state(&r, API), CellState::Clean);
}

#[test]
fn a_repository_that_gave_no_lists_does_not_read_clean() {
    let mut r = report(&["/a", "/b", "/c", "/d"]);
    r.repos.push("acme/jobs".to_string());
    r.ledger
        .record_rule("acme/jobs", RULE, RuleTier::Semantic, true, None, 1, 0);
    compared(&mut r);
    let CellState::NotReviewed { reason } = state(&r, "acme/jobs") else {
        panic!("it reads clean");
    };
    assert!(reason.contains("1 part gave no whole list"), "{reason}");
}

#[test]
fn what_the_second_look_settled_is_not_open() {
    use camerata_api_types::app_server::SecondLook;
    let mut r = report(&["/a", "/b", "/c", "/d", "/a/nothing"]);
    compared(&mut r);
    let lists = r.app_server.as_mut().unwrap();
    let Some(Saved::Read(done)) = &mut lists.comparison else {
        panic!("it was not compared");
    };
    done.second_look = Some(SecondLook {
        asked: 1,
        ..SecondLook::default()
    });
    r.ledger = report(&[]).ledger;
    let line = note_in_scan(&mut r).unwrap();
    assert!(line.contains("1 difference found: 1 confirmed"), "{line}");
    assert_eq!(state(&r, WEB), CellState::Clean);
}

#[test]
fn a_gap_and_a_list_that_cannot_be_read_stay_open_on_their_own_repository() {
    let mut r = report(&["/a", "/b", "/c", "/d"]);
    let lists = r.app_server.as_mut().unwrap();
    lists.repos.insert(
        API.to_string(),
        serde_json::from_value(json!({ "format": 2 })).unwrap(),
    );
    compared(&mut r);
    for (repo, words) in [
        (WEB, "4 calls could not be compared"),
        (API, "a newer version of Camerata"),
    ] {
        let CellState::NotReviewed { reason } = state(&r, repo) else {
            panic!("{repo} reads clean");
        };
        assert!(reason.contains(words), "{reason}");
    }
}

#[test]
fn an_inspection_with_a_missing_part_is_not_compared() {
    let mut r = report(&["/a", "/b", "/c", "/a/nothing"]);
    r.failed_passes.push(crate::ai_audit::FailedPass {
        repo: API.to_string(),
        pass: "agent finder, part 1 of 1".to_string(),
        reason: "the review failed".to_string(),
        files_not_reviewed: 1,
        class: crate::ai_audit::FailureClass::Content,
        files: Vec::new(),
        attempts: Vec::new(),
        scope_note: false,
    });
    let line = note_in_scan(&mut r).unwrap();
    assert!(line.contains("not compared"), "{line}");
    assert_eq!(r.app_server.as_ref().unwrap().comparison, None);
    assert!(matches!(state(&r, WEB), CellState::NotReviewed { .. }));
}
