//! #1186, real-component click tests: the address row (`RepoAddress`) is mounted over a stub
//! server, typed into and clicked the way an operator does it.
//!
//! - A clone shows its stage while it runs and the repository joins the list when it ends.
//! - Every refusal shows the server's sentence under the input and adds nothing.
//! - With no workspace folder the screen offers one: nothing is saved until it is accepted.

use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::repo_address::{mark, RepoAddress};
use super::*;
use crate::click_harness::{pick_next, Mounted};

const URL: &str = "https://github.com/acme/portal";
const CLONED: &str = "/work/acme/portal";

#[component]
fn Harness() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    let repo = use_signal(String::new);
    let view = use_signal(|| CockpitView::Onboard);
    use_context_provider(|| view);
    // The row a link into Settings asks for, as the cockpit provides it (#1185).
    let focus = crate::credentials::CredentialFocus(use_signal(|| Option::<String>::None));
    use_context_provider(|| focus);
    let wanted = focus.0().unwrap_or_else(|| "nothing".to_string());
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();
    let said: Vec<String> = toasts.read().iter().map(|t| t.message.clone()).collect();
    rsx! {
        RepoAddress { repo, project: "proj-7".to_string() }
        p { id: "rows", "rows=[{repo}]" }
        if view() == CockpitView::Credentials {
            p { id: "settings-open", "settings-open, wanted: {wanted}" }
        }
        for t in said {
            p { class: "toast", "{t}" }
        }
    }
}

fn mount() -> Mounted {
    Mounted::mount_app(Harness)
}

async fn answer(server: &MockServer, verb: &str, at: &str, status: u16, body: serde_json::Value) {
    Mock::given(method(verb))
        .and(path(at))
        .respond_with(ResponseTemplate::new(status).set_body_json(body))
        .mount(server)
        .await;
}

/// The bodies posted to `at`, oldest first.
async fn posted(server: &MockServer, at: &str) -> Vec<serde_json::Value> {
    server
        .received_requests()
        .await
        .unwrap_or_default()
        .iter()
        .filter(|r| r.method.as_str() == "POST" && r.url.path() == at)
        .map(|r| serde_json::from_slice(&r.body).unwrap_or_default())
        .collect()
}

fn type_and_clone(ui: &Mounted) {
    ui.type_text(mark::INPUT, URL);
    ui.click(mark::CLONE);
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_clone_shows_its_stage_and_the_repository_joins_the_list_when_it_ends() {
    let server = MockServer::start().await;
    answer(
        &server,
        "POST",
        "/api/git/clone",
        200,
        json!({ "ok": true, "id": "clone-1", "repo": "acme/portal" }),
    )
    .await;
    // The first read finds it running; every later read finds it done.
    Mock::given(method("GET"))
        .and(path("/api/git/clone/clone-1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "state": "running", "repo": "acme/portal", "label": "Downloading the repository",
            "done": 3, "total": 9,
        })))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&server)
        .await;
    answer(
        &server,
        "GET",
        "/api/git/clone/clone-1",
        200,
        json!({
            "state": "done", "repo": "acme/portal", "path": CLONED, "branch": "main",
        }),
    )
    .await;
    answer(
        &server,
        "POST",
        "/api/repo-path",
        200,
        json!({ "ok": true }),
    )
    .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let mut ui = mount();
    type_and_clone(&ui);
    let html = ui
        .until("the stage and how far", |h| {
            h.contains("Downloading the repository (3 of 9)")
        })
        .await;
    assert!(
        html.contains("Cloning"),
        "the button says it is working: {html}"
    );
    let html = ui
        .until("the repository in the list", |h| {
            h.contains("rows=[acme/portal]")
        })
        .await;
    assert!(
        html.contains("Cloned acme/portal into /work/acme/portal."),
        "{html}"
    );
    assert!(
        !html.contains("clone-progress"),
        "the progress line stayed: {html}"
    );

    assert_eq!(
        posted(&server, "/api/git/clone").await,
        vec![json!({ "url": URL, "create_folder": false })]
    );
    assert_eq!(
        posted(&server, "/api/repo-path").await,
        vec![json!({ "repo": "acme/portal", "path": CLONED, "project": "proj-7" })],
        "the clone is linked for the open project, as a picked folder is"
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_refusal_shows_the_servers_sentence_under_the_input_and_adds_nothing() {
    let server = MockServer::start().await;
    answer(&server, "POST", "/api/git/clone", 400, json!({
        "ok": false, "code": "bad_address",
        "error": "Only https addresses can be added. Use the https address of the repository, for example https://github.com/acme/portal.",
    }))
    .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let mut ui = mount();
    ui.type_text(mark::INPUT, "http://github.com/acme/portal");
    ui.click(mark::CLONE);
    let html = ui
        .until("the sentence", |h| {
            h.contains("Only https addresses can be added.")
        })
        .await;

    assert!(html.contains(mark::ERROR), "{html}");
    assert!(html.contains("rows=[]"), "{html}");
    assert!(posted(&server, "/api/repo-path").await.is_empty());
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_clone_that_fails_shows_why_and_adds_nothing() {
    let server = MockServer::start().await;
    answer(
        &server,
        "POST",
        "/api/git/clone",
        200,
        json!({ "ok": true, "id": "clone-2", "repo": "acme/portal" }),
    )
    .await;
    answer(&server, "GET", "/api/git/clone/clone-2", 200, json!({
        "state": "failed", "repo": "acme/portal", "code": "no_token",
        "error": "GitHub would not show acme/portal without a token, and no GitHub token is saved. Add one in Settings, then add the repository again.",
    }))
    .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let mut ui = mount();
    type_and_clone(&ui);
    let html = ui
        .until("the reason", |h| h.contains("no GitHub token is saved"))
        .await;

    assert!(
        html.contains(mark::ERROR) && html.contains("rows=[]"),
        "{html}"
    );
    assert!(
        !html.contains("clone-progress"),
        "still showing progress: {html}"
    );
    assert!(posted(&server, "/api/repo-path").await.is_empty());

    // A missing token is fixed on the GitHub Token row: the sentence comes with a button that
    // opens Settings (a plain error with no new field to type into).
    assert!(html.contains(mark::OPEN_TOKEN_ROW), "{html}");
    assert!(html.contains("Go to the GitHub Token"), "{html}");
    assert!(!html.contains("settings-open"), "{html}");
    ui.click(mark::OPEN_TOKEN_ROW);
    let html = ui.until("Settings", |h| h.contains("settings-open")).await;
    assert!(
        html.contains("wanted: github_token"),
        "the button asks for the GitHub Token row: {html}"
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_failure_that_settings_cannot_fix_has_no_settings_button() {
    let server = MockServer::start().await;
    answer(
        &server,
        "POST",
        "/api/git/clone",
        200,
        json!({ "ok": true, "id": "clone-3", "repo": "acme/portal" }),
    )
    .await;
    answer(&server, "GET", "/api/git/clone/clone-3", 200, json!({
        "state": "failed", "repo": "acme/portal", "code": "network",
        "error": "The connection to GitHub failed, so nothing was cloned and nothing was changed. Check the network, then try again.",
    }))
    .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let mut ui = mount();
    type_and_clone(&ui);
    let html = ui
        .until("the reason", |h| {
            h.contains("The connection to GitHub failed")
        })
        .await;
    assert!(html.contains(mark::ERROR), "{html}");
    assert!(!html.contains(mark::OPEN_TOKEN_ROW), "{html}");
    // The sentence is drawn by the notice the folder picker uses, not by one of this row's own.
    assert!(html.contains("repo-path-notice"), "{html}");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn with_no_workspace_folder_the_suggestion_is_saved_only_when_it_is_accepted() {
    let server = MockServer::start().await;
    // The first start finds no workspace folder; the second (after the folder is accepted) runs.
    Mock::given(method("POST"))
        .and(path("/api/git/clone"))
        .respond_with(ResponseTemplate::new(409).set_body_json(json!({
            "ok": false, "code": "needs_folder",
            "error": "No workspace folder is set yet, so there is nowhere to put the repository. Use the suggested folder, or choose another one.",
            "suggested_folder": "/home/pat/Camerata/repos",
        })))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&server)
        .await;
    answer(
        &server,
        "POST",
        "/api/git/clone",
        200,
        json!({ "ok": true, "id": "clone-3", "repo": "acme/portal" }),
    )
    .await;
    answer(&server, "POST", "/api/settings/workspace", 200, json!({})).await;
    answer(&server, "GET", "/api/git/clone/clone-3", 200, json!({
        "state": "done", "repo": "acme/portal", "path": "/home/pat/Camerata/repos/acme/portal", "branch": "main",
    }))
    .await;
    answer(
        &server,
        "POST",
        "/api/repo-path",
        200,
        json!({ "ok": true }),
    )
    .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let mut ui = mount();
    type_and_clone(&ui);
    let html = ui
        .until("the offer", |h| h.contains("/home/pat/Camerata/repos"))
        .await;
    assert!(
        html.contains("Use this folder") && html.contains("Choose another folder"),
        "{html}"
    );
    // The sentence is drawn by the notice the folder picker uses, not by one of this row's own.
    assert!(html.contains("repo-path-notice"), "{html}");
    assert!(
        posted(&server, "/api/settings/workspace").await.is_empty(),
        "the suggestion was saved before it was accepted"
    );

    ui.click(mark::USE_SUGGESTED);
    ui.until("the repository in the list", |h| {
        h.contains("rows=[acme/portal]")
    })
    .await;
    assert_eq!(
        posted(&server, "/api/settings/workspace").await,
        vec![json!({ "path": "/home/pat/Camerata/repos" })]
    );
    assert_eq!(
        posted(&server, "/api/git/clone").await.last(),
        Some(&json!({ "url": URL, "create_folder": true })),
        "only the accepted folder is made"
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn choosing_another_folder_clones_into_it_and_saves_no_workspace_folder() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/git/clone"))
        .respond_with(ResponseTemplate::new(409).set_body_json(json!({
            "ok": false, "code": "needs_folder", "error": "No workspace folder is set yet.",
            "suggested_folder": null,
        })))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&server)
        .await;
    answer(
        &server,
        "POST",
        "/api/git/clone",
        200,
        json!({ "ok": true, "id": "clone-4", "repo": "acme/portal" }),
    )
    .await;
    answer(
        &server,
        "GET",
        "/api/git/clone/clone-4",
        200,
        json!({
            "state": "done", "repo": "acme/portal", "path": "/picked/acme/portal", "branch": "main",
        }),
    )
    .await;
    answer(
        &server,
        "POST",
        "/api/repo-path",
        200,
        json!({ "ok": true }),
    )
    .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let mut ui = mount();
    type_and_clone(&ui);
    let html = ui
        .until("the offer", |h| h.contains("Choose another folder"))
        .await;
    assert!(
        !html.contains("Use this folder"),
        "no suggestion, so no button for it: {html}"
    );
    pick_next("/picked");
    ui.click(mark::CHOOSE_OTHER);
    ui.until("the repository in the list", |h| {
        h.contains("rows=[acme/portal]")
    })
    .await;

    assert_eq!(
        posted(&server, "/api/git/clone").await.last(),
        Some(&json!({ "url": URL, "folder": "/picked", "create_folder": false }))
    );
    assert!(posted(&server, "/api/settings/workspace").await.is_empty());
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_clone_in_a_folder_another_project_uses_asks_before_it_changes_it() {
    let server = MockServer::start().await;
    answer(
        &server,
        "POST",
        "/api/git/clone",
        200,
        json!({ "ok": true, "id": "clone-5", "repo": "acme/portal" }),
    )
    .await;
    answer(
        &server,
        "GET",
        "/api/git/clone/clone-5",
        200,
        json!({
            "state": "done", "repo": "acme/portal", "path": CLONED, "branch": "main",
        }),
    )
    .await;
    Mock::given(method("POST"))
        .and(path("/api/repo-path"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "ok": false, "code": "confirm_change", "repo": "acme/portal",
            "message": "This changes the local folder of acme/portal for: Example Client Ltd Portal.",
        })))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&server)
        .await;
    answer(
        &server,
        "POST",
        "/api/repo-path",
        200,
        json!({ "ok": true }),
    )
    .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let mut ui = mount();
    type_and_clone(&ui);
    let html = ui
        .until("the question", |h| h.contains("Example Client Ltd Portal"))
        .await;
    assert!(html.contains("rows=[]"), "added before the answer: {html}");

    ui.click("change-for-all");
    ui.until("the repository in the list", |h| {
        h.contains("rows=[acme/portal]")
    })
    .await;
    let saves = posted(&server, "/api/repo-path").await;
    assert_eq!(
        saves.last(),
        Some(
            &json!({ "repo": "acme/portal", "path": CLONED, "project": "proj-7", "confirm": true })
        )
    );
}

/// Enter in the field starts the clone as the button does, and not while the field is empty.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn enter_starts_the_clone_and_not_on_an_empty_field() {
    let server = MockServer::start().await;
    answer(
        &server,
        "POST",
        "/api/git/clone",
        400,
        json!({ "ok": false, "code": "bad_address", "error": "The address is no repository." }),
    )
    .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut ui = mount();
    ui.send_nth("keydown", 0, "Enter");
    ui.pump(100).await;
    ui.type_text(mark::INPUT, URL);
    ui.send_nth("keydown", 0, "a");
    ui.pump(100).await;
    assert!(posted(&server, "/api/git/clone").await.is_empty());
    ui.send_nth("keydown", 0, "Enter");
    ui.until("the answer", |h| {
        h.contains("The address is no repository.")
    })
    .await;
    assert_eq!(posted(&server, "/api/git/clone").await.len(), 1);
}
