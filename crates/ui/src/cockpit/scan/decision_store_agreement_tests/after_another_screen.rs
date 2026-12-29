//! The results after a look at another screen (story B3 of the navigation plan): what was decided,
//! what the release gate holds and what was typed for the package are there again at once, as the
//! window keeps them above the page.

use super::*;

/// The window: what it keeps of each project, and the results of `p1` or, once they are left,
/// another screen of the project.
pub(super) fn window() -> Element {
    use_context_provider(RunSessions::default);
    use_context_provider(ReviewSessions::default);
    use_context_provider(Exports::default);
    app_with(false, Some("p1"), || rsx! { p { "Another screen" } })
}

async fn leave(screen: &mut Mounted) {
    screen.click(LEAVE);
    screen
        .until("another screen", |html| html.contains("Another screen"))
        .await;
}

async fn come_back(screen: &mut Mounted) {
    screen.click(LEAVE);
    screen
        .until("the results", |html| !html.contains("Another screen"))
        .await;
}

/// The draft cannot be read and the store does not answer: the decision made before the screen was
/// left is on it all the same, in the table and in what the export counts.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_decision_is_there_again_with_no_read_of_the_draft() {
    let (server, _env) = Server::start(&[FIRST, SECOND], &[]).await;
    let mut screen = Mounted::mount_app(window);
    table_reads(&mut screen, 2, 2).await;
    confirm(&mut screen, FIRST).await;
    until_server(&mut screen, "the decision", || {
        server.holds(FIRST).0.is_some()
    })
    .await;
    table_reads(&mut screen, 1, 2).await;

    leave(&mut screen).await;
    server.with(|held| held.draft_gone = true);
    server.store_answers.send_replace(false);
    come_back(&mut screen).await;
    let html = table_reads(&mut screen, 1, 2).await;
    assert_eq!(under(&html, "confirmed"), Some(1), "{html}");
    assert!(!html.contains(READING), "the decisions are known: {html}");

    // What is decided meanwhile is stored, and never twice.
    confirm(&mut screen, SECOND).await;
    server.store_answers.send_replace(true);
    until_server(&mut screen, "the other one", || {
        server.holds(SECOND).0.is_some()
    })
    .await;
    table_reads(&mut screen, 0, 2).await;
    assert_eq!(server.holds(FIRST), (Some(DecisionState::Confirmed), 1));
    assert_eq!(server.holds(SECOND), (Some(DecisionState::Confirmed), 1));
}

/// What the screen says while the decisions were never read.
const READING: &str = "Reading your decisions";

/// A decision that waits for the server is stored while another screen shows, and the results say
/// so on the way back: no line that it is not stored, and no second request.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_decision_stored_while_another_screen_shows_does_not_wait_on_the_way_back() {
    let (server, _env) = Server::start(&[FIRST, SECOND], &[]).await;
    let mut screen = Mounted::mount_app(window);
    table_reads(&mut screen, 2, 2).await;
    open_row(&mut screen, FIRST).await;
    server.go_away(true);
    screen.click(CONFIRMED);
    screen.until("the line", not_stored).await;

    leave(&mut screen).await;
    server.go_away(false);
    until_server(&mut screen, "the decision", || {
        server.holds(FIRST).0.is_some()
    })
    .await;
    screen.pump(300).await;
    come_back(&mut screen).await;
    let html = table_reads(&mut screen, 1, 2).await;
    assert!(!not_stored(&html), "{html}");
    assert_eq!(rows_that_wait(&html), 0, "{html}");
    screen.pump(300).await;
    assert_eq!(server.holds(FIRST), (Some(DecisionState::Confirmed), 1));
}

/// The export was refused for a row, the table marks it, and both say so again after the menu. A
/// decision made elsewhere meanwhile is in both as well.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_export_slot_and_the_table_agree_after_the_menu() {
    let (server, _env) = Server::start(&[FIRST, SECOND], &[]).await;
    server.with(|held| held.evidence_gone_at = Some(FIRST));
    let mut screen = Mounted::mount_app(window);
    table_reads(&mut screen, 2, 2).await;
    screen.click(EXPORT_CONTROL);
    let held = |html: &str| html.contains("export-blocked");
    screen.until("the hold", held).await;

    leave(&mut screen).await;
    server.decide_elsewhere(SECOND, DecisionState::Confirmed, "");
    come_back(&mut screen).await;
    let html = table_reads(&mut screen, 1, 2).await;
    assert_eq!(under(&html, "confirmed"), Some(1), "{html}");
    screen.until("the hold again", held).await;
    // The gate lets go when the hold is gone, and the panel hears of it with the next write.
    server.with(|held| held.evidence_gone_at = None);
    confirm(&mut screen, FIRST).await;
    table_reads(&mut screen, 0, 2).await;
    screen
        .until("the export again", |html| {
            !held(html) && html.contains(EXPORT_CONTROL)
        })
        .await;
}

/// The title, the name and the summary typed for the package are there after another screen.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn what_was_typed_for_the_package_is_there_again() {
    let (_server, _env) = Server::start(&[FIRST], &[]).await;
    let mut screen = Mounted::mount_app(window);
    table_reads(&mut screen, 1, 1).await;
    screen.type_text(crate::cockpit::scan::PREPARED_BY, "Half a na");
    screen
        .until("the text", |html| html.contains("Half a na"))
        .await;
    leave(&mut screen).await;
    assert!(!dioxus_ssr::render(&screen.vdom).contains("Half a na"));
    come_back(&mut screen).await;
    screen
        .until("the text again", |html| html.contains("Half a na"))
        .await;
}
