//! "Continue where you left off" on the Projects screen (Hearth-sample bug, 2026-11-19): the
//! real Open button, the real prompt, the real Continue button, then the real onboarding screen
//! it lands on. The server answers the draft read the way it now does for a draft that had no
//! review but a saved finished inspection of the same repos (the server's own end-to-end test
//! `continue_restores_the_review_from_the_saved_inspection_e2e` pins that half), so the screen
//! must show the review that came back, not a blank start.

use super::*;
use dioxus::dioxus_core::{ElementId, Mutation, Mutations};
use std::time::Duration;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

thread_local! {
    static TOASTS: std::cell::RefCell<Option<Signal<Vec<crate::toast::Toast>>>> =
        const { std::cell::RefCell::new(None) };
}

fn gate() -> Element {
    let toasts = use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    TOASTS.with(|t| *t.borrow_mut() = Some(toasts));
    let screen = use_context_provider(|| Signal::new(CockpitScreen::Projects));
    use_context_provider(|| Signal::new(0_usize) as crate::loading::LoadingCount);
    use_context_provider(|| Signal::new(None::<ScanReportView>));
    use_context_provider(|| Signal::new(CockpitView::Stories));
    use_context_provider(AuditJobs::default);
    match screen() {
        CockpitScreen::Projects => rsx! { ProjectsHome {} },
        CockpitScreen::InProject => rsx! { OnboardView { connection: None } },
    }
}

/// The words on screen: markup and style blocks removed, whitespace collapsed.
fn visible_text(html: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    let mut rest = html;
    while let Some(i) = rest.find("<style>") {
        let (head, tail) = rest.split_at(i);
        for c in head.chars() {
            match c {
                '<' => in_tag = true,
                '>' => {
                    in_tag = false;
                    out.push(' ');
                }
                c if !in_tag => out.push(c),
                _ => {}
            }
        }
        rest = tail.split_once("</style>").map_or("", |(_, r)| r);
    }
    for c in rest.chars() {
        match c {
            '<' => in_tag = true,
            '>' => {
                in_tag = false;
                out.push(' ');
            }
            c if !in_tag => out.push(c),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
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

    fn click(&self, vdom: &VirtualDom, mark: &str) {
        let id = self
            .marks
            .iter()
            .rev()
            .find(|(t, _)| t == mark)
            .map(|(_, id)| *id)
            .unwrap_or_else(|| panic!("no element marked {mark}: {:?}", self.marks));
        let data: Box<dyn std::any::Any> = Box::new(dioxus::html::SerializedMouseData::default());
        let platform: std::rc::Rc<dyn std::any::Any> =
            std::rc::Rc::new(dioxus::html::PlatformEventData::new(data));
        vdom.runtime()
            .handle_event("click", dioxus::dioxus_core::Event::new(platform, true), id);
    }
}

async fn pump(vdom: &mut VirtualDom, w: &mut Wired, ms: u64) {
    let until = tokio::time::Instant::now() + Duration::from_millis(ms);
    while tokio::time::Instant::now() < until {
        let _ = tokio::time::timeout(Duration::from_millis(10), vdom.wait_for_work()).await;
        w.take(&vdom.render_immediate_to_vec());
    }
}

fn scan_with(findings: &serde_json::Value) -> serde_json::Value {
    serde_json::json!({
        "repos": ["me/api"], "files_scanned": 1, "findings": findings,
        "proposed_rules": [], "gated": false
    })
}

async fn server_with_draft(draft: ResponseTemplate) -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/projects"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
            { "id": "p-1", "name": "Hearth", "repos": ["me/api"] }
        ])))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/projects/active"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({"ok": true})))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/onboard/draft"))
        .respond_with(draft)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/onboard/draft"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({"ok": true})))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/projects/active"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "id": "p-1", "name": "Hearth", "client_name": ""
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/projects/p-1/decisions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "decisions": [], "standings": [], "migrated_from_draft": true, "latest_run_id": "insp-1"
        })))
        .mount(&server)
        .await;
    server
}

async fn open_the_project(vdom: &mut VirtualDom, w: &mut Wired) {
    w.take(&vdom.rebuild_to_vec());
    pump(vdom, w, 600).await;
    w.click(vdom, "open-project");
    pump(vdom, w, 600).await;
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn continue_on_a_draft_that_got_its_review_back_lands_on_the_restored_review() {
    let findings = serde_json::json!([
        { "repo": "me/api", "path": "src/hearth_leak.rs", "line": 9, "rule_id": "R-B",
          "severity": "critical", "snippet": "leak", "detail": "d", "status": "active",
          "kind": "defect" },
    ]);
    // The draft the server hands back: scan, plus the review adopted from the saved inspection.
    let server = server_with_draft(ResponseTemplate::new(200).set_body_json(serde_json::json!({
        "scan": scan_with(&serde_json::json!([])),
        "audit": scan_with(&findings),
    })))
    .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    let mut vdom = VirtualDom::new(gate);
    let mut w = Wired::default();
    open_the_project(&mut vdom, &mut w).await;

    let prompt = dioxus_ssr::render(&vdom);
    assert!(prompt.contains("Onboarding in progress"), "{prompt}");
    assert!(prompt.contains("Continue where you left off"), "{prompt}");

    w.click(&vdom, "continue-onboarding");
    pump(&mut vdom, &mut w, 1_500).await;
    // No inspection of this project is complete, so the page opens at its top.
    let at_table = vdom.in_scope(ScopeId::APP, || *super::tree::OPEN_AT_TABLE.peek());
    assert!(!at_table);

    let html = dioxus_ssr::render(&vdom);
    assert!(
        !html.contains("Continue where you left off"),
        "the prompt is gone: {html}"
    );
    // The restored review's own summary line, in the words the screen uses.
    let text = visible_text(&html);
    assert!(
        text.contains("1 repos 1 findings 1 high severity findings"),
        "the review that came back is on screen: {text}"
    );
    assert!(
        !text.contains("0 findings"),
        "it is not the blank scan: {text}"
    );
    assert!(
        toast_messages().is_empty(),
        "no error toast: {:?}",
        toast_messages()
    );
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn opening_a_project_whose_draft_cannot_be_read_says_so_and_does_not_pretend_nothing_is_saved(
) {
    let server = server_with_draft(ResponseTemplate::new(200).set_body_json(serde_json::json!({
        "scan": scan_with(&serde_json::json!([])),
        "audit": { "repos": ["me/api"], "findings": 7 },
    })))
    .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    let mut vdom = VirtualDom::new(gate);
    let mut w = Wired::default();
    open_the_project(&mut vdom, &mut w).await;

    let messages = toast_messages();
    assert!(
        messages
            .iter()
            .any(|m| m.starts_with("The saved review in your onboarding draft could not be read")),
        "the operator is told: {messages:?}"
    );
}

/// **Start over** in the prompt enters the project only when its draft was cleared.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn start_over_stays_on_the_prompt_until_the_draft_is_cleared() {
    let server = server_with_draft(ResponseTemplate::new(200).set_body_json(serde_json::json!({
        "scan": scan_with(&serde_json::json!([])),
    })))
    .await;
    let clear = |status: u16, body: serde_json::Value| {
        Mock::given(method("POST"))
            .and(path("/api/onboard/draft/clear"))
            .and(wiremock::matchers::query_param("project_id", "p-1"))
            .respond_with(ResponseTemplate::new(status).set_body_json(body))
    };
    let refusal = serde_json::json!({ "ok": false, "message": "Another data folder." });
    let refused = clear(409, refusal).mount_as_scoped(&server).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    let mut vdom = VirtualDom::new(gate);
    let mut w = Wired::default();
    open_the_project(&mut vdom, &mut w).await;

    w.click(&vdom, "start-over");
    pump(&mut vdom, &mut w, 100).await;
    w.click(&vdom, "start-over");
    pump(&mut vdom, &mut w, 600).await;
    assert_eq!(
        toast_messages(),
        ["The saved draft was not cleared: Another data folder."]
    );
    assert!(dioxus_ssr::render(&vdom).contains("Onboarding in progress"));

    drop(refused);
    clear(200, serde_json::json!({ "ok": true }))
        .expect(1)
        .mount(&server)
        .await;
    w.click(&vdom, "start-over");
    pump(&mut vdom, &mut w, 100).await;
    w.click(&vdom, "start-over");
    pump(&mut vdom, &mut w, 600).await;
    assert!(!dioxus_ssr::render(&vdom).contains("Onboarding in progress"));
}

/// The answer of a project's inspections route: one complete inspection over two repositories.
/// The Projects home over a project with no repository of its own, a draft that waits, and these
/// counts of inspections, as the operator sees it after a press of **Open**. The first text is the
/// one before the press.
async fn opened_with(
    server: &MockServer,
    counts: serde_json::Value,
    vdom: &mut VirtualDom,
    w: &mut Wired,
) -> (String, String) {
    Mock::given(method("GET"))
        .and(path("/api/projects"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
            { "id": "p-1", "name": "Inspected" }
        ])))
        .with_priority(1)
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/projects/inspections"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(serde_json::json!({ "p-1": counts })),
        )
        .mount(server)
        .await;
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    w.take(&vdom.rebuild_to_vec());
    pump(vdom, w, 600).await;
    let card = visible_text(&dioxus_ssr::render(vdom));
    w.click(vdom, "open-project");
    pump(vdom, w, 600).await;
    (card, visible_text(&dioxus_ssr::render(vdom)))
}

async fn server_with_a_waiting_draft() -> MockServer {
    server_with_draft(ResponseTemplate::new(200).set_body_json(serde_json::json!({
        "scan": scan_with(&serde_json::json!([])),
    })))
    .await
}

/// While an inspection runs the dialog says so, and still names an older complete one. The card
/// counts the repositories of the inspection it names.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_dialog_says_that_an_inspection_runs_and_names_an_older_complete_one() {
    let server = server_with_a_waiting_draft().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut vdom = VirtualDom::new(gate);
    let mut w = Wired::default();
    let counts = serde_json::json!({ "running": 1, "complete": 3 });
    let (card, dialog) = opened_with(&server, counts, &mut vdom, &mut w).await;
    assert!(card.contains("inspection running"), "{card}");
    assert!(card.contains("1 repo(s)"), "{card}");
    assert!(dialog.contains("An inspection is running"), "{dialog}");
    assert!(dialog.contains("An earlier complete one"), "{dialog}");
    assert!(!dialog.contains("you didn't finish"), "{dialog}");
}

/// A project holds no repository and nothing onboarded until its onboarding is completed. Its
/// card still says that it was inspected, with the number of repositories inspected, and the way
/// that throws the draft away asks once more before it does.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_project_with_an_inspection_says_so_and_start_over_asks_once_more() {
    let server = server_with_a_waiting_draft().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut vdom = VirtualDom::new(gate);
    let mut w = Wired::default();
    let counts = serde_json::json!({ "complete": 2 });
    let (card, dialog) = opened_with(&server, counts, &mut vdom, &mut w).await;
    assert!(
        card.contains("2 repo(s)"),
        "the inspected repositories count: {card}"
    );
    assert!(card.contains("inspected"), "{card}");
    assert!(!card.contains("not yet onboarded"), "{card}");
    assert!(
        dialog.contains("This project has an inspection"),
        "{dialog}"
    );
    // What Start over throws away, and what it leaves.
    for part in [
        "the rules you ticked",
        "your own rules that are not saved yet",
        "saved inspections and your saved decisions stay",
    ] {
        assert!(dialog.contains(part), "{part}: {dialog}");
    }

    w.click(&vdom, "start-over");
    pump(&mut vdom, &mut w, 300).await;
    let cleared = async || {
        let asked = server.received_requests().await.unwrap();
        asked
            .iter()
            .any(|r| r.url.path() == "/api/onboard/draft/clear")
    };
    assert!(!cleared().await, "one press clears nothing");
    let text = visible_text(&dioxus_ssr::render(&vdom));
    assert!(text.contains("Confirm: clear and start over"), "{text}");
    w.click(&vdom, "start-over");
    pump(&mut vdom, &mut w, 300).await;
    assert!(cleared().await, "the second press does");
}

fn window() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    use_context_provider(|| Signal::new(0_usize) as crate::loading::LoadingCount);
    rsx! { CockpitShell {} }
}

/// The window learns its data folder from the server it opens on and keeps it: what it asks for
/// after another server came up on the address still names the first one's folder.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_window_keeps_the_data_folder_it_opened_on() {
    let header = camerata_api_types::DATA_FOLDER_HEADER;
    let server_of = async |id: &str| {
        let draft = serde_json::json!({ "scan": scan_with(&serde_json::json!([])) });
        let server = server_with_draft(ResponseTemplate::new(200).set_body_json(draft)).await;
        Mock::given(path("/api/health"))
            .respond_with(ResponseTemplate::new(200).insert_header(header, id))
            .mount(&server)
            .await;
        server
    };
    let (ours, theirs) = (server_of("ours").await, server_of("theirs").await);
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    let mut vdom = VirtualDom::new(window);
    let mut w = Wired::default();
    let first = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", ours.uri());
    w.take(&vdom.rebuild_to_vec());
    pump(&mut vdom, &mut w, 600).await;
    drop(first);
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", theirs.uri());
    w.click(&vdom, "open-project");
    pump(&mut vdom, &mut w, 600).await;
    w.click(&vdom, "start-over");
    pump(&mut vdom, &mut w, 100).await;
    w.click(&vdom, "start-over");
    pump(&mut vdom, &mut w, 600).await;
    let asked = theirs.received_requests().await.unwrap();
    let clear = asked
        .iter()
        .find(|r| r.url.path() == "/api/onboard/draft/clear");
    let named = clear.expect("the request").headers.get(header);
    assert_eq!(named.expect("a folder"), "ours");
}
