//! #788 round 2, real-component click tests on the readiness gate's modal (`ResolveModal`): the
//! **Select existing clone…** link asks before it changes a folder another project uses, the way
//! **Resolve…** and the onboarding picker do. **Cancel** changes nothing; **Change for all**
//! re-sends the link with the operator's confirm.

use serde_json::json;
use wiremock::matchers::{body_json, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;
use crate::click_harness::{pick_next, Mounted};

const CLONE: &str = "/work/elsewhere/acme-widgets";
const LINK: &str = "/api/projects/proj-7/repos/acme%2Fwidgets/link";
const CONFIRM: &str =
    "This changes the local folder of acme/widgets for: Example Client Ltd Portal.";

/// The modal for `proj-7` with `acme/widgets` unresolved; `linked=<n>` counts its `on_resolved`.
#[component]
fn Harness() -> Element {
    let mut linked = use_signal(|| 0u32);
    rsx! {
        ResolveModal {
            project_id: "proj-7".to_string(),
            readiness: Readiness {
                state: ProjectReadiness::Unlinked,
                repos: vec![RepoResolution {
                    repo: "acme/widgets".to_string(),
                    resolved: false,
                    path: "/work/unplugged/acme-widgets".to_string(),
                    reason: "the folder is not there".to_string(),
                    source_deleted: false,
                    deleted_at: None,
                    root: None,
                }],
            },
            on_resolved: move |_| linked += 1,
            on_close: move |_| {},
        }
        p { id: "linked", "linked={linked}" }
    }
}

/// The server: an unconfirmed link of [`CLONE`] needs the confirm; a confirmed one links.
async fn link_server() -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path(LINK))
        .and(body_json(json!({ "path": CLONE })))
        .respond_with(ResponseTemplate::new(409).set_body_json(json!({
            "ok": false, "code": "confirm_change", "repo": "acme/widgets",
            "projects": ["Example Client Ltd Portal"],
            "message": CONFIRM, "error": CONFIRM,
        })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path(LINK))
        .and(body_json(json!({ "path": CLONE, "confirm": true })))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({ "ok": true, "readiness": "ready" })),
        )
        .mount(&server)
        .await;
    server
}

async fn link_posts(server: &MockServer) -> Vec<serde_json::Value> {
    server
        .received_requests()
        .await
        .unwrap_or_default()
        .iter()
        .filter(|r| r.url.path() == LINK)
        .map(|r| serde_json::from_slice(&r.body).unwrap_or_default())
        .collect()
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn select_existing_asks_first_and_cancel_links_nothing() {
    let server = link_server().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let mut ui = Mounted::mount_app(Harness);
    pick_next(CLONE);
    ui.click(SELECT_EXISTING);
    let html = ui
        .until("the confirm in the modal", |h| h.contains(CONFIRM))
        .await;
    assert!(html.contains("Change for all"), "{html}");
    assert!(html.contains("Cancel"), "{html}");
    assert!(
        !html.contains("readiness-repo-error"),
        "the confirm is not an error: {html}"
    );
    assert!(html.contains("linked=0"), "{html}");

    ui.click("cancel-change");
    let html = ui.until("the confirm gone", |h| !h.contains(CONFIRM)).await;
    assert!(html.contains("linked=0"), "Cancel linked: {html}");
    assert!(
        html.contains("Select existing clone"),
        "the modal stays open: {html}"
    );
    assert_eq!(
        link_posts(&server).await,
        vec![json!({ "path": CLONE })],
        "Cancel sent another link"
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn change_for_all_links_with_the_operators_confirm() {
    let server = link_server().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let mut ui = Mounted::mount_app(Harness);
    pick_next(CLONE);
    ui.click(SELECT_EXISTING);
    ui.until("the confirm", |h| h.contains(CONFIRM)).await;
    ui.click("change-for-all");
    ui.until("the link made", |h| h.contains("linked=1")).await;
    assert_eq!(
        link_posts(&server).await,
        vec![
            json!({ "path": CLONE }),
            json!({ "path": CLONE, "confirm": true })
        ]
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_link_client_reads_a_confirm_as_a_confirm() {
    let server = link_server().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    assert!(matches!(
        link_repo(&AppFolder::default(), "proj-7", "acme/widgets", CLONE, false).await,
        LinkOutcome::Confirm(text) if text == CONFIRM
    ));
}
