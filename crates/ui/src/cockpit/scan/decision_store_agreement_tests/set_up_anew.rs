//! **Set up a new inspection** on the results throws the saved draft away. A decision the server has
//! not stored is only there, so the button waits for it: "Your earlier inspections and decisions are
//! kept." has to be true (review 2 of group C, must-fix 4). **Complete onboarding** throws the draft
//! away too and waits in the same way (review 3).

use camerata_ui_core::project_inspection::{
    ANEW_WAITS, EARLIER_ARE_KEPT, SET_UP_ANEW, SET_UP_ANEW_CONFIRM,
};

use super::whole::LOCKED;
use super::*;
use crate::cockpit::scan::rule_draft::{CTRL_COMPLETE, CTRL_START_OVER};

/// The whole tag of the button with the mark `control`.
fn button<'a>(html: &'a str, control: &str) -> &'a str {
    let mark = format!("data-control=\"{control}\"");
    let at = html.find(&mark).expect("the button");
    let start = html[..at].rfind('<').expect("its tag");
    let end = at + html[at..].find("</button>").expect("its end");
    &html[start..end]
}

fn is_held(html: &str) -> bool {
    [CTRL_START_OVER, CTRL_COMPLETE]
        .iter()
        .all(|control| button(html, control).contains("disabled=true"))
        && html.contains(ANEW_WAITS)
}

fn is_open(html: &str) -> bool {
    ![CTRL_START_OVER, CTRL_COMPLETE]
        .iter()
        .any(|control| button(html, control).contains("disabled=true"))
        && html.contains(EARLIER_ARE_KEPT)
}

async fn opens_and_sets_up(screen: &mut Mounted, server: &Server) {
    screen.until("the button opens", is_open).await;
    screen.click(CTRL_START_OVER);
    screen
        .until("the question", |html| html.contains(SET_UP_ANEW_CONFIRM))
        .await;
    screen.click(CTRL_START_OVER);
    until_server(screen, "the draft is thrown away", || {
        server.with(|held| held.thrown_away) == 1
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_refused_decision_holds_a_new_set_up_until_it_is_stored() {
    let (server, _env) = Server::start(&[FIRST, SECOND], &[]).await;
    let mut screen = Mounted::mount_app(project);
    table_reads(&mut screen, 2, 2).await;
    screen.until("the button", is_open).await;
    // The first press was made before the decision.
    screen.click(CTRL_START_OVER);
    screen.pump(50).await;
    server.with(|held| held.takes_no_decision = true);
    confirm(&mut screen, FIRST).await;
    screen.until("it is held", is_held).await;
    screen.click(CTRL_START_OVER);
    screen.click(CTRL_COMPLETE);
    screen.pump(600).await;
    assert_eq!(
        server.with(|held| (held.thrown_away, held.completed)),
        (0, 0)
    );

    server.with(|held| held.takes_no_decision = false);
    screen.until("it opens", is_open).await;
    assert_eq!(server.holds(FIRST), (Some(DecisionState::Confirmed), 1));
}

/// After a restart only the draft has the decision. The server says no to it, for good.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_decision_of_the_last_session_holds_it_until_it_is_taken_back() {
    let (server, _env) = Server::start(&[FIRST, SECOND], &[FIRST]).await;
    server.with(|held| held.refuses = Some(LOCKED.to_string()));
    let mut screen = Mounted::mount_app(project);
    screen
        .until("the reason", |html| html.contains(LOCKED))
        .await;
    screen.until("it is held", is_held).await;
    screen.click(crate::cockpit::scan::decision_desk::TAKE_BACK_CONTROL);
    opens_and_sets_up(&mut screen, &server).await;
    assert_eq!(server.holds(FIRST).0, None);
}

/// The decision is on its way at the press, and the server goes away before it answers.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_decision_on_its_way_is_waited_for() {
    let (server, _env) = Server::start(&[FIRST, SECOND], &[]).await;
    let mut screen = Mounted::mount_app(project);
    table_reads(&mut screen, 2, 2).await;
    server.answers.send_replace(false);
    confirm(&mut screen, FIRST).await;
    until_server(&mut screen, "the decision", || server.arrived() == 1).await;
    screen.click(CTRL_START_OVER);
    screen.pump(50).await;
    screen.click(CTRL_START_OVER);
    screen.pump(600).await;
    assert_eq!(server.with(|held| held.thrown_away), 0, "it is not stored");
    assert!(dioxus_ssr::render(&screen.vdom).contains(SET_UP_ANEW));

    server.answers.send_replace(true);
    until_server(&mut screen, "the record", || server.holds(FIRST).1 == 1).await;
    opens_and_sets_up(&mut screen, &server).await;
}

/// The same for **Complete onboarding**, which is one press.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn completing_waits_for_a_decision_on_its_way() {
    let (server, _env) = Server::start(&[FIRST, SECOND], &[]).await;
    let mut screen = Mounted::mount_app(project);
    table_reads(&mut screen, 2, 2).await;
    server.answers.send_replace(false);
    confirm(&mut screen, FIRST).await;
    until_server(&mut screen, "the decision", || server.arrived() == 1).await;
    screen.click(CTRL_COMPLETE);
    screen.pump(600).await;
    assert_eq!(server.with(|held| held.completed), 0, "it is not stored");

    server.answers.send_replace(true);
    until_server(&mut screen, "the record", || server.holds(FIRST).1 == 1).await;
    if server.with(|held| held.completed) == 0 {
        screen.until("the button opens", is_open).await;
        screen.click(CTRL_COMPLETE);
    }
    until_server(&mut screen, "onboarding is completed", || {
        server.with(|held| held.completed) == 1
    })
    .await;
    assert_eq!(server.holds(FIRST), (Some(DecisionState::Confirmed), 1));
}
