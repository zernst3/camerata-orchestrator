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

use camerata_api_types::review_view::{SiteRow, TreeNodeView, SITES_PAGE_SIZE};
use camerata_ui_core::decide_now::{MayDecide, NEXT_ROW_JUST_CAME};
use camerata_ui_core::depends_on_check::CheckDraft;
use camerata_ui_core::edits::context_for;
use camerata_ui_core::edits::replaces::replaced_count_sentence;
use camerata_ui_core::edits::DetailAction;
use camerata_ui_core::palette::PaletteAction;
use camerata_ui_core::tree::after_decision::GroupSent;
use camerata_ui_core::tree::batch::{
    batch_allowed, batch_blocked_reason, batch_heading, batch_plan, decision_request,
    decision_state_for, plan_sentence, stale_summary_note, summary_edit_request, summary_text,
    why_text, BatchPlan, TreeUndo,
};
use camerata_ui_core::tree::export::Door;
use camerata_ui_core::tree::group_severity::SeverityForm;
use camerata_ui_core::tree::keys::{
    group_edit_command, heard_keys, keys_hint, keys_hint_texts, tree_command, tree_keys_armed,
    TreeCommand, GROUP_EDIT_HINT,
};
use camerata_ui_core::tree::shell::{lane_for_key, NOT_GROUP_REVIEWED, NO_INSPECTION, NO_ROWS};
use camerata_ui_core::tree::state::{SitesRequest, TreeIndex, TreeRef, TreeState};
use camerata_ui_core::tree::thousands;
use camerata_ui_core::tree::timing;
use camerata_ui_core::tree::unshown;
use camerata_ui_core::triage::{
    reason_placeholder, FocusMove, KeyMods, PaneCommand, PaneFocus, TriageState,
};
use dioxus::prelude::*;

use super::decide_guard::{is_held_to_decide, use_decide_guard};
use super::site_detail::code_bridge::use_code_bridge;
use super::site_detail::{use_detail, DetailEvent, DetailPanel, SiteDetailView};
use camerata_ui::review_io::{fetch_page, read_all_sites, ReviewApi};
use camerata_ui::review_source::ReviewSourceError;
use group_check::GroupPress;
use group_severity::{GroupSeverity, GroupSeverityForm, SetTogether, SeverityAsk, GROUP_SEVERITY};

/// The DOM id of the tree's focusable region. Tabbing into it arms the keys.
pub(crate) const TREE_REGION_ID: &str = "camerata-tree-region";
/// The `data-control` mark of the undo bar's **Undo** button.
pub(crate) const UNDO_CONTROL: &str = "tree-undo";

/// The row the cursor is on, node or site, for the follow-scroll.
pub(crate) const FOCUSED_ROW_SELECTOR: &str =
    "#camerata-tree-region .tree-node.focused, #camerata-tree-region .site-row.focused";

// ── What the screen shows ─────────────────────────────────────────────────────────────────

/// How the left column stands (spec section 5, "States").
#[derive(Clone, PartialEq, Debug)]
pub(crate) enum TreeStatus {
    /// There is no inspection: "No inspection to review."
    Empty,
    /// An inspection is open and has no row for this table.
    NoRows,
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
    /// "Depends on a check" for the rows of the plan.
    Check {
        node: String,
        plan: Box<BatchPlan>,
        draft: Box<CheckDraft>,
        /// The form as it opened: what differs from it was typed.
        opened: Box<CheckDraft>,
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
    /// `E` was pressed on a group: the next letter says what is edited.
    PickEdit { node: String },
    /// One severity for the whole group; `None` while its rows are being read.
    Severity {
        node: String,
        form: Option<SeverityForm>,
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
            | Self::Check { node, .. }
            | Self::PlanFailed { node, .. }
            | Self::Summary { node, .. }
            | Self::Why { node, .. }
            | Self::PickEdit { node }
            | Self::Severity { node, .. }
            | Self::Site { node, .. } => node,
        }
    }

    /// What it would write, once that is worked out.
    fn plan(&self) -> Option<&BatchPlan> {
        match self {
            Self::Batch { plan, .. } => Some(plan),
            _ => None,
        }
    }

    /// Whether the prompt is about what is in hand: that group, that row, or the place of that row
    /// (`place`, empty when it has none).
    fn is_about(&self, in_hand: Option<&TreeRef>, place: Option<&str>) -> bool {
        match (in_hand, self) {
            (Some(TreeRef::Site { key, .. }), Self::Site { key: mine, .. }) => key == mine,
            (Some(TreeRef::Site { .. }), other) => {
                place.is_some_and(|p| !p.is_empty() && p == other.node())
            }
            (Some(TreeRef::Node(_)), Self::Site { .. }) | (None, _) => false,
            (Some(TreeRef::Node(id)), other) => id == other.node(),
        }
    }

    /// Whether it has fields that take the keyboard from the table. The wait after `E` has none.
    fn takes_keys(&self) -> bool {
        !matches!(self, Self::PickEdit { .. })
    }

    /// Whether the reviewer has typed nothing in it, so that closing it loses nothing.
    fn is_untouched(&self, index: &TreeIndex) -> bool {
        match self {
            Self::Planning { .. } | Self::PlanFailed { .. } | Self::PickEdit { .. } => true,
            Self::Severity { form, .. } => form.as_ref().is_none_or(|f| f.is_untouched()),
            Self::Batch { reason, .. } | Self::Site { reason, .. } => reason.trim().is_empty(),
            Self::Check { draft, opened, .. } => draft == opened,
            Self::Summary {
                node, text, reason, ..
            } => {
                let was = index.node(node).map(summary_text);
                reason.trim().is_empty() && was.is_none_or(|w| w == text)
            }
            Self::Why {
                node,
                field,
                text,
                reason,
                ..
            } => {
                let view = index.node(node);
                let was = view.map(|v| camerata_ui_core::tree::batch::why_text(v, *field));
                reason.trim().is_empty() && was.is_none_or(|w| w == text)
            }
        }
    }

    /// What a write from the prompt is about: the row of a site's, the node of every other.
    fn about(&self) -> &str {
        match self {
            Self::Site { key, .. } => key,
            other => other.node(),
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
    /// The critical, high and unsure ones among them, by name.
    pub major: Vec<unshown::MajorRow>,
    /// The rows it would apply to, as the review timer records them once it is applied (#1544).
    pub rows: Vec<camerata_ui_core::review_timer::RowRef>,
    /// The rows with the decision the table showed on each, which the apply names: one that was
    /// decided elsewhere since is not written over (#1713).
    pub seen: Vec<camerata_api_types::decisions::KeptRow>,
}

/// The two reasons the screen is not just the tree.
const SKELETON_ROWS: usize = 5;

/// How many outliers a group's detail lists as links before it says how many more there are.
const OUTLIERS_LISTED: usize = 12;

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
    /// What a ruling left open, in words.
    #[props(default)]
    left_open: Option<String>,
    #[props(default)] on_open_left: Callback<()>,
    #[props(default)] on_dismiss_left: Callback<()>,
    /// The window is narrow, so the right pane sits under the tree (spec U6).
    #[props(default)]
    narrow: bool,
    /// Every keydown on the tree, as `(key, modifiers)`. The host runs it through
    /// `tree_command`; this component never decides what a key means.
    #[props(default)]
    on_key: Callback<(String, KeyMods)>,
    #[props(default)] on_focus: Callback<PaneFocus>,
    #[props(default)] on_open: Callback<(String, bool)>,
    #[props(default)] on_focus_node: Callback<String>,
    #[props(default)] on_focus_site: Callback<(String, String)>,
    #[props(default)] on_tick: Callback<String>,
    /// Open another row of the same place: its key, rule id and sub-group.
    #[props(default)]
    on_goto: Callback<(String, String, String)>,
    /// The words of the "Back to" control after a jump to another finding; `None` when the
    /// reviewer has not jumped (#1137).
    #[props(default)]
    back_label: Option<String>,
    #[props(default)] on_back: Callback<()>,
    #[props(default)] on_more: Callback<String>,
    /// The reviewer chose another state tab, chip or search (#1137).
    #[props(default)]
    on_view: Callback<camerata_ui_core::tree::views::ViewState>,
    #[props(default)] on_retry_node: Callback<String>,
    /// Retry on "N groups could not be read" (#1137).
    #[props(default)]
    on_retry_feed: Callback<()>,
    /// "Read them": every page that is left (#1137).
    #[props(default)]
    on_read_rest: Callback<()>,
    /// The reviewer picked another order in the Order select (#1588).
    #[props(default)]
    on_order: Callback<camerata_ui_core::tree::order::ReviewOrder>,
    /// Export CSV: the rows the table shows (#1588).
    #[props(default)]
    on_export: Callback<()>,
    /// The commit each repo was inspected at, for the code around the focused row (#1588).
    #[props(default)]
    audited_shas: BTreeMap<String, String>,
    #[props(default)] on_retry: Callback<()>,
    #[props(default)] on_batch: Callback<TriageState>,
    /// "Tech debt now" on a group: the other bucket of the same decision (#1624).
    #[props(default)]
    on_batch_now: Callback<()>,
    /// One severity for the whole group.
    #[props(default)]
    on_severity: Callback<SeverityAsk>,
    /// Take the group's own decision, by its id, back from every row it decided.
    #[props(default)]
    on_group_unresolved: Callback<String>,
    /// The Engine Check filter of the toolbar (#1592); `None` where the table has no sample.
    #[props(default)]
    engine_check: Option<super::one_table::EngineChip>,
    #[props(default)] on_engine_check: Callback<()>,
    /// What a filter puts above the table: the escalation line while Escalated is on.
    #[props(default)]
    under_buttons: Option<Element>,
    /// What the side pane says above the row: why the engine put it before the reviewer.
    #[props(default)]
    side_top: Option<Element>,
    /// What takes the side pane over: the Engine Check cards while their filter is on.
    #[props(default)]
    side_pane: Option<Element>,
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
    let prompt_open = prompt.as_ref().is_some_and(TreePrompt::takes_keys);
    let cursor_kind = state.cursor_kind(&index);
    let in_hand = state.in_hand(&index).cloned();
    // The table's own keyboard handling stops a key it acts on from rising to the region, so the
    // lane's keys would never be heard. A capture listener on the region hands each key the lane
    // or the page acts on (`heard_keys`) to the region as a copy and stops the
    // original; typing in a field and every other key are left alone.
    let claimed = serde_json::to_string(&heard_keys(focus, cursor_kind)).unwrap_or_default();
    use_effect(use_reactive!(|claimed| {
        let script = format!(
            "window.__camerataClaimed = {claimed};
             const region = document.getElementById('{TREE_REGION_ID}');
             if (region && !region.__camerataCapture) {{
               region.__camerataCapture = true;
               region.addEventListener('keydown', e => {{
                 if (e.__camerataCopy || e.ctrlKey || e.altKey || e.metaKey) return;
                 const tag = (e.target && e.target.nodeName) || '';
                 if (['INPUT', 'TEXTAREA', 'SELECT'].includes(tag)) return;
                 // A button keeps Enter and Space (they press it); the arrows and letters are the
                 // cursor's even after a click left the focus on a group's arrow.
                 if (tag === 'BUTTON' && (e.key === 'Enter' || e.key === ' ')) return;
                 if (!(window.__camerataClaimed || []).includes(e.key)) return;
                 e.preventDefault();
                 e.stopPropagation();
                 const copy = new KeyboardEvent('keydown', {{ key: e.key, code: e.code, shiftKey: e.shiftKey, repeat: e.repeat, bubbles: true, cancelable: true }});
                 copy.__camerataCopy = true;
                 region.dispatchEvent(copy);
               }}, true);
             }}"
        );
        let _ = dioxus::document::eval(&script);
    }));
    let focused_node = match &in_hand {
        Some(TreeRef::Node(id)) => index.node(id).cloned(),
        _ => None,
    };
    let outliers = match &focused_node {
        Some(n) => camerata_ui_core::tree::table::group_outliers(&index, &state, &n.id),
        None => Vec::new(),
    };
    let focused_site = match &in_hand {
        Some(TreeRef::Site { node, key }) => {
            state.site(node, key).cloned().map(|r| (node.clone(), r))
        }
        _ => None,
    };
    // The form belongs in the pane of what is in hand, or stands apart from it.
    let here = side_pane.is_none();
    let place = focused_site.as_ref().map(|(_, r)| r.place_id.clone());
    let (prompt_here, prompt_apart) = match prompt.clone() {
        Some(p) if here && p.is_about(in_hand.as_ref(), place.as_deref()) => (Some(p), None),
        other => (None, other),
    };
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
            if let Some(line) = left_open {
                LeftOpenBar { line, on_open: on_open_left, on_dismiss: on_dismiss_left }
            }
        }
        // Keys and clicks in the lane are the reviewer's activity for the review timer.
        div { class: "{narrow_class}", "data-review-surface": "true",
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
                        TreeStatus::NoRows => rsx! {
                            p { class: "pane-empty", "{NO_ROWS}" }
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
                            let command = tree_command(focus, &key, mods, cursor_kind);
                            if command.is_some() {
                                e.prevent_default();
                                e.stop_propagation();
                            }
                            // A key held down decides one row, not every row that comes up.
                            if is_held_to_decide(&e, command.is_some_and(|c| c.decides())) {
                                return;
                            }
                            on_key.call((key, mods));
                        },
                        // One table per order: the grouped and the flat table are laid out once, when
                        // they mount, so a change of order mounts the other.
                        for order in std::iter::once(state.order) {
                        review_table::ReviewTable {
                            key: "{order.slug()}",
                            index: index.clone(),
                            state: state.clone(),
                            on_order,
                            on_export,
                            on_open,
                            on_focus_node,
                            on_focus_site,
                            on_tick,
                            on_goto,
                            on_more,
                            on_view,
                            on_retry: on_retry_node,
                            on_retry_feed,
                            on_read_rest,
                            engine_check: engine_check.clone(),
                            on_engine_check,
                            under_buttons: under_buttons.clone(),
                        }
                        }
                    }
                    super::keys_hint::KeysHint { armed, text: keys_hint(armed, prompt_open), texts: keys_hint_texts() }
                }
            }
            div { class: "tree-right",
                if let Some(label) = back_label {
                    button {
                        id: "tree-jump-back",
                        class: "btn-edit-sm tree-jump-back",
                        title: "Return to the row you came from",
                        onclick: move |_| on_back.call(()),
                        "{label}"
                    }
                }
                // A form is never open unseen. The cards have the pane while the table's keys stay
                // on, and a row can leave the table while a reason for it is typed: such a form is
                // above what the pane shows, and says what it is for.
                if let Some(p) = prompt_apart {
                    p { class: "site-detail-line", "data-control": PROMPT_ABOUT,
                        "For {prompt_label(&index, &state, &p)}:"
                    }
                    TreePromptView {
                        node_label: prompt_label(&index, &state, &p),
                        prompt: p,
                        on_reason: on_prompt_reason,
                        on_text: on_prompt_text,
                        on_commit: on_prompt_commit,
                        on_cancel: on_prompt_cancel,
                        on_scope: on_prompt_scope,
                        on_severity,
                        on_check: on_detail,
                    }
                }
                if let Some(pane) = side_pane {
                    {pane}
                } else if let Some(node) = focused_node {
                    NodeSide {
                        crumbs: index.breadcrumb(&node.id),
                        kept_major: unshown::kept_major(&index, &state, &node.id),
                        node,
                        prompt: prompt_here.clone(),
                        on_batch,
                        on_batch_now,
                        on_severity,
                        on_group_unresolved,
                        on_edit_summary,
                        on_edit_why,
                        on_prompt_reason,
                        on_prompt_text,
                        on_prompt_commit,
                        on_prompt_cancel,
                        on_apply_kept,
                        outliers,
                        on_goto,
                        on_check: on_detail,
                    }
                } else if let Some((node, row)) = focused_site {
                    {
                        let node_label = index.node(&node).map(|n| n.label.clone()).unwrap_or_default();
                        let ctx = context_for(&index, &state, &node, &row);
                        // A site's own reason prompt, or the place decision this row heads.
                        let site_prompt = prompt_here.clone();
                        let node_label = if row.place_id.is_empty() { node_label } else { "this place".to_string() };
                        let extras = rsx! {
                            table_extras::SiteExtras {
                                row: row.clone(),
                                sha: audited_shas.get(&row.repo).cloned(),
                            }
                        };
                        rsx! {
                            if let Some(top) = side_top {
                                {top}
                            }
                            if let Some(refused) = state.waiting.get(&row.site_key) {
                                p { class: "batch-error", role: "status", {review_table::not_stored_line(refused.as_deref(), row.decision.is_none())} }
                            }
                            SiteDetailView {
                                position: site_position(&state, &node, &row),
                                ticked: state.ticked.contains(&row.site_key),
                                unticked: state.place_unticked.clone(),
                                panel: detail.clone(),
                                ctx,
                                row,
                                under_snippet: extras,
                                can_reopen: true,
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
                } else {
                    super::site_detail::undo_slot::AfterTheRow { panel: detail.clone(), on_event: on_detail }
                    if !index.is_empty() {
                        p { class: "pane-empty", "Select a node or a site." }
                    }
                }
            }
        }
    }
}

/// What a prompt drawn away from its row or group calls it.
fn prompt_label(index: &TreeIndex, state: &TreeState, prompt: &TreePrompt) -> String {
    if let TreePrompt::Site { node, key, .. } = prompt {
        if let Some(row) = state.site(node, key) {
            return format!("{}:{}", row.path, row.line);
        }
    }
    index
        .node(prompt.node())
        .map_or_else(|| "this place".to_string(), |n| n.label.clone())
}

/// The `data-control` mark of the line that says which row or group a prompt over the cards is for.
pub(crate) const PROMPT_ABOUT: &str = "prompt-about";

/// What a key that opens a form says while the Engine Check cards have the pane the form is in.
const FORM_NEEDS_THE_PANE: &str = "This form opens in the pane that shows the Engine Check cards \
     now. Press Engine Check over the table to put the cards away, then press the key again.";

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

// ── The right pane: a node ────────────────────────────────────────────────────────────────

/// The focused node: breadcrumb, summary, the four batch decisions, the counts.
#[component]
fn NodeSide(
    node: TreeNodeView,
    crumbs: Vec<(String, String)>,
    prompt: Option<TreePrompt>,
    on_batch: Callback<TriageState>,
    #[props(default)] on_batch_now: Callback<()>,
    #[props(default)] on_group_unresolved: Callback<String>,
    on_edit_summary: Callback<()>,
    on_edit_why: Callback<camerata_api_types::edits::EditField>,
    on_prompt_reason: Callback<String>,
    on_prompt_text: Callback<String>,
    on_prompt_commit: Callback<()>,
    on_prompt_cancel: Callback<()>,
    on_apply_kept: Callback<String>,
    /// The outliers of this group that the table shows, each a jump to its row (#1137).
    #[props(default)]
    outliers: Vec<camerata_ui_core::tree::table::OutlierLink>,
    #[props(default)] on_goto: Callback<(String, String, String)>,
    #[props(default)] on_severity: Callback<SeverityAsk>,
    /// The button and the form "Depends on a check".
    #[props(default)]
    on_check: Callback<DetailEvent>,
    /// The critical, high and unsure rows "Apply to them too" would decide again.
    #[props(default)]
    kept_major: Vec<unshown::MajorRow>,
) -> Element {
    let shown_outliers = outliers.len().min(OUTLIERS_LISTED);
    let more_outliers = outliers.len() - shown_outliers;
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
    let decision_note = node.decision.as_ref();
    let decision_note = decision_note.map(camerata_ui_core::tree::batch::group_decision_note);
    let group_decision = node.decision.as_ref().map(|d| d.id.clone());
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
                        title: "Edit this summary. It needs a reason. Press E twice while the tree has focus.",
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
            if !outliers.is_empty() {
                div { class: "node-outliers",
                    span { class: "node-outliers-label", "Outliers" }
                    for link in outliers.iter().take(shown_outliers).cloned() {
                        button {
                            key: "{link.key}",
                            class: "btn-edit-sm node-outlier-link",
                            title: "Open this outlier: {link.rule_id} at {link.label}",
                            onclick: move |_| on_goto.call((link.key.clone(), link.rule_id.clone(), link.node_id.clone())),
                            "{link.label}"
                        }
                    }
                    if more_outliers > 0 {
                        span { class: "node-outliers-more", "and {more_outliers} more" }
                    }
                }
            }
            if !node.flags.is_empty() {
                div { class: "node-flags",
                    for (i, flag) in node.flags.iter().enumerate() {
                        span { key: "{i}", class: "review-flag-chip", title: "{camerata_api_types::triage_words::flag_hover(flag)}", "{flag}" }
                    }
                }
            }
            div { class: "node-actions",
                for (state, label) in BATCH_BUTTONS {
                    button {
                        key: "{label}",
                        class: "btn-edit-sm pane-dispose",
                        disabled: !allowed,
                        title: if !allowed { "{blocked}" } else if state.group_requires_reason() { "Decide every site here that the batch covers. It needs a reason." } else { "Confirm every site here that the batch covers. You see what it writes first. A note is optional." },
                        onclick: move |_| on_batch.call(state),
                        "{label}"
                    }
                }
                button {
                    class: "btn-edit-sm pane-dispose",
                    "data-control": BATCH_DEBT_NOW,
                    disabled: !allowed,
                    title: if allowed { "Tech debt to resolve now rather than later, on every site here that the batch covers. It needs a reason." } else { "{blocked}" },
                    onclick: move |_| on_batch_now.call(()),
                    "Tech debt now, all"
                }
                button {
                    class: "btn-edit-sm pane-dispose",
                    "data-control": GROUP_SEVERITY,
                    disabled: !allowed,
                    title: if allowed { "One severity for the rows of this group. You see each row first, and it needs a reason. Decisions stay. Press E, then S, while the tree has focus." } else { "{blocked}" },
                    onclick: move |_| on_severity.call(SeverityAsk::Open),
                    "Severity, all"
                }
                group_check::GroupCheckButton { node: node.id.clone(), allowed, blocked: blocked.to_string(), on_event: on_check }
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
                    on_severity,
                    on_check,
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
            }
            if let Some(note) = decision_note {
                p { class: "node-decision", "{note}" }
            }
            if let Some(id) = group_decision {
                p { class: "node-kept-own",
                    button {
                        class: "btn-edit-sm",
                        "data-control": GROUP_UNRESOLVED,
                        title: "Take this group decision back: every row it decided is Unresolved again, unless the row has an earlier decision of its own. The decision stays in the record.",
                        onclick: move |_| on_group_unresolved.call(id.clone()),
                        "Take the group decision back"
                    }
                }
            }
            SetTogether { set: node.severity_together.clone(), on_severity }
            if let Some((decision_id, sentence)) = kept_here {
                p { class: "node-kept-own",
                    span { "{sentence}" }
                    button {
                        class: "btn-edit-sm",
                        id: "{NODE_APPLY_KEPT_ID}",
                        "data-control": NODE_APPLY_KEPT_ID,
                        title: "Apply this group decision to those rows too. Each row's own earlier decision stays in the record.",
                        onclick: move |_| on_apply_kept.call(decision_id.clone()),
                        "Apply to them too"
                    }
                }
                if !kept_major.is_empty() {
                    MajorRows { rows: kept_major }
                }
            }
        }
    }
}

/// The `data-control` marks of a group's "Tech debt now, all" and "Take the group decision back".
pub(crate) const BATCH_DEBT_NOW: &str = "node-debt-now";
pub(crate) const GROUP_UNRESOLVED: &str = "node-unresolved";

/// The `data-control` marks of a group prompt's text, its reason and its Commit.
pub(crate) const PROMPT_TEXT: &str = "prompt-text";
pub(crate) const PROMPT_REASON: &str = "prompt-reason";
pub(crate) const PROMPT_COMMIT: &str = "prompt-commit";

/// The element ids of the apply buttons, so a test can press the real ones.
pub(crate) const NODE_APPLY_KEPT_ID: &str = "node-apply-kept";
pub(crate) const OFFER_APPLY_KEPT_ID: &str = "tree-apply-kept";
pub(crate) const OFFER_DISMISS_KEPT_ID: &str = "tree-dismiss-kept";
/// The second press of "Apply to them too", under the names of the rows that need one.
pub(crate) const OFFER_APPLY_NAMED_ID: &str = "tree-apply-kept-named";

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
    let named_id = offer.decision_id.clone();
    let named = !offer.major.is_empty();
    // Which decision's critical, high and unsure rows are listed under the bar.
    let mut listed = use_signal(|| Option::<String>::None);
    let open = named && listed.read().as_deref() == Some(offer.decision_id.as_str());
    rsx! {
        div { class: "pane-undo tree-kept-offer", role: "status",
            span { class: "pane-undo-msg", title: "{sentence} The group decision did not change them.", "{sentence} The group decision did not change them." }
            button {
                class: "btn-edit-sm",
                id: "{OFFER_APPLY_KEPT_ID}",
                "data-control": OFFER_APPLY_KEPT_ID,
                "aria-expanded": named.then(|| open.to_string()),
                onclick: move |_| {
                    // A critical, high or unsure row is named before its decision is replaced.
                    if named {
                        listed.set((!open).then(|| id.clone()));
                    } else {
                        on_apply.call(id.clone());
                    }
                },
                "Apply to them too"
            }
            button {
                class: "btn-edit-sm",
                id: "{OFFER_DISMISS_KEPT_ID}",
                onclick: move |_| on_dismiss.call(()),
                "Keep their own"
            }
            // Over the table, not above it: the bar stays one line high, so nothing moves.
            if open {
                div { class: "tree-kept-names",
                    MajorRows { rows: offer.major }
                    div { class: "tree-kept-names-buttons",
                        button {
                            class: "btn-edit-sm",
                            id: "{OFFER_APPLY_NAMED_ID}",
                            "data-control": OFFER_APPLY_NAMED_ID,
                            onclick: move |_| on_apply.call(named_id.clone()),
                            if offer.count == 1 { "Replace its decision" } else { "Replace all {thousands(offer.count)} decisions" }
                        }
                        button {
                            class: "btn-edit-sm",
                            onclick: move |_| listed.set(None),
                            "Cancel"
                        }
                    }
                }
            }
        }
    }
}

/// The bar that says a ruling gave a finding a row of its own, and leads there.
#[component]
fn LeftOpenBar(line: String, on_open: Callback<()>, on_dismiss: Callback<()>) -> Element {
    rsx! {
        div { class: "pane-undo tree-kept-offer", role: "status", "data-control": "left-open",
            span { class: "pane-undo-msg", title: "{line}", "{line}" }
            button {
                class: "btn-edit-sm",
                "data-control": LEFT_OPEN_GO,
                onclick: move |_| on_open.call(()),
                "Go to it"
            }
            button {
                class: "btn-edit-sm",
                "data-control": LEFT_OPEN_LATER,
                title: "The filter Held shows it",
                onclick: move |_| on_dismiss.call(()),
                "Later"
            }
        }
    }
}

/// The buttons of [`LeftOpenBar`].
const LEFT_OPEN_GO: &str = "left-open-go";
const LEFT_OPEN_LATER: &str = "left-open-later";

/// The four batch decisions on a node head, with the label each carries.
const BATCH_BUTTONS: [(TriageState, &str); 4] = [
    (TriageState::Confirmed, "Confirm all"),
    (TriageState::Ignored, "Ignore all"),
    (TriageState::FalsePositive, "False positive all"),
    (TriageState::TechDebt, "Tech debt all"),
];

/// What a batch leaves out, from the node's own counts (the prompt gives the exact plan).
///
/// A held row is left out unless it is critical, high or unsure and has no decision yet: those a
/// group decision covers (#611), and the prompt names each of them (found.md 47).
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
            "{} held {} listed in the prompt or left out",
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
    #[props(default)] on_severity: Callback<SeverityAsk>,
    /// An event of the form "Depends on a check".
    #[props(default)]
    on_check: Callback<DetailEvent>,
) -> Element {
    let on_commit = super::decide_guard::use_commit_once_seen(prompt.plan(), on_commit);
    match prompt {
        TreePrompt::PickEdit { .. } => rsx! {
            p { class: "site-detail-chord", role: "status", "{GROUP_EDIT_HINT}" }
        },
        TreePrompt::Severity { form, .. } => rsx! {
            GroupSeverityForm { node_label, form, on_severity, on_reason, on_commit, on_cancel }
        },
        TreePrompt::Check { plan, draft, .. } => rsx! {
            group_check::GroupCheckForm { draft: *draft, plan: *plan, on_event: on_check }
        },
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
                    if !plan.major.is_empty() {
                        MajorRows { rows: plan.major.clone() }
                    }
                    ReasonField { reason, placeholder: reason_placeholder(state), on_reason, on_commit, on_cancel }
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
                    "data-control": PROMPT_TEXT,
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
                ReasonField { reason, placeholder: reason_placeholder(state), on_reason, on_commit, on_cancel }
                if let Some(error) = error {
                    p { class: "batch-error", role: "alert", "{error}" }
                }
                PromptButtons { commit_disabled: false, on_commit, on_cancel }
            }
        },
    }
}

/// The critical, high and unsure rows a group decision writes, each by name (#1624).
#[component]
fn MajorRows(rows: Vec<camerata_ui_core::tree::unshown::MajorRow>) -> Element {
    let n = rows.len();
    rsx! {
        div { class: "batch-major", "data-control": "batch-major",
            p { class: "batch-major-count",
                if n == 1 { "1 of them is critical, high or unsure:" } else { "{thousands(n)} of them are critical, high or unsure:" }
            }
            ul {
                for row in rows {
                    li { key: "{row.site_key}", title: "{row.headline}",
                        span { class: "tree-badge tree-badge-{camerata_ui_core::tree::severity_badge(&row.severity)}",
                            "{camerata_ui_core::tree::severity_label(&row.severity)}"
                        }
                        " {row.rule_id} at {row.place}: {row.headline}"
                    }
                }
            }
        }
    }
}

/// The reason field: pre-focused, Enter commits, Esc cancels, and a letter typed here is never
/// read as a decision.
#[component]
fn ReasonField(
    reason: String,
    placeholder: String,
    /// Whether it takes the keyboard when it opens.
    #[props(default = true)]
    focus: bool,
    on_reason: Callback<String>,
    on_commit: Callback<()>,
    on_cancel: Callback<()>,
) -> Element {
    rsx! {
        textarea {
            class: "addressee-input queue-reason-input",
            "data-control": PROMPT_REASON,
            rows: "2",
            placeholder: "{placeholder}",
            value: "{reason}",
            onmounted: move |e| {
                if focus {
                    spawn(async move {
                        let _ = e.set_focus(true).await;
                    });
                }
            },
            oninput: move |e| on_reason.call(e.value()),
            onkeydown: move |e: KeyboardEvent| {
                e.stop_propagation();
                match e.key() {
                    Key::Escape => on_cancel.call(()),
                    Key::Enter if !e.modifiers().contains(Modifiers::SHIFT) => {
                        e.prevent_default();
                        // The Enter that opened the form, still held down, commits nothing.
                        if is_held_to_decide(&e, true) {
                            return;
                        }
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
                "data-control": PROMPT_COMMIT,
                "data-one-click": "true",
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
                "data-control": UNDO_CONTROL,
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

/// A counter raised after every write, and by an export that was refused: the shell re-reads its
/// counts and its gate, and the tree lane its rows.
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
    // The page's count of writes; a table mounted alone counts its own.
    let own_count = use_signal(|| 0u32);
    let refresh = try_use_context::<ShellRefresh>().unwrap_or(ShellRefresh(own_count));
    let door = try_use_context::<DoorRequest>();
    let lanes = try_use_context::<super::review_shell::LaneControl>();
    let toasts = try_use_context::<Signal<Vec<crate::toast::Toast>>>();
    // The Inspection page's: which button is on, what the shell shares, and the table's state,
    // which the page holds so a look at another button and back finds it as it was (#1624). A
    // table mounted alone has none of them and keeps its own state.
    let control = try_use_context::<super::one_table::ViewControl>();
    let page = try_use_context::<super::one_table::ReviewPage>();
    let of = try_use_context::<super::review_shell::ShownInspection>()
        .map(|o| o.0)
        .unwrap_or_default();
    let mut kept = use_hook(|| {
        let kept = try_consume_context::<super::one_table::KeptTable>()
            .unwrap_or_else(super::one_table::KeptTable::new);
        // Another inspection: what the page says of the last one's table ends with it.
        if let Some(mut c) = control.filter(|_| !kept.is_of(&of)) {
            c.queue_rows.set(None);
            c.tree_rows.set(None);
            c.totals.set(None);
        }
        // The page's buttons above it: the table is over the rows of the Queue.
        kept.take_up(
            &of,
            control.map(|_| camerata_ui_core::triage::KindSurface::Queue),
        );
        kept
    });
    use_hook(|| kept.mounted.set(true));
    use_drop(move || kept.mounted.set(false));
    let epoch = kept.epoch;
    // THE REVIEW TIMER (INTERNAL ONLY, #1544): the results view's one timer, the one the Flat view
    // feeds. `None` where the lane is mounted without it (the review lanes on their own).
    let review = try_use_context::<super::review::ReviewHandle>();
    let hub_door = try_use_context::<super::one_table::RuleHubDoor>();

    let mut loaded_tree = kept.tree;
    let mut reads_done = kept.reads;
    let mut tree_error = use_signal(|| Option::<String>::None);
    let mut tree_loading = use_signal(|| true);
    let mut state = kept.state;
    let narrowed = use_memo(move || !state.read().view.is_default());
    super::export_gate::use_narrowed_table("tree", narrowed);
    let mut focus = use_signal(|| PaneFocus::Elsewhere);
    let mut prompt = kept.prompt;
    let mut undo = kept.undo;
    let mut kept_offer = kept.kept_offer;
    let mut left_open = kept.left_open;
    // The row a reviewer left by a jump to another finding (#1137), for the "Back to" control.
    let mut jump_origin = kept.jump_origin;
    let mut now_ms = use_signal(|| crate::cockpit::undo_clock::now_ms(epoch));

    let index = use_memo(move || {
        Rc::new(
            loaded_tree
                .read()
                .as_ref()
                .map(TreeIndex::new)
                .unwrap_or_default(),
        )
    });

    // The same tree as the table draws it: without what belongs under another button of the page.
    // The reads go by `index`, which has every group; the cursor, the group rows and their
    // numbers go by this one.
    // Not the whole state: a move of the cursor changes neither the rows nor what they are counted
    // under, and the counts walk every row read.
    let rows_read = use_memo(move || {
        let st = state.read();
        (st.loaded.stamp(), st.view.surface, st.feed.pending())
    });
    let view = use_memo(move || state.read().view.clone());
    let drawn = use_memo(move || {
        let _ = rows_read.read();
        let st = state.peek();
        if st.view.surface.is_none() {
            return index.read().clone();
        }
        Rc::new(camerata_ui_core::tree::facets::index_over(
            &index.read(),
            &st,
        ))
    });
    use_effect(move || {
        let rows = camerata_ui_core::tree::facets::rows_in(&index.read());
        if let (Some(mut c), Some(rows)) = (control, rows) {
            if *c.tree_rows.peek() != Some(rows) {
                c.tree_rows.set(Some(rows));
            }
        }
    });
    // The Queue button's number is the rows the table is over, once they are all read.
    use_effect(move || {
        let _ = rows_read.read();
        let total = camerata_ui_core::tree::facets::total_over(&index.read(), &state.peek());
        if let (Some(mut c), Some(total)) = (control, total) {
            if *c.queue_rows.peek() != Some(total) {
                c.queue_rows.set(Some(total));
            }
        }
        let totals = camerata_ui_core::tree::facets::TableTotals::of(&state.peek());
        if let (Some(mut c), Some(totals)) = (control, totals) {
            if *c.totals.peek() != Some(totals) {
                c.totals.set(Some(totals));
            }
        }
    });
    let sample = page::use_sample(api.clone(), Some(refresh), page);
    let escalation = page::use_escalation(api.clone(), Some(refresh), page, state);
    let waiting = try_use_context::<super::one_table::Waiting>();
    let page_writes = writes::PageWrites {
        kept,
        of,
        refresh,
        toasts,
        review: review.clone(),
        waiting: waiting.clone(),
    };
    let group_severity = GroupSeverity {
        api: api.clone(),
        writes: page_writes.clone(),
        state,
        undo,
        epoch,
    };
    let has_rows = use_memo(move || !drawn.read().is_empty());
    page::use_kept_scroll(kept.scroll, has_rows);
    use_effect(move || {
        if has_rows() && *kept.wants_keyboard.read() {
            kept.wants_keyboard.set(false);
            super::viewer::focus_element_in_place(TREE_REGION_ID);
        }
    });
    // "Continue where you left off" (#1624): the page opens at the table, not at its top.
    use_effect(move || {
        if has_rows() && *OPEN_AT_TABLE.peek() {
            *OPEN_AT_TABLE.write() = false;
            super::viewer::focus_element_in_place(TREE_REGION_ID);
            table_scroll::open_at_table();
        }
    });
    use_effect(super::viewer::stop_second_clicks);

    // The order the draft saved (#1588), read when the lane mounts and again when the draft or
    // the Flat view lane changes it.
    let link = try_use_context::<table_extras::ReviewLink>();
    use_effect(move || {
        if let Some(order) = table_extras::saved_order(link) {
            if state.peek().order != order {
                let idx = drawn.peek().clone();
                state.write().set_order(&idx, order);
            }
        }
    });

    // The tree: load it, and load it again after every write. What loaded stays when a reload
    // fails.
    // Only the answer to the newest read of the tree is shown. The pages of sites have several
    // reads of one group out at once (the next page, a jump), all of them wanted, so they are told
    // apart by the write they were asked after (`SitesRequest::epoch`) and not by a ticket.
    let reads = use_hook(SharedReads::default);
    let reload_tree = use_callback({
        let api = api.clone();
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
                        // Closed sub-groups whose node changed are read again; the others are
                        // left alone (a decision must not cost a read of every group).
                        let before = index.peek().clone();
                        let another = loaded_tree
                            .peek()
                            .as_ref()
                            .is_some_and(|b| b.run_id != t.run_id);
                        if another && control.is_some() {
                            // A new inspection: its rows are other rows.
                            let fresh = state.peek().for_another_run();
                            state.set(fresh);
                            prompt.set(None);
                            undo.set(None);
                            kept_offer.set(None);
                            jump_origin.set(None);
                        } else {
                            state
                                .write()
                                .mark_changed_stale(&before, &TreeIndex::new(&t));
                        }
                        loaded_tree.set(Some(t));
                        reads_done += 1;
                        tree_error.set(None);
                    }
                    Err(e) => tree_error.set(Some(e.message)),
                }
                tree_loading.set(false);
            });
        }
    });
    // Back from another button the page is read again: another window may have decided meanwhile.
    let back = use_hook(|| kept.tree.peek().is_some());
    use_hook(|| {
        if !back {
            reload_tree.call(());
        }
    });

    // Read what the state asks for, one page per request. A read has a time limit, and a reader
    // that finishes frees its place in the feed and takes the next first-page read, so no more
    // than `FEED_WIDTH` first reads are ever out. Pages that arrive are held and written to the
    // state together (every write regroups the table), when twenty are in, or a third of a
    // second has passed, or nothing else is in line (#1137).
    let arrived = use_hook(reader::new_held);
    let fetch = use_callback({
        let api = api.clone();
        move |requests: Vec<SitesRequest>| {
            spawn_readers(
                ReaderCtx {
                    api: api.clone(),
                    held: arrived.clone(),
                    state,
                    index,
                },
                requests,
            );
        }
    });

    // The tree counts and the open sub-groups' sites, read again.
    let reread = use_callback(move |()| {
        reload_tree.call(());
        let idx = index.peek().clone();
        let roots: Vec<String> = idx.roots().map(|n| n.id.clone()).collect();
        let mut requests = Vec::new();
        for root in roots {
            requests.extend(state.write().reload_under(&idx, &root));
        }
        fetch.call(requests);
    });
    // The page's count of writes as this table last answered it. A write of the table goes up
    // there too, and so does a change made outside it (an export that was refused may have
    // recorded holds, #559): whatever went up while another button was on is read on the way back.
    let mut answered = kept.answered;
    use_hook(|| {
        if answered.peek().is_none() {
            answered.set(Some(*refresh.0.peek()));
        }
    });
    let after_write = use_callback({
        let writes = page_writes.clone();
        move |()| writes.changed()
    });
    use_effect(move || {
        let now = *refresh.0.read();
        if Some(now) != *answered.peek() {
            answered.set(Some(now));
            reread.call(());
        }
    });
    use_effect({
        let writes = page_writes.clone();
        move || {
            if back {
                writes.changed();
            }
        }
    });
    // The rows whose decision the server has not taken yet say so.
    use_effect(move || {
        let Some(waiting) = waiting.as_ref() else {
            return;
        };
        let _ = waiting.changed.read();
        let rows = waiting.store.rows();
        if state.peek().would_show_waiting(&rows) {
            let decided = |key: &str| waiting.store.decided(key);
            if state.write().show_waiting(&rows, decided) {
                let idx = index.peek().clone();
                let requests =
                    camerata_ui_core::tree::table::first_pages_to_read(&idx, &mut state.write());
                fetch.call(requests);
            }
        }
    });

    // The review table holds the sites of every sub-group (a group with no rows has no header),
    // so the first page of each is read as soon as the tree is, open or not (#1137). A write
    // marks the closed ones stale instead (`TreeState::reload_under`), so this asks only for
    // what has never been read or failed.
    use_effect(move || {
        let idx = index.read().clone();
        if idx.is_empty() {
            return;
        }
        let requests = camerata_ui_core::tree::table::first_pages_to_read(&idx, &mut state.write());
        fetch.call(requests);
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

    // The prompt held the keyboard. However it closes (cancelled, written or refused), the tree
    // gets it back: the next key is the next row's decision, with no click in between.
    let prompt_open = use_memo(move || prompt.read().as_ref().is_some_and(TreePrompt::takes_keys));
    let mut prompt_was_open = use_signal(|| false);
    use_effect(move || {
        let open = prompt_open();
        if *prompt_was_open.peek() && !open {
            super::viewer::focus_unless_typing(TREE_REGION_ID);
        }
        prompt_was_open.set(open);
    });

    // The site detail: the open form, its undo bar and its writes. A write reloads the tree and
    // the shell like any other; a closed form gives the keyboard back to the tree.
    let detail_timed = use_callback({
        let review = review.clone();
        move |event: super::site_detail::DetailTimed| {
            let Some(review) = review.as_ref() else {
                return;
            };
            match event {
                super::site_detail::DetailTimed::Decided(row) => {
                    review.decided_rows(&[timing::site_row_ref(&row)]);
                }
                super::site_detail::DetailTimed::Undone(key) => review.undone(&[key]),
            }
        }
    });
    let detail = use_detail(
        after_write,
        Callback::new(move |()| super::viewer::focus_unless_typing(TREE_REGION_ID)),
    )
    .timed(detail_timed);
    // THE ROW OR THE GROUP IN HAND is the one the table marks (`TreeState::in_hand`). Every key,
    // button and form below asks these, never the cursor: a filter, another order or a page read
    // again can take what the cursor names off the table.
    let row_in_hand = use_callback(move |()| state.peek().row_in_hand(&drawn.peek()));
    let group_in_hand = use_callback(move |()| state.peek().group_in_hand(&drawn.peek()));
    // Another site (or a node) under the cursor: the form that was open was for the one before.
    let cursor_now = use_memo(move || state.read().in_hand(&drawn.read()).cloned());
    use_effect(move || {
        let in_hand = cursor_now();
        detail.reset();
        // The same for a decision's form, unless something is typed in it: that one stays, and says
        // what it is for.
        let left = prompt.peek().as_ref().is_some_and(|p| {
            let st = state.peek();
            let row = st.row_in_hand(&drawn.peek());
            let row = row.and_then(|(node, key)| st.site(&node, &key).cloned());
            let place = row.as_ref().map(|r| r.place_id.as_str());
            // Beside the cards a form says its row, and stays while the cards go on.
            st.view.engine_check.is_none()
                && !p.is_about(in_hand.as_ref(), place)
                && p.is_untouched(&index.peek())
        });
        if left {
            prompt.set(None);
        }
    });
    // Another view is on. What the cursor names and the table does not draw is not in hand.
    use_effect(move || {
        let _ = view.read();
        let idx = drawn.peek().clone();
        if state.peek().cursor.is_some() && state.peek().in_hand(&idx).is_none() {
            state.write().drop_undrawn(&idx);
        }
    });
    // A ruling can leave a finding open that had no row until now: said as soon as it is read.
    use_effect(move || {
        let _ = rows_read.read();
        let mut last = kept.last_look;
        let now = {
            let was = left_open.peek().clone();
            camerata_ui_core::tree::left_open::look(&state.peek(), &mut last.write(), was.as_ref())
        };
        if let Some(now) = now {
            if *left_open.peek() != now {
                left_open.set(now);
            }
        }
    });
    // A jump asks the server for its row first, so it can land late. A reviewer who has done
    // something else by then (a step, a click, an arrow of a group, a filter, a decision) stays
    // where they are: pulled back to the row, the next key would decide it.
    let mut jumping = use_signal(|| None::<dioxus::core::Task>);
    let drop_the_jump = use_callback(move |()| {
        let late = jumping.write().take();
        if let Some(late) = late {
            late.cancel();
            jump_origin.set(None);
            if let Some(mut door) = door {
                door.0.set(None);
            }
        }
    });
    // The row that came into hand by itself: a press at once was meant for the one before. Every
    // key and button of the table and its pane that decides asks here, and gets the `MayDecide`
    // that the writes below want.
    let guard = use_decide_guard::<TreeRef>(NEXT_ROW_JUST_CAME);
    let may_decide = use_callback(move |()| -> Option<MayDecide> {
        let in_hand = state.peek().in_hand(&drawn.peek()).cloned();
        // Whether the row's own last decision is still out is asked where it is written
        // (`Saving`), which can say what is being saved.
        let yes = guard.may_decide(in_hand.as_ref(), false);
        if yes.is_some() {
            drop_the_jump.call(());
        }
        yes
    });
    // The rows changed: a decision, a page read again. The mark goes along with its row, and on to
    // the next one when its row has left the view.
    use_effect(move || {
        let _ = rows_read.read();
        let idx = drawn.peek().clone();
        let lost = {
            let st = state.peek();
            // Under the Engine Check filter the cards say which row is next.
            let led = st.view.engine_check.is_some();
            !led && matches!(st.cursor, Some(TreeRef::Site { .. })) && st.in_hand(&idx).is_none()
        };
        if lost {
            let requests = state.write().follow_the_rows(&idx);
            guard.came_up(state.peek().in_hand(&idx).cloned());
            fetch.call(requests);
        }
    });
    // The cursor on a group or a site row opens that group for the review timer: it starts the
    // timer, and the time from here on is that group's. A memo, so the effect runs when the GROUP
    // changes and not on every move within it (each opening saves the draft), as in the Flat view.
    let cursor_group = use_memo(move || {
        let at = cursor_now()?;
        timing::group_of_cursor(&at, &state.read(), &index.read())
    });
    {
        let review = review.clone();
        use_effect(move || {
            if let (Some(review), Some(group)) = (review.as_ref(), cursor_group()) {
                review.open_group(&group);
            }
        });
    }
    // The site under the cursor and what the detail needs to know about its surroundings.
    let cursor_site = move || -> Option<(SiteRow, camerata_ui_core::edits::DetailContext)> {
        let (node, key) = row_in_hand.call(())?;
        let st = state.peek();
        let row = st.site(&node, &key)?.clone();
        let idx = index.peek().clone();
        let ctx = context_for(&idx, &st, &node, &row);
        Some((row, ctx))
    };

    // `O` and `B`: the code viewer and the stacked view, reused from the flat Queue.
    let loaded_sites = use_memo(move || {
        let _ = rows_read.read();
        state
            .peek()
            .loaded
            .iter()
            .flat_map(|(node, l)| l.rows.iter().map(move |r| (node.clone(), r.clone())))
            .collect::<Vec<(String, std::sync::Arc<SiteRow>)>>()
    });

    let run_id = move || {
        loaded_tree
            .peek()
            .as_ref()
            .map(|t| t.run_id.clone())
            .unwrap_or_default()
    };

    // Whoever goes through a door is taken to the row: the page may be far below the table, and
    // the row may have been marked already.
    let show_mark = use_callback(move |()| {
        state.write().looks += 1;
        // It can land late: a field that the reviewer types in by then keeps the keyboard.
        super::viewer::focus_unless_typing(TREE_REGION_ID);
    });
    // The next door is a link of the table's own pane.
    let from_pane = use_hook(|| Rc::new(std::cell::Cell::new(false)));
    // A door from the export panel: open the site's place in the tree and focus it.
    use_effect({
        let api = api.clone();
        let from_pane = from_pane.clone();
        move || {
            let Some(door) = door else {
                return;
            };
            let Some(wanted) = door.0.read().clone() else {
                return;
            };
            // A door to an Engine Check card: on the page the filter goes on, and the cards beside
            // the table take the door. (On the old screens it is that lane's to take.)
            if wanted.lane() != camerata_ui_core::tree::shell::Lane::Tree {
                let on = state.peek().view.engine_check.is_some();
                if let (Some(keys), false, true) = (sample.read().clone(), on, page.is_some()) {
                    let view = camerata_ui_core::tree::views::ViewState {
                        engine_check: Some(keys),
                        ..state.peek().view.cleared()
                    };
                    state.write().set_view(view);
                }
                return;
            }
            if loaded_tree.read().is_none() {
                return;
            }
            let api = api.clone();
            let mut door_slot = door.0;
            if let Some(older) = jumping.write().take() {
                older.cancel();
            }
            table_scroll::come_to_table(from_pane.take());
            let left = state.peek().in_hand(&drawn.peek()).cloned();
            let jump = spawn(async move {
                let idx = index.peek().clone();
                match wanted {
                    Door::Node { id } => {
                        let idx = drawn.peek().clone();
                        let before = state.peek().order;
                        let requests = state.write().go_to_group(&idx, &id);
                        let order = state.peek().order;
                        if order != before {
                            table_extras::save_order(link, order);
                        }
                        fetch.call(requests);
                        show_mark.call(());
                    }
                    Door::EngineCard { .. } => {}
                    Door::OpenChecks => {
                        let view = state.peek().view.open_checks();
                        state.write().set_view(view);
                        show_mark.call(());
                    }
                    Door::Site {
                        key,
                        rule_id,
                        node_id,
                    } => {
                        let source = api.reads.clone();
                        let limit = std::time::Duration::from_secs(
                            camerata_ui_core::tree::feed::READ_TIMEOUT_SECONDS,
                        );
                        let host = door::JumpHost {
                            source: &*source,
                            index: &idx,
                            snapshot: &|| state.peek().clone(),
                            edit: &|f| {
                                let mut state = state;
                                f(&mut state.write());
                            },
                            fetch: &|requests| fetch.call(requests),
                            limit,
                        };
                        if let Err(fail) = door::jump_to_site(&host, &key, &rule_id, &node_id).await
                        {
                            // No row to go back from: the control must not stay.
                            jump_origin.set(None);
                            toast.call((fail.kind, fail.message));
                            // The row is on another button's list: go there.
                            if let (Some(mut c), Some(surface)) = (control, fail.elsewhere) {
                                c.view.set(
                                    camerata_ui_core::inspection_views::InspectionView::of_surface(
                                        surface,
                                    ),
                                );
                            }
                        } else {
                            // It can land just as a key goes down that was meant for the row
                            // before it.
                            let now = state.peek().in_hand(&drawn.peek()).cloned();
                            if now != left {
                                guard.came_up(now);
                            }
                            show_mark.call(());
                        }
                    }
                }
                door_slot.set(None);
                jumping.set(None);
            });
            jumping.set(Some(jump));
        }
    });

    let open_run = loaded_tree
        .read()
        .as_ref()
        .is_some_and(|t| !t.run_id.is_empty());
    let status = if loaded_tree.read().is_some() {
        if drawn.read().is_empty() {
            if open_run {
                TreeStatus::NoRows
            } else {
                TreeStatus::Empty
            }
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
    let mut saving = kept.saving;
    let decide_site = use_callback({
        let api = api.clone();
        let page_writes = page_writes.clone();
        move |(_, node, key, st, reason): (MayDecide, String, String, TriageState, String)| {
            drop_the_jump.call(());
            if refuses.call((node.clone(), key.clone(), st)) {
                return;
            }
            // One decision of a row at a time: a second key pressed before the first is saved is
            // for the next row, and would replace this one's record.
            let started = saving.write().begin(&key, st);
            if let Err(why) = started {
                if let Some(why) = why {
                    toast.call((crate::toast::ToastKind::Info, why));
                }
                return;
            }
            let row = state.peek().site(&node, &key).cloned();
            let run = run_id();
            let api = api.clone();
            let writes = page_writes.clone();
            page_writes.run(async move {
                let answer = super::site_detail::post_ruling(
                    &*api.writes,
                    row.as_ref(),
                    &key,
                    st,
                    &reason,
                    &run,
                )
                .await;
                if writes.here() {
                    saving.write().done(&key);
                }
                match answer {
                    Ok((decision, note)) if writes.here() => {
                        // The row says so now, and leaves a tab it is not under any more, so the
                        // next key cannot find it while the pages are read again.
                        state.write().row_decided(&key, &decision);
                        if let Some(row) = row.as_ref() {
                            writes.timed(&[timing::site_row_ref(row)]);
                        }
                        undo.set(Some(
                            TreeUndo::for_site(
                                &decision.id,
                                st,
                                crate::cockpit::undo_clock::now_ms(epoch),
                            )
                            .with_note(note)
                            .with_timed_rows(vec![key.clone()], Vec::new()),
                        ));
                        writes.close_prompt(&key);
                        writes.changed();
                    }
                    Ok(_) => writes.changed(),
                    Err(message) => {
                        // The row's decision changed since it was read: read the lane again, or
                        // every press sends the same out-of-date `replaces` (#798).
                        if camerata_ui_core::edits::replaces::read_again_after(&message) {
                            writes.changed();
                        }
                        writes.prompt_failed(&key, &row_place(row.as_ref()), &message);
                    }
                }
            });
        }
    });

    // The stacked view's checked cards: one site decision each, in order, and one toast at the
    // end when any of them replaced an earlier decision (#798). The undo bar is the last row's.
    let decide_rows = use_callback({
        let api = api.clone();
        let page_writes = page_writes.clone();
        move |(rows, st, reason): (Vec<(String, String)>, TriageState, String)| {
            drop_the_jump.call(());
            // A row whose last decision is still being saved is not sent again.
            let mut why_not = None;
            let with_rows: Vec<(Option<SiteRow>, String)> = rows
                .iter()
                .filter(|(_, key)| match saving.write().begin(key, st) {
                    Ok(()) => true,
                    Err(why) => {
                        why_not = why.or(why_not.take());
                        false
                    }
                })
                .map(|(node, key)| (state.peek().site(node, key).cloned(), key.clone()))
                .collect();
            if let Some(why) = why_not {
                toast.call((crate::toast::ToastKind::Info, why));
            }
            if with_rows.is_empty() {
                return;
            }
            let run = run_id();
            let api = api.clone();
            let writes = page_writes.clone();
            page_writes.run(async move {
                let done =
                    super::site_detail::post_rulings(&*api.writes, &with_rows, st, &reason, &run)
                        .await;
                if writes.here() {
                    for (_, key) in &with_rows {
                        saving.write().done(key);
                    }
                }
                // The checked cards are one decision event: its time is split across them.
                let timed: Vec<_> = with_rows
                    .iter()
                    .filter(|(_, key)| done.decided_keys.contains(key))
                    .filter_map(|(row, _)| row.as_ref().map(timing::site_row_ref))
                    .collect();
                writes.timed(&timed);
                if let Some((decision, note)) = done.last.clone().filter(|_| writes.here()) {
                    let last_key = done.decided_keys.last().cloned().into_iter().collect();
                    undo.set(Some(
                        TreeUndo::for_site(
                            &decision.id,
                            st,
                            crate::cockpit::undo_clock::now_ms(epoch),
                        )
                        .with_note(note)
                        .with_timed_rows(last_key, Vec::new()),
                    ));
                }
                if done.last.is_some() || done.reads_again() {
                    writes.changed();
                }
                if let Some(text) = done.replaced_toast(st) {
                    writes.toast(crate::toast::ToastKind::Info, text);
                }
                for message in done.refused {
                    writes.failed("The checked rows", &message);
                }
            });
        }
    });

    // Take a row in hand from outside the table: its groups open, or no mark would show it. One
    // the filters hide hands over to the next row, as after a decision.
    let focus_row = use_callback(move |(node, key): (String, String)| {
        drop_the_jump.call(());
        let idx = drawn.peek().clone();
        let requests = {
            let mut st = state.write();
            st.focus_site(&node, &key);
            st.follow_the_rows(&idx)
        };
        fetch.call(requests);
    });
    // The viewer's and the stack's doors. Their decisions are this lane's site decisions.
    let project = try_use_context::<camerata_ui::review_io::ReviewProject>()
        .map(|p| p.0)
        .unwrap_or_default();
    let decide_there = use_callback(
        move |(node, key, st, reason): (String, String, TriageState, String)| {
            decide_site.call((MayDecide::by_its_form(), node, key, st, reason));
        },
    );
    let bridge = use_code_bridge(
        loaded_sites,
        audited_shas,
        project,
        decide_there,
        decide_rows,
        focus_row,
        TREE_REGION_ID,
    );
    // `O` on the site under the cursor; `B` on its sub-group, or on the sub-group the cursor is on.
    // Either one is for the row in hand, and a jump that lands under it would change that row.
    let open_code = use_callback(move |()| {
        drop_the_jump.call(());
        if let Some(row) = row_in_hand.call(()) {
            bridge.open_code.call(row);
        }
    });
    let open_stack = use_callback(move |()| {
        drop_the_jump.call(());
        match cursor_now.peek().clone() {
            Some(TreeRef::Site { node, key }) => bridge.open_stack.call((node, Some(key))),
            Some(TreeRef::Node(id)) => bridge.open_stack.call((id, None)),
            None => {}
        }
    });

    // `C`, `I`, `F` or `T` on a node: read every page of the node, work out the plan, and raise
    // the prompt with its sentence.
    let open_batch = use_callback({
        let api = api.clone();
        move |(_, node, press): (MayDecide, String, GroupPress)| {
            let st = press.state();
            let Some(decision) = decision_state_for(st) else {
                return;
            };
            let decision = if press == GroupPress::DebtNow {
                camerata_api_types::decisions::DecisionState::TechDebtNow
            } else {
                decision
            };
            let idx = drawn.peek().clone();
            let Some(view) = idx.node(&node).cloned() else {
                return;
            };
            let why_not = press.refused_on(&node);
            if why_not.is_some() || !batch_allowed(&view) {
                if let Some(why) = why_not.or_else(|| batch_blocked_reason(&view)) {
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
            spawn(async move {
                let progress_node = node.clone();
                let ticked = state.peek().ticked.clone();
                let view = state.peek().view.clone();
                let planned = plan_batch_with_rows(
                    &*api.reads,
                    &node,
                    &decision,
                    &ticked,
                    &view,
                    |read, total| {
                        let still_planning = matches!(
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
                    },
                )
                .await;
                // The reviewer may have closed the prompt while the sites were coming.
                if !matches!(prompt.peek().as_ref(), Some(TreePrompt::Planning { node: n, .. }) if *n == node)
                {
                    return;
                }
                // A critical, high or unsure row is never decided unseen: the first press on a
                // group with one that is not on the table shows it and decides nothing.
                let planned = match planned {
                    Ok((plan, rows)) => {
                        let idx = drawn.peek().clone();
                        let hidden: Vec<SiteRow> =
                            unshown::unshown(&idx, &state.peek(), &rows, &plan)
                                .into_iter()
                                .cloned()
                                .collect();
                        // A list without groups shows no group: the press shows it first (#1624).
                        let in_groups = state.peek().order.grouped();
                        if !hidden.is_empty() || !in_groups {
                            let refs: Vec<&SiteRow> = hidden.iter().collect();
                            let requests = unshown::show(&mut state.write(), &idx, &node, &refs);
                            if !in_groups {
                                table_extras::save_order(link, state.peek().order);
                            }
                            fetch.call(requests);
                            prompt.set(None);
                            let line = if in_groups {
                                unshown::unshown_line(hidden.len())
                            } else {
                                unshown::GROUP_SHOWN_FIRST.to_string()
                            };
                            toast.call((crate::toast::ToastKind::Info, line));
                            return;
                        }
                        Ok((plan, rows))
                    }
                    Err(message) => Err(message),
                };
                match planned {
                    Ok((plan, rows)) => prompt.set(Some(press.prompt(node, plan, &rows))),
                    Err(message) => prompt.set(Some(TreePrompt::PlanFailed { node, message })),
                }
            });
        }
    });

    // A decision on a row that carries other rules at its place is a decision on the place
    // (D2): the plan names every rule it writes and every rule it leaves out, and the reason is
    // required. Returns false for a row that carries nothing, which decides as before.
    let place_api = api.clone();
    let open_place = use_callback(move |(_, st): (MayDecide, TriageState)| -> bool {
        let Some((node, key)) = row_in_hand.call(()) else {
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
        let view = state.peek().view.clone();
        let mut open_prompt = move |mut plan: BatchPlan, mut ruling, place: &[SiteRow]| {
            camerata_ui_core::tree::place::note_place_hidden_by_view(
                &mut plan,
                Option::as_mut(&mut ruling),
                place,
                &view,
            );
            prompt.set(Some(TreePrompt::Batch {
                node: plan.node.clone(),
                state: st,
                plan,
                reason: String::new(),
                error: None,
                ruling,
            }));
        };
        // The rows of the place, to say how many of them the view hides. With every row shown
        // nothing is hidden, and nothing has to be read.
        if state.peek().view.is_default() {
            open_prompt(plan, ruling, &[]);
            return true;
        }
        let place = plan.node.clone();
        prompt.set(Some(TreePrompt::Planning {
            node: place.clone(),
            state: st,
            read: 0,
            total: row.carries.len() + 1,
        }));
        let api = place_api.clone();
        let loaded = row.carries.iter();
        let loaded = loaded.filter_map(|c| state.peek().site(&c.node_id, &c.site_key).cloned());
        let loaded: Vec<SiteRow> = loaded.collect();
        spawn(async move {
            let rows = place_rows(&*api.reads, loaded, &row).await;
            // The reviewer may have closed the prompt while the rows were coming.
            if !matches!(prompt.peek().as_ref(), Some(TreePrompt::Planning { node, .. }) if *node == place)
            {
                return;
            }
            match rows {
                Ok(rows) => open_prompt(plan, ruling, &rows),
                Err(message) => prompt.set(Some(TreePrompt::PlanFailed {
                    node: place,
                    message,
                })),
            }
        });
        true
    });
    // A jump to another finding (#1137): remember the row the reviewer is on, so "Back to" can
    // return to it, then open the named row through the same door the export panel uses.
    let pane = from_pane.clone();
    let goto = use_callback(move |(key, rule_id, node_id): (String, String, String)| {
        let leaving = row_in_hand.call(()).and_then(|(node, here)| {
            let st = state.peek();
            let row = st.site(&node, &here)?;
            Some(camerata_ui_core::tree::jump::JumpOrigin::of_row(&node, row))
        });
        let next = camerata_ui_core::tree::jump::origin_after_jump(
            jump_origin.peek().clone(),
            leaving,
            &key,
        );
        jump_origin.set(next);
        if let Some(mut d) = door {
            pane.set(true);
            d.0.set(Some(Door::Site {
                key,
                rule_id,
                node_id,
            }));
        }
    });
    // "Back to": open the row the jump left, and drop the control (it is one step, not a trail).
    let go_back = use_callback(move |()| {
        let Some(origin) = jump_origin.peek().clone() else {
            return;
        };
        jump_origin.set(None);
        if let Some(mut d) = door {
            from_pane.set(true);
            d.0.set(Some(Door::Site {
                key: origin.site_key,
                rule_id: origin.rule_id,
                node_id: origin.node_id,
            }));
        }
    });

    let commit = use_callback({
        let api = api.clone();
        let page_writes = page_writes.clone();
        let group_severity = group_severity.clone();
        move |()| {
            drop_the_jump.call(());
            let current = prompt.peek().clone();
            match current {
                Some(TreePrompt::Severity {
                    node,
                    form: Some(form),
                }) => {
                    let place = place_label(&drawn.peek(), &node);
                    group_severity.save(node, &form, place, &run_id());
                }
                Some(TreePrompt::Batch {
                    node,
                    state: st,
                    plan,
                    reason,
                    ..
                }) => {
                    let sent = GroupSent::Decision(st, reason.clone());
                    if !page_writes.begins(&node, sent) {
                        return;
                    }
                    let api = api.clone();
                    let run = run_id();
                    let place = place_label(&drawn.peek(), &node);
                    let writes = page_writes.clone();
                    page_writes.run(async move {
                        let done = commit_batch_partial(&*api.writes, &plan, &reason, &run).await;
                        if !writes.here() {
                            writes.changed();
                            if let Err(failure) = done {
                                writes.failed(&place, &failure.message);
                            }
                            return;
                        }
                        saving.write().done(&node);
                        let unanswered = done.as_ref().is_err_and(|f| f.unanswered);
                        match done {
                            Ok((recorded, also)) => {
                                let decision_id = recorded.decision.id.clone();
                                // The rows the record and the head's own record decided: one
                                // decision event for the timer, its time split across them.
                                let kept_own = &recorded.decision.kept_own;
                                let record_rows = timing::record_keys(&plan, kept_own);
                                let head_rows = if also.is_empty() {
                                    Vec::new()
                                } else {
                                    timing::head_keys(&plan)
                                };
                                let mut keys = record_rows.clone();
                                keys.extend(head_rows.iter().cloned());
                                writes.timed(&timing::rows_of_keys(&plan, &keys));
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
                                    seen: camerata_ui_core::tree::batch::kept_as_seen(&plan, &kept),
                                    major: camerata_ui_core::tree::batch::major_among(&plan, &kept),
                                    rows: timing::rows_of_keys(&plan, &kept),
                                }));
                                undo.set(Some(
                                    TreeUndo::for_batch(
                                        &decision_id,
                                        camerata_ui_core::tree::batch::committed_row_count(
                                            &plan, &also,
                                        ),
                                        st,
                                        crate::cockpit::undo_clock::now_ms(epoch),
                                    )
                                    .with_note(replaced_count_sentence(recorded.replaced))
                                    .with_also_revoke(
                                        also,
                                        &camerata_ui_core::tree::batch::head_rule_name(&plan),
                                    )
                                    .with_timed_rows(record_rows, head_rows),
                                ));
                                state.write().ticked.retain(|k| !plan.keys.contains(k));
                                writes.close_prompt(&node);
                                writes.changed();
                            }
                            // The head's own record stands: close the prompt (a second press
                            // would write it again), arm Undo for it and refresh the screen.
                            Err(failure) if failure.head_written.is_some() => {
                                let head_id = failure.head_written.unwrap_or_default();
                                let head_rows = timing::head_keys(&plan);
                                writes.timed(&timing::rows_of_keys(&plan, &head_rows));
                                undo.set(Some(
                                    TreeUndo::for_site(
                                        &head_id,
                                        st,
                                        crate::cockpit::undo_clock::now_ms(epoch),
                                    )
                                    .with_timed_rows(head_rows, Vec::new()),
                                ));
                                writes.close_prompt(&node);
                                writes.failed(&place, &failure.message);
                                if unanswered {
                                    writes.read_when_answered(&*api.reads).await;
                                } else {
                                    writes.changed();
                                }
                            }
                            // The place changed under the screen (#1215): say so, close the
                            // prompt (its plan is out of date) and read the tree again.
                            Err(failure)
                                if camerata_api_types::decisions::is_members_changed(
                                    &failure.message,
                                ) =>
                            {
                                writes.close_prompt(&node);
                                writes.failed(&place, &failure.message);
                                writes.changed();
                            }
                            // Nobody knows whether it was stored. The table is read again as soon
                            // as the server answers, and shows it if it was.
                            Err(failure) if unanswered => {
                                let message = format!("{} {GROUP_NOT_ANSWERED}", failure.message);
                                writes.prompt_failed(&node, &place, &message);
                                writes.read_when_answered(&*api.reads).await;
                            }
                            Err(failure) => {
                                writes.prompt_failed(&node, &place, &failure.message);
                            }
                        }
                    });
                }
                Some(TreePrompt::Check { node, .. }) => group_check::save(
                    &api,
                    &page_writes,
                    place_label(&drawn.peek(), &node),
                    &run_id(),
                    epoch,
                ),
                Some(TreePrompt::Summary {
                    node, text, reason, ..
                }) => {
                    let idx = index.peek().clone();
                    let Some(view) = idx.node(&node).cloned() else {
                        return;
                    };
                    if !page_writes.begins(&node, GroupSent::Text(text.clone())) {
                        return;
                    }
                    let api = api.clone();
                    let run = run_id();
                    let writes = page_writes.clone();
                    page_writes.run(async move {
                        let saved = commit_summary(&*api.writes, &view, &text, &reason, &run).await;
                        writes.text_saved(
                            &node,
                            &view.label,
                            saved,
                            "Summary saved. It replaces the model's summary in the review and the exports.",
                            &*api.reads,
                        )
                        .await;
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
                    if !page_writes.begins(&node, GroupSent::Text(text.clone())) {
                        return;
                    }
                    let api = api.clone();
                    let run = run_id();
                    let writes = page_writes.clone();
                    page_writes.run(async move {
                        let sent = match camerata_ui_core::tree::batch::why_edit_request(
                            &view, field, &text, &reason, &run,
                        ) {
                            Ok(req) => api.writes.post_edit(req).await.map(|_| ()),
                            Err(e) => Err(ReviewSourceError::refused(e.message())),
                        };
                        writes
                            .text_saved(
                                &node,
                                &view.label,
                                sent,
                                "Saved. The client workbook reads your text.",
                                &*api.reads,
                            )
                            .await;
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
                        decide_site.call((MayDecide::by_its_form(), node, key, st, reason));
                    }
                }
                _ => {}
            }
        }
    });

    // A decision on the row in hand, by a key, a line of the palette or a button of the pane:
    // written now, or the form that asks for its reason.
    let decide_in_hand = use_callback(move |st: TriageState| {
        let Some(yes) = may_decide.call(()) else {
            return;
        };
        if open_place.call((yes, st)) {
            return;
        }
        let Some((node, key)) = row_in_hand.call(()) else {
            return;
        };
        if refuses.call((node.clone(), key.clone(), st)) {
            return;
        }
        if st.requires_reason() {
            prompt.set(Some(TreePrompt::Site {
                node,
                key,
                state: st,
                reason: String::new(),
                error: None,
            }));
        } else {
            decide_site.call((yes, node, key, st, String::new()));
        }
    });
    // The same for the group in hand.
    let batch_in_hand = use_callback(move |press: GroupPress| {
        if let (Some(yes), Some(id)) = (may_decide.call(()), group_in_hand.call(())) {
            open_batch.call((yes, id, press));
        }
    });

    let on_severity = use_callback(move |ask: SeverityAsk| {
        if let SeverityAsk::TakeBack(group) = ask {
            super::viewer::focus_element_in_place(TREE_REGION_ID);
            return group_severity.take_back(group);
        }
        if ask != SeverityAsk::Open {
            group_severity.change(ask);
            return;
        }
        drop_the_jump.call(());
        if let Some(id) = group_in_hand.call(()) {
            if let Some(view) = drawn.peek().node(&id) {
                group_severity.open(view);
            }
        }
    });

    // The Engine Check cards have the side pane.
    let checking = use_memo(move || state.read().view.engine_check.is_some());
    // THE COMMANDS of the table, one function for a key and for the palette's line of it.
    let run_command = use_callback(move |cmd: TreeCommand| {
        let idx = drawn.peek().clone();
        if matches!(
            cmd,
            TreeCommand::Move(_)
                | TreeCommand::Open
                | TreeCommand::Close
                | TreeCommand::Enter
                | TreeCommand::CollapseAll
                | TreeCommand::EditGroup
                | TreeCommand::EditSummary
                | TreeCommand::Detail(_)
        ) {
            drop_the_jump.call(());
        }
        // Any other step is the reviewer's own, and a Down to the row that has just come up by
        // itself is made already.
        if !cmd.decides() {
            let in_hand = state.peek().in_hand(&idx).cloned();
            let made = guard.stepped(in_hand.as_ref());
            if made && cmd == TreeCommand::Move(FocusMove::Down) {
                return;
            }
        }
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
                if let (Some(_), Some((node, key))) = (may_decide.call(()), row_in_hand.call(())) {
                    let row = state.peek().site(&node, &key).cloned();
                    if let Some(row) = row {
                        state.write().toggle_tick(&key, &row);
                    }
                }
            }
            TreeCommand::BatchPrompt(st) => batch_in_hand.call(GroupPress::Decide(st)),
            TreeCommand::GroupCheck => batch_in_hand.call(GroupPress::Check),
            TreeCommand::Site(PaneCommand::Dispose(st) | PaneCommand::PromptFor(st)) => {
                decide_in_hand.call(st);
            }
            TreeCommand::EditGroup => {
                if let Some(node) = group_in_hand.call(()) {
                    prompt.set(Some(TreePrompt::PickEdit { node }));
                }
            }
            TreeCommand::GroupSeverity => on_severity.call(SeverityAsk::Open),
            TreeCommand::EditSummary => {
                if let Some(id) = group_in_hand.call(()) {
                    open_summary(&idx, &id, prompt);
                }
            }
            TreeCommand::Detail(_) if *checking.peek() => {
                toast.call((
                    crate::toast::ToastKind::Info,
                    FORM_NEEDS_THE_PANE.to_string(),
                ));
            }
            TreeCommand::Detail(key) => {
                if let Some((row, ctx)) = cursor_site() {
                    detail.open(key, &row, &ctx);
                }
            }
            TreeCommand::RowLeft => toast.call((
                crate::toast::ToastKind::Info,
                state.peek().why_no_key().to_string(),
            )),
            TreeCommand::OpenCode => open_code.call(()),
            TreeCommand::OpenStack => open_stack.call(()),
            TreeCommand::Site(_) => {}
        }
    });
    let on_key = use_callback(move |(key, mods): (String, KeyMods)| {
        let kind = state.peek().cursor_kind(&drawn.peek());
        // `1` to `5` switch lanes while the tree's own region has focus (no text field does).
        if *focus.peek() == PaneFocus::Cursor {
            let claimed = mods.ctrl || mods.alt || mods.meta;
            // `1` to `6` press the page's buttons; on the old screens they switch lanes.
            if let Some(c) = control {
                let counts = *c.counts.peek();
                if let Some(next) =
                    camerata_ui_core::inspection_views::view_for_key(&key, claimed, false, &counts)
                {
                    super::one_table::press_view_button(c, next);
                    return;
                }
            }
            if let Some(mut lanes) = lanes {
                if let Some(next) = lane_for_key(&key, claimed, false) {
                    lanes.0.set(next);
                    return;
                }
            }
        }
        // The same for a group after `E`. A letter that names nothing ends the wait and does
        // nothing else.
        let waits = matches!(prompt.peek().as_ref(), Some(TreePrompt::PickEdit { .. }));
        if waits && *focus.peek() == PaneFocus::Cursor {
            prompt.set(None);
            if let Some(cmd) = group_edit_command(&key, mods) {
                run_command.call(cmd);
            }
            if key.chars().count() == 1 || key == "Escape" {
                return;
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
        // `S` opens the settings above the table.
        let plain = !(mods.ctrl || mods.alt || mods.meta);
        if let (Some(mut page), true) = (page, *focus.peek() == PaneFocus::Cursor && plain) {
            if key.eq_ignore_ascii_case("s") {
                page.settings_open.set(true);
                return;
            }
        }
        if let Some(cmd) = tree_command(*focus.peek(), &key, mods, kind) {
            run_command.call(cmd);
        }
    });

    let on_open = use_callback({
        let review = review.clone();
        move |(id, open): (String, bool)| {
            let idx = drawn.peek().clone();
            if state.peek().is_open(&id) == open {
                return;
            }
            drop_the_jump.call(());
            if !open {
                state.write().close_node(&idx, &id);
            } else {
                let requests = state.write().open_node(&idx, &id);
                fetch.call(requests);
                // Opening a group starts the review timer on it, as the cursor does.
                open_timer_group(review.as_ref(), &TreeRef::Node(id), &state.peek(), &idx);
            }
        }
    });

    let on_undo = use_callback({
        let api = api.clone();
        let page_writes = page_writes.clone();
        move |()| {
            drop_the_jump.call(());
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
            // The pressed button is off now and would hold the keyboard.
            super::viewer::focus_element_in_place(TREE_REGION_ID);
            let armed = entry.armed_at_ms;
            let api = api.clone();
            let writes = page_writes.clone();
            page_writes.run(async move {
                let done = group_severity::take_back(&*api.writes, &entry).await;
                if !writes.here() {
                    writes.changed();
                    if let Err(failure) = done {
                        writes.failed("Undo", &failure.message);
                    }
                    return;
                }
                let unanswered = done.as_ref().is_err_and(|f| f.unanswered);
                match done {
                    Ok(since) => {
                        // Rows decided again since are not undone: that is said, or the reviewer
                        // takes them for Unresolved.
                        if let Some(words) = since {
                            writes.toast(crate::toast::ToastKind::Warning, words);
                        }
                        // Undone rows are no longer reviewed, as in the Flat view.
                        writes.untimed(&entry.all_timed_rows());
                        // Only if the dock is still this one (another decision may have replaced it).
                        let current = undo.peek().clone();
                        if let Some(mut cur) = current.filter(|u| u.used && u.armed_at_ms == armed)
                        {
                            cur.mark_undone();
                            undo.set(Some(cur));
                        }
                        writes.changed();
                    }
                    Err(failure) => {
                        // Half done: say which record was undone, arm Undo again for what is
                        // left, and refresh the screen (the place record is gone).
                        let left_dock = entry.left_after_partial_undo(
                            &failure.left,
                            crate::cockpit::undo_clock::now_ms(epoch),
                        );
                        if let Some(dock) = left_dock {
                            // The first record is revoked: its rows are no longer reviewed.
                            writes.untimed(&entry.timed_rows);
                            undo.set(Some(dock));
                            writes.changed();
                        }
                        // The record on the row is not the one this bar stands for any more.
                        if camerata_ui_core::edits::replaces::read_again_after(&failure.message) {
                            writes.changed();
                        }
                        if unanswered {
                            let message =
                                format!("{} {}", failure.message, writes::OUTCOME_UNKNOWN);
                            writes.failed("Undo", &message);
                            writes.read_when_answered(&*api.reads).await;
                        } else {
                            writes.failed("Undo", &failure.message);
                        }
                    }
                }
            });
        }
    });

    // The explicit action: apply a group decision to the rows that kept their own decision.
    let on_apply_kept = use_callback({
        let api = api.clone();
        let page_writes = page_writes.clone();
        move |decision_id: String| {
            let Some(offer) = kept_offer
                .peek()
                .clone()
                .filter(|o| o.decision_id == decision_id)
            else {
                return;
            };
            kept_offer.set(None);
            let api = api.clone();
            let writes = page_writes.clone();
            page_writes.run(async move {
                match api.writes.apply_to_kept(&decision_id, offer.seen).await {
                    Ok(applied) => {
                        writes.timed(&offer.rows);
                        writes.toast(crate::toast::ToastKind::Info, applied_message(applied));
                        writes.changed();
                    }
                    Err(e) => {
                        let place = "The rows that kept their own decision";
                        let read_again =
                            camerata_ui_core::edits::replaces::read_again_after(&e.message)
                                || camerata_api_types::decisions::is_members_changed(&e.message);
                        writes.failed_or_unknown(place, &e, &*api.reads).await;
                        if read_again {
                            writes.changed();
                        }
                    }
                }
            });
        }
    });

    // The order and Export CSV (#1588): the toolbar's select and button, and the palette's lines.
    let set_order = use_callback(move |order: camerata_ui_core::tree::order::ReviewOrder| {
        let idx = drawn.peek().clone();
        state.write().set_order(&idx, order);
        table_extras::save_order(link, order);
        // The select would take the next key for the first letter of one of its options.
        super::viewer::focus_element_in_place(TREE_REGION_ID);
    });
    let export_csv = use_callback(move |()| {
        let csv = {
            let idx = index.peek().clone();
            camerata_ui_core::tree::csv::review_csv(&idx, &state.peek())
        };
        spawn(async move {
            let _ = super::scan::save_csv("camerata-review.csv", csv).await;
        });
    });
    // The shell's palette lists the table's lines while it is on the page, and hands back the line
    // the reviewer ran.
    let table_link = table_extras::TableLink {
        context: use_callback(move |()| {
            let st = state.peek();
            let idx = drawn.peek().clone();
            let (group_allowed, stackable) = match st.in_hand(&idx) {
                Some(TreeRef::Node(id)) => (
                    idx.node(id).is_some_and(batch_allowed),
                    loaded_sites.peek().iter().any(|(node, _)| node == id),
                ),
                Some(TreeRef::Site { .. }) => (false, true),
                None => (false, false),
            };
            camerata_ui_core::palette::TableContext {
                order: st.order,
                at: st.cursor_kind(&idx),
                group_allowed,
                forms: !*checking.peek(),
                stackable,
                has_hub: hub_door.is_some() && st.row_in_hand(&idx).is_some(),
                can_undo: undo.peek().as_ref().is_some_and(|u| {
                    u.seconds_left(crate::cockpit::undo_clock::now_ms(epoch))
                        .is_some()
                }),
            }
        }),
        cursor: use_callback(move |()| cursor_now.peek().clone()),
        asking: use_callback(move |()| prompt.peek().is_some() || detail.is_writing()),
        covered: bridge.showing,
        run: use_callback(move |action: PaletteAction| {
            match action {
                PaletteAction::Table(cmd) => {
                    run_command.call(cmd);
                    // What opened nothing leaves the keyboard at the table: the palette's field,
                    // which had it, is going.
                    let opened =
                        prompt.peek().is_some() || detail.is_writing() || bridge.showing.call(());
                    if !matches!(cmd, TreeCommand::Move(_)) && !opened {
                        super::viewer::focus_element_in_place(TREE_REGION_ID);
                    }
                }
                PaletteAction::Undo => on_undo.call(()),
                PaletteAction::OpenHub => {
                    let rule = cursor_site().map(|(r, _)| (r.repo, r.rule_id));
                    let (Some(door), Some((repo, rule_id))) = (hub_door, rule) else {
                        return false;
                    };
                    door.0.call(super::scan::RuleHubRequest { repo, rule_id });
                }
                PaletteAction::SetTableOrder(order) => set_order.call(order),
                PaletteAction::ExportTableCsv => export_csv.call(()),
                _ => return false,
            }
            true
        }),
    };
    let table_bridge = try_use_context::<table_extras::TableBridge>();
    use_effect(move || {
        if let Some(mut b) = table_bridge {
            b.0.set(Some(table_link));
        }
    });
    use_drop(move || {
        if let Some(mut b) = table_bridge {
            b.0.set(None);
        }
    });

    // ── What the page's filters add (#1592) ──
    let toggle_engine = use_callback(move |()| {
        drop_the_jump.call(());
        let view = state.peek().view.clone();
        let engine_check = if view.engine_check.is_some() {
            None
        } else {
            match sample.peek().clone() {
                Some(keys) => Some(keys),
                None => {
                    toast.call((
                        crate::toast::ToastKind::Info,
                        "The Engine Check sample is still being read. Press again in a moment."
                            .to_string(),
                    ));
                    return;
                }
            }
        };
        state
            .write()
            .set_view(camerata_ui_core::tree::views::ViewState {
                engine_check,
                ..view
            });
    });
    // The sample changed under the filter (a second look was drawn): the filter follows.
    use_effect(move || {
        let Some(keys) = sample.read().clone() else {
            return;
        };
        let view = state.peek().view.clone();
        if view.engine_check.as_ref().is_some_and(|on| *on != keys) {
            state
                .write()
                .set_view(camerata_ui_core::tree::views::ViewState {
                    engine_check: Some(keys),
                    ..view
                });
        }
    });
    // The cards beside the table and its cursor are on one row: the cursor asks for its card, and
    // the card on screen takes the cursor along. What the cursor asks for stays asked until that card
    // is on screen, and while it is, no other card takes the cursor. A cursor on a group asks for none.
    use_effect(move || {
        let Some(mut page) = page else { return };
        if !checking() {
            page.card.set(None);
            page.wanted_card.set(None);
            return;
        }
        let row = match cursor_now() {
            Some(TreeRef::Site { key, .. }) => Some(key),
            _ => None,
        };
        let asked = page.wanted_card.peek().is_some();
        if asked || (row.is_some() && *page.card.peek() != row) {
            page.wanted_card.set(row);
        }
    });
    let mut led_by = use_signal(|| Option::<String>::None);
    use_effect(move || {
        let Some(page) = page else { return };
        let Some(key) = page.card.read().clone() else {
            led_by.set(None);
            return;
        };
        let _ = loaded_sites.read().len();
        let on_it = row_in_hand.call(()).is_some_and(|(_, here)| here == key);
        if on_it {
            led_by.set(Some(key));
            return;
        }
        // A card takes the cursor once. The rows are read again after every write, and a cursor that
        // went elsewhere meanwhile stays there.
        if page.wanted_card.peek().is_some() || led_by.peek().as_ref() == Some(&key) {
            return;
        }
        let place = loaded_sites
            .peek()
            .iter()
            .find(|(_, r)| r.site_key == key)
            .map(|(node, _)| node.clone());
        if let Some(node) = place {
            drop_the_jump.call(());
            let idx = drawn.peek().clone();
            let requests = state.write().open_path(&idx, &node);
            led_by.set(Some(key.clone()));
            state.write().focus_site(&node, &key);
            fetch.call(requests);
        }
    });
    let engine_chip = use_memo(move || {
        let _ = (rows_read.read(), view.read());
        page::engine_chip(page, &sample.read(), &state.peek())
    });
    let side_pane = checking().then(|| {
        rsx! {
            super::engine_check::EngineHost {}
        }
    });
    let under_buttons = escalation.read().clone().map(|view| {
        rsx! {
            super::one_table::EscalationBar {
                view,
                on_settings: move |()| {
                    if let Some(mut page) = page {
                        page.settings_open.set(true);
                    }
                },
            }
        }
    });
    let needed_me = use_callback({
        let api = api.clone();
        let page_writes = page_writes.clone();
        move |key: String| {
            if may_decide.call(()).is_none() {
                return;
            }
            let row = escalation.peek().as_ref().and_then(|v| {
                v.escalated
                    .iter()
                    .chain(&v.below)
                    .find(|r| r.candidate.key == key)
                    .cloned()
            });
            let Some((id, value)) = row.and_then(|r| camerata_ui_core::queue::needed_me_write(&r))
            else {
                return;
            };
            let api = api.clone();
            let writes = page_writes.clone();
            page_writes.run(async move {
                match api.writes.set_needed_me(&id, value).await {
                    Ok(_) => writes.changed(),
                    Err(e) => writes.failed("Needed me", &e.message),
                }
            });
        }
    });
    let side_top = match (escalation.read().as_ref(), cursor_now()) {
        (Some(v), Some(TreeRef::Site { key, .. })) => v
            .escalated
            .iter()
            .chain(&v.below)
            .find(|r| r.candidate.key == key)
            .cloned()
            .map(|row| {
                rsx! {
                    super::one_table::EscalationWhy { row, on_needed_me: needed_me }
                }
            }),
        _ => None,
    };
    // The palette's "first escalated row that needs a decision".
    let needs_decision = try_use_context::<super::review_shell::NeedsDecisionRequest>();
    use_effect({
        let api = api.clone();
        move || {
            let (Some(mut request), Some(_)) = (needs_decision, page) else {
                return;
            };
            if !*request.0.read() {
                return;
            }
            request.0.set(false);
            let api = api.clone();
            spawn(async move {
                match super::queue::read_queue(&*api.reads).await {
                    Ok(view) => {
                        let first = camerata_ui_core::queue::first_needing_decision(&view)
                            .and_then(|key| {
                                view.escalated.into_iter().find(|r| r.site.site_key == key)
                            });
                        match first {
                            Some(row) => {
                                let mut next = state.peek().view.cleared();
                                next.chips
                                    .insert(camerata_ui_core::tree::views::Chip::Escalated);
                                state.write().set_view(next);
                                if let Some(mut d) = door {
                                    d.0.set(Some(camerata_ui_core::queue::site_door(&row)));
                                }
                                super::viewer::focus_element_in_place(TREE_REGION_ID);
                            }
                            None => toast.call((
                                crate::toast::ToastKind::Info,
                                "Every escalated row is decided.".to_string(),
                            )),
                        }
                    }
                    Err(message) => toast.call((crate::toast::ToastKind::Error, message)),
                }
            });
        }
    });

    // ── Back to Unresolved, and the other bucket of tech debt (#1624) ──
    let group_unresolved = use_callback({
        let api = api.clone();
        let page_writes = page_writes.clone();
        move |(_, id): (MayDecide, String)| {
            let node = index.peek().decided_by(&id).map(|n| n.id.clone());
            let node = node.unwrap_or_else(|| id.clone());
            if !page_writes.begins(&node, GroupSent::TakenBack) {
                return;
            }
            let api = api.clone();
            let writes = page_writes.clone();
            page_writes.run(async move {
                let done = api.writes.revoke_decision(&id).await;
                if writes.here() {
                    saving.write().done(&node);
                }
                match done {
                    Ok(done) => {
                        if writes.here() {
                            kept_offer.set(None);
                        }
                        writes.toast(
                            crate::toast::ToastKind::Info,
                            "The group decision is taken back. It stays in the record.",
                        );
                        if let Some(words) =
                            camerata_api_types::decisions::decided_since_words(&done.decided_since)
                        {
                            writes.toast(crate::toast::ToastKind::Warning, words);
                        }
                        writes.changed();
                    }
                    Err(e) => {
                        let e = match e.unanswered {
                            true => e,
                            false => ReviewSourceError::refused(
                                camerata_ui_core::decisions::undo_refused(&e.message),
                            ),
                        };
                        writes
                            .failed_or_unknown("The group decision", &e, &*api.reads)
                            .await
                    }
                }
            });
        }
    });
    let row_unresolved = use_callback({
        let api = api.clone();
        let page_writes = page_writes.clone();
        move |(_, row): (MayDecide, SiteRow)| {
            if saving
                .write()
                .begin(&row.site_key, TriageState::Unresolved)
                .is_err()
            {
                return;
            }
            let api = api.clone();
            let writes = page_writes.clone();
            page_writes.run(async move {
                let done = page::back_to_unresolved(&*api.writes, &row).await;
                if writes.here() {
                    saving.write().done(&row.site_key);
                }
                match done {
                    Ok(_) => {
                        // The bar of the decision that was just taken back has nothing to undo.
                        if writes.here() {
                            undo.set(None);
                        }
                        writes.untimed(std::slice::from_ref(&row.site_key));
                        writes.toast(
                            crate::toast::ToastKind::Info,
                            "1 row moved to Unresolved. Its earlier decision stays in the record.",
                        );
                    }
                    Err(e) => {
                        let place = row_place(Some(&row));
                        writes.failed_or_unknown(&place, &e, &*api.reads).await;
                    }
                }
                writes.changed();
            });
        }
    });
    let debt_when = use_callback({
        let api = api.clone();
        let page_writes = page_writes.clone();
        move |(_, row, now): (MayDecide, SiteRow, bool)| {
            let Some(decision) = row.decision.clone() else {
                return;
            };
            if saving
                .write()
                .begin(&row.site_key, TriageState::TechDebt)
                .is_err()
            {
                return;
            }
            let state_now = if now {
                camerata_api_types::decisions::DecisionState::TechDebtNow
            } else {
                camerata_api_types::decisions::DecisionState::TechDebtLater
            };
            let run = run_id();
            let api = api.clone();
            let writes = page_writes.clone();
            page_writes.run(async move {
                let req = camerata_ui_core::tree::batch::site_decision_request(
                    &camerata_ui_core::tree::batch::seen_member(&row),
                    state_now,
                    &decision.reason,
                    &run,
                );
                let answer = api.writes.post_decision(req).await;
                if writes.here() {
                    saving.write().done(&row.site_key);
                }
                match answer {
                    Ok(done) => {
                        if writes.here() {
                            state.write().row_decided(&row.site_key, &done.decision);
                            undo.set(Some(TreeUndo::for_site(
                                &done.decision.id,
                                TriageState::TechDebt,
                                crate::cockpit::undo_clock::now_ms(epoch),
                            )));
                        }
                        writes.changed();
                    }
                    Err(e) => {
                        if camerata_ui_core::edits::replaces::read_again_after(&e.message) {
                            writes.changed();
                        }
                        writes.failed(&row_place(Some(&row)), &e.message);
                    }
                }
            });
        }
    });

    rsx! {
        TreeScreen {
            index: drawn.read().clone(),
            state: state.read().clone(),
            status,
            group_reviewed,
            focus: focus(),
            prompt: prompt.read().clone(),
            undo: banner,
            kept_offer: kept_offer.read().clone(),
            on_apply_kept,
            on_dismiss_kept: move |()| kept_offer.set(None),
            left_open: left_open.read().as_ref().map(|l| l.line()),
            on_open_left: move |()| {
                let there = left_open.peek().clone();
                if let Some(l) = there {
                    left_open.set(None);
                    goto.call((l.key, l.rule_id, l.node));
                }
            },
            on_dismiss_left: move |()| left_open.set(None),
            on_key,
            on_focus: move |f: PaneFocus| {
                if let Some(next) = camerata_ui_core::triage::next_pane_focus(f, prompt.peek().as_ref().is_some_and(TreePrompt::takes_keys)) {
                    focus.set(next);
                }
            },
            on_open,
            // A press on a line is the reviewer's own choice of it: the next key is for that one.
            on_focus_node: move |id: String| {
                drop_the_jump.call(());
                guard.chosen();
                state.write().focus_node(&id);
            },
            on_focus_site: move |(node, key): (String, String)| {
                drop_the_jump.call(());
                guard.chosen();
                state.write().focus_site(&node, &key);
            },
            on_goto: goto,
            back_label: jump_origin.read().as_ref().map(|o| o.label()),
            on_back: go_back,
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
            on_view: move |view: camerata_ui_core::tree::views::ViewState| {
                drop_the_jump.call(());
                state.write().set_view(view);
            },
            on_more: move |node: String| {
                let request = state.write().request_more(&node);
                fetch.call(request.into_iter().collect());
            },
            on_read_rest: move |()| {
                let idx = index.peek().clone();
                state.write().read_rest = true;
                let requests =
                    camerata_ui_core::tree::table::first_pages_to_read(&idx, &mut state.write());
                fetch.call(requests);
            },
            on_order: set_order,
            on_export: export_csv,
            audited_shas: audited_shas.read().clone(),
            on_retry_feed: move |()| {
                let idx = index.peek().clone();
                let requests =
                    camerata_ui_core::tree::table::retry_failed(&idx, &mut state.write());
                fetch.call(requests);
            },
            on_retry_node: move |node: String| {
                let idx = index.peek().clone();
                let requests = state.write().open_node(&idx, &node);
                fetch.call(requests);
            },
            on_retry: move |()| reload_tree.call(()),
            on_batch: move |st: TriageState| batch_in_hand.call(GroupPress::Decide(st)),
            on_batch_now: move |()| batch_in_hand.call(GroupPress::DebtNow),
            on_severity,
            on_group_unresolved: move |id: String| {
                super::viewer::focus_element_in_place(TREE_REGION_ID);
                if let Some(yes) = may_decide.call(()) {
                    group_unresolved.call((yes, id));
                }
            },
            engine_check: engine_chip(),
            on_engine_check: toggle_engine,
            under_buttons,
            side_top,
            side_pane,
            detail: detail.panel(),
            on_detail: move |event: DetailEvent| match event {
                // The lane's own: a decision, the outlier tick, the viewer and the stack.
                DetailEvent::Decide(st) => {
                    // The pressed button is another row's in a moment: the keys are the table's
                    // again. A form that opens for a reason takes them for itself.
                    super::viewer::focus_element_in_place(TREE_REGION_ID);
                    decide_in_hand.call(st);
                }
                DetailEvent::Tick => {
                    if let (Some(_), Some((row, _))) = (may_decide.call(()), cursor_site()) {
                        state.write().toggle_tick(&row.site_key.clone(), &row);
                    }
                }
                DetailEvent::TickCarried(carried_key) => {
                    if let (Some(_), Some((row, _))) = (may_decide.call(()), cursor_site()) {
                        if let Some(rule) = row.carries.iter().find(|c| c.site_key == carried_key) {
                            state.write().toggle_carried(rule);
                        }
                    }
                }
                DetailEvent::GoTo(key, rule_id, node_id) => goto.call((key, rule_id, node_id)),
                DetailEvent::OpenCode => open_code.call(()),
                DetailEvent::OpenStack => open_stack.call(()),
                DetailEvent::BackToUnresolved => {
                    super::viewer::focus_element_in_place(TREE_REGION_ID);
                    if let (Some(yes), Some((row, _))) = (may_decide.call(()), cursor_site()) {
                        row_unresolved.call((yes, row));
                    }
                }
                DetailEvent::DebtNow(now) => {
                    super::viewer::focus_element_in_place(TREE_REGION_ID);
                    if let (Some(yes), Some((row, _))) = (may_decide.call(()), cursor_site()) {
                        debt_when.call((yes, row, now));
                    }
                }
                DetailEvent::OfGroup(event) => {
                    drop_the_jump.call(());
                    if *event == DetailEvent::Form(DetailAction::BeginCheck) {
                        batch_in_hand.call(GroupPress::Check);
                    } else if group_check::handle(&event, prompt) {
                        commit.call(());
                    }
                }
                // It needs no row in hand: the write may have taken the row out of the table.
                DetailEvent::Undo => {
                    drop_the_jump.call(());
                    detail.undo_now();
                }
                other => {
                    // A form of the pane: the jump would close it with what is typed in it.
                    drop_the_jump.call(());
                    // Reapply and Discard beside a stale line write at once.
                    if other.writes_at_once() && may_decide.call(()).is_none() {
                        return;
                    }
                    if let Some((row, ctx)) = cursor_site() {
                        detail.handle(other, &row, &ctx, &run_id());
                    }
                }
            },
            on_edit_summary: move |()| {
                drop_the_jump.call(());
                if let Some(id) = group_in_hand.call(()) {
                    let idx = index.peek().clone();
                    open_summary(&idx, &id, prompt);
                }
            },
            on_edit_why: move |field: camerata_api_types::edits::EditField| {
                drop_the_jump.call(());
                if let Some(id) = group_in_hand.call(()) {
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
                    | TreePrompt::Severity {
                        form: Some(SeverityForm { reason, .. }),
                        ..
                    }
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
            on_prompt_cancel: move |()| prompt.set(None),
            on_undo,
        }
    }
}

/// What the group prompt adds when the server gave no answer to its decision.
const GROUP_NOT_ANSWERED: &str = "It is not known whether the decision was stored. The table is \
    read again as soon as the server answers: press again only if the group is still undecided.";

/// A row as a message names it.
fn row_place(row: Option<&SiteRow>) -> String {
    row.map_or_else(|| "A row".to_string(), |r| format!("{}:{}", r.path, r.line))
}

/// A group, or a place, as a message names it.
fn place_label(index: &TreeIndex, node: &str) -> String {
    index
        .node(node)
        .map_or_else(|| "This place".to_string(), |n| n.label.clone())
}

/// Open, for the review timer, the group `cursor` is in (`timing::group_of_cursor`). Nothing
/// without a timer, or while nothing under a node is loaded.
fn open_timer_group(
    review: Option<&super::review::ReviewHandle>,
    cursor: &TreeRef,
    state: &TreeState,
    index: &TreeIndex,
) {
    if let Some(review) = review {
        if let Some(group) = timing::group_of_cursor(cursor, state, index) {
            review.open_group(&group);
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
#[cfg(test)]
pub(crate) async fn plan_batch(
    reads: &dyn camerata_ui::review_source::ReviewSource,
    node: &str,
    decision: &camerata_api_types::decisions::DecisionState,
    ticked: &BTreeSet<String>,
    on_page: impl FnMut(usize, usize),
) -> Result<BatchPlan, String> {
    plan_batch_in_view(
        reads,
        node,
        decision,
        ticked,
        &camerata_ui_core::tree::views::ViewState::default(),
        on_page,
    )
    .await
}

/// The rows of the place `carrier` heads: itself and every row it carries. Those not in `loaded`,
/// which the tree has read, are read now. A row that is not found is left out here and counts as
/// hidden (`note_place_hidden_by_view`).
async fn place_rows(
    reads: &dyn camerata_ui::review_source::ReviewSource,
    loaded: Vec<SiteRow>,
    carrier: &SiteRow,
) -> Result<Vec<SiteRow>, String> {
    let mut rows = vec![carrier.clone()];
    rows.extend(loaded);
    for carried in &carrier.carries {
        if rows.iter().any(|r| r.site_key == carried.site_key) {
            continue;
        }
        let read = read_all_sites(reads, &carried.node_id, |_, _| {})
            .await
            .map_err(|e| e.message)?;
        rows.extend(read.into_iter().find(|r| r.site_key == carried.site_key));
    }
    Ok(rows)
}

/// The same plan, with a count of the rows `view` hides that the decision still covers: the
/// prompt says "including N the view hides" (#1137).
#[cfg(test)]
pub(crate) async fn plan_batch_in_view(
    reads: &dyn camerata_ui::review_source::ReviewSource,
    node: &str,
    decision: &camerata_api_types::decisions::DecisionState,
    ticked: &BTreeSet<String>,
    view: &camerata_ui_core::tree::views::ViewState,
    on_page: impl FnMut(usize, usize),
) -> Result<BatchPlan, String> {
    plan_batch_with_rows(reads, node, decision, ticked, view, on_page)
        .await
        .map(|(plan, _)| plan)
}

/// The plan and every row of the node it was made from, so the lane can ask which of them the
/// reviewer has not been shown ([`unshown`]). A row under another button of the page is never
/// written (#1624).
pub(crate) async fn plan_batch_with_rows(
    reads: &dyn camerata_ui::review_source::ReviewSource,
    node: &str,
    decision: &camerata_api_types::decisions::DecisionState,
    ticked: &BTreeSet<String>,
    view: &camerata_ui_core::tree::views::ViewState,
    on_page: impl FnMut(usize, usize),
) -> Result<(BatchPlan, Vec<SiteRow>), String> {
    let rows = read_all_sites(reads, node, on_page)
        .await
        .map_err(|e| e.message)?;
    let mut plan = batch_plan(node, decision, &rows, ticked);
    camerata_ui_core::tree::batch::leave_out_other_lists(&mut plan, &rows, view);
    camerata_ui_core::tree::batch::note_hidden_by_view(&mut plan, &rows, view);
    Ok((plan, rows))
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

/// A commit that did not finish. `head_written` is the id of the held head's own record when it
/// was written before the place record was refused: that record stands and the screen must read
/// it (#1200).
#[derive(Debug)]
pub(crate) struct CommitFailure {
    pub message: String,
    pub head_written: Option<String>,
    /// The server gave no answer, so the decision may be stored all the same.
    pub unanswered: bool,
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
        unanswered: false,
    };
    let refused = |e: ReviewSourceError| CommitFailure {
        unanswered: e.outcome_unknown(),
        message: e.message,
        head_written: None,
    };
    let req = decision_request(plan, reason, run_id).map_err(|e| plain(e.message().to_string()))?;
    // #1200: a held head the place decision also rules on by name is written first, so a refusal
    // of it leaves the place record unwritten. The record answered (and undone) is the place's.
    let mut also = Vec::new();
    if let Some(head) = camerata_ui_core::tree::batch::head_by_name_request(plan, reason, run_id)
        .map_err(|e| plain(e.message().to_string()))?
    {
        let done = writes.post_decision(head).await.map_err(refused)?;
        also.push(done.decision.id);
    }
    match writes.post_decision(req).await {
        Ok(recorded) => Ok((recorded, also)),
        Err(e) if !also.is_empty() => {
            let rule = camerata_ui_core::tree::batch::head_rule_name(plan);
            Err(CommitFailure {
                message: if e.outcome_unknown() {
                    format!(
                        "The ruling on {rule} was written. {} {}",
                        e.message,
                        writes::OUTCOME_UNKNOWN
                    )
                } else {
                    format!(
                        "The ruling on {rule} was written, but the place record was not: {}. Undo takes back the ruling on {rule}. Press {} again to write the place record.",
                        e.message.trim_end_matches('.'),
                        camerata_ui_core::tree::batch::decision_button_label(&plan.state)
                    )
                },
                head_written: also.pop(),
                unanswered: e.outcome_unknown(),
            })
        }
        Err(e) => Err(refused(e)),
    }
}

/// An undo that did not finish. `left` holds the ids of the records still in place (the first is
/// revoked next) when the first revoke went through and a later one was refused.
#[derive(Debug)]
pub(crate) struct UndoFailure {
    pub message: String,
    /// The server gave no answer, so the record may be taken back all the same.
    pub unanswered: bool,
    pub left: Vec<String>,
}

/// Revoke what an undo bar stands for: its own record first (the place record), then every other
/// record the same commit wrote (#1200). A refusal after the first revoke says plainly which
/// records were undone and which were not, and names the ones left so Undo can be pressed again.
pub(crate) async fn revoke_undo(
    writes: &dyn camerata_ui::review_io::ReviewWrites,
    entry: &camerata_ui_core::tree::batch::TreeUndo,
) -> Result<Vec<camerata_api_types::decisions::RowNow>, UndoFailure> {
    if !entry.checks.is_empty() {
        let checks = camerata_api_types::checks::wire::ChecksReq {
            checks: entry.checks.clone(),
            answer: false,
        };
        let done = writes.undo_checks(checks).await;
        return done.map(|_| Vec::new()).map_err(|e| UndoFailure {
            unanswered: e.outcome_unknown(),
            message: e.message,
            left: Vec::new(),
        });
    }
    let mut since = writes
        .revoke_decision(&entry.decision_id)
        .await
        .map(|done| done.decided_since)
        .map_err(|e| UndoFailure {
            unanswered: e.outcome_unknown(),
            message: if e.unanswered {
                e.message
            } else {
                camerata_ui_core::decisions::undo_refused(&e.message)
            },
            left: Vec::new(),
        })?;
    for (at, id) in entry.also_revoke.iter().enumerate() {
        match writes.revoke_decision(id).await {
            Ok(done) => since.extend(done.decided_since),
            Err(e) => {
                return Err(UndoFailure {
                    unanswered: e.outcome_unknown(),
                    message: format!(
                        "The place record was undone. The ruling on {} was not: {}.",
                        entry.also_rule,
                        e.message.trim_end_matches('.')
                    ),
                    left: entry.also_revoke[at..].to_vec(),
                });
            }
        }
    }
    Ok(since)
}

/// Record the edit of a node's summary (spec U4).
pub(crate) async fn commit_summary(
    writes: &dyn camerata_ui::review_io::ReviewWrites,
    node: &TreeNodeView,
    text: &str,
    reason: &str,
    run_id: &str,
) -> Result<(), ReviewSourceError> {
    let req = summary_edit_request(node, text, reason, run_id)
        .map_err(|e| ReviewSourceError::refused(e.message()))?;
    writes.post_edit(req).await.map(|_| ())
}

/// The sub-group a site sits in, found by reading the pages of its node (the sites route reads one
/// node; there is no read by key). `Ok(None)` when the tree has no such node or its sites do not
/// include the key; `Err` when a page could not be read, so the panel can say so.
#[cfg(test)]
pub(crate) async fn locate_site(
    source: &dyn camerata_ui::review_source::ReviewSource,
    index: &TreeIndex,
    node_id: &str,
    rule_id: &str,
    key: &str,
) -> Result<Option<String>, String> {
    Ok(locate_site_row(source, index, node_id, rule_id, key)
        .await?
        .and_then(|row| row.group_path.get(2).cloned()))
}

/// The row itself, for a jump that must know whether the view shows it (#1137).
pub(crate) async fn locate_site_row(
    source: &dyn camerata_ui::review_source::ReviewSource,
    index: &TreeIndex,
    node_id: &str,
    rule_id: &str,
    key: &str,
) -> Result<Option<SiteRow>, String> {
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
            return Ok(Some(row.clone()));
        }
        let Some(next) = page.next_cursor else {
            return Ok(None);
        };
        cursor = Some(next);
    }
}

/// What a reader of the Tree lane's feed needs (`reader::run_reader`).
#[derive(Clone)]
struct ReaderCtx {
    api: ReviewApi,
    held: reader::Held,
    state: Signal<TreeState>,
    index: Memo<Rc<TreeIndex>>,
}

/// Start a reader for each request. A reader that has more ready than it can take starts readers
/// for the rest, so the feed's width is the number of readers (#1137).
fn spawn_readers(ctx: ReaderCtx, requests: Vec<SitesRequest>) {
    for req in requests {
        let ctx = ctx.clone();
        spawn(async move {
            let feed = ctx.state.peek().feed.clone();
            let source = ctx.api.reads.clone();
            let limit =
                std::time::Duration::from_secs(camerata_ui_core::tree::feed::READ_TIMEOUT_SECONDS);
            let (state, index) = (ctx.state, ctx.index);
            let more_ctx = ctx.clone();
            reader::run_reader(
                &move |req: SitesRequest| {
                    let source = source.clone();
                    async move { fetch_page(&*source, &req).await }
                },
                limit,
                &feed,
                &ctx.held,
                req,
                &move |items| {
                    let mut state = state;
                    let mut st = state.write();
                    for item in items {
                        match item {
                            Ok((page, epoch)) => st.apply_page_for(&page, epoch),
                            Err((node, message, epoch)) => {
                                st.apply_failure_for(&node, &message, epoch);
                            }
                        }
                    }
                    if st.read_rest || st.rereading() {
                        let idx = index.peek().clone();
                        camerata_ui_core::tree::table::first_pages_to_read(&idx, &mut st)
                    } else {
                        Vec::new()
                    }
                },
                &move |rest| spawn_readers(more_ctx.clone(), rest),
            )
            .await;
        });
    }
}

mod door;
mod group_check;
pub(crate) mod group_severity;
mod page;
mod reader;
mod review_table;
#[cfg(test)]
pub(crate) use review_table::{go_to_row, press_arrow, NOT_STORED};
mod table_extras;
mod table_scroll;
pub(crate) use table_scroll::OPEN_AT_TABLE;
mod word_help;
mod writes;
pub(crate) use table_extras::{FlatLanePointer, ReviewLink, TableBridge, TableLink};
pub(in crate::cockpit) use writes::{run_to_the_end, run_to_the_end_of, LeftBehind, WritesOut};

#[cfg(test)]
mod one_table_tests;
#[cfg(test)]
mod replaces_tests;
#[cfg(test)]
mod ruling_tests;
#[cfg(test)]
mod table_extras_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod timer_tests;
