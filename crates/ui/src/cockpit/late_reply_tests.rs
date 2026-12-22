//! A write's reply, or a page of rows, that lands late never undoes what the reviewer did since.
//!
//! `stale_read_tests` covers the reads each screen repeats after a decision. This file covers the
//! answers a reviewer can get ahead of on one screen: the reply to a decision while the next
//! reason is being typed, the plan of a batch that was given up for another, a second page of the
//! queue, a verdict pressed twice. Every held answer waits until the test lets it go, so nothing
//! here depends on how fast the machine is.

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use camerata_api_types::decisions::{Decision, NewDecisionReq, RevokeResp};
use camerata_api_types::edits::{ClientAckReq, NewEditReq};
use camerata_api_types::review_view::{
    EngineCheckLane, EngineCheckVerdict, EngineCheckVerdictReq, EscalationBudgetOutcome,
    EscalationBudgetReq, ExportGateView, QueueView, ReviewSettingsView, ReviewShellView, SiteRow,
    SitesPage, TreeView,
};
use camerata_ui::review_io::{RecordingWrites, ReviewApi, ReviewWrites, Written};
use camerata_ui::review_source::{FixtureReviewSource, ReviewSource, SourceFuture};
use camerata_ui_core::test_support::review_fixtures::{dataset_base, ReviewDataSet};
use camerata_ui_core::tree::dom_token;
use camerata_ui_core::tree::export::Door;
use camerata_ui_core::triage::TriageState;
use dioxus::dioxus_core::{AttributeValue, ElementId, Mutation, Mutations};
use dioxus::html::{
    Code, Key, Location, Modifiers, SerializedFocusData, SerializedFormData, SerializedKeyboardData,
};
use dioxus::prelude::*;
use tokio::sync::oneshot;

use super::engine_check::EngineHost;
use super::queue::QueueHost;
use super::site_detail::decide_button_id;
use super::tree::{DoorRequest, ShellRefresh, TreeHost};

/// Answers that wait for the test. While `on`, every answer asked for is held, in order.
#[derive(Default)]
struct Held {
    on: Cell<bool>,
    waiting: RefCell<Vec<Option<oneshot::Sender<()>>>>,
}

impl Held {
    fn hold<'a, T: 'a>(&self, answer: SourceFuture<'a, T>) -> SourceFuture<'a, T> {
        if !self.on.get() {
            return answer;
        }
        let (go, gate) = oneshot::channel();
        self.waiting.borrow_mut().push(Some(go));
        Box::pin(async move {
            let _ = gate.await;
            answer.await
        })
    }

    /// How many answers have been held so far, let go or not.
    fn count(&self) -> usize {
        self.waiting.borrow().len()
    }

    /// Let the `n`th held answer land.
    fn release(&self, n: usize) {
        let go = self.waiting.borrow_mut()[n].take().expect("still held");
        let _ = go.send(());
    }
}

/// The write side: it records as usual and replies when the test says so.
#[derive(Default)]
struct HeldWrites {
    inner: RecordingWrites,
    held: Held,
}

impl ReviewWrites for HeldWrites {
    fn post_decision(
        &self,
        req: NewDecisionReq,
    ) -> SourceFuture<'_, camerata_api_types::decisions::DecisionRecorded> {
        self.held.hold(self.inner.post_decision(req))
    }
    fn revoke_decision<'a>(&'a self, id: &'a str) -> SourceFuture<'a, RevokeResp> {
        self.held.hold(self.inner.revoke_decision(id))
    }
    fn post_edit(
        &self,
        req: NewEditReq,
    ) -> SourceFuture<'_, camerata_api_types::edits::EditRecorded> {
        self.held.hold(self.inner.post_edit(req))
    }
    fn client_ack<'a>(
        &'a self,
        id: &'a str,
        req: ClientAckReq,
    ) -> SourceFuture<'a, camerata_api_types::edits::ClientAckRecorded> {
        self.held.hold(self.inner.client_ack(id, req))
    }
    fn preview_budget(
        &self,
        req: EscalationBudgetReq,
    ) -> SourceFuture<'_, EscalationBudgetOutcome> {
        self.inner.preview_budget(req)
    }
    fn apply_budget(&self, req: EscalationBudgetReq) -> SourceFuture<'_, EscalationBudgetOutcome> {
        self.inner.apply_budget(req)
    }
    fn set_sample_size(
        &self,
        n: usize,
    ) -> SourceFuture<'_, camerata_api_types::review_view::SampleSizeResp> {
        self.inner.set_sample_size(n)
    }
    fn set_stage_model<'a>(&'a self, step: &'a str, model: &'a str) -> SourceFuture<'a, ()> {
        self.inner.set_stage_model(step, model)
    }
    fn post_engine_verdict<'a>(
        &'a self,
        key: &'a str,
        req: EngineCheckVerdictReq,
    ) -> SourceFuture<'a, EngineCheckVerdict> {
        self.held.hold(self.inner.post_engine_verdict(key, req))
    }
    fn set_needed_me<'a>(&'a self, id: &'a str, needed_me: bool) -> SourceFuture<'a, Decision> {
        self.inner.set_needed_me(id, needed_me)
    }
}

/// The read side: the data can change under the screen, and pages of rows can be held.
struct HeldReads {
    now: RefCell<Rc<FixtureReviewSource>>,
    pages: Held,
}

impl HeldReads {
    fn now(&self) -> Rc<FixtureReviewSource> {
        self.now.borrow().clone()
    }
}

impl ReviewSource for HeldReads {
    fn shell(&self) -> SourceFuture<'_, ReviewShellView> {
        let now = self.now();
        Box::pin(async move { now.shell().await })
    }
    fn tree(&self) -> SourceFuture<'_, TreeView> {
        let now = self.now();
        Box::pin(async move { now.tree().await })
    }
    fn sites_page<'a>(
        &'a self,
        node: &'a str,
        cursor: Option<&'a str>,
        limit: usize,
    ) -> SourceFuture<'a, SitesPage> {
        let now = self.now();
        self.pages.hold(Box::pin(async move {
            now.sites_page(node, cursor, limit).await
        }))
    }
    fn queue(&self, below: bool, offset: usize, limit: usize) -> SourceFuture<'_, QueueView> {
        let now = self.now();
        let answer: SourceFuture<'_, QueueView> =
            Box::pin(async move { now.queue(below, offset, limit).await });
        // Only a further page is held: the first page is `stale_read_tests`' subject.
        if offset == 0 {
            return answer;
        }
        self.pages.hold(answer)
    }
    fn engine_check(&self) -> SourceFuture<'_, EngineCheckLane> {
        let now = self.now();
        Box::pin(async move { now.engine_check().await })
    }
    fn export_gate(&self) -> SourceFuture<'_, ExportGateView> {
        let now = self.now();
        Box::pin(async move { now.export_gate().await })
    }
    fn settings(&self) -> SourceFuture<'_, ReviewSettingsView> {
        let now = self.now();
        Box::pin(async move { now.settings().await })
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Lane {
    Tree,
    Queue,
    Engine,
}

thread_local! {
    static SCREEN: RefCell<Option<(Lane, ReviewApi, Option<Door>)>> = const { RefCell::new(None) };
    static REFRESH: RefCell<Option<Signal<u32>>> = const { RefCell::new(None) };
    static TOASTS: RefCell<Option<Signal<Vec<crate::toast::Toast>>>> = const { RefCell::new(None) };
    static IDS: RefCell<HashMap<String, ElementId>> = RefCell::new(HashMap::new());
    static LISTENERS: RefCell<Vec<(String, ElementId)>> = const { RefCell::new(Vec::new()) };
}

fn app() -> Element {
    let (lane, api, wanted) = SCREEN.with(|s| s.borrow().clone().expect("a screen"));
    let toasts = use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    TOASTS.with(|t| *t.borrow_mut() = Some(toasts));
    let refresh = use_signal(|| 0u32);
    REFRESH.with(|r| *r.borrow_mut() = Some(refresh));
    use_context_provider(|| ShellRefresh(refresh));
    let door = use_signal(move || wanted);
    use_context_provider(|| DoorRequest(door));
    use_context_provider(move || api);
    match lane {
        Lane::Tree => rsx! { TreeHost {} },
        Lane::Queue => rsx! { QueueHost {} },
        Lane::Engine => rsx! { EngineHost {} },
    }
}

/// One mounted lane, its two held sides and what the reviewer can do to it.
struct Screen {
    vdom: VirtualDom,
    writes: Rc<HeldWrites>,
    reads: Rc<HeldReads>,
}

impl Screen {
    async fn open(lane: Lane, data: ReviewDataSet, door: Option<Door>) -> Self {
        dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
        let writes = Rc::new(HeldWrites::default());
        let reads = Rc::new(HeldReads {
            now: RefCell::new(Rc::new(FixtureReviewSource::new(data))),
            pages: Held::default(),
        });
        let api = ReviewApi {
            reads: reads.clone(),
            writes: writes.clone(),
        };
        SCREEN.with(|s| *s.borrow_mut() = Some((lane, api, door)));
        IDS.with(|ids| ids.borrow_mut().clear());
        LISTENERS.with(|l| l.borrow_mut().clear());
        let mut screen = Self {
            vdom: VirtualDom::new(app),
            writes,
            reads,
        };
        let first = screen.vdom.rebuild_to_vec();
        note(&first);
        screen.settle().await;
        screen
    }

    /// Run the screen until it has had nothing left to do for a while.
    async fn settle(&mut self) {
        let mut idle = 0;
        while idle < 5 {
            let worked =
                tokio::time::timeout(Duration::from_millis(20), self.vdom.wait_for_work()).await;
            let drawn = self.vdom.render_immediate_to_vec();
            note(&drawn);
            idle = if worked.is_ok() && !drawn.edits.is_empty() {
                0
            } else {
                idle + 1
            };
        }
    }

    fn html(&self) -> String {
        dioxus_ssr::render(&self.vdom)
    }

    async fn send(&mut self, name: &str, id: ElementId, data: Box<dyn Any>) {
        let platform: Rc<dyn Any> = Rc::new(dioxus::html::PlatformEventData::new(data));
        self.vdom
            .runtime()
            .handle_event(name, dioxus::dioxus_core::Event::new(platform, true), id);
        self.settle().await;
    }

    /// Press the button drawn with this `id` attribute.
    async fn click(&mut self, id: &str) {
        let at = IDS
            .with(|ids| ids.borrow().get(id).copied())
            .unwrap_or_else(|| panic!("a button {id}: {}", self.html()));
        self.send(
            "click",
            at,
            Box::new(dioxus::html::SerializedMouseData::default()),
        )
        .await;
    }

    /// The lane's own region: the newest element that listens for both focus and keys and is
    /// not a field of a form.
    fn region(&self) -> ElementId {
        LISTENERS.with(|l| {
            let all = l.borrow();
            all.iter()
                .find(|(n, id)| {
                    n == "focusin" && all.iter().any(|(m, o)| m == "keydown" && o == id)
                })
                .map(|(_, id)| *id)
                .expect("the lane's region")
        })
    }

    /// Put the keyboard on the lane and press `pressed`.
    async fn key(&mut self, pressed: &str) {
        let region = self.region();
        self.send("focusin", region, Box::new(SerializedFocusData::default()))
            .await;
        self.press(pressed).await;
    }

    /// Press `pressed` with the keyboard still on the lane from the press before.
    async fn press(&mut self, pressed: &str) {
        let region = self.region();
        self.send("keydown", region, key_data(pressed)).await;
    }

    /// Type into the newest text box.
    async fn type_text(&mut self, text: &str) {
        let at = newest("input");
        self.send(
            "input",
            at,
            Box::new(SerializedFormData::new(text.to_string(), Vec::new())),
        )
        .await;
    }

    /// Press a key in the newest text box.
    async fn key_in_text(&mut self, pressed: &str) {
        let at = newest("input");
        self.send("keydown", at, key_data(pressed)).await;
    }

    /// Another lane wrote: every view reads again.
    async fn refresh(&mut self) {
        self.vdom.in_runtime(|| {
            let mut refresh = REFRESH.with(|r| r.borrow().expect("the counter"));
            refresh += 1;
        });
        self.settle().await;
    }

    fn written(&self) -> Vec<Written> {
        self.writes.inner.log.borrow().clone()
    }
}

fn newest(name: &str) -> ElementId {
    LISTENERS
        .with(|l| {
            l.borrow()
                .iter()
                .rev()
                .find(|(n, _)| n == name)
                .map(|(_, id)| *id)
        })
        .unwrap_or_else(|| panic!("an element that listens for {name}"))
}

fn key_data(pressed: &str) -> Box<dyn Any> {
    let named = match pressed {
        "ArrowDown" => Key::ArrowDown,
        "Enter" => Key::Enter,
        "Escape" => Key::Escape,
        other => Key::Character(other.to_string()),
    };
    Box::new(SerializedKeyboardData::new(
        named,
        Code::Unidentified,
        Location::Standard,
        false,
        Modifiers::empty(),
        false,
    ))
}

fn note(m: &Mutations) {
    for e in &m.edits {
        match e {
            Mutation::NewEventListener { name, id } => {
                LISTENERS.with(|l| l.borrow_mut().push((name.clone(), *id)));
            }
            Mutation::SetAttribute {
                name: "id",
                value: AttributeValue::Text(text),
                id,
                ..
            } => {
                IDS.with(|ids| ids.borrow_mut().insert(text.clone(), *id));
            }
            _ => {}
        }
    }
}

fn toasts() -> Vec<String> {
    TOASTS.with(|t| {
        t.borrow()
            .as_ref()
            .map(|s| s.peek().iter().map(|t| t.message.clone()).collect())
            .unwrap_or_default()
    })
}

/// A row that a Confirmed decides at once: undecided, alone at its place, kept by the engine.
fn plain(r: &SiteRow) -> bool {
    r.decision.is_none()
        && r.stale_decision.is_none()
        && r.carries.is_empty()
        && r.carried_by.is_none()
        && r.thrown_out_reason.is_none()
}

fn door_to(row: &SiteRow) -> Door {
    Door::Site {
        key: row.site_key.clone(),
        rule_id: row.rule_id.clone(),
        node_id: row.group_path.get(2).cloned().unwrap_or_default(),
    }
}

const TYPED: &str = "the caller already checks the owner";

// ── The tree ──────────────────────────────────────────────────────────────────────────────

async fn tree_on_a_plain_row() -> Screen {
    let ds = dataset_base();
    let row = ds.rows.iter().find(|r| plain(r)).expect("a plain row");
    let door = door_to(row);
    Screen::open(Lane::Tree, ds, Some(door)).await
}

/// Confirm a row, then open a reason prompt and type while the Confirmed is still on its way.
/// Its reply used to close whatever prompt was open, and the typed reason went with it.
#[tokio::test(flavor = "current_thread")]
async fn a_decisions_late_reply_leaves_the_reason_being_typed_in_the_tree() {
    let mut s = tree_on_a_plain_row().await;
    s.writes.held.on.set(true);
    s.click(decide_button_id(TriageState::Confirmed)).await;
    assert_eq!(s.writes.held.count(), 1, "the decision is on its way");
    s.click(decide_button_id(TriageState::FalsePositive)).await;
    s.type_text(TYPED).await;
    assert!(s.html().contains(TYPED), "the reason shows: {}", s.html());

    s.writes.held.release(0);
    s.settle().await;
    let html = s.html();
    assert!(html.contains(TYPED), "the typed reason is gone: {html}");
    assert!(
        html.contains("1 row confirmed."),
        "the bar still says what landed: {html}"
    );
}

/// The refusal of an earlier decision is not an error of the prompt that is open now.
#[tokio::test(flavor = "current_thread")]
async fn a_decisions_late_refusal_is_not_shown_in_another_prompt_of_the_tree() {
    let mut s = tree_on_a_plain_row().await;
    s.writes.held.on.set(true);
    *s.writes.inner.refuse.borrow_mut() = Some("The server is busy.".to_string());
    s.click(decide_button_id(TriageState::Confirmed)).await;
    s.click(decide_button_id(TriageState::FalsePositive)).await;
    s.type_text(TYPED).await;

    s.writes.held.release(0);
    s.settle().await;
    let html = s.html();
    assert_eq!(toasts(), vec!["The server is busy.".to_string()], "{html}");
    assert!(html.contains(TYPED), "the prompt stays: {html}");
    assert!(
        !html.contains("The server is busy."),
        "the open prompt shows a refusal that is not its own: {html}"
    );
}

async fn tree_on_a_group() -> Screen {
    let ds = dataset_base();
    let node = ds
        .rows
        .iter()
        .find(|r| r.stale_decision.is_some() && plain_but_stale(r))
        .and_then(|r| r.group_path.get(2).cloned())
        .expect("a sub-group with open rows");
    Screen::open(Lane::Tree, ds, Some(Door::Node { id: node })).await
}

fn plain_but_stale(r: &SiteRow) -> bool {
    r.decision.is_none()
        && r.carries.is_empty()
        && r.carried_by.is_none()
        && r.thrown_out_reason.is_none()
}

/// `C` on a group, given up for `F` while the rows are read for the plan: the late plan of the
/// `C` used to open the Confirm prompt over the False positive the reviewer had asked for.
#[tokio::test(flavor = "current_thread")]
async fn a_batch_given_up_for_another_never_opens_its_own_prompt() {
    let mut s = tree_on_a_group().await;
    s.reads.pages.on.set(true);
    s.key("c").await;
    let first = s.reads.pages.count();
    assert!(first > 0, "the plan is being read: {}", s.html());
    s.press("f").await;
    assert!(s.reads.pages.count() > first, "the second plan is read too");

    s.reads.pages.on.set(false);
    for n in 0..first {
        s.reads.pages.release(n);
    }
    s.settle().await;
    let html = s.html();
    assert!(
        !html.contains("batch-sentence"),
        "the given-up Confirm opened its prompt: {html}"
    );

    for n in first..s.reads.pages.count() {
        s.reads.pages.release(n);
    }
    s.settle().await;
    let html = s.html();
    assert!(
        html.contains("batch-sentence") && html.contains(TriageState::FalsePositive.label()),
        "the batch the reviewer asked for opens: {html}"
    );
}

/// A refused batch used to put its own prompt back over the one opened since.
#[tokio::test(flavor = "current_thread")]
async fn a_batchs_late_refusal_leaves_the_prompt_opened_since() {
    let mut s = tree_on_a_group().await;
    s.key("c").await;
    s.type_text("the first reason").await;
    s.writes.held.on.set(true);
    *s.writes.inner.refuse.borrow_mut() = Some("The server is busy.".to_string());
    s.key_in_text("Enter").await;
    assert_eq!(s.writes.held.count(), 1, "the batch is on its way");
    s.key_in_text("Escape").await;
    s.key("f").await;
    s.type_text(TYPED).await;
    assert!(s.html().contains(TYPED), "{}", s.html());

    s.writes.held.release(0);
    s.settle().await;
    let html = s.html();
    assert!(html.contains(TYPED), "the typed reason is gone: {html}");
    assert!(
        !html.contains("the first reason"),
        "the refused batch came back: {html}"
    );
    assert_eq!(toasts(), vec!["The server is busy.".to_string()]);
}

/// The site detail's forms: an edit committed on one row must not close the form opened on the
/// next one.
#[tokio::test(flavor = "current_thread")]
async fn an_edits_late_reply_leaves_the_form_opened_on_the_next_row() {
    let mut ds = dataset_base();
    // Two plain rows side by side in one sub-group, so ArrowDown goes from one to the other.
    let keys = ds
        .node_rows
        .iter()
        .find_map(|(node, at)| {
            let pair = at
                .windows(2)
                .find(|w| w.iter().all(|i| plain(&ds.rows[*i])))?;
            let first = &ds.rows[pair[0]];
            (first.group_path.get(2) == Some(node)).then(|| {
                pair.iter()
                    .map(|i| ds.rows[*i].site_key.clone())
                    .collect::<Vec<_>>()
            })
        })
        .expect("two plain rows side by side");
    for r in &mut ds.rows {
        if keys.contains(&r.site_key) {
            r.headline = format!(
                "Row {}",
                keys.iter().position(|k| *k == r.site_key).unwrap()
            );
        }
    }
    let row = ds
        .rows
        .iter()
        .find(|r| r.site_key == keys[0])
        .unwrap()
        .clone();
    let mut s = Screen::open(Lane::Tree, ds, Some(door_to(&row))).await;
    s.writes.held.on.set(true);
    s.key("e").await;
    s.key("h").await;
    assert!(
        s.html().contains("site-detail-form"),
        "the edit form opens: {}",
        s.html()
    );
    // The value, then the reason; the reason box is the newest text box.
    s.type_text("the first reason").await;
    let inputs = LISTENERS.with(|l| {
        l.borrow()
            .iter()
            .filter(|(n, _)| n == "input")
            .map(|(_, id)| *id)
            .collect::<Vec<_>>()
    });
    let value = inputs[inputs.len() - 2];
    s.send(
        "input",
        value,
        Box::new(SerializedFormData::new(
            "a clearer headline".to_string(),
            Vec::new(),
        )),
    )
    .await;
    s.key_in_text("Enter").await;
    assert_eq!(
        s.writes.held.count(),
        1,
        "the edit is on its way: {}",
        s.html()
    );

    s.key("ArrowDown").await;
    s.key("e").await;
    s.key("h").await;
    s.type_text(TYPED).await;
    assert!(s.html().contains(TYPED), "{}", s.html());
    s.writes.held.release(0);
    s.settle().await;
    let html = s.html();
    assert!(
        html.contains("site-detail-form") && html.contains(TYPED),
        "the form opened since is gone: {html}"
    );
}

// ── The queue ─────────────────────────────────────────────────────────────────────────────

#[tokio::test(flavor = "current_thread")]
async fn a_decisions_late_reply_leaves_the_reason_being_typed_in_the_queue() {
    let mut s = Screen::open(Lane::Queue, dataset_with_plain_candidates(), None).await;
    s.key("ArrowDown").await;
    s.writes.held.on.set(true);
    s.click(decide_button_id(TriageState::Confirmed)).await;
    assert_eq!(s.writes.held.count(), 1, "the decision is on its way");
    s.click(decide_button_id(TriageState::FalsePositive)).await;
    s.type_text(TYPED).await;
    assert!(s.html().contains(TYPED), "{}", s.html());

    s.writes.held.release(0);
    s.settle().await;
    let html = s.html();
    assert!(html.contains(TYPED), "the typed reason is gone: {html}");
}

/// The base set with only the candidates a Confirmed decides at once.
fn dataset_with_plain_candidates() -> ReviewDataSet {
    let mut ds = dataset_base();
    let plain_keys: std::collections::BTreeSet<String> = ds
        .rows
        .iter()
        .filter(|r| plain(r))
        .map(|r| r.site_key.clone())
        .collect();
    ds.candidates.retain(|c| plain_keys.contains(&c.key));
    ds
}

/// The base set with a candidate for every plain row: the first is escalated, the rest are below
/// the line and take more than one page.
fn many_below() -> ReviewDataSet {
    let mut ds = dataset_base();
    let like = ds.candidates[0].clone();
    ds.candidates = ds
        .rows
        .iter()
        .filter(|r| plain(r))
        .enumerate()
        .map(|(i, r)| camerata_api_types::review::EscalationCandidate {
            key: r.site_key.clone(),
            node_id: r.group_path.get(1).cloned().unwrap_or_default(),
            global_rank: i as u32 + 1,
            slot: i as u32 + 1,
            escalated: i < 2,
            ..like.clone()
        })
        .collect();
    assert!(ds.candidates.len() > 102, "more than one page below");
    ds
}

/// "Show 100 more" below the line, and a decision before the page lands: the page used to be
/// added to the queue as it was before the decision, which put the old rows back.
#[tokio::test(flavor = "current_thread")]
async fn a_late_page_below_the_line_does_not_bring_the_queue_before_a_decision_back() {
    let ds = many_below();
    let mut s = Screen::open(Lane::Queue, ds.clone(), None).await;
    let first = ds.candidates[0].key.clone();
    let row_id = |k: &str| format!("id=\"queue-row-{}\"", dom_token(k));
    assert!(s.html().contains(&row_id(&first)), "{}", s.html());
    s.reads.pages.on.set(true);
    s.click(super::queue::SHOW_BELOW_ID).await;
    s.click(super::queue::MORE_BELOW_ID).await;
    assert_eq!(s.reads.pages.count(), 1, "the page is on its way");

    // Another lane decided the first row: the server's queue no longer has it.
    let mut after = ds;
    after.candidates.remove(0);
    *s.reads.now.borrow_mut() = Rc::new(FixtureReviewSource::new(after));
    s.refresh().await;
    assert!(!s.html().contains(&row_id(&first)), "the decided row left");

    s.reads.pages.on.set(false);
    s.reads.pages.release(0);
    s.settle().await;
    assert!(
        !s.html().contains(&row_id(&first)),
        "the late page brought the decided row back"
    );
}

// ── The engine check ──────────────────────────────────────────────────────────────────────

/// The base set's cards with no answer yet.
fn open_cards() -> ReviewDataSet {
    let mut ds = dataset_base();
    let like = ds
        .engine
        .cards
        .iter()
        .find(|c| c.verdict.is_none() && c.site.thrown_out_reason.is_none())
        .expect("an unanswered card")
        .clone();
    let rows: Vec<SiteRow> = ds
        .rows
        .iter()
        .filter(|r| plain(r))
        .take(4)
        .cloned()
        .collect();
    ds.engine.cards = rows
        .into_iter()
        .map(|site| camerata_api_types::review_view::EngineCheckCard {
            site,
            ..like.clone()
        })
        .collect();
    ds
}

fn verdicts(s: &Screen) -> usize {
    s.written()
        .iter()
        .filter(|w| matches!(w, Written::EngineVerdict(..)))
        .count()
}

fn shows_card(s: &Screen, ds: &ReviewDataSet, n: usize) -> bool {
    s.html().contains(&format!(
        "data-card=\"{}\"",
        dom_token(&ds.engine.cards[n].site.site_key)
    ))
}

/// Yes pressed twice before the first is stored is one Yes: the second used to answer the same
/// card again, and the two replies then moved two cards on, past one nobody answered.
#[tokio::test(flavor = "current_thread")]
async fn a_second_yes_while_the_first_is_stored_answers_nothing_and_skips_no_card() {
    let ds = open_cards();
    let mut s = Screen::open(Lane::Engine, ds.clone(), None).await;
    assert!(shows_card(&s, &ds, 0), "{}", s.html());
    s.writes.held.on.set(true);
    s.key("y").await;
    s.key("y").await;
    for n in 0..s.writes.held.count() {
        s.writes.held.release(n);
    }
    s.settle().await;
    assert_eq!(verdicts(&s), 1, "one card was answered once");
    assert!(shows_card(&s, &ds, 1), "the next card shows: {}", s.html());
}

/// Yes, then the next card, then No on it, all before the Yes is stored: its reply used to close
/// the list just opened and move on from a card the reviewer was still answering.
#[tokio::test(flavor = "current_thread")]
async fn a_late_yes_leaves_the_card_the_reviewer_moved_on_to() {
    let ds = open_cards();
    let mut s = Screen::open(Lane::Engine, ds.clone(), None).await;
    s.writes.held.on.set(true);
    s.key("y").await;
    s.key("ArrowDown").await;
    assert!(shows_card(&s, &ds, 1), "on the next card: {}", s.html());
    s.key("n").await;
    let picking = |html: &str| html.contains("1 to 8 pick what was wrong");
    assert!(picking(&s.html()), "the list is open: {}", s.html());

    s.writes.held.release(0);
    s.settle().await;
    assert!(shows_card(&s, &ds, 1), "still on that card: {}", s.html());
    assert!(picking(&s.html()), "the list stays open: {}", s.html());
}

/// The merge picker lists the rows of the card it is opened on, never those of the card before.
#[tokio::test(flavor = "current_thread")]
async fn a_late_list_of_merge_targets_never_lands_on_another_card() {
    let mut ds = open_cards();
    // The second card is in another sub-group than the first.
    let group = |r: &SiteRow| r.group_path.get(2).cloned();
    let first = group(&ds.engine.cards[0].site);
    let other = ds
        .rows
        .iter()
        .find(|r| plain(r) && group(r) != first && group(r).is_some())
        .expect("a row of another sub-group")
        .clone();
    ds.engine.cards[1].site = other.clone();
    let in_group = |g: &Option<String>, not: &str| {
        ds.rows
            .iter()
            .filter(|r| group(r) == *g && r.site_key != not)
            .map(|r| r.site_key.clone())
            .collect::<Vec<_>>()
    };
    let olds = in_group(&first, &ds.engine.cards[0].site.site_key);
    let news = in_group(&group(&other), &other.site_key);
    let old_only = olds
        .iter()
        .find(|k| !news.contains(k))
        .expect("a row only the first card's group has")
        .clone();

    let mut s = Screen::open(Lane::Engine, ds.clone(), None).await;
    s.reads.pages.on.set(true);
    s.key("m").await;
    s.key_in_text("Escape").await;
    s.key("ArrowDown").await;
    s.key("m").await;
    assert_eq!(s.reads.pages.count(), 2, "one list asked for per card");
    s.reads.pages.release(1);
    s.settle().await;
    let html = s.html();
    assert!(
        news.iter()
            .any(|k| html.contains(&format!("value=\"{k}\""))),
        "the picker offers this card's own group: {html}"
    );
    s.reads.pages.release(0);
    s.settle().await;
    assert!(shows_card(&s, &ds, 1));
    let html = s.html();
    let lists = &html[html.find("engine-card\"").expect("the card")..];
    assert!(
        !lists.contains(&format!("value=\"{old_only}\"")),
        "the picker offers rows of the card before: {lists}"
    );
}
