//! #1159: a deterministic only inspection of a project with no key ends complete.
//!
//! The operator picked **Deterministic checks only**, so no AI review was asked for. Before the
//! fix the audit recorded the project's missing key as a blocked review anyway, planned a failed
//! "AI review (all passes)" part and ended incomplete, and Export product was refused on a run
//! that did what it was told. These tests start the app's own job, as the Inspection screen's
//! Start does, on the API backend with no key saved.

use super::*;
use crate::cockpit_resume_tests::finished;
use crate::cockpit_stop_resume_tests::{on_runtime_workers, rig, Rig};
use crate::report_export::coverage_gaps::AI_REVIEW_ALL_PASSES;

/// The sentence the API backend gives when no key is saved.
const NO_KEY: &str = "This project is set to the Anthropic API backend, but no API key is \
                      configured. Add an Anthropic API key (or switch the backend to Cli) to run.";

/// The rig's project on the API backend with no key saved (the rig's store is empty).
fn api_project_with_no_key(rig: &Rig) {
    rig.state
        .projects
        .set_backend(&rig.project_id, crate::project::ProjectBackend::Api)
        .unwrap();
}

/// An app inspection with the AI review `ai` and the deterministic checks on, as the screen's
/// Checks to run choice sends it. A spend limit is set, as a client engagement requires.
fn request(ai: bool) -> AuditReq {
    serde_json::from_value(serde_json::json!({
        "repos": ["acme/three"],
        "rules": [{
            "id": "unchecked-input",
            "directive": "Every input must be checked before it is used.",
        }],
        "mode": "parallel",
        "incremental": false,
        "run_ai_review": ai,
        "run_deterministic": true,
        "max_cost_usd": 1.0,
    }))
    .unwrap()
}

/// Run `request(ai)` as the app does and return the project's last report.
async fn run(rig: &Rig, ai: bool) -> crate::onboard::ScanReport {
    let job_id = start_audit_job(&rig.state, request(ai), AuditJobOptions::default()).await;
    let job = finished(&rig.state, &job_id).await;
    assert_eq!(job.status, "done", "{:?}", job.message);
    rig.state
        .get_last_scan(&rig.project_id)
        .expect("the inspection is the project's last scan")
}

/// The run the operator asked for ends complete: no block, no failed part, nothing for the export
/// gate to refuse, and no model was asked anything.
#[test]
#[serial_test::serial(process_env)]
fn a_deterministic_only_app_inspection_with_no_key_ends_complete_and_calls_no_model() {
    on_runtime_workers(async {
        let rig = rig();
        api_project_with_no_key(&rig);
        let report = run(&rig, false).await;
        assert!(report.files_scanned > 0, "the deterministic checks ran");
        assert!(
            report.ai_blocked_reason.is_none(),
            "{:?}",
            report.ai_blocked_reason
        );
        assert!(
            report
                .failed_passes
                .iter()
                .all(|f| f.pass != AI_REVIEW_ALL_PASSES),
            "no AI review part was asked for: {:?}",
            report.failed_passes
        );
        assert!(
            report.incomplete_reasons().is_empty(),
            "a complete run: {:?}",
            report.incomplete_reasons()
        );
        assert!(
            rig.agent.seen().is_empty(),
            "no model was asked: {:?}",
            rig.agent.seen()
        );
    });
}

/// Twin: the same project with the AI review asked for still fails closed, with the block's own
/// reason, and the run is not complete.
#[test]
#[serial_test::serial(process_env)]
fn an_app_inspection_that_asks_for_the_ai_review_with_no_key_still_fails_closed() {
    on_runtime_workers(async {
        let rig = rig();
        api_project_with_no_key(&rig);
        let report = run(&rig, true).await;
        assert_eq!(report.ai_blocked_reason.as_deref(), Some(NO_KEY));
        assert!(
            report
                .failed_passes
                .iter()
                .any(|f| f.pass == AI_REVIEW_ALL_PASSES && f.reason == NO_KEY),
            "{:?}",
            report.failed_passes
        );
        assert!(!report.incomplete_reasons().is_empty());
        assert!(rig.agent.seen().is_empty(), "the block stopped every call");
    });
}
