//! #575: a start the API key check refused, on the real inspection screen over a stub server that
//! answers what the real one does. The banner says the server's sentence under "Inspection not
//! started" with no backend hint; **Try again** is there only when Anthropic could not be reached,
//! and it sends the same request again.

use camerata_api_types::credentials::KeyCheck;
use serde_json::{json, Value};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::inspection_screen_tests::{requests_to, stub_server, visible_text, Screen, Sizes};
use super::preflight_start_tests::{inspect_with_limit, mount_open_plan};
use super::*;

/// The job of a start refused on `answer`, as the real job store writes it.
fn refused_job(answer: KeyCheck, again: Option<StartAgain>) -> Value {
    let store = camerata_server::jobs::JobStore::new();
    let id = store.create("audit", None);
    store.fail_on_key_check(&id, answer, again);
    json!({
        "job": serde_json::to_value(store.get(&id).unwrap()).unwrap(),
        "idle_ms": null, "cancel_requested": false
    })
}

/// Every POST to `route` answers with job `id`, whose state is `state`.
async fn mount_start(server: &MockServer, route: &str, id: &str, state: Value) {
    Mock::given(method("POST"))
        .and(path(route))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "job_id": id })))
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path(format!("/api/onboard/audit/job/{id}")))
        .respond_with(ResponseTemplate::new(200).set_body_json(state))
        .mount(server)
        .await;
}

const START: &str = "/api/onboard/audit/start";

/// The inspection screen after Start was pressed and refused.
async fn refused_start(server: &MockServer) -> Screen {
    mount_open_plan(server).await;
    let mut screen = inspect_with_limit("50").await;
    screen.click("preflight-start");
    screen.pump(2500).await;
    screen
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_refused_key_is_named_with_where_to_change_it_and_no_try_again() {
    for answer in [KeyCheck::Rejected, KeyCheck::NoPermission] {
        let (server, _) = stub_server("agent", Sizes::Back).await;
        mount_start(&server, START, "job-1", refused_job(answer, None)).await;
        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let screen = refused_start(&server).await;
        let html = screen.html();
        let text = visible_text(&html);
        assert!(text.contains("Inspection not started"), "{text}");
        let sentence = answer.start_refusal().unwrap();
        assert!(text.contains(&sentence), "{sentence:?} not in {text}");
        assert!(!html.contains("onboard-gate-hint"), "{text}");
        assert!(!html.contains(TRY_START_AGAIN_ID), "{text}");
    }
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn try_again_sends_the_same_request_after_anthropic_could_not_be_reached() {
    let (server, _) = stub_server("agent", Sizes::Back).await;
    // What the server keeps of the request: its own path and body, here told apart from Start's.
    let again = StartAgain {
        path: "/api/inspections/run-7/resume".to_string(),
        body: Some(json!({ "kept": "by the server" })),
    };
    let unreachable = refused_job(KeyCheck::Unreachable, Some(again.clone()));
    mount_start(&server, START, "job-1", unreachable).await;
    let rejected = refused_job(KeyCheck::Rejected, None);
    mount_start(&server, &again.path, "job-2", rejected).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let mut screen = refused_start(&server).await;
    let text = visible_text(&screen.html());
    let sentence = KeyCheck::Unreachable.start_refusal().unwrap();
    assert!(text.contains(&sentence), "{text}");
    assert!(text.contains("Try again"), "{text}");
    assert!(requests_to(&server, &again.path).await.is_empty());

    screen.click(TRY_START_AGAIN_ID);
    screen.pump(2500).await;
    let sent = requests_to(&server, &again.path).await;
    assert_eq!(sent, [again.body.unwrap()], "the same request, once");
    assert_eq!(requests_to(&server, START).await.len(), 1, "no other start");
    // The new job is the one on screen: the key is rejected now and Try again is gone.
    let html = screen.html();
    let text = visible_text(&html);
    assert!(text.contains(KeyCheck::Rejected.sentence()), "{text}");
    assert!(!html.contains(TRY_START_AGAIN_ID), "{text}");
}

/// Two clicks before the screen has redrawn are one start, never two paid runs.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_double_click_on_try_again_starts_once() {
    let (server, _) = stub_server("agent", Sizes::Back).await;
    let again = StartAgain {
        path: "/api/inspections/run-7/resume".to_string(),
        body: None,
    };
    let unreachable = refused_job(KeyCheck::Unreachable, Some(again.clone()));
    mount_start(&server, START, "job-1", unreachable).await;
    let rejected = refused_job(KeyCheck::Rejected, None);
    mount_start(&server, &again.path, "job-2", rejected).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let mut screen = refused_start(&server).await;
    screen.click(TRY_START_AGAIN_ID);
    screen.click(TRY_START_AGAIN_ID);
    screen.pump(2500).await;
    assert_eq!(requests_to(&server, &again.path).await.len(), 1);
}
