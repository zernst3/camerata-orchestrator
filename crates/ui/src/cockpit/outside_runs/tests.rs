//! The Projects home's table of runs outside every project (#906, #1135, #1557), on the real
//! components: rendered from one page of the server's rows, and the import control and "Delete all
//! matching" clicked the way a person does against a mock server (wiremock) that stands in for the
//! app's server. The table's search, filters, deletes and pages are clicked in a real browser in
//! `crates/ui/tests/clickthrough_outside_runs.rs`; the query, counts and plans are unit tested in
//! `camerata_ui_core::outside_runs::view`, and the filtering itself in the server.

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
        "can_delete_source": sessions > 0, "can_import": can_import,
        "can_delete_run": status != "live"
    })
}

fn row(id: &str, repo: &str, status: &str, sessions: usize, can_import: bool) -> OutsideRun {
    serde_json::from_value(row_json(id, repo, status, sessions, can_import)).unwrap()
}

/// One page as the server answers: `runs`, `matched` runs for the query and `total` in all.
fn page(runs: Vec<OutsideRun>, matched: usize, total: usize) -> OutsideRuns {
    OutsideRuns {
        runs,
        total,
        matched,
        matched_other_project: 0,
        offset: 0,
        backends: vec!["Claude Code subscription".to_string()],
    }
}

thread_local! {
    static PAGE: std::cell::RefCell<(OutsideRuns, OutsideQuery, usize)> =
        std::cell::RefCell::new((OutsideRuns::default(), OutsideQuery::default(), 0));
}

fn list_app() -> Element {
    let (page, query, offset) = PAGE.with(|p| p.borrow().clone());
    rsx! {
        OutsideRunsList {
            page,
            query,
            offset,
            projects: vec![("p1".to_string(), "Acme".to_string())],
            imported: None,
            on_query: move |_| {},
            on_changed: move |_| {},
            on_imported: move |_| {},
        }
    }
}

fn render_at(page: OutsideRuns, query: OutsideQuery, offset: usize) -> String {
    PAGE.with(|p| *p.borrow_mut() = (page, query, offset));
    let mut vdom = VirtualDom::new(list_app);
    vdom.rebuild_in_place();
    dioxus_ssr::render(&vdom)
}

fn render_with(page: OutsideRuns, query: OutsideQuery) -> String {
    render_at(page, query, 0)
}

fn render(page: OutsideRuns) -> String {
    render_with(page, OutsideQuery::default())
}

fn all_statuses() -> OutsideQuery {
    OutsideQuery {
        status: None,
        ..OutsideQuery::default()
    }
}

/// How many table rows the HTML holds.
fn rows_in(html: &str) -> usize {
    html.matches("outside-run-row").count()
}

/// The default view's page (the complete runs the server matched) is drawn with the count above
/// the table: how many match and how many runs there are in all.
#[test]
fn the_default_view_draws_the_servers_page_with_the_count() {
    let html = render(page(
        vec![
            row("r1", "acme/widget", "complete", 2, true),
            row("r2", "acme/portal", "complete", 0, true),
        ],
        2,
        4,
    ));
    assert!(html.contains("Runs outside every project"), "{html}");
    assert!(html.contains("2 complete runs, 4 in all"), "{html}");
    assert!(
        html.contains("acme/widget") && html.contains("acme/portal"),
        "{html}"
    );
    assert_eq!(rows_in(&html), 2, "{html}");
}

/// Twin: another status's page, each row with its own status, and the count for that status.
#[test]
fn the_status_filter_draws_the_runs_that_did_not_finish() {
    let query = OutsideQuery {
        status: Some(OutsideStatus::Incomplete),
        ..OutsideQuery::default()
    };
    let html = render_with(
        page(
            vec![row("r3", "acme/acme-app", "incomplete", 0, true)],
            1,
            2,
        ),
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
}

/// The columns, in the issue's order, and the heading and two-sentence intro above them.
#[test]
fn the_table_has_the_columns_and_the_two_sentence_intro() {
    let html = render(page(
        vec![row("r1", "acme/widget", "complete", 2, true)],
        1,
        1,
    ));
    let order = [
        "When",
        "Folders or repositories",
        "Status",
        "Project",
        "Started from",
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
    let html = render_with(
        page(
            vec![
                row("r1", "acme/widget", "complete", 2, true),
                row("r3", "acme/acme-app", "incomplete", 0, true),
                row("r4", "acme/gadget", "interrupted", 3, true),
            ],
            3,
            3,
        ),
        all_statuses(),
    );
    assert_eq!(rows_in(&html), 3, "{html}");
    assert_eq!(html.matches(">Import into a project<").count(), 1, "{html}");
    assert_eq!(html.matches(">Delete source<").count(), 2, "{html}");
}

/// #1557: an app run saved without a project is listed here too, said as started from the app.
#[test]
fn an_app_run_with_no_project_is_a_row_started_from_the_app() {
    let mut app_run = row("r5", "acme/app", "incomplete", 0, false);
    app_run.origin = "cockpit".to_string();
    let html = render_with(page(vec![app_run], 1, 1), all_statuses());
    assert_eq!(rows_in(&html), 1, "{html}");
    assert!(html.contains(">app<"), "{html}");
    assert!(!html.contains(">Import into a project<"), "{html}");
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
        "session_files_line": LISTED, "can_delete_source": true, "can_import": false,
        "can_delete_run": true
    }))
    .unwrap();
    let html = render_with(page(vec![unreadable], 1, 1), query);
    assert!(html.contains("1 unreadable run, 1 in all"), "{html}");
    assert!(html.contains("run record could not be read"), "{html}");
    assert!(html.contains(">Delete source<"), "{html}");
    assert!(!html.contains("Import into a project"), "{html}");
}

/// The scale rule (#1557): the server sends one page of 50 of the 11,323 matches; the table draws
/// those 50, the line under it says which rows they are, Previous is off on the first page and
/// Next is on, and "Delete all" names every match, not the page.
#[test]
fn one_page_of_many_is_drawn_with_where_it_is_and_the_way_to_the_next() {
    let runs: Vec<OutsideRun> = (0..PAGE_SIZE)
        .map(|i| {
            row(
                &format!("r{i:03}"),
                &format!(".tmp{i:04}"),
                "incomplete",
                0,
                false,
            )
        })
        .collect();
    let query = OutsideQuery {
        status: Some(OutsideStatus::Incomplete),
        ..OutsideQuery::default()
    };
    let html = render_with(page(runs.clone(), 11_323, 12_276), query.clone());
    assert!(
        html.contains("11323 runs that did not finish, 12276 in all"),
        "{html}"
    );
    // The table draws the rows in view of the 50 it holds (chorale virtualizes the page), never
    // more than the page.
    let drawn = rows_in(&html);
    assert!(drawn > 0 && drawn <= PAGE_SIZE, "{drawn} rows: {html}");
    assert!(html.contains("Rows 1 to 50 of 11,323"), "{html}");
    assert!(html.contains(">Delete all 11,323 matching<"), "{html}");
    let previous = html
        .split("outside-runs-previous")
        .nth(1)
        .and_then(|rest| rest.split('>').next())
        .unwrap_or_default();
    assert!(previous.contains("disabled=true"), "{previous}");
    let next = html
        .split("outside-runs-next")
        .nth(1)
        .and_then(|rest| rest.split('>').next())
        .unwrap_or_default();
    assert!(!next.contains("disabled=true"), "{next}");

    // The last page: Next is off.
    let last = render_at(page(runs[..23].to_vec(), 11_323, 12_276), query, 11_300);
    assert!(last.contains("Rows 11301 to 11323 of 11,323"), "{last}");
    let next = last
        .split("outside-runs-next")
        .nth(1)
        .and_then(|rest| rest.split('>').next())
        .unwrap_or_default();
    assert!(next.contains("disabled=true"), "{next}");
}

/// The server orders and pages the rows, so no column sorts: a sort of one page would claim an
/// order the other pages do not follow.
#[test]
fn no_column_sorts_a_page_on_its_own() {
    let columns = outside_columns();
    assert_eq!(columns.len(), 8);
    assert!(columns.iter().all(|c| !c.sortable));
    let state = outside_state(&[row("r1", "acme/widget", "complete", 0, true)]);
    assert_eq!(state.page_size, PAGE_SIZE);
}

/// Nothing to list and nothing to say renders nothing.
#[test]
fn no_run_renders_nothing() {
    assert_eq!(render(page(Vec::new(), 0, 0)), "");
}

/// A list with runs but none complete still shows the table, the count and a way on, and offers
/// no "Delete all".
#[test]
fn a_list_with_no_complete_run_says_so_and_keeps_the_filters() {
    let html = render(page(Vec::new(), 0, 1));
    assert!(html.contains("0 complete runs, 1 in all"), "{html}");
    assert!(html.contains("No run matches"), "{html}");
    assert!(html.contains("outside-runs-status"), "{html}");
    assert!(!html.contains("outside-runs-delete-all"), "{html}");
}

/// The real panel asks the server for the default view's first page (complete runs, 50 from the
/// start) and draws it with the server's counts.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_panel_asks_the_server_for_the_default_views_first_page() {
    use wiremock::matchers::query_param;
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/inspections/outside"))
        .and(query_param("status", "complete"))
        .and(query_param("offset", "0"))
        .and(query_param("limit", "50"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "runs": [row_json("r1", "acme/widget", "complete", 2, true)],
            "total": 2, "matched": 1, "offset": 0, "backends": ["Claude Code subscription"]
        })))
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
    assert!(html.contains("acme/widget"), "{html}");
}

/// The body of every "Delete runs" request the mock server received.
async fn delete_bodies(server: &MockServer) -> Vec<serde_json::Value> {
    server
        .received_requests()
        .await
        .unwrap_or_default()
        .into_iter()
        .filter(|r| {
            r.method.as_str() == "POST" && r.url.path() == "/api/inspections/outside/delete"
        })
        .map(|r| serde_json::from_slice(&r.body).unwrap_or_default())
        .collect()
}

/// "Delete all matching" asks first, naming the count, and sends nothing until it is confirmed;
/// confirmed, it sends the view's filter with the count the owner was shown, and shows the
/// server's count of what was deleted.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn delete_all_matching_asks_then_sends_the_filter_and_the_confirmed_count() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/inspections/outside/delete"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "ok": true, "deleted": 11_323, "refused": []
        })))
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    let query = OutsideQuery {
        status: Some(OutsideStatus::Incomplete),
        ..OutsideQuery::default()
    };
    PAGE.with(|p| {
        *p.borrow_mut() = (
            page(
                vec![row("r3", ".tmpIo1hw2", "incomplete", 0, false)],
                11_323,
                12_276,
            ),
            query,
            0,
        )
    });
    // The click listener of "Delete all 11,323 matching": the one whose click shows the
    // confirmation (no row is selected, so neither bulk button is drawn, and the row has no
    // action of its own). Each candidate is tried on a fresh build of the same list; asking sends
    // nothing, so a try that opens the confirmation has sent no request.
    let built = |vdom: &mut VirtualDom| -> Vec<ElementId> {
        vdom.rebuild_to_vec()
            .edits
            .into_iter()
            .filter_map(|e| match e {
                Mutation::NewEventListener { name, id } if name == "click" => Some(id),
                _ => None,
            })
            .collect()
    };
    let candidates = built(&mut VirtualDom::new(list_app)).len();
    let mut found = None;
    for n in 0..candidates {
        let mut vdom = VirtualDom::new(list_app);
        let ids = built(&mut vdom);
        click(&mut vdom, ids[n]);
        vdom.render_immediate_to_vec();
        if dioxus_ssr::render(&vdom).contains("Camerata will delete every run this view matches") {
            found = Some(n);
            break;
        }
    }
    let delete_all = found.expect("a click listener opens the Delete all matching confirmation");
    assert!(
        delete_bodies(&server).await.is_empty(),
        "finding the button sent nothing"
    );
    let mut vdom = VirtualDom::new(list_app);
    let ids = built(&mut vdom);
    click(&mut vdom, ids[delete_all]);
    let asked = listeners_after(&mut vdom, 200).await;
    let html = dioxus_ssr::render(&vdom);
    assert!(
        html.contains("(11323 runs that did not finish)") && html.contains("cannot be undone"),
        "{html}"
    );
    assert!(
        delete_bodies(&server).await.is_empty(),
        "asking sends nothing"
    );
    // Cancel, then the confirm button.
    let clicks = named(&asked, "click");
    click(&mut vdom, clicks[1]);
    let _ = listeners_after(&mut vdom, 500).await;
    assert_eq!(
        delete_bodies(&server).await,
        vec![serde_json::json!({
            "matching": { "status": "incomplete" },
            "expected": 11_323
        })]
    );
    let html = dioxus_ssr::render(&vdom);
    assert!(
        html.contains("11,323 runs were deleted from this machine."),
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

/// A page of two matches, one of them started in a project this data folder does not hold.
fn mixed_page() -> OutsideRuns {
    let mut elsewhere = row_json("r1", "acme/widget", "complete", 0, false);
    elsewhere["other_project"] = serde_json::json!(true);
    let mut none = row_json("r2", "acme/portal", "complete", 0, false);
    none["other_project"] = serde_json::json!(false);
    serde_json::from_value(serde_json::json!({
        "runs": [elsewhere, none], "total": 2, "matched": 2, "offset": 0,
        "matched_other_project": 1, "backends": ["Claude Code subscription"]
    }))
    .unwrap()
}

/// The row of a run that records a project this data folder does not hold says so, and the intro
/// says what such a run may be. The row of a run with no project says nothing of the kind.
#[test]
fn a_run_started_in_another_project_says_so_on_its_row() {
    let html = render(mixed_page());
    assert_eq!(
        html.matches("may be in another data folder").count(),
        1,
        "{html}"
    );
    assert!(
        html.contains("may belong to a project in another Camerata data folder"),
        "the intro: {html}"
    );
    assert!(!html.contains("belong to no project"), "{html}");
}

/// The click listeners of a fresh build of the list, in order.
fn click_ids(vdom: &mut VirtualDom) -> Vec<ElementId> {
    vdom.rebuild_to_vec()
        .edits
        .into_iter()
        .filter_map(|e| match e {
            Mutation::NewEventListener { name, id } if name == "click" => Some(id),
            _ => None,
        })
        .collect()
}

/// The list over `page` with the confirmation of "Delete all matching" open. Each button is tried
/// on a fresh build; asking sends nothing.
fn asking_to_delete_all(page: OutsideRuns) -> VirtualDom {
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    PAGE.with(|p| *p.borrow_mut() = (page, OutsideQuery::default(), 0));
    let buttons = click_ids(&mut VirtualDom::new(list_app)).len();
    for n in 0..buttons {
        let mut vdom = VirtualDom::new(list_app);
        let ids = click_ids(&mut vdom);
        click(&mut vdom, ids[n]);
        vdom.render_immediate_to_vec();
        if dioxus_ssr::render(&vdom).contains("delete every run this view matches") {
            return vdom;
        }
    }
    panic!("no button opens the confirmation");
}

/// The confirmation names how many of the runs were started in a project that may be another data
/// folder's, before anything is deleted.
#[test]
fn the_confirmation_names_how_many_runs_may_be_another_data_folders() {
    let html = dioxus_ssr::render(&asking_to_delete_all(mixed_page()));
    assert!(
        html.contains(
            "1 of them was started in a project and may belong to a project in another Camerata \
             data folder."
        ),
        "{html}"
    );
}

/// Changing the search closes an open confirmation: what it named may no longer be on the screen.
#[test]
fn changing_the_search_closes_an_open_confirmation() {
    let mut vdom = asking_to_delete_all(mixed_page());
    let mut fresh = VirtualDom::new(list_app);
    let search = fresh
        .rebuild_to_vec()
        .edits
        .into_iter()
        .find_map(|e| match e {
            Mutation::NewEventListener { name, id } if name == "input" => Some(id),
            _ => None,
        })
        .expect("the search field");
    let data: Box<dyn std::any::Any> = Box::new(dioxus::html::SerializedFormData::new(
        "acme".to_string(),
        Vec::new(),
    ));
    let platform: std::rc::Rc<dyn std::any::Any> =
        std::rc::Rc::new(dioxus::html::PlatformEventData::new(data));
    vdom.runtime().handle_event(
        "input",
        dioxus::dioxus_core::Event::new(platform, true),
        search,
    );
    vdom.render_immediate_to_vec();
    let html = dioxus_ssr::render(&vdom);
    assert!(
        !html.contains("delete every run this view matches"),
        "{html}"
    );
}

/// A refused "Delete source" on a row shows the reason and the action stays, so it can be tried
/// again.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_refused_delete_source_shows_the_reason_and_keeps_the_action() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/inspections/r1/delete-source"))
        .respond_with(ResponseTemplate::new(409).set_body_json(serde_json::json!({
            "ok": false, "code": "run_imported",
            "message": "Run r1 was imported into a project. Delete the source from that project instead."
        })))
        .expect(1)
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    PAGE.with(|p| {
        *p.borrow_mut() = (
            page(vec![row("r1", "acme/widget", "complete", 2, false)], 1, 1),
            OutsideQuery::default(),
            0,
        );
    });
    // The table draws its rows once more after the first build, so each try starts from a list that
    // has settled: what the click then draws is the confirmation alone.
    let mut asked = None;
    let mut n = 0;
    while asked.is_none() {
        let mut vdom = VirtualDom::new(list_app);
        let mut ids = click_ids(&mut vdom);
        ids.extend(named(&listeners_after(&mut vdom, 50).await, "click"));
        click(
            &mut vdom,
            *ids.get(n).expect("a button asks to delete the files"),
        );
        let opened: Vec<ElementId> = named(&listeners_after(&mut vdom, 50).await, "click");
        if dioxus_ssr::render(&vdom).contains("Camerata will remove the Claude Code session files")
        {
            asked = Some((vdom, opened));
        }
        n += 1;
    }
    let (mut vdom, opened) = asked.expect("the confirmation is open");
    // Cancel, then the confirm button.
    click(&mut vdom, opened[1]);
    let _ = listeners_after(&mut vdom, 500).await;
    let html = dioxus_ssr::render(&vdom);
    assert!(html.contains("was imported into a project"), "{html}");
    assert!(html.contains(">Delete source<"), "{html}");
}

/// **Import into a project** on a row opens above the table, where nothing cuts it off, and names
/// its run. Asking for a delete takes its place, and another search closes it.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn an_import_opens_above_the_table_and_gives_way_to_the_next_question() {
    let mut a = row("r9", "acme/widget", "complete", 2, true);
    a.started = "2026-12-01T10:00:00Z".to_string();
    PAGE.with(|p| {
        *p.borrow_mut() = (page(vec![a], 1, 1), OutsideQuery::default(), 0);
    });
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    let mut n = 0;
    let (mut vdom, ids) = loop {
        let mut vdom = VirtualDom::new(list_app);
        let mut ids = click_ids(&mut vdom);
        ids.extend(named(&listeners_after(&mut vdom, 50).await, "click"));
        let id = *ids.get(n).expect("a button opens the import");
        click(&mut vdom, id);
        let _ = listeners_after(&mut vdom, 50).await;
        if dioxus_ssr::render(&vdom).contains("outside-run-import-confirm") {
            break (vdom, ids);
        }
        n += 1;
    };
    let html = dioxus_ssr::render(&vdom);
    let block = html
        .find("outside-run-import-confirm")
        .expect("the Import button");
    let table = html
        .find("class=\"outside-runs-table\"")
        .expect("the table");
    assert!(block < table, "above the table, not in a cell: {html}");
    assert!(
        html.contains("Import into a project: acme/widget, started 2026-12-01T10:00:00Z"),
        "{html}"
    );
    // Whatever else is pressed, a delete's question never stands beside the import's.
    for id in ids {
        click(&mut vdom, id);
        let _ = listeners_after(&mut vdom, 50).await;
        let html = dioxus_ssr::render(&vdom);
        assert!(
            !(html.contains("outside-runs-confirm\"")
                && html.contains("outside-run-import-confirm")),
            "one question at a time: {html}"
        );
    }
}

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

fn saved_row() -> camerata_ui_core::saved_inspections::SavedInspection {
    serde_json::from_value(serde_json::json!({
        "id": "r9", "started": "2026-12-01T10:00:00Z", "repos": ["acme/widget"],
        "status": "complete", "origin": "cli", "remaining_parts": 0, "estimate_usd": 0.0,
        "resumable_here": false, "reasons": [],
        "can_import": true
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
/// into a project" and no "Delete source" of its own (the table on the Projects home deletes the
/// session files of a run no project owns). With no open project, no import is offered.
#[test]
fn the_inspection_screen_lists_a_run_to_import_with_the_action() {
    let html = render_screen(vec![saved_row()], Some("p1"));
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

    assert_eq!(render_screen(vec![saved_row()], None), "");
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

    SCREEN.with(|s| *s.borrow_mut() = (vec![saved_row()], Some("p1".to_string())));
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
