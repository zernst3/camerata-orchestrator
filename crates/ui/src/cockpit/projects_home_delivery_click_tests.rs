//! Real-click tests for the Create App control on the Projects home (#1097): the real
//! ProjectsHome is mounted over a stub server that answers `/api/apps` the way the server does
//! on a client engagement and on an internal project. Each test clicks the control then reads
//! the notice under it and the requests that went out.

use dioxus::prelude::*;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;
use crate::delivery_notice::click_support::{
    assert_notice_under, posts, refusal_body, Mounted, ToastList,
};
use crate::delivery_notice::CTRL_CREATE_APP;

const ROUTE: &str = "/api/apps";

#[component]
fn ProjectsHomePage() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    use_context_provider(|| Signal::new(CockpitScreen::Projects));
    use_context_provider(|| Signal::new(0_usize) as crate::loading::LoadingCount);
    rsx! {
        ProjectsHome {}
        ToastList {}
    }
}

/// A stub whose projects list is empty and whose Create App route answers `answer`.
async fn stub(answer: ResponseTemplate) -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/projects"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([])))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path(ROUTE))
        .respond_with(answer)
        .mount(&server)
        .await;
    server
}

fn refused() -> ResponseTemplate {
    ResponseTemplate::new(409).set_body_json(refusal_body())
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn create_app_on_a_client_engagement_shows_the_notice_under_itself_and_sends_nothing() {
    let server = stub(refused()).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(ProjectsHomePage);
    page.until("the Create App control", |h| h.contains("Create App"))
        .await;
    page.input(MARK_CREATE_APP_NAME, "Trip Planner");
    page.click(CTRL_CREATE_APP);
    assert_notice_under(&mut page, &server, CTRL_CREATE_APP).await;
    let sent: Vec<String> = posts(&server).await.into_iter().map(|(p, _)| p).collect();
    assert_eq!(
        sent,
        vec![ROUTE.to_string()],
        "the click sent the one request and no other"
    );
    let html = page.html();
    assert!(html.contains("Create App"), "the control stays: {html}");
    assert!(
        !html.contains("Could not create the app"),
        "no error toast on a refusal: {html}"
    );
    assert!(
        !html.contains("class=\"test-toast\""),
        "no toast on a refusal: {html}"
    );
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn create_app_with_an_empty_name_sends_nothing() {
    let server = stub(refused()).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(ProjectsHomePage);
    page.until("the Create App control", |h| h.contains("Create App"))
        .await;
    page.input(MARK_CREATE_APP_NAME, "   ");
    page.click(CTRL_CREATE_APP);
    page.pump(300).await;
    assert!(
        posts(&server).await.is_empty(),
        "an empty name sent a request"
    );
    let html = page.html();
    assert!(!html.contains("delivery-notice"), "{html}");
    assert!(!html.contains("class=\"test-toast\""), "{html}");
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn create_app_on_an_internal_project_works_as_before() {
    let server = stub(ResponseTemplate::new(200).set_body_json(serde_json::json!({
        "ok": true,
        "strategy": "skeleton",
        "path": "/work/recorded-own/new_app",
        "repo_url": "https://github.com/recorded-own/new_app",
        "project_id": "proj-new-app",
    })))
    .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(ProjectsHomePage);
    page.until("the Create App control", |h| h.contains("Create App"))
        .await;
    page.input(MARK_CREATE_APP_NAME, "Trip Planner");
    page.click(CTRL_CREATE_APP);
    let html = page
        .until("the created toast", |h| h.contains("Created Trip Planner."))
        .await;
    let sent = posts(&server).await;
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].0, ROUTE);
    assert_eq!(sent[0].1["name"], "Trip Planner", "{:?}", sent[0].1);
    assert!(!html.contains("delivery-notice"), "{html}");
    assert!(html.contains("Create App"), "the control stays: {html}");
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn create_app_from_scratch_shows_the_reason() {
    let server = stub(ResponseTemplate::new(200).set_body_json(serde_json::json!({
        "ok": true,
        "strategy": "from_scratch",
        "reason": "Desktop apps are not built yet.",
    })))
    .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(ProjectsHomePage);
    page.until("the Create App control", |h| h.contains("Create App"))
        .await;
    page.input(MARK_CREATE_APP_NAME, "Trip Planner");
    page.click(CTRL_CREATE_APP);
    let html = page
        .until("the from-scratch reason", |h| {
            h.contains("Desktop apps are not built yet.")
        })
        .await;
    assert!(
        !html.contains("Created Trip Planner."),
        "a from-scratch answer created nothing: {html}"
    );
    assert!(!html.contains("delivery-notice"), "{html}");
    assert!(html.contains("Create App"), "the control stays: {html}");
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn create_app_from_scratch_without_a_reason_shows_an_error_toast() {
    let server = stub(ResponseTemplate::new(200).set_body_json(serde_json::json!({
        "ok": true,
        "strategy": "from_scratch",
    })))
    .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(ProjectsHomePage);
    page.until("the Create App control", |h| h.contains("Create App"))
        .await;
    page.input(MARK_CREATE_APP_NAME, "Trip Planner");
    page.click(CTRL_CREATE_APP);
    let html = page
        .until("the error toast", |h| {
            h.contains("Could not create the app.")
        })
        .await;
    assert!(
        !html.contains("Created Trip Planner."),
        "a from-scratch answer created nothing: {html}"
    );
    assert!(!html.contains("delivery-notice"), "{html}");
}
