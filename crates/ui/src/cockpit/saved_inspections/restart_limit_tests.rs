//! #927: **Start again on this build** has a spend limit field, filled in with the limit the
//! inspection was saved with. The limit in the field is sent with the restart
//! (`POST /api/inspections/:id/restart?max_cost_usd=`), checked as the scan screen checks its own
//! limit: a value that is not a positive dollar amount says so and sends nothing; a blank field
//! is no limit.
//!
//! The real panel is mounted over a stub of the server, its "Start again on this build" wired to
//! the request the scan screen sends ([`super::start_again_on_this_build`]); the field is typed
//! into and the button clicked with the real events.

use camerata_ui::app_folder::AppFolder;
use camerata_ui_core::saved_inspections::SavedInspection;
use dioxus::prelude::*;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::{mark, start_again_on_this_build, SavedInspectionsPanel, StartAgain};
use crate::delivery_notice::click_support::Mounted;

/// A cockpit inspection another build started, saved under a $5 limit, as `GET /api/inspections`
/// lists it.
fn saved_under_five() -> SavedInspection {
    serde_json::from_value(serde_json::json!({
        "id": "r1", "started": "2026-10-29T10:00:00Z", "repos": ["acme/one"],
        "status": "interrupted", "origin": "cockpit", "remaining_parts": 6,
        "estimate_usd": 0.4, "resumable_here": false, "reasons": [],
        "started_on_build": "1a2b3c4d5e6f", "other_build": true,
        "build_refusal": "This inspection was started on build 1a2b3c4d5e6f and cannot be \
            continued on this build. The build that starts an inspection must finish it.",
        "spend_limit_usd": 5.0
    }))
    .unwrap()
}

/// The real panel with the saved inspection, its "Start again on this build" sending the request
/// the scan screen sends.
fn panel() -> Element {
    rsx! {
        SavedInspectionsPanel {
            saved: vec![saved_under_five()],
            on_restart: EventHandler::new(|again: StartAgain| {
                spawn(async move {
                    let _ = start_again_on_this_build(&AppFolder::default(), &again.run_id, again.max_cost_usd).await;
                });
            }),
        }
    }
}

/// A stub server that starts the restart's job; the guard points the app at it.
async fn server() -> (MockServer, camerata_test_env::EnvGuard) {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/inspections/r1/restart"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({"job_id": "j2"})))
        .mount(&server)
        .await;
    let guard = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    (server, guard)
}

/// The restart requests the stub saw, each as its query.
async fn restarts(server: &MockServer) -> Vec<String> {
    server
        .received_requests()
        .await
        .unwrap_or_default()
        .into_iter()
        .filter(|r| r.url.path() == "/api/inspections/r1/restart")
        .map(|r| r.url.query().unwrap_or("").to_string())
        .collect()
}

/// The field is there, labelled, with the saved $5 limit filled in.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn start_again_shows_the_limit_field_with_the_saved_limit_filled_in() {
    let (_server, _env) = server().await;
    let mounted = Mounted::mount(panel);
    let html = mounted.html();
    assert!(html.contains("Start again on this build"), "{html}");
    assert!(html.contains("Spend limit (USD)"), "{html}");
    assert!(
        html.contains(r#"data-control="start-again-limit""#) && html.contains(r#"value="5""#),
        "the field holds the saved limit: {html}"
    );
}

/// A new limit typed in the field is the one the restart asks for.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn start_again_sends_the_limit_typed_in_its_field() {
    let (server, _env) = server().await;
    let mut mounted = Mounted::mount(panel);
    mounted.input(mark::START_AGAIN_LIMIT, "40");
    mounted.pump(50).await;
    mounted.click(mark::START_AGAIN);
    mounted.pump(300).await;
    assert_eq!(restarts(&server).await, vec!["max_cost_usd=40".to_string()]);
}

/// The saved limit, left as it is, is sent as it is.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn start_again_with_the_field_as_filled_in_sends_the_saved_limit() {
    let (server, _env) = server().await;
    let mut mounted = Mounted::mount(panel);
    mounted.click(mark::START_AGAIN);
    mounted.pump(300).await;
    assert_eq!(restarts(&server).await, vec!["max_cost_usd=5".to_string()]);
}

/// A limit that is not a positive dollar amount says so under the field and sends nothing.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn start_again_with_a_limit_that_is_not_a_positive_amount_sends_nothing() {
    let (server, _env) = server().await;
    let mut mounted = Mounted::mount(panel);
    for bad in ["abc", "0", "-3"] {
        mounted.input(mark::START_AGAIN_LIMIT, bad);
        mounted.pump(50).await;
        mounted.click(mark::START_AGAIN);
        let html = mounted
            .until("the field's refusal", |h| {
                h.contains("is not a positive dollar amount")
            })
            .await;
        assert!(
            html.contains(&format!(
                "The spend limit &#34;{bad}&#34; is not a positive dollar amount"
            )) || html.contains(&format!(
                "The spend limit \"{bad}\" is not a positive dollar amount"
            )),
            "{bad}: {html}"
        );
    }
    mounted.pump(100).await;
    assert!(restarts(&server).await.is_empty(), "nothing was sent");
}

/// A cleared field is no limit, as on the scan screen: the restart says so with an empty value,
/// and the server's spend checks decide (a client inspection needs a limit).
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn start_again_with_a_cleared_field_asks_for_no_limit() {
    let (server, _env) = server().await;
    let mut mounted = Mounted::mount(panel);
    mounted.input(mark::START_AGAIN_LIMIT, "");
    mounted.pump(50).await;
    mounted.click(mark::START_AGAIN);
    mounted.pump(300).await;
    assert_eq!(restarts(&server).await, vec!["max_cost_usd=".to_string()]);
}

/// The refusal stays put until the field changes; nothing is sent in the meantime.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_corrected_limit_is_sent_after_a_refused_one() {
    let (server, _env) = server().await;
    let mut mounted = Mounted::mount(panel);
    mounted.input(mark::START_AGAIN_LIMIT, "abc");
    mounted.pump(50).await;
    mounted.click(mark::START_AGAIN);
    mounted
        .until("the field's refusal", |h| {
            h.contains("is not a positive dollar amount")
        })
        .await;
    mounted.input(mark::START_AGAIN_LIMIT, "$1,250");
    mounted.pump(50).await;
    mounted.click(mark::START_AGAIN);
    mounted.pump(300).await;
    assert_eq!(
        restarts(&server).await,
        vec!["max_cost_usd=1250".to_string()]
    );
}
