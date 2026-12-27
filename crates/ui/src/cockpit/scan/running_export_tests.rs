//! While an export runs the panel says what it is doing and how far it is, and the export goes on
//! when the reviewer leaves the screen (#1715).

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::Duration;

use camerata_api_types::export_progress::{ExportProgress, ExportStep};
use camerata_api_types::review_view::ExportGateView;
use camerata_ui_core::export_progress::MAY_LEAVE;
use dioxus::prelude::*;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::{AuditReportExportPanel, Exports, EXPORT_CONTROL};
use crate::click_harness::Mounted;

const REFUSAL: &str = "The package was not released: 3 rows of 2 files disagree.";
const PROGRESS: &str = "Checking the package, 6 of 14";

thread_local! {
    static ON_SCREEN: RefCell<Option<Signal<bool>>> = const { RefCell::new(None) };
}

/// The app, with the panel on the screen or another screen in its place.
fn app() -> Element {
    let toasts = use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    use_context_provider(Exports::default);
    let on_screen = use_signal(|| true);
    ON_SCREEN.set(Some(on_screen));
    rsx! {
        if on_screen() {
            Screen {}
        } else {
            p { "Another screen" }
        }
        for toast in toasts.read().iter() {
            p { class: "toast-text", "{toast.message}" }
        }
    }
}

/// The decisions belong to the screen, as in the app: they go with it.
#[component]
fn Screen() -> Element {
    let dispositions = use_signal(HashMap::new);
    rsx! {
        AuditReportExportPanel { project_id: "p1".to_string(), dispositions }
    }
}

fn show(page: &mut Mounted, is_on: bool) {
    let mut on_screen = ON_SCREEN.take().expect("the app drew");
    ON_SCREEN.set(Some(on_screen));
    page.vdom.in_scope(ScopeId::APP, || on_screen.set(is_on));
}

/// A server that takes `takes` to refuse an export, and says meanwhile where it is.
async fn server(takes: Duration) -> MockServer {
    let server = MockServer::start().await;
    let get = |at: &'static str| Mock::given(method("GET")).and(path(at));
    get("/api/projects/p1/review/export-gate")
        .respond_with(ResponseTemplate::new(200).set_body_json(ExportGateView::default()))
        .mount(&server)
        .await;
    get("/api/projects/p1/product-export/progress")
        .respond_with(ResponseTemplate::new(200).set_body_json(ExportProgress {
            step: ExportStep::CheckingPackage,
            done: 6,
            of: 14,
        }))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/projects/p1/product-export"))
        .respond_with(
            ResponseTemplate::new(422)
                .set_delay(takes)
                .set_body_json(serde_json::json!({ "ok": false, "message": REFUSAL })),
        )
        .mount(&server)
        .await;
    server
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_export_says_how_far_it_is_and_goes_on_when_the_screen_is_left() {
    let server = server(Duration::from_millis(2_500)).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount_app(app);
    let html = page
        .until("the export button", |h| h.contains(EXPORT_CONTROL))
        .await;
    assert!(
        !html.contains("export-progress"),
        "nothing runs yet: {html}"
    );
    page.pump(200).await;
    page.click(EXPORT_CONTROL);
    let html = page.until("how far it is", |h| h.contains(PROGRESS)).await;
    assert!(html.contains(MAY_LEAVE), "{html}");
    assert!(html.contains("Exporting"), "{html}");

    show(&mut page, false);
    page.until("the other screen", |h| h.contains("Another screen"))
        .await;
    show(&mut page, true);
    page.until("the same export, back on the screen", |h| {
        h.contains(PROGRESS)
    })
    .await;

    show(&mut page, false);
    let html = page
        .until("the word that it was refused", |h| {
            h.contains(camerata_ui_core::export_panel::REFUSED_TOAST)
        })
        .await;
    assert!(html.contains("Another screen"), "{html}");
    show(&mut page, true);
    let html = page.until("the reason", |h| h.contains(REFUSAL)).await;
    assert!(!html.contains(PROGRESS), "it is over: {html}");

    let requests = server.received_requests().await.unwrap_or_default();
    let exports = requests.iter().filter(|r| r.method.as_str() == "POST");
    assert_eq!(exports.count(), 1, "one export, whatever was on the screen");
}
