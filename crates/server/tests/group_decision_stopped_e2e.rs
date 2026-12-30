#![allow(clippy::unwrap_used)]
//! A decision a group gave a row that does not count for the row any more, through the server's own
//! routes over a made-up project on disk: the row is open again, says why, and is decided again.
//!
//! The ways a severity goes up after the decision are in `package_same_as_table_e2e`, with the
//! package beside them. Here are the other causes, the undo, and two windows.

#[path = "common/triaged.rs"]
mod triaged;

use axum::http::StatusCode;
use camerata_api_types::decisions::{DecisionState, WhyStopped};
use camerata_api_types::review_view::{HoldReason, SiteRow};
use serde_json::{json, Value};
use triaged::{row, triaged, triaged_with, Triaged, FLOOR_RULE, PLAIN_RULE};

/// The rule and the group of the row at `path`.
async fn nodes_of(t: &Triaged, path: &str) -> [Value; 2] {
    let row = t.row_at(path).await;
    [1, 2].map(|at| json!({ "node": row.group_path[at] }))
}

async fn unresolved(t: &Triaged) -> u64 {
    t.get("/review").await["counts"]["unresolved"]
        .as_u64()
        .unwrap()
}

/// `row` is open beside the decision of its group, for this reason, in the table and at the gate.
async fn is_open_again(t: &Triaged, row: &SiteRow, why: WhyStopped) {
    assert!(row.decision.is_none(), "{row:?}");
    let stopped = row.stopped_decision.as_ref().expect("what it was");
    assert_eq!(stopped.why, why);
    assert!(stopped.decision.inherited_from.is_some());
    let gate = t.gate().await;
    let held = gate.held.iter().find(|h| h.key == row.site_key).unwrap();
    assert_eq!(held.stopped, Some(why));
    assert!(held.detail.ends_with(&why.decide_again()), "{held:?}");
}

/// Make the row at `path` high after its group was decided.
async fn make_high(t: &Triaged, path: &str) -> String {
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    let key = t.row_at(path).await.site_key;
    let edit = json!({ "key": key, "field": "rule_id", "new": FLOOR_RULE,
                       "reason": "fits better", "by": "reviewer" });
    let made = t.post("/edits", edit).await;
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    made["edit"]["id"].as_str().unwrap().to_string()
}

/// Rows decided with their rule. One of them is unsure when the inspection is read again: a
/// decision on a whole rule never covers that, so the row is open. The same decision on the rule
/// leaves it out as before, and one on its group covers it.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_rule_decision_stops_for_a_row_that_is_unsure_now() {
    let t = triaged(vec![
        row(PLAIN_RULE, "src/a.rs", 4, "medium"),
        row(PLAIN_RULE, "src/b.rs", 4, "medium"),
    ]);
    let [rule, _] = nodes_of(&t, "src/a.rs").await;
    t.decide(rule, "", "confirmed", "").await;
    assert_eq!(unresolved(&t).await, 0);
    let t = t.reopened(|report| {
        for f in report["findings"].as_array_mut().unwrap() {
            if f["path"] == "src/a.rs" {
                f["needs_review"] = json!(true);
            }
        }
    });
    let shown = t.row_at("src/a.rs").await;
    is_open_again(&t, &shown, WhyStopped::NeedsItsOwn).await;
    assert_eq!(unresolved(&t).await, 1);

    let [rule, group] = nodes_of(&t, "src/a.rs").await;
    t.decide(rule, "", "confirmed", "").await;
    let shown = t.row_at("src/a.rs").await;
    is_open_again(&t, &shown, WhyStopped::NeedsItsOwn).await;

    t.decide(group, "", "confirmed", "").await;
    let shown = t.row_at("src/a.rs").await;
    assert_eq!(shown.decision.unwrap().state, DecisionState::Confirmed);
    assert!(t.gate().await.held.is_empty());
    assert_eq!(unresolved(&t).await, 0);
}

/// A row decided with its group whose code the check before an export does not find: it is open
/// again and says so. A group never covers such a row, so it stays open through the same decision
/// on the group, and a decision on the row itself names the one it takes the place of.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_group_decision_stops_for_a_row_whose_code_the_export_does_not_find() {
    let gone = row(PLAIN_RULE, "src/gone.rs", 4, "medium");
    let there = row(PLAIN_RULE, "src/a.rs", 4, "medium");
    let t = triaged_with(vec![there], |report| report.findings.push(gone));
    let [_, group] = nodes_of(&t, "src/gone.rs").await;
    t.decide(group.clone(), "", "confirmed", "").await;
    assert_eq!(unresolved(&t).await, 0);
    t.package().await.unwrap_err();

    let shown = t.row_at("src/gone.rs").await;
    is_open_again(&t, &shown, WhyStopped::CodeNotFound).await;
    assert_eq!(shown.held, Some(HoldReason::EvidenceUnverified));
    assert_eq!(unresolved(&t).await, 1);

    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    t.decide(group, "", "confirmed", "").await;
    let shown = t.row_at("src/gone.rs").await;
    is_open_again(&t, &shown, WhyStopped::CodeNotFound).await;

    t.decide(json!("site"), &shown.site_key, "confirmed", "it was there")
        .await;
    let decided = t.row_at("src/gone.rs").await.decision.unwrap();
    let was = shown.stopped_decision.unwrap().decision.id;
    assert_eq!(decided.replaces.expect("named").id, was);
    assert_eq!(unresolved(&t).await, 0);
}

/// The decision made again is taken back: the earlier one stands on the row as before, it still
/// does not count, and the row is open. The raise taken back: the earlier decision counts again.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_undo_brings_back_what_was_there() {
    let t = triaged(vec![
        row(PLAIN_RULE, "src/a.rs", 4, "medium"),
        row(PLAIN_RULE, "src/b.rs", 4, "medium"),
    ]);
    let [_, group] = nodes_of(&t, "src/b.rs").await;
    t.decide(group, "", "tech_debt_later", "after the release")
        .await;
    let edit = make_high(&t, "src/a.rs").await;
    let shown = t.row_at("src/a.rs").await;
    is_open_again(&t, &shown, WhyStopped::SeverityWentUp).await;

    let [_, group] = nodes_of(&t, "src/a.rs").await;
    let again = t.decide(group, "", "confirmed", "").await;
    assert_eq!(unresolved(&t).await, 0);
    let id = again["decision"]["id"].as_str().unwrap();
    t.post(&format!("/decisions/{id}/revoke"), json!({})).await;
    let back = t.row_at("src/a.rs").await;
    is_open_again(&t, &back, WhyStopped::SeverityWentUp).await;
    assert_eq!(back.stopped_decision, shown.stopped_decision);

    t.post(&format!("/edits/{edit}/discard"), json!({})).await;
    let back = t.row_at("src/a.rs").await;
    assert!(back.stopped_decision.is_none());
    let was = shown.stopped_decision.unwrap().decision;
    assert_eq!(back.decision.unwrap().id, was.id, "it counts again");
    assert_eq!(unresolved(&t).await, 0);
}

/// A window that shows the row without the decision that stands there, or as it was before it went
/// up, writes nothing: neither the row nor its group.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_screen_that_did_not_see_it_decides_nothing() {
    let t = triaged(vec![
        row(FLOOR_RULE, "src/a.rs", 4, "high"),
        row(PLAIN_RULE, "src/b.rs", 4, "medium"),
    ]);
    let [_, group] = nodes_of(&t, "src/b.rs").await;
    t.decide(group, "", "confirmed", "").await;
    make_high(&t, "src/b.rs").await;
    let shown = t.row_at("src/b.rs").await;
    let was = &shown.stopped_decision.as_ref().unwrap().decision.id;
    let [_, group] = nodes_of(&t, "src/b.rs").await;
    let [key, id] = [json!(shown.site_key), json!(was)];
    let a = json!({ "key": t.row_at("src/a.rs").await.site_key, "held": true, "severity": "high" });
    let body = |scope: &Value, more: Value| {
        let mut body = json!({ "scope": scope, "key": "", "state": "ignored", "reason": "accepted",
            "decided_by": "reviewer", "except": [], "run_id": "", "decided_at": "" });
        for (k, v) in more.as_object().unwrap() {
            body[k] = v.clone();
        }
        body
    };
    let member = |held: bool, decision: &str| json!([a, { "key": key, "held": held, "decision": decision, "severity": "high" }]);
    let site = json!("site");
    for refused in [
        body(&site, json!({ "key": key, "seen_decision": "" })),
        body(&group, json!({ "seen_members": member(true, "") })),
        body(&group, json!({ "seen_members": member(false, was) })),
    ] {
        let (status, said) = t.bytes("POST", "/decisions", Some(refused)).await;
        let said = String::from_utf8_lossy(&said).into_owned();
        assert_eq!(status, StatusCode::CONFLICT, "{said}");
    }
    assert_eq!(t.row_at("src/b.rs").await, shown, "nothing was written");
    let seen = body(&site, json!({ "key": key, "seen_decision": id }));
    assert_eq!(
        t.post("/decisions", seen).await["decision"]["replaces"],
        *id.as_str().unwrap()
    );
}

/// The code of a row changed, so the next inspection has another row there: the decision of its group
/// waits beside it and does not count. The same decision on the group covers the row and names the
/// record it takes the place of.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_group_decision_does_not_count_for_a_row_whose_code_changed() {
    let t = triaged(vec![
        row(PLAIN_RULE, "src/a.rs", 4, "medium"),
        row(PLAIN_RULE, "src/b.rs", 4, "medium"),
    ]);
    let [_, group] = nodes_of(&t, "src/a.rs").await;
    t.decide(group, "", "confirmed", "").await;
    let store = t.state.inspections();
    let mut next = store.latest(&t.project_id).unwrap();
    let moved = next
        .report
        .findings
        .iter_mut()
        .find(|f| f.path == "src/a.rs");
    moved.unwrap().snippet = "another_call(value)".to_string();
    store.append(next).unwrap();

    let shown = t.row_at("src/a.rs").await;
    assert!(shown.decision.is_none(), "{shown:?}");
    let was = shown.stale_decision.expect("what it was").id;
    assert_eq!(unresolved(&t).await, 1);
    let [_, group] = nodes_of(&t, "src/a.rs").await;
    t.decide(group, "", "confirmed", "").await;
    let decided = t.row_at("src/a.rs").await.decision.expect("covered");
    assert_eq!(decided.replaces.expect("named").id, was);
    assert_eq!(unresolved(&t).await, 0);
}

/// An Engine Check No holds the row for a correction. That is a hold of its own: the decision of the
/// group still counts, and nothing asks for it again.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_engine_check_no_stops_no_decision() {
    let t = triaged(vec![
        row(PLAIN_RULE, "src/a.rs", 4, "medium"),
        row(PLAIN_RULE, "src/b.rs", 4, "medium"),
    ]);
    let [_, group] = nodes_of(&t, "src/a.rs").await;
    t.decide(group, "", "confirmed", "").await;
    let key = t.row_at("src/a.rs").await.site_key;
    let query = |c: char| match c {
        'a'..='z' | 'A'..='Z' | '0'..='9' | '.' => c.to_string(),
        c => format!("%{:02X}", u32::from(c)),
    };
    let path: String = key.chars().map(query).collect();
    let no = json!({ "right": false, "wrong": "not_a_real_issue" });
    t.post(&format!("/review/engine-check/{path}"), no).await;
    let shown = t.row_at("src/a.rs").await;
    assert!(shown.decision.is_some() && shown.stopped_decision.is_none());
    let held = t.gate().await.held;
    assert_eq!(held.len(), 1);
    assert_eq!(held[0].reason, HoldReason::EngineCheckNoWithoutCorrection);
    assert_eq!(held[0].stopped, None);
    assert_eq!(unresolved(&t).await, 0);
}
