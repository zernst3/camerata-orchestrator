//! The Projects list (`ProjectsHome`): the old plain delete is now "Remove from list" and says
//! what it does not do; the server refuses it while the project still holds data, and the screen
//! shows that sentence. These tests mount the real list against a stub server and click the real
//! button.

use super::*;
use dioxus::dioxus_core::{ElementId, Mutation, Mutations};
use std::time::Duration;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const REFUSAL: &str = "This project still has data on this machine. Use Delete source code from this machine or Delete project and all its data first.";

thread_local! {
    static TOASTS: std::cell::RefCell<Option<Signal<Vec<crate::toast::Toast>>>> =
        const { std::cell::RefCell::new(None) };
}

fn home() -> Element {
    let toasts = use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    TOASTS.with(|t| *t.borrow_mut() = Some(toasts));
    use_context_provider(|| Signal::new(CockpitScreen::Projects));
    use_context_provider(|| Signal::new(0_usize) as crate::loading::LoadingCount);
    rsx! { ProjectsHome {} }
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
    listeners: Vec<(String, ElementId)>,
    marks: Vec<(String, ElementId)>,
}

impl Wired {
    fn take(&mut self, m: &Mutations) {
        for e in &m.edits {
            match e {
                Mutation::NewEventListener { name, id } => self.listeners.push((name.clone(), *id)),
                Mutation::SetAttribute {
                    name: "data-test",
                    value: dioxus::dioxus_core::AttributeValue::Text(text),
                    id,
                    ..
                } => self.marks.push((text.clone(), *id)),
                _ => {}
            }
        }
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

async fn stub(delete: ResponseTemplate) -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/projects"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
            { "id": "p-1", "name": "Acme", "repos": ["acme/web"] }
        ])))
        .mount(&server)
        .await;
    Mock::given(method("DELETE"))
        .and(path("/api/projects/p-1"))
        .respond_with(delete)
        .mount(&server)
        .await;
    server
}

fn remove_button(w: &Wired) -> ElementId {
    w.marks
        .iter()
        .rev()
        .find(|(t, _)| t == "remove-from-list")
        .map(|(_, id)| *id)
        .unwrap_or_else(|| panic!("no Remove from list button: {:?}", w.marks))
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_old_delete_is_relabelled_and_sits_beside_the_data_deletes_not_in_place_of_them() {
    let server =
        stub(ResponseTemplate::new(200).set_body_json(serde_json::json!({"ok": true}))).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut vdom = VirtualDom::new(home);
    let mut w = Wired::default();
    w.take(&vdom.rebuild_to_vec());
    pump(&mut vdom, &mut w, 600).await;
    let html = dioxus_ssr::render(&vdom);
    assert!(html.contains("Remove from list"), "{html}");
    assert!(
        !html.contains(">Delete<"),
        "the plain button no longer says Delete: {html}"
    );
    assert!(html.contains("Delete project and all its data"), "{html}");
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn removing_a_project_that_holds_data_shows_the_servers_refusal_and_keeps_it() {
    let server = stub(ResponseTemplate::new(409).set_body_json(serde_json::json!({
        "ok": false, "code": "project_holds_data", "message": REFUSAL
    })))
    .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    let mut vdom = VirtualDom::new(home);
    let mut w = Wired::default();
    w.take(&vdom.rebuild_to_vec());
    pump(&mut vdom, &mut w, 600).await;

    // Two clicks: arm, then confirm.
    click(&vdom, remove_button(&w));
    pump(&mut vdom, &mut w, 200).await;
    click(&vdom, remove_button(&w));
    pump(&mut vdom, &mut w, 600).await;

    let messages = toast_messages();
    assert!(messages.iter().any(|m| m == REFUSAL), "{messages:?}");
    assert!(
        !messages.iter().any(|m| m.contains("removed from the list")),
        "{messages:?}"
    );
    assert!(
        dioxus_ssr::render(&vdom).contains("Acme"),
        "the project stays listed"
    );
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn removing_a_project_with_no_data_is_confirmed_by_the_server() {
    let server =
        stub(ResponseTemplate::new(200).set_body_json(serde_json::json!({"ok": true}))).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    let mut vdom = VirtualDom::new(home);
    let mut w = Wired::default();
    w.take(&vdom.rebuild_to_vec());
    pump(&mut vdom, &mut w, 600).await;
    click(&vdom, remove_button(&w));
    pump(&mut vdom, &mut w, 200).await;
    // The first click only warns, in words that do not promise a data deletion.
    let armed = toast_messages();
    assert!(
        armed
            .iter()
            .any(|m| m.contains("from the list") && m.contains("does not delete its data")),
        "{armed:?}"
    );
    assert!(
        !armed.iter().any(|m| m.contains("permanently delete")),
        "{armed:?}"
    );
    click(&vdom, remove_button(&w));
    pump(&mut vdom, &mut w, 600).await;
    assert!(
        toast_messages()
            .iter()
            .any(|m| m == "Project removed from the list."),
        "{:?}",
        toast_messages()
    );
}

const LOOP_GUARD_REFUSAL: &str = "The Loop guard in this import is 21, which is outside 1 to 20. \
     Nothing was imported. Fix the value in the file and import again.";

/// The real Projects page, the real Import button and the real import action: the file picker
/// is the recording platform answering with a file that holds a Loop guard of 21, and the
/// server (a stub here) refuses it with its sentence. The toast must carry that sentence, not
/// a generic "Import failed.", and no project may be created.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn importing_a_file_with_a_loop_guard_of_21_shows_the_servers_sentence_and_creates_nothing() {
    use camerata_ui::platform::Script;

    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("export.json");
    std::fs::write(&file, r#"{"name":"Imported","max_iterations":21}"#).unwrap();
    // The binary's one scripted platform (#922): a second install panics under plain `cargo test`.
    crate::click_harness::dialog().script(Script {
        files: [Some(file)].into(),
        ..Script::default()
    });

    let server =
        stub(ResponseTemplate::new(200).set_body_json(serde_json::json!({"ok": true}))).await;
    Mock::given(method("POST"))
        .and(path("/api/projects/import"))
        .respond_with(ResponseTemplate::new(422).set_body_json(serde_json::json!({
            "ok": false, "message": LOOP_GUARD_REFUSAL
        })))
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    let mut vdom = VirtualDom::new(home);
    let mut w = Wired::default();
    w.take(&vdom.rebuild_to_vec());
    pump(&mut vdom, &mut w, 600).await;

    let import = w
        .marks
        .iter()
        .rev()
        .find(|(t, _)| t == "import-project")
        .map(|(_, id)| *id)
        .unwrap_or_else(|| panic!("no Import button: {:?}", w.marks));
    click(&vdom, import);
    pump(&mut vdom, &mut w, 600).await;

    let messages = toast_messages();
    assert!(
        messages.iter().any(|m| m == LOOP_GUARD_REFUSAL),
        "{messages:?}"
    );
    assert!(
        !messages.iter().any(|m| m == "Import failed."),
        "{messages:?}"
    );
    let posts: Vec<String> = server
        .received_requests()
        .await
        .unwrap_or_default()
        .iter()
        .filter(|r| r.method.as_str() == "POST")
        .map(|r| r.url.path().to_string())
        .collect();
    assert_eq!(
        posts,
        vec!["/api/projects/import".to_string()],
        "only the import was asked for, no project was created"
    );
    let html = dioxus_ssr::render(&vdom);
    assert!(html.contains("Acme"), "{html}");
    assert!(!html.contains("Imported"), "no new project listed: {html}");
}

/// What the stub server answers for an import that brought limits in (#877).
fn imported_with_limits() -> serde_json::Value {
    serde_json::json!({
        "ok": true,
        "overwritten": false,
        "project": { "id": "p-2", "name": "Acme copy", "repos": [] },
        "limits": {
            "brought_in": [
                { "key": "agents_at_once", "label": "Agents at once", "value": 2, "unit": "runs" },
                { "key": "loop_guard", "label": "Loop guard", "value": 4, "unit": "passes" }
            ],
            "left_out": ["Per-unit budget"]
        }
    })
}

/// An overwrite answer: every limit the overwrite changed on this machine, with its old value.
fn overwritten_with_limits() -> serde_json::Value {
    serde_json::json!({
        "ok": true,
        "overwritten": true,
        "project": { "id": "p-1", "name": "Acme", "repos": [] },
        "limits": {
            "overwrite": true,
            "brought_in": [
                { "key": "agents_at_once", "label": "Agents at once", "value": 3, "unit": "runs", "was": 1 },
                { "key": "usage_line_percent", "label": "Usage line", "value": 90, "unit": "percent", "was": 50 }
            ],
            "left_out": []
        }
    })
}

/// A row the overwrite sent back to its default is named with the value it had.
const OVERWRITE_SUMMARY: &str =
    "Imported. Limits changed (2): Agents at once 3 runs (was 1), Usage \
     line 90 percent (was 50). Resolve the repo paths in the Rules view.";

const IMPORT_SUMMARY: &str = "Imported. Limits brought in: Agents at once 2 runs, Loop guard 4 \
     passes. Not imported, each machine sets its own: Per-unit budget. Resolve the repo paths in \
     the Rules view.";

fn import_button(w: &Wired) -> ElementId {
    w.marks
        .iter()
        .rev()
        .find(|(t, _)| t == "import-project")
        .map(|(_, id)| *id)
        .unwrap_or_else(|| panic!("no Import button: {:?}", w.marks))
}

/// #877: the real Projects page, the real Import button: the import summary lists the limits the
/// file brought in and the ones each machine keeps, by name and value.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_import_summary_lists_the_limits_it_brought_in() {
    use camerata_ui::platform::Script;

    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("export.json");
    std::fs::write(&file, r#"{"name":"Acme copy","max_iterations":4}"#).unwrap();
    crate::click_harness::dialog().script(Script {
        files: [Some(file)].into(),
        ..Script::default()
    });

    let server =
        stub(ResponseTemplate::new(200).set_body_json(serde_json::json!({"ok": true}))).await;
    Mock::given(method("POST"))
        .and(path("/api/projects/import"))
        .respond_with(ResponseTemplate::new(200).set_body_json(imported_with_limits()))
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    let mut vdom = VirtualDom::new(home);
    let mut w = Wired::default();
    w.take(&vdom.rebuild_to_vec());
    pump(&mut vdom, &mut w, 600).await;

    click(&vdom, import_button(&w));
    pump(&mut vdom, &mut w, 600).await;

    let messages = toast_messages();
    assert!(messages.iter().any(|m| m == IMPORT_SUMMARY), "{messages:?}");
}

/// #993: the stub answer for an older export that carried effort settings. The import ignored
/// them and says so.
fn imported_with_effort_left_out() -> serde_json::Value {
    serde_json::json!({
        "ok": true,
        "overwritten": false,
        "project": { "id": "p-2", "name": "Acme copy", "repos": [] },
        "limits": {
            "brought_in": [],
            "left_out": [],
            "effort_left_out": true
        }
    })
}

/// #993: the real Projects page, the real Import button: an older export that carried effort
/// settings gets the toast line saying they were not brought in and this machine's settings apply.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn an_import_of_a_file_with_effort_says_this_machines_effort_applies() {
    use camerata_ui::platform::Script;

    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("export.json");
    std::fs::write(
        &file,
        r#"{"name":"Acme copy","limits":{"tier_effort":{"opus":"low"}}}"#,
    )
    .unwrap();
    crate::click_harness::dialog().script(Script {
        files: [Some(file)].into(),
        ..Script::default()
    });

    let server =
        stub(ResponseTemplate::new(200).set_body_json(serde_json::json!({"ok": true}))).await;
    Mock::given(method("POST"))
        .and(path("/api/projects/import"))
        .respond_with(ResponseTemplate::new(200).set_body_json(imported_with_effort_left_out()))
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    let mut vdom = VirtualDom::new(home);
    let mut w = Wired::default();
    w.take(&vdom.rebuild_to_vec());
    pump(&mut vdom, &mut w, 600).await;

    click(&vdom, import_button(&w));
    pump(&mut vdom, &mut w, 600).await;

    let messages = toast_messages();
    assert!(
        messages.iter().any(|m| m
            == "Imported. No limits brought in: every limit is at its default. Effort settings \
                were not brought in: this machine's effort settings apply. Resolve the repo \
                paths in the Rules view."),
        "{messages:?}"
    );
}

/// #877: an import that overwrites a project, confirmed in the modal, names every limit it
/// changed on this machine, a row sent back to its default included.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn an_overwrite_confirmed_in_the_modal_lists_the_limits_it_brought_in() {
    use camerata_ui::platform::Script;
    use wiremock::matchers::body_partial_json;

    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("export.json");
    std::fs::write(&file, r#"{"name":"Acme","max_iterations":4}"#).unwrap();
    crate::click_harness::dialog().script(Script {
        files: [Some(file)].into(),
        ..Script::default()
    });

    let server =
        stub(ResponseTemplate::new(200).set_body_json(serde_json::json!({"ok": true}))).await;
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
        .respond_with(ResponseTemplate::new(200).set_body_json(overwritten_with_limits()))
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    let mut vdom = VirtualDom::new(home);
    let mut w = Wired::default();
    w.take(&vdom.rebuild_to_vec());
    pump(&mut vdom, &mut w, 600).await;

    click(&vdom, import_button(&w));
    pump(&mut vdom, &mut w, 600).await;
    let overwrite = w
        .marks
        .iter()
        .rev()
        .find(|(t, _)| t == "import-overwrite")
        .map(|(_, id)| *id)
        .unwrap_or_else(|| panic!("no Overwrite button in the modal: {:?}", w.marks));
    click(&vdom, overwrite);
    pump(&mut vdom, &mut w, 600).await;

    let messages = toast_messages();
    assert!(
        messages.iter().any(|m| m == OVERWRITE_SUMMARY),
        "{messages:?}"
    );
}

/// The list was read before an inspection of the project started. The dialog over the project's draft
/// says how it stands when the project is opened, and never what the list read, not even while the
/// new answer is on its way.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_draft_dialog_never_shows_an_older_state() {
    let server = stub(ResponseTemplate::new(200)).await;
    let answers = [
        (
            "GET",
            "/api/onboard/draft",
            serde_json::json!({ "scan": {
            "repos": ["acme/web"], "files_scanned": 1, "findings": [], "proposed_rules": [],
            "gated": false,
        } }),
        ),
        (
            "POST",
            "/api/projects/active",
            serde_json::json!({ "ok": true }),
        ),
    ];
    for (verb, at, body) in answers {
        Mock::given(method(verb))
            .and(path(at))
            .respond_with(ResponseTemplate::new(200).set_body_json(body))
            .mount(&server)
            .await;
    }
    let inspections = |stands: serde_json::Value| {
        ResponseTemplate::new(200).set_body_json(serde_json::json!({ "p-1": stands }))
    };
    let first = inspections(serde_json::json!({ "complete": 1 }));
    let later = inspections(serde_json::json!({ "complete": 1, "running": 1 }));
    let at = || Mock::given(method("GET")).and(path("/api/projects/inspections"));
    let first = at().respond_with(first).up_to_n_times(1).with_priority(1);
    first.mount(&server).await;
    let later = at().respond_with(later.set_delay(Duration::from_millis(600)));
    later.mount(&server).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    let mut vdom = VirtualDom::new(home);
    let mut w = Wired::default();
    w.take(&vdom.rebuild_to_vec());
    pump(&mut vdom, &mut w, 600).await;
    assert!(dioxus_ssr::render(&vdom).contains("inspected"));
    let open = w.marks.iter().rev().find(|(t, _)| t == "open-project");
    click(&vdom, open.expect("the Open button").1);
    let mut said = String::new();
    for _ in 0..60 {
        pump(&mut vdom, &mut w, 50).await;
        let html = dioxus_ssr::render(&vdom);
        if html.contains("Start over") {
            assert!(html.contains("An inspection is running"), "{html}");
            assert!(html.contains("the option you chose for a rule"), "{html}");
            said = html;
        }
    }
    assert!(!said.is_empty(), "the dialog never opened");
}
