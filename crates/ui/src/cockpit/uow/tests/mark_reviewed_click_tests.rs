//! Real-click tests for the button that marks a finished run reviewed (#1108, Tier 3 of
//! docs/UI_TESTING.md): the real provenance panel is mounted over a stub server, the button is
//! clicked and the page is read. The operator's action is "review", never "sign off" (#1107).

use dioxus::prelude::*;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use crate::cockpit::live_run::{RunProvenancePanel, CTRL_MARK_REVIEWED, CTRL_REVIEW_WAIVER};
use crate::delivery_notice::click_support::{posts, Mounted, ToastList};

const ROUTE: &str = "/api/runs/run-1/sign-off";

#[component]
fn ProvenancePage() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    let uow_refresh = use_signal(|| 0u32);
    rsx! {
        RunProvenancePanel { run_id: "run-1".to_string(), uow_refresh }
        ToastList {}
    }
}

fn no_old_word(html: &str) {
    let lower = html.to_lowercase();
    for word in [
        "sign off",
        "sign-off<",
        "signed off",
        "signing off",
        "signs off",
    ] {
        assert!(!lower.contains(word), "\"{word}\" is on the page: {html}");
    }
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn mark_reviewed_says_the_run_is_marked_reviewed() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path(ROUTE))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(serde_json::json!({ "story_id": "S-1" })),
        )
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(ProvenancePage);
    let html = page
        .until("the Mark reviewed button", |h| h.contains("Mark reviewed<"))
        .await;
    no_old_word(&html);

    page.click(CTRL_MARK_REVIEWED);
    let html = page
        .until("the toast", |h| h.contains("Run marked reviewed."))
        .await;
    assert!(html.contains("✓ Reviewed"), "{html}");
    no_old_word(&html);
    let sent: Vec<String> = posts(&server).await.into_iter().map(|(p, _)| p).collect();
    assert_eq!(
        sent,
        vec![ROUTE.to_string()],
        "one request, to the old route"
    );
}

/// A Critical finding holds the run back until a reason is typed; the button then says that it
/// marks the run reviewed with a waiver.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_critical_finding_asks_for_a_waiver_in_the_same_words() {
    let server = MockServer::start().await;
    // No reason in the body: the fallback sentence of the app is shown.
    Mock::given(method("POST"))
        .and(path(ROUTE))
        .respond_with(ResponseTemplate::new(409).set_body_json(serde_json::json!({})))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path(ROUTE))
        .respond_with(ResponseTemplate::new(500))
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(ProvenancePage);
    page.until("the button", |h| h.contains("btn-run")).await;
    page.click(CTRL_MARK_REVIEWED);
    let html = page
        .until("the waiver button", |h| {
            h.contains("Mark reviewed with waiver")
        })
        .await;
    no_old_word(&html);

    page.input(CTRL_REVIEW_WAIVER, "The endpoint is not deployed.");
    page.pump(100).await;
    page.click(CTRL_MARK_REVIEWED);
    let html = page
        .until("the failure", |h| {
            h.contains("Could not mark the run reviewed.")
        })
        .await;
    no_old_word(&html);
    let sent = posts(&server).await;
    assert_eq!(sent.len(), 2, "{sent:?}");
    assert_eq!(sent[1].1["waive_reason"], "The endpoint is not deployed.");
}
