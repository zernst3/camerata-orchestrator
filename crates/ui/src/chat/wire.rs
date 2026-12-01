use super::*;

// ── wire types ────────────────────────────────────────────────────────────────

#[derive(Clone, PartialEq, Debug, serde::Deserialize)]
pub(super) struct ChatResp {
    pub(super) text: String,
    #[serde(default)]
    pub(super) backend: String,
}

/// One turn in the local transcript.
#[derive(Clone, PartialEq)]
pub(super) struct Turn {
    pub(super) role: &'static str, // "you" | "ai"
    pub(super) text: String,
}

// ── network helpers ───────────────────────────────────────────────────────────

/// Wire shape from `GET /api/models/registry`.
#[derive(serde::Deserialize)]
struct RegistryEntryWire {
    id: String,
    display: String,
    #[serde(default)]
    provider: String,
    #[serde(default)]
    free: bool,
    #[serde(default)]
    tool_use: bool,
    #[serde(default)]
    context: u64,
    #[serde(default)]
    price_out: f64,
    #[serde(default)]
    caching: bool,
}

#[derive(serde::Deserialize)]
struct RegistryResp {
    models: Vec<RegistryEntryWire>,
}

pub(crate) async fn fetch_models() -> Option<ModelsResp> {
    let resp: RegistryResp = reqwest::get(format!("{}/api/models/registry", crate::bff_base()))
        .await
        .ok()?
        .json()
        .await
        .ok()?;

    let models: Vec<ModelOption> = resp
        .models
        .into_iter()
        .map(|e| {
            let mut parts = Vec::<String>::new();
            // Price: FREE or $<price_out>/M.
            if e.free {
                parts.push("FREE".to_string());
            } else if e.price_out > 0.0 {
                let formatted = if e.price_out >= 10.0 {
                    format!("${:.0}/M", e.price_out)
                } else if e.price_out >= 1.0 {
                    let s = format!("{:.1}", e.price_out);
                    format!("${}/M", s.trim_end_matches('0').trim_end_matches('.'))
                } else {
                    let s = format!("{:.2}", e.price_out);
                    format!("${}/M", s.trim_end_matches('0').trim_end_matches('.'))
                };
                parts.push(formatted);
            }
            // Tool-use.
            if e.tool_use {
                parts.push("tool-use".to_string());
            } else {
                parts.push("no-tools".to_string());
            }
            // Context.
            if e.context > 0 {
                parts.push(format!("{}K", e.context / 1000));
            }
            // Caching.
            if e.caching {
                parts.push("cache".to_string());
            }
            let label = if parts.is_empty() {
                e.display.clone()
            } else {
                format!("{}  {}", e.display, parts.join(" · "))
            };
            ModelOption {
                label,
                id: e.id,
                provider: e.provider,
            }
        })
        .collect();

    let default = models
        .iter()
        .find(|m| m.provider == "claude")
        .or_else(|| models.first())
        .map(|m| m.id.clone())
        .unwrap_or_default();

    // `backend` not returned by the registry endpoint; leave empty (shown only when non-empty).
    Some(ModelsResp {
        models,
        default,
        backend: String::new(),
    })
}

/// The subset of `GET /api/settings` the chat selector needs: the APP-LEVEL (cross-project)
/// chat assistant model. The chat is a global assistant, so its model is an app setting.
#[derive(serde::Deserialize)]
struct SettingsLite {
    #[serde(default)]
    chat_model: Option<String>,
}

/// Fetch the app-level chat assistant model from `GET /api/settings`. `None` when unset/blank
/// or the server is unreachable.
pub(super) async fn fetch_app_chat_model() -> Option<String> {
    let s: SettingsLite = reqwest::get(format!("{}/api/settings", crate::bff_base()))
        .await
        .ok()?
        .json()
        .await
        .ok()?;
    s.chat_model
        .filter(|m| !m.trim().is_empty() && !m.trim().eq_ignore_ascii_case("default"))
}

/// The Chat backend setting (`cli` or `api`) from `GET /api/settings`; `None` when unreachable.
pub(super) async fn fetch_chat_backend() -> Option<String> {
    #[derive(serde::Deserialize)]
    struct BackendLite {
        #[serde(default)]
        chat_backend: Option<String>,
    }
    let s: BackendLite = reqwest::get(format!("{}/api/settings", crate::bff_base()))
        .await
        .ok()?
        .json()
        .await
        .ok()?;
    s.chat_backend.filter(|b| !b.trim().is_empty())
}

/// Persist the app-level chat assistant model via `POST /api/settings/chat-model`. Best-effort.
pub(super) async fn save_app_chat_model(model: &str) -> bool {
    let body = serde_json::json!({ "model": model });
    reqwest::Client::new()
        .post(format!("{}/api/settings/chat-model", crate::bff_base()))
        .json(&body)
        .send()
        .await
        .map(|r| r.status().is_success())
        .unwrap_or(false)
}

/// Persist the operator's pick from the chat select. Only a real registry model is saved; the
/// loading placeholder, "default" and ids the registry does not know are refused (returns false
/// and posts nothing).
pub(super) async fn persist_chat_choice(models: &Option<ModelsResp>, chosen: &str) -> bool {
    if !camerata_ui_core::models::is_registry_model(models, chosen) {
        return false;
    }
    save_app_chat_model(chosen).await
}

/// Capture a chat reply as a project-memory learning (#112): resolve the active project, then POST
/// the text as a human-curated (Approved) entry. Returns true on success (false when there is no
/// active project or the request fails).
pub(super) async fn add_chat_learning(text: &str) -> bool {
    #[derive(serde::Deserialize)]
    struct ActiveId {
        id: String,
    }
    let base = crate::bff_base();
    let resp = match reqwest::get(format!("{base}/api/projects/active")).await {
        Ok(r) => r,
        Err(_) => return false,
    };
    let Some(active) = resp.json::<Option<ActiveId>>().await.ok().flatten() else {
        return false;
    };
    reqwest::Client::new()
        .post(format!("{base}/api/projects/{}/memory", active.id))
        .json(&serde_json::json!({ "kind": "decision", "text": text }))
        .send()
        .await
        .map(|r| r.status().is_success())
        .unwrap_or(false)
}

/// A prior chat turn sent to the server so the model has conversation context.
/// Mirrors `ChatTurn` in `crates/server/src/lib.rs`; role is "user" or "assistant".
#[derive(Clone, serde::Serialize)]
pub(super) struct ChatHistoryTurn {
    pub(super) role: &'static str,
    pub(super) content: String,
}

/// Build the history payload from the current turns signal.
/// Converts the local `Turn` (role = "you" | "ai") into the server-facing
/// `ChatHistoryTurn` (role = "user" | "assistant"). The new message being sent
/// is NOT included — that is `prompt` on the request.
pub(super) fn turns_to_history(turns: &[Turn]) -> Vec<ChatHistoryTurn> {
    turns
        .iter()
        .map(|t| ChatHistoryTurn {
            role: if t.role == "you" { "user" } else { "assistant" },
            content: t.text.clone(),
        })
        .collect()
}

/// One chat turn: build the context fresh (project layers only when a project is open), build
/// the system prompt from it, and send it naming the same project. Both send paths call this.
pub(super) async fn run_turn(
    project_open: bool,
    catalog: String,
    finding: Option<FindingContext>,
    prompt: &str,
    model: &str,
    history: Vec<ChatHistoryTurn>,
) -> Result<ChatResp, String> {
    let ctx = build_send_context(project_open, catalog, finding).await;
    send_chat(
        prompt,
        model,
        &ctx.system_prompt(),
        ctx.project_id(),
        history,
    )
    .await
}

pub(super) async fn send_chat(
    prompt: &str,
    model: &str,
    system: &str,
    project_id: Option<&str>,
    history: Vec<ChatHistoryTurn>,
) -> Result<ChatResp, String> {
    // `project_id` names the project whose data the system prompt carries (null on the home
    // screen); the server applies THAT project's client-engagement lock.
    let body = serde_json::json!({
        "prompt": prompt,
        "model": model,
        "system": system,
        "project_id": project_id,
        "history": history,
    });
    let resp = reqwest::Client::new()
        .post(format!("{}/api/chat", crate::bff_base()))
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("request to /api/chat failed: {e}"))?;
    let status = resp.status();
    // Read the body as text first so a non-2xx error body (e.g. the real `claude`
    // CLI failure the server surfaces) is preserved instead of being swallowed by
    // a failed `ChatResp` deserialize. This is the difference between the user
    // seeing the actual error and seeing a generic "(no response)".
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(format!("backend error {status}: {text}"));
    }
    serde_json::from_str::<ChatResp>(&text)
        .map_err(|e| format!("could not parse chat response ({e}); raw body: {text}"))
}

/// Decide the assistant turn text from a `send_chat` outcome. Pure (no I/O) so it
/// is unit-testable: a real backend error is now shown verbatim instead of a
/// generic "no response" line that hid the cause.
pub(super) fn chat_reply_text(reply: Result<ChatResp, String>) -> String {
    match reply {
        Ok(r) if !r.text.trim().is_empty() => r.text,
        Ok(_) => "(the model returned an empty response)".to_string(),
        Err(e) => format!("\u{26a0} chat failed: {e}"),
    }
}
