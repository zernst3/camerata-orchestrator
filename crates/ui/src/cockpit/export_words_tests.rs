//! The export button against a server: with texts that sound like a certificate it warns first and
//! never blocks; the window edits and accepts them; without any, it exports at once.

use std::cell::Cell;

use camerata_api_types::review_view::{ClientTextsRecorded, WordToChangeField};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;
use crate::click_harness::Mounted;
use crate::cockpit::scan::EXPORT_CONTROL;

const ROUTE: &str = "/api/projects/p1/client-texts";

thread_local! {
    static EXPORTS: Cell<usize> = const { Cell::new(0) };
}

fn button() -> Element {
    rsx! {
        ExportButton {
            project_id: "p1".to_string(),
            inspection: None,
            busy: false,
            export: move |()| EXPORTS.with(|e| e.set(e.get() + 1)),
        }
    }
}

fn exports() -> usize {
    EXPORTS.with(Cell::get)
}

fn word(text: &str) -> WordToChange {
    WordToChange {
        rule_id: "ARCH-LAYERS-1".to_string(),
        place: "src/a.ts:12".to_string(),
        more_places: 2,
        field: WordToChangeField::Detail,
        word: "compliance".to_string(),
        text: text.to_string(),
        ..WordToChange::default()
    }
}

fn waiting(texts: &[&str]) -> ClientTextsRecorded {
    ClientTextsRecorded {
        words_to_change: texts.iter().map(|t| word(t)).collect(),
    }
}

async fn server(listed: ResponseTemplate, answered: ResponseTemplate) -> MockServer {
    let server = MockServer::start().await;
    for (verb, answer) in [("GET", listed), ("POST", answered)] {
        Mock::given(method(verb))
            .and(path(ROUTE))
            .respond_with(answer)
            .mount(&server)
            .await;
    }
    server
}

fn json(body: &ClientTextsRecorded) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(body)
}

/// What was sent to be changed or accepted, in order.
async fn sent(server: &MockServer) -> Vec<ClientTextsReq> {
    let requests = server.received_requests().await.unwrap_or_default();
    requests
        .iter()
        .filter(|r| r.method.as_str() == "POST")
        .map(|r| serde_json::from_slice(&r.body).expect("a request"))
        .collect()
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn with_no_such_text_the_button_exports_at_once() {
    let server = server(json(&waiting(&[])), json(&waiting(&[]))).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    EXPORTS.with(|e| e.set(0));
    let mut page = Mounted::mount_app(button);
    page.click(EXPORT_CONTROL);
    page.pump(400).await;
    assert_eq!(exports(), 1);
}

/// The answer of the export names what is left, so a list that cannot be read holds nothing up.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_list_that_cannot_be_read_does_not_hold_the_export() {
    let server = server(ResponseTemplate::new(500), ResponseTemplate::new(500)).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    EXPORTS.with(|e| e.set(0));
    let mut page = Mounted::mount_app(button);
    page.click(EXPORT_CONTROL);
    page.pump(400).await;
    assert_eq!(exports(), 1);
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_warning_comes_first_and_the_export_can_go_on_all_the_same() {
    let server = server(json(&waiting(&["One compliance."])), json(&waiting(&[]))).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    EXPORTS.with(|e| e.set(0));
    let mut page = Mounted::mount_app(button);
    page.click(EXPORT_CONTROL);
    let html = page
        .until("the warning", |h| h.contains("id=\"export-words\""))
        .await;
    assert!(html.contains("1 text holds a word"), "{html}");
    assert_eq!(exports(), 0, "the warning comes before the export");
    page.click("export-words-anyway");
    page.pump(200).await;
    assert_eq!(exports(), 1);
    assert_eq!(sent(&server).await, vec![], "nothing was accepted for them");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_window_shows_each_text_with_its_place_and_accepts_them_all() {
    let texts = ["One compliance.", "Two compliance."];
    let server = server(json(&waiting(&texts)), json(&waiting(&[]))).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    EXPORTS.with(|e| e.set(0));
    let mut page = Mounted::mount_app(button);
    page.click(EXPORT_CONTROL);
    page.until("the warning", |h| h.contains("2 texts hold a word"))
        .await;
    page.click("export-words-review");
    let html = page.until("the window", |h| h.contains(WINDOW_ID)).await;
    assert_eq!(html.matches("<mark").count(), 2, "{html}");
    for part in ["src/a.ts:12 (ARCH-LAYERS-1) and 2 more places", "Detail"] {
        assert!(html.contains(part), "{part}: {html}");
    }
    page.click("export-words-accept-all");
    page.until("nothing left", |h| h.contains("export-words-export"))
        .await;
    let accepted: Vec<ClientTextChoice> = sent(&server).await.remove(0).texts;
    let expected = texts.map(|t| ClientTextChoice {
        shown: t.to_string(),
        new: None,
    });
    assert_eq!(accepted, expected);
    page.click("export-words-export");
    let html = page
        .until("the window to close", |h| !h.contains(WINDOW_ID))
        .await;
    assert!(!html.contains("id=\"export-words\""), "{html}");
    assert_eq!(exports(), 1);
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_edited_text_is_sent_with_the_one_it_replaces_and_a_refusal_is_shown() {
    let server = server(
        json(&waiting(&["One compliance."])),
        ResponseTemplate::new(409).set_body_json(serde_json::json!({
            "code": "read_only", "message": "This inspection can only be read."
        })),
    )
    .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount_app(button);
    page.click(EXPORT_CONTROL);
    page.until("the warning", |h| h.contains("export-words-review"))
        .await;
    page.click("export-words-review");
    page.until("the window", |h| h.contains(WINDOW_ID)).await;
    page.click("export-words-edit");
    page.until("the text box", |h| h.contains("export-words-input"))
        .await;
    page.type_text("export-words-input", "One review.");
    page.pump(100).await;
    page.click("export-words-save");
    let html = page
        .until("the refusal", |h| h.contains("can only be read"))
        .await;
    assert!(
        html.contains("export-words-input"),
        "the text stays: {html}"
    );
    assert_eq!(
        sent(&server).await[0].texts,
        [ClientTextChoice {
            shown: "One compliance.".to_string(),
            new: Some("One review.".to_string()),
        }]
    );
}
