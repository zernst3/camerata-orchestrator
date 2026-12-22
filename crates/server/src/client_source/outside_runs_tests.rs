//! #906: the saved command line runs that sit outside every project, listed for the app and the
//! command line with whether their Claude Code session files remain, and the run-level "Delete
//! source" and "Import into a project" from that list.
//!
//! No `claude` is started: a session file is a plain file under the sandboxed Claude Code folder,
//! its id written to the run's list the way the CLI backend writes it, before the call.

use std::path::{Path, PathBuf};

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use tower::ServiceExt;

use super::delete_project_tests::put_run_covering;
use super::outside_runs::{list_outside_runs, render_text, OutsideRun, SessionFiles};
use super::run_sessions::delete_run_sessions;
use super::session_list_round2_tests::{list_sessions, session_file, S1, S2, S3};
use super::test_support::{fixture, report_at, Fx, REPO};
use crate::run_store::{InspectionStatus, RunOrigin};

/// A saved run with no project that inspected `name` in the folder `dir`, started from `origin`
/// on `backend`. Returns its `run.json`.
fn put_outside(
    fx: &Fx,
    run_id: &str,
    name: &str,
    dir: &Path,
    origin: &str,
    backend: &str,
) -> PathBuf {
    let run_json = put_run_covering(fx, run_id, None, dir);
    let mut record: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&run_json).unwrap()).unwrap();
    record["origin"] = serde_json::json!(origin);
    record["repos"][0]["name"] = serde_json::json!(name);
    record["models"]["backend"] = serde_json::json!(backend);
    std::fs::write(&run_json, serde_json::to_vec_pretty(&record).unwrap()).unwrap();
    run_json
}

/// A folder no project holds.
fn stray_folder(fx: &Fx, name: &str) -> PathBuf {
    let dir = fx.root.join("stray").join(name);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn row<'a>(runs: &'a [OutsideRun], id: &str) -> &'a OutsideRun {
    runs.iter()
        .find(|r| r.id == id)
        .unwrap_or_else(|| panic!("run {id} is listed: {runs:#?}"))
}

fn ids(runs: &[OutsideRun]) -> Vec<&str> {
    runs.iter().map(|r| r.id.as_str()).collect()
}

/// A command line run over a folder no project holds is listed with its date, repositories,
/// backend and the session files that remain, with "Delete source" and "Import into a project".
#[tokio::test]
async fn a_command_line_run_over_a_folder_in_no_project_is_listed_with_its_backend_and_sessions() {
    let fx = fixture();
    let stray = stray_folder(&fx, "widget");
    let run = put_outside(&fx, "run-aaaaaaaaaaaa", "acme/widget", &stray, "cli", "cli");
    session_file(&fx, "one", S1);
    session_file(&fx, "two", S2);
    list_sessions(&run, &[S1, S2]);

    let runs = list_outside_runs(&fx.state);

    assert_eq!(ids(&runs), vec!["run-aaaaaaaaaaaa"]);
    let got = row(&runs, "run-aaaaaaaaaaaa");
    assert_eq!(got.repos, vec!["acme/widget".to_string()]);
    assert!(!got.started.is_empty());
    assert_eq!(got.backend, "cli");
    assert_eq!(got.backend_label, "Claude Code subscription");
    assert_eq!(got.origin, Some(RunOrigin::Cli));
    assert_eq!(got.status, Some(InspectionStatus::Complete));
    assert_eq!(got.note, None);
    assert_eq!(
        got.session_files,
        SessionFiles::Listed {
            listed: 2,
            left: Some(2)
        }
    );
    assert_eq!(
        got.session_files_line,
        "Claude Code session files remain on this machine: 2 of the 2 sessions listed."
    );
    assert!(got.can_delete_source && got.can_import);
}

/// Only runs no project shows are listed: not a command line run a project holds every
/// repository of (it is listed under that project), not a run that records its project and not an
/// imported run. A repeatability pass is listed under no project, so it is listed here even over a
/// project's repository, with no import (it saved no report). An app run that records no project
/// and whose repositories no project holds is listed too, with its note and no import (#997 item
/// 2, the product owner's ruling; before it, app runs were never listed here).
#[tokio::test]
async fn only_runs_no_project_lists_are_listed() {
    let fx = fixture();
    let stray = stray_folder(&fx, "widget");
    put_outside(&fx, "run-bbbbbbbbbbb1", REPO, &fx.checkout, "cli", "cli");
    put_run_covering(&fx, "run-bbbbbbbbbbb2", Some(&fx.project_id), &stray);
    put_outside(&fx, "run-bbbbbbbbbbb3", "acme/widget", &stray, "cli", "api");
    let mut report = report_at("acme/widget", &"0".repeat(40));
    report.run_id = Some("run-bbbbbbbbbbb3".to_string());
    fx.state.set_last_scan(fx.project_id.clone(), report);
    put_outside(
        &fx,
        "run-bbbbbbbbbbb4",
        "acme/widget",
        &stray,
        "cockpit",
        "cli",
    );
    put_outside(
        &fx,
        "run-bbbbbbbbbbb5",
        REPO,
        &fx.checkout,
        "repeatability",
        "cli",
    );
    put_outside(&fx, "run-bbbbbbbbbbb6", "acme/widget", &stray, "cli", "api");

    let runs = list_outside_runs(&fx.state);

    assert_eq!(
        ids(&runs),
        vec!["run-bbbbbbbbbbb6", "run-bbbbbbbbbbb5", "run-bbbbbbbbbbb4"]
    );
    let app = row(&runs, "run-bbbbbbbbbbb4");
    assert_eq!(app.origin, Some(RunOrigin::Cockpit));
    assert_eq!(
        app.note.as_deref(),
        Some(super::outside_runs::UNPLACED_NOTE)
    );
    assert!(!app.can_import, "no placing action for an app run (#1014)");
    let pass = row(&runs, "run-bbbbbbbbbbb5");
    assert_eq!(pass.origin, Some(RunOrigin::Repeatability));
    assert!(
        !pass.can_import,
        "a repeatability pass has no report to import"
    );
    let api = row(&runs, "run-bbbbbbbbbbb6");
    assert_eq!(api.backend_label, "API");
    assert_eq!(api.session_files, SessionFiles::None);
    assert_eq!(
        api.session_files_line,
        "No Claude Code session files are listed for this run."
    );
    assert!(!api.can_delete_source, "nothing to delete");
    assert!(api.can_import);
}

/// Whether session files remain is read from the disk: listed sessions whose files are gone are
/// said to be gone, and a list that cannot be read is never read as empty.
#[tokio::test]
async fn whether_session_files_remain_is_read_from_the_disk_and_an_unreadable_list_says_so() {
    let fx = fixture();
    let stray = stray_folder(&fx, "widget");
    let gone = put_outside(&fx, "run-cccccccccc01", "acme/widget", &stray, "cli", "cli");
    list_sessions(&gone, &[S1]);
    let some = put_outside(&fx, "run-cccccccccc02", "acme/widget", &stray, "cli", "cli");
    session_file(&fx, "two", S2);
    list_sessions(&some, &[S2, S3]);
    let damaged = put_outside(&fx, "run-cccccccccc03", "acme/widget", &stray, "cli", "cli");
    let list = list_sessions(&damaged, &[S1]).join("model-sessions.jsonl");
    let good = std::fs::read_to_string(&list).unwrap();
    std::fs::write(&list, format!("{good}not json\n{good}")).unwrap();

    let runs = list_outside_runs(&fx.state);

    let first = row(&runs, "run-cccccccccc01");
    assert_eq!(
        first.session_files,
        SessionFiles::Listed {
            listed: 1,
            left: Some(0)
        }
    );
    assert_eq!(
        first.session_files_line,
        "No Claude Code session file is left of the 1 session listed."
    );
    assert!(
        first.can_delete_source,
        "the list itself is still there to remove"
    );
    let second = row(&runs, "run-cccccccccc02");
    assert_eq!(
        second.session_files_line,
        "Claude Code session files remain on this machine: 1 of the 2 sessions listed."
    );
    let third = row(&runs, "run-cccccccccc03");
    assert!(
        matches!(third.session_files, SessionFiles::Unreadable { .. }),
        "{:?}",
        third.session_files
    );
    assert!(
        third
            .session_files_line
            .starts_with("The list of Claude Code sessions cannot be read ("),
        "{}",
        third.session_files_line
    );
    assert!(
        third.can_delete_source,
        "the delete then says why it refuses"
    );
}

/// The Claude Code folder is read once per list (#906 round 1), by the deletion's own rules: a
/// session kept only as a sidecar folder (`<id>/`, no `<id>.jsonl`) is still left on this
/// machine, a project folder that is a symlink is not followed and a session file that is a
/// symlink is not one. Each id counts as left exactly when the deletion's search finds it.
#[cfg(unix)]
#[tokio::test]
async fn a_sidecar_folder_counts_as_left_and_symlinks_are_not_followed() {
    let fx = fixture();
    let stray = stray_folder(&fx, "widget");
    let run = put_outside(&fx, "run-ffffffffff01", "acme/widget", &stray, "cli", "cli");
    list_sessions(&run, &[S1, S2, S3]);
    let claude = fx.roots().claude_projects_dir.unwrap();
    // S1 is left only as its sidecar folder.
    std::fs::create_dir_all(claude.join("-one").join(S1)).unwrap();
    // S2's file is reachable only through a project folder that is a symlink.
    let elsewhere = fx.root.join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    std::fs::write(elsewhere.join(format!("{S2}.jsonl")), "the prompt").unwrap();
    std::os::unix::fs::symlink(&elsewhere, claude.join("-linked")).unwrap();
    // S3's "file" in a real project folder is a symlink to a file outside.
    std::fs::write(elsewhere.join("target.jsonl"), "the prompt").unwrap();
    std::fs::create_dir_all(claude.join("-three")).unwrap();
    std::os::unix::fs::symlink(
        elsewhere.join("target.jsonl"),
        claude.join("-three").join(format!("{S3}.jsonl")),
    )
    .unwrap();

    let runs = list_outside_runs(&fx.state);

    let got = row(&runs, "run-ffffffffff01");
    assert_eq!(
        got.session_files,
        SessionFiles::Listed {
            listed: 3,
            left: Some(1)
        },
        "only the sidecar folder is a session left on this machine"
    );
    let present = super::outside_runs::present_session_ids(&claude).unwrap();
    for id in [S1, S2, S3] {
        assert_eq!(
            present.contains(id),
            !super::purge::find_session_paths(&claude, id).is_empty(),
            "the list and the deletion agree on {id}"
        );
    }
}

/// "Delete source" from the list removes that run's session files and no other run's. The row
/// then says none are listed and offers no delete; the run stays listed.
#[tokio::test]
async fn delete_source_from_the_list_removes_the_runs_sessions_and_updates_its_row() {
    let fx = fixture();
    let stray = stray_folder(&fx, "widget");
    let run = put_outside(&fx, "run-dddddddddddd", "acme/widget", &stray, "cli", "cli");
    let a = session_file(&fx, "one", S1);
    let b = session_file(&fx, "two", S2);
    list_sessions(&run, &[S1, S2]);
    let other = put_outside(&fx, "run-eeeeeeeeeeee", "acme/gadget", &stray, "cli", "cli");
    let c = session_file(&fx, "three", S3);
    list_sessions(&other, &[S3]);

    let listed = list_outside_runs(&fx.state);
    assert!(row(&listed, "run-dddddddddddd").can_delete_source);

    let done = delete_run_sessions(&fx.state, "run-dddddddddddd")
        .await
        .unwrap();
    assert_eq!(
        done.message(),
        "The Claude Code session files of run run-dddddddddddd were removed from this machine. \
         Its findings, reports and any checkout stay."
    );
    assert!(!a.exists() && !b.exists() && c.exists());

    let after = list_outside_runs(&fx.state);
    let updated = row(&after, "run-dddddddddddd");
    assert_eq!(updated.session_files, SessionFiles::None);
    assert!(!updated.can_delete_source);
    assert!(row(&after, "run-eeeeeeeeeeee").can_delete_source);
}

/// The command line's text: one block per run with its sessions line, then the two commands.
#[tokio::test]
async fn the_command_line_text_lists_each_run_and_the_commands() {
    let fx = fixture();
    assert_eq!(
        render_text(&list_outside_runs(&fx.state)),
        "No saved run sits outside every project.\n"
    );
    let stray = stray_folder(&fx, "widget");
    let run = put_outside(&fx, "run-ffffffffff01", "acme/widget", &stray, "cli", "cli");
    session_file(&fx, "one", S1);
    list_sessions(&run, &[S1]);

    let text = render_text(&list_outside_runs(&fx.state));

    assert!(text.starts_with("run-ffffffffff01  started "), "{text}");
    assert!(
        text.contains("acme/widget  Claude Code subscription  (command line)"),
        "{text}"
    );
    assert!(
        text.contains(
            "  Claude Code session files remain on this machine: 1 of the 1 session listed.\n"
        ),
        "{text}"
    );
    assert!(
        text.contains("`camerata run delete-source --run <id>`")
            && text.contains("`camerata run import --run <id> --project <project id>`"),
        "{text}"
    );
    for dash in ['\u{2014}', '\u{2013}'] {
        assert!(!text.contains(dash), "no dashes in operator text: {text}");
    }
}

async fn call(
    app: &axum::Router,
    method: &str,
    uri: &str,
    body: Option<serde_json::Value>,
) -> (StatusCode, serde_json::Value) {
    let mut req = Request::builder().method(method).uri(uri);
    let body = match body {
        Some(json) => {
            req = req.header("content-type", "application/json");
            Body::from(json.to_string())
        }
        None => Body::empty(),
    };
    let resp = app.clone().oneshot(req.body(body).unwrap()).await.unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null),
    )
}

/// The app's routes: the list, and an import the command line would refuse is refused with the
/// same reason, writing nothing.
#[tokio::test]
async fn the_routes_list_the_runs_and_refuse_an_import_with_the_reason() {
    let fx = fixture();
    let stray = stray_folder(&fx, "widget");
    let run = put_outside(&fx, "run-gggggggggggg", "acme/widget", &stray, "cli", "cli");
    session_file(&fx, "one", S1);
    list_sessions(&run, &[S1]);
    let app = crate::router(fx.state.clone());

    let (status, body) = call(&app, "GET", "/api/inspections/outside", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let runs = body["runs"].as_array().expect("a list");
    assert_eq!(runs.len(), 1, "{body}");
    assert_eq!(runs[0]["id"], "run-gggggggggggg");
    assert_eq!(runs[0]["backend_label"], "Claude Code subscription");
    assert_eq!(runs[0]["session_files"]["state"], "listed");
    assert_eq!(runs[0]["can_delete_source"], true);

    // The project holds acme/app, not the run's acme/widget.
    let (status, body) = call(
        &app,
        "POST",
        "/api/inspections/run-gggggggggggg/import",
        Some(serde_json::json!({ "project_id": fx.project_id })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["ok"], false);
    assert!(
        body["message"]
            .as_str()
            .unwrap_or_default()
            .contains("run-gggggggggggg"),
        "{body}"
    );
    assert!(fx.state.inspections.list(&fx.project_id).is_empty());

    let (status, body) = call(&app, "POST", "/api/inspections/run-nope/import", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["code"], "run_not_found");
}
