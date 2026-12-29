//! The deterministic panel shows true tool states (#198): the real inspection screen
//! (`OnboardView` with `ScanResults` inside it) mounted over a stub server, the operator starts an
//! inspection with the real Inspect and Start controls, and the live view polls the job as it
//! moves. A tool the server has not started says so (never the server's raw word
//! `starting`), and a tool that ended without checking anything reads as not checked with the
//! run's own reason, never as a clean zero.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

use crate::cockpit::scan::inspection_screen_tests::{
    rules_proposed, stub_server, visible_text, Screen, Sizes,
};

/// The dependency audit's reason, as the run records it.
const NO_LOCKFILES: &str = "dependency audit (osv-scanner) found no lockfiles in me/api";

/// The job as the server reports it on each poll: first the floor is done and the dependency
/// audit and clippy have not started; from the second poll on the dependency audit has ended without
/// checking anything.
struct MovingJob(Arc<AtomicUsize>);

impl Respond for MovingJob {
    fn respond(&self, _request: &Request) -> ResponseTemplate {
        let poll = self.0.fetch_add(1, Ordering::SeqCst);
        let dep_audit = if poll == 0 {
            json!({ "tool": "dep-audit", "status": "starting", "findings": 0 })
        } else {
            json!({
                "tool": "dep-audit", "status": "not_checked", "findings": 0,
                "reason": NO_LOCKFILES
            })
        };
        let done = if poll == 0 { 1 } else { 2 };
        ResponseTemplate::new(200).set_body_json(json!({
            "job": {
                "project_id": "p-1", "status": "running", "done": 0, "total": 0, "findings": [],
                "report": null, "message": null,
                "deterministic": {
                    "tools": [
                        { "tool": "floor", "status": "done", "findings": 3 },
                        dep_audit,
                        { "tool": "clippy", "status": "starting", "findings": 0 }
                    ],
                    "done": done, "total": 3
                }
            },
            "idle_ms": 500, "cancel_requested": false
        }))
    }
}

async fn mount_moving_job(server: &MockServer) -> Arc<AtomicUsize> {
    let polls = Arc::new(AtomicUsize::new(0));
    Mock::given(method("POST"))
        .and(path("/api/onboard/audit/start"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "job_id": "job-9" })))
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/onboard/audit/job/job-9"))
        .respond_with(MovingJob(polls.clone()))
        .mount(server)
        .await;
    polls
}

/// The deterministic panel's markup, from its root to the note under the tool rows.
fn panel(html: &str) -> String {
    let start = html
        .find("det-progress")
        .unwrap_or_else(|| panic!("no deterministic panel: {html}"));
    let rest = &html[start..];
    let end = rest.find("det-progress-note").unwrap_or(rest.len());
    rest[..end].to_string()
}

/// The names the panel gives the dependency audit and clippy.
const AUDIT: &str = "Known problems in packages";
const CLIPPY: &str = "Clippy for Rust";

/// One tool's row on the panel as the operator reads it: the text from its name to the next row.
fn row(panel: &str, label: &str) -> String {
    let text = visible_text(panel);
    let start = text
        .find(label)
        .unwrap_or_else(|| panic!("no {label} row: {text}"));
    let rest = &text[start..];
    let next = ["Security floor", AUDIT, CLIPPY]
        .iter()
        .filter(|l| **l != label)
        .filter_map(|l| rest[label.len()..].find(l).map(|i| i + label.len()))
        .min()
        .unwrap_or(rest.len());
    rest[..next].to_string()
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_live_panel_shows_tools_not_started_and_a_dependency_audit_that_checked_nothing() {
    let (server, _) = stub_server("agent", Sizes::Back).await;
    let polls = mount_moving_job(&server).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = Screen::mount(rules_proposed);
    screen.pump(900).await;
    screen.click_tour("run-inspection");
    screen.pump(1500).await;
    screen.click(crate::cockpit::scan::preflight_panel::PREFLIGHT_START_ID);

    // The first poll: the dependency audit and clippy have not started.
    while polls.load(Ordering::SeqCst) < 1 {
        screen.pump(100).await;
    }
    screen.pump(200).await;
    // No pass is known yet: the line names what goes on, not a count of nothing.
    let page = visible_text(&screen.html());
    assert!(page.contains("The local checks are running"), "{page}");
    assert!(!page.contains("0/0 passes"), "{page}");
    let first = panel(&screen.html());
    let waiting = row(&first, AUDIT);
    assert!(
        waiting.contains("not started yet"),
        "a tool not started yet says so: {waiting}"
    );
    assert!(
        !visible_text(&first).contains("starting"),
        "the server's raw word is not shown: {}",
        visible_text(&first)
    );
    assert!(
        row(&first, CLIPPY).contains("not started yet"),
        "{}",
        visible_text(&first)
    );

    // A later poll: the dependency audit ended without checking anything.
    while polls.load(Ordering::SeqCst) < 2 {
        screen.pump(100).await;
    }
    screen.pump(200).await;
    let later = panel(&screen.html());
    let dep = row(&later, AUDIT);
    assert!(
        dep.contains("not checked"),
        "a dependency audit that checked nothing says so: {dep}"
    );
    assert!(
        dep.contains(NO_LOCKFILES),
        "with the reason the run records: {dep}"
    );
    assert!(
        !dep.contains("finding"),
        "it never reads as a findings count, zero or otherwise: {dep}"
    );
    assert!(
        later.contains("data-status=\"not_checked\""),
        "the row carries its state: {later}"
    );
    let count = visible_text(&later);
    assert!(
        count.contains("2/3 tools, 1 not checked"),
        "the count does not hide a tool that checked nothing: {count}"
    );
    assert!(
        row(&later, "Security floor").contains("3 finding(s)"),
        "a tool that checked keeps its count: {count}"
    );
}
