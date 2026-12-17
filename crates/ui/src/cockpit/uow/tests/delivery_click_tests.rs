//! Real-click tests for the Governed Development delivery controls on a client engagement (#785,
//! Tier 3 of docs/UI_TESTING.md): the real Pull request panel and the real Ship panel are mounted
//! over a stub server that answers a delivery route the way the server does on a client
//! engagement, each control is clicked, and the assertions read the notice under it, the link
//! button and the requests that went out.

use dioxus::prelude::*;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;
use crate::delivery_notice::click_support::{
    assert_notice_under, assert_refused_and_nothing_else_sent, delivery_posts, is_delivery_path,
    posts, refusal_body, Mounted, ToastList,
};
use crate::delivery_notice::{
    CTRL_COMMENT_LINK, CTRL_OPEN_PR, CTRL_OPEN_PR_STEP, CTRL_PUSH_BRANCH, CTRL_SET_PARENT,
    CTRL_SET_PARENT_INPUT, CTRL_SHIP_ALL,
};

const OPEN_ROUTE: &str = "/api/uow/S-1/pr/open";

#[component]
fn PrPanelPage() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    let uow_refresh = use_signal(|| 0u32);
    rsx! { UowPrControl { story_id: "S-1".to_string(), has_branch: true, uow_refresh, models: None } }
}

#[component]
fn ShipPanelPage() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    let uow_refresh = use_signal(|| 0u32);
    let uows_refresh = use_signal(|| 0u32);
    let active_run = use_signal(|| Option::<RunView>::None);
    let strongest = use_signal(String::new);
    let balanced = use_signal(String::new);
    let fast = use_signal(String::new);
    let finished = use_signal(|| false);
    let uow = use_resource(|| async {
        serde_json::from_value::<UowView>(serde_json::json!({
            "story_id": "S-1", "branch": "camerata/s-1",
        }))
        .ok()
    });
    rsx! {
        DevelopmentPhaseView {
            story_id: "S-1".to_string(),
            uow_refresh,
            uows_refresh,
            active_run,
            models: None,
            dev_strongest: strongest,
            dev_balanced: balanced,
            dev_fast: fast,
            development_finished: finished,
            uow_for_stage: uow,
        }
    }
}

/// A stub server whose active project is `client_engagement` and whose open-PR route answers
/// `answer`.
async fn stub(client_engagement: bool, answer: ResponseTemplate) -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/projects/active"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "id": "proj-1", "name": "Acme", "repos": ["acme/app"],
            "client_engagement": client_engagement,
        })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path(OPEN_ROUTE))
        .respond_with(answer)
        .mount(&server)
        .await;
    server
}

fn refused() -> ResponseTemplate {
    ResponseTemplate::new(409).set_body_json(refusal_body())
}

/// The opening tag of the button marked `control`.
fn button_tag(html: &str, control: &str) -> String {
    let at = html
        .find(&format!("data-control=\"{control}\""))
        .unwrap_or_else(|| panic!("no {control} control: {html}"));
    let start = html[..at].rfind("<button").expect("a button");
    let end = html[at..].find('>').expect("a tag end") + at;
    html[start..=end].to_string()
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn push_and_open_pr_on_a_client_engagement_shows_the_notice_and_sends_nothing_more() {
    let server = stub(true, refused()).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(PrPanelPage);
    page.pump(300).await;
    assert!(!button_tag(&page.html(), CTRL_OPEN_PR).contains("disabled"));
    page.click(CTRL_OPEN_PR);
    assert_refused_and_nothing_else_sent(&mut page, &server, CTRL_OPEN_PR, OPEN_ROUTE).await;
    assert!(
        page.html().contains("Push &#38; open PR"),
        "the control stays"
    );
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn push_and_open_pr_on_an_internal_project_opens_the_pr_with_no_notice() {
    let server = stub(
        false,
        ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "ok": true, "pr_number": 7, "pr_url": "https://github.com/acme/app/pull/7",
        })),
    )
    .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(PrPanelPage);
    page.pump(300).await;
    page.click(CTRL_OPEN_PR);
    page.pump(400).await;
    assert_eq!(delivery_posts(&server).await, vec![OPEN_ROUTE.to_string()]);
    assert!(!page.html().contains("delivery-notice"), "{}", page.html());
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn push_branch_on_a_client_engagement_shows_the_notice_and_sends_nothing_more() {
    let server = stub(true, refused()).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(ShipPanelPage);
    page.until("the Ship panel", |h| h.contains("Push branch"))
        .await;
    page.click(CTRL_PUSH_BRANCH);
    assert_refused_and_nothing_else_sent(&mut page, &server, CTRL_PUSH_BRANCH, OPEN_ROUTE).await;
    assert!(page.html().contains("Push branch"), "the control stays");
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn open_pr_stays_enabled_on_a_client_engagement_and_shows_the_notice_when_clicked() {
    let server = stub(true, refused()).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(ShipPanelPage);
    let html = page
        .until("the Ship panel", |h| h.contains("Push branch"))
        .await;
    // Nothing has been pushed (and on a client engagement nothing can be), yet it is enabled.
    assert!(
        !button_tag(&html, CTRL_OPEN_PR_STEP).contains("disabled"),
        "{html}"
    );
    page.click(CTRL_OPEN_PR_STEP);
    assert_refused_and_nothing_else_sent(&mut page, &server, CTRL_OPEN_PR_STEP, OPEN_ROUTE).await;
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn open_pr_waits_for_a_push_on_an_internal_project_as_before() {
    let server = stub(false, refused()).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(ShipPanelPage);
    let html = page
        .until("the Ship panel", |h| h.contains("Push branch"))
        .await;
    assert!(
        button_tag(&html, CTRL_OPEN_PR_STEP).contains("disabled"),
        "{html}"
    );
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn ship_all_on_a_client_engagement_shows_the_notice_and_sends_nothing_more() {
    let server = stub(true, refused()).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(ShipPanelPage);
    page.until("the Ship panel", |h| h.contains("Ship all repos"))
        .await;
    page.click(CTRL_SHIP_ALL);
    assert_refused_and_nothing_else_sent(&mut page, &server, CTRL_SHIP_ALL, OPEN_ROUTE).await;
    assert!(page.html().contains("Ship all repos"), "the control stays");
}

/// A stub whose open-PR route succeeds, for the internal-project twins.
async fn internal_stub() -> MockServer {
    stub(
        false,
        ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "ok": true, "pr_number": 7, "pr_url": "https://github.com/acme/app/pull/7",
        })),
    )
    .await
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn push_branch_on_an_internal_project_pushes_with_no_notice() {
    let server = internal_stub().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(ShipPanelPage);
    page.until("the Ship panel", |h| h.contains("Push branch"))
        .await;
    page.click(CTRL_PUSH_BRANCH);
    page.pump(400).await;
    assert_eq!(delivery_posts(&server).await, vec![OPEN_ROUTE.to_string()]);
    assert!(!page.html().contains("delivery-notice"), "{}", page.html());
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn ship_all_on_an_internal_project_ships_with_no_notice() {
    let server = internal_stub().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(ShipPanelPage);
    page.until("the Ship panel", |h| h.contains("Ship all repos"))
        .await;
    page.click(CTRL_SHIP_ALL);
    page.pump(400).await;
    assert!(
        !delivery_posts(&server).await.is_empty(),
        "the ship went out"
    );
    assert!(!page.html().contains("delivery-notice"), "{}", page.html());
}

// ── #814: the Ship panel's comments ─────────────────────────────────────────────────────────

const COMMENT_ROUTE: &str = "/api/uow/S-1/pr/comment";

/// `stub`, with the pull request comment route answering `comment`.
async fn stub_with_comment(
    client_engagement: bool,
    open: ResponseTemplate,
    comment: ResponseTemplate,
) -> MockServer {
    let server = stub(client_engagement, open).await;
    Mock::given(method("POST"))
        .and(path(COMMENT_ROUTE))
        .respond_with(comment)
        .mount(&server)
        .await;
    server
}

/// The POST paths the stub saw, in order.
async fn post_paths(server: &MockServer) -> Vec<String> {
    posts(server).await.into_iter().map(|(p, _)| p).collect()
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn comment_link_stays_enabled_on_a_client_engagement_and_shows_the_notice_under_it() {
    let server = stub_with_comment(true, refused(), refused()).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(ShipPanelPage);
    let html = page
        .until("the Ship panel, read as a client engagement", |h| {
            h.contains("Comment link") && !button_tag(h, CTRL_COMMENT_LINK).contains("disabled")
        })
        .await;
    assert!(html.contains("Comment link"), "{html}");
    page.click(CTRL_COMMENT_LINK);
    assert_notice_under(&mut page, &server, CTRL_COMMENT_LINK).await;
    let sent: Vec<String> = post_paths(&server)
        .await
        .into_iter()
        .filter(|p| p == COMMENT_ROUTE || is_delivery_path(p))
        .collect();
    assert_eq!(
        sent,
        vec![COMMENT_ROUTE.to_string()],
        "the one comment and nothing else"
    );
    assert!(page.html().contains("Comment link"), "the control stays");
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn comment_link_waits_for_a_pull_request_on_an_internal_project_as_before() {
    let server = internal_stub().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(ShipPanelPage);
    let html = page
        .until("the Ship panel", |h| h.contains("Comment link"))
        .await;
    page.pump(200).await;
    assert!(
        button_tag(&page.html(), CTRL_COMMENT_LINK).contains("disabled"),
        "{html}"
    );
}

/// Ship all under an internal project whose pull request opened but whose comment the server
/// refused (the repository is a client engagement's): the notice under Ship all, not a toast.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn ship_all_shows_a_refused_comment_as_the_notice_under_ship_all() {
    let server = stub_with_comment(
        false,
        ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "ok": true, "pr_number": 7, "pr_url": "https://github.com/acme/app/pull/7",
        })),
        refused(),
    )
    .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(ShipPanelPage);
    page.until("the Ship panel", |h| h.contains("Ship all repos"))
        .await;
    page.click(CTRL_SHIP_ALL);
    assert_notice_under(&mut page, &server, CTRL_SHIP_ALL).await;
    let sent: Vec<String> = post_paths(&server)
        .await
        .into_iter()
        .filter(|p| p == COMMENT_ROUTE || is_delivery_path(p))
        .collect();
    assert_eq!(
        sent,
        vec![OPEN_ROUTE.to_string(), COMMENT_ROUTE.to_string()],
        "the pull request, then the one refused comment"
    );
}

// ── #1097: Set parent in the work item detail ───────────────────────────────

const SET_PARENT_ROUTE: &str = "/api/workitems/set-parent";
const COMMENTS_ROUTE: &str = "/api/workitems/comments";

/// The real work item detail with the "Set parent" affordance, showing the toasts and the
/// re-pull count beside it.
#[component]
fn SetParentPage() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    let uows = Vec::<UowListEntry>::new();
    let uows_refresh = use_signal(|| 0u32);
    let sel = use_signal(|| GovDevSel::IssueManagement);
    let mut repulled = use_signal(|| 0u32);
    let item = WorkItem {
        id: "github:acme/app#1".into(),
        provider: "github".into(),
        repo: "acme/app".into(),
        number: 1,
        title: "A story".into(),
        state: "open".into(),
        ..Default::default()
    };
    rsx! {
        WorkItemDetail {
            item,
            uows,
            on_close: EventHandler::new(|_| {}),
            uows_refresh,
            sel,
            show_uow_action: false,
            on_set_parent: Some(EventHandler::new(move |_| repulled += 1)),
        }
        span { class: "test-repulled", "{repulled()}" }
        ToastList {}
    }
}

/// A stub whose set-parent route answers `answer` and whose comments read answers empty.
async fn set_parent_stub(answer: ResponseTemplate) -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path(COMMENTS_ROUTE))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(serde_json::json!({ "comments": [] })),
        )
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path(SET_PARENT_ROUTE))
        .respond_with(answer)
        .mount(&server)
        .await;
    server
}

/// The POST paths other than the work item's comments read, in order.
async fn non_read_posts(server: &MockServer) -> Vec<String> {
    post_paths(server)
        .await
        .into_iter()
        .filter(|p| p != COMMENTS_ROUTE)
        .collect()
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn set_parent_on_a_client_engagement_shows_the_notice_under_itself_and_sends_nothing() {
    let server = set_parent_stub(refused()).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(SetParentPage);
    page.until("the set parent control", |h| h.contains("Parent issue"))
        .await;
    page.pump(300).await;
    page.input(CTRL_SET_PARENT_INPUT, "42");
    page.pump(50).await;
    assert!(
        page.html().contains("value=\"42\""),
        "the typed number shows before the click: {}",
        page.html()
    );
    page.click(CTRL_SET_PARENT);
    assert_notice_under(&mut page, &server, CTRL_SET_PARENT).await;
    assert_eq!(
        non_read_posts(&server).await,
        vec![SET_PARENT_ROUTE.to_string()],
        "the one refused set-parent request and nothing else"
    );
    let html = page.html();
    assert!(html.contains("Set parent"), "the control stays: {html}");
    assert!(
        html.contains("value=\"42\""),
        "the typed number stays: {html}"
    );
    assert!(
        !html.contains("Could not set parent"),
        "a refusal is not a failure: {html}"
    );
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn set_parent_on_an_internal_project_works_as_before() {
    let server = set_parent_stub(
        ResponseTemplate::new(200).set_body_json(serde_json::json!({ "ok": true })),
    )
    .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(SetParentPage);
    page.until("the set parent control", |h| h.contains("Parent issue"))
        .await;
    page.pump(300).await;
    page.input(CTRL_SET_PARENT_INPUT, "42");
    page.pump(50).await;
    page.click(CTRL_SET_PARENT);
    let html = page
        .until("the success toast", |h| h.contains("Set parent to #42."))
        .await;
    assert!(!html.contains("delivery-notice"), "{html}");
    assert!(
        html.contains("test-repulled\">1<"),
        "the caller re-pulled the grouping: {html}"
    );
    assert_eq!(
        non_read_posts(&server).await,
        vec![SET_PARENT_ROUTE.to_string()],
        "the one set-parent request"
    );
    assert!(
        !html.contains("value=\"42\""),
        "the typed number is cleared after success: {html}"
    );
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn set_parent_that_fails_for_another_reason_still_shows_the_servers_message() {
    let server = set_parent_stub(
        ResponseTemplate::new(200)
            .set_body_json(serde_json::json!({ "ok": false, "message": "no such parent" })),
    )
    .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(SetParentPage);
    page.until("the set parent control", |h| h.contains("Parent issue"))
        .await;
    page.pump(300).await;
    page.input(CTRL_SET_PARENT_INPUT, "42");
    page.pump(50).await;
    page.click(CTRL_SET_PARENT);
    let html = page
        .until("the failure toast", |h| h.contains("no such parent"))
        .await;
    assert!(!html.contains("delivery-notice"), "{html}");
    assert_eq!(
        non_read_posts(&server).await,
        vec![SET_PARENT_ROUTE.to_string()],
        "the one set-parent request"
    );
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn set_parent_with_an_unreadable_answer_shows_the_failure_toast() {
    let server = set_parent_stub(ResponseTemplate::new(200).set_body_string("not json")).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(SetParentPage);
    page.until("the set parent control", |h| h.contains("Parent issue"))
        .await;
    page.pump(300).await;
    page.input(CTRL_SET_PARENT_INPUT, "42");
    page.pump(50).await;
    page.click(CTRL_SET_PARENT);
    let html = page
        .until("the failure toast", |h| h.contains("Could not set parent."))
        .await;
    assert!(!html.contains("delivery-notice"), "{html}");
    assert_eq!(
        non_read_posts(&server).await,
        vec![SET_PARENT_ROUTE.to_string()],
        "the one set-parent request"
    );
}
