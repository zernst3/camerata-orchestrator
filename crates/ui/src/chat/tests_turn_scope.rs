//! #1136 round 2: a turn rides only a request that names the project it ran under. A project
//! chat whose send-time context could not be read (so the request names no project) must not
//! carry the project's turns anywhere: not as pieces, not as summaries, not as whole exchanges.

use super::turn_summary::{
    history_to_records, scope_history, store_summary, TurnRecord, SUMMARY_SYSTEM,
};
use super::*;
use std::sync::Mutex;

/// One recorded call: system, prompt, the project it names and the history it carries.
#[derive(Clone, Debug)]
struct Seen {
    system: String,
    prompt: String,
    project: Option<String>,
    history: Vec<String>,
}

impl Seen {
    /// Everything the call would put on the wire.
    fn everything(&self) -> String {
        format!(
            "{}\n{}\n{}",
            self.system,
            self.prompt,
            self.history.join("\n")
        )
    }
}

struct Rec {
    seen: Mutex<Vec<Seen>>,
}

impl Rec {
    fn new() -> Self {
        Self {
            seen: Mutex::new(Vec::new()),
        }
    }
    fn seen(&self) -> Vec<Seen> {
        self.seen.lock().unwrap().clone()
    }
}

impl ChatCaller for Rec {
    async fn call(&self, ask: ChatAsk<'_>) -> Result<ChatResp, String> {
        let ChatAsk {
            system,
            prompt,
            project_id,
            history,
            ..
        } = ask;
        self.seen.lock().unwrap().push(Seen {
            system: system.to_string(),
            prompt: prompt.to_string(),
            project: project_id.map(str::to_string),
            history: history.iter().map(|t| t.content.clone()).collect(),
        });
        let text = if system.starts_with("You route questions") {
            "{\"pieces\":[\"turn:1\",\"turn:2\"]}".to_string()
        } else if system == SUMMARY_SYSTEM {
            "a summary".to_string()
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

/// A context for `project` (`None`: the send-time context fetch failed, the request names none).
fn ctx(project: Option<&str>, client: bool) -> ChatContext {
    ctx_on(project, client, "api")
}

fn ctx_on(project: Option<&str>, client: bool, backend: &str) -> ChatContext {
    ChatContext {
        project_open: true,
        context_resolved: true,
        project: project.map(|id| OpenProject {
            id: id.into(),
            name: "Seeded".into(),
            client_engagement: client,
            backend: backend.into(),
            ..OpenProject::default()
        }),
        ..ChatContext::default()
    }
}

/// `n` finished exchanges that ran under `project`, each with a marker in the question, the
/// answer and the stored summary. Built the way the app builds it: the question is pushed
/// untagged and only the answer carries the project, so the answer's tag decides for the pair.
fn history(project: Option<&str>, n: usize) -> Vec<ChatHistoryTurn> {
    let mut h = Vec::new();
    for i in 1..=n {
        h.push(ChatHistoryTurn {
            role: "user",
            content: format!("QMARK-{i}"),
            summary: None,
            project: None,
            sent: SentPieces::default(),
        });
        h.push(ChatHistoryTurn {
            role: "assistant",
            content: format!("AMARK-{i}"),
            summary: Some(format!("SMARK-{i}")),
            project: project.map(str::to_string),
            sent: SentPieces::default(),
        });
    }
    h
}

fn assert_no_marker(calls: &[Seen]) {
    assert!(!calls.is_empty());
    for c in calls {
        let all = c.everything();
        for m in ["QMARK", "AMARK", "SMARK"] {
            assert!(
                !all.contains(m),
                "{m} reached a call that names no project: {all}"
            );
        }
    }
}

/// (a) The send-time context could not be read: the request names no project, so none of the
/// project's turns go anywhere (the router call, the answer, the follow-up).
#[tokio::test]
async fn project_turns_never_ride_a_request_that_names_no_project() {
    let rec = Rec::new();
    routed_turn(
        &rec,
        &ctx(None, true),
        &settings(),
        &ModelChoice::default(),
        "next question",
        history(Some("proj-1"), 4),
    )
    .await
    .unwrap();
    let seen = rec.seen();
    assert!(seen.iter().all(|c| c.project.is_none()));
    assert_no_marker(&seen);
}

/// (b) The same history on the project it ran under is carried as before.
#[tokio::test]
async fn a_project_chat_keeps_its_own_turns() {
    let rec = Rec::new();
    routed_turn(
        &rec,
        &ctx(Some("proj-1"), false),
        &settings(),
        &ModelChoice::default(),
        "next question",
        history(Some("proj-1"), 4),
    )
    .await
    .unwrap();
    let answer = rec.seen().pop().unwrap();
    assert_eq!(answer.project.as_deref(), Some("proj-1"));
    assert_eq!(answer.history.len(), 4, "the last two exchanges ride whole");
    assert!(
        answer.system.contains("SMARK-1"),
        "the earlier turn rides as its summary"
    );
}

/// (c) A chat that ran with no project (the projects home) keeps its history on a project request.
#[tokio::test]
async fn a_project_less_chat_keeps_its_own_history() {
    let rec = Rec::new();
    routed_turn(
        &rec,
        &ctx(None, false),
        &settings(),
        &ModelChoice::default(),
        "next question",
        history(None, 4),
    )
    .await
    .unwrap();
    let answer = rec.seen().pop().unwrap();
    assert_eq!(answer.history.len(), 4);
    assert!(answer.system.contains("SMARK-1"));
    // And the same unscoped turns on a project request ride too.
    let rec = Rec::new();
    routed_turn(
        &rec,
        &ctx(Some("proj-1"), false),
        &settings(),
        &ModelChoice::default(),
        "next question",
        history(None, 4),
    )
    .await
    .unwrap();
    assert_eq!(rec.seen().pop().unwrap().history.len(), 4);
}

/// (d) Turns that ran under another project never ride this project's request.
#[tokio::test]
async fn another_projects_turns_are_dropped() {
    let rec = Rec::new();
    routed_turn(
        &rec,
        &ctx(Some("proj-2"), false),
        &settings(),
        &ModelChoice::default(),
        "next question",
        history(Some("proj-1"), 4),
    )
    .await
    .unwrap();
    assert_no_marker(&rec.seen());
}

/// Mixed history: only the exchanges that match ride; the pairing stays intact.
#[test]
fn scope_history_drops_whole_exchanges_and_keeps_the_rest() {
    let mut h = history(Some("proj-1"), 2);
    h.extend(history(None, 1));
    let kept = scope_history(h.clone(), None);
    assert_eq!(kept.len(), 2, "only the unscoped exchange");
    assert_eq!(history_to_records(&kept)[0].user, "QMARK-1");
    assert_eq!(scope_history(h.clone(), Some("proj-1")).len(), 6);
    assert_eq!(scope_history(h, Some("proj-2")).len(), 2);
}

/// `n` records with a long stored summary each (about 500 tokens).
fn long_summaries(n: usize) -> Vec<TurnRecord> {
    (1..=n)
        .map(|i| TurnRecord {
            user: format!("QMARK-{i}"),
            assistant: format!("AMARK-{i}"),
            summary: Some(format!("{:0>2}{}", i, "s".repeat(1_998))),
        })
        .collect()
}

/// The 20% cap: the summaries block never passes a fifth of the budget, keeps the newest
/// summaries and says which oldest ones it left out.
#[test]
fn the_summaries_block_stays_within_a_fifth_of_the_budget_and_keeps_the_newest() {
    let budget = 16_000;
    let c = ctx(Some("proj-1"), false).with_turns(long_summaries(22));
    let block = c.earlier_turns_block(budget);
    let cap = budget * 20 / 100;
    let tokens = camerata_ui_core::chat_router::estimate_tokens(&block);
    assert!(
        tokens <= cap + 100,
        "{tokens} tokens against a cap of {cap}"
    );
    // Newest first kept: the 20th earlier turn is in, the first is not.
    assert!(block.contains("- turn:20: "), "{block}");
    assert!(!block.contains("- turn:1: "), "{block}");
    // Six lines of about 500 tokens fit in 3,200, so the 14 oldest are named as left out.
    assert!(
        block.contains(
            "(the 14 oldest summaries are not shown: fetch turn:1 to turn:14 to read one)"
        ),
        "{block}"
    );
    assert_eq!(block.matches("\n- turn:").count(), 6, "{block}");
}

/// Client turns on a backend that may not carry client material: no `turn:` piece in the
/// directory, no summaries block, a picked `turn:2` is not fetched, no turn text anywhere.
#[tokio::test]
async fn client_turns_on_a_forbidden_backend_ride_nowhere() {
    let rec = Rec::new();
    let _ = routed_turn(
        &rec,
        &ctx_on(Some("proj-1"), true, "cli"),
        &settings(),
        &ModelChoice::default(),
        "next question",
        history(Some("proj-1"), 6),
    )
    .await;
    let seen = rec.seen();
    for c in &seen {
        let all = c.everything();
        for i in 1..=6 {
            assert!(
                !all.contains(&format!("turn:{i} ")) && !all.contains(&format!("=== turn:{i}")),
                "turn:{i} reached a call: {all}"
            );
        }
        assert!(!all.contains("Earlier turn"), "{all}");
        assert!(!all.contains("EARLIER TURNS OF THIS CHAT"), "{all}");
        // The prompt text (system and question) holds no turn text or summary. (The last two
        // exchanges ride whole as history, as history always did; the send itself is blocked
        // in the UI for a client project on the CLI.)
        let prompt_side = format!("{}\n{}", c.system, c.prompt);
        for m in ["QMARK", "AMARK", "SMARK"] {
            assert!(
                !prompt_side.contains(m),
                "{m} reached the prompt: {prompt_side}"
            );
        }
    }
}

/// A summary that arrives after the chat was cleared has no turn to land on and is ignored.
#[test]
fn a_summary_past_the_end_of_a_cleared_chat_is_ignored() {
    let mut turns: Vec<Turn> = Vec::new();
    store_summary(&mut turns, 1, "late".into());
    assert!(turns.is_empty());
    let mut one = vec![Turn {
        role: "ai",
        text: "a".into(),
        summary: None,
        project: None,
        sent: SentPieces::default(),
        looked_at: None,
    }];
    store_summary(&mut one, 5, "late".into());
    assert_eq!(one[0].summary, None);
}
