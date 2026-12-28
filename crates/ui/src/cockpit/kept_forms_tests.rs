use std::cell::RefCell;

use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;
use crate::click_harness::Mounted;
use crate::cockpit::scan_exclusions::{
    ScanExclusionsEditor, CHANGED_ELSEWHERE, EXCLUSIONS_SAVE_ID, EXCLUSIONS_TEXT_ID,
};

const TYPED: &str = "typed";
const AWAY: &str = "away";
const STORE: &str = "store";
const OTHER: &str = "other";

thread_local! {
    /// What the server has, for the form to open with.
    static SAVED: RefCell<String> = const { RefCell::new(String::new()) };
}

#[component]
fn Form(project: String) -> Element {
    let field = use_field(&project, "brief", || SAVED.with(|s| s.borrow().clone()));
    let mut text = field.text;
    rsx! {
        input { "data-control": TYPED, value: "{text}", oninput: move |e| text.set(e.value()) }
        button {
            "data-control": STORE,
            onclick: move |_| {
                let now = text.peek().clone();
                SAVED.with(|s| s.borrow_mut().clone_from(&now));
                field.stored(now);
            },
        }
        p { "over {field.saved}" }
    }
}

fn window() -> Element {
    use_context_provider(FormSessions::default);
    let mut away = use_signal(|| false);
    let mut project = use_signal(|| "p1");
    rsx! {
        button { "data-control": AWAY, onclick: move |_| away.toggle() }
        button {
            "data-control": OTHER,
            onclick: move |_| project.set(if project() == "p1" { "p2" } else { "p1" }),
        }
        if !away() {
            for p in [project()] {
                Form { key: "{p}", project: p }
            }
        }
    }
}

fn holds(page: &Mounted, text: &str) -> bool {
    page.html().contains(&format!("value=\"{text}\""))
}

fn save(text: &str) {
    SAVED.with(|s| *s.borrow_mut() = text.to_string());
}

#[tokio::test(flavor = "current_thread")]
async fn what_was_typed_into_a_form_stays_for_its_project_until_it_is_saved() {
    save("the first");
    let mut page = Mounted::mount_app(window);
    page.type_text(TYPED, "half a sen");
    page.pump(20).await;
    page.click(AWAY);
    page.pump(20).await;
    page.click(AWAY);
    page.pump(20).await;
    assert!(holds(&page, "half a sen"), "{}", page.html());
    page.click(OTHER);
    page.pump(20).await;
    assert!(holds(&page, "the first"), "{}", page.html());
    page.click(OTHER);
    page.pump(20).await;
    assert!(holds(&page, "half a sen"), "{}", page.html());

    page.click(STORE);
    page.pump(20).await;
    save("changed on another screen");
    page.click(AWAY);
    page.pump(20).await;
    page.click(AWAY);
    page.pump(20).await;
    assert!(
        holds(&page, "changed on another screen"),
        "a form that is as it was saved shows what is saved now: {}",
        page.html()
    );
}

/// A save that names what it was typed over must not name a newer list nobody has seen.
#[tokio::test(flavor = "current_thread")]
async fn typing_keeps_what_it_was_typed_over() {
    save("old");
    let mut page = Mounted::mount_app(window);
    page.type_text(TYPED, "old and mine");
    page.pump(20).await;
    page.click(AWAY);
    page.pump(20).await;
    save("old and theirs");
    page.click(AWAY);
    page.pump(20).await;
    assert!(holds(&page, "old and mine"), "{}", page.html());
    assert!(page.html().contains("over old<"), "{}", page.html());
}

fn inspection_with_excluded_files() -> Element {
    use_context_provider(FormSessions::default);
    let mut away = use_signal(|| false);
    rsx! {
        button { "data-control": AWAY, onclick: move |_| away.toggle() }
        if !away() {
            ScanExclusionsEditor {
                project_id: "p1",
                initial: SAVED.with(|s| s.borrow().lines().map(str::to_string).collect::<Vec<_>>()),
            }
        }
    }
}

/// The list grew on another screen while a pattern was half typed here. The typing is still there,
/// the editor says that the list changed, and a save names the old list, so the server refuses it
/// and the agreed file is not dropped.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn half_a_list_of_excluded_files_never_drops_what_was_agreed_meanwhile() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/projects/p1/scan-exclusions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "ok": false,
            "message": "The list changed since you opened it.",
            "current": ["app/a", "app/agreed"],
        })))
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    save("app/a");
    let mut page = Mounted::mount_app(inspection_with_excluded_files);
    page.type_text(EXCLUSIONS_TEXT_ID, "app/a\napp/mine");
    page.pump(20).await;
    page.click(AWAY);
    page.pump(20).await;
    save("app/a\napp/agreed");
    page.click(AWAY);
    page.pump(20).await;
    let html = page.html();
    assert!(html.contains("app/mine"), "{html}");
    assert!(html.contains(CHANGED_ELSEWHERE), "{html}");

    page.click(EXCLUSIONS_SAVE_ID);
    page.until("the refusal", |html| html.contains("since you opened it"))
        .await;
    let sent = server.received_requests().await.unwrap_or_default();
    let save = sent.iter().find(|r| r.method.as_str() == "POST");
    let body: serde_json::Value =
        serde_json::from_slice(&save.expect("a save").body).expect("a body");
    assert_eq!(body["based_on"], json!(["app/a"]), "{body}");
    assert!(page.html().contains("app/mine"), "{}", page.html());
}
