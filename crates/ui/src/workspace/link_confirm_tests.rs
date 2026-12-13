//! #788 round 3, real-component click tests on the Workspace card (`RepoCard`): **Link to this
//! folder…** asks before it changes a folder another project uses. **Cancel** sends nothing more;
//! **Change for all** posts the link with the operator's confirm exactly once.

use serde_json::json;
use wiremock::matchers::{body_json, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;
use crate::click_harness::{pick_next, Mounted};
use crate::cockpit::scan::repo_picker::mark;

const CLONE: &str = "/work/elsewhere/acme-widgets";
const LINK: &str = "/api/projects/proj-7/repos/acme%2Fwidgets/link";
const CONFIRM: &str =
    "This changes the local folder of acme/widgets for: Example Client Ltd Portal.";

/// The card of `proj-7`'s `acme/widgets`, not cloned; `linked=<n>` counts its `on_linked`.
#[component]
fn Harness() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    let mut linked = use_signal(|| 0u32);
    rsx! {
        RepoCard {
            repo: "acme/widgets".to_string(),
            project_id: "proj-7".to_string(),
            status: Some(RepoCheckout {
                repo: "acme/widgets".to_string(),
                cloned: false,
                path: "/work/unplugged/acme-widgets".to_string(),
                branch: None,
                dirty: false,
                detail: "not cloned yet".to_string(),
                source: None,
            }),
            on_linked: move |_| linked += 1,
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
async fn the_card_asks_first_and_cancel_sends_nothing_more() {
    let server = link_server().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let mut ui = Mounted::mount_app(Harness);
    pick_next(CLONE);
    ui.click(mark::LINK_FOLDER);
    let html = ui
        .until("the confirm on the card", |h| h.contains(CONFIRM))
        .await;
    assert!(html.contains("Change for all"), "{html}");
    assert!(html.contains("Cancel"), "{html}");
    assert!(html.contains("linked=0"), "{html}");

    ui.click(mark::CANCEL);
    let html = ui.until("the confirm gone", |h| !h.contains(CONFIRM)).await;
    ui.pump(300).await;
    assert!(html.contains("linked=0"), "Cancel linked: {html}");
    assert_eq!(
        link_posts(&server).await,
        vec![json!({ "path": CLONE })],
        "Cancel sent another link"
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn change_for_all_on_the_card_posts_the_confirm_once() {
    let server = link_server().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let mut ui = Mounted::mount_app(Harness);
    pick_next(CLONE);
    ui.click(mark::LINK_FOLDER);
    ui.until("the confirm", |h| h.contains(CONFIRM)).await;
    // A double click: the second is ignored while the first link is in flight.
    ui.click(mark::CHANGE_FOR_ALL);
    ui.click(mark::CHANGE_FOR_ALL);
    ui.until("the link made", |h| h.contains("linked=1")).await;
    ui.pump(300).await;
    assert_eq!(
        link_posts(&server).await,
        vec![
            json!({ "path": CLONE }),
            json!({ "path": CLONE, "confirm": true })
        ],
        "Change for all must post confirm: true exactly once"
    );
}
