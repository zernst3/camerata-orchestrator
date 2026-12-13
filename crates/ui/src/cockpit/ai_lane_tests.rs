#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The AI lane's real component (#759): rendered for each state, and mounted over the fixture
//! source to click its controls the way the reviewer does (row, **Copy entry**, **Open**,
//! **Open in viewer**, the view buttons, **Clear filters**). The data is made up: the provider
//! and library are invented names, and the call text holds no prompt.

use std::rc::Rc;

use camerata_api_types::ai_inventory::{
    AiCallSite, AiFinding, AiFindingAtCall, AiLaneView, AiSection, MODEL_LITERAL,
    MODEL_NOT_DETERMINED, NOT_DETERMINED,
};
use camerata_ui::platform::Call;
use camerata_ui::review_io::ReviewApi;
use camerata_ui::review_source::FixtureReviewSource;
use camerata_ui_core::ai_lane::{
    COPIED, INCOMPLETE, LOADING, NO_CALL, NO_FINDING_AT_CALL, NO_MATCH, SAME_ROWS,
};
use camerata_ui_core::tree::export::Door;
use camerata_ui_core::tree::ViewStatus;

use super::*;
use crate::click_harness::{dialog, Mounted};

const REASON: &str = "the model id is a parameter of the function";

fn finding(line: usize) -> AiFindingAtCall {
    AiFindingAtCall {
        rule_id: "AI-APP-NO-BROWSER-PROVIDER-CALLS-1".to_string(),
        rule_title: "Browser code never calls a model provider with the app's key".to_string(),
        severity: "high".to_string(),
        file: "web/src/assistant.ts".to_string(),
        line,
        decision: "Undecided".to_string(),
        key: "acme/portal::web/src/assistant.ts::5::AI-APP-NO-BROWSER-PROVIDER-CALLS-1".to_string(),
        node_id: "node-ai-browser".to_string(),
    }
}

fn call(id: &str, file: &str, line: u32, literal: bool) -> AiCallSite {
    AiCallSite {
        entry_id: id.to_string(),
        repo: "acme/portal".to_string(),
        file: file.to_string(),
        line,
        column: 10,
        function: "suggestReply".to_string(),
        start_line: line - 2,
        end_line: line + 4,
        provider: "acme-llm".to_string(),
        library: "acme-llm-sdk".to_string(),
        operation: "generation".to_string(),
        model: if literal {
            "acme-chat-small-3"
        } else {
            NOT_DETERMINED
        }
        .to_string(),
        model_status: if literal {
            MODEL_LITERAL
        } else {
            MODEL_NOT_DETERMINED
        }
        .to_string(),
        model_note: if literal { "" } else { REASON }.to_string(),
        prompt: NOT_DETERMINED.to_string(),
        prompts_note: "not extracted by this inspection".to_string(),
        inputs_note: "not extracted by this inspection".to_string(),
        outputs_note: "not extracted by this inspection".to_string(),
        runs_as: NOT_DETERMINED.to_string(),
        runs_as_note: "not extracted by this inspection".to_string(),
        tools_note: "not extracted by this inspection".to_string(),
        stores_note: "not extracted by this inspection".to_string(),
        ..AiCallSite::default()
    }
}

/// Two calls: the literal one with a finding at it, the other with its model not determined.
pub(crate) fn lane_data() -> AiLaneView {
    let mut literal = call("call-0001", "web/src/assistant.ts", 6, true);
    literal.findings = vec![finding(5)];
    literal.finding_count = 1;
    let unknown = call("call-0002", "web/src/translate.ts", 7, false);
    AiLaneView {
        run_id: "run-ai-1".to_string(),
        section: AiSection {
            repos: vec!["acme/portal".to_string()],
            call_sites: vec![literal, unknown],
            model_not_determined: 1,
            incomplete: Vec::new(),
        },
        findings: vec![AiFinding {
            finding: finding(5),
            repo: "acme/portal".to_string(),
            entry_id: "call-0001".to_string(),
        }],
    }
}

#[derive(Clone, PartialEq, Props)]
struct Shown {
    status: ViewStatus<AiLaneView>,
}

#[allow(clippy::needless_pass_by_value)]
fn shown(p: Shown) -> Element {
    rsx! { AiLane { status: p.status } }
}

fn html_of(status: ViewStatus<AiLaneView>) -> String {
    crate::test_harness::render_fragment(shown, Shown { status })
}

#[test]
fn the_call_sites_view_mounts_the_one_shared_table_with_its_columns() {
    let html = html_of(ViewStatus::Ready(lane_data()));
    assert_eq!(
        html.matches("<table").count(),
        1,
        "the lane mounts one table and no second one: {html}"
    );
    for header in [
        "Provider",
        "Model",
        "File:line",
        "Function",
        "Prompt",
        "Tools",
        "Stores",
        "Findings",
    ] {
        assert!(html.contains(header), "no {header} column: {html}");
    }
    assert!(
        html.contains(&format!(
            "2 call sites, 1 with the model not determined. {SAME_ROWS}"
        )),
        "{html}"
    );
    assert!(html.contains("web/src/assistant.ts:6"), "{html}");
    assert!(html.contains("web/src/translate.ts:7"), "{html}");
}

#[test]
fn the_view_buttons_are_all_there_and_only_two_are_built() {
    let html = html_of(ViewStatus::Ready(lane_data()));
    for label in [
        "Findings",
        "Call sites",
        "Tools",
        "Vector stores",
        "Framework items",
        "Coverage",
    ] {
        assert!(
            html.contains(&format!(">{label}</button>")),
            "{label}: {html}"
        );
    }
    for slug in ["tools", "vector-stores", "framework-items", "coverage"] {
        let at = html
            .find(&format!("id=\"ai-view-{slug}\""))
            .expect("the button");
        let tag_end = html[at..].find('>').expect("tag end") + at;
        assert!(
            html[at..tag_end].contains("disabled"),
            "{slug} is not built and must be disabled: {html}"
        );
    }
}

#[test]
fn a_not_determined_model_says_so_with_the_reason_on_hover() {
    let html = html_of(ViewStatus::Ready(lane_data()));
    assert!(
        html.contains(&format!("title=\"{REASON}\">not determined</span>")),
        "{html}"
    );
}

#[test]
fn loading_and_failure_have_their_words_and_a_retry() {
    let html = html_of(ViewStatus::Loading);
    assert!(html.contains(LOADING), "{html}");
    let html = html_of(ViewStatus::Failed(
        "This inspection found no AI use.".to_string(),
    ));
    assert!(html.contains("This inspection found no AI use."), "{html}");
    assert!(html.contains("data-control=\"ai-retry\""), "{html}");
    assert!(html.contains(">Retry</button>"), "{html}");
}

#[test]
fn an_ai_library_with_no_call_replaces_the_table_with_the_sentence() {
    let mut data = lane_data();
    data.section.call_sites.clear();
    data.section.model_not_determined = 0;
    let html = html_of(ViewStatus::Ready(data));
    assert!(html.contains(NO_CALL), "{html}");
    assert_eq!(html.matches("<table").count(), 0, "{html}");
}

#[test]
fn an_incomplete_section_has_the_banner_with_each_reason() {
    let mut data = lane_data();
    data.section.incomplete = vec![
        "acme/portal: web/src/deep.ts may hold a model call and was not read (too deeply nested)."
            .to_string(),
    ];
    let html = html_of(ViewStatus::Ready(data));
    assert!(html.contains(INCOMPLETE), "{html}");
    assert!(
        html.contains("web/src/deep.ts may hold a model call and was not read"),
        "{html}"
    );
    let banner = html.find(INCOMPLETE).expect("banner");
    let table = html.find("<table").expect("table");
    assert!(banner < table, "the banner sits above the table: {html}");
}

// ── Mounted and clicked ─────────────────────────────────────────────────────────────────────

/// The door the lane asked for, shown so a test can read it.
#[component]
fn DoorShown() -> Element {
    let door = use_context::<DoorRequest>();
    let text = match door.0.read().clone() {
        Some(Door::Site { key, node_id, .. }) => format!("door-site={key}@{node_id}"),
        Some(_) => "door-other".to_string(),
        None => "door-none".to_string(),
    };
    rsx! { p { "{text}" } }
}

thread_local! {
    static SOURCE: std::cell::RefCell<Option<Rc<FixtureReviewSource>>> = const { std::cell::RefCell::new(None) };
    static START_FILTER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The lane host over the fixture source, with the shell's door and the toasts it uses.
#[allow(non_snake_case)]
fn Harness() -> Element {
    let source = SOURCE.with(|s| s.borrow().clone()).expect("a source");
    use_context_provider(|| ReviewApi {
        reads: source.clone(),
        writes: source.clone(),
    });
    let refresh = use_signal(|| 0u32);
    use_context_provider(|| ShellRefresh(refresh));
    let door = use_signal(|| Option::<Door>::None);
    use_context_provider(|| DoorRequest(door));
    let toasts = use_signal(Vec::<crate::toast::Toast>::new);
    use_context_provider(|| toasts);
    if START_FILTER.with(std::cell::Cell::get) {
        use_context_provider(|| StartFilter("file_line", "no-such-file".to_string()));
    }
    let toast_text: Vec<String> = toasts.read().iter().map(|t| t.message.clone()).collect();
    rsx! {
        AiLaneHost {}
        DoorShown {}
        for t in toast_text {
            p { class: "toast-text", "{t}" }
        }
    }
}

fn mount(data: Option<AiLaneView>, filtered: bool) -> Mounted {
    let source = FixtureReviewSource::base();
    let source = match data {
        Some(d) => source.with_ai(d),
        None => source,
    };
    SOURCE.with(|s| *s.borrow_mut() = Some(Rc::new(source)));
    START_FILTER.with(|f| f.set(filtered));
    let _ = dialog();
    Mounted::mount_app(Harness)
}

#[tokio::test]
async fn a_row_click_opens_the_detail_with_its_facts_and_findings() {
    let mut ui = mount(Some(lane_data()), false);
    ui.until("the table", |h| h.contains("web/src/assistant.ts:6"))
        .await;
    ui.click(&mark::row("call-0001"));
    let html = ui
        .until("the detail", |h| h.contains("data-entry=\"call-0001\""))
        .await;
    assert!(html.contains("acme-llm-sdk"), "the library: {html}");
    assert!(html.contains("Findings at this call (1)"), "{html}");
    assert!(
        html.contains("Browser code never calls a model provider with the app&#39;s key")
            || html.contains("Browser code never calls a model provider with the app's key"),
        "{html}"
    );
    assert!(html.contains("high, Undecided"), "{html}");

    ui.click(&mark::row("call-0002"));
    let html = ui
        .until("the other detail", |h| {
            h.contains("data-entry=\"call-0002\"")
        })
        .await;
    assert!(html.contains(NO_FINDING_AT_CALL), "{html}");
    assert!(
        html.contains(&format!("not determined: {REASON}")),
        "the reason in the pane: {html}"
    );
}

#[tokio::test]
async fn copy_entry_puts_the_entry_on_the_clipboard_and_says_copied() {
    let mut ui = mount(Some(lane_data()), false);
    ui.until("the table", |h| h.contains("web/src/assistant.ts:6"))
        .await;
    ui.click(&mark::row("call-0001"));
    ui.until("the detail", |h| h.contains("data-entry=\"call-0001\""))
        .await;
    ui.click(mark::COPY_ENTRY);
    let html = ui
        .until("the toast", |h| h.contains(&format!(">{COPIED}</p>")))
        .await;
    let copied: Vec<String> = dialog()
        .calls()
        .into_iter()
        .filter_map(|c| match c {
            Call::CopyText { text, .. } if text.contains("Entry: call-0001\n") => Some(text),
            _ => None,
        })
        .collect();
    assert_eq!(copied.len(), 1, "one copy of the entry: {copied:?}\n{html}");
    assert!(
        copied[0].contains("Model: acme-chat-small-3\n"),
        "{}",
        copied[0]
    );
    assert!(
        copied[0].contains("Findings at this call: 1\n"),
        "{}",
        copied[0]
    );
}

#[tokio::test]
async fn open_on_a_finding_asks_the_tree_for_that_site() {
    let mut ui = mount(Some(lane_data()), false);
    ui.until("the table", |h| h.contains("web/src/assistant.ts:6"))
        .await;
    assert!(dioxus_ssr::render(&ui.vdom).contains("door-none"));
    ui.click(&mark::row("call-0001"));
    ui.until("the detail", |h| h.contains("data-entry=\"call-0001\""))
        .await;
    ui.click(mark::OPEN_FINDING);
    ui.until("the door", |h| {
        h.contains(&format!("door-site={}@node-ai-browser", finding(5).key))
    })
    .await;
}

#[tokio::test]
async fn open_in_viewer_opens_the_code_viewer_on_the_call() {
    let mut ui = mount(Some(lane_data()), false);
    ui.until("the table", |h| h.contains("web/src/assistant.ts:6"))
        .await;
    ui.click(&mark::row("call-0001"));
    ui.until("the detail", |h| h.contains("data-entry=\"call-0001\""))
        .await;
    assert!(!dioxus_ssr::render(&ui.vdom).contains("cv-panel"));
    ui.click(mark::OPEN_IN_VIEWER);
    ui.until("the viewer", |h| h.contains("cv-panel")).await;
}

#[tokio::test]
async fn the_findings_view_lists_the_ai_findings_in_the_same_table() {
    let mut ui = mount(Some(lane_data()), false);
    ui.until("the table", |h| h.contains("web/src/assistant.ts:6"))
        .await;
    ui.click(&mark::view("findings"));
    let html = ui
        .until("the findings view", |h| h.contains(">Decision<"))
        .await;
    assert_eq!(html.matches("<table").count(), 1, "{html}");
    assert!(html.contains("web/src/assistant.ts:5"), "{html}");
    assert!(html.contains("call-0001"), "{html}");
}

#[tokio::test]
async fn a_filter_that_hides_every_row_says_so_and_clear_filters_brings_them_back() {
    let mut ui = mount(Some(lane_data()), true);
    let html = ui.until("the empty filter", |h| h.contains(NO_MATCH)).await;
    assert!(!html.contains("web/src/assistant.ts:6"), "{html}");
    ui.click(mark::CLEAR_FILTERS);
    ui.until("the rows back", |h| {
        h.contains("web/src/assistant.ts:6") && !h.contains(NO_MATCH)
    })
    .await;
}

#[tokio::test]
async fn a_run_with_no_ai_use_shows_the_server_refusal_and_retry() {
    let mut ui = mount(None, false);
    let html = ui
        .until("the refusal", |h| h.contains("data-control=\"ai-retry\""))
        .await;
    assert!(html.contains("This inspection found no AI use."), "{html}");
}

#[tokio::test]
async fn no_prompt_text_or_key_is_drawn_anywhere_in_the_lane() {
    let mut data = lane_data();
    // The section has no prompt text and no key by construction; a pane that read the code
    // would bring them in. Mark the place so a leak would show.
    data.section.call_sites[0].prompts_note = "not extracted by this inspection".to_string();
    let mut ui = mount(Some(data), false);
    ui.until("the table", |h| h.contains("web/src/assistant.ts:6"))
        .await;
    ui.click(&mark::row("call-0001"));
    let html = ui
        .until("the detail", |h| h.contains("data-entry=\"call-0001\""))
        .await;
    for never in ["Suggest a reply to", "apiKey", "sk-proj-"] {
        assert!(!html.contains(never), "{never} drawn: {html}");
    }
}
