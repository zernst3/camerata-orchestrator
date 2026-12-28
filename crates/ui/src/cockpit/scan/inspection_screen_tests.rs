//! The Inspection screen tells the truth (settings overhaul, work order C): the real inspection
//! screen (`OnboardView` with `ScanResults` inside it) mounted over a stub server, driven with the
//! operator's real controls. Per finder: which rows the "This run" block shows, what the estimate
//! says, what the Inspect button sends, and that every long explanation sits behind a "?" button.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use dioxus::dioxus_core::{AttributeValue, ElementId, Mutation, Mutations};
use dioxus::html::{Code, Key, Location, Modifiers, SerializedKeyboardData};
use serde_json::{json, Value};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

use super::*;

// ── The mounted screen and what it has told us about its elements ─────────────────────────────

pub(super) struct Screen {
    pub(super) vdom: VirtualDom,
    by_html_id: HashMap<String, ElementId>,
    tours: Vec<(String, ElementId)>,
    listeners: Vec<(String, ElementId)>,
    /// Elements by their hover text, newest last.
    titles: Vec<(String, ElementId)>,
    /// Elements by their `data-control`, `data-kind` or `data-test` mark, newest last.
    controls: Vec<(String, ElementId)>,
    /// Elements by the value they show (a select, an option, a field), newest last.
    values: Vec<(String, ElementId)>,
    /// The checkbox of each table row, by the row's index as the table numbers it.
    row_boxes: HashMap<String, ElementId>,
    /// The table row being drawn, until its checkbox is.
    row: Option<String>,
}

impl Screen {
    pub(super) fn mount(app: fn() -> Element) -> Self {
        dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
        let mut vdom = VirtualDom::new(app);
        let mut screen = Self {
            vdom: VirtualDom::new(|| rsx! {}),
            by_html_id: HashMap::new(),
            tours: Vec::new(),
            listeners: Vec::new(),
            titles: Vec::new(),
            controls: Vec::new(),
            values: Vec::new(),
            row_boxes: HashMap::new(),
            row: None,
        };
        screen.take(&vdom.rebuild_to_vec());
        screen.vdom = vdom;
        screen
    }

    fn take(&mut self, m: &Mutations) {
        for edit in &m.edits {
            match edit {
                Mutation::SetAttribute {
                    name: "id",
                    value: AttributeValue::Text(text),
                    id,
                    ..
                } => {
                    self.by_html_id.insert(text.clone(), *id);
                }
                Mutation::SetAttribute {
                    name: "data-tour",
                    value: AttributeValue::Text(text),
                    id,
                    ..
                } => self.tours.push((text.clone(), *id)),
                Mutation::SetAttribute {
                    name: "title",
                    value: AttributeValue::Text(text),
                    id,
                    ..
                } => self.titles.push((text.clone(), *id)),
                Mutation::SetAttribute {
                    name: "data-control" | "data-kind" | "data-test",
                    value: AttributeValue::Text(text),
                    id,
                    ..
                } => self.controls.push((text.clone(), *id)),
                Mutation::SetAttribute {
                    name: "value",
                    value: AttributeValue::Text(text),
                    id,
                    ..
                } => self.values.push((text.clone(), *id)),
                Mutation::SetAttribute {
                    name: "data-chorale-index",
                    value: AttributeValue::Text(text),
                    ..
                } => self.row = Some(text.clone()),
                Mutation::NewEventListener { name, id } => {
                    if name == "change" {
                        if let Some(row) = self.row.take() {
                            self.row_boxes.insert(row, *id);
                        }
                    }
                    self.listeners.push((name.clone(), *id));
                }
                _ => {}
            }
        }
    }

    pub(super) async fn pump(&mut self, ms: u64) {
        let mut turns = crate::click_harness::PageTurns::over(Duration::from_millis(ms));
        while turns.next(&mut self.vdom).await {
            let edits = self.vdom.render_immediate_to_vec();
            self.take(&edits);
        }
    }

    pub(super) fn html(&self) -> String {
        dioxus_ssr::render(&self.vdom)
    }

    fn id_of(&self, html_id: &str) -> ElementId {
        *self
            .by_html_id
            .get(html_id)
            .unwrap_or_else(|| panic!("no element {html_id}: {:?}", self.by_html_id.keys()))
    }

    pub(super) fn pick(&self, html_id: &str, value: &str) {
        let id = self.id_of(html_id);
        assert!(
            self.listeners
                .iter()
                .any(|(n, i)| n == "change" && *i == id),
            "{html_id} has no change listener"
        );
        let data: Rc<dyn std::any::Any> = Rc::new(dioxus::html::PlatformEventData::new(Box::new(
            dioxus::html::SerializedFormData::new(value.to_string(), Vec::new()),
        )));
        self.vdom
            .runtime()
            .handle_event("change", dioxus::dioxus_core::Event::new(data, true), id);
    }

    /// The operator types `text` into the text field with html id `html_id`.
    pub(super) fn type_into(&self, html_id: &str, text: &str) {
        let id = self.id_of(html_id);
        assert!(
            self.listeners.iter().any(|(n, i)| n == "input" && *i == id),
            "{html_id} has no input listener"
        );
        let data: Rc<dyn std::any::Any> = Rc::new(dioxus::html::PlatformEventData::new(Box::new(
            dioxus::html::SerializedFormData::new(text.to_string(), Vec::new()),
        )));
        self.vdom
            .runtime()
            .handle_event("input", dioxus::dioxus_core::Event::new(data, true), id);
    }

    fn click_id(&self, id: ElementId) {
        let data: Rc<dyn std::any::Any> = Rc::new(dioxus::html::PlatformEventData::new(Box::new(
            dioxus::html::SerializedMouseData::default(),
        )));
        self.vdom
            .runtime()
            .handle_event("click", dioxus::dioxus_core::Event::new(data, true), id);
    }

    pub(super) fn click(&self, html_id: &str) {
        self.click_id(self.id_of(html_id));
    }

    pub(super) fn click_tour(&self, tour: &str) {
        let id = self
            .tours
            .iter()
            .rev()
            .find(|(t, _)| t == tour)
            .map(|(_, id)| *id)
            .unwrap_or_else(|| panic!("no element marked {tour}: {:?}", self.tours));
        self.click_id(id);
    }

    /// Pick `value` in the select that shows `shown` now.
    pub(super) fn pick_from(&self, shown: &str, value: &str) {
        let id = self
            .values
            .iter()
            .rev()
            .filter(|(v, _)| v == shown)
            .map(|(_, id)| *id)
            .find(|id| self.listeners.iter().any(|(n, i)| n == "change" && i == id))
            .unwrap_or_else(|| panic!("no select shows {shown}: {:?}", self.values));
        let data: Rc<dyn std::any::Any> = Rc::new(dioxus::html::PlatformEventData::new(Box::new(
            dioxus::html::SerializedFormData::new(value.to_string(), Vec::new()),
        )));
        self.vdom
            .runtime()
            .handle_event("change", dioxus::dioxus_core::Event::new(data, true), id);
    }

    /// Click the newest element with the hover text `title`.
    pub(super) fn click_title(&self, title: &str) {
        self.click_id(newest(&self.titles, title));
    }

    /// Click the newest element marked `data-control="control"` (or `data-kind`, or `data-test`).
    pub(super) fn click_control(&self, control: &str) {
        self.click_id(newest(&self.controls, control));
    }

    /// Click the checkbox of the table row whose text has `text`.
    pub(super) fn click_row_box(&self, text: &str) {
        let html = self.html();
        let row = html
            .split("<tr")
            .skip(1)
            .find(|row| row.contains("data-chorale-index=") && row.contains(text))
            .unwrap_or_else(|| panic!("no row with {text}: {html}"));
        let index = row
            .split("data-chorale-index=\"")
            .nth(1)
            .and_then(|rest| rest.split('"').next())
            .expect("the row's index");
        let id = self.row_boxes[index];
        let data: Rc<dyn std::any::Any> = Rc::new(dioxus::html::PlatformEventData::new(Box::new(
            dioxus::html::SerializedFormData::new("on".to_string(), Vec::new()),
        )));
        self.vdom
            .runtime()
            .handle_event("change", dioxus::dioxus_core::Event::new(data, true), id);
    }

    fn escape(&self, html_id: &str) {
        self.press(html_id, Key::Escape);
    }

    /// Press `pressed` in the element with html id `html_id`.
    pub(super) fn press(&self, html_id: &str, pressed: Key) {
        let data: Rc<dyn std::any::Any> = Rc::new(dioxus::html::PlatformEventData::new(Box::new(
            SerializedKeyboardData::new(
                pressed,
                Code::Unidentified,
                Location::Standard,
                false,
                Modifiers::empty(),
                false,
            ),
        )));
        self.vdom.runtime().handle_event(
            "keydown",
            dioxus::dioxus_core::Event::new(data, true),
            self.id_of(html_id),
        );
    }
}

/// The element last drawn under `name`.
fn newest(drawn: &[(String, ElementId)], name: &str) -> ElementId {
    drawn
        .iter()
        .rev()
        .find(|(n, _)| n == name)
        .map(|(_, id)| *id)
        .unwrap_or_else(|| panic!("no element {name}: {drawn:?}"))
}

// ── The stub server ─────────────────────────────────────────────────────────────────────────

#[derive(Clone)]
pub(super) struct SharedProject {
    pub(super) project: Arc<Mutex<Value>>,
    /// The stub server's `fix_on_haiku` setting: `Some(true)` (the default), `Some(false)`, or
    /// `None` to omit the `fix_model` field from the registry answer.
    pub(super) server_fix_on_haiku: Arc<Mutex<Option<bool>>>,
}

impl SharedProject {
    fn new(project: Value) -> Self {
        Self {
            project: Arc::new(Mutex::new(project)),
            server_fix_on_haiku: Arc::new(Mutex::new(Some(true))),
        }
    }

    pub(super) fn set_server_fix_on_haiku(&self, on: Option<bool>) {
        *self.server_fix_on_haiku.lock().unwrap() = on;
    }

    /// The fix model this stub server reports on the registry answer, or `None` when the field
    /// is omitted. It resolves from the shared project and the stub's own switch, as the server
    /// does, never from the app's environment.
    fn reported_fix_model(&self) -> Option<String> {
        let on = (*self.server_fix_on_haiku.lock().unwrap())?;
        let project = self.project.lock().unwrap();
        let step_models: Option<camerata_api_types::project::StepModels> = project
            .get("step_models")
            .cloned()
            .and_then(|v| serde_json::from_value(v).ok());
        Some(camerata_api_types::project::resolved_fix_model_for_project(
            step_models.as_ref(),
            on,
        ))
    }
}

fn project_json(finder: &str) -> Value {
    json!({
        "id": "p-1", "name": "Hearth", "repos": ["me/api"],
        "review": serde_json::to_value(
            camerata_api_types::project::ReviewSettings::for_new_project()
        ).map(|mut v| { v["finder"] = json!(finder); v }).unwrap(),
        "step_models": serde_json::to_value(camerata_api_types::project::StepModels::default()).unwrap(),
        "backend": "api", "client_engagement": true, "client_name": "",
    })
}

struct ActiveReply(SharedProject);

impl Respond for ActiveReply {
    fn respond(&self, _request: &Request) -> ResponseTemplate {
        ResponseTemplate::new(200).set_body_json(self.0.project.lock().unwrap().clone())
    }
}

struct StepModelsReply(SharedProject);

impl Respond for StepModelsReply {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let body: Value = serde_json::from_slice(&request.body).unwrap();
        let mut project = self.0.project.lock().unwrap();
        let (section, key) = match body["step"].as_str().unwrap() {
            "finder" => ("review", "finder"),
            "finder_model" => ("review", "finder_model"),
            "audit" => ("step_models", "audit"),
            "calibration" => ("step_models", "calibration"),
            "fix" => ("step_models", "fix"),
            "group_review" => ("review", "group_review_model"),
            "rule_fit" => ("review", "rule_fit_model"),
            "duplicate_check" => ("review", "dup_check_model"),
            "clone_judge" => ("review", "clone_judge_model"),
            other => panic!("unknown step {other}"),
        };
        project[section][key] = body["model"].clone();
        ResponseTemplate::new(200).set_body_json(json!({ "ok": true, "project": *project }))
    }
}

/// What the preflight route answers for the one repo.
#[derive(Clone, Copy)]
pub(super) enum Sizes {
    /// The repo, with the Agent finder's figures.
    Back,
    /// The server fails.
    Failed,
    /// The answer takes longer than the test waits.
    Slow,
}

/// The registry answer: the same three Claude models, plus the fix model the stub server
/// resolved from the shared project and its own `fix_on_haiku` setting (omitted when the stub
/// says the field is missing).
struct RegistryReply(SharedProject);

impl Respond for RegistryReply {
    fn respond(&self, _request: &Request) -> ResponseTemplate {
        let mut body = json!({
            "models": [
                { "id": "claude-opus-5-5", "display": "Claude Opus 5.5", "provider": "claude",
                  "price_in": 5.0, "price_out": 25.0 },
                { "id": "claude-sonnet-5-5", "display": "Claude Sonnet 5.5", "provider": "claude",
                  "price_in": 3.0, "price_out": 15.0 },
                { "id": "claude-haiku-5-5", "display": "Claude Haiku 5.5", "provider": "claude",
                  "price_in": 1.0, "price_out": 5.0 }
            ],
            "openrouter_fetched": false,
        });
        if let Some(fix_model) = self.0.reported_fix_model() {
            body["fix_model"] = json!(fix_model);
        }
        ResponseTemplate::new(200).set_body_json(body)
    }
}

pub(super) async fn stub_server(finder: &str, sizes: Sizes) -> (MockServer, SharedProject) {
    let server = MockServer::start().await;
    let shared = SharedProject::new(project_json(finder));
    crate::click_harness::no_draft_saved(&server).await;
    Mock::given(method("GET"))
        .and(path("/api/projects/active"))
        .respond_with(ActiveReply(shared.clone()))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/projects/p-1/step-models"))
        .respond_with(StepModelsReply(shared.clone()))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/models/registry"))
        .respond_with(RegistryReply(shared.clone()))
        .mount(&server)
        .await;
    for p in ["/api/onboard/draft"] {
        Mock::given(method("POST"))
            .and(path(p))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "ok": true })))
            .mount(&server)
            .await;
    }
    let preflight = match sizes {
        Sizes::Back => ResponseTemplate::new(200).set_body_json(json!([{
            "repo": "me/api", "files": 10, "code_chars": 4000,
            "agent_finder": {
                "pieces": 3, "lines": 900, "joints_calls": 1,
                "expected_usd": 4.2, "low_usd": 2.52, "high_usd": 7.56,
                "less_certain": true
            }
        }])),
        Sizes::Failed => ResponseTemplate::new(500),
        Sizes::Slow => ResponseTemplate::new(200)
            .set_delay(Duration::from_secs(30))
            .set_body_json(json!([])),
    };
    Mock::given(method("POST"))
        .and(path("/api/onboard/preflight"))
        .respond_with(preflight)
        .mount(&server)
        .await;
    super::preflight_start_tests::mount_open_plan(&server).await;
    (server, shared)
}

pub(super) async fn mount_job(server: &MockServer, status: &str) {
    mount_job_of(server, "p-1", status).await;
}

/// The job of `project`; blank when it was started with no project open.
pub(super) async fn mount_job_of(server: &MockServer, project: &str, status: &str) {
    Mock::given(method("POST"))
        .and(path("/api/onboard/audit/start"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "job_id": "job-9" })))
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/onboard/audit/job/job-9"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "job": {
                "project_id": project, "status": status, "done": 0, "total": 1, "findings": [],
                "report": null, "message": null
            },
            "idle_ms": null, "cancel_requested": false
        })))
        .mount(server)
        .await;
}

pub(super) fn the_report() -> ScanReportView {
    serde_json::from_value(json!({
        "repos": ["me/api"], "files_scanned": 10, "code_chars": 4000, "findings": [],
        "gated": false,
        "proposed_rules": [{
            "id": "R-1", "title": "No raw SQL", "kind": "semantic", "scope": "repo-local",
            "repos": ["me/api"], "is_auto_recommended": true, "recommended": true,
            "verification": "grounded"
        }]
    }))
    .expect("a scan with one pre-selected rule")
}

pub(super) fn providers(scan: Option<ScanReportView>) {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    use_context_provider(move || Signal::new(scan));
    use_context_provider(|| Signal::new(CockpitView::Stories));
    use_context_provider(AuditJobs::default);
    use_context_provider(KeptRunChoices::default);
    use_context_provider(|| Signal::new(0_usize) as crate::loading::LoadingCount);
}

/// The inspection screen once rules are proposed.
pub(super) fn rules_proposed() -> Element {
    providers(Some(the_report()));
    rsx! { OnboardView { connection: None } }
}

/// The inspection screen before any scan.
fn start_screen() -> Element {
    providers(None);
    rsx! { OnboardView { connection: None } }
}

// ── Reading the page ────────────────────────────────────────────────────────────────────────

/// The visible text of some markup: tags removed, entities for the few characters the renderer
/// escapes put back.
pub(super) fn visible_text(html: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for c in html.chars() {
        match c {
            '<' => {
                in_tag = true;
                out.push(' ');
            }
            '>' => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out.replace("&#39;", "'")
        .replace("&quot;", "\"")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
}

/// The part of the page from the element with html id `id` to the end of its section: up to the
/// next element that starts one of the screen's later blocks.
fn block(html: &str, id: &str) -> String {
    let start = html
        .find(&format!("id=\"{id}\""))
        .unwrap_or_else(|| panic!("no block {id} in {html}"));
    let rest = &html[start..];
    let end = [
        "id=\"settings-review\"",
        "class=\"nav-overlay-foot\"",
        "id=\"inspection-estimate\"",
        "class=\"job-progress\"",
        "class=\"audit-thinking\"",
    ]
    .iter()
    .filter_map(|m| rest[1..].find(m).map(|at| at + 1))
    .min()
    .unwrap_or(rest.len());
    rest[..end].to_string()
}

/// Press the gear at the head of the page. The settings are read from the server first.
pub(super) async fn open_settings(screen: &mut Screen) {
    screen.click_control(crate::cockpit::settings_overlay::SETTINGS_GEAR);
    screen.pump(600).await;
}

/// **Back** in the settings.
pub(super) async fn close_settings(screen: &mut Screen) {
    screen.click_control(crate::cockpit::overlay::OVERLAY_BACK);
    screen.pump(100).await;
}

/// The opening tag of the element with html id `id`.
pub(super) fn tag_of(html: &str, id: &str) -> String {
    let at = html
        .find(&format!("id=\"{id}\""))
        .unwrap_or_else(|| panic!("no element {id}: {html}"));
    let start = html[..at].rfind('<').unwrap();
    let end = html[at..].find('>').unwrap() + at;
    html[start..=end].to_string()
}

/// The button carrying the `data-tour` marker `tour`, tag and text.
fn button_of(html: &str, tour: &str) -> String {
    let at = html
        .find(&format!("data-tour=\"{tour}\""))
        .unwrap_or_else(|| panic!("no element marked {tour}: {html}"));
    let rest = &html[at..];
    rest[..rest.find("</button>").unwrap()].to_string()
}

pub(super) async fn requests_to(server: &MockServer, route: &str) -> Vec<Value> {
    server
        .received_requests()
        .await
        .unwrap_or_default()
        .iter()
        .filter(|r| r.method.as_str() == "POST" && r.url.path() == route)
        .map(|r| serde_json::from_slice(&r.body).unwrap_or(Value::Null))
        .collect()
}

const RUN: &str = "inspection-run";

// ── The Agent finder ────────────────────────────────────────────────────────────────────────

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn an_agent_project_shows_no_model_rows_a_locked_full_inspection_no_run_mode_and_its_own_estimate(
) {
    let (server, _) = stub_server("agent", Sizes::Back).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = Screen::mount(rules_proposed);
    screen.pump(900).await;
    open_settings(&mut screen).await;
    let html = screen.html();
    let run = block(&html, RUN);
    let text = visible_text(&run);

    // The per-run model picks are gone: no select in the block but Checks to run, and none of
    // the words that named them.
    assert_eq!(
        run.matches("<select").count(),
        1,
        "only Checks to run: {run}"
    );
    assert!(run.contains("id=\"inspection-checks\""), "{run}");
    for gone in [
        "Audit model",
        "Calibration model",
        "Default = the scan model",
    ] {
        assert!(!text.contains(gone), "{gone}: {text}");
    }
    // What to scan is Checks to run now.
    assert!(text.contains("Checks to run"), "{text}");
    assert!(!text.contains("What to scan"), "{text}");
    assert!(!text.contains("AI architectural review"), "{text}");
    // No Run mode, no Scan mode, for the Agent finder.
    assert!(
        !text.contains("Run mode") && !text.contains("Scan mode"),
        "{text}"
    );
    assert!(!run.contains("id=\"inspection-run-mode\""), "{run}");
    // Full inspection: ticked and locked, with the one line that says why.
    assert!(
        text.contains("Full inspection") && !text.contains("Full scan"),
        "{text}"
    );
    let full = tag_of(&run, "inspection-full");
    assert!(
        full.contains("checked") && full.contains("disabled"),
        "{full}"
    );
    assert!(
        text.contains("The Agent finder always inspects every file."),
        "{text}"
    );
    assert!(!text.contains("INCREMENTAL"), "{text}");
    // The estimate is the Agent finder's: the finder stage with its pieces and joints calls, the
    // stages after it (#891, #1357), with nothing left out as extra. Never the Engine's figure,
    // tokens, passes or rule count.
    let estimate = visible_text(&block(&html, "inspection-estimate"));
    assert!(
        estimate.contains("Estimated cost") && estimate.contains("Finder stage about $4.20,"),
        "{estimate}"
    );
    assert!(estimate.contains("about $4.20"), "{estimate}");
    // The figure is priced for the Finder model, and the screen names it. The server marked the
    // figure less certain for that model (GitHub #715), and the screen says so. No range is shown.
    assert!(
        estimate.contains("Priced for Claude Opus 5.5 at its API prices."),
        "{estimate}"
    );
    assert!(
        estimate.contains("Less certain for this model: few recorded inspections used it, so the figure is fitted on the recorded inspections of every model."),
        "{estimate}"
    );
    assert!(!estimate.contains("most likely"), "{estimate}");
    assert!(estimate.contains("3 pieces, 1 joints call"), "{estimate}");
    assert!(!estimate.contains("are extra"), "{estimate}");
    // GitHub #336: the label shows its basis.
    assert!(
        estimate.contains("At API prices. The finder stage is not batched"),
        "{estimate}"
    );
    for engine in ["pass(es)", "rule(s)", "tokens"] {
        assert!(!estimate.contains(engine), "{engine}: {estimate}");
    }
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn an_agent_estimate_that_cannot_be_made_says_so_and_never_shows_the_engine_figure() {
    for sizes in [Sizes::Failed, Sizes::Slow] {
        let (server, _) = stub_server("agent", sizes).await;
        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let mut screen = Screen::mount(rules_proposed);
        screen.pump(900).await;
        let html = screen.html();
        let estimate = visible_text(&block(&html, "inspection-estimate"));
        assert!(
            estimate.contains("Estimate not available for the Agent finder"),
            "{estimate}"
        );
        assert!(!estimate.contains('$'), "no dollar figure: {estimate}");
        assert!(
            !estimate.contains("pass(es)") && !estimate.contains("rule(s)"),
            "no Engine figure under the Agent finder: {estimate}"
        );
    }
}

// ── The Engine finder ───────────────────────────────────────────────────────────────────────

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn an_engine_project_shows_run_mode_a_free_full_inspection_and_its_own_estimate() {
    let (server, _) = stub_server("engine", Sizes::Back).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = Screen::mount(rules_proposed);
    screen.pump(900).await;
    open_settings(&mut screen).await;
    let html = screen.html();
    let run = block(&html, RUN);
    let text = visible_text(&run);
    assert_eq!(
        run.matches("<select").count(),
        2,
        "Checks to run and Run mode: {run}"
    );
    assert!(
        text.contains("Run mode") && !text.contains("Scan mode"),
        "{text}"
    );
    assert!(run.contains("id=\"inspection-run-mode\""), "{run}");
    for gone in ["Audit model", "Default = the scan model"] {
        assert!(!text.contains(gone), "{gone}: {text}");
    }
    // The mode's options say what is true: every inspection is a saved job.
    assert!(text.contains("Large inspection"), "{text}");
    assert!(!text.contains("Large scan"), "{text}");
    let full = tag_of(&run, "inspection-full");
    assert!(
        !full.contains("disabled") && !full.contains("checked"),
        "{full}"
    );
    assert!(
        !text.contains("The Agent finder always inspects every file."),
        "{text}"
    );
    let estimate = visible_text(&block(&html, "inspection-estimate"));
    assert!(estimate.contains("Estimated cost"), "{estimate}");
    assert!(
        estimate.contains("pass(es)") && estimate.contains("rule(s)"),
        "{estimate}"
    );
    assert!(!estimate.contains("finder stage"), "{estimate}");
    // GitHub #336: the label shows its basis, API prices with the batch discount for the default
    // mode on the API backend.
    assert!(
        estimate.contains("At API prices with prompt caching. The batch discount is applied"),
        "{estimate}"
    );
}

/// GitHub #336: on the CLI backend the Engine figure is still at API prices, and the label says
/// the run is real time (that backend cannot batch), never that the batch discount is applied.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_cli_backend_engine_estimate_is_at_api_prices_and_says_the_run_is_real_time() {
    let (server, shared) = stub_server("engine", Sizes::Back).await;
    {
        let mut project = shared.project.lock().unwrap();
        project["backend"] = json!("cli");
        project["client_engagement"] = json!(false);
    }
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = Screen::mount(rules_proposed);
    screen.pump(900).await;
    let estimate = visible_text(&block(&screen.html(), "inspection-estimate"));
    assert!(estimate.contains("Estimated cost"), "{estimate}");
    assert!(
        estimate.contains("At API prices with prompt caching. The run is real time"),
        "{estimate}"
    );
    assert!(
        !estimate.contains("batch discount is applied"),
        "{estimate}"
    );
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn deterministic_checks_only_costs_nothing_for_both_finders() {
    for finder in ["agent", "engine"] {
        let (server, _) = stub_server(finder, Sizes::Back).await;
        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let mut screen = Screen::mount(rules_proposed);
        screen.pump(900).await;
        open_settings(&mut screen).await;
        screen.pick("inspection-checks", "deterministic");
        screen.pump(200).await;
        close_settings(&mut screen).await;
        let html = screen.html();
        let estimate = visible_text(&block(&html, "inspection-estimate"));
        assert!(
            estimate.contains("$0, no model calls"),
            "{finder}: {estimate}"
        );
        assert!(!estimate.contains("pass(es)"), "{finder}: {estimate}");
        assert!(!estimate.contains("finder stage"), "{finder}: {estimate}");
    }
}

// ── The Inspect button ──────────────────────────────────────────────────────────────────────

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_inspect_button_starts_a_saved_job_with_no_model_and_its_label_changes_while_it_runs() {
    let (server, _) = stub_server("agent", Sizes::Back).await;
    mount_job(&server, "running").await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = Screen::mount(rules_proposed);
    screen.pump(900).await;
    let before = visible_text(&button_of(&screen.html(), "run-inspection"));
    assert!(
        before.contains("Inspect code against selected rules"),
        "{before}"
    );
    assert!(!before.contains("Audit"), "{before}");

    screen.click_tour("run-inspection");
    screen.pump(1500).await;
    // Start in the pre-flight panel sends the inspection (#564).
    screen.click(super::PREFLIGHT_START_ID);
    screen.pump(1500).await;

    let started = requests_to(&server, "/api/onboard/audit/start").await;
    assert_eq!(started.len(), 1, "one saved job was started");
    assert!(
        requests_to(&server, "/api/onboard/audit").await.is_empty(),
        "the removed synchronous route (#829) was not asked"
    );
    let body = &started[0];
    assert!(body.get("model").is_none(), "no model is sent: {body}");
    assert!(
        body.get("calibration_model").is_none(),
        "no calibration model is sent: {body}"
    );
    assert_eq!(
        body["incremental"],
        json!(false),
        "the Agent finder inspects every file: {body}"
    );
    assert_eq!(body["run_ai_review"], json!(true));
    assert_eq!(body["run_deterministic"], json!(true));
    // While it runs the button reads Inspecting and the old label is gone.
    let running = visible_text(&button_of(&screen.html(), "run-inspection"));
    assert!(running.contains("Inspecting"), "{running}");
    assert!(!running.contains("Auditing"), "{running}");
    assert!(
        !running.contains("Inspect code against selected rules"),
        "{running}"
    );
}

/// Before the parts of the AI review are known, the progress line and Agent activity speak of the
/// local checks only in a run that has some.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_local_checks_are_named_only_in_a_run_that_has_them() {
    for (checks, tools) in [("ai", 0), ("all", 2)] {
        let (server, _) = stub_server("engine", Sizes::Back).await;
        Mock::given(method("GET"))
            .and(path("/api/onboard/audit/job/job-9"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "job": {
                    "project_id": "p-1", "status": "running", "done": 0, "total": 0,
                    "findings": [], "report": null, "message": null,
                    "deterministic": { "tools": [], "done": 0, "total": tools }
                },
                "idle_ms": null, "cancel_requested": false
            })))
            .with_priority(1)
            .mount(&server)
            .await;
        mount_job(&server, "running").await;
        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let mut screen = Screen::mount(rules_proposed);
        screen.pump(900).await;
        if checks == "ai" {
            open_settings(&mut screen).await;
            screen.pick("inspection-checks", checks);
            screen.pump(200).await;
            close_settings(&mut screen).await;
        }
        screen.click_tour("run-inspection");
        screen.pump(1500).await;
        screen.click(super::PREFLIGHT_START_ID);
        screen.pump(2500).await;
        let text = visible_text(&screen.html());
        assert_eq!(
            text.contains("The local checks are running"),
            tools > 0,
            "{checks}: {text}"
        );
        assert_eq!(
            text.contains("The inspection has started"),
            tools == 0,
            "{checks}: {text}"
        );
    }
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn an_engine_run_sends_the_pickers_it_still_has_and_never_a_model() {
    let (server, _) = stub_server("engine", Sizes::Back).await;
    mount_job(&server, "running").await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = Screen::mount(rules_proposed);
    screen.pump(900).await;
    open_settings(&mut screen).await;
    screen.pick("inspection-run-mode", "parallel");
    screen.pick("inspection-checks", "ai");
    screen.pump(200).await;
    close_settings(&mut screen).await;
    screen.click_tour("run-inspection");
    screen.pump(1500).await;
    // Start in the pre-flight panel sends the inspection (#564).
    screen.click(super::PREFLIGHT_START_ID);
    screen.pump(1500).await;
    let started = requests_to(&server, "/api/onboard/audit/start").await;
    assert_eq!(started.len(), 1);
    let body = &started[0];
    assert!(
        body.get("model").is_none() && body.get("calibration_model").is_none(),
        "{body}"
    );
    assert_eq!(body["mode"], json!("parallel"));
    assert_eq!(
        body["incremental"],
        json!(true),
        "an Engine run is incremental unless ticked"
    );
    assert_eq!(body["run_ai_review"], json!(true));
    assert_eq!(body["run_deterministic"], json!(false));
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn full_inspection_and_the_spend_limit_reach_the_request_for_the_engine_finder() {
    let (server, _) = stub_server("engine", Sizes::Back).await;
    mount_job(&server, "running").await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = Screen::mount(rules_proposed);
    screen.pump(900).await;
    open_settings(&mut screen).await;
    screen.pick("inspection-full", "true");
    screen.type_into("inspection-spend-limit", "5");
    screen.pump(200).await;
    close_settings(&mut screen).await;
    screen.click_tour("run-inspection");
    screen.pump(1500).await;
    // Start in the pre-flight panel sends the inspection (#564).
    screen.click(super::PREFLIGHT_START_ID);
    screen.pump(1500).await;
    let started = requests_to(&server, "/api/onboard/audit/start").await;
    assert_eq!(started.len(), 1);
    assert_eq!(
        started[0]["incremental"],
        json!(false),
        "Full inspection is ticked"
    );
    assert_eq!(started[0]["max_cost_usd"], json!(5.0), "{}", started[0]);
}

/// The inspection screen beside a button that opens another screen in its place, and back.
fn rules_proposed_and_another_screen() -> Element {
    providers(Some(the_report()));
    let mut elsewhere = use_signal(|| false);
    // The test screen lists only what a page sets while it is drawn, not its fixed parts.
    let name = "other-screen";
    rsx! {
        button { "data-test": "{name}", onclick: move |_| elsewhere.toggle(), "Docs" }
        if !elsewhere() {
            OnboardView { connection: None }
        }
    }
}

/// Found by the first full click-through: the limit read "no limit" after a look at another screen,
/// without a word.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_spend_limit_and_the_other_run_choices_survive_a_look_at_another_screen() {
    let (server, _) = stub_server("engine", Sizes::Back).await;
    mount_job(&server, "running").await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = Screen::mount(rules_proposed_and_another_screen);
    screen.pump(900).await;
    open_settings(&mut screen).await;
    screen.pick("inspection-full", "true");
    screen.type_into("inspection-spend-limit", "35");
    screen.pump(200).await;
    close_settings(&mut screen).await;
    screen.click_control("other-screen");
    screen.pump(300).await;
    assert!(!screen.html().contains("this-run-line"));
    screen.click_control("other-screen");
    screen.pump(900).await;
    let line = visible_text(&screen.html());
    assert!(
        line.contains("every file") && line.contains("spend limit $35"),
        "{line}"
    );
    open_settings(&mut screen).await;
    let html = screen.html();
    let at = html
        .find("id=\"inspection-spend-limit\"")
        .expect("the field");
    let field = &html[html[..at].rfind('<').unwrap_or(0)..at + html[at..].find('>').unwrap()];
    assert!(field.contains("value=\"35\""), "{field}");
    // The run goes out with it.
    close_settings(&mut screen).await;
    screen.click_tour("run-inspection");
    screen.pump(1500).await;
    screen.click(super::PREFLIGHT_START_ID);
    screen.pump(1500).await;
    let started = requests_to(&server, "/api/onboard/audit/start").await;
    assert_eq!(started.len(), 1);
    assert_eq!(started[0]["max_cost_usd"], json!(35.0), "{}", started[0]);
    assert_eq!(started[0]["incremental"], json!(false), "{}", started[0]);
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn an_agent_run_after_an_engine_pick_still_sends_every_file_and_the_default_mode() {
    // The operator ticks nothing and picks nothing: the Agent finder's request is the same
    // whatever an earlier Engine pick left in the boxes. Switching finder keeps the boxes, so
    // pick the Engine's values, switch to Agent and run.
    let (server, _) = stub_server("engine", Sizes::Back).await;
    mount_job(&server, "running").await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = Screen::mount(rules_proposed);
    screen.pump(900).await;
    open_settings(&mut screen).await;
    screen.pick("inspection-run-mode", "batch");
    screen.pick("inspection-full", "false");
    screen.pump(200).await;
    screen.pick("is-model-finder", "agent");
    screen.pump(900).await;
    close_settings(&mut screen).await;
    screen.click_tour("run-inspection");
    screen.pump(1500).await;
    // Start in the pre-flight panel sends the inspection (#564).
    screen.click(super::PREFLIGHT_START_ID);
    screen.pump(1500).await;
    let started = requests_to(&server, "/api/onboard/audit/start").await;
    assert_eq!(started.len(), 1);
    assert_eq!(started[0]["mode"], json!("auto"), "{}", started[0]);
    assert_eq!(started[0]["incremental"], json!(false), "{}", started[0]);
}

// ── Review > Settings, through the real screen ──────────────────────────────────────────────

/// Every html `id` on the page that is not unique.
fn repeated_ids(html: &str) -> Vec<String> {
    let mut seen: HashMap<String, usize> = HashMap::new();
    for part in html.split(" id=\"").skip(1) {
        if let Some(end) = part.find('"') {
            *seen.entry(part[..end].to_string()).or_default() += 1;
        }
    }
    let mut out: Vec<String> = seen
        .into_iter()
        .filter(|(_, n)| *n > 1)
        .map(|(id, _)| id)
        .collect();
    out.sort();
    out
}

/// A server whose scan has a finished inspection (so the Review tab is there) and a review shell.
pub(super) async fn stub_with_a_review(finder: &str) -> (MockServer, SharedProject) {
    let (server, shared) = stub_server(finder, Sizes::Back).await;
    let shell = camerata_ui_core::test_support::review_fixtures::fixture("shell/held-count")
        .expect("the shell fixture")
        .shell
        .ready()
        .cloned()
        .expect("a ready shell");
    Mock::given(method("GET"))
        .and(path("/api/projects/p-1/review"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(serde_json::to_value(&shell).unwrap()),
        )
        .mount(&server)
        .await;
    let scan = json!({
        "repos": ["me/api"], "files_scanned": 10, "code_chars": 4000, "findings": [],
        "proposed_rules": [], "gated": false
    });
    let mut audit = scan.clone();
    audit["findings"] = json!([
        { "repo": "me/api", "path": "src/z.rs", "line": 40, "rule_id": "R-A", "severity": "high",
          "snippet": "z", "detail": "d", "status": "active", "kind": "defect" }
    ]);
    Mock::given(method("GET"))
        .and(path("/api/onboard/draft"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "scan": scan, "audit": audit
        })))
        // Ahead of the shared stub server's "no draft".
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/projects/p-1/decisions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "decisions": [], "standings": [], "migrated_from_draft": true, "latest_run_id": "insp-1"
        })))
        .mount(&server)
        .await;
    (server, shared)
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn opening_review_settings_repeats_no_control_id_and_a_finder_change_still_reaches_the_run_block(
) {
    let (server, _) = stub_with_a_review("agent").await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = Screen::mount(rules_proposed);
    screen.pump(900).await;
    assert_eq!(
        repeated_ids(&screen.html()),
        Vec::<String>::new(),
        "before Review"
    );

    screen.click_control("review-settings");
    screen.pump(600).await;
    let html = screen.html();
    assert!(
        html.contains("class=\"review-settings\""),
        "the lane is open: {html}"
    );
    assert_eq!(
        repeated_ids(&html),
        Vec::<String>::new(),
        "Review > Settings repeats a control id"
    );
    assert_eq!(html.matches("id=\"inspection-client-name\"").count(), 1);
    assert_eq!(html.matches("id=\"is-model-finder\"").count(), 1);

    // The same overlay moves the run block, with the review's settings under it.
    screen.pick("is-model-finder", "engine");
    screen.pump(900).await;
    let html = screen.html();
    assert!(
        html.contains("id=\"inspection-run-mode\""),
        "Run mode appears: {html}"
    );
    assert!(!tag_of(&block(&html, RUN), "inspection-full").contains("disabled"));
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn no_control_id_is_repeated_on_the_start_screen_or_the_rules_proposed_screen() {
    let (server, _) = stub_server("engine", Sizes::Back).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    for app in [start_screen as fn() -> Element, rules_proposed] {
        let mut screen = Screen::mount(app);
        screen.pump(900).await;
        assert_eq!(repeated_ids(&screen.html()), Vec::<String>::new());
    }
}

// ── The finder changes on screen ────────────────────────────────────────────────────────────

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn changing_the_finder_redraws_the_run_block_and_the_estimate_without_a_remount() {
    let (server, shared) = stub_server("agent", Sizes::Back).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = Screen::mount(rules_proposed);
    screen.pump(900).await;
    open_settings(&mut screen).await;
    assert!(!screen.html().contains("id=\"inspection-run-mode\""));
    assert!(visible_text(&block(&screen.html(), "inspection-estimate"))
        .contains("Finder stage about $4.20"));

    // The operator switches the finder in the Inspection settings on this same screen.
    screen.pick("is-model-finder", "engine");
    screen.pump(900).await;
    assert_eq!(
        shared.project.lock().unwrap()["review"]["finder"],
        json!("engine")
    );
    let html = screen.html();
    assert!(
        html.contains("id=\"inspection-run-mode\""),
        "Run mode appears: {html}"
    );
    let full = tag_of(&block(&html, RUN), "inspection-full");
    assert!(
        !full.contains("disabled"),
        "Full inspection is free again: {full}"
    );
    let estimate = visible_text(&block(&html, "inspection-estimate"));
    assert!(
        estimate.contains("pass(es)"),
        "the Engine figure: {estimate}"
    );
    assert!(!estimate.contains("finder stage"), "{estimate}");

    // And back: the Agent finder's block returns.
    screen.pick("is-model-finder", "agent");
    screen.pump(900).await;
    let html = screen.html();
    assert!(!html.contains("id=\"inspection-run-mode\""), "{html}");
    assert!(visible_text(&block(&html, "inspection-estimate")).contains("Finder stage about $4.20"));
}

// ── The settings before and after rules are proposed ────────────────────────────────────────

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_settings_open_before_and_after_rules_are_proposed_with_one_client_name() {
    let (server, _) = stub_server("agent", Sizes::Back).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    for (app, has_a_run) in [
        (start_screen as fn() -> Element, false),
        (rules_proposed, true),
    ] {
        let mut screen = Screen::mount(app);
        screen.pump(900).await;
        assert!(!screen.html().contains("id=\"inspection-client-name\""));
        open_settings(&mut screen).await;
        let html = screen.html();
        assert!(html.contains("Finder and models"), "{html}");
        assert_eq!(html.matches("id=\"is-model-finder\"").count(), 1);
        assert_eq!(html.matches("id=\"inspection-client-name\"").count(), 1);
        // The choices of a run come with the rules to run.
        assert_eq!(html.contains("id=\"inspection-run\""), has_a_run, "{html}");
        assert_eq!(repeated_ids(&html), Vec::<String>::new());
    }
}

// ── Help behind "?" ─────────────────────────────────────────────────────────────────────────

/// The "?" buttons of the run block and, for each, a sentence only its dialog holds.
const AGENT_HELP: [(&str, &str, &str); 5] = [
    ("inspect", "About This run", "each a live conversation"),
    (
        "checks-to-run",
        "About Checks to run",
        "Deterministic checks only runs",
    ),
    (
        "full-inspection",
        "About Full inspection",
        "ticked and locked for it",
    ),
    (
        "spend-limit",
        "About Spend limit",
        "Work already started finishes",
    ),
    (
        "estimate",
        "About The cost estimate",
        "Earlier runs show how much model work a piece of that size takes",
    ),
];

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_long_explanations_are_behind_question_mark_buttons_that_open_and_close() {
    let (server, _) = stub_server("agent", Sizes::Back).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = Screen::mount(rules_proposed);
    screen.pump(900).await;
    open_settings(&mut screen).await;
    let page = screen.html();
    // The long text is not on the page.
    for long in [
        "Message Batches API",
        "INCREMENTAL",
        "ignore the incremental cache",
        "Passes already started finish",
        "Deterministic-only: the always-on security floor",
        "Approximate",
        "each a live conversation",
    ] {
        assert!(!page.contains(long), "{long} is still inline");
    }
    for (topic, label, sentence) in AGENT_HELP {
        assert!(
            page.contains(&format!("aria-label=\"{label}\"")),
            "{label} button: {page}"
        );
        let button = format!("help-btn-{topic}");
        let dialog = format!("help-dialog-{topic}");
        screen.click(&button);
        screen.pump(100).await;
        let open = screen.html();
        let drawn = format!("id=\"{dialog}\"");
        assert!(open.contains(&drawn), "{label} opens a dialog");
        assert!(
            open.contains(sentence),
            "{label} dialog holds its text: {sentence}"
        );
        screen.escape(&dialog);
        screen.pump(100).await;
        let closed = screen.html();
        assert!(!closed.contains(&drawn), "{label}: Esc closes it");
        assert!(
            closed.contains(&format!("id=\"{button}\"")),
            "{label}: the button is there for focus to return to"
        );
    }
    assert!(
        !page.contains("aria-label=\"About Run mode\""),
        "no Run mode for the Agent finder"
    );
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn run_mode_has_its_own_help_button_for_the_engine_finder() {
    let (server, _) = stub_server("engine", Sizes::Back).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = Screen::mount(rules_proposed);
    screen.pump(900).await;
    open_settings(&mut screen).await;
    let page = screen.html();
    assert!(page.contains("aria-label=\"About Run mode\""), "{page}");
    for long in [
        "Message Batches API",
        "flat 50% discount",
        "Sequential runs",
    ] {
        assert!(!page.contains(long), "{long} is still inline");
    }
    screen.click("help-btn-run-mode");
    screen.pump(100).await;
    assert!(screen.html().contains("flat 50% discount"));
    screen.escape("help-dialog-run-mode");
    screen.pump(100).await;
    assert!(!screen.html().contains("id=\"help-dialog-run-mode\""));
}

// ── The words ───────────────────────────────────────────────────────────────────────────────

fn whole_word_audit(text: &str) -> bool {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .any(|w| w == "audit")
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn no_string_the_inspection_screen_renders_says_audit_or_uses_a_dash_or_a_serial_comma() {
    for finder in ["agent", "engine"] {
        let (server, _) = stub_server(finder, Sizes::Back).await;
        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let mut screen = Screen::mount(rules_proposed);
        screen.pump(900).await;
        let text = visible_text(&screen.html());
        assert!(!whole_word_audit(&text), "{finder}: {text}");
        open_settings(&mut screen).await;
        let text = visible_text(&screen.html());
        assert!(!whole_word_audit(&text), "{finder}, the settings: {text}");
        let run = visible_text(&block(&screen.html(), RUN));
        assert!(!run.contains(['\u{2013}', '\u{2014}']), "{finder}: {run}");
        assert!(!run.contains(", and "), "{finder}: {run}");
    }
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_start_screen_is_titled_inspection_and_its_button_says_propose_rules() {
    let (server, _) = stub_server("agent", Sizes::Back).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = Screen::mount(start_screen);
    screen.pump(900).await;
    let text = visible_text(&screen.html());
    assert!(text.contains("Inspection"), "{text}");
    assert!(!text.contains("Onboard repos"), "{text}");
    assert!(
        text.contains("Propose rules") && !text.contains("Scan repos"),
        "{text}"
    );
    assert!(!whole_word_audit(&text), "{text}");
}

fn menu() -> Element {
    rsx! { crate::cockpit::project_menu::tests::MenuAlone {} }
}

#[test]
fn the_navigation_item_reads_inspection() {
    let mut vdom = VirtualDom::new(menu);
    vdom.rebuild_in_place();
    let text = visible_text(&dioxus_ssr::render(&vdom));
    assert!(text.contains("Inspection"), "{text}");
    assert!(!text.contains("Onboard repos"), "{text}");
}

#[test]
fn the_technical_doc_names_the_navigation_item_inspection() {
    let technical = include_str!("../../../../../docs/TECHNICAL.md");
    let normalized = technical.split_whitespace().collect::<Vec<_>>().join(" ");
    let nav_order = "The order of the menu is: **Inspection · Governed Development · Rules · \
        Repository Workspace · Design Canvas · Docs · Settings · Back to Projects.**";
    assert!(
        normalized.contains(nav_order),
        "the order matches MenuEntry::ALL in crates/ui-core/src/project_menu.rs"
    );
    assert!(
        technical.contains("| `Onboard` | \"Inspection\" |"),
        "the views table names the Inspection entry"
    );
    assert!(
        technical.contains("| `Design` | \"Design Canvas\" |"),
        "the views table lists the Design Canvas entry"
    );
    assert!(
        !technical.contains("Onboard repos"),
        "the Technical reference still calls the nav tab Onboard repos"
    );
}

/// Each stage's effort and the Agent finder's later stages in the estimate (#866, #891).
#[path = "estimate_stage_tests.rs"]
mod estimate_stage_tests;
