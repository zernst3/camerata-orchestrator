//! #889: "Delete source" reaches every Claude Code session a run created, because each session id
//! is written to a list on disk BEFORE its call is made, and deletion reads the list as well as
//! the saved inspection.
//!
//! A saved inspection records a run's sessions only when the run finishes and is saved. A run that
//! fails after stage 1, is killed mid-stage, is resumed after a crash or never has a project
//! would leave session files (the prompts hold client source) that nothing could find. Each test
//! here runs one of those over a stand-in `claude` that persists every call's session the way
//! Claude Code does, deletes the source, and asserts no session file of the run is left. The
//! stand-in, the fixture and the helpers are those of `stage2_sessions_tests`.

use std::path::Path;

use super::delete::{delete_source, DeleteOutcome, DeleteRequest};
use super::records::PurgedKind;
use super::stage2_sessions_tests::{rig, scan_request, session_files, Rig};
use super::test_support::REPO;
use crate::{start_audit_job, AuditJobOptions};

/// Delete the fixture's source through `state` and return the session files still on disk.
async fn delete_and_list_what_is_left(rig: &Rig, state: &crate::AppState) -> Vec<String> {
    let outcome = delete_source(
        state,
        &rig.fx.project_id,
        REPO,
        &DeleteRequest {
            confirm: REPO.to_string(),
            include_uncommitted: false,
        },
    )
    .await
    .unwrap_or_else(|r| panic!("the deletion ran: {r:?}"));
    let DeleteOutcome::Done { record, .. } = outcome else {
        panic!("the source was not deleted before");
    };
    assert!(
        record
            .items
            .iter()
            .filter(|i| i.kind == PurgedKind::ModelSessionFile)
            .all(|i| i.outcome.is_clear()),
        "every listed session file was removed: {:?}",
        record.items
    );
    session_files(&rig.projects_dir)
        .into_iter()
        .map(|(id, (path, _))| format!("{id} at {}", path.display()))
        .collect()
}

/// The folder of the only saved run in the state folder the test set.
fn the_saved_run() -> std::path::PathBuf {
    let runs = crate::run_store::list_runs();
    assert_eq!(runs.len(), 1, "one saved run: {runs:?}");
    crate::run_store::runs_dir().join(&runs[0].run_id)
}

/// Stop every stand-in `claude` still hanging in a calibration call.
fn stop_hanging_claude(hang_flag: &Path) {
    let pid_file = format!("{}.pid", hang_flag.display());
    if let Ok(pid) = std::fs::read_to_string(pid_file) {
        let _ = std::process::Command::new("kill").arg(pid.trim()).status();
    }
}

/// A job that fails after stage 1's model calls (the preview or dependency audit tool cannot be
/// provisioned) saves no inspection. Its sessions are on the run's list, so deleting the source
/// removes them.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn a_job_that_fails_after_stage_one_leaves_no_session_file_after_delete() {
    if !camerata_test_env::python3_on_path_for(
        "a_job_that_fails_after_stage_one_leaves_no_session_file_after_delete",
    ) {
        return;
    }
    let rig = rig();
    let _fail = camerata_test_env::EnvGuard::set("CAMERATA_TEST_FAIL_JOB_AFTER_STAGE_ONE", "1");
    let job = start_audit_job(
        &rig.fx.state,
        scan_request(),
        AuditJobOptions {
            project_id: Some(rig.fx.project_id.clone()),
            ..AuditJobOptions::default()
        },
    )
    .await;
    let job = crate::cockpit_resume_tests::finished(&rig.fx.state, &job).await;
    assert_eq!(job.status, "failed", "{:?}", job.message);
    assert!(
        rig.fx
            .state
            .inspections
            .latest(&rig.fx.project_id)
            .is_none(),
        "the failed job saved no inspection"
    );
    assert!(
        !session_files(&rig.projects_dir).is_empty(),
        "stage 1 made model calls, so session files exist"
    );

    let left = delete_and_list_what_is_left(&rig, &rig.fx.state).await;
    assert!(left.is_empty(), "session files left after delete: {left:?}");
}

/// Start the job on a runtime of its own with its calibration call hanging, and end the runtime
/// once the call is in flight (an app crash). Returns the saved run's folder, left interrupted.
async fn kill_the_job_mid_calibration(rig: &Rig, hang_flag: &Path) -> std::path::PathBuf {
    std::fs::write(hang_flag, "hang").unwrap();
    let job_runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    {
        let state = rig.fx.state.clone();
        let project_id = rig.fx.project_id.clone();
        job_runtime
            .spawn(async move {
                start_audit_job(
                    &state,
                    scan_request(),
                    AuditJobOptions {
                        project_id: Some(project_id),
                        ..AuditJobOptions::default()
                    },
                )
                .await
            })
            .await
            .unwrap();
    }
    // The calibration call writes its pid when it starts to hang: the run is mid-stage.
    let pid_file = std::path::PathBuf::from(format!("{}.pid", hang_flag.display()));
    let started = std::time::Instant::now();
    while !pid_file.exists() {
        assert!(
            started.elapsed() < std::time::Duration::from_secs(300),
            "the job never reached calibration"
        );
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    }
    job_runtime.shutdown_background();
    let run = the_saved_run();
    let started = std::time::Instant::now();
    while crate::run_store::liveness_of(&run) == crate::run_store::Liveness::Live {
        assert!(
            started.elapsed() < std::time::Duration::from_secs(60),
            "the killed job still holds its run's lock"
        );
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    }
    stop_hanging_claude(hang_flag);
    run
}

/// A run killed mid-stage never reaches the end where the sessions are saved on an inspection.
/// The list on disk holds them, so deleting the source removes them.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn a_run_killed_mid_stage_leaves_no_session_file_after_delete() {
    if !camerata_test_env::python3_on_path_for(
        "a_run_killed_mid_stage_leaves_no_session_file_after_delete",
    ) {
        return;
    }
    let rig = rig();
    let hang_flag = rig.fx.root.join("calibration-hangs");
    let _hang = camerata_test_env::EnvGuard::set("FAKE_CALIBRATION_HANG", &hang_flag);
    kill_the_job_mid_calibration(&rig, &hang_flag).await;
    assert!(
        rig.fx
            .state
            .inspections
            .latest(&rig.fx.project_id)
            .is_none(),
        "the killed run saved no inspection"
    );
    assert!(
        !session_files(&rig.projects_dir).is_empty(),
        "stage 1 made model calls before the kill"
    );

    // The app is started again over the same data folder: the killed job's state is gone.
    let restarted = rig.fx.restarted();
    let left = delete_and_list_what_is_left(&rig, &restarted).await;
    assert!(left.is_empty(), "session files left after delete: {left:?}");
}

/// A resume after a crash keeps the earlier attempt's ids: its new sink appends to the run's
/// list, so the saved inspection's sessions (the resume's own) are not all there is to delete.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn a_resume_after_a_crash_keeps_the_earlier_attempts_ids_and_delete_removes_every_file() {
    if !camerata_test_env::python3_on_path_for(
        "a_resume_after_a_crash_keeps_the_earlier_attempts_ids_and_delete_removes_every_file",
    ) {
        return;
    }
    let rig = rig();
    let hang_flag = rig.fx.root.join("calibration-hangs");
    let _hang = camerata_test_env::EnvGuard::set("FAKE_CALIBRATION_HANG", &hang_flag);
    let run = kill_the_job_mid_calibration(&rig, &hang_flag).await;
    let earlier: Vec<String> =
        crate::session_lists::read_list(&crate::session_lists::run_list_path(&run))
            .unwrap()
            .into_iter()
            .map(|s| s.session_id)
            .collect();
    assert!(
        !earlier.is_empty(),
        "the killed attempt listed its sessions"
    );

    // The provider answers again; "Run what remains" resumes the same run.
    std::fs::remove_file(&hang_flag).unwrap();
    let run_id = run.file_name().unwrap().to_string_lossy().into_owned();
    let restarted = rig.fx.restarted();
    let resume = axum::response::IntoResponse::into_response(
        crate::run_resume_start(
            axum::extract::State(restarted.clone()),
            axum::extract::Path(run_id),
            axum::extract::Query(crate::ResumeQuery::default()),
        )
        .await,
    );
    assert_eq!(resume.status(), axum::http::StatusCode::OK);
    let body = http_body_util::BodyExt::collect(resume.into_body())
        .await
        .unwrap()
        .to_bytes();
    let job_id = serde_json::from_slice::<serde_json::Value>(&body).unwrap()["job_id"]
        .as_str()
        .unwrap()
        .to_string();
    let job = crate::cockpit_resume_tests::finished(&restarted, &job_id).await;
    assert_eq!(job.status, "done", "{:?}", job.message);

    let after: Vec<String> =
        crate::session_lists::read_list(&crate::session_lists::run_list_path(&run))
            .unwrap()
            .into_iter()
            .map(|s| s.session_id)
            .collect();
    assert!(
        earlier.iter().all(|id| after.contains(id)),
        "the resume kept the earlier attempt's ids: before {earlier:?}, after {after:?}"
    );
    assert!(after.len() > earlier.len(), "the resume added its own");

    let left = delete_and_list_what_is_left(&rig, &restarted).await;
    assert!(left.is_empty(), "session files left after delete: {left:?}");
}

/// A command line run (no project: its folder is the only record) lists its sessions in its run
/// folder. Deleting the source of the checkout it inspected removes them even though no
/// inspection was ever saved or imported.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn a_command_line_run_with_no_project_lists_its_sessions_and_delete_removes_them() {
    if !camerata_test_env::python3_on_path_for(
        "a_command_line_run_with_no_project_lists_its_sessions_and_delete_removes_them",
    ) {
        return;
    }
    let rig = rig();
    // The run folder as `camerata inspect` makes it: a saved run of origin Cli covering the
    // checkout, its sink the one the command line builds from the run's store.
    let store = crate::run_store::RunStore::create(crate::run_store::NewRun {
        project_key: "cli-no-project".to_string(),
        repos: vec![(REPO.to_string(), rig.fx.checkout.clone())],
        models: crate::run_store::ModelsRecord::from_picks(
            None,
            None,
            &crate::cost_cap::RunControls::default(),
            "cli",
            "parallel",
        ),
        ai_scan_key: crate::scan_cache::AiScanKey::new(
            &crate::ai_audit::resolve_audit_model(None),
            None,
            &[],
        ),
        args: serde_json::json!({ "client_engagement": true }),
        estimate_usd: None,
        include_alternatives: false,
        origin: crate::run_store::RunOrigin::Cli,
        restarted_from: None,
        project_id: None,
        pin: crate::run_store::engine_pin::EnginePin::for_run(
            None,
            &crate::cost_cap::RunControls::default(),
        ),
        rules: None,
    })
    .expect("the run folder");
    let sink = crate::session_lists::sink_for_run(Some(&store));
    let llm = crate::onboard::build_llm(
        rig.fx.state.credential_store.as_ref(),
        crate::llm::Backend::Cli,
        None,
    )
    .with_session_sink(sink.clone());
    // Two calls with a prompt that carries the client's file, the way stage 1 does. Each is
    // answered by the stand-in, which persists its session.
    for _ in 0..2 {
        crate::llm::LlmPort::complete(
            &llm,
            crate::llm::LlmRequest::new("<<<UNTRUSTED t \"src/leak.ts\">>>\nexport const x = 1;\n")
                .with_model("claude-sonnet-5-5"),
        )
        .await
        .expect("the stand-in answers");
    }
    assert!(
        !session_files(&rig.projects_dir).is_empty(),
        "the calls persisted session files"
    );
    assert!(
        rig.fx
            .state
            .inspections
            .latest(&rig.fx.project_id)
            .is_none(),
        "no inspection was saved or imported"
    );
    drop(store);

    let left = delete_and_list_what_is_left(&rig, &rig.fx.state).await;
    assert!(left.is_empty(), "session files left after delete: {left:?}");
}

/// When the list cannot be written no model call is made: the stand-in never runs, no session
/// file exists, and the run says why in plain words.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn a_list_that_cannot_be_written_means_no_model_call_is_made() {
    if !camerata_test_env::python3_on_path_for(
        "a_list_that_cannot_be_written_means_no_model_call_is_made",
    ) {
        return;
    }
    let rig = rig();
    let log = rig.fx.root.join("calls.log");
    let _log = camerata_test_env::EnvGuard::set("FAKE_LOG", &log);
    // The state folder's list folder is a plain file, so no list can ever be written there.
    let state_dir = crate::scan_cache::state_dir::dir();
    std::fs::create_dir_all(&state_dir).unwrap();
    std::fs::write(
        state_dir.join(crate::session_lists::LOOSE_DIR),
        "not a folder",
    )
    .unwrap();

    let axum::Json(report) = crate::onboard_audit(
        axum::extract::State(rig.fx.state.clone()),
        axum::Json(scan_request()),
    )
    .await;

    assert!(
        !log.exists(),
        "the stand-in claude was never called: {:?}",
        std::fs::read_to_string(&log)
    );
    assert!(
        session_files(&rig.projects_dir).is_empty(),
        "no session file was made"
    );
    let why = format!("{:?} {:?}", report.ai_error, report.failed_passes);
    assert!(
        why.contains("could not be written") && why.contains("Nothing was sent to the model"),
        "the run says why in plain words: {why}"
    );
}
