//! The review settings lane (review UI spec section 9; work order WO11b). The stage models and the
//! finder moved to the shared Inspection settings component (`inspection_settings`), which the
//! Settings lane mounts above this one; this lane keeps the escalation formula and the Engine
//! Check sample size.
//!
//! A props-only screen, [`ReviewSettingsView`], and one host, [`ReviewSettingsHost`], that owns
//! the signals and reads and writes through [`ReviewSource`]. The screen never fetches. Every
//! judgment (validation, hints, whether Apply is allowed, what Enter and Esc do, the budget
//! preview) is a pure function in `camerata_ui_core::review_settings`; this file chooses words
//! and pixels.
//!
//! Nothing here calls a model. Changing the rate or floor re-marks the line from the stored
//! candidates on the server (design A4), so Apply sends exactly one request: the escalation
//! budget write.
//!
//! The lane is mounted by the review shell (`review_shell`), which hands the host the shared
//! [`ReviewApi`]: reads through `ReviewSource`, every write through `ReviewWrites`.

use camerata_api_types::review_view::{
    EscalationBudgetOutcome, ReviewSettingsView as SettingsData,
};
use camerata_ui_core::review_settings::{
    budget_line, effect_sentence, field_action, field_hint, formula_apply_state,
    preview_is_current, preview_request, reason_choices, reason_label, reason_locked, reasons_note,
    sample_apply_state, sample_hint, sample_size, toggle_reason, ApplyState, Field, FieldAction,
    SettingsDraft, SettingsEvent,
};
use dioxus::prelude::*;

use super::kept_forms::{use_field_that_says, Field as KeptField, NotSavedLine};
use super::settings_overlay::SettingsDoor;
use super::tree::{run_to_the_end, LeftBehind};

use camerata_ui::review_io::{ReviewApi, ReviewWrites};
use camerata_ui::review_source::ReviewSource;

/// The html id of the rate of the escalation formula.
pub(crate) const RATE_ID: &str = "rs-rate";
const SAMPLE_ID: &str = "rs-sample";

/// The line beside Apply: what applying does.
pub(crate) const APPLY_NOTE: &str =
    "Changing this re-marks the line from the stored candidates. No model call.";

/// The note shown while a run is in flight.
pub(crate) const RUN_IN_FLIGHT_NOTE: &str =
    "A run is in flight, so these settings are locked until it finishes.";

// ── The props-only screen ───────────────────────────────────────────────────────────────

#[derive(Clone, PartialEq, Props)]
pub struct ReviewSettingsViewProps {
    /// The settings as saved.
    pub view: SettingsData,
    /// The fields as typed.
    pub draft: SettingsDraft,
    /// What applying the draft would do (the server's preview), when it asked.
    #[props(default)]
    pub preview: Option<EscalationBudgetOutcome>,
    /// A write is in flight.
    #[props(default)]
    pub saving: bool,
    /// The server's reason for the last refusal, shown in a banner. The fields keep their values.
    #[props(default)]
    pub save_error: Option<String>,
    /// A run is in flight: the controls are disabled.
    #[props(default)]
    pub run_in_flight: bool,
    pub on_event: EventHandler<SettingsEvent>,
}

/// The settings lane: the escalation formula with its live budget and the Engine Check sample
/// size. The stage models are the Inspection settings component's.
#[component]
pub fn ReviewSettingsView(props: ReviewSettingsViewProps) -> Element {
    let locked = props.run_in_flight;
    let busy = props.saving;
    let formula = formula_apply_state(&props.view, &props.draft, props.saving, props.run_in_flight);
    let sample = sample_apply_state(&props.view, &props.draft, props.saving, props.run_in_flight);
    let limits = props.view.limits;
    let rate_hint = field_hint(Field::Rate, &props.draft, &limits);
    let floor_hint = field_hint(Field::Floor, &props.draft, &limits);
    let sample_bad = field_hint(Field::Sample, &props.draft, &limits);
    let budget = budget_line(props.view.escalation.counted_lines, &props.draft, &limits);
    let effect = props.preview.as_ref().map(effect_sentence);
    let apply_label = if props.saving { "Saving" } else { "Apply" };
    let apply_title = match &formula {
        ApplyState::Invalid(hint) => hint.clone(),
        ApplyState::RunInFlight => RUN_IN_FLIGHT_NOTE.to_string(),
        _ => String::new(),
    };
    let on_event = props.on_event;

    rsx! {
        div { class: "review-settings", "data-run-in-flight": "{locked}",
            if locked {
                p { class: "review-settings-locked", role: "status", "{RUN_IN_FLIGHT_NOTE}" }
            }
            if let Some(message) = props.save_error.as_ref() {
                div { class: "review-settings-banner", role: "alert", "{message}" }
            }

            // ── Escalation formula ──
            h3 { class: "scan-section-h", "Escalation formula" }
            div { class: "audit-model-row",
                label { class: "audit-model-label", r#for: RATE_ID, "Rate per 1,000 lines" }
                div { class: "review-settings-inline",
                    input {
                        id: RATE_ID,
                        class: "review-settings-num",
                        r#type: "text",
                        inputmode: "decimal",
                        value: "{props.draft.rate}",
                        disabled: locked || busy,
                        "aria-invalid": "{rate_hint.is_some()}",
                        oninput: move |e: Event<FormData>| {
                            on_event.call(SettingsEvent::Typed(Field::Rate, e.value()));
                        },
                        onkeydown: move |e: Event<KeyboardData>| {
                            on_event.call(SettingsEvent::Key(Field::Rate, e.key().to_string()));
                        },
                    }
                    label { class: "audit-model-label", r#for: "rs-floor", "Floor" }
                    input {
                        id: "rs-floor",
                        class: "review-settings-num",
                        r#type: "text",
                        inputmode: "numeric",
                        value: "{props.draft.floor}",
                        disabled: locked || busy,
                        "aria-invalid": "{floor_hint.is_some()}",
                        oninput: move |e: Event<FormData>| {
                            on_event.call(SettingsEvent::Typed(Field::Floor, e.value()));
                        },
                        onkeydown: move |e: Event<KeyboardData>| {
                            on_event.call(SettingsEvent::Key(Field::Floor, e.key().to_string()));
                        },
                    }
                    span { class: "review-settings-budget", "{budget}" }
                }
                if let Some(hint) = rate_hint.as_ref() {
                    span { class: "review-settings-bad", role: "alert", "{hint}" }
                }
                if let Some(hint) = floor_hint.as_ref() {
                    span { class: "review-settings-bad", role: "alert", "{hint}" }
                }
                if let Some(sentence) = effect.as_ref() {
                    span { class: "review-settings-effect", "{sentence}" }
                }
            }
            div { class: "audit-model-row",
                label { class: "audit-model-label", "May exceed the budget" }
                div { class: "scan-type-selector",
                    for reason in reason_choices(&props.view) {
                        label { class: "audit-thorough-toggle", key: "{reason.as_str()}",
                            input {
                                r#type: "checkbox",
                                checked: reason_locked(reason) || props.draft.reasons.contains(&reason),
                                disabled: locked || busy || reason_locked(reason),
                                onchange: move |_| on_event.call(SettingsEvent::ToggleReason(reason)),
                            }
                            span { "{reason_label(reason)}" }
                        }
                    }
                }
                span { class: "audit-model-hint", "{reasons_note()}" }
            }
            div { class: "audit-model-row",
                span { class: "audit-model-label" }
                div { class: "review-settings-inline",
                    span { class: "audit-model-hint", "{APPLY_NOTE}" }
                    button {
                        class: "btn-run review-settings-apply",
                        r#type: "button",
                        disabled: !formula.enabled(),
                        title: "{apply_title}",
                        onclick: move |_| on_event.call(SettingsEvent::Apply),
                        "{apply_label}"
                    }
                    NotSavedLine { when: props.draft.formula_is_unsaved(&props.view) }
                }
            }

            // ── Engine Check ──
            h3 { class: "scan-section-h", "Engine Check" }
            div { class: "audit-model-row",
                label { class: "audit-model-label", r#for: SAMPLE_ID, "Sample size per run" }
                div { class: "review-settings-inline",
                    input {
                        id: SAMPLE_ID,
                        class: "review-settings-num",
                        r#type: "text",
                        inputmode: "numeric",
                        value: "{props.draft.sample}",
                        disabled: locked || busy,
                        "aria-invalid": "{sample_bad.is_some()}",
                        oninput: move |e: Event<FormData>| {
                            on_event.call(SettingsEvent::Typed(Field::Sample, e.value()));
                        },
                        onkeydown: move |e: Event<KeyboardData>| {
                            on_event.call(SettingsEvent::Key(Field::Sample, e.key().to_string()));
                        },
                    }
                    span { class: "audit-model-hint", "{sample_hint(props.view.engine_check.suggested)}" }
                }
                if let Some(hint) = sample_bad.as_ref() {
                    span { class: "review-settings-bad", role: "alert", "{hint}" }
                }
                if matches!(sample, ApplyState::Ready) {
                    span { class: "audit-model-hint", "Not saved yet. Press Enter to save." }
                }
            }
        }
    }
}

// ── The host: signals and I/O, reading and writing through the source ───────────────────

/// Load the settings.
pub(crate) async fn load(source: &dyn ReviewSource) -> Result<SettingsData, String> {
    source.settings().await.map_err(|e| e.message)
}

/// Apply the formula in `draft`: exactly one escalation-budget write, then a reload of the
/// settings. Nothing else is asked of the source, and no model is involved. Refuses, without a
/// request, a draft whose Apply is not ready (invalid, unchanged, or a run in flight).
pub(crate) async fn apply_formula(
    reads: &dyn ReviewSource,
    writes: &dyn ReviewWrites,
    view: &SettingsData,
    draft: &SettingsDraft,
    run_in_flight: bool,
) -> Result<(EscalationBudgetOutcome, SettingsData), String> {
    match formula_apply_state(view, draft, false, run_in_flight) {
        ApplyState::Ready => {}
        ApplyState::Invalid(hint) => return Err(hint),
        ApplyState::RunInFlight => return Err(RUN_IN_FLIGHT_NOTE.to_string()),
        ApplyState::Unchanged | ApplyState::Saving => {
            return Err("There is nothing to apply.".to_string())
        }
    }
    let req = camerata_ui_core::review_settings::escalation_req(draft, &view.limits)?;
    let outcome = writes.apply_budget(req).await.map_err(|e| e.message)?;
    let reloaded = load(reads).await?;
    Ok((outcome, reloaded))
}

/// Save the Engine Check sample size, then reload.
pub(crate) async fn save_sample(
    reads: &dyn ReviewSource,
    writes: &dyn ReviewWrites,
    view: &SettingsData,
    draft: &SettingsDraft,
    run_in_flight: bool,
) -> Result<SettingsData, String> {
    match sample_apply_state(view, draft, false, run_in_flight) {
        ApplyState::Ready => {}
        ApplyState::Invalid(hint) => return Err(hint),
        ApplyState::RunInFlight => return Err(RUN_IN_FLIGHT_NOTE.to_string()),
        ApplyState::Unchanged | ApplyState::Saving => {
            return Err("There is nothing to save.".to_string())
        }
    }
    let n = sample_size(draft, &view.limits)?;
    writes.set_sample_size(n).await.map_err(|e| e.message)?;
    load(reads).await
}

#[derive(Clone, PartialEq, Props)]
pub(crate) struct ReviewSettingsHostProps {
    /// Reads and writes of the project's review settings.
    pub api: ReviewApi,
    /// Whose they are. What is typed and not applied is kept for it; blank keeps nothing.
    #[props(default)]
    pub project_id: String,
    /// A run is in flight (the scan panel's flag): the lane's controls lock.
    #[props(default)]
    pub run_in_flight: bool,
    /// Called once the line has been re-marked, with the outcome, so the shell can reload the
    /// queue and show "No model call was made".
    pub on_applied: EventHandler<EscalationBudgetOutcome>,
    /// The way to the page for a formula that is stored after the settings have closed.
    #[props(default)]
    pub door: Option<SettingsDoor>,
}

/// The host: loads the settings through the source, keeps the draft, previews the line on the
/// server as the formula is typed, and applies.
#[component]
pub(crate) fn ReviewSettingsHost(props: ReviewSettingsHostProps) -> Element {
    let mut view = use_signal(|| None::<SettingsData>);
    let mut load_error = use_signal(|| None::<String>);
    let kept = use_field_that_says(
        &props.project_id,
        super::settings_overlay::REVIEW_FORM,
        || None::<SettingsDraft>,
        |one, other| match (one, other) {
            (Some(one), Some(other)) => one.says_the_same(other),
            _ => one == other,
        },
    );
    let mut draft = kept.text;
    let preview = use_signal(|| None::<EscalationBudgetOutcome>);
    let mut saving = use_signal(|| false);
    let mut save_error = use_signal(|| None::<String>);

    let api = props.api.clone();
    use_future(move || {
        let api = api.clone();
        async move {
            match load(api.reads.as_ref()).await {
                Ok(v) => {
                    let saved = SettingsDraft::from_view(&v);
                    view.set(Some(v.clone()));
                    // A formula that was typed and not applied is there again, with what it does.
                    if kept.is_as_saved() {
                        draft.set(Some(saved.clone()));
                    } else if let Some(typed) = draft.peek().clone() {
                        request_preview(&api, &v, &typed, view, draft, preview);
                    }
                    kept.stored(Some(saved));
                }
                Err(message) => load_error.set(Some(message)),
            }
        }
    });

    let run_in_flight = props.run_in_flight;
    let source = props.api.clone();
    let on_applied = props.on_applied;
    let door = props.door;
    let handler = EventHandler::new(move |event: SettingsEvent| {
        let (Some(current_view), Some(current)) = (view(), draft()) else {
            return;
        };
        match event {
            SettingsEvent::Typed(field, text) => {
                let mut next = current;
                match field {
                    Field::Rate => next.rate = text,
                    Field::Floor => next.floor = text,
                    Field::Sample => next.sample = text,
                }
                request_preview(&source, &current_view, &next, view, draft, preview);
                draft.set(Some(next));
            }
            SettingsEvent::ToggleReason(reason) => {
                let next = toggle_reason(&current, reason);
                request_preview(&source, &current_view, &next, view, draft, preview);
                draft.set(Some(next));
            }
            SettingsEvent::Key(field, key) => {
                let state = if field == Field::Sample {
                    sample_apply_state(&current_view, &current, saving(), run_in_flight)
                } else {
                    formula_apply_state(&current_view, &current, saving(), run_in_flight)
                };
                match field_action(&key, &state) {
                    FieldAction::Apply if field == Field::Sample => {
                        let source = source.clone();
                        saving.set(true);
                        save_error.set(None);
                        let left = LeftBehind::here();
                        let sent = current.sample.clone();
                        run_to_the_end(
                            async move {
                                save_sample(
                                    source.reads.as_ref(),
                                    source.writes.as_ref(),
                                    &current_view,
                                    &current,
                                    run_in_flight,
                                )
                                .await
                            },
                            move |saved| {
                                match saved {
                                    Ok(reloaded) => {
                                        // A formula that was typed and not applied stays.
                                        let stored = SettingsDraft::from_view(&reloaded);
                                        let next = draft
                                            .peek()
                                            .as_ref()
                                            .map(|d| d.with_stored_sample(&sent, &stored));
                                        draft.set(next);
                                        kept.stored(Some(stored));
                                        view.set(Some(reloaded));
                                    }
                                    Err(message) => save_error.set(Some(message)),
                                }
                                saving.set(false);
                            },
                            move |saved| left.hear(SETTINGS, saved.map(|_| ())),
                        );
                    }
                    FieldAction::Apply => {
                        apply(
                            &source,
                            current_view,
                            current,
                            run_in_flight,
                            view,
                            kept,
                            preview,
                            saving,
                            save_error,
                            on_applied,
                            door,
                        );
                    }
                    FieldAction::Nothing => {}
                }
            }
            SettingsEvent::Apply => {
                apply(
                    &source,
                    current_view,
                    current,
                    run_in_flight,
                    view,
                    kept,
                    preview,
                    saving,
                    save_error,
                    on_applied,
                    door,
                );
            }
        }
    });

    if let Some(message) = load_error() {
        return rsx! {
            div { class: "review-settings",
                div { class: "review-settings-banner", role: "alert", "{message}" }
            }
        };
    }
    let (Some(current_view), Some(current_draft)) = (view(), draft()) else {
        return rsx! {
            div { class: "review-settings",
                p { class: "audit-model-hint", role: "status", "Loading settings" }
            }
        };
    };
    rsx! {
        ReviewSettingsView {
            view: current_view,
            draft: current_draft,
            preview: preview(),
            saving: saving(),
            save_error: save_error(),
            run_in_flight,
            on_event: handler,
        }
    }
}

/// Ask the server what `next` would do to the line, when it is a valid unsaved formula, and keep
/// the answer only if the draft (read again when the answer arrives) still describes the same
/// request. A slow earlier reply is dropped, never shown over a newer preview or after the draft
/// turned invalid. A draft that cannot be previewed clears the preview. This writes nothing and
/// calls no model.
fn request_preview(
    source: &ReviewApi,
    view: &SettingsData,
    next: &SettingsDraft,
    current_view: Signal<Option<SettingsData>>,
    current_draft: Signal<Option<SettingsDraft>>,
    mut preview: Signal<Option<EscalationBudgetOutcome>>,
) {
    let Some(req) = preview_request(view, next) else {
        preview.set(None);
        return;
    };
    let source = source.clone();
    spawn(async move {
        if let Ok(outcome) = source.writes.preview_budget(req.clone()).await {
            let still_asked = match (current_view(), current_draft()) {
                (Some(v), Some(d)) => preview_is_current(&v, &d, &req),
                _ => false,
            };
            if still_asked {
                preview.set(Some(outcome));
            }
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn apply(
    source: &ReviewApi,
    current_view: SettingsData,
    current: SettingsDraft,
    run_in_flight: bool,
    mut view: Signal<Option<SettingsData>>,
    kept: KeptField<Option<SettingsDraft>>,
    mut preview: Signal<Option<EscalationBudgetOutcome>>,
    mut saving: Signal<bool>,
    mut save_error: Signal<Option<String>>,
    on_applied: EventHandler<EscalationBudgetOutcome>,
    door: Option<SettingsDoor>,
) {
    let mut draft = kept.text;
    let source = source.clone();
    saving.set(true);
    save_error.set(None);
    let left = LeftBehind::here();
    let toasts = try_consume_context();
    let sample = current.sample.clone();
    run_to_the_end(
        async move {
            apply_formula(
                source.reads.as_ref(),
                source.writes.as_ref(),
                &current_view,
                &current,
                run_in_flight,
            )
            .await
        },
        move |applied| {
            match applied {
                Ok((outcome, reloaded)) => {
                    // The typed sample size stays as typed; the formula comes back as saved.
                    let mut next = SettingsDraft::from_view(&reloaded);
                    next.sample = sample;
                    draft.set(Some(next));
                    kept.stored(Some(SettingsDraft::from_view(&reloaded)));
                    view.set(Some(reloaded));
                    preview.set(None);
                    on_applied.call(outcome);
                }
                // The fields keep the typed values; the reason shows in the banner.
                Err(message) => save_error.set(Some(message)),
            }
            saving.set(false);
        },
        move |applied| match (applied, door) {
            (Ok((outcome, _)), Some(door)) => door.formula_applied(toasts, outcome),
            (applied, _) => left.hear(SETTINGS, applied.map(|_| ())),
        },
    );
}

/// What a message about the settings calls them when they are not open any more.
const SETTINGS: &str = "Review settings";

#[cfg(test)]
mod tests;
