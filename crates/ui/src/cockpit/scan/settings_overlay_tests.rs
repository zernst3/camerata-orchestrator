//! The settings of an inspection open from four places and are on the page once (navigation plan
//! D1). The four ways in and Esc are in `decision_store_agreement_tests::esc_from_the_table`.

use camerata_ui_core::settings_place::SettingsPlace;
use dioxus::prelude::*;
use serde_json::{json, Value};
use std::time::Duration;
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
use crate::cockpit::settings_overlay::{SettingsDoor, SettingsOverlay, SETTINGS_GEAR};
use crate::cockpit::tree::WritesOut;
use crate::cockpit::viewer::FOCUS_LOG;
use crate::toast::Toast;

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

const GEAR: &str = "the-gear";
const OTHER_PROJECT: &str = "the-other-project";

/// The settings over a page that says the project as it knows it, and the toasts.
fn settings_and_page() -> Element {
    let toasts = use_context_provider(|| Signal::new(Vec::<Toast>::new()));
    use_context_provider(WritesOut::default);
    use_context_provider(crate::cockpit::kept_forms::FormSessions::default);
    let door = use_context_provider(SettingsDoor::new);
    let mut project = door.project();
    let knows = project.read().as_ref().map_or_else(
        || "nothing new".to_string(),
        |p| {
            let left_out = p.scan_exclusions.join(" ");
            let (finder, backend) = (p.review.finder, p.backend);
            format!("{finder:?} {backend:?} {} {left_out}", p.client_engagement)
        },
    );
    rsx! {
        button {
            id: GEAR,
            "data-control": GEAR,
            onclick: move |_| door.open(SettingsPlace::Top, GEAR),
            "Settings"
        }
        button {
            "data-control": OTHER_PROJECT,
            onclick: move |_| {
                let mut other = every_change()[0].stored["project"].clone();
                other["id"] = json!("p-2");
                other["review"]["finder"] = json!("agent");
                project.set(Some(serde_json::from_value(other).expect("a project")));
            },
            "Another project"
        }
        p { "The page knows: {knows}." }
        for toast in toasts.read().iter() {
            p { "Toast: {toast.message}" }
        }
        SettingsOverlay {
            door,
            project_id: "p-1",
            run_in_flight: false,
            on_changed: move |now| project.set(Some(now)),
        }
    }
}

/// One change in the settings that is sent at once: its route, how it is made, what the server
/// answers, what the page knows then, and what the toast calls it when it is refused.
struct Change {
    route: &'static str,
    make: fn(&Screen),
    stored: Value,
    page: &'static str,
    refused: &'static str,
}

fn every_change() -> Vec<Change> {
    let project = |part: Value| {
        let mut project = json!({
            "id": "p-1", "name": "Hearth", "repos": ["me/api"], "backend": "api",
            "client_engagement": true, "client_tooling_opt_in": false,
            "review": serde_json::to_value(
                camerata_api_types::project::ReviewSettings::for_new_project()
            ).unwrap(),
        });
        for (key, value) in part.as_object().unwrap() {
            project[key] = value.clone();
        }
        json!({ "ok": true, "project": project })
    };
    let engine = {
        let mut review =
            serde_json::to_value(camerata_api_types::project::ReviewSettings::for_new_project())
                .unwrap();
        review["finder"] = json!("engine");
        review
    };
    vec![
        Change {
            route: "step-models",
            make: |s| s.pick("is-model-finder", "engine"),
            stored: project(json!({ "review": engine })),
            page: "The page knows: Engine Api true .",
            refused: "Toast: Not saved. Finder: ",
        },
        Change {
            route: "backend",
            make: |s| s.click("backend-seg-CLI"),
            stored: project(json!({ "backend": "cli" })),
            page: "The page knows: Agent Cli true .",
            refused: "Toast: Could not update the project backend.",
        },
        Change {
            route: "client-engagement",
            make: |s| s.pick("client-engagement-toggle", "false"),
            stored: project(json!({ "client_engagement": false })),
            page: "The page knows: Agent Api false .",
            refused: "Toast: Could not update the client engagement setting.",
        },
        Change {
            route: "scan-exclusions",
            make: |s| {
                s.type_into("scan-exclusions-text", "api/seeds/**");
                s.click("scan-exclusions-save");
            },
            stored: project(json!({ "scan_exclusions": ["api/seeds/**"] })),
            page: "The page knows: Agent Api true api/seeds/**.",
            refused: "Toast: Excluded by agreement: not today",
        },
        Change {
            route: "client-name",
            make: |s| {
                s.type_into("inspection-client-name", "Acme Ltd");
                s.pick("inspection-client-name", "Acme Ltd");
            },
            stored: json!({ "ok": true }),
            page: "Toast: Client name saved.",
            refused: "Toast: Client name: not today",
        },
    ]
}

/// The server, and the address of it that the app has for as long as this is there.
type Slow = (wiremock::MockServer, camerata_test_env::EnvGuard);

const SLOW: Duration = Duration::from_millis(700);

/// The settings over a server that answers `change` with `answer`, long after it was made.
async fn made_just_before_back(change: &Change, answer: &Value) -> (Slow, Screen) {
    let (server, _) = stub_server("agent", Sizes::Back).await;
    Mock::given(method("POST"))
        .and(path(format!("/api/projects/p-1/{}", change.route)))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(answer)
                .set_delay(SLOW),
        )
        .with_priority(1)
        .mount(&server)
        .await;
    let env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = Screen::mount(settings_and_page);
    screen.click_control(GEAR);
    screen.pump(300).await;
    (change.make)(&screen);
    screen.pump(50).await;
    close_settings(&mut screen).await;
    assert!(!screen.html().contains(OPEN), "{}", change.route);
    ((server, env), screen)
}

async fn wait_for(screen: &mut Screen, what: &str, words: &str) {
    for _ in 0..60 {
        if visible_text(&screen.html()).contains(words) {
            return;
        }
        screen.pump(50).await;
    }
    panic!(
        "{what}: {words:?} is not in {}",
        visible_text(&screen.html())
    );
}

/// Review 4: a change made just before **Back** used to end with the settings. Every one is stored
/// and the page hears of it, though the settings are not there any more.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_change_made_just_before_back_is_stored_and_the_page_hears_of_it() {
    for change in every_change() {
        let ((server, _env), mut screen) = made_just_before_back(&change, &change.stored).await;
        wait_for(&mut screen, change.route, change.page).await;
        let sent = server.received_requests().await.expect("recorded");
        let sent = sent.iter().filter(|r| r.method.as_str() == "POST");
        assert_eq!(sent.count(), 1, "{} is sent once", change.route);
    }
}

/// The answer to a change of one project comes when another one is open: the page goes on showing
/// that one, and none of the change reaches it.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_change_that_is_stored_after_another_project_opened_does_not_reach_that_one() {
    const OTHER: &str = "The page knows: Agent Api true .";
    for change in every_change() {
        let (_slow, mut screen) = made_just_before_back(&change, &change.stored).await;
        screen.click_control(OTHER_PROJECT);
        screen.pump(1500).await;
        let text = visible_text(&screen.html());
        assert!(text.contains(OTHER), "{}: {text}", change.route);
    }
}

/// And when the server refuses it, a toast says which setting it was, because the line in the
/// settings has nobody to read it. What was typed is there again.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_change_that_is_refused_after_back_is_named_in_a_toast() {
    let no = json!({ "ok": false, "message": "not today" });
    for change in every_change() {
        let (_slow, mut screen) = made_just_before_back(&change, &no).await;
        wait_for(&mut screen, change.route, change.refused).await;
        assert!(visible_text(&screen.html()).contains("The page knows: nothing new."));
        screen.click_control(GEAR);
        screen.pump(300).await;
        let html = screen.html();
        if change.route == "client-name" {
            let tag = tag_of(&html, "inspection-client-name");
            assert!(tag.contains("value=\"Acme Ltd\""), "{tag}");
        }
        let typed = ["client-name", "scan-exclusions"].contains(&change.route);
        assert_eq!(html.contains(NOT_SAVED), typed, "{}: {html}", change.route);
    }
}

/// Settings that open again while a change is on its way wait for it: they would show the old
/// value as the one in use.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn settings_that_open_again_show_the_change_that_was_on_its_way() {
    let change = &every_change()[0];
    let ((server, _env), mut screen) = made_just_before_back(change, &change.stored).await;
    screen.click_control(GEAR);
    screen.pump(50).await;
    assert!(visible_text(&screen.html()).contains("Loading settings"));
    // The server has the change from now on.
    Mock::given(method("GET"))
        .and(path("/api/projects/active"))
        .respond_with(ResponseTemplate::new(200).set_body_json(change.stored["project"].clone()))
        .with_priority(1)
        .mount(&server)
        .await;
    wait_for(&mut screen, "the settings", "Finder and models").await;
    let html = screen.html();
    let select = &html[html.find("id=\"is-model-finder\"").expect("the finder")..];
    let select = &select[..select.find("</select>").expect("its end")];
    assert!(select.contains("value=\"engine\" selected"), "{select}");
}

/// A plan was made with the settings of then. When one of them changes, also after the settings had
/// closed, the pre-flight says so and Start is off until it was worked out again.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_changed_setting_makes_the_open_preflight_an_old_one() {
    let change = &every_change()[0];
    let (server, _) = stub_server("agent", Sizes::Back).await;
    mount_plan(&server, plan(None)).await;
    Mock::given(method("POST"))
        .and(path("/api/projects/p-1/step-models"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(&change.stored)
                .set_delay(Duration::from_millis(500)),
        )
        .with_priority(1)
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = Screen::mount(rules_and_writes);
    screen.pump(900).await;
    screen.click_tour("run-inspection");
    screen.pump(1500).await;
    assert!(!tag_of(&screen.html(), "preflight-start").contains("disabled"));
    open_settings(&mut screen).await;
    (change.make)(&screen);
    screen.pump(50).await;
    close_settings(&mut screen).await;
    let said = "The choices for this run changed. Work out the pre-flight again before you start.";
    wait_for(&mut screen, "the pre-flight", said).await;
    assert!(tag_of(&screen.html(), "preflight-start").contains("disabled"));
    screen.click("preflight-again");
    screen.pump(1500).await;
    assert!(!tag_of(&screen.html(), "preflight-start").contains("disabled"));
    let sent = server.received_requests().await.expect("recorded");
    let started = |r: &&wiremock::Request| r.url.path().ends_with("/audit/start");
    assert_eq!(sent.iter().filter(started).count(), 0);
}

/// The inspection screen with rules proposed, and the writes on their way as the app keeps them.
fn rules_and_writes() -> Element {
    use_context_provider(WritesOut::default);
    rules_proposed()
}

/// **Inspect** and **Start** wait for a change that is on its way: nothing is planned or started with
/// the setting that was just changed.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn inspect_and_start_wait_for_a_change_that_is_on_its_way() {
    async fn sent(server: &wiremock::MockServer, ending: &str) -> usize {
        let all = server.received_requests().await.expect("recorded");
        all.iter()
            .filter(|r| r.url.path().ends_with(ending))
            .count()
    }
    async fn change_and_back(screen: &mut Screen) {
        open_settings(screen).await;
        screen.pick("is-model-finder", "engine");
        screen.pump(20).await;
        close_settings(screen).await;
    }
    let change = &every_change()[0];
    for start in [false, true] {
        let (server, _) = stub_server("agent", Sizes::Back).await;
        mount_plan(&server, plan(None)).await;
        Mock::given(method("POST"))
            .and(path("/api/projects/p-1/step-models"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(&change.stored)
                    .set_delay(Duration::from_millis(450)),
            )
            .with_priority(1)
            .mount(&server)
            .await;
        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let mut screen = Screen::mount(rules_and_writes);
        screen.pump(900).await;
        if start {
            screen.click_tour("run-inspection");
            screen.pump(1500).await;
            change_and_back(&mut screen).await;
            screen.click("preflight-start");
            screen.pump(2000).await;
            assert_eq!(sent(&server, "/audit/start").await, 0);
            let text = visible_text(&screen.html());
            assert!(text.contains("The choices for this run changed."), "{text}");
        } else {
            change_and_back(&mut screen).await;
            screen.click_tour("run-inspection");
            screen.pump(80).await;
            assert_eq!(sent(&server, "/step-models").await, 1);
            assert_eq!(sent(&server, "/onboard/plan").await, 0, "it waits");
            screen.pump(2000).await;
            assert_eq!(sent(&server, "/onboard/plan").await, 1);
        }
    }
}
