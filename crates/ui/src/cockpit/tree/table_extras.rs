//! What the one table took over from the old Queue (#1588) that is not the table itself: the
//! link to the results screen that saves the order and knows each rule's standard, the cited
//! standard and the code around a row in the side pane, and the Flat view lane's pointer.

use crate::cockpit::long_text::LongText;
use std::collections::HashMap;
use std::sync::Arc;

use camerata_api_types::review_view::SiteRow;
use camerata_ui_core::order_preset::OrderPreset;
use camerata_ui_core::palette::{PaletteAction, TableContext};
use camerata_ui_core::pane_context::ContextTarget;
use camerata_ui_core::tree::order::ReviewOrder;
use camerata_ui_core::tree::shell::Lane;
use camerata_ui_core::tree::state::TreeRef;
use dioxus::prelude::*;

/// What the results screen hands the one table: the order saved in the draft (the field the old
/// Queue saved its preset in, so a reload brings the order back) and each rule's standard by rule
/// id (the chosen option's directive, else the rule's title). A table mounted alone (a test, the
/// gallery) has none: its order is not saved and its pane cites no standard.
#[derive(Clone, Copy)]
pub(crate) struct ReviewLink {
    pub order_preset: Signal<OrderPreset>,
    pub standards: Signal<Arc<HashMap<String, String>>>,
}

/// The order the saved preset means, when the results screen is there.
pub(crate) fn saved_order(link: Option<ReviewLink>) -> Option<ReviewOrder> {
    link.map(|l| ReviewOrder::from_preset(*l.order_preset.read()))
}

/// Save `order` through the link: a preset that already means it is kept.
pub(crate) fn save_order(link: Option<ReviewLink>, order: ReviewOrder) {
    if let Some(mut l) = link {
        let saved = *l.order_preset.peek();
        let next = order.saved_as(saved);
        if next != saved {
            l.order_preset.set(next);
        }
    }
}

/// The cited standard of a row's rule and the code around it, drawn under the row's snippet in
/// the side pane (the old Queue pane's "Cited standard" and context window). The window is read
/// once the cursor rests on the row, at the commit the repo was inspected at; until then, and
/// whenever it cannot be read, its place says so and keeps its height.
#[component]
pub(crate) fn SiteExtras(row: SiteRow, sha: Option<String>) -> Element {
    let link = try_use_context::<ReviewLink>();
    let project = try_use_context::<camerata_ui::review_io::ReviewProject>()
        .map(|p| p.0)
        .unwrap_or_default();
    let standard = link.and_then(|l| {
        l.standards
            .read()
            .get(&row.rule_id)
            .cloned()
            .filter(|s| !s.trim().is_empty())
    });
    let target = use_memo(use_reactive((&row, &sha), |(row, sha)| {
        ContextTarget::for_site(&row, sha.as_deref())
    }));
    let context = super::super::pane_context::use_pane_context(target, project);
    rsx! {
        if target.read().is_some() {
            // Always this high: the code comes later and must not push the buttons below it down.
            div { class: "pane-ctx-slot",
                if let Some(c) = context {
                    pre { class: "finding-ctx-pre pane-ctx", "data-pane-context": "ok",
                        {crate::cockpit::scan::context_rows(&c)}
                    }
                } else {
                    p { class: "pane-ctx-none", "The code around this line shows here once it is read." }
                }
            }
        }
        if let Some(d) = standard {
            p { class: "site-detail-line site-detail-standard", "data-control": "cited-standard",
                span { class: "site-detail-label", "Cited standard" }
                span { class: "site-detail-value", LongText { text: d } }
            }
        }
    }
}

/// The Flat view lane: the flat list is now the one table's Flat order. One click shows it there.
#[component]
pub(crate) fn FlatLanePointer() -> Element {
    let lanes = try_use_context::<crate::cockpit::review_shell::LaneControl>();
    let link = try_use_context::<ReviewLink>();
    rsx! {
        div { class: "pane-empty", "data-control": "flat-lane-pointer",
            "The flat list is the Tree lane's table with Order set to Flat. "
            button {
                class: "btn-edit-sm",
                "data-control": "show-flat",
                onclick: move |_| {
                    save_order(link, ReviewOrder::Flat);
                    if let Some(mut l) = lanes {
                        l.0.set(Lane::Tree);
                    }
                },
                "Show the flat list"
            }
        }
    }
}

/// Between the review shell's palette and the one table: the mounted table's own doors. `None`
/// while the table is not on the page, so the palette offers no line of it.
#[derive(Clone, Copy)]
pub(crate) struct TableBridge(pub Signal<Option<TableLink>>);

/// What the mounted table tells the palette and what it runs for it.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct TableLink {
    /// What its lines depend on, now.
    pub context: Callback<(), TableContext>,
    /// What its cursor is on, now.
    pub cursor: Callback<(), Option<TreeRef>>,
    /// Whether a reason prompt or a form of the side pane is open.
    pub asking: Callback<(), bool>,
    /// Whether the code viewer or the stacked view is over it.
    pub covered: Callback<(), bool>,
    /// Run a line: the function its key or its button calls. `false` for a line of another part.
    pub run: Callback<PaletteAction, bool>,
}
