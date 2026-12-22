//! #1120: with the AI review off the inspection calls no model, so the "This run" settings, the
//! estimate and the pre-flight show one line in place of every cost figure and cost warning. The
//! real screen over a stub server, driven with the operator's real controls.

use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::{
    block, mount_job, requests_to, rules_proposed, stub_server, tag_of, visible_text, Screen,
    SharedProject, Sizes, RUN,
};

const LINE: &str = "This inspection makes no model calls, so it costs nothing.";
const HINT: &str = "Used when the AI review is on.";

/// A plan as the server answers it: figures, the warnings about cost and about models beside one
/// about a file, and the command line's text with its own figures.
async fn mount_plan_with_figures(server: &MockServer) {
    Mock::given(method("POST"))
        .and(path("/api/onboard/plan"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "ok": true,
            "client_engagement": false,
            "plan": {
                "repos": [{ "repo": "me/api", "files": 10, "lines": 1234, "bytes": 4000,
                            "left_out": [] }],
                "total_files": 10, "total_lines": 1234, "total_bytes": 4000,
                "projected_usd": 4.2,
                "suggested_limit_usd": 6.30,
                "minimum_limit_usd": 4.2,
                "limit_usd": 5.0,
                "warnings": [
                    "warning: me/api/seeds/data.js is over the 1 MB file size limit",
                    "note: batch mode is not available, running in parallel",
                    "WARNING: the estimate is above the spend limit, so this run is expected to stop"
                ],
                "refusal": null,
                "text": "  estimated cost: about $4.20\n  spend limit: $5.00\n"
            },
            "start_refusal": null,
        })))
        .with_priority(1)
        .mount(server)
        .await;
}

/// The stub server for `finder`, on a project that is or is not a client engagement.
async fn server_for(finder: &str, client: bool) -> (MockServer, SharedProject) {
    let (server, shared) = stub_server(finder, Sizes::Back).await;
    shared.0.lock().unwrap()["client_engagement"] = json!(client);
    mount_plan_with_figures(&server).await;
    mount_job(&server, "running").await;
    (server, shared)
}

/// The screen with rules proposed, a spend limit typed and `checks` picked.
async fn screen_with(limit: &str, checks: &str) -> Screen {
    let mut screen = Screen::mount(rules_proposed);
    screen.pump(900).await;
    screen.type_into("inspection-spend-limit", limit);
    screen.pump(200).await;
    screen.pick("inspection-checks", checks);
    screen.pump(200).await;
    screen
}

async fn open_preflight(screen: &mut Screen) -> String {
    screen.click_tour("run-inspection");
    screen.pump(1500).await;
    visible_text(&block(&screen.html(), "inspection-preflight"))
}

fn limit_field(screen: &Screen) -> String {
    tag_of(&screen.html(), "inspection-spend-limit")
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn with_the_ai_review_off_each_place_shows_one_line_and_no_figure() {
    for finder in ["agent", "engine"] {
        let (server, _) = server_for(finder, false).await;
        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let mut screen = screen_with("5", "deterministic").await;

        // The settings.
        let html = screen.html();
        let settings = visible_text(&block(&html, RUN));
        assert_eq!(settings.matches(LINE).count(), 1, "{finder}: {settings}");
        assert!(settings.contains(HINT), "{finder}: {settings}");
        assert!(!settings.contains("half price"), "{finder}: {settings}");
        assert!(!settings.contains('$'), "{finder}: {settings}");
        let field = limit_field(&screen);
        assert!(
            field.contains("disabled") && field.contains("value=\"5\""),
            "{finder}: {field}"
        );

        // The estimate.
        let estimate = visible_text(&block(&html, "inspection-estimate"));
        assert!(estimate.contains(LINE), "{finder}: {estimate}");
        assert!(
            !estimate.contains('$') && !estimate.contains("Estimated cost"),
            "{finder}: {estimate}"
        );

        // The pre-flight: what it would read stays, every figure and cost warning goes.
        let preflight = open_preflight(&mut screen).await;
        assert!(preflight.contains(LINE), "{finder}: {preflight}");
        for kept in [
            "Lines: 1,234",
            "Files admitted: 10",
            "Warnings (1):",
            "over the 1 MB file size limit",
        ] {
            assert!(preflight.contains(kept), "{finder}: {kept}: {preflight}");
        }
        for gone in [
            "$",
            "Projected cost",
            "spend limit",
            "Spend limit",
            "batch mode",
            "command line prints it",
        ] {
            assert!(!preflight.contains(gone), "{finder}: {gone}: {preflight}");
        }

        // Start is allowed as before and sends the limit the field kept.
        screen.click("preflight-start");
        screen.pump(1500).await;
        let started = requests_to(&server, "/api/onboard/audit/start").await;
        assert_eq!(started.len(), 1, "{finder}");
        assert_eq!(started[0]["run_ai_review"], json!(false), "{finder}");
        assert_eq!(started[0]["max_cost_usd"], json!(5.0), "{finder}");
    }
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn turning_the_ai_review_back_on_brings_the_figures_back_with_no_reload() {
    for finder in ["agent", "engine"] {
        let (server, _) = server_for(finder, false).await;
        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let mut screen = screen_with("5", "deterministic").await;
        screen.pick("inspection-checks", "all");
        screen.pump(400).await;

        let html = screen.html();
        let settings = visible_text(&block(&html, RUN));
        assert!(!settings.contains(LINE), "{finder}: {settings}");
        assert!(!settings.contains(HINT), "{finder}: {settings}");
        if finder == "engine" {
            assert!(settings.contains("Batch (half price"), "{settings}");
        }
        let field = limit_field(&screen);
        assert!(
            !field.contains("disabled") && field.contains("value=\"5\""),
            "{finder}: {field}"
        );
        let estimate = visible_text(&block(&html, "inspection-estimate"));
        assert!(
            estimate.contains("Estimated cost") && estimate.contains('$'),
            "{finder}: {estimate}"
        );
        assert!(!estimate.contains(LINE), "{finder}: {estimate}");

        let preflight = open_preflight(&mut screen).await;
        for back in [
            "Projected cost: about $4.20",
            "Suggested spend limit: $6.30",
            "Spend limit: $5.00",
            "Warnings (3):",
            "command line prints it",
        ] {
            assert!(preflight.contains(back), "{finder}: {back}: {preflight}");
        }
        assert!(!preflight.contains(LINE), "{finder}: {preflight}");
    }
}

/// A client engagement cannot start without a limit (the server's rule), so its field stays open
/// with the AI review off, and a refusal the server gives is still shown.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_client_project_keeps_the_spend_limit_field_open_with_the_ai_review_off() {
    let (server, _) = server_for("agent", true).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let screen = screen_with("", "deterministic").await;

    let field = limit_field(&screen);
    assert!(!field.contains("disabled"), "{field}");
    let settings = visible_text(&block(&screen.html(), RUN));
    assert!(settings.contains(LINE), "{settings}");
    assert!(!settings.contains(HINT), "{settings}");
}

/// A limit that is not a dollar amount still holds Start, so the field stays open to be fixed.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_limit_that_cannot_be_read_stays_open_with_the_ai_review_off() {
    let (server, _) = server_for("agent", false).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let screen = screen_with("abc", "deterministic").await;

    let field = limit_field(&screen);
    assert!(!field.contains("disabled"), "{field}");
}

/// A client engagement with no limit: the refusal points to a suggestion this panel does not
/// show, so the panel says there is none and what is enough.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_refusal_for_a_missing_limit_says_why_none_is_suggested() {
    let (server, _) = server_for("agent", true).await;
    Mock::given(method("POST"))
        .and(path("/api/onboard/plan"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "ok": true,
            "plan": { "repos": [], "total_files": 10, "total_lines": 1234, "warnings": [] },
            "start_refusal": "A client engagement needs a spend limit. Enter one above zero in \
                              US dollars (the pre-flight suggests one), then start again.",
        })))
        .with_priority(0)
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = screen_with("", "deterministic").await;
    let preflight = open_preflight(&mut screen).await;
    assert!(
        preflight.contains(
            "No limit is suggested because this inspection costs nothing. Any amount above zero \
             is enough."
        ),
        "{preflight}"
    );
}
