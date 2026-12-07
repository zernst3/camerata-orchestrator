//! #788 round 2: the onboarding picker sends the open project; a folder the rule could not check
//! is refused under the picker (not a toast with two leads); **Change for all** and **Cancel** on
//! **Resolve…**; and one round trip at a time, so a double click sends one save.

use super::*;

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_onboarding_save_carries_the_open_project() {
    let server = MockServer::start().await;
    detect(&server, ROOT, found(None)).await;
    Mock::given(method("POST"))
        .and(path("/api/repo-path"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "ok": true })))
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let mut ui = mount();
    pick_next(ROOT);
    ui.click("browse-repo-folder");
    ui.until("the row added", |h| h.contains("rows=[acme/widgets]"))
        .await;
    let posts = repo_path_posts(&server).await;
    assert_eq!(
        posts.first().map(|p| &p["project"]),
        Some(&json!("proj-7")),
        "the save names the open project, so the confirm leaves it out: {posts:?}"
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_folder_the_rule_could_not_check_is_refused_under_the_picker() {
    let why = "This folder can't be used: could not tell which repository /work/acme-broken belongs to (no gitdir).";
    let server = MockServer::start().await;
    detect(
        &server,
        "/work/acme-broken",
        json!({ "ok": false, "code": "repo_path_unchecked", "message": why }),
    )
    .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let mut ui = mount();
    pick_next("/work/acme-broken");
    ui.click("browse-repo-folder");
    let html = ui
        .until("the refusal under the picker", |h| {
            h.contains("repo-path-refused")
        })
        .await;
    assert!(html.contains(&why.replace('\'', "&#39;")), "{html}");
    assert!(
        !html.contains("Couldn&#39;t read that folder"),
        "the refusal is not a second toast: {html}"
    );
    assert!(!html.contains(".."), "a double period: {html}");
    assert!(html.contains("rows=[]"), "{html}");
    assert!(repo_path_posts(&server).await.is_empty());
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_double_click_on_change_for_all_sends_one_save() {
    let server = confirm_server().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let mut ui = mount();
    pick_next(ROOT);
    ui.click("browse-repo-folder");
    ui.until("the confirm", |h| h.contains("Change for all"))
        .await;
    ui.click("change-for-all");
    ui.click("change-for-all");
    ui.until("the row added", |h| h.contains("rows=[acme/widgets]"))
        .await;
    ui.pump(200).await;
    let confirmed = repo_path_posts(&server)
        .await
        .into_iter()
        .filter(|p| p["confirm"] == true)
        .count();
    assert_eq!(confirmed, 1, "a double click sent two saves");
}

// ── **Resolve…**: **Change for all** and **Cancel** ─────────────────────────────────────────

/// `acme/widgets` needs resolving in `proj-7`; saving [`ROOT`] for it asks first, and the
/// confirmed save is taken.
async fn resolve_confirm_server() -> MockServer {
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
async fn change_for_all_on_resolve_saves_with_the_operators_confirm() {
    let server = resolve_confirm_server().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let mut ui = Mounted::mount_app(HealthHarness);
    ui.until("the panel", |h| h.contains("Resolve")).await;
    pick_next(ROOT);
    ui.click(super::super::repo_picker::mark::RESOLVE);
    ui.until("the confirm", |h| {
        h.contains("This changes the local folder of acme/widgets for: Example Client Ltd Portal.")
    })
    .await;
    ui.click("change-for-all");
    ui.until("the confirm gone", |h| !h.contains("Change for all"))
        .await;
    assert_eq!(
        repo_path_posts(&server).await,
        vec![
            json!({ "repo": "acme/widgets", "path": ROOT, "project": "proj-7" }),
            json!({ "repo": "acme/widgets", "path": ROOT, "project": "proj-7", "confirm": true }),
        ]
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn cancel_on_resolve_changes_nothing() {
    let server = resolve_confirm_server().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let mut ui = Mounted::mount_app(HealthHarness);
    ui.until("the panel", |h| h.contains("Resolve")).await;
    pick_next(ROOT);
    ui.click(super::super::repo_picker::mark::RESOLVE);
    ui.until("the confirm", |h| h.contains("Change for all"))
        .await;
    ui.click("cancel-change");
    ui.until("the confirm gone", |h| !h.contains("Change for all"))
        .await;
    assert_eq!(
        repo_path_posts(&server).await.len(),
        1,
        "Cancel sent a save"
    );
}

const SWITCH: &str = "switch-project";

/// The picker with a switchable open project: `switch-project` opens `proj-8`.
#[component]
fn SwitchHarness() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    let repo = use_signal(String::new);
    let mut open = use_signal(|| "proj-7".to_string());
    rsx! {
        RepoPicker { repo, project: open() }
        button { "data-control": SWITCH, onclick: move |_| open.set("proj-8".to_string()), "Switch" }
        p { id: "rows", "rows=[{repo}]" }
    }
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_confirm_shown_before_a_project_switch_is_dropped() {
    let server = confirm_server().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let mut ui = Mounted::mount_app(SwitchHarness);
    pick_next(ROOT);
    ui.click("browse-repo-folder");
    ui.until("the confirm", |h| h.contains("Change for all"))
        .await;

    ui.click(SWITCH);
    let html = ui
        .until("the confirm dropped", |h| !h.contains("Change for all"))
        .await;
    assert!(html.contains("rows=[]"), "{html}");
    // Nothing was sent for the new project: only the first, unconfirmed save exists.
    assert_eq!(repo_path_posts(&server).await.len(), 1);
}
