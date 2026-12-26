//! A wait the provider asked for reads as a wait, not a stall (#948): the real inspection screen
//! (`OnboardView` with `ScanResults` inside it) mounted over a stub server, the operator starts an
//! inspection with the real Inspect and Start controls, and the live view polls a job that has
//! been idle for five minutes. While the poll serves a wait the provider asked for, the live view
//! says the scan is waiting on the provider's rate limit and when it retries, and shows no stall
//! warning. Once the poll serves no wait, the same idle job raises the stall warning (a truly
//! silent run still warns).

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

use super::{provider_wait_line, ProviderWaitView};
use crate::cockpit::scan::inspection_screen_tests::{
    rules_proposed, stub_server, visible_text, Screen, Sizes,
};

/// Five minutes idle: well past the live view's two minute stall threshold.
const IDLE_MS: u64 = 300_000;

/// The job as the server reports it on each poll: the first poll serves a rate limit wait with
/// 200 seconds to go; every later one serves none. The job is idle for five minutes throughout.
struct WaitingJob(Arc<AtomicUsize>);

impl Respond for WaitingJob {
    fn respond(&self, _request: &Request) -> ResponseTemplate {
        let poll = self.0.fetch_add(1, Ordering::SeqCst);
        let mut body = json!({
            "job": {
                "project_id": "p-1", "status": "running", "done": 0, "total": 3, "findings": [],
                "report": null, "message": null,
                "deterministic": { "tools": [], "done": 0, "total": 0 }
            },
            "idle_ms": IDLE_MS, "cancel_requested": false
        });
        if poll == 0 {
            body["provider_wait"] = json!({
                "reason": "rate_limit", "retry_in_ms": 200_000, "until_ms": 1_900_000_000_000_u64
            });
        }
        ResponseTemplate::new(200).set_body_json(body)
    }
}

async fn mount_waiting_job(server: &MockServer) -> Arc<AtomicUsize> {
    let polls = Arc::new(AtomicUsize::new(0));
    Mock::given(method("POST"))
        .and(path("/api/onboard/audit/start"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "job_id": "job-9" })))
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/onboard/audit/job/job-9"))
        .respond_with(WaitingJob(polls.clone()))
        .mount(server)
        .await;
    polls
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_provider_wait_shows_with_its_retry_time_in_place_of_the_stall_warning() {
    let (server, _) = stub_server("agent", Sizes::Back).await;
    let polls = mount_waiting_job(&server).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = Screen::mount(rules_proposed);
    screen.pump(900).await;
    screen.click_tour("run-inspection");
    screen.pump(1500).await;
    screen.click(crate::cockpit::scan::preflight_panel::PREFLIGHT_START_ID);

    // The first poll: the provider asked the scan to wait, 200 seconds to go.
    while polls.load(Ordering::SeqCst) < 1 {
        screen.pump(100).await;
    }
    screen.pump(200).await;
    let waiting = screen.html();
    let text = visible_text(&waiting);
    assert!(
        text.contains("Waiting on the provider's rate limit, retrying in 3m 20s"),
        "the live view says the scan is waiting and when it retries: {text}"
    );
    assert!(
        !waiting.contains("scan-stall-warning") && !text.contains("may be stalled"),
        "a wait the provider asked for is not a stall, however long the job was idle: {text}"
    );

    // A later poll: no wait, and the job is still idle for five minutes: the warning is back.
    while polls.load(Ordering::SeqCst) < 2 {
        screen.pump(100).await;
    }
    screen.pump(200).await;
    let silent = screen.html();
    let text = visible_text(&silent);
    assert!(
        silent.contains("scan-stall-warning") && text.contains("No progress for 5m"),
        "a silent job past the threshold still warns: {text}"
    );
    assert!(
        !text.contains("Waiting on the provider"),
        "the waiting line goes once the poll serves no wait: {text}"
    );
}

fn wait(reason: &str, retry_in_ms: u128) -> ProviderWaitView {
    ProviderWaitView {
        reason: reason.to_string(),
        retry_in_ms,
    }
}

#[test]
fn the_waiting_line_names_the_wait_and_the_time_to_the_retry() {
    assert_eq!(
        provider_wait_line(&wait("rate_limit", 180_000)),
        "Waiting on the provider's rate limit, retrying in 3m"
    );
    assert_eq!(
        provider_wait_line(&wait("overload", 45_000)),
        "Waiting out a provider overload, retrying in 45s"
    );
    assert_eq!(
        provider_wait_line(&wait("rate_limit", 400)),
        "Waiting on the provider's rate limit, retrying now"
    );
    // A reason this screen does not know never reads as a rate limit it may not be.
    assert_eq!(
        provider_wait_line(&wait("something_new", 60_000)),
        "Waiting on the provider, retrying in 1m"
    );
}
