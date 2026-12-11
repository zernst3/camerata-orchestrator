//! #759: the AI lane is the sixth tab (key `6`), only on a run with AI use. The real shell host
//! against a mock server: the tab, the key and a click on the tab; on a run with no AI use, no tab
//! and a key `6` that does nothing.

use camerata_api_types::review_view::ReviewShellView;
use camerata_ui::review_source::{FixtureReviewSource, ReviewSource};
use dioxus::prelude::*;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::{ReviewShellHost, LANE_TABS};
use crate::click_harness::Mounted;
use crate::cockpit::ai_lane::tests::lane_data;

/// The Call sites view's sentence over its table, which only the AI lane draws.
const SUMMARY: &str = "2 call sites";

fn host() -> Element {
    rsx! {
        ReviewShellHost { project_id: "p1".to_string(), p { "the flat view" } }
    }
}

/// The server: the shell (with or without AI use) and the AI lane's read.
async fn server(ai: bool) -> MockServer {
    let mut source = FixtureReviewSource::base();
    if ai {
        source = source.with_ai(lane_data());
    }
    let shell: ReviewShellView = source.shell().await.unwrap();
    assert_eq!(
        shell.lanes.ai, ai,
        "the fixture shell says whether the run used AI"
    );
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/projects/p1/review"))
        .respond_with(ResponseTemplate::new(200).set_body_json(shell))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/projects/p1/review/ai"))
        .respond_with(ResponseTemplate::new(200).set_body_json(lane_data()))
        .mount(&server)
        .await;
    server
}

/// How many times the page read the AI lane.
async fn ai_reads(server: &MockServer) -> usize {
    server
        .received_requests()
        .await
        .unwrap_or_default()
        .iter()
        .filter(|r| r.url.path() == "/api/projects/p1/review/ai")
        .count()
}

/// The lane slugs of the tabs, in order.
fn tab_slugs(html: &str) -> Vec<String> {
    html.split("id=\"review-lane-")
        .skip(1)
        .filter_map(|rest| rest.split('"').next().map(str::to_string))
        .collect()
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_run_with_ai_use_has_the_ai_tab_sixth_and_key_6_opens_it() {
    let server = server(true).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount_app(host);
    let html = page
        .until("the tabs", |h| h.contains("id=\"review-lane-ai\""))
        .await;
    let slugs = tab_slugs(&html);
    assert_eq!(slugs.len(), 6, "{slugs:?}");
    assert_eq!(slugs[5], "ai", "the AI tab is the sixth: {slugs:?}");
    assert!(!html.contains(SUMMARY), "the tree shows first: {html}");

    page.press(LANE_TABS, "6");
    let html = page.until("the AI lane", |h| h.contains(SUMMARY)).await;
    assert!(
        html.contains("id=\"review-lane-ai\" data-control=\"lane-ai\" class=\"triage-tab active\""),
        "the AI tab is the active one: {html}"
    );
    assert_eq!(ai_reads(&server).await, 1);

    // Back to the tree with `1`, and to the AI lane again with a click on its tab.
    page.press(LANE_TABS, "1");
    page.until("the tree again", |h| !h.contains(SUMMARY)).await;
    page.click("lane-ai");
    page.until("the AI lane again", |h| h.contains(SUMMARY))
        .await;
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_run_with_no_ai_use_has_no_ai_tab_and_key_6_does_nothing() {
    let server = server(false).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount_app(host);
    let html = page
        .until("the tabs", |h| h.contains("id=\"review-lane-flat\""))
        .await;
    let slugs = tab_slugs(&html);
    assert_eq!(slugs.len(), 5, "{slugs:?}");
    assert!(!slugs.iter().any(|s| s == "ai"), "{slugs:?}");

    page.press(LANE_TABS, "6");
    page.pump(300).await;
    let html = dioxus_ssr::render(&page.vdom);
    assert!(
        html.contains(
            "id=\"review-lane-tree\" data-control=\"lane-tree\" class=\"triage-tab active\""
        ),
        "the tree is still showing: {html}"
    );
    assert!(!html.contains(SUMMARY), "{html}");
    assert_eq!(ai_reads(&server).await, 0, "the AI lane was never read");
}
