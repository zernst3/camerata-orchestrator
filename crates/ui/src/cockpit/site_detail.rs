//! The site detail (review UI spec section 8): the right pane for a focused site, in every lane.
//!
//! Two layers, per spec rule 1:
//!
//! - [`SiteDetailView`] is props-only. Every judgment it draws (the chips, which fields carry an
//!   edited or stale mark, the decision line, the client line, what a form refuses) comes from
//!   `camerata_ui_core::edits`; it chooses words and pixels. The gallery renders it from fixtures
//!   and the tests render it from props.
//! - [`DetailCtl`] (from [`use_detail`]) owns the signals and the I/O: the open form, the undo
//!   bar, the notice, and the posts. A lane calls `use_detail` once, hands the panel it reads to
//!   the view and forwards the view's [`DetailEvent`]s back to `handle`. The detail never reads
//!   a site itself: the row comes with the lane.
//!
//! # What it keeps from the tree's old read-only pane
//!
//! The decision buttons, the outlier tick and the reason prompt of a site decision are the lane's
//! (the lane owns the decision keys and the undo of a decision); the detail draws the buttons,
//! reports a press as [`DetailEvent::Decide`] and draws the lane's prompt as its `children`.

use std::collections::BTreeSet;

use camerata_api_types::checks::wire::{AnswerRecorded, CheckRecorded, ChecksReq};
use camerata_api_types::decisions::Decision;
use camerata_api_types::edits::{Edit, EditField, FindingAdded};
use camerata_api_types::review::{FpReason, PossibleFalsePositive};
use camerata_api_types::review_view::SiteRow;
use camerata_ui_core::depends_on_check::answer::CheckStep;
use camerata_ui_core::depends_on_check::half_typed::{same_texts, FormOf, HalfTyped, BACK_AGAIN};
use camerata_ui_core::edits::anchor::{Leaving, PaneMemory};
use camerata_ui_core::edits::{
    ack_detail, ack_line, ack_state, added_message, added_outcome, chord_hint, chord_letter,
    commit, control_for, decision_line, duplicate_entries, edit_tip, field_label, field_state,
    finder_note, flagged_by_line, head_chips, held_line, is_thrown_out, merge_candidate_total,
    merge_candidates, merge_shown_line, possible_false_positive_lines, reapply_decision_request,
    reapply_done_message, reduce, review_level_text, severity_bounds_note, severity_note,
    snippet_at_line, split_choice_from_value, split_option_value, stage1_line, stage1_note,
    stage2_line, stage2_note, stale_edit_line, stale_edit_tip, AckState, AddDraft, AddField,
    AddedOutcome, Control, DetailAction, DetailContext, DetailMode, DetailUndo, DetailWrite,
    FieldState, LineAction, LineTone, Snippet, SplitChoice, ThrowOutChoice, UndoAction,
    SPLIT_NEW_VALUE,
};
use camerata_ui_core::tree::word_help::{flags_hover, stage1_hover, stage2_hover};
use camerata_ui_core::tree::{file_line, is_outlier, kind_tag_of, severity_badge, severity_label};
use camerata_ui_core::triage::TriageState;
use dioxus::prelude::*;

use super::scan::kind_chip_parts;
use super::tree::{run_to_the_end, LeftBehind};
use camerata_ui::review_io::{ReviewApi, ReviewWrites};

/// The DOM id of the open form, for a test or a screen reader to find it.
pub(crate) const DETAIL_FORM_ID: &str = "site-detail-form";

/// The `data-control` marks of a form's text of several lines, its reason and its Commit.
pub(crate) const EDIT_TEXT: &str = "site-detail-text";
pub(crate) const EDIT_REASON: &str = "site-detail-reason";
pub(crate) const EDIT_COMMIT: &str = "site-detail-commit";
pub(crate) const FORM_CANCEL: &str = "site-detail-cancel";

// ── What the view reports ─────────────────────────────────────────────────────────────────

/// Something the reviewer did in the detail. The lane forwards these to [`DetailCtl::handle`],
/// except the ones that are the lane's own (a decision, a tick, the viewer, the stack).
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum DetailEvent {
    /// Something typed or picked in the open form, or a form opened.
    Form(DetailAction),
    /// Enter in the form, or its Commit button.
    Commit,
    /// Esc in the form, or its Cancel button.
    Cancel,
    /// A decision button: the lane decides.
    Decide(TriageState),
    /// The outlier checkbox: the lane ticks.
    Tick,
    /// Reapply or Discard beside a stale edit, by the edit's id.
    StaleEdit(String, LineAction),
    /// Reapply or Discard beside a stale decision.
    StaleDecision(LineAction),
    /// A press on the row's check that writes with no form in between.
    Check(CheckStep),
    /// The same events of the form "Depends on a check" on a group: the lane has that one.
    OfGroup(Box<DetailEvent>),
    /// The undo bar's button.
    Undo,
    /// The Code button (`O`): the lane opens the viewer.
    OpenCode,
    /// The Stack button (`B`): the lane opens the stacked view.
    OpenStack,
    /// The include tick of a rule the open row carries, by the carried row's site key: the lane
    /// ticks or unticks it into the next place decision.
    TickCarried(String),
    /// Go to another row at this place (a carried rule's id or Decide alone, or Go to carrier):
    /// the site key, its rule id and its sub-group. The lane opens it.
    GoTo(String, String, String),
    /// The add form's "Load code" button.
    LoadSnippet,
    /// "Move to Unresolved": the lane takes the row's decision back, whenever it was made.
    BackToUnresolved,
    /// Tech debt to resolve now (`true`) or later: the lane records the other bucket.
    DebtNow(bool),
}

impl DetailEvent {
    /// A press that writes something about the row in hand with no form in between, among the
    /// events that are the detail's own.
    pub(crate) fn writes_at_once(&self) -> bool {
        matches!(
            self,
            Self::StaleEdit(..) | Self::StaleDecision(_) | Self::Check(_)
        )
    }
}

/// The undo bar as drawn.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct DetailBanner {
    pub message: String,
    pub button: &'static str,
    /// Whole seconds left in the window; `None` once it has closed. A closed bar is drawn spent:
    /// its words stay and its button is disabled.
    pub seconds_left: Option<u64>,
    /// The undo was pressed (the words say "Undone."), as against the window running out.
    pub undone: bool,
}

/// The undo bar to draw at `now_ms`, if any. The bar sits above the fields, so it keeps its place
/// after its window closes (drawn spent) until the pane moves to another site: if it went away,
/// everything under it would move up under the reviewer's pointer, and a press aimed at a stale
/// decision's Reapply could land on Confirmed (#779).
pub(crate) fn undo_banner(undo: Option<&DetailUndo>, now_ms: u64) -> Option<DetailBanner> {
    undo.map(|u| DetailBanner {
        message: u.message.clone(),
        button: u.button(),
        seconds_left: u.seconds_left(now_ms),
        undone: u.done,
    })
}

/// Whether the pane keeps `undo` when it moves to another site: a live one goes with it (it can
/// still be undone there); a closed one is dropped, since the new site's pane is drawn anew.
pub(crate) fn keeps_undo_on_site_change(undo: &DetailUndo, now_ms: u64) -> bool {
    undo.seconds_left(now_ms).is_some()
}

/// A line under the head saying what just happened or what is wrong.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DetailNotice {
    /// Drawn as a warning (the evidence check held an added finding; a write was refused).
    pub warn: bool,
    pub text: String,
}

/// What the pane shows besides the site: the open form, the undo bar and the notice.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct DetailPanel {
    pub mode: DetailMode,
    pub undo: Option<DetailBanner>,
    pub notice: Option<DetailNotice>,
    /// The lane's memory of what the pane drew for the site it shows (#799). It lives with the
    /// lane, not the pane: a reload can unmount the pane for a moment, and a memory held by the
    /// pane would be lost with it, and with it the room of every line that left. `None` (a
    /// gallery page, a test of one state) gives the pane a memory of its own.
    pub room: Option<PaneRoom>,
}

/// The lane's [`PaneMemory`], shared with the pane it draws. Writing to it re-renders nothing:
/// the pane notes what it drew while it draws.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct PaneRoom(CopyValue<PaneMemory>);

impl PaneRoom {
    /// A memory owned by the calling scope: it lasts as long as that scope does.
    pub(crate) fn new() -> Self {
        Self(CopyValue::new(PaneMemory::default()))
    }

    /// Note what `row` draws now; answer the lines that left since the pane opened on it.
    pub(crate) fn observe(&self, row: &SiteRow, ctx: &DetailContext) -> Leaving {
        let mut memory = self.0;
        let gone = memory.write().observe(row, ctx);
        gone
    }
}

impl std::fmt::Debug for PaneRoom {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PaneRoom")
    }
}

// ── The empty state ───────────────────────────────────────────────────────────────────────

/// Nothing is focused.
#[component]
pub(crate) fn SiteDetailEmpty() -> Element {
    rsx! {
        div { class: "site-detail",
            p { class: "pane-empty", "Select a site" }
        }
    }
}

// ── The view ──────────────────────────────────────────────────────────────────────────────

/// Who found the row, once, then how closely a person reviewed it. "Engine verified" is left out:
/// it means that nobody has reviewed the row yet, and beside a row a linter, the AI reviewer or the
/// reviewer found it reads as if our own checks had found or proved it.
fn found_and_reviewed(row: &SiteRow) -> String {
    use camerata_api_types::review::ENGINE_VERIFIED;
    let found = (!row.found_by.is_empty()).then(|| format!("found by {}", row.found_by));
    let level = row
        .review_level
        .as_ref()
        .filter(|l| l.as_wire() != ENGINE_VERIFIED);
    [found, review_level_text(level)]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(", ")
}

/// The focused site, with every line the spec draws and the forms.
#[component]
pub(crate) fn SiteDetailView(
    row: SiteRow,
    ctx: DetailContext,
    /// `7 of 12`.
    position: String,
    panel: DetailPanel,
    /// The outlier is ticked into the next batch decision.
    ticked: bool,
    /// The lane has a batch decision to tick an outlier into. The tree does; the queue decides
    /// one site at a time, so it asks for no tick.
    #[props(default = true)]
    batch_tick: bool,
    /// The lane has a stacked view of the sub-group to open (B). The tree does; the queue's
    /// rows are not a sub-group, so it asks for no Stack button.
    #[props(default = true)]
    stack: bool,
    #[props(default)] on_event: Callback<DetailEvent>,
    /// The carried rules the reviewer unticked out of the next place decision.
    #[props(default)]
    unticked: std::collections::BTreeSet<String>,
    /// What the lane draws under the snippet: the tree's cited standard and the code around the
    /// row (#1588). The queue draws nothing there.
    #[props(default)]
    under_snippet: Option<Element>,
    /// The lane takes a decision back ("Move to Unresolved") and moves tech debt between now and
    /// later (#1624). The one table does.
    #[props(default)]
    can_reopen: bool,
    /// The lane's reason prompt for a site decision, drawn above the buttons.
    children: Element,
) -> Element {
    let (kind_class, kind_label, kind_tip) = kind_chip_parts(kind_tag_of(&row));
    let chips = head_chips(&row);
    let line = decision_line(&row, &ctx);
    let merged_jump = camerata_ui_core::edits::merged_into_jump(&row);
    let found = found_and_reviewed(&row);
    let held = held_line(&row);
    let replaces = camerata_ui_core::edits::replaces::replaces_line(&row);
    let crumb = ctx.crumbs.join(" > ");
    let outlier = is_outlier(&row);
    let ack = ack_line(&row);
    let ack_who = ack_detail(&row);
    let reopens = can_reopen && row.decision.is_some();
    let debt_now = row
        .decision
        .as_ref()
        .filter(|_| can_reopen)
        .and_then(|d| match d.state {
            camerata_api_types::decisions::DecisionState::TechDebtNow => Some(true),
            camerata_api_types::decisions::DecisionState::TechDebtLater => Some(false),
            _ => None,
        });
    let needs_ack = matches!(ack_state(&row), AckState::Needed { .. });
    let stage1 = stage1_line(&row);
    let stage2 = stage2_line(&row);
    let flagged = flagged_by_line(&row);
    let duplicates = duplicate_entries(&row);
    let fp_lines = possible_false_positive_lines(&row);
    let sev_note = severity_note(&row);
    let sev_bounds = severity_bounds_note(&row);
    let mode = panel.mode.clone();
    let picking = mode == DetailMode::PickField;
    let editing = |field: EditField| matches!(&mode, DetailMode::Edit(d) if d.field == field);
    let headline = field_state(&row, EditField::Headline, &ctx);
    let severity = field_state(&row, EditField::Severity, &ctx);
    let detail = field_state(&row, EditField::Detail, &ctx);
    let fix = field_state(&row, EditField::Fix, &ctx);
    let fix_type = field_state(&row, EditField::FixType, &ctx);
    let business = field_state(&row, EditField::Business, &ctx);
    let meta: Vec<FieldState> = [
        EditField::RuleId,
        EditField::Kind,
        EditField::Category,
        EditField::Subgroup,
    ]
    .into_iter()
    .map(|f| field_state(&row, f, &ctx))
    .collect();
    let has_form = |f: EditField| editing(f);
    // The lines that left since the pane opened on this site keep their room until it moves on
    // (#799): a reload after the reviewer's own write never moves a control under the pointer.
    let own = use_hook(PaneRoom::new);
    let gone = panel.room.unwrap_or(own).observe(&row, &ctx);
    // A row the engine threw out is in no package. The server takes only two decisions on it, so
    // the pane offers only those two and none it would refuse.
    let thrown_out = is_thrown_out(&row);
    rsx! {
        div { class: "site-detail",
            // First in the pane, above even the head: the head's chips change with an edit or a
            // decision (a "stale" or "edited" chip comes or goes, and the head can wrap onto
            // another line), and anything below it moves with them. The bar is the one thing a
            // second click of a double click must still find in the same place. Its slot is
            // always there (#799): with no bar it holds an invisible one of the same size, so
            // the bar's arrival after a round trip moves nothing under the pointer either.
            undo_slot::UndoSlot { undo: panel.undo.clone(), on_event }
            div { class: "site-detail-head",
                super::one_table::PaneRuleId { repo: row.repo.clone(), rule_id: row.rule_id.clone() }
                span { class: "{kind_class}", title: "{kind_tip}", "{kind_label}" }
                for chip in chips {
                    span { key: "{chip.class}-{chip.label}", class: "{chip.class}", title: "{chip.tip}", "{chip.label}" }
                }
                for chip in gone.chips.clone() {
                    span { key: "gone-{chip.class}-{chip.label}", class: "mark-kept pane-kept", aria_hidden: "true", "data-label": "{chip.label}" }
                }
                span { class: "pane-pos", "{position}" }
                span { class: "site-detail-doors",
                    button {
                        class: "btn-edit-sm site-detail-code",
                        title: "Open the code viewer (O)",
                        onclick: move |_| on_event.call(DetailEvent::OpenCode),
                        "Code"
                    }
                    if stack {
                        button {
                            class: "btn-edit-sm site-detail-stack",
                            title: "Open the stacked view of this rule group (B)",
                            onclick: move |_| on_event.call(DetailEvent::OpenStack),
                            "Stack"
                        }
                    }
                }
            }
            div { class: "site-detail-crumb",
                span { "{crumb}" }
                if !found.is_empty() {
                    span { class: "site-detail-level", "{found}" }
                }
            }
            if let Some(other) = row.compared_with.as_ref() {
                p { class: "site-detail-line site-detail-compared", "{other.text()}" }
            }
            if let Some(held) = held {
                p { class: "site-detail-held", role: "alert", "{held}" }
            } else if let Some(was) = gone.held.clone() {
                p { class: "site-detail-held-kept pane-kept", aria_hidden: "true", "data-label": "{was}" }
            }
            if let Some(reason) = row.thrown_out_reason.clone() {
                p { class: "site-detail-line site-detail-thrown",
                    span { class: "site-detail-label", "Thrown out" }
                    span { class: "site-detail-value", "{reason}" }
                }
            }

            FieldRow { kept: gone.stale_edit(EditField::Headline), state: headline, editable: !thrown_out, on_event }
            if has_form(EditField::Headline) {
                EditFormFor { field: EditField::Headline, row: row.clone(), ctx: ctx.clone(), mode: mode.clone(), on_event }
            }
            FieldRow { kept: gone.stale_edit(EditField::Severity), state: severity, note: sev_note, bounds: sev_bounds, badge: Some(row.severity.clone()), editable: !thrown_out, on_event }
            if has_form(EditField::Severity) {
                EditFormFor { field: EditField::Severity, row: row.clone(), ctx: ctx.clone(), mode: mode.clone(), on_event }
            }
            FieldRow { kept: gone.stale_edit(EditField::Detail), state: detail, multiline: true, editable: !thrown_out, on_event }
            if has_form(EditField::Detail) {
                EditFormFor { field: EditField::Detail, row: row.clone(), ctx: ctx.clone(), mode: mode.clone(), on_event }
            }
            FieldRow { kept: gone.stale_edit(EditField::Fix), state: fix, multiline: true, editable: !thrown_out, on_event }
            if has_form(EditField::Fix) {
                EditFormFor { field: EditField::Fix, row: row.clone(), ctx: ctx.clone(), mode: mode.clone(), on_event }
            }
            // #762: the framework references the client reads under this finding, with the
            // disclaimer. Read only; an unmapped row draws nothing here.
            super::framework_refs::RowFrameworkRefs { own: row.framework_references.clone() }
            FieldRow { kept: gone.stale_edit(EditField::FixType), state: fix_type, editable: !thrown_out, on_event }
            if has_form(EditField::FixType) {
                EditFormFor { field: EditField::FixType, row: row.clone(), ctx: ctx.clone(), mode: mode.clone(), on_event }
            }
            FieldRow { kept: gone.stale_edit(EditField::Business), state: business, multiline: true, editable: !thrown_out, on_event }
            if has_form(EditField::Business) {
                EditFormFor { field: EditField::Business, row: row.clone(), ctx: ctx.clone(), mode: mode.clone(), on_event }
            }
            div { class: "site-detail-meta",
                for state in meta {
                    FieldRow { key: "{state.label}", kept: gone.stale_edit(state.field), state, compact: true, editable: !thrown_out, on_event }
                }
            }
            for field in [EditField::RuleId, EditField::Kind, EditField::Category] {
                if has_form(field) {
                    EditFormFor { key: "{field_label(field)}", field, row: row.clone(), ctx: ctx.clone(), mode: mode.clone(), on_event }
                }
            }
            if let DetailMode::Split(draft) = mode.clone() {
                SplitForm { draft, ctx: ctx.clone(), on_event }
            }

            p { class: "site-detail-line site-detail-where",
                span { class: "site-detail-label", "Where" }
                span { class: "site-detail-value site-pane-code", "{row.repo} {file_line(&row)}" }
            }
            if !row.snippet.is_empty() {
                pre { class: "pane-snippet", "{row.snippet}" }
            }
            if let Some(extra) = under_snippet {
                {extra}
            }
            if let Some(text) = stage1 {
                p { class: "site-detail-line",
                    span { class: "site-detail-label", "Stage 1" }
                    span { class: "site-detail-value", title: "{stage1_hover(&row)}", "{text}" }
                    if let Some(note) = stage1_note(&row).filter(|_| !thrown_out) {
                        check_form::UseNoteButton { note, on_event }
                    }
                }
            }
            if let Some(text) = stage2 {
                p { class: "site-detail-line",
                    span { class: "site-detail-label", "Stage 2" }
                    span { class: "site-detail-value", title: "{stage2_hover(&row)}", "{text}" }
                    if let Some(note) = stage2_note(&row).filter(|_| !thrown_out) {
                        check_form::UseNoteButton { note, on_event }
                    }
                }
            }
            if let Some(text) = flagged {
                p { class: "site-detail-line",
                    span { class: "site-detail-label", "Also flagged by" }
                    span { class: "site-detail-value", "{text}" }
                }
            }
            if !duplicates.is_empty() {
                div { class: "site-detail-line site-detail-dup",
                    span { class: "site-detail-label", "Possible duplicate of" }
                    div { class: "site-detail-value",
                        for entry in duplicates {
                            span { key: "{entry.key}", class: "site-detail-same-place-item",
                                if let Some((key, rule, node)) = entry.goto.clone() {
                                    button {
                                        class: "btn-edit-sm site-detail-same-place-link",
                                        title: "Open the other cause. It may be the same problem found twice, and it stays a problem until you rule on it.",
                                        onclick: move |_| on_event.call(DetailEvent::GoTo(key.clone(), rule.clone(), node.clone())),
                                        "{entry.label}"
                                    }
                                    " "
                                    span { title: "{entry.hint}", "{entry.hint}" }
                                } else {
                                    span { title: "{entry.hint}", "{entry.label}" }
                                }
                            }
                        }
                        if !thrown_out {
                            button {
                                class: "btn-edit-sm",
                                title: "Merge this row into the possible duplicate (M). You give the reason.",
                                onclick: move |_| on_event.call(DetailEvent::Form(DetailAction::BeginMerge)),
                                "merge into"
                            }
                        }
                    }
                }
            }
            if !row.carries.is_empty() {
                div { class: "site-detail-carries",
                    p { class: "site-detail-line",
                        span { class: "site-detail-label", "{ALSO_MATCHES_HEADING}" }
                        span { class: "site-detail-value",
                            "Deciding this row decides every ticked rule below at once. A held rule is left out."
                        }
                    }
                    for rule in row.carries.iter().cloned() {
                        CarriedRuleItem {
                            key: "{rule.site_key}",
                            ticked: !unticked.contains(&rule.site_key),
                            rule,
                            on_event,
                        }
                    }
                }
            }
            if let Some(by) = row.carried_by.clone() {
                p { class: "site-detail-line site-detail-carried-by",
                    span { class: "site-detail-label", "Carried by" }
                    span { class: "site-detail-value",
                        title: "{by.path}",
                        "{by.rule_id} at {by.path}:{by.line}; decided there unless you decide this rule alone"
                    }
                    button {
                        class: "btn-edit-sm site-detail-goto-carrier",
                        title: "Open the row that carries this rule",
                        onclick: {
                            let (key, rule, node) = (by.site_key.clone(), by.rule_id.clone(), by.node_id.clone());
                            move |_| on_event.call(DetailEvent::GoTo(key.clone(), rule.clone(), node.clone()))
                        },
                        "Go to carrier"
                    }
                }
            }
            if !fp_lines.is_empty() {
                div { class: "site-detail-line site-detail-fp",
                    span { class: "site-detail-label", "{PossibleFalsePositive::TERM}" }
                    div { class: "site-detail-value",
                        ul { class: "site-detail-fp-reasons",
                            for (label, sentence) in fp_lines {
                                li { key: "{label}",
                                    span { class: "site-detail-fp-label", "{label}." }
                                    " {sentence}"
                                    if label == FpReason::FinderUnsure.label() && !thrown_out {
                                        if let Some(note) = finder_note(&row) {
                                            " "
                                            check_form::UseNoteButton { note, on_event }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if !row.review_flags.is_empty() {
                p { class: "site-detail-line site-detail-flags",
                    span { class: "site-detail-label", "Wording flags" }
                    span { class: "site-detail-value", title: "{flags_hover(&row.review_flags)}",
                        "{row.review_flags.join(\"; \")}"
                    }
                }
            }

            p { class: "site-detail-line site-detail-decision",
                span { class: "site-detail-label", "Decision" }
                // The words now and, in the same cell, the room of the stale decision's words and
                // buttons once they left (#799): the line never gets shorter under the pointer.
                span { class: "site-detail-decision-cell",
                    span { class: "site-detail-decision-now",
                        span {
                            class: match line.tone {
                                LineTone::Decided => "dec-decided",
                                LineTone::Unresolved => "dec-unresolved",
                                LineTone::Warning => "dec-stale",
                            },
                            "{line.text}"
                        }
                        if line.inherited { span { class: "dec-inherited", "inherited from its group" } }
                        // A merged row names its target; the name is a jump to it (#1137).
                        if let Some((key, rule, node)) = merged_jump.clone() {
                            button {
                                class: "btn-edit-sm site-detail-merged-link",
                                title: "Open the row this one was merged into",
                                onclick: move |_| on_event.call(DetailEvent::GoTo(key.clone(), rule.clone(), node.clone())),
                                "Go to it"
                            }
                        }
                        for action in line.actions.clone() {
                            button {
                                key: "{action.label()}",
                                id: stale_decision_button_id(action),
                                class: "btn-edit-sm site-detail-line-action",
                                onclick: move |_| on_event.call(DetailEvent::StaleDecision(action)),
                                "{action.label()}"
                            }
                        }
                    }
                    if let Some(was) = gone.stale_decision.clone() {
                        span { class: "site-detail-decision-now pane-kept", aria_hidden: "true",
                            span { class: "dec-stale", "data-label": "{was}" }
                            for action in [LineAction::Reapply, LineAction::Discard] {
                                button { key: "{action.label()}", class: "btn-edit-sm", tabindex: "-1", "data-label": "{action.label()}" }
                            }
                        }
                    }
                }
            }
            if row.check.is_some() {
                row_check::RowCheckLines { row: row.clone(), on_event }
            }
            if let DetailMode::Answer(form) = mode.clone() {
                row_check::AnswerFormView { form, row: row.clone(), on_event }
            }
            if let DetailMode::Merge(draft) = mode.clone() {
                MergeForm { draft, row: row.clone(), ctx: ctx.clone(), on_event }
            }
            if let Some(text) = ack {
                p { class: "site-detail-line site-detail-client",
                    span { class: "site-detail-label", "Client" }
                    span { class: "site-detail-value", "{text}" }
                    if needs_ack {
                        button {
                            class: "btn-edit-sm",
                            onclick: move |_| on_event.call(DetailEvent::Form(DetailAction::BeginAck)),
                            "record acknowledgement"
                        }
                    }
                }
                if let Some(who) = ack_who {
                    p { class: "site-detail-line site-detail-client-who",
                        span { class: "site-detail-label", "" }
                        span { class: "site-detail-value", "{who}" }
                    }
                }
            }
            if let DetailMode::Ack(draft) = mode.clone() {
                AckForm { draft, on_event }
            }
            if outlier && batch_tick {
                label { class: "site-detail-line",
                    input {
                        r#type: "checkbox",
                        checked: ticked,
                        onchange: move |_| on_event.call(DetailEvent::Tick),
                    }
                    " Include this outlier in the next batch decision"
                }
            }
            if let DetailMode::Add(draft) = mode.clone() {
                AddForm { draft: *draft, ctx: ctx.clone(), on_event }
            }
            if let DetailMode::ThrowOut(draft) = mode.clone() {
                ThrowOutForm { draft, on_event }
            }

            if let DetailMode::Check(draft) = mode.clone() {
                check_form::RowCheckForm { draft: *draft, row: row.clone(), on_event }
            }

            {children}

            if thrown_out {
                p { class: "site-detail-line site-detail-thrown-out", role: "status",
                    span { class: "site-detail-label", "Next" }
                    span { class: "site-detail-value",
                        "It is in no package. Put it back into review to rule on it, or confirm it was rightly thrown out."
                    }
                }
                div { class: "pane-actions site-detail-actions",
                    for choice in [ThrowOutChoice::PutBack, ThrowOutChoice::Confirm] {
                        button {
                            key: "{choice.label()}",
                            class: "btn-edit-sm site-detail-throw-out",
                            onclick: move |_| on_event.call(DetailEvent::Form(DetailAction::BeginThrowOut(choice))),
                            "{choice.label()}"
                        }
                    }
                    button {
                        class: "btn-edit-sm site-detail-add",
                        title: "Add a finding the engine missed (A)",
                        onclick: move |_| on_event.call(DetailEvent::Form(DetailAction::BeginAdd)),
                        "Add finding"
                    }
                }
            } else {
            div { class: "pane-actions site-detail-actions",
                    for state in [TriageState::Confirmed, TriageState::Ignored, TriageState::TechDebt, TriageState::FalsePositive] {
                        button {
                            key: "{state.label()}",
                            id: "{decide_button_id(state)}",
                            "data-control": "{decide_button_id(state)}",
                            class: "btn-edit-sm pane-dispose",
                            "data-one-click": "true",
                            onclick: move |_| on_event.call(DetailEvent::Decide(state)),
                            "{state.label()}"
                        }
                    }
                    check_form::CheckButton { row: row.clone(), on_event }
                    if let Some(now) = debt_now {
                        button {
                            class: "btn-edit-sm",
                            "data-control": DEBT_BUCKET,
                            title: if now { "This tech debt is to be resolved now. Plan it for later instead." } else { "This tech debt is planned for later. Resolve it now instead." },
                            onclick: move |_| on_event.call(DetailEvent::DebtNow(!now)),
                            if now { "Resolve later" } else { "Resolve now" }
                        }
                    }
                    if reopens {
                        button {
                            class: "btn-edit-sm",
                            "data-control": MOVE_TO_UNRESOLVED,
                            "data-one-click": "true",
                            title: "Take the decision on this row back, whenever it was made. It stays in the record.",
                            onclick: move |_| on_event.call(DetailEvent::BackToUnresolved),
                            "Move to Unresolved"
                        }
                    }
                    button {
                        class: "btn-edit-sm site-detail-merge",
                        title: "Merge this row into another site (M)",
                        onclick: move |_| on_event.call(DetailEvent::Form(DetailAction::BeginMerge)),
                        "Merge into"
                    }
                    button {
                        class: "btn-edit-sm site-detail-add",
                        title: "Add a finding the engine missed (A)",
                        onclick: move |_| on_event.call(DetailEvent::Form(DetailAction::BeginAdd)),
                        "Add finding"
                    }
                }
            }
            // Under the buttons, so their arrival after a round trip moves nothing a pointer is
            // on (#799): what just happened or what is wrong, and what this decision replaced
            // (#798), the earlier reason in full.
            undo_slot::NoticeLine { notice: panel.notice.clone() }
            if let Some(text) = replaces {
                p { class: "site-detail-line site-detail-replaces", "{text}" }
            }
            if picking {
                p { class: "site-detail-chord", role: "status", "{chord_hint()}" }
            }
        }
    }
}

/// The `data-control` marks of "Resolve now" / "Resolve later" and of "Move to Unresolved".
pub(crate) const DEBT_BUCKET: &str = "site-detail-debt-bucket";
pub(crate) const MOVE_TO_UNRESOLVED: &str = "site-detail-unresolved";

/// The DOM id of a decision button, so a test or a click-through can press the real one.
pub(crate) fn decide_button_id(state: TriageState) -> &'static str {
    match state {
        TriageState::Confirmed => "site-detail-decide-confirmed",
        TriageState::Ignored => "site-detail-decide-ignored",
        TriageState::TechDebt => "site-detail-decide-tech-debt",
        TriageState::FalsePositive => "site-detail-decide-false-positive",
        TriageState::MergedInto => "site-detail-decide-merged",
        TriageState::Unresolved => "site-detail-decide-unresolved",
    }
}

/// The DOM id of a stale decision's Reapply or Discard button, so a test or a click-through can
/// press the real one.
pub(crate) fn stale_decision_button_id(action: LineAction) -> &'static str {
    match action {
        LineAction::Reapply => "site-detail-stale-decision-reapply",
        LineAction::Discard => "site-detail-stale-decision-discard",
    }
}

/// The heading of the carrier's list of the rules it carries (the vocabulary's term "Also
/// matches").
const ALSO_MATCHES_HEADING: &str = "Also matches at this place";

/// One rule the open row carries: its id (a jump to its node), severity, kind, hold, stage 1,
/// escalation, its own decision, a Decide alone control and the include tick.
#[component]
fn CarriedRuleItem(
    rule: camerata_api_types::review_view::CarriedRuleView,
    ticked: bool,
    on_event: Callback<DetailEvent>,
) -> Element {
    let line = camerata_ui_core::tree::place::carried_line(&rule);
    let (kind_class, kind_label, kind_tip) = kind_chip_parts(
        camerata_api_types::audit::FindingKind::tag_or_unspecified(rule.kind.as_ref()),
    );
    let locked = rule.held.is_some();
    let key_tick = rule.site_key.clone();
    let (key, id, node) = (
        rule.site_key.clone(),
        rule.rule_id.clone(),
        rule.node_id.clone(),
    );
    let (key_alone, id_alone, node_alone) = (key.clone(), id.clone(), node.clone());
    rsx! {
        div { class: "site-detail-carried-rule", "data-carried": "{rule.rule_id}",
            input {
                r#type: "checkbox",
                class: "carried-tick",
                checked: ticked && !locked,
                disabled: locked,
                title: if locked { "Held rows are never covered by a group decision: rule on this one by name." } else { "Include this rule in the place decision" },
                "aria-label": "Include this rule in the place decision",
                onchange: move |_| on_event.call(DetailEvent::TickCarried(key_tick.clone())),
            }
            button {
                class: "btn-edit-sm carried-rule-id",
                title: "Open this rule's node",
                onclick: move |_| on_event.call(DetailEvent::GoTo(key.clone(), id.clone(), node.clone())),
                "{rule.rule_id}"
            }
            span { class: "tree-badge tree-badge-{severity_badge(&rule.severity)}", "{severity_label(&rule.severity)}" }
            span { class: "{kind_class}", title: "{kind_tip}", "{kind_label}" }
            if let Some(hold) = line.hold.clone() {
                span { class: "mark-held", "held: {hold}" }
            }
            span { class: "carried-stage1", title: "Stage 1", "Stage 1 {line.stage1}" }
            if let Some(esc) = line.escalation.clone() {
                span { class: "carried-escalation", "{esc}" }
            }
            span {
                class: if rule.decision.is_some() { "dec-decided" } else { "dec-unresolved" },
                "{line.decision}"
            }
            if line.inherited { span { class: "dec-inherited", "inherited" } }
            button {
                class: "btn-edit-sm carried-decide-alone",
                title: "Open this rule's own row to decide it alone. A decision there wins over the place's.",
                onclick: move |_| on_event.call(DetailEvent::GoTo(key_alone.clone(), id_alone.clone(), node_alone.clone())),
                "Decide alone"
            }
        }
    }
}

/// A field line: the label, the value with its marks, and the edit button. A stale edit of the
/// field is a second line under it with Reapply and Discard.
#[component]
fn FieldRow(
    state: FieldState,
    /// Words after the value (the severity's stage disagreement).
    #[props(default)]
    note: Option<String>,
    /// What the rule's own bounds did to the severity, or say about it (plain words).
    #[props(default)]
    bounds: Option<String>,
    /// A severity badge to draw in front of the value.
    #[props(default)]
    badge: Option<String>,
    #[props(default)] multiline: bool,
    /// Drawn as a small item of the meta line.
    #[props(default)]
    compact: bool,
    /// The edit button is drawn. A row the engine threw out cannot be edited.
    #[props(default = true)]
    editable: bool,
    /// The words of this field's stale edit line once it left on a reload: its room is kept,
    /// invisible, until the pane moves to another site (#799).
    #[props(default)]
    kept: Option<String>,
    on_event: Callback<DetailEvent>,
) -> Element {
    let field = state.field;
    let letter = chord_letter(field).map_or(String::new(), |c| format!(" (E then {c})"));
    let shown = if state.value.is_empty() {
        "(none)".to_string()
    } else {
        state.value.clone()
    };
    let class = match (compact, multiline) {
        (true, _) => "site-detail-item",
        (false, true) => "site-detail-line site-detail-multi",
        (false, false) => "site-detail-line",
    };
    let applied = state.applied.clone();
    let stale = state.stale.clone();
    rsx! {
        div { class: "{class}",
            span { class: "site-detail-label", "{state.label}" }
            span { class: "site-detail-value",
                if let Some(badge) = badge {
                    span { class: "tree-badge tree-badge-{severity_badge(&badge)}", "{severity_label(&badge)}" }
                } else {
                    "{shown}"
                }
                if let Some(note) = note {
                    span { class: "site-detail-note", " ({note})" }
                }
                if let Some(bounds) = bounds {
                    span { class: "site-detail-note site-detail-bounds", " {bounds}" }
                }
            }
            if let Some(edit) = applied {
                span { class: "mark-edited", title: "{edit_tip(&edit)}", "\u{270e} edited" }
            }
            if let Some(edit) = stale.as_ref() {
                span { class: "mark-stale", title: "{stale_edit_tip(edit)}", "stale edit" }
            }
            if editable {
                button {
                    class: "btn-edit-sm site-detail-edit",
                    "data-control": "edit-{field_label(field).to_lowercase()}",
                    title: "Edit {state.label.to_lowercase()}{letter}",
                    onclick: move |_| on_event.call(DetailEvent::Form(DetailAction::BeginEdit(field))),
                    "edit"
                }
            }
        }
        if let Some(edit) = stale {
            div { class: "site-detail-stale",
                span { class: "site-detail-stale-text", "{stale_edit_line(&edit)}" }
                for action in [LineAction::Reapply, LineAction::Discard] {
                    button {
                        key: "{action.label()}",
                        class: "btn-edit-sm site-detail-line-action",
                        onclick: {
                            let id = edit.id.clone();
                            move |_| on_event.call(DetailEvent::StaleEdit(id.clone(), action))
                        },
                        "{action.label()}"
                    }
                }
            }
        } else if let Some(was) = kept {
            div { class: "site-detail-stale-kept pane-kept", aria_hidden: "true",
                span { class: "site-detail-stale-text", "data-label": "{was}" }
                for action in [LineAction::Reapply, LineAction::Discard] {
                    button { key: "{action.label()}", class: "btn-edit-sm", tabindex: "-1", "data-label": "{action.label()}" }
                }
            }
        }
    }
}

// ── Forms ─────────────────────────────────────────────────────────────────────────────────

/// The form of one field edit, when the open draft is for it.
#[component]
fn EditFormFor(
    field: EditField,
    row: SiteRow,
    ctx: DetailContext,
    mode: DetailMode,
    on_event: Callback<DetailEvent>,
) -> Element {
    let DetailMode::Edit(draft) = mode else {
        return rsx! {};
    };
    if draft.field != field {
        return rsx! {};
    }
    let control = control_for(field, &row, &ctx);
    let title = format!("Edit the {}", field_label(field).to_lowercase());
    rsx! {
        div { class: "queue-reason-prompt site-detail-form", id: "{DETAIL_FORM_ID}",
            label { class: "rule-modal-label", "{title}" }
            ValueControl {
                control,
                value: draft.value.clone(),
                on_text: move |t: String| on_event.call(DetailEvent::Form(DetailAction::Text(t))),
                on_commit: move |()| on_event.call(DetailEvent::Commit),
                on_cancel: move |()| on_event.call(DetailEvent::Cancel),
            }
            label { class: "rule-modal-label", "Why the engine's value was wrong (required)" }
            ReasonInput {
                value: draft.reason.clone(),
                placeholder: "why (recorded with the edit)",
                focus: false,
                on_text: move |t: String| on_event.call(DetailEvent::Form(DetailAction::Reason(t))),
                on_commit: move |()| on_event.call(DetailEvent::Commit),
                on_cancel: move |()| on_event.call(DetailEvent::Cancel),
            }
            FormFooter { error: draft.error.clone(), commit_label: "Commit", on_event }
        }
    }
}

/// The control a field takes.
#[component]
fn ValueControl(
    control: Control,
    value: String,
    on_text: Callback<String>,
    on_commit: Callback<()>,
    on_cancel: Callback<()>,
) -> Element {
    match control {
        Control::Line => rsx! {
            input {
                class: "addressee-input site-detail-input",
                r#type: "text",
                value: "{value}",
                onmounted: move |e| {
                    spawn(async move {
                        let _ = e.set_focus(true).await;
                    });
                },
                oninput: move |e| on_text.call(e.value()),
                onkeydown: move |e: KeyboardEvent| key_in_field(&e, false, on_commit, on_cancel),
            }
        },
        Control::Multi => rsx! {
            textarea {
                class: "addressee-input site-detail-input",
                "data-control": EDIT_TEXT,
                rows: "4",
                value: "{value}",
                onmounted: move |e| {
                    spawn(async move {
                        let _ = e.set_focus(true).await;
                    });
                },
                oninput: move |e| on_text.call(e.value()),
                onkeydown: move |e: KeyboardEvent| key_in_field(&e, true, on_commit, on_cancel),
                // The text is also the textarea's content, so a first paint (and the gallery
                // page) shows it without a script setting the property.
                "{value}"
            }
        },
        Control::Select(options) => rsx! {
            select {
                class: "addressee-input site-detail-input",
                value: "{value}",
                onmounted: move |e| {
                    spawn(async move {
                        let _ = e.set_focus(true).await;
                    });
                },
                onchange: move |e| on_text.call(e.value()),
                onkeydown: move |e: KeyboardEvent| key_in_field(&e, false, on_commit, on_cancel),
                for o in options {
                    option { key: "{o.value}", value: "{o.value}", selected: o.value == value, "{o.label}" }
                }
            }
        },
        Control::Combo(options) => rsx! {
            input {
                class: "addressee-input site-detail-input",
                r#type: "text",
                list: "site-detail-options",
                value: "{value}",
                onmounted: move |e| {
                    spawn(async move {
                        let _ = e.set_focus(true).await;
                    });
                },
                oninput: move |e| on_text.call(e.value()),
                onkeydown: move |e: KeyboardEvent| key_in_field(&e, false, on_commit, on_cancel),
            }
            datalist { id: "site-detail-options",
                for o in options {
                    option { key: "{o.value}", value: "{o.value}" }
                }
            }
        },
        Control::Split | Control::NodeSummary => rsx! {},
    }
}

/// Enter commits (a multi-line field needs Cmd or Ctrl with it), Esc cancels, and no other key
/// leaves the field: a letter typed here is never read as a decision.
fn key_in_field(e: &KeyboardEvent, multiline: bool, commit: Callback<()>, cancel: Callback<()>) {
    e.stop_propagation();
    match e.key() {
        Key::Escape => cancel.call(()),
        Key::Enter => {
            let m = e.modifiers();
            let with_command = m.contains(Modifiers::CONTROL) || m.contains(Modifiers::META);
            if !multiline || with_command {
                e.prevent_default();
                commit.call(());
            }
        }
        _ => {}
    }
}

/// The reason field: Enter commits, Esc cancels.
#[component]
fn ReasonInput(
    value: String,
    placeholder: String,
    focus: bool,
    on_text: Callback<String>,
    on_commit: Callback<()>,
    on_cancel: Callback<()>,
) -> Element {
    rsx! {
        textarea {
            class: "addressee-input queue-reason-input",
            "data-control": EDIT_REASON,
            rows: "2",
            placeholder: "{placeholder}",
            value: "{value}",
            onmounted: move |e| {
                if focus {
                    spawn(async move {
                        let _ = e.set_focus(true).await;
                    });
                }
            },
            oninput: move |e| on_text.call(e.value()),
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
            "{value}"
        }
    }
}

/// The error line and the Commit and Cancel buttons of a form.
#[component]
fn FormFooter(
    error: Option<String>,
    commit_label: &'static str,
    #[props(default)] commit_disabled: bool,
    on_event: Callback<DetailEvent>,
) -> Element {
    rsx! {
        if let Some(error) = error {
            p { class: "batch-error site-detail-error", role: "alert", "{error}" }
        }
        div { class: "queue-prompt-actions",
            button {
                class: "btn-run queue-prompt-commit",
                "data-control": EDIT_COMMIT,
                disabled: commit_disabled,
                onclick: move |_| on_event.call(DetailEvent::Commit),
                "{commit_label} \u{2192}"
            }
            button {
                class: "btn-edit-sm queue-prompt-cancel",
                "data-control": FORM_CANCEL,
                onclick: move |_| on_event.call(DetailEvent::Cancel),
                "Cancel"
            }
        }
    }
}

/// The merge picker: the possible duplicate first, then a search over `path:line` and rule.
#[component]
fn MergeForm(
    draft: camerata_ui_core::edits::MergeDraft,
    row: SiteRow,
    ctx: DetailContext,
    on_event: Callback<DetailEvent>,
) -> Element {
    let candidates = merge_candidates(&row, &ctx, &draft.query);
    let cut_short = merge_shown_line(
        candidates.len(),
        merge_candidate_total(&row, &ctx, &draft.query),
    );
    let picked = draft.target.clone();
    rsx! {
        div { class: "queue-reason-prompt site-detail-form site-detail-merge-form", id: "{DETAIL_FORM_ID}",
            label { class: "rule-modal-label", "Merge this site into another (the row stays in the tree)" }
            input {
                class: "addressee-input site-detail-input",
                r#type: "text",
                placeholder: "search by path:line or rule",
                value: "{draft.query}",
                onmounted: move |e| {
                    spawn(async move {
                        let _ = e.set_focus(true).await;
                    });
                },
                oninput: move |e| on_event.call(DetailEvent::Form(DetailAction::Text(e.value()))),
                onkeydown: move |e: KeyboardEvent| {
                    e.stop_propagation();
                    if e.key() == Key::Escape {
                        on_event.call(DetailEvent::Cancel);
                    }
                },
            }
            ul { class: "site-detail-candidates", role: "listbox",
                if candidates.is_empty() {
                    li { class: "site-detail-candidate-none", "{ctx.pool_none}" }
                }
                for c in candidates {
                    li {
                        key: "{camerata_ui_core::tree::dom_token(&c.key)}",
                        class: if picked.as_deref() == Some(c.key.as_str()) { "site-detail-candidate picked" } else { "site-detail-candidate" },
                        role: "option",
                        "aria-selected": "{picked.as_deref() == Some(c.key.as_str())}",
                        onclick: {
                            let key = c.key.clone();
                            move |_| on_event.call(DetailEvent::Form(DetailAction::Pick(key.clone())))
                        },
                        span { class: "site-pane-code", "{c.label}" }
                        span { class: "site-detail-candidate-rule", "{c.rule_id}" }
                        if let Some(note) = c.note.clone() {
                            span { class: "mark-dup", "{note}" }
                        }
                    }
                }
            }
            if let Some(line) = cut_short {
                p { class: "site-detail-candidate-more", "{line}" }
            }
            label { class: "rule-modal-label", "Why these are one problem (required)" }
            ReasonInput {
                value: draft.reason.clone(),
                placeholder: camerata_ui_core::triage::reason_placeholder(TriageState::MergedInto),
                focus: false,
                on_text: move |t: String| on_event.call(DetailEvent::Form(DetailAction::Reason(t))),
                on_commit: move |()| on_event.call(DetailEvent::Commit),
                on_cancel: move |()| on_event.call(DetailEvent::Cancel),
            }
            FormFooter { error: draft.error.clone(), commit_label: "Merge", on_event }
        }
    }
}

/// The split picker: a select of the rule's sub-groups plus a new one with its label.
#[component]
fn SplitForm(
    draft: camerata_ui_core::edits::SplitDraft,
    ctx: DetailContext,
    on_event: Callback<DetailEvent>,
) -> Element {
    let current = split_option_value(&ctx.subgroups, &draft.choice);
    let is_new = draft.choice == SplitChoice::New;
    let subgroups = ctx.subgroups.clone();
    rsx! {
        div { class: "queue-reason-prompt site-detail-form site-detail-split-form", id: "{DETAIL_FORM_ID}",
            label { class: "rule-modal-label", "Move this site to a rule group" }
            select {
                class: "addressee-input site-detail-input",
                value: "{current}",
                onmounted: move |e| {
                    spawn(async move {
                        let _ = e.set_focus(true).await;
                    });
                },
                onchange: move |e| {
                    if let Some(choice) = split_choice_from_value(&subgroups, &e.value()) {
                        on_event.call(DetailEvent::Form(DetailAction::Split(choice)));
                    }
                },
                onkeydown: move |e: KeyboardEvent| {
                    e.stop_propagation();
                    if e.key() == Key::Escape {
                        on_event.call(DetailEvent::Cancel);
                    }
                },
                for (i, label) in ctx.subgroups.clone().into_iter().enumerate() {
                    option { key: "{i}", value: "{i}", selected: i.to_string() == current, "{label}" }
                }
                option { value: "{SPLIT_NEW_VALUE}", selected: is_new, "New rule group" }
            }
            if is_new {
                label { class: "rule-modal-label", "Label of the new rule group (it is also its cause)" }
                input {
                    class: "addressee-input site-detail-input",
                    r#type: "text",
                    placeholder: "for example: test fixtures",
                    value: "{draft.new_label}",
                    oninput: move |e| on_event.call(DetailEvent::Form(DetailAction::Text(e.value()))),
                    onkeydown: move |e: KeyboardEvent| {
                        e.stop_propagation();
                        if e.key() == Key::Escape {
                            on_event.call(DetailEvent::Cancel);
                        }
                    },
                }
            }
            label { class: "rule-modal-label", "Why it does not belong with the others (required)" }
            ReasonInput {
                value: draft.reason.clone(),
                placeholder: "why (recorded with the edit)",
                focus: false,
                on_text: move |t: String| on_event.call(DetailEvent::Form(DetailAction::Reason(t))),
                on_commit: move |()| on_event.call(DetailEvent::Commit),
                on_cancel: move |()| on_event.call(DetailEvent::Cancel),
            }
            FormFooter { error: draft.error.clone(), commit_label: "Move", on_event }
        }
    }
}

/// The client acknowledgement form: who, and an optional note.
#[component]
fn AckForm(draft: camerata_ui_core::edits::AckDraft, on_event: Callback<DetailEvent>) -> Element {
    rsx! {
        div { class: "queue-reason-prompt site-detail-form site-detail-ack-form", id: "{DETAIL_FORM_ID}",
            label { class: "rule-modal-label", "Who at the client acknowledged this accepted risk (required)" }
            input {
                class: "addressee-input site-detail-input",
                r#type: "text",
                placeholder: "name or email",
                value: "{draft.by}",
                onmounted: move |e| {
                    spawn(async move {
                        let _ = e.set_focus(true).await;
                    });
                },
                oninput: move |e| on_event.call(DetailEvent::Form(DetailAction::Text(e.value()))),
                onkeydown: move |e: KeyboardEvent| key_in_field(&e, false, Callback::new(move |()| on_event.call(DetailEvent::Commit)), Callback::new(move |()| on_event.call(DetailEvent::Cancel))),
            }
            label { class: "rule-modal-label", "Note (optional)" }
            ReasonInput {
                value: draft.note.clone(),
                placeholder: "for example: confirmed in the 11-05 call",
                focus: false,
                on_text: move |t: String| on_event.call(DetailEvent::Form(DetailAction::Reason(t))),
                on_commit: move |()| on_event.call(DetailEvent::Commit),
                on_cancel: move |()| on_event.call(DetailEvent::Cancel),
            }
            FormFooter { error: draft.error.clone(), commit_label: "Record", on_event }
        }
    }
}

/// The put-back or confirm form of a thrown-out row: a required reason, then the one decision.
#[component]
fn ThrowOutForm(
    draft: camerata_ui_core::edits::ThrowOutDraft,
    on_event: Callback<DetailEvent>,
) -> Element {
    let (title, placeholder) = match draft.choice {
        ThrowOutChoice::PutBack => (
            "Why this row is a real problem the engine should not have thrown out (required)",
            "why (the row returns to review, held until you decide it)",
        ),
        ThrowOutChoice::Confirm => (
            "Why the engine was right to throw this row out (required)",
            "why (the row stays out of the client package)",
        ),
    };
    rsx! {
        div { class: "queue-reason-prompt site-detail-form site-detail-throw-out-form", id: "{DETAIL_FORM_ID}",
            label { class: "rule-modal-label", "{title}" }
            ReasonInput {
                value: draft.reason.clone(),
                placeholder,
                focus: true,
                on_text: move |t: String| on_event.call(DetailEvent::Form(DetailAction::Reason(t))),
                on_commit: move |()| on_event.call(DetailEvent::Commit),
                on_cancel: move |()| on_event.call(DetailEvent::Cancel),
            }
            FormFooter { error: draft.error.clone(), commit_label: draft.choice.label(), on_event }
        }
    }
}

/// The add form: where, what, why, and the code at that line, read-only.
#[component]
fn AddForm(draft: AddDraft, ctx: DetailContext, on_event: Callback<DetailEvent>) -> Element {
    let text = |field: AddField| {
        move |e: FormEvent| on_event.call(DetailEvent::Form(DetailAction::Add(field, e.value())))
    };
    let snippet = match &draft.snippet {
        Snippet::NotLoaded => rsx! {
            p { class: "site-detail-snippet-note", "The code at this line is read when you press Load code." }
        },
        Snippet::Loading => rsx! {
            p { class: "site-detail-snippet-note", role: "status", "Reading the code at that line" }
        },
        Snippet::Loaded(code) => rsx! {
            pre { class: "pane-snippet site-detail-snippet", "{code}" }
        },
        Snippet::Failed(why) => rsx! {
            p { class: "site-detail-snippet-note warn", role: "alert", "{why}" }
        },
    };
    rsx! {
        div { class: "queue-reason-prompt site-detail-form site-detail-add-form", id: "{DETAIL_FORM_ID}",
            label { class: "rule-modal-label", "Add a finding the engine missed" }
            div { class: "site-detail-grid",
                label { "Repo" }
                input { class: "addressee-input", r#type: "text", value: "{draft.repo}", oninput: text(AddField::Repo) }
                label { "File" }
                div { class: "site-detail-line-load",
                    input { class: "addressee-input", r#type: "text", value: "{draft.path}", oninput: text(AddField::Path) }
                    button {
                        class: "btn-edit-sm site-detail-pick-path",
                        title: "Choose the file in a file dialog. It fills the File field.",
                        onclick: {
                            let repo = draft.repo.clone();
                            move |_| {
                                let repo = repo.clone();
                                spawn(async move {
                                    let picked = camerata_ui::platform::current()
                                        .pick_path("Choose the file the finding is in")
                                        .await;
                                    if let Some(picked) = picked {
                                        let path = camerata_ui::platform::path_in_repo(&picked, &repo);
                                        on_event.call(DetailEvent::Form(DetailAction::Add(AddField::Path, path)));
                                    }
                                });
                            }
                        },
                        "Choose file"
                    }
                }
                label { "Line" }
                div { class: "site-detail-line-load",
                    input { class: "addressee-input", r#type: "text", inputmode: "numeric", value: "{draft.line}", oninput: text(AddField::Line) }
                    button {
                        class: "btn-edit-sm",
                        onclick: move |_| on_event.call(DetailEvent::LoadSnippet),
                        "Load code"
                    }
                }
                label { "Rule" }
                input { class: "addressee-input", r#type: "text", list: "site-detail-add-rules", value: "{draft.rule_id}", oninput: text(AddField::RuleId) }
                datalist { id: "site-detail-add-rules",
                    for id in ctx.rule_ids.clone() {
                        option { key: "{id}", value: "{id}" }
                    }
                }
                label { "Kind" }
                select { class: "addressee-input", value: "{draft.kind}", onchange: text(AddField::Kind),
                    option { value: "defect", selected: true, "defect" }
                }
                label { "Severity" }
                select { class: "addressee-input", value: "{draft.severity}", onchange: text(AddField::Severity),
                    for s in camerata_ui_core::edits::SEVERITIES {
                        option { key: "{s}", value: "{s}", selected: draft.severity == s, "{s}" }
                    }
                }
                label { "Headline" }
                input { class: "addressee-input", r#type: "text", value: "{draft.headline}", oninput: text(AddField::Headline) }
                label { "Detail" }
                textarea { class: "addressee-input", rows: "3", value: "{draft.detail}", oninput: text(AddField::Detail), "{draft.detail}" }
                label { "Fix" }
                textarea { class: "addressee-input", rows: "2", value: "{draft.fix}", oninput: text(AddField::Fix), "{draft.fix}" }
            }
            label { class: "rule-modal-label", "The code at that line (read-only)" }
            {snippet}
            label { class: "rule-modal-label", "Why you are adding it (required)" }
            ReasonInput {
                value: draft.reason.clone(),
                placeholder: "why (recorded with the finding)",
                focus: false,
                on_text: move |t: String| on_event.call(DetailEvent::Form(DetailAction::Reason(t))),
                on_commit: move |()| on_event.call(DetailEvent::Commit),
                on_cancel: move |()| on_event.call(DetailEvent::Cancel),
            }
            FormFooter { error: draft.error.clone(), commit_label: "Add", on_event }
        }
    }
}

// ── The controller ────────────────────────────────────────────────────────────────────────

/// The detail's signals and I/O. It is `Copy`: every field is a signal or a callback, so the
/// handlers of a lane capture it freely. A lane makes one with [`use_detail`].
#[derive(Clone, Copy)]
pub(crate) struct DetailCtl {
    api: Signal<ReviewApi>,
    mode: Signal<DetailMode>,
    undo: Signal<Option<DetailUndo>>,
    notice: Signal<Option<DetailNotice>>,
    now_ms: Signal<u64>,
    epoch: std::time::Instant,
    /// Who hears of a write whose answer came after the pane had gone.
    left: LeftBehind,
    /// Something was written: the lane reads the tree and the shell again.
    on_changed: Callback<()>,
    /// The form closed: the lane takes the keyboard back.
    on_closed: Callback<()>,
    /// What the pane drew for the site it shows, kept here so it outlives the pane (#799).
    room: PaneRoom,
    /// The review timer's ear in the lane (#1544): told of every decision the detail writes on
    /// a row and of its undo. `None` for a lane that does not feed the timer.
    on_timed: Option<Callback<DetailTimed>>,
    /// The row the undo bar's decision was written on, with the moment the bar was armed, so its
    /// undo can take the row out of the timer's log.
    timed_undo: Signal<Option<(u64, String)>>,
    /// The rows, by site key, with a form or a stale line that is being saved: a second press
    /// sends nothing.
    sending: Signal<BTreeSet<String>>,
    /// Counts the changes of site, so a form is told from one that looks the same on another row.
    site_no: Signal<u64>,
    /// The forms of checks and answers that were left half filled in.
    half_typed: Signal<HalfTyped>,
}

/// The form a Save was pressed in, to find it again when the answer comes.
struct SavedForm {
    site_no: u64,
    /// Which form of a check it was, if it was one.
    of: Option<FormOf>,
    mode: DetailMode,
}

/// What a write the detail posted tells the review timer: the row, when the write is a decision
/// the timer records (`timing::times_decision`); nothing for an edit, an added finding, an
/// acknowledgement or a put-back.
pub(crate) fn timed_decision(posted: &Posted, row: &SiteRow) -> Option<DetailTimed> {
    match posted.decision() {
        Some(d) if camerata_ui_core::tree::timing::times_decision(&d.state) => {
            Some(DetailTimed::Decided(Box::new(row.clone())))
        }
        _ => None,
    }
}

/// The row whose record the undo of the bar armed at `armed` takes back: the one remembered for
/// that bar, and nothing for any other bar (a later write armed a new one).
pub(crate) fn timed_undone(remembered: Option<&(u64, String)>, armed: u64) -> Option<String> {
    remembered
        .filter(|(at, _)| *at == armed)
        .map(|(_, key)| key.clone())
}

/// What the site detail tells its lane for the review timer (#1544). INTERNAL ONLY.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum DetailTimed {
    /// A decision was written on this row (a merge, or a ruling on a row the engine threw out).
    Decided(Box<SiteRow>),
    /// The decision on the row with this site key was undone.
    Undone(String),
}

/// One controller for the lane that calls this. `on_changed` runs after every write that
/// succeeds, and after a refusal that says the row was out of date (#798); `on_closed` runs when
/// a form closes, so the lane can focus its region again.
pub(crate) fn use_detail(on_changed: Callback<()>, on_closed: Callback<()>) -> DetailCtl {
    let from_context = use_context::<ReviewApi>();
    let left = use_hook(LeftBehind::here);
    let api = use_signal(|| from_context.clone());
    let epoch = use_hook(std::time::Instant::now);
    let mode = use_signal(DetailMode::default);
    let undo = use_signal(|| Option::<DetailUndo>::None);
    let notice = use_signal(|| Option::<DetailNotice>::None);
    let room = use_hook(PaneRoom::new);
    let timed_undo = use_signal(|| Option::<(u64, String)>::None);
    let sending = use_signal(BTreeSet::new);
    let site_no = use_signal(|| 0u64);
    let half_typed = use_signal(HalfTyped::default);
    let mut now_ms = use_signal(|| 0u64);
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
    DetailCtl {
        api,
        mode,
        undo,
        notice,
        now_ms,
        epoch,
        left,
        on_changed,
        on_closed,
        room,
        on_timed: None,
        timed_undo,
        sending,
        site_no,
        half_typed,
    }
}

impl DetailCtl {
    /// The same controller, telling `on_timed` of every decision it writes on a row and of its
    /// undo, for the review timer (#1544).
    pub(crate) fn timed(mut self, on_timed: Callback<DetailTimed>) -> Self {
        self.on_timed = Some(on_timed);
        self
    }

    /// What the pane shows besides the site, as of now.
    pub(crate) fn panel(&self) -> DetailPanel {
        let now = (self.now_ms)();
        DetailPanel {
            mode: self.mode.read().clone(),
            undo: undo_banner(self.undo.read().as_ref(), now),
            notice: self.notice.read().clone(),
            room: Some(self.room),
        }
    }

    /// The pane waits for a field letter (so the lane's keys go to [`Self::chord`] first).
    pub(crate) fn is_picking(&self) -> bool {
        *self.mode.peek() == DetailMode::PickField
    }

    /// A form is open, with what the reviewer has written in it.
    pub(crate) fn is_writing(&self) -> bool {
        self.mode.peek().is_form()
    }

    /// Forget the open form and the notice: another site was focused. A half-filled form of a check
    /// is kept for its row.
    pub(crate) fn reset(&self) {
        let mut mode = self.mode;
        let mut notice = self.notice;
        let mut site_no = self.site_no;
        site_no += 1;
        self.half_typed.clone().write().leave(&mode.peek());
        if *mode.peek() != DetailMode::Viewing {
            mode.set(DetailMode::Viewing);
        }
        if notice.peek().is_some() {
            notice.set(None);
        }
        let mut undo = self.undo;
        let now = self.now();
        if undo
            .peek()
            .as_ref()
            .is_some_and(|u| !keeps_undo_on_site_change(u, now))
        {
            undo.set(None);
        }
    }

    /// `E`, `M`, `A`, `U` or `D` on a focused site.
    pub(crate) fn open(
        &self,
        key: camerata_ui_core::edits::DetailKey,
        row: &SiteRow,
        ctx: &DetailContext,
    ) {
        use camerata_ui_core::edits::DetailKey;
        let action = match key {
            DetailKey::Edit => DetailAction::PickField,
            DetailKey::Merge => DetailAction::BeginMerge,
            DetailKey::Add => DetailAction::BeginAdd,
            DetailKey::Split => DetailAction::BeginSplit,
            DetailKey::Check => DetailAction::BeginCheck,
        };
        self.form(action, row, ctx);
    }

    /// A press while the pane waits for a field letter. `true` when it was the pane's (the lane
    /// ignores it): the letter opens that field's edit, Esc cancels, anything else is ignored.
    pub(crate) fn chord(&self, key: &str, row: &SiteRow, ctx: &DetailContext) -> bool {
        use camerata_ui_core::edits::{chord_press, ChordPress};
        if !self.is_picking() {
            return false;
        }
        match chord_press(key) {
            ChordPress::Field(field) => self.form(DetailAction::BeginEdit(field), row, ctx),
            ChordPress::Cancel => {
                let mut mode = self.mode;
                mode.set(DetailMode::Viewing);
            }
            ChordPress::Ignore => {}
        }
        true
    }

    fn form(&self, action: DetailAction, row: &SiteRow, ctx: &DetailContext) {
        let mut mode = self.mode;
        // `D` on a row a check cannot settle: the words of the button that is off there.
        if action == DetailAction::BeginCheck {
            if let Some(text) = camerata_ui_core::depends_on_check::refused(row) {
                let mut notice = self.notice;
                notice.set(Some(DetailNotice { warn: true, text }));
                return;
            }
        }
        let next = reduce(mode.peek().clone(), &action, row, ctx);
        let mut half_typed = self.half_typed;
        let (next, back_again) = half_typed.write().turn(&mode.peek(), next, &action, row);
        let opened_snippet = matches!(&next, DetailMode::Add(_));
        mode.set(next);
        let mut notice = self.notice;
        if action.opens_a_form() {
            notice.set(back_again.then(|| DetailNotice {
                warn: false,
                text: BACK_AGAIN.to_string(),
            }));
        }
        if opened_snippet && matches!(action, DetailAction::BeginAdd) {
            self.load_snippet();
        }
    }

    /// Handle one event from the view (the ones that are the detail's own).
    pub(crate) fn handle(
        &self,
        event: DetailEvent,
        row: &SiteRow,
        ctx: &DetailContext,
        run_id: &str,
    ) {
        match event {
            DetailEvent::Form(action) => self.form(action, row, ctx),
            DetailEvent::Cancel => {
                let mut mode = self.mode;
                let mut half_typed = self.half_typed;
                half_typed.write().cancel();
                mode.set(DetailMode::Viewing);
                self.on_closed.call(());
            }
            DetailEvent::Commit => self.commit(row, ctx, run_id),
            DetailEvent::StaleEdit(id, action) => self.stale_edit(row, &id, action),
            DetailEvent::StaleDecision(action) => self.stale_decision(row, action, run_id),
            DetailEvent::Check(step) => self.check_step(row, step),
            DetailEvent::Undo => self.undo_now(),
            DetailEvent::LoadSnippet => self.load_snippet(),
            DetailEvent::Decide(_)
            | DetailEvent::Tick
            | DetailEvent::OpenCode
            | DetailEvent::OpenStack
            | DetailEvent::TickCarried(_)
            | DetailEvent::BackToUnresolved
            | DetailEvent::DebtNow(_)
            | DetailEvent::OfGroup(_)
            | DetailEvent::GoTo(..) => {}
        }
    }

    fn now(&self) -> u64 {
        crate::cockpit::undo_clock::now_ms(self.epoch)
    }

    fn commit(&self, row: &SiteRow, ctx: &DetailContext, run_id: &str) {
        let mut mode = self.mode;
        let current = mode.peek().clone();
        let write = match commit(&current, row, ctx, run_id) {
            Ok(write) => write,
            Err(message) => {
                mode.set(current.with_error(message));
                return;
            }
        };
        let this = *self;
        if !this.begins(&row.site_key) {
            return;
        }
        let before = row.clone();
        let place = format!("{}:{}", row.path, row.line);
        let writes = self.api.peek().writes.clone();
        let sent = write.clone();
        let saved = SavedForm {
            site_no: *this.site_no.peek(),
            of: FormOf::of(&current, row),
            mode: current.clone(),
        };
        let about = place.clone();
        let here = move |answer: Result<Posted, String>| {
            this.ended(&before.site_key);
            match answer {
                Ok(posted) => {
                    let mut outcome = after_write(&write, &posted);
                    // A merge over a stale decision replaces it (#798): the bar says so.
                    if let (Some(d), Some((_, message))) =
                        (posted.decision(), outcome.undo.as_mut())
                    {
                        if let Some(note) =
                            camerata_ui_core::edits::replaces::recorded_note(Some(&before), d)
                        {
                            *message = format!("{message} {note}");
                        }
                    }
                    let mut mode = this.mode;
                    let mut undo = this.undo;
                    let mut notice = this.notice;
                    let still_open = this.still_open(&saved);
                    if let Some(of) = &saved.of {
                        let mut half_typed = this.half_typed;
                        half_typed.write().saved(of, &saved.mode);
                        if still_open {
                            half_typed.write().cancel();
                        }
                    }
                    if still_open {
                        mode.set(DetailMode::Viewing);
                    }
                    let stamped = outcome.stamp(this.now());
                    this.time_decision(&posted, &before, stamped.as_ref());
                    undo.set(stamped);
                    notice.set(outcome.notice);
                    this.on_changed.call(());
                    // The keyboard stays in a form that was opened meanwhile.
                    if !this.is_writing() {
                        this.on_closed.call(());
                    }
                }
                Err(message) => {
                    // The row's stale decision changed since it was read (a merge over it): the
                    // lane reads the row again so the next try sends what it is now (#798).
                    // A check may have been answered or taken back elsewhere meanwhile.
                    if camerata_ui_core::edits::replaces::read_again_after(&message)
                        || matches!(write, DetailWrite::Check(_) | DetailWrite::Answer(_))
                    {
                        this.on_changed.call(());
                    }
                    if this.still_open(&saved) {
                        let mut mode = this.mode;
                        mode.set(saved.mode.clone().with_error(message));
                    } else {
                        // Another row, or another form: a line in this pane can be out of sight
                        // and goes with the row, so it is said over the whole page.
                        this.left.hear(&about, Err(message));
                    }
                }
            }
        };
        let gone = move |answer: Result<Posted, String>| this.left.hear(&place, answer.map(|_| ()));
        run_to_the_end(async move { run_write(&*writes, sent).await }, here, gone);
    }

    /// Whether the form that was saved is still the open one: the same site and the same texts.
    /// What was typed since is not lost, and neither is the form of another row. A check's form that
    /// was left and opened again is the same one too.
    fn still_open(&self, saved: &SavedForm) -> bool {
        let again = || saved.of.is_some() && self.half_typed.peek().open_one() == saved.of.as_ref();
        same_texts(&self.mode.peek(), &saved.mode)
            && (*self.site_no.peek() == saved.site_no || again())
    }

    /// `false` while the last form or stale line of the row is still being saved.
    fn begins(&self, key: &str) -> bool {
        let mut sending = self.sending;
        let first = sending.write().insert(key.to_string());
        first
    }

    fn ended(&self, key: &str) {
        let mut sending = self.sending;
        sending.write().remove(key);
    }

    fn stale_edit(&self, row: &SiteRow, edit_id: &str, action: LineAction) {
        let id = edit_id.to_string();
        let writes = self.api.peek().writes.clone();
        self.run_line(row, "The earlier edit", false, async move {
            match action {
                LineAction::Reapply => reapply_stale_edit(&*writes, &id).await,
                LineAction::Discard => discard_stale_edit(&*writes, &id).await,
            }
        });
    }

    fn check_step(&self, row: &SiteRow, step: CheckStep) {
        let place = format!("{}:{}", row.path, row.line);
        let of = row.clone();
        let writes = self.api.peek().writes.clone();
        self.run_line(row, &place, true, async move {
            row_check::run_step(&*writes, &of, step).await
        });
    }

    fn stale_decision(&self, row: &SiteRow, action: LineAction, run_id: &str) {
        let place = format!("{}:{}", row.path, row.line);
        let of = row;
        let row = row.clone();
        let run = run_id.to_string();
        let writes = self.api.peek().writes.clone();
        self.run_line(of, &place, false, async move {
            match action {
                LineAction::Reapply => reapply_stale_decision(&*writes, &row, &run).await,
                LineAction::Discard => discard_stale_decision(&*writes, &row).await,
            }
        });
    }

    fn run_line(
        &self,
        row: &SiteRow,
        place: &str,
        of_check: bool,
        write: impl std::future::Future<Output = Result<Outcome, String>> + 'static,
    ) {
        let this = *self;
        let key = row.site_key.clone();
        if !this.begins(&key) {
            return;
        }
        let place = place.to_string();
        run_to_the_end(
            write,
            move |answer| {
                this.ended(&key);
                let failed = answer.is_err();
                this.finish(answer);
                if of_check && failed {
                    // It can have stopped half way: the row says so, and what is left to do.
                    this.on_changed.call(());
                } else if of_check && !this.is_writing() {
                    // The button that was pressed is gone, so the table gets the keyboard.
                    this.on_closed.call(());
                }
            },
            move |answer| this.left.hear(&place, answer.map(|_| ())),
        );
    }

    /// Show the outcome of a stale line's Reapply or Discard, and have the lane read again.
    fn finish(&self, result: Result<Outcome, String>) {
        let mut undo = self.undo;
        let mut notice = self.notice;
        match result {
            Ok(outcome) => {
                undo.set(outcome.stamp(self.now()));
                notice.set(outcome.notice);
                self.on_changed.call(());
            }
            Err(message) => {
                // A Reapply of a stale decision that another tab decided or discarded meanwhile:
                // the lane reads the row again, so the stale line it showed goes (#798).
                if camerata_ui_core::edits::replaces::read_again_after(&message) {
                    self.on_changed.call(());
                }
                notice.set(Some(DetailNotice {
                    warn: true,
                    text: message,
                }));
            }
        }
    }

    pub(crate) fn undo_now(&self) {
        let mut undo = self.undo;
        let Some(entry) = undo.peek().clone() else {
            return;
        };
        // A spent bar's button is disabled; a press that raced the window's close does nothing.
        if entry.seconds_left(self.now()).is_none() {
            return;
        }
        // The bar stays, spent, instead of going at once: a double click on Undo edit would
        // otherwise land on whatever moves up under it. Its words say "Undone." only once the
        // write has succeeded.
        let mut spent = entry.clone();
        spent.spend();
        undo.set(Some(spent));
        let armed = entry.armed_at_ms;
        let this = *self;
        let writes = self.api.peek().writes.clone();
        let of_check = matches!(entry.action, UndoAction::Checks(_));
        let write = async move {
            match entry.action {
                UndoAction::DiscardEdit(id) => {
                    let done = writes.discard_edit(&id).await;
                    done.map(|_| ()).map_err(|e| e.message)
                }
                UndoAction::RevokeDecision(id) => {
                    let done = writes.revoke_decision(&id).await;
                    done.map(|_| ()).map_err(|e| match e.unanswered {
                        true => e.message,
                        false => camerata_ui_core::decisions::undo_refused(&e.message),
                    })
                }
                UndoAction::Checks(req) => {
                    let done = writes.undo_checks(req).await;
                    done.map(|_| ()).map_err(|e| e.message)
                }
            }
        };
        let here = move |result: Result<(), String>| {
            match result {
                Ok(()) => {
                    this.time_undo(armed);
                    // Only if the bar is still this one (the pane may have moved on).
                    let mut undo = this.undo;
                    let current = undo.peek().clone();
                    if let Some(mut cur) = current.filter(|u| u.used && u.armed_at_ms == armed) {
                        cur.mark_undone();
                        undo.set(Some(cur));
                    }
                    this.on_changed.call(());
                }
                Err(text) => {
                    let mut notice = this.notice;
                    notice.set(Some(DetailNotice { warn: true, text }));
                    if of_check {
                        // As for the steps of a check: the row says what is left to undo.
                        this.on_changed.call(());
                    }
                }
            }
        };
        run_to_the_end(write, here, move |answer| this.left.hear("Undo", answer));
    }

    /// Tell the timer of a decision just written on `row`, and remember the row for its undo bar
    /// (`bar`). Any other write leaves no row to take back.
    fn time_decision(&self, posted: &Posted, row: &SiteRow, bar: Option<&DetailUndo>) {
        let mut timed_undo = self.timed_undo;
        let Some(on_timed) = self.on_timed else {
            return;
        };
        let timed = timed_decision(posted, row);
        let next = timed
            .as_ref()
            .and(bar)
            .map(|b| (b.armed_at_ms, row.site_key.clone()));
        if let Some(event) = timed {
            on_timed.call(event);
        }
        if *timed_undo.peek() != next {
            timed_undo.set(next);
        }
    }

    /// The undo of the bar armed at `armed` went through: its row is no longer reviewed.
    fn time_undo(&self, armed: u64) {
        let mut timed_undo = self.timed_undo;
        let Some(on_timed) = self.on_timed else {
            return;
        };
        let undone = timed_undone(timed_undo.peek().as_ref(), armed);
        if let Some(key) = undone {
            timed_undo.set(None);
            on_timed.call(DetailTimed::Undone(key));
        }
    }

    /// Read the code at the add form's line, for its read-only snippet.
    fn load_snippet(&self) {
        let mut mode = self.mode;
        let DetailMode::Add(draft) = mode.peek().clone() else {
            return;
        };
        let Some(line) = draft.line_number() else {
            let mut next = draft;
            next.snippet = Snippet::Failed("Give a line number first.".to_string());
            mode.set(DetailMode::Add(next));
            return;
        };
        let (repo, path) = (draft.repo.trim().to_string(), draft.path.trim().to_string());
        let mut loading = draft;
        loading.snippet = Snippet::Loading;
        mode.set(DetailMode::Add(loading));
        let this = *self;
        spawn(async move {
            let reads = this.api.peek().reads.clone();
            let found = reads.source_window(&repo, &path, line).await;
            let snippet = match found {
                Ok(w) => snippet_at_line(w.start_line, &w.lines, line).map_or_else(
                    || {
                        Snippet::Failed(
                            "That line is blank or past the end of the file.".to_string(),
                        )
                    },
                    Snippet::Loaded,
                ),
                Err(e) => Snippet::Failed(e.message),
            };
            let mut mode = this.mode;
            // The reviewer may have moved on: only the form that asked takes the answer.
            let still_there = matches!(
                mode.peek().clone(),
                DetailMode::Add(d) if d.repo.trim() == repo && d.path.trim() == path && d.line_number() == Some(line)
            );
            if still_there {
                let shown = mode.peek().clone();
                if let DetailMode::Add(mut d) = shown {
                    d.snippet = snippet;
                    mode.set(DetailMode::Add(d));
                }
            }
        });
    }
}

// ── The writes, as plain async functions (tested without a runtime) ───────────────────────

/// Post a site ruling from a key or a button. A ruling the server would refuse on a thrown-out
/// row is refused here in words, and nothing is posted. `row` is the site when the lane has it
/// loaded; without it the server's own refusal stands as the backstop. Answers the record and,
/// when it replaced a stale decision (#798), the sentence the lane's bar adds.
pub(crate) async fn post_ruling(
    writes: &dyn ReviewWrites,
    row: Option<&SiteRow>,
    key: &str,
    state: TriageState,
    reason: &str,
    run_id: &str,
) -> Result<(Decision, Option<String>), String> {
    let req = match row {
        Some(row) => camerata_ui_core::edits::ruling_request(row, state, reason, run_id)?,
        None => {
            let decision = camerata_ui_core::tree::batch::decision_state_for(state)
                .ok_or_else(|| "That is not a ruling.".to_string())?;
            // The lane never loaded the row, so it shows none of its decisions: when it has one the
            // server says so and nothing is written over.
            let seen = camerata_api_types::decisions::SeenMember::undecided(key, false);
            camerata_ui_core::tree::batch::site_decision_request(&seen, decision, reason, run_id)
        }
    };
    let done = writes.post_decision(req).await.map_err(|e| e.message)?;
    let note = camerata_ui_core::edits::replaces::recorded_note(row, &done.decision);
    Ok((done.decision, note))
}

/// What a run of site rulings made one after another did (the stacked view's checked cards).
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct RulingsDone {
    /// The last record written, with the note its bar adds: the one the undo bar revokes.
    pub last: Option<(Decision, Option<String>)>,
    /// How many rows were decided.
    pub decided: usize,
    /// The site keys of the rows decided, in order (the review timer records them, #1544).
    pub decided_keys: Vec<String>,
    /// How many of them replaced a stale decision (#798).
    pub replaced: usize,
    /// The refusals, in the server's words.
    pub refused: Vec<String>,
}

impl RulingsDone {
    /// What the toast says once every row is in, when any replaced an earlier decision:
    /// `3 rows confirmed. 2 of them replace an earlier decision.`
    pub(crate) fn replaced_toast(&self, state: TriageState) -> Option<String> {
        let tail = camerata_ui_core::edits::replaces::replaced_count_sentence(self.replaced)?;
        let head = camerata_ui_core::tree::batch::TreeUndo::for_batch("", self.decided, state, 0);
        Some(format!("{} {tail}", head.message))
    }

    /// Whether a refusal says a row was out of date (#798), so the lane must read its rows again
    /// even when nothing was decided.
    pub(crate) fn reads_again(&self) -> bool {
        self.refused
            .iter()
            .any(|m| camerata_ui_core::edits::replaces::read_again_after(m))
    }
}

/// Post one site ruling per row, in order, and tally what they did. A refused row does not stop
/// the others.
pub(crate) async fn post_rulings(
    writes: &dyn ReviewWrites,
    rows: &[(Option<SiteRow>, String)],
    state: TriageState,
    reason: &str,
    run_id: &str,
) -> RulingsDone {
    let mut done = RulingsDone::default();
    for (row, key) in rows {
        match post_ruling(writes, row.as_ref(), key, state, reason, run_id).await {
            Ok((decision, note)) => {
                done.decided += 1;
                done.decided_keys.push(key.clone());
                if decision.replaces.is_some() {
                    done.replaced += 1;
                }
                done.last = Some((decision, note));
            }
            Err(message) => done.refused.push(message),
        }
    }
    done
}

/// What a posted write answered.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Posted {
    Edit(Edit),
    Decision(Decision),
    Check(Box<CheckRecorded>),
    Answer(AnswerRecorded),
    Added(FindingAdded),
    Acked,
}

impl Posted {
    /// The decision it wrote on the row, if it wrote one.
    fn decision(&self) -> Option<&Decision> {
        match self {
            Self::Decision(d) => Some(d),
            Self::Check(c) => Some(&c.recorded.decision),
            Self::Edit(_) | Self::Answer(_) | Self::Added(_) | Self::Acked => None,
        }
    }
}

/// Post `write`. A refusal comes back in the server's words.
pub(crate) async fn run_write(
    writes: &dyn ReviewWrites,
    write: DetailWrite,
) -> Result<Posted, String> {
    match write {
        DetailWrite::Edit { req, .. } => writes
            .post_edit(req)
            .await
            .map(|r| Posted::Edit(r.edit))
            .map_err(|e| e.message),
        DetailWrite::Decision { req, .. } => writes
            .post_decision(req)
            .await
            .map(|r| Posted::Decision(r.decision))
            .map_err(|e| e.message),
        DetailWrite::Check(check) => writes
            .post_check(check.req)
            .await
            .map(|done| Posted::Check(Box::new(done)))
            .map_err(check_form::not_saved),
        DetailWrite::Answer(answer) => writes
            .answer_check(answer.req)
            .await
            .map(Posted::Answer)
            .map_err(check_form::not_saved),
        DetailWrite::Add(req) => writes
            .add_finding(req)
            .await
            .map(Posted::Added)
            .map_err(|e| e.message),
        DetailWrite::Ack { decision_id, req } => writes
            .client_ack(&decision_id, req)
            .await
            .map(|_| Posted::Acked)
            .map_err(|e| e.message),
    }
}

/// What the pane shows after a write: an undo bar and/or a notice.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Outcome {
    pub undo: Option<(UndoAction, String)>,
    pub notice: Option<DetailNotice>,
}

impl Outcome {
    pub(crate) fn stamp(&self, now_ms: u64) -> Option<DetailUndo> {
        self.undo
            .clone()
            .map(|(action, message)| DetailUndo::new(action, message, now_ms))
    }
}

/// The undo bar and the notice a posted write leaves.
pub(crate) fn after_write(write: &DetailWrite, posted: &Posted) -> Outcome {
    match (write, posted) {
        (DetailWrite::Edit { done, .. }, Posted::Edit(edit)) => Outcome {
            undo: Some((UndoAction::DiscardEdit(edit.id.clone()), done.clone())),
            notice: None,
        },
        (DetailWrite::Decision { done, .. }, Posted::Decision(d)) => Outcome {
            undo: Some((UndoAction::RevokeDecision(d.id.clone()), done.clone())),
            notice: None,
        },
        (DetailWrite::Check(check), Posted::Check(posted)) => Outcome {
            undo: Some((
                UndoAction::Checks(ChecksReq {
                    checks: posted.checks.clone(),
                    answer: false,
                }),
                check.done.clone(),
            )),
            notice: None,
        },
        (DetailWrite::Answer(answer), Posted::Answer(posted)) => Outcome {
            undo: Some((
                UndoAction::Checks(ChecksReq {
                    checks: posted.checks.clone(),
                    answer: true,
                }),
                answer.done.clone(),
            )),
            notice: None,
        },
        (DetailWrite::Add(_), Posted::Added(done)) => {
            let outcome = added_outcome(done);
            Outcome {
                undo: None,
                notice: Some(DetailNotice {
                    warn: matches!(outcome, AddedOutcome::Held(_)),
                    text: added_message(&outcome),
                }),
            }
        }
        (DetailWrite::Ack { .. }, Posted::Acked) => Outcome {
            undo: None,
            notice: Some(DetailNotice {
                warn: false,
                text: "The client's acknowledgement is recorded.".to_string(),
            }),
        },
        _ => Outcome {
            undo: None,
            notice: None,
        },
    }
}

/// Reapply a stale edit: a new edit with the site's current fingerprint. Undo discards the new
/// edit.
pub(crate) async fn reapply_stale_edit(
    writes: &dyn ReviewWrites,
    edit_id: &str,
) -> Result<Outcome, String> {
    let done = writes.reapply_edit(edit_id).await.map_err(|e| e.message)?;
    Ok(Outcome {
        undo: Some((
            UndoAction::DiscardEdit(done.edit.id),
            "Edit reapplied.".to_string(),
        )),
        notice: None,
    })
}

/// Discard a stale edit. It stays in the history and never applies.
pub(crate) async fn discard_stale_edit(
    writes: &dyn ReviewWrites,
    edit_id: &str,
) -> Result<Outcome, String> {
    writes.discard_edit(edit_id).await.map_err(|e| e.message)?;
    Ok(Outcome {
        undo: None,
        notice: Some(DetailNotice {
            warn: false,
            text: "Stale edit discarded. The field keeps the engine's text.".to_string(),
        }),
    })
}

/// Reapply a stale decision: a new record with the same state and reason, on the row's own key.
/// Nothing applies until the reviewer asks for it.
pub(crate) async fn reapply_stale_decision(
    writes: &dyn ReviewWrites,
    row: &SiteRow,
    run_id: &str,
) -> Result<Outcome, String> {
    if let Some(check) = &row.stale_check {
        return row_check::use_again(writes, row, &check.id, run_id).await;
    }
    let req = reapply_decision_request(row, run_id).ok_or_else(|| {
        "A stale merge cannot be carried over: its target belongs to the earlier run. Discard it and merge again.".to_string()
    })?;
    let done = writes.post_decision(req).await.map_err(|e| e.message)?;
    Ok(Outcome {
        undo: Some((
            UndoAction::RevokeDecision(done.decision.id),
            reapply_done_message(row),
        )),
        notice: None,
    })
}

/// Discard a stale decision: the old record is revoked and the row stays Unresolved.
pub(crate) async fn discard_stale_decision(
    writes: &dyn ReviewWrites,
    row: &SiteRow,
) -> Result<Outcome, String> {
    let stale = row
        .stale_decision
        .as_ref()
        .ok_or_else(|| "This row has no stale decision.".to_string())?;
    writes
        .revoke_decision(&stale.id)
        .await
        .map_err(|e| e.message)?;
    Ok(Outcome {
        undo: None,
        notice: Some(DetailNotice {
            warn: false,
            text: "Stale decision discarded. The row stays Unresolved.".to_string(),
        }),
    })
}

pub(crate) mod check_form;
pub(crate) mod code_bridge;
pub(crate) mod row_check;
pub(crate) mod undo_slot;

#[cfg(test)]
mod tests;

#[cfg(test)]
mod anchor_tests;
