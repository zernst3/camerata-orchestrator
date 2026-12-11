//! #834, real-component click tests on the repo health panel (`RepoHealthPanel`): a local folder
//! saved before #788 that is inside its repository, not its root, shows as needing attention with
//! the root named, and **Resolve…** to the root goes through the #788 rules: a change another
//! project would see waits for **Change for all**.

use super::*;

/// What the server answers for the saved subfolder (`code: not_repo_root`, the root named).
fn not_root_row() -> serde_json::Value {
    json!({
        "repo": "acme/widgets", "path": SUB, "resolved": false,
        "code": "not_repo_root", "root": ROOT,
        "reason": format!(
            "the saved folder {SUB} is inside the repository at {ROOT}, not its root. Resolve it to {ROOT}."
        ),
    })
}

/// The row text the panel draws for it.
const ROW_TEXT: &str = "The saved folder /work/acme-widgets/src/api is inside the repository at \
     /work/acme-widgets, not its root. Click Resolve\u{2026} and pick /work/acme-widgets.";

/// A stub where `acme/widgets` has its `src/api` folder saved in project `proj-7`, and saving the
/// root changes the folder another project reads.
async fn not_root_server() -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/projects/proj-7/repo-health"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({ "ok": true, "repos": [not_root_row()] })),
        )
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
        .and(body_json(json!({
            "repo": "acme/widgets", "path": ROOT, "project": "proj-7", "confirm": true,
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "ok": true })))
        .mount(&server)
        .await;
    server
}

async fn health_reads(server: &MockServer) -> usize {
    server
        .received_requests()
        .await
        .unwrap_or_default()
        .iter()
        .filter(|r| r.url.path() == "/api/projects/proj-7/repo-health")
        .count()
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_saved_subfolder_shows_as_needing_attention_with_the_root_named() {
    let server = not_root_server().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let mut ui = Mounted::mount_app(HealthHarness);
    let html = ui
        .until("the row naming the root", |h| h.contains(ROW_TEXT))
        .await;
    assert!(
        html.contains("repo-health-not-root"),
        "the row is marked as a folder that is not the root: {html}"
    );
    assert!(
        html.contains("1 repo path(s) need resolving"),
        "the saved subfolder counts as needing attention: {html}"
    );
    assert!(
        html.contains(
            "A folder saved before Camerata checked for this is inside its repository, not at \
             its root. An inspection refuses it until it is resolved."
        ),
        "the panel says why: {html}"
    );
    assert!(
        html.contains("Resolve\u{2026}"),
        "Resolve… is offered: {html}"
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn resolve_to_the_root_asks_first_and_change_for_all_saves_it() {
    let server = not_root_server().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let mut ui = Mounted::mount_app(HealthHarness);
    ui.until("the row naming the root", |h| h.contains(ROW_TEXT))
        .await;
    pick_next(ROOT);
    ui.click(super::repo_picker::mark::RESOLVE);
    ui.until("the confirm", |h| h.contains("Change for all"))
        .await;
    assert_eq!(
        repo_path_posts(&server).await,
        vec![json!({ "repo": "acme/widgets", "path": ROOT, "project": "proj-7" })],
        "the root is asked for, unconfirmed"
    );
    let reads = health_reads(&server).await;

    ui.click("change-for-all");
    ui.until("the confirm gone", |h| !h.contains("Change for all"))
        .await;
    assert_eq!(
        repo_path_posts(&server).await.last(),
        Some(&json!({
            "repo": "acme/widgets", "path": ROOT, "project": "proj-7", "confirm": true,
        })),
        "Change for all saves the root with the operator's confirm"
    );
    ui.pump(200).await;
    assert!(
        health_reads(&server).await > reads,
        "the panel reads the health again after the save"
    );
}
