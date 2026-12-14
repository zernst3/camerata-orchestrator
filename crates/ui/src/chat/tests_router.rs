//! #1136: the chat router. Stub models, today's real docs, and the guards that keep the chat from
//! ever sending half a million tokens again.

use super::*;
use camerata_ui_core::chat_router::{
    directory_over_share, estimate_tokens, DEFAULT_CHAT_CONTEXT_BUDGET,
};
use std::sync::Mutex;

/// True for the body of a router call (its system prompt starts with the router's).
pub(crate) fn is_router_post(body: &serde_json::Value) -> bool {
    body["system"]
        .as_str()
        .is_some_and(|s| s.starts_with("You route questions"))
}

/// True for the body of a turn-summary call (#1136), which follows every finished turn.
pub(crate) fn is_summary_post(body: &serde_json::Value) -> bool {
    body["system"]
        .as_str()
        .is_some_and(|s| s == crate::chat::turn_summary::SUMMARY_SYSTEM)
}

/// A `/api/chat` stub for the UI tests that knows the router: a router call is answered with a
/// pick of every project source; any other call answers `text` after `delay_ms`.
pub(crate) struct RoutedResponder {
    pub text: String,
    pub delay_ms: u64,
}

impl RoutedResponder {
    pub(crate) fn new(text: &str) -> Self {
        Self {
            text: text.to_string(),
            delay_ms: 0,
        }
    }
}

impl wiremock::Respond for RoutedResponder {
    fn respond(&self, req: &wiremock::Request) -> wiremock::ResponseTemplate {
        let body: serde_json::Value = serde_json::from_slice(&req.body).unwrap_or_default();
        let router = is_router_post(&body);
        let text = if router {
            "{\"pieces\":[\"rules\",\"state\",\"issues\",\"inspection\",\"selected-rules\",\"ruleset\",\"finding:focused\"]}".to_string()
        } else {
            self.text.clone()
        };
        wiremock::ResponseTemplate::new(200)
            .set_delay(std::time::Duration::from_millis(if router {
                0
            } else {
                self.delay_ms
            }))
            .set_body_json(serde_json::json!({ "text": text, "backend": "cli" }))
    }
}

const BUDGET: u64 = DEFAULT_CHAT_CONTEXT_BUDGET;

fn project(client: bool, backend: &str) -> OpenProject {
    OpenProject {
        id: "proj-1".into(),
        name: "Seeded".into(),
        client_engagement: client,
        backend: backend.into(),
        ..OpenProject::default()
    }
}

/// A seeded project open, a live-sized rules catalog and a big inspection.
fn seeded_ctx(findings: usize) -> ChatContext {
    let mut catalog = String::new();
    for i in 0..3_000 {
        catalog.push_str(&format!(
            "- RULE-{i}-1 [domain{} \u{b7} repo-local \u{b7} prose]: a rule title number {i}\n",
            i % 40
        ));
    }
    let mut scan = String::from("Total findings: 10000\n");
    for i in 0..findings {
        scan.push_str(&format!(
            "- RULE-{}-1 high src/file{}.rs:{} finding number {i}\n",
            i % 50,
            i % 300,
            i
        ));
    }
    ChatContext {
        rules_catalog: catalog,
        project_open: true,
        context_resolved: true,
        project: Some(project(false, "api")),
        scan: Some(scan),
        selected_rules: Some("Total selected: 3 rule(s)\nRULE-1-1\n".into()),
        ruleset: Some("RULE-1-1: all repos\n".into()),
        ..ChatContext::default()
    }
}

/// A stub model: records every call, answers from a script.
struct Stub {
    calls: Mutex<Vec<(String, String)>>,
    router_reply: Result<String, String>,
    answers: Mutex<Vec<String>>,
}

impl Stub {
    fn new(router_reply: Result<String, String>, answers: &[&str]) -> Self {
        Self {
            calls: Mutex::new(Vec::new()),
            router_reply,
            answers: Mutex::new(answers.iter().rev().map(|s| s.to_string()).collect()),
        }
    }
    fn calls(&self) -> Vec<(String, String)> {
        self.calls.lock().unwrap().clone()
    }
}

impl ChatCaller for Stub {
    async fn call(
        &self,
        model: &str,
        system: &str,
        _prompt: &str,
        _project_id: Option<&str>,
        _history: Vec<ChatHistoryTurn>,
    ) -> Result<ChatResp, String> {
        self.calls
            .lock()
            .unwrap()
            .push((model.to_string(), system.to_string()));
        let text = if system.starts_with("You route questions") {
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
        })
    }
}

fn settings() -> RouterSettings {
    RouterSettings {
        budget: BUDGET,
        router_model: "claude-haiku-5-5".into(),
    }
}

#[tokio::test]
async fn a_first_question_on_todays_docs_stays_under_the_budget_and_gets_an_answer() {
    let ctx = seeded_ctx(500);
    for q in [
        "Tell me a short summary about Camerata",
        "Tell me about this inspection",
    ] {
        let stub = Stub::new(
            Ok("{\"pieces\":[\"technical\",\"user-guide\"]}".into()),
            &["A summary (technical:0.0-overview)"],
        );
        let r = routed_turn(
            &stub,
            &ctx,
            &settings(),
            &mc("claude-sonnet-5-5", false, &[]),
            q,
            vec![],
        )
        .await
        .unwrap();
        assert!(r.text.contains("summary"));
        for (model, system) in stub.calls() {
            assert!(
                estimate_tokens(&system) <= BUDGET,
                "{model}: {} tokens over the {BUDGET} budget",
                estimate_tokens(&system)
            );
        }
    }
}

#[test]
fn the_fixed_instructions_and_directory_stay_under_their_share_of_the_budget() {
    let ctx = seeded_ctx(500);
    let dir = ctx.registry().directory_for_budget(true, BUDGET);
    assert!(
        !directory_over_share(&dir, BUDGET),
        "directory is {} tokens",
        estimate_tokens(&dir)
    );
    let fixed = fixed_instructions(Some("Seeded"));
    assert!(estimate_tokens(&fixed) + estimate_tokens(&dir) <= BUDGET / 2);
}

#[test]
fn a_big_inspection_cannot_push_the_question_past_the_budget() {
    let ctx = seeded_ctx(10_000);
    let all: Vec<String> = ctx
        .registry()
        .sources()
        .iter()
        .map(|s| s.id().to_string())
        .collect();
    let a = ctx.routed_prompt(&all, "what about RULE-7-1", BUDGET);
    assert!(
        estimate_tokens(&a.system) <= BUDGET,
        "{}",
        estimate_tokens(&a.system)
    );
}

#[test]
fn a_question_about_one_rule_fetches_the_piece_that_holds_its_findings() {
    let ctx = seeded_ctx(10_000);
    let r = ctx.registry();
    // The router names the inspection source; the question's identifier picks its pieces.
    let q = "findings of RULE-7-1 please";
    let ids = r.expand(&["inspection".to_string()], q, 3);
    assert!(
        !ids.is_empty() && ids.len() <= 3 && ids.iter().all(|i| i.starts_with("inspection:")),
        "{ids:?}"
    );
    let a = ctx.routed_prompt(&["inspection".to_string()], q, BUDGET);
    assert!(estimate_tokens(&a.system) <= BUDGET);
    assert!(a.system.contains("RULE-7-1"));
    let all = r
        .sources()
        .iter()
        .find(|s| s.id() == "inspection")
        .unwrap()
        .pieces()
        .len();
    assert!(all > 3, "the 10,000 findings are many pieces");
    assert!(
        a.included.len() <= 3,
        "only a few of them were fetched: {}",
        a.included.len()
    );
}

#[tokio::test]
async fn only_the_picked_pieces_ride_with_the_question() {
    let ctx = seeded_ctx(50);
    let stub = Stub::new(Ok("{\"pieces\":[\"inspection:1\"]}".into()), &["done"]);
    routed_turn(&stub, &ctx, &settings(), &mc("m", false, &[]), "q", vec![])
        .await
        .unwrap();
    let calls = stub.calls();
    assert_eq!(calls.len(), 2, "router call + answer");
    assert_eq!(
        calls[0].0, "claude-haiku-5-5",
        "the router uses the router model setting"
    );
    let answer_system = &calls[1].1;
    assert!(answer_system.contains("=== inspection:1 ("));
    assert!(
        !answer_system.contains("=== technical:"),
        "no doc was picked"
    );
}

#[tokio::test]
async fn when_the_router_fails_the_keyword_fallback_answers_and_says_so() {
    let ctx = seeded_ctx(50);
    for reply in [Err("boom".to_string()), Ok("not json at all".to_string())] {
        let stub = Stub::new(reply, &["the answer"]);
        let r = routed_turn(
            &stub,
            &ctx,
            &settings(),
            &mc("m", false, &[]),
            "tell me about total findings",
            vec![],
        )
        .await
        .unwrap();
        assert!(
            r.text.starts_with("(The router model could not be used"),
            "{}",
            r.text
        );
        assert!(r.text.contains("the answer"));
    }
}

#[tokio::test]
async fn the_header_model_beats_the_routers_choice_and_the_router_choice_beats_the_default() {
    let ctx = seeded_ctx(5);
    let allowed = vec!["m-cheap".to_string(), "m-strong".to_string()];
    let reply = "{\"pieces\":[],\"model\":\"m-strong\"}";
    let a = Stub::new(Ok(reply.into()), &["x"]);
    routed_turn(
        &a,
        &ctx,
        &settings(),
        &mc("m-header", true, &allowed),
        "q",
        vec![],
    )
    .await
    .unwrap();
    assert_eq!(a.calls()[1].0, "m-header");
    let b = Stub::new(Ok(reply.into()), &["x"]);
    routed_turn(
        &b,
        &ctx,
        &settings(),
        &mc("m-default", false, &allowed),
        "q",
        vec![],
    )
    .await
    .unwrap();
    assert_eq!(b.calls()[1].0, "m-strong");
}

#[tokio::test]
async fn the_follow_up_fetch_is_capped_at_one() {
    let ctx = seeded_ctx(5);
    let stub = Stub::new(
        Ok("{\"pieces\":[]}".into()),
        &[
            "need more [[fetch: selected-rules:1]]",
            "still more [[fetch: ruleset:1]]",
            "never reached",
        ],
    );
    let r = routed_turn(&stub, &ctx, &settings(), &mc("m", false, &[]), "q", vec![])
        .await
        .unwrap();
    let calls = stub.calls();
    assert_eq!(calls.len(), 3, "router + answer + exactly one follow-up");
    assert!(
        calls[2].1.contains("=== selected-rules:1 ("),
        "the follow-up piece arrived"
    );
    assert!(!r.text.contains("[[fetch"), "{}", r.text);
}

#[tokio::test]
async fn client_material_is_not_listed_or_fetched_when_the_chat_may_not_send_it() {
    let mut ctx = seeded_ctx(5);
    ctx.project = Some(project(true, "cli"));
    assert!(!ctx.client_allowed());
    let r = ctx.registry();
    assert!(!r
        .directory_for_budget(false, BUDGET)
        .contains("- inspection:"));
    assert!(r
        .directory_for_budget(true, BUDGET)
        .contains("- inspection:"));
    let stub = Stub::new(Ok("{\"pieces\":[\"inspection:1\"]}".into()), &["x"]);
    routed_turn(&stub, &ctx, &settings(), &mc("m", false, &[]), "q", vec![])
        .await
        .unwrap();
    assert!(!stub.calls()[1].1.contains("=== inspection:1 ("));
    // On the API the same pick is fetched.
    ctx.project = Some(project(true, "api"));
    let stub = Stub::new(Ok("{\"pieces\":[\"inspection:1\"]}".into()), &["x"]);
    routed_turn(&stub, &ctx, &settings(), &mc("m", false, &[]), "q", vec![])
        .await
        .unwrap();
    assert!(stub.calls()[1].1.contains("=== inspection:1 ("));
}

#[test]
fn the_panel_and_the_directory_are_the_same_list() {
    let ctx = seeded_ctx(5);
    let r = ctx.registry();
    let rows: Vec<String> = ctx.rows().into_iter().map(|r| r.label).collect();
    let dir = r.directory_for_budget(true, BUDGET);
    assert_eq!(rows.len(), r.sources().len());
    for s in r.sources() {
        assert!(rows.contains(&s.label().to_string()));
        assert!(
            dir.contains(&format!("## {}", s.label())),
            "directory misses {}",
            s.label()
        );
    }
}

#[test]
fn every_file_in_docs_is_registered_or_excluded_with_a_reason() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs");
    let mut files = Vec::new();
    fn walk(dir: &std::path::Path, base: &std::path::Path, out: &mut Vec<String>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                walk(&p, base, out);
            } else {
                out.push(
                    p.strip_prefix(base)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/"),
                );
            }
        }
    }
    walk(&root, &root, &mut files);
    assert!(!files.is_empty());
    let mut unaccounted = Vec::new();
    for f in &files {
        let registered = CHAT_DOCS.iter().any(|d| d.2 == f);
        let excluded = CHAT_DOCS_EXCLUDED
            .iter()
            .any(|(p, _)| p == f || (p.ends_with('/') && f.starts_with(p)));
        if !registered && !excluded {
            unaccounted.push(f.clone());
        }
    }
    assert!(
        unaccounted.is_empty(),
        "docs/ files neither registered in CHAT_DOCS nor excluded with a reason in CHAT_DOCS_EXCLUDED: {unaccounted:?}"
    );
    for (p, why) in CHAT_DOCS_EXCLUDED {
        assert!(!why.trim().is_empty(), "{p} needs a reason");
        assert!(
            root.join(p.trim_end_matches('/')).exists(),
            "stale exclusion {p}"
        );
    }
    for d in CHAT_DOCS {
        assert!(root.join(d.2).exists(), "stale doc {}", d.2);
        assert!(!d.3.is_empty(), "{} is empty (include_str! path)", d.2);
    }
}

#[test]
fn content_reaches_the_prompt_only_through_the_registry() {
    // No chat module other than the registry builder bakes a file in, and the prompt builder never
    // pushes a doc constant: the only input to `assemble` is `Registry::fetch`, whose pieces have
    // no other constructor.
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/chat");
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        let name = p.file_name().unwrap().to_string_lossy().to_string();
        if !name.ends_with(".rs") || name.starts_with("tests") || name == "registry_build.rs" {
            continue;
        }
        let src = std::fs::read_to_string(&p).unwrap();
        assert!(
            !src.contains("include_str!("),
            "{name} bakes content in outside the registry"
        );
    }
}

/// A model choice for a test turn.
fn mc(header_model: &str, header_override: bool, allowed: &[String]) -> ModelChoice {
    ModelChoice {
        header_model: header_model.to_string(),
        header_override,
        allowed_models: allowed.to_vec(),
    }
}
