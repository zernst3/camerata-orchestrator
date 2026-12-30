#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Real-click tests of Settings, This project, Limits (#673, the PO flow on #252). The real
//! `SettingsView` is mounted over a stub server, the controls are clicked and typed into the way
//! the owner does, and the assertions read what went to the server and what the screen shows.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use camerata_api_types::limits::{
    LimitKey, LimitsView, SaveLimitsReq, RESET_BUDGETS_NOTE, RESET_QUESTION, SAVED_MESSAGE,
    WHOLE_NUMBER_MESSAGE,
};
use dioxus::dioxus_core::{AttributeValue, ElementId, Mutation, Mutations, ScopeId};
use dioxus::prelude::*;
use serde_json::{json, Value};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

use crate::toast::Toast;

const PROJECT: &str = "proj-1";

// ── The mounted screen ───────────────────────────────────────────────────────────────────────

struct Mounted {
    vdom: VirtualDom,
    listeners: Rc<RefCell<Vec<(String, ElementId)>>>,
    marks: Rc<RefCell<HashMap<ElementId, String>>>,
}

impl Mounted {
    fn mount(app: fn() -> Element) -> Self {
        dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
        let mut vdom = VirtualDom::new(app);
        let this = Self {
            vdom: VirtualDom::new(|| rsx! {}),
            listeners: Rc::default(),
            marks: Rc::default(),
        };
        this.take(&vdom.rebuild_to_vec());
        Self { vdom, ..this }
    }

    fn take(&self, m: &Mutations) {
        for edit in &m.edits {
            match edit {
                Mutation::SetAttribute {
                    name,
                    value: AttributeValue::Text(text),
                    id,
                    ..
                } if *name == "data-control" => {
                    self.marks.borrow_mut().insert(*id, text.clone());
                }
                Mutation::NewEventListener { name, id } => {
                    self.listeners.borrow_mut().push((name.clone(), *id));
                }
                _ => {}
            }
        }
    }

    async fn pump(&mut self, ms: u64) {
        let mut turns = crate::click_harness::PageTurns::over(Duration::from_millis(ms));
        while turns.next(&mut self.vdom).await {
            let edits = self.vdom.render_immediate_to_vec();
            self.take(&edits);
        }
    }

    async fn until(&mut self, what: &str, ready: impl Fn(&str) -> bool) -> String {
        let mut html = String::new();
        for _ in 0..80 {
            self.pump(50).await;
            html = self.html();
            if ready(&html) {
                return html;
            }
        }
        panic!("never reached: {what}\n{html}");
    }

    fn html(&self) -> String {
        dioxus_ssr::render(&self.vdom)
    }

    /// The newest element with a listener for `event` that carries this `data-control` mark.
    fn element(&self, event: &str, mark: &str) -> ElementId {
        let marks = self.marks.borrow();
        self.listeners
            .borrow()
            .iter()
            .rev()
            .find(|(name, id)| name == event && marks.get(id).is_some_and(|m| m == mark))
            .map(|(_, id)| *id)
            .unwrap_or_else(|| panic!("no {event} on {mark}: {:?}", marks.values()))
    }

    fn fire(&self, event: &str, id: ElementId, data: Box<dyn std::any::Any>) {
        let data: Rc<dyn std::any::Any> = Rc::new(dioxus::html::PlatformEventData::new(data));
        self.vdom
            .runtime()
            .handle_event(event, dioxus::dioxus_core::Event::new(data, true), id);
    }

    async fn click(&mut self, mark: &str) {
        let id = self.element("click", mark);
        self.fire(
            "click",
            id,
            Box::new(dioxus::html::SerializedMouseData::default()),
        );
        self.pump(60).await;
    }

    fn form(value: &str) -> Box<dyn std::any::Any> {
        Box::new(dioxus::html::SerializedFormData::new(
            value.to_string(),
            Vec::new(),
        ))
    }

    async fn type_into(&mut self, mark: &str, value: &str) {
        let id = self.element("input", mark);
        self.fire("input", id, Self::form(value));
        self.pump(60).await;
    }

    async fn change(&mut self, mark: &str, value: &str) {
        let id = self.element("change", mark);
        self.fire("change", id, Self::form(value));
        self.pump(60).await;
    }

    /// The toasts the screen pushed, newest last.
    fn toasts(&self) -> Vec<String> {
        let list: Signal<Vec<Toast>> = (ScopeId::APP.0..ScopeId::APP.0 + 80)
            .find_map(|id| {
                self.vdom.in_scope(ScopeId(id), || {
                    dioxus::prelude::try_consume_context::<Signal<Vec<Toast>>>()
                })
            })
            .expect("the root provides the toast list");
        let messages = list.peek().iter().map(|t| t.message.clone()).collect();
        messages
    }
}

/// The real Settings page under a root that provides what the app shell provides: the toast
/// list and the contexts the Cross-project section reads.
fn settings_root() -> Element {
    use_context_provider(|| Signal::new(Vec::<Toast>::new()));
    use_context_provider(|| crate::loading::BombeEnabled(Signal::new(false)));
    use_context_provider(|| crate::loading::BombePreview(Signal::new(false)));
    use_context_provider(|| {
        crate::provider_safety::ProviderPolicySignal(Signal::new(
            crate::provider_safety::ProviderPolicyView::default(),
        ))
    });
    rsx! { crate::cockpit::SettingsView { global_only: false } }
}

// ── The stub server ──────────────────────────────────────────────────────────────────────────

/// What the stub server holds: the project's limits, and every save request it received.
#[derive(Default)]
struct Held {
    saved: Option<SaveLimitsReq>,
    posts: Vec<Value>,
    fail_loads: bool,
    fail_saves: bool,
    /// The sentence a load reports when the saved limits cannot be read.
    refused: Option<String>,
    /// A sentence every save is refused with (400), as the server refuses a value.
    refuse_saves: Option<String>,
    /// How long a save takes to answer.
    save_delay: Duration,
    /// Tiers whose model takes no effort setting: they offer no level.
    no_effort_tiers: Vec<&'static str>,
}

impl Held {
    fn view(&self) -> LimitsView {
        let mut view = self
            .saved
            .as_ref()
            .map(|r| r.resolve().expect("a valid saved set").view())
            .unwrap_or_else(|| {
                camerata_api_types::limits::SavedLimits::default()
                    .resolve()
                    .unwrap()
                    .view()
            });
        view.refused = self.refused.clone();
        for tier in &mut view.tiers {
            if self.no_effort_tiers.contains(&tier.id.as_str()) {
                tier.options.clear();
            }
        }
        view
    }
}

async fn stub(active: Value) -> (MockServer, Arc<Mutex<Held>>) {
    let server = MockServer::start().await;
    let held = Arc::new(Mutex::new(Held::default()));
    Mock::given(method("GET"))
        .and(path("/api/projects/active"))
        .respond_with(ResponseTemplate::new(200).set_body_json(active))
        .mount(&server)
        .await;
    let h = held.clone();
    Mock::given(method("GET"))
        .and(path(format!("/api/projects/{PROJECT}/limits")))
        .respond_with(move |_: &Request| {
            let held = h.lock().unwrap();
            if held.fail_loads {
                return ResponseTemplate::new(500);
            }
            ResponseTemplate::new(200).set_body_json(held.view())
        })
        .mount(&server)
        .await;
    let h = held.clone();
    Mock::given(method("POST"))
        .and(path(format!("/api/projects/{PROJECT}/limits")))
        .respond_with(move |req: &Request| {
            let mut held = h.lock().unwrap();
            let body: Value = serde_json::from_slice(&req.body).unwrap();
            held.posts.push(body.clone());
            if held.fail_saves {
                return ResponseTemplate::new(500);
            }
            if let Some(sentence) = held.refuse_saves.clone() {
                return ResponseTemplate::new(400)
                    .set_body_json(json!({ "error": sentence, "setting": "Agents at once" }));
            }
            let delay = held.save_delay;
            let req: SaveLimitsReq = serde_json::from_value(body).unwrap();
            match req.resolve() {
                Ok(limits) => {
                    held.saved = Some(req);
                    ResponseTemplate::new(200)
                        .set_body_json(limits.view())
                        .set_delay(delay)
                }
                Err(why) => ResponseTemplate::new(400)
                    .set_body_json(json!({ "error": why.sentence, "setting": why.setting })),
            }
        })
        .mount(&server)
        .await;
    (server, held)
}

async fn open_limits(server: &MockServer) -> (Mounted, camerata_test_env::EnvGuard) {
    let env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut m = Mounted::mount(settings_root);
    m.until("the Limits rows", |h| h.contains("Agents at once"))
        .await;
    (m, env)
}

fn project() -> Value {
    json!({ "id": PROJECT, "name": "Acme Portal" })
}

fn posts(held: &Arc<Mutex<Held>>) -> Vec<Value> {
    held.lock().unwrap().posts.clone()
}

// ── The flow ─────────────────────────────────────────────────────────────────────────────────

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_run_limits_panel_lists_every_limit_with_its_default_and_help() {
    let (server, _held) = stub(project()).await;
    let (m, _env) = open_limits(&server).await;
    let html = m.html();
    assert!(html.contains("Stall thresholds"), "Settings mounted");
    let stall = html.find("Stall thresholds").unwrap();
    let limits = html.find(">Limits<").expect("a Limits heading");
    assert!(limits > stall, "Limits sits after Stall thresholds");
    for button in ["Run limits", "Effort", "Context per role", "Review table"] {
        assert!(html.contains(button), "view button {button}");
    }
    for key in LimitKey::ALL {
        let spec = key.spec();
        assert!(html.contains(spec.label), "row {}", spec.label);
        assert!(
            html.contains(&spec.default_text()),
            "{}",
            spec.default_text()
        );
    }
    assert!(html.contains("Default: 3"));
    assert!(html.contains(LimitKey::AgentsAtOnce.spec().help));
    // One panel at a time: the Effort panel is not drawn.
    assert!(!html.contains("Inspection stage effort"));
    assert!(html.contains("limits-view-btn selected"));
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn changing_agents_at_once_to_two_and_saving_sends_it_and_says_when_it_applies() {
    let (server, held) = stub(project()).await;
    let (mut m, _env) = open_limits(&server).await;
    m.click("limits-view-run").await;
    m.type_into("limit-input-agents_at_once", "2").await;
    m.click("limits-save").await;
    m.until("the save answered", |_| !posts(&held).is_empty())
        .await;
    m.pump(150).await;

    let sent = posts(&held);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["run"]["agents_at_once"], 2);
    assert_eq!(
        sent[0]["run"]["review_rounds"], 3,
        "the other limits are sent as they are"
    );
    assert_eq!(m.toasts().last().map(String::as_str), Some(SAVED_MESSAGE));
    assert!(m.html().contains("value=\"2\""), "the field keeps 2");
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn zero_shows_its_message_under_the_row_and_save_sends_nothing() {
    let (server, held) = stub(project()).await;
    let (mut m, _env) = open_limits(&server).await;
    m.type_into("limit-input-agents_at_once", "0").await;
    let html = m.html();
    assert!(html.contains(WHOLE_NUMBER_MESSAGE), "{html}");
    assert!(m
        .marks
        .borrow()
        .values()
        .any(|v| v == "limit-error-agents_at_once"));
    let save = html
        .split("<button")
        .find(|b| b.contains("data-control=\"limits-save\""))
        .expect("the Save limits button");
    assert!(save.contains("disabled"), "Save is off: {save}");
    m.click("limits-save").await;
    m.pump(200).await;
    assert!(posts(&held).is_empty(), "nothing was sent");

    // A word is refused the same way; fixing it turns Save back on.
    m.type_into("limit-input-agents_at_once", "two").await;
    assert!(m.html().contains(WHOLE_NUMBER_MESSAGE));
    m.type_into("limit-input-agents_at_once", "4").await;
    assert!(!m.html().contains(WHOLE_NUMBER_MESSAGE));
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn reset_asks_first_then_requests_every_default() {
    let (server, held) = stub(project()).await;
    let (mut m, _env) = open_limits(&server).await;
    m.type_into("limit-input-review_rounds", "5").await;
    m.click("limits-reset").await;
    assert!(m.html().contains(RESET_QUESTION));
    m.click("limits-reset-cancel").await;
    assert!(!m.html().contains(RESET_QUESTION));
    assert!(posts(&held).is_empty(), "Cancel sends nothing");

    m.click("limits-reset").await;
    m.click("limits-reset-confirm").await;
    m.until("the reset answered", |_| !posts(&held).is_empty())
        .await;
    m.pump(150).await;
    let sent = posts(&held);
    assert_eq!(
        sent[0],
        serde_json::to_value(SaveLimitsReq::defaults()).unwrap()
    );
    assert!(
        m.html().contains("value=\"3\""),
        "the fields show the defaults again"
    );
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn turning_automatic_effort_off_shows_a_picker_per_tier() {
    let (server, held) = stub(project()).await;
    let (mut m, _env) = open_limits(&server).await;
    m.click("limits-view-effort").await;
    let html = m.html();
    assert!(html.contains("Automatic effort"));
    assert!(html.contains("Inspection stage effort"));
    assert!(
        !html.contains("limits-tier-opus"),
        "no per-tier picker while automatic"
    );
    assert!(!html.contains("Agents at once"), "one panel at a time");

    m.change("limits-automatic-effort", "false").await;
    let html = m.html();
    for tier in ["haiku", "sonnet", "opus", "fable"] {
        assert!(
            html.contains(&format!("limits-tier-{tier}")),
            "{tier} picker"
        );
    }
    m.change("limits-tier-opus", "max").await;
    m.change("limits-stage-scan_pass", "medium").await;
    m.click("limits-save").await;
    m.until("the save answered", |_| !posts(&held).is_empty())
        .await;
    let sent = &posts(&held)[0];
    assert_eq!(sent["automatic_effort"], false);
    assert_eq!(sent["tier_effort"]["opus"], "max");
    assert_eq!(sent["stage_effort"]["scan_pass"], "medium");
    assert_eq!(
        sent["stage_effort"]["fix_generation"], "low",
        "today's stage effort"
    );
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn context_per_role_and_review_table_each_show_their_own_panel() {
    let (server, _held) = stub(project()).await;
    let (mut m, _env) = open_limits(&server).await;
    m.click("limits-view-context").await;
    let html = m.html();
    assert!(html.contains("Context limits per agent role are not set here yet."));
    assert!(!html.contains("Agents at once"));
    m.click("limits-view-review").await;
    assert!(m.html().contains("The review table is not set here yet."));
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_load_error_offers_try_again() {
    let (server, held) = stub(project()).await;
    held.lock().unwrap().fail_loads = true;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut m = Mounted::mount(settings_root);
    m.until("the load error", |h| h.contains("Could not load limits."))
        .await;
    held.lock().unwrap().fail_loads = false;
    m.click("limits-retry").await;
    m.until("the rows after Try again", |h| h.contains("Agents at once"))
        .await;
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_save_error_keeps_the_typed_values() {
    let (server, held) = stub(project()).await;
    held.lock().unwrap().fail_saves = true;
    let (mut m, _env) = open_limits(&server).await;
    m.type_into("limit-input-messages_per_agent", "12").await;
    m.click("limits-save").await;
    m.until("the save answered", |_| !posts(&held).is_empty())
        .await;
    m.pump(150).await;
    assert_eq!(
        m.toasts().last().map(String::as_str),
        Some("Could not save limits.")
    );
    assert!(m.html().contains("value=\"12\""), "the typed value stays");
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn no_project_says_to_create_or_select_one() {
    let (server, _held) = stub(Value::Null).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut m = Mounted::mount(settings_root);
    m.until("the no-project line", |h| {
        h.contains("Create or select a project to set limits.")
    })
    .await;
}

// ── Round 2: the refusal, the server's sentence, a save in flight, what takes effect when ────

/// The opening tag of the element carrying `mark`.
fn tag_of(html: &str, mark: &str) -> String {
    let at = html
        .find(&format!("data-control=\"{mark}\""))
        .unwrap_or_else(|| panic!("no {mark}"));
    let start = html[..at].rfind('<').unwrap();
    let end = at + html[at..].find('>').unwrap();
    html[start..=end].to_string()
}

/// The text inside the element carrying `mark`, up to its first child or closing tag.
fn text_of(html: &str, mark: &str) -> String {
    let at = html
        .find(&format!("data-control=\"{mark}\""))
        .unwrap_or_else(|| panic!("no {mark}"));
    let open_end = at + html[at..].find('>').unwrap() + 1;
    let close = open_end + html[open_end..].find('<').unwrap();
    html[open_end..close].to_string()
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_refused_load_shows_its_sentence_above_the_rows() {
    let (server, held) = stub(project()).await;
    let sentence = "The saved Agents at once setting is \"three\", which is not a whole number. \
                    Nothing was started. Set it again in Settings, This project, Limits.";
    held.lock().unwrap().refused = Some(sentence.to_string());
    let (m, _env) = open_limits(&server).await;
    let html = m.html();
    let refused = html.find("limits-refused").expect("the refusal shows");
    let rows = html.find("Agents at once</label>").expect("the rows show");
    assert!(refused < rows, "the sentence sits above the rows");
    assert!(html.contains("which is not a whole number"), "{html}");
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_servers_refusal_shows_under_save_and_the_typed_value_stays() {
    let (server, held) = stub(project()).await;
    let sentence = "The saved Agents at once setting is 2000, which is outside 1 to 32. Nothing \
                    was started. Set it again in Settings, This project, Limits.";
    held.lock().unwrap().refuse_saves = Some(sentence.to_string());
    let (mut m, _env) = open_limits(&server).await;
    m.type_into("limit-input-agents_at_once", "2").await;
    m.click("limits-save").await;
    let html = m
        .until("the refusal shows", |h| h.contains("limits-save-error"))
        .await;
    let error = html.find("limits-save-error").unwrap();
    let save = html.find("data-control=\"limits-save\"").unwrap();
    assert!(error < save, "the sentence sits just above the Save button");
    assert!(html.contains("which is outside 1 to 32"), "{html}");
    assert!(html.contains("value=\"2\""), "the typed value stays");
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn save_turns_off_while_a_save_is_in_flight() {
    let (server, held) = stub(project()).await;
    held.lock().unwrap().save_delay = Duration::from_millis(600);
    let (mut m, _env) = open_limits(&server).await;
    m.type_into("limit-input-agents_at_once", "2").await;
    assert!(!tag_of(&m.html(), "limits-save").contains("disabled"));
    m.click("limits-save").await;
    let html = m.html();
    assert!(
        tag_of(&html, "limits-save").contains("disabled"),
        "Save is off during the save: {}",
        tag_of(&html, "limits-save")
    );
    assert!(tag_of(&html, "limits-reset").contains("disabled"));
    m.until("the save answered", |h| {
        !tag_of(h, "limits-save").contains("disabled")
    })
    .await;
    assert_eq!(posts(&held).len(), 1, "one save went");
    assert_eq!(m.toasts().last().map(String::as_str), Some(SAVED_MESSAGE));
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_setting_nothing_reads_yet_says_when_it_takes_effect() {
    let (server, _held) = stub(project()).await;
    let (mut m, _env) = open_limits(&server).await;
    let html = m.html();
    assert!(
        tag_of(&html, "limit-takes-effect-review_rounds").contains("limit-takes-effect"),
        "Review rounds is not read yet"
    );
    assert!(html.contains("Takes effect when #659 lands."), "{html}");
    // #1013: #428 and #429 closed as not planned; the end-of-Fix check (#394) is the first run
    // that will call the diff map, so the Rename limit row names it.
    assert_eq!(
        text_of(&html, "limit-takes-effect-rename_limit"),
        "Takes effect when #394 lands.",
        "the Rename limit row names #394"
    );
    for read_now in [
        "agents_at_once",
        "agent_turns",
        "cli_turns",
        "cli_time_minutes",
    ] {
        assert!(
            !html.contains(&format!("limit-takes-effect-{read_now}")),
            "{read_now} is read at the next run start"
        );
    }
    m.click("limits-view-effort").await;
    m.change("limits-automatic-effort", "false").await;
    let html = m.html();
    assert!(html.contains("limits-tier-takes-effect"));
    assert!(html.contains("Takes effect when #661 lands."));
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_tier_offers_only_the_levels_its_model_accepts() {
    let (server, held) = stub(project()).await;
    held.lock().unwrap().no_effort_tiers = vec!["haiku"];
    let (mut m, _env) = open_limits(&server).await;
    m.click("limits-view-effort").await;
    m.change("limits-automatic-effort", "false").await;
    let html = m.html();
    assert!(
        html.contains("limits-tier-haiku-none"),
        "no picker for Haiku"
    );
    assert!(html.contains("Its model takes no effort setting."));
    assert!(
        !html.contains("data-control=\"limits-tier-haiku\""),
        "no select for Haiku"
    );
    let opus = &html[html.find("data-control=\"limits-tier-opus\"").unwrap()..];
    let opus = &opus[..opus.find("</select>").unwrap()];
    for level in ["low", "medium", "high", "xhigh", "max"] {
        assert!(
            opus.contains(&format!("value=\"{level}\"")),
            "Opus offers {level}"
        );
    }
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn reset_says_the_budgets_are_cleared() {
    let (server, _held) = stub(project()).await;
    let (mut m, _env) = open_limits(&server).await;
    m.click("limits-reset").await;
    let html = m.html();
    assert!(html.contains(RESET_QUESTION));
    assert!(html.contains(RESET_BUDGETS_NOTE), "{html}");
}

/// The Loop guard is a Run limits row (PO ruling on #673): right after Review rounds, with its
/// exact help line, and a real save sends its value, which the server stores as the project's
/// `max_iterations`. The control that used to sit under Stall thresholds is gone.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_loop_guard_says_it_is_not_review_rounds() {
    let (server, held) =
        stub(json!({ "id": PROJECT, "name": "Acme Portal", "max_iterations": 1 })).await;
    let (mut m, _env) = open_limits(&server).await;
    let html = m
        .until("the Loop guard", |h| h.contains("Loop guard"))
        .await;
    assert!(
        html.contains(
            "How often one run&#39;s automatic checks send its work back before it stops. Not \
             Review rounds, which counts reviews."
        ) || html.contains(
            "How often one run's automatic checks send its work back before it stops. Not \
             Review rounds, which counts reviews."
        ),
        "the exact help line: {html}"
    );
    let rounds = html.find("Review rounds").expect("Review rounds row");
    let guard = html[rounds..].find(">Loop guard<").expect("Loop guard row") + rounds;
    let next = html[rounds..]
        .find(">Messages per agent<")
        .expect("the next row")
        + rounds;
    assert!(
        rounds < guard && guard < next,
        "Loop guard follows Review rounds"
    );
    assert!(
        !html.contains("Loop guard \u{2014} max revise iterations"),
        "the old control is gone from Settings"
    );
    m.type_into("limit-input-loop_guard", "4").await;
    m.click("limits-save").await;
    m.until("the save answered", |_| !posts(&held).is_empty())
        .await;
    assert_eq!(posts(&held)[0]["run"]["loop_guard"], 4);
}

/// The Agents at once help line is the PO's, word for word.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn agents_at_once_says_it_counts_runs_not_agents() {
    let (server, _held) = stub(project()).await;
    let (m, _env) = open_limits(&server).await;
    assert!(
        m.html().contains(
            "Counts runs. A run that starts helper agents counts once. #664 will count every \
             agent."
        ),
        "{}",
        m.html()
    );
}

/// The Scan passes effort row says it goes with that stage when #526 removes it (and no other
/// stage row carries a removal line).
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_scan_passes_effort_row_says_it_goes_with_that_stage() {
    let (server, _held) = stub(project()).await;
    let (mut m, _env) = open_limits(&server).await;
    m.click("limits-view-effort").await;
    let html = m.html();
    assert!(
        html.contains("This setting goes with the scan passes when #526 removes that stage."),
        "{html}"
    );
    assert!(tag_of(&html, "limits-stage-scan_pass-note").contains("limit-help"));
    assert!(
        !html.contains("limits-stage-calibration-note"),
        "only the scan passes row says it"
    );
}

/// The scheduled inspection spend limit (#491) is set and cleared through its own row: a number
/// is sent under its saved key, and a blank is accepted as not set (it has no default, so a
/// schedule refuses until it is set again).
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_scheduled_inspection_spend_limit_is_set_and_cleared_through_its_row() {
    let (server, held) = stub(project()).await;
    let (mut m, _env) = open_limits(&server).await;
    let html = m.html();
    assert!(
        html.contains("Scheduled inspection spend limit"),
        "the row is drawn"
    );
    m.click("limits-view-run").await;

    m.type_into("limit-input-scheduled_inspection_spend_dollars", "250")
        .await;
    m.click("limits-save").await;
    m.until("the first save answered", |_| posts(&held).len() == 1)
        .await;
    m.pump(150).await;
    let sent = posts(&held);
    assert_eq!(sent[0]["run"]["scheduled_inspection_spend_dollars"], 250);
    assert_eq!(m.toasts().last().map(String::as_str), Some(SAVED_MESSAGE));
    let saved = held.lock().unwrap().saved.clone().unwrap();
    assert_eq!(
        saved
            .resolve()
            .unwrap()
            .scheduled_inspection_spend_dollars(),
        Some(250)
    );

    m.type_into("limit-input-scheduled_inspection_spend_dollars", "")
        .await;
    assert!(
        !m.html().contains(WHOLE_NUMBER_MESSAGE),
        "a blank is allowed for this row"
    );
    m.click("limits-save").await;
    m.until("the second save answered", |_| posts(&held).len() == 2)
        .await;
    m.pump(150).await;
    let sent = posts(&held);
    assert_eq!(
        sent[1]["run"]["scheduled_inspection_spend_dollars"],
        Value::Null
    );
    assert_eq!(m.toasts().last().map(String::as_str), Some(SAVED_MESSAGE));
    let saved = held.lock().unwrap().saved.clone().unwrap();
    assert_eq!(
        saved
            .resolve()
            .unwrap()
            .scheduled_inspection_spend_dollars(),
        None,
        "cleared is not set"
    );
}

/// #1023 (PO ruling): Batch highlight budget per file is a Run limits row with its default of 5
/// seconds and its help. Typing 9 and saving sends it under its saved key, and the screen opened
/// again shows the 9 the server holds.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_batch_highlight_budget_is_set_through_its_row_and_shown_after_a_reload() {
    let (server, held) = stub(project()).await;
    let (mut m, env) = open_limits(&server).await;
    let html = m.html();
    assert!(html.contains("Batch highlight budget per file"), "the row");
    // The help line (its apostrophe is escaped in the rendered page).
    assert!(
        html.contains("A file that takes longer is listed as Not assessed in Coverage"),
        "its help"
    );
    assert!(
        tag_of(&html, "limit-input-batch_highlight_budget_seconds").contains("value=\"5\""),
        "the field starts at the default"
    );
    m.click("limits-view-run").await;
    m.type_into("limit-input-batch_highlight_budget_seconds", "9")
        .await;
    m.click("limits-save").await;
    m.until("the save answered", |_| !posts(&held).is_empty())
        .await;
    m.pump(150).await;
    let sent = posts(&held);
    assert_eq!(sent[0]["run"]["batch_highlight_budget_seconds"], 9);
    assert_eq!(m.toasts().last().map(String::as_str), Some(SAVED_MESSAGE));
    let saved = held.lock().unwrap().saved.clone().unwrap();
    assert_eq!(
        saved.resolve().unwrap().batch_highlight_budget().seconds(),
        9
    );
    drop(m);
    drop(env);

    // Opened again, the screen reads the 9 back from the server.
    let (m, _env) = open_limits(&server).await;
    let html = m.html();
    assert!(
        tag_of(&html, "limit-input-batch_highlight_budget_seconds").contains("value=\"9\""),
        "the field shows the saved 9"
    );
    assert!(html.contains("Default: 5"), "the default beside it");
}

/// Review 2 of group C, must-fix 3: the typed 7 stood in the form after a look at another screen
/// like the limit in use, which was 3.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_typed_limit_says_that_it_is_not_saved_until_it_is() {
    use crate::cockpit::kept_forms::{NOT_SAVED, NOT_SAVED_MARK};
    let (server, _held) = stub(project()).await;
    let (mut m, _env) = open_limits(&server).await;
    assert!(!m.html().contains(NOT_SAVED), "nothing is typed");
    m.type_into("limit-input-agents_at_once", "7").await;
    assert_eq!(text_of(&m.html(), NOT_SAVED_MARK), NOT_SAVED);
    m.click("limits-save").await;
    m.until("the line goes", |h| !h.contains(NOT_SAVED)).await;
    assert!(m.html().contains("value=\"7\""), "the 7 is in use now");
}

/// Review 1 of "Nothing false", later point 3: what is typed during the save is no part of it.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_limit_typed_while_another_is_being_saved_stays_and_says_so() {
    use crate::cockpit::kept_forms::{NOT_SAVED, NOT_SAVED_MARK};
    let (server, held) = stub(project()).await;
    held.lock().unwrap().save_delay = Duration::from_millis(600);
    let (mut m, _env) = open_limits(&server).await;
    m.type_into("limit-input-agents_at_once", "7").await;
    m.click("limits-save").await;
    m.type_into("limit-input-agents_at_once", "9").await;
    assert!(m.toasts().is_empty(), "the save is still on its way");
    m.until("the save answered", |h| {
        !tag_of(h, "limits-save").contains("disabled")
    })
    .await;
    assert_eq!(m.toasts().last().map(String::as_str), Some(SAVED_MESSAGE));
    assert_eq!(posts(&held)[0]["run"]["agents_at_once"], 7);
    assert!(
        tag_of(&m.html(), "limit-input-agents_at_once").contains("value=\"9\""),
        "{}",
        m.html()
    );
    assert_eq!(text_of(&m.html(), NOT_SAVED_MARK), NOT_SAVED);

    held.lock().unwrap().save_delay = Duration::ZERO;
    m.click("limits-save").await;
    m.until("the line goes", |h| !h.contains(NOT_SAVED)).await;
    assert_eq!(posts(&held)[1]["run"]["agents_at_once"], 9);
}
