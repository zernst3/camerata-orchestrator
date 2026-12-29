//! #798 in the tree lane: a fresh decision on a row with a stale decision waiting never retires
//! it silently. Press Confirmed on the real button of the real `TreeHost`: the request names the
//! stale decision it replaces, and the bar says so at once. Read the row back as the server answers
//! it: the detail says what the decision replaced, with the earlier reason in full.

use std::any::Any;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use camerata_api_types::decisions::{DecisionState, Scope, REPLACES_CHANGED_MESSAGE};
use camerata_api_types::review_view::{DecisionView, ReplacedDecisionView, SiteRow};
use camerata_ui::review_io::{RecordingWrites, ReviewApi, Written};
use camerata_ui::review_source::FixtureReviewSource;
use camerata_ui_core::decide_now::HANDED_OVER_MS;
use camerata_ui_core::edits::LineAction;
use camerata_ui_core::test_support::review_fixtures::{dataset_base, ReviewDataSet};
use camerata_ui_core::tree::export::Door;
use camerata_ui_core::triage::TriageState;
use dioxus::dioxus_core::{ElementId, Mutation, Mutations};
use dioxus::html::{
    Code, Key, Location, Modifiers, SerializedFocusData, SerializedFormData, SerializedKeyboardData,
};
use dioxus::prelude::*;

use super::super::site_detail::{decide_button_id, stale_decision_button_id};
use super::{DoorRequest, ShellRefresh, TreeHost};

thread_local! {
    static WRITES: RefCell<Option<Rc<RecordingWrites>>> = const { RefCell::new(None) };
    static READS: RefCell<Option<Rc<FixtureReviewSource>>> = const { RefCell::new(None) };
    static DOOR: RefCell<Option<Door>> = const { RefCell::new(None) };
    static IDS: RefCell<HashMap<String, ElementId>> = RefCell::new(HashMap::new());
    static TOASTS: RefCell<Option<Signal<Vec<crate::toast::Toast>>>> = const { RefCell::new(None) };
    static LISTENERS: RefCell<Vec<(String, ElementId)>> = const { RefCell::new(Vec::new()) };
}

fn app() -> Element {
    let toasts = use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    TOASTS.with(|t| *t.borrow_mut() = Some(toasts));
    let refresh = use_signal(|| 0u32);
    use_context_provider(|| ShellRefresh(refresh));
    let wanted = DOOR.with(|d| d.borrow().clone());
    let door = use_signal(move || wanted);
    use_context_provider(|| DoorRequest(door));
    let writes = WRITES.with(|w| w.borrow().clone().expect("a write side"));
    let reads = READS.with(|r| r.borrow().clone().expect("a read side"));
    use_context_provider(move || ReviewApi { reads, writes });
    rsx! { TreeHost {} }
}

/// Every `id` attribute the screen has drawn, by its text, and every listener it set.
fn note(m: &Mutations) {
    LISTENERS.with(|l| {
        let mut l = l.borrow_mut();
        for e in &m.edits {
            if let Mutation::NewEventListener { name, id } = e {
                l.push((name.clone(), *id));
            }
        }
    });
    IDS.with(|ids| {
        let mut ids = ids.borrow_mut();
        for e in &m.edits {
            if let Mutation::SetAttribute {
                name: "id",
                value: dioxus::dioxus_core::AttributeValue::Text(text),
                id,
                ..
            } = e
            {
                ids.insert(text.clone(), *id);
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

fn click(vdom: &VirtualDom, id: ElementId) {
    let data: Box<dyn Any> = Box::new(dioxus::html::SerializedMouseData::default());
    let platform: Rc<dyn Any> = Rc::new(dioxus::html::PlatformEventData::new(data));
    vdom.runtime()
        .handle_event("click", dioxus::dioxus_core::Event::new(platform, true), id);
}

/// A row of the base set with a stale decision waiting, that a Confirmed decides at once (it
/// carries no other rule, so no place question).
fn stale_row(ds: &ReviewDataSet) -> SiteRow {
    ds.rows
        .iter()
        .find(|r| {
            r.stale_decision.is_some()
                && r.decision.is_none()
                && r.carries.is_empty()
                && r.carried_by.is_none()
                && r.thrown_out_reason.is_none()
        })
        .expect("the base set has a row with a stale decision")
        .clone()
}

/// Mount the tree with `data`, the door on `row`, and wait for its detail.
async fn open_on(data: ReviewDataSet, row: &SiteRow) -> (VirtualDom, Rc<RecordingWrites>) {
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    let writes = Rc::new(RecordingWrites::default());
    WRITES.with(|w| *w.borrow_mut() = Some(writes.clone()));
    READS.with(|r| *r.borrow_mut() = Some(Rc::new(FixtureReviewSource::new(data))));
    DOOR.with(|d| {
        *d.borrow_mut() = Some(Door::Site {
            key: row.site_key.clone(),
            rule_id: row.rule_id.clone(),
            node_id: row.group_path.get(2).cloned().unwrap_or_default(),
        })
    });
    IDS.with(|ids| ids.borrow_mut().clear());
    LISTENERS.with(|l| l.borrow_mut().clear());
    let mut vdom = VirtualDom::new(app);
    note(&vdom.rebuild_to_vec());
    pump(&mut vdom, 200).await;
    // A press in the first moment of a row that a door has brought decides nothing.
    pump(&mut vdom, HANDED_OVER_MS + 50).await;
    (vdom, writes)
}

#[tokio::test(flavor = "current_thread")]
async fn confirming_a_row_with_a_stale_decision_names_it_in_the_request_the_bar_and_the_detail() {
    let ds = dataset_base();
    let row = stale_row(&ds);
    let stale = row.stale_decision.clone().unwrap();
    let date = camerata_ui_core::tree::short_date(&stale.decided_at);
    assert!(!date.is_empty(), "the fixture's stamp has a date");

    let (mut vdom, writes) = open_on(ds.clone(), &row).await;
    let html = dioxus_ssr::render(&vdom);
    assert!(
        html.contains("stale: was Confirmed"),
        "the detail shows the stale decision: {html}"
    );

    // Press the real Confirmed button of the detail.
    let confirm = IDS
        .with(|ids| {
            ids.borrow()
                .get(decide_button_id(TriageState::Confirmed))
                .copied()
        })
        .expect("the detail's Confirmed button");
    click(&vdom, confirm);
    pump(&mut vdom, 120).await;

    let written: Vec<_> = writes
        .log
        .borrow()
        .iter()
        .filter_map(|w| match w {
            Written::Decision(req) => Some(req.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(written.len(), 1, "one decision: {written:?}");
    let req = &written[0];
    assert_eq!(req.scope, Scope::Site);
    assert_eq!(req.key, row.site_key);
    assert_eq!(req.state, DecisionState::Confirmed);
    assert_eq!(
        req.replaces.as_deref(),
        Some(stale.id.as_str()),
        "the request names the stale decision it replaces"
    );

    // The bar says it at the moment it happens.
    let html = dioxus_ssr::render(&vdom);
    let said = format!("1 row confirmed. It replaces the earlier Confirmed of {date}.");
    assert!(html.contains(&said), "the bar says {said:?}: {html}");

    // The row as the server answers it now: decided, nothing stale, the earlier one named.
    let mut after = ds;
    let at = after
        .rows
        .iter()
        .position(|r| r.site_key == row.site_key)
        .unwrap();
    after.rows[at].stale_decision = None;
    after.rows[at].decision = Some(DecisionView {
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
            id: stale.id.clone(),
            state: stale.state.clone(),
            reason: stale.reason.clone(),
            decided_at: stale.decided_at.clone(),
        }),
    });
    let (vdom, _) = open_on(after, &row).await;
    let html = dioxus_ssr::render(&vdom);
    let line = format!("Replaces the earlier Confirmed of {date}: {}", stale.reason);
    assert!(html.contains(&line), "the detail says {line:?}: {html}");
    assert!(!html.contains("stale: was Confirmed"), "{html}");
}

#[tokio::test(flavor = "current_thread")]
async fn a_replaced_decision_with_no_reason_says_so_in_the_detail() {
    let mut ds = dataset_base();
    let row = stale_row(&ds);
    let at = ds
        .rows
        .iter()
        .position(|r| r.site_key == row.site_key)
        .unwrap();
    ds.rows[at].stale_decision = None;
    ds.rows[at].decision = Some(DecisionView {
        id: "dec-000002".to_string(),
        state: DecisionState::FalsePositive,
        reason: "the input is a constant".to_string(),
        scope: Scope::Site,
        inherited_from: None,
        decided_by: "reviewer".to_string(),
        decided_at: "2026-12-05T09:00:00Z".to_string(),
        needed_me: None,
        confirmed_by_client: None,
        replaces: Some(ReplacedDecisionView {
            id: "dec-old".to_string(),
            state: DecisionState::TechDebtLater,
            reason: String::new(),
            decided_at: "2026-11-05T09:00:00Z".to_string(),
        }),
    });
    let (vdom, _) = open_on(ds, &row).await;
    let html = dioxus_ssr::render(&vdom);
    assert!(
        html.contains("Replaces the earlier Tech debt, later of 11-05: no reason given."),
        "{html}"
    );
}

/// What the toasts say, in order.
fn toasts() -> Vec<String> {
    TOASTS.with(|t| {
        t.borrow()
            .as_ref()
            .map(|s| s.peek().iter().map(|t| t.message.clone()).collect())
            .unwrap_or_default()
    })
}

/// How many pages of sites the lane has read so far.
fn sites_reads() -> usize {
    READS.with(|r| {
        r.borrow()
            .as_ref()
            .expect("a read side")
            .calls()
            .iter()
            .filter(|c| c.as_str() == "sites_page")
            .count()
    })
}

/// The detail's Confirmed button, as drawn.
fn confirmed_button() -> ElementId {
    IDS.with(|ids| {
        ids.borrow()
            .get(decide_button_id(TriageState::Confirmed))
            .copied()
    })
    .expect("the detail's Confirmed button")
}

/// The server refuses a decision whose `replaces` names a stale decision that is no longer the
/// one waiting (another tab decided or discarded it). The lane shows the refusal and reads its
/// rows again, so the row is redrawn as it is now; it used to keep the out-of-date row, and every
/// later press sent the same `replaces` and was refused the same way.
#[tokio::test(flavor = "current_thread")]
async fn a_refusal_because_the_stale_decision_changed_reads_the_lane_again() {
    let ds = dataset_base();
    let row = stale_row(&ds);
    let (mut vdom, writes) = open_on(ds, &row).await;
    *writes.refuse.borrow_mut() = Some(REPLACES_CHANGED_MESSAGE.to_string());
    let before = sites_reads();
    assert!(before > 0, "the lane read its sites");

    click(&vdom, confirmed_button());
    pump(&mut vdom, 120).await;

    assert_eq!(
        toasts(),
        vec![REPLACES_CHANGED_MESSAGE.to_string()],
        "the refusal is shown"
    );
    assert!(
        sites_reads() > before,
        "the lane reads its sites again after the refusal ({before} reads before, {} after)",
        sites_reads()
    );
}

/// Any other refusal leaves the rows as they are: only a row known to be out of date is read
/// again.
#[tokio::test(flavor = "current_thread")]
async fn another_refusal_does_not_read_the_lane_again() {
    let ds = dataset_base();
    let row = stale_row(&ds);
    let (mut vdom, writes) = open_on(ds, &row).await;
    *writes.refuse.borrow_mut() = Some("The server is busy.".to_string());
    let before = sites_reads();

    click(&vdom, confirmed_button());
    pump(&mut vdom, 120).await;

    assert_eq!(toasts(), vec!["The server is busy.".to_string()]);
    assert_eq!(sites_reads(), before, "no read after another refusal");
}

/// The detail's Reapply on a stale decision posts through the same route, so it meets the same
/// refusal when the stale decision it reapplies is no longer the one waiting (#1012). The detail
/// shows the refusal and the lane reads its rows again, as the Confirmed button's refusal does;
/// without the read the stale line stayed and every Reapply was refused the same way.
#[tokio::test(flavor = "current_thread")]
async fn a_reapply_refused_because_the_stale_decision_changed_reads_the_lane_again() {
    let ds = dataset_base();
    let row = stale_row(&ds);
    let (mut vdom, writes) = open_on(ds, &row).await;
    *writes.refuse.borrow_mut() = Some(REPLACES_CHANGED_MESSAGE.to_string());
    let before = sites_reads();
    assert!(before > 0, "the lane read its sites");
    let reapply = IDS
        .with(|ids| {
            ids.borrow()
                .get(stale_decision_button_id(LineAction::Reapply))
                .copied()
        })
        .unwrap_or_else(|| {
            panic!(
                "the stale decision's Reapply: {}",
                dioxus_ssr::render(&vdom)
            )
        });

    click(&vdom, reapply);
    pump(&mut vdom, 120).await;

    // The Reapply reached the write side and was refused there (a refused write records nothing).
    assert!(writes.log.borrow().is_empty(), "nothing was recorded");
    let html = dioxus_ssr::render(&vdom);
    assert!(
        html.contains(REPLACES_CHANGED_MESSAGE),
        "the detail shows the refusal: {html}"
    );
    assert!(
        sites_reads() > before,
        "the lane reads its sites again after the refusal ({before} reads before, {} after)",
        sites_reads()
    );
}

fn send(vdom: &VirtualDom, name: &str, id: ElementId, data: Box<dyn Any>) {
    let platform: Rc<dyn Any> = Rc::new(dioxus::html::PlatformEventData::new(data));
    vdom.runtime()
        .handle_event(name, dioxus::dioxus_core::Event::new(platform, true), id);
}

fn key(pressed: Key) -> Box<dyn Any> {
    Box::new(SerializedKeyboardData::new(
        pressed,
        Code::Unidentified,
        Location::Standard,
        false,
        Modifiers::empty(),
        false,
    ))
}

/// The elements that listen for both focus and keys: the tree's region, and the site detail.
fn keyed_regions() -> Vec<ElementId> {
    LISTENERS.with(|l| {
        let all = l.borrow();
        let mut ids: Vec<ElementId> = all
            .iter()
            .filter(|(n, id)| n == "focusin" && all.iter().any(|(m, o)| m == "keydown" && o == id))
            .map(|(_, id)| *id)
            .collect();
        ids.dedup();
        ids
    })
}

/// A group decision whose rows replace stale decisions says how many in its bar: Confirm all on
/// a sub-group of the real `TreeHost` (the door opens the node, "c" raises the batch prompt, the
/// reason and Enter commit it) with the write side answering that 2 rows replaced one.
#[tokio::test(flavor = "current_thread")]
async fn confirm_all_on_a_group_says_how_many_rows_replace_an_earlier_decision() {
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    let ds = dataset_base();
    let row = stale_row(&ds);
    let node = row.group_path.get(2).cloned().expect("the row's sub-group");
    let writes = Rc::new(RecordingWrites::default());
    *writes.replaced.borrow_mut() = 2;
    WRITES.with(|w| *w.borrow_mut() = Some(writes.clone()));
    READS.with(|r| *r.borrow_mut() = Some(Rc::new(FixtureReviewSource::new(ds))));
    DOOR.with(|d| *d.borrow_mut() = Some(Door::Node { id: node.clone() }));
    IDS.with(|ids| ids.borrow_mut().clear());
    LISTENERS.with(|l| l.borrow_mut().clear());
    let mut vdom = VirtualDom::new(app);
    note(&vdom.rebuild_to_vec());
    pump(&mut vdom, 200).await;
    // A press in the first moment of a row that a door has brought decides nothing.
    pump(&mut vdom, HANDED_OVER_MS + 50).await;

    // The door put the cursor on the sub-group; arm the keys and press "c" (Confirm all).
    let mut asked = false;
    for region in keyed_regions().into_iter().rev() {
        send(
            &vdom,
            "focusin",
            region,
            Box::new(SerializedFocusData::default()),
        );
        pump(&mut vdom, 30).await;
        send(
            &vdom,
            "keydown",
            region,
            key(Key::Character("c".to_string())),
        );
        pump(&mut vdom, 120).await;
        if dioxus_ssr::render(&vdom).contains("batch-sentence") {
            asked = true;
            break;
        }
    }
    assert!(
        asked,
        "the batch prompt opens: {}",
        dioxus_ssr::render(&vdom)
    );

    // The reason, then Enter in the reason box: the commit.
    let reason = LISTENERS
        .with(|l| {
            l.borrow()
                .iter()
                .rev()
                .find(|(n, _)| n == "input")
                .map(|(_, id)| *id)
        })
        .expect("the reason box");
    send(
        &vdom,
        "input",
        reason,
        Box::new(SerializedFormData::new(
            "the same pattern everywhere".to_string(),
            Vec::new(),
        )),
    );
    pump(&mut vdom, HANDED_OVER_MS + 50).await;
    send(&vdom, "keydown", reason, key(Key::Enter));
    pump(&mut vdom, 120).await;

    let groups: Vec<_> = writes
        .log
        .borrow()
        .iter()
        .filter_map(|w| match w {
            Written::Decision(req) if matches!(req.scope, Scope::Node(_)) => Some(req.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(groups.len(), 1, "one group decision: {groups:?}");
    assert_eq!(groups[0].state, DecisionState::Confirmed);

    let html = dioxus_ssr::render(&vdom);
    let dock = &html[html.find("tree-undo-dock").expect("the dock")..];
    let dock = &dock[..dock.find("</div></div>").unwrap_or(dock.len())];
    assert!(
        dock.contains("rows confirmed. 2 of them replace an earlier decision."),
        "the bar says how many rows replaced an earlier decision: {dock}"
    );
}
