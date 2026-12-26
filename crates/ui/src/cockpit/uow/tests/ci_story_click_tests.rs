//! Real-click tests for the Create story controls on a client engagement (#785, round 4, #1281).
//! The real panel is mounted over a stub server that answers the CI-rules route the way the
//! server does on a client engagement; the operator clicks, and the screen must show the owner's
//! notice directly under the clicked button with the link button, and the stub must have seen
//! exactly one request. On an internal project the story still files as before, with no notice.

use dioxus::prelude::*;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;
use crate::delivery_notice::click_support::{
    assert_notice_under, delivery_posts, refusal_body, Mounted,
};
use crate::delivery_notice::CTRL_CI_STORY_MECHANICAL;

const ROUTE: &str = "/api/onboard/ci-rules";

#[component]
fn CiStoryPage() -> Element {
    let rules = vec![CiRuleItem {
        id: "R-1".to_string(),
        title: "A mechanical rule".to_string(),
        enforcement: "mechanical".to_string(),
        linter: None,
    }];
    rsx! { CiRulesPanel { repos: vec!["acme/app".to_string()], rules } }
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn ci_story_on_a_client_engagement_shows_the_notice_under_itself_and_sends_nothing() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path(ROUTE))
        .respond_with(ResponseTemplate::new(409).set_body_json(refusal_body()))
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(CiStoryPage);
    page.pump(100).await;
    page.click(CTRL_CI_STORY_MECHANICAL);
    assert_notice_under(&mut page, &server, CTRL_CI_STORY_MECHANICAL).await;
    assert_eq!(
        delivery_posts(&server).await,
        vec![ROUTE.to_string()],
        "the one refused request and nothing else"
    );
    let html = page.html();
    assert!(!html.contains("Could not file"), "{html}");
    assert!(html.contains("Create mechanical-rules CI story"), "{html}");
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn ci_story_on_an_internal_project_works_as_before() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path(ROUTE))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "ok": true, "url": "https://github.com/acme/app/issues/12",
        })))
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(CiStoryPage);
    page.pump(100).await;
    page.click(CTRL_CI_STORY_MECHANICAL);
    let html = page
        .until("the filed story line", |h| {
            h.contains("Filed mechanical CI-rules story for acme/app")
        })
        .await;
    assert!(
        html.contains("https://github.com/acme/app/issues/12"),
        "{html}"
    );
    assert!(!html.contains("delivery-notice"), "{html}");
    assert_eq!(
        delivery_posts(&server).await,
        vec![ROUTE.to_string()],
        "the one request to file the story"
    );
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn ci_story_other_server_failure_keeps_the_message_line() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path(ROUTE))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(serde_json::json!({ "ok": false, "message": "repo not onboarded" })),
        )
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(CiStoryPage);
    page.pump(100).await;
    page.click(CTRL_CI_STORY_MECHANICAL);
    let html = page
        .until("the failure line", |h| {
            h.contains("Could not file mechanical story for acme/app: repo not onboarded")
        })
        .await;
    assert!(!html.contains("delivery-notice"), "{html}");
    assert_eq!(
        delivery_posts(&server).await,
        vec![ROUTE.to_string()],
        "the one request to file the story"
    );
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn ci_story_unreadable_answer_keeps_the_message_line() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path(ROUTE))
        .respond_with(ResponseTemplate::new(200).set_body_string("not json"))
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(CiStoryPage);
    page.pump(100).await;
    page.click(CTRL_CI_STORY_MECHANICAL);
    let line = "Could not file mechanical story for acme/app: invalid response: error decoding response body";
    let html = page.until("the failure line", |h| h.contains(line)).await;
    assert!(
        html.contains(&format!("<p class=\"fix-msg\">{line}</p>")),
        "{html}"
    );
    assert!(!html.contains("delivery-notice"), "{html}");
    assert_eq!(
        delivery_posts(&server).await,
        vec![ROUTE.to_string()],
        "the one request to file the story"
    );
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn ci_story_send_error_keeps_the_message_line() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind a free port");
    let port = listener.local_addr().expect("local addr").port();
    drop(listener);
    let base = format!("http://127.0.0.1:{port}");
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", &base);
    let mut page = Mounted::mount(CiStoryPage);
    page.pump(100).await;
    page.click(CTRL_CI_STORY_MECHANICAL);
    let line = format!(
        "Could not file mechanical story for acme/app: request failed: the server could not be reached (error sending request for url ({base}/api/health))."
    );
    let html = page
        .until("the failure line", |h| h.contains(line.as_str()))
        .await;
    assert!(
        html.contains(&format!("<p class=\"fix-msg\">{line}</p>")),
        "{html}"
    );
    assert!(!html.contains("delivery-notice"), "{html}");
}
