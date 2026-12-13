//! The app's scan job (`start_audit_job`, `POST /api/onboard/audit/start`) sends through the
//! run's model seam (#699): every call has the long network wait, so a brief drop costs a wait and
//! never the run. The fake `claude` of [`crate::cockpit_resume_tests`] plays the model and drops
//! the fix stage's connections while its flag file exists; every network wait goes through a test
//! sleeper, so nothing sleeps for real and no call leaves the machine.
//!
//! Until #829 these tests drove the synchronous audit route, which had no product caller and is
//! gone. The brief drop moved here onto the job; the long drop and the stop during a network wait
//! are proven on the job by `cockpit_resume_tests` (`an_app_scan_stopped_by_an_outage_starts_no_
//! group_review_and_a_resume_runs_it`, `the_cockpit_stop_during_a_network_wait_sends_nothing_
//! more`).

use std::sync::{Arc, Mutex};

use super::*;
use crate::cockpit_resume_tests::{app_rig, audit_request, finished, NETWORK_WAIT_ONLY_STEP};

/// The model calls the fake answered, one line each (its stage), and `dropped <stage>` for each
/// connection it dropped.
fn calls(log: &std::path::Path) -> Vec<String> {
    std::fs::read_to_string(log)
        .unwrap_or_default()
        .lines()
        .map(str::to_string)
        .collect()
}

/// What two runs of the same scan must agree on: each finding's place, rule, severity and fix.
fn rows(report: &crate::onboard::ScanReport) -> Vec<(String, usize, String, String, String)> {
    let mut rows: Vec<_> = report
        .findings
        .iter()
        .map(|f| {
            (
                f.path.clone(),
                f.line,
                f.rule_id.clone(),
                f.severity.clone(),
                f.fix_specific.clone().unwrap_or_default(),
            )
        })
        .collect();
    rows.sort();
    rows
}

/// A sleeper for the long network wait that ends the outage (removes the fake's flag file) at the
/// wait's one minute step, as a network that comes back within two minutes would. Every wait
/// returns at once and is recorded.
struct NetworkBackAtOneMinuteStep {
    outage_flag: std::path::PathBuf,
    waits: Mutex<Vec<std::time::Duration>>,
}

impl crate::network_wait::Sleeper for NetworkBackAtOneMinuteStep {
    fn sleep<'a>(
        &'a self,
        d: std::time::Duration,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + 'a>> {
        self.waits.lock().unwrap().push(d);
        if d == NETWORK_WAIT_ONLY_STEP {
            let _ = std::fs::remove_file(&self.outage_flag);
        }
        Box::pin(tokio::task::yield_now())
    }
}

/// Unsets the process sleeper however the test ends.
struct ClearSleeper;

impl Drop for ClearSleeper {
    fn drop(&mut self) {
        crate::network_wait::set_process_sleeper(None);
    }
}

/// Run the app's scan job for the rig's project to its end and return its report.
async fn job_report(state: &AppState) -> crate::onboard::ScanReport {
    let id = start_audit_job(state, audit_request(), AuditJobOptions::default()).await;
    let job = finished(state, &id).await;
    assert_eq!(job.status, "done", "{:?}", job.message);
    job.report.expect("a finished job carries its report")
}

/// A brief drop costs the app's scan job a wait, never the run: the fix stage's connections
/// drop, the network is back within the wait's second step, and the scan finishes exactly like
/// an uninterrupted one (the same findings and fixes, no failed part).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn the_app_job_waits_out_a_brief_drop_and_finishes_like_an_uninterrupted_run() {
    if !camerata_test_env::python3_on_path_for("the_app_job_waits_out_a_brief_drop") {
        return;
    }
    let rig = app_rig("drop:fix", false);
    let flag_text = std::fs::read_to_string(&rig.outage_flag).unwrap();

    // The uninterrupted run: no outage at all.
    std::fs::remove_file(&rig.outage_flag).unwrap();
    let clean = job_report(&rig.state).await;
    assert!(
        clean.incomplete_reasons().is_empty() && clean.ai_error.is_none(),
        "the uninterrupted run is complete: {:?} {:?}",
        clean.incomplete_reasons(),
        clean.ai_error
    );
    assert!(
        clean
            .findings
            .iter()
            .any(|f| f.fix_specific.as_deref().is_some_and(|x| !x.is_empty())),
        "the fix stage ran in the uninterrupted run: {:?}",
        calls(&rig.log)
    );
    let clean_calls = calls(&rig.log);

    // The same scan with the fix stage's connections dropping until the wait's one minute step.
    std::fs::write(&rig.outage_flag, &flag_text).unwrap();
    std::fs::write(&rig.log, "").unwrap();
    let sleeper = Arc::new(NetworkBackAtOneMinuteStep {
        outage_flag: rig.outage_flag.clone(),
        waits: Mutex::new(Vec::new()),
    });
    let _clear = ClearSleeper;
    crate::network_wait::set_process_sleeper(Some(sleeper.clone()));
    let blip = job_report(&rig.state).await;
    let blip_calls = calls(&rig.log);

    assert!(
        blip_calls.iter().any(|c| c == "dropped fix"),
        "a fix call's connection dropped: {blip_calls:?}"
    );
    let waits = sleeper.waits.lock().unwrap().clone();
    assert!(
        waits.contains(&NETWORK_WAIT_ONLY_STEP),
        "the dropped call waited for the network: {waits:?}"
    );
    assert!(
        !blip.ledger.is_outage_stopped(),
        "a brief drop does not stop the run: {:?}",
        blip.failed_passes
    );
    assert!(
        blip.incomplete_reasons().is_empty() && blip.ai_error.is_none(),
        "the run is complete: {:?} {:?}",
        blip.incomplete_reasons(),
        blip.ai_error
    );
    assert_eq!(rows(&blip), rows(&clean), "the same findings and fixes");
    // Every call the uninterrupted run made, the interrupted one made too, and no other.
    let answered: Vec<&String> = blip_calls
        .iter()
        .filter(|c| !c.starts_with("dropped "))
        .collect();
    let mut answered: Vec<String> = answered.into_iter().cloned().collect();
    let mut expected = clean_calls.clone();
    answered.sort();
    expected.sort();
    assert_eq!(answered, expected, "the same model calls were answered");
}
