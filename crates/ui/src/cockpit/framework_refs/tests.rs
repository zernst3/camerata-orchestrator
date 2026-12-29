//! #762: the Framework references block on every surface that shows a finding or a rule, drawn by
//! the real components: the review lanes' site detail, the Queue's detail pane, its full detail
//! modal and the Rule Hub; and the read of the inspection's snapshot view.

use std::collections::BTreeMap;

use camerata_api_types::review_view::{
    FrameworkReferenceView, FrameworkReferencesView, SiteRow, SnapshotFrameworkReferences,
};
use camerata_ui_core::edits::DetailContext;
use camerata_ui_core::test_support::review_fixtures::dataset_base;
use camerata_ui_core::triage::{FindingView, KindSurface, PaneFocus};
use dioxus::prelude::*;

use super::*;
use crate::cockpit::long_text::words_shown;
use crate::cockpit::scan::{DetailPaneRow, FindingDetailPane, FindingDetailSections, RuleHubModal};
use crate::cockpit::site_detail::{DetailPanel, SiteDetailView};
use crate::test_harness::render_fragment;

/// The fixed disclaimer of #487, word for word.
const NOTE: &str = "These references name the published framework items each finding relates \
                    to. They are material for your own review and say nothing about whether your \
                    product or organization follows any framework.";

const LABELS: [&str; 3] = [
    "EU AI Act, Article 9 (evidence for)",
    "EU AI Act, Article 50 (relates to)",
    "Artificial Intelligence Risk Management Framework (AI RMF 1.0), MEASURE 2.7 (relates to)",
];

fn reference(
    framework_name: &str,
    reference: &str,
    relation: &str,
    title: &str,
) -> FrameworkReferenceView {
    FrameworkReferenceView {
        framework: if framework_name == "EU AI Act" {
            "eu-ai-act"
        } else {
            "nist-ai-rmf"
        }
        .to_string(),
        framework_name: framework_name.to_string(),
        reference: reference.to_string(),
        title: title.to_string(),
        url: "https://eur-lex.europa.eu/eli/reg/2024/1689/oj".to_string(),
        relation: relation.to_string(),
        label: format!("{framework_name}, {reference} ({relation})"),
    }
}

fn refs() -> Vec<FrameworkReferenceView> {
    vec![
        reference(
            "EU AI Act",
            "Article 9",
            "evidence for",
            "Risk management system",
        ),
        reference(
            "EU AI Act",
            "Article 50",
            "relates to",
            "Transparency obligations",
        ),
        reference(
            "Artificial Intelligence Risk Management Framework (AI RMF 1.0)",
            "MEASURE 2.7",
            "relates to",
            "AI system security and resilience are evaluated and documented",
        ),
    ]
}

fn view() -> FrameworkReferencesView {
    FrameworkReferencesView {
        references: refs(),
        note: NOTE.to_string(),
    }
}

// ── The review lanes' site detail ─────────────────────────────────────────────────────────

/// A plain fixture row with fix text, unmapped.
fn plain() -> SiteRow {
    dataset_base()
        .rows
        .into_iter()
        .find(|r| {
            r.markers.is_empty() && r.decision.is_none() && r.edits.is_empty() && !r.fix.is_empty()
        })
        .expect("a plain fixture row")
}

fn mapped() -> SiteRow {
    SiteRow {
        framework_references: Some(view()),
        ..plain()
    }
}

#[derive(Clone, PartialEq, Props)]
struct DetailCase {
    row: SiteRow,
}

#[component]
fn Detail(props: DetailCase) -> Element {
    rsx! {
        SiteDetailView {
            row: props.row.clone(),
            ctx: DetailContext::default(),
            position: "1 of 1",
            panel: DetailPanel::default(),
            ticked: false,
        }
    }
}

fn detail(row: SiteRow) -> String {
    render_fragment(Detail, DetailCase { row })
}

/// The block's markup in `html`: from its opening tag to the end of the disclaimer's
/// paragraph and the two elements around it.
fn block_of(html: &str) -> &str {
    let start = html
        .find("<div class=\"site-detail-line framework-refs\"")
        .unwrap_or_else(|| panic!("the pane draws the block: {html}"));
    let note_at = start
        + html[start..]
            .find(NOTE)
            .expect("the disclaimer in the block");
    let end = note_at
        + html[note_at..]
            .find("</p></div></div>")
            .expect("the block closes")
        + "</p></div></div>".len();
    &html[start..end]
}

#[test]
fn a_mapped_finding_shows_its_references_under_the_fix_text_and_the_disclaimer_once() {
    let row = mapped();
    let html = detail(row.clone());
    let block = block_of(&html);
    assert!(block.contains(">Framework references<"), "{block}");
    let mut at = 0;
    for label in LABELS {
        let found = block[at..]
            .find(&format!(">{label}<"))
            .unwrap_or_else(|| panic!("{label} in order in {block}"));
        at += found + label.len();
    }
    assert_eq!(html.matches(NOTE).count(), 1, "the disclaimer once");
    let fix_at = html.find(&row.fix).expect("the fix text is drawn");
    let block_at = html.find(block).unwrap();
    assert!(fix_at < block_at, "the block sits under the fix text");
    let fix_type_at = html[fix_at..].find(">Fix type<").map(|i| i + fix_at);
    assert!(
        fix_type_at.is_some_and(|t| block_at < t),
        "and right under it, before the fix type"
    );
    // Each line keeps the item's published title whole as its hover text.
    assert!(
        block.contains("title=\"Risk management system\""),
        "{block}"
    );
}

#[test]
fn the_block_is_text_only_never_editable_and_links_nowhere() {
    let html = detail(mapped());
    let block = block_of(&html);
    for control in [
        "<button",
        "<a ",
        "<a>",
        "<input",
        "<textarea",
        "<select",
        "onclick",
        "href",
    ] {
        assert!(!block.contains(control), "{control} in {block}");
    }
}

#[test]
fn an_unmapped_finding_s_pane_is_unchanged_byte_for_byte() {
    let unmapped = detail(plain());
    assert!(!unmapped.contains("framework-refs"), "no block");
    assert!(
        !unmapped.contains("Framework references"),
        "no heading and no none"
    );
    // The mapped pane is the unmapped pane plus the block and nothing else: no wrapper, no
    // spacing, no line moved.
    let with = detail(mapped());
    let block = block_of(&with).to_string();
    assert_eq!(with.replacen(&block, "", 1), unmapped);
}

#[test]
fn a_spend_findings_quality_sentence_is_shown_in_full() {
    let quality = "Move this call to the small tier of the same model family. To keep quality: \
                   the labels the call returns and the schema it fills stay the same for the \
                   user, and the change is verified by running your own evaluation set or a \
                   sample of real requests through both models before and after the change, \
                   then comparing the labels the two give for every request in the sample, \
                   request by request, so that any request the smaller model labels differently \
                   is looked at by a person before the change ships to every user";
    let row = SiteRow {
        fix: quality.to_string(),
        ..mapped()
    };
    let html = detail(row);
    // Its end is one press away when it is long, and never cut.
    assert!(
        words_shown(&html).contains(quality),
        "the whole sentence, never cut: {html}"
    );
}

#[test]
fn every_line_of_the_block_passes_the_wording_contract_and_the_client_text_style() {
    let html = detail(mapped());
    let block = block_of(&html);
    let mut texts: Vec<String> = Vec::new();
    let mut rest = block;
    while let Some(gt) = rest.find('>') {
        rest = &rest[gt + 1..];
        let text = &rest[..rest.find('<').unwrap_or(rest.len())];
        if !text.trim().is_empty() {
            texts.push(text.trim().to_string());
        }
    }
    assert!(texts.len() >= 5, "anti-vacuity: {texts:?}");
    texts.push(unreadable_sentence(
        "The rules this inspection ran with could not be read.",
    ));
    for text in texts {
        let problems = camerata_server::framework_refs::app_text_problems(&text);
        assert!(problems.is_empty(), "{text:?}: {problems:?}");
    }
}

// ── The Queue's detail pane ───────────────────────────────────────────────────────────────

fn finding() -> FindingView {
    let mut f: FindingView = serde_json::from_value(serde_json::json!({
        "repo": "acme/app", "path": "src/db.rs", "line": 12,
        "rule_id": "SEC-NO-RAW-SQL-CONCAT-1", "severity": "high",
        "snippet": "query(format!(..))", "detail": "The query is built from input.",
        "status": "active", "kind": "defect"
    }))
    .expect("a finding");
    f.site_key = "site-mapped".to_string();
    f
}

#[derive(Clone, PartialEq, Props)]
struct PaneCase {
    shown: RefsShown,
}

#[component]
fn Pane(props: PaneCase) -> Element {
    let f = finding();
    let row = DetailPaneRow::from_finding(
        &f,
        None,
        Some("Bind the value as a parameter.".to_string()),
        0,
        1,
    );
    rsx! {
        FindingDetailPane {
            row: Some(row),
            focus: PaneFocus::Elsewhere,
            prompt: None,
            prompt_reason: String::new(),
            undo: None,
            on_key: Callback::new(|_| {}),
            on_focus: Callback::new(|_| {}),
            on_prompt_reason: Callback::new(|_: String| {}),
            on_prompt_commit: Callback::new(|()| {}),
            on_prompt_cancel: Callback::new(|()| {}),
            on_undo: Callback::new(|()| {}),
            on_dispose: Callback::new(|_| {}),
            on_open_detail: Callback::new(|()| {}),
            framework_references: props.shown.clone(),
        }
    }
}

#[test]
fn the_queue_pane_shows_the_block_under_the_recommended_fix() {
    let html = render_fragment(
        Pane,
        PaneCase {
            shown: RefsShown::Block(view()),
        },
    );
    let fix_at = html
        .find("Bind the value as a parameter.")
        .expect("the fix");
    let block_at = html.find("data-framework-refs").expect("the block");
    assert!(fix_at < block_at, "{html}");
    for label in LABELS {
        assert!(html.contains(&format!(">{label}<")), "{label}");
    }
    assert_eq!(html.matches(NOTE).count(), 1);
}

#[test]
fn the_queue_pane_of_an_unmapped_finding_is_unchanged() {
    let html = render_fragment(
        Pane,
        PaneCase {
            shown: RefsShown::Nothing,
        },
    );
    assert!(!html.contains("framework-refs") && !html.contains("Framework references"));
}

#[test]
fn the_queue_pane_says_so_when_the_references_could_not_be_read() {
    let html = render_fragment(
        Pane,
        PaneCase {
            shown: RefsShown::Unreadable(
                "The rules this inspection ran with could not be read.".into(),
            ),
        },
    );
    assert!(
        html.contains("The framework references of this inspection could not be read."),
        "{html}"
    );
}

// ── The full detail modal and the Rule Hub, from the screen's snapshot view ────────────────

fn snapshot() -> SnapshotFrameworkReferences {
    SnapshotFrameworkReferences {
        run_id: "run-1".to_string(),
        note: NOTE.to_string(),
        rules: BTreeMap::from([("SEC-NO-RAW-SQL-CONCAT-1".to_string(), refs())]),
        sites: BTreeMap::from([(
            "site-mapped".to_string(),
            "SEC-NO-RAW-SQL-CONCAT-1".to_string(),
        )]),
        problem: None,
    }
}

#[derive(Clone, PartialEq, Props)]
struct SnapshotCase {
    state: SnapshotState,
    finding: FindingView,
    hub: bool,
}

#[component]
fn OnScreen(props: SnapshotCase) -> Element {
    let state = props.state.clone();
    use_context_provider(move || SnapshotRefs(Signal::new(state)));
    let f = props.finding.clone();
    if props.hub {
        let hub = camerata_ui_core::triage::rule_hub(std::slice::from_ref(&f), &f.repo, &f.rule_id)
            .expect("a hub");
        rsx! {
            RuleHubModal { hub, on_jump: Callback::new(|_: KindSurface| {}), on_close: Callback::new(|()| {}) }
        }
    } else {
        rsx! { FindingDetailSections { finding: f } }
    }
}

fn on_screen(state: SnapshotState, finding: FindingView, hub: bool) -> String {
    render_fragment(
        OnScreen,
        SnapshotCase {
            state,
            finding,
            hub,
        },
    )
}

#[test]
fn the_full_detail_modal_shows_the_mapped_findings_block() {
    let html = on_screen(SnapshotState::Read(snapshot()), finding(), false);
    assert!(html.contains("data-framework-refs"), "{html}");
    assert!(html.contains(">Framework references<"));
    for label in LABELS {
        assert!(html.contains(&format!(">{label}<")), "{label}: {html}");
    }
    assert_eq!(html.matches(NOTE).count(), 1);
}

#[test]
fn the_full_detail_modal_of_an_unmapped_finding_has_no_block() {
    let mut other = finding();
    other.site_key = "site-plain".to_string();
    other.rule_id = "SEC-OTHER-1".to_string();
    for state in [SnapshotState::Read(snapshot()), SnapshotState::Unread] {
        let html = on_screen(state, other.clone(), false);
        assert!(!html.contains("framework-refs"), "{html}");
    }
}

#[test]
fn the_rule_hub_shows_the_rules_references_and_an_unmapped_rule_none() {
    let html = on_screen(SnapshotState::Read(snapshot()), finding(), true);
    assert!(html.contains("rule-hub-modal"), "the hub is drawn");
    for label in LABELS {
        assert!(html.contains(&format!(">{label}<")), "{label}: {html}");
    }
    assert_eq!(html.matches(NOTE).count(), 1);
    let mut other = finding();
    other.rule_id = "SEC-OTHER-1".to_string();
    let html = on_screen(SnapshotState::Read(snapshot()), other, true);
    assert!(html.contains("rule-hub-modal"));
    assert!(!html.contains("framework-refs"), "{html}");
}

// ── The read ──────────────────────────────────────────────────────────────────────────────

/// A server answering every request with `status` and `body`.
async fn serve(status: u16, body: String) -> String {
    use axum07::response::IntoResponse;
    let app = axum07::Router::new().fallback(move || {
        let body = body.clone();
        async move {
            (
                axum07::http::StatusCode::from_u16(status).unwrap(),
                [("content-type", "application/json")],
                body,
            )
                .into_response()
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum07::serve(listener, app).await.unwrap() });
    format!("http://{addr}")
}

#[tokio::test]
async fn the_read_keeps_the_references_of_the_run_on_screen_only() {
    let body = serde_json::to_string(&snapshot()).unwrap();
    let base = serve(200, body).await;
    assert_eq!(
        fetch_snapshot(&base, "p1", "run-1").await,
        SnapshotState::Read(snapshot())
    );
    assert_eq!(
        fetch_snapshot(&base, "p1", "run-2").await,
        SnapshotState::Unread,
        "another run's references are never shown"
    );
}

#[tokio::test]
async fn a_project_with_no_inspection_shows_nothing_and_a_refusal_says_why() {
    let none = serve(
        409,
        r#"{"ok":false,"code":"no_inspection","message":"This project has no completed inspection to review. Run an audit first."}"#.to_string(),
    )
    .await;
    assert_eq!(
        fetch_snapshot(&none, "p1", "run-1").await,
        SnapshotState::Unread
    );
    let refused = serve(
        500,
        r#"{"ok":false,"code":"store_damaged","message":"The decisions file could not be read."}"#
            .to_string(),
    )
    .await;
    assert_eq!(
        fetch_snapshot(&refused, "p1", "run-1").await,
        SnapshotState::Unreadable("The decisions file could not be read.".to_string())
    );
}

/// What the screen reads when the inspection's rules could not be used: the server's problem.
fn unusable() -> SnapshotFrameworkReferences {
    SnapshotFrameworkReferences {
        problem: Some(
            "The rules this inspection ran with hold no rules, so the rules that raise a problem \
             to critical at export cannot be checked."
                .to_string(),
        ),
        rules: BTreeMap::new(),
        sites: BTreeMap::new(),
        ..snapshot()
    }
}

#[tokio::test]
async fn rules_that_cannot_be_used_read_as_unreadable_and_the_queue_pane_says_so() {
    let answer = unusable();
    let base = serve(200, serde_json::to_string(&answer).unwrap()).await;
    let state = fetch_snapshot(&base, "p1", "run-1").await;
    let problem = answer.problem.clone().unwrap();
    assert_eq!(state, SnapshotState::Unreadable(problem.clone()));
    // The pane of a finding the snapshot would have mapped draws the sentence, not a bare pane.
    let html = render_fragment(
        Pane,
        PaneCase {
            shown: state.for_site("site-mapped"),
        },
    );
    assert!(
        html.contains(&unreadable_sentence(&problem)),
        "the Queue pane says the references could not be read: {html}"
    );
    assert!(!html.contains("data-framework-refs"), "{html}");
}

mod queue;
