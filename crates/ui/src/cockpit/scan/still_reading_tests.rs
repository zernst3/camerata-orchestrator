//! Semgrep that still reads is not a stall. It writes its results only at the end, so an
//! inspection with large files is silent for minutes. The real inspection screen follows a job
//! that shows no progress: while Semgrep runs the live view says so and shows no stall warning.
//! With another tool running, or after longer than Semgrep can take, the warning stands as before.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, Request, Respond, ResponseTemplate};

use super::{DetProgressView, DetToolProgressView};
use crate::cockpit::scan::inspection_screen_tests::{
    rules_proposed, stub_server, visible_text, Screen, Sizes,
};
use crate::cockpit::scan::still_reading_line;

/// The job on each poll: Semgrep reads on the first one, ESLint runs on every later one. There has
/// been no progress for five minutes throughout.
struct SilentJob(Arc<AtomicUsize>);

impl Respond for SilentJob {
    fn respond(&self, _request: &Request) -> ResponseTemplate {
        let first = self.0.fetch_add(1, Ordering::SeqCst) == 0;
        let tool = if first { "semgrep" } else { "eslint" };
        ResponseTemplate::new(200).set_body_json(json!({
            "job": {
                "project_id": "p-1", "status": "running", "done": 3, "total": 3, "findings": [],
                "report": null, "message": null,
                "deterministic": {
                    "tools": [{ "tool": tool, "status": "running", "findings": 0 }],
                    "done": 0, "total": 1
                }
            },
            "idle_ms": 300_000, "cancel_requested": false
        }))
    }
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn semgrep_reading_large_files_shows_in_place_of_the_stall_warning() {
    let (server, _) = stub_server("agent", Sizes::Back).await;
    let polls = Arc::new(AtomicUsize::new(0));
    Mock::given(method("POST"))
        .and(path("/api/onboard/audit/start"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "job_id": "job-9" })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/onboard/audit/job/job-9"))
        .respond_with(SilentJob(polls.clone()))
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = Screen::mount(rules_proposed);
    screen.pump(900).await;
    screen.click_tour("run-inspection");
    screen.pump(1500).await;
    screen.click(crate::cockpit::scan::preflight_panel::PREFLIGHT_START_ID);

    while polls.load(Ordering::SeqCst) < 1 {
        screen.pump(100).await;
    }
    screen.pump(200).await;
    let html = screen.html();
    let text = visible_text(&html);
    assert!(
        text.contains("Semgrep is still reading large files.") && text.contains("for 5m"),
        "{text}"
    );
    assert!(!html.contains("scan-stall-warning"), "{text}");
    assert!(
        text.contains("Stop inspection"),
        "it can be stopped: {text}"
    );

    while polls.load(Ordering::SeqCst) < 2 {
        screen.pump(100).await;
    }
    screen.pump(200).await;
    let html = screen.html();
    let text = visible_text(&html);
    assert!(
        html.contains("scan-stall-warning") && text.contains("No progress for 5m"),
        "{text}"
    );
    assert!(!text.contains("still reading"), "{text}");
}

#[test]
fn only_a_running_semgrep_is_still_reading_and_not_for_ever() {
    let checks = |tool: &str, status: &str| DetProgressView {
        tools: vec![DetToolProgressView {
            tool: tool.to_string(),
            status: status.to_string(),
            ..DetToolProgressView::default()
        }],
        ..DetProgressView::default()
    };
    let line = |idle, checks: &DetProgressView| still_reading_line(idle, Some(checks));
    // Alone, and as one of several repos.
    for tool in ["semgrep", "acme/web:semgrep"] {
        let running = checks(tool, "running");
        assert!(line(150_000, &running).is_some_and(|l| l.ends_with("for 2m 30s")));
        assert!(line(20 * 60_000, &running).is_some());
        assert_eq!(line(20 * 60_000 + 1, &running), None);
        assert_eq!(line(120_000, &running), None, "too short to tell");
        for ended in ["starting", "done", "not_checked"] {
            assert_eq!(line(150_000, &checks(tool, ended)), None, "{ended}");
        }
    }
    assert_eq!(
        line(150_000, &checks("acme/semgrep:eslint", "running")),
        None
    );
    assert_eq!(still_reading_line(150_000, None), None);
}
