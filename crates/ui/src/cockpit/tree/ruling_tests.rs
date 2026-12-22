//! #333 in the tree lane: a False positive or an Ignored on a row that carries other rules asks
//! "What are you ruling out?", and by default rules out only the row's own rule (the server
//! refuses a closing place ruling over several rules that does not say it is about the whole
//! place). The real `TreeHost`, the real door, the real keys and the real commit.

use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use camerata_api_types::decisions::{DecisionState, RulingScope, Scope};
use camerata_ui::review_io::{RecordingWrites, ReviewApi, Written};
use camerata_ui::review_source::FixtureReviewSource;
use camerata_ui_core::test_support::review_fixtures::dataset_base;
use camerata_ui_core::tree::export::Door;
use dioxus::dioxus_core::{AttributeValue, ElementId, Mutation, Mutations};
use dioxus::html::{
    Code, Key, Location, Modifiers, SerializedFocusData, SerializedFormData, SerializedKeyboardData,
};
use dioxus::prelude::*;

use super::{DoorRequest, ShellRefresh, TreeHost, TREE_REGION_ID, UNDO_CONTROL};
use crate::cockpit::viewer::FOCUS_LOG;

thread_local! {
    static WRITES: RefCell<Option<Rc<RecordingWrites>>> = const { RefCell::new(None) };
    static DOOR: RefCell<Option<Door>> = const { RefCell::new(None) };
    static LISTENERS: RefCell<Vec<(String, ElementId)>> = const { RefCell::new(Vec::new()) };
    static UNDO: RefCell<Option<ElementId>> = const { RefCell::new(None) };
}

fn app() -> Element {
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

fn note(m: &Mutations) {
    LISTENERS.with(|l| {
        let mut l = l.borrow_mut();
        for e in &m.edits {
            match e {
                Mutation::NewEventListener { name, id } => l.push((name.clone(), *id)),
                Mutation::SetAttribute {
                    name: "data-control",
                    value: AttributeValue::Text(text),
                    id,
                    ..
                } if text == UNDO_CONTROL => UNDO.with(|u| *u.borrow_mut() = Some(*id)),
                _ => {}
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

#[tokio::test(flavor = "current_thread")]
async fn a_false_positive_on_a_carrier_in_the_tree_asks_the_question_and_writes_only_its_rule() {
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    let ds = dataset_base();
    let carrier = ds
        .rows
        .iter()
        .find(|r| !r.carries.is_empty() && !r.place_id.is_empty() && r.decision.is_none())
        .expect("the base set has a row that carries another rule")
        .clone();
    let writes = Rc::new(RecordingWrites::default());
    WRITES.with(|w| *w.borrow_mut() = Some(writes.clone()));
    DOOR.with(|d| {
        *d.borrow_mut() = Some(Door::Site {
            key: carrier.site_key.clone(),
            rule_id: carrier.rule_id.clone(),
            node_id: carrier.group_path.get(2).cloned().unwrap_or_default(),
        })
    });
    LISTENERS.with(|l| l.borrow_mut().clear());
    let mut vdom = VirtualDom::new(app);
    note(&vdom.rebuild_to_vec());
    pump(&mut vdom, 200).await;

    // The door put the cursor on the carrier; arm the keys and press "f".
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
            key(Key::Character("f".to_string())),
        );
        pump(&mut vdom, 60).await;
        let now = dioxus_ssr::render(&vdom);
        if now.contains("data-test=\"ruling-question\"") || now.contains("batch-sentence") {
            asked = true;
            break;
        }
    }
    let html = dioxus_ssr::render(&vdom);
    assert!(asked, "the place prompt opens: {html}");
    assert!(
        html.contains("data-test=\"ruling-question\""),
        "the tree asks what is being ruled out: {}",
        &html[html.find("queue-reason-prompt").unwrap_or(0)..]
            .chars()
            .take(1500)
            .collect::<String>()
    );
    assert!(html.contains("What are you ruling out?"), "{html}");
    let offered = camerata_ui_core::tree::place::may_rule_whole_place(&carrier.severity);
    assert_eq!(
        html.contains("data-test=\"ruling-whole-place\""),
        offered,
        "the whole place is offered only below High ({}): {html}",
        carrier.severity
    );
    assert_eq!(
        html.contains("data-test=\"ruling-not-offered\""),
        !offered,
        "{html}"
    );

    // The reason, then Enter in the reason box: the commit.
    let reason = *LISTENERS
        .with(|l| {
            l.borrow()
                .iter()
                .rev()
                .find(|(n, _)| n == "input")
                .map(|(_, id)| *id)
        })
        .iter()
        .next()
        .expect("the reason box");
    send(
        &vdom,
        "input",
        reason,
        Box::new(SerializedFormData::new(
            "the input is a constant".to_string(),
            Vec::new(),
        )),
    );
    pump(&mut vdom, 30).await;
    FOCUS_LOG.with(|l| l.borrow_mut().clear());
    send(&vdom, "keydown", reason, key(Key::Enter));
    pump(&mut vdom, 80).await;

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
    assert_eq!(req.scope, Scope::Node(carrier.place_id.clone()));
    assert_eq!(req.state, DecisionState::FalsePositive);
    assert_eq!(req.ruling_scope, Some(RulingScope::ThisRule), "{req:?}");
    let mut left_out = req.except.clone();
    left_out.sort();
    let mut carried: Vec<String> = carrier.carries.iter().map(|c| c.site_key.clone()).collect();
    carried.sort();
    assert_eq!(left_out, carried, "the carried rules stay open");
    assert_eq!(
        FOCUS_LOG.with(|l| l.borrow().clone()),
        [TREE_REGION_ID],
        "the reason box is gone: the tree has the keyboard back, so the next key decides"
    );

    FOCUS_LOG.with(|l| l.borrow_mut().clear());
    let undo = UNDO
        .with(|u| *u.borrow())
        .expect("the undo bar has its button");
    send(
        &vdom,
        "click",
        undo,
        Box::new(dioxus::html::SerializedMouseData::default()),
    );
    pump(&mut vdom, 80).await;
    assert_eq!(
        FOCUS_LOG.with(|l| l.borrow().clone()),
        [TREE_REGION_ID],
        "Undo turns its own button off: the keyboard goes back to the tree"
    );
}
