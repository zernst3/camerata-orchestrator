//! Choosing the branch to inspect on the Workspace card works while writing to git is switched
//! off, and no control that writes is drawn beside it.

use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;
use crate::click_harness::Mounted;

const CHECKOUT: &str = "/api/projects/proj-7/git/checkout";

fn page() -> Element {
    crate::features::provide_only(&[]);
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    rsx! { GitPanel { repo: "acme/app".to_string(), project_id: "proj-7".to_string() } }
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_click_on_a_branch_switches_to_it_while_writing_to_git_is_off() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/projects/proj-7/git/branches"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "ok": true, "current": "main", "branches": ["main", "release"],
        })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path(CHECKOUT))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({ "ok": true, "branch": "release" })),
        )
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let mut ui = Mounted::mount_app(page);
    let html = ui
        .until("the branches", |h| h.contains("branch-release"))
        .await;
    for write in ["New branch", "Commit message", "Push"] {
        assert!(!html.contains(write), "{write} is drawn: {html}");
    }
    ui.click("branch-release");
    ui.pump(300).await;

    let sent: Vec<serde_json::Value> = server
        .received_requests()
        .await
        .unwrap_or_default()
        .iter()
        .filter(|r| r.url.path() == CHECKOUT)
        .map(|r| serde_json::from_slice(&r.body).expect("json"))
        .collect();
    assert_eq!(
        sent,
        [json!({ "repo": "acme/app", "branch": "release", "create": false })]
    );
}
