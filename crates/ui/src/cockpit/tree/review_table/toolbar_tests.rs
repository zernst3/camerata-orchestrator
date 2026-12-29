//! Every filter over the table, pressed with all the others on: it changes itself and keeps the
//! rest, so no press shows rows that another filter still rules out.

use std::cell::RefCell;

use super::*;
use crate::click_harness::Mounted;

thread_local! {
    static VIEW: RefCell<ViewState> = RefCell::new(ViewState::default());
    static ASKED: RefCell<Vec<ViewState>> = const { RefCell::new(Vec::new()) };
}

// Two of its fields are private to its crate.
#[allow(clippy::field_reassign_with_default)]
fn toolbar() -> Element {
    let mut facets = Facets::default();
    facets.severities = vec![("high".to_string(), 2), ("low".to_string(), 1)];
    facets.kinds = vec![("defect".to_string(), 3)];
    rsx! {
        ReviewToolbar {
            order: ReviewOrder::ALL[0],
            on_order: Callback::new(|_| {}),
            on_export: Callback::new(|()| {}),
            areas: Vec::new(),
            view: VIEW.with(|v| v.borrow().clone()),
            shown: 1,
            facets: Rc::new(facets),
            engine_check: None,
            on_engine_check: Callback::new(|()| {}),
            unread_line: None,
            on_view: Callback::new(|view| ASKED.with(|a| a.borrow_mut().push(view))),
            on_read_rest: Callback::new(|()| {}),
        }
    }
}

/// The view that `press` asks for on a toolbar over `view`.
fn asked(view: &ViewState, press: impl Fn(&Mounted)) -> ViewState {
    VIEW.with(|v| *v.borrow_mut() = view.clone());
    ASKED.with(|a| a.borrow_mut().clear());
    let page = Mounted::mount_app(toolbar);
    press(&page);
    let asked = ASKED.with(|a| a.borrow().clone());
    assert_eq!(asked.len(), 1, "one press, one view");
    asked[0].clone()
}

#[test]
fn each_filter_changes_itself_and_keeps_the_others() {
    let on = ViewState {
        tab: StateTab::ALL[1],
        chips: [Chip::ALL[0]].into(),
        query: "token".to_string(),
        area: Some("cat:ai".to_string()),
        surface: Some(camerata_ui_core::triage::KindSurface::Queue),
        held: true,
        severity: Some("high".to_string()),
        kind: Some("defect".to_string()),
        engine_check: None,
    };
    let click = |mark: String| move |page: &Mounted| page.click(&mark);
    let tab = StateTab::ALL[2];
    assert_eq!(
        asked(&on, click(format!("tab:{}", tab.slug()))),
        ViewState { tab, ..on.clone() }
    );
    assert_eq!(
        asked(&on, click(HELD_SWITCH.to_string())),
        ViewState {
            held: false,
            ..on.clone()
        }
    );
    assert_eq!(
        asked(&on, click(format!("area:{ALL_AREAS}"))),
        ViewState {
            area: None,
            ..on.clone()
        }
    );
    // A chip that is on goes, one that is off joins it.
    assert_eq!(
        asked(&on, click(format!("chip:{}", Chip::ALL[0].slug()))),
        ViewState {
            chips: BTreeSet::new(),
            ..on.clone()
        }
    );
    assert_eq!(
        asked(&on, click(format!("chip:{}", Chip::ALL[1].slug()))),
        ViewState {
            chips: [Chip::ALL[0], Chip::ALL[1]].into(),
            ..on.clone()
        }
    );
    assert_eq!(
        asked(&on, |page| page.send_nth("input", 0, "key")),
        ViewState {
            query: "key".to_string(),
            ..on.clone()
        }
    );
    // In the order they are drawn: the order, the kind, the severity. An empty choice is no filter.
    assert_eq!(
        asked(&on, |page| page.send_nth("change", 2, "low")),
        ViewState {
            severity: Some("low".to_string()),
            ..on.clone()
        }
    );
    assert_eq!(
        asked(&on, |page| page.send_nth("change", 2, "")),
        ViewState {
            severity: None,
            ..on.clone()
        }
    );
    assert_eq!(
        asked(&on, |page| page.send_nth("change", 1, "")),
        ViewState {
            kind: None,
            ..on.clone()
        }
    );
    // Clear filters takes them all off and stays over the same rows. It is there only while a
    // filter is on, and carries no mark: it is the one press that asks for this view.
    let cleared = ViewState {
        surface: on.surface,
        ..ViewState::default()
    };
    let clearing = |view: &ViewState| {
        VIEW.with(|v| *v.borrow_mut() = view.clone());
        ASKED.with(|a| a.borrow_mut().clear());
        let page = Mounted::mount_app(toolbar);
        for n in 0..page.listening("click") {
            page.send_nth("click", n, "");
        }
        ASKED.with(|a| a.borrow().iter().filter(|v| **v == cleared).count())
    };
    assert_eq!(clearing(&on), 1);
    // "All" and "All areas" ask for the view that is on already.
    assert_eq!(clearing(&cleared), 2);
}
