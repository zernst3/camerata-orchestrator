//! #1612: a project keeps the models of its first inspection. The inspections here run the app's
//! own scan job against a fake `claude` on PATH that logs the arguments of every call, so a test
//! reads which models were really asked. No live or paid model call.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::Duration;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use camerata_test_env::EnvGuard;
use tempfile::TempDir;
use tower::ServiceExt;

use super::*;
use crate::client_source::test_support::{fixture, install_fake_claude, report_at, Fx, REPO};
use crate::inspections::InspectionKind;
use crate::jobs::JobState;
use crate::project::{ProjectStore, RuleSelection};
use crate::test_git::{commit_all, write_file};
use crate::{router, start_audit_job, AppState, AuditJobOptions, AuditReq};

const RULE: &str = "ARCH-CURRENCY-CONSISTENCY-1";
const PRE_LOCK: &str = include_str!("../../tests/fixtures/pre_lock_project/projects.json");

/// Defaults a later release might ship: every role differs from today's.
fn later_defaults() -> InspectionDefaults {
    InspectionDefaults {
        finder: "claude-opus-5".to_string(),
        audit: "claude-sonnet-5".to_string(),
        calibration: "claude-opus-5".to_string(),
        group_review: "claude-fable-5".to_string(),
        fix_on_haiku: "claude-haiku-4-5-20251001".to_string(),
        rule_fit: "claude-sonnet-5".to_string(),
        duplicate_check: "claude-sonnet-5".to_string(),
        clone_judge: "claude-haiku-4-5-20251001".to_string(),
    }
}

/// The models a project's eight rows hold.
fn rows(state: &AppState, id: &str) -> BTreeMap<InspectionRole, String> {
    role_models(&state.projects.get(id).expect("project"))
}

fn expected(d: &InspectionDefaults) -> BTreeMap<InspectionRole, String> {
    InspectionRole::ALL
        .into_iter()
        .map(|r| (r, d.model(r).to_string()))
        .collect()
}

// ── The rows a first inspection locks ───────────────────────────────────────────────────────

#[test]
fn a_new_project_is_seeded_with_the_defaults_in_force() {
    let store = ProjectStore::new();
    store.set_inspection_defaults(later_defaults());
    let p = store.create("acme-new", vec![]).unwrap();
    assert_eq!(p.step_models.audit, "claude-sonnet-5");
    assert_eq!(p.step_models.calibration, "claude-opus-5");
    assert_eq!(p.review.group_review_model, "claude-fable-5");
    assert!(p.inspection_models.is_none(), "creating locks nothing");
}

#[test]
fn a_first_inspection_resolves_every_row_and_the_fix_model_the_switch_picks() {
    let store = ProjectStore::new();
    let p = store.create("acme-new", vec![]).unwrap();
    let today = InspectionDefaults::built_in();
    let none = RequestPicks::default();
    assert_eq!(
        first_inspection_models(&p, none, true, &today),
        expected(&today)
    );
    // With the measure off, the fix stage follows the calibration model, and that is what is kept.
    let off = first_inspection_models(&p, none, false, &today);
    assert_eq!(off[&InspectionRole::Fix], today.calibration);
    // The request's own picks win, as they do for the run.
    let picked = first_inspection_models(
        &p,
        RequestPicks {
            audit: Some("claude-sonnet-5"),
            calibration: Some(" claude-opus-5 "),
        },
        false,
        &today,
    );
    assert_eq!(picked[&InspectionRole::Audit], "claude-sonnet-5");
    assert_eq!(picked[&InspectionRole::Calibration], "claude-opus-5");
    assert_eq!(picked[&InspectionRole::Fix], "claude-opus-5");
}

// ── A project inspected before the lock ─────────────────────────────────────────────────────

/// A report of an inspection that called a model, made before the lock.
fn old_report(run_id: &str, started_at: &str) -> crate::onboard::ScanReport {
    let mut r = report_at("acme/ledger", "0000000000000000000000000000000000000001");
    r.run_id = Some(run_id.to_string());
    r.provenance.started_at = started_at.to_string();
    r.provenance.audit_model = Some("claude-sonnet-5".to_string());
    r.provenance.calibration_model = Some("claude-opus-5".to_string());
    r.provenance.group_review_model = Some("claude-fable-5-1".to_string());
    r
}

/// The data folder of an app that inspected `proj-1` of the saved project file before the lock.
struct Before {
    dir: TempDir,
}

impl Before {
    fn new() -> Self {
        let dir = TempDir::new().unwrap();
        std::fs::write(dir.path().join("projects.json"), PRE_LOCK).unwrap();
        let store = crate::inspections::InspectionStore::at(dir.path().join("inspections"));
        for (run, at) in [
            ("run-pre-lock-first", "2026-11-02T09:00:00Z"),
            ("run-pre-lock-latest", "2026-12-01T09:00:00Z"),
        ] {
            store
                .append(InspectionEntry::from_report(
                    "proj-1",
                    old_report(run, at),
                    InspectionKind::Full,
                ))
                .unwrap();
        }
        Self { dir }
    }

    fn state(&self) -> AppState {
        AppState::from_data_dir(self.dir.path())
    }

    fn saved(&self) -> serde_json::Value {
        let text = std::fs::read_to_string(self.dir.path().join("projects.json")).unwrap();
        serde_json::from_str(&text).unwrap()
    }
}

/// What the older project is locked to: the latest inspection's record, then its own saved pick,
/// then the default in force when the lock shipped.
fn older_project_rows() -> BTreeMap<InspectionRole, String> {
    [
        (InspectionRole::Finder, "claude-opus-5-5"),
        (InspectionRole::Audit, "claude-sonnet-5"),
        (InspectionRole::Calibration, "claude-opus-5"),
        (InspectionRole::GroupReview, "claude-fable-5-1"),
        (InspectionRole::Fix, "claude-haiku-5-5"),
        (InspectionRole::RuleFit, "claude-sonnet-5"),
        (InspectionRole::DuplicateCheck, "claude-sonnet-5-5"),
        (InspectionRole::CloneJudge, "claude-haiku-5-5"),
    ]
    .into_iter()
    .map(|(r, m)| (r, m.to_string()))
    .collect()
}

/// Loading the saved project file rewrites no model of the inspected project, and still moves the
/// Fable 5.1 pick of the one never inspected.
#[test]
fn loading_a_saved_project_file_leaves_an_inspected_project_alone() {
    let before = Before::new();
    let state = before.state();
    let saved = before.saved();
    assert_eq!(
        saved["projects"][0]["review"]["group_review_model"],
        "claude-fable-5-1"
    );
    assert_eq!(
        state
            .projects
            .get("proj-1")
            .unwrap()
            .review
            .group_review_model,
        "claude-fable-5-1"
    );
    assert_eq!(
        state
            .projects
            .get("proj-2")
            .unwrap()
            .review
            .group_review_model,
        "claude-fable-5-2"
    );
}

#[test]
fn an_older_project_reads_as_locked_from_its_latest_record_and_saves_nothing() {
    let before = Before::new();
    let state = before.state();
    // A later release changes every default: the older project is not touched by it.
    state.projects.set_inspection_defaults(later_defaults());
    let saved = before.saved();
    let view = state.inspection_view(state.projects.get("proj-1").unwrap());
    assert_eq!(role_models(&view), older_project_rows());
    let lock = view.inspection_models.expect("reads as locked");
    assert_eq!(lock.set_by.0, "run-pre-lock-first");
    assert_eq!(lock.set_on, "2026-11-02");
    assert_eq!(before.saved(), saved, "reading saves nothing");
    // A project never inspected is not locked by reading it.
    let other = state.inspection_view(state.projects.get("proj-2").unwrap());
    assert!(other.inspection_models.is_none());
}

#[test]
fn an_agent_finder_run_that_recorded_no_finder_model_gets_the_one_resume_assumes() {
    let mut report = old_report("run-agent", "2026-11-02T09:00:00Z");
    report
        .ledger
        .record_finder_coverage("acme/ledger", [Default::default()]);
    let entry = InspectionEntry::from_report("proj-1", report, InspectionKind::Full);
    assert_eq!(
        recorded_models(&entry, None)[&InspectionRole::Finder],
        crate::run_store::LEGACY_FINDER_MODEL
    );
}

#[test]
fn what_a_stage_really_ran_on_wins_over_the_pick() {
    let mut report = old_report("run-stages", "2026-11-02T09:00:00Z");
    report.ledger.record_model_stages(
        serde_json::from_value(serde_json::json!({
            "stages": [{
                "stage": serde_json::to_value(Stage::RuleFit).unwrap(),
                "models": { "claude-sonnet-5 (requested)": 3, "claude-haiku-5-5 (requested)": 1 }
            }]
        }))
        .unwrap(),
    );
    let entry = InspectionEntry::from_report("proj-1", report, InspectionKind::Full);
    assert_eq!(
        recorded_models(&entry, None)[&InspectionRole::RuleFit],
        "claude-sonnet-5"
    );
}

#[test]
fn a_save_that_fails_leaves_the_project_as_it_was() {
    let dir = TempDir::new().unwrap();
    let store = ProjectStore::load_or_new(dir.path().join("projects.json"));
    let p = store.create("acme-new", vec![]).unwrap();
    // The file the save is written beside cannot be written.
    std::fs::create_dir(dir.path().join("projects.json.tmp")).unwrap();
    let got = store.update_checked(&p.id, |p| p.name = "changed".to_string());
    assert!(got.is_err(), "{got:?}");
    assert_eq!(store.get(&p.id).unwrap().name, "acme-new");
}

/// A retired model is one the registry answers for and no longer lists. A hand-typed id, and a
/// provider model while that provider's list was never fetched, are not called retired.
#[test]
fn only_a_model_the_registry_answers_for_can_be_retired() {
    let state = AppState::new(std::sync::Arc::new(crate::InMemoryStoryStore::new()));
    assert!(state.model_is_listed("claude-opus-5-5"));
    assert!(!state.model_is_listed("claude-retired-1"));
    assert!(state.model_is_listed("test-model"), "typed by hand");
    assert!(
        state.model_is_listed("vendor/model-x"),
        "list never fetched"
    );
    let mut entry = state.model_registry.all_entries()[0].clone();
    entry.id = "vendor/model-y".to_string();
    state.model_registry.seed_openrouter_entries(vec![entry]);
    assert!(state.model_is_listed("vendor/model-y"));
    assert!(!state.model_is_listed("vendor/model-x"), "no longer listed");
}

/// A project saved with no model stored anywhere, inspected once before the lock: what the run
/// recorded, else the defaults of the day the lock shipped. The same after a restart, and after a
/// change by hand and another restart.
#[tokio::test]
async fn a_project_saved_with_no_models_stored_is_locked_from_its_record_across_restarts() {
    let before = Before::new();
    crate::inspections::InspectionStore::at(before.dir.path().join("inspections"))
        .append(InspectionEntry::from_report(
            "proj-3",
            old_report("run-no-models", "2026-11-05T09:00:00Z"),
            InspectionKind::Full,
        ))
        .unwrap();
    let mut locked = older_project_rows();
    locked.insert(InspectionRole::RuleFit, "claude-sonnet-5-5".to_string());
    let view = |state: &AppState| {
        state.projects.set_inspection_defaults(later_defaults());
        state.inspection_view(state.projects.get("proj-3").unwrap())
    };
    assert_eq!(role_models(&view(&before.state())), locked);
    assert_eq!(
        role_models(&view(&before.state())),
        locked,
        "after a restart"
    );

    let state = before.state();
    let (status, body) = step(
        &state,
        "proj-3",
        serde_json::json!({ "step": "fix", "model": "claude-opus-5-5", "confirmed": true }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    locked.insert(InspectionRole::Fix, "claude-opus-5-5".to_string());
    let again = before.state().projects.get("proj-3").unwrap();
    assert_eq!(role_models(&again), locked);
    let lock = again.inspection_models.expect("saved");
    assert_eq!(lock.set_on, "2026-11-05");
    assert_eq!(lock.changes.len(), 1);
}

/// A damaged history file still says the project was inspected: the load step leaves its models
/// alone and a first lock takes no default newer than the lock.
#[test]
fn a_damaged_history_file_never_hands_an_inspected_project_newer_models() {
    let before = Before::new();
    std::fs::write(
        before.dir.path().join("inspections").join("proj-3.json"),
        "not an inspection file",
    )
    .unwrap();
    let state = before.state();
    state.projects.set_inspection_defaults(later_defaults());
    assert!(state.inspections.history_set_aside("proj-3"));
    assert_eq!(
        state.first_lock_defaults("proj-3"),
        InspectionDefaults::before_the_lock()
    );
    assert_eq!(state.first_lock_defaults("proj-2"), later_defaults());
}

/// A second click on the confirmation records nothing more, and a refused write changes nothing.
#[tokio::test]
async fn a_double_confirm_records_one_change_and_a_refused_write_records_none() {
    let before = Before::new();
    let state = before.state();
    let change = serde_json::json!({
        "step": "audit", "model": "claude-opus-5", "confirmed": true
    });
    for _ in 0..2 {
        let (status, body) = step(&state, "proj-1", change.clone()).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["ok"], true, "{body}");
    }
    let lock = state.projects.get("proj-1").unwrap().inspection_models;
    assert_eq!(lock.expect("locked").changes.len(), 1);

    std::fs::create_dir(before.dir.path().join("projects.json.tmp")).unwrap();
    let (_, body) = step(
        &state,
        "proj-1",
        serde_json::json!({ "step": "audit", "model": "claude-sonnet-5-5", "confirmed": true }),
    )
    .await;
    assert_eq!(body["ok"], false, "{body}");
    let p = state.projects.get("proj-1").unwrap();
    assert_eq!(p.step_models.audit, "claude-opus-5");
    assert_eq!(p.inspection_models.expect("locked").changes.len(), 1);
}

// ── The settings routes ─────────────────────────────────────────────────────────────────────

async fn call(
    state: &AppState,
    method: &str,
    uri: &str,
    body: serde_json::Value,
) -> (StatusCode, serde_json::Value) {
    let resp = router(state.clone())
        .oneshot(
            Request::builder()
                .method(method)
                .uri(uri)
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or_default())
}

async fn step(
    state: &AppState,
    id: &str,
    body: serde_json::Value,
) -> (StatusCode, serde_json::Value) {
    call(
        state,
        "POST",
        &format!("/api/projects/{id}/step-models"),
        body,
    )
    .await
}

#[tokio::test]
async fn the_project_list_shows_an_older_project_locked() {
    let before = Before::new();
    let (status, list) = call(
        &before.state(),
        "GET",
        "/api/projects",
        serde_json::Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list[0]["review"]["finder_model"], "claude-opus-5-5");
    assert_eq!(list[0]["inspection_models"]["set_on"], "2026-11-02");
    assert!(list[1].get("inspection_models").is_none(), "{list}");
}

#[tokio::test]
async fn a_change_to_a_locked_model_needs_a_confirmation_and_is_recorded() {
    let before = Before::new();
    let state = before.state();
    let change = serde_json::json!({ "step": "group_review", "model": "claude-opus-5-5" });
    let (status, body) = step(&state, "proj-1", change.clone()).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["confirm_required"], true, "{body}");
    assert_eq!(body["changes"][0]["row"], "Group review model", "{body}");
    assert_eq!(
        body["changes"][0]["old_model"], "claude-fable-5-1",
        "{body}"
    );
    assert_eq!(body["changes"][0]["new_model"], "claude-opus-5-5", "{body}");
    assert_eq!(
        state
            .projects
            .get("proj-1")
            .unwrap()
            .review
            .group_review_model,
        "claude-fable-5-1",
        "nothing changes without the confirmation"
    );

    let mut confirmed = change;
    confirmed["confirmed"] = serde_json::json!(true);
    let (status, body) = step(&state, "proj-1", confirmed).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["ok"], true, "{body}");
    let p = state.projects.get("proj-1").unwrap();
    assert_eq!(p.review.group_review_model, "claude-opus-5-5");
    let lock = p.inspection_models.expect("saved with the change");
    let change = lock
        .latest_change(InspectionRole::GroupReview)
        .expect("recorded");
    assert_eq!(change.old_model, "claude-fable-5-1");
    assert_eq!(change.new_model, "claude-opus-5-5");
    assert_eq!(change.changed_on, today());
    // Survives a restart.
    let again = before.state().projects.get("proj-1").unwrap();
    assert_eq!(again.inspection_models.unwrap().changes.len(), 1);
}

/// A blank pick on a locked row means the built-in default, asked about and saved as its id.
#[tokio::test]
async fn a_blank_pick_on_a_locked_row_saves_the_default_it_stands_for() {
    let before = Before::new();
    let state = before.state();
    let (status, body) = step(
        &state,
        "proj-1",
        serde_json::json!({ "step": "rule_fit", "model": "", "confirmed": true }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        state.projects.get("proj-1").unwrap().review.rule_fit_model,
        InspectionDefaults::built_in().rule_fit
    );
}

#[tokio::test]
async fn a_project_never_inspected_changes_without_a_question() {
    let before = Before::new();
    let state = before.state();
    let (status, body) = step(
        &state,
        "proj-2",
        serde_json::json!({ "step": "group_review", "model": "claude-opus-5" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["ok"], true, "{body}");
}

/// No model profile changes an inspection model, so none asks; the locked rows stay.
#[tokio::test]
async fn a_model_profile_leaves_the_locked_models_and_asks_nothing() {
    let before = Before::new();
    let state = before.state();
    for profile in ["max_efficiency", "balanced", "max_quality", "custom"] {
        let (status, body) = call(
            &state,
            "POST",
            "/api/projects/proj-1/model-profile",
            serde_json::json!({ "profile": profile }),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{profile}: {body}");
        assert_eq!(body["ok"], true, "{profile}: {body}");
        assert_eq!(rows(&state, "proj-1"), older_project_rows(), "{profile}");
    }
}

/// A row says where its model really came from: the latest inspection with that date, the
/// project's own pick or the built-in default. Only what the first inspection recorded has no
/// origin of its own.
#[test]
fn an_older_project_says_where_each_row_came_from() {
    use camerata_api_types::model_lock::RowOrigin;
    let before = Before::new();
    // The first inspection audited on another model than the latest one did.
    let store = crate::inspections::InspectionStore::at(before.dir.path().join("two"));
    let mut first = old_report("run-first", "2026-11-02T09:00:00Z");
    first.provenance.audit_model = Some("claude-opus-4-8".to_string());
    for report in [first, old_report("run-latest", "2026-12-01T09:00:00Z")] {
        store
            .append(InspectionEntry::from_report(
                "proj-1",
                report,
                InspectionKind::Full,
            ))
            .unwrap();
    }
    let state = before.state();
    let project = state.projects.get("proj-1").unwrap();
    let view = super::effective_project(&store, &state.projects.inspection_defaults(), project);
    let lock = view.inspection_models.expect("locked");
    assert_eq!(lock.set_on, "2026-11-02");
    let latest = RowOrigin::Inspection {
        on: "2026-12-01".to_string(),
    };
    for (role, origin) in [
        (InspectionRole::Audit, Some(&latest)),
        // Both inspections agree, so the first one did set these.
        (InspectionRole::Calibration, None),
        (InspectionRole::GroupReview, None),
        (InspectionRole::RuleFit, Some(&RowOrigin::Settings)),
        (InspectionRole::Finder, Some(&RowOrigin::BuiltInDefault)),
        (InspectionRole::Fix, Some(&RowOrigin::BuiltInDefault)),
        (
            InspectionRole::DuplicateCheck,
            Some(&RowOrigin::BuiltInDefault),
        ),
        (InspectionRole::CloneJudge, Some(&RowOrigin::BuiltInDefault)),
    ] {
        assert_eq!(lock.origins.get(&role), origin, "{role:?}");
    }
}

/// Saving an older project's lock keeps where each row came from, across a restart.
#[test]
fn a_saved_older_lock_keeps_where_each_row_came_from() {
    let before = Before::new();
    let locked = before
        .state()
        .lock_inspected_project("proj-1")
        .unwrap()
        .unwrap()
        .inspection_models
        .expect("locked");
    assert!(!locked.origins.is_empty());
    let read = before
        .state()
        .projects
        .get("proj-1")
        .unwrap()
        .inspection_models
        .expect("saved");
    assert_eq!(read.origins, locked.origins);
}

/// With no fix on Haiku, a fix row no inspection recorded follows the calibration model, and says
/// so.
#[test]
fn a_fix_row_that_follows_calibration_says_so() {
    use camerata_api_types::model_lock::RowOrigin;
    let before = Before::new();
    let state = before.state();
    let origins = super::row_origins(
        &state.projects.get("proj-1").unwrap(),
        &BTreeMap::new(),
        &BTreeMap::new(),
        "2026-12-01",
        &state.projects.inspection_defaults(),
        false,
    );
    assert_eq!(
        origins.get(&InspectionRole::Fix),
        Some(&RowOrigin::Calibration)
    );
}

// ── Going back, a pick made while a run prepares, and an import (PR review) ─────────────────

/// Picking the model the inspections used again is no change of what the next one uses.
#[tokio::test]
async fn going_back_to_the_model_the_inspections_used_asks_nothing() {
    let before = Before::new();
    let state = before.state();
    let away = serde_json::json!({
        "step": "group_review", "model": "claude-opus-5-5", "confirmed": true
    });
    let (_, body) = step(&state, "proj-1", away).await;
    assert_eq!(body["ok"], true, "{body}");
    // A third model is still a question.
    let (status, body) = step(
        &state,
        "proj-1",
        serde_json::json!({ "step": "group_review", "model": "claude-opus-5" }),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    let (status, body) = step(
        &state,
        "proj-1",
        serde_json::json!({ "step": "group_review", "model": "claude-fable-5-1" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["ok"], true, "{body}");
    let p = state.projects.get("proj-1").unwrap();
    assert_eq!(p.review.group_review_model, "claude-fable-5-1");
    let lock = p.inspection_models.expect("locked");
    assert_eq!(lock.changes.len(), 2, "both changes stay on record");
}

/// The lock of a run is saved after it has prepared. A pick made in that time is the operator's.
#[test]
fn a_pick_made_while_the_first_inspection_prepares_is_kept_and_recorded() {
    for (pick, kept) in [
        ("claude-opus-5", "claude-opus-5".to_string()),
        // Cleared during the preparation: the default it stands for, never a blank row.
        ("", InspectionDefaults::built_in().finder),
    ] {
        let state = AppState::from_data_dir(TempDir::new().unwrap().path());
        let id = state.projects.create("acme-new", vec![]).unwrap().id;
        state.projects.update(&id, |p| {
            p.review.finder_model = "claude-sonnet-5".to_string();
        });
        let as_read = state.projects.get(&id).unwrap();
        let mut run = as_read.clone();
        let models = first_inspection_models(
            &run,
            RequestPicks::default(),
            true,
            &InspectionDefaults::built_in(),
        );
        apply_lock(&mut run, &models, Default::default(), &today());

        state.projects.update(&id, |p| {
            p.review.finder_model = pick.to_string();
        });
        state
            .commit_inspection_lock(&run, &as_read, "run-1")
            .unwrap();

        let p = state.projects.get(&id).unwrap();
        assert_eq!(p.review.finder_model, kept, "the pick {pick:?} is kept");
        let lock = p.inspection_models.expect("locked");
        assert_eq!(lock.used(InspectionRole::Finder), Some("claude-sonnet-5"));
        assert_eq!(lock.changes.len(), 1, "{:?}", lock.changes);
        let change = &lock.changes[0];
        assert_eq!(change.role, InspectionRole::Finder);
        assert_eq!(change.old_model, "claude-sonnet-5");
        assert_eq!(change.new_model, kept);
        assert_eq!(change.inspections_used, "claude-sonnet-5");
    }
}

fn import_body(name: &str) -> serde_json::Value {
    serde_json::json!({
        "name": name,
        "repos": ["acme/ledger"],
        "onboarded": ["acme/ledger"],
        "overwrite": true,
        "step_models": {
            "audit": "claude-opus-5", "calibration": "claude-sonnet-5", "fix": "claude-opus-5"
        }
    })
}

/// A project inspected before the lock has no mark yet: an import over it locks it first, so the
/// file's models never stand in for the ones its inspections used.
#[tokio::test]
async fn an_import_over_an_older_inspected_project_keeps_its_models() {
    let before = Before::new();
    let state = before.state();
    let (_, body) = call(
        &state,
        "POST",
        "/api/projects/import",
        import_body("acme-ledger"),
    )
    .await;
    assert_eq!(body["ok"], true, "{body}");
    assert_eq!(rows(&state, "proj-1"), older_project_rows());
    let p = state.projects.get("proj-1").unwrap();
    assert!(p.inspection_models.is_some(), "locked before the overwrite");

    // A project never inspected takes the file's models.
    let (_, body) = call(
        &state,
        "POST",
        "/api/projects/import",
        import_body("acme-billing"),
    )
    .await;
    assert_eq!(body["ok"], true, "{body}");
    assert_eq!(
        state.projects.get("proj-2").unwrap().step_models.fix,
        "claude-opus-5"
    );
}

#[tokio::test]
async fn an_import_whose_lock_cannot_be_saved_overwrites_nothing() {
    let before = Before::new();
    let state = before.state();
    std::fs::create_dir(before.dir.path().join("projects.json.tmp")).unwrap();
    let (_, body) = call(
        &state,
        "POST",
        "/api/projects/import",
        import_body("acme-ledger"),
    )
    .await;
    assert_eq!(body["ok"], false, "{body}");
    assert_eq!(body["message"], "the project could not be saved", "{body}");
    let p = state.projects.get("proj-1").unwrap();
    assert_eq!(p.step_models.audit, "claude-sonnet-5-5", "nothing changed");
}

// ── Inspections ─────────────────────────────────────────────────────────────────────────────

struct Rig {
    fx: Fx,
    tools: TempDir,
    _guards: Vec<EnvGuard>,
}

/// One TypeScript repo, the engine finder on the command line backend and a fake `claude`.
fn rig() -> Rig {
    let tools = TempDir::new().unwrap();
    let finding = serde_json::json!({
        "findings": [{
            "path": "src/total.ts", "line": 2, "severity": "high", "rule": RULE,
            "title": "currency mixed with a count", "code": "return a * 2;",
            "detail": "the two are different units",
        }],
        "proposed_rules": [], "needs_files": []
    });
    let fix = serde_json::json!({
        "fixes": [{ "index": 0, "fix": "Convert the count into the order's currency first." }]
    });
    install_fake_claude(tools.path(), "total.ts", &finding, &fix);
    let path = format!(
        "{}:{}",
        tools.path().display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let guards = vec![
        EnvGuard::set("PATH", path),
        EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1"),
        EnvGuard::set(crate::scan_tools::DISABLE_SEMGREP_ENV_VAR, "1"),
    ];
    let fx = fixture();
    write_file(&fx.checkout, "package.json", "{\"private\":true}\n");
    write_file(
        &fx.checkout,
        "src/total.ts",
        "export function total(a: number): number {\n  return a * 2;\n}\n",
    );
    commit_all(&fx.checkout, "typescript sources");
    let rig = Rig {
        fx,
        tools,
        _guards: guards,
    };
    rig.prepare(&rig.fx.project_id);
    rig
}

impl Rig {
    /// Put `project_id` on the engine finder with one rule selected.
    fn prepare(&self, project_id: &str) {
        self.fx
            .state
            .projects
            .update(project_id, |p| {
                p.review.finder = camerata_api_types::project::ProjectFinder::Engine;
                p.ruleset.selections.push(RuleSelection {
                    rule_id: RULE.to_string(),
                    chosen_option: None,
                    repos: Vec::new(),
                    ..Default::default()
                });
            })
            .expect("project");
    }

    async fn request(&self) -> AuditReq {
        let project = self.fx.state.projects.get(&self.fx.project_id).unwrap();
        let mut req =
            crate::client_source::rescan::project_scan_request(&project, &[REPO.to_string()])
                .await
                .unwrap();
        // A full inspection every time, so each one asks the models again.
        req.incremental = false;
        req
    }

    async fn start(&self, project_id: &str, req: AuditReq) -> JobState {
        let job = start_audit_job(
            &self.fx.state,
            req,
            AuditJobOptions {
                project_id: Some(project_id.to_string()),
                ..AuditJobOptions::default()
            },
        )
        .await;
        self.finished(&job).await
    }

    async fn inspect(&self) -> JobState {
        self.start(&self.fx.project_id, self.request().await).await
    }

    async fn finished(&self, job_id: &str) -> JobState {
        for _ in 0..1_200 {
            if let Some(job) = self.fx.state.jobs.get(job_id) {
                if job.status != "running" {
                    return job;
                }
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let job = self.fx.state.jobs.get(job_id);
        let log = std::fs::read_to_string(self.log()).unwrap_or_default();
        panic!(
            "job {job_id} did not finish: {job:?}\n{} log bytes",
            log.len()
        );
    }

    fn log(&self) -> PathBuf {
        self.tools.path().join("prompts.log")
    }

    /// Every model id a call to the fake `claude` asked for, since the last [`Self::forget`].
    fn asked(&self) -> BTreeSet<String> {
        let text = std::fs::read_to_string(self.log()).unwrap_or_default();
        let mut lines = text.lines();
        let mut models = BTreeSet::new();
        while let Some(line) = lines.next() {
            if line == "--model" {
                models.extend(lines.next().map(str::to_string));
            }
        }
        models
    }

    fn forget(&self) {
        let _ = std::fs::remove_file(self.log());
    }

    fn lock(&self) -> Option<InspectionModelLock> {
        let p = self.fx.state.projects.get(&self.fx.project_id).unwrap();
        p.inspection_models
    }
}

/// The first inspection saves every row; a later one, and a rescan of changes, keep them after
/// every built-in default has changed; a project created after that change gets the new ones.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_inspected_project_keeps_its_models_when_the_defaults_change() {
    let rig = rig();
    let today_defaults = InspectionDefaults::built_in();
    let job = rig.inspect().await;
    assert_eq!(job.status, "done", "{:?}", job.message);
    assert_eq!(
        rows(&rig.fx.state, &rig.fx.project_id),
        expected(&today_defaults)
    );
    let lock = rig.lock().expect("the first inspection locks");
    assert_eq!(lock.set_on, today());
    assert!(lock.changes.is_empty(), "nobody picked: {:?}", lock.changes);
    let entry = rig
        .fx
        .state
        .inspections
        .latest(&rig.fx.project_id)
        .expect("recorded");
    assert_eq!(Some(&lock.set_by.0), entry.report.run_id.as_ref());
    let first_asked = rig.asked();
    assert!(
        first_asked.contains(&today_defaults.audit),
        "{first_asked:?}"
    );

    rig.fx
        .state
        .projects
        .set_inspection_defaults(later_defaults());
    rig.forget();
    let job = rig.inspect().await;
    assert_eq!(job.status, "done", "{:?}", job.message);
    assert_eq!(rig.asked(), first_asked, "a new inspection");
    assert_eq!(rig.lock().map(|l| l.set_by), Some(lock.set_by.clone()));

    // The estimate is planned with the same models, not the newer defaults.
    let (_, plan) = call(
        &rig.fx.state,
        "POST",
        "/api/onboard/plan",
        serde_json::json!({
            "repos": [REPO],
            "rules": [{ "id": RULE, "directive": "Do not mix units." }],
            "run_ai_review": true,
        }),
    )
    .await;
    let basis = format!(
        "audit model {}, calibration model {}, group review model {}",
        today_defaults.audit, today_defaults.calibration, today_defaults.group_review
    );
    let text = plan["plan"]["text"].as_str().unwrap_or_default();
    assert!(text.contains(&basis), "{plan}");

    write_file(
        &rig.fx.checkout,
        "src/total.ts",
        "export function total(a: number): number {\n  return a * 3;\n}\n",
    );
    commit_all(&rig.fx.checkout, "edit");
    rig.forget();
    let outcome =
        crate::client_source::rescan::rescan_changes(&rig.fx.state, &rig.fx.project_id, REPO)
            .await
            .expect("the rescan starts");
    let crate::client_source::rescan::RescanOutcome::Started { job_id, .. } = outcome else {
        panic!("expected a job, got {outcome:?}");
    };
    assert_eq!(rig.finished(&job_id).await.status, "done");
    let rescanned = rig.asked();
    assert!(!rescanned.is_empty());
    assert!(rescanned.is_subset(&first_asked), "a rescan: {rescanned:?}");
    assert_eq!(
        rows(&rig.fx.state, &rig.fx.project_id),
        expected(&today_defaults)
    );

    let fresh = rig
        .fx
        .state
        .projects
        .create("acme-next", vec![REPO.to_string()])
        .unwrap();
    rig.fx
        .state
        .projects
        .set_backend(&fresh.id, crate::project::ProjectBackend::Cli)
        .unwrap();
    rig.fx
        .state
        .projects
        .set_client_engagement(&fresh.id, false, false)
        .unwrap();
    rig.prepare(&fresh.id);
    rig.forget();
    let job = rig.start(&fresh.id, rig.request().await).await;
    assert_eq!(job.status, "done", "{:?}", job.message);
    assert_eq!(rows(&rig.fx.state, &fresh.id), expected(&later_defaults()));
    assert!(rig.asked().contains("claude-sonnet-5"), "{:?}", rig.asked());
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_retired_model_refuses_to_start_and_nothing_is_asked_or_switched() {
    let rig = rig();
    assert_eq!(rig.inspect().await.status, "done");
    rig.fx
        .state
        .projects
        .update(&rig.fx.project_id, |p| {
            p.review.group_review_model = "claude-retired-1".to_string()
        })
        .unwrap();
    rig.forget();
    let job = rig.inspect().await;
    assert_eq!(job.status, "failed", "{:?}", job.message);
    assert_eq!(
        job.message.as_deref(),
        Some(
            "The inspection did not start: claude-retired-1 is no longer available. Pick \
             another model for Group review model in the inspection settings."
        )
    );
    assert!(rig.asked().is_empty(), "{:?}", rig.asked());
    assert_eq!(
        rows(&rig.fx.state, &rig.fx.project_id)[&InspectionRole::GroupReview],
        "claude-retired-1"
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_request_naming_another_model_than_the_locked_one_is_refused() {
    let rig = rig();
    assert_eq!(rig.inspect().await.status, "done");
    rig.forget();
    let mut req = rig.request().await;
    req.model = Some("claude-opus-5".to_string());
    let job = rig.start(&rig.fx.project_id, req).await;
    assert_eq!(job.status, "failed", "{:?}", job.message);
    let message = job.message.unwrap_or_default();
    assert!(message.contains("Scan model"), "{message}");
    assert!(rig.asked().is_empty(), "{:?}", rig.asked());
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_lock_that_cannot_be_saved_stops_the_inspection_before_any_model_call() {
    let rig = rig();
    std::fs::create_dir_all(rig.fx.root.join("data").join("projects.json.tmp")).unwrap();
    let job = rig.inspect().await;
    assert_eq!(job.status, "failed", "{:?}", job.message);
    assert_eq!(job.message.as_deref(), Some(NOT_SAVED));
    assert!(rig.asked().is_empty(), "{:?}", rig.asked());
    assert!(rig.lock().is_none());
}

/// A first inspection that fails after its models could have been asked still locks them.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_first_inspection_whose_model_calls_fail_still_locks() {
    let rig = rig();
    std::fs::write(
        rig.tools.path().join("claude"),
        "#!/bin/sh\n[ \"$*\" = --version ] && { echo '2.1.321 (Claude Code)'; exit 0; }\ncat >/dev/null\necho '{\"type\":\"result\",\"is_error\":true,\"result\":\"Your credit balance is too low to access the Anthropic API.\"}'\nexit 1\n",
    )
    .unwrap();
    let job = rig.inspect().await;
    assert_ne!(job.status, "running");
    assert!(rig.lock().is_some(), "{:?}", job.message);
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_start_refused_before_any_model_call_leaves_the_project_unlocked() {
    let rig = rig();
    // A client engagement may not run on the command line backend: refused at the start.
    rig.fx
        .state
        .projects
        .set_client_engagement(&rig.fx.project_id, true, true)
        .unwrap();
    let job = rig.inspect().await;
    assert_eq!(job.status, "failed", "{:?}", job.message);
    assert!(rig.asked().is_empty(), "{:?}", rig.asked());
    assert!(rig.lock().is_none());
    assert!(rows(&rig.fx.state, &rig.fx.project_id)[&InspectionRole::Finder].is_empty());
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_deterministic_only_inspection_locks_nothing() {
    let rig = rig();
    let mut req = rig.request().await;
    req.run_ai_review = false;
    req.run_deterministic = true;
    let job = rig.start(&rig.fx.project_id, req).await;
    assert_eq!(job.status, "done", "{:?}", job.message);
    assert!(rig.lock().is_none());
}
