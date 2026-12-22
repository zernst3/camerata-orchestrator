//! #1713: two windows on one project. A decision names the decision its screen showed on the row,
//! and it is refused when another one is live there since: a decision made in the other window is
//! never written over without a word. Two clients, one server.

use axum::http::StatusCode;
use serde_json::{json, Value};

use super::tests::{app_with_project, call, entry_of, node_req, row, rule_node, to_json};
use super::*;
use crate::AppState;

const REASON: &str = "called by reflection";

/// A project whose latest inspection has two rows of one low rule; their keys.
fn two_rows(state: &AppState, pid: &str) -> Vec<String> {
    let entry = state
        .inspections
        .append(crate::export_rules::test_support::with_bundled_rules(
            state,
            entry_of(
                pid,
                vec![
                    row("LOW-1", "src/a.rs", 10, "let a = unused_a();"),
                    row("LOW-1", "src/b.rs", 20, "let b = unused_b();"),
                ],
                "2026-12-02T10:00:00Z",
            ),
        ))
        .unwrap();
    entry
        .report
        .findings
        .iter()
        .map(|f| f.site_key.clone())
        .collect()
}

/// The tree node of the low rule.
fn low_rule(state: &AppState, pid: &str) -> String {
    let entry = state.inspections.latest(pid).unwrap();
    rule_node(entry.report.tree.as_ref().unwrap(), "LOW-1")
}

/// One site decision as a window posts it, with what its screen showed on the row.
fn site_body(key: &str, state: &str, reason: &str, seen: Value) -> Value {
    json!({ "scope": "site", "key": key, "state": state, "reason": reason, "seen_decision": seen })
}

async fn post(app: &axum::Router, pid: &str, body: Value) -> (StatusCode, Value) {
    call(
        app,
        "POST",
        &format!("/api/projects/{pid}/decisions"),
        Some(body),
    )
    .await
}

fn live(state: &AppState, pid: &str, key: &str) -> Decision {
    let all = state.decisions.list(pid);
    effective_by_key(&all)[key].clone()
}

/// The walk of the issue: window A marks one row a false positive with its reason; window B,
/// which showed the row undecided all along, saves its group as tech debt. The row A decided is
/// refused and keeps A's decision; the other row is written.
#[tokio::test]
async fn a_row_decided_in_another_window_keeps_that_decision() {
    let (state, app, pid) = app_with_project();
    let keys = two_rows(&state, &pid);

    let (status, a) = post(
        &app,
        &pid,
        site_body(&keys[0], "false_positive", REASON, json!("undecided")),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{a}");

    let (status, refused) = post(
        &app,
        &pid,
        site_body(&keys[0], "tech_debt_later", "", json!("undecided")),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(refused["code"], "decided_since", "{refused}");
    let (status, other) = post(
        &app,
        &pid,
        site_body(&keys[1], "tech_debt_later", "", json!("undecided")),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{other}");

    let kept = live(&state, &pid, &keys[0]);
    assert_eq!(kept.state, DecisionState::FalsePositive);
    assert_eq!(kept.reason, REASON);
    assert_eq!(
        live(&state, &pid, &keys[1]).state,
        DecisionState::TechDebtLater
    );
}

/// A reviewer who has seen the other window's decision may change it, and a decision taken back
/// since leaves the row free. Seeing an older decision than the live one is refused as well.
#[tokio::test]
async fn a_decision_the_screen_showed_can_be_changed_and_an_older_one_cannot_stand_for_it() {
    let (state, app, pid) = app_with_project();
    let keys = two_rows(&state, &pid);
    let (_, first) = post(
        &app,
        &pid,
        site_body(&keys[0], "false_positive", REASON, json!("undecided")),
    )
    .await;
    let first = first["decision"]["id"].as_str().unwrap().to_string();

    let (status, second) = post(
        &app,
        &pid,
        site_body(&keys[0], "confirmed", "", json!({ "decision": first })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{second}");
    let second = second["decision"]["id"].as_str().unwrap().to_string();

    let (status, stale) = post(
        &app,
        &pid,
        site_body(&keys[0], "ignored", "fixture", json!({ "decision": first })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{stale}");
    assert_eq!(stale["code"], "decided_since", "{stale}");

    for id in [&second, &first] {
        let (status, body) = call(
            &app,
            "POST",
            &format!("/api/projects/{pid}/decisions/{id}/revoke"),
            Some(json!({})),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    let (status, free) = post(
        &app,
        &pid,
        site_body(
            &keys[0],
            "ignored",
            "fixture",
            json!({ "decision": second }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "nothing is live there: {free}");
}

/// The same decision sent again (the answer to the first was lost on the way) is answered with
/// the record that is there, not refused and not written twice.
#[tokio::test]
async fn the_same_decision_sent_twice_is_one_record() {
    let (state, app, pid) = app_with_project();
    let keys = two_rows(&state, &pid);
    let mut body = site_body(&keys[0], "ignored", "fixture", json!("undecided"));
    body["decided_at"] = json!("2026-12-02T11:00:00Z");
    let (_, first) = post(&app, &pid, body.clone()).await;
    let (status, again) = post(&app, &pid, body).await;
    assert_eq!(status, StatusCode::OK, "{again}");
    assert_eq!(again["decision"]["id"], first["decision"]["id"]);
    assert_eq!(state.decisions.list(&pid).len(), 1);
}

/// A row a group decision covers shows the record that decision wrote on it: naming that one is
/// up to date, and naming none is not.
#[tokio::test]
async fn a_row_a_group_decision_covers_is_seen_by_the_record_the_row_shows() {
    let (state, app, pid) = app_with_project();
    let keys = two_rows(&state, &pid);
    let node = low_rule(&state, &pid);
    let mut group = to_json(&PostDecisionsReq::Decide(Box::new(node_req(
        &node,
        DecisionState::Confirmed,
        "one cause",
    ))));
    group["seen_members"] = json!(keys);
    let (status, body) = post(&app, &pid, group).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let shown = live(&state, &pid, &keys[0]).id;

    let (status, body) = post(
        &app,
        &pid,
        site_body(&keys[0], "ignored", "fixture", json!("undecided")),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    let (status, body) = post(
        &app,
        &pid,
        site_body(&keys[0], "ignored", "fixture", json!({ "decision": shown })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

/// A group decision made in Review (the Tree, a rule, Confirm all) in one window leaves the row
/// decided by name in the other, and its record names the row it kept.
#[tokio::test]
async fn a_group_decision_in_review_keeps_and_names_the_row_decided_in_another_window() {
    let (state, app, pid) = app_with_project();
    let keys = two_rows(&state, &pid);
    post(
        &app,
        &pid,
        site_body(&keys[0], "false_positive", REASON, json!("undecided")),
    )
    .await;
    let node = low_rule(&state, &pid);
    for decided in [DecisionState::Confirmed, DecisionState::TechDebtLater] {
        let mut group = to_json(&PostDecisionsReq::Decide(Box::new(node_req(
            &node,
            decided,
            "one cause",
        ))));
        group["seen_members"] = json!(keys);
        let (status, body) = post(&app, &pid, group).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["decision"]["kept_own"], json!([keys[0]]), "{body}");
        let kept = live(&state, &pid, &keys[0]);
        assert_eq!(
            (kept.state, kept.reason.as_str()),
            (DecisionState::FalsePositive, REASON)
        );
    }
}

/// Every row of the group was decided by name in the other window since the prompt opened: the
/// group decision is refused with the same words, and the rows keep their decisions.
#[tokio::test]
async fn a_group_whose_rows_were_all_decided_since_says_so() {
    let (state, app, pid) = app_with_project();
    let keys = two_rows(&state, &pid);
    for key in &keys {
        post(
            &app,
            &pid,
            site_body(key, "false_positive", REASON, json!("undecided")),
        )
        .await;
    }
    let mut group = to_json(&PostDecisionsReq::Decide(Box::new(node_req(
        &low_rule(&state, &pid),
        DecisionState::Confirmed,
        "one cause",
    ))));
    group["seen_members"] = json!(keys);
    let (status, body) = post(&app, &pid, group).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "decided_since", "{body}");
    assert_eq!(state.decisions.list(&pid).len(), 2);
}
