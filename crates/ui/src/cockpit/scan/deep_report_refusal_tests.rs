//! #924, PR 969 round 1: the deep report panel shows the server's refusal. The route answers 422
//! `{ok:false, gate:"key_values", message, problems}` when the report holds a key value the run's
//! secret search found; the panel is mounted over a stub server and clicked the way an operator
//! clicks it, and the server's sentence reaches the screen, with no report modal.

use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;
use crate::click_harness::Mounted;

/// The refusal as the route words it (`KeyValueRefusal`'s display), made up for the test.
const REFUSAL: &str =
    "camerata-deep-report-INTERNAL.md was not written: line 3 holds the wallet private key the \
     secret search found at acme/chain-donations: src/signer.ts, line 1; no file may ship a key \
     value the search found (value-aware seal sweep)";

#[component]
fn Harness() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();
    let said: Vec<String> = toasts.read().iter().map(|t| t.message.clone()).collect();
    rsx! {
        DeepReportExportPanel { project_id: "proj-7".to_string(), soc2_enabled: false }
        for t in said {
            p { class: "toast", "{t}" }
        }
    }
}

async fn route(server: &MockServer, body: ResponseTemplate) {
    Mock::given(method("GET"))
        .and(path("/api/projects/proj-7/deep-report"))
        .respond_with(body)
        .mount(server)
        .await;
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_refused_deep_report_shows_the_servers_sentence_and_no_report() {
    let server = MockServer::start().await;
    route(
        &server,
        ResponseTemplate::new(422).set_body_json(json!({
            "ok": false,
            "gate": "key_values",
            "message": REFUSAL,
            "problems": [{ "file": "camerata-deep-report-INTERNAL.md", "location": "line 3", "message": "holds a found key value" }],
        })),
    )
    .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let mut ui = Mounted::mount_app(Harness);
    ui.click("export-deep-report");
    let html = ui
        .until("the refusal sentence on screen", |h| h.contains(REFUSAL))
        .await;
    assert!(
        !html.contains("deep-export-modal"),
        "no report opened: {html}"
    );
    assert!(
        html.contains(">Export deep report (Markdown)<"),
        "the button is back: {html}"
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_deep_report_that_passes_opens_in_the_modal() {
    let server = MockServer::start().await;
    route(
        &server,
        ResponseTemplate::new(200).set_body_string("# Deep security review report\n\nAll clear.\n"),
    )
    .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let mut ui = Mounted::mount_app(Harness);
    ui.click("export-deep-report");
    let html = ui
        .until("the report modal", |h| h.contains("deep-export-modal"))
        .await;
    assert!(html.contains("All clear."), "{html}");
    assert!(
        html.contains("Deep security review report (internal working notes)"),
        "the viewer is titled with the tier's name (PO ruling on #487): {html}"
    );
    assert!(!html.contains("class=\"toast\""), "no error said: {html}");
}
