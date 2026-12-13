//! The two chat router settings (#1136): the "Chat context budget" and the router's model.

use super::*;
use crate::toast::{push_toast, ToastKind};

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

async fn fetch_view() -> Option<RouterSettingsView> {
    reqwest::get(format!("{}/api/settings", crate::bff_base()))
        .await
        .ok()?
        .json::<RouterSettingsView>()
        .await
        .ok()
}

async fn post_setting(route: &str, body: serde_json::Value) -> bool {
    reqwest::Client::new()
        .post(format!("{}/api/settings/{route}", crate::bff_base()))
        .json(&body)
        .send()
        .await
        .map(|r| r.status().is_success())
        .unwrap_or(false)
}

/// The "Chat context budget" and "Chat router model" fields of the Settings page.
#[component]
pub(crate) fn ChatRouterSettings() -> Element {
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
                    placeholder: "Tokens (blank for the default)",
                    value: "{budget}",
                    oninput: move |e| budget.set(e.value()),
                }
                button {
                    class: "credentials-save-btn btn-primary",
                    onclick: move |_| {
                        match crate::credentials::parse_chat_input_cap(&budget()) {
                            Err(why) => push_toast(toasts, ToastKind::Error, why),
                            Ok(tokens) => {
                                spawn(async move {
                                    if post_setting("chat-context-budget", serde_json::json!({ "tokens": tokens })).await {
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
                            if post_setting("chat-router-model", serde_json::json!({ "model": value })).await {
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
