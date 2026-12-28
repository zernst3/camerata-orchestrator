//! The ticks of the rules after a look at another screen (story B3 of the navigation plan), over
//! the whole cockpit and a stand-in server.

use serde_json::{json, Value};

use super::inspection_screen_tests::Screen;
use super::job_of_project_tests::{go_to, inspection_screen, until, Camerata, START};
use super::review_session::ReviewSessions;
use super::rule_draft::CTRL_START_OVER;
use super::ScanReportView;
use camerata_ui_core::app_nav::ProjectId;
use dioxus::prelude::*;

/// The checkbox of the group the only rule is in: the groups start folded.
const RULE: &str = "chorale-grp-cb-general";

/// The rules ticked in a saved draft.
fn ticks_of(draft: &Value) -> Vec<String> {
    let all = draft["repo_selection"].as_object().cloned();
    let lists = all.unwrap_or_default().into_iter().map(|(_, ids)| ids);
    lists
        .flat_map(|ids| serde_json::from_value::<Vec<String>>(ids).unwrap())
        .collect()
}

async fn rules_of_p1() -> Screen {
    let mut screen = inspection_screen().await;
    until(&mut screen, "the rules of p1", |html| html.contains(START)).await;
    screen.pump(300).await;
    screen
}

async fn leave(screen: &mut Screen) {
    go_to(screen, "rules").await;
    until(screen, "another screen", |html| {
        html.contains("open-p1") && !html.contains(START)
    })
    .await;
}

async fn come_back(screen: &mut Screen) -> String {
    go_to(screen, "inspection").await;
    until(screen, "the rules of p1", |html| html.contains(START)).await
}

/// A tick taken off in the moment before the screen is left stays off, on the screen and in the
/// saved draft.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_tick_made_right_before_the_screen_is_left_is_kept_and_saved() {
    let own = Camerata::on("ours");
    let server = own.serve().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = rules_of_p1().await;
    let saved = |own: &Camerata| own.state().drafts.get("p1").map(ticks_of);
    assert_eq!(saved(&own), Some(vec!["R-1".to_string()]));

    screen.pick(RULE, "on");
    screen.pump(20).await;
    leave(&mut screen).await;
    screen.pump(300).await;
    assert_eq!(
        saved(&own),
        Some(Vec::new()),
        "saved although the page went"
    );
    come_back(&mut screen).await;
    screen.pump(500).await;
    assert_eq!(saved(&own), Some(Vec::new()));
    screen.pick(RULE, "on");
    screen.pump(300).await;
    assert_eq!(saved(&own), Some(vec!["R-1".to_string()]));
}

/// A rule the server put into the saved draft while another screen showed (it was saved on the
/// Rules screen) is ticked on the way back, and nothing kept here is saved over it.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_rule_saved_on_another_screen_follows_into_the_kept_ticks() {
    let own = Camerata::on("ours");
    let server = own.serve().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = rules_of_p1().await;
    screen.pick(RULE, "on");
    screen.pump(300).await;
    leave(&mut screen).await;
    screen.pump(300).await;
    {
        let mut state = own.state();
        let draft = state.drafts.get_mut("p1").unwrap();
        for ids in draft["repo_selection"]
            .as_object_mut()
            .unwrap()
            .values_mut()
        {
            *ids = json!(["R-1"]);
        }
        state.saved.clear();
    }
    come_back(&mut screen).await;
    screen.pump(800).await;
    let state = own.state();
    for (_, draft) in &state.saved {
        assert_eq!(ticks_of(draft), ["R-1"], "the rule was saved over");
    }
    assert_eq!(ticks_of(&state.drafts["p1"]), ["R-1"]);
}

/// A save of the ticks waits for a server that does not take it. Then the inspection is set up
/// anew: the old draft must not come back with that save, and the new proposal has its own ticks.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_new_set_up_drops_the_ticks_and_the_save_that_still_waited() {
    let own = Camerata::on("ours");
    let server = own.serve().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = rules_of_p1().await;
    own.state().no_save = true;
    screen.pick(RULE, "on");
    screen.pump(300).await;
    leave(&mut screen).await;
    go_to(&mut screen, "inspection").await;
    until(&mut screen, "the rules of p1", |html| html.contains(START)).await;
    screen.click_control(CTRL_START_OVER);
    screen.pump(50).await;
    screen.click_control(CTRL_START_OVER);
    until(&mut screen, "the set up", |html| !html.contains(START)).await;
    {
        let mut state = own.state();
        assert!(!state.drafts.contains_key("p1"), "it was thrown away");
        state.no_save = false;
        state.saved.clear();
    }
    screen.pump(6_000).await;
    let state = own.state();
    assert!(state.saved.is_empty(), "{:?}", state.saved);
    assert!(!state.drafts.contains_key("p1"));
}

thread_local! {
    static SEEN: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// What was adopted, staged and opened is kept over one inspection for as long as the results are
/// of the same proposal, and goes with a new one. Staged options are of one inspection.
#[test]
fn adopted_conventions_and_staged_options_are_kept_until_a_new_proposal() {
    fn app() -> Element {
        let reviews = use_hook(ReviewSessions::default);
        use_hook(move || {
            let review = reviews.of(&ProjectId::new("p1"));
            let report: ScanReportView =
                serde_json::from_value(super::job_of_project_tests::scan("me/a", &[])).unwrap();
            let state = |of: &str| {
                let (staged, accepted) = review.now.options("inspection 1");
                let skipped = !review.now.adoption.peek().is_adopted("c");
                let (staged, accepted) = (staged.peek().len(), accepted.peek().len());
                let line = format!("{of}: {skipped} {staged} {accepted}");
                SEEN.with(|s| s.borrow_mut().push(line));
            };
            review.take_up("proposal 1", &report);
            let (mut staged, mut accepted) = review.now.options("inspection 1");
            staged.write().insert("R-1".into(), "b".into());
            accepted.write().insert("R-1".into());
            let mut adoption = review.now.adoption;
            adoption.write().set_adopted("c", false);
            state("made");
            review.leave();
            review.take_up("proposal 1", &report);
            state("back");
            review.now.options("inspection 2");
            state("another inspection");
            review.take_up("proposal 2", &report);
            state("another proposal");
            adoption.write().set_adopted("c", false);
            review.start_anew();
            state("anew");
        });
        rsx! {}
    }
    VirtualDom::new(app).rebuild_in_place();
    let seen = SEEN.with(|s| s.take());
    assert_eq!(
        seen,
        [
            "made: true 1 1",
            "back: true 1 1",
            "another inspection: true 0 0",
            "another proposal: false 0 0",
            "anew: false 0 0",
        ]
    );
}
