//! #798 in the tree lane: a fresh decision on a row with a stale decision waiting never retires
//! it silently. Press Confirmed on the real button of the real `TreeHost`: the request names the
//! stale decision it replaces, and the bar says so at once. Read the row back as the server answers
//! it: the detail says what the decision replaced, with the earlier reason in full.

use std::any::Any;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use camerata_api_types::decisions::{DecisionState, Scope};
use camerata_api_types::review_view::{DecisionView, ReplacedDecisionView, SiteRow};
use camerata_ui::review_io::{RecordingWrites, ReviewApi, Written};
use camerata_ui::review_source::FixtureReviewSource;
use camerata_ui_core::test_support::review_fixtures::{dataset_base, ReviewDataSet};
use camerata_ui_core::tree::export::Door;
use camerata_ui_core::triage::TriageState;
use dioxus::dioxus_core::{ElementId, Mutation, Mutations};
use dioxus::prelude::*;

use super::super::site_detail::decide_button_id;
use super::{DoorRequest, ShellRefresh, TreeHost};

thread_local! {
    static DATA: RefCell<Option<ReviewDataSet>> = const { RefCell::new(None) };
    static WRITES: RefCell<Option<Rc<RecordingWrites>>> = const { RefCell::new(None) };
    static DOOR: RefCell<Option<Door>> = const { RefCell::new(None) };
    static IDS: RefCell<HashMap<String, ElementId>> = RefCell::new(HashMap::new());
}

fn app() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    let refresh = use_signal(|| 0u32);
    use_context_provider(|| ShellRefresh(refresh));
    let wanted = DOOR.with(|d| d.borrow().clone());
    let door = use_signal(move || wanted);
    use_context_provider(|| DoorRequest(door));
    let writes = WRITES.with(|w| w.borrow().clone().expect("a write side"));
    let data = DATA.with(|d| d.borrow().clone().expect("a data set"));
    use_context_provider(move || ReviewApi {
        reads: Rc::new(FixtureReviewSource::new(data)),
        writes,
    });
    rsx! { TreeHost {} }
}

/// Every `id` attribute the screen has drawn, by its text.
fn note(m: &Mutations) {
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
    let until = tokio::time::Instant::now() + Duration::from_millis(ms * 4);
    while tokio::time::Instant::now() < until {
        let _ = tokio::time::timeout(Duration::from_millis(10), vdom.wait_for_work()).await;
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
    DATA.with(|d| *d.borrow_mut() = Some(data));
    DOOR.with(|d| {
        *d.borrow_mut() = Some(Door::Site {
            key: row.site_key.clone(),
            rule_id: row.rule_id.clone(),
            node_id: row.group_path.get(2).cloned().unwrap_or_default(),
        })
    });
    IDS.with(|ids| ids.borrow_mut().clear());
    let mut vdom = VirtualDom::new(app);
    note(&vdom.rebuild_to_vec());
    pump(&mut vdom, 200).await;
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
