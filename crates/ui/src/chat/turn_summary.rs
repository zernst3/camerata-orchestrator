//! Per-turn summaries (#1136). When a turn finishes, the app asks the router model (the "Chat
//! router model" setting) for a short summary of it. The summary is stored with the turn and
//! never recomputed. Earlier turns then reach the answering model as summaries only; the last
//! [`WHOLE_TURNS`] ride whole, and every earlier turn is a registered piece (`turn:<n>`) the
//! router can fetch in full when a question needs it. A failed call, or a client turn the backend
//! may not carry, uses a fixed rule instead, so the chat never fails because of a summary.

use super::*;

/// How long a summary is: about this many words.
pub(crate) const SUMMARY_WORDS: usize = 60;
/// The last turns that ride whole in the history of the next question.
pub(crate) const WHOLE_TURNS: usize = 2;
/// The label on a summary made by the fixed rule.
pub(crate) const FALLBACK_MARK: &str = "summary unavailable, first lines shown";
/// The share of the budget the earlier-turn summaries may take in the system prompt.
const TURNS_BLOCK_SHARE_PERCENT: u64 = 20;
/// A summary is cut to this many words even when the model runs long.
const SUMMARY_WORDS_CAP: usize = SUMMARY_WORDS * 2;

/// The summary call's system prompt.
pub(crate) const SUMMARY_SYSTEM: &str = "You summarize ONE finished turn of a chat so a later \
     question can be routed without reading the whole turn. Write about 60 words of plain prose: \
     the facts established and the decisions made. Do not copy code or file text beyond what the \
     turn itself already showed. Reply with ONLY the summary.";

/// One finished exchange (the question and its answer) and its stored summary, if any.
#[derive(Clone, Debug, PartialEq, Default)]
pub(crate) struct TurnRecord {
    pub user: String,
    pub assistant: String,
    pub summary: Option<String>,
}

impl TurnRecord {
    /// The whole turn, as the `turn:<n>` piece carries it.
    pub(crate) fn full_text(&self) -> String {
        format!("You: {}\n\nAssistant: {}\n", self.user, self.assistant)
    }

    /// The stored summary, or the fixed-rule one when none is stored.
    pub(crate) fn summary_text(&self) -> String {
        self.summary
            .clone()
            .unwrap_or_else(|| fallback_summary(self))
    }
}

/// Pair the flat history into finished exchanges (a question and its answer). The summary rides
/// on the answer's entry.
pub(super) fn history_to_records(history: &[ChatHistoryTurn]) -> Vec<TurnRecord> {
    history
        .chunks(2)
        .map(|pair| TurnRecord {
            user: pair[0].content.clone(),
            assistant: pair.get(1).map(|t| t.content.clone()).unwrap_or_default(),
            summary: pair.get(1).and_then(|t| t.summary.clone()),
        })
        .collect()
}

/// How many exchanges are earlier than the whole-turn tail (those go in as summaries).
pub(crate) fn earlier_count(exchanges: usize) -> usize {
    exchanges.saturating_sub(WHOLE_TURNS)
}

/// The fixed rule: the turn's first [`SUMMARY_WORDS`] words, labelled so nobody reads it as a
/// real summary.
pub(crate) fn fallback_summary(turn: &TurnRecord) -> String {
    let words: Vec<&str> = turn
        .user
        .split_whitespace()
        .chain(turn.assistant.split_whitespace())
        .take(SUMMARY_WORDS)
        .collect();
    format!("{} ({FALLBACK_MARK})", words.join(" "))
}

/// Store a finished turn's summary on the turn at `index`; an index past the end is ignored (the
/// chat was cleared meanwhile).
pub(super) fn store_summary(turns: &mut [Turn], index: usize, summary: String) {
    if let Some(t) = turns.get_mut(index) {
        t.summary = Some(summary);
    }
}

/// The summary of one finished turn: the stored one when there is one (no call), otherwise one
/// small call on the Chat router model. The fixed rule stands in when the call fails or returns
/// nothing, and when the backend may not carry client material (no call is made then).
pub(super) async fn summary_for<C: ChatCaller>(
    caller: &C,
    ctx: &ChatContext,
    settings: &RouterSettings,
    turn: &TurnRecord,
) -> String {
    if let Some(stored) = &turn.summary {
        return stored.clone();
    }
    if !ctx.client_allowed() {
        return fallback_summary(turn);
    }
    let prompt = format!("TURN:\n{}", turn.full_text());
    match caller
        .call(ChatAsk {
            model: &settings.router_model,
            system: SUMMARY_SYSTEM,
            prompt: &prompt,
            project_id: ctx.project_id(),
            // A turn is summarized once: nothing reads this text again.
            once: true,
            ..ChatAsk::default()
        })
        .await
    {
        Ok(r) if !r.text.trim().is_empty() => r
            .text
            .split_whitespace()
            .take(SUMMARY_WORDS_CAP)
            .collect::<Vec<_>>()
            .join(" "),
        _ => fallback_summary(turn),
    }
}

impl ChatContext {
    /// This context with the chat's finished turns attached, so the registry can list the earlier
    /// ones as `turn:<n>` pieces and the prompt can carry their summaries.
    pub(crate) fn with_turns(mut self, turns: Vec<TurnRecord>) -> Self {
        self.turns = turns;
        self
    }

    /// The `turn:<n>` pieces' source: every turn earlier than the whole-turn tail. Numbers are
    /// 1-based and absolute. `None` when there are no earlier turns.
    pub(crate) fn turns_source(&self) -> Option<camerata_ui_core::chat_router::Source> {
        use camerata_ui_core::chat_router::{PieceSpec, Source};
        let earlier = earlier_count(self.turns.len());
        if earlier == 0 {
            return None;
        }
        let client = self.project.as_ref().is_some_and(|p| p.client_engagement);
        let pieces: Vec<PieceSpec> = self.turns[..earlier]
            .iter()
            .enumerate()
            .map(|(i, t)| {
                PieceSpec::new(
                    &format!("turn:{}", i + 1),
                    &format!("Earlier turn {}: {}", i + 1, t.summary_text()),
                    &t.full_text(),
                )
            })
            .collect();
        Some(
            Source::new(
                "turn",
                &format!("Earlier turns of this chat ({earlier})"),
                true,
                client,
                pieces,
            )
            .per_question(),
        )
    }

    /// The summaries of the earlier turns for the system prompt, newest kept first when they
    /// would not all fit in the directory's share of `budget`. Empty when a client turn may not
    /// be sent on this backend.
    pub(crate) fn earlier_turns_block(&self, budget: u64) -> String {
        let earlier = earlier_count(self.turns.len());
        if earlier == 0 || !self.client_allowed() {
            return String::new();
        }
        let cap = budget * TURNS_BLOCK_SHARE_PERCENT / 100;
        let mut lines: Vec<String> = Vec::new();
        let mut used = 0u64;
        for (i, t) in self.turns[..earlier].iter().enumerate().rev() {
            let line = format!("- turn:{}: {}\n", i + 1, t.summary_text());
            used += camerata_ui_core::chat_router::estimate_tokens(&line);
            if used > cap {
                break;
            }
            lines.push(line);
        }
        lines.reverse();
        let omitted = earlier - lines.len();
        let mut out = String::from(
            "\n\nEARLIER TURNS OF THIS CHAT (summaries only; the last two turns follow whole; \
             fetch an id to read one earlier turn in full):\n",
        );
        if omitted > 0 {
            out.push_str(&format!(
                "(the {omitted} oldest summaries are not shown: turn:1 to turn:{omitted} are in the directory)\n"
            ));
        }
        for l in lines {
            out.push_str(&l);
        }
        out
    }
}

/// Keep only the exchanges that may ride a request naming `project`: one that ran under no
/// project rides anywhere, one that ran under a project rides only a request naming that same
/// project. The pairing (question, answer) is kept whole. A project chat whose send-time context
/// could not be read names no project, so none of its project turns pass.
pub(super) fn scope_history(
    history: Vec<ChatHistoryTurn>,
    project: Option<&str>,
) -> Vec<ChatHistoryTurn> {
    let mut kept = Vec::with_capacity(history.len());
    let mut iter = history.into_iter().peekable();
    while let Some(first) = iter.next() {
        let second = iter.next();
        let scope = second
            .as_ref()
            .and_then(|t| t.project.clone())
            .or_else(|| first.project.clone());
        if scope.as_deref().is_none_or(|s| Some(s) == project) {
            kept.push(first);
            kept.extend(second);
        }
    }
    kept
}
