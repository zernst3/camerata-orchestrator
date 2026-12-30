//! Two decisions in quick succession never leave a review screen on the older answer.
//!
//! Every review screen reads the server again after a decision. Nothing orders the answers, so the
//! read asked for after the first decision can land after the one asked for after the second, and
//! it still shows the second as undecided. Here each screen's second read is held back until its
//! third has landed: the screen must stay on the third.

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use camerata_api_types::decisions::{DecisionState, Scope};
use camerata_api_types::review_view::{
    DecisionView, EngineCheckLane, ExportGateView, HeldRow, HoldReason, QueueView,
    ReplacedDecisionView, ReviewSettingsView, ReviewShellView, SiteRow, SitesPage, TreeView,
};
use camerata_ui::review_io::{RecordingWrites, ReviewApi, ReviewWrites, Written};
use camerata_ui::review_source::{FixtureReviewSource, ReviewSource, SourceFuture};
use camerata_ui_core::decide_now::HANDED_OVER_MS;
use camerata_ui_core::test_support::review_fixtures::{dataset_base, ReviewDataSet};
use camerata_ui_core::tree::export::Door;
use camerata_ui_core::triage::TriageState;
use dioxus::dioxus_core::{AttributeValue, ElementId, Mutation, Mutations};
use dioxus::prelude::*;

use super::engine_check::EngineHost;
use super::export_gate::ExportGateHost;
use super::queue::QueueHost;
use super::site_detail::decide_button_id;
use super::tree::{DoorRequest, ShellRefresh, TreeHost};

mod unsaved;

/// How long the second read of each view is held back.
const HELD_BACK: Duration = Duration::from_millis(600);

/// A review source that answers the reads of each view from `answers`, in turn, each as late as it
/// says. The last one answers every later read. With a `stage`, the test says which one answers the
/// reads asked for from now on, however many there are.
struct TurnSource {
    answers: Vec<(FixtureReviewSource, Duration)>,
    stage: Option<Rc<Cell<usize>>>,
    turns: RefCell<HashMap<String, usize>>,
}

impl TurnSource {
    /// The source to answer this read of `view` from, and how late.
    fn turn(&self, view: &str) -> (&FixtureReviewSource, Duration) {
        let mut turns = self.turns.borrow_mut();
        let turn = turns.entry(view.to_string()).or_default();
        let at = self.stage.as_ref().map_or(*turn, |stage| stage.get());
        let (from, after) = &self.answers[at.min(self.answers.len() - 1)];
        *turn += 1;
        (from, *after)
    }

    fn late<'a, T: 'a>(after: Duration, answer: SourceFuture<'a, T>) -> SourceFuture<'a, T> {
        Box::pin(async move {
            if !after.is_zero() {
                tokio::time::sleep(after).await;
            }
            answer.await
        })
    }
}

impl ReviewSource for TurnSource {
    fn shell(&self) -> SourceFuture<'_, ReviewShellView> {
        let (from, after) = self.turn("shell");
        Self::late(after, from.shell())
    }
    fn tree(&self) -> SourceFuture<'_, TreeView> {
        let (from, after) = self.turn("tree");
        Self::late(after, from.tree())
    }
    fn sites_page<'a>(
        &'a self,
        node: &'a str,
        cursor: Option<&'a str>,
        limit: usize,
    ) -> SourceFuture<'a, SitesPage> {
        let (from, after) = self.turn(node);
        Self::late(after, from.sites_page(node, cursor, limit))
    }
    fn queue(&self, below: bool, offset: usize, limit: usize) -> SourceFuture<'_, QueueView> {
        let (from, after) = self.turn("queue");
        Self::late(after, from.queue(below, offset, limit))
    }
    fn engine_check(&self) -> SourceFuture<'_, EngineCheckLane> {
        let (from, after) = self.turn("engine check");
        Self::late(after, from.engine_check())
    }
    fn export_gate(&self) -> SourceFuture<'_, ExportGateView> {
        let (from, after) = self.turn("gate");
        Self::late(after, from.export_gate())
    }
    fn settings(&self) -> SourceFuture<'_, ReviewSettingsView> {
        self.answers[0].0.settings()
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Screen {
    Gate,
    Queue,
    Engine,
    Tree,
}

thread_local! {
    static SCREEN: RefCell<Option<(Screen, ReviewApi, Option<Door>)>> = const { RefCell::new(None) };
    static REFRESH: RefCell<Option<Signal<u32>>> = const { RefCell::new(None) };
    static DOOR: RefCell<Option<Signal<Option<Door>>>> = const { RefCell::new(None) };
    static IDS: RefCell<HashMap<String, ElementId>> = RefCell::new(HashMap::new());
}

fn app() -> Element {
    let (screen, api, wanted) = SCREEN.with(|s| s.borrow().clone().expect("a screen"));
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    let refresh = use_signal(|| 0u32);
    REFRESH.with(|r| *r.borrow_mut() = Some(refresh));
    use_context_provider(|| ShellRefresh(refresh));
    let door = use_signal(move || wanted);
    DOOR.with(|d| *d.borrow_mut() = Some(door));
    use_context_provider(|| DoorRequest(door));
    use_context_provider(move || api);
    match screen {
        Screen::Gate => rsx! { ExportGateHost { project_id: "p1", p { "the export button" } } },
        Screen::Queue => rsx! { QueueHost {} },
        Screen::Engine => rsx! { EngineHost {} },
        Screen::Tree => rsx! { TreeHost {} },
    }
}

fn note(m: &Mutations) {
    IDS.with(|ids| {
        for e in &m.edits {
            if let Mutation::SetAttribute {
                name: "id",
                value: AttributeValue::Text(text),
                id,
                ..
            } = e
            {
                ids.borrow_mut().insert(text.clone(), *id);
            }
        }
    });
}

async fn pump(vdom: &mut VirtualDom, time: Duration) {
    let mut turns = crate::click_harness::PageTurns::over(time);
    while turns.next(vdom).await {
        note(&vdom.render_immediate_to_vec());
    }
}

/// Pump until the screen satisfies `ready`, or fail with it.
async fn until(vdom: &mut VirtualDom, what: &str, ready: impl Fn(&str) -> bool) {
    let mut html = String::new();
    for _ in 0..100 {
        pump(vdom, Duration::from_millis(20)).await;
        html = dioxus_ssr::render(vdom);
        if ready(&html) {
            return;
        }
    }
    panic!("never reached: {what}\n{html}");
}

fn mount(
    screen: Screen,
    old: ReviewDataSet,
    new: ReviewDataSet,
    door: Option<Door>,
) -> (VirtualDom, Rc<RecordingWrites>) {
    let writes = Rc::new(RecordingWrites::default());
    let answers = vec![
        (old.clone(), Duration::ZERO),
        (old, HELD_BACK),
        (new, Duration::ZERO),
    ];
    let vdom = mount_answers(screen, answers, None, writes.clone(), door);
    (vdom, writes)
}

fn mount_answers(
    screen: Screen,
    answers: Vec<(ReviewDataSet, Duration)>,
    stage: Option<Rc<Cell<usize>>>,
    writes: Rc<dyn ReviewWrites>,
    door: Option<Door>,
) -> VirtualDom {
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    let answers = answers
        .into_iter()
        .map(|(data, after)| (FixtureReviewSource::new(data), after))
        .collect();
    let api = ReviewApi {
        reads: Rc::new(TurnSource {
            answers,
            stage,
            turns: RefCell::default(),
        }),
        writes,
    };
    SCREEN.with(|s| *s.borrow_mut() = Some((screen, api, door)));
    IDS.with(|ids| ids.borrow_mut().clear());
    let mut vdom = VirtualDom::new(app);
    note(&vdom.rebuild_to_vec());
    vdom
}

/// The door to `row` in the tree.
fn door_to(row: &SiteRow) -> Door {
    Door::Site {
        key: row.site_key.clone(),
        rule_id: row.rule_id.clone(),
        node_id: row.group_path.get(2).cloned().unwrap_or_default(),
    }
}

/// Press the detail's Confirmed.
fn press_confirmed(vdom: &VirtualDom) {
    let confirm = IDS
        .with(|ids| {
            ids.borrow()
                .get(decide_button_id(TriageState::Confirmed))
                .copied()
        })
        .expect("the detail's Confirmed button");
    let data: Box<dyn Any> = Box::new(dioxus::html::SerializedMouseData::default());
    let platform: Rc<dyn Any> = Rc::new(dioxus::html::PlatformEventData::new(data));
    vdom.runtime().handle_event(
        "click",
        dioxus::dioxus_core::Event::new(platform, true),
        confirm,
    );
}

/// The place in `data` of a row that a Confirmed decides at once, over a stale decision.
fn a_row_to_confirm(data: &ReviewDataSet) -> usize {
    data.rows
        .iter()
        .position(|r: &SiteRow| {
            r.stale_decision.is_some()
                && r.decision.is_none()
                && r.carries.is_empty()
                && r.carried_by.is_none()
                && r.thrown_out_reason.is_none()
        })
        .expect("a row a Confirmed decides at once")
}

/// The store has the Confirmed on the row at `at`, over its stale decision.
fn confirm_in(data: &mut ReviewDataSet, at: usize) {
    let stale = data.rows[at].stale_decision.take().expect("stale");
    data.rows[at].decision = Some(DecisionView {
        id: "dec-000001".to_string(),
        state: DecisionState::Confirmed,
        reason: String::new(),
        scope: Scope::Site,
        inherited_from: None,
        decided_by: "reviewer".to_string(),
        decided_at: "2026-12-05T09:00:00Z".to_string(),
        needed_me: None,
        confirmed_by_client: None,
        replaces: Some(ReplacedDecisionView {
            id: stale.id,
            state: stale.state,
            reason: stale.reason,
            decided_at: stale.decided_at,
        }),
    });
}

/// Two decisions somewhere on the screen: the counter every view reads again after.
async fn decide_twice(vdom: &mut VirtualDom) {
    for _ in 0..2 {
        vdom.in_runtime(|| {
            let mut refresh = REFRESH.with(|r| r.borrow().expect("the counter"));
            refresh += 1;
        });
        pump(vdom, Duration::from_millis(60)).await;
    }
}

/// Mount `screen`, decide twice, and require the newest answer to show and to stay once the older
/// one has landed. `newest` says whether a page shows the newest answer.
async fn stays_on_the_newest(
    screen: Screen,
    old: ReviewDataSet,
    new: ReviewDataSet,
    newest: impl Fn(&str) -> bool,
) {
    let (mut vdom, _) = mount(screen, old, new, None);
    pump(&mut vdom, Duration::from_millis(100)).await;
    assert!(!newest(&dioxus_ssr::render(&vdom)), "the first read is old");
    decide_twice(&mut vdom).await;
    until(&mut vdom, "the newest answer", &newest).await;
    pump(&mut vdom, 2 * HELD_BACK).await;
    let html = dioxus_ssr::render(&vdom);
    assert!(newest(&html), "the older answer came back: {html}");
}

#[tokio::test(flavor = "current_thread")]
async fn the_export_gate_stays_on_its_newest_read() {
    let mut old = dataset_base();
    old.gate = ExportGateView::default();
    old.gate.held.push(HeldRow {
        key: "k1".to_string(),
        path: "src/a.rs".to_string(),
        line: 3,
        rule_id: "API-1".to_string(),
        reason: HoldReason::EvidenceUnverified,
        detail: String::new(),
        node_id: String::new(),
        stopped: None,
    });
    let mut new = dataset_base();
    new.gate = ExportGateView::default();
    stays_on_the_newest(Screen::Gate, old, new, |html| {
        html.contains("the export button")
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn the_escalations_stay_on_their_newest_read() {
    let mut new = dataset_base();
    new.candidates.clear();
    stays_on_the_newest(Screen::Queue, dataset_base(), new, |html| {
        html.contains("review-queue-empty")
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn the_engine_check_stays_on_its_newest_read() {
    let mut new = dataset_base();
    new.engine.cards.clear();
    stays_on_the_newest(Screen::Engine, dataset_base(), new, |html| {
        html.contains(camerata_ui_core::engine_check::NO_CARDS)
    })
    .await;
}

/// The tree: its counts and the open rule's rows are two reads, and both stay on the newest.
#[tokio::test(flavor = "current_thread")]
async fn the_tree_and_its_rows_stay_on_their_newest_reads() {
    let old = dataset_base();
    let at = a_row_to_confirm(&old);
    let row = old.rows[at].clone();
    let mut new = old.clone();
    confirm_in(&mut new, at);
    let root = new
        .tree
        .nodes
        .iter()
        .position(|n| n.parent.is_none())
        .expect("a root node");
    new.tree.nodes[root].label.push_str(" (newest read)");

    let door = door_to(&row);
    let (mut vdom, writes) = mount(Screen::Tree, old, new, Some(door));
    until(&mut vdom, "the row's detail", |html| {
        html.contains("stale: was Confirmed")
    })
    .await;
    // A press in the first moment of a row that a door has brought decides nothing.
    pump(&mut vdom, Duration::from_millis(HANDED_OVER_MS + 50)).await;
    for _ in 0..2 {
        press_confirmed(&vdom);
        pump(&mut vdom, Duration::from_millis(60)).await;
    }
    let decided = writes
        .log
        .borrow()
        .iter()
        .filter(|w| matches!(w, Written::Decision(_)))
        .count();
    assert_eq!(decided, 2, "both presses were written");
    let tree_is_newest = |html: &str| html.contains("(newest read)");
    let rows_are_newest = |html: &str| html.contains("Replaces the earlier Confirmed");
    until(&mut vdom, "the newest answers", |html| {
        tree_is_newest(html) && rows_are_newest(html)
    })
    .await;
    pump(&mut vdom, 2 * HELD_BACK).await;
    let html = dioxus_ssr::render(&vdom);
    assert!(tree_is_newest(&html), "the older tree came back: {html}");
    assert!(rows_are_newest(&html), "the older rows came back: {html}");
}

/// The refused export records its holds on the server and raises the shared counter (#559). The
/// tree wrote nothing itself, but its rows were read before the export: it reads them again, so
/// the open row says that it is held.
#[tokio::test(flavor = "current_thread")]
async fn a_hold_the_export_found_shows_on_the_open_row() {
    let mut old = dataset_base();
    let at = old
        .rows
        .iter()
        .position(|r: &SiteRow| r.decision.is_some() && r.thrown_out_reason.is_none())
        .expect("a decided row");
    old.rows[at].held = None;
    let row = old.rows[at].clone();
    let mut new = old.clone();
    new.rows[at].held = Some(HoldReason::EvidenceUnverified);
    let door = door_to(&row);
    const HELD: &str = "Held from export: evidence unverified. Decide it to release.";
    let (mut vdom, _) = mount(Screen::Tree, old, new, Some(door));
    until(&mut vdom, "the row's detail", |html| {
        html.contains(decide_button_id(TriageState::Confirmed))
    })
    .await;
    assert!(!dioxus_ssr::render(&vdom).contains(HELD));
    decide_twice(&mut vdom).await;
    until(&mut vdom, "the hold in the detail", |html| {
        html.contains(HELD)
    })
    .await;
}
