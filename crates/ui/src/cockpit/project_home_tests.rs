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

// ── The search box and the project count (#1252) ──

use crate::click_harness::Mounted;
use dioxus::html::Key;

const SEARCH: &str = "projects-search";
const CLEAR: &str = "projects-search-clear";

/// The three projects the search tests list: a mixed-case name, a name another one shares a word
/// with, and one already onboarded (so its card offers Reset onboarding).
async fn three_projects() -> MockServer {
    listing(serde_json::json!([
        { "id": "p-1", "name": "Acme Portal", "repos": ["acme/web"] },
        { "id": "p-2", "name": "Billing", "repos": ["acme/billing"] },
        { "id": "p-3", "name": "Portal Admin", "repos": ["acme/api"], "onboarded": ["acme/api"] }
    ]))
    .await
}

/// A stub server that lists `projects`, opens any of them and accepts every per-project write.
async fn listing(projects: serde_json::Value) -> MockServer {
    use wiremock::matchers::path_regex;

    let ok = || ResponseTemplate::new(200).set_body_json(serde_json::json!({"ok": true}));
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/projects"))
        .respond_with(ResponseTemplate::new(200).set_body_json(projects))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/onboard/draft"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::Value::Null))
        .mount(&server)
        .await;
    for verb in ["POST", "DELETE"] {
        Mock::given(method(verb))
            .and(path_regex("^/api/projects/"))
            .respond_with(ok())
            .mount(&server)
            .await;
    }
    server
}

/// The Projects home over `server`, once its list has loaded.
async fn loaded_home() -> Mounted {
    // The app's scripted dialog, so an Export never opens a real Save dialog.
    crate::click_harness::dialog();
    let mut page = Mounted::mount_app(home);
    page.until("the project list", |html| html.contains("pg-card-name"))
        .await;
    page
}

/// The project names on screen, in order.
fn cards(html: &str) -> Vec<String> {
    texts_of(html, "pg-card-name")
}

/// The count line, when there is one.
fn count_line(html: &str) -> Option<String> {
    texts_of(html, "pg-count").into_iter().next()
}

/// The text of every element whose class is exactly `class`.
fn texts_of(html: &str, class: &str) -> Vec<String> {
    html.split(&format!("class=\"{class}\""))
        .skip(1)
        .filter_map(|rest| {
            let (_, text) = rest.split_once('>')?;
            Some(text.split('<').next()?.trim().replace("&#34;", "\""))
        })
        .collect()
}

/// The value the search box shows, when there is one.
fn search_value(html: &str) -> Option<String> {
    let tag = html
        .split("<input")
        .skip(1)
        .find(|tag| tag.contains(&format!("data-control=\"{SEARCH}\"")))?;
    let tag = tag.split('>').next()?;
    let value = tag
        .split_once(" value=\"")
        .map_or("", |(_, rest)| rest.split('"').next().unwrap_or_default());
    Some(value.to_string())
}

/// Every `method path` the stub was asked, reads of the list aside.
async fn asked(server: &MockServer) -> Vec<String> {
    server
        .received_requests()
        .await
        .unwrap_or_default()
        .iter()
        .map(|r| format!("{} {}", r.method, r.url.path()))
        .collect()
}

/// #1252 C1: the count reads "3 projects", and "1 project" for one.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_home_counts_its_projects_with_the_right_plural() {
    let server = three_projects().await;
    {
        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let page = loaded_home().await;
        let html = dioxus_ssr::render(&page.vdom);
        assert_eq!(count_line(&html).as_deref(), Some("3 projects"), "{html}");
        let at = |needle: &str| html.find(needle).unwrap_or_else(|| panic!("no {needle}"));
        assert!(
            at("class=\"lede\"") < at("class=\"pg-count\"")
                && at("class=\"pg-count\"") < at("class=\"pg-list\""),
            "the count sits under the lede and above the list: {html}"
        );
    }

    let one = listing(serde_json::json!([{ "id": "p-1", "name": "Acme", "repos": [] }])).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", one.uri());
    let page = loaded_home().await;
    let html = dioxus_ssr::render(&page.vdom);
    assert_eq!(count_line(&html).as_deref(), Some("1 project"), "{html}");
}

/// #1252 C2: the box is there with its placeholder and its accessible label once projects are
/// listed, and neither it nor the count shows while loading or with no projects, where today's
/// sentences stay.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn no_search_box_while_loading_or_with_no_projects() {
    let server = three_projects().await;
    {
        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        crate::click_harness::dialog();
        let mut page = Mounted::mount_app(home);
        let loading = dioxus_ssr::render(&page.vdom);
        assert!(loading.contains("Loading projects\u{2026}"), "{loading}");
        assert_eq!(search_value(&loading), None, "{loading}");
        assert_eq!(count_line(&loading), None, "{loading}");

        let html = page
            .until("the project list", |html| html.contains("pg-card-name"))
            .await;
        assert_eq!(search_value(&html).as_deref(), Some(""), "{html}");
        assert!(html.contains("placeholder=\"Search projects\""), "{html}");
        assert!(html.contains("aria-label=\"Search projects\""), "{html}");
    }

    let none = listing(serde_json::json!([])).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", none.uri());
    let mut page = Mounted::mount_app(home);
    let html = page
        .until("the empty sentence", |html| {
            html.contains("No projects yet. Create one below to begin.")
        })
        .await;
    assert_eq!(search_value(&html), None, "{html}");
    assert_eq!(count_line(&html), None, "{html}");
}

/// #1252 C3: the text matches inside a name, whatever its case and its outer spaces, and an empty
/// (or blank) box shows every project.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn search_filters_by_name_ignoring_case_and_outer_spaces() {
    let server = three_projects().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = loaded_home().await;
    let all = vec!["Acme Portal", "Billing", "Portal Admin"];
    for (typed, expected) in [
        ("portal", vec!["Acme Portal", "Portal Admin"]),
        ("  BILL ", vec!["Billing"]),
        ("me po", vec!["Acme Portal"]),
        ("   ", all.clone()),
        ("", all),
    ] {
        page.input(SEARCH, typed);
        page.pump(100).await;
        let html = dioxus_ssr::render(&page.vdom);
        assert_eq!(cards(&html), expected, "typed {typed:?}: {html}");
    }
}

/// #1252 C4: while the filter hides a project the count says how many of how many show; a text
/// that hides none leaves the plain count.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_filtered_list_says_showing_m_of_n() {
    let server = three_projects().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = loaded_home().await;
    for (typed, expected) in [
        ("billing", "Showing 1 of 3 projects"),
        ("portal", "Showing 2 of 3 projects"),
        ("i", "Showing 2 of 3 projects"),
        ("l", "3 projects"),
    ] {
        page.input(SEARCH, typed);
        page.pump(100).await;
        let html = dioxus_ssr::render(&page.vdom);
        assert_eq!(count_line(&html).as_deref(), Some(expected), "{typed:?}");
    }
}

/// #1252 C5: no match shows the sentence with the typed text and a Clear search button, which
/// empties the box and brings every project back.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn no_match_shows_the_sentence_and_clear_search_restores_all() {
    let server = three_projects().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = loaded_home().await;
    page.input(SEARCH, "zebra");
    page.pump(100).await;
    let html = dioxus_ssr::render(&page.vdom);
    assert!(cards(&html).is_empty(), "{html}");
    assert_eq!(
        texts_of(&html, "pg-empty"),
        ["No projects match \"zebra\"."],
        "{html}"
    );
    assert!(html.contains("Clear search"), "{html}");

    page.click(CLEAR);
    page.pump(100).await;
    let html = dioxus_ssr::render(&page.vdom);
    assert_eq!(search_value(&html).as_deref(), Some(""), "{html}");
    assert_eq!(cards(&html).len(), 3, "{html}");
    assert!(!html.contains("Clear search"), "{html}");
}

/// #1252 C6: Esc empties the box; Esc with the box already empty changes nothing.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn esc_in_the_search_box_clears_it() {
    let server = three_projects().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = loaded_home().await;
    page.input(SEARCH, "billing");
    page.pump(100).await;
    // Another key is only typing: it never clears the box.
    page.key(SEARCH, Key::Enter);
    page.pump(100).await;
    let html = dioxus_ssr::render(&page.vdom);
    assert_eq!(search_value(&html).as_deref(), Some("billing"), "{html}");

    page.key(SEARCH, Key::Escape);
    page.pump(100).await;
    let cleared = dioxus_ssr::render(&page.vdom);
    assert_eq!(search_value(&cleared).as_deref(), Some(""), "{cleared}");
    assert_eq!(cards(&cleared).len(), 3, "{cleared}");

    page.key(SEARCH, Key::Escape);
    page.pump(100).await;
    assert_eq!(dioxus_ssr::render(&page.vdom), cleared);
}

/// #1252 C7: Open on the one card a filter leaves opens that card's project, not the project that
/// was first in the full list.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn open_on_a_filtered_card_opens_that_project() {
    let server = three_projects().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = loaded_home().await;
    page.input(SEARCH, "admin");
    page.pump(100).await;
    assert_eq!(cards(&dioxus_ssr::render(&page.vdom)), ["Portal Admin"]);
    page.click("open-p-3");
    page.pump(400).await;
    let opened: Vec<serde_json::Value> = server
        .received_requests()
        .await
        .unwrap_or_default()
        .iter()
        .filter(|r| r.method.as_str() == "POST" && r.url.path() == "/api/projects/active")
        .filter_map(|r| serde_json::from_slice(&r.body).ok())
        .collect();
    assert_eq!(opened, [serde_json::json!({ "id": "p-3" })]);
}

/// #1252 C7: Export, Reset onboarding and Remove from list on a filtered card act on its project.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn export_reset_and_remove_on_a_filtered_card_act_on_that_project() {
    let server = three_projects().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = loaded_home().await;
    page.input(SEARCH, "admin");
    page.pump(100).await;
    page.click("export-p-3");
    page.pump(200).await;
    // Reset and Remove each take two clicks: arm, then confirm.
    for mark in ["reset-p-3", "reset-p-3", "remove-p-3", "remove-p-3"] {
        page.click(mark);
        page.pump(200).await;
    }
    let mut acted: Vec<String> = asked(&server)
        .await
        .into_iter()
        .filter(|r| r.contains("/api/projects/"))
        .collect();
    acted.sort();
    assert_eq!(
        acted,
        [
            "DELETE /api/projects/p-3",
            "GET /api/projects/p-3/export",
            "POST /api/projects/p-3/reset-onboarding",
        ]
    );
}

/// The whole shell, with the contexts the app gives it, so a project really opens and closes.
fn shell() -> Element {
    use_context_provider(|| Signal::new(CockpitScreen::Projects));
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    use_context_provider(|| Signal::new(0_usize) as crate::loading::LoadingCount);
    rsx! { CockpitShell {} }
}

/// #1252 C8: the search text and its filtered list are still there after a project was opened and
/// left again with the real Back button.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_search_text_survives_opening_a_project_and_coming_back() {
    let server = three_projects().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    crate::click_harness::dialog();
    let mut page = Mounted::mount_app(shell);
    page.until("the project list", |html| html.contains("pg-card-name"))
        .await;
    page.input(SEARCH, "admin");
    page.pump(100).await;
    page.click("open-p-3");
    page.until("the project to open", |html| {
        !html.contains("Your projects")
    })
    .await;
    page.click("back-to-projects");
    let html = page
        .until("the project list again", |html| {
            html.contains("pg-card-name")
        })
        .await;
    assert_eq!(search_value(&html).as_deref(), Some("admin"), "{html}");
    assert_eq!(cards(&html), ["Portal Admin"], "{html}");
    assert_eq!(
        count_line(&html).as_deref(),
        Some("Showing 1 of 3 projects"),
        "{html}"
    );
}
