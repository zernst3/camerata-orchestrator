//! The tree lane (review UI spec section 5; design A6 and section 7).
//!
//! Two layers, per spec rule 1:
//!
//! - [`TreeScreen`] and the small views under it are props-only. Every judgment they draw (the
//!   counts line, the chips, which keys are armed, the batch sentence) comes from
//!   `camerata_ui_core::tree`; they choose words and pixels. The gallery renders them from
//!   fixtures and the tests render them from props.
//! - [`TreeHost`] owns the signals and the I/O. It reads through `ReviewApi` (never a request
//!   inside a view), loads a node's sites 500 at a time when the node opens (spec U1), and writes
//!   decisions and summary edits through the same handle.
//!
//! # Why the site rows are not a `CamerataTable`
//!
//! The spec draws the left column as one grouped `CamerataTable`. Three things in it do not fit
//! the review tree as built, which is why the site rows are a plain table here (the node
//! headers, the prompts and the keyboard map all reuse the Queue's classes and idioms):
//!
//! 1. A chorale group header takes host content only through `group_header_renderer`, a plain
//!    renderer with no hooks (the Queue draws its rule headers that way), and a node's header
//!    keeps its own chevron, check and counts line and its paging under it, so it is not one.
//! 2. A chorale cell renderer is `Fn + Send + Sync` and cannot hold a Dioxus `Callback`, so the
//!    tick checkbox on an outlier row and a row's focus cannot be a cell.
//! 3. The keyboard cursor walks the order the server returned the sites in, and a node pages by
//!    500 under its own header; a sortable, filterable table re-orders rows under the cursor.
//!
//! So sort and filter are not offered on these rows: the sites arrive in the server's fixed order
//! (severity, path, line), which is the order the spec's Severity and File:line sorts give.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use camerata_api_types::review_view::{SiteRow, TreeNodeView, TreeView, SITES_PAGE_SIZE};
use camerata_ui_core::edits::context_for;
use camerata_ui_core::edits::replaces::replaced_count_sentence;
use camerata_ui_core::tree::batch::{
    batch_allowed, batch_blocked_reason, batch_heading, batch_plan, decision_request,
    decision_state_for, plan_sentence, stale_summary_note, summary_edit_request, summary_text,
    why_text, BatchPlan, TreeUndo,
};
use camerata_ui_core::tree::export::Door;
use camerata_ui_core::tree::keys::{keys_hint, tree_command, tree_keys_armed, TreeCommand};
use camerata_ui_core::tree::shell::{lane_for_key, NOT_GROUP_REVIEWED, NO_INSPECTION};
use camerata_ui_core::tree::state::{
    Load, LoadedSites, SitesRequest, TreeIndex, TreeRef, TreeState,
};
use camerata_ui_core::tree::{
    count_terms, decision_cell, dom_token, file_line, indent_px, is_fully_decided, is_outlier,
    kind_tag_of, marker_cell, severity_badge, severity_label, stage1_cell, stage2_cell, thousands,
    CountTone, DecisionTone,
};
use camerata_ui_core::triage::{KeyMods, PaneCommand, PaneFocus, TriageState};
use dioxus::prelude::*;

use super::scan::kind_chip_parts;
use super::site_detail::code_bridge::use_code_bridge;
use super::site_detail::{use_detail, DetailEvent, DetailPanel, SiteDetailView};
use camerata_ui::review_io::{fetch_page, read_all_sites, ReviewApi};

/// The DOM id of the tree's focusable region. Tabbing into it arms the keys.
pub(crate) const TREE_REGION_ID: &str = "camerata-tree-region";

/// The row the cursor is on, node or site, for the follow-scroll.
pub(crate) const FOCUSED_ROW_SELECTOR: &str =
    "#camerata-tree-region .tree-node.focused, #camerata-tree-region .site-row.focused";

// ── What the screen shows ─────────────────────────────────────────────────────────────────

/// How the left column stands (spec section 5, "States").
#[derive(Clone, PartialEq, Debug)]
pub(crate) enum TreeStatus {
    /// The inspection has no sites: "No inspection to review."
    Empty,
    /// The tree request is in flight: five gray skeleton rows.
    Loading,
    /// The tree request failed, with the server's reason. A tree that had loaded stays.
    Failed(String),
    /// The tree is there.
    Ready,
}

/// A prompt open in the right pane. One prompt is open at a time, so the larger plan variant
/// costs nothing worth boxing it for.
#[derive(Clone, PartialEq, Debug)]
#[allow(clippy::large_enum_variant)]
pub(crate) enum TreePrompt {
    /// Reading every page of a node to work out what a batch would write.
    Planning {
        node: String,
        state: TriageState,
        read: usize,
        total: usize,
    },
    /// The plan is in; the reviewer types the reason.
    Batch {
        node: String,
        state: TriageState,
        plan: BatchPlan,
        reason: String,
        error: Option<String>,
        /// A closing ruling on a place that carries other rules asks what is being ruled out
        /// (#333); `None` for every other batch.
        ruling: Option<camerata_ui_core::tree::place::RulingChoice>,
    },
    /// The sites could not be read, so there is no plan.
    PlanFailed { node: String, message: String },
    /// Editing a node's summary.
    Summary {
        node: String,
        text: String,
        reason: String,
        error: Option<String>,
    },
    /// Editing one of a node's two client reasons (why it matters to the business, or
    /// technically).
    Why {
        node: String,
        field: camerata_api_types::edits::EditField,
        text: String,
        reason: String,
        error: Option<String>,
    },
    /// The reason for one site's Ignore or False positive.
    Site {
        node: String,
        key: String,
        state: TriageState,
        reason: String,
        error: Option<String>,
    },
}

impl TreePrompt {
    /// The node the prompt is about (for a site, the node it sits under).
    pub(crate) fn node(&self) -> &str {
        match self {
            Self::Planning { node, .. }
            | Self::Batch { node, .. }
            | Self::PlanFailed { node, .. }
            | Self::Summary { node, .. }
            | Self::Why { node, .. }
            | Self::Site { node, .. } => node,
        }
    }

    /// Whether `other` asks for the same thing, whatever has been typed since: the test a late
    /// reply makes before it touches the prompt that is open now.
    pub(crate) fn same_ask(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::Batch { node, state, .. },
                Self::Batch {
                    node: n, state: s, ..
                },
            ) => node == n && state == s,
            (Self::Summary { node, .. }, Self::Summary { node: n, .. }) => node == n,
            (
                Self::Why { node, field, .. },
                Self::Why {
                    node: n, field: f, ..
                },
            ) => node == n && field == f,
            (
                Self::Site {
                    node, key, state, ..
                },
                Self::Site {
                    node: n,
                    key: k,
                    state: s,
                    ..
                },
            ) => node == n && key == k && state == s,
            _ => false,
        }
    }

    /// Show `message` in the prompt, when it is one that is committed.
    fn refuse(&mut self, message: String) {
        match self {
            Self::Batch { error, .. }
            | Self::Summary { error, .. }
            | Self::Why { error, .. }
            | Self::Site { error, .. } => *error = Some(message),
            Self::Planning { .. } | Self::PlanFailed { .. } => {}
        }
    }
}

/// The undo bar as drawn.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct UndoBanner {
    pub message: String,
    /// Whole seconds left in the window; `None` once it has closed or was used. A closed bar is
    /// drawn spent: it keeps its place, so nothing moves under the pointer (#779).
    pub seconds_left: Option<u64>,
    /// The undo was pressed (the words say "Undone."), as against the window running out.
    pub undone: bool,
}

/// The offer after a group decision left rows with their own decision: how many, and the decision
/// to apply to them if the reviewer says so. It stays until applied or dismissed, because a Fix
/// decision has no node head to carry it.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct KeptOffer {
    pub decision_id: String,
    pub count: usize,
}

/// The two reasons the screen is not just the tree.
const SKELETON_ROWS: usize = 5;

// ── The screen ────────────────────────────────────────────────────────────────────────────

/// The whole tree lane: the tree on the left, the focused node or site on the right.
#[component]
pub(crate) fn TreeScreen(
    index: Rc<TreeIndex>,
    state: TreeState,
    status: TreeStatus,
    group_reviewed: bool,
    focus: PaneFocus,
    prompt: Option<TreePrompt>,
    undo: Option<UndoBanner>,
    /// Rows that kept their own decision after the last group decision, with the explicit action.
    #[props(default)]
    kept_offer: Option<KeptOffer>,
    /// The window is narrow, so the right pane sits under the tree (spec U6).
    #[props(default)]
    narrow: bool,
    /// Every keydown on the tree, as `(key, modifiers)`. The host runs it through
    /// `tree_command`; this component never decides what a key means.
    #[props(default)]
    on_key: Callback<(String, KeyMods)>,
    #[props(default)] on_focus: Callback<PaneFocus>,
    #[props(default)] on_toggle: Callback<String>,
    #[props(default)] on_focus_node: Callback<String>,
    #[props(default)] on_focus_site: Callback<(String, String)>,
    #[props(default)] on_tick: Callback<String>,
    /// Open another row of the same place: its key, rule id and sub-group.
    #[props(default)]
    on_goto: Callback<(String, String, String)>,
    #[props(default)] on_more: Callback<String>,
    #[props(default)] on_retry_node: Callback<String>,
    #[props(default)] on_retry: Callback<()>,
    #[props(default)] on_batch: Callback<TriageState>,
    #[props(default)] on_edit_summary: Callback<()>,
    #[props(default)] on_edit_why: Callback<camerata_api_types::edits::EditField>,
    #[props(default)] on_prompt_reason: Callback<String>,
    #[props(default)] on_prompt_text: Callback<String>,
    #[props(default)] on_prompt_commit: Callback<()>,
    #[props(default)] on_prompt_cancel: Callback<()>,
    #[props(default)] on_prompt_scope: Callback<bool>,
    #[props(default)] on_undo: Callback<()>,
    /// Apply the group decision with this id to the rows that kept their own decision.
    #[props(default)]
    on_apply_kept: Callback<String>,
    #[props(default)] on_dismiss_kept: Callback<()>,
    /// The site detail's open form, undo bar and notice (the host's `DetailCtl` makes them).
    #[props(default)]
    detail: DetailPanel,
    /// Everything the reviewer does in the site detail; the host runs it (`DetailCtl::handle`).
    #[props(default)]
    on_detail: Callback<DetailEvent>,
) -> Element {
    let armed = tree_keys_armed(focus);
    let prompt_open = prompt.is_some();
    let cursor_kind = state.cursor_kind();
    let blocks = tree_blocks(&index, &state);
    let focused_node = match &state.cursor {
        Some(TreeRef::Node(id)) => index.node(id).cloned(),
        _ => None,
    };
    let focused_site = match &state.cursor {
        Some(TreeRef::Site { node, key }) => {
            state.site(node, key).cloned().map(|r| (node.clone(), r))
        }
        _ => None,
    };
    // Keep the cursor's row on screen: a key, a door from the export panel or a click can land
    // on a row far down the page (the minimum scroll, so a row already in view does not jump).
    use_effect(use_reactive(&state.cursor, move |_| {
        super::viewer::follow_selected(FOCUSED_ROW_SELECTOR);
    }));
    let narrow_class = if narrow {
        "tree-lane narrow"
    } else {
        "tree-lane"
    };
    rsx! {
        // Above both columns and stuck to the top: the right column drops under the table in a
        // narrow window, and the five seconds of an undo are not worth spending on a scroll.
        UndoDock { undo, on_undo,
            if let Some(offer) = kept_offer {
                KeptOfferBar { offer, on_apply: on_apply_kept, on_dismiss: on_dismiss_kept }
            }
        }
        div { class: "{narrow_class}",
            div { class: "tree-left",
                if !group_reviewed && status == TreeStatus::Ready {
                    p { class: "review-note", "{NOT_GROUP_REVIEWED}" }
                }
                if let TreeStatus::Failed(message) = &status {
                    div { class: "review-banner", role: "alert",
                        span { class: "review-banner-msg", "{message}" }
                        button { class: "btn-edit-sm", onclick: move |_| on_retry.call(()), "Retry" }
                    }
                }
                {
                    match &status {
                        TreeStatus::Empty => rsx! {
                            p { class: "pane-empty", "{NO_INSPECTION}" }
                        },
                        TreeStatus::Loading => rsx! {
                            p { class: "review-loading", "Loading the tree" }
                            div { class: "tree-skel",
                                for n in 0..SKELETON_ROWS {
                                    div { key: "{n}", class: "tree-skel-row" }
                                }
                            }
                        },
                        _ => rsx! {},
                    }
                }
                if !index.is_empty() {
                    div {
                        class: "tree-region",
                        id: "{TREE_REGION_ID}",
                        // A focusable REGION: tabbing in arms the keys, tabbing out disarms them.
                        tabindex: "0",
                        onfocusin: move |_| on_focus.call(PaneFocus::Cursor),
                        onfocusout: move |_| on_focus.call(PaneFocus::Elsewhere),
                        onkeydown: move |e: KeyboardEvent| {
                            let m = e.modifiers();
                            let mods = KeyMods {
                                ctrl: m.contains(Modifiers::CONTROL),
                                alt: m.contains(Modifiers::ALT),
                                meta: m.contains(Modifiers::META),
                                shift: m.contains(Modifiers::SHIFT),
                            };
                            let key = e.key().to_string();
                            // Swallow only the presses the tree claims, so Tab still tabs and
                            // Cmd-C still copies. The claim test is `tree_command` itself.
                            if tree_command(focus, &key, mods, cursor_kind).is_some() {
                                e.prevent_default();
                                e.stop_propagation();
                            }
                            on_key.call((key, mods));
                        },
                        for block in blocks {
                            {
                                match block {
                                    Block::Node { node, open, focused } => rsx! {
                                        NodeRow {
                                            key: "n-{node.id}",
                                            node: *node,
                                            open,
                                            focused,
                                            on_toggle,
                                            on_focus: on_focus_node,
                                        }
                                    },
                                    Block::Sites { node, loaded, cursor_key } => rsx! {
                                        SiteTable {
                                            key: "s-{node}",
                                            node,
                                            loaded,
                                            cursor_key,
                                            ticked: state.ticked.clone(),
                                            on_focus_site,
                                            on_tick,
                                            on_goto,
                                            on_more,
                                            on_retry: on_retry_node,
                                        }
                                    },
                                }
                            }
                        }
                    }
                    div { class: "pane-actions tree-keys",
                        span {
                            class: if armed { "pane-keys armed" } else { "pane-keys off" },
                            "{keys_hint(armed, prompt_open)}"
                        }
                    }
                }
            }
            div { class: "tree-right",
                if let Some(node) = focused_node {
                    NodeSide {
                        crumbs: index.breadcrumb(&node.id),
                        node,
                        prompt: prompt.clone(),
                        on_batch,
                        on_edit_summary,
                        on_edit_why,
                        on_prompt_reason,
                        on_prompt_text,
                        on_prompt_commit,
                        on_prompt_cancel,
                        on_apply_kept,
                    }
                } else if let Some((node, row)) = focused_site {
                    {
                        let node_label = index.node(&node).map(|n| n.label.clone()).unwrap_or_default();
                        let ctx = context_for(&index, &state, &node, &row);
                        // A site's own reason prompt, or the place decision this row heads.
                        let site_prompt = prompt.clone().filter(|p| match p {
                            TreePrompt::Site { key, .. } => *key == row.site_key,
                            TreePrompt::Batch { node, .. } => {
                                !row.place_id.is_empty() && *node == row.place_id
                            }
                            _ => false,
                        });
                        let node_label = if row.place_id.is_empty() { node_label } else { "this place".to_string() };
                        rsx! {
                            SiteDetailView {
                                position: site_position(&state, &node, &row),
                                ticked: state.ticked.contains(&row.site_key),
                                unticked: state.place_unticked.clone(),
                                panel: detail.clone(),
                                ctx,
                                row,
                                on_event: on_detail,
                                if let Some(p) = site_prompt {
                                    TreePromptView {
                                        prompt: p,
                                        node_label,
                                        on_reason: on_prompt_reason,
                                        on_text: Callback::default(),
                                        on_commit: on_prompt_commit,
                                        on_cancel: on_prompt_cancel,
                                        on_scope: on_prompt_scope,
                                    }
                                }
                            }
                        }
                    }
                } else if !index.is_empty() {
                    p { class: "pane-empty", "Select a node or a site." }
                }
            }
        }
    }
}

/// `7 of 12` for the site the cursor is on.
fn site_position(state: &TreeState, node: &str, row: &SiteRow) -> String {
    let Some(loaded) = state.loaded.get(node) else {
        return String::new();
    };
    let at = loaded
        .rows
        .iter()
        .position(|r| r.site_key == row.site_key)
        .map_or(0, |p| p + 1);
    format!("{at} of {}", thousands(loaded.total.max(loaded.rows.len())))
}

// ── Blocks ────────────────────────────────────────────────────────────────────────────────

/// One piece of the left column: a node header, or the sites of an open sub-group under it.
#[derive(Clone, PartialEq, Debug)]
pub(crate) enum Block {
    Node {
        node: Box<TreeNodeView>,
        open: bool,
        focused: bool,
    },
    Sites {
        node: String,
        loaded: LoadedSites,
        cursor_key: Option<String>,
    },
}

/// The left column as blocks, in order: only what shows (the top level, and under an open node
/// its children, or for an open sub-group its sites).
pub(crate) fn tree_blocks(index: &TreeIndex, state: &TreeState) -> Vec<Block> {
    let mut out = Vec::new();
    let mut stack: Vec<String> = index.roots().map(|n| n.id.clone()).collect();
    stack.reverse();
    while let Some(id) = stack.pop() {
        let Some(node) = index.node(&id) else {
            continue;
        };
        let open = state.is_open(&id);
        out.push(Block::Node {
            node: Box::new(node.clone()),
            open,
            focused: state.cursor == Some(TreeRef::Node(id.clone())),
        });
        if !open {
            continue;
        }
        if index.holds_sites(&id) {
            if let Some(loaded) = state.loaded.get(&id) {
                let cursor_key = match &state.cursor {
                    Some(TreeRef::Site { node, key }) if *node == id => Some(key.clone()),
                    _ => None,
                };
                out.push(Block::Sites {
                    node: id.clone(),
                    loaded: loaded.clone(),
                    cursor_key,
                });
            }
        } else {
            let kids: Vec<String> = index.children(&id).map(|n| n.id.clone()).collect();
            stack.extend(kids.into_iter().rev());
        }
    }
    out
}

// ── A node header ─────────────────────────────────────────────────────────────────────────

/// One node of the tree: chevron, a green check when every site is decided, the label and the
/// counts line (spec section 2).
#[component]
fn NodeRow(
    node: TreeNodeView,
    open: bool,
    focused: bool,
    on_toggle: Callback<String>,
    on_focus: Callback<String>,
) -> Element {
    let token = dom_token(&node.id);
    let indent = indent_px(node.level);
    let terms = count_terms(&node.counts);
    let decided = is_fully_decided(&node.counts);
    let id_toggle = node.id.clone();
    let id_focus = node.id.clone();
    let class = match (focused, node.thrown_out) {
        (true, true) => "tree-node focused thrown-out",
        (true, false) => "tree-node focused",
        (false, true) => "tree-node thrown-out",
        (false, false) => "tree-node",
    };
    let flags = node.flags.join("\n");
    let n_flags = node.flags.len();
    rsx! {
        div {
            class: "{class}",
            id: "tree-node-{token}",
            "data-node": "{token}",
            style: "margin-left: {indent}px",
            onclick: move |_| on_focus.call(id_focus.clone()),
            button {
                class: "tree-chevron",
                title: if open { "Close" } else { "Open" },
                "aria-expanded": "{open}",
                onclick: move |e| {
                    e.stop_propagation();
                    on_toggle.call(id_toggle.clone());
                },
                if open { "v" } else { ">" }
            }
            if decided {
                span { class: "tree-check", title: "Nothing is left to decide here", "\u{2713}" }
            }
            span { class: "tree-label", title: "{node.label}", "{node.label}" }
            if n_flags > 0 {
                span { class: "tree-flag", title: "{flags}",
                    if n_flags == 1 { "1 flag" } else { "{n_flags} flags" }
                }
            }
            span { class: "tree-counts",
                for (i, term) in terms.into_iter().enumerate() {
                    span {
                        key: "{i}",
                        class: match term.tone {
                            CountTone::Plain => "",
                            CountTone::Amber => "count-amber",
                            CountTone::Orange => "count-orange",
                            CountTone::Red => "count-red",
                        },
                        if i > 0 { "\u{b7} " }
                        "{term.text}"
                    }
                }
            }
        }
    }
}

// ── The sites of a sub-group ──────────────────────────────────────────────────────────────

/// The sites loaded so far under an open sub-group, with "Show next 500" under them.
#[component]
fn SiteTable(
    node: String,
    loaded: LoadedSites,
    cursor_key: Option<String>,
    ticked: BTreeSet<String>,
    on_focus_site: Callback<(String, String)>,
    on_tick: Callback<String>,
    on_goto: Callback<(String, String, String)>,
    on_more: Callback<String>,
    on_retry: Callback<String>,
) -> Element {
    let indent = indent_px(camerata_api_types::review_view::TreeLevel::Subgroup) + 16;
    let node_token = dom_token(&node);
    let more_label = loaded.show_more_label();
    let first_load = loaded.rows.is_empty() && loaded.load == Load::Loading;
    rsx! {
        div { class: "tree-sites", style: "margin-left: {indent}px", "data-node": "{node_token}",
            if first_load {
                p { class: "sites-loading", "Loading sites" }
            }
            if !loaded.rows.is_empty() {
                table { class: "site-table",
                    // Fixed widths so every column, the Decision column included, is on screen
                    // at the spec's 1440 and 1000 pixel widths; long cells clip with a tooltip.
                    // The Decision cell wraps instead, with "inherited" on its own line.
                    colgroup {
                        col { style: "width: 22px" }
                        col { style: "width: 15%" }
                        col { style: "width: 9%" }
                        col { style: "width: 9%" }
                        col { style: "width: 20%" }
                        col { style: "width: 14%" }
                        col { style: "width: 9%" }
                        col { style: "width: 8%" }
                        col { style: "width: 16%" }
                        col { style: "width: 56px" }
                    }
                    thead {
                        tr {
                            th { class: "col-tick", "" }
                            th { "Markers" }
                            th { "Severity" }
                            th { "Kind" }
                            th { "File:line" }
                            th { "Headline" }
                            th { "Stage 1" }
                            th { "Stage 2" }
                            th { "Decision" }
                            th { class: "col-ask", "Ask" }
                        }
                    }
                    tbody {
                        for row in loaded.rows.iter().cloned() {
                            SiteRowView {
                                key: "{dom_token(&row.site_key)}",
                                node: node.clone(),
                                focused: cursor_key.as_deref() == Some(row.site_key.as_str()),
                                ticked: ticked.contains(&row.site_key),
                                row,
                                on_focus_site,
                                on_tick,
                                on_goto,
                            }
                        }
                    }
                }
            }
            {
                match &loaded.load {
                    Load::Failed(message) => rsx! {
                        div { class: "sites-error",
                            span { "{message}" }
                            button {
                                class: "btn-edit-sm",
                                onclick: {
                                    let node = node.clone();
                                    move |_| on_retry.call(node.clone())
                                },
                                "Retry"
                            }
                        }
                    },
                    // A refresh after a write keeps the rows and says nothing: a line that came
                    // and went under the table would move the tree below it (#799).
                    Load::Loading if !first_load && !loaded.refreshing => rsx! {
                        p { class: "sites-loading", "Loading the next sites" }
                    },
                    _ => rsx! {},
                }
            }
            if let Some(label) = more_label {
                // Kept through a refresh after a write, so the tree below does not move; a press
                // then asks for nothing until the page is in (`request_more`).
                if loaded.load == Load::Idle || loaded.refreshing {
                    div { class: "sites-more",
                        button {
                            class: "btn-edit-sm",
                            onclick: {
                                let node = node.clone();
                                move |_| on_more.call(node.clone())
                            },
                            "{label}"
                        }
                        span { "{thousands(loaded.rows.len())} of {thousands(loaded.total)} loaded" }
                    }
                }
            }
        }
    }
}

/// One site row (spec section 5, "Columns of a site row").
#[component]
fn SiteRowView(
    node: String,
    row: SiteRow,
    focused: bool,
    ticked: bool,
    on_focus_site: Callback<(String, String)>,
    on_tick: Callback<String>,
    on_goto: Callback<(String, String, String)>,
) -> Element {
    let token = dom_token(&row.site_key);
    let cell = marker_cell(&row);
    let also = camerata_ui_core::tree::place::also_match_chip(&row);
    let pointer = camerata_ui_core::tree::place::carried_pointer(&row);
    let carrier = row.carried_by.clone();
    let fold = cell.fold_label();
    let fold_tip = cell.fold_tip();
    let (kind_class, kind_label, kind_tip) = kind_chip_parts(kind_tag_of(&row));
    let decision = decision_cell(&row);
    let outlier = is_outlier(&row);
    let escalated = row
        .markers
        .contains(&camerata_api_types::review_view::Marker::Escalated);
    let mut class = String::from("site-row");
    if row.severity == "critical" {
        class.push_str(" finding-row-critical");
    }
    if escalated {
        class.push_str(" row-escalated");
    }
    if row.held.is_some() {
        class.push_str(" row-held");
    }
    if row.carried_by.is_some() {
        class.push_str(" row-carried");
    }
    if focused {
        class.push_str(" focused");
    }
    let stage2 = stage2_cell(&row);
    let ask = crate::cockpit::ask::AskTarget::of_site(&row);
    let key_row = row.site_key.clone();
    let key_tick = row.site_key.clone();
    let node_row = node.clone();
    rsx! {
        tr {
            class: "{class}",
            id: "site-{token}",
            "data-site": "{token}",
            "data-node": "{dom_token(&node)}",
            onclick: move |_| on_focus_site.call((node_row.clone(), key_row.clone())),
            td { class: "col-tick",
                if outlier {
                    input {
                        r#type: "checkbox",
                        checked: ticked,
                        title: "Include this outlier in the next batch decision",
                        "aria-label": "Include this outlier in the next batch decision",
                        onclick: move |e| e.stop_propagation(),
                        onchange: move |_| on_tick.call(key_tick.clone()),
                    }
                }
            }
            td { class: "col-markers",
                span { class: "mark-cell",
                    for chip in cell.shown.iter() {
                        span { key: "{chip.class}", class: "{chip.class}", title: "{chip.tip}", "{chip.label}" }
                    }
                    if let Some(fold) = fold {
                        span { class: "mark-fold", title: "{fold_tip}", "{fold}" }
                    }
                    if let Some(chip) = also {
                        span { class: "{chip.class}", title: "{chip.tip}", "{chip.label}" }
                    }
                }
            }
            td { class: "col-sev",
                span { class: "tree-badge tree-badge-{severity_badge(&row.severity)}",
                    "{severity_label(&row.severity)}"
                }
            }
            td { class: "col-kind",
                span { class: "{kind_class}", title: "{kind_tip}", "{kind_label}" }
            }
            td { class: "col-loc", title: "{row.repo}", "{file_line(&row)}" }
            td { class: "col-headline", title: "{row.headline}",
                if let (Some(text), Some(by)) = (pointer, carrier) {
                    a {
                        class: "carried-pointer",
                        href: "#",
                        title: "Open the row that carries this rule",
                        onclick: move |e| {
                            e.prevent_default();
                            e.stop_propagation();
                            on_goto.call((by.site_key.clone(), by.rule_id.clone(), by.node_id.clone()));
                        },
                        "{text}"
                    }
                } else {
                    "{row.headline}"
                }
            }
            td { class: "col-s1", title: "{row.stage1.reason}", "{stage1_cell(&row)}" }
            td { class: "col-s2",
                title: row.stage2.as_ref().map(|s| s.why.clone()).unwrap_or_default(),
                "{stage2}"
            }
            td { class: "col-dec",
                span {
                    class: match decision.tone {
                        DecisionTone::Decided => "dec-decided",
                        DecisionTone::Unresolved => "dec-unresolved",
                    },
                    "{decision.label}"
                }
                if decision.inherited {
                    span { class: "dec-inherited", "inherited" }
                }
                if let Some(note) = decision.note.clone() {
                    span { class: "dec-carried-note", "{note}" }
                }
            }
            // #454: ask the chat about this row.
            td { class: "col-ask",
                crate::cockpit::ask::AskButton { target: ask }
            }
        }
    }
}

// ── The right pane: a node ────────────────────────────────────────────────────────────────

/// The focused node: breadcrumb, summary, the four batch decisions, the counts.
#[component]
fn NodeSide(
    node: TreeNodeView,
    crumbs: Vec<(String, String)>,
    prompt: Option<TreePrompt>,
    on_batch: Callback<TriageState>,
    on_edit_summary: Callback<()>,
    on_edit_why: Callback<camerata_api_types::edits::EditField>,
    on_prompt_reason: Callback<String>,
    on_prompt_text: Callback<String>,
    on_prompt_commit: Callback<()>,
    on_prompt_cancel: Callback<()>,
    on_apply_kept: Callback<String>,
) -> Element {
    let allowed = batch_allowed(&node);
    let blocked = batch_blocked_reason(&node).unwrap_or_default();
    let c = node.counts;
    let crumb_text = crumbs
        .iter()
        .map(|(_, label)| label.as_str())
        .collect::<Vec<_>>()
        .join(" > ");
    let edited = node.summary_source == camerata_api_types::review_view::SummarySource::Reviewer;
    let stale_note = stale_summary_note(&node);
    let prompt_here = prompt.filter(|p| p.node() == node.id);
    let editing_summary = matches!(prompt_here, Some(TreePrompt::Summary { .. }));
    let decision_note = node.decision.as_ref().map(|d| {
        format!(
            "{} on {}: {} sites covered, {} left out. \u{201c}{}\u{201d}",
            camerata_ui_core::tree::decision_label(&d.state),
            camerata_ui_core::tree::short_date(&d.decided_at),
            thousands(d.covered),
            thousands(d.left_out),
            d.reason
        )
    });
    let kept_here = node
        .decision
        .as_ref()
        .filter(|d| d.kept_own > 0)
        .map(|d| (d.id.clone(), kept_own_sentence(d.kept_own)));
    rsx! {
        div { class: "node-head",
            div { class: "node-crumb", "{crumb_text}" }
            h3 { class: "node-title", "{node.label}" }
            if let Some(cause) = node.cause.clone() {
                p { class: "node-summary-none", "{cause}" }
            }
            div { class: "node-summary-head",
                span {
                    if edited {
                        "Summary (edited by you)"
                    } else if node.summary.is_some() {
                        "Summary (model)"
                    } else {
                        "Summary"
                    }
                }
                if !editing_summary {
                    button {
                        class: "btn-edit-sm",
                        title: "Edit this summary. It needs a reason. Press E while the tree has focus.",
                        onclick: move |_| on_edit_summary.call(()),
                        "Edit"
                    }
                }
            }
            if node.summary.is_some() {
                p { class: "node-summary", "{summary_text(&node)}" }
            } else {
                p { class: "node-summary-none", "No summary for this node." }
            }
            if let Some(note) = stale_note {
                p { class: "node-stale-note", "{note}" }
            }
            for field in [
                camerata_api_types::edits::EditField::WhyBusiness,
                camerata_api_types::edits::EditField::WhyTechnical,
            ] {
                div { key: "{field.wire_name()}", class: "node-why",
                    div { class: "node-summary-head",
                        span { "{camerata_ui_core::edits::field_label(field)}" }
                        if !matches!(&prompt_here, Some(TreePrompt::Why { field: f, .. }) if *f == field) {
                            button {
                                class: "btn-edit-sm",
                                title: "Edit this text. The client workbook reads it. It needs a reason.",
                                onclick: move |_| on_edit_why.call(field),
                                "Edit"
                            }
                        }
                    }
                    if why_text(&node, field).trim().is_empty() {
                        p { class: "node-summary-none", "None written for this node." }
                    } else {
                        p { class: "node-summary", "{why_text(&node, field)}" }
                    }
                }
            }
            if !node.flags.is_empty() {
                div { class: "node-flags",
                    for (i, flag) in node.flags.iter().enumerate() {
                        span { key: "{i}", class: "review-flag-chip", "{flag}" }
                    }
                }
            }
            div { class: "node-actions",
                for (state, label) in BATCH_BUTTONS {
                    button {
                        key: "{label}",
                        class: "btn-edit-sm pane-dispose",
                        disabled: !allowed,
                        title: if allowed { "Decide every site here that the batch covers. It needs a reason." } else { "{blocked}" },
                        onclick: move |_| on_batch.call(state),
                        "{label}"
                    }
                }
                if allowed && (c.outliers > 0 || c.held > 0) {
                    span { class: "node-actions-note",
                        "{batch_note(c.outliers, c.held)}"
                    }
                }
            }
            if let Some(p) = prompt_here {
                TreePromptView {
                    prompt: p,
                    node_label: node.label.clone(),
                    on_reason: on_prompt_reason,
                    on_text: on_prompt_text,
                    on_commit: on_prompt_commit,
                    on_cancel: on_prompt_cancel,
                }
            }
            div { class: "node-facts",
                span { "Sites {thousands(c.sites)}" }
                if c.escalated > 0 { span { class: "count-amber", "Escalated {thousands(c.escalated)}" } }
                if c.outliers > 0 { span { class: "count-orange", "Outliers {thousands(c.outliers)}" } }
                if c.new_since_decision > 0 { span { class: "count-orange", "New since decision {thousands(c.new_since_decision)}" } }
                if c.stale > 0 { span { "Stale {thousands(c.stale)}" } }
                if c.held > 0 { span { class: "count-red", "Held {thousands(c.held)}" } }
                span { "Decided {thousands(c.decided)}" }
                if c.no_decision > 0 { span { "Need no decision {thousands(c.no_decision)}" } }
            }
            if let Some(note) = decision_note {
                p { class: "node-decision", "{note}" }
            }
            if let Some((decision_id, sentence)) = kept_here {
                p { class: "node-kept-own",
                    span { "{sentence}" }
                    button {
                        class: "btn-edit-sm",
                        id: "{NODE_APPLY_KEPT_ID}",
                        title: "Apply this group decision to those rows too. Each row's own earlier decision stays in the record.",
                        onclick: move |_| on_apply_kept.call(decision_id.clone()),
                        "Apply to them too"
                    }
                }
            }
        }
    }
}

/// The element ids of the apply buttons, so a test can press the real ones.
pub(crate) const NODE_APPLY_KEPT_ID: &str = "node-apply-kept";
pub(crate) const OFFER_APPLY_KEPT_ID: &str = "tree-apply-kept";
pub(crate) const OFFER_DISMISS_KEPT_ID: &str = "tree-dismiss-kept";

/// What the toast says after the explicit apply. Nothing changes for a row the reviewer decided
/// again, merged or held since the group decision, and the message says so rather than "0 rows".
pub(crate) fn applied_message(count: usize) -> String {
    match count {
        0 => "Nothing was applied: the rows that kept their own decision have changed since, or are held for a decision of their own.".to_string(),
        1 => "The group decision was applied to 1 row that kept its own decision. The row's own earlier decision stays in the record.".to_string(),
        n => format!("The group decision was applied to {} rows that kept their own decision. Each row's own earlier decision stays in the record.", thousands(n)),
    }
}

/// `1 row kept its own decision.` / `3 rows kept their own decision.`
pub(crate) fn kept_own_sentence(count: usize) -> String {
    if count == 1 {
        "1 row kept its own decision.".to_string()
    } else {
        format!("{} rows kept their own decision.", thousands(count))
    }
}

/// The dock above both columns of a lane: the undo bar and, beside it, the offer a group
/// decision leaves (`children`). Its row is always there, one bar high (#799): with no bar it
/// holds an invisible one of the same size, and the offer sits beside the bar, not under it, so
/// neither arriving after a round trip nor leaving moves the columns under the pointer.
#[component]
pub(super) fn UndoDock(
    undo: Option<UndoBanner>,
    on_undo: Callback<()>,
    children: Element,
) -> Element {
    rsx! {
        div { class: "tree-undo-dock",
            if let Some(banner) = undo {
                TreeUndoBar { banner, on_undo }
            } else {
                div { class: "pane-undo pane-kept", aria_hidden: "true",
                    span { class: "pane-undo-msg", "data-label": "Undo" }
                    button { class: "btn-edit-sm pane-undo-btn", tabindex: "-1", "data-label": "Undo" }
                    span { class: "pane-undo-left", "data-label": "5s" }
                }
            }
            {children}
        }
    }
}

/// The bar that says rows kept their own decision and offers the explicit action.
#[component]
fn KeptOfferBar(offer: KeptOffer, on_apply: Callback<String>, on_dismiss: Callback<()>) -> Element {
    let sentence = kept_own_sentence(offer.count);
    let id = offer.decision_id.clone();
    rsx! {
        div { class: "pane-undo tree-kept-offer", role: "status",
            span { class: "pane-undo-msg", title: "{sentence} The group decision did not change them.", "{sentence} The group decision did not change them." }
            button {
                class: "btn-edit-sm",
                id: "{OFFER_APPLY_KEPT_ID}",
                onclick: move |_| on_apply.call(id.clone()),
                "Apply to them too"
            }
            button {
                class: "btn-edit-sm",
                id: "{OFFER_DISMISS_KEPT_ID}",
                onclick: move |_| on_dismiss.call(()),
                "Keep their own"
            }
        }
    }
}

/// The four batch decisions on a node head, with the label each carries.
const BATCH_BUTTONS: [(TriageState, &str); 4] = [
    (TriageState::Confirmed, "Confirm all"),
    (TriageState::Ignored, "Ignore all"),
    (TriageState::FalsePositive, "False positive all"),
    (TriageState::TechDebt, "Tech debt all"),
];

/// What a batch leaves out, from the node's own counts (the prompt gives the exact plan).
fn batch_note(outliers: usize, held: usize) -> String {
    let mut parts = Vec::new();
    if outliers > 0 {
        parts.push(format!(
            "{} {} excluded unless you tick {}",
            thousands(outliers),
            if outliers == 1 {
                "outlier is"
            } else {
                "outliers are"
            },
            if outliers == 1 { "it" } else { "them" }
        ));
    }
    if held > 0 {
        parts.push(format!(
            "{} held {} always excluded",
            thousands(held),
            if held == 1 { "row is" } else { "rows are" }
        ));
    }
    format!("{}.", parts.join("; "))
}

// ── Prompts ───────────────────────────────────────────────────────────────────────────────

/// The prompt that is open: the batch plan and its reason, the summary editor, or a site's
/// reason. The same amber-edged card as the Queue's (`queue-reason-prompt`): the same act.
#[component]
fn TreePromptView(
    prompt: TreePrompt,
    node_label: String,
    on_reason: Callback<String>,
    on_text: Callback<String>,
    on_commit: Callback<()>,
    on_cancel: Callback<()>,
    /// An answer to "What are you ruling out?": `true` is the whole place.
    #[props(default)]
    on_scope: Callback<bool>,
) -> Element {
    match prompt {
        TreePrompt::Planning { read, total, .. } => rsx! {
            div { class: "queue-reason-prompt",
                p { class: "batch-read",
                    "Reading the sites to plan the batch: {thousands(read)} of {thousands(total)}."
                }
                div { class: "queue-prompt-actions",
                    button { class: "btn-edit-sm queue-prompt-cancel", onclick: move |_| on_cancel.call(()), "Cancel" }
                }
            }
        },
        TreePrompt::PlanFailed { message, .. } => rsx! {
            div { class: "queue-reason-prompt",
                p { class: "batch-error", role: "alert", "{message}" }
                div { class: "queue-prompt-actions",
                    button { class: "btn-edit-sm queue-prompt-cancel", onclick: move |_| on_cancel.call(()), "Close" }
                }
            }
        },
        TreePrompt::Batch {
            state,
            plan,
            reason,
            error,
            ruling,
            ..
        } => {
            let heading = match &ruling {
                Some(r) if r.whole_place => r.question.whole_place_reason_label.clone(),
                _ => batch_heading(state, &plan, &node_label),
            };
            let sentence = plan_sentence(&plan);
            rsx! {
                div { class: "queue-reason-prompt",
                    if let Some(r) = ruling {
                        super::queue::RulingQuestionView { choice: r, on_scope }
                    }
                    label { class: "rule-modal-label", "{heading}" }
                    p { class: "batch-sentence", "{sentence}" }
                    ReasonField { reason, placeholder: "why (the export reads this)", on_reason, on_commit, on_cancel }
                    if let Some(error) = error {
                        p { class: "batch-error", role: "alert", "{error}" }
                    }
                    PromptButtons { commit_disabled: plan.is_empty(), on_commit, on_cancel }
                }
            }
        }
        TreePrompt::Summary {
            text,
            reason,
            error,
            ..
        } => rsx! {
            div { class: "queue-reason-prompt",
                label { class: "rule-modal-label", "Edit the summary of this node" }
                textarea {
                    class: "addressee-input summary-input",
                    rows: "6",
                    autofocus: true,
                    value: "{text}",
                    oninput: move |e| on_text.call(e.value()),
                    onkeydown: move |e: KeyboardEvent| {
                        e.stop_propagation();
                        if e.key() == Key::Escape {
                            on_cancel.call(());
                        }
                    },
                }
                label { class: "rule-modal-label", "Why the model's summary was wrong (required)" }
                ReasonField { reason, placeholder: "why (recorded with the edit)", on_reason, on_commit, on_cancel }
                if let Some(error) = error {
                    p { class: "batch-error", role: "alert", "{error}" }
                }
                PromptButtons { commit_disabled: false, on_commit, on_cancel }
            }
        },
        TreePrompt::Why {
            field,
            text,
            reason,
            error,
            ..
        } => rsx! {
            div { class: "queue-reason-prompt",
                label { class: "rule-modal-label", "Edit: {camerata_ui_core::edits::field_label(field)}" }
                textarea {
                    class: "addressee-input summary-input",
                    rows: "5",
                    autofocus: true,
                    value: "{text}",
                    oninput: move |e| on_text.call(e.value()),
                    onkeydown: move |e: KeyboardEvent| {
                        e.stop_propagation();
                        if e.key() == Key::Escape {
                            on_cancel.call(());
                        }
                    },
                }
                label { class: "rule-modal-label", "Why the text was wrong (required)" }
                ReasonField { reason, placeholder: "why (recorded with the edit)", on_reason, on_commit, on_cancel }
                if let Some(error) = error {
                    p { class: "batch-error", role: "alert", "{error}" }
                }
                PromptButtons { commit_disabled: false, on_commit, on_cancel }
            }
        },
        TreePrompt::Site {
            state,
            reason,
            error,
            ..
        } => rsx! {
            div { class: "queue-reason-prompt",
                label { class: "rule-modal-label", "Reason for \u{201c}{state.label()}\u{201d} on 1 site (required)" }
                ReasonField { reason, placeholder: "why (the export reads this)", on_reason, on_commit, on_cancel }
                if let Some(error) = error {
                    p { class: "batch-error", role: "alert", "{error}" }
                }
                PromptButtons { commit_disabled: false, on_commit, on_cancel }
            }
        },
    }
}

/// The reason field: pre-focused, Enter commits, Esc cancels, and a letter typed here is never
/// read as a decision.
#[component]
fn ReasonField(
    reason: String,
    placeholder: String,
    on_reason: Callback<String>,
    on_commit: Callback<()>,
    on_cancel: Callback<()>,
) -> Element {
    rsx! {
        textarea {
            class: "addressee-input queue-reason-input",
            rows: "2",
            placeholder: "{placeholder}",
            value: "{reason}",
            onmounted: move |e| {
                spawn(async move {
                    let _ = e.set_focus(true).await;
                });
            },
            oninput: move |e| on_reason.call(e.value()),
            onkeydown: move |e: KeyboardEvent| {
                e.stop_propagation();
                match e.key() {
                    Key::Escape => on_cancel.call(()),
                    Key::Enter if !e.modifiers().contains(Modifiers::SHIFT) => {
                        e.prevent_default();
                        on_commit.call(());
                    }
                    _ => {}
                }
            },
        }
    }
}

#[component]
fn PromptButtons(
    commit_disabled: bool,
    on_commit: Callback<()>,
    on_cancel: Callback<()>,
) -> Element {
    rsx! {
        div { class: "queue-prompt-actions",
            button {
                class: "btn-run queue-prompt-commit",
                disabled: commit_disabled,
                onclick: move |_| on_commit.call(()),
                "Commit \u{2192}"
            }
            button { class: "btn-edit-sm queue-prompt-cancel", onclick: move |_| on_cancel.call(()), "Cancel" }
        }
    }
}

/// The five second undo bar, in the Queue's markup. Once its window closes (or Undo was pressed)
/// it stays in place, drawn spent with its button disabled and hidden: the dock sits above both
/// columns, so removing it would move the detail pane up under the pointer, and a press aimed at
/// Reapply could land on Confirmed (#779).
#[component]
pub(super) fn TreeUndoBar(banner: UndoBanner, on_undo: Callback<()>) -> Element {
    let live = banner.seconds_left.is_some();
    rsx! {
        div { class: if live { "pane-undo" } else { "pane-undo spent" },
            // Only the words are announced; the countdown beside them is not, or a screen reader
            // would read the bar again every second.
            span { class: "pane-undo-msg", role: "status", title: "{banner.message}",
                "{banner.message}"
                if !live && !banner.undone {
                    span { class: "visually-hidden", "Undo no longer available" }
                }
            }
            button {
                class: "btn-edit-sm pane-undo-btn",
                disabled: !live,
                onclick: move |_| on_undo.call(()),
                "Undo"
            }
            span { class: "pane-undo-left", aria_hidden: "true", "{banner.seconds_left.unwrap_or(0)}s" }
        }
    }
}

/// The dock's bar at `now_ms`, if any. A closed bar is kept (spent) until the next decision
/// replaces it or the lane is left; dropping it on a cursor move would move the pane again.
pub(crate) fn dock_banner(undo: Option<&TreeUndo>, now_ms: u64) -> Option<UndoBanner> {
    undo.map(|u| UndoBanner {
        message: u.message.clone(),
        seconds_left: u.seconds_left(now_ms),
        undone: u.done,
    })
}

// ── The host ──────────────────────────────────────────────────────────────────────────────

/// A request from outside the tree to show a site (the export panel's `open`): the shell
/// switches to the Tree lane and the tree opens it.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct DoorRequest(pub Signal<Option<Door>>);

/// A counter the tree bumps after every write, so the shell re-reads its counts and its gate.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct ShellRefresh(pub Signal<u32>);

/// A screen's count of the reads it has asked for, shared by the tasks that make them: only the
/// answer to the newest read of a view is shown.
pub(crate) type SharedReads = Rc<std::cell::RefCell<camerata_ui_core::latest_read::LatestReads>>;

/// The tree lane with its signals and its I/O.
#[component]
pub(crate) fn TreeHost(
    /// The commit each repo of the run was inspected at (the shell's `audited_shas`).
    #[props(default)]
    audited_shas: ReadSignal<BTreeMap<String, String>>,
) -> Element {
    let api = use_context::<ReviewApi>();
    let refresh = try_use_context::<ShellRefresh>();
    let door = try_use_context::<DoorRequest>();
    let lanes = try_use_context::<super::review_shell::LaneControl>();
    let toasts = try_use_context::<Signal<Vec<crate::toast::Toast>>>();
    let epoch = use_hook(std::time::Instant::now);

    let mut loaded_tree = use_signal(|| Option::<TreeView>::None);
    let mut tree_error = use_signal(|| Option::<String>::None);
    let mut tree_loading = use_signal(|| true);
    let mut state = use_signal(TreeState::default);
    let mut focus = use_signal(|| PaneFocus::Elsewhere);
    let mut prompt = use_signal(|| Option::<TreePrompt>::None);
    let mut undo = use_signal(|| Option::<TreeUndo>::None);
    let mut kept_offer = use_signal(|| Option::<KeptOffer>::None);
    let mut now_ms = use_signal(|| 0u64);

    let index = use_memo(move || {
        Rc::new(
            loaded_tree
                .read()
                .as_ref()
                .map(TreeIndex::new)
                .unwrap_or_default(),
        )
    });

    // The tree: load it, and load it again after every write. What loaded stays when a reload
    // fails.
    let reads = use_hook(SharedReads::default);
    let reload_tree = use_callback({
        let api = api.clone();
        let reads = reads.clone();
        move |()| {
            let api = api.clone();
            let reads = reads.clone();
            let ticket = reads.borrow_mut().ask("tree");
            tree_loading.set(true);
            spawn(async move {
                let answer = api.reads.tree().await;
                if !reads.borrow().is_latest(&ticket) {
                    return;
                }
                match answer {
                    Ok(t) => {
                        loaded_tree.set(Some(t));
                        tree_error.set(None);
                    }
                    Err(e) => tree_error.set(Some(e.message)),
                }
                tree_loading.set(false);
            });
        }
    });
    use_hook(|| reload_tree.call(()));

    // Read what the state asks for, one page per request. A node's sites are asked for again
    // after a write, so only the newest read of each node is shown.
    let fetch = use_callback({
        let api = api.clone();
        move |requests: Vec<SitesRequest>| {
            for req in requests {
                let api = api.clone();
                let reads = reads.clone();
                let ticket = reads.borrow_mut().ask(&format!("sites:{}", req.node));
                spawn(async move {
                    let answer = fetch_page(&*api.reads, &req).await;
                    if !reads.borrow().is_latest(&ticket) {
                        return;
                    }
                    match answer {
                        Ok(page) => state.write().apply_page(&page),
                        Err(e) => state.write().apply_failure(&req.node, &e.message),
                    }
                });
            }
        }
    });

    // After a write: the tree counts, the open sub-groups' sites and the shell's counts.
    let after_write = use_callback(move |()| {
        reload_tree.call(());
        let idx = index.peek().clone();
        let roots: Vec<String> = idx.roots().map(|n| n.id.clone()).collect();
        let mut requests = Vec::new();
        for root in roots {
            requests.extend(state.write().reload_under(&idx, &root));
        }
        fetch.call(requests);
        if let Some(mut r) = refresh {
            *r.0.write() += 1;
        }
    });

    let toast = use_callback(move |(kind, message): (crate::toast::ToastKind, String)| {
        if let Some(toasts) = toasts {
            crate::toast::push_toast(toasts, kind, message);
        }
    });

    // The undo clock: four ticks a second, only while an undo's window is open (the last tick
    // lands after it closes and draws the bar spent).
    use_future(move || async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
            let shown = *now_ms.peek();
            if undo
                .peek()
                .as_ref()
                .is_some_and(|u| u.seconds_left(shown).is_some())
            {
                now_ms.set(crate::cockpit::undo_clock::now_ms(epoch));
            }
        }
    });

    // The site detail: the open form, its undo bar and its writes. A write reloads the tree and
    // the shell like any other; a closed form gives the keyboard back to the tree.
    let detail = use_detail(
        after_write,
        Callback::new(move |()| super::viewer::focus_element(TREE_REGION_ID)),
    );
    // Another site (or a node) under the cursor: the form that was open was for the one before.
    let cursor_now = use_memo(move || state.read().cursor.clone());
    use_effect(move || {
        let _ = cursor_now();
        detail.reset();
    });
    // The site under the cursor and what the detail needs to know about its surroundings.
    let cursor_site = move || -> Option<(SiteRow, camerata_ui_core::edits::DetailContext)> {
        let st = state.peek();
        let Some(TreeRef::Site { node, key }) = st.cursor.clone() else {
            return None;
        };
        let row = st.site(&node, &key)?.clone();
        let idx = index.peek().clone();
        let ctx = context_for(&idx, &st, &node, &row);
        Some((row, ctx))
    };

    // `O` and `B`: the code viewer and the stacked view, reused from the flat Queue.
    let loaded_sites = use_memo(move || {
        state
            .read()
            .loaded
            .iter()
            .flat_map(|(node, l)| l.rows.iter().map(move |r| (node.clone(), r.clone())))
            .collect::<Vec<(String, SiteRow)>>()
    });

    let run_id = move || {
        loaded_tree
            .peek()
            .as_ref()
            .map(|t| t.run_id.clone())
            .unwrap_or_default()
    };

    // A door from the export panel: open the site's place in the tree and focus it.
    use_effect({
        let api = api.clone();
        move || {
            let Some(door) = door else {
                return;
            };
            let Some(wanted) = door.0.read().clone() else {
                return;
            };
            // A door to another lane (an Engine Check card) is that lane's to take.
            if wanted.lane() != camerata_ui_core::tree::shell::Lane::Tree {
                return;
            }
            if loaded_tree.read().is_none() {
                return;
            }
            let api = api.clone();
            let mut door_slot = door.0;
            spawn(async move {
                let idx = index.peek().clone();
                match wanted {
                    Door::Node { id } => {
                        let requests = state.write().open_path(&idx, &id);
                        state.write().focus_node(&id);
                        fetch.call(requests);
                    }
                    Door::EngineCard { .. } => {}
                    Door::Site {
                        key,
                        rule_id,
                        node_id,
                    } => match locate_site(&*api.reads, &idx, &node_id, &rule_id, &key).await {
                        Ok(Some(sub)) => {
                            let requests = state.write().open_path(&idx, &sub);
                            fetch.call(requests);
                            state.write().focus_site(&sub, &key);
                        }
                        Ok(None) => toast.call((
                            crate::toast::ToastKind::Info,
                            "That row is not in the tree any more.".to_string(),
                        )),
                        Err(message) => toast.call((
                            crate::toast::ToastKind::Error,
                            format!("Could not read the sites to find that row: {message}"),
                        )),
                    },
                }
                door_slot.set(None);
            });
        }
    });

    let status = if loaded_tree.read().is_some() {
        if index.read().is_empty() {
            TreeStatus::Empty
        } else if let Some(message) = tree_error.read().clone() {
            TreeStatus::Failed(message)
        } else {
            TreeStatus::Ready
        }
    } else if let Some(message) = tree_error.read().clone() {
        TreeStatus::Failed(message)
    } else if *tree_loading.read() {
        TreeStatus::Loading
    } else {
        TreeStatus::Empty
    };
    let group_reviewed = loaded_tree.read().as_ref().is_none_or(|t| t.group_reviewed);
    let banner = dock_banner(undo.read().as_ref(), now_ms());

    // One site decision: apply now, or raise the reason prompt.
    // A ruling the server would refuse on a thrown-out row (anything but a false positive) is
    // refused in words before a prompt opens or a request is made.
    let refuses = use_callback(
        move |(node, key, st): (String, String, TriageState)| -> bool {
            let row = state.peek().site(&node, &key).cloned();
            if row
                .as_ref()
                .is_some_and(|r| camerata_ui_core::edits::ruling_refused(r, st))
            {
                toast.call((
                    crate::toast::ToastKind::Info,
                    camerata_ui_core::edits::THROWN_OUT_REFUSAL.to_string(),
                ));
                return true;
            }
            false
        },
    );
    // Whether the prompt a write was made under is still the one that is open. A reply can land
    // after the reviewer has gone on to another prompt: that one is theirs, and stays as it is.
    let still_open = move |then: &Option<TreePrompt>| matches!((then, prompt.peek().as_ref()), (Some(then), Some(now)) if then.same_ask(now));
    // A refusal: in the prompt it answers when that is still open, else as a toast.
    let refuse = use_callback(move |(then, message): (Option<TreePrompt>, String)| {
        if still_open(&then) {
            if let Some(open) = prompt.write().as_mut() {
                open.refuse(message);
            }
        } else {
            toast.call((crate::toast::ToastKind::Error, message));
        }
    });
    let decide_site = use_callback({
        let api = api.clone();
        move |(node, key, st, reason): (String, String, TriageState, String)| {
            if refuses.call((node.clone(), key.clone(), st)) {
                return;
            }
            let row = state.peek().site(&node, &key).cloned();
            let run = run_id();
            let api = api.clone();
            let asked = prompt.peek().clone();
            spawn(async move {
                match super::site_detail::post_ruling(
                    &*api.writes,
                    row.as_ref(),
                    &key,
                    st,
                    &reason,
                    &run,
                )
                .await
                {
                    Ok((decision, note)) => {
                        undo.set(Some(
                            TreeUndo::for_site(
                                &decision.id,
                                st,
                                crate::cockpit::undo_clock::now_ms(epoch),
                            )
                            .with_note(note),
                        ));
                        if still_open(&asked) {
                            prompt.set(None);
                        }
                        after_write.call(());
                    }
                    Err(message) => {
                        // The row's stale decision changed since it was read: read the lane
                        // again, or every press sends the same out-of-date `replaces` (#798).
                        if camerata_ui_core::edits::replaces::read_again_after(&message) {
                            after_write.call(());
                        }
                        refuse.call((asked, message));
                    }
                }
            });
        }
    });

    // The stacked view's checked cards: one site decision each, in order, and one toast at the
    // end when any of them replaced an earlier decision (#798). The undo bar is the last row's.
    let decide_rows = use_callback({
        let api = api.clone();
        move |(rows, st, reason): (Vec<(String, String)>, TriageState, String)| {
            let with_rows: Vec<(Option<SiteRow>, String)> = rows
                .iter()
                .map(|(node, key)| (state.peek().site(node, key).cloned(), key.clone()))
                .collect();
            let run = run_id();
            let api = api.clone();
            spawn(async move {
                let done =
                    super::site_detail::post_rulings(&*api.writes, &with_rows, st, &reason, &run)
                        .await;
                if let Some((decision, note)) = done.last.clone() {
                    undo.set(Some(
                        TreeUndo::for_site(
                            &decision.id,
                            st,
                            crate::cockpit::undo_clock::now_ms(epoch),
                        )
                        .with_note(note),
                    ));
                    after_write.call(());
                } else if done.reads_again() {
                    after_write.call(());
                }
                if let Some(text) = done.replaced_toast(st) {
                    toast.call((crate::toast::ToastKind::Info, text));
                }
                if let Some(text) = done.kept_toast() {
                    toast.call((crate::toast::ToastKind::Info, text));
                }
                for message in done.refused {
                    toast.call((crate::toast::ToastKind::Error, message));
                }
            });
        }
    });

    // The viewer's and the stack's doors. Their decisions are this lane's site decisions.
    let project = try_use_context::<camerata_ui::review_io::ReviewProject>()
        .map(|p| p.0)
        .unwrap_or_default();
    let bridge = use_code_bridge(
        loaded_sites,
        audited_shas,
        project,
        decide_site,
        decide_rows,
        use_callback(move |(node, key): (String, String)| state.write().focus_site(&node, &key)),
        TREE_REGION_ID,
    );
    // `O` on the site under the cursor; `B` on its sub-group, or on the sub-group the cursor is on.
    let open_code = use_callback(move |()| {
        if let Some(TreeRef::Site { node, key }) = state.peek().cursor.clone() {
            bridge.open_code.call((node, key));
        }
    });
    let open_stack = use_callback(move |()| match state.peek().cursor.clone() {
        Some(TreeRef::Site { node, key }) => bridge.open_stack.call((node, Some(key))),
        Some(TreeRef::Node(id)) => bridge.open_stack.call((id, None)),
        None => {}
    });

    // `C`, `I`, `F` or `T` on a node: read every page of the node, work out the plan, and raise
    // the prompt with its sentence.
    // One plan is worked out at a time: asking for another gives up the one before.
    let plans = use_hook(SharedReads::default);
    let open_batch = use_callback({
        let api = api.clone();
        move |(node, st): (String, TriageState)| {
            let Some(decision) = decision_state_for(st) else {
                return;
            };
            let idx = index.peek().clone();
            let Some(view) = idx.node(&node).cloned() else {
                return;
            };
            if !batch_allowed(&view) {
                if let Some(why) = batch_blocked_reason(&view) {
                    toast.call((crate::toast::ToastKind::Info, why.to_string()));
                }
                return;
            }
            prompt.set(Some(TreePrompt::Planning {
                node: node.clone(),
                state: st,
                read: 0,
                total: view.counts.sites,
            }));
            let api = api.clone();
            let plans = plans.clone();
            let ticket = plans.borrow_mut().ask("plan");
            spawn(async move {
                let progress_node = node.clone();
                let ticked = state.peek().ticked.clone();
                let planned = plan_batch(&*api.reads, &node, &decision, &ticked, |read, total| {
                    let still_planning = plans.borrow().is_latest(&ticket)
                        && matches!(
                            prompt.peek().as_ref(),
                            Some(TreePrompt::Planning { node: n, .. }) if *n == progress_node
                        );
                    if still_planning {
                        prompt.set(Some(TreePrompt::Planning {
                            node: progress_node.clone(),
                            state: st,
                            read,
                            total,
                        }));
                    }
                })
                .await;
                // The reviewer may have closed the prompt, or asked for another decision on the
                // same node, while the sites were coming.
                if !plans.borrow().is_latest(&ticket)
                    || !matches!(prompt.peek().as_ref(), Some(TreePrompt::Planning { node: n, .. }) if *n == node)
                {
                    return;
                }
                match planned {
                    Ok(plan) => prompt.set(Some(TreePrompt::Batch {
                        node,
                        state: st,
                        plan,
                        reason: String::new(),
                        error: None,
                        ruling: None,
                    })),
                    Err(message) => prompt.set(Some(TreePrompt::PlanFailed { node, message })),
                }
            });
        }
    });

    // A decision on a row that carries other rules at its place is a decision on the place
    // (D2): the plan names every rule it writes and every rule it leaves out, and the reason is
    // required. Returns false for a row that carries nothing, which decides as before.
    let open_place = use_callback(move |st: TriageState| -> bool {
        let Some(TreeRef::Site { node, key }) = state.peek().cursor.clone() else {
            return false;
        };
        let Some(row) = state.peek().site(&node, &key).cloned() else {
            return false;
        };
        if row.carries.is_empty() || row.place_id.is_empty() {
            return false;
        }
        let Some(decision) = decision_state_for(st) else {
            return false;
        };
        // A closing ruling is about one rule unless the reviewer says otherwise, as in the queue:
        // the carried rules start unticked and the prompt asks the one question (#333).
        let (plan, ruling) = camerata_ui_core::tree::place::place_ruling(
            &row,
            &decision,
            &state.peek().place_unticked,
        );
        prompt.set(Some(TreePrompt::Batch {
            node: plan.node.clone(),
            state: st,
            plan,
            reason: String::new(),
            error: None,
            ruling,
        }));
        true
    });
    let goto = use_callback(move |(key, rule_id, node_id): (String, String, String)| {
        if let Some(mut d) = door {
            d.0.set(Some(Door::Site {
                key,
                rule_id,
                node_id,
            }));
        }
    });

    let commit = use_callback({
        let api = api.clone();
        move |()| {
            let current = prompt.peek().clone();
            let asked = current.clone();
            match current {
                Some(TreePrompt::Batch {
                    state: st,
                    plan,
                    reason,
                    ..
                }) => {
                    let api = api.clone();
                    let run = run_id();
                    spawn(async move {
                        match commit_batch_partial(&*api.writes, &plan, &reason, &run).await {
                            Ok((recorded, also)) => {
                                let decision_id = recorded.decision.id.clone();
                                let kept = camerata_ui_core::tree::batch::kept_own_to_offer(
                                    &recorded.decision,
                                    &plan,
                                );
                                let offer = !kept.is_empty()
                                    && camerata_ui_core::tree::batch::offers_apply_after(
                                        &recorded.decision,
                                    );
                                kept_offer.set(offer.then(|| KeptOffer {
                                    decision_id: decision_id.clone(),
                                    count: kept.len(),
                                }));
                                undo.set(Some(
                                    TreeUndo::for_batch(
                                        &decision_id,
                                        camerata_ui_core::tree::batch::committed_row_count(
                                            &plan,
                                            &recorded.decision,
                                            &also,
                                        ),
                                        st,
                                        crate::cockpit::undo_clock::now_ms(epoch),
                                    )
                                    .with_note(replaced_count_sentence(recorded.replaced))
                                    .with_also_revoke(
                                        also,
                                        &camerata_ui_core::tree::batch::head_rule_name(&plan),
                                    ),
                                ));
                                if let Some(text) = kept_toast(&plan, &recorded.decision) {
                                    toast.call((crate::toast::ToastKind::Info, text));
                                }
                                state.write().ticked.retain(|k| !plan.keys.contains(k));
                                if still_open(&asked) {
                                    prompt.set(None);
                                }
                                after_write.call(());
                            }
                            // The head's own record stands: close the prompt (a second press
                            // would write it again), arm Undo for it and refresh the screen.
                            Err(failure) if failure.head_written.is_some() => {
                                let head_id = failure.head_written.unwrap_or_default();
                                undo.set(Some(TreeUndo::for_site(
                                    &head_id,
                                    st,
                                    crate::cockpit::undo_clock::now_ms(epoch),
                                )));
                                if still_open(&asked) {
                                    prompt.set(None);
                                }
                                toast.call((crate::toast::ToastKind::Error, failure.message));
                                after_write.call(());
                            }
                            // The place changed under the screen (#1215): say so, close the
                            // prompt (its plan is out of date) and read the tree again.
                            Err(failure) if screen_was_out_of_date(&failure.message) => {
                                if still_open(&asked) {
                                    prompt.set(None);
                                }
                                toast.call((crate::toast::ToastKind::Error, failure.message));
                                after_write.call(());
                            }
                            Err(failure) => refuse.call((asked, failure.message)),
                        }
                    });
                }
                Some(TreePrompt::Summary {
                    node, text, reason, ..
                }) => {
                    let idx = index.peek().clone();
                    let Some(view) = idx.node(&node).cloned() else {
                        return;
                    };
                    let api = api.clone();
                    let run = run_id();
                    spawn(async move {
                        match commit_summary(&*api.writes, &view, &text, &reason, &run).await {
                            Ok(()) => {
                                if still_open(&asked) {
                                    prompt.set(None);
                                }
                                toast.call((
                                    crate::toast::ToastKind::Info,
                                    "Summary saved. It replaces the model's summary in the review and the exports."
                                        .to_string(),
                                ));
                                after_write.call(());
                            }
                            Err(message) => refuse.call((asked, message)),
                        }
                    });
                }
                Some(TreePrompt::Why {
                    node,
                    field,
                    text,
                    reason,
                    ..
                }) => {
                    let idx = index.peek().clone();
                    let Some(view) = idx.node(&node).cloned() else {
                        return;
                    };
                    let api = api.clone();
                    let run = run_id();
                    spawn(async move {
                        let sent = match camerata_ui_core::tree::batch::why_edit_request(
                            &view, field, &text, &reason, &run,
                        ) {
                            Ok(req) => api
                                .writes
                                .post_edit(req)
                                .await
                                .map(|_| ())
                                .map_err(|e| e.message),
                            Err(e) => Err(e.message().to_string()),
                        };
                        match sent {
                            Ok(()) => {
                                if still_open(&asked) {
                                    prompt.set(None);
                                }
                                toast.call((
                                    crate::toast::ToastKind::Info,
                                    "Saved. The client workbook reads your text.".to_string(),
                                ));
                                after_write.call(());
                            }
                            Err(message) => refuse.call((asked, message)),
                        }
                    });
                }
                Some(TreePrompt::Site {
                    node,
                    key,
                    state: st,
                    reason,
                    ..
                }) => {
                    if reason.trim().is_empty() {
                        prompt.set(Some(TreePrompt::Site {
                            node,
                            key,
                            state: st,
                            reason,
                            error: Some(format!(
                                "A reason is required to move 1 site to \u{201c}{}\u{201d}.",
                                st.label()
                            )),
                        }));
                    } else {
                        decide_site.call((node, key, st, reason));
                    }
                }
                _ => {}
            }
        }
    });

    let on_key = use_callback(move |(key, mods): (String, KeyMods)| {
        let idx = index.peek().clone();
        let kind = state.peek().cursor_kind();
        // `1` to `5` switch lanes while the tree's own region has focus (no text field does).
        if *focus.peek() == PaneFocus::Cursor {
            if let Some(mut lanes) = lanes {
                let claimed = mods.ctrl || mods.alt || mods.meta;
                if let Some(next) = lane_for_key(&key, claimed, false) {
                    lanes.0.set(next);
                    return;
                }
            }
        }
        // While the detail waits for the letter of a field (`E` was pressed), the press is its.
        if *focus.peek() == PaneFocus::Cursor && detail.is_picking() {
            if let Some((row, ctx)) = cursor_site() {
                if detail.chord(&key, &row, &ctx) {
                    return;
                }
            }
        }
        let Some(cmd) = tree_command(*focus.peek(), &key, mods, kind) else {
            return;
        };
        match cmd {
            TreeCommand::Move(dir) => state.write().move_cursor(&idx, dir),
            TreeCommand::Open => {
                let requests = state.write().press_right(&idx);
                fetch.call(requests);
            }
            TreeCommand::Close => state.write().press_left(&idx),
            TreeCommand::Enter => {
                let requests = state.write().press_enter(&idx);
                fetch.call(requests);
            }
            TreeCommand::CollapseAll => state.write().collapse_all(&idx),
            TreeCommand::TickOutlier => {
                let cursor = state.peek().cursor.clone();
                if let Some(TreeRef::Site { node, key }) = cursor {
                    let row = state.peek().site(&node, &key).cloned();
                    if let Some(row) = row {
                        state.write().toggle_tick(&key, &row);
                    }
                }
            }
            TreeCommand::BatchPrompt(st) => {
                if let Some(TreeRef::Node(id)) = state.peek().cursor.clone() {
                    open_batch.call((id, st));
                }
            }
            TreeCommand::Site(PaneCommand::Dispose(st) | PaneCommand::PromptFor(st))
                if open_place.call(st) => {}
            TreeCommand::Site(PaneCommand::Dispose(st)) => {
                if let Some(TreeRef::Site { node, key }) = state.peek().cursor.clone() {
                    decide_site.call((node, key, st, String::new()));
                }
            }
            TreeCommand::Site(PaneCommand::PromptFor(st)) => {
                if let Some(TreeRef::Site { node, key }) = state.peek().cursor.clone() {
                    if refuses.call((node.clone(), key.clone(), st)) {
                        return;
                    }
                    prompt.set(Some(TreePrompt::Site {
                        node,
                        key,
                        state: st,
                        reason: String::new(),
                        error: None,
                    }));
                }
            }
            TreeCommand::EditSummary => {
                if let Some(TreeRef::Node(id)) = state.peek().cursor.clone() {
                    open_summary(&idx, &id, prompt);
                }
            }
            TreeCommand::Detail(key) => {
                if let Some((row, ctx)) = cursor_site() {
                    detail.open(key, &row, &ctx);
                }
            }
            TreeCommand::OpenCode => open_code.call(()),
            TreeCommand::OpenStack => open_stack.call(()),
            TreeCommand::Site(_) => {}
        }
    });

    let on_toggle = use_callback(move |id: String| {
        let idx = index.peek().clone();
        if state.peek().is_open(&id) {
            state.write().close_node(&idx, &id);
        } else {
            let requests = state.write().open_node(&idx, &id);
            fetch.call(requests);
        }
    });

    let on_undo = use_callback({
        let api = api.clone();
        move |()| {
            let Some(entry) = undo.peek().clone() else {
                return;
            };
            // A spent dock's button is disabled; a press that raced the close does nothing.
            if entry
                .seconds_left(crate::cockpit::undo_clock::now_ms(epoch))
                .is_none()
            {
                return;
            }
            // The dock stays, spent, rather than going at once (it would move the columns). Its
            // words say "Undone." only once the revoke has succeeded.
            let mut spent = entry.clone();
            spent.spend();
            undo.set(Some(spent));
            let armed = entry.armed_at_ms;
            let api = api.clone();
            spawn(async move {
                match revoke_undo(&*api.writes, &entry).await {
                    Ok(()) => {
                        // Only if the dock is still this one (another decision may have replaced it).
                        let current = undo.peek().clone();
                        if let Some(mut cur) = current.filter(|u| u.used && u.armed_at_ms == armed)
                        {
                            cur.mark_undone();
                            undo.set(Some(cur));
                        }
                        after_write.call(());
                    }
                    Err(failure) => {
                        // Half done: say which record was undone, arm Undo again for what is
                        // left, and refresh the screen (the place record is gone).
                        let left_dock = entry.left_after_partial_undo(
                            &failure.left,
                            crate::cockpit::undo_clock::now_ms(epoch),
                        );
                        if let Some(dock) = left_dock {
                            undo.set(Some(dock));
                            after_write.call(());
                        }
                        toast.call((crate::toast::ToastKind::Error, failure.message));
                    }
                }
            });
        }
    });

    // The explicit action: apply a group decision to the rows that kept their own decision.
    let on_apply_kept = use_callback({
        let api = api.clone();
        move |decision_id: String| {
            kept_offer.set(None);
            let api = api.clone();
            spawn(async move {
                match api.writes.apply_to_kept(&decision_id).await {
                    Ok(done) => {
                        toast.call((
                            crate::toast::ToastKind::Info,
                            applied_message(done.inherited_count),
                        ));
                        after_write.call(());
                    }
                    Err(e) => toast.call((crate::toast::ToastKind::Error, e.message)),
                }
            });
        }
    });

    rsx! {
        TreeScreen {
            index: index.read().clone(),
            state: state.read().clone(),
            status,
            group_reviewed,
            focus: focus(),
            prompt: prompt.read().clone(),
            undo: banner,
            kept_offer: kept_offer.read().clone(),
            on_apply_kept,
            on_dismiss_kept: move |()| kept_offer.set(None),
            on_key,
            on_focus: move |f: PaneFocus| {
                if let Some(next) = camerata_ui_core::triage::next_pane_focus(f, prompt.peek().is_some()) {
                    focus.set(next);
                }
            },
            on_toggle,
            on_focus_node: move |id: String| state.write().focus_node(&id),
            on_focus_site: move |(node, key): (String, String)| state.write().focus_site(&node, &key),
            on_goto: goto,
            on_tick: move |key: String| {
                let found = {
                    let st = state.peek();
                    st.loaded
                        .values()
                        .flat_map(|l| l.rows.iter())
                        .find(|r| r.site_key == key)
                        .cloned()
                };
                if let Some(row) = found {
                    state.write().toggle_tick(&key, &row);
                }
            },
            on_more: move |node: String| {
                let request = state.write().request_more(&node);
                fetch.call(request.into_iter().collect());
            },
            on_retry_node: move |node: String| {
                let idx = index.peek().clone();
                let requests = state.write().open_node(&idx, &node);
                fetch.call(requests);
            },
            on_retry: move |()| reload_tree.call(()),
            on_batch: move |st: TriageState| {
                if let Some(TreeRef::Node(id)) = state.peek().cursor.clone() {
                    open_batch.call((id, st));
                }
            },
            detail: detail.panel(),
            on_detail: move |event: DetailEvent| match event {
                // The lane's own: a decision, the outlier tick, the viewer and the stack.
                DetailEvent::Decide(st) => {
                    if open_place.call(st) {
                        return;
                    }
                    if let Some(TreeRef::Site { node, key }) = state.peek().cursor.clone() {
                        if refuses.call((node.clone(), key.clone(), st)) {
                            return;
                        }
                        if st.requires_reason() {
                            prompt.set(Some(TreePrompt::Site { node, key, state: st, reason: String::new(), error: None }));
                        } else {
                            decide_site.call((node, key, st, String::new()));
                        }
                    }
                }
                DetailEvent::Tick => {
                    if let Some((row, _)) = cursor_site() {
                        state.write().toggle_tick(&row.site_key.clone(), &row);
                    }
                }
                DetailEvent::TickCarried(carried_key) => {
                    if let Some((row, _)) = cursor_site() {
                        if let Some(rule) = row.carries.iter().find(|c| c.site_key == carried_key) {
                            state.write().toggle_carried(rule);
                        }
                    }
                }
                DetailEvent::GoTo(key, rule_id, node_id) => goto.call((key, rule_id, node_id)),
                DetailEvent::OpenCode => open_code.call(()),
                DetailEvent::OpenStack => open_stack.call(()),
                other => {
                    if let Some((row, ctx)) = cursor_site() {
                        detail.handle(other, &row, &ctx, &run_id());
                    }
                }
            },
            on_edit_summary: move |()| {
                if let Some(TreeRef::Node(id)) = state.peek().cursor.clone() {
                    let idx = index.peek().clone();
                    open_summary(&idx, &id, prompt);
                }
            },
            on_edit_why: move |field: camerata_api_types::edits::EditField| {
                if let Some(TreeRef::Node(id)) = state.peek().cursor.clone() {
                    let idx = index.peek().clone();
                    if let Some(view) = idx.node(&id) {
                        prompt.set(Some(TreePrompt::Why {
                            node: id.clone(),
                            field,
                            text: camerata_ui_core::tree::batch::why_text(view, field).to_string(),
                            reason: String::new(),
                            error: None,
                        }));
                    }
                }
            },
            on_prompt_reason: move |text: String| {
                if let Some(
                    TreePrompt::Batch { reason, .. }
                    | TreePrompt::Summary { reason, .. }
                    | TreePrompt::Why { reason, .. }
                    | TreePrompt::Site { reason, .. },
                ) = prompt.write().as_mut()
                {
                    *reason = text;
                }
            },
            on_prompt_text: move |text: String| {
                if let Some(
                    TreePrompt::Summary { text: t, .. } | TreePrompt::Why { text: t, .. },
                ) = prompt.write().as_mut()
                {
                    *t = text;
                }
            },
            on_prompt_commit: move |()| commit.call(()),
            on_prompt_scope: move |whole_place: bool| {
                if let Some(TreePrompt::Batch {
                    plan,
                    ruling: Some(r),
                    ..
                }) = prompt.write().as_mut()
                {
                    r.pick(plan, whole_place);
                }
            },
            on_prompt_cancel: move |()| {
                prompt.set(None);
                super::viewer::focus_element(TREE_REGION_ID);
            },
            on_undo,
        }
    }
}

fn open_summary(index: &TreeIndex, node: &str, mut prompt: Signal<Option<TreePrompt>>) {
    let Some(view) = index.node(node) else {
        return;
    };
    prompt.set(Some(TreePrompt::Summary {
        node: node.to_string(),
        text: summary_text(view).to_string(),
        reason: String::new(),
        error: None,
    }));
}

/// What a batch decision of `decision` at `node` would write. Reads every page of the node (500
/// at a time), works out the plan and keeps none of the rows: the tree holds only the sites it
/// has opened. `on_page` is told how many sites have been read so far.
pub(crate) async fn plan_batch(
    reads: &dyn camerata_ui::review_source::ReviewSource,
    node: &str,
    decision: &camerata_api_types::decisions::DecisionState,
    ticked: &BTreeSet<String>,
    on_page: impl FnMut(usize, usize),
) -> Result<BatchPlan, String> {
    let rows = read_all_sites(reads, node, on_page)
        .await
        .map_err(|e| e.message)?;
    Ok(batch_plan(node, decision, &rows, ticked))
}

/// Record the batch decision. Returns the id of the node record (the one the undo bar revokes).
/// A blank reason or an empty plan is refused here, before anything is posted, in the words the
/// reviewer reads; a refusal from the server comes back as its own words.
#[cfg(test)]
pub(crate) async fn commit_batch(
    writes: &dyn camerata_ui::review_io::ReviewWrites,
    plan: &BatchPlan,
    reason: &str,
    run_id: &str,
) -> Result<String, String> {
    commit_batch_recorded(writes, plan, reason, run_id)
        .await
        .map(|(done, _)| done.decision.id)
}

/// [`commit_batch`], answering the whole record: the screen reads which rows kept their own
/// decision from it.
///
/// The second answer lists the ids of the other records the commit wrote (#1200: the head's own
/// decision beside the place record), which the undo bar revokes after the place record.
#[cfg(test)]
pub(crate) async fn commit_batch_recorded(
    writes: &dyn camerata_ui::review_io::ReviewWrites,
    plan: &BatchPlan,
    reason: &str,
    run_id: &str,
) -> Result<(camerata_api_types::decisions::DecisionRecorded, Vec<String>), String> {
    commit_batch_partial(writes, plan, reason, run_id)
        .await
        .map_err(|f| f.message)
}

/// What the lane says when rows of a committed group decision kept a decision made elsewhere while
/// the prompt was open (#1713).
pub(crate) fn kept_toast(
    plan: &BatchPlan,
    decision: &camerata_api_types::decisions::Decision,
) -> Option<String> {
    camerata_ui_core::edits::replaces::kept_elsewhere_sentence(
        camerata_ui_core::tree::batch::kept_elsewhere(plan, decision),
    )
}

/// Whether a refused group decision was made on a plan that is out of date: rows were added to
/// the group (#1215), or its rows were decided elsewhere (#1713). The prompt then closes and the
/// lane reads again.
pub(crate) fn screen_was_out_of_date(refusal: &str) -> bool {
    camerata_api_types::decisions::is_members_changed(refusal)
        || camerata_ui_core::edits::replaces::read_again_after(refusal)
}

/// A commit that did not finish. `head_written` is the id of the held head's own record when it
/// was written before the place record was refused: that record stands and the screen must read
/// it (#1200).
#[derive(Debug)]
pub(crate) struct CommitFailure {
    pub message: String,
    pub head_written: Option<String>,
}

/// [`commit_batch_recorded`], telling a refusal that left the head's own record written from one
/// that wrote nothing.
pub(crate) async fn commit_batch_partial(
    writes: &dyn camerata_ui::review_io::ReviewWrites,
    plan: &BatchPlan,
    reason: &str,
    run_id: &str,
) -> Result<(camerata_api_types::decisions::DecisionRecorded, Vec<String>), CommitFailure> {
    let plain = |message: String| CommitFailure {
        message,
        head_written: None,
    };
    let req = decision_request(plan, reason, run_id).map_err(|e| plain(e.message().to_string()))?;
    // #1200: a held head the place decision also rules on by name is written first, so a refusal
    // of it leaves the place record unwritten. The record answered (and undone) is the place's.
    let mut also = Vec::new();
    if let Some(head) = camerata_ui_core::tree::batch::head_by_name_request(plan, reason, run_id)
        .map_err(|e| plain(e.message().to_string()))?
    {
        let done = writes
            .post_decision(head)
            .await
            .map_err(|e| plain(e.message))?;
        also.push(done.decision.id);
    }
    match writes.post_decision(req).await {
        Ok(recorded) => Ok((recorded, also)),
        Err(e) if !also.is_empty() => {
            let rule = camerata_ui_core::tree::batch::head_rule_name(plan);
            Err(CommitFailure {
                message: format!(
                    "The ruling on {rule} was written, but the place record was not: {}. Undo takes back the ruling on {rule}. Press {} again to write the place record.",
                    e.message.trim_end_matches('.'),
                    camerata_ui_core::tree::batch::decision_button_label(&plan.state)
                ),
                head_written: also.pop(),
            })
        }
        Err(e) => Err(plain(e.message)),
    }
}

/// An undo that did not finish. `left` holds the ids of the records still in place (the first is
/// revoked next) when the first revoke went through and a later one was refused.
#[derive(Debug)]
pub(crate) struct UndoFailure {
    pub message: String,
    pub left: Vec<String>,
}

/// Revoke what an undo bar stands for: its own record first (the place record), then every other
/// record the same commit wrote (#1200). A refusal after the first revoke says plainly which
/// records were undone and which were not, and names the ones left so Undo can be pressed again.
pub(crate) async fn revoke_undo(
    writes: &dyn camerata_ui::review_io::ReviewWrites,
    entry: &camerata_ui_core::tree::batch::TreeUndo,
) -> Result<(), UndoFailure> {
    writes
        .revoke_decision(&entry.decision_id)
        .await
        .map_err(|e| UndoFailure {
            message: e.message,
            left: Vec::new(),
        })?;
    for (at, id) in entry.also_revoke.iter().enumerate() {
        if let Err(e) = writes.revoke_decision(id).await {
            return Err(UndoFailure {
                message: format!(
                    "The place record was undone. The ruling on {} was not: {}.",
                    entry.also_rule,
                    e.message.trim_end_matches('.')
                ),
                left: entry.also_revoke[at..].to_vec(),
            });
        }
    }
    Ok(())
}

/// Record the edit of a node's summary (spec U4).
pub(crate) async fn commit_summary(
    writes: &dyn camerata_ui::review_io::ReviewWrites,
    node: &TreeNodeView,
    text: &str,
    reason: &str,
    run_id: &str,
) -> Result<(), String> {
    let req =
        summary_edit_request(node, text, reason, run_id).map_err(|e| e.message().to_string())?;
    writes.post_edit(req).await.map_err(|e| e.message)?;
    Ok(())
}

/// The sub-group a site sits in, found by reading the pages of its node (the sites route reads one
/// node; there is no read by key). `Ok(None)` when the tree has no such node or its sites do not
/// include the key; `Err` when a page could not be read, so the panel can say so.
pub(crate) async fn locate_site(
    source: &dyn camerata_ui::review_source::ReviewSource,
    index: &TreeIndex,
    node_id: &str,
    rule_id: &str,
    key: &str,
) -> Result<Option<String>, String> {
    // The row's own sub-group when the server named it; else the rule node its id spells, which
    // is right only for a native rule (a model-named or tool row lives elsewhere).
    let read_node = if node_id.is_empty() {
        format!("rule:{rule_id}")
    } else {
        node_id.to_string()
    };
    if index.node(&read_node).is_none() {
        return Ok(None);
    }
    let mut cursor: Option<String> = None;
    loop {
        let page = source
            .sites_page(&read_node, cursor.as_deref(), SITES_PAGE_SIZE)
            .await
            .map_err(|e| e.message)?;
        if let Some(row) = page.rows.iter().find(|r| r.site_key == key) {
            return Ok(row.group_path.get(2).cloned());
        }
        let Some(next) = page.next_cursor else {
            return Ok(None);
        };
        cursor = Some(next);
    }
}

#[cfg(test)]
mod replaces_tests;
#[cfg(test)]
mod ruling_tests;
#[cfg(test)]
mod tests;
