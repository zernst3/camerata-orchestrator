//! Settings → Credentials panel.
//!
//! App-wide, not per-project. Lets the user enter their OpenRouter API key and
//! GitHub token once; the backend writes them to the OS keychain. The full value
//! is never echoed back — only the masked form (first 4 chars + `••••`) is
//! displayed after saving.
//!
//! Rendered as a tab inside [`crate::cockpit::CockpitApp`] (see `CockpitView::Credentials`).

use camerata_ui::app_folder::{use_app_folder_copy, AppFolder};
use dioxus::prelude::*;

use crate::server_line::sent;

use camerata_api_types::project::ProjectBackend;
use camerata_ui_core::backend::{show_api_key_warning, ProjectBackendExt};

use crate::loading::{BombeEnabled, BombePreview};
use crate::toast::{push_toast, ToastKind};

// ── localStorage key for the bombe animation toggle ──────────────────────────
const BOMBE_ENABLED_KEY: &str = "camerata.bombe.enabled";

// ── Known credential names (mirrors crate::credentials consts) ───────────────

const OPENROUTER_API_KEY: &str = "openrouter_api_key";
pub(crate) const GITHUB_TOKEN: &str = "github_token";
/// The Anthropic API key credential. Always shown in [`ALL_CREDENTIALS`], whatever the Chat
/// backend is (#1185): an inspection on the API backend needs it, and a new project runs on the
/// API. The same keychain entry is read by the chat on the `api` backend and by any project set
/// to the `api` backend. Where and how it is stored is unchanged.
pub(crate) const ANTHROPIC_API_KEY: &str = "anthropic_api_key";

const ALL_CREDENTIALS: &[(&str, &str)] = &[
    (ANTHROPIC_API_KEY, "Anthropic API Key"),
    (OPENROUTER_API_KEY, "OpenRouter API Key"),
    (GITHUB_TOKEN, "GitHub Token"),
];

/// The html id of one credential's row (its section), `credential-row-<name>`.
pub(crate) fn credential_row_id(name: &str) -> String {
    format!("credential-row-{name}")
}

/// The html id of one credential's input, `credential-input-<name>`.
pub(crate) fn credential_input_id(name: &str) -> String {
    format!("credential-input-{name}")
}

/// The credential a link asked Settings to bring into view (#1185): the pre-flight's link to the
/// Anthropic API key sets it and opens Settings, and the row of that name scrolls into view and
/// takes focus once it is drawn, then clears it. Provided by the cockpit; `None` where nothing
/// provides it (an isolated render).
#[derive(Clone, Copy)]
pub(crate) struct CredentialFocus(pub Signal<Option<String>>);

// ── API types ─────────────────────────────────────────────────────────────────

#[derive(Clone, PartialEq, serde::Deserialize)]
struct CredentialListItem {
    name: String,
    is_set: bool,
    masked: Option<String>,
}

// ── Fetch ─────────────────────────────────────────────────────────────────────

async fn fetch_credentials() -> Option<Vec<CredentialListItem>> {
    reqwest::get(format!("{}/api/credentials", crate::bff_base()))
        .await
        .ok()?
        .json::<Vec<CredentialListItem>>()
        .await
        .ok()
}

// ── LLM backend (Model backend) settings ────────────────────────────────────

/// The subset of `GET /api/settings` the Chat-backend control reads: the GLOBAL chat
/// assistant's backend (`settings.chat_backend`, `docs/design/2026-09-22_per-project-backend.md`)
/// and whether an Anthropic API key is present. This backend affects ONLY the project-less
/// chatbox — every project resolves its own scans/dev-loop from its own `Project.backend`
/// instead (see `crate::cockpit::rules::BackendEditor`).
#[derive(Clone, PartialEq, serde::Deserialize)]
struct BackendSettingsView {
    #[serde(default)]
    chat_backend: Option<String>,
    #[serde(default)]
    api_key_present: bool,
}

/// Fetch the global chat backend + api-key presence from `GET /api/settings`.
async fn fetch_backend_settings() -> Option<BackendSettingsView> {
    reqwest::get(format!("{}/api/settings", crate::bff_base()))
        .await
        .ok()?
        .json::<BackendSettingsView>()
        .await
        .ok()
}

/// Persist the GLOBAL chat backend via `POST /api/settings/chat-backend`. Returns the
/// server-echoed (backend, api_key_present) on success. `None` on any transport/parse error or
/// non-2xx. This setting affects ONLY the chatbox — it is never read by any project's scan or
/// governed dev loop, which resolve from that project's own `Project.backend` instead.
async fn set_chat_backend(
    folder: &AppFolder,
    backend: ProjectBackend,
) -> Option<(ProjectBackend, bool)> {
    let resp = sent(
        folder,
        reqwest::Client::new()
            .post(format!("{}/api/settings/chat-backend", crate::bff_base()))
            .json(&serde_json::json!({ "backend": backend.as_wire() })),
    )
    .await
    .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let v: serde_json::Value = resp.json().await.ok()?;
    let backend =
        ProjectBackend::parse_lenient(v.get("backend").and_then(|b| b.as_str()).unwrap_or("cli"));
    let api_key_present = v
        .get("api_key_present")
        .and_then(|b| b.as_bool())
        .unwrap_or(false);
    Some((backend, api_key_present))
}

async fn post_credential(folder: &AppFolder, name: &str, value: &str) -> Result<String, String> {
    let body = serde_json::json!({ "value": value });
    let resp = sent(
        folder,
        reqwest::Client::new()
            .post(format!("{}/api/credentials/{name}", crate::bff_base()))
            .json(&body),
    )
    .await
    .map_err(|e| e.to_string())?;
    let status = resp.status();
    let json: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
    if status.is_success() {
        let masked = json["masked"].as_str().unwrap_or("(saved)").to_string();
        Ok(masked)
    } else {
        // The server reports failures under `message`; fall back to `error` for resilience.
        let msg = json["message"]
            .as_str()
            .or_else(|| json["error"].as_str())
            .unwrap_or("unknown error")
            .to_string();
        Err(msg)
    }
}

/// `DELETE /api/credentials/{name}` — remove a saved credential. A credential saved in the app
/// takes precedence over its environment variable, so removing it is how a user hands the
/// credential back to the environment (or clears it altogether).
async fn delete_credential(folder: &AppFolder, name: &str) -> Result<(), String> {
    let resp = sent(
        folder,
        reqwest::Client::new().delete(format!("{}/api/credentials/{name}", crate::bff_base())),
    )
    .await
    .map_err(|e| e.to_string())?;
    let status = resp.status();
    if status.is_success() {
        return Ok(());
    }
    let json: serde_json::Value = resp.json().await.unwrap_or_default();
    Err(json["message"]
        .as_str()
        .or_else(|| json["error"].as_str())
        .unwrap_or("unknown error")
        .to_string())
}

// ── OpenRouter model-registry refresh (manual UI trigger, 3 of 3) ─────────────
//
// The other two triggers (server startup, and right after `POST /api/credentials/
// openrouter_api_key` succeeds) are wired server-side in `crates/server/src/lib.rs`
// (`spawn_startup_openrouter_refresh`, `trigger_openrouter_refresh_if_needed`). This is
// the manual escape hatch: hit it after rotating a key, or just to force the latest
// OpenRouter catalog without waiting for a restart.

/// Subset of `POST /api/models/registry/refresh`'s response body this control reads.
/// `#[serde(default)]` on both fields tolerates the full `models` array in the real
/// response (ignored here — the pickers re-fetch it themselves via
/// `GET /api/models/registry`) and any future field additions.
#[derive(serde::Deserialize)]
struct RefreshRegistryResp {
    #[serde(default)]
    openrouter_count: usize,
    #[serde(default)]
    attempted: bool,
}

/// `POST /api/models/registry/refresh` — (re-)fetch OpenRouter's catalog using whatever
/// key is currently saved in the OS keychain. `None` only on a transport/parse failure
/// (server unreachable); the endpoint itself always returns 200, so a missing key is a
/// normal `Some(RefreshRegistryResp { attempted: false, openrouter_count: 0 })`, not an
/// error.
async fn refresh_openrouter_registry(folder: &AppFolder) -> Option<RefreshRegistryResp> {
    sent(
        folder,
        reqwest::Client::new().post(format!("{}/api/models/registry/refresh", crate::bff_base())),
    )
    .await
    .ok()?
    .json::<RefreshRegistryResp>()
    .await
    .ok()
}

/// Refresh-button state machine. `Done`'s `attempted` flag distinguishes "fetched zero
/// OpenRouter models because none are free/available" (rare) from "fetched zero because no
/// key is configured" (common — the button's whole reason to exist for a first-time user),
/// so the done-state message can point at the right next step instead of just saying "0".
#[derive(Clone, Copy, PartialEq)]
enum RefreshStatus {
    Idle,
    Loading,
    Done { count: usize, attempted: bool },
    Failed,
}

/// Manual "Refresh models" control for the OpenRouter catalog. Renders a button plus an
/// inline status line that walks Idle → Loading → Done/Failed, then re-reads nothing
/// itself — the model pickers elsewhere (`cockpit/scan.rs`, `chat.rs`, `routines.rs`) each
/// own their own `GET /api/models/registry` fetch and will pick up the refreshed cache the
/// next time they load or are reopened.
#[component]
fn OpenRouterModelsRefresh() -> Element {
    let app_folder = use_app_folder_copy();
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();
    let mut status = use_signal(|| RefreshStatus::Idle);
    let is_loading = status() == RefreshStatus::Loading;

    let (status_text, status_is_warn): (Option<String>, bool) = match status() {
        RefreshStatus::Idle => (None, false),
        RefreshStatus::Loading => (Some("Refreshing…".to_string()), false),
        RefreshStatus::Done {
            count: 0,
            attempted: false,
        } => (
            Some("Add an OpenRouter API key to load its models.".to_string()),
            true,
        ),
        RefreshStatus::Done {
            count: 0,
            attempted: true,
        } => (Some("OpenRouter returned 0 models.".to_string()), true),
        RefreshStatus::Done { count, .. } => {
            (Some(format!("{count} OpenRouter models loaded.")), false)
        }
        RefreshStatus::Failed => (
            Some("Refresh failed — check the server connection.".to_string()),
            true,
        ),
    };

    rsx! {
        div { class: "credentials-field-section",
            div { class: "credentials-field-header",
                label { class: "credentials-label", "OpenRouter Models" }
            }
            p { class: "credentials-intro",
                "Models refresh automatically on startup and right after you save a key above. Use this to pull the latest catalog on demand."
            }
            div { class: "credentials-input-row",
                button {
                    class: "credentials-save-btn btn-primary",
                    disabled: is_loading,
                    onclick: move |_| {
                        status.set(RefreshStatus::Loading);
                        spawn(async move {
                            match refresh_openrouter_registry(&app_folder()).await {
                                Some(resp) => {
                                    status.set(RefreshStatus::Done {
                                        count: resp.openrouter_count,
                                        attempted: resp.attempted,
                                    });
                                }
                                None => {
                                    status.set(RefreshStatus::Failed);
                                    push_toast(
                                        toasts,
                                        ToastKind::Error,
                                        "Could not reach the server to refresh models.".to_string(),
                                    );
                                }
                            }
                        });
                    },
                    if is_loading { "Refreshing…" } else { "Refresh models" }
                }
                if let Some(text) = status_text {
                    span {
                        class: if status_is_warn { "ink-soft warn" } else { "ink-soft" },
                        "{text}"
                    }
                }
            }
        }
    }
}

// ── Live Anthropic model-registry refresh (Feature A manual UI trigger, 3 of 3) ──
//
// The Anthropic sibling of [`OpenRouterModelsRefresh`] above — see
// `docs/design/2026-08-27_backend-safety-and-live-models.md`'s Feature A section. The
// other two triggers (server startup, and right after `POST /api/credentials/
// anthropic_api_key` succeeds) are wired server-side in `crates/server/src/lib.rs`
// (`spawn_startup_anthropic_refresh`, `trigger_anthropic_refresh_if_needed`). This is the
// manual escape hatch: hit it after rotating the key, or just to force the latest live
// model list without waiting for a restart.

/// Subset of `POST /api/models/registry/refresh/anthropic`'s response body this control
/// reads. Mirrors [`RefreshRegistryResp`].
#[derive(serde::Deserialize)]
struct AnthropicRefreshRegistryResp {
    #[serde(default)]
    anthropic_count: usize,
    #[serde(default)]
    attempted: bool,
}

/// `POST /api/models/registry/refresh/anthropic` — (re-)fetch the live Anthropic model
/// list using whatever Anthropic key is currently saved. `None` only on a transport/parse
/// failure; the endpoint itself always returns 200 (fail-soft), so a missing key is a
/// normal `Some(AnthropicRefreshRegistryResp { attempted: false, anthropic_count: 0 })`.
async fn refresh_anthropic_registry(folder: &AppFolder) -> Option<AnthropicRefreshRegistryResp> {
    sent(
        folder,
        reqwest::Client::new().post(format!(
            "{}/api/models/registry/refresh/anthropic",
            crate::bff_base()
        )),
    )
    .await
    .ok()?
    .json::<AnthropicRefreshRegistryResp>()
    .await
    .ok()
}

/// Mirrors [`RefreshStatus`] for the Anthropic live-model refresh control.
#[derive(Clone, Copy, PartialEq)]
enum AnthropicRefreshStatus {
    Idle,
    Loading,
    Done { count: usize, attempted: bool },
    Failed,
}

/// Manual "Refresh models" control for the live Anthropic `/v1/models` catalog. Rendered
/// only while the `api` chat backend is selected (see [`ChatBackendSettings`]), refreshing it
/// while on the CLI backend would populate a cache the picker isn't reading from anyway.
/// Mirrors [`OpenRouterModelsRefresh`]'s Idle → Loading → Done/Failed shape.
#[component]
fn AnthropicModelsRefresh() -> Element {
    let app_folder = use_app_folder_copy();
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();
    let mut status = use_signal(|| AnthropicRefreshStatus::Idle);
    let is_loading = status() == AnthropicRefreshStatus::Loading;

    let (status_text, status_is_warn): (Option<String>, bool) = match status() {
        AnthropicRefreshStatus::Idle => (None, false),
        AnthropicRefreshStatus::Loading => (Some("Refreshing…".to_string()), false),
        AnthropicRefreshStatus::Done {
            count: 0,
            attempted: false,
        } => (
            Some("Add an Anthropic API key above to load the live model list.".to_string()),
            true,
        ),
        AnthropicRefreshStatus::Done {
            count: 0,
            attempted: true,
        } => (
            Some("Anthropic returned 0 models — double-check the key.".to_string()),
            true,
        ),
        AnthropicRefreshStatus::Done { count, .. } => (
            Some(format!("{count} live Anthropic models loaded.")),
            false,
        ),
        AnthropicRefreshStatus::Failed => (
            Some("Refresh failed — check the server connection.".to_string()),
            true,
        ),
    };

    rsx! {
        div { class: "credentials-field-section",
            div { class: "credentials-field-header",
                label { class: "credentials-label", "Anthropic Models" }
            }
            p { class: "credentials-intro",
                "Pulls the live model list from your Anthropic account (refreshes automatically on startup and right after you save the key above). On any error the picker falls back to the built-in Claude list, so it's never empty."
            }
            div { class: "credentials-input-row",
                button {
                    class: "credentials-save-btn btn-primary",
                    disabled: is_loading,
                    onclick: move |_| {
                        status.set(AnthropicRefreshStatus::Loading);
                        spawn(async move {
                            match refresh_anthropic_registry(&app_folder()).await {
                                Some(resp) => {
                                    status.set(AnthropicRefreshStatus::Done {
                                        count: resp.anthropic_count,
                                        attempted: resp.attempted,
                                    });
                                }
                                None => {
                                    status.set(AnthropicRefreshStatus::Failed);
                                    push_toast(
                                        toasts,
                                        ToastKind::Error,
                                        "Could not reach the server to refresh Anthropic models.".to_string(),
                                    );
                                }
                            }
                        });
                    },
                    if is_loading { "Refreshing…" } else { "Refresh models" }
                }
                if let Some(text) = status_text {
                    span {
                        class: if status_is_warn { "ink-soft warn" } else { "ink-soft" },
                        "{text}"
                    }
                }
            }
        }
    }
}

// ── Component ─────────────────────────────────────────────────────────────────

/// One [`CredentialRow`] for every known credential ([`ALL_CREDENTIALS`]), set or not, in order.
/// The Anthropic API key is one of them whatever the Chat backend is (#1185).
#[component]
fn CredentialRowList(
    items: Vec<CredentialListItem>,
    toasts: Signal<Vec<crate::toast::Toast>>,
    on_saved: EventHandler<()>,
) -> Element {
    rsx! {
        for (name, label) in ALL_CREDENTIALS.iter().copied() {
            {
                let item = items.iter().find(|i| i.name == name).cloned();
                let is_set = item.as_ref().map(|i| i.is_set).unwrap_or(false);
                let current_masked = item.and_then(|i| i.masked);
                rsx! {
                    CredentialRow {
                        key: "{name}",
                        name: name.to_string(),
                        label: label.to_string(),
                        is_set,
                        current_masked,
                        toasts,
                        on_saved: move |_| on_saved.call(()),
                    }
                }
            }
        }
    }
}

/// The "Settings → Credentials" panel. Renders one row per known credential:
/// a label, a password input, and a Save button. When already set, shows the
/// masked value and grays out the input placeholder.
///
/// Also renders the Bombe animation settings section below the credentials.
#[component]
pub fn CredentialsSettings() -> Element {
    // Toast list from the app-wide context.
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();

    // Fetch the current credential states from the backend.
    let mut creds_res = use_resource(fetch_credentials);
    // Bumped when a key is saved or removed, so the Chat backend control reads the key again.
    let mut revision = use_signal(|| 0u32);

    rsx! {
        div { class: "credentials-panel",
            h2 { class: "credentials-title", "Settings" }
            p { class: "credentials-intro",
                "Keys are stored in the OS keychain — never in files or the repo. "
                "The full value is write-only: only the first 4 characters are shown after saving."
            }
            match &*creds_res.read() {
                None => rsx! {
                    p { class: "ink-soft", "Loading…" }
                },
                Some(None) => rsx! {
                    p { class: "ink-soft warn", "Could not reach the server." }
                },
                Some(Some(items)) => rsx! {
                    CredentialRowList {
                        items: items.clone(),
                        toasts,
                        on_saved: move |_| {
                            creds_res.restart();
                            // The Chat backend control reads whether a key is present too.
                            revision += 1;
                        },
                    }
                },
            }

            // ── OpenRouter model-registry refresh (manual trigger, 3 of 3) ──
            OpenRouterModelsRefresh {}

            // ── Data safety (OpenRouter provider-safety toggle, Pass 2 §3) ──
            crate::provider_safety::DataSafetySettings {}

            // ── Chat backend (CLI ⟷ API, chatbox only) ────────────────────
            ChatBackendSettings { revision }

            // ── Chat input limit (per question, #454) ─────────────────────
            ChatInputCapSettings {}
            crate::chat::ChatRouterSettings {}

            // ── Bombe animation settings ──────────────────────────────────
            BombeSettings {}
        }
    }
}

// ── ChatInputCapSettings (#454) ──────────────────────────────────────────────

/// The subset of `GET /api/settings` the chat input limit field reads.
#[derive(Clone, PartialEq, serde::Deserialize)]
struct ChatInputCapView {
    #[serde(default)]
    chat_input_token_cap: u64,
    #[serde(default)]
    chat_input_token_cap_default: u64,
}

async fn fetch_chat_input_cap() -> Option<ChatInputCapView> {
    reqwest::get(format!("{}/api/settings", crate::bff_base()))
        .await
        .ok()?
        .json::<ChatInputCapView>()
        .await
        .ok()
}

/// Save the limit via `POST /api/settings/chat-input-cap` (`None` restores the default). Returns
/// the limit now in effect.
async fn save_chat_input_cap(folder: &AppFolder, tokens: Option<u64>) -> Option<u64> {
    let resp = sent(
        folder,
        reqwest::Client::new()
            .post(format!("{}/api/settings/chat-input-cap", crate::bff_base()))
            .json(&serde_json::json!({ "tokens": tokens })),
    )
    .await
    .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    resp.json::<serde_json::Value>().await.ok()?["tokens"].as_u64()
}

/// What the typed limit means: a whole number of tokens, blank to restore the default, anything
/// else refused with the reason.
pub(crate) fn parse_chat_input_cap(typed: &str) -> Result<Option<u64>, String> {
    let t = typed.trim().replace(',', "");
    if t.is_empty() {
        return Ok(None);
    }
    match t.parse::<u64>() {
        Ok(0) | Err(_) => Err(
            "Type a whole number of tokens above 0, or leave it blank for the default.".to_string(),
        ),
        Ok(n) => Ok(Some(n)),
    }
}

/// The chat's per-question input limit (#454): the most tokens one question may send to the
/// model, the guides, the project's layers, the focused row and the earlier turns together. Over
/// it the chat refuses before calling the model and says by how much.
#[component]
fn ChatInputCapSettings() -> Element {
    let app_folder = use_app_folder_copy();
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();
    let mut view_res = use_resource(fetch_chat_input_cap);
    let mut typed = use_signal(String::new);
    let mut saving = use_signal(|| false);
    let snapshot = view_res.read().clone();
    let (now, default) = match snapshot {
        Some(Some(v)) => (Some(v.chat_input_token_cap), v.chat_input_token_cap_default),
        _ => (None, 0),
    };
    rsx! {
        div { class: "credentials-field-section",
            div { class: "credentials-field-header",
                label { class: "credentials-label", r#for: "chat-input-cap", "Chat input limit" }
            }
            p { class: "credentials-intro",
                "The most tokens one chat question may send to the model: the guides, the open project's context, the row asked about and the earlier turns together. Over it, the chat sends nothing and says by how much. Start a new chat or ask about less at once, or raise the limit here."
            }
            match now {
                None => rsx! { p { class: "ink-soft", "Loading\u{2026}" } },
                Some(n) => rsx! {
                    p { class: "ink-soft",
                        "Now: {n} tokens per question. Built-in default: {default}."
                    }
                },
            }
            div { class: "credentials-input-row",
                input {
                    id: "chat-input-cap",
                    class: "credentials-input",
                    r#type: "text",
                    inputmode: "numeric",
                    placeholder: "Tokens per question (blank for the default)",
                    value: "{typed}",
                    oninput: move |e| typed.set(e.value()),
                }
                button {
                    class: "credentials-save-btn btn-primary",
                    disabled: saving(),
                    onclick: move |_| {
                        match parse_chat_input_cap(&typed()) {
                            Err(why) => push_toast(toasts, ToastKind::Error, why),
                            Ok(tokens) => {
                                saving.set(true);
                                spawn(async move {
                                    match save_chat_input_cap(&app_folder(), tokens).await {
                                        Some(n) => {
                                            push_toast(
                                                toasts,
                                                ToastKind::Info,
                                                format!("Chat input limit set to {n} tokens per question."),
                                            );
                                            typed.set(String::new());
                                            view_res.restart();
                                        }
                                        None => push_toast(
                                            toasts,
                                            ToastKind::Error,
                                            "Could not update the chat input limit.".to_string(),
                                        ),
                                    }
                                    saving.set(false);
                                });
                            }
                        }
                    },
                    "Save"
                }
            }
        }
    }
}

// ── ChatBackendSettings ──────────────────────────────────────────────────────

/// The "Chat backend" control: a CLI ⟷ API segmented toggle for the project-less chat
/// assistant ONLY (`docs/design/2026-09-22_per-project-backend.md`). It has no effect on any
/// project's scan, alternative-recommendation pass, rescan, or governed dev loop — those all
/// resolve from that project's own **Backend** setting (Settings → This project →
/// `crate::cockpit::rules::BackendEditor`), never from this one.
///
/// - **CLI** runs the chat via the logged-in Claude Code subscription (no key).
/// - **API** runs the chat via the Anthropic API and requires an Anthropic API key.
///
/// Reads the current global chat backend + key presence from `GET /api/settings`, and writes
/// the choice via `POST /api/settings/chat-backend`. The Anthropic API key row is not here: it
/// is always shown with the other keys above, whatever this control says (#1185), stored in the
/// keychain under `anthropic_api_key` (the same key any project set to `Api` also reads). When
/// `api` is selected with no key present, the chat is blocked rather than silently falling back
/// to CLI, so an inline warning points at that row until a key is saved (pure view logic lives in
/// `camerata_ui_core::backend`). `revision` is bumped when a key is saved or removed, so the
/// warning reads the key again.
#[component]
fn ChatBackendSettings(revision: Signal<u32>) -> Element {
    let app_folder = use_app_folder_copy();
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();
    let mut settings_res = use_resource(move || {
        let _ = revision();
        fetch_backend_settings()
    });
    let mut saving = use_signal(|| false);

    // Snapshot the resource into an owned value so the read guard is dropped before the rsx
    // body (whose onclick closures call `settings_res.restart()`, which needs a fresh borrow).
    let snapshot = settings_res.read().clone();
    match snapshot {
        None => rsx! {
            div { class: "credentials-field-section",
                div { class: "credentials-field-header",
                    label { class: "credentials-label", "Chat backend" }
                }
                p { class: "ink-soft", "Loading…" }
            }
        },
        Some(None) => rsx! {
            div { class: "credentials-field-section",
                div { class: "credentials-field-header",
                    label { class: "credentials-label", "Chat backend" }
                }
                p { class: "ink-soft warn", "Could not reach the server." }
            }
        },
        Some(Some(view)) => {
            let selected =
                ProjectBackend::parse_lenient(view.chat_backend.as_deref().unwrap_or("cli"));
            let api_key_present = view.api_key_present;
            let warn = show_api_key_warning(selected, api_key_present);

            let seg = move |backend: ProjectBackend, label: &'static str| {
                let is_active = selected == backend;
                rsx! {
                    button {
                        key: "{label}",
                        class: if is_active {
                            "backend-seg backend-seg-active"
                        } else {
                            "backend-seg"
                        },
                        disabled: saving() || is_active,
                        onclick: move |_| {
                            if is_active { return; }
                            saving.set(true);
                            spawn(async move {
                                match set_chat_backend(&app_folder(), backend).await {
                                    Some((b, _)) => {
                                        push_toast(
                                            toasts,
                                            ToastKind::Info,
                                            format!("Chat backend set to {}.", b.label()),
                                        );
                                        settings_res.restart();
                                    }
                                    None => {
                                        push_toast(
                                            toasts,
                                            ToastKind::Error,
                                            "Could not update the chat backend.".to_string(),
                                        );
                                    }
                                }
                                saving.set(false);
                            });
                        },
                        "{label}"
                    }
                }
            };

            let show_api = selected == ProjectBackend::Api;

            rsx! {
                div { class: "credentials-field-section",
                    div { class: "credentials-field-header",
                        label { class: "credentials-label", "Chat backend" }
                    }
                    p { class: "credentials-intro",
                        "This controls only the chat assistant, the chatbox that lives outside any project. It does not affect project scans or the governed dev loop, each project has its own Backend setting for that (Settings, This project, Backend)."
                    }
                    p { class: "credentials-intro",
                        "CLI runs the chat via your logged-in Claude Code subscription, no key needed. API runs the chat via the Anthropic API and needs an Anthropic API key."
                    }
                    div { class: "backend-toggle",
                        {seg(ProjectBackend::Cli, "CLI")}
                        {seg(ProjectBackend::Api, "API")}
                    }
                    // The key row is always shown above (#1185). While API is selected and no key
                    // is present, the warning says where it is.
                    if show_api {
                        if warn {
                            p { class: "ink-soft warn backend-key-warning",
                                "The chat needs an Anthropic API key to run on the API backend. Until one is saved above, the chat will not run, it does not fall back to CLI."
                            }
                        }
                        // Feature A: live Anthropic `/v1/models` manual refresh, shown only
                        // while the API backend is selected (see the module doc above).
                        AnthropicModelsRefresh {}
                    }
                }
            }
        }
    }
}

// ── BombeSettings ─────────────────────────────────────────────────────────────

/// Settings section for the Bombe background animation.
///
/// Provides two controls:
/// 1. **Animate ON/OFF** — a persisted toggle.  When OFF the bombe never
///    animates even during loading (stays static-dark).  Persisted to
///    `localStorage["camerata.bombe.enabled"]` so the choice survives
///    relaunches.
/// 2. **Play/Pause preview** — a transient button that toggles the animation
///    purely for visual preview, without touching the loading count or the
///    ON/OFF setting.  Useful to see the bombe in action before committing
///    to a setting.
///
/// Both controls read/write the `BombeEnabled` and `BombePreview` signals in
/// the Dioxus context (provided by `loading::provide_loading_context`).
#[component]
fn BombeSettings() -> Element {
    // Consume bombe control signals from context.  The newtypes are unwrapped
    // to their inner Signal<bool> for direct read/write access.
    let mut enabled = use_context::<BombeEnabled>().0;
    let mut preview = use_context::<BombePreview>().0;

    // On mount: read the persisted enabled value from localStorage and
    // initialise the signal.  Runs once (empty deps).
    use_effect(move || {
        spawn(async move {
            // Evaluate JS in the wry webview to read localStorage.
            // Returns "false" if the key is explicitly set to false, else "true".
            let mut ev = document::eval(
                r#"
                var v = localStorage.getItem('camerata.bombe.enabled');
                dioxus.send(v === null ? 'true' : v);
                "#,
            );
            if let Ok(val) = ev.recv::<String>().await {
                enabled.set(val.trim() != "false");
            }
        });
    });

    // Persist enabled to localStorage whenever it changes.
    let enabled_val = enabled();
    use_effect(move || {
        let js = format!(
            "localStorage.setItem('{}', '{}');",
            BOMBE_ENABLED_KEY,
            if enabled_val { "true" } else { "false" }
        );
        let _ = document::eval(&js);
    });

    let preview_val = preview();
    let preview_label = if preview_val {
        "Pause Preview"
    } else {
        "Play Preview"
    };
    let enabled_label = if enabled_val { "ON" } else { "OFF" };

    rsx! {
        div { class: "credentials-field-section bombe-settings-section",
            div { class: "credentials-field-header",
                label { class: "credentials-label", "Background Animation" }
            }
            p { class: "bombe-settings-hint",
                "Controls the Bombe machine animation behind the interface."
            }
            div { class: "bombe-settings-row",
                // Animate ON/OFF toggle
                div { class: "bombe-settings-item",
                    span { class: "bombe-settings-item-label", "Animate" }
                    button {
                        class: if enabled_val {
                            "bombe-toggle-btn bombe-toggle-btn-on"
                        } else {
                            "bombe-toggle-btn bombe-toggle-btn-off"
                        },
                        onclick: move |_| {
                            enabled.set(!enabled_val);
                            // When turning off, also stop any active preview.
                            if enabled_val {
                                preview.set(false);
                            }
                        },
                        "{enabled_label}"
                    }
                }
                // Play/Pause preview button — only active when enabled is ON.
                div { class: "bombe-settings-item",
                    span { class: "bombe-settings-item-label", "Preview" }
                    button {
                        class: if preview_val {
                            "bombe-preview-btn bombe-preview-btn-active"
                        } else {
                            "bombe-preview-btn"
                        },
                        disabled: !enabled_val,
                        title: if enabled_val {
                            "Toggle a preview of the Bombe animation"
                        } else {
                            "Enable animation first"
                        },
                        onclick: move |_| {
                            if enabled_val {
                                preview.set(!preview_val);
                            }
                        },
                        "{preview_label}"
                    }
                }
            }
        }
    }
}

// ── CredentialRow ─────────────────────────────────────────────────────────────

#[component]
fn CredentialRow(
    name: String,
    label: String,
    is_set: bool,
    current_masked: Option<String>,
    toasts: Signal<Vec<crate::toast::Toast>>,
    on_saved: EventHandler<()>,
) -> Element {
    let app_folder = use_app_folder_copy();
    let mut input_val = use_signal(String::new);
    let mut saving = use_signal(|| false);
    let mut removing = use_signal(|| false);
    let row_id = credential_row_id(&name);
    let input_id = credential_input_id(&name);

    // A link that asked for this row (the pre-flight's, #1185): bring it into view and focus its
    // input once it is drawn, then clear the request so a later visit does not jump again.
    let focus = try_consume_context::<CredentialFocus>();
    let focus_name = name.clone();
    let focus_input_id = input_id.clone();
    use_effect(move || {
        let Some(CredentialFocus(mut wanted)) = focus else {
            return;
        };
        if wanted().as_deref() != Some(focus_name.as_str()) {
            return;
        }
        wanted.set(None);
        let js = format!(
            "var el = document.getElementById('{focus_input_id}'); \
             if (el) {{ el.scrollIntoView({{ block: 'center' }}); el.focus(); }}"
        );
        let _ = document::eval(&js);
    });

    let badge = if is_set {
        let masked_display = current_masked.as_deref().unwrap_or("(set)").to_string();
        rsx! {
            span { class: "credentials-badge-set", "Saved: {masked_display}" }
        }
    } else {
        rsx! {
            span { class: "credentials-badge-unset", "Not set" }
        }
    };

    let placeholder = if is_set {
        "Enter new value to update"
    } else {
        "Paste value here…"
    };

    rsx! {
        div { id: "{row_id}", class: "credentials-field-section",
            div { class: "credentials-field-header",
                label { class: "credentials-label", r#for: "{input_id}", "{label}" }
                {badge}
            }
            div { class: "credentials-input-row",
                input {
                    id: "{input_id}",
                    r#type: "password",
                    class: "credentials-input",
                    placeholder: "{placeholder}",
                    value: "{input_val}",
                    autocomplete: "off",
                    spellcheck: "false",
                    oninput: move |e| input_val.set(e.value()),
                }
                button {
                    class: "credentials-save-btn btn-primary",
                    disabled: saving() || input_val().trim().is_empty(),
                    onclick: {
                        let name = name;
                        move |_| {
                            let value = input_val().trim().to_string();
                            if value.is_empty() {
                                return;
                            }
                            let name = name.clone();
                            saving.set(true);
                            spawn(async move {
                                match post_credential(&app_folder(), &name, &value).await {
                                    Ok(masked) => {
                                        push_toast(
                                            toasts,
                                            ToastKind::Info,
                                            format!("Saved — {masked}"),
                                        );
                                        input_val.set(String::new());
                                        on_saved.call(());
                                    }
                                    Err(e) => {
                                        push_toast(
                                            toasts,
                                            ToastKind::Error,
                                            format!("Failed to save: {e}"),
                                        );
                                    }
                                }
                                saving.set(false);
                            });
                        }
                    },
                    if saving() { "Saving…" } else { "Save" }
                }
                if is_set {
                    button {
                        class: "credentials-remove-btn",
                        disabled: removing(),
                        title: "Remove the saved value. A value saved here takes precedence over the environment variable.",
                        onclick: {
                            let name = name.clone();
                            move |_| {
                                let name = name.clone();
                                removing.set(true);
                                spawn(async move {
                                    match delete_credential(&app_folder(), &name).await {
                                        Ok(()) => {
                                            push_toast(
                                                toasts,
                                                ToastKind::Info,
                                                "Removed".to_string(),
                                            );
                                            on_saved.call(());
                                        }
                                        Err(e) => {
                                            push_toast(
                                                toasts,
                                                ToastKind::Error,
                                                format!("Failed to remove: {e}"),
                                            );
                                        }
                                    }
                                    removing.set(false);
                                });
                            }
                        },
                        if removing() { "Removing…" } else { "Remove" }
                    }
                }
            }
        }
    }
}

// ── Tests ───────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    // ── Tier 2: network-helper tests (wiremock) ─────────────────────────────────
    // These point the BFF helpers at a fake server via the CAMERATA_BFF_URL seam
    // (crate::bff_base()) and assert the request CONTRACT. The env override is
    // process-global, so these set+remove it and must not run concurrently with a
    // test that reads bff_base() — keep them narrow.

    // GET /api/credentials — asserts the path and that the JSON list is parsed into
    // the expected CredentialListItem vec.
    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn fetch_credentials_gets_list_and_parses_items() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/credentials"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
                { "name": "openrouter_api_key", "is_set": true, "masked": "sk-1••••" },
                { "name": "github_token", "is_set": false, "masked": null },
            ])))
            .expect(1)
            .mount(&server)
            .await;

        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let result = super::fetch_credentials().await;

        let items = result.expect("the GET succeeds and the body parses");
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].name, "openrouter_api_key");
        assert!(items[0].is_set);
        assert_eq!(items[0].masked.as_deref(), Some("sk-1••••"));
        assert_eq!(items[1].name, "github_token");
        assert!(!items[1].is_set);
        assert_eq!(items[1].masked, None);
    }

    // POST /api/credentials/{name} — asserts the path includes the credential name
    // and the body is exactly {"value": "..."}; on 200 it returns the masked value.
    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn post_credential_posts_value_body_and_returns_masked_on_success() {
        use wiremock::matchers::{body_json, method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/api/credentials/openrouter_api_key"))
            .and(body_json(serde_json::json!({ "value": "sk-secret-123" })))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(serde_json::json!({ "masked": "sk-s••••" })),
            )
            .expect(1)
            .mount(&server)
            .await;

        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let result =
            super::post_credential(&AppFolder::default(), "openrouter_api_key", "sk-secret-123")
                .await;

        assert_eq!(result, Ok("sk-s••••".to_string()));
    }

    // DELETE /api/credentials/{name} — one DELETE to the named path; Ok on 200, the server's
    // `message` on a failure status.
    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn delete_credential_sends_delete_and_reports_failures() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("DELETE"))
            .and(path("/api/credentials/anthropic_api_key"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(serde_json::json!({ "ok": true })),
            )
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("DELETE"))
            .and(path("/api/credentials/github_token"))
            .respond_with(
                ResponseTemplate::new(500)
                    .set_body_json(serde_json::json!({ "message": "keychain locked" })),
            )
            .expect(1)
            .mount(&server)
            .await;

        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        assert_eq!(
            super::delete_credential(&AppFolder::default(), "anthropic_api_key").await,
            Ok(())
        );
        assert_eq!(
            super::delete_credential(&AppFolder::default(), "github_token").await,
            Err("keychain locked".to_string())
        );
    }

    // POST with a non-success status — returns Err carrying the server's `message` field.
    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn post_credential_returns_error_message_on_failure_status() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/api/credentials/github_token"))
            .respond_with(
                ResponseTemplate::new(400)
                    .set_body_json(serde_json::json!({ "message": "invalid token format" })),
            )
            .expect(1)
            .mount(&server)
            .await;

        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let result = super::post_credential(&AppFolder::default(), "github_token", "bad").await;

        assert_eq!(result, Err("invalid token format".to_string()));
    }

    // POST /api/settings/chat-backend — asserts the body is exactly {"backend":"api"} and
    // that the echoed (backend, api_key_present) parse back.
    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn set_chat_backend_posts_backend_and_parses_response() {
        use wiremock::matchers::{body_json, method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/api/settings/chat-backend"))
            .and(body_json(serde_json::json!({ "backend": "api" })))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(
                    serde_json::json!({ "backend": "api", "api_key_present": true }),
                ),
            )
            .expect(1)
            .mount(&server)
            .await;

        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let out = super::set_chat_backend(&AppFolder::default(), ProjectBackend::Api).await;

        let (backend, key) = out.expect("backend echo parsed");
        assert_eq!(backend, ProjectBackend::Api);
        assert!(key, "api_key_present reflected");
    }

    // A non-2xx from the endpoint collapses to None (the UI toasts an error).
    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn set_chat_backend_returns_none_on_error_status() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/api/settings/chat-backend"))
            .respond_with(
                ResponseTemplate::new(400).set_body_json(
                    serde_json::json!({ "ok": false, "message": "invalid backend" }),
                ),
            )
            .mount(&server)
            .await;

        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let out = super::set_chat_backend(&AppFolder::default(), ProjectBackend::Api).await;

        assert!(out.is_none(), "a 400 collapses to None");
    }

    // GET /api/settings — the backend view parses the global chat backend + api_key_present.
    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn fetch_backend_settings_parses_chat_backend_and_key_flag() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/settings"))
            .respond_with(ResponseTemplate::new(200).set_body_json(
                serde_json::json!({ "chat_backend": "api", "api_key_present": false }),
            ))
            .expect(1)
            .mount(&server)
            .await;

        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let out = super::fetch_backend_settings().await;

        let view = out.expect("backend settings parsed");
        assert_eq!(view.chat_backend.as_deref(), Some("api"));
        assert!(!view.api_key_present);
    }

    // POST /api/models/registry/refresh (manual "Refresh models" trigger, 3 of 3 — see
    // crates/server/src/lib.rs for triggers 1 and 2). Asserts the request is a bare POST
    // with no body, and that the response's openrouter_count/attempted fields parse; the
    // `models` array in the real response is intentionally ignored by this control.
    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn refresh_openrouter_registry_posts_and_parses_count_and_attempted() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/api/models/registry/refresh"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "openrouter_count": 345,
                "attempted": true,
                "models": [],
            })))
            .expect(1)
            .mount(&server)
            .await;

        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let out = super::refresh_openrouter_registry(&AppFolder::default()).await;

        let resp = out.expect("refresh response parsed");
        assert_eq!(resp.openrouter_count, 345);
        assert!(resp.attempted);
    }

    // The no-key case: the endpoint still returns 200 with attempted:false and count:0 —
    // NOT an error. `refresh_openrouter_registry` must surface that as `Some(..)`, not
    // collapse it to `None` (which would incorrectly toast "could not reach the server").
    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn refresh_openrouter_registry_no_key_is_some_not_none() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/api/models/registry/refresh"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "openrouter_count": 0,
                "attempted": false,
                "models": [],
            })))
            .expect(1)
            .mount(&server)
            .await;

        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let out = super::refresh_openrouter_registry(&AppFolder::default()).await;

        let resp = out.expect("a 200 with attempted:false must still parse as Some");
        assert_eq!(resp.openrouter_count, 0);
        assert!(!resp.attempted);
    }

    // Transport failure (server unreachable) collapses to None — the UI shows the "could
    // not reach the server" toast rather than misreporting a fetch attempt.
    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn refresh_openrouter_registry_returns_none_when_server_unreachable() {
        // An address nothing is listening on — no MockServer mounted.
        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", "http://127.0.0.1:1");
        let out = super::refresh_openrouter_registry(&AppFolder::default()).await;

        assert!(out.is_none(), "an unreachable server collapses to None");
    }

    // POST /api/models/registry/refresh/anthropic (Feature A manual "Refresh models"
    // trigger, 3 of 3 — see crates/server/src/lib.rs for triggers 1 and 2). Mirrors the
    // three OpenRouter refresh-helper tests immediately above, one for one.
    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn refresh_anthropic_registry_posts_and_parses_count_and_attempted() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/api/models/registry/refresh/anthropic"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "anthropic_count": 4,
                "attempted": true,
                "models": [],
            })))
            .expect(1)
            .mount(&server)
            .await;

        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let out = super::refresh_anthropic_registry(&AppFolder::default()).await;

        let resp = out.expect("refresh response parsed");
        assert_eq!(resp.anthropic_count, 4);
        assert!(resp.attempted);
    }

    // The no-key case: the endpoint still returns 200 with attempted:false and count:0 —
    // NOT an error. `refresh_anthropic_registry` must surface that as `Some(..)`, not
    // collapse it to `None` (which would incorrectly toast "could not reach the server").
    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn refresh_anthropic_registry_no_key_is_some_not_none() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/api/models/registry/refresh/anthropic"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "anthropic_count": 4, // hardcoded catalog count — still served, no key needed to fall back
                "attempted": false,
                "models": [],
            })))
            .expect(1)
            .mount(&server)
            .await;

        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let out = super::refresh_anthropic_registry(&AppFolder::default()).await;

        let resp = out.expect("a 200 with attempted:false must still parse as Some");
        assert!(!resp.attempted);
    }

    // Transport failure (server unreachable) collapses to None — the UI shows the "could
    // not reach the server" toast rather than misreporting a fetch attempt.
    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn refresh_anthropic_registry_returns_none_when_server_unreachable() {
        // An address nothing is listening on — no MockServer mounted.
        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", "http://127.0.0.1:1");
        let out = super::refresh_anthropic_registry(&AppFolder::default()).await;

        assert!(out.is_none(), "an unreachable server collapses to None");
    }

    // ── Tier 1: render tests (dioxus-ssr) ───────────────────────────────────────
    // Render components headlessly to an HTML string and assert KEY static
    // structure. SSR is static (no clicks, no async-loaded data): use_resource is
    // pending on first render, so CredentialsSettings renders its loading branch.

    // BombeSettings consumes BombeEnabled + BombePreview from context. The harness
    // must provide both before rendering it, else use_context panics.
    fn bombe_harness() -> Element {
        use_context_provider(|| BombeEnabled(Signal::new(true)));
        use_context_provider(|| BombePreview(Signal::new(false)));
        rsx! {
            BombeSettings {}
        }
    }

    #[test]
    fn bombe_settings_renders_animate_and_preview_controls() {
        let mut vdom = VirtualDom::new(bombe_harness);
        vdom.rebuild_in_place();
        let html = dioxus_ssr::render(&vdom);
        assert!(
            html.contains("Background Animation"),
            "section label renders; html=\n{html}"
        );
        assert!(
            html.contains("Animate"),
            "the Animate control renders; html=\n{html}"
        );
        assert!(
            html.contains("Preview"),
            "the Preview control renders; html=\n{html}"
        );
        // enabled defaults to true → the toggle shows "ON" and the preview button is enabled.
        assert!(
            html.contains("ON"),
            "enabled toggle shows ON state; html=\n{html}"
        );
        assert!(
            html.contains("Play Preview"),
            "preview button shows Play (not Pause) when inactive; html=\n{html}"
        );
    }

    // CredentialRow is prop-only + use_signal — no context needed. The `toasts`
    // prop is a Signal, constructed via the VirtualDom-runtime harness.
    fn credential_row_set_harness() -> Element {
        let toasts = use_signal(Vec::<crate::toast::Toast>::new);
        rsx! {
            CredentialRow {
                name: "openrouter_api_key".to_string(),
                label: "OpenRouter API Key".to_string(),
                is_set: true,
                current_masked: Some("sk-1••••".to_string()),
                toasts,
                on_saved: move |_| {},
            }
        }
    }

    #[test]
    fn credential_row_renders_label_masked_badge_and_save_button() {
        let mut vdom = VirtualDom::new(credential_row_set_harness);
        vdom.rebuild_in_place();
        let html = dioxus_ssr::render(&vdom);
        assert!(
            html.contains("OpenRouter API Key"),
            "the credential label renders; html=\n{html}"
        );
        assert!(
            html.contains("sk-1••••"),
            "the masked value shows in the Saved badge; html=\n{html}"
        );
        assert!(
            html.contains("Saved:"),
            "the set-state badge renders; html=\n{html}"
        );
        assert!(
            html.contains("Save"),
            "the Save button renders; html=\n{html}"
        );
        assert!(
            html.contains("Enter new value to update"),
            "the is_set placeholder renders; html=\n{html}"
        );
        assert!(
            html.contains("Remove"),
            "a saved credential offers a Remove button; html=\n{html}"
        );
    }

    fn credential_row_unset_harness() -> Element {
        let toasts = use_signal(Vec::<crate::toast::Toast>::new);
        rsx! {
            CredentialRow {
                name: "github_token".to_string(),
                label: "GitHub Token".to_string(),
                is_set: false,
                current_masked: None,
                toasts,
                on_saved: move |_| {},
            }
        }
    }

    #[test]
    fn credential_row_renders_not_set_badge_when_unset() {
        let mut vdom = VirtualDom::new(credential_row_unset_harness);
        vdom.rebuild_in_place();
        let html = dioxus_ssr::render(&vdom);
        assert!(
            html.contains("GitHub Token"),
            "the credential label renders; html=\n{html}"
        );
        assert!(
            html.contains("Not set"),
            "the unset-state badge renders; html=\n{html}"
        );
        assert!(
            html.contains("Paste value here"),
            "the unset placeholder renders; html=\n{html}"
        );
        assert!(
            !html.contains("Remove"),
            "nothing is saved, so there is nothing to remove; html=\n{html}"
        );
    }

    // CredentialsSettings consumes four contexts (toasts Signal, BombeEnabled,
    // BombePreview, ProviderPolicySignal — the last for the nested DataSafetySettings)
    // and a use_resource. On first SSR render the resource is pending, so it renders the
    // "Loading…" branch plus the BombeSettings section.
    fn credentials_settings_harness() -> Element {
        use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
        use_context_provider(|| BombeEnabled(Signal::new(true)));
        use_context_provider(|| BombePreview(Signal::new(false)));
        use_context_provider(|| {
            crate::provider_safety::ProviderPolicySignal(Signal::new(
                crate::provider_safety::ProviderPolicyView::default(),
            ))
        });
        rsx! {
            CredentialsSettings {}
        }
    }

    #[test]
    fn credentials_settings_renders_title_intro_and_loading_branch() {
        let mut vdom = VirtualDom::new(credentials_settings_harness);
        vdom.rebuild_in_place();
        let html = dioxus_ssr::render(&vdom);
        assert!(
            html.contains("Settings"),
            "the panel title renders; html=\n{html}"
        );
        assert!(
            html.contains("OS keychain"),
            "the intro copy renders; html=\n{html}"
        );
        // use_resource is pending on first render → loading branch.
        assert!(
            html.contains("Loading"),
            "the pending-resource loading branch renders; html=\n{html}"
        );
        // The Bombe section renders below regardless of the resource state.
        assert!(
            html.contains("Background Animation"),
            "the Bombe settings section renders below; html=\n{html}"
        );
        // The Chat backend control renders below the credentials too.
        assert!(
            html.contains("Chat backend"),
            "the Chat backend control renders; html=\n{html}"
        );
        // The manual OpenRouter "Refresh models" control renders too — unconditionally,
        // unlike the credential rows above it (which wait on the resource).
        assert!(
            html.contains("Refresh models"),
            "the OpenRouter refresh button renders; html=\n{html}"
        );
        // The Data safety toggle (Pass 2 §3) renders too, unconditionally.
        assert!(
            html.contains("Data safety"),
            "the Data safety section renders; html=\n{html}"
        );
        assert!(
            html.contains("SAFE MODE"),
            "the SAFE segment renders; html=\n{html}"
        );
    }

    // OpenRouterModelsRefresh only consumes the toasts context (no resource), so SSR
    // renders its real Idle state directly — no pending-resource branch to work around.
    fn openrouter_refresh_harness() -> Element {
        use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
        rsx! {
            OpenRouterModelsRefresh {}
        }
    }

    #[test]
    fn openrouter_models_refresh_renders_label_and_button_idle_with_no_status_line() {
        let mut vdom = VirtualDom::new(openrouter_refresh_harness);
        vdom.rebuild_in_place();
        let html = dioxus_ssr::render(&vdom);
        assert!(
            html.contains("OpenRouter Models"),
            "the section label renders; html=\n{html}"
        );
        assert!(
            html.contains("Refresh models"),
            "the idle-state button label renders (not \"Refreshing…\"); html=\n{html}"
        );
        // Idle state renders no status line at all (not even an empty span) — the model
        // count / hint text only appears after a refresh has been attempted at least once.
        assert!(
            !html.contains("Add an OpenRouter API key"),
            "the no-key hint must not render before any refresh attempt; html=\n{html}"
        );
        assert!(
            !html.contains("OpenRouter models loaded"),
            "no stale count must render before any refresh attempt; html=\n{html}"
        );
    }

    // AnthropicModelsRefresh mirrors OpenRouterModelsRefresh exactly — same "only consumes
    // toasts, no resource" shape, so SSR renders its real Idle state directly too.
    fn anthropic_refresh_harness() -> Element {
        use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
        rsx! {
            AnthropicModelsRefresh {}
        }
    }

    #[test]
    fn anthropic_models_refresh_renders_label_and_button_idle_with_no_status_line() {
        let mut vdom = VirtualDom::new(anthropic_refresh_harness);
        vdom.rebuild_in_place();
        let html = dioxus_ssr::render(&vdom);
        assert!(
            html.contains("Anthropic Models"),
            "the section label renders; html=\n{html}"
        );
        assert!(
            html.contains("Refresh models"),
            "the idle-state button label renders (not \"Refreshing…\"); html=\n{html}"
        );
        assert!(
            !html.contains("Add an Anthropic API key"),
            "the no-key hint must not render before any refresh attempt; html=\n{html}"
        );
        assert!(
            !html.contains("live Anthropic models loaded"),
            "no stale count must render before any refresh attempt; html=\n{html}"
        );
    }

    // ChatBackendSettings consumes the toasts context and a use_resource. On first SSR
    // render the resource is pending, so it renders the loading branch, but the "Chat
    // backend" label is always present. The pure CLI/API + warning logic is unit-tested in
    // camerata_ui_core::backend; here we lock the label + loading scaffold.
    fn model_backend_harness() -> Element {
        use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
        let revision = use_signal(|| 0u32);
        rsx! {
            ChatBackendSettings { revision }
        }
    }

    /// #454: the chat input limit field takes a whole number (commas allowed), blank for the
    /// default, and refuses anything else with the reason.
    #[test]
    fn the_chat_input_limit_field_reads_a_whole_number_or_blank() {
        assert_eq!(super::parse_chat_input_cap("250,000"), Ok(Some(250_000)));
        assert_eq!(super::parse_chat_input_cap("  "), Ok(None));
        for bad in ["0", "-5", "lots", "1.5"] {
            let why = super::parse_chat_input_cap(bad).expect_err(bad);
            assert!(why.contains("whole number of tokens"), "{why}");
        }
    }

    #[test]
    fn model_backend_settings_renders_label_and_loading_branch() {
        let mut vdom = VirtualDom::new(model_backend_harness);
        vdom.rebuild_in_place();
        let html = dioxus_ssr::render(&vdom);
        assert!(
            html.contains("Chat backend"),
            "the Chat backend label renders; html=\n{html}"
        );
        // use_resource is pending on first render → loading branch.
        assert!(
            html.contains("Loading"),
            "the pending-resource loading branch renders; html=\n{html}"
        );
    }

    // #1185: the Anthropic API key is one of the always-shown credentials, so its row shows
    // whatever the Chat backend is. `CredentialRowList` takes no backend at all: nothing it draws
    // depends on one.
    #[test]
    fn the_anthropic_key_is_one_of_the_always_shown_credentials() {
        assert!(
            ALL_CREDENTIALS
                .iter()
                .any(|(name, label)| *name == ANTHROPIC_API_KEY && *label == "Anthropic API Key"),
            "ALL_CREDENTIALS: {ALL_CREDENTIALS:?}"
        );
    }

    #[component]
    fn RowListProbe(items: Vec<CredentialListItem>) -> Element {
        let toasts = use_signal(Vec::<crate::toast::Toast>::new);
        rsx! {
            CredentialRowList { items, toasts, on_saved: move |_| {} }
        }
    }

    fn render_rows(items: Vec<CredentialListItem>) -> String {
        let mut vdom = VirtualDom::new_with_props(RowListProbe, RowListProbeProps { items });
        vdom.rebuild_in_place();
        dioxus_ssr::render(&vdom)
    }

    #[test]
    fn the_anthropic_key_row_shows_with_its_input_and_not_set_when_no_key_is_saved() {
        let html = render_rows(Vec::new());
        assert!(html.contains("Anthropic API Key"), "html=\n{html}");
        assert!(html.contains("Not set"), "html=\n{html}");
        assert!(
            html.contains("id=\"credential-row-anthropic_api_key\""),
            "the row has an id a link can name; html=\n{html}"
        );
        assert!(
            html.contains("id=\"credential-input-anthropic_api_key\""),
            "its input has an id a link can focus; html=\n{html}"
        );
        assert!(html.contains("Save"), "html=\n{html}");
    }

    #[test]
    fn the_anthropic_key_row_shows_the_masked_value_once_a_key_is_saved() {
        let html = render_rows(vec![CredentialListItem {
            name: ANTHROPIC_API_KEY.to_string(),
            is_set: true,
            masked: Some("sk-a••••".to_string()),
        }]);
        assert!(html.contains("Saved: sk-a••••"), "html=\n{html}");
    }
}
