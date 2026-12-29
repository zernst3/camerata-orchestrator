//! While an export runs the panel says what it is doing and how far it is, and the export goes on
//! when the reviewer leaves the screen (#1715). What it says is of the inspection it exports, and
//! never stands under another one.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use camerata_api_types::export_progress::{ExportProgress, ExportStep, InspectionExports};
use camerata_api_types::review_view::ExportGateView;
use camerata_ui::platform::Script;
use camerata_ui_core::export_progress::MAY_LEAVE;
use dioxus::prelude::*;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

use super::package_place::SAVE_HERE;
use super::{
    AuditReportExportPanel, Exports, InspectionSignal, EXPORT_CONTROL, PREPARED_BY,
    SUMMARY_OVERRIDE,
};
use crate::click_harness::{dialog, Mounted};
use crate::cockpit::review_shell::OpenInspection;
use crate::cockpit::tree::ShellRefresh;

const REFUSAL: &str = "The package was not released: 3 rows of 2 files disagree.";
const PROGRESS: &str = "Checking the package, 6 of 14";

/// What the test changes of the app: whether the panel is on the screen, the saved inspection that
/// is opened, how often the gate was asked to be read again, and the results the screen shows.
#[derive(Clone, Copy)]
struct Set {
    on_screen: Signal<bool>,
    opened: Signal<Option<String>>,
    refresh: Signal<u32>,
    results: InspectionSignal,
}

thread_local! {
    static SET: RefCell<Option<Set>> = const { RefCell::new(None) };
}

/// The app, with the panel on the screen or another screen in its place.
fn app() -> Element {
    let toasts = use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    use_context_provider(Exports::default);
    let on_screen = use_signal(|| true);
    let opened = use_signal(|| None);
    let refresh = use_signal(|| 0);
    let results = InspectionSignal(use_signal(|| None));
    use_context_provider(|| OpenInspection(opened));
    use_context_provider(|| ShellRefresh(refresh));
    use_context_provider(|| results);
    SET.set(Some(Set {
        on_screen,
        opened,
        refresh,
        results,
    }));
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

/// Change the app as a press somewhere else in it does.
fn change(page: &mut Mounted, change: impl FnOnce(&mut Set)) {
    let mut set = SET.with_borrow(|set| set.expect("the app drew"));
    page.vdom.in_scope(ScopeId::APP, || change(&mut set));
}

fn show(page: &mut Mounted, is_on: bool) {
    change(page, |set| set.on_screen.set(is_on));
}

/// How often the gate was asked to be read again.
fn rereads(page: &mut Mounted) -> u32 {
    let mut asked = 0;
    change(page, |set| asked = *set.refresh.peek());
    asked
}

/// The server's side of one project: which inspection is the latest, and the one whose export it
/// was asked for, under the name the app gave it.
#[derive(Clone)]
struct Exporting {
    latest: Arc<Mutex<&'static str>>,
    exported: Arc<Mutex<Option<(String, String)>>>,
}

fn asked(request: &Request, what: &str) -> Option<String> {
    let mut asked = request.url.query_pairs();
    asked.find(|(k, _)| k == what).map(|(_, v)| v.into_owned())
}

impl Exporting {
    fn latest(&self) -> String {
        self.latest.lock().expect("the latest").to_string()
    }

    /// Where the export is. It answers for the inspection asked about, and for a name only when it
    /// is the export's own.
    fn progress(&self, request: &Request) -> ResponseTemplate {
        let inspection = asked(request, "inspection").unwrap_or_else(|| self.latest());
        let exported = self.exported.lock().expect("the export");
        let is_it = exported.as_ref().is_some_and(|(of, name)| {
            *of == inspection && asked(request, "export").is_none_or(|n| n == *name)
        });
        ResponseTemplate::new(200).set_body_json(InspectionExports {
            running: is_it.then_some(ExportProgress {
                step: ExportStep::CheckingPackage,
                done: 6,
                of: 14,
            }),
            inspection: Some(inspection),
        })
    }

    /// The export, refused after `takes`.
    fn refuse(&self, request: &Request, takes: Duration) -> ResponseTemplate {
        let inspection = asked(request, "inspection").unwrap_or_else(|| self.latest());
        let name = asked(request, "export").expect("the export has a name");
        *self.exported.lock().expect("the export") = Some((inspection, name));
        ResponseTemplate::new(422)
            .set_delay(takes)
            .set_body_json(serde_json::json!({ "ok": false, "message": REFUSAL }))
    }

    /// A new inspection is saved.
    fn inspect_again(&self) {
        *self.latest.lock().expect("the latest") = "insp-2";
    }

    /// A server that takes `takes` to refuse an export, and says meanwhile where it is.
    async fn server(takes: Duration) -> (MockServer, Self) {
        let server = MockServer::start().await;
        let exporting = Self {
            latest: Arc::new(Mutex::new("insp-1")),
            exported: Arc::default(),
        };
        let get = |at: &'static str| Mock::given(method("GET")).and(path(at));
        get("/api/projects/p1/review/export-gate")
            .respond_with(ResponseTemplate::new(200).set_body_json(ExportGateView::default()))
            .mount(&server)
            .await;
        let progress = exporting.clone();
        get("/api/projects/p1/product-export/progress")
            .respond_with(move |request: &Request| progress.progress(request))
            .mount(&server)
            .await;
        let export = exporting.clone();
        Mock::given(method("POST"))
            .and(path("/api/projects/p1/product-export"))
            .respond_with(move |request: &Request| export.refuse(request, takes))
            .mount(&server)
            .await;
        (server, exporting)
    }
}

/// The app with the export button on its screen, and an export begun with it.
async fn exporting(server: &MockServer) -> (camerata_test_env::EnvGuard, Mounted) {
    let env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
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
    (env, page)
}

/// Leave the screen, save a new inspection, and come back to its results.
async fn inspect_again(page: &mut Mounted, exporting: &Exporting) -> String {
    show(page, false);
    page.until("the other screen", |h| h.contains("Another screen"))
        .await;
    exporting.inspect_again();
    show(page, true);
    page.until("the panel", |h| h.contains(EXPORT_CONTROL))
        .await;
    page.pump(300).await;
    dioxus_ssr::render(&page.vdom)
}

/// Open the saved inspection `id`; the latest without one.
async fn open(page: &mut Mounted, id: Option<&str>) {
    let id = id.map(str::to_string);
    change(page, |set| set.opened.set(id));
    page.pump(300).await;
}

/// The gate refuses the export of the latest inspection, a new inspection is run, and its results
/// open: nobody has exported that one. The refusal stands where it belongs.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_refusal_of_the_last_inspection_does_not_stand_under_a_new_one() {
    let (server, server_side) = Exporting::server(Duration::ZERO).await;
    let (_env, mut page) = exporting(&server).await;
    page.until("the reason", |h| h.contains(REFUSAL)).await;
    page.pump(200).await;
    assert_eq!(rereads(&mut page), 1, "the gate may hold more rows now");

    let html = inspect_again(&mut page, &server_side).await;
    assert!(!html.contains(REFUSAL), "nobody exported this one: {html}");
    open(&mut page, Some("insp-1")).await;
    let html = page.until("the reason", |h| h.contains(REFUSAL)).await;
    assert!(html.contains(EXPORT_CONTROL), "{html}");
    open(&mut page, None).await;
    let html = dioxus_ssr::render(&page.vdom);
    assert!(!html.contains(REFUSAL), "back on the new one: {html}");
}

/// The new inspection's results come to the screen that shows the refusal, which is not left.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_refusal_goes_when_new_results_come_to_the_same_screen() {
    let (server, server_side) = Exporting::server(Duration::ZERO).await;
    let (_env, mut page) = exporting(&server).await;
    page.until("the reason", |h| h.contains(REFUSAL)).await;
    // The same inspection's results, read again: the refusal is still true of them.
    change(&mut page, |set| set.results.0.set(None));
    page.pump(300).await;
    assert!(dioxus_ssr::render(&page.vdom).contains(REFUSAL));

    server_side.inspect_again();
    change(&mut page, |set| set.results.0.set(None));
    page.until("an empty panel", |h| !h.contains(REFUSAL)).await;
    page.pump(300).await;
    let html = dioxus_ssr::render(&page.vdom);
    assert!(!html.contains(REFUSAL), "{html}");
}

/// The export of the old inspection still runs when a new one is there: the new one's button is
/// free and its panel says nothing, and the old one's refusal is told and kept under the old one.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_export_of_the_last_inspection_leaves_the_button_of_a_new_one_alone() {
    let (server, server_side) = Exporting::server(Duration::from_millis(3_500)).await;
    let (_env, mut page) = exporting(&server).await;
    page.until("how far it is", |h| h.contains(PROGRESS)).await;

    let html = inspect_again(&mut page, &server_side).await;
    assert!(!html.contains("export-progress"), "{html}");
    assert!(!html.contains("Exporting"), "the button is free: {html}");
    open(&mut page, Some("insp-1")).await;
    page.until("the old one goes on", |h| h.contains(PROGRESS))
        .await;
    open(&mut page, None).await;
    let before = rereads(&mut page);
    let html = page
        .until("the word that it was refused", |h| {
            h.contains(camerata_ui_core::export_panel::REFUSED_TOAST)
        })
        .await;
    assert!(!html.contains(REFUSAL), "not of this one: {html}");
    assert_eq!(rereads(&mut page), before, "its rows are as they were");
    open(&mut page, Some("insp-1")).await;
    page.until("the reason", |h| h.contains(REFUSAL)).await;

    let requests = server.received_requests().await.unwrap_or_default();
    let exports: Vec<_> = requests
        .iter()
        .filter(|r| r.method.as_str() == "POST")
        .map(|r| asked(r, "inspection"))
        .collect();
    assert_eq!(exports, [Some("insp-1".to_string())]);
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_export_says_how_far_it_is_and_goes_on_when_the_screen_is_left() {
    let (server, _) = Exporting::server(Duration::from_millis(2_500)).await;
    let (_env, mut page) = exporting(&server).await;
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

    // The refusal comes to a screen that did not start the export: it reads the gate again too.
    let html = page.until("the reason", |h| h.contains(REFUSAL)).await;
    assert!(!html.contains(PROGRESS), "it is over: {html}");
    page.pump(200).await;
    assert_eq!(rereads(&mut page), 1);

    page.click(EXPORT_CONTROL);
    page.until("how far the next one is", |h| h.contains(PROGRESS))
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
    assert_eq!(
        exports.count(),
        2,
        "one export for each press, whatever was on the screen"
    );
}

/// The package is ready when its reviewer is on another screen, and the folder they choose is in a
/// repository. It is told, the question waits in the panel, and the answer writes the package.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_package_that_waits_for_its_place_is_told_and_asked_about_later() {
    let (server, _) = Exporting::server(Duration::ZERO).await;
    server.reset().await;
    Mock::given(method("POST"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_delay(Duration::from_millis(1_000))
                .set_body_bytes(b"PK the package".to_vec()),
        )
        .mount(&server)
        .await;
    let code = tempfile::tempdir().expect("a folder");
    std::fs::create_dir(code.path().join(".git")).expect("a repository");
    let place = code.path().join("package.zip");
    dialog().script(Script {
        saves: [Some(place.clone())].into(),
        ..Script::default()
    });
    let (_env, mut page) = exporting(&server).await;
    page.until("it runs", |h| h.contains("export-progress"))
        .await;
    show(&mut page, false);
    page.until("the word that it is not saved", |h| {
        h.contains("not saved: the folder you chose is inside")
    })
    .await;
    assert!(!place.exists());

    show(&mut page, true);
    page.until("the question", |h| h.contains("package-in-repository"))
        .await;
    page.pump(100).await;
    page.click(SAVE_HERE);
    let html = page
        .until("the word that it is saved", |h| {
            h.contains("Product export saved.")
        })
        .await;
    assert!(!html.contains("package-in-repository"), "{html}");
    let written = std::fs::read(&place).expect("the package");
    assert_eq!(written, b"PK the package");
}

const SUMMARY: &str = "Three critical problems, all in the orders module.";
const NAME: &str = "Example Reviewer";

/// The app with a summary and a name typed for the package of the latest inspection.
async fn typed(server: &MockServer) -> (camerata_test_env::EnvGuard, Mounted) {
    let env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount_app(app);
    page.until("the export button", |h| h.contains(EXPORT_CONTROL))
        .await;
    page.pump(200).await;
    page.type_text(SUMMARY_OVERRIDE, SUMMARY);
    page.type_text(PREPARED_BY, NAME);
    page.pump(50).await;
    (env, page)
}

/// Another screen keeps a summary, a newer inspection does not get it, and it is still there when
/// the inspection it was written for is opened. Who prepared the package stays.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_summary_stays_with_the_inspection_it_was_written_for() {
    let (server, server_side) = Exporting::server(Duration::ZERO).await;
    let (_env, mut page) = typed(&server).await;
    show(&mut page, false);
    page.until("the other screen", |h| h.contains("Another screen"))
        .await;
    show(&mut page, true);
    page.until("the summary again", |h| h.contains(SUMMARY))
        .await;

    let html = inspect_again(&mut page, &server_side).await;
    assert!(!html.contains(SUMMARY), "not of this one: {html}");
    assert!(html.contains(NAME), "{html}");
    open(&mut page, Some("insp-1")).await;
    page.until("the summary", |h| h.contains(SUMMARY)).await;
    open(&mut page, None).await;
    assert!(!page.html().contains(SUMMARY), "{}", page.html());
}

/// A newer inspection was saved while the panel stood there with the summary of the one before:
/// the package that is asked for now is of the newer one, and goes without it.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_package_of_a_newer_inspection_goes_without_the_summary() {
    let (server, server_side) = Exporting::server(Duration::ZERO).await;
    let (_env, mut page) = typed(&server).await;
    server_side.inspect_again();
    page.click(EXPORT_CONTROL);
    page.until("why it went without", |h| {
        h.contains(camerata_ui_core::export_panel::SUMMARY_STAYED)
    })
    .await;
    page.until("the answer", |h| h.contains(REFUSAL)).await;
    let requests = server.received_requests().await.unwrap_or_default();
    let export = requests.iter().find(|r| r.method.as_str() == "POST");
    let sent = String::from_utf8_lossy(&export.expect("the export").body).into_owned();
    assert!(!sent.contains(SUMMARY), "{sent}");
    assert!(sent.contains(NAME), "{sent}");
}

/// Review 3: the server never said which inspection was the latest, and the summary that was typed
/// for it was thrown away with the next one. It stays, to copy, and is not offered as the next
/// one's.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_summary_whose_inspection_nobody_can_name_is_kept_to_copy() {
    const LATER: &str = "You wrote this for an earlier inspection";
    let server = MockServer::start().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount_app(app);
    page.pump(50).await;
    page.type_text(SUMMARY_OVERRIDE, SUMMARY);
    page.pump(20).await;
    assert!(!page.html().contains(LATER), "{}", page.html());
    page.vdom.in_scope(ScopeId::APP, || {
        consume_context::<Exports>().new_report("p1");
    });
    page.until("the summary, kept", |h| h.contains(LATER)).await;
    let html = page.html();
    let field = &html[html.find("audit-export-summary").expect("the field")..];
    let field = &field[..field.find('>').expect("its end")];
    assert!(!field.contains(SUMMARY), "{field}");
    assert!(html.contains(SUMMARY), "{html}");
    assert!(html.contains("Copy the summary"), "{html}");
}

/// Nor does the summary of the latest one push out the one that was typed for the same inspection
/// when it was opened by its name.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn two_summaries_of_one_inspection_are_both_kept() {
    let (server, _) = Exporting::server(Duration::ZERO).await;
    let (_env, mut page) = typed(&server).await;
    page.vdom.in_scope(ScopeId::APP, || {
        let exports = consume_context::<Exports>();
        let mut by_name = exports.texts("p1", Some("insp-1")).summary;
        by_name.set("the other one".to_string());
        exports.new_report("p1");
        assert_eq!(*by_name.peek(), SUMMARY);
    });
    page.until("the other one", |h| h.contains("the other one"))
        .await;
}

/// Review 4: a refusal that names the client name says nothing true once the name was changed.
/// Any other refusal stays, and so does the one of another project.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_new_client_name_ends_the_refusal_that_named_it() {
    const NAME_MISSING: &str = "Nothing was exported: the client name is not set.";
    let server = MockServer::start().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount_app(app);
    page.pump(50).await;
    page.vdom.in_scope(ScopeId::APP, || {
        let exports = consume_context::<Exports>();
        for (project, why, stays) in [
            ("p1", NAME_MISSING, false),
            ("p1", REFUSAL, true),
            ("p2", NAME_MISSING, true),
        ] {
            let mut refusal = exports.of(project, None).refusal;
            refusal.set(Some(why.to_string()));
            exports.client_name_changed("p1");
            assert_eq!(refusal.peek().is_some(), stays, "{project}: {why}");
        }
    });
}
