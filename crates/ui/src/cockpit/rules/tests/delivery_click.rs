//! Real-click test for Open governance PR on a client engagement (#785, round 3). The real
//! proposed-rules table is mounted over a stub server whose active project is a client
//! engagement, the button is clicked (it stays enabled there, so it can explain itself) and the
//! assertions read what the operator is told and the requests that went out.

use dioxus::prelude::*;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;
use crate::delivery_notice::click_support::{escaped, posts, refusal_body, Mounted, ToastList};
use crate::delivery_notice::NOTICE;

#[component]
fn RulesPage() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    use_context_provider(|| Signal::new(std::collections::HashMap::<String, String>::new()));
    use_context_provider(|| Signal::new("me/api".to_string()));
    use_context_provider(|| Signal::new(std::collections::HashMap::<String, Vec<String>>::new()));
    use_context_provider(|| Signal::new(true));
    use_context_provider(|| Signal::new(Option::<ProposedRuleView>::None));
    use_context_provider(|| Signal::new(0usize));
    rsx! {
        ProposedRulesTable {
            rules: Vec::<ProposedRuleView>::new(),
            view_repo: "me/api".to_string(),
            findings: Vec::<FindingView>::new(),
            on_audit: move |_| {},
            auditing: false,
        }
        ToastList {}
    }
}

async fn stub(client_engagement: bool, answer: ResponseTemplate) -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/projects/active"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "id": "proj-1", "name": "Acme", "repos": ["me/api"],
            "client_engagement": client_engagement,
        })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/onboard/open-pr"))
        .respond_with(answer)
        .mount(&server)
        .await;
    server
}

fn button_tag(html: &str) -> String {
    let at = html
        .find("data-control=\"open-governance-pr\"")
        .unwrap_or_else(|| panic!("no Open governance PR button: {html}"));
    let start = html[..at].rfind("<button").expect("a button");
    let end = html[at..].find('>').expect("a tag end") + at;
    html[start..=end].to_string()
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn open_governance_pr_on_a_client_engagement_stays_enabled_and_shows_the_notice() {
    let server = stub(
        true,
        ResponseTemplate::new(409).set_body_json(refusal_body()),
    )
    .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(RulesPage);
    page.until("the button, enabled", |h| {
        h.contains("open-governance-pr") && !button_tag(h).contains("disabled")
    })
    .await;
    page.click("open-governance-pr");
    let html = page
        .until("the notice", |h| h.contains(&escaped(NOTICE)))
        .await;
    assert!(!html.contains("needs PR write"), "{html}");
    let sent: Vec<_> = posts(&server)
        .await
        .into_iter()
        .filter(|(p, _)| p == "/api/onboard/open-pr")
        .collect();
    assert_eq!(sent.len(), 1, "one request");
    assert_eq!(sent[0].1["repos"], serde_json::json!(["me/api"]));
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn open_governance_pr_on_an_internal_project_waits_for_an_apply() {
    let server = stub(false, ResponseTemplate::new(200)).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(RulesPage);
    page.pump(400).await;
    assert!(
        button_tag(&page.html()).contains("disabled"),
        "an internal project still has to apply first"
    );
}
