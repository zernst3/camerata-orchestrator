//! The Projects home's list of runs outside every project (#906, #997), on the real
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
    assert!(html.contains(">Runs outside every project<"), "{html}");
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

/// #997: a run whose record could not be read reads by its id with the server's note, and offers
/// Delete source only.
#[test]
fn a_run_whose_record_could_not_be_read_shows_its_note_and_delete_source_only() {
    let unreadable: OutsideRun = serde_json::from_value(serde_json::json!({
        "id": "r8", "session_files_line": LISTED,
        "note": "The run record could not be read.",
        "can_delete_source": true, "can_import": false
    }))
    .unwrap();
    let html = render(vec![unreadable]);
    assert!(html.contains("Run r8."), "{html}");
    assert!(html.contains("The run record could not be read."), "{html}");
    assert!(html.contains(LISTED), "{html}");
    assert!(html.contains(">Delete source<"), "{html}");
    assert!(!html.contains(">Import into a project<"), "{html}");
}

const UNPLACED: &str = "No single project holds this run's repositories.";

/// An app run no single project holds (#997 item 2), as the server sends it: origin `cockpit`, a
/// note, Delete source only (placing it in a project is #1014).
fn app_row_json(sessions_line: &str, can_delete_source: bool) -> serde_json::Value {
    serde_json::json!({
        "id": "r9", "started": "2026-12-03T08:00:00Z", "repos": ["acme/app"],
        "backend": "cli", "backend_label": "Claude Code subscription", "origin": "cockpit",
        "status": "complete", "session_files_line": sessions_line, "note": UNPLACED,
        "can_delete_source": can_delete_source, "can_import": false
    })
}

/// #997 item 2: an app run no single project holds reads as made in the app, shows the server's
/// note, and offers Delete source and no import.
#[test]
fn an_app_run_no_single_project_holds_shows_its_note_and_delete_source_only() {
    let app_run: OutsideRun = serde_json::from_value(app_row_json(LISTED, true)).unwrap();
    let html = render(vec![app_run]);
    assert!(
        html.contains("2026-12-03T08:00:00Z on acme/app: complete. Claude Code subscription, app."),
        "{html}"
    );
    // The apostrophe of "run's" is escaped in the HTML.
    assert!(
        html.contains("outside-run-note") && html.contains("No single project holds this run"),
        "{html}"
    );
    assert!(html.contains(LISTED), "{html}");
    assert!(html.contains(">Delete source<"), "{html}");
    assert!(!html.contains(">Import into a project<"), "{html}");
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

/// #997: a noted row (an app run no single project holds), clicked: the note shows, "Delete
/// source" asks, "Delete source code" sends the run's delete, the result line shows the server's
/// sentence, and the row read again keeps its note and offers no delete.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn delete_source_on_a_noted_row_deletes_and_the_row_keeps_its_note() {
    let server = MockServer::start().await;
    mock_list(&server, vec![app_row_json(LISTED, true)], Some(1)).await;
    mock_list(&server, vec![app_row_json(NONE_LEFT, false)], None).await;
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
    assert!(html.contains("outside-run-note"), "the note shows: {html}");
    assert!(html.contains(LISTED), "{html}");
    assert_eq!(first.len(), 1, "only Delete source is clickable: {html}");

    click(&mut vdom, first[0]);
    let confirm = click_listeners_after(&mut vdom, 200).await;
    let html = dioxus_ssr::render(&vdom);
    assert!(
        html.contains("Camerata will remove the Claude Code session files this run left"),
        "{html}"
    );
    assert_eq!(confirm.len(), 2, "Cancel and Delete source code: {html}");
    click(&mut vdom, confirm[1]);
    let _ = click_listeners_after(&mut vdom, 800).await;

    let html = dioxus_ssr::render(&vdom);
    assert!(html.contains(REMOVED), "the result line: {html}");
    assert!(html.contains(NONE_LEFT), "the row is read again: {html}");
    assert!(
        html.contains("outside-run-note") && html.contains("No single project holds this run"),
        "the row keeps its note: {html}"
    );
    assert!(
        !html.contains(">Delete source<") && !html.contains("Delete source code"),
        "the action is gone once the sessions are: {html}"
    );
    assert!(
        !html.contains(">Import into a project<"),
        "never an import: {html}"
    );
}

/// #997 round 2: a run whose record cannot be read is listed only while it keeps a session list,
/// so after its Delete source the list read again no longer has it (the product owner's ruling:
/// the row leaves). The server's sentence still stays on screen, above the list, and nothing is
/// left to click.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_result_of_deleting_an_unreadable_runs_source_stays_after_its_row_leaves() {
    let server = MockServer::start().await;
    let unreadable = serde_json::json!({
        "id": "r9", "session_files_line": LISTED,
        "note": "The run record could not be read.",
        "can_delete_source": true, "can_import": false
    });
    mock_list(&server, vec![unreadable], Some(1)).await;
    mock_list(&server, Vec::new(), None).await;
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
    assert!(html.contains("Run r9."), "{html}");
    assert_eq!(first.len(), 1, "only Delete source is clickable: {html}");
    click(&mut vdom, first[0]);
    let confirm = click_listeners_after(&mut vdom, 200).await;
    assert_eq!(confirm.len(), 2, "Cancel and Delete source code");
    click(&mut vdom, confirm[1]);
    let _ = click_listeners_after(&mut vdom, 800).await;

    let reads = server
        .received_requests()
        .await
        .unwrap_or_default()
        .into_iter()
        .filter(|r| r.method.as_str() == "GET" && r.url.path() == "/api/inspections/outside")
        .count();
    assert_eq!(reads, 2, "read on open and after the delete");
    let html = dioxus_ssr::render(&vdom);
    assert!(
        html.contains(REMOVED) && html.contains("saved-run-delete-result"),
        "the result stays after the row left: {html}"
    );
    assert!(!html.contains("outside-run-row"), "the row left: {html}");
    assert!(!html.contains(">Delete source<"), "{html}");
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

/// #1042: "Delete source" on a run whose list a model call is using is refused at once. The
/// server's sentence shows on the row, word for word, the row stays, and "Delete source code" is
/// still offered so the person can delete again once the call has finished.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_delete_refused_while_a_model_call_uses_the_list_shows_the_sentence_and_can_be_tried_again(
) {
    const SENTENCE: &str =
        "Not deleted: a model call is using this list right now. Delete again when it has finished.";
    let server = MockServer::start().await;
    mock_list(&server, vec![row_json(LISTED, true, false)], None).await;
    Mock::given(method("POST"))
        .and(path("/api/inspections/r9/delete-source"))
        .respond_with(ResponseTemplate::new(409).set_body_json(
            serde_json::json!({ "ok": false, "code": "model_call_running", "message": SENTENCE }),
        ))
        .expect(1)
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));

    let mut vdom = VirtualDom::new(panel_app);
    vdom.rebuild_in_place();
    let first = click_listeners_after(&mut vdom, 500).await;
    click(&mut vdom, first[0]);
    let confirm = click_listeners_after(&mut vdom, 200).await;
    assert_eq!(confirm.len(), 2, "Cancel and Delete source code");
    click(&mut vdom, confirm[1]);
    let _ = click_listeners_after(&mut vdom, 800).await;

    let html = dioxus_ssr::render(&vdom);
    assert!(html.contains(SENTENCE), "the server's sentence: {html}");
    assert!(html.contains("saved-run-delete-refusal"), "{html}");
    assert!(html.contains(LISTED), "the row stays: {html}");
    assert!(
        html.contains("Delete source code"),
        "the person can delete again: {html}"
    );
    assert!(
        !html.contains("were removed from this machine"),
        "a refusal never claims success: {html}"
    );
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

// ── The import control itself, and on a project's Inspection screen (#906 round 1) ──────────────

/// Every listener the edits of the next `ms` created, with its event name.
async fn listeners_after(vdom: &mut VirtualDom, ms: u64) -> Vec<(String, ElementId)> {
    let mut found = Vec::new();
    let until = tokio::time::Instant::now() + std::time::Duration::from_millis(ms);
    while tokio::time::Instant::now() < until {
        let _ =
            tokio::time::timeout(std::time::Duration::from_millis(10), vdom.wait_for_work()).await;
        for edit in vdom.render_immediate_to_vec().edits {
            if let Mutation::NewEventListener { name, id } = edit {
                found.push((name.to_string(), id));
            }
        }
    }
    found
}

/// The ids of the listeners named `name`, in the order they were made.
fn named(listeners: &[(String, ElementId)], name: &str) -> Vec<ElementId> {
    listeners
        .iter()
        .filter(|(n, _)| n == name)
        .map(|(_, id)| *id)
        .collect()
}

/// Choose `value` in the select whose change listener is `id`, as a person does.
fn choose(vdom: &mut VirtualDom, id: ElementId, value: &str) {
    use std::any::Any;
    use std::rc::Rc;
    let data: Box<dyn Any> = Box::new(dioxus::html::SerializedFormData::new(
        value.to_string(),
        Vec::new(),
    ));
    let platform: Rc<dyn Any> = Rc::new(dioxus::html::PlatformEventData::new(data));
    vdom.runtime().handle_event(
        "change",
        dioxus::dioxus_core::Event::new(platform, true),
        id,
    );
}

/// The bodies of every import the mock server received.
async fn import_bodies(server: &MockServer) -> Vec<serde_json::Value> {
    server
        .received_requests()
        .await
        .unwrap_or_default()
        .into_iter()
        .filter(|r| r.method.as_str() == "POST" && r.url.path() == "/api/inspections/r9/import")
        .map(|r| serde_json::from_slice(&r.body).unwrap_or_default())
        .collect()
}

async fn mock_import(server: &MockServer, said: &str) {
    Mock::given(method("POST"))
        .and(path("/api/inspections/r9/import"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(
                serde_json::json!({ "ok": true, "code": "imported", "message": said }),
            ),
        )
        .mount(server)
        .await;
}

/// Build `vdom` and return its first click listener (Import into a project).
fn first_click(vdom: &mut VirtualDom) -> ElementId {
    vdom.rebuild_to_vec()
        .edits
        .into_iter()
        .find_map(|e| match e {
            Mutation::NewEventListener { name, id } if name == "click" => Some(id),
            _ => None,
        })
        .expect("Import into a project")
}

fn import_control() -> Element {
    rsx! {
        RunImport {
            run_id: "r9".to_string(),
            projects: vec![("p1".to_string(), "Acme".to_string())],
            on_imported: move |_| {},
        }
    }
}

const IMPORTED: &str =
    "Imported run r9 into project Acme (p1) as inspection e1 with 5 findings. Open the project to \
     review it.";

/// A project chosen and then cancelled is not the one imported into: open, choose Acme, Cancel,
/// open again (the list shows the matching project), Import. The import names no project.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_project_chosen_then_cancelled_is_not_sent() {
    let server = MockServer::start().await;
    mock_import(&server, IMPORTED).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));

    let mut vdom = VirtualDom::new(import_control);
    let first = first_click(&mut vdom);
    click(&mut vdom, first);
    let open = listeners_after(&mut vdom, 200).await;
    choose(&mut vdom, named(&open, "change")[0], "p1");
    let _ = listeners_after(&mut vdom, 100).await;
    assert!(
        dioxus_ssr::render(&vdom).contains("selected=true>Acme<")
            || dioxus_ssr::render(&vdom).contains(r#"value="p1" selected"#),
        "Acme shows as chosen: {}",
        dioxus_ssr::render(&vdom)
    );
    // Cancel.
    click(&mut vdom, named(&open, "click")[0]);
    let closed = listeners_after(&mut vdom, 200).await;
    click(&mut vdom, named(&closed, "click")[0]);
    let reopened = listeners_after(&mut vdom, 200).await;
    let html = dioxus_ssr::render(&vdom);
    assert!(
        !html.contains("selected=true>Acme<") && !html.contains(r#"value="p1" selected"#),
        "the choice opens reset: {html}"
    );
    // Import.
    click(&mut vdom, named(&reopened, "click")[1]);
    let _ = listeners_after(&mut vdom, 500).await;

    assert_eq!(
        import_bodies(&server).await,
        vec![serde_json::json!({})],
        "the project the screen shows as chosen is the one sent"
    );
}

/// A project chosen is the one imported into.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_chosen_project_is_sent_with_the_import() {
    let server = MockServer::start().await;
    mock_import(&server, IMPORTED).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));

    let mut vdom = VirtualDom::new(import_control);
    let first = first_click(&mut vdom);
    click(&mut vdom, first);
    let open = listeners_after(&mut vdom, 200).await;
    choose(&mut vdom, named(&open, "change")[0], "p1");
    let _ = listeners_after(&mut vdom, 100).await;
    click(&mut vdom, named(&open, "click")[1]);
    let _ = listeners_after(&mut vdom, 500).await;

    assert_eq!(
        import_bodies(&server).await,
        vec![serde_json::json!({ "project_id": "p1" })]
    );
}

fn saved_row(can_delete_source: bool) -> camerata_ui_core::saved_inspections::SavedInspection {
    serde_json::from_value(serde_json::json!({
        "id": "r9", "started": "2026-12-01T10:00:00Z", "repos": ["acme/widget"],
        "status": "complete", "origin": "cli", "remaining_parts": 0, "estimate_usd": 0.0,
        "resumable_here": false, "reasons": [],
        "can_delete_source": can_delete_source, "can_import": true
    }))
    .unwrap()
}

thread_local! {
    static SCREEN: std::cell::RefCell<(Vec<camerata_ui_core::saved_inspections::SavedInspection>, Option<String>)> =
        const { std::cell::RefCell::new((Vec::new(), None)) };
}

fn inspection_screen() -> Element {
    let (saved, project_id) = SCREEN.with(|s| s.borrow().clone());
    rsx! {
        super::super::saved_inspections::SavedInspectionsPanel { saved, project_id }
    }
}

fn render_screen(
    saved: Vec<camerata_ui_core::saved_inspections::SavedInspection>,
    project_id: Option<&str>,
) -> String {
    SCREEN.with(|s| *s.borrow_mut() = (saved, project_id.map(str::to_string)));
    let mut vdom = VirtualDom::new(inspection_screen);
    vdom.rebuild_in_place();
    dioxus_ssr::render(&vdom)
}

/// On a project's Inspection screen, a command line run not yet imported has a row with "Import
/// into a project", whether or not it kept Claude Code sessions (an API run keeps none and is
/// complete, so it had no row before); a run with sessions has both actions. With no open
/// project, no import is offered.
#[test]
fn the_inspection_screen_lists_a_run_to_import_with_the_action() {
    let html = render_screen(vec![saved_row(false)], Some("p1"));
    assert!(
        html.contains("Command line runs to import into this project"),
        "{html}"
    );
    assert!(
        html.contains("2026-12-01T10:00:00Z on acme/widget: complete"),
        "{html}"
    );
    assert!(html.contains(">Import into a project<"), "{html}");
    assert!(!html.contains("saved-run-delete-button"), "{html}");

    let both = render_screen(vec![saved_row(true)], Some("p1"));
    assert!(both.contains(">Delete source<"), "{both}");
    assert!(both.contains(">Import into a project<"), "{both}");
    assert!(
        !both.contains("Command line runs to import into this project"),
        "listed once: {both}"
    );

    assert_eq!(render_screen(vec![saved_row(false)], None), "");
}

/// The row on the Inspection screen, clicked: "Import into a project" says what it will do and
/// offers no choice of project, Import sends the import into the open project, and the row shows
/// the result and offers the import no more.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn import_on_the_inspection_screen_imports_into_the_open_project() {
    let server = MockServer::start().await;
    mock_import(&server, IMPORTED).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));

    SCREEN.with(|s| *s.borrow_mut() = (vec![saved_row(false)], Some("p1".to_string())));
    let mut vdom = VirtualDom::new(inspection_screen);
    let first: Vec<ElementId> = vdom
        .rebuild_to_vec()
        .edits
        .into_iter()
        .filter_map(|e| match e {
            Mutation::NewEventListener { name, id } if name == "click" => Some(id),
            _ => None,
        })
        .collect();
    assert_eq!(first.len(), 1, "only Import into a project is clickable");
    click(&mut vdom, first[0]);
    let open = listeners_after(&mut vdom, 200).await;
    let html = dioxus_ssr::render(&vdom);
    assert!(
        html.contains("Camerata will import this run"),
        "says what it will do: {html}"
    );
    assert!(
        !html.contains("outside-run-import-project"),
        "no choice of project: {html}"
    );
    assert!(
        import_bodies(&server).await.is_empty(),
        "asking sends nothing"
    );
    // Cancel, then Import.
    let clicks = named(&open, "click");
    assert_eq!(clicks.len(), 2, "{html}");
    click(&mut vdom, clicks[1]);
    let _ = listeners_after(&mut vdom, 500).await;

    let html = dioxus_ssr::render(&vdom);
    assert!(html.contains(IMPORTED), "the result line: {html}");
    assert!(
        !html.contains(">Import into a project<"),
        "the import is offered no more: {html}"
    );
    assert_eq!(
        import_bodies(&server).await,
        vec![serde_json::json!({ "project_id": "p1" })]
    );
}
