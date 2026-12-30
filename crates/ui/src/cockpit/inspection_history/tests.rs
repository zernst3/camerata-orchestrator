//! The "Saved inspections" screen on the real components, against a mock server (wiremock) that
//! stands in for the app's server: the list with its count, filters and paging; a row opened;
//! the way back.

use super::*;
use dioxus::dioxus_core::{ElementId, Mutation};
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn row_json(
    id: &str,
    started: &str,
    state: &str,
    latest: bool,
    majors: Option<u32>,
) -> serde_json::Value {
    serde_json::json!({
        "id": id, "run_id": id, "started": started, "state": state,
        "repos": ["acme/api", "acme/web"], "major_problems": majors,
        "can_open": majors.is_some(),
        "why_not_open": if majors.is_some() { serde_json::Value::Null } else {
            serde_json::json!("This inspection stopped before it saved any findings, so there is nothing to open.")
        },
        "latest": latest, "packaged": false
    })
}

fn page_json(
    rows: Vec<serde_json::Value>,
    total: usize,
    page: usize,
    pages: usize,
) -> serde_json::Value {
    serde_json::json!({
        "project_id": "p1", "total": total, "matching": total, "page": page, "per_page": 20,
        "pages": pages,
        "counts": { "complete": 2, "stopped": 1, "failed": 0, "running": 0 },
        "repos": ["acme/api", "acme/web"], "rows": rows
    })
}

fn three() -> Vec<serde_json::Value> {
    vec![
        row_json("insp-3", "2026-12-03T10:00:00Z", "complete", true, Some(4)),
        row_json("insp-2", "2026-12-02T10:00:00Z", "complete", false, Some(0)),
        row_json("run-1", "2026-12-01T10:00:00Z", "stopped", false, None),
    ]
}

fn screen() -> Element {
    rsx! { SavedInspectionsScreen { project_id: "p1".to_string() } }
}

/// Pump the virtual DOM for `ms` and return the click listeners its edits created, in order.
async fn click_listeners_after(vdom: &mut VirtualDom, ms: u64) -> Vec<ElementId> {
    let mut found = Vec::new();
    let mut turns = crate::click_harness::PageTurns::over(std::time::Duration::from_millis(ms));
    while turns.next(vdom).await {
        for edit in vdom.render_immediate_to_vec().edits {
            if let Mutation::NewEventListener { name, id } = edit {
                if name == "click" {
                    found.push(id);
                }
            }
        }
    }
    found
}

fn click(vdom: &mut VirtualDom, id: ElementId) {
    use std::any::Any;
    use std::rc::Rc;
    let data: Box<dyn Any> = Box::new(dioxus::html::SerializedMouseData::default());
    let platform: Rc<dyn Any> = Rc::new(dioxus::html::PlatformEventData::new(data));
    vdom.runtime()
        .handle_event("click", dioxus::dioxus_core::Event::new(platform, true), id);
}

async fn serve_list(server: &MockServer, body: serde_json::Value) {
    Mock::given(method("GET"))
        .and(path("/api/projects/p1/inspection-history"))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .mount(server)
        .await;
}

async fn start(server: &MockServer) -> (VirtualDom, Vec<ElementId>) {
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    let _ = server;
    let mut vdom = VirtualDom::new(screen);
    vdom.rebuild_in_place();
    let listeners = click_listeners_after(&mut vdom, 600).await;
    (vdom, listeners)
}

/// Each row shows its date, state, repositories and major problems; the screen says how many
/// inspections there are; a run that saved no findings says why it cannot be opened.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_list_shows_every_inspection_with_its_count_and_why_one_cannot_be_opened() {
    let server = MockServer::start().await;
    serve_list(&server, page_json(three(), 3, 1, 1)).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let (vdom, _) = start(&server).await;
    let html = dioxus_ssr::render(&vdom);

    assert!(html.contains("Saved inspections"), "{html}");
    assert!(html.contains("3 inspections"), "{html}");
    assert!(html.contains("2026-12-03 10:00 UTC"), "{html}");
    assert!(html.contains("acme/api and acme/web"), "{html}");
    assert!(html.contains("history-state-complete"), "{html}");
    assert!(html.contains("history-state-stopped"), "{html}");
    assert!(html.contains("data-inspection=\"insp-2\""), "{html}");
    assert!(
        html.contains("nothing to open"),
        "the run with no findings says why: {html}"
    );
    // "Open" is off on that row, and on no other.
    let off = |id: &str| {
        let row = html.split(&format!("data-inspection=\"{id}\"")).nth(1);
        let button = row.and_then(|row| row.split("<button").nth(1));
        let tag = button
            .and_then(|b| b.split('>').next())
            .expect("its button");
        tag.contains("disabled")
    };
    assert!(off("run-1"), "{html}");
    assert!(!off("insp-3") && !off("insp-2"), "{html}");
    // Newest first: the order the server sent.
    let at = |needle: &str| html.find(needle).unwrap_or(usize::MAX);
    assert!(
        at("insp-3") < at("insp-2") && at("insp-2") < at("run-1"),
        "{html}"
    );
}

/// No inspection yet: the screen says so in one sentence and shows no table.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_project_with_no_inspection_says_so() {
    let server = MockServer::start().await;
    serve_list(&server, page_json(Vec::new(), 0, 1, 1)).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let (vdom, _) = start(&server).await;
    let html = dioxus_ssr::render(&vdom);
    assert!(html.contains("history-empty"), "{html}");
    assert!(!html.contains("history-table"), "{html}");
}

/// A list that cannot be read says why and offers Retry, which reads it again.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_list_that_cannot_be_read_says_why_and_retry_reads_it_again() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/projects/p1/inspection-history"))
        .respond_with(ResponseTemplate::new(404).set_body_json(
            serde_json::json!({ "ok": false, "message": "There is no such project." }),
        ))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    serve_list(&server, page_json(three(), 3, 1, 1)).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let (mut vdom, listeners) = start(&server).await;
    let html = dioxus_ssr::render(&vdom);
    assert!(html.contains("There is no such project."), "{html}");
    assert_eq!(listeners.len(), 1, "only Retry is clickable: {html}");

    click(&mut vdom, listeners[0]);
    let _ = click_listeners_after(&mut vdom, 600).await;
    let html = dioxus_ssr::render(&vdom);
    assert!(html.contains("3 inspections"), "{html}");
    assert!(!html.contains("There is no such project."), "{html}");
}

/// Next asks the server for the next page, not for every row.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn next_asks_the_server_for_the_next_page() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/projects/p1/inspection-history"))
        .and(query_param("page", "2"))
        .respond_with(ResponseTemplate::new(200).set_body_json(page_json(
            vec![row_json(
                "insp-1",
                "2026-11-01T10:00:00Z",
                "complete",
                false,
                Some(1),
            )],
            21,
            2,
            2,
        )))
        .mount(&server)
        .await;
    serve_list(&server, page_json(three(), 21, 1, 2)).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let (mut vdom, listeners) = start(&server).await;
    let html = dioxus_ssr::render(&vdom);
    assert!(html.contains("Page 1 of 2"), "{html}");
    // The list's last button is Next.
    let next = *listeners.last().expect("a button");
    click(&mut vdom, next);
    let _ = click_listeners_after(&mut vdom, 600).await;
    let html = dioxus_ssr::render(&vdom);
    assert!(html.contains("Page 2 of 2"), "{html}");
    assert!(html.contains("data-inspection=\"insp-1\""), "{html}");
}

/// Open shows one inspection under its own date with the way back; every request the lanes make
/// names that inspection. An earlier one says it is read only, the latest says it is the latest.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn open_shows_the_inspection_and_back_returns_to_the_list() {
    let server = MockServer::start().await;
    serve_list(&server, page_json(three(), 3, 1, 1)).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let (mut vdom, listeners) = start(&server).await;
    // Open of the first row (the latest), then Open of the second (an earlier one).
    click(&mut vdom, listeners[0]);
    let after_open = click_listeners_after(&mut vdom, 600).await;
    let html = dioxus_ssr::render(&vdom);
    assert!(
        html.contains("Inspection of 2026-12-03 10:00 UTC"),
        "{html}"
    );
    assert!(html.contains("Latest inspection"), "{html}");
    assert!(html.contains("Back to saved inspections"), "{html}");
    let named = server
        .received_requests()
        .await
        .unwrap_or_default()
        .into_iter()
        .filter(|r| r.url.path().starts_with("/api/projects/p1/review"))
        .all(|r| {
            r.url
                .query()
                .unwrap_or_default()
                .contains("inspection=insp-3")
        });
    assert!(named, "every review request names the open inspection");

    // The first listener of the opened view is the way back.
    click(&mut vdom, after_open[0]);
    let _ = click_listeners_after(&mut vdom, 600).await;
    let html = dioxus_ssr::render(&vdom);
    assert!(html.contains("3 inspections"), "back to the list: {html}");
    assert!(!html.contains("Back to saved inspections"), "{html}");
}

/// An earlier inspection opened says it is read only.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn an_earlier_inspection_opens_read_only() {
    let server = MockServer::start().await;
    serve_list(&server, page_json(three(), 3, 1, 1)).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let (mut vdom, listeners) = start(&server).await;
    click(&mut vdom, listeners[1]);
    let _ = click_listeners_after(&mut vdom, 600).await;
    let html = dioxus_ssr::render(&vdom);
    assert!(
        html.contains("Inspection of 2026-12-02 10:00 UTC"),
        "{html}"
    );
    assert!(html.contains("Earlier inspection, read only"), "{html}");
}

/// The search, the two choices, Clear and Previous: each asks the server for just what it says,
/// and a new choice starts on the first page.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn each_filter_asks_the_server_for_what_it_says() {
    let server = MockServer::start().await;
    // Every answer is the second page of three, so that both ways lead on.
    serve_list(&server, page_json(three(), 60, 2, 3)).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = crate::click_harness::Mounted::mount_app(screen);
    page.until("the list", |html| html.contains("Page 2 of 3"))
        .await;
    // Open of the three rows, then Previous and Next; Clear is drawn last, with the first choice.
    let (previous, next, clear) = (3, 4, 5);
    assert_eq!(page.listening("click"), clear);
    for (event, n, value, asked) in [
        ("click", next, "", "page=3"),
        ("click", previous, "", ""),
        ("click", next, "", "page=3"),
        ("change", 0, "stopped", "state=stopped"),
        ("change", 1, "acme/web", "state=stopped&repo=acme%2Fweb"),
        ("click", next, "", "state=stopped&repo=acme%2Fweb&page=3"),
        ("input", 0, "acme", "q=acme&state=stopped&repo=acme%2Fweb"),
        ("change", 0, "", "q=acme&repo=acme%2Fweb"),
        ("change", 1, "", "q=acme"),
        ("click", clear, "", ""),
    ] {
        let before = asked_for(&server).await.len();
        page.send_nth(event, n, value);
        for _ in 0..80 {
            page.pump(20).await;
            if asked_for(&server).await.len() > before {
                break;
            }
        }
        let after = asked_for(&server).await;
        assert_eq!(after[before..], [asked.to_string()], "{event} {n} {value}");
    }
}

/// The filters of every list the page has asked for.
async fn asked_for(server: &MockServer) -> Vec<String> {
    let all = server.received_requests().await.unwrap_or_default();
    all.iter()
        .map(|r| r.url.query().unwrap_or_default().to_string())
        .collect()
}
