//! #790: the review of an earlier inspection, opened by its id, is read only. The real shell host
//! against a mock server: the banner and **Open latest**, and a click on it shows the latest.

use camerata_api_types::review_view::ReviewShellView;
use camerata_ui::review_source::{FixtureReviewSource, ReviewSource};
use dioxus::prelude::*;
use wiremock::matchers::{method, path, query_param, query_param_is_missing};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::{OpenInspection, ReviewShellHost};
use crate::click_harness::Mounted;

const BANNER: &str = "This is an earlier inspection. It is read only.";

async fn shell(run_id: &str, read_only: bool) -> ReviewShellView {
    let mut view = FixtureReviewSource::base().shell().await.unwrap();
    view.run_id = run_id.to_string();
    view.read_only = read_only;
    view
}

/// The shell host with an earlier inspection opened, the way #419's **Open** opens it.
fn opened_earlier() -> Element {
    let opened = use_signal(|| Some("insp-early".to_string()));
    use_context_provider(|| OpenInspection(opened));
    rsx! {
        ReviewShellHost { project_id: "p1".to_string(), p { "the flat view" } }
    }
}

/// The server: the earlier inspection's shell when its id is asked for, the latest's otherwise.
async fn server() -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/projects/p1/review"))
        .and(query_param("inspection", "insp-early"))
        .respond_with(ResponseTemplate::new(200).set_body_json(shell("insp-early", true).await))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/projects/p1/review"))
        .and(query_param_is_missing("inspection"))
        .respond_with(ResponseTemplate::new(200).set_body_json(shell("insp-late", false).await))
        .mount(&server)
        .await;
    server
}

/// The shell reads the server made, as `inspection` query values (blank: none).
async fn shell_reads(server: &MockServer) -> Vec<String> {
    server
        .received_requests()
        .await
        .unwrap_or_default()
        .iter()
        .filter(|r| r.url.path() == "/api/projects/p1/review")
        .map(|r| {
            r.url
                .query_pairs()
                .find(|(k, _)| k == "inspection")
                .map(|(_, v)| v.to_string())
                .unwrap_or_default()
        })
        .collect()
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_earlier_inspection_says_it_is_read_only_and_open_latest_shows_the_latest() {
    let server = server().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount_app(opened_earlier);

    let html = page
        .until("the read-only banner", |h| h.contains(BANNER))
        .await;
    assert!(html.contains("Open latest"), "{html}");
    assert_eq!(shell_reads(&server).await, vec!["insp-early".to_string()]);

    page.click("open-latest");
    let html = page
        .until("the latest, without the banner", |h| !h.contains(BANNER))
        .await;
    assert!(!html.contains("Open latest"), "{html}");
    assert_eq!(
        shell_reads(&server).await.last().map(String::as_str),
        Some(""),
        "Open latest reads the latest, with no id"
    );
}

/// The latest itself shows no banner.
fn the_latest() -> Element {
    rsx! {
        ReviewShellHost { project_id: "p1".to_string(), p { "the flat view" } }
    }
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_latest_inspection_shows_no_read_only_banner() {
    let server = server().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount_app(the_latest);
    let html = page
        .until("the latest's strip", |h| h.contains("review-strip"))
        .await;
    assert!(!html.contains(BANNER), "{html}");
    assert_eq!(shell_reads(&server).await, vec![String::new()]);
}
