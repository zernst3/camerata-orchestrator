use super::*;
use crate::cockpit::inspection_settings::{ChangeModelDialog, HttpInspectionIo, InspectionIo};
use camerata_api_types::model_lock::{InspectionModelLock, InspectionRole};
use camerata_ui_core::inspection_settings::{lock_line, SaveFailure};

/// The line beside a row of [`StepModelsEditor`] whose model the project is locked to (#1612):
/// `None` for a step no inspection model comes from, and for a project with no lock.
fn step_lock_line(lock: Option<&InspectionModelLock>, step_key: &str) -> Option<String> {
    lock_line(lock, InspectionRole::from_step_key(step_key)?)
}

/// Model Efficiency Profile selector + Apply button with confirm popup.
///
/// Shows a profile picker (MaxEfficiency / Balanced / MaxQuality / Custom).
/// On Apply: fetches the preview, shows a confirm popup listing the per-entry
/// `current -> new` changes + count of entries affected, then on confirm POSTs apply.
/// After apply the per-entry editors still allow manual override.
#[component]
pub(in crate::cockpit) fn ModelProfileEditor(
    project: ProjectView,
    refresh: Signal<u32>,
) -> Element {
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();
    let pid = project.id.clone();

    let profile_options = [
        ("balanced", "Balanced", "Opus/Sonnet/Haiku via Claude subscription. Reliable and caching-efficient."),
        ("max_efficiency", "Max Efficiency", "Opus orchestrates; free OpenRouter models fill balanced/fast/steps. Quota relief with paid fallback."),
        ("max_quality", "Max Quality", "Opus/Sonnet throughout; L3 review on. Highest quality, most subscription usage."),
        ("custom", "Custom", "No cascade. You own every entry."),
    ];

    let current_profile = project.model_profile.clone();
    let selected_profile = use_signal(|| current_profile.clone());
    let applying = use_signal(|| false);

    // Confirm popup state.
    let confirm_open = use_signal(|| false);
    let preview_data: Signal<Option<serde_json::Value>> = use_signal(|| None);

    rsx! {
        div { class: "tier-map-editor model-profile-editor",
            p { class: "tier-map-heading", "Suggested model levels" }
            p { class: "section-hint tier-map-hint",
                "Applying a profile cascades concrete model assignments to ALL entry points \
                 (fleet model bands, helper-agent models, L3). A confirm popup shows current \u{2192} new changes \
                 before applying. After apply, per-entry editors still allow manual override."
            }

            div { class: "profile-selector-list",
                for (value, label, desc) in profile_options.iter() {
                    {
                        let v = value.to_string();
                        let is_current = current_profile == *value;
                        let is_selected = selected_profile() == *value;
                        rsx! {
                            label {
                                key: "{value}",
                                class: if is_selected { "profile-option profile-option-selected" } else { "profile-option" },
                                // Hidden radio — card border highlights selection; onclick on
                                // the label element fires the onchange because it wraps the input.
                                input {
                                    r#type: "radio",
                                    name: "model-profile",
                                    value: "{value}",
                                    checked: is_selected,
                                    onchange: {
                                        let mut selected_profile = selected_profile;
                                        move |_| selected_profile.set(v.clone())
                                    },
                                }
                                div { class: "profile-option-label-row",
                                    span { class: "profile-option-label", "{label}" }
                                    if is_current {
                                        span { class: "profile-option-active-badge", "active" }
                                    }
                                }
                                span { class: "profile-option-desc", "{desc}" }
                            }
                        }
                    }
                }
            }

            div { class: "profile-apply-row",
                button {
                    class: "btn-run",
                    disabled: applying() || selected_profile() == "custom",
                    title: if selected_profile() == "custom" { "Custom profile: no cascade to apply. Edit entries directly below." } else { "Preview and apply this profile" },
                    onclick: move |_| {
                        let sel = selected_profile();
                        if sel == "custom" { return; }
                        let pid = pid.clone();
                        let mut applying = applying;
                        let mut confirm_open = confirm_open;
                        let mut preview_data = preview_data;
                        applying.set(true);
                        spawn(async move {
                            let data = preview_model_profile(&pid, &sel).await;
                            preview_data.set(data);
                            confirm_open.set(true);
                            applying.set(false);
                        });
                    },
                    if applying() { "Loading preview\u{2026}" } else { "Apply profile\u{2026}" }
                }
            }

            // Confirm popup
            if confirm_open() {
                {
                    let sel = selected_profile();
                    let pid2 = project.id.clone();
                    let preview = preview_data();
                    let mut confirm_open = confirm_open;
                    let refresh = refresh;

                    // Build the change list from the preview.
                    let (change_lines, affected_count) = build_change_summary(&project, &preview);

                    rsx! {
                        div { class: "profile-confirm-overlay",
                            div { class: "profile-confirm-modal",
                                p { class: "profile-confirm-title", "Apply \u{201c}{sel}\u{201d} profile?" }
                                p { class: "profile-confirm-count", "{affected_count} entries will change" }
                                div { class: "profile-confirm-changes",
                                    for (i, line) in change_lines.iter().enumerate() {
                                        p { key: "{i}", class: "profile-confirm-change-row", "{line}" }
                                    }
                                }
                                div { class: "profile-confirm-actions",
                                    button {
                                        class: "btn-run",
                                        onclick: move |_| {
                                            let sel2 = sel.clone();
                                            let pid3 = pid2.clone();
                                            let toasts = toasts;
                                            let mut confirm_open = confirm_open;
                                            let mut refresh = refresh;
                                            confirm_open.set(false);
                                            spawn(async move {
                                                let result = apply_model_profile(&pid3, &sel2).await;
                                                if result.as_ref().and_then(|v| v.get("ok")).and_then(|b| b.as_bool()).unwrap_or(false) {
                                                    crate::toast::push_toast(toasts, crate::toast::ToastKind::Info, "Profile applied.");
                                                    refresh += 1;
                                                } else {
                                                    crate::toast::push_toast(toasts, crate::toast::ToastKind::Error, "Could not apply profile.");
                                                }
                                            });
                                        },
                                        "Confirm"
                                    }
                                    button {
                                        class: "btn-restart",
                                        onclick: move |_| confirm_open.set(false),
                                        "Cancel"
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

/// Build the human-readable change summary for the confirm popup.
/// Returns (lines, affected_count).
pub(super) fn build_change_summary(
    project: &ProjectView,
    preview: &Option<serde_json::Value>,
) -> (Vec<String>, usize) {
    let Some(v) = preview else {
        return (vec!["Preview unavailable.".to_string()], 0);
    };
    if v.get("noop").and_then(|b| b.as_bool()).unwrap_or(false) {
        return (vec!["Custom profile: no changes.".to_string()], 0);
    }
    let Some(a) = v.get("assignments") else {
        return (vec!["No assignments in preview.".to_string()], 0);
    };

    let mut lines = Vec::new();
    let mut count = 0usize;

    // Tier map
    if let Some(tm) = a.get("tier_map") {
        let new_strongest = tm.get("strongest").and_then(|v| v.as_str()).unwrap_or("");
        let cur_strongest = &project.tier_map.strongest;
        if new_strongest != cur_strongest {
            lines.push(format!(
                "tier.strongest: {} \u{2192} {}",
                cur_strongest, new_strongest
            ));
            count += 1;
        }
        let new_balanced = tier_chain_str(tm.get("balanced"));
        let cur_balanced = project.tier_map.balanced.join(", ");
        if new_balanced != cur_balanced {
            lines.push(format!(
                "tier.balanced: {} \u{2192} {}",
                cur_balanced, new_balanced
            ));
            count += 1;
        }
        let new_fast = tier_chain_str(tm.get("fast"));
        let cur_fast = project.tier_map.fast.join(", ");
        if new_fast != cur_fast {
            lines.push(format!("tier.fast: {} \u{2192} {}", cur_fast, new_fast));
            count += 1;
        }
    }

    // Step models
    if let Some(sm) = a.get("step_models") {
        // The inspection models (scan, calibration, fix) are not here: applying a profile keeps
        // them, so the popup must not offer them as a change.
        let steps = [
            ("research_chat", &project.step_models.research_chat),
            ("story_authoring", &project.step_models.story_authoring),
            ("decomposition", &project.step_models.decomposition),
            ("escalation", &project.step_models.escalation),
            ("clarification", &project.step_models.clarification),
        ];
        for (key, cur) in steps.iter() {
            let new_val = sm.get(key).and_then(|v| v.as_str()).unwrap_or("");
            if new_val != cur.as_str() {
                lines.push(format!("step.{}: {} \u{2192} {}", key, cur, new_val));
                count += 1;
            }
        }
    }

    // L3
    if let Some(l3) = a.get("l3_review") {
        let new_enabled = l3.get("enabled").and_then(|v| v.as_bool()).unwrap_or(false);
        let cur_enabled = project.l3_review.enabled;
        if new_enabled != cur_enabled {
            lines.push(format!(
                "l3.enabled: {} \u{2192} {}",
                cur_enabled, new_enabled
            ));
            count += 1;
        }
        let new_model = l3.get("model").and_then(|v| v.as_str()).unwrap_or("");
        let cur_model = project.l3_review.model.as_str();
        if new_model != cur_model {
            lines.push(format!(
                "l3.model: {} \u{2192} {}",
                if cur_model.is_empty() {
                    "(balanced fallback)"
                } else {
                    cur_model
                },
                if new_model.is_empty() {
                    "(balanced fallback)"
                } else {
                    new_model
                }
            ));
            count += 1;
        }
    }

    if lines.is_empty() {
        lines.push("No changes (all entries already match).".to_string());
    }

    (lines, count)
}

pub(super) fn tier_chain_str(v: Option<&serde_json::Value>) -> String {
    match v {
        Some(serde_json::Value::Array(arr)) => arr
            .iter()
            .filter_map(|s| s.as_str())
            .collect::<Vec<_>>()
            .join(", "),
        Some(serde_json::Value::String(s)) => s.clone(),
        _ => String::new(),
    }
}

/// Fleet-model-band editor (#63): a compact dev-console for the project's fast / balanced /
/// strongest / designer(vision) model bindings. Reads from `project.tier_map` and POSTs to
/// `POST /api/projects/:id/tier-map` (patch semantics: all bands sent each save).
/// The Designer (vision) subsection also POSTs to `POST /api/projects/:id/vision-enabled`.
///
/// Placed in the Rules window as a distinct settings section — it is NOT part of the
/// ruleset (no rule ids, no options, no emit target). It controls which model the fleet
/// uses per-task-tier.
#[component]
pub(in crate::cockpit) fn TierMapEditor(project: ProjectView) -> Element {
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();
    let pid = project.id.clone();
    let pid_vision = project.id.clone();
    // Local editable copies. fast/balanced are ordered chains (Vec<String>).
    // strongest stays a single model id. vision is a chain (Vec<String>), may be empty.
    let mut fast = use_signal(|| project.tier_map.fast.clone());
    let mut balanced = use_signal(|| project.tier_map.balanced.clone());
    let mut strongest = use_signal(|| project.tier_map.strongest.clone());
    // Designer (vision) band state.
    let vision_chain = use_signal(|| project.tier_map.vision.clone());
    let mut vision_enabled = use_signal(|| project.vision_enabled);
    let mut saving_vision_toggle = use_signal(|| false);
    let mut saving = use_signal(|| false);
    // Model registry for dropdowns (same source as StepModelsEditor and L3ReviewEditor).
    let models = use_resource(|| async move { fetch_audit_models().await });
    let models = models.read().clone().flatten();

    rsx! {
        div { class: "tier-map-editor",
            p { class: "tier-map-heading", "Fleet model bands" }
            p { class: "section-hint tier-map-hint",
                "Maps each capability band to a model chain. The fast and balanced bands support \
                 multiple models: the primary is tried first; on a retryable error (429, 5xx, timeout) \
                 the next model in the chain is tried automatically. Strongest stays a single model. \
                 Changes take effect from the next run onward."
            }
            div { class: "tier-map-rows",
                // Fast band — chain editor with select dropdowns
                div { class: "tier-map-row tier-map-chain-row",
                    label { class: "tier-map-band-label tier-map-fast", "Fast \u{00b7} Quick engineer" }
                    span {
                        class: "tier-map-band-desc",
                        "High-throughput work: tests, simple edits."
                    }
                    div { class: "tier-chain-list",
                        for (i, _model) in fast().iter().enumerate() {
                            {
                                let models_i = models.clone();
                                let cur = fast()[i].clone();
                                rsx! {
                                    div { key: "{i}", class: "tier-chain-entry",
                                        if let Some(ref m) = models_i {
                                            select {
                                                class: "tier-map-input run-model-select tier-chain-select",
                                                disabled: saving(),
                                                onchange: {
                                                    let mut fast = fast;
                                                    move |e: dioxus::prelude::Event<dioxus::prelude::FormData>| {
                                                        let mut v = fast();
                                                        if let Some(entry) = v.get_mut(i) {
                                                            *entry = e.value();
                                                        }
                                                        fast.set(v);
                                                    }
                                                },
                                                for (group_label , opts) in m.grouped().into_iter() {
                                                    optgroup { label: "{group_label}",
                                                        for opt in opts.into_iter() {
                                                            option {
                                                                value: "{opt.id}",
                                                                selected: cur == opt.id,
                                                                "{opt.label}"
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        } else {
                                            input {
                                                class: "tier-map-input addressee-input tier-chain-input",
                                                r#type: "text",
                                                placeholder: "model id",
                                                value: "{cur}",
                                                oninput: {
                                                    let mut fast = fast;
                                                    move |e: dioxus::prelude::Event<dioxus::prelude::FormData>| {
                                                        let mut v = fast();
                                                        if let Some(entry) = v.get_mut(i) {
                                                            *entry = e.value();
                                                        }
                                                        fast.set(v);
                                                    }
                                                },
                                            }
                                        }
                                        if fast().len() > 1 {
                                            button {
                                                class: "btn-edit-sm tier-chain-remove",
                                                title: "Remove this model from the chain",
                                                onclick: {
                                                    let mut fast = fast;
                                                    move |_| {
                                                        let mut v = fast();
                                                        if i < v.len() { v.remove(i); }
                                                        fast.set(v);
                                                    }
                                                },
                                                "\u{2715}"
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        button {
                            class: "btn-edit-sm tier-chain-add",
                            onclick: {
                                // Default new chain entry: first model in registry, or empty string.
                                let default_id = models.as_ref()
                                    .and_then(|m| m.models.first())
                                    .map(|m| m.id.clone())
                                    .unwrap_or_default();
                                move |_| {
                                    let mut v = fast();
                                    v.push(default_id.clone());
                                    fast.set(v);
                                }
                            },
                            "\u{002b} Add fallback"
                        }
                    }
                }
                // Balanced band — chain editor with select dropdowns
                div { class: "tier-map-row tier-map-chain-row",
                    label { class: "tier-map-band-label tier-map-balanced", "Balanced \u{00b7} Mid engineer" }
                    span {
                        class: "tier-map-band-desc",
                        "Most engineering tasks."
                    }
                    div { class: "tier-chain-list",
                        for (i, _model) in balanced().iter().enumerate() {
                            {
                                let models_i = models.clone();
                                let cur = balanced()[i].clone();
                                rsx! {
                                    div { key: "{i}", class: "tier-chain-entry",
                                        if let Some(ref m) = models_i {
                                            select {
                                                class: "tier-map-input run-model-select tier-chain-select",
                                                disabled: saving(),
                                                onchange: {
                                                    let mut balanced = balanced;
                                                    move |e: dioxus::prelude::Event<dioxus::prelude::FormData>| {
                                                        let mut v = balanced();
                                                        if let Some(entry) = v.get_mut(i) {
                                                            *entry = e.value();
                                                        }
                                                        balanced.set(v);
                                                    }
                                                },
                                                for (group_label , opts) in m.grouped().into_iter() {
                                                    optgroup { label: "{group_label}",
                                                        for opt in opts.into_iter() {
                                                            option {
                                                                value: "{opt.id}",
                                                                selected: cur == opt.id,
                                                                "{opt.label}"
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        } else {
                                            input {
                                                class: "tier-map-input addressee-input tier-chain-input",
                                                r#type: "text",
                                                placeholder: "model id",
                                                value: "{cur}",
                                                oninput: {
                                                    let mut balanced = balanced;
                                                    move |e: dioxus::prelude::Event<dioxus::prelude::FormData>| {
                                                        let mut v = balanced();
                                                        if let Some(entry) = v.get_mut(i) {
                                                            *entry = e.value();
                                                        }
                                                        balanced.set(v);
                                                    }
                                                },
                                            }
                                        }
                                        if balanced().len() > 1 {
                                            button {
                                                class: "btn-edit-sm tier-chain-remove",
                                                title: "Remove this model from the chain",
                                                onclick: {
                                                    let mut balanced = balanced;
                                                    move |_| {
                                                        let mut v = balanced();
                                                        if i < v.len() { v.remove(i); }
                                                        balanced.set(v);
                                                    }
                                                },
                                                "\u{2715}"
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        button {
                            class: "btn-edit-sm tier-chain-add",
                            onclick: {
                                let default_id = models.as_ref()
                                    .and_then(|m| m.models.first())
                                    .map(|m| m.id.clone())
                                    .unwrap_or_default();
                                move |_| {
                                    let mut v = balanced();
                                    v.push(default_id.clone());
                                    balanced.set(v);
                                }
                            },
                            "\u{002b} Add fallback"
                        }
                    }
                }
                // Strongest band — single model select
                div { class: "tier-map-row",
                    label { class: "tier-map-band-label tier-map-strongest", "Strongest \u{00b7} Lead / orchestrator" }
                    span {
                        class: "tier-map-band-desc",
                        "Plans, delegates, reconciles, does the hardest engineering, and is the escalation target when workers get stuck."
                    }
                    if let Some(ref m) = models {
                        select {
                            class: "tier-map-input run-model-select",
                            disabled: saving(),
                            onchange: move |e| strongest.set(e.value()),
                            for (group_label , opts) in m.grouped().into_iter() {
                                optgroup { label: "{group_label}",
                                    for opt in opts.into_iter() {
                                        option {
                                            value: "{opt.id}",
                                            selected: strongest() == opt.id,
                                            "{opt.label}"
                                        }
                                    }
                                }
                            }
                        }
                    } else {
                        input {
                            class: "tier-map-input addressee-input",
                            r#type: "text",
                            placeholder: "e.g. claude-opus-5",
                            value: "{strongest}",
                            oninput: move |e| strongest.set(e.value()),
                        }
                    }
                }
            }
            button {
                class: "btn-run",
                disabled: saving(),
                onclick: move |_| {
                    let pid = pid.clone();
                    // Filter out empty entries from the chains.
                    let fast_chain: Vec<String> = fast().into_iter()
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect();
                    let balanced_chain: Vec<String> = balanced().into_iter()
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect();
                    let strongest_val = strongest().trim().to_string();
                    if fast_chain.is_empty() || balanced_chain.is_empty() || strongest_val.is_empty() {
                        crate::toast::push_toast(toasts, crate::toast::ToastKind::Warning, "Each tier requires at least one model id.");
                        return;
                    }
                    // Include the current vision chain in the save (may be empty).
                    let vision_chain_val: Vec<String> = vision_chain().into_iter()
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect();
                    let map = TierMapView {
                        fast: fast_chain,
                        balanced: balanced_chain,
                        strongest: strongest_val,
                        vision: vision_chain_val,
                    };
                    saving.set(true);
                    spawn(async move {
                        if set_project_tier_map(&pid, &map).await {
                            crate::toast::push_toast(toasts, crate::toast::ToastKind::Info, "Fleet model bands saved.");
                        } else {
                            crate::toast::push_toast(toasts, crate::toast::ToastKind::Error, "Could not save fleet model bands.");
                        }
                        saving.set(false);
                    });
                },
                if saving() { "Saving\u{2026}" } else { "Save fleet model bands" }
            }

            // ── Designer (vision) band ─────────────────────────────────────────
            // Visually separated from the logic tiers. Controls the optional
            // multimodal/Designer step: a project-wide toggle + a model select.
            div { class: "tier-map-vision-section",
                p { class: "tier-map-heading",
                    "Designer (vision)"
                    span {
                        class: "info-icon",
                        "\u{24d8}"
                        span { class: "info-tip", "Optional, project-wide. Handles visual/design work: turns design requirements into an HTML/Tailwind mockup that an engineering tier then implements. Any model can be selected; multimodal models handle visual input best." }
                    }
                }
                // Enable/disable toggle
                div { class: "tier-map-row vision-toggle-row",
                    label { class: "tier-map-band-label tier-map-designer", "Enable" }
                    input {
                        r#type: "checkbox",
                        class: "l3-review-checkbox",
                        checked: vision_enabled(),
                        disabled: saving_vision_toggle(),
                        onchange: move |e| {
                            let en = e.checked();
                            vision_enabled.set(en);
                            let pid = pid_vision.clone();
                            saving_vision_toggle.set(true);
                            spawn(async move {
                                if set_project_vision_enabled(&pid, en).await {
                                    crate::toast::push_toast(
                                        toasts,
                                        crate::toast::ToastKind::Info,
                                        if en { "Designer (vision) band enabled." }
                                        else { "Designer (vision) band disabled." },
                                    );
                                } else {
                                    crate::toast::push_toast(
                                        toasts,
                                        crate::toast::ToastKind::Error,
                                        "Could not update vision-enabled setting.",
                                    );
                                }
                                saving_vision_toggle.set(false);
                            });
                        },
                    }
                    span { class: "l3-review-toggle-hint",
                        if vision_enabled() { "On \u{2014} Designer band is available." }
                        else { "Off \u{2014} Designer band is inactive." }
                    }
                }
                // Designer model select — all models (any model can be selected;
                // multimodal models handle visual input best).
                div { class: "tier-map-row",
                    label { class: "tier-map-band-label tier-map-designer", "Model" }
                    if let Some(ref m) = models {
                        {
                            let all_groups = m.grouped();
                            let cur = vision_chain().into_iter().next().unwrap_or_default();
                            rsx! {
                                select {
                                    class: "tier-map-input run-model-select",
                                    // Disabled when vision band is off or saving
                                    disabled: !vision_enabled() || saving() || saving_vision_toggle(),
                                    onchange: {
                                        let mut vision_chain = vision_chain;
                                        move |e: dioxus::prelude::Event<dioxus::prelude::FormData>| {
                                            let val = e.value();
                                            if val.is_empty() {
                                                vision_chain.set(vec![]);
                                            } else {
                                                vision_chain.set(vec![val]);
                                            }
                                        }
                                    },
                                    option {
                                        value: "",
                                        selected: cur.is_empty(),
                                        "— none —"
                                    }
                                    for (group_label , opts) in all_groups.into_iter() {
                                        optgroup { label: "{group_label}",
                                            for opt in opts.into_iter() {
                                                option {
                                                    value: "{opt.id}",
                                                    selected: cur == opt.id,
                                                    "{opt.label}"
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    } else {
                        input {
                            class: "tier-map-input addressee-input",
                            r#type: "text",
                            placeholder: "vision model id (optional)",
                            disabled: !vision_enabled(),
                            value: "{vision_chain().into_iter().next().unwrap_or_default()}",
                            oninput: {
                                let mut vision_chain = vision_chain;
                                move |e: dioxus::prelude::Event<dioxus::prelude::FormData>| {
                                    let val = e.value();
                                    if val.is_empty() {
                                        vision_chain.set(vec![]);
                                    } else {
                                        vision_chain.set(vec![val]);
                                    }
                                }
                            },
                        }
                    }
                }
            }
        }
    }
}

/// Per-step model editor: one labeled `<select>` per NON-FLEET AI step (audit,
/// calibration, fix, research chat, story authoring, decomposition, escalation, clarification).
/// The fix row alone offers "Default" (an empty model id): its default is decided at run time by
/// the `fix_on_haiku` efficiency switch, so it is not seeded with a model like the others.
///
/// Reads each current value from `project.step_models` and saves on change via
/// `POST /api/projects/:id/step-models` (one step per round-trip — patch semantics, mirrors
/// the per-step server endpoint). The dropdown options come from `GET /api/models` (the
/// same source the tier-map / audit selectors use). The project id is the scoped id from
/// the passed-in `ProjectView`, so each save targets exactly this project.
#[component]
pub(in crate::cockpit) fn StepModelsEditor(project: ProjectView) -> Element {
    let models = use_resource(|| async move { fetch_audit_models().await });
    let models = models.read().clone().flatten();

    // The (step-key, human label, current model id, tooltip hint, unset label) tuples, in
    // display order. Only a step with an unset label may be left with no model.
    let sm = &project.step_models;
    let fix_hint = format!(
        "Writes one concrete fix per finding after calibration. Default: {}, or the calibration model when the fix_on_haiku efficiency measure is off.",
        camerata_api_types::project::fix_stage_haiku_display_name()
    );
    let rows: Vec<(&'static str, &'static str, String, String, Option<&'static str>)> = vec![
        ("audit", "Audit", sm.audit.clone(),
            "Onboarding scan that proposes governance rules for this project.".to_string(), None),
        ("calibration", "Calibration", sm.calibration.clone(),
            "Onboarding calibration: fine-tunes the proposed rule set to the project's actual patterns.".to_string(), None),
        ("fix", "Fix", sm.fix.clone(),
            fix_hint, Some("Default")),
        // NOTE: Research chat (the global assistant) is intentionally NOT listed here. Its model
        // is now an APP-LEVEL (cross-project) setting — see the "Chat assistant model" selector in
        // the cross-project Settings section. The `step_models.research_chat` field is retained for
        // back-compat but is no longer surfaced per-project nor used to resolve the chat model.
        ("story_authoring", "Story authoring", sm.story_authoring.clone(),
            "The author-a-story screen: structures requirements into a governed work item.".to_string(), None),
        ("decomposition", "Decomposition", sm.decomposition.clone(),
            "Splits a story or issue into sub-issues for parallel fleet execution.".to_string(), None),
        ("escalation", "Escalation", sm.escalation.clone(),
            "Restates your escalation answer as a resume directive the fleet can act on.".to_string(), None),
        ("clarification", "Clarification", sm.clarification.clone(),
            "Generates the investigation clarification questions sent to the requester.".to_string(), None),
    ];

    rsx! {
        div { class: "tier-map-editor step-models-editor",
            p { class: "tier-map-heading", "Helper-agent models" }
            p { class: "section-hint tier-map-hint",
                "The model each non-fleet AI step uses for THIS project. Once set, the project's \
                 value is authoritative (no environment fallback). Audit and calibration still let \
                 an explicit per-run pick override this default; the other steps use it directly. \
                 The chat assistant is global \u{2014} its model is set in the cross-project section. \
                 Each change saves immediately."
            }
            div { class: "tier-map-rows",
                for (step_key , label , current , hint , unset_label) in rows.into_iter() {
                    StepModelRow {
                        key: "{project.id}-{step_key}",
                        project_id: project.id.clone(),
                        step_key,
                        label,
                        current,
                        hint,
                        unset_label,
                        models: models.clone(),
                        locked_line: step_lock_line(project.inspection_models.as_ref(), step_key),
                    }
                }
            }
        }
    }
}

/// The review gallery's picture of the inspection model rows of the Rules view, on `project`.
#[component]
pub(crate) fn StepModelRowsPicture(project: ProjectView) -> Element {
    let ids = ["claude-opus-5-5", "claude-sonnet-5-5", "claude-haiku-5-5"];
    let models: Option<AuditModelsResp> = serde_json::from_value(serde_json::json!({
        "models": ids.map(|id| serde_json::json!({
            "label": camerata_api_types::project::model_display_name(id),
            "id": id,
            "provider": "claude",
        })),
    }))
    .ok();
    let rows = [
        ("audit", "Scan", project.step_models.audit.clone()),
        (
            "calibration",
            "Calibration",
            project.step_models.calibration.clone(),
        ),
        ("fix", "Fix", project.step_models.fix.clone()),
    ];
    rsx! {
        div { class: "tier-map-rows",
            for (step_key , label , current) in rows {
                StepModelRow {
                    key: "{step_key}",
                    project_id: project.id.clone(),
                    step_key,
                    label,
                    current,
                    hint: "Saved to this project.".to_string(),
                    unset_label: None,
                    models: models.clone(),
                    locked_line: step_lock_line(project.inspection_models.as_ref(), step_key),
                }
            }
        }
    }
}

/// One row of [`StepModelsEditor`]: a label + a model `<select>` that POSTs the chosen model
/// for its single step on change. Self-contained (owns its local selection + saving signals)
/// so a save on one step never touches another. `unset_label`, when given, adds a first option
/// with an empty model id (the step's run-time default; only the fix step has one).
#[component]
pub(in crate::cockpit) fn StepModelRow(
    project_id: String,
    step_key: &'static str,
    label: &'static str,
    current: String,
    hint: String,
    unset_label: Option<&'static str>,
    models: Option<AuditModelsResp>,
    locked_line: Option<String>,
) -> Element {
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();
    let mut selected = use_signal(|| current.clone());
    let mut saving = use_signal(|| false);
    // What the project holds, which a cancelled change goes back to.
    let mut held = use_signal(|| current.clone());
    let mut line = use_signal(|| locked_line.clone());
    // A change to a locked model waiting for the answer: the value picked, old and new model.
    let mut pending = use_signal(|| None::<(String, String, String)>);
    // Rebuilds the select after a cancel, so it shows the held model and not the pick.
    let mut epoch = use_signal(|| 0u32);
    let role_step = InspectionRole::from_step_key(step_key).is_some();

    // One write of an inspection role's model; a locked one asks first.
    let write_project = project_id.clone();
    let write_role = use_callback(move |(model, confirmed): (String, bool)| {
        let pid = write_project.clone();
        saving.set(true);
        spawn(async move {
            match HttpInspectionIo
                .set_step(&pid, step_key, &model, confirmed)
                .await
            {
                Ok(updated) => {
                    let stored = match step_key {
                        "audit" => updated.step_models.audit.clone(),
                        "calibration" => updated.step_models.calibration.clone(),
                        _ => updated.step_models.fix.clone(),
                    };
                    selected.set(stored.clone());
                    held.set(stored);
                    line.set(step_lock_line(updated.inspection_models.as_ref(), step_key));
                    crate::toast::push_toast(
                        toasts,
                        crate::toast::ToastKind::Info,
                        format!("{label} model saved."),
                    );
                }
                Err(SaveFailure::ConfirmNeeded {
                    old_model,
                    new_model,
                }) if !confirmed => {
                    pending.set(Some((model, old_model, new_model)));
                }
                Err(_) => {
                    selected.set(held());
                    epoch += 1;
                    crate::toast::push_toast(
                        toasts,
                        crate::toast::ToastKind::Error,
                        format!("Could not save {label} model."),
                    );
                }
            }
            saving.set(false);
        });
    });
    // A locked row always holds an exact model, so it offers no unset choice.
    let unset_label = unset_label.filter(|_| line().is_none() || held().is_empty());

    rsx! {
        div { class: "tier-map-row step-model-row",
            span { class: "step-model-label-wrap",
                label { class: "tier-map-band-label", "{label}" }
                span {
                    class: "info-icon",
                    "\u{24d8}"
                    span { class: "info-tip", "{hint}" }
                }
            }
            if let Some(m) = models {
                select {
                    key: "{step_key}-{epoch}",
                    id: "helper-model-{step_key}",
                    class: "tier-map-input run-model-select",
                    value: "{selected}",
                    disabled: saving() || pending().is_some(),
                    onchange: move |e| {
                        let model = e.value();
                        selected.set(model.clone());
                        if role_step {
                            write_role.call((model, false));
                            return;
                        }
                        let pid = project_id.clone();
                        saving.set(true);
                        spawn(async move {
                            if set_project_step_model(&pid, step_key, &model).await {
                                crate::toast::push_toast(toasts, crate::toast::ToastKind::Info, format!("{label} model saved."));
                            } else {
                                crate::toast::push_toast(toasts, crate::toast::ToastKind::Error, format!("Could not save {label} model."));
                            }
                            saving.set(false);
                        });
                    },
                    if let Some(unset) = unset_label {
                        option { value: "", selected: selected().is_empty(), "{unset}" }
                    }
                    for (group_label , opts) in m.grouped().into_iter() {
                        optgroup { label: "{group_label}",
                            for opt in opts.into_iter() {
                                option {
                                    value: "{opt.id}",
                                    selected: selected() == opt.id,
                                    "{opt.label}"
                                }
                            }
                        }
                    }
                }
            }
            if let Some(text) = line() {
                span { class: "audit-model-hint step-model-lock", "{text}" }
            }
            if let Some((model, old_model, new_model)) = pending() {
                ChangeModelDialog {
                    old_model,
                    new_model,
                    on_confirm: move |_| {
                        pending.set(None);
                        write_role.call((model.clone(), true));
                    },
                    on_cancel: move |_| {
                        pending.set(None);
                        selected.set(held());
                        epoch += 1;
                    },
                }
            }
        }
    }
}

/// Stall-threshold editor: two numeric inputs (watched/interactive seconds and
/// routine/autonomous seconds). Saves to `POST /api/projects/:id/stall-thresholds`
/// via an explicit "Save thresholds" button (batch-save pattern like `TierMapEditor`).
#[component]
pub(in crate::cockpit) fn StallThresholdsEditor(project: ProjectView) -> Element {
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();
    let pid = project.id.clone();
    let mut watched = use_signal(|| project.stall_thresholds.watched_secs);
    let mut routine = use_signal(|| project.stall_thresholds.routine_secs);
    let mut saving = use_signal(|| false);

    rsx! {
        div { class: "tier-map-editor stall-thresholds-editor",
            p { class: "tier-map-heading", "Stall thresholds" }
            p { class: "section-hint tier-map-hint",
                "How long a run may be idle before Camerata flags it as stalled. \
                 Watched (interactive) runs are expected to respond faster; \
                 Routine (autonomous) runs have a longer grace period. \
                 Watched runs are ALERT-ONLY when stalled (you decide); \
                 Routine (autonomous) runs AUTO-CANCEL on stall by default \
                 (no one is watching them), after the generous grace period below."
            }
            div { class: "tier-map-rows",
                div { class: "tier-map-row",
                    label { class: "tier-map-band-label", "Watched (interactive) seconds" }
                    input {
                        class: "tier-map-input addressee-input",
                        r#type: "number",
                        min: "1",
                        value: "{watched}",
                        oninput: move |e| {
                            if let Ok(v) = e.value().parse::<u64>() {
                                if v > 0 { watched.set(v); }
                            }
                        },
                    }
                }
                div { class: "tier-map-row",
                    label { class: "tier-map-band-label", "Routine (autonomous) seconds" }
                    input {
                        class: "tier-map-input addressee-input",
                        r#type: "number",
                        min: "1",
                        value: "{routine}",
                        oninput: move |e| {
                            if let Ok(v) = e.value().parse::<u64>() {
                                if v > 0 { routine.set(v); }
                            }
                        },
                    }
                }
            }
            button {
                class: "btn-run",
                disabled: saving(),
                onclick: move |_| {
                    let (pid, w, r) = (pid.clone(), watched(), routine());
                    saving.set(true);
                    spawn(async move {
                        if set_project_stall_thresholds(&pid, w, r).await {
                            crate::toast::push_toast(toasts, crate::toast::ToastKind::Info, "Stall thresholds saved.");
                        } else {
                            crate::toast::push_toast(toasts, crate::toast::ToastKind::Error, "Could not save stall thresholds.");
                        }
                        saving.set(false);
                    });
                },
                if saving() { "Saving\u{2026}" } else { "Save thresholds" }
            }
        }
    }
}
