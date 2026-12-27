//! An export from **Saved inspections**, where no results are on the screen (#1713, third look): it
//! reads the decisions first as well, and knows what still waits in the app.

use super::whole::{a_waiting_group, unsynced_at_an_export};
use super::*;
use crate::cockpit::review_shell::OpenInspection;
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

const NOT_READ: &str = camerata_ui_core::export_panel::DECISIONS_NOT_READ;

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
/// another project open by now, or the store cannot be read. The next press goes through and still
/// knows what waited.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn an_export_there_does_not_go_out_when_nobody_can_say_what_waits() {
    let faults: [fn(&mut Held, bool); 3] = [
        |held, on| held.draft_gone = on,
        |held, on| held.active = if on { "p2" } else { "p1" }.to_string(),
        |held, on| held.gone = on,
    ];
    for (n, fault) in faults.into_iter().enumerate() {
        let (server, _env) = Server::start(&[FIRST, SECOND], &[FIRST]).await;
        let mut screen = Mounted::mount_app(saved);
        export_is_offered(&mut screen).await;
        server.with(|held| fault(held, true));
        screen.click(EXPORT_CONTROL);
        screen
            .until("the reason", |html| html.contains(NOT_READ))
            .await;
        screen.pump(300).await;
        assert!(exports(&server).is_empty(), "fault {n}");

        server.with(|held| fault(held, false));
        assert_eq!(unsynced_at_an_export(&mut screen, &server).await, 0);
        assert_eq!(server.holds(FIRST).1, 1, "fault {n}: it is in the package");
    }
}

/// An earlier inspection is exported with the decisions it had when the next one replaced it. What
/// waits now is not about it and does not hold it.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn an_export_of_an_earlier_inspection_does_not_wait_for_what_is_decided_now() {
    let (server, _env) = Server::start(&[FIRST, SECOND], &[FIRST]).await;
    server.with(|held| held.takes_no_decision = true);
    let mut screen = Mounted::mount_app(saved_earlier);
    export_is_offered(&mut screen).await;
    assert_eq!(unsynced_at_an_export(&mut screen, &server).await, 0);
    assert_eq!(server.with(|held| held.store_reads), 0);
}
