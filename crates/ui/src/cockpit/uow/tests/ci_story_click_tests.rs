//! Real-click test for the Create story control on a client engagement (#785, round 4). The real
//! panel is mounted over a stub server that answers the CI-rules route the way the server does on
//! a client engagement; the operator clicks, and the screen must show the owner's notice and the
//! stub must have seen exactly one request.

use dioxus::prelude::*;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;
use crate::delivery_notice::click_support::{escaped, posts, refusal_body, Mounted};
use crate::delivery_notice::{CTRL_CI_STORY_MECHANICAL, NOTICE};

const ROUTE: &str = "/api/onboard/ci-rules";

#[component]
fn CiStoryPage() -> Element {
    let rules = vec![CiRuleItem {
        id: "R-1".to_string(),
        title: "A mechanical rule".to_string(),
        enforcement: "mechanical".to_string(),
        linter: None,
    }];
    rsx! { CiRulesPanel { repos: vec!["acme/app".to_string()], rules } }
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_create_story_control_on_a_client_engagement_shows_the_notice_and_sends_one_request() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path(ROUTE))
        .respond_with(ResponseTemplate::new(409).set_body_json(refusal_body()))
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(CiStoryPage);
    page.pump(100).await;
    page.click(CTRL_CI_STORY_MECHANICAL);
    page.until("the notice", |h| h.contains(&escaped(NOTICE)))
        .await;
    let sent = posts(&server)
        .await
        .into_iter()
        .filter(|(p, _)| p == ROUTE)
        .count();
    assert_eq!(sent, 1);
}
