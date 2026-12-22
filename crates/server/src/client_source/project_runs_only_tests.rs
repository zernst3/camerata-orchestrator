//! #1557: a project's saved inspections list holds only the runs that project owns, and a run no
//! project owns is listed only with the runs outside every project, where the owner can delete
//! the ones he chooses.
//!
//! A run is owned by a project when it records that project's id, or when that project's
//! inspection store holds a report of it (an import). Nothing is placed by its repositories: on
//! the owner's machine about 12,000 leftover test runs over `acme/app` (no project id) were all
//! listed under his real project, each with "Start again on this build", and the screen took long
//! to open.
//!
//! No `claude` is started and no model is called. Every run lives under the fixture's sandbox.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use axum::http::StatusCode;

use super::delete_project_tests::put_run_covering;
use super::outside_runs_tests::call;
use super::session_list_round2_tests::{list_sessions, session_file, S1};
use super::test_support::{fixture, report_at, Fx, REPO};

/// How long the project's list and one page of the outside table may take over 12,000 runs, in
/// a debug build on a loaded test machine. Measured from the request to its answer.
pub(super) const BUDGET: Duration = Duration::from_secs(20);

/// The run store the routes read (`run_store::runs_dir`): the fixture's state folder in use.
pub(super) fn use_fixture_state_dir(fx: &Fx) -> camerata_test_env::EnvGuard {
    // `camerata/` is appended to the override, which is where the sandboxed roots expect it.
    camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", fx.root.join("cli-state"))
}

/// A saved run `run_id` over the fixture's own repository (`acme/app`, which the project holds),
/// started from `origin`, recording `project_id`, with `status`. Returns its `run.json`.
pub(super) fn put(
    fx: &Fx,
    run_id: &str,
    project_id: Option<&str>,
    origin: &str,
    status: &str,
) -> PathBuf {
    let run_json = put_run_covering(fx, run_id, project_id, &fx.checkout);
    let mut record: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&run_json).unwrap()).unwrap();
    record["origin"] = serde_json::json!(origin);
    record["status"] = serde_json::json!(status);
    std::fs::write(&run_json, serde_json::to_vec_pretty(&record).unwrap()).unwrap();
    run_json
}

/// The ids a JSON list of rows holds, in order.
pub(super) fn ids(rows: &serde_json::Value) -> Vec<String> {
    rows.as_array()
        .unwrap_or_else(|| panic!("a list: {rows}"))
        .iter()
        .map(|r| r["id"].as_str().unwrap().to_string())
        .collect()
}

pub(super) async fn project_list(app: &axum::Router, project_id: &str) -> serde_json::Value {
    let (status, body) = call(
        app,
        "GET",
        &format!("/api/inspections?project_id={project_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body
}

/// A store with the project's own runs, another project's run and runs no project owns (an app
/// run and a command line run, both over the project's own repository): the project's list holds
/// only its own, and the others no project owns are listed outside every project.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_projects_list_holds_only_the_runs_it_owns() {
    let fx = fixture();
    let _state = use_fixture_state_dir(&fx);
    let other = fx
        .state
        .projects
        .create("Other client", vec!["acme/other".to_string()])
        .unwrap();
    let own = "20261219T100000Z-own001";
    put(&fx, own, Some(&fx.project_id), "cockpit", "incomplete");
    // An import: a command line run whose report the project's inspection store holds.
    let imported = "20261219T090000Z-imp001";
    put(&fx, imported, None, "cli", "complete");
    let mut report = report_at(REPO, &"0".repeat(40));
    report.run_id = Some(imported.to_string());
    fx.state.set_last_scan(fx.project_id.clone(), report);
    // The other project's own run, over its own repository.
    let theirs = "20261219T110000Z-oth001";
    let theirs_json = put(&fx, theirs, Some(&other.id), "cockpit", "incomplete");
    patch(
        &theirs_json,
        "/repos/0/name",
        serde_json::json!("acme/other"),
    );
    // The leftovers: no project id, over the project's own repository.
    let app_leftover = "20261202T000500Z-left01";
    put(&fx, app_leftover, None, "cockpit", "incomplete");
    let cli_leftover = "20261202T000600Z-left02";
    put(&fx, cli_leftover, None, "cli", "incomplete");
    let app = crate::router(fx.state.clone());

    let body = project_list(&app, &fx.project_id).await;
    assert_eq!(
        ids(&body["inspections"]),
        vec![own.to_string(), imported.to_string()],
        "only the project's own runs: {body}"
    );
    assert_eq!(body["total"], 2, "{body}");

    let (status, outside) = call(&app, "GET", "/api/inspections/outside?status=all", None).await;
    assert_eq!(status, StatusCode::OK, "{outside}");
    assert_eq!(
        ids(&outside["runs"]),
        vec![cli_leftover.to_string(), app_leftover.to_string()],
        "every run no project owns, and only those: {outside}"
    );
    assert_eq!(outside["total"], 2, "{outside}");
    assert_eq!(outside["matched"], 2, "{outside}");
}

/// The template of one small leftover run: an app run on another build than this one (so the
/// project's list would offer "Start again on this build"), with no project id, over the
/// project's own repository, that did not finish.
fn leftover_template(fx: &Fx) -> serde_json::Value {
    let run_json = put(fx, "template", None, "cockpit", "incomplete");
    let mut record: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&run_json).unwrap()).unwrap();
    std::fs::remove_dir_all(run_json.parent().unwrap()).unwrap();
    record["pin"] = serde_json::json!({
        "build": {
            "version": "0.0.0",
            "commit": "b".repeat(40),
            "dirty": false,
            "prompt_schema": 0,
            "clone_prompt_schema": 0
        },
        "corpus_version": "",
        "clone_judge_model": "m"
    });
    record
}

/// Write `n` leftover runs, each its own folder, under the state folder in use.
fn plant_leftovers(fx: &Fx, n: usize) {
    let template = leftover_template(fx);
    let runs = fx.roots().cli_state_dir.unwrap().join("runs");
    for i in 0..n {
        let id = format!("20261202T{:06}Z-{i:06}", i % 240_000);
        let mut record = template.clone();
        record["run_id"] = serde_json::json!(id);
        let dir = runs.join(&id);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("run.json"), serde_json::to_vec(&record).unwrap()).unwrap();
    }
}

/// 12,000 small leftover runs: the project's list answers within the budget with its one own run,
/// and the first page of the outside table answers within the budget with 50 rows and the count
/// of all 12,000. Each is timed from the request to its answer.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn twelve_thousand_leftover_runs_open_within_the_budget() {
    const LEFTOVERS: usize = 12_000;
    let fx = fixture();
    let _state = use_fixture_state_dir(&fx);
    let own = "20261219T100000Z-own001";
    put(&fx, own, Some(&fx.project_id), "cockpit", "incomplete");
    plant_leftovers(&fx, LEFTOVERS);
    let app = crate::router(fx.state.clone());

    let started = Instant::now();
    let body = project_list(&app, &fx.project_id).await;
    let took = started.elapsed();
    assert_eq!(
        ids(&body["inspections"]),
        vec![own.to_string()],
        "only its own run"
    );
    assert!(took < BUDGET, "the project's list took {took:?}");

    let started = Instant::now();
    let (status, outside) = call(
        &app,
        "GET",
        "/api/inspections/outside?status=all&offset=0&limit=50",
        None,
    )
    .await;
    let took = started.elapsed();
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        outside["runs"].as_array().map(Vec::len),
        Some(50),
        "one page"
    );
    assert_eq!(
        outside["total"], LEFTOVERS,
        "the count of every run outside"
    );
    assert_eq!(outside["matched"], LEFTOVERS);
    assert!(took < BUDGET, "the first page took {took:?}");

    // The default view's filter (did not finish) is counted over all of them as well.
    let (_, unfinished) = call(
        &app,
        "GET",
        "/api/inspections/outside?status=incomplete&limit=50",
        None,
    )
    .await;
    assert_eq!(unfinished["matched"], LEFTOVERS);
    let (_, complete) = call(
        &app,
        "GET",
        "/api/inspections/outside?status=complete&limit=50",
        None,
    )
    .await;
    assert_eq!(complete["matched"], 0);
    assert_eq!(complete["runs"].as_array().map(Vec::len), Some(0));
}

pub(super) fn exists(fx: &Fx, run_id: &str) -> bool {
    run_dir(fx, run_id).exists()
}

fn run_dir(fx: &Fx, run_id: &str) -> PathBuf {
    fx.roots().cli_state_dir.unwrap().join("runs").join(run_id)
}

fn session_gone(path: &Path) -> bool {
    !path.exists()
}

/// "Delete runs" on rows the owner selected removes those run folders (and the Claude Code
/// session files a run lists) and nothing else: not the other runs outside, not the project's
/// own run. A run a project owns is refused by name, and kept.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn deleting_selected_runs_outside_removes_only_those() {
    let fx = fixture();
    let _state = use_fixture_state_dir(&fx);
    let own = "20261219T100000Z-own001";
    put(&fx, own, Some(&fx.project_id), "cockpit", "incomplete");
    let first = "20261202T000500Z-left01";
    let run = put(&fx, first, None, "cockpit", "incomplete");
    let session = session_file(&fx, "work-app", S1);
    list_sessions(&run, &[S1]);
    let second = "20261202T000600Z-left02";
    put(&fx, second, None, "cli", "incomplete");
    let kept = "20261202T000700Z-left03";
    put(&fx, kept, None, "cli", "complete");
    let app = crate::router(fx.state.clone());

    let (status, body) = call(
        &app,
        "POST",
        "/api/inspections/outside/delete",
        Some(serde_json::json!({ "run_ids": [first, second] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["deleted"], 2, "{body}");
    assert!(!exists(&fx, first) && !exists(&fx, second));
    assert!(
        session_gone(&session),
        "the run's session file went with it"
    );
    assert!(exists(&fx, kept), "a run not chosen stays");
    assert!(exists(&fx, own), "the project's own run stays");

    // A run the project owns is never deleted from here: refused by name, kept.
    let (status, body) = call(
        &app,
        "POST",
        "/api/inspections/outside/delete",
        Some(serde_json::json!({ "run_ids": [own] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["deleted"], 0, "{body}");
    assert_eq!(body["refused"][0]["run_id"], own, "{body}");
    assert!(exists(&fx, own));
}

/// "Delete all matching" deletes the runs the filter matches when the count the owner confirmed
/// is still the count; when the list changed since, nothing is deleted and it says so.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn deleting_all_matching_a_filter_needs_the_confirmed_count() {
    let fx = fixture();
    let _state = use_fixture_state_dir(&fx);
    let own = "20261219T100000Z-own001";
    put(&fx, own, Some(&fx.project_id), "cockpit", "incomplete");
    let unfinished = ["20261202T000500Z-left01", "20261202T000600Z-left02"];
    for id in unfinished {
        put(&fx, id, None, "cockpit", "incomplete");
    }
    let complete = "20261202T000700Z-left03";
    put(&fx, complete, None, "cli", "complete");
    let app = crate::router(fx.state.clone());

    let filter = serde_json::json!({ "status": "incomplete" });
    let (status, body) = call(
        &app,
        "POST",
        "/api/inspections/outside/delete",
        Some(serde_json::json!({ "matching": filter, "expected": 3 })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert!(
        unfinished.iter().all(|id| exists(&fx, id)),
        "nothing deleted"
    );

    let (status, body) = call(
        &app,
        "POST",
        "/api/inspections/outside/delete",
        Some(serde_json::json!({ "matching": filter, "expected": 2 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["deleted"], 2, "{body}");
    assert!(unfinished.iter().all(|id| !exists(&fx, id)));
    assert!(
        exists(&fx, complete),
        "a run the filter does not match stays"
    );
    assert!(exists(&fx, own), "the project's own run stays");
}

/// Rewrite one field of a saved run's record (`pointer` is a JSON pointer into `run.json`).
pub(super) fn patch(run_json: &Path, pointer: &str, value: serde_json::Value) {
    let mut record: serde_json::Value =
        serde_json::from_slice(&std::fs::read(run_json).unwrap()).unwrap();
    *record.pointer_mut(pointer).unwrap() = value;
    std::fs::write(run_json, serde_json::to_vec_pretty(&record).unwrap()).unwrap();
}

/// The server filters and pages the runs outside every project (#1557): a status, a backend and
/// a search on the repository names narrow `matched` (never `total`); `offset` and `limit` cut
/// the page; and a status or a query field it does not know is refused (400), never read as
/// every run, so "Delete all matching" can never widen by a misspelling.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_outside_list_is_filtered_and_paged_on_the_server() {
    let fx = fixture();
    let _state = use_fixture_state_dir(&fx);
    let a = put(&fx, "20261202T000100Z-left01", None, "cli", "complete");
    patch(&a, "/repos/0/name", serde_json::json!("acme/Needle-one"));
    patch(&a, "/models/backend", serde_json::json!("api"));
    put(&fx, "20261202T000200Z-left02", None, "cli", "complete");
    put(
        &fx,
        "20261202T000300Z-left03",
        None,
        "cockpit",
        "incomplete",
    );
    put(
        &fx,
        "20261202T000400Z-left04",
        None,
        "cockpit",
        "incomplete",
    );
    let app = crate::router(fx.state.clone());
    let page = |query: &'static str| {
        let app = app.clone();
        async move {
            let (status, body) = call(
                &app,
                "GET",
                &format!("/api/inspections/outside?{query}"),
                None,
            )
            .await;
            (status, body)
        }
    };

    let (status, body) = page("status=complete").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        ids(&body["runs"]),
        ["20261202T000200Z-left02", "20261202T000100Z-left01"]
    );
    assert_eq!(
        (body["total"].as_u64(), body["matched"].as_u64()),
        (Some(4), Some(2))
    );
    assert!(body["runs"]
        .as_array()
        .unwrap()
        .iter()
        .all(|r| r["can_delete_run"] == true));

    // Search ignores case and the spaces around it; it narrows the status.
    let (_, body) = page("status=all&q=%20needle%20").await;
    assert_eq!(ids(&body["runs"]), ["20261202T000100Z-left01"]);
    assert_eq!(body["matched"], 1);
    let (_, body) = page("status=incomplete&q=needle").await;
    assert_eq!(body["matched"], 0);

    // The backend, in the plain words a row carries (and the filter offers).
    assert_eq!(
        body["backends"],
        serde_json::json!(["API", "Claude Code subscription"])
    );
    let (_, body) = page("status=all&backend=API").await;
    assert_eq!(ids(&body["runs"]), ["20261202T000100Z-left01"]);

    // Pages: newest first, from `offset`, at most `limit`.
    let (_, body) = page("status=all&offset=1&limit=2").await;
    assert_eq!(
        ids(&body["runs"]),
        ["20261202T000300Z-left03", "20261202T000200Z-left02"]
    );
    assert_eq!(
        (body["matched"].as_u64(), body["offset"].as_u64()),
        (Some(4), Some(1))
    );
    let (_, body) = page("status=all&offset=10&limit=2").await;
    assert!(ids(&body["runs"]).is_empty());
    assert_eq!(body["matched"], 4);

    // Refused, never read as every run.
    for bad in ["status=finished", "stauts=complete", "offset=-1"] {
        let (status, body) = page(bad).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}: {body}");
    }
    let (status, body) = call(
        &app,
        "POST",
        "/api/inspections/outside/delete",
        Some(serde_json::json!({ "matching": { "status": "finished" }, "expected": 4 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    for bad in [
        serde_json::json!({ "matching": { "status": "all" } }),
        serde_json::json!({ "run_ids": [], "matching": {}, "expected": 0 }),
        serde_json::json!({ "ids": ["20261202T000100Z-left01"] }),
    ] {
        let (status, body) = call(
            &app,
            "POST",
            "/api/inspections/outside/delete",
            Some(bad.clone()),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}: {body}");
    }
    let (_, body) = page("status=all").await;
    assert_eq!(body["total"], 4, "nothing was deleted: {body}");
}

/// A run that records a project this data folder does not hold may be a real run of a project in
/// another data folder (all of a user's data folders share one run store): its row says so, and
/// the page counts how many of the matches are of that kind, so a delete can name the number. A
/// run that records no project and a repeatability pass are not of that kind.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_row_and_the_page_say_which_runs_were_started_in_another_project() {
    let fx = fixture();
    let _state = use_fixture_state_dir(&fx);
    let own = "20261219T100000Z-own001";
    put(&fx, own, Some(&fx.project_id), "cockpit", "complete");
    // A project id this folder does not know, and this folder's own id over another repository.
    let unknown = "20261202T000500Z-left05";
    put(&fx, unknown, Some("proj-77"), "cockpit", "complete");
    let elsewhere = "20261202T000400Z-left04";
    let json = put(
        &fx,
        elsewhere,
        Some(&fx.project_id),
        "cockpit",
        "incomplete",
    );
    patch(&json, "/repos/0/name", serde_json::json!("acme/elsewhere"));
    patch(&json, "/repos/0/dir", serde_json::json!("/gone/elsewhere"));
    let none = "20261202T000300Z-left03";
    put(&fx, none, None, "cli", "complete");
    let pass = "20261202T000200Z-left02";
    put(&fx, pass, Some("proj-77"), "repeatability", "complete");
    let app = crate::router(fx.state.clone());

    let (status, body) = call(&app, "GET", "/api/inspections/outside?status=all", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(ids(&body["runs"]), [unknown, elsewhere, none, pass]);
    let flags: Vec<bool> = body["runs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            r["other_project"]
                .as_bool()
                .unwrap_or_else(|| panic!("{r}"))
        })
        .collect();
    assert_eq!(flags, [true, true, false, false]);
    assert_eq!(body["matched_other_project"], 2, "{body}");
    // The count is of the matches, on every page of them.
    let narrowed = "/api/inspections/outside?status=complete&offset=1&limit=1";
    let (_, body) = call(&app, "GET", narrowed, None).await;
    assert_eq!(ids(&body["runs"]), [none]);
    assert_eq!(body["matched"], 3, "{body}");
    assert_eq!(body["matched_other_project"], 1, "{body}");
}

/// #1556 with #1557, over one store: a project with a finished inspection, a later run of its own
/// that stopped and can still be resumed, and a newer unfinished run no project owns over the same
/// repository. The project lists its own two and opens on the finished one, whatever the newer
/// runs are. The table outside every project never lists the run that can be resumed, and a
/// delete that names it anyway keeps it: resuming it is the project's to offer.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_project_opens_on_its_finished_inspection_and_its_resumable_run_cannot_be_deleted_outside(
) {
    let fx = fixture();
    let _state = use_fixture_state_dir(&fx);
    let finished = "20261219T090000Z-fin001";
    put(&fx, finished, Some(&fx.project_id), "cockpit", "complete");
    let mut report = report_at(REPO, &"0".repeat(40));
    report.run_id = Some(finished.to_string());
    fx.state.set_last_scan(fx.project_id.clone(), report);
    let resumable = "20261219T100000Z-res001";
    let resumable_json = put(
        &fx,
        resumable,
        Some(&fx.project_id),
        "cockpit",
        "incomplete",
    );
    let leftover = "20261219T110000Z-left01";
    put(&fx, leftover, None, "cockpit", "incomplete");
    let app = crate::router(fx.state.clone());

    let listed = project_list(&app, &fx.project_id).await;
    assert_eq!(
        ids(&listed["inspections"]),
        vec![resumable.to_string(), finished.to_string()],
        "the project's own runs, and the leftover is not one: {listed}"
    );

    let (status, draft) = call(&app, "GET", "/api/onboard/draft", None).await;
    assert_eq!(status, StatusCode::OK, "{draft}");
    assert_eq!(
        draft["audit"]["run_id"], finished,
        "it opens on the finished inspection: {draft}"
    );

    let (_, outside) = call(&app, "GET", "/api/inspections/outside?status=all", None).await;
    assert_eq!(ids(&outside["runs"]), vec![leftover.to_string()]);

    let (status, done) = call(
        &app,
        "POST",
        "/api/inspections/outside/delete",
        Some(serde_json::json!({ "run_ids": [resumable, leftover] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{done}");
    assert_eq!(done["deleted"], 1, "{done}");
    assert_eq!(done["refused"][0]["run_id"], resumable, "{done}");
    assert!(resumable_json.is_file(), "the resumable run is kept");
    assert!(!exists(&fx, leftover), "the leftover is deleted");
    let listed = project_list(&app, &fx.project_id).await;
    assert_eq!(
        ids(&listed["inspections"]),
        vec![resumable.to_string(), finished.to_string()],
        "and the project still lists both: {listed}"
    );
}
