#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The limits routes and the run start check (#673): load and save contracts, the refusal of an
//! out-of-range or unreadable value by name and a run started after a change seeing it.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use camerata_worktracker::InMemoryStoryStore;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

use super::*;
use crate::run::RunKind;
use crate::{router, AppState};

fn app_with_project() -> (AppState, axum::Router, String) {
    let state = AppState::new(Arc::new(InMemoryStoryStore::new()));
    let project = state
        .projects
        .create("Acme", vec!["acme/app".to_string()])
        .expect("project");
    let app = router(state.clone());
    (state, app, project.id)
}

async fn call(
    app: &axum::Router,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    let body = match body {
        Some(v) => {
            builder = builder.header("content-type", "application/json");
            Body::from(v.to_string())
        }
        None => Body::empty(),
    };
    let resp = app
        .clone()
        .oneshot(builder.body(body).unwrap())
        .await
        .unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

fn row<'a>(view: &'a Value, key: &str) -> &'a Value {
    view["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["key"] == key)
        .unwrap_or_else(|| panic!("no row {key}: {view}"))
}

fn save_with(key: LimitKey, value: Option<u64>) -> Value {
    let mut req = SaveLimitsReq::defaults();
    req.run.insert(key, value);
    serde_json::to_value(req).unwrap()
}

#[tokio::test]
async fn a_project_with_nothing_saved_loads_every_default() {
    let (_state, app, id) = app_with_project();
    let (status, view) = call(&app, "GET", &format!("/api/projects/{id}/limits"), None).await;
    assert_eq!(status, StatusCode::OK, "{view}");
    assert_eq!(view["rows"].as_array().unwrap().len(), LimitKey::ALL.len());
    let agents = row(&view, "agents_at_once");
    assert_eq!(agents["label"], "Agents at once");
    assert_eq!(agents["default"], 3);
    assert_eq!(agents["value"], 3);
    assert_eq!(view["automatic_effort"], true);
    assert_eq!(view["refused"], Value::Null);
}

#[tokio::test]
async fn a_saved_limit_is_kept_and_loaded_back() {
    let (state, app, id) = app_with_project();
    let uri = format!("/api/projects/{id}/limits");
    let (status, saved) = call(
        &app,
        "POST",
        &uri,
        Some(save_with(LimitKey::AgentsAtOnce, Some(2))),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(row(&saved, "agents_at_once")["value"], 2);
    let (_, view) = call(&app, "GET", &uri, None).await;
    assert_eq!(row(&view, "agents_at_once")["value"], 2);
    assert_eq!(row(&view, "agents_at_once")["default"], 3);
    // On the project, as a restart reads it.
    let project = state.projects.get(&id).unwrap();
    assert_eq!(project.limits().unwrap().agents_at_once(), 2);
}

#[tokio::test]
async fn the_per_unit_budget_is_saved_as_the_development_run_spend_limit() {
    let (state, app, id) = app_with_project();
    let uri = format!("/api/projects/{id}/limits");
    let body = save_with(LimitKey::PerUnitBudgetDollars, Some(7));
    let (status, view) = call(&app, "POST", &uri, Some(body)).await;
    assert_eq!(status, StatusCode::OK, "{view}");
    let project = state.projects.get(&id).unwrap();
    assert_eq!(project.dev_run_spend_limit_cents, Some(700));
    assert!(!project.limits.run.contains_key("per_unit_budget_dollars"));
    assert_eq!(row(&view, "per_unit_budget_dollars")["value"], 7);
    // Blank clears it.
    let body = save_with(LimitKey::PerUnitBudgetDollars, None);
    call(&app, "POST", &uri, Some(body)).await;
    assert_eq!(
        state.projects.get(&id).unwrap().dev_run_spend_limit_cents,
        None
    );
}

#[tokio::test]
async fn an_out_of_range_save_is_refused_by_name_and_nothing_is_saved() {
    let (state, app, id) = app_with_project();
    let uri = format!("/api/projects/{id}/limits");
    let (status, body) = call(
        &app,
        "POST",
        &uri,
        Some(save_with(LimitKey::AgentsAtOnce, Some(0))),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["setting"], "Agents at once");
    assert!(
        body["error"]
            .as_str()
            .unwrap()
            .starts_with("The saved Agents at once setting is 0"),
        "{body}"
    );
    assert_eq!(state.projects.get(&id).unwrap().limits, Default::default());
}

#[tokio::test]
async fn an_unknown_project_is_not_found() {
    let (_state, app, _id) = app_with_project();
    let (status, _) = call(&app, "GET", "/api/projects/proj-nope/limits", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let body = serde_json::to_value(SaveLimitsReq::defaults()).unwrap();
    let (status, _) = call(&app, "POST", "/api/projects/proj-nope/limits", Some(body)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn an_unreadable_saved_value_shows_its_sentence_and_refuses_a_run_start() {
    let (state, app, id) = app_with_project();
    state.projects.update(&id, |p| {
        p.limits.run.insert("agents_at_once".into(), json!("three"));
    });
    let (status, view) = call(&app, "GET", &format!("/api/projects/{id}/limits"), None).await;
    assert_eq!(status, StatusCode::OK);
    let refused = view["refused"].as_str().unwrap();
    assert!(
        refused.starts_with("The saved Agents at once setting is \"three\""),
        "{refused}"
    );
    // The run start refuses with the same sentence, and never falls back to the default.
    let (status, body) = call(&app, "POST", "/api/stories/S-1/run", None).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["reason"], refused);
    assert!(state.runs.snapshot_active().is_empty(), "nothing started");
}

#[tokio::test]
async fn a_run_started_after_the_change_sees_two_slots_used() {
    let (state, app, id) = app_with_project();
    let (status, _) = call(
        &app,
        "POST",
        &format!("/api/projects/{id}/limits"),
        Some(save_with(LimitKey::AgentsAtOnce, Some(2))),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    // Two agents hold the two slots.
    state.runs.create("S-1", "scripted", RunKind::Watched);
    state.runs.create("S-2", "scripted", RunKind::Watched);

    let (status, body) = call(&app, "POST", "/api/stories/S-3/run", None).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(
        body["reason"],
        "Not started: 2 of 2 agents are already running, and Agents at once is 2 on this \
         project. Wait for one to finish, or raise Agents at once in Settings, This project, \
         Limits."
    );
    assert_eq!(
        state.runs.snapshot_active().len(),
        2,
        "no third run started"
    );

    // At the default (3) the same start is past the limits check: whatever stops it next is
    // not the limit.
    call(
        &app,
        "POST",
        &format!("/api/projects/{id}/limits"),
        Some(serde_json::to_value(SaveLimitsReq::defaults()).unwrap()),
    )
    .await;
    let (_, body) = call(&app, "POST", "/api/stories/S-3/run", None).await;
    assert!(
        !body.to_string().contains("Agents at once"),
        "the default allows a third: {body}"
    );
}

#[test]
fn a_run_waiting_on_the_owner_holds_no_agent() {
    assert!(holds_an_agent(&RunStatus::Planned));
    assert!(holds_an_agent(&RunStatus::Executing));
    assert!(holds_an_agent(&RunStatus::Gating));
    for waiting in [
        RunStatus::AwaitingClarification,
        RunStatus::AwaitingReview,
        RunStatus::AwaitingQa,
        RunStatus::Cancelled,
    ] {
        assert!(!holds_an_agent(&waiting), "{waiting:?}");
    }
}

#[test]
fn a_change_saved_mid_run_applies_from_the_next_run_start() {
    // A run reads its limits once, at its start, into a value it keeps. Saving afterwards
    // changes the project, not the limits the running run holds.
    let (state, _app, id) = app_with_project();
    let at_start = state.projects.get(&id).unwrap().limits().unwrap();
    state.projects.update(&id, |p| {
        p.limits = save_limits_req(LimitKey::AgentTurns, 5).to_saved();
    });
    assert_eq!(
        at_start.agent_turns(),
        40,
        "the running run keeps its turns"
    );
    let next_start = state.projects.get(&id).unwrap().limits().unwrap();
    assert_eq!(
        next_start.agent_turns(),
        5,
        "the next run start reads the change"
    );
}

fn save_limits_req(key: LimitKey, value: u64) -> SaveLimitsReq {
    let mut req = SaveLimitsReq::defaults();
    req.run.insert(key, Some(value));
    req
}

#[test]
fn the_refusal_names_the_running_count_and_the_limit() {
    let limits = SaveLimitsReq::defaults().resolve().unwrap();
    assert_eq!(agents_at_once_refusal(&limits, 2), None);
    assert!(agents_at_once_refusal(&limits, 3)
        .unwrap()
        .starts_with("Not started: 3 of 3 agents"));
}

/// Round 2 must-fix 5: the per-unit budget has one way in. The older
/// `POST /api/projects/:id/dev-run-spend-limit` accepted any cents (750 among them), which the
/// run start then refused as not a whole number of dollars, so it is gone and a value it would
/// have taken can no longer be saved.
#[tokio::test]
async fn the_older_spend_limit_route_is_retired_and_the_limits_route_is_the_one_way() {
    let (state, app, id) = app_with_project();
    let (status, _) = call(
        &app,
        "POST",
        &format!("/api/projects/{id}/dev-run-spend-limit"),
        Some(json!({ "dev_run_spend_limit_cents": 750 })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "the older route is retired");
    let project = state.projects.get(&id).unwrap();
    assert_eq!(project.dev_run_spend_limit_cents, None, "nothing was saved");
    assert!(
        project.limits().is_ok(),
        "the run start still reads the limits"
    );

    // The limits route takes whole dollars only, so what it saves the run start can read.
    let (status, _) = call(
        &app,
        "POST",
        &format!("/api/projects/{id}/limits"),
        Some(save_with(LimitKey::PerUnitBudgetDollars, Some(8))),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let project = state.projects.get(&id).unwrap();
    assert_eq!(project.dev_run_spend_limit_cents, Some(800));
    assert_eq!(project.limits().unwrap().per_unit_budget_dollars(), Some(8));
}

/// Should-fix 6: a tier offers the levels its model accepts. Every tier's model in today's
/// catalog accepts an effort setting, so each offers all five.
#[tokio::test]
async fn every_tier_offers_the_levels_its_model_accepts() {
    let (_state, app, id) = app_with_project();
    let (_, view) = call(&app, "GET", &format!("/api/projects/{id}/limits"), None).await;
    for tier in view["tiers"].as_array().unwrap() {
        assert_eq!(
            tier["options"],
            json!(["low", "medium", "high", "xhigh", "max"]),
            "{tier}"
        );
    }
}

/// A tier whose model takes no effort setting offers nothing, and its entry is not saved.
#[test]
fn a_tier_whose_model_takes_no_effort_offers_nothing_and_saves_nothing() {
    let no_haiku = |model: &str| !model.starts_with("claude-haiku-");
    assert!(tier_effort_options(ModelTier::Haiku, no_haiku).is_empty());
    assert_eq!(tier_effort_options(ModelTier::Opus, no_haiku).len(), 5);
    let mut req = SaveLimitsReq::defaults();
    req.tier_effort
        .insert("haiku".to_string(), "max".to_string());
    req.tier_effort
        .insert("opus".to_string(), "max".to_string());
    assert_eq!(check_tier_efforts(&mut req, no_haiku), Ok(()));
    assert!(!req.tier_effort.contains_key("haiku"), "nothing to choose");
    assert_eq!(req.tier_effort["opus"], "max");
}

/// A word that is no effort level is refused by the save with the sentence naming the tier.
#[tokio::test]
async fn a_tier_effort_that_is_no_level_is_refused_and_nothing_is_saved() {
    let (state, app, id) = app_with_project();
    let mut req = SaveLimitsReq::defaults();
    req.tier_effort
        .insert("sonnet".to_string(), "extreme".to_string());
    let (status, body) = call(
        &app,
        "POST",
        &format!("/api/projects/{id}/limits"),
        Some(serde_json::to_value(req).unwrap()),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(
        body["error"].as_str().unwrap().contains("extreme"),
        "{body}"
    );
    assert_eq!(state.projects.get(&id).unwrap().limits, Default::default());
}

/// Round 3 must-fix 1: the Loop guard is a Limits row stored as the project's `max_iterations`,
/// there is one way to set it, and the run start reads it through the project's limits.
#[tokio::test]
async fn the_loop_guard_is_saved_as_max_iterations_and_the_older_route_is_retired() {
    let (state, app, id) = app_with_project();
    let (status, _) = call(
        &app,
        "POST",
        &format!("/api/projects/{id}/max-iterations"),
        Some(json!({ "max_iterations": 7 })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "the older route is retired");
    assert_eq!(state.projects.get(&id).unwrap().max_iterations, 1);

    let (status, view) = call(
        &app,
        "POST",
        &format!("/api/projects/{id}/limits"),
        Some(save_with(LimitKey::LoopGuard, Some(4))),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{view}");
    assert_eq!(row(&view, "loop_guard")["value"], 4);
    let project = state.projects.get(&id).unwrap();
    assert_eq!(project.max_iterations, 4, "the one stored value");
    assert!(
        !project.limits.run.contains_key("loop_guard"),
        "not kept a second time in the map"
    );
    assert_eq!(project.limits().unwrap().loop_guard(), 4);

    // Out of its bounds: refused by name, nothing saved.
    let (status, why) = call(
        &app,
        "POST",
        &format!("/api/projects/{id}/limits"),
        Some(save_with(LimitKey::LoopGuard, Some(21))),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(why["setting"], "Loop guard");
    assert_eq!(state.projects.get(&id).unwrap().max_iterations, 4);
}

/// A project saved with a ceiling the Limits row cannot hold refuses the run start by name.
#[tokio::test]
async fn a_saved_loop_guard_outside_its_bounds_is_refused_by_name() {
    let (state, _app, id) = app_with_project();
    state.projects.update(&id, |p| p.max_iterations = 50);
    let why = state.projects.get(&id).unwrap().limits().unwrap_err();
    assert!(
        why.sentence.starts_with("The saved Loop guard setting"),
        "{why}"
    );
}

/// Round 4 must-fix 2 (PO ruling): the Loop guard keeps travelling in a project export, and an
/// import checks its bounds like a save. In range it shows in Limits; out of range (0, 21, a
/// negative number) the import is refused with the field, the value and the range, and nothing
/// is created or overwritten. It is never clamped.
#[tokio::test]
async fn an_import_keeps_a_loop_guard_in_range_and_refuses_one_outside_it_by_name() {
    let (state, app, _id) = app_with_project();
    let before = state.projects.list().len();
    let (status, ok) = call(
        &app,
        "POST",
        "/api/projects/import",
        Some(json!({ "name": "Imported", "max_iterations": 7 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{ok}");
    assert_eq!(ok["ok"], true, "{ok}");
    let imported = ok["project"]["id"].as_str().unwrap().to_string();
    let (_, view) = call(
        &app,
        "GET",
        &format!("/api/projects/{imported}/limits"),
        None,
    )
    .await;
    assert_eq!(row(&view, "loop_guard")["value"], 7);

    for bad in [0, 21, -3] {
        let (_, refused) = call(
            &app,
            "POST",
            "/api/projects/import",
            Some(json!({ "name": "Rejected", "max_iterations": bad })),
        )
        .await;
        assert_eq!(refused["ok"], false, "{refused}");
        let message = refused["message"].as_str().unwrap();
        assert!(
            message.contains(&format!("Loop guard in this import is {bad}"))
                && message.contains("outside 1 to 20"),
            "{message}"
        );
    }
    assert_eq!(
        state.projects.list().len(),
        before + 1,
        "only the in-range import created a project"
    );

    // An overwrite is refused too, and the project keeps its value.
    let (_, refused) = call(
        &app,
        "POST",
        "/api/projects/import",
        Some(json!({ "name": "Imported", "max_iterations": 25, "overwrite": true })),
    )
    .await;
    assert_eq!(refused["ok"], false, "{refused}");
    assert_eq!(state.projects.get(&imported).unwrap().max_iterations, 7);
}

/// #877: every Run limits row in a project export, by one rule.
#[path = "project_limits_travel_tests.rs"]
mod travel;
