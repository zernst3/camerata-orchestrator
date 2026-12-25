//! One routed chat turn (#1136): the router call, the fetch of only the picked pieces, the answer
//! and at most one capped follow-up fetch. The model calls go through [`ChatCaller`] so tests can
//! stub them.

use super::*;
use camerata_ui::app_folder::AppFolder;
use camerata_ui_core::chat_router::{
    choose_model, keyword_pick, parse_followup, parse_router_reply, router_prompt,
    router_system_prompt, strip_followup, validate_chat_context_budget, FOLLOWUP_FETCH_CAP,
    FOLLOWUP_MAX_PIECES, ROUTER_TIMEOUT_SECS,
};

/// How long the router call may take. A router that is slow or hung falls back to the keyword
/// pick (with the fallback note) instead of holding the question.
pub(crate) const ROUTER_TIMEOUT: std::time::Duration =
    std::time::Duration::from_secs(ROUTER_TIMEOUT_SECS);

/// The settings one turn reads: the "Chat context budget" and the router's model.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RouterSettings {
    pub budget: u64,
    pub router_model: String,
}

impl Default for RouterSettings {
    fn default() -> Self {
        Self {
            budget: camerata_ui_core::chat_router::DEFAULT_CHAT_CONTEXT_BUDGET,
            router_model: camerata_ui_core::chat_router::DEFAULT_ROUTER_MODEL.to_string(),
        }
    }
}

/// The two settings from `GET /api/settings`; the built-in defaults when it is unreachable.
pub(super) async fn fetch_router_settings() -> RouterSettings {
    #[derive(serde::Deserialize)]
    struct Lite {
        #[serde(default)]
        chat_context_budget: u64,
        #[serde(default)]
        chat_router_model: String,
    }
    let got: Option<Lite> = async {
        reqwest::get(format!("{}/api/settings", crate::bff_base()))
            .await
            .ok()?
            .json()
            .await
            .ok()
    }
    .await;
    let d = RouterSettings::default();
    match got {
        Some(l) => RouterSettings {
            // A value outside the accepted range (an older settings file) is not used.
            budget: match validate_chat_context_budget(Some(l.chat_context_budget)) {
                Ok(Some(n)) => n,
                _ => d.budget,
            },
            router_model: if l.chat_router_model.trim().is_empty() {
                d.router_model
            } else {
                l.chat_router_model
            },
        },
        None => d,
    }
}

/// One model call. The real one posts to `/api/chat`; tests stub it.
pub(super) trait ChatCaller {
    async fn call(
        &self,
        model: &str,
        system: &str,
        prompt: &str,
        project_id: Option<&str>,
        history: Vec<ChatHistoryTurn>,
    ) -> Result<ChatResp, String>;
}

/// The real caller: `POST /api/chat`.
pub(super) struct HttpCaller(pub AppFolder);

impl ChatCaller for HttpCaller {
    async fn call(
        &self,
        model: &str,
        system: &str,
        prompt: &str,
        project_id: Option<&str>,
        history: Vec<ChatHistoryTurn>,
    ) -> Result<ChatResp, String> {
        send_chat(&self.0, prompt, model, system, project_id, history).await
    }
}

/// What the router chose, and how.
struct Routed {
    ids: Vec<String>,
    model: Option<String>,
    fell_back: bool,
}

/// Ask the router, or fall back to the keyword match when the call fails or the reply is unusable.
async fn route<C: ChatCaller>(
    caller: &C,
    ctx: &ChatContext,
    settings: &RouterSettings,
    allowed_models: &[String],
    question: &str,
) -> Routed {
    let registry = ctx.registry();
    let client_allowed = ctx.client_allowed();
    let directory = registry.directory_for_budget(client_allowed, settings.budget);
    // A router call that does not answer in time counts as a failed call.
    let reply = tokio::time::timeout(
        ROUTER_TIMEOUT,
        caller.call(
            &settings.router_model,
            &router_system_prompt(allowed_models),
            &router_prompt(&directory, &[], question),
            ctx.project_id(),
            Vec::new(),
        ),
    )
    .await;
    if let Ok(Ok(r)) = reply {
        if let Ok(pick) = parse_router_reply(&r.text, &registry) {
            return Routed {
                ids: pick.piece_ids,
                model: pick.model,
                fell_back: false,
            };
        }
    }
    Routed {
        ids: keyword_pick(&registry, question, client_allowed, 4),
        model: None,
        fell_back: true,
    }
}

/// The line put before the answer when the router could not be used.
pub(crate) const FALLBACK_NOTE: &str =
    "(The router model could not be used for this question, so the sources were picked by keyword.)\n\n";

/// What the chat says when the server refuses a question as too large and the cause is the app's
/// own context, not the question.
pub(crate) const APP_CONTEXT_BUG: &str =
    "This is a Camerata bug: the assistant's context grew past its limit. Please report it.";

/// What the chat says when the server refuses a question as too large and the earlier turns are
/// the bulk of it.
pub(crate) const LONG_CHAT_413: &str =
    "This chat is too long: the earlier turns alone are over the limit. Start a new chat to drop them.";

/// Rewrite a "413 Payload Too Large" refusal into whose cause it is. The HTTP status decides
/// (the error text starts with `backend error 413`), never a "413" somewhere in the text. Three
/// cases, in order: the typed question alone is over the budget (the server's own text stands),
/// the earlier turns alone are over the budget (the chat is too long: start a new one), else the
/// app's own context grew past its budget and that is the app's bug. The server's "ask about
/// less" advice is not repeated where it would not help. Any other error is returned as it was.
fn blame_for_refusal(
    err: String,
    question: &str,
    history: &[ChatHistoryTurn],
    budget: u64,
) -> String {
    if !err.starts_with("backend error 413") {
        return err;
    }
    let estimate = camerata_ui_core::chat_router::estimate_tokens;
    if estimate(question) > budget {
        return err;
    }
    let history_tokens: u64 = history.iter().map(|t| estimate(&t.content)).sum();
    if history_tokens > budget {
        return LONG_CHAT_413.to_string();
    }
    format!(
        "{APP_CONTEXT_BUG} The \"Chat context budget\" setting (now {budget} tokens) caps what \
         the app adds to one question; the question itself was small."
    )
}

/// The operator's model selection for one chat turn, grouped so the turn functions stay under the
/// argument limit.
#[derive(Clone, Debug, Default)]
pub(crate) struct ModelChoice {
    /// The model used when the router names none (the chat header's current model).
    pub header_model: String,
    /// True when the operator picked `header_model` in the header (it then beats the router).
    pub header_override: bool,
    /// The models the router may choose from.
    pub allowed_models: Vec<String>,
}

/// Run one chat turn: route, fetch only the picked pieces, answer, and fetch once more if the
/// answering model asks. `header_override` is the model the operator picked in the chat header
/// (always wins over the router's choice); `header_model` is the model used otherwise.
pub(super) async fn routed_turn<C: ChatCaller>(
    caller: &C,
    ctx: &ChatContext,
    settings: &RouterSettings,
    choice: &ModelChoice,
    question: &str,
    history: Vec<ChatHistoryTurn>,
) -> Result<ChatResp, String> {
    // The chat's finished turns become registered pieces; only the last two ride whole in the
    // history, the earlier ones go in as their stored summaries (a missing one by the fixed rule).
    let history = super::turn_summary::scope_history(history, ctx.project_id());
    let records = super::turn_summary::history_to_records(&history);
    let whole_from = 2 * super::turn_summary::earlier_count(records.len());
    let history: Vec<ChatHistoryTurn> = history.into_iter().skip(whole_from).collect();
    let ctx = &ctx.clone().with_turns(records);
    let routed = route(caller, ctx, settings, &choice.allowed_models, question).await;
    let model = choose_model(
        choice
            .header_override
            .then_some(choice.header_model.as_str()),
        routed.model.as_deref(),
        &choice.allowed_models,
        &choice.header_model,
    );
    let mut picked = routed.ids.clone();
    let mut resp = {
        let a = ctx.routed_prompt(&picked, question, settings.budget);
        caller
            .call(
                &model,
                &a.system,
                question,
                ctx.project_id(),
                history.clone(),
            )
            .await
            .map_err(|e| blame_for_refusal(e, question, &history, settings.budget))?
    };
    for _ in 0..FOLLOWUP_FETCH_CAP {
        let Some(more) = parse_followup(&resp.text, &ctx.registry()) else {
            break;
        };
        // The cap counts pieces after a group or a source id expands, never ids.
        let mut pieces = ctx
            .registry()
            .expand(&more.piece_ids, question, FOLLOWUP_MAX_PIECES);
        pieces.truncate(FOLLOWUP_MAX_PIECES);
        picked.extend(pieces);
        let a = ctx.routed_prompt(&picked, question, settings.budget);
        resp = caller
            .call(
                &model,
                &a.system,
                question,
                ctx.project_id(),
                history.clone(),
            )
            .await
            .map_err(|e| blame_for_refusal(e, question, &history, settings.budget))?;
    }
    // A second marker is not honored (the cap): it is removed from what the operator reads.
    resp.text = strip_followup(&resp.text);
    if routed.fell_back {
        resp.text = format!("{FALLBACK_NOTE}{}", resp.text);
    }
    Ok(resp)
}
