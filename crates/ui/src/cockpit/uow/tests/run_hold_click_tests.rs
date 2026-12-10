//! Real-click tests for the run controls a client engagement refuses (#913, Tier 3 of
//! docs/UI_TESTING.md): the real component is mounted over a stub server that answers the run's
//! start route the way the server does on a client engagement and the control is clicked. The
//! assertions read the notice under it and the requests that went out.

use dioxus::prelude::*;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;
use crate::delivery_notice::click_support::{escaped, posts, Mounted, ToastList};
use crate::run_hold_notice::{
    CTRL_BEGIN_INVESTIGATION, CTRL_RERUN_INVESTIGATION, CTRL_RESOLVE_PR, CTRL_UPDATE_BRANCH,
    CTRL_UPDATE_BRANCH_INPUT,
};

/// A notice as the server words it, made up for the test: the screen must show the server's
/// own sentence, not a copy of its own.
const NOTICE: &str = "Not run. On a client engagement, the test run waits for the governed path, which is not built yet: until it is, client engagements run only the development run. No model was called and nothing was written. To go on, use the development run.";

fn refused() -> ResponseTemplate {
    ResponseTemplate::new(409).set_body_json(serde_json::json!({
        "ok": false,
        "refused": "client_engagement_run",
        "message": NOTICE,
        "error": NOTICE,
        "reason": "client_engagement",
        "run": "investigation",
    }))
}

/// A stub server whose run start route `route` answers `answer`, with the branch list a branch
/// picker reads.
async fn stub(route: &str, answer: ResponseTemplate) -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/uow/S-1/branches"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(serde_json::json!({ "local": ["main"], "origin": [] })),
        )
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path(route))
        .respond_with(answer)
        .mount(&server)
        .await;
    server
}

#[component]
fn BeginPage() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    let uow_refresh = use_signal(|| 0u32);
    let uows_refresh = use_signal(|| 0u32);
    let active_run = use_signal(|| Option::<RunView>::None);
    let invest_model = use_signal(String::new);
    rsx! {
        UowStepRunControls {
            story_id: "S-1".to_string(),
            stage: Some(UowStage::Intake),
            uow_refresh,
            uows_refresh,
            active_run,
            models: None,
            invest_model,
        }
        ToastList {}
    }
}

#[component]
fn RerunPage() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    let uow_refresh = use_signal(|| 0u32);
    let uows_refresh = use_signal(|| 0u32);
    let active_run = use_signal(|| Option::<RunView>::None);
    let invest_model = use_signal(String::new);
    rsx! {
        DecisionsReviewPanel {
            story_id: "S-1".to_string(),
            stage: Some(UowStage::Investigating),
            uow_refresh,
            uows_refresh,
            active_run,
            models: None,
            invest_model,
        }
        ToastList {}
    }
}

#[component]
fn UpdateBranchPage() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    let uow_refresh = use_signal(|| 0u32);
    rsx! {
        UowUpdateBranchControl {
            story_id: "S-1".to_string(),
            uow_refresh,
            models: None,
            repo_label: "acme/app".to_string(),
        }
        ToastList {}
    }
}

#[component]
fn PrPanelPage() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    let uow_refresh = use_signal(|| 0u32);
    rsx! {
        UowPrControl { story_id: "S-1".to_string(), has_branch: true, uow_refresh, models: None }
        ToastList {}
    }
}

/// What every refused run control must show and do: the server's sentence under the control,
/// no toast, the one start request and no other POST but the page's own branch list read.
async fn assert_refused_under(page: &mut Mounted, server: &MockServer, control: &str, route: &str) {
    let html = page
        .until("the notice", |h| h.contains(&escaped(NOTICE)))
        .await;
    assert!(
        html.contains(&format!("run-hold-notice:{control}")),
        "the notice sits under {control}: {html}"
    );
    assert!(
        !html.contains("class=\"test-toast\""),
        "a refusal is a notice, not a toast: {html}"
    );
    let sent: Vec<String> = posts(server)
        .await
        .into_iter()
        .map(|(p, _)| p)
        .filter(|p| !p.ends_with("/branches"))
        .collect();
    assert_eq!(
        sent,
        vec![route.to_string()],
        "the click sent the one start request"
    );
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn begin_investigation_on_a_client_engagement_shows_the_notice() {
    let route = "/api/uow/S-1/begin-investigation";
    let server = stub(route, refused()).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(BeginPage);
    page.until("the Begin investigation button", |h| {
        h.contains("Begin investigation")
    })
    .await;
    page.click(CTRL_BEGIN_INVESTIGATION);
    assert_refused_under(&mut page, &server, CTRL_BEGIN_INVESTIGATION, route).await;
    assert!(
        page.html().contains("Begin investigation"),
        "the control stays"
    );
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn rerun_investigation_on_a_client_engagement_shows_the_notice() {
    let route = "/api/uow/S-1/rerun-investigation";
    let server = stub(route, refused()).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(RerunPage);
    page.until("the Re-run investigation button", |h| {
        h.contains("Re-run investigation")
    })
    .await;
    page.click(CTRL_RERUN_INVESTIGATION);
    assert_refused_under(&mut page, &server, CTRL_RERUN_INVESTIGATION, route).await;
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn update_branch_on_a_client_engagement_shows_the_notice() {
    let route = "/api/uow/S-1/update-branch";
    let server = stub(route, refused()).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(UpdateBranchPage);
    page.until("the branch picker", |h| h.contains("uow-branch-input"))
        .await;
    page.input(CTRL_UPDATE_BRANCH_INPUT, "main");
    page.pump(100).await;
    page.click(CTRL_UPDATE_BRANCH);
    assert_refused_under(&mut page, &server, CTRL_UPDATE_BRANCH, route).await;
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn resolve_with_agent_on_a_client_engagement_shows_the_notice() {
    let route = "/api/uow/S-1/pr/resolve";
    let server = stub(route, refused()).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(PrPanelPage);
    page.until("the Resolve button", |h| h.contains("Resolve with agent"))
        .await;
    page.click(CTRL_RESOLVE_PR);
    assert_refused_under(&mut page, &server, CTRL_RESOLVE_PR, route).await;
    assert!(
        page.html().contains("Resolve with agent"),
        "the control stays"
    );
}

/// Any other refusal of a start (a 400 with its own reason) stays a toast with no notice.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn another_refusal_of_resolve_stays_a_toast() {
    let route = "/api/uow/S-1/pr/resolve";
    let server = stub(
        route,
        ResponseTemplate::new(400).set_body_json(
            serde_json::json!({ "error": "no PR for this UoW yet: open one first" }),
        ),
    )
    .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(PrPanelPage);
    page.until("the Resolve button", |h| h.contains("Resolve with agent"))
        .await;
    page.click(CTRL_RESOLVE_PR);
    let html = page
        .until("the toast", |h| h.contains("no PR for this UoW yet"))
        .await;
    assert!(!html.contains("run-hold-notice"), "{html}");
}
