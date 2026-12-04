//! #454 UI regression tests: a real click on "Ask about this finding" on a row of each review
//! view (the tree, the escalation queue, the Flat view's five tables and the stacked group view)
//! opens the real chat focused on that row, with the row's focused context read by its key.

use std::rc::Rc;

use camerata_api_types::review_view::SiteRow;
use camerata_ui_core::order_preset::OrderPreset;
use camerata_ui_core::queue::QueueState;
use camerata_ui_core::stack::StackFocus;
use camerata_ui_core::test_support::review_fixtures::dataset_base;
use camerata_ui_core::tree::state::{TreeIndex, TreeState};
use camerata_ui_core::triage::{
    finding_key, Disposition, FindingView, FocusMove, KeyMods, PaneFocus, TriageState, UndoEntry,
};
use dioxus::prelude::*;

use super::test_support::{the_ask_opens_the_chat_focused_on, AskHarness, AskPage, AskStub};
use super::*;

// ── The signal write itself ──────────────────────────────────────────────────────────────

#[test]
fn an_ask_carries_the_rows_key_the_open_project_and_a_new_serial() {
    let mut dom = VirtualDom::new(|| rsx! {});
    dom.rebuild_in_place();
    dom.in_scope(ScopeId::APP, || {
        let signal = Signal::new(Option::<FindingContext>::None);
        let project = ReviewProject("acme-project".to_string());
        let target = AskTarget {
            site_key: "acme/app\u{0}src/a.rs\u{0}abc\u{0}0".into(),
            rule_id: "ACME-1".into(),
            severity: "high".into(),
            repo: "acme/app".into(),
            path: "src/a.rs".into(),
            line: 7,
        };
        ask_about(Some(signal), Some(&project), &target);
        let first = signal.peek().clone().expect("asked");
        assert_eq!(first.site_key, target.site_key);
        assert_eq!(first.project_id, "acme-project");
        assert_eq!(
            (first.rule_id.as_str(), first.path.as_str(), first.line),
            ("ACME-1", "src/a.rs", 7)
        );
        assert!(
            first.focused.is_empty() && first.snippet.is_empty() && first.detail.is_empty(),
            "the row sends its key, never the text the model reads"
        );
        // Asking again about the same row is a new ask (the chat opens again).
        ask_about(Some(signal), Some(&project), &target);
        assert_eq!(
            signal.peek().as_ref().map(|f| f.serial),
            Some(first.serial + 1)
        );
        // No project on screen: nothing is asked.
        let empty = Signal::new(Option::<FindingContext>::None);
        ask_about(Some(empty), None, &target);
        assert!(empty.peek().is_none());
    });
}

// ── The tree ─────────────────────────────────────────────────────────────────────────────

/// The base fixture's tree with the first open sub-group's sites loaded, and its first row.
fn tree_case() -> (TreeIndex, TreeState, SiteRow) {
    let ds = dataset_base();
    let index = TreeIndex::new(&ds.tree);
    let sub = ds
        .tree
        .nodes
        .iter()
        .find(|n| n.level == camerata_api_types::review_view::TreeLevel::Subgroup && !n.thrown_out)
        .expect("a rule group")
        .id
        .clone();
    let mut state = TreeState::default();
    let mut row = None;
    for r in state.open_path(&index, &sub) {
        let page = ds
            .sites_page(&r.node, r.cursor.as_deref(), r.limit)
            .expect("a page");
        if page.node == sub && row.is_none() {
            row = page.rows.first().cloned();
        }
        state.apply_page(&page);
    }
    state.focus_node(&sub);
    (
        index,
        state,
        row.expect("a site row in the open rule group"),
    )
}

#[component]
fn TreeRoot() -> Element {
    let (index, state, _) = use_hook(tree_case);
    rsx! {
        AskHarness {
            crate::cockpit::tree::TreeScreen {
                index: Rc::new(index),
                state,
                status: crate::cockpit::tree::TreeStatus::Ready,
                group_reviewed: true,
                focus: PaneFocus::Cursor,
                prompt: None,
                undo: None,
            }
        }
    }
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn ask_on_a_tree_row_opens_the_chat_focused_on_that_row() {
    let stub = AskStub::start().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", stub.server.uri());
    let (_, _, row) = tree_case();
    let mut page = AskPage::mount(TreeRoot).await;
    the_ask_opens_the_chat_focused_on(&mut page, &stub, &AskTarget::of_site(&row)).await;
}

// ── The escalation queue ─────────────────────────────────────────────────────────────────

#[component]
fn QueueRoot() -> Element {
    let view = use_hook(|| dataset_base().queue(false, 0, 100));
    rsx! {
        AskHarness {
            crate::cockpit::queue::QueueScreen {
                view: Some(view),
                status: crate::cockpit::queue::QueueStatus::Ready,
                state: QueueState::default(),
                focus: PaneFocus::Cursor,
                prompt: None,
                undo: None,
            }
        }
    }
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn ask_on_an_escalation_queue_row_opens_the_chat_focused_on_that_row() {
    let stub = AskStub::start().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", stub.server.uri());
    let view = dataset_base().queue(false, 0, 100);
    let row = view
        .escalated
        .first()
        .expect("an escalated row")
        .site
        .clone();
    let mut page = AskPage::mount(QueueRoot).await;
    the_ask_opens_the_chat_focused_on(&mut page, &stub, &AskTarget::of_site(&row)).await;
}

// ── The Flat view: the five triage tables ────────────────────────────────────────────────

/// Three findings of one repo, keyed the way the server keys them.
fn flat_findings() -> Vec<FindingView> {
    (0..3usize)
        .map(|i| {
            let path = format!("src/handlers/h{i}.ts");
            serde_json::from_value(serde_json::json!({
                "repo": "acme/portal", "path": path, "line": 10 + i,
                "rule_id": format!("ACME-RULE-{i}"), "severity": "high",
                "snippet": format!("call_{i}()"), "detail": "d", "status": "active",
                "kind": "defect",
                "site_key": format!("acme/portal\u{0}{path}\u{0}{:016x}\u{0}0", 0xACE0 + i),
            }))
            .expect("a finding")
        })
        .collect()
}

thread_local! {
    /// Which triage table the Flat view test mounts.
    static FLAT_VIEW: std::cell::Cell<TriageState> = const { std::cell::Cell::new(TriageState::Unresolved) };
}

#[component]
fn FlatRoot() -> Element {
    let view = FLAT_VIEW.with(std::cell::Cell::get);
    use_context_provider(|| Signal::new(None::<FindingView>));
    let request = use_signal(|| Option::<String>::None);
    use_context_provider(|| crate::cockpit::viewer::ViewerRequest(request));
    // Every row is in the table under test: the disposition puts it there.
    let dispositions = use_signal(move || {
        flat_findings()
            .iter()
            .map(|f| {
                (
                    finding_key(f),
                    Disposition {
                        state: view,
                        reason: "a reason".to_string(),
                        ..Disposition::default()
                    },
                )
            })
            .collect::<std::collections::HashMap<_, _>>()
    });
    let order_preset = use_signal(|| OrderPreset::CriticalFirst);
    rsx! {
        AskHarness {
            crate::cockpit::scan::FindingsTable {
                findings: flat_findings(),
                repos: vec!["acme/portal".to_string()],
                descriptions: std::collections::HashMap::new(),
                triage_view: view,
                dispositions,
                order_preset,
                project_id: super::test_support::PROJECT_ID.to_string(),
            }
        }
    }
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn ask_on_a_row_of_each_flat_view_table_opens_the_chat_focused_on_that_row() {
    for view in [
        TriageState::Unresolved,
        TriageState::Confirmed,
        TriageState::Ignored,
        TriageState::TechDebt,
        TriageState::FalsePositive,
    ] {
        let stub = AskStub::start().await;
        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", stub.server.uri());
        FLAT_VIEW.with(|v| v.set(view));
        let target = AskTarget::of_finding(&flat_findings()[1]);
        let mut page = AskPage::mount(FlatRoot).await;
        the_ask_opens_the_chat_focused_on(&mut page, &stub, &target).await;
    }
}

// ── The stacked group view ───────────────────────────────────────────────────────────────

#[component]
fn StackRoot() -> Element {
    let undo_entry = use_signal(|| Option::<UndoEntry>::None);
    let now_ms = use_signal(|| 0u64);
    let cards: Vec<_> = flat_findings()
        .iter()
        .enumerate()
        .map(|(i, f)| crate::cockpit::stack::StackCardView {
            key: crate::cockpit::viewer::dom_key(&finding_key(f)),
            location: format!("{}:{}", f.path, f.line),
            severity_class: "high".into(),
            severity: f.severity.clone(),
            status: "Unresolved".into(),
            status_title: String::new(),
            checked: true,
            focused: i == 0,
            snippet: f.snippet.clone(),
            window: None,
            ask: AskTarget::of_finding(f),
        })
        .collect();
    rsx! {
        AskHarness {
            crate::cockpit::stack::StackView {
                label: "ACME-RULE",
                summary: "3 cards on screen, 3 checked",
                cards,
                focus: StackFocus::Cards,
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
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn ask_on_a_card_of_the_stacked_group_view_opens_the_chat_focused_on_that_row() {
    let stub = AskStub::start().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", stub.server.uri());
    let target = AskTarget::of_finding(&flat_findings()[2]);
    let mut page = AskPage::mount(StackRoot).await;
    the_ask_opens_the_chat_focused_on(&mut page, &stub, &target).await;
}

// ── A failed read ────────────────────────────────────────────────────────────────────────

/// When the focused context cannot be read, the chat says so and sends nothing about the row.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_failed_focused_read_says_so_and_sends_nothing() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, ResponseTemplate};
    let stub = AskStub::start().await;
    Mock::given(method("GET"))
        .and(path(format!(
            "/api/projects/{}/chat/finding",
            super::test_support::PROJECT_ID
        )))
        .respond_with(ResponseTemplate::new(404).set_body_json(serde_json::json!({
            "ok": false, "code": "no_such_row",
            "message": "The latest inspection has no such row."
        })))
        .with_priority(1)
        .mount(&stub.server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", stub.server.uri());
    let (_, _, row) = tree_case();
    let mut page = AskPage::mount(TreeRoot).await;
    page.click(&super::test_support::ask_mark(&AskTarget::of_site(&row)))
        .await;
    page.settle_until("could not be read", 3000).await;
    let html = page.html();
    assert!(
        html.contains(
            "The focused context of this row could not be read (The latest inspection has no \
             such row.), so nothing was sent about it."
        ),
        "{html}"
    );
    page.ask_the_chat("Why?").await;
    assert!(
        stub.chat_posts().await.is_empty(),
        "nothing is sent without the row's context"
    );
}

// ── A late reply ─────────────────────────────────────────────────────────────────────────

/// A reply still in flight for row A when the reviewer asks about row B is dropped: it never
/// shows in B's conversation and never rides as history on B's next question.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_late_reply_for_one_row_never_lands_in_the_next_rows_chat() {
    use super::test_support::ask_mark;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, ResponseTemplate};
    const LATE: &str = "LATE-REPLY-ABOUT-ROW-A";
    let stub = AskStub::start().await;
    Mock::given(method("POST"))
        .and(path("/api/chat"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(serde_json::json!({ "text": LATE, "backend": "api" }))
                .set_delay(std::time::Duration::from_millis(2500)),
        )
        .with_priority(1)
        .mount(&stub.server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", stub.server.uri());
    let row_a = AskTarget::of_finding(&flat_findings()[0]);
    let row_b = AskTarget::of_finding(&flat_findings()[1]);
    let mut page = AskPage::mount(StackRoot).await;

    page.click(&ask_mark(&row_a)).await;
    page.settle_until("Project open: Acme review", 3000).await;
    page.settle(300).await;
    page.ask_the_chat("Is row A reachable?").await;
    assert_eq!(
        stub.chat_posts().await.len(),
        1,
        "row A's question went out"
    );

    // Row B is asked about while row A's reply is still on its way; then the reply arrives.
    page.click(&ask_mark(&row_b)).await;
    page.settle(3500).await;
    let html = page.html();
    assert!(
        !html.contains(LATE),
        "row A's late reply landed in row B's conversation: {html}"
    );

    page.ask_the_chat("And row B?").await;
    let posts = stub.chat_posts().await;
    assert_eq!(posts.len(), 2, "row B's question went out: {posts:?}");
    let history = posts[1]["history"].to_string();
    assert!(
        !history.contains(LATE) && !history.contains("Is row A reachable?"),
        "row B's question carries row A's conversation: {history}"
    );
    assert!(
        posts[1]["system"]
            .as_str()
            .unwrap_or_default()
            .contains(&format!("Rule: {}", row_b.rule_id)),
        "row B's question is about row B"
    );
}
