//! The app's scan job fits the stack of a tokio runtime worker (#738).
//!
//! The job runs the whole pipeline (the AI audit, the deterministic stages and the group
//! reviewer) as one chain of futures on whichever worker polls it, and a worker's stack is 2 MiB.
//! In a debug build every future held by value inside another keeps a slot in the poll frame of
//! the future around it. The job body is held by the panic guard, the agent override and the
//! stage efforts, so before it was boxed those frames took about 1.2 MB of the worker before the
//! first stage ran, and a Rust file nested 24 braces deep (the nesting guard allows 64) overflowed
//! the worker while `syn` read it. The command line read the same file 48 deep. The command line
//! pins its path with `saved_report::the_reload_and_render_fit_the_default_thread_stack`, on the
//! same file; this pins the app's.

use std::sync::Arc;

use super::*;
use crate::ai_audit::agent_finder::PieceAgent;
use crate::cockpit_resume_tests::finished;
use crate::cockpit_stop_resume_tests::rig;
use crate::test_support::deep_nesting;

/// The stack of a tokio runtime worker (tokio's default, which the app's runtime keeps) and of a
/// spawned Rust thread. Never raised: the job must fit what production gives it.
const WORKER_STACK: usize = 2 * 1024 * 1024;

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
/// crashed run, not a failed assertion. The thread that waits for the job has the same stack.
#[test]
#[serial_test::serial(process_env)]
fn an_app_inspection_of_a_deeply_nested_file_fits_a_runtime_workers_two_mib_stack() {
    std::thread::Builder::new()
        .name("app-job-stack".to_string())
        .stack_size(WORKER_STACK)
        .spawn(|| {
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .thread_stack_size(WORKER_STACK)
                .enable_all()
                .build()
                .unwrap()
                .block_on(async {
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
        })
        .unwrap()
        .join()
        .expect("the app inspection finishes on 2 MiB runtime workers");
}
