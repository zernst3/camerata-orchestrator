//! #333 in the queue: a closing ruling on a row that carries other rules closes only the rule it
//! names, and the rules left at the place show as ONE promoted row. The real `QueueHost`, the real
//! keys and the real commit; the review server is a stub that answers what it was told.

use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use camerata_api_types::decisions::{DecisionState, RulingScope, Scope};
use camerata_api_types::review_view::QueueView;
use camerata_ui::review_io::{RecordingWrites, ReviewApi, Written};
use camerata_ui::review_source::{FixtureReviewSource, ReviewSource, SourceFuture, SourceWindow};
use dioxus::dioxus_core::{ElementId, Mutation, Mutations};
use dioxus::html::{
    Code, Key, Location, Modifiers, SerializedFocusData, SerializedFormData, SerializedKeyboardData,
};
use dioxus::prelude::*;

use super::QueueHost;
use crate::cockpit::tree::ShellRefresh;
use camerata_ui_core::decide_now::HANDED_OVER_MS;

/// A review source whose queue is the stub's; every other read is the fixture's.
struct QueueSource {
    inner: FixtureReviewSource,
    /// The queue before any write, and the one the server answers once a decision is stored.
    before: QueueView,
    after: QueueView,
    writes: Rc<RecordingWrites>,
}

impl ReviewSource for QueueSource {
    fn shell(&self) -> SourceFuture<'_, camerata_api_types::review_view::ReviewShellView> {
        self.inner.shell()
    }
    fn tree(&self) -> SourceFuture<'_, camerata_api_types::review_view::TreeView> {
        self.inner.tree()
    }
    fn sites_page<'a>(
        &'a self,
        node: &'a str,
        cursor: Option<&'a str>,
        limit: usize,
    ) -> SourceFuture<'a, camerata_api_types::review_view::SitesPage> {
        self.inner.sites_page(node, cursor, limit)
    }
    fn queue(&self, _: bool, _: usize, _: usize) -> SourceFuture<'_, QueueView> {
        let stored = self
            .writes
            .log
            .borrow()
            .iter()
            .any(|w| matches!(w, Written::Decision(_)));
        let view = if stored { &self.after } else { &self.before };
        Box::pin(std::future::ready(Ok(view.clone())))
    }
    fn engine_check(&self) -> SourceFuture<'_, camerata_api_types::review_view::EngineCheckLane> {
        self.inner.engine_check()
    }
    fn export_gate(&self) -> SourceFuture<'_, camerata_api_types::review_view::ExportGateView> {
        self.inner.export_gate()
    }
    fn settings(&self) -> SourceFuture<'_, camerata_api_types::review_view::ReviewSettingsView> {
        self.inner.settings()
    }
    fn source_window<'a>(
        &'a self,
        repo: &'a str,
        path: &'a str,
        line: usize,
    ) -> SourceFuture<'a, SourceWindow> {
        self.inner.source_window(repo, path, line)
    }
}

thread_local! {
    static QUEUE: RefCell<Option<(QueueView, QueueView)>> = const { RefCell::new(None) };
    static WRITES: RefCell<Option<Rc<RecordingWrites>>> = const { RefCell::new(None) };
    static LISTENERS: RefCell<Vec<(String, ElementId)>> = const { RefCell::new(Vec::new()) };
}

fn app() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    let refresh = use_signal(|| 0u32);
    use_context_provider(|| ShellRefresh(refresh));
    let (before, after) = QUEUE.with(|q| q.borrow().clone().expect("a stub queue"));
    let writes = WRITES.with(|w| w.borrow().clone().expect("a write side"));
    use_context_provider(move || ReviewApi {
        reads: Rc::new(QueueSource {
            inner: FixtureReviewSource::base(),
            before: before.clone(),
            after: after.clone(),
            writes: writes.clone(),
        }),
        writes,
    });
    rsx! { QueueHost {} }
}

fn note(m: &Mutations) {
    LISTENERS.with(|l| {
        let mut l = l.borrow_mut();
        for e in &m.edits {
            if let Mutation::NewEventListener { name, id } = e {
                l.push((name.clone(), *id));
            }
        }
    });
}

async fn pump(vdom: &mut VirtualDom, ms: u64) {
    let mut turns = crate::click_harness::PageTurns::over(Duration::from_millis(ms * 4));
    while turns.next(vdom).await {
        note(&vdom.render_immediate_to_vec());
    }
}

fn send(vdom: &VirtualDom, name: &str, id: ElementId, data: Box<dyn Any>) {
    let platform: Rc<dyn Any> = Rc::new(dioxus::html::PlatformEventData::new(data));
    vdom.runtime()
        .handle_event(name, dioxus::dioxus_core::Event::new(platform, true), id);
}

/// Every listener of `name` drawn so far, newest last.
fn listeners(name: &str) -> Vec<ElementId> {
    LISTENERS.with(|l| {
        l.borrow()
            .iter()
            .filter(|(n, _)| n == name)
            .map(|(_, id)| *id)
            .collect()
    })
}

fn key(vdom: &VirtualDom, id: ElementId, pressed: &str) {
    let named = match pressed {
        "ArrowDown" => Key::ArrowDown,
        "Enter" => Key::Enter,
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

/// The server's real answers for one place of three rules (SEC-A carrying SEC-B and SEC-C), before
/// and after SEC-A is ruled out by name: written by the server's own test
/// (`review_view::promoted_tests::the_apps_queue_fixture_is_the_servers_real_answer`), which
/// fails if the server's answer drifts from this file.
fn server_queues() -> (QueueView, QueueView) {
    let raw: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../server/tests/fixtures/promoted_place_queue.json"
    ))
    .expect("the server's queue fixture");
    (
        serde_json::from_value(raw["before"].clone()).expect("the queue before"),
        serde_json::from_value(raw["after"].clone()).expect("the queue after"),
    )
}

fn rows(view: &QueueView) -> Vec<&camerata_api_types::review_view::SiteRow> {
    view.escalated
        .iter()
        .chain(&view.below)
        .map(|r| &r.site)
        .collect()
}

/// The table row of the site with this key.
fn row_html<'a>(html: &'a str, key: &str) -> &'a str {
    let token = super::dom_token(key);
    let start = html
        .find(&format!("id=\"queue-row-{token}\""))
        .unwrap_or_else(|| panic!("a row for {key}: {html}"));
    let rest = &html[start..];
    &rest[..rest.find("</tr>").unwrap_or(rest.len())]
}

/// The place of the queue is confirmed with an empty field, but not by the second of two quick
/// presses of Enter: that one comes before anyone can have read the plan.
#[tokio::test(flavor = "current_thread")]
async fn a_quick_second_enter_confirms_no_place() {
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    let writes = Rc::new(RecordingWrites::default());
    QUEUE.with(|q| *q.borrow_mut() = Some(server_queues()));
    WRITES.with(|w| *w.borrow_mut() = Some(writes.clone()));
    LISTENERS.with(|l| l.borrow_mut().clear());
    let mut vdom = VirtualDom::new(app);
    note(&vdom.rebuild_to_vec());
    pump(&mut vdom, 100).await;
    let region = *listeners("keydown").first().expect("the queue's keys");
    send(
        &vdom,
        "focusin",
        *listeners("focusin").first().unwrap(),
        Box::new(SerializedFocusData::default()),
    );
    pump(&mut vdom, 20).await;
    key(&vdom, region, "ArrowDown");
    pump(&mut vdom, 20).await;
    key(&vdom, region, "c");
    pump(&mut vdom, 10).await;
    assert!(dioxus_ssr::render(&vdom).contains("batch-sentence"));
    let field = *listeners("input").last().expect("the reason box");
    let decided = || {
        let log = writes.log.borrow();
        let decisions = log.iter().filter(|w| matches!(w, Written::Decision(_)));
        decisions.count()
    };
    key(&vdom, field, "Enter");
    pump(&mut vdom, 20).await;
    assert_eq!(decided(), 0, "nobody has read the plan yet");
    assert!(dioxus_ssr::render(&vdom).contains("batch-sentence"));
    pump(&mut vdom, HANDED_OVER_MS + 50).await;
    key(&vdom, field, "Enter");
    pump(&mut vdom, 50).await;
    assert_eq!(decided(), 1);
}

#[tokio::test(flavor = "current_thread")]
async fn ruling_out_the_carrier_by_name_writes_only_its_rule_and_promotes_the_next_rule() {
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    let (view, decided) = server_queues();
    let before: Vec<camerata_api_types::review_view::SiteRow> =
        rows(&view).into_iter().cloned().collect();
    assert_eq!(before.len(), 1, "the server sends one row for the place");
    let carrier = before[0].site_key.clone();
    let carried: Vec<String> = before[0]
        .carries
        .iter()
        .map(|c| c.site_key.clone())
        .collect();
    assert_eq!(carried.len(), 2, "it carries the other two rules");
    let (next, last) = (carried[0].clone(), carried[1].clone());
    let view_candidate = view
        .escalated
        .iter()
        .chain(&view.below)
        .next()
        .unwrap()
        .candidate
        .key
        .clone();
    let writes = Rc::new(RecordingWrites::default());
    QUEUE.with(|q| *q.borrow_mut() = Some((view, decided)));
    WRITES.with(|w| *w.borrow_mut() = Some(writes.clone()));
    LISTENERS.with(|l| l.borrow_mut().clear());
    let mut vdom = VirtualDom::new(app);
    note(&vdom.rebuild_to_vec());
    pump(&mut vdom, 100).await;

    // The keyboard on the queue, the cursor on the carrier, then "f": a false positive.
    let region = *listeners("keydown")
        .first()
        .expect("the queue region's keys");
    send(
        &vdom,
        "focusin",
        *listeners("focusin").first().unwrap(),
        Box::new(SerializedFocusData::default()),
    );
    pump(&mut vdom, 20).await;
    key(&vdom, region, "ArrowDown");
    pump(&mut vdom, 20).await;
    key(&vdom, region, "f");
    pump(&mut vdom, 50).await;
    let html = dioxus_ssr::render(&vdom);
    assert!(
        html.contains("What are you ruling out?"),
        "the one question: {html}"
    );

    // The default answer is "only this rule here"; give the reason and commit.
    let reason = *listeners("input").last().expect("the reason box");
    send(
        &vdom,
        "input",
        reason,
        Box::new(SerializedFormData::new(
            "the input is a constant".to_string(),
            Vec::new(),
        )),
    );
    pump(&mut vdom, HANDED_OVER_MS + 50).await;
    // Enter in the reason box commits, as the prompt says.
    key(&vdom, reason, "Enter");
    pump(&mut vdom, 50).await;

    let written: Vec<_> = writes
        .log
        .borrow()
        .iter()
        .filter_map(|w| match w {
            Written::Decision(req) => Some(req.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(written.len(), 1, "one ruling: {written:?}");
    let req = &written[0];
    assert_eq!(req.scope, Scope::Node(before[0].place_id.clone()));
    assert_eq!(req.state, DecisionState::FalsePositive);
    assert_eq!(req.ruling_scope, Some(RulingScope::ThisRule));
    let mut left_out = req.except.clone();
    left_out.sort();
    let mut want = carried.clone();
    want.sort();
    assert_eq!(left_out, want, "the other rules are left open");

    // The queue reads the server again after the write: it now holds the carrier's ruling.
    pump(&mut vdom, 100).await;
    let html = dioxus_ssr::render(&vdom);
    // One row still stands for the place (its id is the place's best-ranked candidate); what it
    // shows is the promoted rule, carrying the last one, not the ruled-out carrier.
    let place_rows = html.matches("id=\"queue-row-").count();
    assert_eq!(place_rows, 1, "one row for the place: {html}");
    let row = row_html(&html, &view_candidate);
    assert!(
        row.contains("+1 also match") && row.contains("SEC-C") && !row.contains("+2 also match"),
        "the next rule is the ONE promoted row, carrying the last: {row}"
    );
    let detail = &html[html.find("site-detail").unwrap_or(0)..];
    assert!(
        detail.contains("SEC-B"),
        "the detail shows the promoted rule: {detail}"
    );
    let _ = (&carrier, &next, &last);
}

/// #798 in the Escalations lane: the place ruling is a group decision, and when its record says
/// a row replaced a stale decision the lane's bar says so. The real `QueueHost`, the real keys
/// and the real commit, with the write side answering that 1 row replaced one.
#[tokio::test(flavor = "current_thread")]
async fn a_place_ruling_that_replaces_a_stale_decision_says_so_in_the_bar() {
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    let (view, decided) = server_queues();
    let writes = Rc::new(RecordingWrites::default());
    *writes.replaced.borrow_mut() = 1;
    QUEUE.with(|q| *q.borrow_mut() = Some((view, decided)));
    WRITES.with(|w| *w.borrow_mut() = Some(writes.clone()));
    LISTENERS.with(|l| l.borrow_mut().clear());
    let mut vdom = VirtualDom::new(app);
    note(&vdom.rebuild_to_vec());
    pump(&mut vdom, 100).await;

    // The keyboard on the queue, the cursor on the carrier, then "f", a reason and Enter.
    let region = *listeners("keydown")
        .first()
        .expect("the queue region's keys");
    send(
        &vdom,
        "focusin",
        *listeners("focusin").first().unwrap(),
        Box::new(SerializedFocusData::default()),
    );
    pump(&mut vdom, 20).await;
    key(&vdom, region, "ArrowDown");
    pump(&mut vdom, 20).await;
    key(&vdom, region, "f");
    pump(&mut vdom, 50).await;
    let reason = *listeners("input").last().expect("the reason box");
    send(
        &vdom,
        "input",
        reason,
        Box::new(SerializedFormData::new(
            "the input is a constant".to_string(),
            Vec::new(),
        )),
    );
    pump(&mut vdom, HANDED_OVER_MS + 50).await;
    key(&vdom, reason, "Enter");
    pump(&mut vdom, 50).await;

    let groups = writes
        .log
        .borrow()
        .iter()
        .filter(|w| matches!(w, Written::Decision(req) if matches!(req.scope, Scope::Node(_))))
        .count();
    assert_eq!(groups, 1, "one place ruling");
    let html = dioxus_ssr::render(&vdom);
    let dock = &html[html.find("tree-undo-dock").expect("the lane's dock")..];
    let dock = &dock[..dock.find("</div></div>").unwrap_or(dock.len())];
    assert!(
        dock.contains("1 of them replaces an earlier decision."),
        "the bar says the row replaced an earlier decision: {dock}"
    );
}
