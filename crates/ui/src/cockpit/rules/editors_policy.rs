use super::*;
use crate::cockpit::inspection_settings::InspectionEvent;
use crate::cockpit::kept_forms::{save_form, use_field, NotSavedLine};
use crate::cockpit::settings_overlay::HeardLater;
use crate::cockpit::tree::run_to_the_end_of;

/// L3 agentic code-review gate editor (R7): a toggle (on/off) and a model selector.
///
/// When enabled, runs after the development task is code-complete and Layers 1 and 2
/// have passed; an agentic reviewer checks the final diff against story intent and the
/// project rules. The model selector
/// offers the same Anthropic tier options as the step-model and tier-map editors; an
/// empty selection means "use the project's Balanced tier model" (the fallback defined
/// in `Project::l3_model`).
///
/// Reads the current config from `project.l3_review` and persists on change via
/// `POST /api/projects/:id/l3-review`. Uses the existing toast feedback pattern.
#[component]
pub(in crate::cockpit) fn L3ReviewEditor(project: ProjectView) -> Element {
    let app_folder = use_app_folder_copy();
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();
    let pid = project.id.clone();
    // Load the available Anthropic model options (same source as tier-map / step-model editors).
    let models = use_resource(|| async move { fetch_audit_models().await });
    let models = models.read().clone().flatten();

    // Local edit state, seeded from the project's current L3 config.
    let kept = &project.l3_review;
    let enabled_field = use_field(&project.id, "l3-enabled", || kept.enabled);
    let mut enabled = enabled_field.text;
    // Empty string = "use balanced tier" (the serde/server default).
    let model_field = use_field(&project.id, "l3-model", || kept.model.clone());
    let mut model = model_field.text;
    // Reviewer policy: what a reviewer outage does, how many extra implementer passes a bounce
    // gets, and which tier runs the review when no model is pinned. Defaults match today.
    let on_error_field = use_field(&project.id, "l3-on-error", || kept.on_error);
    let mut on_error = on_error_field.text;
    let fix_rounds_field = use_field(&project.id, "l3-fix-rounds", || kept.fix_rounds);
    let mut fix_rounds = fix_rounds_field.text;
    let tier_field = use_field(&project.id, "l3-tier", || kept.tier);
    let mut tier = tier_field.text;
    let mut saving = use_signal(|| false);

    rsx! {
        div { class: "tier-map-editor l3-review-editor",
            p { class: "tier-map-heading", "L3 AI code review" }
            p { class: "section-hint tier-map-hint",
                "Runs after the development task is code-complete and Layers 1 and 2 have passed; \
                 an agentic reviewer checks the final diff against story intent and the project rules. \
                 Off by default."
            }

            div { class: "tier-map-rows",
                // ── Toggle ───────────────────────────────────────────────────
                div { class: "tier-map-row l3-review-toggle-row",
                    label { class: "tier-map-band-label", "Enabled" }
                    // Checkbox styled inline.
                    input {
                        r#type: "checkbox",
                        class: "l3-review-checkbox",
                        checked: enabled(),
                        disabled: saving(),
                        onchange: move |e| {
                            enabled.set(e.checked());
                        },
                    }
                    span { class: "l3-review-toggle-hint",
                        if enabled() { "On \u{2014} L3 reviewer runs after code-complete + L1/L2 pass." }
                        else { "Off \u{2014} human is the reviewer." }
                    }
                }

                // ── Model selector ───────────────────────────────────────────
                div { class: "tier-map-row l3-review-model-row",
                    label { class: "tier-map-band-label", "Model" }
                    if let Some(ref m) = models {
                        select {
                            class: "tier-map-input run-model-select",
                            disabled: saving(),
                            onchange: move |e| {
                                model.set(e.value());
                            },
                            // The first option is the "use Balanced tier" fallback (empty value).
                            option {
                                value: "",
                                selected: model().is_empty(),
                                "Use Balanced tier (default)"
                            }
                            for (group_label , opts) in m.grouped().into_iter() {
                                optgroup { label: "{group_label}",
                                    for opt in opts.into_iter() {
                                        option {
                                            value: "{opt.id}",
                                            selected: model() == opt.id,
                                            "{opt.label}"
                                        }
                                    }
                                }
                            }
                        }
                    } else {
                        // Models haven't loaded yet: show a text input as fallback.
                        input {
                            class: "tier-map-input addressee-input",
                            r#type: "text",
                            placeholder: "model id (empty = use Balanced tier)",
                            value: "{model}",
                            disabled: saving(),
                            oninput: move |e| model.set(e.value()),
                        }
                    }
                }

                // ── Reviewer policy ──────────────────────────────────────────
                div { class: "tier-map-row l3-review-on-error-row",
                    label { class: "tier-map-band-label", "On reviewer error" }
                    select {
                        class: "tier-map-input run-model-select",
                        disabled: saving(),
                        onchange: move |e| {
                            on_error
                                .set(
                                    if e.value() == "fail_closed" {
                                        ReviewOnError::FailClosed
                                    } else {
                                        ReviewOnError::Advisory
                                    },
                                );
                        },
                        option {
                            value: "advisory",
                            selected: on_error() == ReviewOnError::Advisory,
                            "Advisory (run continues)"
                        }
                        option {
                            value: "fail_closed",
                            selected: on_error() == ReviewOnError::FailClosed,
                            "Fail closed (run stops)"
                        }
                    }
                }
                div { class: "tier-map-row l3-review-fix-rounds-row",
                    label { class: "tier-map-band-label", "Fix rounds after a bounce" }
                    select {
                        class: "tier-map-input run-model-select",
                        disabled: saving(),
                        onchange: move |e| {
                            fix_rounds.set(
                                e.value().parse::<u8>().unwrap_or(0).min(MAX_L3_FIX_ROUNDS),
                            );
                        },
                        for n in 0u8..=MAX_L3_FIX_ROUNDS {
                            option {
                                key: "{n}",
                                value: "{n}",
                                selected: fix_rounds() == n,
                                "{n}"
                            }
                        }
                    }
                }
                div { class: "tier-map-row l3-review-tier-row",
                    label { class: "tier-map-band-label", "Reviewer model tier" }
                    select {
                        class: "tier-map-input run-model-select",
                        disabled: saving(),
                        onchange: move |e| {
                            tier.set(
                                if e.value() == "strongest" {
                                    ReviewTier::Strongest
                                } else {
                                    ReviewTier::Balanced
                                },
                            );
                        },
                        option {
                            value: "balanced",
                            selected: tier() == ReviewTier::Balanced,
                            "Balanced"
                        }
                        option {
                            value: "strongest",
                            selected: tier() == ReviewTier::Strongest,
                            "Strongest (unless a model is pinned above)"
                        }
                    }
                }
            }
            p { class: "section-hint tier-map-hint",
                "Each review is one model call with the whole diff as input, once per pass. \
                 Fix rounds add implementer passes. Strongest costs more per call than balanced."
            }

            button {
                class: "btn-run",
                disabled: saving(),
                onclick: move |_| {
                    let (pid, en, mo) = (pid.clone(), enabled(), model());
                    let config = L3ReviewView {
                        enabled: en,
                        model: mo.clone(),
                        on_error: on_error(),
                        fix_rounds: fix_rounds(),
                        tier: tier(),
                    };
                    saving.set(true);
                    let (folder, to, sent) = (app_folder(), pid.clone(), config.clone());
                    save_form(
                        &pid,
                        async move { set_project_l3_review(&folder, &to, &sent).await },
                        move |ok| if *ok {
                            enabled_field.stored(config.enabled);
                            model_field.stored(config.model.clone());
                            on_error_field.stored(config.on_error);
                            fix_rounds_field.stored(config.fix_rounds);
                            tier_field.stored(config.tier);
                            let msg = if en {
                                if mo.is_empty() {
                                    "L3 review enabled (using Balanced tier model)."
                                } else {
                                    "L3 review enabled."
                                }
                            } else {
                                "L3 review disabled."
                            };
                            crate::toast::push_toast(toasts, crate::toast::ToastKind::Info, msg);
                        } else {
                            crate::toast::push_toast(toasts, crate::toast::ToastKind::Error, "Could not save L3 review settings.");
                        },
                        move |_| saving.set(false),
                    );
                },
                if saving() { "Saving\u{2026}" } else { "Save L3 review settings" }
            }
            NotSavedLine {
                when: enabled_field.is_unsaved()
                    || model_field.is_unsaved()
                    || on_error_field.is_unsaved()
                    || fix_rounds_field.is_unsaved()
                    || tier_field.is_unsaved(),
            }
        }
    }
}

/// Per-project **Backend** control (`docs/design/2026-09-22_per-project-backend.md`): a CLI /
/// API choice that is the source of truth for EVERY project-scoped model call, the scan, the
/// alternative-recommendation pass, the disagreement rescan, and the governed dev loop.
/// Replaces the old "Allow Claude CLI (personal subscription)" checkbox.
///
/// - **CLI** (the default) runs on the operator's Claude Code subscription. No API key needed;
///   a scan "just works" out of the box.
/// - **API** runs on the Anthropic API. Needs an Anthropic API key; if one is missing, the AI
///   step does not run (the deterministic floor still does) rather than silently falling back
///   to the CLI. This is the compliant, metered, single-party chain nameable in a client
///   contract, so a project doing client work should be set to API.
///
/// Auto-saves on change (same idiom as the Designer/vision toggle in `TierMapEditor`), except
/// the local signal is reconciled from the server's ECHOED value — `set_project_backend`
/// returns `Option<ProjectBackend>`, not a bare success flag — since this is a
/// compliance-relevant setting that must never silently drift from what the server actually
/// persisted. A failed save reverts the control to its pre-click state rather than leaving it
/// showing an unconfirmed value.
/// Per-project **Client engagement** control (see `camerata_server::client_lock`). On
/// (the default for every project) means client work: every AI call runs only on the Anthropic
/// API with Anthropic models (the CLI backend and OpenRouter models are refused before anything
/// is read), and steps that execute the client's own code (the `cargo clippy` preview, the dev
/// loop's build and tests) run only with the separate opt-in below. Off is the maintainer's own
/// development. Auto-saves on change and reconciles from the server's echoed values, like
/// [`BackendEditor`]; a failed save reverts both controls.
/// The html id of the Client engagement checkbox, and the prefix of each Backend segment's id
/// (`backend-seg-CLI`, `backend-seg-API`), so a test drives the real controls.
pub(crate) const CLIENT_ENGAGEMENT_ID: &str = "client-engagement-toggle";
pub(crate) const BACKEND_SEG_ID_PREFIX: &str = "backend-seg-";

#[component]
pub(in crate::cockpit) fn ClientEngagementEditor(
    project: ProjectView,
    /// Told the server's confirmed `(client_engagement, client_tooling_opt_in)` after each save,
    /// so a screen that shows a line derived from them (the Inspection settings' conflict line)
    /// follows the control.
    #[props(default)]
    on_changed: Option<EventHandler<(bool, bool)>>,
    /// Who hears of it when it is stored after the settings have closed.
    #[props(default)]
    later: Option<HeardLater>,
    /// Locked while a run is in flight.
    #[props(default)]
    disabled: bool,
) -> Element {
    let app_folder = use_app_folder_copy();
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();
    let pid = project.id.clone();
    let mut engagement = use_signal(|| project.client_engagement);
    let mut opt_in = use_signal(|| project.client_tooling_opt_in);
    let mut saving = use_signal(|| false);

    let save = move |next_engagement: bool, next_opt_in: bool| {
        let previous = (engagement(), opt_in());
        engagement.set(next_engagement);
        opt_in.set(next_opt_in);
        saving.set(true);
        let (pid, folder, later) = (pid.clone(), app_folder(), later.clone());
        let refused = move || {
            crate::toast::push_toast(
                toasts,
                crate::toast::ToastKind::Error,
                "Could not update the client engagement setting.",
            );
        };
        run_to_the_end_of(
            &pid.clone(),
            async move {
                set_project_client_engagement(&folder, &pid, next_engagement, next_opt_in).await
            },
            move |answer| {
                match answer {
                    Some(confirmed) => {
                        engagement.set(confirmed.0);
                        opt_in.set(confirmed.1);
                        if let Some(on_changed) = on_changed {
                            on_changed.call(confirmed);
                        }
                    }
                    None => {
                        engagement.set(previous.0);
                        opt_in.set(previous.1);
                        refused();
                    }
                }
                saving.set(false);
            },
            move |answer| match (answer, later) {
                (Some((on, tooling)), Some(later)) => {
                    later.stored(&InspectionEvent::EngagementSaved(on, tooling));
                }
                (None, _) => refused(),
                _ => {}
            },
        );
    };
    let mut save_engagement = save.clone();
    let mut save_opt_in = save;

    rsx! {
        div { class: "tier-map-editor client-engagement-editor",
            p { class: "tier-map-heading", "Client engagement" }
            div { class: "tier-map-row l3-review-toggle-row",
                label { class: "tier-map-band-label", "Client engagement" }
                input {
                    r#type: "checkbox",
                    class: "l3-review-checkbox",
                    id: "{CLIENT_ENGAGEMENT_ID}",
                    checked: engagement(),
                    disabled: saving() || disabled,
                    onchange: move |e: Event<FormData>| save_engagement(e.checked(), opt_in()),
                }
                span { class: "l3-review-toggle-hint",
                    if engagement() {
                        "On. Client work runs only on the Anthropic API with Claude models; the CLI backend and OpenRouter models are refused before anything is read."
                    } else {
                        "Not a client engagement: your own development. Any backend and model may run, and so may the repository's own tooling."
                    }
                }
            }
            if engagement() {
                div { class: "tier-map-row l3-review-toggle-row",
                    label { class: "tier-map-band-label", "Run client tooling" }
                    input {
                        r#type: "checkbox",
                        class: "l3-review-checkbox",
                        checked: opt_in(),
                        disabled: saving() || disabled,
                        onchange: move |e: Event<FormData>| save_opt_in(engagement(), e.checked()),
                    }
                    span { class: "l3-review-toggle-hint",
                        if opt_in() {
                            "Opted in. The clippy preview and the dev loop build and run this repository's own code; the report says so."
                        } else {
                            "Off. Steps that build or run this repository's own code are skipped, and the report says which."
                        }
                    }
                }
            }
        }
    }
}

#[component]
pub(in crate::cockpit) fn BackendEditor(
    project: ProjectView,
    /// Told the server's confirmed backend after each save (see [`ClientEngagementEditor`]).
    #[props(default)]
    on_changed: Option<EventHandler<ProjectBackend>>,
    /// Who hears of it when it is stored after the settings have closed.
    #[props(default)]
    later: Option<HeardLater>,
    /// Locked while a run is in flight.
    #[props(default)]
    disabled: bool,
) -> Element {
    let app_folder = use_app_folder_copy();
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();
    let pid = project.id.clone();
    let mut backend = use_signal(|| project.backend);
    let mut saving = use_signal(|| false);

    let seg = move |candidate: ProjectBackend, label: &'static str| {
        let is_active = backend() == candidate;
        // Cloned per invocation (`seg` is called once per segment) so the `move` onclick
        // closure below moves this fresh clone, not the `pid` `seg` itself captured — moving
        // the latter would make `seg` an `FnOnce`, unable to render the second segment.
        let (pid, later) = (pid.clone(), later.clone());
        rsx! {
            button {
                key: "{label}",
                id: "{BACKEND_SEG_ID_PREFIX}{label}",
                r#type: "button",
                class: if is_active {
                    "backend-seg backend-seg-active"
                } else {
                    "backend-seg"
                },
                disabled: saving() || is_active || disabled,
                onclick: move |_| {
                    if is_active {
                        return;
                    }
                    let previous = backend();
                    // Optimistic flip so the control responds immediately; reconciled (or
                    // reverted) below once the server confirms what it actually persisted.
                    backend.set(candidate);
                    let (pid, folder, later) = (pid.clone(), app_folder(), later.clone());
                    let say = move |confirmed: Option<ProjectBackend>| match confirmed {
                        Some(backend) => crate::toast::push_toast(
                            toasts,
                            crate::toast::ToastKind::Info,
                            format!("Backend set to {} for this project.", backend.label()),
                        ),
                        None => crate::toast::push_toast(
                            toasts,
                            crate::toast::ToastKind::Error,
                            "Could not update the project backend.",
                        ),
                    };
                    saving.set(true);
                    run_to_the_end_of(
                        &pid.clone(),
                        async move { set_project_backend(&folder, &pid, candidate).await },
                        move |confirmed| {
                            backend.set(confirmed.unwrap_or(previous));
                            if let Some((on_changed, confirmed)) = on_changed.zip(confirmed) {
                                on_changed.call(confirmed);
                            }
                            say(confirmed);
                            saving.set(false);
                        },
                        move |confirmed| {
                            if let Some((later, confirmed)) = later.zip(confirmed) {
                                later.stored(&InspectionEvent::BackendSaved(confirmed));
                            }
                            say(confirmed);
                        },
                    );
                },
                "{label}"
            }
        }
    };

    rsx! {
        div { id: "backend-editor", class: "tier-map-editor backend-editor", tabindex: "-1",
            // One short line below; the longer text is the help topic behind the "?".
            div { class: "export-heading",
                p { class: "tier-map-heading", "Backend" }
                crate::cockpit::help::HelpButton {
                    topic: camerata_ui_core::help::inspection::backend_topic(),
                }
            }
            div { class: "tier-map-row backend-toggle-row",
                label { class: "tier-map-band-label", "Project backend" }
                div {
                    class: if disabled { "backend-toggle backend-toggle-locked" } else { "backend-toggle" },
                    {seg(ProjectBackend::Cli, "CLI")}
                    {seg(ProjectBackend::Api, "API")}
                }
            }
            span { class: "l3-review-toggle-hint backend-toggle-hint",
                if backend() == ProjectBackend::Cli {
                    "CLI selected. Runs on your Claude Code subscription."
                } else {
                    "API selected. Runs on the Anthropic API. Needs a saved Anthropic API key."
                }
            }
        }
    }
}
