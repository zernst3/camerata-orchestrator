//! The export-blocked state (review UI spec section 10, work order E).
//!
//! The export panel reads `ExportGateView` and, when the release gate refuses, replaces its export
//! button with ONE line and a button. The rows themselves are marked in the triage table (a red
//! "Held" status cell), so a run with many held rows no longer stretches the screen.
//! The gate itself stays mechanical in `release_gate.rs`; this only mirrors it. The count and the
//! set of held rows come only from `ExportGateView`: nothing is recomputed here.

use std::collections::HashSet;

use camerata_api_types::review_view::{ExportGateView, TreeView};
use camerata_ui_core::held_tree::{held_tree, HeldLevel, HeldNode};
use camerata_ui_core::tree::export::{blocked_line, Door};
use dioxus::prelude::*;

use super::tree::{DoorRequest, ShellRefresh};
use camerata_ui::review_io::ReviewApi;

/// The element id of the triage table's wrapper, so "Show them" can scroll it into view.
pub(crate) const TABLE_ANCHOR_ID: &str = "camerata-findings-table";

/// What the export panel and the triage table share, one provider line each at the top of the
/// screens that hold both (`scan_results.rs` and `liveview.rs`): the gate's last read, the
/// "show only held rows" filter and which rows the table holds. Read with `try_use_context`, so a
/// screen with no provider (a test of one component) behaves exactly as before.
#[derive(Clone, Copy)]
pub(crate) struct HeldRows {
    /// The release gate's last read. Written by [`ExportGateHost`], read by the table.
    pub gate: Signal<ExportGateView>,
    /// Whether the operator wants the table to show only the held rows. Set by the panel's "Show
    /// them" button; the table clears it when no held row remains or the operator takes the filter
    /// off in the column header.
    pub filter: Signal<bool>,
    /// How many times "Show them" has been pressed. Each press also clears the table's other column
    /// filters, once, which `filter` alone cannot say.
    pub show_requests: Signal<u32>,
    /// The site keys the table holds, or `None` while no table is on screen.
    pub table_keys: Signal<Option<HashSet<String>>>,
    /// Whether the last read of the gate succeeded. A group action in the table waits for it: the
    /// gate says which rows need a decision of their own, and with no answer the table cannot
    /// tell, so it decides nothing (#615).
    pub loaded: Signal<bool>,
}

impl HeldRows {
    /// The provider's value: nothing held, no filter, no table.
    pub(crate) fn new() -> Self {
        Self {
            gate: Signal::new(ExportGateView::default()),
            filter: Signal::new(false),
            show_requests: Signal::new(0),
            table_keys: Signal::new(None),
            loaded: Signal::new(false),
        }
    }
}

/// Scroll the triage table into view (a no-op where there is no document).
pub(crate) fn scroll_table_into_view() {
    let _ = dioxus::document::eval(&format!(
        "document.getElementById('{TABLE_ANCHOR_ID}')?.scrollIntoView({{block: 'start'}});"
    ));
}

/// The line when the gate refuses, or `children` (the export button) when it does not.
///
/// `table_keys` is the site keys the triage table holds (`None`: no table on screen). `on_show`
/// runs on "Show them" (the host sets the table's filter and scrolls it into view) and `on_open`
/// on "Open Review" with a door to the first row only Review holds.
#[component]
pub(crate) fn ExportGate(
    gate: ExportGateView,
    /// The review tree, for the held work listed by Fix (#613). `None` draws the line alone.
    #[props(default)]
    tree: Option<TreeView>,
    /// Draw the held work tree open (the gallery); the panel draws it folded.
    #[props(default)]
    tree_open: bool,
    #[props(default)] table_keys: Option<HashSet<String>>,
    #[props(default)] on_show: Callback<()>,
    #[props(default)] on_open: Callback<Door>,
    children: Element,
) -> Element {
    let Some(line) = blocked_line(&gate, table_keys.as_ref()) else {
        return rsx! { div { class: "export-clear", {children} } };
    };
    let door = line.review_door.clone();
    let held = tree
        .as_ref()
        .map(|t| held_tree(&gate, t))
        .unwrap_or_default();
    rsx! {
        div { class: "export-blocked", role: "alert",
            p { class: "export-blocked-head", "{line.text}" }
            if line.in_table > 0 {
                button {
                    class: "btn-edit-sm export-show-held",
                    onclick: move |_| on_show.call(()),
                    "Show them"
                }
            }
            if let Some(door) = door {
                button {
                    class: "btn-edit-sm export-open-review",
                    onclick: move |_| on_open.call(door.clone()),
                    "Open Review"
                }
            }
        }
        if !held.is_empty() {
            HeldWorkTree { nodes: held, open: tree_open, on_open }
        }
    }
}

/// The held work as ONE tree (#613): Area, Rule, Rule group, Fix, place, row, each with the count
/// of held rows under it, so the reviewer works Fix by Fix. Folded under one summary line, so the
/// panel stays one line until the reviewer opens it: the levels are drawn only once it is open.
/// A Fix opens in Review; so does each row.
#[component]
fn HeldWorkTree(nodes: Vec<HeldNode>, open: bool, on_open: Callback<Door>) -> Element {
    let total: usize = nodes.iter().map(|n| n.count).sum();
    let mut shown = use_signal(|| open);
    rsx! {
        details {
            class: "held-work-tree",
            "data-test": "held-work-tree",
            open: shown(),
            ontoggle: move |_| {
                let now = !*shown.peek();
                shown.set(now);
            },
            summary { class: "held-work-summary",
                "Held work by Fix ({camerata_ui_core::tree::thousands(total)})"
            }
            if shown() {
                ul { class: "held-tree-level",
                    for n in nodes {
                        HeldTreeNode { node: n, on_open }
                    }
                }
            }
        }
    }
}

#[component]
fn HeldTreeNode(node: HeldNode, on_open: Callback<Door>) -> Element {
    let level = node.level.name();
    let class = format!(
        "held-tree-node held-tree-{}",
        level.to_ascii_lowercase().replace(' ', "-")
    );
    if node.level == HeldLevel::Row {
        let door = node.door.clone();
        return rsx! {
            li { class: "{class}", "data-site": "{camerata_ui_core::tree::dom_token(&node.id)}",
                span { class: "held-tree-label", "{node.label}" }
                span { class: "held-tree-reason", " {node.reason} " }
                if let Some(door) = door {
                    button {
                        class: "btn-edit-sm held-tree-go",
                        onclick: move |_| on_open.call(door.clone()),
                        "Go to row"
                    }
                }
            }
        };
    }
    let fix_door = (node.level == HeldLevel::Fix && !node.id.is_empty()).then(|| Door::Node {
        id: node.id.clone(),
    });
    rsx! {
        li { class: "{class}",
            span { class: "held-tree-level-name", "{level}: " }
            span { class: "held-tree-label", "{node.label}" }
            span { class: "held-tree-count", " ({node.count_text()})" }
            if let Some(door) = fix_door {
                " "
                button {
                    class: "btn-edit-sm held-tree-open-fix",
                    onclick: move |_| on_open.call(door.clone()),
                    "Open Fix"
                }
            }
            ul { class: "held-tree-level",
                for c in node.children {
                    HeldTreeNode { node: c, on_open }
                }
            }
        }
    }
}

/// The gate with its read: it asks the server what the release gate refuses, and shows the line
/// or `children`. A read that fails shows the children: the gate itself still refuses at export,
/// and this panel only mirrors it. `open` asks the shell to show a row in the tree.
#[component]
pub(crate) fn ExportGateHost(
    project_id: String,
    #[props(default)] on_open: Callback<Door>,
    children: Element,
) -> Element {
    // Read the context outside the hook: a hook may not be called inside another hook's closure.
    let shared = try_use_context::<ReviewApi>();
    let api = use_hook(|| {
        shared.unwrap_or_else(|| ReviewApi::http(crate::bff_base(), project_id.clone()))
    });
    let door = try_use_context::<DoorRequest>();
    let refresh = try_use_context::<ShellRefresh>();
    let held = try_use_context::<HeldRows>();
    // Where the read lands: the shared signal when the screen provides one (so the table marks the
    // same rows), else this host's own.
    let own = use_signal(ExportGateView::default);
    let mut gate = held.map_or(own, |h| h.gate);
    let own_loaded = use_signal(|| false);
    let mut loaded = held.map_or(own_loaded, |h| h.loaded);
    // The review tree the held work is listed under (#613). Read with the gate; a failed read
    // leaves the line alone.
    let mut tree = use_signal(|| Option::<TreeView>::None);
    // Read the gate now and again whenever a decision is written (the tree bumps the counter).
    use_effect(move || {
        if let Some(r) = refresh {
            let _ = r.0.read();
        }
        let api = api.clone();
        spawn(async move {
            match api.reads.export_gate().await {
                Ok(g) => {
                    let blocked = g.is_blocked();
                    gate.set(g);
                    loaded.set(true);
                    if blocked {
                        if let Ok(t) = api.reads.tree().await {
                            tree.set(Some(t));
                        }
                    }
                }
                // A failed read leaves the last answer in place but no longer trusted.
                Err(_) => loaded.set(false),
            }
        });
    });
    let table_keys = held.and_then(|h| h.table_keys.read().clone());
    rsx! {
        ExportGate {
            gate: gate.read().clone(),
            tree: tree.read().clone(),
            table_keys,
            on_show: move |()| {
                if let Some(mut h) = held {
                    h.filter.set(true);
                    h.show_requests += 1;
                }
                scroll_table_into_view();
            },
            on_open: move |d: Door| {
                if let Some(mut door) = door {
                    door.0.set(Some(d.clone()));
                }
                on_open.call(d);
            },
            {children}
        }
    }
}
