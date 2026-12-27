//! #1544: the Tree lane feeds the results view's one review timer. The real `TreeHost`, the real
//! door, keys, commit and undo, under the same `ReviewHandle` the Flat view uses: a single row and
//! a group decided in the Tree land in the timer's log with their decision time, and an undo takes
//! the row back out.

use std::any::Any;
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;
use std::time::Duration;

use camerata_api_types::decisions::DecisionState;
use camerata_api_types::review_view::SiteRow;
use camerata_ui::review_io::{RecordingWrites, ReviewApi, Written};
use camerata_ui::review_source::FixtureReviewSource;
use camerata_ui_core::decide_now::HANDED_OVER_MS;
use camerata_ui_core::review_timer::group_key;
use camerata_ui_core::test_support::review_fixtures::dataset_base;
use camerata_ui_core::tree::batch::batch_plan;
use camerata_ui_core::tree::export::Door;
use dioxus::dioxus_core::{ElementId, Mutation, Mutations};
use dioxus::html::{
    Code, Key, Location, Modifiers, SerializedFocusData, SerializedFormData,
    SerializedKeyboardData, SerializedMouseData,
};
use dioxus::prelude::*;

use super::super::review::{use_review_handle, ReviewHandle};
use super::{DoorRequest, ShellRefresh, TreeHost};

thread_local! {
    static WRITES: RefCell<Option<Rc<RecordingWrites>>> = const { RefCell::new(None) };
    static DOOR: RefCell<Option<Door>> = const { RefCell::new(None) };
    static LISTENERS: RefCell<Vec<(String, ElementId)>> = const { RefCell::new(Vec::new()) };
    static REVIEW: RefCell<Option<ReviewHandle>> = const { RefCell::new(None) };
}

/// The tree lane under the results view's timer, as `ScanResults` provides it.
fn app() -> Element {
    let review = use_review_handle();
    REVIEW.with(|r| *r.borrow_mut() = Some(review.clone()));
    use_context_provider(|| review.clone());
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    let refresh = use_signal(|| 0u32);
    use_context_provider(|| ShellRefresh(refresh));
    let wanted = DOOR.with(|d| d.borrow().clone());
    let door = use_signal(move || wanted);
    use_context_provider(|| DoorRequest(door));
    let writes = WRITES.with(|w| w.borrow().clone().expect("a write side"));
    use_context_provider(move || ReviewApi {
        reads: Rc::new(FixtureReviewSource::base()),
        writes,
    });
    rsx! { TreeHost {} }
}

fn review() -> ReviewHandle {
    REVIEW.with(|r| r.borrow().clone().expect("the harness stored its timer"))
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

fn decisions(writes: &RecordingWrites) -> usize {
    writes
        .log
        .borrow()
        .iter()
        .filter(|w| matches!(w, Written::Decision(_)))
        .count()
}

/// Mount the lane with the door on `door`, then press `pressed` in each keyed region until a
/// decision is written or `until` shows in the page.
async fn mount_and_press(
    door: Door,
    pressed: &str,
    until: &str,
) -> (VirtualDom, Rc<RecordingWrites>) {
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    let writes = Rc::new(RecordingWrites::default());
    WRITES.with(|w| *w.borrow_mut() = Some(writes.clone()));
    DOOR.with(|d| *d.borrow_mut() = Some(door));
    LISTENERS.with(|l| l.borrow_mut().clear());
    let mut vdom = VirtualDom::new(app);
    note(&vdom.rebuild_to_vec());
    pump(&mut vdom, 200).await;
    // A press in the first moment of a row that a door has brought decides nothing.
    pump(&mut vdom, HANDED_OVER_MS + 50).await;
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
            key(Key::Character(pressed.to_string())),
        );
        pump(&mut vdom, 80).await;
        if decisions(&writes) > 0 || dioxus_ssr::render(&vdom).contains(until) {
            break;
        }
    }
    (vdom, writes)
}

/// A row the keys decide at once: no place, no hold, no decision, not thrown out.
fn plain_site() -> SiteRow {
    dataset_base()
        .rows
        .iter()
        .find(|r| {
            r.carries.is_empty()
                && r.carried_by.is_none()
                && r.place_id.is_empty()
                && r.held.is_none()
                && r.decision.is_none()
                && r.thrown_out_reason.is_none()
                && !r.needs_own_decision
                && r.group_path.len() == 3
        })
        .cloned()
        .expect("the base set has a plain row")
}

#[tokio::test(flavor = "current_thread")]
async fn a_row_decided_in_the_tree_is_recorded_by_the_one_timer_and_its_undo_takes_it_back() {
    let row = plain_site();
    let (mut vdom, writes) = mount_and_press(
        Door::Site {
            key: row.site_key.clone(),
            rule_id: row.rule_id.clone(),
            node_id: row.group_path[2].clone(),
        },
        "c",
        "\u{0}never\u{0}",
    )
    .await;
    assert_eq!(decisions(&writes), 1, "{:?}", writes.log.borrow());

    // The cursor on the row opened its group, and the decision is the row's record.
    let log = review().log();
    let group = group_key(&row.repo, &row.rule_id);
    assert!(log.review_groups.contains_key(&group), "{log:?}");
    assert!(log.review_rows.contains_key(&row.site_key), "{log:?}");
    assert_eq!(log.review_samples.len(), 1, "one decision event: {log:?}");
    assert!(
        review().saved_log().review_rows.contains_key(&row.site_key),
        "handed to the draft's save"
    );

    // Undo: the bar's button is one of the click listeners the decision added.
    let clicks: Vec<ElementId> = LISTENERS.with(|l| {
        l.borrow()
            .iter()
            .filter(|(n, _)| n == "click")
            .map(|(_, id)| *id)
            .collect()
    });
    for id in clicks.into_iter().rev() {
        send(&vdom, "click", id, Box::new(SerializedMouseData::default()));
        pump(&mut vdom, 60).await;
        if writes
            .log
            .borrow()
            .iter()
            .any(|w| matches!(w, Written::Revoke(_)))
        {
            break;
        }
    }
    assert!(
        writes
            .log
            .borrow()
            .iter()
            .any(|w| matches!(w, Written::Revoke(_))),
        "the undo went through: {:?}",
        writes.log.borrow()
    );
    let log = review().log();
    assert!(
        !log.review_rows.contains_key(&row.site_key),
        "an undone row is no longer reviewed: {log:?}"
    );
}

/// The first sub-group whose Confirm all writes at least two rows and is no place decision.
fn group_with_rows() -> (String, Vec<String>) {
    let ds = dataset_base();
    ds.node_rows
        .iter()
        .filter(|(id, _)| id.starts_with("sub:"))
        .find_map(|(id, idx)| {
            let rows: Vec<SiteRow> = idx.iter().map(|i| ds.rows[*i].clone()).collect();
            let plan = batch_plan(id, &DecisionState::Confirmed, &rows, &BTreeSet::new());
            (plan.keys.len() >= 2 && !plan.is_place_plan()).then(|| (id.clone(), plan.keys))
        })
        .expect("a sub-group with rows to confirm")
}

#[tokio::test(flavor = "current_thread")]
async fn a_group_decided_in_the_tree_records_every_row_it_wrote_as_one_decision() {
    let (node, keys) = group_with_rows();
    let (mut vdom, writes) =
        mount_and_press(Door::Node { id: node.clone() }, "c", "batch-sentence").await;
    pump(&mut vdom, 200).await;
    let html = dioxus_ssr::render(&vdom);
    assert!(
        html.contains("batch-sentence"),
        "the batch prompt opens: {html}"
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
            "all the same mistake".to_string(),
            Vec::new(),
        )),
    );
    pump(&mut vdom, 30).await;
    send(&vdom, "keydown", reason, key(Key::Enter));
    pump(&mut vdom, 120).await;
    assert_eq!(decisions(&writes), 1, "{:?}", writes.log.borrow());

    let log = review().log();
    for k in &keys {
        assert!(log.review_rows.contains_key(k), "{k} is recorded: {log:?}");
    }
    assert_eq!(log.review_rows.len(), keys.len(), "{log:?}");
    assert_eq!(log.review_samples.len(), 1, "one decision event: {log:?}");
    // The batch's time is split evenly: every row carries the same share.
    let shares: BTreeSet<u64> = keys
        .iter()
        .map(|k| log.review_rows[k].review_decision_ms)
        .collect();
    assert_eq!(shares.len(), 1, "{log:?}");
}

#[tokio::test(flavor = "current_thread")]
async fn the_tree_lane_is_a_review_surface_for_the_timers_activity() {
    let row = plain_site();
    let (vdom, _) = mount_and_press(
        Door::Site {
            key: row.site_key.clone(),
            rule_id: row.rule_id.clone(),
            node_id: row.group_path[2].clone(),
        },
        "\u{0}",
        "tree-lane",
    )
    .await;
    let html = dioxus_ssr::render(&vdom);
    let at = html.find("class=\"tree-lane").expect("the lane");
    let tag_end = at + html[at..].find('>').expect("the tag ends");
    assert!(
        html[at..tag_end].contains("data-review-surface"),
        "keys and clicks in the lane count as activity: {}",
        &html[at..tag_end]
    );
}
