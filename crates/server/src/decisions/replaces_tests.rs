//! #798: a fresh decision on a moved row never retires the stale decision waiting on it
//! silently. The new record names the one it replaces, the earlier record stays in the file with
//! its reason, and the detail reads it back.

use axum::http::StatusCode;

use super::tests::{
    app_with_project, call, call_unfilled, ctx, entry_of, node_req, row, rule_node, site_req,
    to_json,
};
use super::*;
use crate::inspections::InspectionEntry;
use crate::AppState;

const EARLIER_REASON: &str = "behind the gateway";

// ── the store ─────────────────────────────────────────────────────────────────────────────

#[test]
fn a_fresh_decision_names_the_stale_one_it_replaces_and_the_earlier_reason_stays_in_the_file() {
    let store = DecisionStore::new();
    let earlier = store
        .record_site(
            "p",
            &site_req("old-key", DecisionState::FalsePositive, EARLIER_REASON),
            ctx("run-1"),
        )
        .unwrap();

    // Confirmed with no reason, as designed, over the stale False positive.
    let fresh = store
        .record_site(
            "p",
            &NewDecisionReq {
                replaces: Some(earlier.id.clone()),
                ..site_req("new-key", DecisionState::Confirmed, "")
            },
            ctx("run-2"),
        )
        .unwrap();
    assert_eq!(fresh.replaces.as_deref(), Some(earlier.id.as_str()));
    assert_eq!(
        fresh.reason, "",
        "an empty reason on Confirmed stays allowed"
    );

    // Nothing drops out: the earlier record is still there, live, with its reason.
    let all = store.list("p");
    let kept = all
        .iter()
        .find(|d| d.id == earlier.id)
        .expect("still in the file");
    assert_eq!(kept.reason, EARLIER_REASON);
    assert_eq!(kept.state, DecisionState::FalsePositive);
    assert!(kept.revoked_at.is_none(), "replacing is not revoking");
}

#[test]
fn a_link_to_a_record_that_is_not_there_is_refused_and_nothing_is_written() {
    let store = DecisionStore::new();
    let refused = store.record_site(
        "p",
        &NewDecisionReq {
            replaces: Some("d-000404".to_string()),
            ..site_req("new-key", DecisionState::Confirmed, "")
        },
        ctx("run-2"),
    );
    assert!(
        matches!(refused, Err(DecisionStoreError::NotFound(_))),
        "{refused:?}"
    );
    assert!(store.list("p").is_empty());
}

// ── the route ─────────────────────────────────────────────────────────────────────────────

/// A first run with three SEC-1 rows, a decision on the first one, and a rerun where that row
/// moved a line (new key). Returns the old key, the new key and the earlier decision's id.
async fn moved_after_a_decision(
    state: &AppState,
    app: &axum::Router,
    pid: &str,
) -> (String, String, String, InspectionEntry) {
    let first = state
        .inspections
        .append(crate::export_rules::test_support::with_bundled_rules(
            state,
            entry_of(
                pid,
                vec![
                    row("SEC-1", "src/a.rs", 10, "let a = secret_a();"),
                    row("SEC-1", "src/b.rs", 20, "let b = secret_b();"),
                ],
                "2026-11-02T10:00:00Z",
            ),
        ))
        .unwrap();
    let old_key = first
        .report
        .findings
        .iter()
        .find(|f| f.path == "src/a.rs")
        .unwrap()
        .site_key
        .clone();
    let (status, body) = call(
        app,
        "POST",
        &format!("/api/projects/{pid}/decisions"),
        Some(to_json(&PostDecisionsReq::Decide(Box::new(site_req(
            &old_key,
            DecisionState::FalsePositive,
            EARLIER_REASON,
        ))))),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let earlier: DecisionRecorded = serde_json::from_value(body).unwrap();

    let second = state
        .inspections
        .append(crate::export_rules::test_support::with_bundled_rules(
            state,
            entry_of(
                pid,
                vec![
                    row("SEC-1", "src/a.rs", 11, "let a = secret_a(true);"),
                    row("SEC-1", "src/b.rs", 20, "let b = secret_b();"),
                ],
                "2026-11-03T10:00:00Z",
            ),
        ))
        .unwrap();
    let new_key = second
        .report
        .findings
        .iter()
        .find(|f| f.path == "src/a.rs")
        .unwrap()
        .site_key
        .clone();
    assert_ne!(old_key, new_key, "the row moved");
    (old_key, new_key, earlier.decision.id, second)
}

/// #1713: a decision names the one its screen last saw. When the row was decided again since, it is
/// refused and the newer decision stands, whatever the order in which the two arrive.
#[test]
fn a_decision_from_an_out_of_date_screen_never_replaces_a_newer_one() {
    let store = DecisionStore::new();
    let from_a_screen_that_saw = |seen: &str, state, reason: &str| NewDecisionReq {
        seen_decision: Some(seen.to_string()),
        ..site_req("row", state, reason)
    };
    let late = from_a_screen_that_saw("", DecisionState::Confirmed, "");

    let first = store
        .record_site(
            "p",
            &from_a_screen_that_saw("", DecisionState::FalsePositive, "called by reflection"),
            ctx("run-1"),
        )
        .expect("nothing was decided and nothing was seen");
    let refused = store.record_site("p", &late, ctx("run-1"));
    assert!(
        matches!(refused, Err(DecisionStoreError::DecisionChanged(_))),
        "{refused:?}"
    );
    assert_eq!(store.active("p"), std::slice::from_ref(&first));

    // A screen that read the row again may change its mind, and taking the row back leaves a
    // screen that saw the decision out of date too.
    let second = store
        .record_site(
            "p",
            &from_a_screen_that_saw(&first.id, DecisionState::Confirmed, ""),
            ctx("run-1"),
        )
        .expect("the screen saw the live decision");
    store
        .revoke("p", &second.id, "2026-12-22T10:00:00Z")
        .unwrap();
    store
        .revoke("p", &first.id, "2026-12-22T10:00:00Z")
        .unwrap();
    let refused = store.record_site(
        "p",
        &from_a_screen_that_saw(&second.id, DecisionState::Confirmed, ""),
        ctx("run-1"),
    );
    assert!(matches!(
        refused,
        Err(DecisionStoreError::DecisionChanged(_))
    ));
    assert!(store.active("p").is_empty());
}

/// #1713: taking back the decision on a merged row leaves the merge under it in force. The next
/// decision names the merge as what its screen saw, and is stored.
#[test]
fn a_decision_after_an_undo_is_made_over_the_merge_that_is_in_force_again() {
    let store = DecisionStore::new();
    let on_the_row = |seen: &str, state| NewDecisionReq {
        seen_decision: Some(seen.to_string()),
        ..site_req("row", state, "same cause")
    };
    let record = |req: &NewDecisionReq| store.record_site("p", req, ctx("run-1"));
    let merge = record(&on_the_row(
        "",
        DecisionState::MergedInto("target".to_string()),
    ))
    .unwrap();
    let confirmed = record(&on_the_row(&merge.id, DecisionState::Confirmed)).unwrap();
    store
        .revoke("p", &confirmed.id, "2026-12-22T10:00:00Z")
        .unwrap();
    assert_eq!(store.active("p"), std::slice::from_ref(&merge));

    let blind = record(&on_the_row("", DecisionState::FalsePositive));
    assert!(matches!(blind, Err(DecisionStoreError::DecisionChanged(_))));
    let next = record(&on_the_row(&merge.id, DecisionState::FalsePositive)).unwrap();
    assert_eq!(store.active("p"), [merge, next]);
}

/// A row the reviewer put back after the engine threw it out is shown undecided. The first ruling
/// on it says that none was seen, and is stored; once there is one, it has to be named.
#[test]
fn a_row_that_was_put_back_is_decided_by_a_screen_that_saw_no_decision() {
    let store = DecisionStore::new();
    let seeing_none = |state| NewDecisionReq {
        seen_decision: Some(String::new()),
        ..site_req("row", state, "called by reflection")
    };
    let record = |state| store.record_site("p", &seeing_none(state), ctx("run-1"));
    record(DecisionState::EngineRestored).unwrap();
    record(DecisionState::Confirmed).expect("a put-back row has no decision on it");
    assert!(matches!(
        record(DecisionState::Ignored),
        Err(DecisionStoreError::DecisionChanged(_))
    ));
}

/// The server stored a decision and its answer was lost, so the screen sends it again: the record
/// that is there is the answer, and there is one record.
#[test]
fn a_decision_sent_again_after_a_lost_answer_is_stored_once() {
    let store = DecisionStore::new();
    let sent = NewDecisionReq {
        seen_decision: Some(String::new()),
        decided_at: "2026-12-22T09:00:00Z".to_string(),
        ..site_req("row", DecisionState::Ignored, "client accepts it")
    };
    let first = store.record_site("p", &sent, ctx("run-1")).unwrap();
    let again = store.record_site("p", &sent, ctx("run-1")).unwrap();
    assert_eq!(first, again);
    assert_eq!(store.list("p").len(), 1);
}

async fn standings(app: &axum::Router, pid: &str) -> DecisionsResp {
    let (_, body) = call(app, "GET", &format!("/api/projects/{pid}/decisions"), None).await;
    serde_json::from_value(body).unwrap()
}

#[tokio::test]
async fn a_decision_on_a_moved_row_is_refused_until_it_names_what_it_replaces() {
    let (state, app, pid) = app_with_project();
    let (_, new_key, earlier_id, second) = moved_after_a_decision(&state, &app, &pid).await;
    let before = standings(&app, &pid).await;
    let waiting = before.standings.iter().find(|s| s.key == new_key).unwrap();
    assert_eq!(
        waiting.stale.as_ref().map(|s| s.decision_id.as_str()),
        Some(earlier_id.as_str()),
        "the earlier decision waits on the moved row as a stale one"
    );

    // A sender that does not name it has not seen it, so nothing is replaced (#1713).
    let uri = format!("/api/projects/{pid}/decisions");
    let decided = to_json(&PostDecisionsReq::Decide(Box::new(site_req(
        &new_key,
        DecisionState::Confirmed,
        "",
    ))));
    let (status, body) = call_unfilled(&app, "POST", &uri, Some(decided.clone())).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], REPLACES_CHANGED_CODE);
    assert_eq!(standings(&app, &pid).await.decisions.len(), 1);

    // An up to date screen names it, and the record links it.
    let (status, body) = call(&app, "POST", &uri, Some(decided)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let done: DecisionRecorded = serde_json::from_value(body).unwrap();
    assert_eq!(done.decision.replaces.as_deref(), Some(earlier_id.as_str()));
    assert_eq!(done.replaced, 1);

    // The earlier record and its reason stay; the stale one no longer shows.
    let after = standings(&app, &pid).await;
    let kept = after.decisions.iter().find(|d| d.id == earlier_id).unwrap();
    assert_eq!(kept.reason, EARLIER_REASON);
    assert!(kept.revoked_at.is_none());
    let s = after.standings.iter().find(|s| s.key == new_key).unwrap();
    assert!(s.stale.is_none() && s.decision.is_some());

    // The detail reads the replaced decision back, its reason in full.
    let sub = second
        .report
        .findings
        .iter()
        .find(|f| f.site_key == new_key)
        .unwrap()
        .group_path
        .last()
        .unwrap()
        .clone();
    let (status, body) = call(
        &app,
        "GET",
        &format!("/api/projects/{pid}/review/sites?node={sub}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let page: camerata_api_types::review_view::SitesPage = serde_json::from_value(body).unwrap();
    let r = page.rows.iter().find(|r| r.site_key == new_key).unwrap();
    let replaced = r
        .decision
        .as_ref()
        .and_then(|d| d.replaces.as_ref())
        .expect("the row's decision names what it replaced");
    assert_eq!(replaced.id, earlier_id);
    assert_eq!(replaced.state, DecisionState::FalsePositive);
    assert_eq!(replaced.reason, EARLIER_REASON);
    assert!(r.stale_decision.is_none());
}

#[tokio::test]
async fn a_request_that_names_another_stale_decision_is_refused_and_nothing_is_written() {
    let (state, app, pid) = app_with_project();
    let (_, new_key, _, _) = moved_after_a_decision(&state, &app, &pid).await;
    let count = standings(&app, &pid).await.decisions.len();
    let (status, body) = call(
        &app,
        "POST",
        &format!("/api/projects/{pid}/decisions"),
        Some(to_json(&PostDecisionsReq::Decide(Box::new(
            NewDecisionReq {
                replaces: Some("d-999999".to_string()),
                ..site_req(&new_key, DecisionState::Confirmed, "")
            },
        )))),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "replaces_changed", "{body}");
    assert_eq!(standings(&app, &pid).await.decisions.len(), count);
}

#[tokio::test]
async fn a_request_that_names_the_stale_decision_it_saw_is_recorded_with_it() {
    let (state, app, pid) = app_with_project();
    let (_, new_key, earlier_id, _) = moved_after_a_decision(&state, &app, &pid).await;
    let (status, body) = call(
        &app,
        "POST",
        &format!("/api/projects/{pid}/decisions"),
        Some(to_json(&PostDecisionsReq::Decide(Box::new(
            NewDecisionReq {
                replaces: Some(earlier_id.clone()),
                ..site_req(&new_key, DecisionState::TechDebtLater, "")
            },
        )))),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let done: DecisionRecorded = serde_json::from_value(body).unwrap();
    assert_eq!(done.decision.replaces, Some(earlier_id));
}

#[tokio::test]
async fn a_group_decision_links_each_row_it_writes_over_a_stale_decision() {
    let (state, app, pid) = app_with_project();
    let (_, new_key, earlier_id, second) = moved_after_a_decision(&state, &app, &pid).await;
    let tree = second.report.tree.clone().unwrap();
    let node = rule_node(&tree, "SEC-1");
    let (status, body) = call(
        &app,
        "POST",
        &format!("/api/projects/{pid}/decisions"),
        Some(to_json(&PostDecisionsReq::Decide(Box::new(node_req(
            &node,
            DecisionState::Confirmed,
            "both reach the secret store",
        ))))),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let done: DecisionRecorded = serde_json::from_value(body).unwrap();
    assert_eq!(done.inherited_count, 2);
    assert_eq!(done.replaced, 1, "one of the two rows had a stale decision");

    let after = standings(&app, &pid).await;
    let per_site: Vec<&Decision> = after
        .decisions
        .iter()
        .filter(|d| d.inherited_from.as_deref() == Some(done.decision.id.as_str()))
        .collect();
    let moved = per_site.iter().find(|d| d.key == new_key).unwrap();
    assert_eq!(moved.replaces.as_deref(), Some(earlier_id.as_str()));
    assert!(
        per_site
            .iter()
            .filter(|d| d.key != new_key)
            .all(|d| d.replaces.is_none()),
        "a row with nothing waiting replaces nothing"
    );
}

/// The merge route writes a Merged-into decision too: on a moved row with a stale decision
/// waiting it names the one it replaces, as `/decisions` does, and never retires it silently.
#[tokio::test]
async fn a_merge_on_a_moved_row_records_the_stale_decision_it_replaces() {
    let (state, app, pid) = app_with_project();
    let (_, new_key, earlier_id, second) = moved_after_a_decision(&state, &app, &pid).await;
    let target = second
        .report
        .findings
        .iter()
        .find(|f| f.path == "src/b.rs")
        .unwrap()
        .site_key
        .clone();
    let (status, body) = call(
        &app,
        "POST",
        &format!("/api/projects/{pid}/merge"),
        Some(serde_json::json!({
            "key": new_key,
            "target": target,
            "reason": "the same secret read twice",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let merged: Decision = serde_json::from_value(body).unwrap();
    assert_eq!(merged.state, DecisionState::MergedInto(target));
    assert_eq!(
        merged.replaces.as_deref(),
        Some(earlier_id.as_str()),
        "the merge names the stale decision it replaces"
    );

    // The earlier record and its reason stay in the file; the stale one no longer shows.
    let after = standings(&app, &pid).await;
    let kept = after.decisions.iter().find(|d| d.id == earlier_id).unwrap();
    assert_eq!(kept.reason, EARLIER_REASON);
    let s = after.standings.iter().find(|s| s.key == new_key).unwrap();
    assert!(s.stale.is_none(), "{s:?}");
}

// ── one stale list (#1012) ────────────────────────────────────────────────────────────────

/// The row `key` of the latest inspection as the review screen serves it.
async fn served_row(
    app: &axum::Router,
    pid: &str,
    latest: &InspectionEntry,
    key: &str,
) -> camerata_api_types::review_view::SiteRow {
    let sub = latest
        .report
        .findings
        .iter()
        .find(|f| f.site_key == key)
        .unwrap()
        .group_path
        .last()
        .unwrap()
        .clone();
    let (status, body) = call(
        app,
        "GET",
        &format!("/api/projects/{pid}/review/sites?node={sub}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let page: camerata_api_types::review_view::SitesPage = serde_json::from_value(body).unwrap();
    page.rows.into_iter().find(|r| r.site_key == key).unwrap()
}

/// A run history where the screen's stale list and the decision route's could disagree: the
/// decision on the old row was stored before decisions carried a run id (so no run of its own
/// links the move), and an edit on the same first run does. The screen shows the stale decision
/// beside the moved row, so a press naming it must be recorded with it, never refused as
/// `replaces_changed` on every press with no way forward.
#[tokio::test]
async fn a_stale_decision_the_screen_shows_is_the_one_a_press_on_the_row_replaces() {
    let (state, app, pid) = app_with_project();
    let first = state
        .inspections
        .append(crate::export_rules::test_support::with_bundled_rules(
            &state,
            entry_of(
                &pid,
                vec![
                    row("SEC-1", "src/a.rs", 10, "let a = secret_a();"),
                    row("SEC-1", "src/b.rs", 20, "let b = secret_b();"),
                ],
                "2026-11-02T10:00:00Z",
            ),
        ))
        .unwrap();
    let key_at = |entry: &InspectionEntry, path: &str| {
        entry
            .report
            .findings
            .iter()
            .find(|f| f.path == path)
            .unwrap()
            .site_key
            .clone()
    };
    let old_key = key_at(&first, "src/a.rs");
    // Stored with no run id, as a record from before decisions carried one.
    let earlier = state
        .decisions
        .record_site(
            &pid,
            &site_req(&old_key, DecisionState::FalsePositive, EARLIER_REASON),
            ctx(""),
        )
        .unwrap();
    assert!(earlier.run_id.is_empty());
    // An edit on the other row, made on the first run.
    state
        .edits
        .record_edit(
            &pid,
            crate::edits::EditDraft {
                key: key_at(&first, "src/b.rs"),
                field: crate::edits::EditField::Severity,
                old: "high".to_string(),
                new: "low".to_string(),
                reason: "not reachable".to_string(),
                by: String::new(),
                run_id: String::new(),
                fingerprint: "fp".to_string(),
            },
            crate::edits::EditCtx {
                run_id: &first.id,
                now: "2026-11-02T11:00:00Z",
            },
        )
        .unwrap();
    let second = state
        .inspections
        .append(crate::export_rules::test_support::with_bundled_rules(
            &state,
            entry_of(
                &pid,
                vec![
                    row("SEC-1", "src/a.rs", 11, "let a = secret_a(true);"),
                    row("SEC-1", "src/b.rs", 20, "let b = secret_b();"),
                ],
                "2026-11-03T10:00:00Z",
            ),
        ))
        .unwrap();
    let new_key = key_at(&second, "src/a.rs");
    assert_ne!(old_key, new_key, "the row moved");

    // The screen shows the earlier decision waiting on the moved row.
    let shown = served_row(&app, &pid, &second, &new_key).await;
    let stale = shown
        .stale_decision
        .as_ref()
        .expect("the screen shows the stale decision");
    assert_eq!(stale.id, earlier.id);
    // What the decision standings say waits on the row, checked after the press.
    let waiting = standings(&app, &pid)
        .await
        .standings
        .into_iter()
        .find(|s| s.key == new_key)
        .and_then(|s| s.stale.map(|d| d.decision_id));

    // The press sends what the row showed, and is recorded with it.
    let (status, body) = call(
        &app,
        "POST",
        &format!("/api/projects/{pid}/decisions"),
        Some(to_json(&PostDecisionsReq::Decide(Box::new(
            NewDecisionReq {
                replaces: camerata_ui_core::edits::replaces::pending_stale_id(&shown),
                ..site_req(&new_key, DecisionState::Confirmed, "")
            },
        )))),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "a press naming the stale decision its row showed is recorded: {body}"
    );
    let done: DecisionRecorded = serde_json::from_value(body).unwrap();
    assert_eq!(done.decision.replaces.as_deref(), Some(earlier.id.as_str()));
    assert_eq!(done.replaced, 1);
    assert_eq!(
        waiting.as_deref(),
        Some(earlier.id.as_str()),
        "the standings and the screen read one stale list"
    );
    let after = served_row(&app, &pid, &second, &new_key).await;
    assert!(after.stale_decision.is_none() && after.decision.is_some());
}
