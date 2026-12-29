//! #1136 round 2: the follow-up cap counts pieces, the router call has a time-out, client
//! material and the project name stay out of every call, and every source of the projects home
//! is one the server accepts without a project.

use super::*;
use camerata_ui_core::chat_router::{
    is_project_free_piece_header, DEFAULT_CHAT_CONTEXT_BUDGET, FOLLOWUP_MAX_PIECES,
    MIN_CHAT_CONTEXT_BUDGET, PROJECT_FREE_SOURCE_IDS, ROUTER_TIMEOUT_SECS,
};
use std::sync::Mutex;

/// One recorded call: the model, the system prompt and the user prompt.
type Recorded = (String, String, String);

/// A stub model that records every call. The router call answers `router_reply`, or never
/// returns when `hang_router` is set; answers come from the script.
struct Rec {
    calls: Mutex<Vec<Recorded>>,
    router_reply: Result<String, String>,
    hang_router: bool,
    answers: Mutex<Vec<String>>,
}

impl Rec {
    fn new(router_reply: Result<String, String>, answers: &[&str]) -> Self {
        Self {
            calls: Mutex::new(Vec::new()),
            router_reply,
            hang_router: false,
            answers: Mutex::new(answers.iter().rev().map(|s| s.to_string()).collect()),
        }
    }
    fn calls(&self) -> Vec<Recorded> {
        self.calls.lock().unwrap().clone()
    }
}

impl ChatCaller for Rec {
    async fn call(&self, ask: ChatAsk<'_>) -> Result<ChatResp, String> {
        let ChatAsk {
            model,
            system,
            prompt,
            ..
        } = ask;
        self.calls.lock().unwrap().push((
            model.to_string(),
            system.to_string(),
            prompt.to_string(),
        ));
        let text = if system.starts_with("You route questions") {
            if self.hang_router {
                std::future::pending::<()>().await;
            }
            self.router_reply.clone()?
        } else {
            self.answers
                .lock()
                .unwrap()
                .pop()
                .unwrap_or_else(|| "ok".to_string())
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
        budget: DEFAULT_CHAT_CONTEXT_BUDGET,
        router_model: "claude-haiku-5-5".into(),
    }
}

fn choice() -> ModelChoice {
    ModelChoice {
        header_model: "m".into(),
        header_override: false,
        allowed_models: Vec::new(),
    }
}

fn catalog() -> String {
    "- R-1 [security \u{b7} repo-local \u{b7} prose]: a rule\n".to_string()
}

/// How many piece blocks (`=== id (...) ===` lines) a system prompt carries.
fn piece_blocks(system: &str) -> usize {
    system
        .lines()
        .filter(|l| l.starts_with("=== ") && l.ends_with(" ==="))
        .count()
}

/// The id of a `##` group of a shipped doc that holds more pieces than the follow-up cap.
fn a_big_group() -> String {
    let ctx = ChatContext {
        rules_catalog: catalog(),
        ..ChatContext::default()
    };
    let registry = ctx.registry();
    let technical = registry
        .sources()
        .iter()
        .find(|s| s.id() == "technical")
        .expect("the technical reference is registered");
    let mut counts: std::collections::BTreeMap<String, usize> = Default::default();
    for p in technical.pieces() {
        let id = p.id().strip_prefix("technical:").unwrap_or_default();
        if let Some((h2, _)) = id.split_once('.') {
            *counts.entry(format!("technical:{h2}")).or_default() += 1;
        }
    }
    counts
        .into_iter()
        .find(|(_, n)| *n > FOLLOWUP_MAX_PIECES + 3)
        .map(|(g, _)| g)
        .expect("the technical reference has a section with many pieces")
}

#[tokio::test]
async fn a_follow_up_naming_a_group_adds_at_most_three_pieces() {
    let group = a_big_group();
    let ctx = ChatContext {
        rules_catalog: catalog(),
        ..ChatContext::default()
    };
    let rec = Rec::new(
        Ok("{\"pieces\":[]}".into()),
        &[&format!("need more [[fetch: {group}]]"), "done"],
    );
    routed_turn(&rec, &ctx, &settings(), &choice(), "q", vec![])
        .await
        .unwrap();
    let calls = rec.calls();
    assert_eq!(calls.len(), 3, "router, answer and one follow-up");
    let first = piece_blocks(&calls[1].1);
    let added = piece_blocks(&calls[2].1) - first;
    assert!(added >= 1, "the follow-up fetched something");
    assert!(
        added <= FOLLOWUP_MAX_PIECES,
        "a group with many pieces added {added} (cap {FOLLOWUP_MAX_PIECES})"
    );
}

fn client_ctx() -> ChatContext {
    ChatContext {
        rules_catalog: catalog(),
        project_open: true,
        context_resolved: true,
        project: Some(OpenProject {
            id: "p1".into(),
            name: "Secretco Portal".into(),
            client_engagement: true,
            backend: "cli".into(),
            ..OpenProject::default()
        }),
        scan: Some(
            "Total findings: 2\n- RULE-7-1 high src/leaky_file.rs:3 inspection finding\n".into(),
        ),
        finding: Some(FindingContext {
            rule_id: "SEC-LEAK-RULE-9".into(),
            severity: "high".into(),
            path: "src/leaky_file.rs".into(),
            line: 3,
            project_id: "p1".into(),
            ..FindingContext::default()
        }),
        ..ChatContext::default()
    }
}

#[tokio::test]
async fn a_follow_up_naming_client_material_fetches_nothing_when_the_chat_may_not_send_it() {
    let ctx = client_ctx();
    assert!(!ctx.client_allowed());
    let rec = Rec::new(
        Ok("{\"pieces\":[]}".into()),
        &["more [[fetch: inspection:1, finding:focused]]", "done"],
    );
    routed_turn(&rec, &ctx, &settings(), &choice(), "q", vec![])
        .await
        .unwrap();
    for (_, system, prompt) in rec.calls() {
        assert!(!system.contains("=== inspection"), "{system}");
        assert!(!system.contains("=== finding"), "{system}");
        assert!(!system.contains("leaky_file"), "{system}");
        assert!(!prompt.contains("leaky_file"), "{prompt}");
    }
}

#[tokio::test]
async fn the_keyword_fallback_picks_no_client_material_when_the_chat_may_not_send_it() {
    let ctx = client_ctx();
    let rec = Rec::new(Err("router down".into()), &["done"]);
    let r = routed_turn(
        &rec,
        &ctx,
        &settings(),
        &choice(),
        "show the inspection findings for RULE-7-1 in leaky_file",
        vec![],
    )
    .await
    .unwrap();
    assert!(r.text.starts_with(FALLBACK_NOTE), "{}", r.text);
    for (_, system, _) in rec.calls() {
        assert!(!system.contains("=== inspection"), "{system}");
        assert!(!system.contains("=== finding"), "{system}");
    }
}

#[tokio::test]
async fn the_project_name_and_finding_are_withheld_wherever_client_material_is() {
    let ctx = client_ctx();
    let rec = Rec::new(Ok("{\"pieces\":[\"rules\"]}".into()), &["done"]);
    routed_turn(
        &rec,
        &ctx,
        &settings(),
        &choice(),
        "tell me about this project",
        vec![],
    )
    .await
    .unwrap();
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    for (_, system, prompt) in &calls {
        for secret in ["Secretco", "leaky_file", "SEC-LEAK-RULE-9"] {
            assert!(
                !system.contains(secret),
                "{secret} leaked into a system prompt"
            );
            assert!(
                !prompt.contains(secret),
                "{secret} leaked into a user prompt"
            );
        }
    }
    assert!(
        calls[1].1.contains("withheld"),
        "the instructions say the project's material is withheld by its Backend rule"
    );
}

/// When the chat may send client material the project name is back in the instructions.
#[tokio::test]
async fn the_project_name_rides_when_the_chat_may_send_the_project() {
    let mut ctx = client_ctx();
    ctx.project.as_mut().unwrap().backend = "api".into();
    assert!(ctx.client_allowed());
    let rec = Rec::new(Ok("{\"pieces\":[]}".into()), &["done"]);
    routed_turn(&rec, &ctx, &settings(), &choice(), "q", vec![])
        .await
        .unwrap();
    assert!(rec.calls()[1].1.contains("Secretco Portal"));
}

#[test]
fn the_router_time_out_is_twenty_seconds() {
    assert_eq!(ROUTER_TIMEOUT_SECS, 20);
    assert_eq!(
        routed_turn::ROUTER_TIMEOUT,
        std::time::Duration::from_secs(20)
    );
}

#[tokio::test(start_paused = true)]
async fn a_router_call_that_never_returns_falls_back_to_the_keyword_answer() {
    let ctx = ChatContext {
        rules_catalog: catalog(),
        ..ChatContext::default()
    };
    let mut rec = Rec::new(Ok("unused".into()), &["the answer"]);
    rec.hang_router = true;
    // The outer limit is a test guard: a router with no time-out never finishes.
    let r = tokio::time::timeout(
        std::time::Duration::from_secs(120),
        routed_turn(
            &rec,
            &ctx,
            &settings(),
            &choice(),
            "what is camerata",
            vec![],
        ),
    )
    .await
    .expect("the turn finished: the router call has a time-out")
    .unwrap();
    assert!(r.text.starts_with(FALLBACK_NOTE), "{}", r.text);
    assert!(r.text.contains("the answer"));
}

/// Every source the registry makes with no project open is one the server accepts without a
/// project, so a new doc cannot re-break the chat on the projects home.
#[test]
fn every_source_with_no_project_open_is_in_the_shared_project_free_list() {
    // Three finished turns, so the earlier-turns source (`turn:<n>`) exists too (#1136 part 2).
    let turn = |n: usize| crate::chat::turn_summary::TurnRecord {
        user: format!("question {n}"),
        assistant: format!("answer {n}"),
        summary: None,
    };
    let ctx = ChatContext {
        rules_catalog: catalog(),
        // Learnings belong to a project; with none open they must not appear at all.
        learnings: vec![],
        ..ChatContext::default()
    }
    .with_turns(vec![turn(1), turn(2), turn(3)]);
    let registry = ctx.registry();
    assert_eq!(registry.sources().len(), CHAT_DOCS.len() + 2);
    assert!(registry.sources().iter().all(|s| s.id() != "learnings"));
    for s in registry.sources() {
        assert!(
            PROJECT_FREE_SOURCE_IDS.contains(&s.id()),
            "source {} is not in PROJECT_FREE_SOURCE_IDS, so the server would refuse it",
            s.id()
        );
        for p in s.pieces() {
            let header = format!("=== {} ({}) ===", p.id(), p.description());
            assert!(is_project_free_piece_header(&header), "{header}");
        }
    }
    // And the list holds nothing the registry does not make (no stale ids).
    for id in PROJECT_FREE_SOURCE_IDS {
        assert!(
            registry.sources().iter().any(|s| s.id() == *id),
            "{id} is in the shared list but is not a source"
        );
    }
}

/// At the smallest budget the fixed instructions and the directory still fit, and a piece fits
/// beside them.
#[test]
fn the_smallest_budget_still_fits_the_instructions_the_directory_and_a_piece() {
    let ctx = ChatContext {
        rules_catalog: (0..3_000)
            .map(|i| {
                format!(
                    "- RULE-{i}-1 [domain{} \u{b7} repo-local \u{b7} prose]: a rule title {i}\n",
                    i % 40
                )
            })
            .collect(),
        ..ChatContext::default()
    };
    let a = ctx.routed_prompt(
        &["technical".to_string()],
        "summary",
        MIN_CHAT_CONTEXT_BUDGET,
    );
    assert!(
        camerata_ui_core::chat_router::estimate_tokens(&a.system) <= MIN_CHAT_CONTEXT_BUDGET,
        "{} tokens",
        camerata_ui_core::chat_router::estimate_tokens(&a.system)
    );
    assert!(!a.included.is_empty(), "a piece fit beside the directory");
}
