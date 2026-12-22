//! B.2 acceptance. The props-only view is rendered (SSR) in each state, and the real
//! `FindingsTable` with `StackRoot` and `ViewerRoot` is mounted and driven by real `keydown`,
//! `input` and `click` events dispatched to the element ids the VirtualDom reports, against
//! a fake server that counts the batch requests it receives.

use super::*;

use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use camerata_ui_core::order_preset::OrderPreset;
use camerata_ui_core::triage::{TechDebtBucket, TriageModel};
use dioxus::dioxus_core::{ElementId, Mutation, Mutations};
use dioxus::html::{
    Code, Key, Location, Modifiers, SerializedFocusData, SerializedFormData,
    SerializedKeyboardData, SerializedMouseData,
};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

use super::super::palette::{PaletteRoot, PaletteSlot};
use super::super::scan::FindingsTable;
use super::super::scan::RuleHubRequest;
use super::super::viewer::ViewerHubOpen;
use super::super::viewer::{ViewerRoot, ViewerSlot, FOCUS_LOG, VIEWER_ID};

const SHA: &str = "0123456789abcdef0123456789abcdef01234567";

/// A medium row: a group action decides it. A major row (critical or high) needs a decision of its
/// own (#1133), which `a_toolbar_batch_over_critical_rows_decides_none_and_says_why` covers.
pub(super) fn deviation(line: usize) -> FindingView {
    serde_json::from_value(serde_json::json!({
        "repo": "me/api", "path": "src/a.rs", "line": line, "rule_id": "API-1",
        "severity": "medium", "snippet": format!("code at {line}"), "detail": "d",
        "status": "active", "kind": "deviation", "deviating_sites": 3,
        "assessed_sites": 40, "convention_label": "URI versioning"
    }))
    .expect("fixture")
}

/// A medium row, for the same reason as [`deviation`].
pub(super) fn defect(line: usize) -> FindingView {
    serde_json::from_value(serde_json::json!({
        "repo": "me/api", "path": "src/a.rs", "line": line, "rule_id": "SQL-1",
        "severity": "medium", "snippet": format!("code at {line}"), "detail": "d",
        "status": "active", "kind": "defect"
    }))
    .expect("fixture")
}

pub(super) fn deviations(n: usize) -> Vec<FindingView> {
    (1..=n).map(deviation).collect()
}

// ── The view, props only ────────────────────────────────────────────────────────────

fn window(line: usize) -> PaneContext {
    PaneContext {
        start_line: line - 1,
        violation_line: line,
        lines: vec!["above".into(), format!("code at {line}"), "below".into()],
    }
}

pub(super) fn card(line: usize, checked: bool, window: Option<PaneContext>) -> StackCardView {
    StackCardView {
        key: format!("k{line}"),
        location: format!("src/a.rs:{line}"),
        severity_class: "high".into(),
        severity: "high".into(),
        status: "Unresolved".into(),
        status_title: String::new(),
        checked,
        focused: line == 10,
        snippet: format!("stored {line}"),
        window,
        ask: crate::cockpit::ask::AskTarget::default(),
    }
}

#[component]
fn ViewHarness(
    cards: Vec<StackCardView>,
    prompt: Option<ToolbarReasonPrompt>,
    page_note: Option<String>,
    code_note: Option<String>,
    paged: bool,
    focus: StackFocus,
) -> Element {
    let undo_entry = use_signal(|| Option::<UndoEntry>::None);
    let now_ms = use_signal(|| 0u64);
    rsx! {
        StackView {
            label: "API-1",
            summary: "2 cards on screen, 1 checked",
            page_note,
            code_note,
            paged,
            cards,
            focus,
            prompt,
            undo_entry,
            now_ms,
            on_key: Callback::new(|_: (String, KeyMods)| {}),
            on_toggle: Callback::new(|_: usize| {}),
            on_focus_card: Callback::new(|_: usize| {}),
            on_open: Callback::new(|_: usize| {}),
            on_dispose: Callback::new(|_: TriageState| {}),
            on_page: Callback::new(|_: FocusMove| {}),
            on_close: Callback::new(|()| {}),
            on_undo: Callback::new(|()| {}),
            on_reason: Callback::new(|_: String| {}),
            on_commit: Callback::new(|()| {}),
            on_cancel: Callback::new(|()| {}),
        }
    }
}

pub(super) fn render_view(
    cards: Vec<StackCardView>,
    prompt: Option<ToolbarReasonPrompt>,
    page_note: Option<String>,
    code_note: Option<String>,
    paged: bool,
) -> String {
    let focus = if prompt.is_some() {
        StackFocus::ReasonPrompt
    } else {
        StackFocus::Cards
    };
    let mut vdom = VirtualDom::new_with_props(
        ViewHarness,
        ViewHarnessProps {
            cards,
            prompt,
            page_note,
            code_note,
            paged,
            focus,
        },
    );
    vdom.rebuild_in_place();
    dioxus_ssr::render(&vdom)
}

#[test]
fn a_card_shows_location_dot_status_checkbox_and_the_code_with_the_violation_marked() {
    let html = render_view(
        vec![card(10, true, Some(window(10))), card(20, false, None)],
        None,
        None,
        None,
        false,
    );
    assert!(html.contains("src/a.rs:10") && html.contains("src/a.rs:20"));
    assert!(html.contains("sk-dot cv-sev-high"), "{html}");
    assert!(html.contains("aria-checked=\"true\""));
    assert!(html.contains("aria-checked=\"false\""));
    assert!(html.contains("Unresolved"));
    // Card one has its window: three lines, only the violation line highlighted.
    assert!(html.contains("data-stack-context=\"ok\""));
    assert!(html.contains("above") && html.contains("below"));
    assert_eq!(html.matches("finding-ctx-line-hit").count(), 1, "{html}");
    // Card two has none: the stored snippet, and nothing is invented.
    assert!(html.contains("stored 20"));
    assert!(
        !html.contains("stored 10"),
        "a card with code does not repeat the snippet"
    );
    assert_eq!(html.matches("sk-card-sel").count(), 1, "one focused card");
}

#[test]
fn the_prompt_names_the_count_and_the_page_and_code_notes_show_when_given() {
    let prompt = ToolbarReasonPrompt {
        state: TriageState::FalsePositive,
        rows: deviations(2),
    };
    let html = render_view(
        vec![card(10, true, None)],
        Some(prompt),
        Some("Showing cards 1 to 200 of 312.".into()),
        context_note(CodeLoad::Done { shown: 0, total: 5 }),
        true,
    );
    assert!(html.contains("2 findings (required)"), "{html}");
    assert!(html.contains("Showing cards 1 to 200 of 312."));
    assert!(html.contains("Next page") && html.contains("Previous page"));
    assert!(html.contains("stored line only"));
    assert!(
        !html.contains("cv-keys armed"),
        "the keys are off under the prompt: {html}"
    );
    let plain = render_view(vec![card(10, true, None)], None, None, None, false);
    assert!(!plain.contains("Next page"), "no page buttons for one page");
    assert!(plain.contains("cv-keys armed"));
}

#[test]
fn the_notes_are_honest_and_carry_no_em_dash() {
    assert_eq!(
        context_note(CodeLoad::Pending),
        None,
        "nothing to say while loading"
    );
    assert_eq!(
        context_note(CodeLoad::Done {
            shown: 30,
            total: 30
        }),
        None,
        "all have code"
    );
    let some = context_note(CodeLoad::Done {
        shown: 25,
        total: 30,
    })
    .unwrap();
    assert!(some.starts_with("5 of 30 cards"), "{some}");
    let none = context_note(CodeLoad::Done {
        shown: 0,
        total: 30,
    })
    .unwrap();
    assert!(none.contains("these 30 findings"), "{none}");
    // A server that never answered is not "could not be read at the inspected commit".
    let failed = context_note(CodeLoad::Failed).unwrap();
    assert!(failed.contains("did not answer"), "{failed}");
    assert!(!failed.contains("inspected commit"), "{failed}");
    for text in [
        some,
        none,
        failed,
        key_strip(),
        NONE_CHECKED_NOTE.to_string(),
        super::super::viewer::GONE_PROBLEM.to_string(),
    ] {
        assert!(!text.contains('\u{2014}'), "{text}");
    }
}

#[test]
fn card_views_give_code_only_to_cards_that_have_a_window_and_show_decisions() {
    let rows = deviations(3);
    let stack = StackState::new("API-1", rows.clone(), None);
    let mut dispositions = HashMap::new();
    dispositions.insert(
        finding_key(&rows[1]),
        Disposition {
            state: TriageState::FalsePositive,
            reason: "parser misread".into(),
            bucket: TechDebtBucket::Later,
        },
    );
    let mut windows = HashMap::new();
    windows.insert(finding_key(&rows[0]), window(1));
    let cards = card_views(&stack, &dispositions, &windows);
    assert_eq!(cards.len(), 3);
    assert!(cards[0].window.is_some() && cards[1].window.is_none());
    assert!(cards[0].checked && !cards[1].checked && cards[2].checked);
    assert_eq!(cards[1].status, "False positive");
    assert_eq!(cards[1].status_title, "parser misread");
    assert_eq!(
        cards[0].status_title, "",
        "only a reasoned decision has a reason"
    );
    assert!(cards[0].focused && !cards[1].focused);
    assert_eq!(cards[0].location, "src/a.rs:1");
}

#[test]
fn origin_focus_ids_name_the_pane_and_the_bar_button() {
    assert_eq!(
        origin_focus_id(StackOrigin::Pane),
        super::super::scan::DETAIL_PANE_ID
    );
    assert_eq!(origin_focus_id(StackOrigin::BulkBar(2)), bar_door_id(2));
    assert_ne!(bar_door_id(0), bar_door_id(1));
}

// ── The mounted stack ───────────────────────────────────────────────────────────────

#[derive(Clone, Copy)]
pub(super) struct Probe {
    pub(super) dispositions: Signal<HashMap<String, Disposition>>,
    pub(super) toasts: Signal<Vec<crate::toast::Toast>>,
    /// The finding the full-detail dialog is open on (the results root hosts the dialog).
    pub(super) detail: Signal<Option<FindingView>>,
    /// The Rule Hub request the results root would be showing.
    pub(super) hub: Signal<Option<RuleHubRequest>>,
    /// Where the Queue registers the palette (the review bridge routes the chord through it).
    pub(super) palette: PaletteSlot,
    /// The release gate's shared rows, when the harness provides them (see `GATE_MODE`).
    pub(super) held: Option<super::super::export_gate::HeldRows>,
}

/// How the harness provides the release gate to the table.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum GateMode {
    /// A gate that has been read.
    Loaded,
    /// A provider whose gate has not been read, or whose read failed.
    NotLoaded,
    /// No provider at all.
    Absent,
}

thread_local! {
    static GATE_MODE: std::cell::Cell<GateMode> = const { std::cell::Cell::new(GateMode::Loaded) };
    /// The gate the harness starts its provider with.
    static GATE: RefCell<camerata_api_types::review_view::ExportGateView> =
        RefCell::new(camerata_api_types::review_view::ExportGateView::default());
    static PROBE: RefCell<Option<Probe>> = const { RefCell::new(None) };
    static ROWS: RefCell<Vec<FindingView>> = const { RefCell::new(Vec::new()) };
    static PRESET: std::cell::Cell<OrderPreset> =
        const { std::cell::Cell::new(OrderPreset::Curated) };
    static VIEW: std::cell::Cell<TriageState> =
        const { std::cell::Cell::new(TriageState::Unresolved) };
    static INITIAL: RefCell<HashMap<String, Disposition>> = RefCell::new(HashMap::new());
    /// The review timer the harness mounts the table with (step 7a).
    static REVIEW: RefCell<Option<super::super::review::ReviewHandle>> =
        const { RefCell::new(None) };
    /// How many times the strip's Review time button's callback was called (the command
    /// palette's stats entry calls the same one).
    pub(super) static STATS_OPENED: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    /// Whether the harness wraps the table in the rule options source (the Option popover and
    /// the Rule options view need it), and a deviation rule with two options plus a clean one.
    pub(super) static WITH_OPTIONS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Show the Rule options view in place of the Queue (needs `WITH_OPTIONS`).
    pub(super) static SHOW_RULE_OPTIONS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The Rule Hub requests the Queue raised (`on_open_hub`), as `(repo, rule id)`.
    pub(super) static HUB_REQUESTS: RefCell<Vec<(String, String)>> = const { RefCell::new(Vec::new()) };
}

pub(super) fn review() -> super::super::review::ReviewHandle {
    REVIEW.with(|r| r.borrow().clone().expect("the harness stored its timer"))
}

fn app() -> Element {
    let review = super::super::review::use_review_handle();
    REVIEW.with(|r| *r.borrow_mut() = Some(review.clone()));
    use_context_provider(|| review.clone());
    let toasts = use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    let detail = use_context_provider(|| Signal::new(None::<FindingView>));
    use_context_provider(|| Signal::new(ViewerCache::new()));
    use_context_provider(|| ViewerSlot(Signal::new(None)));
    use_context_provider(|| StackSlot(Signal::new(None)));
    let palette = use_context_provider(|| PaletteSlot(Signal::new(None)));
    let hub = Signal::new(None::<RuleHubRequest>);
    use_context_provider(|| ViewerHubOpen(hub));
    // The release gate the table reads before any group action.
    let held = match GATE_MODE.with(std::cell::Cell::get) {
        GateMode::Absent => None,
        mode => Some(use_context_provider(move || {
            let held = super::super::export_gate::HeldRows::new();
            let mut gate = held.gate;
            gate.set(GATE.with(|g| g.borrow().clone()));
            let mut read = held.read;
            read.set(match mode {
                GateMode::Loaded => super::super::export_gate::GateRead::Read,
                _ => super::super::export_gate::GateRead::Reading,
            });
            held
        })),
    };
    let dispositions = use_signal(|| INITIAL.with(|i| i.borrow().clone()));
    let order_preset = use_signal(|| PRESET.with(std::cell::Cell::get));
    PROBE.with(|p| {
        *p.borrow_mut() = Some(Probe {
            dispositions,
            toasts,
            detail,
            hub,
            palette,
            held,
        })
    });
    let findings = ROWS.with(|r| r.borrow().clone());
    let mut shas = HashMap::new();
    shas.insert("me/api".to_string(), SHA.to_string());
    // What the results view hands the table: the tally over every Queue row.
    let counts = TriageModel {
        dispositions: dispositions.read().clone(),
        triage_view: VIEW.with(std::cell::Cell::get),
    }
    .counts(&findings);
    use_context_provider(|| Signal::new(HashMap::<String, String>::new()));
    let audit = use_signal(|| None::<super::super::scan::ScanReportView>);
    let table = rsx! {
        FindingsTable {
            counts: Some(counts),
            findings: findings.clone(),
            repos: vec!["me/api".to_string()],
            descriptions: HashMap::new(),
            dispositions,
            order_preset,
            triage_view: VIEW.with(std::cell::Cell::get),
            audited_shas: shas,
            review: Some(review),
            on_open_stats: Callback::new(|()| STATS_OPENED.with(|n| n.set(n.get() + 1))),
            on_open_hub: Callback::new(|req: RuleHubRequest| {
                HUB_REQUESTS.with(|r| r.borrow_mut().push((req.repo, req.rule_id)));
            }),
        }
    };
    let rule = |id: &str, title: &str| -> camerata_ui_core::rules::ProposedRuleView {
        serde_json::from_value(serde_json::json!({
            "id": id, "title": title, "kind": "semantic",
            "options": [
                {"id": "versioned", "label": "URI-versioned endpoints", "directive": "d", "why": ""},
                {"id": "header", "label": "Header-versioned", "directive": "d", "why": ""},
            ],
        }))
        .expect("rule fixture")
    };
    let recommendation = || super::super::scan::RuleRecommendationView {
        repo: String::new(),
        recommended_option_id: "versioned".to_string(),
        recommendation_reasoning: "Most endpoints already do.".to_string(),
        hallucinated: false,
        operator_chosen: false,
        evidence: None,
        applicable: true,
    };
    rsx! {
        if WITH_OPTIONS.with(std::cell::Cell::get) {
            super::super::scan::RuleOptionsHost {
                project_id: "p".to_string(),
                proposed_rules: vec![rule("API-1", "Version the API"), rule("CLEAN-1", "A rule nothing violates")],
                findings: findings.clone(),
                repos: vec!["me/api".to_string()],
                recommendations: HashMap::from([
                    ("API-1".to_string(), recommendation()),
                    ("CLEAN-1".to_string(), recommendation()),
                ]),
                audit,
                if SHOW_RULE_OPTIONS.with(std::cell::Cell::get) {
                    super::super::scan::RuleOptionsView {}
                } else {
                    {table}
                }
                // The Rule options view's button, beside where the Queue's view buttons are.
                super::super::scan::RuleOptionsTab {
                    active: false,
                    on_click: Callback::new(|()| {}),
                }
            }
        } else {
            {table}
        }
        StackRoot {}
        ViewerRoot {}
        PaletteRoot {}
    }
}

/// The batch endpoint, faked: answers every item `ok` with the line and one either side, or
/// every item with a refusal status.
struct Answerer {
    status: &'static str,
}

impl Respond for Answerer {
    fn respond(&self, req: &Request) -> ResponseTemplate {
        if self.status == "garbage" {
            // The server answers, but not with anything the client can read: no answer.
            return ResponseTemplate::new(200).set_body_string("not json");
        }
        let body: serde_json::Value = serde_json::from_slice(&req.body).unwrap();
        let items: Vec<serde_json::Value> = body["items"]
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
            .map(|(index, item)| {
                let line = item["line"].as_u64().unwrap();
                let mut a = serde_json::json!({
                    "status": self.status, "index": index, "key": item["key"],
                    "repo": item["repo"], "path": item["path"], "line": line,
                });
                if self.status == "ok" {
                    a["source"] = "git".into();
                    // The server clips the window to the file: line 1 has nothing above it.
                    let code = format!("code at {line}");
                    a["violation_line"] = line.into();
                    if line == 1 {
                        a["start_line"] = 1.into();
                        a["lines"] = serde_json::json!([code, "below"]);
                    } else {
                        a["start_line"] = (line - 1).into();
                        a["lines"] = serde_json::json!(["above", code, "below"]);
                    }
                    a["matches_snippet"] = true.into();
                }
                a
            })
            .collect();
        ResponseTemplate::new(200).set_body_json(serde_json::json!({ "items": items }))
    }
}

async fn serve(status: &'static str) -> MockServer {
    super::super::pane_context::send_requests_here();
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/onboard/finding-context/batch"))
        .respond_with(Answerer { status })
        .mount(&server)
        .await;
    // The code viewer, opened from a card.
    let lines: Vec<serde_json::Value> = (1..=60)
        .map(|n| serde_json::json!([[null, format!("file line {n}")]]))
        .collect();
    Mock::given(method("GET"))
        .and(path("/api/onboard/source-file"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "status": "ok", "source": "git", "commit": SHA, "head_differs": false,
            "language": "rust", "total_lines": 60,
            "window": {"from": 1, "to": 60, "total_lines": 60},
            "highlight": "ok", "classes": [], "block": null, "lines": lines,
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/onboard/finding-context"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(serde_json::json!({"status": "file_missing"})),
        )
        .mount(&server)
        .await;
    server
}

/// The batch POST bodies the fake server received.
pub(super) async fn batches(server: &MockServer) -> Vec<serde_json::Value> {
    server
        .received_requests()
        .await
        .unwrap_or_default()
        .iter()
        .filter(|q| q.method.as_str() == "POST" && q.url.path().ends_with("/batch"))
        .map(|q| serde_json::from_slice(&q.body).unwrap())
        .collect()
}

/// Listeners and element ids the VirtualDom has reported so far.
#[derive(Default)]
pub(super) struct Seen {
    listeners: Vec<(String, ElementId)>,
    ids: HashMap<String, ElementId>,
    /// Each row's selection checkbox: the first `checked` attribute after the row's index.
    boxes: HashMap<usize, ElementId>,
    /// The elements given a `style` after each row's `data-chorale-index`: the row's cells.
    row_styles: HashMap<usize, Vec<ElementId>>,
    current_row: Option<usize>,
}

impl Seen {
    fn take(&mut self, m: &Mutations) {
        for e in &m.edits {
            match e {
                Mutation::NewEventListener { name, id } => {
                    self.listeners.push((name.clone(), *id));
                }
                Mutation::SetAttribute {
                    name: "checked",
                    id,
                    ..
                } => {
                    if let Some(row) = self.current_row {
                        self.boxes.entry(row).or_insert(*id);
                    }
                }
                Mutation::SetAttribute {
                    name: "data-chorale-index",
                    value: dioxus::dioxus_core::AttributeValue::Text(text),
                    ..
                } => {
                    self.current_row = text.parse().ok();
                }
                Mutation::SetAttribute {
                    name: "style", id, ..
                } => {
                    if let Some(row) = self.current_row {
                        self.row_styles.entry(row).or_default().push(*id);
                    }
                }
                Mutation::SetAttribute {
                    name: "id",
                    value: dioxus::dioxus_core::AttributeValue::Text(text),
                    id,
                    ..
                } => {
                    self.ids.insert(text.clone(), *id);
                }
                _ => {}
            }
        }
    }
    pub(super) fn mark(&self) -> usize {
        self.listeners.len()
    }
    /// A cell of table row `row` that has a click listener (what chorale's row click is).
    pub(super) fn row_cell(&self, row: usize) -> ElementId {
        self.row_styles
            .get(&row)
            .into_iter()
            .flatten()
            .copied()
            .find(|id| self.listeners.iter().any(|(n, l)| n == "click" && l == id))
            .unwrap_or_else(|| panic!("no clickable cell in row {row}"))
    }
    /// The selection checkbox of table row `row`.
    pub(super) fn row_box(&self, row: usize) -> ElementId {
        self.boxes[&row]
    }
    /// The first listener `name` registered after `mark`.
    pub(super) fn first_after(&self, mark: usize, name: &str) -> ElementId {
        self.listeners[mark..]
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, id)| *id)
            .unwrap_or_else(|| panic!("no new {name} listener"))
    }
    pub(super) fn element(&self, dom_id: &str) -> ElementId {
        *self
            .ids
            .get(dom_id)
            .unwrap_or_else(|| panic!("no element with id {dom_id}: {:?}", self.ids.keys()))
    }
}

pub(super) async fn settle(vdom: &mut VirtualDom, seen: &mut Seen) {
    for _ in 0..12 {
        let _ = tokio::time::timeout(Duration::from_millis(30), vdom.wait_for_work()).await;
        seen.take(&vdom.render_immediate_to_vec());
    }
}

pub(super) fn send(vdom: &VirtualDom, name: &str, id: ElementId, data: Box<dyn Any>) {
    let platform: Rc<dyn Any> = Rc::new(dioxus::html::PlatformEventData::new(data));
    vdom.runtime()
        .handle_event(name, dioxus::dioxus_core::Event::new(platform, true), id);
}

pub(super) fn key(vdom: &VirtualDom, id: ElementId, pressed: &str) {
    let named = match pressed {
        "Enter" => Key::Enter,
        "Escape" => Key::Escape,
        "ArrowDown" => Key::ArrowDown,
        "ArrowUp" => Key::ArrowUp,
        "Tab" => Key::Tab,
        other => Key::Character(other.to_string()),
    };
    let data = SerializedKeyboardData::new(
        named,
        Code::Unidentified,
        Location::Standard,
        false,
        Modifiers::empty(),
        false,
    );
    send(vdom, "keydown", id, Box::new(data));
}

pub(super) fn click(vdom: &VirtualDom, id: ElementId) {
    send(vdom, "click", id, Box::new(SerializedMouseData::default()));
}

pub(super) fn typed(vdom: &VirtualDom, id: ElementId, text: &str) {
    send(
        vdom,
        "input",
        id,
        Box::new(SerializedFormData::new(text.to_string(), Vec::new())),
    );
}

/// Mount the Queue over `rows` (with the stack and viewer roots), against a fake server.
pub(super) async fn mount(
    rows: Vec<FindingView>,
    preset: OrderPreset,
    status: &'static str,
) -> (VirtualDom, Seen, MockServer, camerata_test_env::EnvGuard) {
    GATE_MODE.with(|m| m.set(GateMode::Loaded));
    GATE.with(|g| *g.borrow_mut() = Default::default());
    mount_in(
        rows,
        preset,
        status,
        TriageState::Unresolved,
        HashMap::new(),
    )
    .await
}

/// `mount` with the release gate the table reads before a group action: its mode and rows.
pub(super) async fn mount_gated(
    rows: Vec<FindingView>,
    mode: GateMode,
    gate: camerata_api_types::review_view::ExportGateView,
) -> (VirtualDom, Seen, MockServer, camerata_test_env::EnvGuard) {
    GATE_MODE.with(|m| m.set(mode));
    GATE.with(|g| *g.borrow_mut() = gate);
    mount_in(
        rows,
        OrderPreset::CriticalFirst,
        "ok",
        TriageState::Unresolved,
        HashMap::new(),
    )
    .await
}

/// A row stored at medium: only the gate can say it needs a decision of its own.
pub(super) fn medium(line: usize) -> FindingView {
    let mut f = defect(line);
    f.severity = "medium".to_string();
    f
}

pub(super) fn gate_needing(
    rows: &[&FindingView],
) -> camerata_api_types::review_view::ExportGateView {
    camerata_api_types::review_view::ExportGateView {
        needs_own_decision: rows.iter().map(|f| finding_key(f)).collect(),
        ..Default::default()
    }
}

/// `mount`, showing the triage table `view` over rows that already carry `initial`.
pub(super) async fn mount_in(
    rows: Vec<FindingView>,
    preset: OrderPreset,
    status: &'static str,
    view: TriageState,
    initial: HashMap<String, Disposition>,
) -> (VirtualDom, Seen, MockServer, camerata_test_env::EnvGuard) {
    VIEW.with(|v| v.set(view));
    INITIAL.with(|i| *i.borrow_mut() = initial);
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    let server = serve(status).await;
    let env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    ROWS.with(|r| *r.borrow_mut() = rows);
    PRESET.with(|p| p.set(preset));
    FOCUS_LOG.with(|l| l.borrow_mut().clear());
    let mut vdom = VirtualDom::new(app);
    let mut seen = Seen::default();
    seen.take(&vdom.rebuild_to_vec());
    settle(&mut vdom, &mut seen).await;
    (vdom, seen, server, env)
}

pub(super) fn html(vdom: &VirtualDom) -> String {
    dioxus_ssr::render(vdom)
}

pub(super) fn probe() -> Probe {
    PROBE.with(|p| p.borrow().expect("the harness stored its probe"))
}

pub(super) fn state_count(want: TriageState) -> usize {
    probe()
        .dispositions
        .peek()
        .values()
        .filter(|d| d.state == want)
        .count()
}

pub(super) fn last_focus() -> Option<String> {
    FOCUS_LOG.with(|l| l.borrow().last().cloned())
}

/// Open the stack from the first group's bulk-bar button; returns the panel's key target.
pub(super) async fn open_from_bar(vdom: &mut VirtualDom, seen: &mut Seen) -> ElementId {
    let before = seen.mark();
    click(vdom, seen.element(&bar_door_id(0)));
    settle(vdom, seen).await;
    seen.first_after(before, "keydown")
}

pub(super) fn checked_cards(page: &str) -> usize {
    page.matches("data-checked=\"true\"").count()
}

/// B.2 check 1: opening a 30-row group issues ONE batch request carrying all 30 items, and
/// renders 30 cards with the code around each line, the violation line highlighted, and every
/// undecided card checked.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn opening_a_30_row_group_makes_one_batch_request_and_30_checked_cards() {
    let (mut vdom, mut seen, server, _env) =
        mount(deviations(30), OrderPreset::Curated, "ok").await;
    let page = html(&vdom);
    assert!(
        page.contains("Review stacked"),
        "the bulk bar's door: {page}"
    );
    assert!(!page.contains("sk-panel"), "closed until asked for");

    open_from_bar(&mut vdom, &mut seen).await;
    let page = html(&vdom);
    assert_eq!(
        page.matches("data-stack-context=\"ok\"").count(),
        30,
        "{page}"
    );
    assert_eq!(page.matches("finding-ctx-line-hit").count(), 30);
    assert_eq!(checked_cards(&page), 30, "every undecided card is checked");
    assert!(page.contains("30 cards on screen, 30 checked"));
    assert!(page.contains("src/a.rs:1") && page.contains("src/a.rs:30"));
    assert!(page.contains("above") && page.contains("below"));

    let posted = batches(&server).await;
    assert_eq!(posted.len(), 1, "ONE batch request per group open");
    let items = posted[0]["items"].as_array().unwrap();
    assert_eq!(items.len(), 30);
    assert_eq!(items[0]["sha"], SHA, "read at the inspected commit");
    assert_eq!(
        items[0]["expect"], "code at 1",
        "with the stored line to match"
    );
}

/// B.2 check 2: Space unchecks a card; C confirms exactly the checked cards; the undo names
/// the count; the unchecked card stays Unresolved.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn space_unchecks_c_confirms_the_checked_ones_and_the_undo_names_the_count() {
    let (mut vdom, mut seen, _server, _env) =
        mount(deviations(30), OrderPreset::Curated, "ok").await;
    let panel = open_from_bar(&mut vdom, &mut seen).await;

    key(&vdom, panel, " ");
    settle(&mut vdom, &mut seen).await;
    let page = html(&vdom);
    assert_eq!(checked_cards(&page), 29, "Space unchecked the focused card");
    assert!(page.contains("30 cards on screen, 29 checked"));
    assert_eq!(
        state_count(TriageState::Confirmed),
        0,
        "nothing decided yet"
    );

    key(&vdom, panel, "c");
    settle(&mut vdom, &mut seen).await;
    assert_eq!(state_count(TriageState::Confirmed), 29);
    assert_eq!(
        probe().dispositions.peek().get(&finding_key(&deviation(1))),
        None,
        "the unchecked card stays Unresolved"
    );
    let page = html(&vdom);
    assert!(
        page.contains("Confirmed 29 findings."),
        "the undo names the count: {page}"
    );
    assert!(page.contains("sk-panel"), "the stack stays open");
    assert_eq!(
        page.matches(">Confirmed<").count(),
        29,
        "decided cards update in place: {page}"
    );
    assert_eq!(page.matches(">Unresolved<").count(), 1);
    assert_eq!(
        checked_cards(&page),
        0,
        "decided cards, and the one left out, are unchecked"
    );
    assert_eq!(probe().toasts.peek().len(), 0, "no refusal toast");
}

/// The undo is the Queue's own: one action puts every card back, and they read checked again.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_undo_returns_every_card_to_unresolved_and_checked() {
    let (mut vdom, mut seen, _server, _env) =
        mount(deviations(6), OrderPreset::Curated, "ok").await;
    let panel = open_from_bar(&mut vdom, &mut seen).await;
    key(&vdom, panel, "c");
    settle(&mut vdom, &mut seen).await;
    assert_eq!(state_count(TriageState::Confirmed), 6);
    assert!(html(&vdom).contains("Confirmed 6 findings."));
    assert_eq!(checked_cards(&html(&vdom)), 0);

    // The stack's own Undo button (the pane has one too, so it is found by id).
    click(&vdom, seen.element(STACK_UNDO_ID));
    settle(&mut vdom, &mut seen).await;
    assert!(
        probe().dispositions.peek().is_empty(),
        "absence is restored as absence"
    );
    let page = html(&vdom);
    assert_eq!(page.matches(">Unresolved<").count(), 6, "{page}");
    assert_eq!(checked_cards(&page), 6, "and they read checked again");
    let undone = probe()
        .toasts
        .peek()
        .iter()
        .find(|t| t.message.contains("6 finding(s) put back"))
        .map(|t| t.message.clone())
        .expect("the undo is said");
    assert!(
        !undone.contains('\u{2014}'),
        "no em-dash in user text: {undone}"
    );
}

/// B.2 check 3: F with two cards checked opens ONE prompt naming the count; a blank reason is
/// refused and nothing is written; Enter with a reason marks both false positive with it.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn f_with_two_checked_asks_one_reason_blank_is_refused_enter_marks_both() {
    let (mut vdom, mut seen, _server, _env) =
        mount(deviations(2), OrderPreset::Curated, "ok").await;
    let panel = open_from_bar(&mut vdom, &mut seen).await;
    assert_eq!(checked_cards(&html(&vdom)), 2);

    let mark = seen.mark();
    key(&vdom, panel, "f");
    settle(&mut vdom, &mut seen).await;
    let page = html(&vdom);
    assert_eq!(
        page.matches("queue-reason-prompt").count(),
        1,
        "one prompt: {page}"
    );
    assert!(page.contains("False positive") && page.contains("2 findings (required)"));
    assert!(
        !page.contains("cv-keys armed"),
        "the keys are off while the prompt owns them"
    );
    assert_eq!(state_count(TriageState::FalsePositive), 0);

    // A blank reason is refused: the prompt stays open and nothing is written.
    let field = seen.first_after(mark, "keydown");
    key(&vdom, field, "Enter");
    settle(&mut vdom, &mut seen).await;
    assert!(
        html(&vdom).contains("queue-reason-prompt"),
        "the prompt stays open"
    );
    assert_eq!(
        state_count(TriageState::FalsePositive),
        0,
        "nothing written"
    );
    assert!(
        probe().toasts.peek().iter().any(|t| t
            .message
            .contains("A reason is required to move 2 findings")),
        "the refusal is said, with the count: {:?}",
        probe()
            .toasts
            .peek()
            .iter()
            .map(|t| t.message.clone())
            .collect::<Vec<_>>()
    );

    // A reason, then Enter: both cards, that reason.
    typed(
        &vdom,
        seen.first_after(mark, "input"),
        "the parser misread both",
    );
    settle(&mut vdom, &mut seen).await;
    key(&vdom, field, "Enter");
    settle(&mut vdom, &mut seen).await;
    assert_eq!(state_count(TriageState::FalsePositive), 2);
    for d in probe().dispositions.peek().values() {
        assert_eq!(d.reason, "the parser misread both");
    }
    let page = html(&vdom);
    assert!(!page.contains("queue-reason-prompt"), "the prompt closed");
    assert!(
        page.contains("Marked 2 findings as False positive."),
        "{page}"
    );
    assert_eq!(last_focus(), Some(STACK_ID.to_string()));
}

/// `I` is the same door with the other reason-carrying disposition; `T` needs no reason, and
/// a decision key with nothing checked says so instead of doing nothing silently.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn i_asks_one_reason_and_t_saves_the_checked_cards_as_tech_debt() {
    let (mut vdom, mut seen, _server, _env) =
        mount(deviations(3), OrderPreset::Curated, "ok").await;
    let panel = open_from_bar(&mut vdom, &mut seen).await;
    key(&vdom, panel, " "); // uncheck the first
    let mark = seen.mark();
    key(&vdom, panel, "i");
    settle(&mut vdom, &mut seen).await;
    let page = html(&vdom);
    assert!(page.contains("Ignored") && page.contains("2 findings (required)"));
    typed(
        &vdom,
        seen.first_after(mark, "input"),
        "test fixture, not shipped",
    );
    settle(&mut vdom, &mut seen).await;
    key(&vdom, seen.first_after(mark, "keydown"), "Enter");
    settle(&mut vdom, &mut seen).await;
    assert_eq!(state_count(TriageState::Ignored), 2);

    // Nothing is checked now.
    key(&vdom, panel, "t");
    settle(&mut vdom, &mut seen).await;
    assert_eq!(state_count(TriageState::TechDebt), 0);
    assert!(probe()
        .toasts
        .peek()
        .iter()
        .any(|t| t.message == NONE_CHECKED_NOTE));
    // Check the one left and T saves it.
    key(&vdom, panel, " ");
    key(&vdom, panel, "t");
    settle(&mut vdom, &mut seen).await;
    assert_eq!(state_count(TriageState::TechDebt), 1);
}

/// B.2 check 4: Enter on a card opens the viewer at that finding; Esc returns to the stack
/// with the same card focused, and the keyboard goes back to the stack.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn enter_opens_the_viewer_on_the_card_and_escape_returns_to_the_same_card() {
    let (mut vdom, mut seen, _server, _env) =
        mount(deviations(5), OrderPreset::Curated, "ok").await;
    let panel = open_from_bar(&mut vdom, &mut seen).await;
    key(&vdom, panel, "j");
    key(&vdom, panel, "j");
    settle(&mut vdom, &mut seen).await;
    let focused_card = |page: &str| {
        let at = page.find("sk-card sk-card-sel").expect("a focused card");
        let rest = &page[at..];
        let marker = "data-finding-key=\"";
        let k = rest.find(marker).unwrap() + marker.len();
        rest[k..k + rest[k..].find('"').unwrap()].to_string()
    };
    let before = focused_card(&html(&vdom));
    assert_eq!(
        before,
        dom_key(&finding_key(&deviation(3))),
        "J J is the third card"
    );

    key(&vdom, panel, "Enter");
    settle(&mut vdom, &mut seen).await;
    let page = html(&vdom);
    assert!(
        page.contains("file line 3") && page.contains("cv-line-hit"),
        "the viewer is open on the file: {page}"
    );
    assert!(
        page.matches(&format!("data-finding-key=\"{before}\""))
            .count()
            >= 2,
        "the viewer is on that finding"
    );

    // Esc in the viewer: it closes, the stack is still there on the same card.
    key(&vdom, seen.element(VIEWER_ID), "Escape");
    settle(&mut vdom, &mut seen).await;
    let page = html(&vdom);
    assert!(!page.contains("file line 3"), "the viewer closed: {page}");
    assert!(page.contains("sk-panel"));
    assert_eq!(focused_card(&page), before, "the same card is focused");
    assert_eq!(
        last_focus(),
        Some(STACK_ID.to_string()),
        "the keyboard went back to the stack"
    );
}

/// A card whose row has been decided has left the table: Enter says so rather than opening
/// the viewer on nothing.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn enter_on_a_decided_card_says_it_cannot_be_opened() {
    let (mut vdom, mut seen, _server, _env) =
        mount(deviations(2), OrderPreset::Curated, "ok").await;
    let panel = open_from_bar(&mut vdom, &mut seen).await;
    key(&vdom, panel, "c");
    settle(&mut vdom, &mut seen).await;
    key(&vdom, panel, "Enter");
    settle(&mut vdom, &mut seen).await;
    assert!(!html(&vdom).contains("file line"));
    // One wording table: only a finding that has left the table is told how to get it back.
    assert!(probe()
        .toasts
        .peek()
        .iter()
        .any(|t| t.message == super::super::viewer::GONE_PROBLEM));
}

/// A group whose batch answer is a refusal shows the stored snippets only, and says so.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_refused_batch_leaves_snippets_only_and_the_cards_still_work() {
    let (mut vdom, mut seen, server, _env) =
        mount(deviations(4), OrderPreset::Curated, "commit_unavailable").await;
    let panel = open_from_bar(&mut vdom, &mut seen).await;
    let page = html(&vdom);
    assert_eq!(page.matches("sk-snippet").count(), 4, "{page}");
    assert!(!page.contains("data-stack-context"), "no code is invented");
    assert!(page.contains("code at 1"), "the stored line");
    assert!(
        page.contains("stored line only"),
        "and the curator is told: {page}"
    );
    assert_eq!(batches(&server).await.len(), 1);
    // Deciding does not depend on the code.
    key(&vdom, panel, "c");
    settle(&mut vdom, &mut seen).await;
    assert_eq!(state_count(TriageState::Confirmed), 4);
}

/// A group of more than 200 pages, says so, makes one request per page (200 items, then the
/// rest), and the keys act on the page on screen.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_group_over_200_pages_and_says_so() {
    let (mut vdom, mut seen, server, _env) =
        mount(deviations(212), OrderPreset::Curated, "ok").await;
    let panel = open_from_bar(&mut vdom, &mut seen).await;
    let page = html(&vdom);
    assert!(page.contains("Showing cards 1 to 200 of 212"), "{page}");
    assert_eq!(checked_cards(&page), 200);
    assert_eq!(page.matches("data-stack-context=\"ok\"").count(), 200);
    let posted = batches(&server).await;
    assert_eq!(posted.len(), 1);
    assert_eq!(
        posted[0]["items"].as_array().unwrap().len(),
        200,
        "the endpoint's cap"
    );

    // C acts on the page on screen only.
    key(&vdom, panel, "c");
    settle(&mut vdom, &mut seen).await;
    assert_eq!(state_count(TriageState::Confirmed), 200);
    assert!(html(&vdom).contains("Confirmed 200 findings."));

    // The next page: its 12 cards, one more request of 12 items.
    key(&vdom, panel, ">");
    settle(&mut vdom, &mut seen).await;
    let page = html(&vdom);
    assert!(page.contains("Showing cards 201 to 212 of 212"), "{page}");
    assert_eq!(checked_cards(&page), 12);
    let posted = batches(&server).await;
    assert_eq!(posted.len(), 2, "one request per page");
    assert_eq!(posted[1]["items"].as_array().unwrap().len(), 12);
    // And back: no second request for a page already asked for.
    key(&vdom, panel, "<");
    settle(&mut vdom, &mut seen).await;
    assert_eq!(batches(&server).await.len(), 2);
}

/// The pane's `B` opens the stack on the focused row's group, and Esc gives the keyboard back
/// to the pane.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn b_in_the_pane_opens_the_stack_and_escape_returns_focus_to_the_pane() {
    let mut rows = vec![defect(7), defect(8)];
    rows.push(deviation(1));
    let (mut vdom, mut seen, _server, _env) = mount(rows, OrderPreset::CriticalFirst, "ok").await;
    let pane = seen.element(super::super::scan::DETAIL_PANE_ID);
    // The pane holds focus: what the DOM reports on `focusin`.
    send(
        &vdom,
        "focusin",
        pane,
        Box::new(SerializedFocusData::default()),
    );
    settle(&mut vdom, &mut seen).await;
    let page = html(&vdom);
    assert!(
        page.contains("pane-stack"),
        "the pane offers its door: {page}"
    );

    let before = seen.mark();
    key(&vdom, pane, "b");
    settle(&mut vdom, &mut seen).await;
    let page = html(&vdom);
    assert!(page.contains("sk-panel"), "B opened the stack: {page}");
    assert!(
        page.contains("data-stack-label=\"SQL-1\""),
        "on the focused row's group"
    );
    assert_eq!(page.matches("sk-card-sel").count(), 1);
    assert!(
        page.contains("2 cards on screen, 2 checked"),
        "a defect group of two: {page}"
    );
    let panel = seen.first_after(before, "keydown");

    key(&vdom, panel, "Escape");
    settle(&mut vdom, &mut seen).await;
    let page = html(&vdom);
    assert!(!page.contains("sk-panel"), "Esc closed it");
    assert_eq!(
        last_focus(),
        Some(super::super::scan::DETAIL_PANE_ID.to_string()),
        "the keyboard is back on the pane"
    );
}

/// Opened from the bulk bar, Esc gives the keyboard back to the button that opened it.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn escape_returns_the_keyboard_to_the_bulk_bar_button() {
    let (mut vdom, mut seen, _server, _env) =
        mount(deviations(3), OrderPreset::Curated, "ok").await;
    let panel = open_from_bar(&mut vdom, &mut seen).await;
    key(&vdom, panel, "Escape");
    settle(&mut vdom, &mut seen).await;
    assert!(!html(&vdom).contains("sk-panel"));
    assert_eq!(last_focus(), Some(bar_door_id(0)));
}

/// The panel can still hear a press that bubbles up from the reason field; it must not act
/// on it: C is not a confirm while a reason is typed, and Esc does not close the stack under
/// the prompt.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_keys_do_nothing_while_the_prompt_owns_the_keyboard() {
    let (mut vdom, mut seen, _server, _env) =
        mount(deviations(2), OrderPreset::Curated, "ok").await;
    let panel = open_from_bar(&mut vdom, &mut seen).await;
    key(&vdom, panel, "f");
    settle(&mut vdom, &mut seen).await;
    key(&vdom, panel, "c");
    key(&vdom, panel, "Escape");
    settle(&mut vdom, &mut seen).await;
    assert_eq!(state_count(TriageState::Confirmed), 0);
    assert!(
        html(&vdom).contains("sk-panel"),
        "Esc did not close the stack under a prompt"
    );
}

/// The checked rows leave the Queue's table (the burn-down gesture, as every other bulk
/// decision does), and ONE undo puts them all back on screen, not merely in the map.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn deciding_the_cards_removes_their_rows_from_the_table_and_undo_restores_them() {
    let rows: Vec<FindingView> = (1..=4).map(defect).collect();
    let (mut vdom, mut seen, _server, _env) = mount(rows, OrderPreset::CriticalFirst, "ok").await;
    let table_rows = |vdom: &VirtualDom| html(vdom).matches("data-chorale-index=\"").count();
    assert_eq!(table_rows(&vdom), 4, "the flat list shows its four rows");

    let pane = seen.element(super::super::scan::DETAIL_PANE_ID);
    send(
        &vdom,
        "focusin",
        pane,
        Box::new(SerializedFocusData::default()),
    );
    let before = seen.mark();
    key(&vdom, pane, "b");
    settle(&mut vdom, &mut seen).await;
    let panel = seen.first_after(before, "keydown");
    key(&vdom, panel, " "); // leave the first card alone
    key(&vdom, panel, "c");
    settle(&mut vdom, &mut seen).await;
    assert_eq!(state_count(TriageState::Confirmed), 3);
    assert_eq!(
        table_rows(&vdom),
        1,
        "three rows left the table, one stayed"
    );

    click(&vdom, seen.element(STACK_UNDO_ID));
    settle(&mut vdom, &mut seen).await;
    assert!(probe().dispositions.peek().is_empty());
    assert_eq!(
        table_rows(&vdom),
        4,
        "one undo put all three back on screen"
    );
}

// ── H1: the mouse doors obey the same gate as the keys ──────────────────────────────

/// With the reason prompt open the heading has promised a number of cards. A click that turns
/// the page, then Enter, must not decide rows the curator is no longer looking at, and a
/// click on "Confirm checked" must not flip the very rows the prompt is about to decide.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_click_on_next_page_under_the_prompt_changes_nothing_and_enter_decides_what_it_named() {
    let (mut vdom, mut seen, server, _env) =
        mount(deviations(212), OrderPreset::Curated, "ok").await;
    let panel = open_from_bar(&mut vdom, &mut seen).await;
    let mark = seen.mark();
    key(&vdom, panel, "f");
    settle(&mut vdom, &mut seen).await;
    assert!(html(&vdom).contains("200 findings (required)"));

    // The page buttons are disabled in the markup...
    let page = html(&vdom);
    assert!(
        page.contains("disabled"),
        "the controls say they are off: {page}"
    );
    // ...and, since a browser's `disabled` is only a hint, the handler refuses too.
    click(&vdom, seen.element(STACK_NEXT_ID));
    settle(&mut vdom, &mut seen).await;
    let page = html(&vdom);
    assert!(
        page.contains("Showing cards 1 to 200 of 212"),
        "the page did not turn: {page}"
    );
    assert_eq!(batches(&server).await.len(), 1, "and nothing was asked for");
    // The panel's Enter (open the viewer) is refused under the prompt as well.
    key(&vdom, panel, "Enter");
    settle(&mut vdom, &mut seen).await;
    assert!(!html(&vdom).contains("file line"));

    // The prompt still decides exactly the 200 it named, and none of the other 12.
    typed(
        &vdom,
        seen.first_after(mark, "input"),
        "the parser misread these",
    );
    settle(&mut vdom, &mut seen).await;
    key(&vdom, seen.first_after(mark, "keydown"), "Enter");
    settle(&mut vdom, &mut seen).await;
    assert_eq!(state_count(TriageState::FalsePositive), 200);
    assert_eq!(
        probe()
            .dispositions
            .peek()
            .get(&finding_key(&deviation(201))),
        None,
        "a row of the page that was never on screen is untouched"
    );
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_click_on_confirm_checked_under_the_prompt_does_nothing() {
    let (mut vdom, mut seen, _server, _env) =
        mount(deviations(3), OrderPreset::Curated, "ok").await;
    let panel = open_from_bar(&mut vdom, &mut seen).await;
    key(&vdom, panel, "f");
    settle(&mut vdom, &mut seen).await;
    for id in [
        STACK_CONFIRM_ID,
        STACK_DEBT_ID,
        STACK_IGNORE_ID,
        STACK_FP_ID,
    ] {
        click(&vdom, seen.element(id));
    }
    settle(&mut vdom, &mut seen).await;
    assert!(
        probe().dispositions.peek().is_empty(),
        "no button decided anything under the prompt"
    );
    let page = html(&vdom);
    assert_eq!(
        page.matches("queue-reason-prompt").count(),
        1,
        "and the prompt is still the one it was: {page}"
    );
    assert!(
        page.contains("False positive"),
        "still the False positive prompt"
    );
}

/// The card-level mouse doors are shut under the prompt too: a checkbox click does not flip
/// a card the prompt has already counted, and a click on a card does not take the keyboard
/// out of the reason field.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn checkbox_and_card_clicks_under_the_prompt_change_nothing() {
    let (mut vdom, mut seen, _server, _env) =
        mount(deviations(3), OrderPreset::Curated, "ok").await;
    let opened = seen.mark();
    let panel = open_from_bar(&mut vdom, &mut seen).await;
    let after_open = seen.mark();
    key(&vdom, panel, "f");
    settle(&mut vdom, &mut seen).await;
    // The stack's own click listeners (the page, decision, checkbox, card and Code
    // controls), in the order they were created. The first two are the review timer's
    // control and Close, both allowed under the prompt and left alone.
    let cards: Vec<ElementId> = seen.listeners[opened..after_open]
        .iter()
        .filter(|(n, _)| n == "click")
        .skip(2)
        .map(|(_, id)| *id)
        .collect();
    assert!(cards.len() >= 9, "the controls were found: {}", cards.len());
    let focus_before = FOCUS_LOG.with(|l| l.borrow().len());
    for id in cards {
        click(&vdom, id);
    }
    settle(&mut vdom, &mut seen).await;
    let page = html(&vdom);
    assert_eq!(checked_cards(&page), 3, "no checkbox flipped: {page}");
    assert_eq!(
        FOCUS_LOG.with(|l| l.borrow().len()),
        focus_before,
        "and nothing took the focus out of the reason field"
    );
    assert!(!page.contains("file line"), "no viewer opened");
}

// ── L5: the mouse buttons raise the prompt, they do not decide ──────────────────────

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_mouse_buttons_that_need_a_reason_raise_the_prompt_and_confirm_decides() {
    let (mut vdom, mut seen, _server, _env) =
        mount(deviations(3), OrderPreset::Curated, "ok").await;
    open_from_bar(&mut vdom, &mut seen).await;
    for (id, label) in [
        (STACK_FP_ID, "False positive"),
        (STACK_IGNORE_ID, "Ignored"),
    ] {
        click(&vdom, seen.element(id));
        settle(&mut vdom, &mut seen).await;
        let page = html(&vdom);
        assert_eq!(
            page.matches("queue-reason-prompt").count(),
            1,
            "{id}: {page}"
        );
        assert!(page.contains(label) && page.contains("3 findings (required)"));
        assert!(
            probe().dispositions.peek().is_empty(),
            "{id}: raising the prompt decided nothing"
        );
        // Leave the prompt for the next button: Esc in the field cancels it.
        let field = seen
            .listeners
            .iter()
            .rev()
            .find(|(n, _)| n == "keydown")
            .unwrap()
            .1;
        key(&vdom, field, "Escape");
        settle(&mut vdom, &mut seen).await;
        assert!(!html(&vdom).contains("queue-reason-prompt"));
    }
    click(&vdom, seen.element(STACK_CONFIRM_ID));
    settle(&mut vdom, &mut seen).await;
    assert_eq!(
        state_count(TriageState::Confirmed),
        3,
        "Confirm needs no reason"
    );
}
