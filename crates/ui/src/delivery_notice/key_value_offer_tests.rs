//! The check under a refused send, mounted over a stub server and clicked: every listed
//! inspection is checked with one press, a check the server refuses says why and keeps the offer,
//! and a refusal for a value found in the text offers none.

use serde_json::json;
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;
use crate::click_harness::Mounted;
use crate::delivery_notice::DeliveryNotice;

const REFUSAL: &str = "The comment was not written: (the inspection of Acme started \
     2026-11-02T10:05:00Z) This inspection was saved by a build that did not record the key \
     values its secret search found, so no export of it can be checked for them yet. It needs \
     the key-value check first: choose Check this inspection for key values in the app.";

const EARLIER: &str = "the inspection of Acme started 2026-11-02T10:05:00Z";
const LATER: &str = "the inspection of Acme started 2026-11-03T10:05:00Z";

#[component]
fn Refused() -> Element {
    rsx! {
        DeliveryNotice { notice: REFUSAL.to_string(), control: "post-pr-comment".to_string() }
    }
}

#[component]
fn ValueFound() -> Element {
    rsx! {
        DeliveryNotice {
            notice: "The comment was not written: line 1 holds the wallet private key".to_string(),
            control: "post-pr-comment".to_string(),
        }
    }
}

fn listed(items: &[(&str, &str)]) -> ResponseTemplate {
    let inspections: Vec<_> = items
        .iter()
        .map(|(name, id)| {
            json!({ "name": name, "route": format!("/api/projects/p1/key-value-check?inspection={id}") })
        })
        .collect();
    ResponseTemplate::new(200).set_body_json(json!({
        "label": "Check this inspection for key values",
        "inspections": inspections,
    }))
}

async fn list_once(server: &MockServer, answer: ResponseTemplate) {
    Mock::given(method("GET"))
        .and(path("/api/key-value-checks"))
        .respond_with(answer)
        .up_to_n_times(1)
        .mount(server)
        .await;
}

async fn check_answers(server: &MockServer, id: &str, answer: ResponseTemplate) {
    Mock::given(method("POST"))
        .and(path("/api/projects/p1/key-value-check"))
        .and(query_param("inspection", id))
        .respond_with(answer)
        .expect(1)
        .mount(server)
        .await;
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn one_press_checks_every_listed_inspection_and_says_to_send_again() {
    let server = MockServer::start().await;
    list_once(&server, listed(&[(EARLIER, "a"), (LATER, "b")])).await;
    list_once(&server, listed(&[])).await;
    let done = ResponseTemplate::new(200).set_body_json(json!({ "ok": true, "message": "Done." }));
    check_answers(&server, "a", done.clone()).await;
    check_answers(&server, "b", done).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let mut ui = Mounted::mount_app(Refused);
    let html = ui
        .until("the offer", |h| {
            h.contains(">Check these 2 inspections for key values<")
        })
        .await;
    assert!(html.contains(EARLIER) && html.contains(LATER), "{html}");

    ui.click(CHECK_ALL_MARK);
    let html = ui.until("all checked", |h| h.contains(ALL_CHECKED)).await;
    assert!(!html.contains("key-value-check-run"), "the button stayed");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_refused_check_says_why_and_keeps_the_offer_for_that_inspection() {
    let server = MockServer::start().await;
    list_once(&server, listed(&[(EARLIER, "a")])).await;
    list_once(&server, listed(&[(EARLIER, "a")])).await;
    let why = "The one way out is to delete the inspection.";
    check_answers(
        &server,
        "a",
        ResponseTemplate::new(422).set_body_json(json!({ "ok": false, "message": why })),
    )
    .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let mut ui = Mounted::mount_app(Refused);
    ui.until("the offer", |h| {
        h.contains(">Check this inspection for key values<")
    })
    .await;
    ui.click(CHECK_ALL_MARK);
    let html = ui.until("why it refused", |h| h.contains(why)).await;
    assert!(
        html.contains(">Check this inspection for key values<"),
        "the offer went away: {html}"
    );
    assert!(!html.contains(ALL_CHECKED), "{html}");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_refusal_for_a_value_found_offers_no_check() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/key-value-checks"))
        .respond_with(listed(&[(EARLIER, "a")]))
        .expect(0)
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let mut ui = Mounted::mount_app(ValueFound);
    ui.pump(100).await;
    let html = ui
        .until("the notice", |h| h.contains("delivery-notice"))
        .await;
    assert!(!html.contains("key-value-check"), "{html}");
    server.verify().await;
}

#[component]
fn MessageLine() -> Element {
    rsx! {
        p { "{REFUSAL}" }
        KeyValueSendOffer { text: format!("Error: {REFUSAL}") }
    }
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_plain_message_line_offers_the_check_too() {
    let server = MockServer::start().await;
    list_once(&server, listed(&[(EARLIER, "a")])).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let mut ui = Mounted::mount_app(MessageLine);
    ui.until("the offer", |h| {
        h.contains(">Check this inspection for key values<")
    })
    .await;
}

/// The controls that show a refused send as a message of their own each mount the offer.
#[test]
fn every_send_message_line_mounts_the_offer() {
    for (file, source) in [
        ("ci_rules.rs", include_str!("../cockpit/uow/ci_rules.rs")),
        ("design.rs", include_str!("../design.rs")),
        (
            "story_authoring.rs",
            include_str!("../cockpit/uow/story_authoring.rs"),
        ),
    ] {
        assert!(source.contains("KeyValueSendOffer {"), "{file}");
    }
}

#[test]
fn the_mark_is_the_servers_way_out() {
    assert!(camerata_server::key_values::KEY_VALUE_CHECK_WAY_OUT.contains(NEEDS_CHECK_MARK));
}
