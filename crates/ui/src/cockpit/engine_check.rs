//! The Engine Check lane (review UI spec section 7; design A2b, A9 and A10).
//!
//! The architect's own quality control of the engine, internal only: one card per sampled row,
//! one question, Yes or No, and a No opens the correction in place. Two layers, as every lane:
//!
//! - [`EngineScreen`] and the views under it are props-only. Every judgment they draw (what a
//!   card stands in, the header sentences, the honest label on each rate, which keys are armed)
//!   comes from `camerata_ui_core::engine_check`; they choose words and pixels.
//! - [`EngineHost`] owns the signals and the I/O: it reads the lane through `ReviewApi`, posts
//!   the correction (a decision or an edit) and then the verdict that names it, and takes an
//!   export-panel door to a card through the shell's `DoorRequest`.
//!
//! A rate here is the error rate "among reported findings" and the thrown-out rate is "real
//! problems among thrown-out findings" (design A10 item 6). The word that claims the check sees
//! what the engine missed appears nowhere in this file (a test scans for it).

use crate::cockpit::long_text::{LongText, RuleWords};
use camerata_api_types::edits::EditField;
use camerata_api_types::review_view::{
    EngineCheckCard, EngineCheckError, EngineCheckLane, SampleStratum,
};
use camerata_ui::review_io::ReviewApi;
use camerata_ui_core::decide_now::{MayDecide, NEXT_CARD_JUST_CAME};
use camerata_ui_core::engine_check::{
    all_verdicts_in, allocation_note, card_for_door, card_position, card_state, card_state_text,
    collapsed_text, confirm_offered, correction_lines, correction_ref, correction_request,
    duplicate_text, engine_command, engine_keys_armed, error_digit, error_label, escalation_text,
    field_label, flags_text, keys_hint, keys_hint_texts, merge_targets, no_request, outlier_text,
    placed_text, question, rate_lines, sample_line, stage1_text, stratum_label, verdicts_line,
    yes_request, CardState, Correction, CorrectionKind, EngineCommand, KeyPhase, LaneState, Phase,
    NO_CARDS, OFF_TEXT, SEVERITIES, SUBTITLE, TEXT_FIELDS,
};
use camerata_ui_core::settings_place::SettingsPlace;
use camerata_ui_core::tree::export::Door;
use camerata_ui_core::tree::shell::{lane_for_key, Lane};
use camerata_ui_core::tree::{
    dom_token, file_line, kind_tag_of, marker_chips, severity_badge, severity_label,
};
use camerata_ui_core::triage::{FocusMove, KeyMods, PaneFocus};
use dioxus::prelude::*;

use super::decide_guard::{is_held_to_decide, use_decide_guard};
use super::scan::kind_chip_parts;
use super::tree::{DoorRequest, SharedReads, ShellRefresh};

/// The DOM id of the lane's focusable region. Tabbing into it arms the keys.
pub(crate) const ENGINE_REGION_ID: &str = "camerata-engine-region";

/// How the lane stands (spec section 7, "States").
#[derive(Clone, PartialEq, Debug)]
pub(crate) enum EngineStatus {
    Loading,
    /// The request failed, with the server's reason. A lane that had loaded stays.
    Failed(String),
    Ready,
}

// ── The screen ────────────────────────────────────────────────────────────────────────────

/// The whole Engine Check lane.
#[component]
pub(crate) fn EngineScreen(
    lane: Option<EngineCheckLane>,
    status: EngineStatus,
    state: LaneState,
    focus: PaneFocus,
    /// The rows a merge correction can point at: `(site key, label)`.
    #[props(default)]
    merge_options: Vec<(String, String)>,
    #[props(default)] on_key: Callback<(String, KeyMods)>,
    #[props(default)] on_focus: Callback<PaneFocus>,
    #[props(default)] on_prev: Callback<()>,
    #[props(default)] on_next: Callback<()>,
    #[props(default)] on_yes: Callback<()>,
    #[props(default)] on_no: Callback<()>,
    #[props(default)] on_pick: Callback<EngineCheckError>,
    #[props(default)] on_correct: Callback<()>,
    #[props(default)] on_confirm: Callback<()>,
    #[props(default)] on_field: Callback<EditField>,
    #[props(default)] on_value: Callback<String>,
    #[props(default)] on_reason: Callback<String>,
    #[props(default)] on_commit: Callback<()>,
    #[props(default)] on_cancel: Callback<()>,
    #[props(default)] on_settings: Callback<()>,
    #[props(default)] on_retry: Callback<()>,
) -> Element {
    let armed = engine_keys_armed(focus);
    let phase = KeyPhase::from(&state.phase);
    let card: Option<EngineCheckCard> =
        lane.as_ref().and_then(|l| l.cards.get(state.card)).cloned();
    let count = lane.as_ref().map_or(0, |l| l.cards.len());
    rsx! {
        div { class: "engine-lane",
            if let EngineStatus::Failed(message) = &status {
                div { class: "review-banner", role: "alert",
                    span { class: "review-banner-msg", RuleWords { text: message.clone() } }
                    button { class: "btn-edit-sm", onclick: move |_| on_retry.call(()), "Retry" }
                }
            }
            if status == EngineStatus::Loading && lane.is_none() {
                p { class: "review-loading", "Loading the Engine Check" }
                div { class: "tree-skel",
                    for n in 0..5 {
                        div { key: "{n}", class: "tree-skel-row" }
                    }
                }
            }
            if let Some(l) = lane.as_ref() {
                EngineHead { lane: l.clone(), on_settings }
                if l.off {
                    div { class: "engine-off",
                        p { class: "pane-empty", "{OFF_TEXT}" }
                        button { class: "btn-edit-sm", onclick: move |_| on_settings.call(()), "Open Settings" }
                    }
                } else if count == 0 {
                    p { class: "pane-empty", "{NO_CARDS}" }
                }
            }
            if let Some(card) = card {
                div {
                    class: "engine-region",
                    id: "{ENGINE_REGION_ID}",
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
                        let command = engine_command(focus, &key, mods, phase);
                        if command.is_some() {
                            e.prevent_default();
                            e.stop_propagation();
                        }
                        // A key held down answers one card, not every card that comes up.
                        if is_held_to_decide(&e, command.is_some_and(|c| c.decides())) {
                            return;
                        }
                        on_key.call((key, mods));
                    },
                    EngineCardView {
                        card,
                        index: state.card,
                        count,
                        state,
                        merge_options,
                        on_prev,
                        on_next,
                        on_yes,
                        on_no,
                        on_pick,
                        on_correct,
                        on_confirm,
                        on_field,
                        on_value,
                        on_reason,
                        on_commit,
                        on_cancel,
                    }
                }
                super::keys_hint::KeysHint { armed, text: keys_hint(armed, phase), texts: keys_hint_texts() }
            }
        }
    }
}

// ── The head ──────────────────────────────────────────────────────────────────────────────

/// The title, the sample sentence, the allocation and the rates.
#[component]
fn EngineHead(lane: EngineCheckLane, on_settings: Callback<()>) -> Element {
    let lines = rate_lines(&lane);
    let done = all_verdicts_in(&lane);
    rsx! {
        div { class: "engine-head",
            div { class: "engine-title",
                h3 { class: "node-title", "Engine Check" }
                span { class: "mark-qc", title: "Quality control of the engine", "QC" }
                span { class: "engine-sub", "{SUBTITLE}" }
            }
            if !lane.off {
                p { class: "engine-sample",
                    "{sample_line(&lane)}"
                    if let Some(note) = allocation_note(&lane) {
                        span { class: "engine-note", " \u{b7} {note}" }
                    }
                }
                p { class: "engine-alloc",
                    for (i, a) in lane.allocation.iter().filter(|a| a.drawn > 0).enumerate() {
                        span { key: "{a.category}", class: "engine-cat", title: "{camerata_ui_core::engine_check::category_tip(a)}",
                            if i > 0 { "\u{b7} " }
                            "{a.category} {a.drawn}"
                            if a.verdicts > 0 && (done || a.indicative_only) {
                                span { class: "engine-cat-rate",
                                    " ({camerata_ui_core::engine_check::rate_text(a.rate_percent, a.margin_percent, a.indicative_only)})"
                                }
                            }
                        }
                    }
                }
                p { class: "engine-rates",
                    span { class: "engine-progress", "{verdicts_line(&lane)}" }
                    for line in lines {
                        span { key: "{line.label}", class: "engine-rate",
                            " \u{b7} {line.label}: {line.text}"
                        }
                    }
                }
                if done {
                    p { class: "engine-done",
                        span { class: "engine-done-msg", "All verdicts are in." }
                        button {
                            class: "btn-edit-sm",
                            disabled: true,
                            title: "Operator only, never in a client export. The report has no download in this build yet.",
                            "Engine Check report (operator only)"
                        }
                    }
                }
            }
        }
    }
}

// ── One card ──────────────────────────────────────────────────────────────────────────────

/// One card: the question, the two panels and whatever step of the flow is open under them.
#[component]
fn EngineCardView(
    card: EngineCheckCard,
    index: usize,
    count: usize,
    state: LaneState,
    merge_options: Vec<(String, String)>,
    on_prev: Callback<()>,
    on_next: Callback<()>,
    on_yes: Callback<()>,
    on_no: Callback<()>,
    on_pick: Callback<EngineCheckError>,
    on_correct: Callback<()>,
    on_confirm: Callback<()>,
    on_field: Callback<EditField>,
    on_value: Callback<String>,
    on_reason: Callback<String>,
    on_commit: Callback<()>,
    on_cancel: Callback<()>,
) -> Element {
    let card_status = card_state(&card);
    let status_text = card_state_text(&card_status);
    let token = dom_token(&card.site.site_key);
    // "Correct it" is offered while a No still has nothing behind it.
    let correctable = matches!(
        card_status,
        CardState::Held { .. } | CardState::HeldThrownOut { .. } | CardState::ThrownOut
    );
    // A thrown-out row has two ways out: put it back (the correction) or confirm the throw-out.
    let confirmable = confirm_offered(&card_status);
    let corrected = matches!(card_status, CardState::Corrected { .. });
    let confirmed = matches!(card_status, CardState::ThrownOutConfirmed { .. });
    let (state_class, state_chip) = match &card_status {
        CardState::Pending => ("engine-state pending", None),
        CardState::Yes => ("engine-state yes", Some(("mark-edited", "\u{2713} yes"))),
        CardState::Held { .. } => (
            "engine-state held",
            Some(("mark-held", "\u{1f512} held from export until corrected")),
        ),
        CardState::HeldThrownOut { .. } => (
            "engine-state held",
            Some((
                "mark-held",
                "\u{1f512} held from export until put back or confirmed",
            )),
        ),
        CardState::ThrownOut => ("engine-state held", Some(("mark-held", "still thrown out"))),
        CardState::ThrownOutConfirmed { .. } => (
            "engine-state corrected",
            Some(("mark-edited", "\u{2713} throw-out confirmed")),
        ),
        CardState::Restored => (
            "engine-state held",
            Some(("mark-held", "\u{1f512} put back, held until you decide it")),
        ),
        CardState::Corrected { .. } => (
            "engine-state corrected",
            Some(("mark-edited", "\u{2713} corrected")),
        ),
        CardState::CorrectedHeld { .. } => (
            "engine-state held",
            Some(("mark-held", "\u{1f512} corrected, held until you decide it")),
        ),
    };
    let summary_lines = correction_lines(&card);
    let edited_chips: Vec<_> = marker_chips(&card.site)
        .into_iter()
        .filter(|c| c.class == "mark-edited")
        .collect();
    let thrown_out = card.stratum == SampleStratum::ThrownOut;
    let q = question(&card);
    let site = &card.site;
    let (kind_class, kind_label, kind_tip) = kind_chip_parts(kind_tag_of(site));
    let working = state.busy;
    rsx! {
        div { class: "engine-card", id: "engine-card-{token}", "data-card": "{token}",
            div { class: "engine-card-nav",
                span { class: "engine-card-pos", "{card_position(index, count)}" }
                if let Some(label) = stratum_label(card.stratum) {
                    span { class: "mark-qc", "{label}" }
                }
                span { class: "engine-card-keys",
                    button {
                        class: "btn-edit-sm",
                        disabled: index == 0 || working,
                        onclick: move |_| on_prev.call(()),
                        "Prev"
                    }
                    button {
                        class: "btn-edit-sm",
                        disabled: index + 1 >= count || working,
                        onclick: move |_| on_next.call(()),
                        "Next"
                    }
                }
            }
            div { class: "engine-question",
                span { class: "engine-q", "{q}" }
                // A settled card has nothing left to answer.
                if !confirmed {
                    span { class: "engine-answers",
                        button {
                            class: "btn-run engine-yes",
                            "data-control": ENGINE_YES,
                            "data-one-click": "true",
                            disabled: working,
                            title: "Press Y while the card has focus",
                            onclick: move |_| on_yes.call(()),
                            "Yes (Y)"
                        }
                        button {
                            class: "btn-edit-sm engine-no",
                            "data-control": ENGINE_NO,
                            "data-one-click": "true",
                            disabled: working,
                            title: "Press N while the card has focus",
                            onclick: move |_| on_no.call(()),
                            "No (N)"
                        }
                    }
                }
            }
            div { class: "{state_class}",
                if let Some((chip, label)) = state_chip {
                    span { class: "{chip}", "{label}" }
                }
                span { class: "engine-state-text", "{status_text}" }
                if correctable && state.phase == Phase::Viewing {
                    button {
                        class: "btn-edit-sm engine-correct",
                        onclick: move |_| on_correct.call(()),
                        if thrown_out { "Put it back into review" } else { "Correct it" }
                    }
                }
                if confirmable && state.phase == Phase::Viewing {
                    button {
                        class: "btn-edit-sm engine-confirm",
                        title: "The engine was right to throw this row out. It stays out of the client package and the export is no longer held on its account. A reason is required.",
                        onclick: move |_| on_confirm.call(()),
                        "Confirm thrown out"
                    }
                }
            }
            if corrected || confirmed {
                div { class: "engine-fix-summary",
                    for line in summary_lines {
                        span { key: "{line}", class: "engine-fix-line", LongText { text: line.clone() } }
                    }
                    for chip in edited_chips {
                        span { key: "{chip.class}", class: "{chip.class}", title: "{chip.tip}", "{chip.label}" }
                    }
                }
            }
            if let Some(error) = state.error.clone() {
                p { class: "batch-error", role: "alert", RuleWords { text: error } }
            }
            div { class: "engine-panels",
                div { class: "engine-panel engine-client",
                    h4 { class: "engine-panel-head", "As the client would see it" }
                    div { class: "engine-line",
                        super::one_table::PaneRuleId { repo: site.repo.clone(), rule_id: site.rule_id.clone() }
                        span { class: "tree-badge tree-badge-{severity_badge(&site.severity)}",
                            "{severity_label(&site.severity)}"
                        }
                        span { class: "{kind_class}", title: "{kind_tip}", "{kind_label}" }
                    }
                    p { class: "site-pane-code", "{file_line(site)}" }
                    p { class: "engine-headline", "{site.headline}" }
                    if !site.detail.is_empty() {
                        p { class: "site-pane-line", span { class: "site-pane-label", "Detail" } LongText { text: site.detail.clone() } }
                    }
                    if !site.fix.is_empty() {
                        p { class: "site-pane-line", span { class: "site-pane-label", "Fix" } LongText { text: site.fix.clone() } }
                    }
                    if !site.snippet.is_empty() {
                        pre { class: "pane-snippet", "{site.snippet}" }
                    }
                }
                div { class: "engine-panel engine-engine",
                    h4 { class: "engine-panel-head", "What the engine did" }
                    dl { class: "engine-facts",
                        dt { "Stage 1" }
                        dd {
                            "{stage1_text(&card)}"
                            if !card.stage1.reason.is_empty() {
                                span { class: "engine-quote", " " LongText { text: format!("\u{201c}{}\u{201d}", card.stage1.reason) } }
                            }
                        }
                        dt { "Placed" }
                        dd {
                            "{placed_text(&card)}"
                            if let Some(summary) = card.placement.summary.clone() {
                                span { class: "engine-quote", " \u{b7} group summary: " LongText { text: format!("\u{201c}{summary}\u{201d}") } }
                            }
                            if !card.placement.cause.is_empty() {
                                span { class: "engine-quote", " \u{b7} cause: " LongText { text: card.placement.cause.clone() } }
                            }
                        }
                        dt { "Escalation" }
                        dd { "{escalation_text(&card.escalation)}" }
                        dt { "Collapsed from" }
                        dd { LongText { text: collapsed_text(&card) } }
                        dt { "Duplicate link" }
                        dd { "{duplicate_text(&card)}" }
                        dt { "Outlier" }
                        dd { LongText { text: outlier_text(&card) } }
                        dt { "Review flags" }
                        dd { LongText { text: flags_text(&card) } }
                        if let Some(why) = site.thrown_out_reason.clone() {
                            dt { "Thrown out" }
                            dd { LongText { text: why } }
                        }
                    }
                }
            }
            {
                match state.phase {
                    Phase::Picking { highlighted } => rsx! {
                        WrongList { highlighted, on_pick, on_cancel }
                    },
                    Phase::Correcting(correction) => rsx! {
                        CorrectionForm {
                            correction,
                            card: card.clone(),
                            merge_options,
                            busy: working,
                            on_field,
                            on_value,
                            on_reason,
                            on_commit,
                            on_cancel,
                        }
                    },
                    Phase::Viewing => rsx! {},
                }
            }
            if corrected {
                p { class: "engine-corrected-note",
                    "The corrected version is what ships. The Engine Check never appears in a client export."
                }
            }
            if confirmed {
                p { class: "engine-corrected-note",
                    "The row stays out of the client package. The Engine Check never appears in a client export."
                }
            }
            if thrown_out && matches!(card_status, CardState::Pending) {
                p { class: "engine-corrected-note",
                    "A No on a thrown-out finding puts it back into review and holds it from export until you decide it."
                }
            }
        }
    }
}

// ── The closed list ───────────────────────────────────────────────────────────────────────

/// The closed list of what was wrong (`1` to `8`, or arrows and Enter).
#[component]
fn WrongList(
    highlighted: usize,
    on_pick: Callback<EngineCheckError>,
    on_cancel: Callback<()>,
) -> Element {
    rsx! {
        div { class: "engine-wrong",
            p { class: "rule-modal-label", "What was wrong?" }
            ol { class: "engine-wrong-list",
                for (i, e) in EngineCheckError::ALL.into_iter().enumerate() {
                    li { key: "{i}", class: if i == highlighted { "engine-wrong-item highlighted" } else { "engine-wrong-item" },
                        button {
                            class: "engine-wrong-btn",
                            "data-control": "engine-wrong-{i + 1}",
                            onclick: move |_| on_pick.call(e),
                            span { class: "engine-wrong-digit", "{error_digit(e).unwrap_or(' ')}" }
                            "{error_label(e)}"
                        }
                    }
                }
            }
            div { class: "queue-prompt-actions",
                button { class: "btn-edit-sm queue-prompt-cancel", onclick: move |_| on_cancel.call(()), "Cancel" }
            }
        }
    }
}

// ── The correction ────────────────────────────────────────────────────────────────────────

/// The correction for the choice made, in place, with the normal decision or edit behind it.
#[component]
fn CorrectionForm(
    correction: Correction,
    card: EngineCheckCard,
    merge_options: Vec<(String, String)>,
    busy: bool,
    on_field: Callback<EditField>,
    on_value: Callback<String>,
    on_reason: Callback<String>,
    on_commit: Callback<()>,
    on_cancel: Callback<()>,
) -> Element {
    let kind = correction.kind;
    let title = correction.title();
    let needs_reason = correction.needs_reason();
    let wrong = error_label(correction.error);
    let reason_label = if needs_reason {
        "Why (required, the export reads this)"
    } else {
        "Why (optional)"
    };
    let targets = merge_targets(&card, &merge_options);
    rsx! {
        div { class: "queue-reason-prompt engine-correction",
            label { class: "rule-modal-label", "No: {wrong}. {title}" }
            {
                match kind {
                    CorrectionKind::Severity => rsx! {
                        label { class: "engine-field", "Severity"
                            select {
                                class: "addressee-input",
                                value: "{correction.value}",
                                onchange: move |e| on_value.call(e.value()),
                                for s in SEVERITIES {
                                    option { key: "{s}", value: "{s}", selected: correction.value == s, "{severity_label(s)}" }
                                }
                            }
                        }
                    },
                    CorrectionKind::Merge => rsx! {
                        if targets.is_empty() {
                            p { class: "pane-empty", "No other row in this rule group to merge into. Pick another answer, or press Esc and edit the row in the tree." }
                        } else {
                            label { class: "engine-field", "Merge into"
                                select {
                                    class: "addressee-input",
                                    value: "{correction.value}",
                                    onchange: move |e| on_value.call(e.value()),
                                    option { value: "", selected: correction.value.is_empty(), "Pick the row this one duplicates" }
                                    for (key, label) in targets.iter() {
                                        option { key: "{dom_token(key)}", value: "{key}", selected: &correction.value == key, "{label}" }
                                    }
                                }
                            }
                        }
                    },
                    CorrectionKind::Subgroup => rsx! {
                        label { class: "engine-field", "Move to rule group"
                            input {
                                class: "addressee-input",
                                r#type: "text",
                                value: "{correction.value}",
                                oninput: move |e| on_value.call(e.value()),
                                onkeydown: move |e: KeyboardEvent| e.stop_propagation(),
                            }
                        }
                    },
                    CorrectionKind::Text => rsx! {
                        label { class: "engine-field", "Field"
                            select {
                                class: "addressee-input",
                                onchange: move |e| {
                                    if let Some(f) = TEXT_FIELDS.iter().find(|f| f.wire_name() == e.value()) {
                                        on_field.call(*f);
                                    }
                                },
                                for f in TEXT_FIELDS {
                                    option { key: "{field_label(f)}", value: "{f.wire_name()}", selected: correction.field == f, "{field_label(f)}" }
                                }
                            }
                        }
                        textarea {
                            class: "addressee-input summary-input",
                            rows: "4",
                            value: "{correction.value}",
                            oninput: move |e| on_value.call(e.value()),
                            onkeydown: move |e: KeyboardEvent| e.stop_propagation(),
                        }
                    },
                    CorrectionKind::Summary => rsx! {
                        label { class: "engine-field", "Group summary"
                            textarea {
                                class: "addressee-input summary-input",
                                rows: "5",
                                value: "{correction.value}",
                                oninput: move |e| on_value.call(e.value()),
                                onkeydown: move |e: KeyboardEvent| e.stop_propagation(),
                            }
                        }
                    },
                    CorrectionKind::FalsePositive
                    | CorrectionKind::Escalate
                    | CorrectionKind::Deescalate
                    | CorrectionKind::Restore
                    | CorrectionKind::KeepAsProblem
                    | CorrectionKind::ConfirmThrownOut => rsx! {},
                }
            }
            label { class: "rule-modal-label", "{reason_label}" }
            textarea {
                class: "addressee-input queue-reason-input",
                "data-control": ENGINE_REASON,
                rows: "2",
                placeholder: "why",
                value: "{correction.reason}",
                oninput: move |e| on_reason.call(e.value()),
                onkeydown: move |e: KeyboardEvent| {
                    e.stop_propagation();
                    match e.key() {
                        Key::Escape => on_cancel.call(()),
                        Key::Enter if !e.modifiers().contains(Modifiers::SHIFT) => {
                            e.prevent_default();
                            if is_held_to_decide(&e, true) {
                                return;
                            }
                            on_commit.call(());
                        }
                        _ => {}
                    }
                },
            }
            div { class: "queue-prompt-actions",
                button {
                    class: "btn-run queue-prompt-commit",
                    "data-control": ENGINE_COMMIT,
                    // The form opens where the list of what was wrong took the first click.
                    "data-one-click": "true",
                    disabled: busy,
                    onclick: move |_| on_commit.call(()),
                    "Commit the correction \u{2192}"
                }
                button {
                    class: "btn-edit-sm queue-prompt-cancel",
                    "data-control": ENGINE_LEAVE,
                    title: "Leave without correcting. The No is kept and the row stays held from export.",
                    onclick: move |_| on_cancel.call(()),
                    "Leave uncorrected"
                }
            }
        }
    }
}

/// The `data-control` marks of a card's answers and of its correction.
pub(crate) const ENGINE_YES: &str = "engine-yes";
pub(crate) const ENGINE_NO: &str = "engine-no";
pub(crate) const ENGINE_REASON: &str = "engine-reason";
pub(crate) const ENGINE_COMMIT: &str = "engine-commit";
pub(crate) const ENGINE_LEAVE: &str = "engine-leave";

// ── The host ──────────────────────────────────────────────────────────────────────────────

/// Where the lane goes after a pending No is stored.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Then {
    /// Stay on the card.
    Stay,
    /// Go to this card.
    Go(usize),
    /// Go to this card, which the table's cursor or a door asks for, if it is still asked for then.
    Asked(usize),
}

/// Said when the server did not answer a correction: the decision is kept, its verdict is not.
pub(crate) const CORRECTION_WAITS: &str = "The server does not answer. Your correction is kept \
    and is stored as soon as it does. Commit it again then, so that this card is answered too.";

/// Store the No a half-made correction stands for, with no correction: the row is held from the
/// client export until it is corrected. Returns the words of a refusal.
pub(crate) async fn store_pending_no(
    writes: &dyn camerata_ui::review_io::ReviewWrites,
    key: &str,
    error: EngineCheckError,
) -> Result<(), String> {
    writes
        .post_engine_verdict(key, no_request(error, None))
        .await
        .map(|_| ())
        .map_err(|e| e.message)
}

/// Commit a correction: post the decision or the edit, then the verdict that names it. A
/// refusal of the correction stops before the verdict, so a No is never stored claiming a
/// correction that was not made.
///
/// `sent` keeps the decision between two tries. When the decision was stored and the verdict was
/// not, the second try sends the same decision again and the server answers the record it has; made
/// anew it would be refused, as a decision over the reviewer's own first one (#1713).
pub(crate) async fn commit_correction(
    writes: &dyn camerata_ui::review_io::ReviewWrites,
    correction: &Correction,
    card: &EngineCheckCard,
    run_id: &str,
    sent: &std::cell::RefCell<Option<camerata_ui_core::engine_check::CorrectionRequest>>,
) -> Result<(), String> {
    let request = camerata_ui_core::engine_check::same_correction(
        correction_request(correction, card, run_id)?,
        sent.borrow().as_ref(),
        &camerata_ui::review_io::now(),
    );
    *sent.borrow_mut() = Some(request.clone());
    // One that was taken back since is not recorded again: the next Commit is a new decision.
    let refused = |e: camerata_ui::review_source::ReviewSourceError| {
        if e.message == camerata_api_types::decisions::TAKEN_BACK_BEFORE_MESSAGE {
            sent.take();
        }
        e.message
    };
    let id = match &request {
        camerata_ui_core::engine_check::CorrectionRequest::Decision(d) => {
            writes
                .post_decision(d.clone())
                .await
                .map_err(refused)?
                .decision
                .id
        }
        camerata_ui_core::engine_check::CorrectionRequest::Edit(e) => {
            writes
                .post_edit(e.clone())
                .await
                .map_err(|e| e.message)?
                .edit
                .id
        }
    };
    // It waits for the server, so there is no record yet that the verdict could name.
    if camerata_ui_core::decision_queue::waiting_key(&id).is_some() {
        return Err(CORRECTION_WAITS.to_string());
    }
    writes
        .post_engine_verdict(
            &card.site.site_key,
            no_request(correction.error, Some(correction_ref(&request, &id))),
        )
        .await
        .map(|_| ())
        .map_err(|e| e.message)
}

/// Send an answer on `card`. It runs to its end when the cards leave the page meanwhile, an export
/// waits for it, and a refusal is said wherever the reviewer is by then.
fn write_card(
    card: &EngineCheckCard,
    kept: Option<super::one_table::KeptTable>,
    write: impl std::future::Future<Output = Result<(), String>> + 'static,
    here: impl FnOnce(Result<(), String>) + 'static,
) {
    let left = super::tree::LeftBehind::here();
    let place = format!("Engine Check, {}", file_line(&card.site));
    let key = card.site.site_key.clone();
    super::tree::run_to_the_end(write, here, move |answer| {
        // The form is still kept for the way back: one that was stored is not offered again.
        if let Some(mut kept) = kept.filter(|_| answer.is_ok()) {
            let same = kept
                .card
                .try_peek()
                .is_ok_and(|c| c.as_ref().is_some_and(|c| c.0 == key));
            if same {
                kept.card.set(None);
            }
        }
        left.hear(&place, answer);
    });
}

/// The answer was not stored: the card stays and says why, so the one the table asked for meanwhile
/// is not coming.
fn refused_on_card(
    mut ls: Signal<LaneState>,
    page: Option<super::one_table::ReviewPage>,
    message: String,
) {
    if let Some(mut page) = page {
        page.wanted_card.set(None);
    }
    let mut s = ls.write();
    s.busy = false;
    s.error = Some(message);
}

/// The rows of a card's sub-group as merge targets: `(site key, "path:line headline")`.
pub(crate) async fn read_merge_options(
    reads: &dyn camerata_ui::review_source::ReviewSource,
    card: &EngineCheckCard,
) -> Result<Vec<(String, String)>, String> {
    let Some(node) = card.site.group_path.get(2) else {
        return Ok(Vec::new());
    };
    let page = reads
        .sites_page(node, None, camerata_api_types::review_view::SITES_PAGE_SIZE)
        .await
        .map_err(|e| e.message)?;
    Ok(page
        .rows
        .iter()
        .map(|r| {
            (
                r.site_key.clone(),
                format!("{} {}", file_line(r), r.headline),
            )
        })
        .collect())
}

/// The Engine Check lane with its signals and its I/O.
#[component]
pub(crate) fn EngineHost() -> Element {
    let api = use_context::<ReviewApi>();
    let refresh = try_use_context::<ShellRefresh>();
    let door = try_use_context::<DoorRequest>();
    let lanes = try_use_context::<super::review_shell::LaneControl>();
    // On the Inspection page the cards are beside the one table, filtered to the sample (#1592).
    let page = try_use_context::<super::one_table::ReviewPage>();
    let control = try_use_context::<super::one_table::ViewControl>();
    let toasts = try_use_context::<Signal<Vec<crate::toast::Toast>>>();
    let kept = try_use_context::<super::one_table::KeptTable>();

    let mut lane = use_signal(|| Option::<EngineCheckLane>::None);
    let mut error = use_signal(|| Option::<String>::None);
    let mut loading = use_signal(|| true);
    let mut ls = use_signal(LaneState::default);
    let mut focus = use_signal(|| PaneFocus::Elsewhere);
    let mut merge_options = use_signal(Vec::<(String, String)>::new);

    let toast = use_callback(move |(kind, message): (crate::toast::ToastKind, String)| {
        if let Some(toasts) = toasts {
            crate::toast::push_toast(toasts, kind, message);
        }
    });

    let reads = use_hook(SharedReads::default);
    let reload = use_callback({
        let api = api.clone();
        move |()| {
            let api = api.clone();
            let reads = reads.clone();
            let ticket = reads.borrow_mut().ask("engine check");
            loading.set(true);
            spawn(async move {
                let answer = api.reads.engine_check().await;
                if !reads.borrow().is_latest(&ticket) {
                    return;
                }
                match answer {
                    Ok(l) => {
                        lane.set(Some(l));
                        error.set(None);
                    }
                    Err(e) => error.set(Some(e.message)),
                }
                loading.set(false);
            });
        }
    });
    // Read the lane now and whenever any lane writes (the shell's counter).
    use_effect(move || {
        if let Some(r) = refresh {
            let _ = r.0.read();
        }
        reload.call(());
    });

    // An export-panel door to a held Engine Check row: focus its card once the lane is read.
    use_effect(move || {
        let Some(door) = door else {
            return;
        };
        let Some(wanted) = door.0.read().clone() else {
            return;
        };
        if wanted.lane() != Lane::EngineCheck {
            return;
        }
        let Some(l) = lane.read().clone() else {
            return;
        };
        let mut slot = door.0;
        // On the page the door asks for its card as the table's cursor does, in the place of what
        // the cursor asked for. So a No whose correction is half made is kept here too.
        let there = match (page, card_for_door(&l, &wanted)) {
            (Some(mut page), Some(at)) => {
                page.wanted_card
                    .set(Some(l.cards[at].site.site_key.clone()));
                true
            }
            _ => ls.write().focus_door(&l, &wanted),
        };
        if there {
            super::viewer::focus_element(ENGINE_REGION_ID);
        } else {
            toast.call((
                crate::toast::ToastKind::Info,
                "That row is not in this run's Engine Check sample.".to_string(),
            ));
        }
        slot.set(None);
    });

    let after_write = use_callback(move |()| {
        if let Some(mut r) = refresh {
            *r.0.write() += 1;
        }
    });

    // Half an answer to a card is there again after another screen, on its card.
    let mut back = use_signal(|| false);
    use_effect(move || {
        let (Some(mut kept), Some(l)) = (kept, lane.read().as_ref().map(|l| l.cards.clone()))
        else {
            return;
        };
        if !*back.peek() {
            back.set(true);
            let was = kept.card.peek().clone();
            let at = was.and_then(|(key, phase)| {
                let at = l.iter().position(|c| c.site.site_key == key)?;
                Some((at, phase))
            });
            if let Some((at, phase)) = at {
                let mut s = ls.write();
                s.card = at;
                s.phase = phase;
            }
        }
        let now = {
            let s = ls.read();
            let half = s.phase != Phase::Viewing;
            let card = l.get(s.card).filter(|_| half);
            card.map(|c| (c.site.site_key.clone(), s.phase.clone()))
        };
        if *kept.card.peek() != now {
            kept.card.set(now);
        }
    });

    let run_id = move || {
        lane.peek()
            .as_ref()
            .map(|l| l.run_id.clone())
            .unwrap_or_default()
    };
    let current_card = move || -> Option<EngineCheckCard> {
        lane.peek().as_ref()?.cards.get(ls.peek().card).cloned()
    };
    use_effect(super::viewer::stop_second_clicks);
    // A Yes goes on to the next card by itself: a press at once was meant for the one before. Every
    // key and button that answers a card or opens a form for it asks here and gets the card with
    // the `MayDecide` that the answers below want. Nothing is taken while an answer is being saved.
    let guard = use_decide_guard::<String>(NEXT_CARD_JUST_CAME);
    let may_answer = use_callback(move |()| -> Option<(MayDecide, EngineCheckCard)> {
        let card = current_card()?;
        let yes = guard.may_decide(Some(&card.site.site_key), ls.peek().busy)?;
        Some((yes, card))
    });

    // Leave the card: a No whose correction was not made is stored first, with no correction.
    let leave = use_callback({
        let api = api.clone();
        move |then: Then| {
            let pending = ls.peek().pending_no();
            let card = current_card();
            let count = lane.peek().as_ref().map_or(0, |l| l.cards.len());
            let writes = api.writes.clone();
            let mut step = move || {
                let asked = |i: usize| {
                    let read = lane.peek();
                    let card = read.as_ref().and_then(|l| l.cards.get(i));
                    let asked = page.and_then(|p| p.wanted_card.peek().clone());
                    card.is_some_and(|c| Some(&c.site.site_key) == asked.as_ref())
                };
                let to = match then {
                    Then::Go(i) => Some(i),
                    Then::Asked(i) => Some(i).filter(|i| asked(*i)),
                    Then::Stay => None,
                };
                let mut s = ls.write();
                s.busy = false;
                let _ = s.cancel();
                if let Some(i) = to {
                    s.go(i, count);
                }
            };
            ls.write().busy = true;
            let (Some(error_kind), Some(card)) = (pending, card) else {
                spawn(async move { step() });
                return;
            };
            write_card(
                &card,
                kept,
                {
                    let key = card.site.site_key.clone();
                    async move { store_pending_no(&*writes, &key, error_kind).await }
                },
                move |stored| match stored {
                    Ok(()) => {
                        after_write.call(());
                        step();
                    }
                    Err(message) => refused_on_card(ls, page, message),
                },
            );
        }
    });

    // The card on screen and the table's cursor are one row: say which card is on, and go to the
    // card of the row the reviewer picked in the table. A No whose correction is half made is
    // kept first, as on every other way off a card. The request ends when its card is on screen, not
    // when the way there begins: in between, the card still on screen would take the table's cursor
    // to its own row, and the reviewer's next key would decide that one.
    use_effect(move || {
        let at = ls.read().card;
        let key = lane
            .read()
            .as_ref()
            .and_then(|l| l.cards.get(at))
            .map(|c| c.site.site_key.clone());
        if let Some(mut page) = page {
            if *page.card.peek() != key {
                page.card.set(key);
            }
        }
    });
    use_effect(move || {
        let Some(mut page) = page else { return };
        let Some(wanted) = page.wanted_card.read().clone() else {
            return;
        };
        let place = {
            let read = lane.read();
            let Some(l) = read.as_ref() else { return };
            l.cards.iter().position(|c| c.site.site_key == wanted)
        };
        let (at, busy) = {
            let s = ls.read();
            (s.card, s.busy)
        };
        match place {
            Some(place) if place != at => {
                if !busy {
                    leave.call(Then::Asked(place));
                }
            }
            Some(_) => {
                if page.card.peek().as_ref() != Some(&wanted) {
                    page.card.set(Some(wanted));
                }
                page.wanted_card.set(None);
            }
            None => page.wanted_card.set(None),
        }
    });

    let load_merge_options = use_callback({
        let api = api.clone();
        move |card: EngineCheckCard| {
            let api = api.clone();
            spawn(async move {
                match read_merge_options(&*api.reads, &card).await {
                    Ok(o) => merge_options.set(o),
                    Err(message) => toast.call((
                        crate::toast::ToastKind::Error,
                        format!(
                            "Could not read the rule group's rows for the merge picker: {message}"
                        ),
                    )),
                }
            });
        }
    });

    let pick_on = use_callback(
        move |(_, card, error_kind): (MayDecide, EngineCheckCard, EngineCheckError)| {
            if error_kind == EngineCheckError::DuplicateOfAnotherRow {
                load_merge_options.call(card.clone());
            }
            ls.write().pick(error_kind, &card);
        },
    );
    let pick = use_callback(move |error_kind: EngineCheckError| {
        if let Some((yes, card)) = may_answer.call(()) {
            pick_on.call((yes, card, error_kind));
        }
    });

    let yes = use_callback({
        let api = api.clone();
        move |()| {
            let Some((_, card)) = may_answer.call(()) else {
                return;
            };
            if matches!(card_state(&card), CardState::ThrownOutConfirmed { .. }) {
                return;
            }
            let answered = card.site.site_key.clone();
            let writes = api.writes.clone();
            let key = card.site.site_key.clone();
            ls.write().busy = true;
            write_card(
                &card,
                kept,
                async move {
                    let stored = writes.post_engine_verdict(&key, yes_request()).await;
                    stored.map(|_| ()).map_err(|e| e.message)
                },
                move |stored| match stored {
                    Ok(()) => {
                        // Yes records the verdict and goes on, from the card that was answered: a
                        // door may have brought another one meanwhile, and that one stays.
                        let here = current_card().is_some_and(|c| c.site.site_key == answered);
                        let next = ls.peek().card + 1;
                        let read = lane.peek();
                        let cards = read.as_ref().map_or(&[][..], |l| &l.cards);
                        let next_key = cards.get(next).map(|c| c.site.site_key.clone());
                        {
                            let mut s = ls.write();
                            s.busy = false;
                            if here {
                                let _ = s.cancel();
                                if next_key.is_some() {
                                    s.go(next, cards.len());
                                }
                            }
                        }
                        drop(read);
                        if here {
                            guard.came_up(next_key);
                        }
                        after_write.call(());
                    }
                    Err(message) => refused_on_card(ls, page, message),
                },
            );
        }
    });

    let no = use_callback(move |()| {
        let Some((yes, card)) = may_answer.call(()) else {
            return;
        };
        if matches!(card_state(&card), CardState::ThrownOutConfirmed { .. }) {
            return;
        }
        // A thrown-out card (puts the row back) and a second-look card (keeps the row as a
        // problem) have one answer; a kept card opens the list of what was wrong.
        match camerata_ui_core::engine_check::no_answer(&card) {
            Some(answer) => pick_on.call((yes, card, answer)),
            None => ls.write().open_list(),
        }
    });

    // "Correct it" on a held card reopens the correction for the No it already has.
    let correct = use_callback(move |()| {
        let Some((yes, card)) = may_answer.call(()) else {
            return;
        };
        match card.verdict.as_ref().and_then(|v| v.wrong) {
            Some(e) => pick_on.call((yes, card, e)),
            None => ls.write().open_list(),
        }
    });

    // "Confirm thrown out": the other way out of a thrown-out No. It asks for the reason in the
    // same place, then records the decision that clears the hold (the row stays out).
    let confirm = use_callback(move |()| {
        let Some((_, card)) = may_answer.call(()) else {
            return;
        };
        if confirm_offered(&card_state(&card)) {
            ls.write().begin_confirm(&card);
        }
    });

    let sent = use_hook(|| std::rc::Rc::new(std::cell::RefCell::new(None)));
    let commit = use_callback({
        let api = api;
        move |()| {
            let phase = ls.peek().phase.clone();
            let (Phase::Correcting(correction), Some((_, card))) = (phase, may_answer.call(()))
            else {
                return;
            };
            let run = run_id();
            let writes = api.writes.clone();
            {
                let mut s = ls.write();
                s.busy = true;
                s.error = None;
            }
            let corrected = card.clone();
            let sent = sent.clone();
            write_card(
                &card,
                kept,
                async move { commit_correction(&*writes, &correction, &corrected, &run, &sent).await },
                move |stored| match stored {
                    Ok(()) => {
                        {
                            let mut s = ls.write();
                            s.busy = false;
                            s.phase = Phase::Viewing;
                        }
                        after_write.call(());
                    }
                    Err(message) => refused_on_card(ls, page, message),
                },
            );
        }
    });

    // Prev, Next and leaving a form, by a key or a button. A Down to the card that has just come up
    // by itself is made already.
    let step = use_callback(move |then: Then| {
        if ls.peek().busy {
            return;
        }
        let at = ls.peek().card;
        let count = lane.peek().as_ref().map_or(0, |l| l.cards.len());
        let on = current_card().map(|c| c.site.site_key);
        let made = guard.stepped(on.as_ref());
        match then {
            Then::Go(to) if to >= count || (made && to == at + 1) => {}
            then => leave.call(then),
        }
    });
    let prev = use_callback(move |()| {
        let at = ls.peek().card;
        if let Some(to) = at.checked_sub(1) {
            step.call(Then::Go(to));
        }
    });
    let next = use_callback(move |()| {
        let at = ls.peek().card;
        step.call(Then::Go(at + 1));
    });

    let go_to_node = use_callback(move |()| {
        let Some(card) = current_card() else {
            return;
        };
        let Some(node) = card.site.group_path.get(2).cloned() else {
            return;
        };
        if let Some(mut door) = door {
            door.0.set(Some(Door::Node { id: node }));
        } else if let Some(mut lanes) = lanes {
            lanes.0.set(Lane::Tree);
        }
    });

    let on_key = use_callback(move |(key, mods): (String, KeyMods)| {
        // `1` to `5` switch lanes while the region has focus and the list is not open to take them.
        let phase = KeyPhase::from(&ls.peek().phase);
        if *focus.peek() == PaneFocus::Cursor && phase == KeyPhase::Viewing {
            if let Some(c) = control {
                let counts = *c.counts.peek();
                let claimed = mods.ctrl || mods.alt || mods.meta;
                if let Some(next) =
                    camerata_ui_core::inspection_views::view_for_key(&key, claimed, false, &counts)
                {
                    super::one_table::press_view_button(c, next);
                    return;
                }
            }
            if let Some(mut lanes) = lanes {
                let claimed = mods.ctrl || mods.alt || mods.meta;
                if let Some(next) = lane_for_key(&key, claimed, false) {
                    lanes.0.set(next);
                    return;
                }
            }
        }
        let Some(cmd) = engine_command(*focus.peek(), &key, mods, phase) else {
            return;
        };
        match cmd {
            EngineCommand::Next => next.call(()),
            EngineCommand::Prev => prev.call(()),
            EngineCommand::Yes => yes.call(()),
            EngineCommand::No => no.call(()),
            EngineCommand::Pick(e) => pick.call(e),
            EngineCommand::Highlight(dir) => {
                let dir: FocusMove = dir;
                ls.write().move_highlight(dir);
            }
            EngineCommand::PickHighlighted => {
                let phase = ls.peek().phase.clone();
                if let Phase::Picking { highlighted } = phase {
                    if let Some(e) = EngineCheckError::ALL.get(highlighted) {
                        pick.call(*e);
                    }
                }
            }
            EngineCommand::Commit => commit.call(()),
            EngineCommand::Cancel => step.call(Then::Stay),
            EngineCommand::GoToNode => go_to_node.call(()),
            EngineCommand::Merge => pick.call(EngineCheckError::DuplicateOfAnotherRow),
        }
    });

    let status = if let Some(message) = error.read().clone() {
        EngineStatus::Failed(message)
    } else if *loading.read() && lane.read().is_none() {
        EngineStatus::Loading
    } else {
        EngineStatus::Ready
    };
    let lane_now = lane.read().clone();

    rsx! {
        EngineScreen {
            lane: lane_now,
            status,
            state: ls.read().clone(),
            focus: focus(),
            merge_options: merge_options.read().clone(),
            on_key,
            on_focus: move |f: PaneFocus| {
                // While a correction form is open the text fields hold focus; a blur out of the
                // region must not re-arm the card keys over a half-written reason.
                let typing = matches!(ls.peek().phase, Phase::Correcting(_));
                if let Some(next) = camerata_ui_core::triage::next_pane_focus(f, typing) {
                    focus.set(next);
                }
            },
            on_prev: prev,
            on_next: next,
            on_yes: yes,
            on_no: no,
            on_pick: pick,
            on_correct: correct,
            on_confirm: confirm,
            on_field: move |f: EditField| {
                let phase = ls.peek().phase.clone();
                if let (Some(card), Phase::Correcting(c)) = (current_card(), phase) {
                    ls.write().phase = Phase::Correcting(c.with_field(f, &card));
                }
            },
            on_value: move |v: String| {
                if let Phase::Correcting(c) = &mut ls.write().phase {
                    c.value = v;
                }
            },
            on_reason: move |v: String| {
                if let Phase::Correcting(c) = &mut ls.write().phase {
                    c.reason = v;
                }
            },
            on_commit: commit,
            on_cancel: move |()| step.call(Then::Stay),
            on_settings: move |()| {
                if let Some(page) = page {
                    page.settings.open(SettingsPlace::Review, ENGINE_REGION_ID);
                } else if let Some(mut lanes) = lanes {
                    lanes.0.set(Lane::Settings);
                }
            },
            on_retry: move |()| reload.call(()),
        }
    }
}

#[cfg(test)]
mod tests;
