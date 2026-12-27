//! Real-click tests for the convention model's controls (design 2026-11-20, section 11, tests 22
//! to 26). The real results screen (or the real Rule alternatives panel) is mounted over a stub
//! server, the controls are clicked the way a reviewer clicks them, and the assertions read what
//! went to the server and what the screen then shows.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use camerata_api_types::audit::{
    CensusPlace, FinderRowRef, OptionBasis, OptionCensus, PlaceStatus, RuleConvention,
    StandardSource, StandardState,
};
use dioxus::dioxus_core::{AttributeValue, ElementId, Mutation, Mutations, ScopeId};
use serde_json::{json, Value};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

use super::*;

const SHA: &str = "abcdef0123456789abcdef0123456789abcdef01";

// ── What the mounted screen has told us about its elements ───────────────────────────────────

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
                } if matches!(
                    *name,
                    "data-control" | "data-place" | "data-rule" | "data-kind" | "id"
                ) =>
                {
                    self.marks
                        .borrow_mut()
                        .insert(*id, format!("{name}={text}"));
                }
                Mutation::NewEventListener { name, id } => {
                    self.listeners.borrow_mut().push((name.clone(), *id));
                }
                _ => {}
            }
        }
    }

    /// Forget every element seen so far, so what is found next was drawn after this call.
    fn forget(&self) {
        self.listeners.borrow_mut().clear();
        self.marks.borrow_mut().clear();
    }

    async fn pump(&mut self, ms: u64) {
        let until = tokio::time::Instant::now() + Duration::from_millis(ms);
        while tokio::time::Instant::now() < until {
            let _ =
                tokio::time::timeout(Duration::from_millis(10), self.vdom.wait_for_work()).await;
            let edits = self.vdom.render_immediate_to_vec();
            self.take(&edits);
        }
    }

    /// Pump until the page satisfies `ready`, or fail with the page.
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

    /// The elements with a listener for `event` that carry the mark (`name=value`), in the order
    /// they were drawn.
    fn with_mark(&self, event: &str, mark: &str) -> Vec<ElementId> {
        let marks = self.marks.borrow();
        let mut out: Vec<ElementId> = Vec::new();
        for (name, id) in self.listeners.borrow().iter() {
            if name == event && marks.get(id).is_some_and(|m| m == mark) && !out.contains(id) {
                out.push(*id);
            }
        }
        out
    }

    /// The elements drawn since the last [`Self::forget`] that carry a mark starting `prefix`,
    /// with the full mark, in the order they were drawn.
    fn marked(&self, prefix: &str) -> Vec<String> {
        let marks = self.marks.borrow();
        let mut ids: Vec<&ElementId> = marks.keys().collect();
        ids.sort_by_key(|id| id.0);
        ids.into_iter()
            .map(|id| marks[id].clone())
            .filter(|m| m.starts_with(prefix))
            .collect()
    }

    fn click(&self, mark: &str) {
        let id = *self
            .with_mark("click", mark)
            .first()
            .unwrap_or_else(|| panic!("no clickable {mark}: {:?}", self.marks.borrow()));
        let data: Rc<dyn std::any::Any> = Rc::new(dioxus::html::PlatformEventData::new(Box::new(
            dioxus::html::SerializedMouseData::default(),
        )));
        self.vdom
            .runtime()
            .handle_event("click", dioxus::dioxus_core::Event::new(data, true), id);
    }

    fn pick(&self, mark: &str, value: &str) {
        let id = *self
            .with_mark("change", mark)
            .first()
            .unwrap_or_else(|| panic!("no select {mark}: {:?}", self.marks.borrow()));
        let data: Rc<dyn std::any::Any> = Rc::new(dioxus::html::PlatformEventData::new(Box::new(
            dioxus::html::SerializedFormData::new(value.to_string(), Vec::new()),
        )));
        self.vdom
            .runtime()
            .handle_event("change", dioxus::dioxus_core::Event::new(data, true), id);
    }

    /// Press Escape on the element with this html id.
    fn escape(&self, html_id: &str) {
        use dioxus::html::{Code, Key, Location, Modifiers, SerializedKeyboardData};
        let id = self.with_mark("keydown", &format!("id={html_id}"));
        let id = *id
            .last()
            .unwrap_or_else(|| panic!("no key handler on #{html_id}"));
        let data: Rc<dyn std::any::Any> = Rc::new(dioxus::html::PlatformEventData::new(Box::new(
            SerializedKeyboardData::new(
                Key::Escape,
                Code::Escape,
                Location::Standard,
                false,
                Modifiers::empty(),
                false,
            ),
        )));
        self.vdom.runtime().handle_event(
            "keydown",
            dioxus::dioxus_core::Event::new(data, true),
            id,
        );
    }

    /// A context the screen provided, found by asking the scopes it created.
    fn context<T: Clone + 'static>(&self) -> T {
        (ScopeId::APP.0..ScopeId::APP.0 + 60)
            .find_map(|id| {
                self.vdom
                    .in_scope(ScopeId(id), || dioxus::prelude::try_consume_context::<T>())
            })
            .expect("the screen provides this context")
    }
}

// ── The fixture: the Hearth shape of design test 1, as a convention record ───────────────────

fn record(status_of_default_place: PlaceStatus) -> RuleConvention {
    let place = |path: &str, line: usize, status: PlaceStatus| CensusPlace {
        path: path.into(),
        line,
        text: format!("code at {path}"),
        checked: true,
        status,
    };
    RuleConvention {
        repo: "me/api".into(),
        rule_id: "ARCH-PAR-1".into(),
        default_option_id: Some("par".into()),
        judged_option_id: Some("par".into()),
        observed_option_id: Some("seq".into()),
        assessed_places: Some(5),
        places_recorded: true,
        options: vec![
            OptionCensus {
                option_id: "par".into(),
                label: "Run in parallel".into(),
                count: Some(1),
                places: vec![place("src/p.ts", 3, status_of_default_place)],
                ..OptionCensus::default()
            },
            OptionCensus {
                option_id: "seq".into(),
                label: "Sequential".into(),
                count: Some(4),
                places: vec![place("src/s.ts", 7, PlaceStatus::Conforms)],
                ..OptionCensus::default()
            },
        ],
        standard: StandardState {
            option_id: Some("seq".into()),
            source: StandardSource::Observed,
            differs_from_default: Some("Run in parallel".into()),
            ..StandardState::default()
        },
        finder_rows: vec![FinderRowRef {
            path: "src/f.ts".into(),
            line: 9,
            note: "N+1 queries".into(),
            option_basis: OptionBasis::OnlyOther,
            option_id: Some("seq".into()),
            status: PlaceStatus::Conforms,
            ..FinderRowRef::default()
        }],
        note_only: false,
        wrong_way_severity: None,
    }
}

fn report_json() -> Value {
    json!({
        "repos": ["me/api"], "files_scanned": 1, "findings": [], "proposed_rules": [],
        "gated": false,
        "provenance": { "audited_refs": [{ "repo": "me/api", "sha": SHA }] },
        "conventions": [serde_json::to_value(record(PlaceStatus::FollowsRuleDefault)).expect("json")],
    })
}

thread_local! {
    static REPORT: RefCell<Value> = const { RefCell::new(Value::Null) };
}

/// What the server holds, shared with the stub's answers (the tests run one at a time): the saved
/// draft (the phase-1 scan, and the inspection with its convention records) and the active rulings.
static DRAFT: std::sync::Mutex<Value> = std::sync::Mutex::new(Value::Null);
static RULINGS: std::sync::Mutex<Vec<Value>> = std::sync::Mutex::new(Vec::new());

/// The inspection the server holds. The scan this screen opens on is the phase-1 scan, which
/// carries NO convention records (only the inspection writes them), so the screen must read the
/// records from the inspection (the saved draft's audit), as a real run does.
fn set_inspection(inspection: &Value) {
    let mut scan = inspection.clone();
    if let Some(o) = scan.as_object_mut() {
        o.remove("conventions");
    }
    REPORT.with(|r| *r.borrow_mut() = scan.clone());
    if let Ok(mut d) = DRAFT.lock() {
        *d = json!({"scan": scan, "audit": inspection});
    }
    if let Ok(mut r) = RULINGS.lock() {
        r.clear();
    }
}

/// A ruling as the server stores and returns it.
fn ruling_json(id: &str, repo: &str, rule: &str, choice: &Value) -> Value {
    json!({
        "id": id, "repo": repo, "rule_id": rule, "choice": choice, "reason": "",
        "decided_by": "z", "decided_at": "t", "run_id": "insp-1", "engine_version": "0",
        "revoked_at": null
    })
}

/// The server's answer to a ruling: stored (replacing the earlier one for the rule) and returned,
/// or the refusal the test asked for.
struct RulingPost(Option<ResponseTemplate>);

impl wiremock::Respond for RulingPost {
    fn respond(&self, req: &Request) -> ResponseTemplate {
        if let Some(refusal) = &self.0 {
            return refusal.clone();
        }
        let body: Value = serde_json::from_slice(&req.body).unwrap_or(Value::Null);
        let mut all = RULINGS.lock().expect("rulings");
        all.retain(|r| r["repo"] != body["repo"] || r["rule_id"] != body["rule_id"]);
        let r = ruling_json(
            &format!("std-{:06}", all.len() + 1),
            body["repo"].as_str().unwrap_or_default(),
            body["rule_id"].as_str().unwrap_or_default(),
            &body["choice"].clone(),
        );
        all.push(r.clone());
        ResponseTemplate::new(200).set_body_json(r)
    }
}

/// Set by a test to make the server fail every read of the rulings.
static RULINGS_DOWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn rulings_get(_: &Request) -> ResponseTemplate {
    if RULINGS_DOWN.load(std::sync::atomic::Ordering::SeqCst) {
        return ResponseTemplate::new(500);
    }
    let all = RULINGS.lock().expect("rulings").clone();
    ResponseTemplate::new(200).set_body_json(all)
}

fn revoke(req: &Request) -> ResponseTemplate {
    let id = req
        .url
        .path()
        .trim_end_matches("/revoke")
        .rsplit('/')
        .next()
        .unwrap_or_default()
        .to_string();
    RULINGS
        .lock()
        .expect("rulings")
        .retain(|r| r["id"] != json!(id));
    ResponseTemplate::new(200).set_body_json(json!({"ok": true}))
}

fn draft_get(_: &Request) -> ResponseTemplate {
    let d = DRAFT.lock().expect("draft").clone();
    ResponseTemplate::new(200).set_body_json(d)
}

/// The export gate: held for the split until a ruling stands.
fn gate_get(_: &Request) -> ResponseTemplate {
    let decided = !RULINGS.lock().expect("rulings").is_empty();
    let gate = camerata_api_types::review_view::ExportGateView {
        split_rules: if decided {
            Vec::new()
        } else {
            vec![camerata_api_types::review_view::SplitRuleHold {
                repo: "me/api".into(),
                rule_id: "ARCH-PAR-1".into(),
            }]
        },
        ..Default::default()
    };
    ResponseTemplate::new(200).set_body_json(gate)
}

fn screen() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    use_context_provider(|| Signal::new(None::<ScanReportView>));
    use_context_provider(|| Signal::new(CockpitView::Stories));
    use_context_provider(AuditJobs::default);
    use_context_provider(|| Signal::new(0_usize) as crate::loading::LoadingCount);
    let report: ScanReportView =
        serde_json::from_value(REPORT.with(|r| r.borrow().clone())).expect("the scan");
    rsx! { ScanResults { report } }
}

/// A source file for any path: line N reads "line N of <path>", 30 lines, so the line a test asks
/// for is always in it.
fn source_file(req: &Request) -> ResponseTemplate {
    let path = req
        .url
        .query_pairs()
        .find(|(k, _)| k == "path")
        .map(|(_, v)| v.to_string())
        .unwrap_or_default();
    let lines: Vec<Value> = (1..=30)
        .map(|n| json!([[null, format!("line {n} of {path}")]]))
        .collect();
    ResponseTemplate::new(200).set_body_json(json!({
        "status": "ok", "source": "git", "commit": SHA, "head_differs": false,
        "language": "typescript", "total_lines": 30,
        "window": {"from": 1, "to": 30, "total_lines": 30}, "highlight": "plain",
        "classes": [], "lines": lines
    }))
}

async fn stub_server() -> MockServer {
    stub_server_answering(None).await
}

/// The stub server: the project, the saved draft, the decisions, the source files, the review's
/// export gate and the rulings (stored, listed and withdrawn). `refusal` is what a ruling gets
/// instead of being stored.
async fn stub_server_answering(refusal: Option<ResponseTemplate>) -> MockServer {
    let server = MockServer::start().await;
    let get = |p: &str| Mock::given(method("GET")).and(path(p.to_string()));
    get("/api/projects/active")
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": "p1", "name": "Acme", "repos": ["me/api"], "client_name": ""
        })))
        .mount(&server)
        .await;
    get("/api/onboard/draft")
        .respond_with(draft_get)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/onboard/draft"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"ok": true})))
        .mount(&server)
        .await;
    get("/api/projects/p1/decisions")
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "decisions": [], "standings": [], "migrated_from_draft": true,
            "latest_run_id": "insp-1"
        })))
        .mount(&server)
        .await;
    get("/api/onboard/source-file")
        .respond_with(source_file)
        .mount(&server)
        .await;
    get("/api/projects/p1/review/export-gate")
        .respond_with(gate_get)
        .mount(&server)
        .await;
    get("/api/projects/p1/standards")
        .respond_with(rulings_get)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/projects/p1/standards"))
        .respond_with(RulingPost(refusal))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(wiremock::matchers::path_regex(
            r"^/api/projects/p1/standards/[^/]+/revoke$",
        ))
        .respond_with(revoke)
        .mount(&server)
        .await;
    server
}

/// The screen over `report`, loaded, with the hub open on the rule.
async fn screen_with_the_hub_open(inspection: Value) -> Mounted {
    set_inspection(&inspection);
    let mut m = Mounted::mount(screen);
    // The Queue draws its pane once the screen has read the project, its decisions and the saved
    // inspection (the records live there).
    m.pump(700).await;
    m.forget();
    let hub = m.context::<crate::cockpit::viewer::ViewerHubOpen>();
    m.vdom.in_runtime(|| {
        let mut sig = hub.0;
        sig.set(Some(RuleHubRequest {
            repo: "me/api".into(),
            rule_id: "ARCH-PAR-1".into(),
        }));
    });
    m.until("the hub shows the rule", |h| h.contains("rule-hub-modal"))
        .await;
    m
}

/// [`screen_with_the_hub_open`] on a server that already holds these rulings.
async fn screen_with_the_hub_open_after(inspection: Value, rulings: Vec<Value>) -> Mounted {
    set_inspection(&inspection.clone());
    *RULINGS.lock().expect("rulings") = rulings;
    let mut m = Mounted::mount(screen);
    m.pump(700).await;
    m.forget();
    let hub = m.context::<crate::cockpit::viewer::ViewerHubOpen>();
    m.vdom.in_runtime(|| {
        let mut sig = hub.0;
        sig.set(Some(RuleHubRequest {
            repo: "me/api".into(),
            rule_id: "ARCH-PAR-1".into(),
        }));
    });
    m.until("the hub shows the rule", |h| h.contains("rule-hub-modal"))
        .await;
    m
}

async fn posts(server: &MockServer, route: &str) -> Vec<Value> {
    server
        .received_requests()
        .await
        .unwrap_or_default()
        .iter()
        .filter(|r| r.method.as_str() == "POST" && r.url.path() == route)
        .map(|r| serde_json::from_slice(&r.body).unwrap_or(Value::Null))
        .collect()
}

// ── Test 22: every place the hub lists opens the code viewer at its path and line ─────────────

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn each_place_the_hub_lists_opens_the_code_viewer_at_its_path_and_line() {
    let server = stub_server().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut m = screen_with_the_hub_open(report_json()).await;

    // The three places of the record: one that conforms, one that follows the rule's default and
    // one the finder reported.
    let wanted = [("src/s.ts", 7), ("src/p.ts", 3), ("src/f.ts", 9)];
    let mut drawn = m.marked("data-place=");
    drawn.sort();
    let mut expected: Vec<String> = wanted
        .iter()
        .map(|(p, l)| format!("data-place={p}:{l}"))
        .collect();
    expected.sort();
    assert_eq!(
        drawn,
        expected,
        "every place is an open control: {}",
        m.html()
    );
    for (path, line) in wanted {
        m.click(&format!("data-place={path}:{line}"));
        let html = m
            .until("the viewer shows the file", |h| {
                h.contains("cv-panel") && h.contains(&format!("line {line} of {path}"))
            })
            .await;
        // The viewer is over the hub: the hub is still drawn under it.
        assert!(html.contains("rule-hub-modal"), "{html}");
        let asked: Vec<HashMap<String, String>> = server
            .received_requests()
            .await
            .unwrap_or_default()
            .iter()
            .filter(|r| r.url.path() == "/api/onboard/source-file")
            .map(|r| {
                r.url
                    .query_pairs()
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect()
            })
            .collect();
        let last = asked.last().expect("the viewer asked for the file");
        assert_eq!(last.get("path").map(String::as_str), Some(path));
        assert_eq!(
            last.get("around").map(String::as_str),
            Some(line.to_string().as_str())
        );
        assert_eq!(last.get("repo").map(String::as_str), Some("me/api"));
        assert_eq!(
            last.get("sha").map(String::as_str),
            Some(SHA),
            "the inspected commit"
        );
        assert_eq!(last.get("project").map(String::as_str), Some("p1"));
        // Escape closes the viewer; the hub is as it was.
        m.escape("camerata-code-viewer");
        let html = m
            .until("the viewer closes", |h| !h.contains("cv-panel"))
            .await;
        assert!(html.contains("rule-hub-modal"), "{html}");
    }
}

// ── Tests 23 and 24: the controls post the ruling and the screen reads the review again ──────

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn accept_posts_the_ruling_and_the_screen_reads_the_review_again() {
    let server = stub_server().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut m = screen_with_the_hub_open(report_json()).await;
    let refresh = m.context::<crate::cockpit::tree::ShellRefresh>();
    let before = m.vdom.in_runtime(|| *refresh.0.peek());

    m.click("data-control=accept");
    let html = m
        .until("the hub closes", |h| !h.contains("rule-hub-modal"))
        .await;
    let sent = posts(&server, "/api/projects/p1/standards").await;
    assert_eq!(
        sent,
        vec![json!({
            "repo": "me/api", "rule_id": "ARCH-PAR-1",
            "choice": {"accept": {"option_id": "seq"}}, "reason": ""
        })],
        "{html}"
    );
    let after = m.vdom.in_runtime(|| *refresh.0.peek());
    assert_eq!(
        after,
        before + 1,
        "the review is read again (the Queue follows it)"
    );
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn choosing_another_option_posts_that_option() {
    let server = stub_server().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut m = screen_with_the_hub_open(report_json()).await;
    m.pick("data-control=other-option", "par");
    m.until("the hub closes", |h| !h.contains("rule-hub-modal"))
        .await;
    let sent = posts(&server, "/api/projects/p1/standards").await;
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0]["choice"], json!({"accept": {"option_id": "par"}}));
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn leaving_it_to_the_client_replaces_leave_as_reported_and_posts_the_choice() {
    let server = stub_server().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut m = screen_with_the_hub_open(report_json()).await;
    let html = m.html();
    assert!(
        html.contains("No recommendation, leave it to the client"),
        "{html}"
    );
    assert!(
        html.contains(
            "The report lists the options and the places that follow each, with none suggested."
        ),
        "{html}"
    );
    assert!(!html.contains("Leave as reported"), "{html}");
    m.click("data-control=leave");
    m.until("the hub closes", |h| !h.contains("rule-hub-modal"))
        .await;
    let sent = posts(&server, "/api/projects/p1/standards").await;
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0]["choice"], json!("leave_to_client"));
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn withdraw_posts_the_revoke_of_the_live_ruling() {
    let server = stub_server().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    // The server holds the reviewer's ruling (a record never does): the hub reads it from there.
    let mut m = screen_with_the_hub_open_after(
        report_json(),
        vec![ruling_json(
            "std-000001",
            "me/api",
            "ARCH-PAR-1",
            &json!({"accept": {"option_id": "seq"}}),
        )],
    )
    .await;
    m.click("data-control=withdraw");
    m.until("the hub closes", |h| !h.contains("rule-hub-modal"))
        .await;
    assert_eq!(
        posts(&server, "/api/projects/p1/standards/std-000001/revoke")
            .await
            .len(),
        1
    );
}

/// #1713: a new choice names the one the hub showed. When another window made another choice since,
/// the server refuses it, and the screen says why and reads the choice in force.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_choice_made_over_one_from_another_window_is_said_and_read_again() {
    let why = camerata_api_types::decisions::RULING_CHANGED_MESSAGE;
    let refusal = json!({ "code": "ruling_changed", "message": why });
    let refusal = ResponseTemplate::new(409).set_body_json(refusal);
    let server = stub_server_answering(Some(refusal)).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let seq = json!({"accept": {"option_id": "seq"}});
    let shown = ruling_json("std-000001", "me/api", "ARCH-PAR-1", &seq);
    let mut m = screen_with_the_hub_open_after(report_json(), vec![shown]).await;
    let refresh = m.context::<crate::cockpit::tree::ShellRefresh>();
    let before = m.vdom.in_runtime(|| *refresh.0.peek());
    m.click("data-control=leave");
    m.pump(400).await;
    let sent = posts(&server, "/api/projects/p1/standards").await;
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0]["seen_ruling"], "std-000001");
    let toasts = m.context::<Signal<Vec<crate::toast::Toast>>>();
    assert!(m
        .vdom
        .in_runtime(|| toasts.peek().iter().any(|t| t.message == why)));
    assert!(m.vdom.in_runtime(|| *refresh.0.peek()) > before);
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_refused_ruling_says_why_keeps_the_hub_open_and_does_not_refresh() {
    let server = stub_server_answering(Some(ResponseTemplate::new(422).set_body_json(json!({
        "code": "unknown_option", "message": "That option is not one of the rule's options."
    }))))
    .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut m = screen_with_the_hub_open(report_json()).await;
    let refresh = m.context::<crate::cockpit::tree::ShellRefresh>();
    let before = m.vdom.in_runtime(|| *refresh.0.peek());
    m.click("data-control=accept");
    m.pump(400).await;
    assert_eq!(posts(&server, "/api/projects/p1/standards").await.len(), 1);
    let toasts = m.context::<Signal<Vec<crate::toast::Toast>>>();
    let said: Vec<String> = m
        .vdom
        .in_runtime(|| toasts.peek().iter().map(|t| t.message.clone()).collect());
    assert!(
        said.contains(&"That option is not one of the rule's options.".to_string()),
        "the refusal is said: {said:?}"
    );
    assert!(m.html().contains("rule-hub-modal"), "the hub stays open");
    assert_eq!(
        m.vdom.in_runtime(|| *refresh.0.peek()),
        before,
        "nothing to refresh"
    );
}

/// A row can carry a rule the inspection recorded nothing under (a reviewer moved the row to it).
/// The press said nothing and left the page as if the hub were open.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_rule_with_nothing_to_show_is_said_and_the_hub_is_not_left_open() {
    let server = stub_server().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    set_inspection(&report_json());
    let mut m = Mounted::mount(screen);
    m.pump(700).await;
    let hub = m.context::<crate::cockpit::viewer::ViewerHubOpen>();
    m.vdom.in_runtime(|| {
        let mut sig = hub.0;
        sig.set(Some(RuleHubRequest {
            repo: "me/api".into(),
            rule_id: "NOT-IN-IT-1".into(),
        }));
    });
    m.pump(300).await;
    let toasts = m.context::<Signal<Vec<crate::toast::Toast>>>();
    let said: Vec<String> = m
        .vdom
        .in_runtime(|| toasts.peek().iter().map(|t| t.message.clone()).collect());
    assert!(
        said.contains(&"The inspection recorded nothing under NOT-IN-IT-1 in me/api.".to_string()),
        "{said:?}"
    );
    assert!(m.vdom.in_runtime(|| hub.0.peek().is_none()));
}

// ── Test 26: Rule alternatives posts a ruling, and shows no rescan bar for such a rule ───────

fn alt_rule() -> ProposedRuleView {
    serde_json::from_value(json!({
        "id": "ARCH-PAR-1", "title": "Independent awaits", "kind": "semantic",
        "options": [
            {"id": "par", "label": "Run in parallel", "directive": "d1", "why": ""},
            {"id": "seq", "label": "Sequential", "directive": "d2", "why": ""}
        ]
    }))
    .expect("a rule with two options")
}

thread_local! {
    static WITH_RECORD: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
    /// A second repo that has its own record of the same rule.
    static SECOND_REPO: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn alternatives() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    use_context_provider(|| Signal::new(HashMap::<String, String>::new()));
    use_context_provider(|| crate::cockpit::tree::ShellRefresh(Signal::new(0u32)));
    let audit = use_signal(|| Option::<ScanReportView>::None);
    let recommendations: HashMap<String, RuleRecommendationView> = HashMap::from([(
        "ARCH-PAR-1".to_string(),
        RuleRecommendationView {
            recommended_option_id: "par".into(),
            // The row's recommendation is the first repo's, not the last one scanned.
            repo: if SECOND_REPO.with(std::cell::Cell::get) {
                "me/api".into()
            } else {
                String::new()
            },
            ..RuleRecommendationView::default()
        },
    )]);
    let mut conventions = if WITH_RECORD.with(std::cell::Cell::get) {
        vec![record(PlaceStatus::FollowsRuleDefault)]
    } else {
        Vec::new()
    };
    let mut repos = vec!["me/api".to_string()];
    if SECOND_REPO.with(std::cell::Cell::get) {
        let mut web = record(PlaceStatus::FollowsRuleDefault);
        web.repo = "me/web".into();
        conventions.push(web);
        repos.push("me/web".to_string());
    }
    rsx! {
        RuleOptionsHost {
            project_id: "p1".to_string(),
            proposed_rules: vec![alt_rule()],
            findings: Vec::<FindingView>::new(),
            repos,
            recommendations,
            audit,
            conventions,
            RuleOptionsView {}
        }
    }
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn rule_alternatives_posts_a_ruling_and_shows_no_rescan_bar_for_a_rule_with_a_record() {
    let server = stub_server().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    WITH_RECORD.with(|w| w.set(true));
    let mut m = Mounted::mount(alternatives);
    m.pump(100).await;
    let html = m.html();
    assert!(
        html.contains("Observed in the code"),
        "the badge says where it came from: {html}"
    );
    assert!(!html.contains("AI recommended"), "{html}");
    let refresh = m.context::<crate::cockpit::tree::ShellRefresh>();
    let before = m.vdom.in_runtime(|| *refresh.0.peek());
    m.pick("data-rule=ARCH-PAR-1", "par");
    m.pump(300).await;
    let sent = posts(&server, "/api/projects/p1/standards").await;
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0]["rule_id"], "ARCH-PAR-1");
    assert_eq!(sent[0]["choice"], json!({"accept": {"option_id": "par"}}));
    let html = m.html();
    assert!(
        !html.contains("rec-sticky-bar") && !html.contains("Re-run inspection"),
        "{html}"
    );
    assert_eq!(m.vdom.in_runtime(|| *refresh.0.peek()), before + 1);
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn rule_alternatives_without_a_record_still_stages_a_rescan() {
    let server = stub_server().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    WITH_RECORD.with(|w| w.set(false));
    let mut m = Mounted::mount(alternatives);
    m.pump(100).await;
    m.pick("data-rule=ARCH-PAR-1", "seq");
    m.pump(200).await;
    let html = m.html();
    assert!(
        html.contains("rec-sticky-bar") && html.contains("Re-run inspection for 1 changed rule"),
        "{html}"
    );
    assert!(posts(&server, "/api/projects/p1/standards")
        .await
        .is_empty());
    WITH_RECORD.with(|w| w.set(true));
}

/// Review item 12 (round 2, item 8): with two repos that both have a record of the rule, a pick
/// rules on the repo the row's recommendation is for, and the row names it.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn rule_alternatives_with_two_repos_rules_on_the_repo_of_the_row() {
    let server = stub_server().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    WITH_RECORD.with(|w| w.set(true));
    SECOND_REPO.with(|w| w.set(true));
    let mut m = Mounted::mount(alternatives);
    m.pump(100).await;
    m.pick("data-rule=ARCH-PAR-1", "par");
    m.pump(300).await;
    SECOND_REPO.with(|w| w.set(false));
    let sent = posts(&server, "/api/projects/p1/standards").await;
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0]["repo"], "me/api", "{sent:?}");
    assert!(
        m.html().contains("(me/api)"),
        "the row names its repo: {}",
        m.html()
    );
}

// ── Tests 23 and 24 on a split: the No convention panel and the export line ───────────────────

/// A rule split between two options: no standard, a proposal, two options of two places each.
fn split_record() -> RuleConvention {
    let mut c = record(PlaceStatus::NoStandard);
    c.observed_option_id = None;
    c.standard = StandardState {
        proposal: Some(camerata_api_types::audit::Proposal {
            option_id: "par".into(),
            basis: camerata_api_types::audit::ProposalBasis::RuleDefault,
        }),
        ..StandardState::default()
    };
    c.options[0].count = Some(2);
    c.options[1].count = Some(2);
    c.finder_rows = Vec::new();
    c
}

fn split_report_json() -> Value {
    json!({
        "repos": ["me/api"], "files_scanned": 1, "proposed_rules": [],
        "gated": false, "run_id": "insp-1",
        "provenance": { "audited_refs": [{ "repo": "me/api", "sha": SHA }] },
        "findings": [{
            "repo": "me/api", "path": "", "line": 0, "rule_id": "ARCH-PAR-1",
            "severity": "info", "snippet": "", "detail": "Split between two options.",
            "status": "active", "kind": "no_convention",
            "observed_options": [
                {"option_id": "par", "label": "Run in parallel", "sites": 2},
                {"option_id": "seq", "label": "Sequential", "sites": 2}
            ]
        }],
        "conventions": [serde_json::to_value(split_record()).expect("json")],
    })
}

const SPLIT_LINE: &str = "1 split rule needs a decision: ARCH-PAR-1";

async fn no_convention_panel(server: &MockServer) -> (Mounted, camerata_test_env::EnvGuard) {
    let env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    set_inspection(&split_report_json());
    let mut m = Mounted::mount(screen);
    m.pump(700).await;
    m.click("data-kind=No convention");
    m.until("the split is held and listed", |h| {
        h.contains(SPLIT_LINE) && h.contains("No choice yet")
    })
    .await;
    (m, env)
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn an_untouched_split_reads_no_choice_yet_and_claims_nothing_was_recorded() {
    let server = stub_server().await;
    let (m, _env) = no_convention_panel(&server).await;
    let html = m.html();
    assert!(
        html.contains("This rule needs a decision before a client package can be exported."),
        "{html}"
    );
    assert!(
        !html.contains("Left to the client"),
        "an untouched row must not claim a decision: {html}"
    );
    assert!(posts(&server, "/api/projects/p1/standards")
        .await
        .is_empty());
}

/// #1624: the refused export has a door to the list where a split rule is decided, and going there
/// is the same as pressing its button: one list, and that button is on.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_refused_export_has_a_door_to_the_split_rules() {
    let server = stub_server().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    set_inspection(&split_report_json());
    let mut m = Mounted::mount(screen);
    let html = m
        .until("the export is refused", |h| h.contains(SPLIT_LINE))
        .await;
    assert!(!html.contains("No choice yet"), "it opens on Queue: {html}");
    m.click(&format!(
        "data-control={}",
        crate::cockpit::export_gate::OPEN_SPLIT_RULES
    ));
    let html = m
        .until("the split rules", |h| h.contains("No choice yet"))
        .await;
    assert_eq!(html.matches("kind-tab active").count(), 1, "{html}");
    assert!(!html.contains("review-shell"), "one list only: {html}");
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn leaving_a_split_to_the_client_posts_it_and_the_export_line_clears() {
    let server = stub_server().await;
    let (mut m, _env) = no_convention_panel(&server).await;
    m.click("data-control=leave");
    let html = m
        .until("the line clears", |h| !h.contains(SPLIT_LINE))
        .await;
    let sent = posts(&server, "/api/projects/p1/standards").await;
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0]["choice"], json!("leave_to_client"));
    assert_eq!(sent[0]["repo"], "me/api");
    assert!(html.contains("Left to the client"), "{html}");
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn accepting_an_option_on_a_split_posts_it_and_the_row_and_line_follow() {
    let server = stub_server().await;
    let (mut m, _env) = no_convention_panel(&server).await;
    m.pick("data-control=accept", "seq");
    let html = m
        .until("the line clears", |h| !h.contains(SPLIT_LINE))
        .await;
    let sent = posts(&server, "/api/projects/p1/standards").await;
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0]["choice"], json!({"accept": {"option_id": "seq"}}));
    assert!(html.contains("Accepted: Sequential"), "{html}");
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn withdrawing_a_ruling_on_a_split_returns_it_to_no_choice_yet() {
    let server = stub_server().await;
    let (mut m, _env) = no_convention_panel(&server).await;
    m.pick("data-control=accept", "seq");
    m.until("the ruling shows with its withdraw", |h| {
        h.contains("Accepted: Sequential") && h.contains("Withdraw")
    })
    .await;
    m.click("data-control=withdraw");
    let html = m
        .until("it is a split with no choice again", |h| {
            h.contains("No choice yet") && h.contains(SPLIT_LINE)
        })
        .await;
    assert_eq!(
        posts(&server, "/api/projects/p1/standards/std-000001/revoke")
            .await
            .len(),
        1,
        "{html}"
    );
}

// ── Test 23, the whole of it: accept on a split, and the table shows the departures ──────

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn accepting_on_a_split_posts_the_ruling_and_the_table_shows_the_departures() {
    use crate::cockpit::review_stub;
    let server = stub_server().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    // The rows as the inspection held them until the ruling is stored, then with the departure
    // the ruling made.
    review_stub::serve(&server, || {
        let place = |key: &str, path: &str, rule: &str| {
            json!({ "repo": "me/api", "path": path, "line": 11, "rule_id": rule, "kind": "defect",
                    "severity": "medium", "snippet": "s", "detail": "d", "site_key": key })
        };
        let mut found = vec![place("a-row", "src/a-row.ts", "R-A")];
        if !RULINGS.lock().expect("rulings").is_empty() {
            found.push(place(
                "departure-key",
                "src/departed-place.ts",
                "ARCH-PAR-1",
            ));
        }
        review_stub::rows(&found, &[])
    })
    .await;
    set_inspection(&split_report_json());
    let mut m = Mounted::mount(screen);
    m.until("the table", |h| review_stub::under(h, "all") == Some(1))
        .await;
    // The hub on the split, and Accept.
    m.forget();
    let hub = m.context::<crate::cockpit::viewer::ViewerHubOpen>();
    m.vdom.in_runtime(|| {
        let mut sig = hub.0;
        sig.set(Some(RuleHubRequest {
            repo: "me/api".into(),
            rule_id: "ARCH-PAR-1".into(),
        }));
    });
    m.until("the hub shows the split", |h| h.contains("rule-hub-modal"))
        .await;
    m.click("data-control=accept");
    m.until("the table has the departure", |h| {
        review_stub::under(h, "all") == Some(2)
    })
    .await;
    let sent = posts(&server, "/api/projects/p1/standards").await;
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0]["choice"], json!({"accept": {"option_id": "par"}}));
    review_stub::go_to(&m.vdom, "departure-key", "ARCH-PAR-1");
    let html = m
        .until("the departure in the pane", |h| {
            h.contains("src/departed-place.ts:11")
        })
        .await;
    assert!(
        !html.contains("split rule needs a decision"),
        "the line no longer says the rule needs a decision: {html}"
    );
}

// ── Round 2 item 2: a reload keeps the ruling; item 1: the records are the inspection's ───────

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn after_a_reload_a_ruled_split_shows_its_ruling_with_withdraw() {
    let server = stub_server().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    set_inspection(&split_report_json());
    let mut first = Mounted::mount(screen);
    first.pump(700).await;
    first.click("data-kind=No convention");
    first
        .until("the split is untouched", |h| h.contains("No choice yet"))
        .await;
    first.pick("data-control=accept", "seq");
    first
        .until("the ruling shows", |h| h.contains("Accepted: Sequential"))
        .await;
    drop(first);
    // The screen is built again from what the server holds (the draft and the rulings).
    let mut again = Mounted::mount(screen);
    again.pump(700).await;
    again.click("data-kind=No convention");
    let html = again
        .until("the ruling is shown after the reload", |h| {
            h.contains("Accepted: Sequential") && h.contains("Withdraw")
        })
        .await;
    assert!(!html.contains("No choice yet"), "{html}");
    assert!(
        !html.contains("This rule needs a decision before a client package can be exported."),
        "{html}"
    );
    // And the hub shows it too.
    let hub = again.context::<crate::cockpit::viewer::ViewerHubOpen>();
    again.vdom.in_runtime(|| {
        let mut sig = hub.0;
        sig.set(Some(RuleHubRequest {
            repo: "me/api".into(),
            rule_id: "ARCH-PAR-1".into(),
        }));
    });
    let html = again
        .until("the hub shows the rule", |h| h.contains("rule-hub-modal"))
        .await;
    assert!(html.contains("set by you"), "{html}");
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_split_row_with_no_record_is_read_only_and_claims_no_choice() {
    let server = stub_server().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut report = split_report_json();
    report["conventions"] = json!([]);
    set_inspection(&report);
    let mut m = Mounted::mount(screen);
    m.pump(700).await;
    m.click("data-kind=No convention");
    let html = m
        .until("the row is listed", |h| {
            h.contains("cannot be ruled on here")
        })
        .await;
    assert!(
        !html.contains("adopt-pick") && !html.contains("No recommendation, leave it to the client"),
        "no control and no claim of a choice: {html}"
    );
    assert!(!html.contains("Left to the client"), "{html}");
}

/// Round 3 item 2: a new inspection in the same mounted screen has its own rulings; the ruling of
/// the first is not shown on the second.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_new_inspection_in_the_same_screen_does_not_show_the_old_ruling() {
    let server = stub_server().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    set_inspection(&split_report_json());
    *RULINGS.lock().expect("rulings") = vec![ruling_json(
        "std-000001",
        "me/api",
        "ARCH-PAR-1",
        &json!({"accept": {"option_id": "seq"}}),
    )];
    let mut m = Mounted::mount(screen);
    m.pump(700).await;
    m.click("data-kind=No convention");
    m.until("the first inspection's ruling shows", |h| {
        h.contains("Accepted: Sequential")
    })
    .await;
    // A second inspection replaces it, and the server holds no ruling for it.
    RULINGS.lock().expect("rulings").clear();
    let mut second = split_report_json();
    second["run_id"] = json!("insp-2");
    let second: ScanReportView = serde_json::from_value(second).expect("the inspection");
    let audit = m.context::<InspectionSignal>();
    m.vdom.in_runtime(|| {
        let mut sig = audit.0;
        sig.set(Some(second));
    });
    let html = m
        .until("the old ruling is gone", |h| h.contains("No choice yet"))
        .await;
    assert!(!html.contains("Accepted: Sequential"), "{html}");
}

/// Round 3 item 4: when the rulings cannot be read, the panel says so and does not claim "No choice
/// yet".
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn when_the_rulings_cannot_be_read_the_panel_says_so_and_claims_no_choice() {
    let server = stub_server().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    set_inspection(&split_report_json());
    RULINGS_DOWN.store(true, std::sync::atomic::Ordering::SeqCst);
    let mut m = Mounted::mount(screen);
    m.pump(700).await;
    m.click("data-kind=No convention");
    let html = m
        .until("the panel says it could not read", |h| {
            h.contains("Rulings could not be read. Reload to try again.")
        })
        .await;
    RULINGS_DOWN.store(false, std::sync::atomic::Ordering::SeqCst);
    assert!(
        !html.contains("No choice yet")
            && !html.contains("needs a decision before a client package"),
        "{html}"
    );
}
