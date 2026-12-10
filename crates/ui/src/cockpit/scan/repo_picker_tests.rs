//! #788, real-component click tests: the onboarding picker (`RepoPicker`) is mounted over a stub
//! server with the scripted folder dialog, then clicked the way an operator clicks it.
//!
//! - Browsing to a folder inside a repository shows the PO's notice under the picker and one
//!   button, **Use <name> instead**, which picks the repository's root through the normal rules.
//! - A pick that changes a folder another project uses asks first: **Cancel** changes nothing,
//!   **Change for all** saves.

use serde_json::json;
use wiremock::matchers::{body_json, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::repo_picker::RepoPicker;
use super::*;
use crate::click_harness::{pick_next, Mounted};

const ROOT: &str = "/work/acme-widgets";
const SUB: &str = "/work/acme-widgets/src/api";
const NOTICE: &str =
    "This folder is inside the repository acme/widgets (/work/acme-widgets). Pick the repository's own folder.";

/// The notice as the rendered page holds it (the apostrophe escaped).
fn notice_html() -> String {
    NOTICE.replace('\'', "&#39;")
}

// ── The mounted picker ─────────────────────────────────────────────────────────────────────

#[component]
fn Harness() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    let repo = use_signal(String::new);
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();
    let said: Vec<String> = toasts.read().iter().map(|t| t.message.clone()).collect();
    rsx! {
        RepoPicker { repo, project: "proj-7".to_string() }
        p { id: "rows", "rows=[{repo}]" }
        for t in said {
            p { class: "toast", "{t}" }
        }
    }
}

fn mount() -> Mounted {
    Mounted::mount_app(Harness)
}

// ── The stub server ────────────────────────────────────────────────────────────────────────

async fn detect(server: &MockServer, folder: &str, answer: serde_json::Value) {
    Mock::given(method("POST"))
        .and(path("/api/git/detect-repo"))
        .and(body_json(json!({ "path": folder })))
        .respond_with(ResponseTemplate::new(200).set_body_json(answer))
        .mount(server)
        .await;
}

fn inside_refusal() -> serde_json::Value {
    json!({
        "ok": false, "code": "inside_repository", "repo": "acme/widgets",
        "root": ROOT, "message": NOTICE,
    })
}

fn found(onboarded_project: Option<&str>) -> serde_json::Value {
    json!({
        "ok": true, "repo": "acme/widgets", "github": true,
        "onboarded": onboarded_project.is_some(), "onboarded_project": onboarded_project,
    })
}

async fn repo_path_posts(server: &MockServer) -> Vec<serde_json::Value> {
    server
        .received_requests()
        .await
        .unwrap_or_default()
        .iter()
        .filter(|r| r.url.path() == "/api/repo-path")
        .map(|r| serde_json::from_slice(&r.body).unwrap_or_default())
        .collect()
}

// ── Rule 1: the notice and **Use <name> instead** ──────────────────────────────────────────

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_subfolder_shows_the_notice_and_use_instead_picks_the_repository_root() {
    let server = MockServer::start().await;
    detect(&server, SUB, inside_refusal()).await;
    detect(&server, ROOT, found(None)).await;
    Mock::given(method("POST"))
        .and(path("/api/repo-path"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "ok": true })))
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let mut ui = mount();
    pick_next(SUB);
    ui.click("browse-repo-folder");
    let html = ui
        .until("the notice under the picker", |h| {
            h.contains(&notice_html())
        })
        .await;
    assert!(html.contains("Use acme/widgets instead"), "{html}");
    assert!(
        html.contains("rows=[]"),
        "a refused folder adds no row: {html}"
    );
    assert!(
        repo_path_posts(&server).await.is_empty(),
        "a refused folder saved a path"
    );

    ui.click("use-enclosing-repository");
    let html = ui
        .until("the root added", |h| h.contains("rows=[acme/widgets]"))
        .await;
    assert!(!html.contains(&notice_html()), "the notice stayed: {html}");
    assert_eq!(
        repo_path_posts(&server).await,
        vec![json!({ "repo": "acme/widgets", "path": ROOT, "project": "proj-7" })],
        "the root, not the subfolder, is saved, for the open project"
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn use_instead_goes_through_the_already_onboarded_rule() {
    let server = MockServer::start().await;
    detect(&server, SUB, inside_refusal()).await;
    detect(&server, ROOT, found(Some("Acme Portal"))).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let mut ui = mount();
    pick_next(SUB);
    ui.click("browse-repo-folder");
    ui.until("the notice", |h| h.contains(&notice_html())).await;
    ui.click("use-enclosing-repository");
    let html = ui
        .until("the already onboarded refusal", |h| {
            h.contains("acme/widgets is already onboarded")
        })
        .await;
    assert!(html.contains("rows=[]"), "{html}");
    assert!(repo_path_posts(&server).await.is_empty());
}

// ── Rule 2: **Change for all** and **Cancel** ──────────────────────────────────────────────

async fn confirm_server() -> MockServer {
    let server = MockServer::start().await;
    detect(&server, ROOT, found(None)).await;
    Mock::given(method("POST"))
        .and(path("/api/repo-path"))
        .and(body_json(
            json!({ "repo": "acme/widgets", "path": ROOT, "project": "proj-7" }),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "ok": false, "code": "confirm_change", "repo": "acme/widgets",
            "projects": ["Example Client Ltd Portal"],
            "message": "This changes the local folder of acme/widgets for: Example Client Ltd Portal.",
        })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/repo-path"))
        .and(body_json(
            json!({ "repo": "acme/widgets", "path": ROOT, "project": "proj-7", "confirm": true }),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "ok": true })))
        .mount(&server)
        .await;
    server
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn cancel_on_the_confirm_changes_nothing() {
    let server = confirm_server().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let mut ui = mount();
    pick_next(ROOT);
    ui.click("browse-repo-folder");
    let html = ui
        .until("the confirm", |h| {
            h.contains(
                "This changes the local folder of acme/widgets for: Example Client Ltd Portal.",
            )
        })
        .await;
    assert!(html.contains("Change for all"), "{html}");
    ui.click("cancel-change");
    let html = ui
        .until("the confirm gone", |h| !h.contains("Change for all"))
        .await;
    assert!(html.contains("rows=[]"), "Cancel added a row: {html}");
    assert_eq!(
        repo_path_posts(&server).await.len(),
        1,
        "Cancel sent another save"
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn change_for_all_saves_with_the_operators_confirm() {
    let server = confirm_server().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let mut ui = mount();
    pick_next(ROOT);
    ui.click("browse-repo-folder");
    ui.until("the confirm", |h| h.contains("Change for all"))
        .await;
    ui.click("change-for-all");
    ui.until("the row added", |h| h.contains("rows=[acme/widgets]"))
        .await;
    assert_eq!(
        repo_path_posts(&server).await.last(),
        Some(
            &json!({ "repo": "acme/widgets", "path": ROOT, "project": "proj-7", "confirm": true })
        )
    );
}

// ── **Resolve…** on the repo health panel ──────────────────────────────────────────────────

#[component]
fn HealthHarness() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    rsx! {
        RepoHealthPanel { project_id: "proj-7".to_string() }
    }
}

/// A stub where `acme/widgets` needs resolving in project `proj-7` and the picked folder is inside
/// the repository `enclosing`.
async fn health_server(enclosing: &str) -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/projects/proj-7/repo-health"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "ok": true,
            "repos": [{ "repo": "acme/widgets", "resolved": false, "reason": "no local checkout" }],
        })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/repo-path"))
        .and(body_json(
            json!({ "repo": "acme/widgets", "path": SUB, "project": "proj-7" }),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "ok": false, "code": "inside_repository", "repo": enclosing, "root": ROOT,
            "message": format!(
                "This folder is inside the repository {enclosing} ({ROOT}). Pick the repository's own folder."
            ),
        })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/repo-path"))
        .and(body_json(
            json!({ "repo": "acme/widgets", "path": ROOT, "project": "proj-7" }),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "ok": true })))
        .mount(&server)
        .await;
    server
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn resolve_offers_the_root_of_the_repository_being_resolved() {
    let server = health_server("acme/widgets").await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let mut ui = Mounted::mount_app(HealthHarness);
    ui.until("the panel", |h| h.contains("Resolve")).await;
    pick_next(SUB);
    ui.click(super::repo_picker::mark::RESOLVE);
    ui.until("the notice", |h| h.contains(&notice_html())).await;
    ui.click("use-enclosing-repository");
    ui.until("the notice gone", |h| !h.contains(&notice_html()))
        .await;
    assert_eq!(
        repo_path_posts(&server).await.last(),
        Some(&json!({ "repo": "acme/widgets", "path": ROOT, "project": "proj-7" })),
        "the root is saved for the repository being resolved"
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn resolve_never_offers_another_repositorys_root() {
    let server = health_server("acme/gauges").await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let mut ui = Mounted::mount_app(HealthHarness);
    ui.until("the panel", |h| h.contains("Resolve")).await;
    pick_next(SUB);
    ui.click(super::repo_picker::mark::RESOLVE);
    let html = ui
        .until("the notice", |h| {
            h.contains("This folder is inside the repository acme/gauges")
        })
        .await;
    assert!(
        !html.contains("Use acme/gauges instead"),
        "another repository's root is offered for acme/widgets: {html}"
    );
    assert_eq!(repo_path_posts(&server).await.len(), 1);
}

mod not_root;
mod notice;
