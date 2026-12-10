//! #799 on the real components: nothing that arrives or leaves after the reviewer's own round
//! trip moves a control under the pointer. The detail keeps a slot for its undo bar before any
//! bar is there, draws its notice under the decision buttons, and keeps the room of a line that
//! left on a reload (held, stale edit, stale decision) until the pane moves to another site. The
//! lane's dock is always there, and the offer a group decision leaves sits in it, beside the bar.
//! The click-throughs in `crates/ui/tests/clickthrough/anchor.rs` measure the same in Chrome.

use std::cell::RefCell;

use camerata_api_types::review_view::SiteRow;
use camerata_ui_core::edits::{DetailContext, DetailMode};
use camerata_ui_core::test_support::review_fixtures::dataset_base;
use dioxus::prelude::*;

use super::{DetailBanner, DetailNotice, DetailPanel, SiteDetailView};
use crate::cockpit::tree::{UndoBanner, UndoDock};

thread_local! {
    static SHOWN: RefCell<Option<(SiteRow, DetailPanel)>> = const { RefCell::new(None) };
}

/// The pane, drawn with whatever row and panel [`SHOWN`] holds at each render.
fn pane() -> Element {
    let (row, panel) = SHOWN.with(|s| s.borrow().clone().expect("a row to show"));
    rsx! {
        SiteDetailView {
            row,
            ctx: DetailContext::default(),
            position: "1 of 2",
            panel,
            ticked: false,
            unticked: std::collections::BTreeSet::new(),
        }
    }
}

/// One pane that lives across reads, as it does in a lane: show a row, then show the next read.
struct Pane(VirtualDom);

impl Pane {
    fn open(row: SiteRow, panel: DetailPanel) -> Self {
        SHOWN.with(|s| *s.borrow_mut() = Some((row, panel)));
        let mut vdom = VirtualDom::new(pane);
        vdom.rebuild_in_place();
        Self(vdom)
    }

    fn show(&mut self, row: SiteRow, panel: DetailPanel) -> String {
        SHOWN.with(|s| *s.borrow_mut() = Some((row, panel)));
        self.0.mark_dirty(ScopeId::APP);
        let _ = self.0.render_immediate_to_vec();
        self.html()
    }

    fn html(&self) -> String {
        dioxus_ssr::render(&self.0)
    }
}

/// A row that draws all three lines that can leave on a reload: held, a stale edit and a stale
/// decision.
fn row_with_every_leaving_line() -> SiteRow {
    let data = dataset_base();
    let mut row = data
        .rows
        .iter()
        .find(|r| r.held.is_some())
        .cloned()
        .expect("a held row");
    row.decision = None;
    row.stale_decision = data.rows.iter().find_map(|r| r.stale_decision.clone());
    row.edits = data
        .rows
        .iter()
        .flat_map(|r| r.edits.iter())
        .filter(|e| e.stale)
        .take(1)
        .cloned()
        .collect();
    assert!(row.stale_decision.is_some() && row.edits.len() == 1);
    row
}

/// The markup with every invisible kept part cut out: what a reader sees.
fn seen(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    while let Some(at) = rest.find("data-label=\"") {
        out.push_str(&rest[..at]);
        let tail = &rest[at + "data-label=\"".len()..];
        rest = &tail[tail.find('"').map_or(tail.len(), |e| e + 1)..];
    }
    out.push_str(rest);
    out
}

fn banner() -> DetailBanner {
    DetailBanner {
        message: "Edit reapplied.".into(),
        button: "Undo edit",
        seconds_left: Some(5),
        undone: false,
    }
}

#[test]
fn the_undo_bars_slot_is_in_the_pane_before_any_bar_and_the_bar_takes_it() {
    let row = row_with_every_leaving_line();
    let mut pane = Pane::open(row.clone(), DetailPanel::default());
    let before = pane.html();
    let slot = before
        .find("site-detail-undo-slot")
        .unwrap_or_else(|| panic!("the slot is drawn before any bar: {before}"));
    let head = before.find("site-detail-head").expect("the head");
    assert!(slot < head, "the slot is first in the pane, above the head");
    let kept = before
        .find("pane-undo pane-kept")
        .expect("an invisible bar");
    assert!(slot < kept && kept < head, "{before}");
    assert!(!seen(&before).contains("Undo"), "nothing of it is read");

    // The bar arrives in the slot, in place of the invisible one.
    let after = pane.show(
        row,
        DetailPanel {
            undo: Some(banner()),
            ..DetailPanel::default()
        },
    );
    let slot = after.find("site-detail-undo-slot").expect("the slot");
    let bar = after.find("pane-undo site-detail-undo").expect("the bar");
    let head = after.find("site-detail-head").expect("the head");
    assert!(slot < bar && bar < head, "{after}");
    assert!(!after.contains("pane-undo pane-kept"), "{after}");
    assert!(after.contains("Edit reapplied."));
}

#[test]
fn the_notice_arrives_under_the_decision_buttons_not_above_the_fields() {
    let row = row_with_every_leaving_line();
    let html = Pane::open(
        row,
        DetailPanel {
            mode: DetailMode::Viewing,
            undo: None,
            notice: Some(DetailNotice {
                warn: false,
                text: "Stale edit discarded. The field keeps the engine's text.".into(),
            }),
            room: None,
        },
    )
    .html();
    let notice = html.find("site-detail-notice").expect("the notice");
    let first_field = html
        .find("site-detail-edit")
        .expect("the first field's edit");
    let buttons = html
        .find("site-detail-actions")
        .expect("the decision buttons");
    assert!(
        notice > first_field && notice > buttons,
        "the notice is under the decision buttons: {html}"
    );
}

#[test]
fn lines_that_leave_on_a_reload_keep_their_room_until_the_pane_moves_on() {
    let row = row_with_every_leaving_line();
    let mut pane = Pane::open(row.clone(), DetailPanel::default());
    let opened = pane.html();
    assert!(opened.contains("site-detail-held\""), "{opened}");
    assert!(opened.contains("site-detail-stale\""), "{opened}");
    let held_words = camerata_ui_core::edits::held_line(&row).expect("held words");
    assert!(opened.contains(&held_words));
    for kept in [
        "site-detail-held-kept",
        "site-detail-stale-kept",
        "site-detail-decision-now pane-kept",
    ] {
        assert!(!opened.contains(kept), "{kept} before anything left");
    }

    // The reload after a decision: the row is decided, nothing is held or stale.
    let mut decided = row.clone();
    decided.held = None;
    decided.edits.clear();
    decided.stale_decision = None;
    let after = pane.show(decided.clone(), DetailPanel::default());
    for kept in [
        "site-detail-held-kept pane-kept",
        "site-detail-stale-kept pane-kept",
        "site-detail-decision-now pane-kept",
    ] {
        assert!(after.contains(kept), "{kept} keeps its room: {after}");
    }
    assert!(!after.contains("site-detail-held\""), "{after}");
    assert!(!after.contains("site-detail-stale\""), "{after}");
    // The kept room has the words for its size, as an attribute no reader or copy finds.
    assert!(
        after.contains(&format!("data-label=\"{held_words}\"")),
        "{after}"
    );
    let read = seen(&after);
    assert!(!read.contains(&held_words), "{read}");
    assert!(!read.contains("Reapply"), "no stale button is read: {read}");
    // No kept button can be tabbed to: the invisible undo bar's, and Reapply and Discard of the
    // stale edit and of the stale decision.
    assert_eq!(after.matches("tabindex=\"-1\"").count(), 5, "{after}");

    // Another site: the pane starts again, with no room kept for the last one.
    let mut other = decided;
    other.site_key = format!("{}-other", other.site_key);
    let moved_on = pane.show(other, DetailPanel::default());
    for kept in [
        "site-detail-held-kept",
        "site-detail-stale-kept",
        "site-detail-decision-now pane-kept",
    ] {
        assert!(
            !moved_on.contains(kept),
            "{kept} on another site: {moved_on}"
        );
    }
}

#[component]
fn Dock(undo: Option<UndoBanner>, offer: bool) -> Element {
    rsx! {
        UndoDock { undo, on_undo: move |_| {},
            if offer {
                div { class: "pane-undo tree-kept-offer", "4 rows kept their own decision." }
            }
        }
        div { class: "tree-columns" }
    }
}

#[derive(Clone, PartialEq, Props)]
struct DockCase {
    undo: Option<UndoBanner>,
    offer: bool,
}

fn dock(undo: Option<UndoBanner>, offer: bool) -> String {
    crate::test_harness::render_fragment(
        |c: DockCase| rsx! { Dock { undo: c.undo, offer: c.offer } },
        DockCase { undo, offer },
    )
}

/// The markup of the first `div` whose class starts with `class`, up to its own closing tag.
fn element<'a>(html: &'a str, class: &str) -> &'a str {
    let start = html
        .find(&format!("<div class=\"{class}"))
        .unwrap_or_else(|| panic!("no {class}: {html}"));
    let mut depth = 0usize;
    let mut at = start;
    loop {
        let open = html[at..].find("<div").map(|i| at + i);
        let close = html[at..]
            .find("</div>")
            .map(|i| at + i)
            .expect("a closing tag");
        match open {
            Some(o) if o < close => {
                depth += 1;
                at = o + 4;
            }
            _ => {
                depth -= 1;
                at = close + 6;
                if depth == 0 {
                    return &html[start..at];
                }
            }
        }
    }
}

#[test]
fn the_lanes_dock_is_always_there_and_the_kept_offer_sits_beside_the_bar_in_it() {
    // No bar yet: the dock holds an invisible one, above the columns.
    let empty = dock(None, false);
    let at = empty
        .find("tree-undo-dock")
        .unwrap_or_else(|| panic!("the dock is drawn with no bar: {empty}"));
    assert!(empty[at..].contains("pane-undo pane-kept"), "{empty}");
    assert!(at < empty.find("tree-columns").unwrap());

    // A group decision returns: the bar and the offer are both in the dock, side by side.
    let live = UndoBanner {
        message: "12 rows confirmed.".into(),
        seconds_left: Some(5),
        undone: false,
    };
    let both = dock(Some(live), true);
    let inside = element(&both, "tree-undo-dock");
    assert!(inside.contains("12 rows confirmed."), "{inside}");
    assert!(
        inside.contains("tree-kept-offer"),
        "the offer is in the dock: {both}"
    );
    assert!(!both.contains("pane-kept"), "{both}");
    assert!(both.contains("12 rows confirmed."));
}

thread_local! {
    static MOUNTED: RefCell<bool> = const { RefCell::new(true) };
}

/// A lane in miniature: it owns the room, as `DetailCtl` does, and draws the pane only while a
/// site is focused. A reload can drop the focused site for a moment, which unmounts the pane.
fn lane() -> Element {
    let room = use_hook(super::PaneRoom::new);
    let (row, panel) = SHOWN.with(|s| s.borrow().clone().expect("a row to show"));
    if !MOUNTED.with(|m| *m.borrow()) {
        return rsx! { p { class: "pane-empty", "Select a node or a site." } };
    }
    rsx! {
        SiteDetailView {
            row,
            ctx: DetailContext::default(),
            position: "1 of 2",
            panel: DetailPanel { room: Some(room), ..panel },
            ticked: false,
            unticked: std::collections::BTreeSet::new(),
        }
    }
}

/// The pane unmounted between two reads (the lane had no focused site for a moment) still keeps
/// the room of the lines that left: the memory is the lane's, not the pane's. Held by the pane,
/// it was lost, and the head and every line under it moved up under the pointer.
#[test]
fn the_room_of_lines_that_left_survives_the_pane_being_drawn_again() {
    let row = row_with_every_leaving_line();
    SHOWN.with(|s| *s.borrow_mut() = Some((row.clone(), DetailPanel::default())));
    MOUNTED.with(|m| *m.borrow_mut() = true);
    let mut vdom = VirtualDom::new(lane);
    vdom.rebuild_in_place();
    let mut redraw = |vdom: &mut VirtualDom| {
        vdom.mark_dirty(ScopeId::APP);
        let _ = vdom.render_immediate_to_vec();
        dioxus_ssr::render(vdom)
    };

    // The reload: for a moment no site, then the decided row.
    MOUNTED.with(|m| *m.borrow_mut() = false);
    let empty = redraw(&mut vdom);
    assert!(empty.contains("Select a node or a site."), "{empty}");
    let mut decided = row;
    decided.held = None;
    decided.edits.clear();
    decided.stale_decision = None;
    SHOWN.with(|s| *s.borrow_mut() = Some((decided, DetailPanel::default())));
    MOUNTED.with(|m| *m.borrow_mut() = true);
    let after = redraw(&mut vdom);
    for kept in [
        "site-detail-held-kept pane-kept",
        "site-detail-stale-kept pane-kept",
        "site-detail-decision-now pane-kept",
    ] {
        assert!(
            after.contains(kept),
            "{kept} keeps its room after a remount: {after}"
        );
    }
}
