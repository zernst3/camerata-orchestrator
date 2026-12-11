//! The app's scan job (#738) and its synchronous inspection route (#991) fit the stack of a tokio
//! runtime worker.
//!
//! The job runs the whole pipeline (the AI audit, the deterministic stages and the group
//! reviewer) as one chain of futures on whichever worker polls it, and a worker's stack is 2 MiB.
//! In a debug build every future held by value inside another keeps a slot in the poll frame of
//! the future around it. The job body is held by the panic guard, the agent override and the
//! stage efforts, so before it was boxed those frames took about 1.2 MB of the worker before the
//! first stage ran, and a Rust file nested 24 braces deep (the nesting guard allows 64) overflowed
//! the worker while `syn` read it. The command line read the same file 48 deep. The command line
//! pins its path with `saved_report::the_reload_and_render_fit_the_default_thread_stack`, on the
//! same file; this pins the app's. The synchronous route (`onboard_audit`) runs the same stages on
//! a worker; until its body and stages were boxed it overflowed at 48 braces, so its test reads a
//! file at the nesting guard's own limit. "Run what remains" starts the same job body; its tests
//! (`cockpit_stop_resume_tests`, `restart_spend_tests`) run on 2 MiB workers too.

use std::sync::Arc;

use super::*;
use crate::ai_audit::agent_finder::PieceAgent;
use crate::cockpit_resume_tests::finished;
use crate::cockpit_stop_resume_tests::{on_runtime_workers, rig};
use crate::test_support::deep_nesting;

/// An app inspection with both halves on: the agent finder's AI review and the deterministic
/// stages.
fn request() -> AuditReq {
    serde_json::from_value(serde_json::json!({
        "repos": ["acme/three"],
        "rules": [{
            "id": "unchecked-input",
            "directive": "Every input must be checked before it is used.",
        }],
        "mode": "parallel",
        "incremental": false,
        "run_ai_review": true,
        "run_deterministic": true,
    }))
    .unwrap()
}

/// A whole app inspection of a repository holding the deep Rust file runs to done on runtime
/// workers with the 2 MiB stack production gives them, as the command line's run of the same
/// file does on a 2 MiB thread. An overflow aborts the test binary, so a regression shows as a
/// crashed run, not a failed assertion.
#[test]
#[serial_test::serial(process_env)]
fn an_app_inspection_of_a_deeply_nested_file_fits_a_runtime_workers_two_mib_stack() {
    on_runtime_workers(async {
        if !camerata_test_env::python3_on_path_for(
            "an_app_inspection_of_a_deeply_nested_file_fits_a_runtime_workers_two_mib",
        ) {
            return;
        }
        let rig = rig();
        let repo = std::path::PathBuf::from(
            rig.state
                .settings
                .repo_path("acme/three")
                .expect("the rig sets the folder"),
        );
        deep_nesting::add_deep_rust_file(&repo);
        let job_id = crate::ai_audit::agent_finder::run::with_agent_override(
            Arc::new(rig.agent.clone()) as Arc<dyn PieceAgent>,
            start_audit_job(&rig.state, request(), AuditJobOptions::default()),
        )
        .await;
        let job = finished(&rig.state, &job_id).await;
        assert_eq!(job.status, "done", "{:?}", job.message);
        assert!(
            !rig.agent.seen().is_empty(),
            "the AI review ran its pieces on the worker"
        );
        let report = rig
            .state
            .get_last_scan(&rig.project_id)
            .expect("the inspection is the project's last scan");
        assert_eq!(
            report.files_scanned, 4,
            "the rig's three files and the deep file were scanned"
        );
    });
}

/// #991: the synchronous inspection route (`POST /api/onboard/audit`, [`onboard_audit`]) runs the
/// same stages as the job, on whichever runtime worker polls the request, so it is held to the
/// same 2 MiB stack. Its file is as deep as the nesting guard lets `syn` read
/// ([`camerata_checks::extract::nesting::MAX_RUST_NESTING`], 64 braces): the shared 32-brace file
/// fitted even before the route's stages were boxed, while this one overflowed the worker at 48.
/// The request is spawned as the server spawns a connection's task, so a worker polls it, never
/// the waiting thread.
#[test]
#[serial_test::serial(process_env)]
fn the_onboard_audit_route_on_a_deeply_nested_file_fits_a_runtime_workers_two_mib_stack() {
    on_runtime_workers(async {
        if !camerata_test_env::python3_on_path_for(
            "the_onboard_audit_route_on_a_deeply_nested_file_fits_a_runtime_workers_two_mib",
        ) {
            return;
        }
        let rig = rig();
        let repo = std::path::PathBuf::from(
            rig.state
                .settings
                .repo_path("acme/three")
                .expect("the rig sets the folder"),
        );
        deep_nesting::add_deep_rust_file_at(
            &repo,
            camerata_checks::extract::nesting::MAX_RUST_NESTING,
        );
        let request = crate::ai_audit::agent_finder::run::with_agent_override(
            Arc::new(rig.agent.clone()) as Arc<dyn PieceAgent>,
            onboard_audit(State(rig.state.clone()), Json(request())),
        );
        let Json(report) = tokio::spawn(request)
            .await
            .expect("the request's task ends without a panic");
        assert!(
            report.ai_error.is_none() && !report.gated,
            "{:?} {:?}",
            report.ai_error,
            report.message
        );
        assert!(
            !rig.agent.seen().is_empty(),
            "the AI review ran its pieces on the worker"
        );
        assert_eq!(
            report.files_scanned, 4,
            "the rig's three files and the deep file were scanned"
        );
        assert_eq!(
            rig.state
                .get_last_scan(&rig.project_id)
                .map(|r| r.files_scanned),
            Some(4),
            "the route stored the inspection as the project's last scan"
        );
    });
}

/// #990: a scanned repository's `Cargo.toml` nested far past what the `toml` parser can take on a
/// 2 MiB stack is refused by name before any parser reads it, and the app inspection finishes on
/// 2 MiB runtime workers with the file listed under Coverage as not read, with the reason. Before
/// the depth check the stack detection's parse of the manifest overflowed the worker.
#[test]
#[serial_test::serial(process_env)]
fn a_manifest_nested_past_the_toml_depth_limit_is_listed_not_read_on_two_mib_workers() {
    on_runtime_workers(async {
        if !camerata_test_env::python3_on_path_for(
            "a_manifest_nested_past_the_toml_depth_limit_is_listed_not_read_on_two_mib",
        ) {
            return;
        }
        let rig = rig();
        let repo = std::path::PathBuf::from(
            rig.state
                .settings
                .repo_path("acme/three")
                .expect("the rig sets the folder"),
        );
        deep_nesting::commit_file(&repo, "Cargo.toml", &deep_nesting::deep_cargo_manifest());
        let job_id = crate::ai_audit::agent_finder::run::with_agent_override(
            Arc::new(rig.agent.clone()) as Arc<dyn PieceAgent>,
            start_audit_job(&rig.state, request(), AuditJobOptions::default()),
        )
        .await;
        let job = finished(&rig.state, &job_id).await;
        assert_eq!(job.status, "done", "{:?}", job.message);
        let report = rig
            .state
            .get_last_scan(&rig.project_id)
            .expect("the inspection is the project's last scan");
        let gaps = crate::report_export::coverage_gaps::coverage_gaps(&report);
        let listed: Vec<(&str, &str)> = gaps
            .skipped_files
            .iter()
            .map(|s| (s.path.as_str(), s.reason.as_str()))
            .collect();
        assert!(
            listed.contains(&(
                "Cargo.toml",
                "nested more than 32 levels deep, too deep to read safely"
            )),
            "the manifest is listed as not read, with the reason: {listed:?}"
        );
        assert_eq!(
            report.files_scanned, 3,
            "the rig's three files were scanned; the manifest was not read"
        );
    });
}

/// The not-read list of `report`, as Coverage states it: `(path, reason)`.
fn not_read(report: &crate::onboard::ScanReport) -> Vec<(String, String)> {
    crate::report_export::coverage_gaps::coverage_gaps(report)
        .skipped_files
        .into_iter()
        .map(|s| (s.path, s.reason))
        .collect()
}

/// The TOML dependency files the inspection does not read itself but later stages parse from disk
/// (the runtime audit's `Pipfile`, `poetry.lock` and `uv.lock`, the dependency scope's
/// `Cargo.lock`) are named when they are nested past the depth limit, never refused silently, and
/// a too-deep `Pipfile` is not listed as a file whose declared versions are checked (#990).
#[test]
#[serial_test::serial(process_env)]
fn dependency_files_nested_past_the_toml_depth_limit_are_listed_not_read_on_two_mib_workers() {
    on_runtime_workers(async {
        if !camerata_test_env::python3_on_path_for(
            "dependency_files_nested_past_the_toml_depth_limit_are_listed_not_read",
        ) {
            return;
        }
        let rig = rig();
        let repo = std::path::PathBuf::from(
            rig.state
                .settings
                .repo_path("acme/three")
                .expect("the rig sets the folder"),
        );
        let deep = deep_nesting::toml_inline_arrays(40);
        let files = [
            ("Pipfile", format!("{deep}\n[packages]\ndjango = \"*\"\n")),
            (
                "poetry.lock",
                format!("{deep}\n[[package]]\nname = \"django\"\nversion = \"4.2.7\"\n"),
            ),
            (
                "uv.lock",
                format!("{deep}\n[[package]]\nname = \"django\"\nversion = \"4.2.7\"\n"),
            ),
            (
                "Cargo.lock",
                format!("{deep}\n[[package]]\nname = \"acme-three\"\nversion = \"0.1.0\"\n"),
            ),
        ];
        for (rel, text) in &files {
            deep_nesting::commit_file(&repo, rel, text);
        }
        let job_id = crate::ai_audit::agent_finder::run::with_agent_override(
            Arc::new(rig.agent.clone()) as Arc<dyn PieceAgent>,
            start_audit_job(&rig.state, request(), AuditJobOptions::default()),
        )
        .await;
        let job = finished(&rig.state, &job_id).await;
        assert_eq!(job.status, "done", "{:?}", job.message);
        let report = rig
            .state
            .get_last_scan(&rig.project_id)
            .expect("the inspection is the project's last scan");
        let listed = not_read(&report);
        let too_deep = "nested more than 32 levels deep, too deep to read safely";
        for (rel, _) in &files {
            let reasons: Vec<&str> = listed
                .iter()
                .filter(|(path, _)| path == rel)
                .map(|(_, reason)| reason.as_str())
                .collect();
            assert_eq!(
                reasons,
                [too_deep],
                "{rel} is listed once, as too deep to read: {listed:?}"
            );
        }
        assert_eq!(report.files_scanned, 3, "none of them was read");
    });
}

/// A `Cargo.toml` and a `pyproject.toml` each nested exactly to the depth limit, in the costliest
/// shape (inline tables), are read by a whole app inspection on 2 MiB runtime workers: the limit
/// fits the scan path's stack, not only a fresh thread's (#990). Stack detection and the dead code
/// checks parse both; the runtime audit, which this rig turns off, is proved on 2 MiB workers by
/// `runtime_audit::tests::the_runtime_audit_reads_manifests_at_the_toml_depth_limit_on_two_mib_workers`.
#[test]
#[serial_test::serial(process_env)]
fn manifests_at_the_toml_depth_limit_are_read_on_two_mib_workers() {
    on_runtime_workers(async {
        if !camerata_test_env::python3_on_path_for(
            "manifests_at_the_toml_depth_limit_are_read_on_two_mib_workers",
        ) {
            return;
        }
        let limit = camerata_ai_detect::toml_guard::MAX_TOML_NESTING;
        let rig = rig();
        let repo = std::path::PathBuf::from(
            rig.state
                .settings
                .repo_path("acme/three")
                .expect("the rig sets the folder"),
        );
        deep_nesting::commit_file(
            &repo,
            "Cargo.toml",
            &deep_nesting::cargo_manifest_with_inline_tables(limit),
        );
        deep_nesting::commit_file(
            &repo,
            "pyproject.toml",
            &deep_nesting::pyproject_with_inline_tables(limit),
        );
        let job_id = crate::ai_audit::agent_finder::run::with_agent_override(
            Arc::new(rig.agent.clone()) as Arc<dyn PieceAgent>,
            start_audit_job(&rig.state, request(), AuditJobOptions::default()),
        )
        .await;
        let job = finished(&rig.state, &job_id).await;
        assert_eq!(job.status, "done", "{:?}", job.message);
        let report = rig
            .state
            .get_last_scan(&rig.project_id)
            .expect("the inspection is the project's last scan");
        assert_eq!(
            report.files_scanned, 5,
            "the rig's three files and both manifests were read"
        );
        let listed = not_read(&report);
        assert!(
            !listed
                .iter()
                .any(|(path, _)| path == "Cargo.toml" || path == "pyproject.toml"),
            "neither manifest is listed as not read: {listed:?}"
        );
    });
}
