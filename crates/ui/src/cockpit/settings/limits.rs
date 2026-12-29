//! Settings, This project, **Limits** (#673): every number the console uses as a limit, with its
//! default and one sentence of help, saved per project.
//!
//! Four view buttons sit under the heading (Run limits, Effort, Context per role, Review table);
//! one panel shows at a time. Run limits is a list of rows (name, number field, unit, default,
//! help) and the Effort panel holds Automatic effort, the per-tier effort used when it is off and
//! each inspection stage's effort. Context per role (#710) and Review table (#711) are filled by
//! their own stories. Save limits sends the whole set; the server checks it again and a run reads
//! it at its next start. A field that is zero or not a whole number shows its message under the
//! row and Save limits is disabled until it is fixed.
//!
//! The registry (names, defaults, help, bounds and the checks) is
//! `camerata_api_types::limits`, shared with the server, so the screen and the run start cannot
//! disagree about what a valid value is.

use std::collections::BTreeMap;

use camerata_api_types::limits::{
    LimitKey, LimitsView, SaveLimitsReq, RESET_BUDGETS_NOTE, RESET_QUESTION, SAVED_MESSAGE,
};
use camerata_ui::app_folder::{use_app_folder_copy, AppFolder};
use dioxus::prelude::*;

use crate::cockpit::kept_forms::{save_form, use_field, NotSavedLine};
use crate::server_line::sent;

// The `data-control` marks the click tests find controls by. Named here, not written inline: an
// attribute written as a literal is part of the static template and never reaches the
// mutation stream the tests read.
const MARK_AUTOMATIC_EFFORT: &str = "limits-automatic-effort";
const MARK_CONFIRM: &str = "limits-confirm";
const MARK_EFFORT_PANEL: &str = "limits-effort-panel";
const MARK_REFUSED: &str = "limits-refused";
const MARK_RESET: &str = "limits-reset";
const MARK_RESET_CANCEL: &str = "limits-reset-cancel";
const MARK_RESET_CONFIRM: &str = "limits-reset-confirm";
const MARK_RETRY: &str = "limits-retry";
const MARK_RUN_PANEL: &str = "limits-run-panel";
const MARK_SAVE: &str = "limits-save";
const MARK_SAVE_ERROR: &str = "limits-save-error";
const MARK_STAGE_ROWS: &str = "limits-stage-rows";
const MARK_TIER_PICKERS: &str = "limits-tier-pickers";
const MARK_TIER_TAKES_EFFECT: &str = "limits-tier-takes-effect";

/// The four views under the Limits heading.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum LimitsPanel {
    Run,
    Effort,
    Context,
    Review,
}

impl LimitsPanel {
    const ALL: [LimitsPanel; 4] = [
        LimitsPanel::Run,
        LimitsPanel::Effort,
        LimitsPanel::Context,
        LimitsPanel::Review,
    ];

    fn label(self) -> &'static str {
        match self {
            LimitsPanel::Run => "Run limits",
            LimitsPanel::Effort => "Effort",
            LimitsPanel::Context => "Context per role",
            LimitsPanel::Review => "Review table",
        }
    }

    fn mark(self) -> &'static str {
        match self {
            LimitsPanel::Run => "limits-view-run",
            LimitsPanel::Effort => "limits-view-effort",
            LimitsPanel::Context => "limits-view-context",
            LimitsPanel::Review => "limits-view-review",
        }
    }
}

/// What the owner has typed and picked, before Save limits.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct LimitsDraft {
    /// Each run limit's field, as typed.
    pub(crate) typed: BTreeMap<LimitKey, String>,
    pub(crate) automatic_effort: bool,
    pub(crate) tier_effort: BTreeMap<String, String>,
    pub(crate) stage_effort: BTreeMap<String, String>,
}

impl LimitsDraft {
    /// The draft a loaded view starts from: every saved value, as text.
    pub(crate) fn from_view(view: &LimitsView) -> Self {
        Self {
            typed: view
                .rows
                .iter()
                .map(|r| (r.key, r.value.map(|v| v.to_string()).unwrap_or_default()))
                .collect(),
            automatic_effort: view.automatic_effort,
            tier_effort: view
                .tiers
                .iter()
                .map(|t| (t.id.clone(), t.value.clone()))
                .collect(),
            stage_effort: view
                .stages
                .iter()
                .map(|s| (s.id.clone(), s.value.clone()))
                .collect(),
        }
    }

    /// The message under a row whose field cannot be saved, if any.
    pub(crate) fn row_error(&self, key: LimitKey) -> Option<String> {
        let typed = self.typed.get(&key).map(String::as_str).unwrap_or("");
        key.spec().check_typed(typed).err()
    }

    /// The save request, or `None` while any field cannot be saved.
    pub(crate) fn request(&self) -> Option<SaveLimitsReq> {
        let mut run = BTreeMap::new();
        for key in LimitKey::ALL {
            let typed = self.typed.get(&key).map(String::as_str).unwrap_or("");
            run.insert(key, key.spec().check_typed(typed).ok()?);
        }
        Some(SaveLimitsReq {
            run,
            automatic_effort: self.automatic_effort,
            tier_effort: self.tier_effort.clone(),
            stage_effort: self.stage_effort.clone(),
        })
    }
}

fn limits_url(project_id: &str) -> String {
    format!("{}/api/projects/{project_id}/limits", crate::bff_base())
}

/// `GET /api/projects/:id/limits`. `None` = the limits could not be loaded.
pub(crate) async fn fetch_limits(project_id: &str) -> Option<LimitsView> {
    reqwest::get(limits_url(project_id))
        .await
        .ok()?
        .error_for_status()
        .ok()?
        .json()
        .await
        .ok()
}

/// `POST /api/projects/:id/limits`. `Err` carries the server's sentence when it gave one.
pub(crate) async fn save_limits(
    folder: &AppFolder,
    project_id: &str,
    req: &SaveLimitsReq,
) -> Result<LimitsView, Option<String>> {
    let resp = sent(
        folder,
        reqwest::Client::new()
            .post(limits_url(project_id))
            .json(req),
    )
    .await
    .map_err(|_| None)?;
    if resp.status().is_success() {
        return resp.json().await.map_err(|_| None);
    }
    let body: serde_json::Value = resp.json().await.unwrap_or_default();
    Err(body["error"].as_str().map(str::to_string))
}

/// The Limits section of the project scope in Settings.
#[component]
pub(crate) fn LimitsSection(project_id: String) -> Element {
    let app_folder = use_app_folder_copy();
    let toasts = try_use_context::<Signal<Vec<crate::toast::Toast>>>();
    let mut reload = use_signal(|| 0u32);
    let pid = project_id.clone();
    let loaded = use_resource(move || {
        let _ = reload();
        let pid = pid.clone();
        async move { fetch_limits(&pid).await }
    });
    let mut panel = use_signal(|| LimitsPanel::Run);
    let field = use_field(&project_id, "limits", || Option::<LimitsDraft>::None);
    let mut draft = field.text;
    let mut view = use_signal(|| Option::<LimitsView>::None);
    let mut saving = use_signal(|| false);
    let mut confirm_reset = use_signal(|| false);
    let mut save_error = use_signal(|| Option::<String>::None);

    // The first answer (or a retried one) seeds the draft; a later save replaces both.
    let state = loaded.read().clone();
    if let Some(Some(v)) = &state {
        if view.peek().is_none() {
            view.set(Some(v.clone()));
            // What was typed before a look at another screen stays.
            if *draft.peek() == *field.saved.peek() {
                draft.set(Some(LimitsDraft::from_view(v)));
            }
            let mut saved = field.saved;
            saved.set(Some(LimitsDraft::from_view(v)));
        }
    }

    let toast = move |kind: crate::toast::ToastKind, text: &str| {
        if let Some(list) = toasts {
            crate::toast::push_toast(list, kind, text.to_string());
        }
    };
    let pid_save = project_id.clone();
    let send = move |req: SaveLimitsReq, done: &'static str| {
        let pid = pid_save.clone();
        saving.set(true);
        save_error.set(None);
        let typed = draft.peek().clone();
        let (folder, to) = (app_folder(), pid.clone());
        save_form(
            &pid,
            async move { save_limits(&folder, &to, &req).await },
            move |answer| match answer {
                Ok(saved) => {
                    field.stored_as(&typed, Some(LimitsDraft::from_view(saved)));
                    toast(crate::toast::ToastKind::Info, done);
                }
                Err(_) => toast(crate::toast::ToastKind::Error, "Could not save limits."),
            },
            move |answer| {
                match answer {
                    Ok(saved) => view.set(Some(saved.clone())),
                    // The typed values stay; the server's sentence, when it gave one, shows.
                    Err(sentence) => save_error.set(sentence.clone()),
                }
                saving.set(false);
            },
        );
    };

    let body = match (&state, view(), draft()) {
        (Some(None), None, _) => rsx! {
            div { class: "limits-load-error",
                p { class: "section-hint", "Could not load limits." }
                button {
                    class: "btn-secondary",
                    "data-control": MARK_RETRY,
                    onclick: move |_| reload += 1,
                    "Try again"
                }
            }
        },
        (_, Some(v), Some(d)) => {
            let request = d.request();
            let can_save = request.is_some() && !saving();
            rsx! {
                if let Some(sentence) = v.refused.clone() {
                    p { class: "limits-refused", "data-control": MARK_REFUSED, "{sentence}" }
                }
                match panel() {
                    LimitsPanel::Run => rsx! { RunLimitsPanel { view: v.clone(), draft } },
                    LimitsPanel::Effort => rsx! { EffortPanel { view: v.clone(), draft } },
                    LimitsPanel::Context => rsx! {
                        p { class: "section-hint limits-later",
                            "Context limits per agent role are not set here yet."
                        }
                    },
                    LimitsPanel::Review => rsx! {
                        p { class: "section-hint limits-later",
                            "The review table is not set here yet."
                        }
                    },
                }
                if matches!(panel(), LimitsPanel::Run | LimitsPanel::Effort) {
                    if let Some(sentence) = save_error() {
                        p { class: "limit-error", "data-control": MARK_SAVE_ERROR, "{sentence}" }
                    }
                    div { class: "limits-actions",
                        button {
                            class: "btn-primary",
                            "data-control": MARK_SAVE,
                            disabled: !can_save,
                            onclick: {
                                let mut send = send.clone();
                                move |_| {
                                    if let Some(req) = request.clone() {
                                        send(req, SAVED_MESSAGE);
                                    }
                                }
                            },
                            "Save limits"
                        }
                        button {
                            class: "btn-secondary",
                            "data-control": MARK_RESET,
                            disabled: saving(),
                            onclick: move |_| confirm_reset.set(true),
                            "Reset to defaults"
                        }
                        NotSavedLine { when: field.is_unsaved() }
                    }
                    if confirm_reset() {
                        div { class: "limits-confirm", "data-control": MARK_CONFIRM,
                            p { "{RESET_QUESTION}" }
                            p { class: "section-hint", "{RESET_BUDGETS_NOTE}" }
                            button {
                                class: "btn-secondary",
                                "data-control": MARK_RESET_CANCEL,
                                onclick: move |_| confirm_reset.set(false),
                                "Cancel"
                            }
                            button {
                                class: "btn-primary",
                                "data-control": MARK_RESET_CONFIRM,
                                onclick: {
                                    let mut send = send.clone();
                                    move |_| {
                                        confirm_reset.set(false);
                                        send(
                                            SaveLimitsReq::defaults(),
                                            "Limits reset to their defaults. They apply from the next run start.",
                                        );
                                    }
                                },
                                "Reset"
                            }
                        }
                    }
                }
            }
        }
        _ => rsx! { p { class: "section-hint", "Loading..." } },
    };

    rsx! {
        div { class: "limits-section",
            div { class: "limits-views",
                for p in LimitsPanel::ALL {
                    button {
                        class: if panel() == p { "limits-view-btn selected" } else { "limits-view-btn" },
                        "data-control": p.mark(),
                        onclick: move |_| panel.set(p),
                        "{p.label()}"
                    }
                }
            }
            {body}
        }
    }
}

/// Run limits: one row per limit with its field, unit, default and help.
#[component]
fn RunLimitsPanel(view: LimitsView, draft: Signal<Option<LimitsDraft>>) -> Element {
    let Some(d) = draft() else {
        return rsx! {};
    };
    rsx! {
        div { class: "limits-rows", "data-control": MARK_RUN_PANEL,
            for row in view.rows.iter().cloned() {
                {
                    let key = row.key;
                    let spec = key.spec();
                    let typed = d.typed.get(&key).cloned().unwrap_or_default();
                    let error = d.row_error(key);
                    let input_mark = format!("limit-input-{}", key.id());
                    let error_mark = format!("limit-error-{}", key.id());
                    let input_class = if error.is_some() {
                        "tier-map-input limit-input invalid"
                    } else {
                        "tier-map-input limit-input"
                    };
                    rsx! {
                        div { class: "limit-row", key: "{key.id()}",
                            div { class: "limit-line",
                                label { class: "limit-name", "{row.label}" }
                                input {
                                    class: input_class,
                                    r#type: "text",
                                    inputmode: "numeric",
                                    "data-control": "{input_mark}",
                                    value: "{typed}",
                                    oninput: move |e| {
                                        let mut next = draft.peek().clone();
                                        if let Some(d) = next.as_mut() {
                                            d.typed.insert(key, e.value());
                                        }
                                        draft.set(next);
                                    },
                                }
                                span { class: "limit-unit", "{row.unit}" }
                                span { class: "limit-default", "{spec.default_text()}" }
                            }
                            p { class: "limit-help", "{row.help}" }
                            if let Some(line) = row.takes_effect.clone() {
                                p {
                                    class: "limit-help limit-takes-effect",
                                    "data-control": "limit-takes-effect-{key.id()}",
                                    "{line}"
                                }
                            }
                            if let Some(message) = error {
                                p { class: "limit-error", "data-control": "{error_mark}", "{message}" }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Effort: Automatic effort, the per-tier pickers when it is off and each inspection stage.
#[component]
fn EffortPanel(view: LimitsView, draft: Signal<Option<LimitsDraft>>) -> Element {
    let Some(d) = draft() else {
        return rsx! {};
    };
    rsx! {
        div { class: "limits-effort", "data-control": MARK_EFFORT_PANEL,
            label { class: "limit-check",
                input {
                    r#type: "checkbox",
                    "data-control": MARK_AUTOMATIC_EFFORT,
                    checked: d.automatic_effort,
                    onchange: move |e: Event<FormData>| {
                        let mut next = draft.peek().clone();
                        if let Some(d) = next.as_mut() {
                            d.automatic_effort = e.checked();
                        }
                        draft.set(next);
                    },
                }
                " Automatic effort"
            }
            p { class: "limit-help",
                "On: each agent's effort is picked for it. Off: each model tier uses the effort picked below."
            }
            if let Some(line) = view.tier_effort_takes_effect.clone() {
                p {
                    class: "limit-help limit-takes-effect",
                    "data-control": MARK_TIER_TAKES_EFFECT,
                    "{line}"
                }
            }
            if !d.automatic_effort {
                div { class: "limits-rows", "data-control": MARK_TIER_PICKERS,
                    for tier in view.tiers.iter().cloned() {
                        EffortSelect {
                            mark: format!("limits-tier-{}", tier.id),
                            label: tier.label.clone(),
                            default: tier.default.clone(),
                            value: d.tier_effort.get(&tier.id).cloned().unwrap_or(tier.value.clone()),
                            efforts: tier.options.clone(),
                            note: tier.note.clone(),
                            on_pick: move |picked: String| {
                                let mut next = draft.peek().clone();
                                if let Some(d) = next.as_mut() {
                                    d.tier_effort.insert(tier.id.clone(), picked);
                                }
                                draft.set(next);
                            },
                        }
                    }
                }
            }
            p { class: "limit-name limits-subhead", "Inspection stage effort" }
            p { class: "limit-help",
                "Each inspection stage asks for this effort, and the most a reply may write is sized \
                 from it. It is read when an inspection starts and never changes on its own. \
                 The estimate prices each stage at it."
            }
            div { class: "limits-rows", "data-control": MARK_STAGE_ROWS,
                for stage in view.stages.iter().cloned() {
                    EffortSelect {
                        mark: format!("limits-stage-{}", stage.id),
                        label: stage.label.clone(),
                        default: stage.default.clone(),
                        value: d.stage_effort.get(&stage.id).cloned().unwrap_or(stage.value.clone()),
                        efforts: stage.options.clone(),
                        note: stage.note.clone(),
                        on_pick: move |picked: String| {
                            let mut next = draft.peek().clone();
                            if let Some(d) = next.as_mut() {
                                d.stage_effort.insert(stage.id.clone(), picked);
                            }
                            draft.set(next);
                        },
                    }
                }
            }
        }
    }
}

/// One effort row: name, select, default. The select offers `efforts`, the levels the row's
/// model accepts; a row with none says its model takes no effort setting.
#[component]
fn EffortSelect(
    mark: String,
    label: String,
    default: String,
    value: String,
    efforts: Vec<String>,
    note: Option<String>,
    on_pick: EventHandler<String>,
) -> Element {
    rsx! {
        div { class: "limit-row",
            div { class: "limit-line",
                label { class: "limit-name", "{label}" }
                if efforts.is_empty() {
                    span { class: "limit-help", "data-control": "{mark}-none",
                        "Its model takes no effort setting."
                    }
                } else {
                    select {
                        class: "tier-map-input limit-input",
                        "data-control": "{mark}",
                        value: "{value}",
                        onchange: move |e| on_pick.call(e.value()),
                        for effort in efforts.iter() {
                            option { value: "{effort}", selected: *effort == value, "{effort}" }
                        }
                    }
                    span { class: "limit-default", "Default: {default}" }
                }
            }
            if let Some(note) = note {
                p { class: "limit-help", "data-control": "{mark}-note", "{note}" }
            }
        }
    }
}
