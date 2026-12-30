//! One routed chat turn (#1136): the router call, the fetch of only the picked pieces, the answer
//! and at most one capped follow-up fetch. The model calls go through [`ChatCaller`] so tests can
//! stub them.

use super::*;
use camerata_api_types::chat_look_up::{LookUpReq, LookedUp};
use camerata_ui::app_folder::AppFolder;
use camerata_ui_core::chat_router::{
    choose_model, keyword_pick, parse_followup, parse_router_reply, router_request, strip_followup,
    strip_look_ups, validate_chat_context_budget, Assembled, FOLLOWUP_FETCH_CAP,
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

/// What one model call sends.
#[derive(Clone, Debug, Default)]
pub(super) struct ChatAsk<'a> {
    pub model: &'a str,
    /// The instructions and the context, stable text first.
    pub system: &'a str,
    /// Where the text every question repeats ends, and where the text a further question on the
    /// same row repeats ends. `None` when the whole of `system` is the same each time.
    pub ends: Option<(usize, usize)>,
    /// The same question built on what the last answer was given (`continued_prompt`). The server
    /// sends whichever costs less.
    pub continued: Option<&'a Assembled>,
    /// Nothing will ask with this text again, so it is not worth a cache write.
    pub once: bool,
    pub prompt: &'a str,
    pub project_id: Option<&'a str>,
    pub history: Vec<ChatHistoryTurn>,
}

/// One model call. The real one posts to `/api/chat`; tests stub it.
pub(super) trait ChatCaller {
    async fn call(&self, ask: ChatAsk<'_>) -> Result<ChatResp, String>;

    /// Look things up in the code of the row asked about. No model is called.
    async fn look_up(
        &self,
        _about: &FindingContext,
        _req: &LookUpReq,
    ) -> Result<Vec<LookedUp>, String> {
        Err("Nothing can be looked up here.".to_string())
    }
}

/// The real caller: `POST /api/chat`.
pub(super) struct HttpCaller(pub AppFolder);

impl ChatCaller for HttpCaller {
    async fn call(&self, ask: ChatAsk<'_>) -> Result<ChatResp, String> {
        send_chat(&self.0, ask).await
    }

    async fn look_up(
        &self,
        about: &FindingContext,
        req: &LookUpReq,
    ) -> Result<Vec<LookedUp>, String> {
        super::look_up::send_look_up(&self.0, about, req).await
    }
}

/// What the router chose, and how.
struct Routed {
    ids: Vec<String>,
    model: Option<String>,
    fell_back: bool,
    /// What the call cost, when it said so.
    cost_usd: Option<f64>,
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
    let (system, prompt) = router_request(
        allowed_models,
        &directory,
        &registry.question_directory(client_allowed, settings.budget),
        question,
    );
    // A router call that does not answer in time counts as a failed call.
    let reply = tokio::time::timeout(
        ROUTER_TIMEOUT,
        caller.call(ChatAsk {
            model: &settings.router_model,
            system: &system,
            prompt: &prompt,
            project_id: ctx.project_id(),
            ..ChatAsk::default()
        }),
    )
    .await;
    // A reply that cannot be used was paid for all the same.
    let mut cost_usd = None;
    if let Ok(Ok(r)) = reply {
        cost_usd = r.cost_usd;
        if let Ok(pick) = parse_router_reply(&r.text, &registry) {
            return Routed {
                ids: pick.piece_ids,
                model: pick.model,
                fell_back: false,
                cost_usd,
            };
        }
    }
    Routed {
        ids: keyword_pick(&registry, question, client_allowed, 4),
        model: None,
        fell_back: true,
        cost_usd,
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

/// Shown when the model asked for more than one question has and wrote nothing else.
pub(crate) const ONLY_LOOK_UPS: &str =
    "The assistant asked for more look-ups than one question has and gave no answer. Ask again \
     about a smaller part.";

/// Run one chat turn: route, fetch only the picked pieces, answer, fetch once more if the
/// answering model asks and look up in the code of the row asked about, in a few rounds.
/// `header_override` is the model the operator picked in the chat header (always wins over the
/// router's choice); `header_model` is the model used otherwise.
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
    let mut ctx = ctx.clone().with_turns(records);
    let routed = route(caller, &ctx, settings, &choice.allowed_models, question).await;
    let model = choose_model(
        choice
            .header_override
            .then_some(choice.header_model.as_str()),
        routed.model.as_deref(),
        &choice.allowed_models,
        &choice.header_model,
    );
    let mut picked = routed.ids.clone();
    // What the last answer about this row was given, so a further question can build on it.
    let sent = history
        .last()
        .map(|t| t.sent.with_row(ctx.finding.as_ref()))
        .unwrap_or_default();
    let answer = Answer {
        caller,
        budget: settings.budget,
        model: &model,
        question,
        history: &history,
    };
    let (mut resp, mut given) = answer.ask(&ctx, &picked, sent).await?;
    let mut cost = routed.cost_usd.zip(resp.cost_usd).map(|(a, b)| a + b);
    let mut fetches = FOLLOWUP_FETCH_CAP;
    let mut rounds = super::look_up::Rounds::of(&ctx);
    loop {
        let registry = ctx.registry();
        let more = if fetches > 0 {
            parse_followup(&resp.text, &registry)
        } else {
            None
        };
        let looked_up = rounds.run(caller, &mut ctx, &model, &resp.text).await;
        if more.is_none() && !looked_up {
            break;
        }
        if let Some(more) = more {
            fetches -= 1;
            // The cap counts pieces after a group or a source id expands, never ids. What the
            // model already has is not fetched again.
            picked = registry.expand(&picked, question, 3);
            picked.extend(registry.expand_more(
                &more.piece_ids,
                question,
                &given.included,
                FOLLOWUP_MAX_PIECES,
            ));
        }
        let sent = resp.sent.with_row(ctx.finding.as_ref());
        (resp, given) = answer.ask(&ctx, &picked, sent).await?;
        cost = cost.zip(resp.cost_usd).map(|(a, b)| a + b);
    }
    // A marker over the limits is not honored: it is removed from what the operator reads.
    resp.text = strip_followup(&resp.text);
    if ctx.finding.as_ref().is_some_and(|f| f.code.is_open()) {
        let text = strip_look_ups(&resp.text);
        if text != resp.text && text.trim().is_empty() {
            resp.text = ONLY_LOOK_UPS.to_string();
        } else {
            resp.text = text;
        }
    }
    resp.looked_at = super::look_up::looked_at_for(&ctx, &resp.text, &given, cost);
    if routed.fell_back {
        resp.text = format!("{FALLBACK_NOTE}{}", resp.text);
    }
    Ok(resp)
}

/// One question's answering call, asked once and again after each fetch or round of look-ups.
struct Answer<'a, C> {
    caller: &'a C,
    budget: u64,
    model: &'a str,
    question: &'a str,
    history: &'a [ChatHistoryTurn],
}

impl<C: ChatCaller> Answer<'_, C> {
    /// Ask with the `picked` pieces, offering to build on the pieces already `sent`. Returns the
    /// reply, which names what a further question can build on, and what the model was given.
    async fn ask(
        &self,
        ctx: &ChatContext,
        picked: &[String],
        sent: Vec<String>,
    ) -> Result<(ChatResp, Assembled), String> {
        let a = ctx.routed_prompt(picked, self.question, self.budget);
        let continued = ctx.continued_prompt(&sent, picked, self.question, self.budget);
        let mut resp = self
            .caller
            .call(ChatAsk {
                model: self.model,
                system: &a.system,
                ends: Some((a.stable_end, a.shared_end)),
                continued: continued.as_ref(),
                once: false,
                prompt: self.question,
                project_id: ctx.project_id(),
                history: self.history.to_vec(),
            })
            .await
            .map_err(|e| blame_for_refusal(e, self.question, self.history, self.budget))?;
        let given = match continued {
            Some(c) if resp.continued => c,
            _ => a,
        };
        resp.sent = SentPieces::new(ctx.finding.as_ref(), given.shared.clone());
        Ok((resp, given))
    }
}
