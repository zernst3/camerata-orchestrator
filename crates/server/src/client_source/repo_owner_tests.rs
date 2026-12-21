//! #1557, fix round: a run is owned by a project only when it records that project's id AND
//! every repository it inspected is one of that project's repositories (or the project imported
//! it). The project id alone does not say whose run it is.
//!
//! Project ids are per data folder (`proj-1` is the first project of every data folder, a test's
//! included), but the run store is one state folder that every data folder shares. On the owner's
//! machine about 12,000 leftover test runs recorded `proj-1` (the id of his real project too) over
//! a repository his project does not hold, so his project's Inspection screen listed every one of
//! them ("This inspection did not finish", "Start again on this build") and hid his finished
//! inspection.
//!
//! The store here holds (a) the project's own runs (one started in it, one imported into it),
//! (b) runs that record the project's id over a repository the project does not hold, and one
//! that records an id no project here has, (c) runs that record no project, and (d) another
//! project's run. The project lists only (a); (b) and (c) are listed only outside every project
//! and can be deleted there; resume, its plan and "Start again" refuse (b); deleting the project
//! keeps (b).
//!
//! No `claude` is started and no model is called. Every run lives under the fixture's sandbox.

use std::time::Instant;

use axum::http::StatusCode;

use super::delete_project::{delete_all, DeleteAllRequest};
use super::outside_runs_tests::call;
use super::project_runs_only_tests::{
    exists, ids, patch, project_list, put, use_fixture_state_dir, BUDGET,
};
use super::test_support::{fixture, report_at, Fx, REPO};

/// The repository the leftover runs inspected: not one of the fixture project's.
const STRAY_REPO: &str = "acme/stray";

const OWN: &str = "20261219T100000Z-own001";
const IMPORTED: &str = "20261219T090000Z-imp001";
const STRAY: &str = "20261218T120000Z-str001";
const STRAY_CLI: &str = "20261218T110000Z-str002";
const UNKNOWN_PROJECT: &str = "20261218T100000Z-unk001";
const NO_PROJECT: &str = "20261217T120000Z-non001";
const NO_PROJECT_CLI: &str = "20261217T110000Z-non002";
const THEIRS: &str = "20261219T110000Z-oth001";

/// A saved run that records `project_id` but inspected [`STRAY_REPO`] in a temporary folder that
/// is gone, as the leftover test runs did.
fn put_stray(fx: &Fx, run_id: &str, project_id: Option<&str>, origin: &str) {
    let run_json = put(fx, run_id, project_id, origin, "incomplete");
    patch(&run_json, "/repos/0/name", serde_json::json!(STRAY_REPO));
    let gone = fx.root.join(".tmpLeftover").join(run_id);
    patch(
        &run_json,
        "/repos/0/dir",
        serde_json::json!(gone.to_string_lossy()),
    );
}

/// The mixed store of the module doc; returns the other project's id.
fn mixed_store(fx: &Fx) -> String {
    let other = fx
        .state
        .projects
        .create("Other client", vec!["acme/other".to_string()])
        .unwrap();
    // (a) The project's own: started in it, and imported into it.
    put(fx, OWN, Some(&fx.project_id), "cockpit", "incomplete");
    put(fx, IMPORTED, None, "cli", "complete");
    let mut report = report_at(REPO, &"0".repeat(40));
    report.run_id = Some(IMPORTED.to_string());
    fx.state.set_last_scan(fx.project_id.clone(), report);
    // (b) The project's id over a repository it does not hold, and an id no project here has.
    put_stray(fx, STRAY, Some(&fx.project_id), "cockpit");
    put_stray(fx, STRAY_CLI, Some(&fx.project_id), "cli");
    put(
        fx,
        UNKNOWN_PROJECT,
        Some("proj-77"),
        "cockpit",
        "incomplete",
    );
    // (c) No project id, over the project's own repository.
    put(fx, NO_PROJECT, None, "cockpit", "incomplete");
    put(fx, NO_PROJECT_CLI, None, "cli", "incomplete");
    // (d) Another project's run over its own repository.
    let theirs = put(fx, THEIRS, Some(&other.id), "cockpit", "incomplete");
    patch(&theirs, "/repos/0/name", serde_json::json!("acme/other"));
    other.id
}

/// The project lists only its own runs; the runs that record its id over a repository it does
/// not hold, the run of a project id no project here has and the runs of no project are listed
/// only outside every project; another project's run is in neither.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_run_recording_the_projects_id_over_another_repository_is_not_the_projects() {
    let fx = fixture();
    let _state = use_fixture_state_dir(&fx);
    let other = mixed_store(&fx);
    let app = crate::router(fx.state.clone());

    let body = project_list(&app, &fx.project_id).await;
    assert_eq!(
        ids(&body["inspections"]),
        [OWN, IMPORTED],
        "only the project's own runs: {body}"
    );
    assert_eq!(body["total"], 2, "{body}");

    let body = project_list(&app, &other).await;
    assert_eq!(ids(&body["inspections"]), [THEIRS], "{body}");

    let (status, outside) = call(&app, "GET", "/api/inspections/outside?status=all", None).await;
    assert_eq!(status, StatusCode::OK, "{outside}");
    assert_eq!(
        ids(&outside["runs"]),
        [
            STRAY,
            STRAY_CLI,
            UNKNOWN_PROJECT,
            NO_PROJECT,
            NO_PROJECT_CLI
        ],
        "every run no project here owns, and only those: {outside}"
    );
    assert_eq!(outside["total"], 5, "{outside}");
    let stray_row = &outside["runs"][0];
    assert_eq!(stray_row["can_delete_run"], true, "{outside}");
    assert_eq!(
        stray_row["can_import"], false,
        "an app run is never imported"
    );
}

/// Resume, its plan, "Start again on this build" and the diagnostic bundle refuse a run that
/// records the open project's id over a repository the project does not hold, saying it belongs
/// to no project here, and nothing is started or changed.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn resume_and_start_again_refuse_a_run_over_another_repository() {
    let fx = fixture();
    let _state = use_fixture_state_dir(&fx);
    mixed_store(&fx);
    assert!(fx.state.projects.set_active(&fx.project_id));
    let app = crate::router(fx.state.clone());
    let refused = |status: StatusCode, body: &serde_json::Value, what: &str| {
        assert_eq!(status, StatusCode::CONFLICT, "{what}: {body}");
        let why = body["error"].as_str().unwrap_or_default();
        assert!(
            why.contains("outside every project"),
            "{what} says the run belongs to no project here: {body}"
        );
        assert!(body["job_id"].is_null(), "{what} started nothing: {body}");
    };

    for run in [STRAY, UNKNOWN_PROJECT] {
        let (status, body) = call(&app, "GET", &format!("/api/inspections/{run}/plan"), None).await;
        refused(status, &body, "the plan");
        let (status, body) = call(
            &app,
            "POST",
            &format!("/api/inspections/{run}/resume"),
            None,
        )
        .await;
        refused(status, &body, "the resume");
        let (status, body) = call(
            &app,
            "POST",
            &format!("/api/inspections/{run}/restart"),
            None,
        )
        .await;
        refused(status, &body, "Start again on this build");
        let record = crate::run_store::read_record(run).unwrap();
        assert_eq!(record.attempt, 1, "the run was not touched");
        assert!(
            crate::routes::resume_project_refusal(&fx.state, &record).is_some(),
            "the diagnostic bundle refuses it the same way"
        );
    }
    // The project's own run is still its to resume.
    let own = crate::run_store::read_record(OWN).unwrap();
    assert_eq!(crate::routes::resume_project_refusal(&fx.state, &own), None);
}

/// "Delete runs" and "Delete source" reach a run that records the project's id over a repository
/// the project does not hold (it is outside every project), and still refuse the project's own.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_run_over_another_repository_can_be_deleted_from_the_outside_table() {
    let fx = fixture();
    let _state = use_fixture_state_dir(&fx);
    mixed_store(&fx);
    let app = crate::router(fx.state.clone());

    let (status, body) = call(
        &app,
        "POST",
        &format!("/api/inspections/{STRAY_CLI}/delete-source"),
        None,
    )
    .await;
    assert_ne!(
        body["code"], "run_belongs_to_a_project",
        "Delete source reaches it ({status}): {body}"
    );

    let (status, body) = call(
        &app,
        "POST",
        "/api/inspections/outside/delete",
        Some(serde_json::json!({ "run_ids": [STRAY, UNKNOWN_PROJECT, OWN] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["deleted"], 2, "{body}");
    assert_eq!(body["refused"][0]["run_id"], OWN, "{body}");
    assert!(!exists(&fx, STRAY) && !exists(&fx, UNKNOWN_PROJECT));
    assert!(exists(&fx, OWN), "the project's own run stays");
}

/// Deleting the project removes its own run and keeps a run that records its id over a
/// repository it does not hold: that run is not the project's (another data folder's project
/// with the same id may have started it).
#[tokio::test]
#[serial_test::serial(process_env)]
async fn deleting_the_project_keeps_a_run_over_another_repository() {
    let fx = fixture();
    let _state = use_fixture_state_dir(&fx);
    put(&fx, OWN, Some(&fx.project_id), "cockpit", "complete");
    put_stray(&fx, STRAY, Some(&fx.project_id), "cockpit");

    delete_all(
        &fx.state,
        &fx.project_id,
        &DeleteAllRequest {
            confirm: "Acme".to_string(),
        },
    )
    .await
    .unwrap();

    assert!(!exists(&fx, OWN), "the project's own run went with it");
    assert!(exists(&fx, STRAY), "the run over another repository stays");
}

/// The owner's store: 12,000 leftover app runs that record the project's id over a repository
/// the project does not hold, each on another build (so a listed one would offer "Start again on
/// this build"). The project's list answers within the budget with its one own run; the outside
/// table counts all 12,000.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn twelve_thousand_leftovers_with_the_projects_id_are_not_listed_in_it() {
    const LEFTOVERS: usize = 12_000;
    let fx = fixture();
    let _state = use_fixture_state_dir(&fx);
    put(&fx, OWN, Some(&fx.project_id), "cockpit", "complete");
    put_stray(&fx, "template", Some(&fx.project_id), "cockpit");
    let runs = fx.roots().cli_state_dir.unwrap().join("runs");
    let template_json = runs.join("template").join("run.json");
    let mut template: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&template_json).unwrap()).unwrap();
    std::fs::remove_dir_all(template_json.parent().unwrap()).unwrap();
    template["pin"] = serde_json::json!({
        "build": {
            "version": "0.0.0",
            "commit": "a".repeat(40),
            "dirty": false,
            "prompt_schema": 0,
            "clone_prompt_schema": 0
        },
        "corpus_version": "",
        "clone_judge_model": "m"
    });
    for i in 0..LEFTOVERS {
        let id = format!("20261202T{:06}Z-{i:06}", i % 240_000);
        let mut record = template.clone();
        record["run_id"] = serde_json::json!(id);
        let dir = runs.join(&id);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("run.json"), serde_json::to_vec(&record).unwrap()).unwrap();
    }
    let app = crate::router(fx.state.clone());

    let started = Instant::now();
    let body = project_list(&app, &fx.project_id).await;
    let took = started.elapsed();
    assert_eq!(
        ids(&body["inspections"]),
        [OWN],
        "only its own run, total {}",
        body["total"]
    );
    assert_eq!(body["total"], 1);
    assert!(took < BUDGET, "the project's list took {took:?}");

    let (status, outside) = call(
        &app,
        "GET",
        "/api/inspections/outside?status=all&offset=0&limit=50",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(outside["total"], LEFTOVERS, "every leftover is outside");
}
