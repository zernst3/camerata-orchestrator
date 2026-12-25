//! The settings view and its app-level chat-model control.

use super::*;

/// The subset of `GET /api/settings` this control needs: the app-level chat model.
#[derive(serde::Deserialize)]
struct ChatModelSettingLite {
    #[serde(default)]
    chat_model: Option<String>,
}

/// Fetch the app-level (cross-project) chat assistant model from `GET /api/settings`.
pub(super) async fn fetch_app_chat_model() -> Option<String> {
    let s: ChatModelSettingLite = reqwest::get(format!("{}/api/settings", crate::bff_base()))
        .await
        .ok()?
        .json()
        .await
        .ok()?;
    s.chat_model.filter(|m| !m.trim().is_empty())
}

/// Persist the app-level chat assistant model via `POST /api/settings/chat-model`.
pub(super) async fn save_app_chat_model(folder: &AppFolder, model: &str) -> bool {
    sent(
        folder,
        reqwest::Client::new()
            .post(format!("{}/api/settings/chat-model", crate::bff_base()))
            .json(&serde_json::json!({ "model": model })),
    )
    .await
    .map(|r| r.status().is_success())
    .unwrap_or(false)
}

/// The value the Chat assistant setting's select shows: `chosen` when it is one of the registry's
/// `ids`, otherwise the empty string (the "(not set)" option). Pure so it is unit-tested.
pub(super) fn chat_model_setting_value(ids: Option<&[&str]>, chosen: Option<&str>) -> String {
    match (ids, chosen) {
        (Some(ids), Some(c)) if ids.contains(&c) => c.to_string(),
        _ => String::new(),
    }
}

/// Cross-project chat-assistant model selector. The in-app chat is a GLOBAL assistant, so its
/// model is an APP-LEVEL setting (applies to every project). Reads/writes the app-level
/// `chat_model` via `GET /api/settings` + `POST /api/settings/chat-model`, using the same
/// registry-backed `<select>` pattern as the per-project step-model editors. The default when
/// unset is the registry's default (first Claude model) — the server applies its DEFAULT_MODEL
/// floor when the setting is blank.
#[component]
pub(super) fn ChatModelSetting() -> Element {
    let app_folder = use_app_folder_copy();
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();
    let models = use_resource(|| async move { scan::fetch_audit_models().await });
    let models = models.read().clone().flatten();
    let app_model = use_resource(fetch_app_chat_model);
    let app_model = app_model.read().clone().flatten();

    // The operator's pick this session (None until they choose).
    let mut picked = use_signal(|| Option::<String>::None);
    let mut saving = use_signal(|| false);
    // What the select shows: the operator's pick, else the saved model, but ONLY when it is a
    // model in the registry. A saved value that is not (or nothing saved) shows the "(not set)"
    // option selected: the select must never tick a model that is not actually set.
    let selected = chat_model_setting_value(
        models
            .as_ref()
            .map(|m| m.models.iter().map(|o| o.id.as_str()).collect::<Vec<_>>())
            .as_deref(),
        picked().as_deref().or(app_model.as_deref()),
    );

    rsx! {
        div { class: "tier-map-editor step-models-editor",
            p { class: "section-hint tier-map-hint",
                "The model the floating chat assistant uses. It is a single, global assistant, so \
                 this applies to ALL projects. The per-request override the chat panel may send \
                 still takes precedence for that one call. Saves immediately."
            }
            div { class: "tier-map-rows",
                div { class: "tier-map-row step-model-row",
                    span { class: "step-model-label-wrap",
                        label { class: "tier-map-band-label", "Chat assistant" }
                    }
                    if let Some(m) = models {
                        select {
                            class: "tier-map-input run-model-select",
                            value: "{selected}",
                            disabled: saving(),
                            onchange: move |e| {
                                let model = e.value();
                                // "(not set)" is not a model: picking it saves nothing.
                                if model.trim().is_empty() {
                                    return;
                                }
                                picked.set(Some(model.clone()));
                                saving.set(true);
                                spawn(async move {
                                    if save_app_chat_model(&app_folder(), &model).await {
                                        crate::toast::push_toast(toasts, crate::toast::ToastKind::Info, "Chat assistant model saved.");
                                    } else {
                                        crate::toast::push_toast(toasts, crate::toast::ToastKind::Error, "Could not save the chat assistant model.");
                                    }
                                    saving.set(false);
                                });
                            },
                            option { value: "", selected: selected.is_empty(), "(not set)" }
                            for (group_label , opts) in m.grouped().into_iter() {
                                optgroup { label: "{group_label}",
                                    for opt in opts.into_iter() {
                                        option {
                                            value: "{opt.id}",
                                            selected: selected == opt.id,
                                            "{opt.label}"
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// The consolidated Settings page.
///
/// Two explicit sections:
///   1. "Cross-project" — credentials + Bombe. Tokens/keys span all projects.
///   2. "This project" — loop guard, model profile, tier map, step models,
///      stall thresholds, L3 review. All scoped to the active project.
#[component]
pub(super) fn SettingsView(global_only: bool) -> Element {
    let refresh = use_signal(|| 0u32);
    let active = use_resource(move || {
        let _ = refresh();
        async move { fetch_active_project().await }
    });

    let proj = active.read().clone().flatten();
    let jobs = try_use_context::<AuditJobs>();

    rsx! {
        div { class: "page",
            p { class: "eyebrow", "Settings" }
            h1 { class: "h1", "Settings" }

            // ── Section 1: Cross-project ──────────────────────────────────────
            // Credentials and Bombe toggle apply to all projects — they are
            // stored in the OS keychain and the app-wide local store, not
            // per-project. Make the scope explicit so users don't expect
            // per-project isolation here.
            h2 { class: "settings-section-heading", "Cross-project \u{2014} applies to all projects" }
            p { class: "proj-settings-scope-note",
                "These tokens and keys are shared across every project. Changing them affects all governed runs, regardless of which project is active."
            }
            crate::credentials::CredentialsSettings {}

            // ── Chat assistant model (cross-project) ──────────────────────────
            // The in-app chat is a GLOBAL assistant, so its model is an app-level
            // setting that applies to every project (not a per-project step).
            p { class: "section-label settings-label", "Chat assistant model" }
            ChatModelSetting {}

            // ── Section 2: This project ───────────────────────────────────────
            // All settings below are scoped to the currently active project. Hidden entirely in
            // the home/global-only view (reached before any project is open).
            if !global_only {
            h2 { class: "settings-section-heading", "This project" }
            p { class: "proj-settings-scope-note",
                "These settings apply to the active project and affect all governed runs within it."
            }

            {match &proj {
                None => rsx! {
                    p { class: "section-hint", "Create or select a project to configure project-level settings." }
                    p { class: "section-label settings-label", "Limits" }
                    p { class: "section-hint", "Create or select a project to set limits." }
                },
                Some(p) => {
                    let p_owned = p.clone();
                    rsx! {
                        // ── Inspection settings (per-project) ──────────────────
                        // The one shared component (finder, models, backend, client engagement,
                        // client name), the same one the inspection start screen and Review >
                        // Settings mount. It reads the project, so the three cannot disagree.
                        p { class: "section-label settings-label", "Inspection settings" }
                        // A key is only honoured among siblings in a list, so the host is
                        // rendered as a list of one: another project is a fresh host.
                        for project_id in [p_owned.id.clone()] {
                            inspection_settings::InspectionSettingsHost {
                                key: "{project_id}",
                                project_id: project_id.clone(),
                                run_in_flight: jobs
                                    .is_some_and(|jobs| jobs.of(Some(&project_id)).is_some()),
                            }
                        }

                        // ── Suggested model levels ────────────────────────────
                        p { class: "section-label settings-label", "Suggested model levels" }
                        rules::ModelProfileEditor { project: p_owned.clone(), refresh }

                        // ── Fleet model bands ─────────────────────────────────
                        p { class: "section-label settings-label", "Fleet model bands" }
                        rules::TierMapEditor { project: p_owned.clone() }

                        // ── Helper-agent models ───────────────────────────────
                        p { class: "section-label settings-label", "Helper-agent models" }
                        rules::StepModelsEditor { project: p_owned.clone() }

                        // ── L3 agentic code review ────────────────────────────
                        if crate::features::on(crate::features::Feature::GovernedDevelopment) {
                        p { class: "section-label settings-label", "L3 AI code review" }
                        rules::L3ReviewEditor { project: p_owned.clone() }
                        }

                        // ── Stall thresholds ──────────────────────────────────
                        if crate::features::on(crate::features::Feature::GovernedDevelopment) {
                        p { class: "section-label settings-label", "Stall thresholds" }
                        rules::StallThresholdsEditor { project: p_owned.clone() }
                        }

                        // ── Limits (#673): every limit the console uses, with its default ──
                        p { class: "section-label settings-label", "Limits" }
                        for project_id in [p_owned.id.clone()] {
                            settings::limits::LimitsSection {
                                key: "{project_id}",
                                project_id: project_id.clone(),
                            }
                        }

                        // ── Commit / PR gate (#65): bypass mode + per-rule toggles ──
                        if crate::features::on(crate::features::Feature::RepoGitWrites) {
                        p { class: "section-label settings-label", "Commit / PR gate" }
                        crate::vcs_settings::VcsGateSettings { project_id: p_owned.id.clone() }
                        }

                        // ── Soft context (#112): the product brief + operating principles that
                        // feed agent grounding and travel with the project export ──
                        p { class: "section-label settings-label", "Soft context" }
                        ProductBriefEditor { project: p_owned.clone(), refresh }
                        OperatingPrinciplesEditor { project: p_owned.clone(), refresh }
                        if crate::features::on(crate::features::Feature::DesignCanvas) {
                            HierarchySchemaEditor { project: p_owned.clone(), refresh }
                        }
                        MemoryEditor { project: p_owned.clone(), refresh }
                    }
                }
            }}
            }
        }
    }
}
