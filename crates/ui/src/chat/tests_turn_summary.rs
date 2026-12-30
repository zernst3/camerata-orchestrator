//! Per-turn summaries (#1136, second PR): one small model call per finished turn on the Chat
//! router model, stored with the turn, reused, with a fixed-rule fallback, and earlier turns
//! registered as `turn:<n>` pieces the router can fetch whole.

use super::turn_summary::{
    fallback_summary, store_summary, summary_for, TurnRecord, FALLBACK_MARK, SUMMARY_SYSTEM,
};
use super::*;
use std::sync::Mutex;

/// One recorded call.
#[derive(Clone, Debug)]
struct Seen {
    model: String,
    system: String,
    prompt: String,
    history_len: usize,
}

/// Records every call. A summary call answers `summary` (or fails); a router call picks `pick`;
/// the answering call says "answer".
struct Rec {
    seen: Mutex<Vec<Seen>>,
    summary: Result<String, String>,
    pick: String,
}

impl Rec {
    fn new(summary: Result<&str, &str>, pick: &str) -> Self {
        Self {
            seen: Mutex::new(Vec::new()),
            summary: summary.map(str::to_string).map_err(str::to_string),
            pick: pick.to_string(),
        }
    }
    fn seen(&self) -> Vec<Seen> {
        self.seen.lock().unwrap().clone()
    }
    fn summary_calls(&self) -> Vec<Seen> {
        self.seen()
            .into_iter()
            .filter(|s| s.system == SUMMARY_SYSTEM)
            .collect()
    }
}

impl ChatCaller for Rec {
    async fn call(&self, ask: ChatAsk<'_>) -> Result<ChatResp, String> {
        let ChatAsk {
            model,
            system,
            prompt,
            history,
            ..
        } = ask;
        self.seen.lock().unwrap().push(Seen {
            model: model.to_string(),
            system: system.to_string(),
            prompt: prompt.to_string(),
            history_len: history.len(),
        });
        let text = if system == SUMMARY_SYSTEM {
            self.summary.clone()?
        } else if system.starts_with("You route questions") {
            self.pick.clone()
        } else {
            "answer".to_string()
        };
        Ok(ChatResp {
            text,
            backend: String::new(),
            ..ChatResp::default()
        })
    }
}

fn settings() -> RouterSettings {
    RouterSettings {
        budget: 60_000,
        router_model: "claude-haiku-5-5".into(),
    }
}

fn ctx(client: bool, backend: &str) -> ChatContext {
    ChatContext {
        project_open: true,
        context_resolved: true,
        project: Some(OpenProject {
            id: "proj-1".into(),
            name: "Seeded".into(),
            client_engagement: client,
            backend: backend.into(),
            ..OpenProject::default()
        }),
        ..ChatContext::default()
    }
}

fn record(n: usize, summary: Option<&str>) -> TurnRecord {
    TurnRecord {
        user: format!("question number {n} about marker-user-{n}"),
        assistant: format!("full answer number {n} with marker-full-{n}"),
        summary: summary.map(str::to_string),
    }
}

/// History for `n` finished exchanges, every assistant entry carrying its stored summary.
fn history_of(n: usize) -> Vec<ChatHistoryTurn> {
    let mut h = Vec::new();
    for i in 1..=n {
        let r = record(i, Some(&format!("stored-summary-{i}")));
        h.push(ChatHistoryTurn {
            role: "user",
            content: r.user.clone(),
            summary: None,
            project: None,
            sent: SentPieces::default(),
        });
        h.push(ChatHistoryTurn {
            role: "assistant",
            content: r.assistant.clone(),
            summary: r.summary.clone(),
            project: None,
            sent: SentPieces::default(),
        });
    }
    h
}

#[tokio::test]
async fn a_summary_is_requested_once_per_finished_turn_and_stored() {
    let rec = Rec::new(Ok("A short summary of the turn."), "{\"pieces\":[]}");
    let turn = record(1, None);
    let got = summary_for(&rec, &ctx(false, "api"), &settings(), &turn).await;
    assert_eq!(got, "A short summary of the turn.");
    let calls = rec.summary_calls();
    assert_eq!(calls.len(), 1, "one summary call for one finished turn");
    assert_eq!(calls[0].model, "claude-haiku-5-5", "the Chat router model");
    assert!(calls[0].prompt.contains("marker-user-1") && calls[0].prompt.contains("marker-full-1"));
    // Stored with the turn in the session.
    let mut turns = vec![
        Turn {
            role: "you",
            text: turn.user.clone(),
            summary: None,
            project: None,
            sent: SentPieces::default(),
            looked_at: None,
        },
        Turn {
            role: "ai",
            text: turn.assistant.clone(),
            summary: None,
            project: None,
            sent: SentPieces::default(),
            looked_at: None,
        },
    ];
    store_summary(&mut turns, 1, got.clone());
    assert_eq!(turns[1].summary.as_deref(), Some(got.as_str()));
    assert_eq!(
        turns_to_history(&turns)[1].summary.as_deref(),
        Some(got.as_str())
    );
}

#[tokio::test]
async fn a_stored_summary_is_reused_with_no_second_call() {
    let rec = Rec::new(Ok("must not be asked"), "{\"pieces\":[]}");
    let turn = record(1, Some("stored once"));
    let got = summary_for(&rec, &ctx(false, "api"), &settings(), &turn).await;
    assert_eq!(got, "stored once");
    assert!(rec.summary_calls().is_empty());
    // A whole routed turn over stored summaries asks for none either.
    routed_turn(
        &rec,
        &ctx(false, "api"),
        &settings(),
        &ModelChoice::default(),
        "next question",
        history_of(6),
    )
    .await
    .unwrap();
    assert!(
        rec.summary_calls().is_empty(),
        "stored summaries are reused"
    );
}

#[tokio::test]
async fn earlier_turns_go_in_as_summaries_and_the_last_two_ride_whole() {
    let rec = Rec::new(Ok("unused"), "{\"pieces\":[]}");
    routed_turn(
        &rec,
        &ctx(false, "api"),
        &settings(),
        &ModelChoice::default(),
        "next question",
        history_of(6),
    )
    .await
    .unwrap();
    let answer = rec.seen().pop().unwrap();
    assert_eq!(answer.history_len, 4, "the last two turns ride whole");
    for n in 1..=4 {
        assert!(
            answer.system.contains(&format!("stored-summary-{n}")),
            "turn {n} rides as its summary"
        );
        assert!(
            !answer.system.contains(&format!("marker-full-{n}")),
            "turn {n} does not ride whole"
        );
    }
}

#[tokio::test]
async fn the_router_can_fetch_a_full_earlier_turn() {
    let rec = Rec::new(Ok("unused"), "{\"pieces\":[\"turn:2\"]}");
    routed_turn(
        &rec,
        &ctx(false, "api"),
        &settings(),
        &ModelChoice::default(),
        "what exactly did you say about turn two?",
        history_of(6),
    )
    .await
    .unwrap();
    let seen = rec.seen();
    let router = &seen[0];
    assert!(
        router.prompt.contains("turn:2") && router.prompt.contains("stored-summary-2"),
        "the directory lists the turn with its summary"
    );
    let answer = seen.last().unwrap();
    assert!(
        answer.system.contains("marker-full-2"),
        "the picked turn arrives whole"
    );
    assert!(!answer.system.contains("marker-full-3"));
}

#[tokio::test]
async fn the_fallback_is_used_and_labelled_when_the_summary_call_fails() {
    let rec = Rec::new(Err("backend error 500"), "{\"pieces\":[]}");
    let turn = record(1, None);
    let got = summary_for(&rec, &ctx(false, "api"), &settings(), &turn).await;
    assert_eq!(rec.summary_calls().len(), 1);
    assert_eq!(got, fallback_summary(&turn));
    assert!(got.contains(FALLBACK_MARK));
    assert_eq!(FALLBACK_MARK, "summary unavailable, first lines shown");
    assert!(
        got.contains("marker-user-1"),
        "starts from the turn's own first words"
    );
}

#[test]
fn the_fallback_keeps_the_first_sixty_words() {
    let turn = TurnRecord {
        user: "w ".repeat(100),
        assistant: "never".into(),
        summary: None,
    };
    let got = fallback_summary(&turn);
    let body = got.split(" (summary unavailable").next().unwrap();
    assert_eq!(body.split_whitespace().count(), 60);
    assert!(!got.contains("never"));
}

#[tokio::test]
async fn client_turns_on_a_forbidden_backend_make_no_summary_call() {
    let rec = Rec::new(Ok("must not be asked"), "{\"pieces\":[]}");
    let turn = record(1, None);
    let got = summary_for(&rec, &ctx(true, "cli"), &settings(), &turn).await;
    assert!(
        rec.seen().is_empty(),
        "no call at all for client material on the CLI"
    );
    assert_eq!(got, fallback_summary(&turn));
    // The same client project on the API is allowed.
    let got = summary_for(&rec, &ctx(true, "api"), &settings(), &turn).await;
    assert_eq!(got, "must not be asked");
    assert_eq!(rec.summary_calls().len(), 1);
}

#[tokio::test]
async fn a_missing_summary_in_the_history_falls_back_without_a_call() {
    let rec = Rec::new(Ok("unused"), "{\"pieces\":[]}");
    let mut h = history_of(5);
    h[1].summary = None;
    routed_turn(
        &rec,
        &ctx(false, "api"),
        &settings(),
        &ModelChoice::default(),
        "next question",
        h,
    )
    .await
    .unwrap();
    assert!(rec.summary_calls().is_empty());
    let answer = rec.seen().pop().unwrap();
    assert!(answer.system.contains(FALLBACK_MARK));
}
