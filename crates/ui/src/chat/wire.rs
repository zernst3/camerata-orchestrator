use super::*;
use crate::server_line::sent;
use camerata_ui::app_folder::AppFolder;

// ── wire types ────────────────────────────────────────────────────────────────

#[derive(Clone, PartialEq, Debug, Default, serde::Deserialize)]
pub(super) struct ChatResp {
    pub(super) text: String,
    #[serde(default)]
    pub(super) backend: String,
    /// The server sent the version built on what the last answer was given
    /// ([`super::routed_turn::ChatAsk::continued`]).
    #[serde(default)]
    pub(super) continued: bool,
    /// What this call cost, when the backend says so.
    #[serde(default)]
    pub(super) cost_usd: Option<f64>,
    /// What the app says below the answer. Filled in by the turn, never by the server.
    #[serde(skip)]
    pub(super) looked_at: Option<LookedAt>,
    /// The pieces a further question about the same row can build on. Filled in by the turn,
    /// never by the server.
    #[serde(skip)]
    pub(super) sent: SentPieces,
}

/// The pieces an answer was given together with the row it is about. They say which row that is,
/// so what was picked for one row never goes out beside another.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct SentPieces {
    row: String,
    ids: Vec<String>,
}

impl SentPieces {
    pub(super) fn new(row: Option<&FindingContext>, ids: Vec<String>) -> Self {
        Self {
            row: row.map(FindingContext::row).unwrap_or_default(),
            ids,
        }
    }

    /// The pieces, to keep with a conversation that is about one row.
    pub(super) fn into_ids(self) -> Vec<String> {
        self.ids
    }

    /// The pieces, when they went out with `row`.
    pub(super) fn with_row(&self, row: Option<&FindingContext>) -> Vec<String> {
        match row {
            Some(row) if row.row() == self.row => self.ids.clone(),
            _ => Vec::new(),
        }
    }
}

/// One turn in the local transcript.
#[derive(Clone, PartialEq)]
pub(super) struct Turn {
    pub(super) role: &'static str, // "you" | "ai"
    pub(super) text: String,
    /// The stored summary of the finished exchange this turn closes (an "ai" turn); `None` until
    /// it is made (#1136).
    pub(super) summary: Option<String>,
    /// The project this turn ran under (`None` when it named none), so it never rides a request
    /// that names another project (#1136).
    pub(super) project: Option<String>,
    /// The pieces this answer was given together with the row it is about, so the next question
    /// about the row can build on them.
    pub(super) sent: SentPieces,
    /// What the app says below this answer.
    pub(super) looked_at: Option<LookedAt>,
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

    // The model a turn falls back to when the router names none. Not "the first Claude model":
    // the registry lists the priciest tier first, which made Fable the default (#1558).
    let default = camerata_ui_core::models::registry_fallback_model(
        &models,
        camerata_api_types::project::DEFAULT_MODEL,
    );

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

/// Persist the app-level chat assistant model via `POST /api/settings/chat-model`. Best-effort.
pub(super) async fn save_app_chat_model(folder: &AppFolder, model: &str) -> bool {
    let body = serde_json::json!({ "model": model });
    sent(
        folder,
        reqwest::Client::new()
            .post(format!("{}/api/settings/chat-model", crate::bff_base()))
            .json(&body),
    )
    .await
    .map(|r| r.status().is_success())
    .unwrap_or(false)
}

/// Persist a project's Chat model role (#454) via the step-models route the project's other model
/// roles use (`step: "chat"`). Best-effort.
pub(super) async fn save_project_chat_model(
    folder: &AppFolder,
    project_id: &str,
    model: &str,
) -> bool {
    let body = serde_json::json!({ "step": "chat", "model": model });
    let resp = sent(
        folder,
        reqwest::Client::new()
            .post(format!(
                "{}/api/projects/{project_id}/step-models",
                crate::bff_base()
            ))
            .json(&body),
    )
    .await;
    match resp {
        Ok(r) if r.status().is_success() => r
            .json::<serde_json::Value>()
            .await
            .is_ok_and(|v| v["ok"] == serde_json::json!(true)),
        _ => false,
    }
}

/// Persist the operator's pick from the chat select: while a project is open (`project` is its
/// id) as that project's Chat model role, otherwise as the app-level chat model. Only a real
/// registry model is saved; the loading placeholder, "default" and ids the registry does not
/// know are refused (returns false and posts nothing).
pub(super) async fn persist_chat_choice(
    folder: &AppFolder,
    models: &Option<ModelsResp>,
    chosen: &str,
    project: Option<&str>,
) -> bool {
    use camerata_ui_core::chat_router::ROUTER_CHOICE;
    let router = chosen.trim().eq_ignore_ascii_case(ROUTER_CHOICE);
    if !router && !camerata_ui_core::models::is_registry_model(models, chosen) {
        return false;
    }
    match project.filter(|id| !id.trim().is_empty()) {
        // A project keeps the word "router": a blank role would let the app-level model back in.
        Some(id) => {
            save_project_chat_model(folder, id, if router { ROUTER_CHOICE } else { chosen }).await
        }
        // Outside a project the router is the default, so choosing it clears the saved model.
        None => save_app_chat_model(folder, if router { "" } else { chosen }).await,
    }
}

/// Everything the review holds about one row, and the inspection it was read from.
#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize)]
pub(crate) struct FocusedText {
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub inspection: String,
    /// What may be looked up in the row's code.
    #[serde(default)]
    pub code: camerata_api_types::chat_look_up::CodeAccess,
}

/// Read the focused context of one row (#454): `GET /api/projects/:id/chat/finding?key=<site
/// key>`. The server reads the project's latest inspection, the rule's full text and a redacted
/// window of the project's own clone. `Err` carries the server's reason, or what went wrong.
pub(super) async fn fetch_focused_finding(
    project_id: &str,
    site_key: &str,
) -> Result<FocusedText, String> {
    let resp = reqwest::Client::new()
        .get(format!(
            "{}/api/projects/{project_id}/chat/finding",
            crate::bff_base()
        ))
        .query(&[("key", site_key)])
        .send()
        .await
        .map_err(|_| "the server could not be reached".to_string())?;
    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        let message = serde_json::from_str::<serde_json::Value>(&body)
            .ok()
            .and_then(|v| v["message"].as_str().map(str::to_string))
            .filter(|m| !m.trim().is_empty())
            .unwrap_or_else(|| format!("the server answered {status}"));
        return Err(message);
    }
    serde_json::from_str::<FocusedText>(&body)
        .map_err(|_| "the server's answer could not be read".to_string())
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
#[derive(Clone, Debug, serde::Serialize)]
pub(super) struct ChatHistoryTurn {
    pub(super) role: &'static str,
    pub(super) content: String,
    /// The stored summary of the exchange this entry closes; kept local, never sent to the server.
    #[serde(skip)]
    pub(super) summary: Option<String>,
    /// The project the exchange ran under; kept local, never sent to the server.
    #[serde(skip)]
    pub(super) project: Option<String>,
    /// The pieces the answer was given with its row; kept local, never sent to the server.
    #[serde(skip)]
    pub(super) sent: SentPieces,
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
            summary: t.summary.clone(),
            project: t.project.clone(),
            sent: t.sent.clone(),
        })
        .collect()
}

/// What a question is sent with.
pub(super) struct Question {
    pub text: String,
    pub project_open: bool,
    pub catalog: String,
    pub choice: ModelChoice,
    pub finding: Option<FindingContext>,
}

/// One chat turn: build the context fresh (project layers only when a project is open), route the
/// question through the directory and send only the picked pieces, naming the same project. Both
/// send paths call this.
///
/// `of_project` is the project a question about a row belongs to. The context is the one of the
/// project that is open when it is read, which can be another one by then. `Err` says why nothing
/// was asked: no model gets a question together with another project's results.
pub(super) async fn run_turn(
    folder: AppFolder,
    question: Question,
    of_project: Option<&str>,
    history: Vec<ChatHistoryTurn>,
) -> Result<TurnRun, String> {
    let Question {
        text,
        project_open,
        catalog,
        choice,
        finding,
    } = question;
    let ctx = build_send_context(project_open, catalog, finding).await;
    if let Some(project) = of_project {
        match ctx.project_id() {
            Some(open) if open == project => {}
            Some(_) => {
                return Err("Another project was opened, so this question was not asked.".into())
            }
            None => {
                return Err("The project could not be read, so this question was not asked.".into())
            }
        }
    }
    let settings = fetch_router_settings().await;
    let caller = HttpCaller(folder);
    let reply = routed_turn(&caller, &ctx, &settings, &choice, &text, history).await;
    Ok(TurnRun {
        caller,
        reply,
        ctx,
        settings,
    })
}

/// What one chat turn leaves behind: the reply, and the context and settings it ran with (the
/// summary call that follows reuses them instead of fetching again).
pub(super) struct TurnRun {
    caller: HttpCaller,
    pub(super) reply: Result<ChatResp, String>,
    ctx: ChatContext,
    settings: RouterSettings,
}

impl TurnRun {
    /// The pieces a further question about the same row can build on (none after a failure).
    pub(super) fn sent(&self) -> SentPieces {
        self.reply
            .as_ref()
            .map(|r| r.sent.clone())
            .unwrap_or_default()
    }

    /// What the app says below the answer (nothing after a failure).
    pub(super) fn looked_at(&self) -> Option<LookedAt> {
        self.reply.as_ref().ok().and_then(|r| r.looked_at.clone())
    }

    /// The project this turn ran under (the one its request named), or `None`.
    pub(super) fn project(&self) -> Option<String> {
        self.ctx.project_id().map(str::to_string)
    }

    /// The summary of this finished turn (#1136): one small call on the Chat router model through
    /// `/api/chat`, so usage counts it. A failed reply is not worth a call and gets the fixed
    /// rule, as does any failed summary call.
    pub(super) async fn summary(&self, question: &str, reply_text: &str) -> String {
        let turn = super::turn_summary::TurnRecord {
            user: question.to_string(),
            assistant: reply_text.to_string(),
            summary: None,
        };
        if self.reply.is_err() {
            return super::turn_summary::fallback_summary(&turn);
        }
        super::turn_summary::summary_for(&self.caller, &self.ctx, &self.settings, &turn).await
    }
}

pub(super) async fn send_chat(folder: &AppFolder, ask: ChatAsk<'_>) -> Result<ChatResp, String> {
    // `project_id` names the project whose data the system prompt carries (null on the home
    // screen); the server applies THAT project's client-engagement lock.
    let mut body = serde_json::json!({
        "prompt": ask.prompt,
        "model": ask.model,
        "system": ask.system,
        "project_id": ask.project_id,
        "history": ask.history,
    });
    if ask.once {
        body["once"] = serde_json::json!(true);
    }
    if let Some((stable_end, shared_end)) = ask.ends {
        body["ends"] = serde_json::json!({ "stable": stable_end, "shared": shared_end });
    }
    if let Some(c) = ask.continued {
        body["continued"] = serde_json::json!({
            "system": c.system,
            "ends": { "stable": c.stable_end, "shared": c.shared_end },
        });
    }
    let resp = crate::server_line::sent(
        folder,
        reqwest::Client::new()
            .post(format!("{}/api/chat", crate::bff_base()))
            .json(&body),
    )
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
