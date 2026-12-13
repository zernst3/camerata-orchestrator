//! NOT YET INCLUDED from the module tree (no `mod tests_history_budget;` in `chat.rs`), on purpose.
//!
//! This is the red-first target for the turn-summaries PR (#1136, second PR). It FAILS today
//! because earlier turns still ride whole in `history`, so a long chat blows past the Chat
//! context budget. Our rules forbid `#[ignore]` on bug tests, so the file stays out of the
//! module tree until the fix lands. The turn-summaries PR adds `#[cfg(test)] mod
//! tests_history_budget;` to `chat.rs` in the same commit as the fix that turns it green.

use super::*;
use camerata_ui_core::chat_router::{estimate_tokens, DEFAULT_CHAT_CONTEXT_BUDGET};
use std::sync::Mutex;

const BUDGET: u64 = DEFAULT_CHAT_CONTEXT_BUDGET;

/// Records the size of every answering request: system prompt, question and every history turn.
struct Measuring {
    sent_tokens: Mutex<Vec<u64>>,
}

impl ChatCaller for Measuring {
    async fn call(
        &self,
        _model: &str,
        system: &str,
        prompt: &str,
        _project_id: Option<&str>,
        history: Vec<ChatHistoryTurn>,
    ) -> Result<ChatResp, String> {
        if system.starts_with("You route questions") {
            return Ok(ChatResp {
                text: "{\"pieces\":[]}".into(),
                backend: String::new(),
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
        })
    }
}

/// TARGET FOR THE TURN-SUMMARIES PR. A 50-turn chat of about 2,000 tokens a turn is about
/// 100,000 tokens of history; the assembled request for the next question must still stay under
/// the default 60,000 budget. Fails today because history is sent whole.
#[tokio::test]
async fn a_fifty_turn_chat_keeps_the_next_request_under_the_default_budget() {
    // About 2,000 tokens a turn at four bytes a token.
    let turn_text = "word ".repeat(1_600);
    let history: Vec<ChatHistoryTurn> = (0..50)
        .map(|i| ChatHistoryTurn {
            role: if i % 2 == 0 { "user" } else { "assistant" },
            content: turn_text.clone(),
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
