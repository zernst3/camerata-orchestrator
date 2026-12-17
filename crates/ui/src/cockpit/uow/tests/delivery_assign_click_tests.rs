//! Real-click tests for issue assign on a client engagement (#1097, the same pattern as #814):
//! the real Governed Development header is mounted over a stub server that answers the assign
//! route the way the server does on a client engagement, the Assign to me button is clicked, and
//! the assertions read the notice under it, the link button and the requests that went out.

use dioxus::prelude::*;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;
use crate::delivery_notice::click_support::{
    assert_notice_under, posts, refusal_body, Mounted, ToastList,
};
use crate::delivery_notice::CTRL_ASSIGN;

const ASSIGN_ROUTE: &str = "/api/workitems/assign";

#[component]
fn AssignPage() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    let uows_refresh = use_signal(|| 0u32);
    let uow = UowListEntry {
        id: "uow-1".into(),
        work_item: Some(WorkItem {
            id: "github:acme/app#1".into(),
            provider: "github".into(),
            repo: "acme/app".into(),
            number: 1,
            title: "A story".into(),
            state: "open".into(),
            ..Default::default()
        }),
        stage: UowStage::Intake,
        authoring: false,
        source_kind: None,
    };
    rsx! {
        UowDevControls { uow, uows_refresh }
        ToastList {}
    }
}

fn refused() -> ResponseTemplate {
    ResponseTemplate::new(409).set_body_json(refusal_body())
}

/// A stub server whose active project is `client_engagement`, whose `/api/me` returns a login
/// and whose assign route answers `answer`.
async fn stub(client_engagement: bool, answer: ResponseTemplate) -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/me"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(serde_json::json!({ "login": "octocat" })),
        )
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/projects/active"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "id": "proj-1", "name": "Acme", "repos": ["acme/app"],
            "client_engagement": client_engagement,
        })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/workitems/refresh"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "item": {
                "id": "github:acme/app#1", "provider": "github", "repo": "acme/app",
                "number": 1, "title": "A story", "state": "open",
                "assignees": [], "updated_at": "2026-07-06T08:00:00Z",
            }
        })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path(ASSIGN_ROUTE))
        .respond_with(answer)
        .mount(&server)
        .await;
    server
}

async fn post_paths(server: &MockServer) -> Vec<String> {
    posts(server).await.into_iter().map(|(p, _)| p).collect()
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn assign_on_a_client_engagement_shows_the_notice_under_itself_and_sends_nothing() {
    let server = stub(true, refused()).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(AssignPage);
    page.until("the Assign to me button", |h| h.contains("Assign to me"))
        .await;
    page.pump(300).await;
    page.click(CTRL_ASSIGN);
    assert_notice_under(&mut page, &server, CTRL_ASSIGN).await;
    let html = page.html();
    assert!(!html.contains("Could not assign"), "{html}");
    let sent: Vec<String> = post_paths(&server)
        .await
        .into_iter()
        .filter(|p| p == ASSIGN_ROUTE || crate::delivery_notice::click_support::is_delivery_path(p))
        .collect();
    assert_eq!(
        sent,
        vec![ASSIGN_ROUTE.to_string()],
        "the one assign request and nothing else"
    );
    assert!(page.html().contains("Assign to me"), "the control stays");
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn assign_on_an_internal_project_works_as_before() {
    let server = stub(
        false,
        ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "ok": true,
            "assignees": ["octocat"],
            "updated_at": "2026-07-06T08:00:00Z",
        })),
    )
    .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(AssignPage);
    page.until("the Assign to me button", |h| h.contains("Assign to me"))
        .await;
    page.pump(300).await;
    page.click(CTRL_ASSIGN);
    let html = page
        .until("the assignee update", |h| h.contains("Assigned to you"))
        .await;
    assert!(html.contains("Assigned: octocat"), "{html}");
    assert!(!html.contains("delivery-notice"), "{html}");
    let sent: Vec<String> = post_paths(&server)
        .await
        .into_iter()
        .filter(|p| p == ASSIGN_ROUTE)
        .collect();
    assert_eq!(sent, vec![ASSIGN_ROUTE.to_string()]);
}

/// The other failures keep their words: only a delivery refusal reads as the notice.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn an_assign_that_fails_for_another_reason_still_says_it_could_not_be_assigned() {
    let server = stub(false, ResponseTemplate::new(500)).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(AssignPage);
    page.until("the Assign to me button", |h| h.contains("Assign to me"))
        .await;
    page.pump(300).await;
    page.click(CTRL_ASSIGN);
    let html = page
        .until("the failure", |h| h.contains("Could not assign the issue"))
        .await;
    assert!(!html.contains("delivery-notice"), "{html}");
}
