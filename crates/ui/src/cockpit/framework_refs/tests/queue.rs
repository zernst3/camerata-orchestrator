//! #762, the Queue's wiring: the real Queue table (`FindingsTable`) and the real results screen
//! (`ScanResults`) draw the focused finding's Framework references block from the inspection's
//! snapshot view, with nothing set by hand on the pane.
//!
//! - The table reads the view the screen shares as context and hands the focused row's block to
//!   its detail pane.
//! - The screen reads the view from the server once for the scan run it shows and shares it. The
//!   one table's pane draws the references its row carries, and the shared view says when they
//!   could not be read.
//!
//! Each test fails when its line of wiring is removed.

use std::rc::Rc;
use std::time::Duration;

use super::*;
use crate::cockpit::export_gate::HeldRows;
use crate::cockpit::review_stub;
use crate::cockpit::scan::{FindingsTable, ScanReportView, ScanResults};
use crate::cockpit::tree::{DoorRequest, ShellRefresh};
use camerata_ui::review_io::{RecordingWrites, ReviewApi};
use camerata_ui::review_source::FixtureReviewSource;
use camerata_ui_core::order_preset::OrderPreset;
use camerata_ui_core::triage::{Disposition, TriageState};

/// Let the screen's tasks and effects run. The time given is a floor four times over, not a
/// tight bound: the machine may be busy.
async fn pump(vdom: &mut VirtualDom, ms: u64) {
    let until = tokio::time::Instant::now() + Duration::from_millis(ms * 4);
    while tokio::time::Instant::now() < until {
        let _ = tokio::time::timeout(Duration::from_millis(10), vdom.wait_for_work()).await;
        vdom.render_immediate_to_vec();
    }
}

/// Pump until `done` holds of the drawn page, and return the page.
async fn until(vdom: &mut VirtualDom, done: impl Fn(&str) -> bool) -> String {
    let mut html = String::new();
    for _ in 0..80 {
        pump(vdom, 50).await;
        html = dioxus_ssr::render(vdom);
        if done(&html) {
            break;
        }
    }
    html
}

/// The detail pane's part of the page: from the pane's own element on.
fn pane_of(html: &str) -> &str {
    let at = html
        .find("class=\"finding-pane\"")
        .unwrap_or_else(|| panic!("the Queue's detail pane is drawn: {html}"));
    &html[at..]
}

fn assert_block(pane: &str) {
    assert!(pane.contains("data-framework-refs"), "the block: {pane}");
    for label in LABELS {
        assert!(pane.contains(&format!(">{label}<")), "{label}: {pane}");
    }
    assert_eq!(pane.matches(NOTE).count(), 1, "{pane}");
}

// ── The table ─────────────────────────────────────────────────────────────────────────────

/// The real Queue table over one mapped finding, under the screen's snapshot view as the
/// results screen shares it. The cursor lands on the only row, so the pane shows it.
fn table() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    use_context_provider(|| Signal::new(None::<FindingView>));
    let request = use_signal(|| Option::<String>::None);
    use_context_provider(|| crate::cockpit::viewer::ViewerRequest(request));
    let refresh = use_signal(|| 0u32);
    use_context_provider(|| ShellRefresh(refresh));
    let door = use_signal(|| None);
    use_context_provider(|| DoorRequest(door));
    use_context_provider(HeldRows::new);
    use_context_provider(|| ReviewApi {
        reads: Rc::new(FixtureReviewSource::base()),
        writes: Rc::new(RecordingWrites::default()),
    });
    use_context_provider(|| SnapshotRefs(Signal::new(SnapshotState::Read(snapshot()))));
    let dispositions = use_signal(std::collections::HashMap::<String, Disposition>::new);
    let order_preset = use_signal(|| OrderPreset::CriticalFirst);
    let rule_filter = use_signal(|| Option::<String>::None);
    rsx! {
        FindingsTable {
            findings: vec![finding()],
            repos: vec!["acme/app".to_string()],
            descriptions: std::collections::HashMap::new(),
            triage_view: TriageState::Unresolved,
            dispositions,
            order_preset,
            queue_rule_filter: rule_filter,
        }
    }
}

#[tokio::test(flavor = "current_thread")]
async fn the_queue_table_hands_the_focused_findings_block_to_its_pane() {
    let mut vdom = VirtualDom::new(table);
    vdom.rebuild_in_place();
    let html = until(&mut vdom, |h| h.contains("data-framework-refs")).await;
    let pane = pane_of(&html);
    assert!(
        pane.contains("query(format!(..))"),
        "the pane shows the row"
    );
    assert_block(pane);
}

// ── The results screen ────────────────────────────────────────────────────────────────────

/// The results screen as the app mounts it, with the contexts the app provides above it.
fn screen() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    use_context_provider(|| Signal::new(None::<ScanReportView>));
    use_context_provider(|| Signal::new(crate::cockpit::CockpitView::Stories));
    use_context_provider(crate::cockpit::AuditJobs::default);
    use_context_provider(|| Signal::new(0_usize) as crate::loading::LoadingCount);
    let report: ScanReportView = serde_json::from_value(serde_json::json!({
        "repos": ["acme/app"], "files_scanned": 1, "findings": [],
        "proposed_rules": [], "gated": false
    }))
    .expect("the scan the draft belongs to");
    rsx! { ScanResults { report } }
}

/// The stub server: the saved draft holds the inspection's scan run `run-1` with the one mapped
/// finding, and the references route answers with `answer`. Returns the server, which must
/// outlive the test.
async fn stub(answer: SnapshotFrameworkReferences) -> wiremock::MockServer {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};
    let server = MockServer::start().await;
    let mut row = serde_json::to_value(finding()).expect("the finding");
    row["site_key"] = serde_json::json!("site-mapped");
    let mapped = answer.problem.is_none();
    let audit = serde_json::json!({
        "run_id": "run-1", "repos": ["acme/app"], "files_scanned": 1,
        "findings": [row.clone()], "proposed_rules": [], "gated": false
    });
    Mock::given(method("GET"))
        .and(path("/api/onboard/draft"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "scan": { "repos": ["acme/app"], "files_scanned": 1, "findings": [],
                      "proposed_rules": [], "gated": false },
            "audit": audit,
        })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/onboard/draft"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({"ok": true})))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/projects/active"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "id": "p1", "name": "Acme", "client_name": ""
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/projects/p1/decisions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "decisions": [], "standings": [], "migrated_from_draft": true,
            "latest_run_id": "run-1"
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/projects/p1/review/export-gate"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(camerata_api_types::review_view::ExportGateView::default()),
        )
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/projects/p1/review/framework-references"))
        .respond_with(ResponseTemplate::new(200).set_body_json(answer))
        .mount(&server)
        .await;
    review_stub::serve(&server, move || {
        let mut rows = review_stub::rows(std::slice::from_ref(&row), &[]);
        rows[0].framework_references = mapped.then(view);
        rows
    })
    .await;
    server
}

/// The page with the cursor on the mapped row of the one table.
async fn on_the_row() -> VirtualDom {
    let mut vdom = VirtualDom::new(screen);
    vdom.rebuild_in_place();
    until(&mut vdom, |h| review_stub::under(h, "all") == Some(1)).await;
    review_stub::go_to(&vdom, "site-mapped", "SEC-NO-RAW-SQL-CONCAT-1");
    vdom
}

/// The one table's pane.
fn site_pane(html: &str) -> &str {
    let at = html
        .find("class=\"tree-right\"")
        .unwrap_or_else(|| panic!("the table's pane is drawn: {html}"));
    &html[at..]
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_results_screen_reads_the_references_of_its_run_and_the_pane_draws_them() {
    let server = stub(snapshot()).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    let mut vdom = on_the_row().await;
    let html = until(&mut vdom, |h| h.contains("data-framework-refs")).await;
    assert_block(site_pane(&html));
    let asked = server
        .received_requests()
        .await
        .unwrap_or_default()
        .iter()
        .filter(|r| r.url.path() == "/api/projects/p1/review/framework-references")
        .count();
    assert_eq!(asked, 1, "the screen reads the references once for its run");
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_results_screen_says_so_when_the_inspections_rules_cannot_be_used() {
    let answer = unusable();
    let problem = answer.problem.clone().expect("a problem");
    let server = stub(answer).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    let mut vdom = on_the_row().await;
    let sentence = unreadable_sentence(&problem);
    let html = until(&mut vdom, |h| h.contains(&sentence)).await;
    let pane = site_pane(&html);
    assert!(pane.contains(&sentence), "the pane says so: {pane}");
    assert!(!pane.contains("data-framework-refs"), "{pane}");
}
