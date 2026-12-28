//! An export from **Saved inspections**, where no results are on the screen (#1713, third look): it
//! reads the decisions first as well, and knows what still waits in the app.

use super::whole::{a_waiting_group, take_it_back, unsynced_at_an_export, LOCKED};
use super::*;
use crate::cockpit::review_shell::OpenInspection;
use crate::cockpit::scan::decision_desk::TAKE_BACK_CONTROL;
use crate::cockpit::tree::UNDO_CONTROL;

/// The export panel of a saved inspection, with nothing of the results around it.
#[component]
fn SavedExport(id: String) -> Element {
    let opened = use_signal(|| Some(id));
    use_context_provider(|| OpenInspection(opened));
    let dispositions = use_signal(std::collections::HashMap::new);
    rsx! {
        AuditReportExportPanel { project_id: "p1".to_string(), dispositions }
    }
}

/// The results, and **Saved inspections** once they are left.
fn results_then_saved() -> Element {
    app(false, || rsx! { SavedExport { id: "insp-1" } })
}

/// The app just started, on the latest inspection under **Saved inspections**.
fn saved() -> Element {
    app(true, || rsx! { SavedExport { id: "insp-1" } })
}

/// The same with an earlier inspection.
fn saved_earlier() -> Element {
    app(true, || rsx! { SavedExport { id: "insp-0" } })
}

async fn leave(screen: &mut Mounted) {
    screen.click(LEAVE);
    export_is_offered(screen).await;
}

async fn export_is_offered(screen: &mut Mounted) {
    screen
        .until("the export", |html| {
            html.contains(EXPORT_CONTROL) && under(html, "all").is_none()
        })
        .await;
    screen.pump(200).await;
}

/// Something goes wrong at the server, or is over.
type Fault = fn(&mut Held, bool);

const NOT_READ: &str = camerata_ui_core::export_panel::DECISIONS_NOT_READ;
const NOT_OPEN: &str = camerata_ui_core::export_panel::PROJECT_NOT_OPEN;

/// A decision got no answer and was taken back. Its request arrives when the reviewer is under
/// **Saved inspections**: it is taken back before the package is made.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn an_export_there_never_holds_a_decision_that_was_taken_back_and_arrived_late() {
    let (server, _env) = Server::start(&[FIRST, SECOND], &[]).await;
    let mut screen = Mounted::mount_app(results_then_saved);
    with_a_decision_that_waits(&mut screen, &server).await;
    let reads = server.with(|held| held.store_reads);
    screen.click(UNDO_CONTROL);
    until_server(&mut screen, "a read since", || {
        server.with(|held| held.store_reads) > reads
    })
    .await;
    table_reads(&mut screen, 2, 2).await;
    screen
        .until("nothing waits", |html| !not_stored(html))
        .await;
    screen.pump(600).await;
    leave(&mut screen).await;
    server.with(|held| held.takes_no_decision = false);
    let sent = server.with(|held| held.asked[0].clone());
    server.arrives_late(&sent);

    assert_eq!(unsynced_at_an_export(&mut screen, &server).await, 0);
    assert_eq!(server.with(|held| held.in_force_at_export), 0);
    assert_eq!(server.holds(FIRST), (None, 1));
}

/// A group decision still waits: the export is told, as it is on the results.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn an_export_there_is_told_of_a_decision_that_still_waits() {
    let (server, _env) = Server::start(&[FIRST, SECOND], &[]).await;
    let mut screen = Mounted::mount_app(results_then_saved);
    a_waiting_group(&mut screen, &server).await;
    leave(&mut screen).await;
    assert!(unsynced_at_an_export(&mut screen, &server).await > 0);

    server.with(|held| held.takes_no_group = false);
    until_server(&mut screen, "the group", || server.holds(SECOND).1 == 1).await;
    assert_eq!(unsynced_at_an_export(&mut screen, &server).await, 0);
}

/// The app was started again and the results have not been opened: what waits is in the saved draft
/// only. The export is told of it, it is sent, and the results find it stored once.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn after_a_restart_an_export_there_knows_what_waits_in_the_saved_draft() {
    let (server, _env) = Server::start(&[FIRST, SECOND], &[FIRST]).await;
    server.with(|held| held.takes_no_decision = true);
    let mut screen = Mounted::mount_app(saved);
    export_is_offered(&mut screen).await;
    assert_eq!(unsynced_at_an_export(&mut screen, &server).await, 1);

    server.with(|held| held.takes_no_decision = false);
    until_server(&mut screen, "the row", || server.holds(FIRST).1 == 1).await;
    assert_eq!(unsynced_at_an_export(&mut screen, &server).await, 0);
    assert_eq!(server.with(|held| held.draft_reads), 1, "once");

    screen.click(LEAVE);
    let html = table_reads(&mut screen, 1, 2).await;
    assert_eq!(under(&html, "confirmed"), Some(1), "{html}");
    screen.pump(500).await;
    assert_eq!(server.holds(FIRST), (Some(DecisionState::Confirmed), 1));
}

/// Nothing goes out while nobody can say what waits: the draft cannot be read, the server has
/// another project open by now, or none, or the store cannot be read. It says which, because only
/// one of them is over in a moment. The next press goes through and still knows what waited.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn an_export_there_does_not_go_out_when_nobody_can_say_what_waits() {
    let faults: [(Fault, &str); 4] = [
        (|held, on| held.draft_gone = on, NOT_READ),
        (
            |held, on| held.active = if on { "p2" } else { "p1" }.to_string(),
            NOT_OPEN,
        ),
        (
            |held, on| held.active = if on { "" } else { "p1" }.to_string(),
            NOT_OPEN,
        ),
        (|held, on| held.gone = on, NOT_READ),
    ];
    for (n, (fault, why)) in faults.into_iter().enumerate() {
        let (server, _env) = Server::start(&[FIRST, SECOND], &[FIRST]).await;
        let mut screen = Mounted::mount_app(saved);
        export_is_offered(&mut screen).await;
        server.with(|held| fault(held, true));
        screen.click(EXPORT_CONTROL);
        screen.until("the reason", |html| html.contains(why)).await;
        screen.pump(300).await;
        assert!(exports(&server).is_empty(), "fault {n}");

        server.with(|held| fault(held, false));
        assert_eq!(unsynced_at_an_export(&mut screen, &server).await, 0);
        assert_eq!(server.holds(FIRST).1, 1, "fault {n}: it is in the package");
    }
}

/// An earlier inspection is exported with the decisions it had when the next one replaced it. One of
/// them may still wait here, so the server is told what waits and when it was decided: it knows
/// which of them are the inspection's own (review of 663300d3, Later 1).
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn an_export_of_an_earlier_inspection_says_what_waits_and_when_it_was_decided() {
    let (server, _env) = Server::start(&[FIRST, SECOND], &[FIRST]).await;
    server.with(|held| held.takes_no_decision = true);
    let mut screen = Mounted::mount_app(saved_earlier);
    export_is_offered(&mut screen).await;
    assert_eq!(unsynced_at_an_export(&mut screen, &server).await, 1);
    let told = server.with(|held| held.decided_at_export.clone());
    assert_eq!(told, ["2026-12-22T09:00:00Z"], "the moment in the draft");

    server.with(|held| held.takes_no_decision = false);
    until_server(&mut screen, "the row", || server.holds(FIRST).1 == 1).await;
    assert_eq!(unsynced_at_an_export(&mut screen, &server).await, 0);
}

/// The server refuses a decision that waits. The refused export says which one and why, and the
/// button there takes it back: the next export is told of nothing (review of 663300d3, Later 2).
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_refused_decision_is_taken_back_where_the_export_is_refused() {
    let (server, _env) = Server::start(&[FIRST, SECOND], &[]).await;
    let mut screen = Mounted::mount_app(results_then_saved);
    a_waiting_group(&mut screen, &server).await;
    leave(&mut screen).await;
    server.with(|held| {
        held.refuses = Some(LOCKED.to_string());
        held.takes_no_group = false;
    });
    assert!(unsynced_at_an_export(&mut screen, &server).await > 0);
    take_it_back(&mut screen, "on 2 rows").await;
    assert_eq!(unsynced_at_an_export(&mut screen, &server).await, 0);

    screen.click(LEAVE);
    table_reads(&mut screen, 2, 2).await;
}

/// The same after a restart, for a decision on one row that the server refuses only after the
/// export: the line comes by itself. On the results it is said there and not twice.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_decision_refused_after_the_export_is_said_there_too() {
    let (server, _env) = Server::start(&[FIRST, SECOND], &[FIRST]).await;
    server.with(|held| held.takes_no_decision = true);
    let mut screen = Mounted::mount_app(saved);
    export_is_offered(&mut screen).await;
    assert_eq!(unsynced_at_an_export(&mut screen, &server).await, 1);
    let html = screen
        .until("the refusal", |html| html.contains("export-refusal"))
        .await;
    assert!(!html.contains(TAKE_BACK_CONTROL), "{html}");
    server.with(|held| {
        held.refuses = Some(LOCKED.to_string());
        held.takes_no_decision = false;
    });
    screen
        .until("the reason", |html| html.contains(LOCKED))
        .await;

    screen.click(LEAVE);
    table_reads(&mut screen, 1, 2).await;
    assert_eq!(unsynced_at_an_export(&mut screen, &server).await, 1);
    let html = screen
        .until("the refusal", |html| html.contains("export-refusal"))
        .await;
    assert_eq!(html.matches(TAKE_BACK_CONTROL).count(), 1, "{html}");
    screen.click(LEAVE);
    export_is_offered(&mut screen).await;
    assert_eq!(unsynced_at_an_export(&mut screen, &server).await, 1);
    take_it_back(&mut screen, "Take back Confirmed on src/a.rs").await;
    assert_eq!(unsynced_at_an_export(&mut screen, &server).await, 0);
}
