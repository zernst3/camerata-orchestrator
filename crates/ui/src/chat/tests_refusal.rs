//! #1136: when the server refuses a question as too large (413), the chat says whose fault it is.
//! The app's own context (instructions, directory, pieces, history) is the app's bug; only a
//! question that is itself over the budget is the user's.

use super::*;
use crate::chat::routed_turn::APP_CONTEXT_BUG;
use std::sync::Mutex;

const BUDGET: u64 = camerata_ui_core::chat_router::DEFAULT_CHAT_CONTEXT_BUDGET;
/// The server's full real 413 text, advice included (`chat_input_cap_refusal`).
const SERVER_413: &str = "backend error 413 Payload Too Large: {\"error\":\"This question would send about 504,964 tokens to the model, 4,964 over the chat's limit of 500,000 tokens per question, so nothing was sent. Start a new chat to drop the earlier turns, ask about less at once, or raise the limit in Settings (Chat input limit).\"}";

/// A caller whose answering call is refused with `answer_error`; the router call answers normally.
struct Refusing {
    answer_error: String,
    calls: Mutex<u32>,
}

impl ChatCaller for Refusing {
    async fn call(
        &self,
        _model: &str,
        system: &str,
        _prompt: &str,
        _project_id: Option<&str>,
        _history: Vec<ChatHistoryTurn>,
    ) -> Result<ChatResp, String> {
        *self.calls.lock().unwrap() += 1;
        if system.starts_with("You route questions") {
            return Ok(ChatResp {
                text: "{\"pieces\":[]}".into(),
                backend: String::new(),
            });
        }
        Err(self.answer_error.clone())
    }
}

fn ctx() -> ChatContext {
    ChatContext {
        rules_catalog: "- R-1 [security \u{b7} repo-local \u{b7} prose]: t\n".into(),
        ..ChatContext::default()
    }
}

fn settings() -> RouterSettings {
    RouterSettings {
        budget: BUDGET,
        router_model: "claude-haiku-5-5".into(),
    }
}

async fn run(error: &str, question: &str) -> String {
    run_with_history(error, question, vec![]).await
}

async fn run_with_history(error: &str, question: &str, history: Vec<ChatHistoryTurn>) -> String {
    let caller = Refusing {
        answer_error: error.to_string(),
        calls: Mutex::new(0),
    };
    routed_turn(
        &caller,
        &ctx(),
        &settings(),
        &ModelChoice::default(),
        question,
        history,
    )
    .await
    .unwrap_err()
}

#[tokio::test]
async fn a_413_on_the_apps_own_context_says_it_is_a_camerata_bug_and_names_the_setting() {
    let shown = chat_reply_text(Err(run(
        SERVER_413,
        "Tell me a short summary about Camerata",
    )
    .await));
    assert!(shown.contains(APP_CONTEXT_BUG), "{shown}");
    assert_eq!(
        APP_CONTEXT_BUG,
        "This is a Camerata bug: the assistant's context grew past its limit. Please report it."
    );
    assert!(
        shown.contains("Chat context budget"),
        "names the setting: {shown}"
    );
    assert!(
        !shown.to_lowercase().contains("start a new chat")
            && !shown.to_lowercase().contains("ask about less")
            && !shown.contains("The server said"),
        "never tells the user to fix what they did not cause: {shown}"
    );
}

fn long_chat() -> Vec<ChatHistoryTurn> {
    // Earlier turns whose estimate is over the budget by themselves.
    (0..4)
        .map(|_| ChatHistoryTurn {
            role: "user",
            content: "x".repeat((BUDGET as usize) * 2),
            summary: None,
            project: None,
        })
        .collect()
}

#[tokio::test]
async fn a_413_caused_by_a_long_chat_says_the_earlier_turns_are_too_long() {
    let shown = run_with_history(SERVER_413, "short question", long_chat()).await;
    assert!(
        !shown.contains(APP_CONTEXT_BUG),
        "not the app's bug: {shown}"
    );
    assert!(
        shown.to_lowercase().contains("start a new chat"),
        "tells the user the one thing that helps: {shown}"
    );
    assert!(shown.contains("earlier turns"), "{shown}");
    assert!(!shown.contains("ask about less"), "{shown}");
}

#[tokio::test]
async fn a_500_whose_body_mentions_413_is_returned_unchanged() {
    for e in [
        "backend error 500 Internal Server Error: request id 4130 used 1,413 tokens",
        "backend error 500 Internal Server Error: port 8413 refused",
        "request to /api/chat failed: error sending request for url (http://127.0.0.1:4130/api/chat)",
    ] {
        assert_eq!(run(e, "q").await, e);
    }
}

#[tokio::test]
async fn a_413_caused_by_the_question_itself_still_blames_the_question() {
    let huge = "x".repeat((BUDGET * 5) as usize);
    let shown = run(SERVER_413, &huge).await;
    assert!(!shown.contains(APP_CONTEXT_BUG), "{shown}");
    assert_eq!(shown, SERVER_413, "the server's own text is kept");
}

#[tokio::test]
async fn any_other_error_is_left_as_it_was() {
    let e = "backend error 500 Internal Server Error: claude CLI exited 1";
    assert_eq!(run(e, "q").await, e);
}
