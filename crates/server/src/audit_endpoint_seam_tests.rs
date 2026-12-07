//! The synchronous audit route (`POST /api/onboard/audit`, [`onboard_audit`]) sends through the
//! run's model seam, as the app's scan job does (#699): every call has the long network wait, a
//! long drop trips the outage stop and no later stage sends, and the caller's stop ends a call
//! that is waiting out the network. The fake `claude` of [`crate::cockpit_resume_tests`] plays
//! the model and drops the fix stage's connections while its flag file exists; every network
//! wait goes through a test sleeper, so nothing sleeps for real and no call leaves the machine.

use std::sync::{Arc, Mutex};

use super::*;
use crate::cockpit_resume_tests::{app_rig, audit_request};
use crate::network_wait::{NETWORK_WAIT_STEPS, NETWORK_WAIT_TOTAL};

/// A step only the long network wait sleeps (one minute). Its first step, 30 seconds, is also the
/// transport's last quick retry (2, 8 and 30 seconds, `camerata_llm::retry`), so a sleeper keyed
/// on it would fire on a client with no network wait at all.
const NETWORK_WAIT_ONLY_STEP: std::time::Duration = NETWORK_WAIT_STEPS[1];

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
struct NetworkBackAtFirstStep {
    outage_flag: std::path::PathBuf,
    waits: Mutex<Vec<std::time::Duration>>,
}

impl crate::network_wait::Sleeper for NetworkBackAtFirstStep {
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

/// A brief drop costs the synchronous route a wait, never the run: the fix stage's connections
/// drop, the network is back within the wait's second step, and the scan finishes exactly like
/// an uninterrupted one (the same findings and fixes, no failed part).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn the_synchronous_route_waits_out_a_brief_drop_and_finishes_like_an_uninterrupted_run() {
    if !camerata_test_env::python3_on_path_for("the_synchronous_route_waits_out_a_brief_drop") {
        return;
    }
    let rig = app_rig("drop:fix", false);
    let flag_text = std::fs::read_to_string(&rig.outage_flag).unwrap();

    // The uninterrupted run: no outage at all.
    std::fs::remove_file(&rig.outage_flag).unwrap();
    let Json(clean) = onboard_audit(State(rig.state.clone()), Json(audit_request())).await;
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
    let sleeper = Arc::new(NetworkBackAtFirstStep {
        outage_flag: rig.outage_flag.clone(),
        waits: Mutex::new(Vec::new()),
    });
    let _clear = ClearSleeper;
    crate::network_wait::set_process_sleeper(Some(sleeper.clone()));
    let Json(blip) = onboard_audit(State(rig.state.clone()), Json(audit_request())).await;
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

/// A long drop stops the synchronous route: the fix stage's connections drop for good, every
/// call waits the whole network wait (instant here), the outage stop trips, and the group
/// reviewer, a later stage, is never called.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn a_long_drop_stops_the_synchronous_route_and_no_later_stage_runs() {
    if !camerata_test_env::python3_on_path_for("a_long_drop_stops_the_synchronous_route") {
        return;
    }
    let waits = crate::network_wait::InstantWaits::install();
    let rig = app_rig("drop:fix", false);
    let Json(report) = onboard_audit(State(rig.state.clone()), Json(audit_request())).await;
    let log = calls(&rig.log);
    let waited = waits.waits();
    assert!(
        waited.contains(NETWORK_WAIT_STEPS.last().unwrap()),
        "the run waited the whole network wait ({NETWORK_WAIT_TOTAL:?}) first: {waited:?}"
    );
    assert!(
        report.ledger.is_outage_stopped(),
        "the long drop stopped the run: {:?}",
        report.failed_passes
    );
    assert!(
        !report.incomplete_reasons().is_empty(),
        "a stopped run does not read as complete"
    );
    assert!(
        log.iter().any(|c| c == "dropped fix"),
        "the fix stage's connection dropped: {log:?}"
    );
    assert_eq!(
        log.iter().filter(|c| *c == "group_review").count(),
        0,
        "the group reviewer was called after the outage stop: {log:?}"
    );
}

/// A sleeper that, at the network wait's one minute step, says so once and then never returns:
/// the caller stops the request while a call is waiting out the network. Every other wait
/// returns at once.
struct StopAtFirstWait {
    waiting: Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
}

impl crate::network_wait::Sleeper for StopAtFirstWait {
    fn sleep<'a>(
        &'a self,
        d: std::time::Duration,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + 'a>> {
        if d == NETWORK_WAIT_ONLY_STEP {
            if let Some(tx) = self.waiting.lock().unwrap().take() {
                let _ = tx.send(());
                return Box::pin(std::future::pending());
            }
        }
        Box::pin(tokio::task::yield_now())
    }
}

/// The caller's stop reaches the synchronous route (it has no job, so no cockpit Stop: the
/// caller ending the request is its stop): a call that is waiting out the network never sends
/// again, and no other call is sent.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn a_stop_during_the_synchronous_routes_network_wait_sends_nothing_more() {
    if !camerata_test_env::python3_on_path_for("a_stop_during_the_synchronous_routes_wait") {
        return;
    }
    let rig = app_rig("drop:fix", false);
    let (tx, waiting) = tokio::sync::oneshot::channel();
    let _clear = ClearSleeper;
    crate::network_wait::set_process_sleeper(Some(Arc::new(StopAtFirstWait {
        waiting: Mutex::new(Some(tx)),
    })));
    let request = tokio::spawn(onboard_audit(
        State(rig.state.clone()),
        Json(audit_request()),
    ));
    let deadline = std::time::Duration::from_secs(120);
    tokio::select! {
        got = tokio::time::timeout(deadline, waiting) => {
            got.expect("a fix call waited for the network within two minutes")
                .expect("the sleeper said so");
        }
        done = async { while !request.is_finished() {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        } } => {
            let () = done;
            panic!(
                "the request finished with no call waiting for the network: {:?}",
                calls(&rig.log)
            );
        }
    }
    // The caller stops the request. Once it is gone, every `claude` it started is killed (a
    // call on its way when the stop came has logged by then), so the log is final here.
    request.abort();
    assert!(request.await.unwrap_err().is_cancelled());
    let at_stop = calls(&rig.log);
    assert!(
        at_stop.iter().any(|c| c == "dropped fix"),
        "the waiting call was a dropped fix call: {at_stop:?}"
    );
    // Every later wait is instant: a run that went on sending would keep writing to the log.
    for _ in 0..3 {
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        assert_eq!(
            calls(&rig.log),
            at_stop,
            "a model call went out after the stop"
        );
    }
}
