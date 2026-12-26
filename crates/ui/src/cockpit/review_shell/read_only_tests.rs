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

/// #1592: the settings are no tab. The gear opens them over the table and Close puts them away,
/// and the table is on the page the whole time.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_gear_opens_the_settings_over_the_table_and_close_puts_them_away() {
    use super::{REVIEW_SETTINGS, REVIEW_SETTINGS_CLOSE, REVIEW_SETTINGS_PANEL};
    let server = server().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount_app(the_latest);
    let panel = format!("data-control=\"{REVIEW_SETTINGS_PANEL}\"");
    let html = page
        .until("the gear", |h| h.contains(REVIEW_SETTINGS))
        .await;
    assert!(!html.contains(&panel), "closed at first: {html}");
    assert!(!html.contains("role=\"tablist\""), "no lane tabs: {html}");
    page.click(REVIEW_SETTINGS);
    let html = page.until("the settings", |h| h.contains(&panel)).await;
    assert!(html.contains("tree-lane"), "the table stays: {html}");
    page.click(REVIEW_SETTINGS_CLOSE);
    page.until("no settings", |h| !h.contains(&panel)).await;
}

/// The shell's answers to its reads in turn: held, held (late), then nothing held.
struct ShellTurns(std::sync::atomic::AtomicUsize, ReviewShellView);

impl wiremock::Respond for ShellTurns {
    fn respond(&self, _: &wiremock::Request) -> ResponseTemplate {
        let turn = self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let mut view = self.1.clone();
        view.counts.held = if turn < 2 { 7 } else { 0 };
        let answer = ResponseTemplate::new(200).set_body_json(view);
        if turn == 1 {
            answer.set_delay(std::time::Duration::from_millis(600))
        } else {
            answer
        }
    }
}

/// The shell beside a button that stands for a decision: the counter every read follows.
fn shell_and_a_decision() -> Element {
    let mut refresh = use_signal(|| 0u32);
    use_context_provider(|| crate::cockpit::tree::ShellRefresh(refresh));
    let decide = "decide";
    rsx! {
        button { "data-control": decide, onclick: move |_| refresh += 1 }
        ReviewShellHost { project_id: "p1".to_string(), p { "the flat view" } }
    }
}

/// Two decisions in quick succession: the read asked for after the first lands last and does not
/// put the strip back to the counts before the second.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_strip_stays_on_its_newest_read() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/projects/p1/review"))
        .respond_with(ShellTurns(
            std::sync::atomic::AtomicUsize::new(0),
            shell("insp-late", false).await,
        ))
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount_app(shell_and_a_decision);
    page.until("the strip", |html| html.contains("Held 7"))
        .await;
    page.click("decide");
    page.pump(100).await;
    page.click("decide");
    page.until("the newest counts", |html| {
        html.contains("review-strip") && !html.contains("Held 7")
    })
    .await;
    page.pump(1200).await;
    let html = dioxus_ssr::render(&page.vdom);
    assert!(
        !html.contains("Held 7"),
        "the older counts came back: {html}"
    );
}

/// The page of the results: what it keeps of its table, and a button that takes the table off the
/// page and puts it back, as another button of the row does.
fn the_table_goes_and_comes_back() -> Element {
    use_context_provider(crate::cockpit::one_table::KeptTable::new);
    let mut on = use_signal(|| true);
    let mut project = use_signal(|| "p1");
    let (switch, other) = ("switch", "other-project");
    rsx! {
        button { "data-control": switch, onclick: move |_| on.toggle() }
        button { "data-control": other, onclick: move |_| project.set("p2") }
        if on() {
            ReviewShellHost { project_id: project().to_string() }
        }
    }
}

/// The server goes away while another button is on. The strip comes back with its last numbers,
/// and they are never shown for another project.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_strips_numbers_come_back_with_the_table_while_the_server_is_away() {
    let server = server().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount_app(the_table_goes_and_comes_back);
    page.until("the strip", |h| h.contains("review-strip"))
        .await;
    page.click("switch");
    page.until("no strip", |h| !h.contains("review-strip"))
        .await;
    server.reset().await;
    page.click("switch");
    page.pump(400).await;
    let html = dioxus_ssr::render(&page.vdom);
    assert!(html.contains("review-strip"), "{html}");

    page.click("switch");
    page.until("no strip", |h| !h.contains("review-strip"))
        .await;
    page.click("other-project");
    page.pump(50).await;
    page.click("switch");
    page.pump(400).await;
    let html = dioxus_ssr::render(&page.vdom);
    assert!(!html.contains("review-strip"), "{html}");
}
