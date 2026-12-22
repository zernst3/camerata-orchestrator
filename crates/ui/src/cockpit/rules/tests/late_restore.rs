//! A rule ticked while the saved review is still being read is not unticked by it.
//!
//! The rules table is live before the draft and the decision store have answered. When they have,
//! the saved selection is put on the checkboxes; what the operator ticked or unticked meanwhile is
//! newer and stays.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use super::*;
use dioxus::dioxus_core::{AttributeValue, ElementId, Mutation, Mutations};

type Selection = HashMap<String, Vec<String>>;

thread_local! {
    static SIGNALS: RefCell<Option<(Signal<bool>, Signal<Selection>)>> = const { RefCell::new(None) };
    static IDS: RefCell<HashMap<String, ElementId>> = RefCell::new(HashMap::new());
}

fn rule(id: &str, domain: &str) -> ProposedRuleView {
    serde_json::from_value(serde_json::json!({
        "id": id, "title": id, "kind": "review", "domain": domain,
    }))
    .expect("a rule")
}

fn app() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    use_context_provider(|| Signal::new(Option::<ProposedRuleView>::None));
    use_context_provider(|| Signal::new(HashMap::<String, String>::new()));
    use_context_provider(|| Signal::new(String::from("acme/api")));
    use_context_provider(|| Signal::new(Selection::new()));
    use_context_provider(|| Signal::new(0_usize));
    let draft_loaded = use_context_provider(|| Signal::new(false));
    let selection = use_signal(Selection::new);
    SIGNALS.with(|s| *s.borrow_mut() = Some((draft_loaded, selection)));
    rsx! {
        ProposedRulesTable {
            rules: vec![rule("SAVED-1", "api"), rule("SAVED-2", "db"), rule("TICKED-1", "web")],
            repo_selection: selection,
            findings: Vec::new(),
            auditing: false,
            on_audit: |_| {},
        }
    }
}

fn note(m: &Mutations) {
    for e in &m.edits {
        if let Mutation::SetAttribute {
            name: "id",
            value: AttributeValue::Text(text),
            id,
            ..
        } = e
        {
            IDS.with(|l| l.borrow_mut().insert(text.clone(), *id));
        }
    }
}

async fn settle(vdom: &mut VirtualDom) {
    for _ in 0..12 {
        let _ = tokio::time::timeout(Duration::from_millis(20), vdom.wait_for_work()).await;
        note(&vdom.render_immediate_to_vec());
    }
}

/// Tick or untick the checkbox of a domain's group.
async fn tick(vdom: &mut VirtualDom, domain: &str, on: bool) {
    let id = IDS
        .with(|ids| {
            ids.borrow()
                .iter()
                .find(|(id, _)| id.starts_with("chorale-grp-cb-") && id.ends_with(domain))
                .map(|(_, at)| *at)
        })
        .unwrap_or_else(|| panic!("the {domain} group: {}", dioxus_ssr::render(vdom)));
    let data: Rc<dyn std::any::Any> = Rc::new(dioxus::html::PlatformEventData::new(Box::new(
        dioxus::html::SerializedFormData::new(on.to_string(), Vec::new()),
    )));
    vdom.runtime()
        .handle_event("change", dioxus::dioxus_core::Event::new(data, true), id);
    settle(vdom).await;
}

fn selected() -> Vec<String> {
    let (_, selection) = SIGNALS.with(|s| s.borrow().expect("mounted"));
    let mut ids = selection
        .peek()
        .get(&selection_key(""))
        .cloned()
        .unwrap_or_default();
    ids.sort();
    ids
}

/// The saved selection lands: into the map first, then the word that the read is over.
async fn saved_review_lands(vdom: &mut VirtualDom, saved: &[&str]) {
    let saved: Vec<String> = saved.iter().map(|s| (*s).to_string()).collect();
    vdom.in_runtime(|| {
        let (mut loaded, mut selection) = SIGNALS.with(|s| s.borrow().expect("mounted"));
        selection.set(Selection::from([(selection_key(""), saved)]));
        loaded.set(true);
    });
    settle(vdom).await;
}

async fn mounted() -> VirtualDom {
    dioxus::html::set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    IDS.with(|l| l.borrow_mut().clear());
    let mut vdom = VirtualDom::new(app);
    note(&vdom.rebuild_to_vec());
    settle(&mut vdom).await;
    vdom
}

#[tokio::test(flavor = "current_thread")]
async fn a_rule_ticked_before_the_saved_review_lands_stays_ticked() {
    let mut vdom = mounted().await;
    tick(&mut vdom, "web", true).await;
    saved_review_lands(&mut vdom, &["SAVED-1", "SAVED-2"]).await;
    assert_eq!(selected(), ["SAVED-1", "SAVED-2", "TICKED-1"]);
}

/// Untouched checkboxes still take exactly the saved selection.
#[tokio::test(flavor = "current_thread")]
async fn an_untouched_table_takes_the_saved_selection() {
    let mut vdom = mounted().await;
    saved_review_lands(&mut vdom, &["SAVED-2"]).await;
    assert_eq!(selected(), ["SAVED-2"]);
}
