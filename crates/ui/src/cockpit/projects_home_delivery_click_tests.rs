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

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn create_app_shows_the_servers_reason_for_a_failure() {
    let reason = "no workspace folder is set. Pick a workspace folder first, then try again.";
    let server = stub(ResponseTemplate::new(200).set_body_json(serde_json::json!({
        "ok": false,
        "message": reason,
    })))
    .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(ProjectsHomePage);
    page.until("the Create App control", |h| h.contains("Create App"))
        .await;
    page.input(MARK_CREATE_APP_NAME, "Trip Planner");
    page.click(CTRL_CREATE_APP);
    let html = page
        .until("the server's reason", |h| h.contains(reason))
        .await;
    assert!(
        !html.contains("Could not create the app."),
        "the reason replaces the bare sentence: {html}"
    );
    assert!(!html.contains("Created Trip Planner."), "{html}");
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn two_presses_of_create_app_send_one_request() {
    let server = stub(
        ResponseTemplate::new(200)
            .set_body_json(serde_json::json!({ "ok": true, "strategy": "skeleton" }))
            .set_delay(std::time::Duration::from_millis(800)),
    )
    .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(ProjectsHomePage);
    page.until("the Create App control", |h| h.contains("Create App"))
        .await;
    page.input(MARK_CREATE_APP_NAME, "Trip Planner");
    page.click(CTRL_CREATE_APP);
    page.pump(100).await;
    let busy = page.html();
    page.click(CTRL_CREATE_APP);
    let done = page
        .until("the created toast", |h| h.contains("Created Trip Planner."))
        .await;
    assert_eq!(posts(&server).await.len(), 1, "one app, one request");
    assert!(
        create_app_button(&busy).contains("disabled") && busy.contains("Creating…"),
        "the control says it is working: {}",
        create_app_button(&busy)
    );
    assert!(
        !create_app_button(&done).contains("disabled") && !done.contains("Creating…"),
        "the control is back once the answer is in: {}",
        create_app_button(&done)
    );
}

/// The opening tag of the Create App button.
fn create_app_button(html: &str) -> &str {
    let at = html
        .find(&format!("data-control=\"{CTRL_CREATE_APP}\""))
        .unwrap_or_else(|| panic!("no Create App button: {html}"));
    let start = html[..at].rfind("<button").expect("the button");
    let end = at + html[at..].find('>').expect("the tag's end");
    &html[start..=end]
}

#[component]
fn ShellPage() -> Element {
    // "Create an app" is a part that is off by default.
    crate::features::provide_only(&crate::features::Feature::ALL);
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    use_context_provider(|| Signal::new(0_usize) as crate::loading::LoadingCount);
    rsx! {
        CockpitShell {}
    }
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_notice_link_on_the_projects_home_opens_the_docs() {
    let server = stub(refused()).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(ShellPage);
    page.until("the Create App control", |h| h.contains("Create App"))
        .await;
    page.input(MARK_CREATE_APP_NAME, "Trip Planner");
    page.click(CTRL_CREATE_APP);
    let link = format!("delivery-docs-link:{CTRL_CREATE_APP}");
    page.until("the notice", |h| h.contains(&link)).await;
    page.click(&link);
    let html = page
        .until("the Docs on screen", |h| h.contains("docs-body"))
        .await;
    assert!(
        html.contains("Delivery to a client"),
        "the Docs hold the delivery section: {html}"
    );
    assert!(
        !html.contains(&format!("data-control=\"{CTRL_CREATE_APP}\"")),
        "the Projects home gave way to the Docs: {html}"
    );
}
