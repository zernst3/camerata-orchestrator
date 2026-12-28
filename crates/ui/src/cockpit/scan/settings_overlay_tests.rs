//! The settings of an inspection open from four places and are on the page once (navigation plan
//! D1). The four ways in and Esc are in `decision_store_agreement_tests::esc_from_the_table`.

use dioxus::prelude::*;
use wiremock::matchers::{method, path};
use wiremock::{Mock, ResponseTemplate};

use super::inspection_screen_tests::{
    close_settings, open_settings, rules_proposed, stub_server, stub_with_a_review, tag_of,
    visible_text, Screen, Sizes,
};
use super::preflight_start_tests::{mount_plan, plan};
use super::{CHANGE_THIS_RUN, SPEND_LIMIT_ID};
use crate::cockpit::kept_forms::NOT_SAVED;
use crate::cockpit::review_shell::REVIEW_SETTINGS;
use crate::cockpit::settings_overlay::SETTINGS_GEAR;
use crate::cockpit::viewer::FOCUS_LOG;

const OPEN: &str = "data-overlay=\"inspection-settings\"";

fn focused() -> Vec<String> {
    FOCUS_LOG.with(|l| std::mem::take(&mut *l.borrow_mut()))
}

/// Closed they are not on the page at all, and open they are there once, from whichever way in.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_settings_component_is_mounted_once() {
    let (server, _) = stub_with_a_review("engine").await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = Screen::mount(rules_proposed);
    screen.pump(900).await;
    let count = |html: &str| {
        [
            "class=\"inspection-settings\"",
            "id=\"inspection-run\"",
            "class=\"review-settings\"",
        ]
        .map(|part| html.matches(part).count())
    };
    assert_eq!(count(&screen.html()), [0, 0, 0]);
    for way_in in [SETTINGS_GEAR, CHANGE_THIS_RUN, REVIEW_SETTINGS] {
        screen.click_control(way_in);
        screen.pump(600).await;
        assert_eq!(count(&screen.html()), [1, 1, 1], "{way_in}");
        close_settings(&mut screen).await;
    }
}

/// A refusal of the pre-flight has the way to the setting it names beside it, and the setting is
/// where the keyboard lands. A refusal that names none has no such link.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_refusal_opens_the_field_it_names() {
    const LINK: &str = "preflight-open-setting";
    for (refusal, wanted) in [
        (
            "This inspection did not start: it needs a spend limit.",
            Some(("Change the spend limit", SPEND_LIMIT_ID)),
        ),
        (
            "Cannot start: Excluded by agreement in the inspection settings cannot be used.",
            Some(("Change the excluded files", "scan-exclusions-text")),
        ),
        ("The disk is full.", None),
    ] {
        let (server, _) = stub_server("agent", Sizes::Back).await;
        mount_plan(&server, plan(Some(refusal))).await;
        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let mut screen = Screen::mount(rules_proposed);
        screen.pump(900).await;
        screen.click_tour("run-inspection");
        screen.pump(1500).await;
        let html = screen.html();
        assert!(visible_text(&html).contains(refusal), "{html}");
        let Some((words, field)) = wanted else {
            assert!(!html.contains(LINK), "{html}");
            continue;
        };
        assert!(visible_text(&html).contains(words), "{html}");
        focused();
        screen.click_control(LINK);
        screen.pump(900).await;
        let html = screen.html();
        assert!(html.contains(OPEN), "{html}");
        tag_of(&html, field);
        assert_eq!(focused().last().map(String::as_str), Some(field));
    }
}

/// What was typed into the limit and into the escalation formula is there when the settings open
/// again, and the page says the limit meanwhile.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn what_was_typed_in_the_settings_is_there_when_they_open_again() {
    fn app() -> Element {
        use_context_provider(crate::cockpit::kept_forms::FormSessions::default);
        rules_proposed()
    }
    let (server, _) = stub_with_a_review("engine").await;
    Mock::given(method("GET"))
        .and(path("/api/projects/p-1/review/settings"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(
                serde_json::to_value(
                    camerata_ui_core::test_support::review_fixtures::dataset_base().settings,
                )
                .expect("the settings"),
            ),
        )
        .with_priority(1)
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = Screen::mount(app);
    screen.pump(900).await;
    open_settings(&mut screen).await;
    assert!(!screen.html().contains(NOT_SAVED), "nothing is typed");
    screen.type_into(SPEND_LIMIT_ID, "35");
    screen.type_into("rs-rate", "7.5");
    screen.pump(200).await;
    close_settings(&mut screen).await;
    assert!(visible_text(&screen.html()).contains("spend limit $35"));
    open_settings(&mut screen).await;
    let html = screen.html();
    for (field, typed) in [(SPEND_LIMIT_ID, "35"), ("rs-rate", "7.5")] {
        let tag = tag_of(&html, field);
        assert!(tag.contains(&format!("value=\"{typed}\"")), "{tag}");
    }
    assert!(
        html.contains(NOT_SAVED),
        "the formula in use is another one"
    );
}
