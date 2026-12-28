use super::*;
use crate::app_server::NOTHING_TO_COMPARE;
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
fn compared(report: &mut ScanReport) -> String {
    let lists = report.app_server.as_mut().unwrap();
    lists.comparison = Some(Saved::Read(super::super::pair::compare(&lists.repos)));
    note_in_scan(report).join("\n")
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
    assert_eq!(note_in_scan(&mut without), Vec::<String>::new());
    assert_eq!(serde_json::to_value(&without).unwrap(), before);
}

#[test]
fn an_app_that_agrees_reads_clean_and_no_row_is_added() {
    let mut r = report(&["/a", "/b", "/c", "/d"]);
    let line = compared(&mut r);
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

/// An app whose server is not part of the inspection: nothing there is left to look at, and the rule
/// says that nothing was compared. It never reads clean.
#[test]
fn calls_to_a_server_that_is_not_inspected_read_as_nothing_to_compare() {
    let without_a_server = |change: &dyn Fn(&mut Value)| {
        let mut r = report(&["/a", "/b", "/c", "/d"]);
        let mut lists = serde_json::to_value(r.app_server.take().unwrap()).unwrap();
        lists["repos"][API]["entries"] = json!([]);
        change(&mut lists);
        r.app_server = Some(serde_json::from_value(lists).unwrap());
        compared(&mut r);
        r
    };
    let r = without_a_server(&|_| {});
    let left = &comparison(&r).not_compared;
    assert_eq!(left.len(), 4, "they are counted all the same");
    assert!(left.iter().all(|n| n.reason == NO_SERVER), "{left:?}");
    for repo in [WEB, API] {
        let CellState::NotReviewed { reason } = state(&r, repo) else {
            panic!("{repo} reads clean");
        };
        assert_eq!(reason, NOTHING_TO_COMPARE);
    }
    assert!(has_nothing_to_compare(&r.ledger) && !had_something_to_compare(&r));
    // Where a list is not whole, the server may stand in what is missing.
    let r = without_a_server(&|lists| {
        lists["repos"][API]["gaps"] = json!([{ "part": "1", "reason": "it was not reviewed" }]);
    });
    let CellState::NotReviewed { reason } = state(&r, WEB) else {
        panic!("it reads clean");
    };
    assert!(reason.contains("4 calls could not be compared"), "{reason}");
}

/// What a client reads: the rule is no clean one, and the reason stands beside it.
#[test]
fn a_client_never_reads_clean_where_nothing_was_compared() {
    use crate::report_export::rule_results::{RuleOutcomes, RuleResult};
    let result = |r: &ScanReport| {
        let outcomes = RuleOutcomes::of(r, &Default::default());
        outcomes.get(RULE).unwrap().result
    };
    let mut r = report(&[]);
    assert_eq!(result(&r), RuleResult::Clean);
    note_nothing_to_compare(&mut r);
    assert_eq!(result(&r), RuleResult::PartlyChecked);
    let said = crate::report_export::pattern_cell_label(&state(&r, WEB));
    assert!(said.contains(NOTHING_TO_COMPARE), "{said}");
}

#[test]
fn lists_without_a_call_do_not_say_that_there_was_none() {
    let mut r = report(&[]);
    compared(&mut r);
    let CellState::NotReviewed { reason } = state(&r, WEB) else {
        panic!("it reads clean");
    };
    assert_eq!(reason, NO_CALL_LISTED);
    assert!(!has_nothing_to_compare(&r.ledger) && !had_something_to_compare(&r));
}

/// A run whose code shows no server, or no call, has no lists at all.
#[test]
fn a_run_with_nothing_to_compare_is_not_assessed_and_says_why() {
    let mut r = report(&[]);
    r.app_server = None;
    assert!(!has_nothing_to_compare(&r.ledger));
    note_nothing_to_compare(&mut r);
    for repo in [WEB, API] {
        let CellState::NotReviewed { reason } = state(&r, repo) else {
            panic!("{repo} reads clean");
        };
        assert_eq!(
            reason,
            "there was nothing to compare: no call to a server of this inspection was seen"
        );
    }
    let merged = r.ledger.rule(RULE).unwrap();
    assert!(!merged.verified_clean());
    assert_eq!(merged.partial_reason, None, "it is no failed part");
    assert!(has_nothing_to_compare(&r.ledger) && !had_something_to_compare(&r));
}

/// The reason of a check that was given up stands in the report, not only that it is open.
#[test]
fn a_check_that_was_given_up_says_so_where_the_rule_is_open() {
    use crate::two_ends::reasons::{FAILED_AGAIN, REFUSED_AGAIN};
    use camerata_api_types::app_server::{NotConfirmed, SecondLook};
    for (why, words) in [
        (
            REFUSED_AGAIN,
            "the model refused the check, also when the inspection was resumed",
        ),
        (
            FAILED_AGAIN,
            "the check failed, also when the inspection was resumed",
        ),
    ] {
        let mut r = report(&["/a", "/b", "/c", "/a/nothing"]);
        compared(&mut r);
        let lists = r.app_server.as_mut().unwrap();
        let Some(Saved::Read(done)) = &mut lists.comparison else {
            panic!("it was not compared");
        };
        let difference = done.differences.remove(0);
        let not_confirmed = vec![NotConfirmed {
            difference,
            why: why.to_string(),
        }];
        done.second_look = Some(SecondLook {
            asked: 1,
            left_open: 1,
            not_confirmed,
            ..SecondLook::default()
        });
        note_in_scan(&mut r);
        let CellState::NotReviewed { reason } = state(&r, WEB) else {
            panic!("it reads clean");
        };
        assert!(reason.contains(words), "{reason}");
        assert_eq!(r.ledger.rule(RULE).unwrap().partial_reason, None);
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
    let line = note_in_scan(&mut r).join("\n");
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
    let line = note_in_scan(&mut r).join("\n");
    assert!(line.contains("not compared"), "{line}");
    assert_eq!(r.app_server.as_ref().unwrap().comparison, None);
    assert!(matches!(state(&r, WEB), CellState::NotReviewed { .. }));
}

#[test]
fn the_operator_sees_every_difference_that_got_no_row_of_its_own() {
    let mut r = report(&["/a", "/b", "/c", "/a/nothing", "/b/nothing", "/c/nothing"]);
    compared(&mut r);
    let lists = r.app_server.as_mut().unwrap();
    let Some(Saved::Read(done)) = &mut lists.comparison else {
        panic!("it was not compared");
    };
    let differences: Vec<Value> = done
        .differences
        .iter()
        .map(|d| serde_json::to_value(d).unwrap())
        .collect();
    assert_eq!(differences.len(), 3);
    let mut open = differences[1].clone();
    open["compared_with"] = json!({
        "path": "server.js", "line": 2, "end_line": 2, "method": "GET", "address": "/b",
    });
    done.differences.truncate(2);
    done.second_look = serde_json::from_value(json!({
        "asked": 4, "left_open": 1, "corrected": [],
        "not_confirmed": [{ "difference": open, "why": "the reviewer could not tell" }],
        "agree": [{ "difference": differences[2], "why": "the note there says that it is fine" }],
        "already_reported": [{
            "difference": differences[0],
            "row": { "repo": API, "path": "server.js", "line": 7, "title": "Nothing is there" },
        }],
    }))
    .unwrap();
    let said = note_in_scan(&mut r).join("\n");
    for words in [
        "4 differences found: 2 confirmed (1 with a row of its own, 1 reported by another row), 1 \
         where the code agrees, 1 not confirmed",
        "App and server, differs, not confirmed: acme/web src/api.ts line 5: the address `GET \
         /b/nothing` (acme/api server.js line 2): the reviewer could not tell",
        "acme/web src/api.ts line 4: the address `GET /a/nothing`",
        "is reported by the row at acme/api server.js line 7, \"Nothing is there\"",
        "acme/web src/api.ts line 6: the address `GET /c/nothing`",
        "the reviewer says that the code agrees: the note there says that it is fine",
    ] {
        assert!(said.contains(words), "{words}\n{said}");
    }
    let CellState::NotReviewed { reason } = state(&r, WEB) else {
        panic!("it reads clean");
    };
    let open = "1 difference between the app and its server is not confirmed";
    assert!(reason.contains(open), "{reason}");
}
