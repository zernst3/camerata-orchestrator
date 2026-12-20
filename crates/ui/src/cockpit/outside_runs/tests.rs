//! The Projects home's table of command line runs outside every project (#906, #1135), on the real
//! components: rendered from the server's rows, and the import control clicked the way a person
//! does against a mock server (wiremock) that stands in for the app's server. The table's
//! search, filters, bulk delete and pages are clicked in a real browser in
//! `crates/ui/tests/clickthrough_outside_runs.rs`; their logic is unit tested in
//! `camerata_ui_core::outside_runs::view`.

use super::*;
use dioxus::dioxus_core::{ElementId, Mutation};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const LISTED: &str =
    "Claude Code session files remain on this machine: 2 of the 2 sessions listed.";
const NONE_LEFT: &str = "No Claude Code session files are listed for this run.";

fn row_json(
    id: &str,
    repo: &str,
    status: &str,
    sessions: usize,
    can_import: bool,
) -> serde_json::Value {
    serde_json::json!({
        "id": id, "started": "2026-12-01T10:00:00Z", "repos": [repo],
        "backend": "cli", "backend_label": "Claude Code subscription", "origin": "cli",
        "status": status,
        "session_files": { "state": "listed", "listed": sessions, "left": sessions },
        "session_files_line": if sessions > 0 { LISTED } else { NONE_LEFT },
        "can_delete_source": sessions > 0, "can_import": can_import
    })
}

fn row(id: &str, repo: &str, status: &str, sessions: usize, can_import: bool) -> OutsideRun {
    serde_json::from_value(row_json(id, repo, status, sessions, can_import)).unwrap()
}

thread_local! {
    static ROWS: std::cell::RefCell<Vec<OutsideRun>> = const { std::cell::RefCell::new(Vec::new()) };
    static START: std::cell::RefCell<OutsideQuery> = std::cell::RefCell::new(OutsideQuery::default());
}

fn list_app() -> Element {
    let runs = ROWS.with(|r| r.borrow().clone());
    let initial_query = START.with(|q| q.borrow().clone());
    rsx! {
        OutsideRunsList {
            runs,
            projects: vec![("p1".to_string(), "Acme".to_string())],
            imported: None,
            initial_query,
            on_changed: move |_| {},
            on_imported: move |_| {},
        }
    }
}

fn render_with(runs: Vec<OutsideRun>, query: OutsideQuery) -> String {
    ROWS.with(|r| *r.borrow_mut() = runs);
    START.with(|q| *q.borrow_mut() = query);
    let mut vdom = VirtualDom::new(list_app);
    vdom.rebuild_in_place();
    dioxus_ssr::render(&vdom)
}

fn render(runs: Vec<OutsideRun>) -> String {
    render_with(runs, OutsideQuery::default())
}

/// How many table rows the HTML holds.
fn rows_in(html: &str) -> usize {
    html.matches("outside-run-row").count()
}

/// Two complete runs and two others: the default view lists the complete ones, newest first, and
/// says so in the count above the table.
#[test]
fn the_default_view_lists_the_complete_runs_with_the_count() {
    let html = render(vec![
        row("r1", "acme/widget", "complete", 2, true),
        row("r2", "acme/portal", "complete", 0, true),
        row("r3", "acme/acme-app", "incomplete", 0, true),
        row("r4", ".tmpIo1hw2", "interrupted", 0, true),
    ]);
    assert!(
        html.contains("Command line runs outside every project"),
        "{html}"
    );
    assert!(html.contains("2 complete runs, 4 in all"), "{html}");
    assert!(
        html.contains("acme/widget") && html.contains("acme/portal"),
        "{html}"
    );
    assert!(
        !html.contains("acme/acme-app") && !html.contains(".tmpIo1hw2"),
        "runs that did not finish are one filter away: {html}"
    );
    assert_eq!(rows_in(&html), 2, "{html}");
}

/// Twin: the filter shows the other runs, each with its own status in its row.
#[test]
fn the_status_filter_shows_the_runs_that_did_not_finish() {
    let query = OutsideQuery {
        status: Some(OutsideStatus::Incomplete),
        ..OutsideQuery::default()
    };
    let html = render_with(
        vec![
            row("r1", "acme/widget", "complete", 2, true),
            row("r3", "acme/acme-app", "incomplete", 0, true),
        ],
        query,
    );
    assert!(
        html.contains("1 run that did not finish, 2 in all"),
        "{html}"
    );
    assert!(
        html.contains("acme/acme-app") && html.contains("did not finish"),
        "{html}"
    );
    assert!(!html.contains("acme/widget"), "{html}");
}

/// The columns, in the issue's order, and the heading and two-sentence intro above them.
#[test]
fn the_table_has_the_columns_and_the_two_sentence_intro() {
    let html = render(vec![row("r1", "acme/widget", "complete", 2, true)]);
    let order = [
        "When",
        "Folders or repositories",
        "Status",
        "Backend",
        "Session files",
    ];
    let mut at = 0;
    for header in order {
        let found = html[at..]
            .find(header)
            .unwrap_or_else(|| panic!("{header} after {at}: {html}"));
        at += found + header.len();
    }
    assert!(
        html.contains(camerata_ui_core::outside_runs::LEDE),
        "{html}"
    );
    assert!(html.contains("Search folders and repositories"), "{html}");
}

/// "Delete source" is on a row that lists sessions, and "Import into a project" on a complete
/// run only: a run that did not finish keeps neither import nor (with no session) delete.
#[test]
fn import_is_offered_on_a_complete_row_only_and_delete_where_sessions_are_listed() {
    let all = OutsideQuery {
        status: None,
        ..OutsideQuery::default()
    };
    let html = render_with(
        vec![
            row("r1", "acme/widget", "complete", 2, true),
            row("r3", "acme/acme-app", "incomplete", 0, true),
            row("r4", "acme/gadget", "interrupted", 3, true),
        ],
        all,
    );
    assert_eq!(rows_in(&html), 3, "{html}");
    assert_eq!(html.matches(">Import into a project<").count(), 1, "{html}");
    assert_eq!(html.matches(">Delete source<").count(), 2, "{html}");
}

/// #997 item 1: a run whose record cannot be read shows as "unreadable" with its note, and its
/// Delete source is offered; it has no import.
#[test]
fn an_unreadable_run_is_a_row_with_the_note_and_delete_source() {
    let query = OutsideQuery {
        status: Some(OutsideStatus::Unreadable),
        ..OutsideQuery::default()
    };
    let unreadable: OutsideRun = serde_json::from_value(serde_json::json!({
        "id": "r7", "status": "unreadable",
        "session_files": { "state": "listed", "listed": 1, "left": 1 },
        "session_files_line": LISTED, "can_delete_source": true, "can_import": false
    }))
    .unwrap();
    let html = render_with(vec![unreadable], query);
    assert!(html.contains("1 unreadable run, 1 in all"), "{html}");
    assert!(html.contains("run record could not be read"), "{html}");
    assert!(html.contains(">Delete source<"), "{html}");
    assert!(!html.contains("Import into a project"), "{html}");
}

/// The scale rule: 120 complete runs are paged at 50, so the table's first page holds 50 rows
/// (the browser click-through counts them on screen over 500 runs) and the count says all 120.
#[test]
fn a_long_list_is_paged_at_fifty_and_counted() {
    let runs: Vec<OutsideRun> = (0..120)
        .map(|i| {
            row(
                &format!("r{i:03}"),
                &format!("acme/leftover-{i:03}"),
                "complete",
                0,
                true,
            )
        })
        .collect();
    let html = render(runs.clone());
    assert!(html.contains("120 complete runs, 120 in all"), "{html}");
    let shown = visible(&runs, &OutsideQuery::default());
    let state = outside_state(&shown);
    assert_eq!(state.page_size, PAGE_SIZE);
    assert_eq!(state.rows.len(), 120);
    assert_eq!(chorale_core::visible_rows(&state).len(), PAGE_SIZE);
}

/// Every column that shows a value sorts, on the value it shows: ascending then descending, a run
/// with an unknown value (an unreadable record) last either way is chorale's own rule, so the
/// check is that the shown order follows the column's own cell values.
#[test]
fn every_column_but_the_actions_sorts_on_its_own_values() {
    use chorale_core::SortAction;
    let mut unreadable = row("r7", "", "unreadable", 1, false);
    unreadable.repos.clear();
    unreadable.started.clear();
    unreadable.backend_label.clear();
    let runs = vec![
        row("r1", "acme/widget", "complete", 2, true),
        row("r2", "acme/portal", "incomplete", 0, true),
        unreadable,
        row("r4", ".tmpIo1hw2", "interrupted", 5, true),
    ];
    let all = OutsideQuery {
        status: None,
        ..OutsideQuery::default()
    };
    let columns = outside_columns();
    assert_eq!(columns.len(), 6);
    for column in &columns {
        if column.id.as_str() == "actions" {
            assert!(
                !column.sortable,
                "the actions column holds no value to sort on"
            );
            continue;
        }
        assert!(column.sortable, "{} sorts", column.id);
        let mut state = outside_state(&visible(&runs, &all));
        state = chorale_core::toggle_sort(&state, column.id, SortAction::Replace);
        let values: Vec<chorale_core::CellValue> = chorale_core::visible_rows(&state)
            .iter()
            .map(|r| (column.accessor)(r))
            .collect();
        for pair in values.windows(2) {
            assert_ne!(
                pair[0].cmp_for_sort(&pair[1]),
                std::cmp::Ordering::Greater,
                "{} ascending: {values:?}",
                column.id
            );
        }
    }
}

/// Nothing to list and nothing to say renders nothing.
#[test]
fn no_run_renders_nothing() {
    assert_eq!(render(Vec::new()), "");
}

/// A list with runs but none complete still shows the table, the count and a way on.
#[test]
fn a_list_with_no_complete_run_says_so_and_keeps_the_filters() {
    let html = render(vec![row("r3", "acme/acme-app", "incomplete", 0, true)]);
    assert!(html.contains("0 complete runs, 1 in all"), "{html}");
    assert!(html.contains("No run matches"), "{html}");
    assert!(html.contains("outside-runs-status"), "{html}");
}

/// The real panel reads the list from the server and draws the default view.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_panel_reads_the_servers_list_and_shows_the_default_view() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/inspections/outside"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(serde_json::json!({ "runs": [
                row_json("r1", "acme/widget", "complete", 2, true),
                row_json("r3", "acme/acme-app", "incomplete", 0, true),
            ]})),
        )
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut vdom = VirtualDom::new(|| {
        rsx! { OutsideRunsPanel { projects: vec![("p1".to_string(), "Acme".to_string())] } }
    });
    vdom.rebuild_in_place();
    let until = tokio::time::Instant::now() + std::time::Duration::from_millis(800);
    while tokio::time::Instant::now() < until {
        let _ =
            tokio::time::timeout(std::time::Duration::from_millis(10), vdom.wait_for_work()).await;
        vdom.render_immediate_to_vec();
    }
    let html = dioxus_ssr::render(&vdom);
    assert!(html.contains("1 complete run, 2 in all"), "{html}");
    assert!(
        html.contains("acme/widget") && !html.contains("acme/acme-app"),
        "{html}"
    );
}

/// Pump the virtual DOM for `ms` and return the click listeners its edits created.
fn click(vdom: &mut VirtualDom, id: ElementId) {
    use std::any::Any;
    use std::rc::Rc;
    let data: Box<dyn Any> = Box::new(dioxus::html::SerializedMouseData::default());
    let platform: Rc<dyn Any> = Rc::new(dioxus::html::PlatformEventData::new(data));
    vdom.runtime()
        .handle_event("click", dioxus::dioxus_core::Event::new(platform, true), id);
}

/// A refused import shows the server's reason on the row and keeps the choice open.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_refused_import_shows_the_reason_on_the_row() {
    let server = MockServer::start().await;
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

    let mut vdom = VirtualDom::new(import_control);
    let first = first_click(&mut vdom);
    click(&mut vdom, first);
    let choice = listeners_after(&mut vdom, 200).await;
    click(&mut vdom, named(&choice, "click")[1]);
    let _ = listeners_after(&mut vdom, 500).await;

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
