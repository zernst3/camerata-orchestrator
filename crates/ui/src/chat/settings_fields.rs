//! The two chat router settings (#1136): the "Chat context budget" and the router's model.

use super::*;
use crate::server_line::sent;
use crate::toast::{push_toast, ToastKind};
use camerata_ui::app_folder::{use_app_folder_copy, AppFolder};

#[derive(Clone, PartialEq, serde::Deserialize)]
struct RouterSettingsView {
    #[serde(default)]
    chat_context_budget: u64,
    #[serde(default)]
    chat_context_budget_default: u64,
    #[serde(default)]
    chat_router_model: String,
    #[serde(default)]
    chat_router_model_default: String,
}

/// What the typed budget means: blank for the default, a whole number of tokens inside the
/// accepted range, anything else refused with a sentence that names the range.
pub(crate) fn parse_chat_context_budget(typed: &str) -> Result<Option<u64>, String> {
    let t = typed.trim().replace(',', "");
    if t.is_empty() {
        return Ok(None);
    }
    match t.parse::<u64>() {
        Ok(n) => camerata_ui_core::chat_router::validate_chat_context_budget(Some(n)),
        Err(_) => Err(format!(
            "The chat context budget must be a whole number of tokens {} (or blank for the \
             default).",
            camerata_ui_core::chat_router::chat_context_budget_range()
        )),
    }
}

async fn fetch_view() -> Option<RouterSettingsView> {
    reqwest::get(format!("{}/api/settings", crate::bff_base()))
        .await
        .ok()?
        .json::<RouterSettingsView>()
        .await
        .ok()
}

async fn post_setting(folder: &AppFolder, route: &str, body: serde_json::Value) -> bool {
    sent(
        folder,
        reqwest::Client::new()
            .post(format!("{}/api/settings/{route}", crate::bff_base()))
            .json(&body),
    )
    .await
    .map(|r| r.status().is_success())
    .unwrap_or(false)
}

/// The "Chat context budget" and "Chat router model" fields of the Settings page.
#[component]
pub(crate) fn ChatRouterSettings() -> Element {
    let app_folder = use_app_folder_copy();
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();
    let mut view_res = use_resource(fetch_view);
    let mut budget = use_signal(String::new);
    let mut model = use_signal(String::new);
    let snapshot = view_res.read().clone().flatten();
    let (now_budget, def_budget, now_model, def_model) = match snapshot {
        Some(v) => (
            v.chat_context_budget,
            v.chat_context_budget_default,
            v.chat_router_model,
            v.chat_router_model_default,
        ),
        None => (0, 0, String::new(), String::new()),
    };
    rsx! {
        div { class: "credentials-field-section",
            div { class: "credentials-field-header",
                label { class: "credentials-label", r#for: "chat-context-budget", "Chat context budget" }
            }
            p { class: "credentials-intro",
                "The most tokens the app adds to one chat question: the directory of what the assistant can read, its fixed instructions and the pieces fetched for the question. A small router model picks the pieces."
            }
            p { class: "ink-soft", "Now: {now_budget} tokens. Built-in default: {def_budget}." }
            div { class: "credentials-input-row",
                input {
                    id: "chat-context-budget",
                    class: "credentials-input",
                    r#type: "text",
                    inputmode: "numeric",
                    placeholder: "Tokens, 16,000 to 400,000 (blank for the default)",
                    value: "{budget}",
                    oninput: move |e| budget.set(e.value()),
                }
                button {
                    class: "credentials-save-btn btn-primary",
                    onclick: move |_| {
                        match parse_chat_context_budget(&budget()) {
                            Err(why) => push_toast(toasts, ToastKind::Error, why),
                            Ok(tokens) => {
                                spawn(async move {
                                    if post_setting(&app_folder(), "chat-context-budget", serde_json::json!({ "tokens": tokens })).await {
                                        push_toast(toasts, ToastKind::Info, "Chat context budget saved.".to_string());
                                        budget.set(String::new());
                                        view_res.restart();
                                    } else {
                                        push_toast(toasts, ToastKind::Error, "Could not save the chat context budget.".to_string());
                                    }
                                });
                            }
                        }
                    },
                    "Save"
                }
            }
            div { class: "credentials-field-header",
                label { class: "credentials-label", r#for: "chat-router-model", "Chat router model" }
            }
            p { class: "credentials-intro",
                "The model that reads each question and the directory and picks what to fetch. A small, cheap model is enough."
            }
            p { class: "ink-soft", "Now: {now_model}. Built-in default: {def_model}." }
            div { class: "credentials-input-row",
                input {
                    id: "chat-router-model",
                    class: "credentials-input",
                    r#type: "text",
                    placeholder: "Model id (blank for the default)",
                    value: "{model}",
                    oninput: move |e| model.set(e.value()),
                }
                button {
                    class: "credentials-save-btn btn-primary",
                    onclick: move |_| {
                        let typed = model().trim().to_string();
                        let value = if typed.is_empty() { None } else { Some(typed) };
                        spawn(async move {
                            if post_setting(&app_folder(), "chat-router-model", serde_json::json!({ "model": value })).await {
                                push_toast(toasts, ToastKind::Info, "Chat router model saved.".to_string());
                                model.set(String::new());
                                view_res.restart();
                            } else {
                                push_toast(toasts, ToastKind::Error, "Could not save the chat router model.".to_string());
                            }
                        });
                    },
                    "Save"
                }
            }
        }
    }
}
