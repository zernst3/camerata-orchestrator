//! The export button against a server: with texts that sound like a certificate it warns first and
//! never blocks; the window edits and accepts them; without any, it exports at once.

use std::cell::{Cell, RefCell};
use std::time::Duration;

use camerata_api_types::review_view::{ClientTextsRecorded, WordToChangeField};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;
use crate::click_harness::Mounted;
use crate::cockpit::scan::EXPORT_CONTROL;
use crate::cockpit::tree::WritesOut;
use crate::toast::Toast;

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
    assert!(html.contains("1 text needs a look"), "{html}");
    assert_eq!(exports(), 0, "the warning comes before the export");
    page.click(control::ANYWAY);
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
    page.until("the warning", |h| h.contains("2 texts need a look"))
        .await;
    page.click(control::REVIEW);
    let html = page.until("the window", |h| h.contains(WINDOW_ID)).await;
    assert_eq!(html.matches("<mark").count(), 2, "{html}");
    for part in ["src/a.ts:12 (ARCH-LAYERS-1) and 2 more places", "Detail"] {
        assert!(html.contains(part), "{part}: {html}");
    }
    page.click(control::ACCEPT_ALL);
    page.until("nothing left", |h| h.contains("export-words-export"))
        .await;
    let accepted: Vec<ClientTextChoice> = sent(&server).await.remove(0).texts;
    let expected = texts.map(|t| ClientTextChoice {
        shown: t.to_string(),
        new: None,
    });
    assert_eq!(accepted, expected);
    page.click(control::EXPORT_NOW);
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
            "ok": false, "code": "read_only", "message": "This inspection can only be read."
        })),
    )
    .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount_app(button);
    page.click(EXPORT_CONTROL);
    page.until("the warning", |h| h.contains("export-words-review"))
        .await;
    page.click(control::REVIEW);
    page.until("the window", |h| h.contains(WINDOW_ID)).await;
    page.click(control::EDIT);
    page.until("the text box", |h| h.contains("export-words-input"))
        .await;
    page.type_text(control::INPUT, "One review.");
    page.pump(100).await;
    page.click(control::SAVE);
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

thread_local! {
    static OUT: RefCell<Option<WritesOut>> = const { RefCell::new(None) };
    static TOASTS: RefCell<Option<Signal<Vec<Toast>>>> = const { RefCell::new(None) };
}

const AWAY: &str = "the-panel";

/// The button on a page that counts the writes that are out. `AWAY` takes the button off the page.
fn page_with_button() -> Element {
    let out = use_context_provider(WritesOut::default);
    OUT.with(|o| *o.borrow_mut() = Some(out));
    let toasts = use_context_provider(|| Signal::new(Vec::<Toast>::new()));
    TOASTS.with(|t| *t.borrow_mut() = Some(toasts));
    let mut on = use_signal(|| true);
    rsx! {
        button { "data-control": AWAY, onclick: move |_| on.toggle() }
        if on() {
            {button()}
        }
    }
}

fn write_is_out() -> bool {
    OUT.with(|o| o.borrow().as_ref().expect("the page").any("p1"))
}

/// Press Accept all in the window over one text, and wait until it is sent.
async fn accept_all_pressed(server: &MockServer) -> Mounted {
    let mut page = Mounted::mount_app(page_with_button);
    page.click(EXPORT_CONTROL);
    page.until("the warning", |h| h.contains("export-words-review"))
        .await;
    page.click(control::REVIEW);
    page.until("the window", |h| h.contains(WINDOW_ID)).await;
    assert!(!write_is_out());
    page.click(control::ACCEPT_ALL);
    page.pump(150).await;
    assert_eq!(sent(server).await.len(), 1, "the write is on its way");
    page
}

/// Whether the control marked `mark` is off.
fn is_off(html: &str, mark: &str) -> bool {
    let at = html.find(&format!("data-control=\"{mark}\"")).expect(mark);
    let tag = html[..at].rfind('<').expect("its tag");
    let end = at + html[at..].find('>').expect("its end");
    html[tag..end].contains("disabled")
}

/// An export reads these texts, so none may go out while a change of them is on its way.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn export_anyway_is_off_while_a_text_is_being_stored() {
    let later = json(&waiting(&["Two compliance."])).set_delay(Duration::from_millis(900));
    let server = server(json(&waiting(&["One compliance."])), later).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = accept_all_pressed(&server).await;
    assert!(write_is_out(), "an export waits for it");
    assert!(is_off(&dioxus_ssr::render(&page.vdom), control::ANYWAY));
    let html = page.until("the answer", |h| h.contains("Two ")).await;
    assert!(!is_off(&html, control::ANYWAY), "{html}");
    assert!(!write_is_out());
}

/// The write ended with the button, and nobody heard that it was refused.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_text_being_stored_runs_to_its_end_when_the_button_is_gone() {
    let refusal = ResponseTemplate::new(409)
        .set_body_json(serde_json::json!({
            "ok": false, "code": "read_only", "message": "This inspection can only be read."
        }))
        .set_delay(Duration::from_millis(900));
    let server = server(json(&waiting(&["One compliance."])), refusal).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = accept_all_pressed(&server).await;
    page.click(AWAY);
    let html = page
        .until("the button to go", |h| !h.contains(WINDOW_ID))
        .await;
    assert!(!html.contains(EXPORT_CONTROL), "{html}");
    assert!(write_is_out(), "the write goes on without the button");
    page.pump(1500).await;
    assert!(!write_is_out());
    let toasts = TOASTS.with(|t| t.borrow().expect("the page"));
    let said: Vec<String> = page.vdom.in_scope(ScopeId::APP, || {
        toasts.peek().iter().map(|t| t.message.clone()).collect()
    });
    assert_eq!(
        said,
        ["The texts of the export: This inspection can only be read."]
    );
}

/// The window over two texts, just opened, on a page of its own.
async fn window_open(server: &MockServer) -> Mounted {
    let mut page = Mounted::mount_app(button);
    page.click(EXPORT_CONTROL);
    page.until("the warning", |h| h.contains("export-words-review"))
        .await;
    page.click(control::REVIEW);
    page.until("the window", |h| h.contains(WINDOW_ID)).await;
    assert_eq!(sent(server).await, vec![]);
    page
}

/// Escape and both Close buttons put the window away and accept nothing.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_window_closes_in_every_way_and_accepts_nothing() {
    let server = server(json(&waiting(&["One compliance."])), json(&waiting(&[]))).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    // The window's buttons without a mark, found by what a press does: two of them close it.
    let mut closing = 0;
    let page = window_open(&server).await;
    let buttons = page.listening("click");
    for n in 0..buttons {
        let mut page = window_open(&server).await;
        page.send_nth("click", n, "");
        page.pump(100).await;
        if sent(&server).await.is_empty() && !dioxus_ssr::render(&page.vdom).contains(WINDOW_ID) {
            closing += 1;
        }
        server.reset().await;
        for (verb, left) in [
            ("GET", waiting(&["One compliance."])),
            ("POST", waiting(&[])),
        ] {
            Mock::given(method(verb))
                .and(path(ROUTE))
                .respond_with(json(&left))
                .mount(&server)
                .await;
        }
    }
    // The cross, Close, and "Export anyway" on the warning behind the window.
    assert_eq!(closing, 3);
    let mut page = window_open(&server).await;
    page.send_nth("keydown", 0, "a");
    page.pump(50).await;
    assert!(dioxus_ssr::render(&page.vdom).contains(WINDOW_ID));
    page.send_nth("keydown", 0, "Escape");
    page.until("the window to close", |h| !h.contains(WINDOW_ID))
        .await;
    assert_eq!(sent(&server).await, vec![]);
}

/// Accept takes the one text it stands under, and Escape in the text box leaves the box and not
/// the window.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn accept_takes_one_text_and_escape_leaves_the_box_alone() {
    let texts = ["One compliance.", "Two compliance."];
    let server = server(json(&waiting(&texts)), json(&waiting(&texts[..1]))).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = window_open(&server).await;
    page.click(control::EDIT);
    page.until("the text box", |h| h.contains("export-words-input"))
        .await;
    page.send_nth("keydown", page.listening("keydown") - 1, "Escape");
    let html = page
        .until("the box to go", |h| !h.contains("export-words-input"))
        .await;
    assert!(html.contains(WINDOW_ID), "the window stays: {html}");
    page.click_nth_last(control::ACCEPT, 0);
    page.until("one text left", |h| h.matches("<mark").count() == 1)
        .await;
    let accepted = sent(&server).await.remove(0).texts;
    assert_eq!(accepted.len(), 1);
    assert!(texts.contains(&accepted[0].shown.as_str()) && accepted[0].new.is_none());
}

/// Save is for a changed text: with the same words, or none, there is nothing to store, and the
/// place would count as looked at.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn save_is_off_until_the_text_says_something_else() {
    let server = server(json(&waiting(&["One compliance."])), json(&waiting(&[]))).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = window_open(&server).await;
    page.click(control::EDIT);
    page.until("the text box", |h| h.contains("export-words-input"))
        .await;
    for (text, off) in [
        ("One compliance.", true),
        (" One compliance. ", true),
        ("  ", true),
        ("One review.", false),
    ] {
        page.type_text(control::INPUT, text);
        page.pump(100).await;
        let html = dioxus_ssr::render(&page.vdom);
        let save = &html[html.find("export-words-save").expect("Save")..];
        let save = &save[..save.find('>').expect("its end")];
        assert_eq!(save.contains("disabled"), off, "{text:?}: {save}");
    }
}
