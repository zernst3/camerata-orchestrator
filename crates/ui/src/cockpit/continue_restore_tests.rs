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
    use_context_provider(|| OpenedOnSavedInspection(Signal::new(false)));
    use_context_provider(|| Signal::new(CockpitView::Stories));
    use_context_provider(|| Signal::new(None::<String>));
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

/// #1556: a project with a finished saved inspection and no draft. The server answers the draft
/// read with that inspection (`from_inspection`; its own test
/// `a_finished_inspection_with_no_draft_is_the_draft_the_project_opens_on` pins that half), and
/// Open lands straight on its Findings and the Review button: no "Onboarding in progress" prompt,
/// no other step. The screen's save of the draft keeps the mark, so the next Open does the same.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn open_lands_straight_on_a_finished_inspection_with_its_findings_and_review() {
    let findings = serde_json::json!([
        { "repo": "me/api", "path": "src/leak.rs", "line": 9, "rule_id": "R-B",
          "severity": "critical", "snippet": "leak", "detail": "d", "status": "active",
          "kind": "defect" },
    ]);
    let server = server_with_draft(ResponseTemplate::new(200).set_body_json(serde_json::json!({
        "scan": scan_with(&serde_json::json!([])),
        "audit": scan_with(&findings),
        "audit_adopted": true,
        "from_inspection": "insp-1",
    })))
    .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    let mut vdom = VirtualDom::new(gate);
    let mut w = Wired::default();
    open_the_project(&mut vdom, &mut w).await;
    pump(&mut vdom, &mut w, 1_500).await;

    let html = dioxus_ssr::render(&vdom);
    assert!(
        !html.contains("Onboarding in progress"),
        "no prompt for a finished inspection: {html}"
    );
    let text = visible_text(&html);
    assert!(
        text.contains("1 repos 1 findings 1 high severity findings"),
        "the inspection's findings are on screen: {text}"
    );
    assert!(text.contains("Findings"), "{text}");
    assert!(
        html.contains("id=\"review-open\""),
        "the Review button is there: {text}"
    );
    assert!(
        toast_messages().is_empty(),
        "no error toast: {:?}",
        toast_messages()
    );

    // The screen saved the draft, and the save keeps the inspection it was opened from.
    let saves: Vec<serde_json::Value> = server
        .received_requests()
        .await
        .unwrap_or_default()
        .into_iter()
        .filter(|r| r.method.as_str() == "POST" && r.url.path() == "/api/onboard/draft")
        .filter_map(|r| serde_json::from_slice(&r.body).ok())
        .collect();
    assert!(!saves.is_empty(), "the screen saved its draft");
    assert!(
        saves.iter().all(|d| d["from_inspection"] == "insp-1"),
        "every save keeps the mark: {saves:?}"
    );
}

/// The saved inspections the server lists for the open project: one later run that was
/// interrupted, with parts left to run here.
async fn list_an_interrupted_run(server: &MockServer) {
    Mock::given(method("GET"))
        .and(path("/api/inspections"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "project_id": "p-1",
            "inspections": [{
                "id": "run-later", "started": "2026-12-02T10:00:00Z", "repos": ["me/api"],
                "status": "interrupted", "origin": "cockpit", "remaining_parts": 3,
                "estimate_usd": 0.2, "resumable_here": true, "reasons": []
            }]
        })))
        .mount(server)
        .await;
}

/// The interrupted run's plan, its start as job `job-1`, the scan the screen asks for meanwhile
/// (`before`, the findings on screen) and the job's end: `before` and one finding more.
async fn finish_the_interrupted_run(server: &MockServer, before: &serde_json::Value) {
    let mut after = before.as_array().expect("the findings").clone();
    after.push(serde_json::json!({
        "repo": "me/api", "path": "src/later.rs", "line": 4, "rule_id": "R-B",
        "severity": "critical", "snippet": "later", "detail": "d", "status": "active",
        "kind": "defect"
    }));
    for (verb, at, answer) in [
        (
            "GET",
            "/api/inspections/run-later/plan",
            serde_json::json!({ "text": "3 parts remain" }),
        ),
        (
            "POST",
            "/api/inspections/run-later/resume",
            serde_json::json!({ "job_id": "job-1" }),
        ),
        (
            "POST",
            "/api/onboard/scan",
            scan_with(&serde_json::json!([])),
        ),
        (
            "GET",
            "/api/onboard/audit/job/job-1",
            serde_json::json!({ "job": {
                "status": "done", "done": 3, "total": 3, "findings": [],
                "report": scan_with(&serde_json::Value::Array(after)),
            }}),
        ),
    ] {
        Mock::given(method(verb))
            .and(path(at))
            .respond_with(ResponseTemplate::new(200).set_body_json(answer))
            .mount(server)
            .await;
    }
}

/// #1556: opening on the latest finished inspection does not hide a later run that needs
/// attention. The saved-runs panel, with **Run what remains**, shows with the results.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_project_opened_on_its_inspection_still_offers_a_later_interrupted_run() {
    let findings = serde_json::json!([
        { "repo": "me/api", "path": "src/leak.rs", "line": 9, "rule_id": "R-B",
          "severity": "critical", "snippet": "leak", "detail": "d", "status": "active",
          "kind": "defect" },
    ]);
    let server = server_with_draft(ResponseTemplate::new(200).set_body_json(serde_json::json!({
        "scan": scan_with(&findings),
        "audit": scan_with(&findings),
        "audit_adopted": true,
        "from_inspection": "insp-1",
    })))
    .await;
    list_an_interrupted_run(&server).await;
    finish_the_interrupted_run(&server, &findings).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    let mut vdom = VirtualDom::new(gate);
    let mut w = Wired::default();
    open_the_project(&mut vdom, &mut w).await;
    pump(&mut vdom, &mut w, 1_500).await;

    let html = dioxus_ssr::render(&vdom);
    assert!(
        html.contains("id=\"review-open\""),
        "the inspection's results are on screen: {}",
        visible_text(&html)
    );
    assert!(
        html.contains("Run what remains"),
        "the later interrupted run is still offered: {}",
        visible_text(&html)
    );

    // Pressed: the results of the run it finishes take the place of the ones on screen. The scan
    // it shows has the same repositories and the same rules (the opening shows the whole library,
    // as a scan does, #1602), so nothing but the started run says that these are new results.
    w.click(&vdom, saved_inspections::RUN_REMAINS_TEST);
    pump(&mut vdom, &mut w, 500).await;
    w.click(&vdom, saved_inspections::START_PARTS_TEST);
    pump(&mut vdom, &mut w, 4_000).await;
    let text = visible_text(&dioxus_ssr::render(&vdom));
    assert!(
        text.contains("1 repos 2 findings"),
        "the finished run's review is on screen: {text}"
    );
    assert!(
        !text.contains("A run is in flight"),
        "and nothing says a run is still in flight: {text}"
    );
}

/// The other side of the line above: a draft the operator is working through keeps the screen it
/// had before #1556. Its own scan is in view, so the saved-runs panel is not shown over it.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn an_operators_own_draft_does_not_show_the_saved_runs_panel_over_its_scan() {
    let server = server_with_draft(ResponseTemplate::new(200).set_body_json(serde_json::json!({
        "scan": scan_with(&serde_json::json!([])),
    })))
    .await;
    list_an_interrupted_run(&server).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    let mut vdom = VirtualDom::new(gate);
    let mut w = Wired::default();
    open_the_project(&mut vdom, &mut w).await;
    w.click(&vdom, "continue-onboarding");
    pump(&mut vdom, &mut w, 1_500).await;

    let html = dioxus_ssr::render(&vdom);
    assert!(
        !html.contains("Continue where you left off"),
        "the prompt is gone: {html}"
    );
    assert!(
        !html.contains("Run what remains"),
        "an operator's scan in view hides the panel, as before: {}",
        visible_text(&html)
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

/// #1602: a project opened on its saved inspection shows the whole rule table with each repo's
/// own selection ticked, and the line saying the selection was rebuilt from the inspection's
/// record. Every rule is recommended for both repos, so a table that fell back to the
/// recommended rules (the bug: nothing saved for the repo) would tick all three on each repo.
/// What the table ticked is what it writes back into the screen's saved draft.
async fn the_table_ticks_for(viewed: &str) -> (String, serde_json::Value) {
    let rule = |id: &str| {
        serde_json::json!({ "id": id, "title": format!("Rule {id}"), "kind": "prose",
            "repos": ["me/api", "me/web"], "is_auto_recommended": true,
            "verification": "grounded" })
    };
    let scan = serde_json::json!({
        "repos": ["me/api", "me/web"], "files_scanned": 2, "findings": [],
        "proposed_rules": [rule("R-A"), rule("R-B"), rule("R-C")], "gated": false
    });
    let server = server_with_draft(ResponseTemplate::new(200).set_body_json(serde_json::json!({
        "scan": scan.clone(),
        "audit": scan,
        "audit_adopted": true,
        "from_inspection": "insp-1",
        "repo_selection": { "me/api": ["R-A"], "me/web": ["R-B", "R-C"] },
        "viewed_repo": viewed,
        "rule_selection_note": "Rules this inspection ran, rebuilt from its record (verified)",
    })))
    .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    let mut vdom = VirtualDom::new(gate);
    let mut w = Wired::default();
    open_the_project(&mut vdom, &mut w).await;
    pump(&mut vdom, &mut w, 1_500).await;
    let text = visible_text(&dioxus_ssr::render(&vdom));
    let saves: Vec<serde_json::Value> = server
        .received_requests()
        .await
        .unwrap_or_default()
        .into_iter()
        .filter(|r| r.method.as_str() == "POST" && r.url.path() == "/api/onboard/draft")
        .filter_map(|r| serde_json::from_slice(&r.body).ok())
        .collect();
    let last = saves.last().cloned().expect("the screen saved its draft");
    (text, last)
}

fn sorted(v: &serde_json::Value) -> Vec<String> {
    let mut out: Vec<String> = v
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_saved_inspection_opens_with_each_repos_own_rules_ticked() {
    let (text, saved) = the_table_ticks_for("me/api").await;
    assert!(
        text.contains("Rules this inspection ran, rebuilt from its record (verified)"),
        "the line above the table: {text}"
    );
    assert_eq!(sorted(&saved["repo_selection"]["me/api"]), ["R-A"]);
    assert_eq!(sorted(&saved["repo_selection"]["me/web"]), ["R-B", "R-C"]);
    assert_eq!(
        saved["rule_selection_note"],
        "Rules this inspection ran, rebuilt from its record (verified)",
        "every save keeps the line"
    );

    let (_, saved) = the_table_ticks_for("me/web").await;
    assert_eq!(sorted(&saved["repo_selection"]["me/web"]), ["R-B", "R-C"]);
    assert_eq!(sorted(&saved["repo_selection"]["me/api"]), ["R-A"]);
}
