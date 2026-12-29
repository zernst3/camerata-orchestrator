//! The turn-summaries PR's target (#1136): a long chat must keep the next request under the
//! Chat context budget, because earlier turns ride as summaries and only the last two whole.

use super::*;
use camerata_ui_core::chat_router::{estimate_tokens, DEFAULT_CHAT_CONTEXT_BUDGET};
use std::sync::Mutex;

const BUDGET: u64 = DEFAULT_CHAT_CONTEXT_BUDGET;

/// Records the size of every answering request: system prompt, question and every history turn.
struct Measuring {
    sent_tokens: Mutex<Vec<u64>>,
}

impl ChatCaller for Measuring {
    async fn call(&self, ask: ChatAsk<'_>) -> Result<ChatResp, String> {
        let ChatAsk {
            system,
            prompt,
            history,
            ..
        } = ask;
        if system.starts_with("You route questions") {
            return Ok(ChatResp {
                text: "{\"pieces\":[]}".into(),
                backend: String::new(),
                ..ChatResp::default()
            });
        }
        let total = estimate_tokens(system)
            + estimate_tokens(prompt)
            + history
                .iter()
                .map(|t| estimate_tokens(&t.content))
                .sum::<u64>();
        self.sent_tokens.lock().unwrap().push(total);
        Ok(ChatResp {
            text: "ok".into(),
            backend: String::new(),
            ..ChatResp::default()
        })
    }
}

/// A 50-turn chat of about 2,000 tokens a turn is about
/// 100,000 tokens of history; the assembled request for the next question must still stay under
/// the default 60,000 budget.
#[tokio::test]
async fn a_fifty_turn_chat_keeps_the_next_request_under_the_default_budget() {
    // About 2,000 tokens a turn at four bytes a token.
    let turn_text = "word ".repeat(1_600);
    let history: Vec<ChatHistoryTurn> = (0..50)
        .map(|i| ChatHistoryTurn {
            role: if i % 2 == 0 { "user" } else { "assistant" },
            content: turn_text.clone(),
            summary: None,
            project: None,
            sent: SentPieces::default(),
        })
        .collect();
    let caller = Measuring {
        sent_tokens: Mutex::new(Vec::new()),
    };
    let ctx = ChatContext::default();
    let settings = RouterSettings {
        budget: BUDGET,
        router_model: "claude-haiku-5-5".into(),
    };
    routed_turn(
        &caller,
        &ctx,
        &settings,
        &ModelChoice::default(),
        "What should I do next?",
        history,
    )
    .await
    .unwrap();
    let sent = caller.sent_tokens.lock().unwrap().clone();
    assert!(!sent.is_empty(), "the answering call was never made");
    for total in sent {
        assert!(
            total <= BUDGET,
            "the request carried about {total} tokens, over the {BUDGET} budget"
        );
    }
}
