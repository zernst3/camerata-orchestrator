//! The reason prompt of the code viewer, on the results: **Enter** and **Commit** store the decision.
//! Both ended the app with a borrow panic, and the decision and its reason with it.

use super::after_another_screen::window;
use super::*;
use crate::cockpit::viewer::{PROMPT_COMMIT, PROMPT_REASON, VIEWER_ID};

const WHY: &str = "called by reflection";

/// The results with the code of `FIRST` open and a reason to ignore it typed.
async fn a_reason_over_the_code() -> (Mounted, Server, camerata_test_env::EnvGuard) {
    let (server, env) = Server::start(&[FIRST, SECOND], &[]).await;
    let mut page = Mounted::mount_app(window);
    table_reads(&mut page, 2, 2).await;
    open_row(&mut page, FIRST).await;
    let table = page.keyed_regions()[0];
    page.press_key(table, Key::Character("o".into()));
    page.until("the code", |html| html.contains(VIEWER_ID))
        .await;
    page.pump(HANDED_OVER_MS + 50).await;
    page.press_in(VIEWER_ID, Key::Character("i".into()));
    page.until("the prompt", |html| html.contains(PROMPT_REASON))
        .await;
    page.type_text(PROMPT_REASON, WHY);
    page.until("the reason", |html| html.contains(WHY)).await;
    (page, server, env)
}

async fn stored_once(page: &mut Mounted, server: &Server) {
    until_server(page, "the decision", || server.holds(FIRST).0.is_some()).await;
    page.until("the prompt is gone", |html| !html.contains(PROMPT_REASON))
        .await;
    page.pump(300).await;
    assert_eq!(server.holds(FIRST), (Some(DecisionState::Ignored), 1));
    assert_eq!(server.holds(SECOND).1, 0, "the other row is as it was");
    server.with(|held| {
        assert!(
            held.records.iter().any(|d| d.reason == WHY),
            "{:?}",
            held.records
        );
    });
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn enter_in_the_viewers_prompt_stores_one_decision() {
    let (mut page, server, _env) = a_reason_over_the_code().await;
    page.press_in(PROMPT_REASON, Key::Enter);
    stored_once(&mut page, &server).await;
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn commit_in_the_viewers_prompt_stores_one_decision() {
    let (mut page, server, _env) = a_reason_over_the_code().await;
    page.click(PROMPT_COMMIT);
    stored_once(&mut page, &server).await;
}
