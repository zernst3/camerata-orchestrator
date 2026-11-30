//! #333 in the queue: a closing ruling on a row that carries other rules closes only the rule it
//! names, and the rules left at the place show as ONE promoted row. The real `QueueHost`, the real
//! keys and the real commit; the review server is a stub that answers what it was told.

use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use camerata_api_types::decisions::{DecisionState, RulingScope, Scope};
use camerata_api_types::review_view::{CarriedByView, CarriedRuleView, DecisionView, QueueView};
use camerata_ui::review_io::{RecordingWrites, ReviewApi, Written};
use camerata_ui::review_source::{FixtureReviewSource, ReviewSource, SourceFuture, SourceWindow};
use camerata_ui_core::test_support::review_fixtures::dataset_base;
use dioxus::dioxus_core::{ElementId, Mutation, Mutations};
use dioxus::html::{
    Code, Key, Location, Modifiers, SerializedFocusData, SerializedFormData, SerializedKeyboardData,
};
use dioxus::prelude::*;

use super::QueueHost;
use crate::cockpit::tree::ShellRefresh;

const PLACE: &str = "place:0123456789ab";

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
        writes: writes.clone(),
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
    let until = tokio::time::Instant::now() + Duration::from_millis(ms * 4);
    while tokio::time::Instant::now() < until {
        let _ = tokio::time::timeout(Duration::from_millis(10), vdom.wait_for_work()).await;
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

fn carried_rule(site: &camerata_api_types::review_view::SiteRow) -> CarriedRuleView {
    CarriedRuleView {
        rule_id: site.rule_id.clone(),
        site_key: site.site_key.clone(),
        node_id: site.group_path.get(2).cloned().unwrap_or_default(),
        severity: site.severity.clone(),
        kind: site.kind.clone(),
        held: None,
        stage1_real: "yes".to_string(),
        escalation_reason: None,
        escalation_rank: None,
        decision: None,
        needs_own_decision: false,
        decided_alone: false,
    }
}

/// The queue with its first three rows at one place: the first carries the other two.
fn place_queue() -> QueueView {
    let mut view = dataset_base().queue(false, 0, 100);
    let rules = ["SEC-CARRIER-1", "SEC-NEXT-2", "SEC-LAST-3"];
    for (i, rule) in rules.iter().enumerate() {
        let s = &mut view.escalated[i].site;
        s.rule_id = (*rule).to_string();
        s.decision = None;
        s.held = None;
        s.needs_own_decision = false;
        s.place_id = PLACE.to_string();
        s.repo = "acme/app".to_string();
        s.path = "src/place.rs".to_string();
        s.line = 9;
        s.carries.clear();
        s.carried_by = None;
    }
    let carried: Vec<CarriedRuleView> = view.escalated[1..3]
        .iter()
        .map(|r| carried_rule(&r.site))
        .collect();
    let by = CarriedByView {
        site_key: view.escalated[0].site.site_key.clone(),
        node_id: view.escalated[0]
            .site
            .group_path
            .get(2)
            .cloned()
            .unwrap_or_default(),
        rule_id: rules[0].to_string(),
        path: "src/place.rs".to_string(),
        line: 9,
        decided: false,
    };
    view.escalated[0].site.carries = carried;
    view.escalated[1].site.carried_by = Some(by.clone());
    view.escalated[2].site.carried_by = Some(by);
    view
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

#[tokio::test(flavor = "current_thread")]
async fn ruling_out_the_carrier_by_name_writes_only_its_rule_and_promotes_the_next_rule() {
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    let view = place_queue();
    let carrier = view.escalated[0].site.site_key.clone();
    let next = view.escalated[1].site.site_key.clone();
    let last = view.escalated[2].site.site_key.clone();
    // What the server answers once the ruling is stored: the carrier holds it, nothing else does.
    let mut decided = view.clone();
    {
        let q = &mut decided;
        q.escalated[0].site.decision = Some(DecisionView {
            id: "dec-000001.00000".to_string(),
            state: DecisionState::FalsePositive,
            reason: "the input is a constant".to_string(),
            scope: Scope::Site,
            inherited_from: Some("dec-000001".to_string()),
            decided_by: "auditor".to_string(),
            decided_at: "2026-11-30T09:00:00Z".to_string(),
            needed_me: None,
            confirmed_by_client: None,
        });
        for row in q.escalated[1..3].iter_mut() {
            if let Some(by) = row.site.carried_by.as_mut() {
                by.decided = true;
            }
        }
    }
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
    pump(&mut vdom, 20).await;
    // Enter in the reason box commits, as the prompt says.
    let enter = SerializedKeyboardData::new(
        Key::Enter,
        Code::Unidentified,
        Location::Standard,
        false,
        Modifiers::empty(),
        false,
    );
    send(&vdom, "keydown", reason, Box::new(enter));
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
    assert_eq!(req.scope, Scope::Node(PLACE.to_string()));
    assert_eq!(req.state, DecisionState::FalsePositive);
    assert_eq!(req.ruling_scope, Some(RulingScope::ThisRule));
    let mut left_out = req.except.clone();
    left_out.sort();
    let mut want = vec![next.clone(), last.clone()];
    want.sort();
    assert_eq!(left_out, want, "the other rules are left open");

    // The queue reads the server again after the write: it now holds the carrier's ruling.
    pump(&mut vdom, 100).await;
    let html = dioxus_ssr::render(&vdom);
    assert!(
        !row_html(&html, &carrier).contains("mark-also"),
        "the ruled-out carrier carries nothing now: {}",
        row_html(&html, &carrier)
    );
    let promoted = row_html(&html, &next);
    assert!(
        promoted.contains("+1 also match") && promoted.contains("SEC-LAST-3"),
        "the next rule is the ONE promoted row, carrying the last: {promoted}"
    );
    assert!(
        !row_html(&html, &last).contains("mark-also"),
        "the last rule is carried by the promoted row: {}",
        row_html(&html, &last)
    );
}
