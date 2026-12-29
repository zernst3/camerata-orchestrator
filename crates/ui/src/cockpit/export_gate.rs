//! The export-blocked state (review UI spec section 10, work order E).
//!
//! The export panel reads `ExportGateView` and, when the release gate refuses, replaces its export
//! button with ONE line and a button. The rows themselves are marked in the triage table (a red
//! "Held" status cell), so a run with many held rows no longer stretches the screen.
//! The gate itself stays mechanical in `release_gate.rs`; this only mirrors it. The count and the
//! set of held rows come only from `ExportGateView`: nothing is recomputed here.

use std::collections::{BTreeSet, HashSet};

use camerata_api_types::review_view::{ExportGateView, TreeView};
use camerata_ui_core::held_tree::{held_tree, HeldLevel, HeldNode};
use camerata_ui_core::tree::export::{blocked_line, open_checks_line, Door};
use dioxus::prelude::*;

use super::tree::{DoorRequest, SharedReads, ShellRefresh};
use camerata_ui::app_folder::use_app_folder;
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
    /// How the last read of the gate went. A group action in the table waits for it: the gate says
    /// which rows need a decision of their own, and with no answer the table cannot tell, so it
    /// decides nothing (#615).
    pub read: Signal<GateRead>,
    /// The tables on screen that a filter narrows now, by name. The package is never narrowed, so
    /// the export panel says so while there is one ([`PackageHoldsAll`]).
    pub narrowed: Signal<BTreeSet<&'static str>>,
}

/// How the release gate's last read went, for the group actions that wait on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum GateRead {
    /// No answer yet: the group decisions on a rule's header are off until there is one.
    #[default]
    Reading,
    /// The gate answered.
    Read,
    /// The read failed. A group action is refused aloud and has the gate read again.
    Failed,
    /// There is no open project, so no gate is asked for and no answer is on its way.
    NoProject,
}

impl HeldRows {
    /// The provider's value: nothing held, no filter, no table.
    pub(crate) fn new() -> Self {
        Self {
            gate: Signal::new(ExportGateView::default()),
            filter: Signal::new(false),
            show_requests: Signal::new(0),
            table_keys: Signal::new(None),
            read: Signal::new(GateRead::Reading),
            narrowed: Signal::new(BTreeSet::new()),
        }
    }
}

/// Tell the export panel whether a filter narrows the table `name`. A table that leaves the screen
/// narrows nothing.
pub(crate) fn use_narrowed_table(name: &'static str, narrowed: Memo<bool>) {
    let shared = try_use_context::<HeldRows>();
    let say = move |now: bool| {
        if let Some(mut h) = shared {
            if h.narrowed.peek().contains(name) != now {
                let mut names = h.narrowed.write();
                if now {
                    names.insert(name);
                } else {
                    names.remove(name);
                }
            }
        }
    };
    use_effect(move || say(narrowed()));
    use_drop(move || say(false));
}

/// The line beside the package button while a filter narrows the table: a filter is for reading,
/// and the package holds every finding.
#[component]
pub(crate) fn PackageHoldsAll() -> Element {
    let shared = try_use_context::<HeldRows>();
    if shared.is_none_or(|h| h.narrowed.read().is_empty()) {
        return rsx! {};
    }
    rsx! {
        p { class: "section-hint export-holds-all", role: "status",
            {camerata_ui_core::export_panel::PACKAGE_HOLDS_ALL}
        }
    }
}

/// Scroll the triage table into view (a no-op where there is no document).
pub(crate) fn scroll_table_into_view() {
    let _ = dioxus::document::eval(&format!(
        "document.getElementById('{TABLE_ANCHOR_ID}')?.scrollIntoView({{block: 'start'}});"
    ));
}

/// The `data-control` mark of the door to the split rules that wait for a decision.
pub(crate) const OPEN_SPLIT_RULES: &str = "export-open-split-rules";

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
    /// Why the review tree could not be read, when it could not: the panel says so instead of a
    /// tree.
    #[props(default)]
    tree_error: Option<String>,
    #[props(default)] table_keys: Option<HashSet<String>>,
    #[props(default)] on_show: Callback<()>,
    #[props(default)] on_open: Callback<Door>,
    /// Goes to the split rules that wait for a decision. `None` where the page has no list of
    /// them.
    #[props(default)]
    on_split: Option<Callback<()>>,
    children: Element,
) -> Element {
    // A run that did not complete is refused as a client package whatever its rows (#582). Each
    // reason is its own line, in its own words: a reason may already say how to finish the run.
    let incomplete = gate.incomplete_run.clone();
    let Some(line) = blocked_line(&gate, table_keys.as_ref()) else {
        return rsx! {
            IncompleteRun { reasons: incomplete }
            OpenChecks { gate, on_open }
            div { class: "export-clear", {children} }
        };
    };
    let door = line.review_door.clone();
    let on_split = on_split.filter(|_| !gate.split_rules.is_empty());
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
            if let Some(go) = on_split {
                button {
                    class: "btn-edit-sm",
                    "data-control": OPEN_SPLIT_RULES,
                    title: "Show the rules with no convention, where you accept an option or leave it to the client",
                    onclick: move |_| go.call(()),
                    "Open No convention"
                }
            }
        }
        IncompleteRun { reasons: incomplete }
        OpenChecks { gate: gate.clone(), on_open }
        // The reason ends the sentence: a trailing period of its own would print twice.
        if let Some(why) = tree_error.as_deref().map(|w| w.trim_end_matches('.')) {
            p { class: "held-work-unread", "The held work could not be read: {why}." }
        } else if let Some(tree) = tree {
            HeldWorkTree { gate, tree, open: tree_open, on_open }
        }
    }
}

/// The `data-control` mark of the link to the rows with an open check.
pub(crate) const SHOW_OPEN_CHECKS: &str = "export-open-checks";

/// The line on the findings that depend on a check. They hold nothing.
#[component]
fn OpenChecks(gate: ExportGateView, on_open: Callback<Door>) -> Element {
    let Some(line) = open_checks_line(&gate) else {
        return rsx! {};
    };
    rsx! {
        p { class: "section-hint export-open-checks", role: "status",
            "{line} "
            button {
                class: "btn-edit-sm",
                "data-control": SHOW_OPEN_CHECKS,
                onclick: move |_| on_open.call(Door::OpenChecks),
                "Show them in the table"
            }
        }
    }
}

#[cfg(test)]
thread_local! {
    /// How many times the panel built the held work tree.
    pub(crate) static HELD_TREE_BUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The line of a run that did not complete (#582): a client package cannot be built, and why, one
/// reason a line. Nothing when the run completed.
#[component]
fn IncompleteRun(reasons: Vec<String>) -> Element {
    if reasons.is_empty() {
        return rsx! {};
    }
    rsx! {
        div { class: "export-incomplete", role: "alert",
            p { class: "export-incomplete-head",
                "This inspection did not run to completion, so a client package cannot be built:"
            }
            ul { class: "export-incomplete-reasons",
                for r in reasons {
                    li { class: "export-incomplete-reason", "{r}" }
                }
            }
        }
    }
}

/// The element id of the fold button of the held work tree.
pub(crate) const HELD_FOLD_ID: &str = "held-work-fold";

/// The element id of a node's expand button, a Fix's Open Fix button or a row's Go to row button.
/// `path` is the node's own path in the tree (its ancestors' ids and its own), so ids are unique.
pub(crate) fn held_button_id(kind: &str, path: &str) -> String {
    format!("held-{kind}-{}", camerata_ui_core::tree::dom_token(path))
}

/// The held work as ONE tree (#613), in the PO's order: Area, Fix, Rule group, place, rows, each
/// with the count of held rows under it, so the reviewer works Fix by Fix. Folded under one button
/// so the panel stays one line until the reviewer opens it. The tree is built only while it is
/// open (and again only when the gate or the review tree changes), and each node draws its
/// children only once it is expanded, so a run of 30,000 held rows draws a handful of lines.
#[component]
fn HeldWorkTree(
    gate: ExportGateView,
    tree: TreeView,
    open: bool,
    on_open: Callback<Door>,
) -> Element {
    // The fold's state is the panel's own, set only by its button.
    let mut shown = use_signal(|| open);
    let total = camerata_ui_core::tree::export::held_keys(&gate).len()
        + gate.node_decisions_missing_members.len()
        + gate.split_rules.len();
    let nodes = use_memo(use_reactive((&gate, &tree), move |(gate, tree)| {
        if shown() {
            #[cfg(test)]
            HELD_TREE_BUILDS.with(|n| n.set(n.get() + 1));
            held_tree(&gate, &tree)
        } else {
            Vec::new()
        }
    }));
    if total == 0 {
        return rsx! {};
    }
    let is_open = shown();
    let arrow = if is_open { "\u{25be}" } else { "\u{25b8}" };
    rsx! {
        div { class: "held-work-tree", "data-test": "held-work-tree",
            button {
                class: "btn-edit-sm held-work-fold",
                id: "{HELD_FOLD_ID}",
                "aria-expanded": "{is_open}",
                onclick: move |_| shown.set(!is_open),
                "{arrow} Held work by Fix ({camerata_ui_core::tree::thousands(total)})"
            }
            if is_open {
                ul { class: "held-tree-level held-tree-top",
                    for n in nodes() {
                        HeldTreeNode { key: "{n.id}", path: n.id.clone(), node: n, expanded: open, on_open }
                    }
                }
            }
        }
    }
}

#[component]
fn HeldTreeNode(
    node: HeldNode,
    /// The node's ancestors' ids and its own, joined: unique in the tree.
    path: String,
    /// Draw the node's children from the start (the gallery).
    expanded: bool,
    on_open: Callback<Door>,
) -> Element {
    let mut open = use_signal(|| expanded);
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
                span { class: "held-tree-reason", "{node.reason}" }
                if let Some(door) = door {
                    button {
                        class: "btn-edit-sm held-tree-go",
                        id: "{held_button_id(\"go\", &path)}",
                        onclick: move |_| on_open.call(door.clone()),
                        "{node.action}"
                    }
                }
            }
        };
    }
    let is_open = open();
    let level_label = node.level_label();
    let arrow = if is_open { "\u{25be}" } else { "\u{25b8}" };
    let fix_door = (node.level == HeldLevel::Fix)
        .then(|| node.door.clone())
        .flatten();
    let also = (!node.also_areas.is_empty()).then(|| node.also_areas.join(", "));
    rsx! {
        li { class: "{class}",
            button {
                class: "btn-edit-sm held-tree-toggle",
                id: "{held_button_id(\"toggle\", &path)}",
                "aria-expanded": "{is_open}",
                onclick: move |_| open.set(!is_open),
                "{arrow}"
            }
            if !level_label.is_empty() {
                span { class: "held-tree-level-name", "{level_label}" }
            }
            span { class: "held-tree-label", "{node.label}" }
            span { class: "held-tree-count", "{node.count_text()}" }
            if let Some(also) = also {
                span { class: "held-tree-also", "also in {also}" }
            }
            if let Some(door) = fix_door {
                button {
                    class: "btn-edit-sm held-tree-open-fix",
                    id: "{held_button_id(\"openfix\", &path)}",
                    title: "{node.reason}",
                    onclick: move |_| on_open.call(door.clone()),
                    "Open Fix"
                }
            }
            if is_open {
                ul { class: "held-tree-level",
                    for c in node.children {
                        HeldTreeNode {
                            key: "{c.id}",
                            path: format!("{path}\u{1f}{}", c.id),
                            node: c,
                            expanded,
                            on_open,
                        }
                    }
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
    /// The inspection the page shows (#790), for a host that builds its own reads: `None` is the
    /// latest. A screen's shared [`ReviewApi`] already carries its own.
    #[props(default)]
    inspection: Option<String>,
    /// The open project was asked for and there is none. A blank `project_id` alone only says
    /// that it is not known yet.
    #[props(default)]
    no_project: bool,
    #[props(default)] on_open: Callback<Door>,
    children: Element,
) -> Element {
    // One keyed child per project and inspection: the child keeps the reads it mounted with. The
    // results screen draws the panel before the open project is known, and a child that stayed
    // would ask for a blank project's gate for as long as the screen is up.
    let shown = (project_id, inspection);
    rsx! {
        for (project_id , inspection) in std::iter::once(shown) {
            GateOnProject {
                key: "{project_id}/{inspection.as_deref().unwrap_or(\"latest\")}/{no_project}",
                project_id,
                inspection,
                no_project,
                on_open,
                {children.clone()}
            }
        }
    }
}

/// [`ExportGateHost`] on one project and one inspection.
#[component]
fn GateOnProject(
    project_id: String,
    inspection: Option<String>,
    no_project: bool,
    on_open: Callback<Door>,
    children: Element,
) -> Element {
    // Read the context outside the hook: a hook may not be called inside another hook's closure.
    let shared = try_use_context::<ReviewApi>();
    // With no project there is no gate to ask for: the group decisions stay off.
    let has_gate = shared.is_some() || !project_id.is_empty();
    let folder = use_app_folder();
    let api = use_hook(|| {
        shared.unwrap_or_else(|| {
            ReviewApi::http_for(
                &crate::bff_base(),
                project_id.clone(),
                inspection.as_deref(),
                folder,
            )
        })
    });
    let door = try_use_context::<DoorRequest>();
    let refresh = try_use_context::<ShellRefresh>();
    let held = try_use_context::<HeldRows>();
    // Where the read lands: the shared signal when the screen provides one (so the table marks the
    // same rows), else this host's own.
    let own = use_signal(ExportGateView::default);
    let mut gate = held.map_or(own, |h| h.gate);
    let own_read = use_signal(GateRead::default);
    let mut read = held.map_or(own_read, |h| h.read);
    // The review tree the held work is listed under (#613). Read with the gate; a failed read
    // leaves the line alone.
    let mut tree = use_signal(|| Option::<TreeView>::None);
    let mut tree_error = use_signal(|| Option::<String>::None);
    let reads = use_hook(SharedReads::default);
    // The answer the screen holds is about the project and inspection shown before: it does not
    // vouch for a group decision on this one.
    use_effect(move || {
        read.set(if no_project && !has_gate {
            GateRead::NoProject
        } else {
            GateRead::Reading
        });
    });
    // Read the gate now and again whenever a decision is written (the tree bumps the counter).
    use_effect(move || {
        if let Some(r) = refresh {
            let _ = r.0.read();
        }
        if !has_gate {
            return;
        }
        let api = api.clone();
        let reads = reads.clone();
        let ticket = reads.borrow_mut().ask("gate");
        spawn(async move {
            let answer = api.reads.export_gate().await;
            // A newer read is out: this one says how the gate was before a later decision.
            if !reads.borrow().is_latest(&ticket) {
                return;
            }
            match answer {
                Ok(g) => {
                    let blocked = g.is_blocked();
                    gate.set(g);
                    read.set(GateRead::Read);
                    if blocked {
                        // A failed read drops the tree it had: an old tree may name rows the gate
                        // no longer holds. The panel says why there is none.
                        let answer = api.reads.tree().await;
                        if !reads.borrow().is_latest(&ticket) {
                            return;
                        }
                        match answer {
                            Ok(t) => {
                                tree.set(Some(t));
                                tree_error.set(None);
                            }
                            Err(e) => {
                                tree.set(None);
                                tree_error.set(Some(e.message));
                            }
                        }
                    }
                }
                // A failed read leaves the last answer in place but no longer trusted.
                Err(_) => read.set(GateRead::Failed),
            }
        });
    });
    let table_keys = held.and_then(|h| h.table_keys.read().clone());
    // The Inspection page's button that lists the split rules (#1624).
    let on_split = try_use_context::<super::one_table::ViewControl>().map(|control| {
        Callback::new(move |()| {
            let mut view = control.view;
            view.set(camerata_ui_core::inspection_views::InspectionView::NoConvention);
            let _ = dioxus::document::eval(
                "document.querySelector('.kind-switch')?.scrollIntoView({block: 'start'});",
            );
        })
    });
    rsx! {
        ExportGate {
            gate: gate.read().clone(),
            tree: tree.read().clone(),
            tree_error: tree_error.read().clone(),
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
            on_split,
            {children}
        }
    }
}
