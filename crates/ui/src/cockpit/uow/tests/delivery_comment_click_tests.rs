//! Real-click tests for the two comment controls on a client engagement (#785, round 3): the
//! pull request comment and the work item comment. The real panel is mounted over a stub server
//! that answers the comment route the way the server does on a client engagement, a comment is
//! typed and posted with the real events, and the assertions read what the operator is told and
//! the requests that went out. A refusal must read as the owner's notice, never as a failure to
//! post, and it shows directly under the Post button with the link button, not as a toast
//! (#814). The Intake work item comment is the same control on the Intake phase (#814).

use dioxus::prelude::*;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;
use crate::delivery_notice::click_support::{
    assert_notice_under, escaped, key_value_refusal_body, posts, refusal_body, Mounted, ToastList,
    KEY_VALUE_SENTENCE,
};
use crate::delivery_notice::{
    CTRL_INTAKE_COMMENT_TEXT, CTRL_INTAKE_POST_COMMENT, CTRL_INVEST_POST_COMMENT,
    CTRL_POST_PR_COMMENT, NOTICE,
};

const PR_COMMENT_ROUTE: &str = "/api/uow/S-1/pr/comment";
const ITEM_COMMENT_ROUTE: &str = "/api/workitems/comment";

#[component]
fn PrCommentPage() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    let uow_refresh = use_signal(|| 0u32);
    rsx! {
        UowPrControl { story_id: "S-1".to_string(), has_branch: true, uow_refresh, models: None }
        ToastList {}
    }
}

#[component]
fn InvestigationCommentPage() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    let uow_refresh = use_signal(|| 0u32);
    let uows_refresh = use_signal(|| 0u32);
    let active_run = use_signal(|| Option::<RunView>::None);
    let invest_model = use_signal(String::new);
    let investigation_finished = use_signal(|| false);
    rsx! {
        InvestigationPhaseView {
            story_id: "S-1".to_string(),
            story_work_item_id: "github:acme/app#1".to_string(),
            uow_refresh,
            uows_refresh,
            active_run,
            models: None,
            invest_model,
            investigation_finished,
            stage: None,
        }
        ToastList {}
    }
}

/// A stub server whose comment `route` answers `answer`.
async fn stub(route: &str, answer: ResponseTemplate) -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/projects/active"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "id": "proj-1", "name": "Acme", "repos": ["acme/app"], "client_engagement": true,
        })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path(route.to_string()))
        .respond_with(answer)
        .mount(&server)
        .await;
    server
}

fn refused() -> ResponseTemplate {
    ResponseTemplate::new(409).set_body_json(refusal_body())
}

async fn comment_posts(server: &MockServer, route: &str) -> usize {
    posts(server)
        .await
        .into_iter()
        .filter(|(p, _)| p == route)
        .count()
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_pull_request_comment_on_a_client_engagement_shows_the_notice_and_sends_one_request() {
    let server = stub(PR_COMMENT_ROUTE, refused()).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(PrCommentPage);
    page.pump(300).await;
    page.input("pr-comment-text", "Looks good");
    page.pump(50).await;
    page.click("post-pr-comment");
    let html = page
        .until("the notice", |h| h.contains(&escaped(NOTICE)))
        .await;
    assert!(!html.contains("Could not post"), "{html}");
    assert_notice_under(&mut page, &server, CTRL_POST_PR_COMMENT).await;
    assert_eq!(comment_posts(&server, PR_COMMENT_ROUTE).await, 1);
    assert!(
        page.html().contains("Looks good"),
        "the typed comment stays"
    );
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_work_item_comment_on_a_client_engagement_shows_the_notice_and_sends_one_request() {
    let server = stub(ITEM_COMMENT_ROUTE, refused()).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(InvestigationCommentPage);
    page.until("the comment box", |h| h.contains("Write a comment to post"))
        .await;
    page.input("invest-comment-text", "A note for the team");
    page.pump(50).await;
    page.click("invest-post-comment");
    let html = page
        .until("the notice", |h| h.contains(&escaped(NOTICE)))
        .await;
    assert!(!html.contains("Could not post"), "{html}");
    assert_notice_under(&mut page, &server, CTRL_INVEST_POST_COMMENT).await;
    assert_eq!(comment_posts(&server, ITEM_COMMENT_ROUTE).await, 1);
}

#[component]
fn IntakeCommentPage() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    let uow_refresh = use_signal(|| 0u32);
    let intake_finished = use_signal(|| false);
    let item = use_signal(|| WorkItem {
        id: "github:acme/app#1".into(),
        title: "A story".into(),
        ..Default::default()
    });
    rsx! {
        IntakePhaseView {
            story_id: "S-1".to_string(),
            uow_refresh,
            item,
            intake_finished,
            models: None,
        }
        ToastList {}
    }
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_intake_work_item_comment_on_a_client_engagement_shows_the_notice_under_the_button() {
    let server = stub(ITEM_COMMENT_ROUTE, refused()).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(IntakeCommentPage);
    page.until("the comment box", |h| h.contains("Add comment to issue"))
        .await;
    page.input(CTRL_INTAKE_COMMENT_TEXT, "A note for the team");
    page.pump(50).await;
    page.click(CTRL_INTAKE_POST_COMMENT);
    let html = page
        .until("the notice", |h| h.contains(&escaped(NOTICE)))
        .await;
    assert!(!html.contains("Could not post"), "{html}");
    assert_notice_under(&mut page, &server, CTRL_INTAKE_POST_COMMENT).await;
    assert_eq!(comment_posts(&server, ITEM_COMMENT_ROUTE).await, 1);
}

/// The other failures keep their words: only a delivery refusal reads as the notice.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_comment_that_fails_for_another_reason_still_says_it_could_not_be_posted() {
    let server = stub(PR_COMMENT_ROUTE, ResponseTemplate::new(500)).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(PrCommentPage);
    page.pump(300).await;
    page.input("pr-comment-text", "Looks good");
    page.pump(50).await;
    page.click("post-pr-comment");
    let html = page
        .until("the failure", |h| {
            h.contains("Could not post the PR comment")
        })
        .await;
    assert!(!html.contains(&escaped(NOTICE)), "{html}");
}

/// #1006: a comment whose text holds a key value the secret search found is refused by the server
/// with the seal sweep's sentence. The real control posts once and shows that sentence, never a
/// failure to post; the sentence names where the value was found and never the value.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_pull_request_comment_holding_a_found_key_value_shows_the_seal_sweep_sentence() {
    let server = stub(
        PR_COMMENT_ROUTE,
        ResponseTemplate::new(409).set_body_json(key_value_refusal_body()),
    )
    .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(PrCommentPage);
    page.pump(300).await;
    page.input("pr-comment-text", "Looks good");
    page.pump(50).await;
    page.click("post-pr-comment");
    let html = page
        .until("the sentence", |h| h.contains(&escaped(KEY_VALUE_SENTENCE)))
        .await;
    assert!(!html.contains("Could not post"), "{html}");
    assert!(!html.contains(&escaped(NOTICE)), "{html}");
    assert_eq!(comment_posts(&server, PR_COMMENT_ROUTE).await, 1);
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_work_item_comment_holding_a_found_key_value_shows_the_seal_sweep_sentence() {
    let server = stub(
        ITEM_COMMENT_ROUTE,
        ResponseTemplate::new(409).set_body_json(key_value_refusal_body()),
    )
    .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(InvestigationCommentPage);
    page.until("the comment box", |h| h.contains("Write a comment to post"))
        .await;
    page.input("invest-comment-text", "A note for the team");
    page.pump(50).await;
    page.click("invest-post-comment");
    let html = page
        .until("the sentence", |h| h.contains(&escaped(KEY_VALUE_SENTENCE)))
        .await;
    assert!(!html.contains("Could not post"), "{html}");
    assert_eq!(comment_posts(&server, ITEM_COMMENT_ROUTE).await, 1);
}
