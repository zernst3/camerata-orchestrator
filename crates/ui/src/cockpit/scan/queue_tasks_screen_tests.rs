//! #936: which Tasks the results screen's Queue reads, on the real screen over a stub server.
//!
//! The scan answer names the inspection its report was recorded as (`inspection_id`). One saved
//! run can be recorded more than once ("Run what remains", the command line, another window), so
//! the Queue reads its Tasks by that inspection, never by the run, and reads them again whenever
//! the report on screen is replaced.

use serde_json::{json, Value};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::convention_click_tests::{screen, set_inspection, stub_server, Mounted};
use super::*;

const TASKS: &str = "/api/projects/p1/review/tasks";

/// A finished inspection of the saved run `run-1`, recorded as `inspection`, with `rows` open
/// defects in the Queue.
fn inspection_json(inspection: &str, rows: usize) -> Value {
    let findings: Vec<Value> = (1..=rows)
        .map(|n| {
            json!({
                "repo": "me/api", "path": format!("src/f{n}.rs"), "line": n,
                "rule_id": "SEC-1", "severity": "high", "snippet": format!("call_{n}()"),
                "detail": "d", "status": "active", "kind": "defect"
            })
        })
        .collect();
    json!({
        "repos": ["me/api"], "files_scanned": 1, "proposed_rules": [], "gated": false,
        "run_id": "run-1", "inspection_id": inspection,
        "provenance": { "audited_refs": [{ "repo": "me/api", "sha": "abc" }] },
        "findings": findings,
    })
}

/// The stub server, answering the Tasks with none (the requests are what these tests read).
async fn server() -> MockServer {
    let server = stub_server().await;
    Mock::given(method("GET"))
        .and(path(TASKS))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(camerata_api_types::review_view::ReviewTasksView::default()),
        )
        .mount(&server)
        .await;
    server
}

/// The query of every read of the Tasks so far, in order.
async fn tasks_reads(server: &MockServer) -> Vec<String> {
    server
        .received_requests()
        .await
        .unwrap_or_default()
        .iter()
        .filter(|r| r.url.path() == TASKS)
        .map(|r| r.url.query().unwrap_or_default().to_string())
        .collect()
}

/// Pump until the Tasks were read more than `before` times, or fail with what was read.
async fn until_read(
    m: &mut Mounted,
    server: &MockServer,
    before: usize,
    what: &str,
) -> Vec<String> {
    for _ in 0..60 {
        m.pump(50).await;
        let reads = tasks_reads(server).await;
        if reads.len() > before {
            return reads;
        }
    }
    panic!(
        "never read the Tasks again: {what}: {:?}",
        tasks_reads(server).await
    );
}

/// Replace the report on screen, as a finished job or the alternatives rescan does.
fn replace_report(m: &mut Mounted, report: Value) {
    let report: ScanReportView = serde_json::from_value(report).expect("the inspection");
    let audit = m.context::<InspectionSignal>();
    m.vdom.in_runtime(|| {
        let mut sig = audit.0;
        sig.set(Some(report));
    });
}

/// A newer inspection of the same run (landed from another window or the command line) is what
/// the run's id names now; the screen asks for its own inspection's Tasks by its id, so the
/// newer one's never answer for these rows.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_queue_reads_the_tasks_of_its_own_inspection_not_of_its_run() {
    let server = server().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    set_inspection(&inspection_json("insp-1", 2));
    let mut m = Mounted::mount(screen);
    m.pump(700).await;
    let reads = until_read(&mut m, &server, 0, "on mount").await;
    assert!(
        reads.iter().all(|q| q.contains("inspection=insp-1")),
        "every read names the inspection on screen: {reads:?}"
    );
    assert!(
        reads.iter().all(|q| !q.contains("run_id=run-1")),
        "never the run, which a newer inspection may answer for: {reads:?}"
    );
}

/// "Run what remains" records a new inspection of the same run, and the alternatives rescan
/// amends the one on screen: either replaces the report on screen, and the Queue reads the Tasks
/// again, of the inspection the new report names.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_replaced_report_reads_the_tasks_again() {
    let server = server().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    set_inspection(&inspection_json("insp-1", 2));
    let mut m = Mounted::mount(screen);
    m.pump(700).await;
    until_read(&mut m, &server, 0, "on mount").await;
    // Every read the mount makes, before the report is replaced.
    m.pump(300).await;
    let before = tasks_reads(&server).await.len();

    // The same inspection amended in place: one more row, the same inspection id.
    replace_report(&mut m, inspection_json("insp-1", 3));
    let reads = until_read(&mut m, &server, before, "after the amend").await;
    assert!(
        reads[before..]
            .iter()
            .all(|q| q.contains("inspection=insp-1")),
        "{reads:?}"
    );
    m.pump(300).await;
    let before = tasks_reads(&server).await.len();

    // What remains, run: a new inspection of the same run.
    replace_report(&mut m, inspection_json("insp-2", 4));
    let reads = until_read(&mut m, &server, before, "after the resume").await;
    assert!(
        reads[before..]
            .iter()
            .all(|q| q.contains("inspection=insp-2")),
        "the new inspection's Tasks: {reads:?}"
    );
}
