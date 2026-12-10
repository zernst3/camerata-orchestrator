//! The Projects home's list of command line runs outside every project (#906), on the real
//! components: rendered from the server's rows, and clicked the way a person does against a mock
//! server (wiremock) that stands in for the app's server.

use super::*;
use dioxus::dioxus_core::{ElementId, Mutation};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const LISTED: &str =
    "Claude Code session files remain on this machine: 2 of the 2 sessions listed.";
const NONE_LEFT: &str = "No Claude Code session files are listed for this run.";
const REMOVED: &str =
    "The Claude Code session files of run r9 were removed from this machine. Its \
                       findings, reports and any checkout stay.";

fn row_json(sessions_line: &str, can_delete_source: bool, can_import: bool) -> serde_json::Value {
    serde_json::json!({
        "id": "r9", "started": "2026-12-01T10:00:00Z", "repos": ["acme/widget"],
        "backend": "cli", "backend_label": "Claude Code subscription", "origin": "cli",
        "status": "complete", "session_files_line": sessions_line,
        "can_delete_source": can_delete_source, "can_import": can_import
    })
}

fn row(sessions_line: &str, can_delete_source: bool, can_import: bool) -> OutsideRun {
    serde_json::from_value(row_json(sessions_line, can_delete_source, can_import)).unwrap()
}

thread_local! {
    static ROWS: std::cell::RefCell<Vec<OutsideRun>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn list_app() -> Element {
    let runs = ROWS.with(|r| r.borrow().clone());
    rsx! {
        OutsideRunsList {
            runs,
            projects: vec![("p1".to_string(), "Acme".to_string())],
            imported: None,
            on_changed: move |_| {},
            on_imported: move |_| {},
        }
    }
}

fn render(runs: Vec<OutsideRun>) -> String {
    ROWS.with(|r| *r.borrow_mut() = runs);
    let mut vdom = VirtualDom::new(list_app);
    vdom.rebuild_in_place();
    dioxus_ssr::render(&vdom)
}

fn panel_app() -> Element {
    rsx! {
        OutsideRunsPanel { projects: vec![("p1".to_string(), "Acme".to_string())] }
    }
}

/// Pump the virtual DOM for `ms` and return the click listeners its edits created.
async fn click_listeners_after(vdom: &mut VirtualDom, ms: u64) -> Vec<ElementId> {
    let mut found = Vec::new();
    let until = tokio::time::Instant::now() + std::time::Duration::from_millis(ms);
    while tokio::time::Instant::now() < until {
        let _ =
            tokio::time::timeout(std::time::Duration::from_millis(10), vdom.wait_for_work()).await;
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

async fn mock_list(server: &MockServer, rows: Vec<serde_json::Value>, times: Option<u64>) {
    let mock = Mock::given(method("GET"))
        .and(path("/api/inspections/outside"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(serde_json::json!({ "runs": rows })),
        );
    match times {
        Some(n) => mock.up_to_n_times(n).mount(server).await,
        None => mock.mount(server).await,
    }
}

/// A row shows when the run started, its repository, backend and origin, whether its session
/// files remain, and both actions; no confirmation until the first click.
#[test]
fn a_run_outside_every_project_is_listed_with_its_sessions_and_both_actions() {
    let html = render(vec![row(LISTED, true, true)]);
    assert!(
        html.contains("Command line runs outside every project"),
        "{html}"
    );
    assert!(
        html.contains(
            "2026-12-01T10:00:00Z on acme/widget: complete. Claude Code subscription, command line."
        ),
        "{html}"
    );
    assert!(html.contains(LISTED), "{html}");
    assert!(html.contains(">Delete source<"), "{html}");
    assert!(html.contains(">Import into a project<"), "{html}");
    assert!(!html.contains("Delete source code"), "{html}");
}

/// A run with no session list offers no delete; a run that cannot be imported offers no import;
/// no run renders nothing.
#[test]
fn each_action_shows_only_where_it_applies_and_no_run_renders_nothing() {
    let html = render(vec![row(NONE_LEFT, false, false)]);
    assert!(html.contains(NONE_LEFT), "{html}");
    assert!(!html.contains("saved-run-delete-button"), "{html}");
    assert!(!html.contains("outside-run-import-button"), "{html}");
    assert_eq!(render(Vec::new()), "");
}

/// The real panel, clicked: "Delete source" asks, "Delete source code" sends the run's delete,
/// the result line shows the server's sentence, and the list is read again so the row says no
/// session file is listed and offers no delete.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn delete_source_on_a_row_asks_deletes_shows_the_result_and_updates_the_row() {
    let server = MockServer::start().await;
    mock_list(&server, vec![row_json(LISTED, true, false)], Some(1)).await;
    mock_list(&server, vec![row_json(NONE_LEFT, false, false)], None).await;
    Mock::given(method("POST"))
        .and(path("/api/inspections/r9/delete-source"))
        .respond_with(ResponseTemplate::new(200).set_body_json(
            serde_json::json!({ "ok": true, "code": "deleted", "message": REMOVED }),
        ))
        .expect(1)
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));

    let mut vdom = VirtualDom::new(panel_app);
    vdom.rebuild_in_place();
    let first = click_listeners_after(&mut vdom, 500).await;
    let html = dioxus_ssr::render(&vdom);
    assert!(html.contains(LISTED), "{html}");
    assert_eq!(first.len(), 1, "only Delete source is clickable: {html}");

    click(&mut vdom, first[0]);
    let confirm = click_listeners_after(&mut vdom, 200).await;
    let html = dioxus_ssr::render(&vdom);
    assert!(
        html.contains("Camerata will remove the Claude Code session files this run left"),
        "{html}"
    );
    let posts = |reqs: Vec<wiremock::Request>| {
        reqs.into_iter()
            .filter(|r| r.method.as_str() == "POST")
            .count()
    };
    assert_eq!(
        posts(server.received_requests().await.unwrap_or_default()),
        0,
        "asking sends nothing"
    );
    assert_eq!(confirm.len(), 2, "Cancel and Delete source code: {html}");
    click(&mut vdom, confirm[1]);
    let _ = click_listeners_after(&mut vdom, 800).await;

    let html = dioxus_ssr::render(&vdom);
    assert!(html.contains(REMOVED), "the result line: {html}");
    assert!(html.contains(NONE_LEFT), "the row is read again: {html}");
    assert!(!html.contains(LISTED), "{html}");
    assert!(
        !html.contains(">Delete source<") && !html.contains("Delete source code"),
        "the action is gone once the sessions are: {html}"
    );
    let reads = server
        .received_requests()
        .await
        .unwrap_or_default()
        .into_iter()
        .filter(|r| r.method.as_str() == "GET" && r.url.path() == "/api/inspections/outside")
        .count();
    assert_eq!(reads, 2, "read on open and after the delete");
}

/// "Import into a project" offers the choice of project, sends the import (no project named:
/// the one whose repositories are the run's), shows the result above the list, and the imported
/// run leaves the list.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn import_into_a_project_sends_the_import_and_the_run_leaves_the_list() {
    let server = MockServer::start().await;
    mock_list(&server, vec![row_json(NONE_LEFT, false, true)], Some(1)).await;
    mock_list(&server, Vec::new(), None).await;
    let said = "Imported run r9 into project Acme (p1) as inspection e1 with 5 findings. Open the \
                project to review it.";
    Mock::given(method("POST"))
        .and(path("/api/inspections/r9/import"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(
                serde_json::json!({ "ok": true, "code": "imported", "message": said }),
            ),
        )
        .expect(1)
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));

    let mut vdom = VirtualDom::new(panel_app);
    vdom.rebuild_in_place();
    let first = click_listeners_after(&mut vdom, 500).await;
    assert_eq!(first.len(), 1, "{}", dioxus_ssr::render(&vdom));
    click(&mut vdom, first[0]);
    let choice = click_listeners_after(&mut vdom, 200).await;
    let html = dioxus_ssr::render(&vdom);
    // The apostrophe of "run's" is escaped in the HTML.
    assert!(
        html.contains("The project whose repositories are the run"),
        "{html}"
    );
    assert!(html.contains(">Acme<"), "every project is offered: {html}");
    assert_eq!(choice.len(), 2, "Cancel and Import: {html}");
    click(&mut vdom, choice[1]);
    let _ = click_listeners_after(&mut vdom, 800).await;

    let html = dioxus_ssr::render(&vdom);
    assert!(html.contains(said), "{html}");
    assert!(
        !html.contains("outside-run-row"),
        "the run left the list: {html}"
    );
    let sent: Vec<serde_json::Value> = server
        .received_requests()
        .await
        .unwrap_or_default()
        .into_iter()
        .filter(|r| r.method.as_str() == "POST")
        .map(|r| serde_json::from_slice(&r.body).unwrap_or_default())
        .collect();
    assert_eq!(sent, vec![serde_json::json!({})], "no project named");
}

/// A refused import shows the server's reason on the row and keeps the choice open.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_refused_import_shows_the_reason_on_the_row() {
    let server = MockServer::start().await;
    mock_list(&server, vec![row_json(NONE_LEFT, false, true)], None).await;
    let why = "No project in the app holds the repositories of run r9 (acme/widget).";
    Mock::given(method("POST"))
        .and(path("/api/inspections/r9/import"))
        .respond_with(ResponseTemplate::new(409).set_body_json(
            serde_json::json!({ "ok": false, "code": "no_project", "message": why }),
        ))
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));

    let mut vdom = VirtualDom::new(panel_app);
    vdom.rebuild_in_place();
    let first = click_listeners_after(&mut vdom, 500).await;
    click(&mut vdom, first[0]);
    let choice = click_listeners_after(&mut vdom, 200).await;
    click(&mut vdom, choice[1]);
    let _ = click_listeners_after(&mut vdom, 500).await;

    let html = dioxus_ssr::render(&vdom);
    assert!(html.contains(why), "{html}");
    assert!(html.contains("outside-run-import-refusal"), "{html}");
    assert!(html.contains(">Import<"), "the choice stays: {html}");
}
