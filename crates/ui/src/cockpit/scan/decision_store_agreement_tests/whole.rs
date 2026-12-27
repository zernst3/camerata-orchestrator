//! A decision that cannot be saved stays on the screen, is offered again and holds the export, for
//! every way to decide (#1713, #1805): a group, its undo, a row put back, apply to kept rows, and a
//! row the server fails at.

use super::*;
use crate::cockpit::site_detail::MOVE_TO_UNRESOLVED;
use crate::cockpit::tree::{OFFER_APPLY_KEPT_ID, PROMPT_COMMIT, UNDO_CONTROL};

/// Press the export button: the server is told how many changes are not stored.
async fn unsynced_at_an_export(screen: &mut Mounted, server: &Server) -> usize {
    let before = exports(server).len();
    screen.click(EXPORT_CONTROL);
    until_server(screen, "the export", || exports(server).len() > before).await;
    server.with(|held| held.unsynced_at_export)
}

/// The group of both rows is decided and the server takes no group decision.
async fn a_waiting_group(screen: &mut Mounted, server: &Server) {
    table_reads(screen, 2, 2).await;
    group_prompt(screen, FIRST).await;
    server.with(|held| held.takes_no_group = true);
    screen.click(PROMPT_COMMIT);
    let html = table_reads(screen, 0, 2).await;
    assert_eq!(under(&html, "tech-debt"), Some(2), "{html}");
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_waiting_group_decision_is_taken_back_with_its_undo() {
    let (server, _env) = Server::start(&[FIRST, SECOND], &[]).await;
    let mut screen = Mounted::mount_app(project);
    a_waiting_group(&mut screen, &server).await;
    screen.click(UNDO_CONTROL);
    table_reads(&mut screen, 2, 2).await;
    server.with(|held| held.takes_no_group = false);
    screen
        .until("nothing waits", |html| !not_stored(html))
        .await;
    screen.pump(500).await;
    table_reads(&mut screen, 2, 2).await;
    // One more try can have been out when it was taken back. Then its record is taken back too.
    assert_eq!(
        (server.holds(FIRST).0, server.holds(SECOND).0),
        (None, None)
    );
}

/// The app is closed while a group decision waits. It is in the saved draft: opened again, the rows
/// show it and it is stored.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_waiting_group_decision_is_still_there_after_a_restart() {
    let (server, env) = Server::start(&[FIRST, SECOND], &[]).await;
    let mut screen = Mounted::mount_app(project);
    a_waiting_group(&mut screen, &server).await;
    let asks = |held: &mut Held| held.saved["waiting_asks"].as_array().map_or(0, Vec::len);
    until_server(&mut screen, "the draft", || server.with(asks) == 1).await;
    let saved = server.with(|held| held.saved.clone());
    drop(screen);
    drop(env);

    let (server, _env) = Server::start(&[FIRST, SECOND], &[]).await;
    server.with(|held| held.draft = saved);
    let mut screen = Mounted::mount_app(project);
    until_server(&mut screen, "the group", || server.holds(SECOND).1 == 1).await;
    let html = table_reads(&mut screen, 0, 2).await;
    assert_eq!(under(&html, "tech-debt"), Some(2), "{html}");
    let once = (Some(DecisionState::TechDebtNow), 1);
    assert_eq!(
        (server.holds(FIRST), server.holds(SECOND)),
        (once.clone(), once)
    );
}

/// A row over an earlier decision, put back while the server is away: it is Unresolved on the
/// screen, an export is told, and once the server is back nothing of it is left on the row.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_row_put_back_while_the_server_is_away_is_put_back_later() {
    let (server, _env) = Server::start(&[FIRST, SECOND], &[]).await;
    server.decide_elsewhere(FIRST, DecisionState::Ignored, "an earlier word");
    server.decide_elsewhere(FIRST, DecisionState::FalsePositive, "a test id");
    let mut screen = Mounted::mount_app(project);
    table_reads(&mut screen, 1, 2).await;
    open_row(&mut screen, FIRST).await;
    server.go_away(true);
    screen.click(MOVE_TO_UNRESOLVED);
    screen.until("the line", not_stored).await;
    server.go_away(false);
    table_reads(&mut screen, 2, 2).await;
    until_server(&mut screen, "the row put back", || {
        server.holds(FIRST).0.is_none()
    })
    .await;
    screen
        .until("nothing waits", |html| !not_stored(html))
        .await;
    table_reads(&mut screen, 2, 2).await;
}

/// The undo of a group decision that was just stored gets no answer: its rows are undecided at once
/// and stay so, although the store was not read since.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_undo_of_a_stored_group_decision_waits() {
    let (server, _env) = Server::start(&[FIRST, SECOND], &[]).await;
    let mut screen = Mounted::mount_app(project);
    table_reads(&mut screen, 2, 2).await;
    group_prompt(&mut screen, FIRST).await;
    screen.click(PROMPT_COMMIT);
    table_reads(&mut screen, 0, 2).await;
    server.with(|held| held.takes_no_undo = true);
    screen.click(UNDO_CONTROL);
    let html = table_reads(&mut screen, 2, 2).await;
    assert_eq!(under(&html, "tech-debt"), Some(0), "{html}");
    screen.until("the line", not_stored).await;
    assert!(unsynced_at_an_export(&mut screen, &server).await > 0);
    server.with(|held| held.takes_no_undo = false);
    until_server(&mut screen, "the undo", || server.holds(FIRST).0.is_none()).await;
    screen
        .until("nothing waits", |html| !not_stored(html))
        .await;
    table_reads(&mut screen, 2, 2).await;
    assert_eq!(server.holds(SECOND).0, None);
}

/// **Apply to them too** while the server is away: the row shows it, and it is applied later.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn an_apply_to_kept_rows_waits_too() {
    let (server, _env) = Server::start(&[FIRST, SECOND], &[]).await;
    let mut screen = Mounted::mount_app(project);
    table_reads(&mut screen, 2, 2).await;
    confirm(&mut screen, FIRST).await;
    table_reads(&mut screen, 1, 2).await;
    group_prompt(&mut screen, SECOND).await;
    screen.click(PROMPT_COMMIT);
    screen
        .until("the offer", |html| html.contains("tree-kept-offer"))
        .await;
    server.go_away(true);
    screen.click(OFFER_APPLY_KEPT_ID);
    screen
        .until("the row and the line", |html| {
            not_stored(html) && under(html, "tech-debt") == Some(2)
        })
        .await;
    server.go_away(false);
    until_server(&mut screen, "the apply", || {
        server.holds(FIRST).0 == Some(DecisionState::TechDebtNow)
    })
    .await;
    screen
        .until("nothing waits", |html| !not_stored(html))
        .await;
}

/// 1805, item 3: the server fails to write one decision and answers everything else. The next one is
/// stored, the screen says why this one was not and not that the server is gone, an export is told,
/// and it is sent again until it is stored.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_decision_the_server_fails_to_write_keeps_no_other_one_back() {
    let (server, _env) = Server::start(&[FIRST, SECOND], &[FIRST, SECOND]).await;
    server.with(|held| held.fails_at = Some(FIRST));
    let mut screen = Mounted::mount_app(project);
    until_server(&mut screen, "the other row", || server.holds(SECOND).1 == 1).await;
    let html = screen
        .until("the reason", |html| html.contains(DISK_FULL))
        .await;
    assert!(html.contains("src/a.rs:3"), "which row: {html}");
    assert!(!not_stored(&html), "the server is there: {html}");
    let html = table_reads(&mut screen, 0, 2).await;
    assert_eq!(under(&html, "confirmed"), Some(2), "{html}");
    assert_eq!(unsynced_at_an_export(&mut screen, &server).await, 1);

    server.with(|held| held.fails_at = None);
    until_server(&mut screen, "the row", || server.holds(FIRST).1 == 1).await;
    screen
        .until("the reason leaves", |html| !html.contains(DISK_FULL))
        .await;
    assert_eq!((server.holds(FIRST).1, server.holds(SECOND).1), (1, 1));
}
