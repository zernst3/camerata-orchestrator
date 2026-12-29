//! #564: the pre-flight before Start, on the real inspection screen (`OnboardView` with
//! `ScanResults` inside it) over a stub server, driven with the operator's real controls.
//! "Inspect code against selected rules" fetches the plan and shows it; nothing is sent until
//! Start in the pre-flight panel; Start stays off when the server says it would refuse.

use serde_json::{json, Value};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::inspection_screen_tests::{
    close_settings, mount_job, open_settings, requests_to, rules_proposed, stub_server, tag_of,
    visible_text, Screen, Sizes,
};
use super::*;

const REFUSAL: &str = "This client inspection did not start: it needs a spend limit. Enter a \
                       spend limit above zero in US dollars (the pre-flight suggests one), then \
                       start again. Nothing was read and no model was called.";

/// A plan with figures the screen can be checked against.
pub(super) fn plan(start_refusal: Option<&str>) -> Value {
    json!({
        "ok": true,
        "client_engagement": true,
        "plan": {
            "repos": [{
                "repo": "me/api", "files": 10, "lines": 1234, "bytes": 4000,
                "left_out": [{ "reason": "over the file size limit", "files": 2 }]
            }],
            "total_files": 10, "total_lines": 1234, "total_bytes": 4000,
            "projected_usd": 4.2,
            "projected_kind": "known",
            "full_scan": {
                "lines": 1100, "rate": 1.71, "from_flag": false, "point": 1.88,
                "low": 1.3, "high": 4.06, "limit": 2.82
            },
            "suggested_limit_usd": 6.30,
            "minimum_limit_usd": 4.2,
            "limit_usd": null,
            "warnings": ["warning: me/api/seeds/data.js is over the 1 MB file size limit"],
            "refusal": null,
            "text": "\n== ADMISSION (what a real run would read) ==\n  me/api: 10 files admitted\n"
        },
        "start_refusal": start_refusal,
    })
}

/// A plan Start may go ahead on, for the screen tests that press Start after Inspect.
pub(super) async fn mount_open_plan(server: &MockServer) {
    Mock::given(method("POST"))
        .and(path("/api/onboard/plan"))
        .respond_with(ResponseTemplate::new(200).set_body_json(plan(None)))
        .mount(server)
        .await;
}

/// This test's own plan, ahead of the open plan the shared stub server mounts.
pub(super) async fn mount_plan(server: &MockServer, body: Value) {
    Mock::given(method("POST"))
        .and(path("/api/onboard/plan"))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .with_priority(1)
        .mount(server)
        .await;
}

/// Another spend limit, typed in the settings.
async fn change_limit(screen: &mut Screen, limit: &str) {
    open_settings(screen).await;
    screen.type_into("inspection-spend-limit", limit);
    screen.pump(300).await;
    close_settings(screen).await;
}

/// The screen with rules proposed, the spend limit typed and Inspect pressed.
async fn inspect_with_limit(limit: &str) -> Screen {
    let mut screen = Screen::mount(rules_proposed);
    screen.pump(900).await;
    change_limit(&mut screen, limit).await;
    screen.click_tour("run-inspection");
    screen.pump(1500).await;
    screen
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn inspect_shows_the_preflight_and_sends_nothing_until_start() {
    let (server, _) = stub_server("agent", Sizes::Back).await;
    mount_job(&server, "running").await;
    mount_plan(&server, plan(None)).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = inspect_with_limit("50").await;

    let asked = requests_to(&server, "/api/onboard/plan").await;
    assert_eq!(asked.len(), 1, "the plan is asked for once");
    assert_eq!(asked[0]["max_cost_usd"], json!(50.0), "{}", asked[0]);
    assert_eq!(asked[0]["repos"], json!(["me/api"]), "{}", asked[0]);
    assert!(
        requests_to(&server, "/api/onboard/audit/start")
            .await
            .is_empty(),
        "nothing is sent before Start"
    );
    let text = visible_text(&screen.html());
    for want in [
        "Pre-flight",
        "Lines: 1,234",
        "Files admitted: 10",
        "me/api: 10 files admitted, 1,234 lines; 2 left out (over the file size limit)",
        "Projected cost: about $4.20 (projected, API prices)",
        "Suggested spend limit: $6.30",
        "half again as much as the larger of the projected cost and the lowest limit this check accepts",
        "Warnings (1):",
        "me/api/seeds/data.js is over the 1 MB file size limit",
        "The plan as the command line prints it",
    ] {
        assert!(text.contains(want), "missing {want:?} in:\n{text}");
    }

    screen.click("preflight-start");
    screen.pump(1500).await;
    let started = requests_to(&server, "/api/onboard/audit/start").await;
    assert_eq!(started.len(), 1, "Start sends the inspection");
    assert_eq!(started[0]["max_cost_usd"], json!(50.0), "{}", started[0]);
    assert_eq!(
        started[0]["rules"], asked[0]["rules"],
        "the inspection sent is the one planned"
    );
    assert!(
        !screen.html().contains("id=\"inspection-preflight\""),
        "the panel closes once the inspection is sent"
    );
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_start_the_server_would_refuse_keeps_start_off_and_says_why() {
    let (server, _) = stub_server("agent", Sizes::Back).await;
    mount_job(&server, "running").await;
    mount_plan(&server, plan(Some(REFUSAL))).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = inspect_with_limit("").await;

    let html = screen.html();
    assert!(
        visible_text(&html).contains(REFUSAL),
        "the refusal is shown:\n{html}"
    );
    assert!(
        tag_of(&html, "preflight-start").contains("disabled"),
        "{}",
        tag_of(&html, "preflight-start")
    );
    screen.click("preflight-start");
    screen.pump(1000).await;
    assert!(
        requests_to(&server, "/api/onboard/audit/start")
            .await
            .is_empty(),
        "a start the server would refuse is not sent"
    );
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn back_closes_the_preflight_without_starting() {
    let (server, _) = stub_server("agent", Sizes::Back).await;
    mount_job(&server, "running").await;
    mount_plan(&server, plan(None)).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = inspect_with_limit("50").await;
    assert!(screen.html().contains("id=\"inspection-preflight\""));
    screen.click("preflight-back");
    screen.pump(500).await;
    assert!(
        !screen.html().contains("id=\"inspection-preflight\""),
        "Back closes the panel"
    );
    assert!(requests_to(&server, "/api/onboard/audit/start")
        .await
        .is_empty());
}

const AGAIN: &str = "preflight-again";
const LIMIT_CHANGED: &str =
    "The spend limit changed. Work out the pre-flight again before you start.";

/// Whether the pre-flight's Start is off, and that it names the sentence `why_id` as the reason.
fn start_is_off_for(html: &str, why_id: &str) -> bool {
    let start = tag_of(html, "preflight-start");
    start.contains("disabled")
        && start.contains(&format!("aria-describedby=\"{why_id}\""))
        && html.contains(&format!("id=\"{why_id}\""))
}

/// A plan is for the choices it was made with. A new spend limit used to close the panel without a
/// word, so Start seemed to have vanished. The panel stays, says what changed and works the plan out
/// again from there; the old plan can't be started.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_changed_spend_limit_is_said_and_worked_out_again_in_the_panel() {
    let (server, _) = stub_server("agent", Sizes::Back).await;
    mount_job(&server, "running").await;
    mount_plan(&server, plan(None)).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = inspect_with_limit("50").await;
    change_limit(&mut screen, "5").await;
    let html = screen.html();
    let text = visible_text(&html);
    assert!(
        text.contains(LIMIT_CHANGED),
        "what changed is said:\n{text}"
    );
    assert!(
        text.contains("What follows is from before the change.") && text.contains("Lines: 1,234"),
        "the old figures stay, marked as old:\n{text}"
    );
    assert!(start_is_off_for(&html, "preflight-changed"), "{html}");
    screen.click("preflight-start");
    screen.pump(500).await;
    assert!(
        requests_to(&server, "/api/onboard/audit/start")
            .await
            .is_empty(),
        "a plan made with the old limit is never started"
    );

    screen.click(AGAIN);
    screen.pump(1500).await;
    let asked = requests_to(&server, "/api/onboard/plan").await;
    let limits: Vec<&Value> = asked.iter().map(|a| &a["max_cost_usd"]).collect();
    assert_eq!(limits, [&json!(50.0), &json!(5.0)]);
    assert_eq!(asked[0]["rules"], asked[1]["rules"], "the ticked rules");
    let html = screen.html();
    assert!(!visible_text(&html).contains(LIMIT_CHANGED), "{html}");
    assert!(
        !tag_of(&html, "preflight-start").contains("disabled"),
        "{html}"
    );
    screen.click("preflight-start");
    screen.pump(1500).await;
    let started = requests_to(&server, "/api/onboard/audit/start").await;
    assert_eq!(started.len(), 1);
    assert_eq!(started[0]["max_cost_usd"], json!(5.0), "{}", started[0]);
}

/// While the plan is worked out, Start says why it is off. A limit changed meanwhile makes that plan
/// an old one: when it comes, it is not shown and can't be started.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_plan_that_comes_after_the_limit_changed_is_never_startable() {
    let (server, _) = stub_server("agent", Sizes::Back).await;
    mount_job(&server, "running").await;
    Mock::given(method("POST"))
        .and(path("/api/onboard/plan"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_delay(std::time::Duration::from_millis(2500))
                .set_body_json(plan(None)),
        )
        .with_priority(1)
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = inspect_with_limit("50").await;
    let html = screen.html();
    assert!(start_is_off_for(&html, "preflight-loading"), "{html}");
    assert!(
        visible_text(&html)
            .contains("Working out the pre-flight\u{2026} Start is off until it is ready."),
        "{html}"
    );
    change_limit(&mut screen, "").await;
    screen.pump(2500).await;
    let html = screen.html();
    let text = visible_text(&html);
    assert!(text.contains(LIMIT_CHANGED), "{text}");
    assert!(!text.contains("Lines: 1,234"), "the old plan came:\n{text}");
    assert!(!text.contains("Working out the pre-flight"), "{text}");
    assert!(start_is_off_for(&html, "preflight-changed"), "{html}");
}

/// The other choices of a run are part of the plan as well.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn another_changed_choice_is_said_too() {
    let (server, _) = stub_server("engine", Sizes::Back).await;
    mount_job(&server, "running").await;
    mount_plan(&server, plan(None)).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = inspect_with_limit("50").await;
    change_limit(&mut screen, "60").await;
    open_settings(&mut screen).await;
    screen.pick("inspection-full", "true");
    screen.pump(300).await;
    close_settings(&mut screen).await;
    let html = screen.html();
    let said = "The choices for this run changed. Work out the pre-flight again before you start.";
    assert!(visible_text(&html).contains(said), "{html}");
    assert!(start_is_off_for(&html, "preflight-changed"), "{html}");
    screen.click(AGAIN);
    screen.pump(1500).await;
    let asked = requests_to(&server, "/api/onboard/plan").await;
    assert_eq!(asked.len(), 2);
    assert_eq!(asked[1]["incremental"], json!(false), "{}", asked[1]);
    assert_eq!(asked[1]["max_cost_usd"], json!(60.0), "{}", asked[1]);
}

/// The inspection screen with two rules proposed and ticked.
fn two_rules_proposed() -> Element {
    let rule = |id: &str| {
        json!({
            "id": id, "title": format!("Rule {id}"), "kind": "semantic", "scope": "repo-local",
            "repos": ["me/api"], "is_auto_recommended": true, "recommended": true,
            "verification": "grounded"
        })
    };
    let report = serde_json::from_value(json!({
        "repos": ["me/api"], "files_scanned": 10, "code_chars": 4000, "findings": [],
        "gated": false, "proposed_rules": [rule("R-1"), rule("R-2")]
    }));
    super::inspection_screen_tests::providers(Some(report.expect("a scan with two rules")));
    rsx! { OnboardView { connection: None } }
}

/// A rule unticked after the pre-flight was still started, without a word from the panel. The ticks
/// are a part of the plan as well, also when Start is pressed before the screen was drawn again.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_rule_unticked_after_the_preflight_is_never_started() {
    let (server, _) = stub_server("agent", Sizes::Back).await;
    mount_job(&server, "running").await;
    mount_plan(&server, plan(None)).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    for start_at_once in [false, true] {
        let mut screen = Screen::mount(two_rules_proposed);
        screen.pump(900).await;
        if screen.html().contains("Expand all groups") {
            screen.click_title("Expand all groups");
            screen.pump(300).await;
        }
        screen.click_tour("run-inspection");
        screen.pump(1500).await;
        assert!(!tag_of(&screen.html(), "preflight-start").contains("disabled"));
        screen.click_row_box("R-2");
        if start_at_once {
            screen.click("preflight-start");
        }
        screen.pump(500).await;
        let html = screen.html();
        let said =
            "The choices for this run changed. Work out the pre-flight again before you start.";
        assert!(visible_text(&html).contains(said), "{html}");
        assert!(start_is_off_for(&html, "preflight-changed"), "{html}");
        let started = requests_to(&server, "/api/onboard/audit/start").await;
        assert!(started.is_empty(), "{started:?}");

        screen.click(AGAIN);
        screen.pump(1500).await;
        let asked = requests_to(&server, "/api/onboard/plan").await;
        let rules = asked.last().unwrap()["rules"].as_array().unwrap();
        assert_eq!(rules.len(), 1, "{rules:?}");
        assert_eq!(rules[0]["id"], "R-1");
        assert!(!tag_of(&screen.html(), "preflight-start").contains("disabled"));
    }
}

/// The inspection screen of two repositories, each with its own rule ticked.
fn two_repositories_proposed() -> Element {
    let rule = |id: &str, repo: &str| {
        json!({
            "id": id, "title": format!("Rule {id}"), "kind": "semantic", "scope": "repo-local",
            "repos": [repo], "is_auto_recommended": true, "recommended": true,
            "verification": "grounded"
        })
    };
    let report = serde_json::from_value(json!({
        "repos": ["me/api", "me/web"], "files_scanned": 10, "code_chars": 4000, "findings": [],
        "gated": false, "proposed_rules": [rule("R-1", "me/api"), rule("R-2", "me/web")]
    }));
    super::inspection_screen_tests::providers(Some(report.expect("a scan of two repositories")));
    rsx! { OnboardView { connection: None } }
}

/// A look at the other repository's rules changes nothing of the run, so the plan still counts.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_look_at_another_repositorys_rules_leaves_the_preflight_as_it_is() {
    let (server, _) = stub_server("agent", Sizes::Back).await;
    mount_job(&server, "running").await;
    mount_plan(&server, plan(None)).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = Screen::mount(two_repositories_proposed);
    screen.pump(900).await;
    screen.click_tour("run-inspection");
    screen.pump(1500).await;
    for (shown, repo) in [("me/api", "me/web"), ("me/web", "me/api")] {
        screen.pick_from(shown, repo);
        screen.pump(900).await;
        let html = screen.html();
        assert!(!html.contains("id=\"preflight-changed\""), "{repo}: {html}");
        assert!(!tag_of(&html, "preflight-start").contains("disabled"));
    }
    screen.click("preflight-start");
    screen.pump(900).await;
    let started = requests_to(&server, "/api/onboard/audit/start").await;
    assert_eq!(started.len(), 1);
    assert_eq!(started[0]["rules"].as_array().map(Vec::len), Some(2));
}

/// The panel's words follow the client text rules: no dashes, no serial comma.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_preflight_panel_has_no_dashes_and_no_serial_comma() {
    let (server, _) = stub_server("agent", Sizes::Back).await;
    mount_job(&server, "running").await;
    mount_plan(&server, plan(Some(REFUSAL))).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = inspect_with_limit("").await;
    let before = screen.html();
    change_limit(&mut screen, "5").await;
    for html in [before, screen.html()] {
        let at = html.find("id=\"inspection-preflight\"").expect("the panel");
        let panel = visible_text(&html[at..]);
        assert!(
            !panel.contains('\u{2014}') && !panel.contains('\u{2013}'),
            "{panel}"
        );
        assert!(!panel.contains(", and "), "{panel}");
    }
}

/// #1202: a plan with no suggestion in it (a server that did not send one) says so, and never
/// shows a figure the pre-flight did not make.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_plan_with_no_suggested_limit_says_none_was_sent() {
    let (server, _) = stub_server("agent", Sizes::Back).await;
    mount_job(&server, "running").await;
    let mut body = plan(None);
    body["plan"]
        .as_object_mut()
        .expect("the plan is an object")
        .remove("suggested_limit_usd");
    mount_plan(&server, body).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let screen = inspect_with_limit("50").await;
    let text = visible_text(&screen.html());
    assert!(
        text.contains("Suggested spend limit: not available"),
        "missing the none-sent line in:\n{text}"
    );
    assert!(
        !text.contains("Suggested spend limit: $"),
        "a figure the server never sent:\n{text}"
    );
}

/// #1202 round 2: a plan the server could not suggest a limit for says why in the panel, and shows
/// no figure.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_plan_with_no_suggestion_shows_the_servers_reason() {
    let (server, _) = stub_server("agent", Sizes::Back).await;
    mount_job(&server, "running").await;
    let mut body = plan(None);
    body["plan"]["suggested_limit_usd"] = Value::Null;
    body["plan"]["suggested_limit_none_reason"] = json!(
        "acme-unpriced-model-1 (used for the audit) has no list price, so what its calls cost \
         cannot be counted against a limit."
    );
    mount_plan(&server, body).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let screen = inspect_with_limit("50").await;
    let text = visible_text(&screen.html());
    assert!(
        text.contains(
            "Suggested spend limit: none, because acme-unpriced-model-1 (used for the audit) has"
        ),
        "missing the reason in:\n{text}"
    );
    assert!(!text.contains('`'), "no raw backticks:\n{text}");
    assert!(
        !text.contains("Suggested spend limit: $"),
        "a figure the server never suggested:\n{text}"
    );
}

/// The start names the folder of the window. A server on another one refuses it, and the screen says
/// so in place of a run.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_start_refused_by_a_server_on_another_folder_is_said_on_the_screen() {
    let (server, _) = stub_server("agent", Sizes::Back).await;
    let refusal = json!({
        "ok": false, "code": camerata_api_types::OTHER_DATA_FOLDER, "message": "Another folder.",
    });
    Mock::given(method("POST"))
        .and(path("/api/onboard/audit/start"))
        .and(wiremock::matchers::header_exists(
            camerata_api_types::DATA_FOLDER_HEADER,
        ))
        .respond_with(ResponseTemplate::new(409).set_body_json(refusal))
        .expect(1)
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = inspect_with_limit("50").await;
    screen.click("preflight-start");
    screen.pump(500).await;
    let text = visible_text(&screen.html());
    assert!(
        text.contains("The inspection was not started: Another folder."),
        "{text}"
    );
    assert!(!text.contains("Stop inspection"), "{text}");
}
