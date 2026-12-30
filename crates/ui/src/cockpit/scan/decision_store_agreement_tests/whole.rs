//! A decision that cannot be saved stays on the screen, is offered again and holds the export, for
//! every way to decide (#1713, #1805): a group, its undo, a row put back, apply to kept rows, and a
//! row the server fails at.

use super::*;
use crate::cockpit::scan::decision_desk::TAKE_BACK_CONTROL;
use crate::cockpit::site_detail::MOVE_TO_UNRESOLVED;
use crate::cockpit::tree::{OFFER_APPLY_KEPT_ID, PROMPT_COMMIT, UNDO_CONTROL};

/// Press the export button: the server is told how many changes are not stored.
pub(super) async fn unsynced_at_an_export(screen: &mut Mounted, server: &Server) -> usize {
    let before = exports(server).len();
    screen.click(EXPORT_CONTROL);
    until_server(screen, "the export", || exports(server).len() > before).await;
    server.with(|held| held.unsynced_at_export)
}

/// The group of both rows is decided and the server takes no group decision.
pub(super) async fn a_waiting_group(screen: &mut Mounted, server: &Server) {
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
    screen.pump(1100).await;
    let back_at = camerata_ui::review_io::now();
    server.go_away(false);
    until_server(&mut screen, "the apply", || {
        server.holds(FIRST).0 == Some(DecisionState::TechDebtNow)
    })
    .await;
    let asked_at = server.with(|held| held.apply_asked_at.clone());
    let asked_at = asked_at.as_str().expect("when it was pressed");
    assert!(!asked_at.is_empty() && *asked_at < *back_at, "{asked_at}");
    let seen = server.with(|held| held.apply_seen.clone());
    assert_eq!(seen[0]["severity"], "medium", "as the row was shown");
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

pub(super) const LOCKED: &str = "The project is locked.";

/// Press **Take it back** on the only line there is, and wait until it says so and is gone.
pub(super) async fn take_it_back(screen: &mut Mounted, label: &str) {
    let html = screen
        .until("the line and its button", |html| {
            html.contains(LOCKED) && html.contains(label)
        })
        .await;
    assert_eq!(html.matches(TAKE_BACK_CONTROL).count(), 1, "{html}");
    screen.click(TAKE_BACK_CONTROL);
    screen
        .until("nothing is left of it", |html| {
            !html.contains(TAKE_BACK_CONTROL) && !not_stored(html) && rows_that_wait(html) == 0
        })
        .await;
}

/// Review of 976d3c0b, must-fix 2: a group decision that the server refuses for good. The line
/// that says so takes it back, the rows can be decided again, and an export is told of nothing.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_refused_group_decision_is_taken_back_from_its_line() {
    let (server, _env) = Server::start(&[FIRST, SECOND], &[]).await;
    let mut screen = Mounted::mount_app(project);
    a_waiting_group(&mut screen, &server).await;
    server.with(|held| {
        held.refuses = Some(LOCKED.to_string());
        held.takes_no_group = false;
    });
    screen
        .until("the reason", |html| html.contains(LOCKED))
        .await;
    assert!(unsynced_at_an_export(&mut screen, &server).await > 0);
    take_it_back(&mut screen, "on 2 rows").await;
    table_reads(&mut screen, 2, 2).await;
    assert_eq!(unsynced_at_an_export(&mut screen, &server).await, 0);
    server.with(|held| held.refuses = None);
    confirm(&mut screen, FIRST).await;
    until_server(&mut screen, "the next one", || server.holds(FIRST).1 == 1).await;
    assert_eq!(server.holds(SECOND), (None, 0));
}

/// The same for a decision on one row: the row shows what the store holds.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_refused_decision_on_one_row_is_taken_back_from_its_line() {
    let (server, _env) = Server::start(&[FIRST, SECOND], &[]).await;
    let mut screen = Mounted::mount_app(project);
    with_a_decision_that_waits(&mut screen, &server).await;
    server.with(|held| {
        held.refuses = Some(LOCKED.to_string());
        held.takes_no_decision = false;
    });
    take_it_back(&mut screen, "Take back Confirmed on src/a.rs:3").await;
    table_reads(&mut screen, 2, 2).await;
    assert_eq!(unsynced_at_an_export(&mut screen, &server).await, 0);
    assert_eq!(server.holds(FIRST), (None, 0));
}

/// Two rows, one with its own decision and one with the group's; **Apply to them too** waits.
async fn a_waiting_apply(screen: &mut Mounted, server: &Server) {
    table_reads(screen, 2, 2).await;
    confirm(screen, FIRST).await;
    table_reads(screen, 1, 2).await;
    group_prompt(screen, SECOND).await;
    screen.click(PROMPT_COMMIT);
    screen
        .until("the offer", |html| html.contains("tree-kept-offer"))
        .await;
    server.go_away(true);
    screen.click(OFFER_APPLY_KEPT_ID);
    screen.until("the line", not_stored).await;
}

/// Must-fix 1: the group decision of a waiting apply is taken back elsewhere. The apply is over by
/// itself, with a line that says so, and the row can be decided again.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_waiting_apply_ends_when_its_group_decision_is_taken_back() {
    let (server, _env) = Server::start(&[FIRST, SECOND], &[]).await;
    let mut screen = Mounted::mount_app(project);
    a_waiting_apply(&mut screen, &server).await;
    server.with(|held| {
        let of_group = |d: &&mut Decision| d.state == DecisionState::TechDebtNow;
        for d in held.records.iter_mut().filter(of_group) {
            d.revoked_at = Some("2026-12-22T12:00:00Z".to_string());
        }
    });
    server.go_away(false);
    let html = screen
        .until("that it is over", |html| {
            html.contains("because that group decision was taken back meanwhile")
        })
        .await;
    assert!(html.contains("src/a.rs:3"), "which row: {html}");
    // The line can be drawn before the page is read again.
    let html = screen
        .until("the row's own decision", |html| {
            under(html, "confirmed") == Some(1) && under(html, "unresolved") == Some(1)
        })
        .await;
    assert!(!html.contains(TAKE_BACK_CONTROL), "{html}");
    assert_eq!(unsynced_at_an_export(&mut screen, &server).await, 0);
    assert_eq!(server.holds(FIRST).0, Some(DecisionState::Confirmed));
}

/// One the server refuses for any other reason is taken back from its line.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_refused_apply_is_taken_back_from_its_line() {
    let (server, _env) = Server::start(&[FIRST, SECOND], &[]).await;
    let mut screen = Mounted::mount_app(project);
    a_waiting_apply(&mut screen, &server).await;
    server.with(|held| held.refuses = Some(LOCKED.to_string()));
    server.go_away(false);
    take_it_back(&mut screen, "on src/a.rs:3").await;
    let html = table_reads(&mut screen, 0, 2).await;
    assert_eq!(under(&html, "confirmed"), Some(1), "{html}");
    assert_eq!(unsynced_at_an_export(&mut screen, &server).await, 0);
}

/// Another window took the decision back while it was on its way once more: it gives way with a
/// line, and is not offered as one the server refused.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_decision_that_was_taken_back_on_its_way_gives_way() {
    let (server, _env) = Server::start(&[FIRST, SECOND], &[]).await;
    let mut screen = Mounted::mount_app(project);
    with_a_decision_that_waits(&mut screen, &server).await;
    server.with(|held| {
        held.taken_back_before = true;
        held.takes_no_decision = false;
    });
    let html = table_reads(&mut screen, 2, 2).await;
    assert!(!html.contains(TAKE_BACK_CONTROL), "{html}");
    assert_eq!(server.holds(FIRST), (None, 0));
}

/// The same for a group decision, whose rows go back to Unresolved: its line says that it was not
/// stored.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_group_decision_that_was_taken_back_on_its_way_says_that_it_was_not_stored() {
    let (server, _env) = Server::start(&[FIRST, SECOND], &[]).await;
    let mut screen = Mounted::mount_app(project);
    a_waiting_group(&mut screen, &server).await;
    server.with(|held| {
        held.taken_back_before = true;
        held.takes_no_group = false;
    });
    let said = format!("on 2 rows was not stored. {TAKEN_BACK_BEFORE_MESSAGE}");
    screen.until("the line", |html| html.contains(&said)).await;
    table_reads(&mut screen, 2, 2).await;
    assert_eq!(server.holds(FIRST), (None, 0));
}

/// A group decision whose answer was lost, taken back in another window before this one knows that
/// it was stored: the rows go back to Unresolved here, and the reviewer hears why.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_group_decision_taken_back_elsewhere_after_a_lost_answer_is_said() {
    let (server, _env) = Server::start(&[FIRST, SECOND], &[]).await;
    let mut screen = Mounted::mount_app(project);
    table_reads(&mut screen, 2, 2).await;
    group_prompt(&mut screen, FIRST).await;
    server.with(|held| held.lose_an_answer = true);
    // The store is not read here before the other window has taken it back.
    server.store_answers.send_replace(false);
    screen.click(PROMPT_COMMIT);
    until_server(&mut screen, "the group", || server.holds(SECOND).1 == 1).await;
    server.with(|held| {
        for record in &mut held.records {
            record.revoked_at = Some("2026-12-22T10:00:00Z".to_string());
        }
    });
    server.store_answers.send_replace(true);
    let said = "was stored and then taken back elsewhere. Decide again if you do not agree.";
    screen.until("the line", |html| html.contains(said)).await;
    table_reads(&mut screen, 2, 2).await;
    assert_eq!(server.holds(FIRST), (None, 1), "not stored again");
}

/// Two lines: the second one moves up when the first is taken back. A double press takes back the
/// first one only.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_double_press_takes_back_one_line_only() {
    let (server, _env) = Server::start(&[FIRST, SECOND], &[FIRST, SECOND]).await;
    server.with(|held| held.refuses = Some(LOCKED.to_string()));
    let mut screen = Mounted::mount_app(project);
    let lines = |html: &str| html.matches(TAKE_BACK_CONTROL).count();
    screen.until("two lines", |html| lines(html) == 2).await;
    // The upper one: the other one moves up under the pointer.
    screen.click_nth_last(TAKE_BACK_CONTROL, 1);
    screen.until("the next one", |html| lines(html) == 1).await;
    screen.click(TAKE_BACK_CONTROL);
    screen.pump(HANDED_OVER_MS + 50).await;
    let html = screen.until("the lines", |_| true).await;
    assert_eq!(lines(&html), 1, "nobody has read it yet");
    screen.click(TAKE_BACK_CONTROL);
    screen.until("none", |html| lines(html) == 0).await;
}

/// What the reviewer took back while it waited, and what is known of it when they press the export.
#[derive(Clone, Copy, Debug)]
enum TakenBack {
    Group,
    Row,
    /// Left by an earlier session.
    Merge,
}

/// Second look at e9de990d, the must-fix. A decision got no answer and was taken back, and the store
/// was read and did not have it. Then its request arrives, and the export is pressed. The package
/// must not hold the decision: it is taken back before the export goes out.
async fn an_export_after_a_late_arrival(what: TakenBack) {
    let (server, _env) = Server::start(&[FIRST, SECOND], &[]).await;
    let merge: NewDecisionReq = serde_json::from_value(json!({
        "scope": "site", "key": key_of(FIRST), "state": { "merged_into": key_of(SECOND) },
        "reason": "same cause", "decided_at": "2026-12-22T09:00:00Z", "run_id": "insp-1",
    }))
    .expect("a merge");
    if matches!(what, TakenBack::Merge) {
        let ask = json!({ "ask": { "Decide": merge }, "taken_back": true, "looked_for": true });
        server.with(|held| held.draft["waiting_asks"] = json!([ask]));
    }
    let mut screen = Mounted::mount_app(project);
    let sent = match what {
        TakenBack::Merge => merge,
        TakenBack::Group | TakenBack::Row => {
            if matches!(what, TakenBack::Group) {
                a_waiting_group(&mut screen, &server).await;
            } else {
                with_a_decision_that_waits(&mut screen, &server).await;
            }
            let reads = server.with(|held| held.store_reads);
            screen.click(UNDO_CONTROL);
            until_server(&mut screen, "a read since", || {
                server.with(|held| held.store_reads) > reads
            })
            .await;
            server.with(|held| held.asked[0].clone())
        }
    };
    table_reads(&mut screen, 2, 2).await;
    screen
        .until("nothing waits", |html| !not_stored(html))
        .await;
    screen.pump(600).await;
    server.with(|held| (held.takes_no_group, held.takes_no_decision) = (false, false));
    let reads = server.with(|held| held.store_reads);
    server.arrives_late(&sent);

    assert_eq!(unsynced_at_an_export(&mut screen, &server).await, 0);
    assert!(server.with(|held| held.store_reads) > reads, "{what:?}");
    let first = server.holds(FIRST);
    assert_eq!(first, (None, 1), "{what:?}: it arrived and was taken back");
    if matches!(what, TakenBack::Merge | TakenBack::Row) {
        assert_eq!(server.with(|held| held.in_force_at_export), 0, "{what:?}");
    }
    table_reads(&mut screen, 2, 2).await;
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn an_export_never_holds_a_group_decision_that_was_taken_back_and_arrived_late() {
    an_export_after_a_late_arrival(TakenBack::Group).await;
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn an_export_never_holds_a_merge_that_was_taken_back_and_arrived_late() {
    an_export_after_a_late_arrival(TakenBack::Merge).await;
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn an_export_never_holds_a_decision_on_one_row_that_was_taken_back_and_arrived_late() {
    an_export_after_a_late_arrival(TakenBack::Row).await;
}

/// The store cannot be read just before an export: nothing goes out on what was read earlier, the
/// panel says why, and the next press goes through.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn an_export_does_not_go_out_when_the_decisions_cannot_be_read() {
    let why = camerata_ui_core::export_panel::DECISIONS_NOT_READ;
    let (server, _env) = Server::start(&[FIRST, SECOND], &[]).await;
    let mut screen = Mounted::mount_app(project);
    table_reads(&mut screen, 2, 2).await;
    // The store was read once: before that the page says that the decisions are not loaded.
    until_server(&mut screen, "the first read", || {
        server.with(|held| held.store_reads) > 0
    })
    .await;
    screen.pump(300).await;
    server.go_away(true);
    screen.click(EXPORT_CONTROL);
    screen.until("the reason", |html| html.contains(why)).await;
    screen.pump(300).await;
    assert!(exports(&server).is_empty());
    server.go_away(false);
    assert_eq!(unsynced_at_an_export(&mut screen, &server).await, 0);
    screen
        .until("the reason leaves", |html| !html.contains(why))
        .await;
}
