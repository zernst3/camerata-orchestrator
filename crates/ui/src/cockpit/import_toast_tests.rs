//! #1010: the toast after an import that overwrites a project lists every Run limit whose value
//! changed, and that list stays on screen until the person dismisses it. These tests mount the
//! real Projects page beside the real toast host, click the real Import button and the real
//! Overwrite button against a stub server, then move tokio's clock past the toast timeout
//! instead of waiting for it: the clock is paused once the toast is up and advanced by hand, so
//! nothing depends on how fast the machine is.

use super::*;
use dioxus::dioxus_core::{ElementId, Mutation, Mutations};
use std::time::Duration;
use wiremock::matchers::{body_partial_json, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

thread_local! {
    static TOASTS: std::cell::RefCell<Option<Signal<Vec<crate::toast::Toast>>>> =
        const { std::cell::RefCell::new(None) };
}

/// The Projects page and the toast host, as the app root mounts them.
fn home() -> Element {
    let toasts = use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    TOASTS.with(|t| *t.borrow_mut() = Some(toasts));
    use_context_provider(|| Signal::new(CockpitScreen::Projects));
    use_context_provider(|| Signal::new(0_usize) as crate::loading::LoadingCount);
    rsx! {
        ProjectsHome {}
        crate::toast::ToastHost {}
    }
}

fn toast_messages() -> Vec<String> {
    TOASTS.with(|t| {
        t.borrow()
            .as_ref()
            .map(|s| s.read().iter().map(|t| t.message.clone()).collect())
            .unwrap_or_default()
    })
}

#[derive(Default)]
struct Wired {
    marks: Vec<(String, ElementId)>,
}

impl Wired {
    fn take(&mut self, m: &Mutations) {
        for e in &m.edits {
            if let Mutation::SetAttribute {
                name: "data-test",
                value: dioxus::dioxus_core::AttributeValue::Text(text),
                id,
                ..
            } = e
            {
                self.marks.push((text.clone(), *id));
            }
        }
    }

    fn mark(&self, name: &str) -> ElementId {
        self.marks
            .iter()
            .rev()
            .find(|(t, _)| t == name)
            .map(|(_, id)| *id)
            .unwrap_or_else(|| panic!("nothing marked {name}: {:?}", self.marks))
    }
}

async fn pump(vdom: &mut VirtualDom, w: &mut Wired, ms: u64) {
    let until = tokio::time::Instant::now() + Duration::from_millis(ms);
    while tokio::time::Instant::now() < until {
        let _ = tokio::time::timeout(Duration::from_millis(10), vdom.wait_for_work()).await;
        w.take(&vdom.render_immediate_to_vec());
    }
}

fn click(vdom: &VirtualDom, id: ElementId) {
    let data: Box<dyn std::any::Any> = Box::new(dioxus::html::SerializedMouseData::default());
    let platform: std::rc::Rc<dyn std::any::Any> =
        std::rc::Rc::new(dioxus::html::PlatformEventData::new(data));
    vdom.runtime()
        .handle_event("click", dioxus::dioxus_core::Event::new(platform, true), id);
}

/// The toast timer these tests run under, set explicitly so a value in the shell cannot move it.
const TOAST_SECS: u64 = 10;

/// A stub server whose import of "Acme" conflicts with the listed project, and whose confirmed
/// overwrite answers with `limits`.
async fn stub(limits: serde_json::Value) -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/projects"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
            { "id": "p-1", "name": "Acme", "repos": ["acme/web"] }
        ])))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/projects/import"))
        .and(body_partial_json(serde_json::json!({ "overwrite": false })))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "ok": false, "conflict": true, "name": "Acme",
            "message": "A project named \"Acme\" already exists. Importing will overwrite it."
        })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/projects/import"))
        .and(body_partial_json(serde_json::json!({ "overwrite": true })))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "ok": true,
            "overwritten": true,
            "project": { "id": "p-1", "name": "Acme", "repos": [] },
            "limits": limits
        })))
        .mount(&server)
        .await;
    server
}

/// Mount the page, import a file named "Acme" with the real Import button, confirm the real
/// Overwrite button and wait until the toast `expected` is on screen. The clock is still real.
async fn overwrite_and_see(expected: &str) -> (VirtualDom, Wired, tempfile::TempDir) {
    use camerata_ui::platform::Script;

    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("export.json");
    std::fs::write(&file, r#"{"name":"Acme","max_iterations":4}"#).unwrap();
    crate::click_harness::dialog().script(Script {
        files: [Some(file)].into(),
        ..Script::default()
    });
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    let mut vdom = VirtualDom::new(home);
    let mut w = Wired::default();
    w.take(&vdom.rebuild_to_vec());
    pump(&mut vdom, &mut w, 600).await;

    click(&vdom, w.mark("import-project"));
    pump(&mut vdom, &mut w, 600).await;
    click(&vdom, w.mark("import-overwrite"));
    pump(&mut vdom, &mut w, 600).await;

    let messages = toast_messages();
    assert!(messages.iter().any(|m| m == expected), "{messages:?}");
    assert!(
        dioxus_ssr::render(&vdom).contains(expected),
        "the toast is drawn"
    );
    (vdom, w, dir)
}

/// Stop the real clock and move it past the toast timeout, then let the page react.
async fn past_the_toast_timeout(vdom: &mut VirtualDom, w: &mut Wired) {
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(TOAST_SECS + 1)).await;
    pump(vdom, w, 200).await;
}

const CHANGED: &str = "Imported. Limits changed (2): Agents at once 3 runs (was 1), Usage \
     line 90 percent (was 50). Resolve the repo paths in the Rules view.";

/// The real page, the real Import and Overwrite buttons: the toast that lists the changed limits
/// is still there after the normal timeout, and the dismiss control closes it.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_changed_limits_toast_stays_past_the_timeout_and_closes_on_dismiss() {
    let server = stub(serde_json::json!({
        "overwrite": true,
        "brought_in": [
            { "key": "agents_at_once", "label": "Agents at once", "value": 3, "unit": "runs", "was": 1 },
            { "key": "usage_line_percent", "label": "Usage line", "value": 90, "unit": "percent", "was": 50 }
        ],
        "left_out": []
    }))
    .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let _secs = camerata_test_env::EnvGuard::set("CAMERATA_UI_TOAST_SECS", TOAST_SECS.to_string());
    let (mut vdom, mut w, _dir) = overwrite_and_see(CHANGED).await;

    past_the_toast_timeout(&mut vdom, &mut w).await;
    let messages = toast_messages();
    assert!(
        messages.iter().any(|m| m == CHANGED),
        "the changed-limits toast is still there after the normal timeout: {messages:?}"
    );
    let html = dioxus_ssr::render(&vdom);
    assert!(html.contains(CHANGED), "and still drawn: {html}");
    assert!(
        html.contains("aria-label=\"Dismiss\""),
        "it carries a named dismiss control: {html}"
    );
    if let Err(why) = crate::toast::live_host_holding(&html, CHANGED) {
        panic!("a screen reader announces the changed-limits toast: {why}");
    }

    click(&vdom, w.mark("toast-dismiss"));
    pump(&mut vdom, &mut w, 200).await;
    let messages = toast_messages();
    assert!(
        !messages.iter().any(|m| m == CHANGED),
        "dismiss closes it: {messages:?}"
    );
    assert!(!dioxus_ssr::render(&vdom).contains(CHANGED));
}

const UNCHANGED: &str = "Imported. No limits changed. Resolve the repo paths in the Rules view.";

/// Twin: the same overwrite that changed no limit carries no list, so its toast still closes on
/// the shared timer.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn an_overwrite_that_changed_no_limit_still_closes_on_the_timer() {
    let server = stub(serde_json::json!({
        "overwrite": true, "brought_in": [], "left_out": []
    }))
    .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let _secs = camerata_test_env::EnvGuard::set("CAMERATA_UI_TOAST_SECS", TOAST_SECS.to_string());
    let (mut vdom, mut w, _dir) = overwrite_and_see(UNCHANGED).await;

    past_the_toast_timeout(&mut vdom, &mut w).await;
    let messages = toast_messages();
    assert!(
        !messages.iter().any(|m| m == UNCHANGED),
        "an ordinary toast closes on the timer: {messages:?}"
    );
    assert!(!dioxus_ssr::render(&vdom).contains(UNCHANGED));
}
