//! The rig of the token-use tests: the real chat turn, the real server route and the real
//! transport, against a local stand-in for the Messages API (or for the `claude` program) that
//! keeps every request it was sent. No model runs.

use super::*;
use camerata_server::api_base::StubApiGuard;
use camerata_test_env::EnvGuard;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

pub(in crate::chat) const ANSWER_MODEL: &str = "claude-sonnet-5-5";
pub(in crate::chat) const ROUTER_MODEL: &str = "claude-haiku-5-5";
pub(in crate::chat) const BUDGET: u64 = camerata_ui_core::chat_router::DEFAULT_CHAT_CONTEXT_BUDGET;

/// What a reviewer asks about a row and about the screen it is on.
pub(in crate::chat) const QUESTIONS: [&str; 10] = [
    "Why was this one escalated to a person?",
    "Is this a false alarm?",
    "What does this rule count as high?",
    "What does Stage 2 mean?",
    "Where do I change the severity?",
    "How would someone exploit this?",
    "What does the suggested fix change, and what could it break?",
    "What happens to the export when I dismiss this finding?",
    "Which other findings break the same rule?",
    "What does the calibration column tell me?",
];

/// One text block of a request: what it says and whether the cache is asked to keep it.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::chat) struct Block {
    pub text: String,
    pub marked: bool,
}

/// One request as the model would get it: its text blocks in the order the cache reads them.
#[derive(Clone, Debug)]
pub(in crate::chat) struct Sent {
    pub model: String,
    pub blocks: Vec<Block>,
}

impl Sent {
    pub(in crate::chat) fn text(&self) -> String {
        self.blocks.iter().map(|b| b.text.as_str()).collect()
    }
    /// Everything up to the end of the last marked block, or nothing when no block is marked.
    pub(in crate::chat) fn cached_prefix(&self) -> String {
        match self.blocks.iter().rposition(|b| b.marked) {
            Some(last) => self.blocks[..=last]
                .iter()
                .map(|b| b.text.as_str())
                .collect(),
            None => String::new(),
        }
    }
    pub(in crate::chat) fn is_router(&self) -> bool {
        self.text().starts_with("You route questions")
    }
    pub(in crate::chat) fn is_summary(&self) -> bool {
        self.text()
            .contains(crate::chat::turn_summary::SUMMARY_SYSTEM)
    }
    pub(in crate::chat) fn is_answer(&self) -> bool {
        !self.is_router() && !self.is_summary()
    }
}

fn blocks_of(value: &serde_json::Value) -> Vec<Block> {
    match value {
        serde_json::Value::String(text) => vec![Block {
            text: text.clone(),
            marked: false,
        }],
        serde_json::Value::Array(items) => items
            .iter()
            .map(|b| Block {
                text: b["text"].as_str().unwrap_or_default().to_string(),
                marked: b["cache_control"].is_object(),
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// Words of a question that say nothing about where its answer stands.
const COMMON: [&str; 12] = [
    "this", "that", "what", "does", "where", "which", "when", "would", "could", "someone", "tell",
    "mean",
];

/// A router that reads the directory it was given, wherever in the request it stands, and picks
/// the four lines that share the most words with the question. The same directory and question
/// give the same pick, so a pick that differs means that the router was shown something else.
pub(in crate::chat) fn scripted_pick(text: &str) -> Vec<String> {
    let question = text.rsplit("QUESTION:\n").next().unwrap_or_default();
    let words: Vec<String> = question
        .split(|c: char| !c.is_ascii_alphanumeric())
        .map(str::to_ascii_lowercase)
        .filter(|w| w.len() >= 4 && !COMMON.contains(&w.as_str()))
        .collect();
    let mut scored: Vec<(usize, String)> = text
        .lines()
        .filter_map(|l| {
            let mut parts = l.strip_prefix("- ")?.split(" | ");
            let (id, description) = (parts.next()?, parts.next()?);
            parts.next()?;
            let line = format!("{id} {description}").to_ascii_lowercase();
            let hits = words.iter().filter(|w| line.contains(w.as_str())).count();
            (hits > 0).then(|| (hits, id.to_string()))
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    scored.into_iter().take(4).map(|(_, id)| id).collect()
}

fn sse(text: &str) -> String {
    let event = |name: &str, data: serde_json::Value| format!("event: {name}\ndata: {data}\n\n");
    [
        event(
            "message_start",
            serde_json::json!({"type":"message_start","message":{"id":"m","type":"message",
                "role":"assistant","model":"stub","content":[],"stop_reason":null,
                "usage":{"input_tokens":1,"output_tokens":1}}}),
        ),
        event(
            "content_block_start",
            serde_json::json!({"type":"content_block_start","index":0,
                "content_block":{"type":"text","text":""}}),
        ),
        event(
            "content_block_delta",
            serde_json::json!({"type":"content_block_delta","index":0,
                "delta":{"type":"text_delta","text":text}}),
        ),
        event(
            "content_block_stop",
            serde_json::json!({"type":"content_block_stop","index":0}),
        ),
        event(
            "message_delta",
            serde_json::json!({"type":"message_delta","delta":{"stop_reason":"end_turn"},
                "usage":{"output_tokens":5}}),
        ),
        event("message_stop", serde_json::json!({"type":"message_stop"})),
    ]
    .concat()
}

#[derive(Clone, Default)]
pub(in crate::chat) struct Script {
    sent: Arc<Mutex<Vec<Sent>>>,
    answers: Arc<Mutex<VecDeque<String>>>,
    picks: Arc<Mutex<Option<Vec<String>>>>,
}

impl Script {
    pub(in crate::chat) fn answers(&self, answers: &[&str]) {
        *self.answers.lock().unwrap() = answers.iter().map(|a| a.to_string()).collect();
    }
    /// What the router names from now on, instead of what fits the question.
    pub(super) fn picks(&self, ids: &[&str]) {
        *self.picks.lock().unwrap() = Some(ids.iter().map(|id| id.to_string()).collect());
    }
    pub(in crate::chat) fn take(&self) -> Vec<Sent> {
        std::mem::take(&mut *self.sent.lock().unwrap())
    }
    fn reply(&self, sent: Sent) -> String {
        let text = if sent.is_router() {
            let named = self.picks.lock().unwrap().clone();
            let named = named.unwrap_or_else(|| scripted_pick(&sent.text()));
            serde_json::json!({ "pieces": named }).to_string()
        } else if sent.is_summary() {
            "The reviewer asked about the row.".to_string()
        } else {
            let next = self.answers.lock().unwrap().pop_front();
            next.unwrap_or_else(|| "It is held for a person.".to_string())
        };
        self.sent.lock().unwrap().push(sent);
        text
    }
}

impl wiremock::Respond for Script {
    fn respond(&self, req: &wiremock::Request) -> wiremock::ResponseTemplate {
        let body: serde_json::Value = serde_json::from_slice(&req.body).unwrap_or_default();
        let mut blocks = blocks_of(&body["system"]);
        for m in body["messages"].as_array().into_iter().flatten() {
            blocks.extend(blocks_of(&m["content"]));
        }
        let text = self.reply(Sent {
            model: body["model"].as_str().unwrap_or_default().to_string(),
            blocks,
        });
        wiremock::ResponseTemplate::new(200)
            .set_body_raw(sse(&text).into_bytes(), "text/event-stream")
    }
}

/// A `claude` program that keeps what it was given and answers at once: the router's question with
/// the pieces the test names ([`CliRig::pick`]), anything else with one sentence.
pub(in crate::chat) struct CliRig {
    dir: tempfile::TempDir,
    pub project_id: String,
    pub state: camerata_server::AppState,
    catalog: String,
    _guards: (EnvGuard, EnvGuard),
}

/// One call of the program: the system prompt, the prompt and the cache settings it was given.
#[derive(Clone, Debug)]
pub(in crate::chat) struct CliCall {
    pub system: String,
    pub prompt: String,
    pub cache: String,
}

const PROGRAM: &str = r#"#!/bin/sh
dir="$(dirname "$0")/calls"
n="$(ls "$dir" | wc -l | tr -d ' ')"
call="$dir/$(printf '%03d' "$n")"
mkdir "$call"
cat > "$call/prompt"
while [ $# -gt 0 ]; do
  if [ "$1" = "--system-prompt-file" ]; then cp "$2" "$call/system"; fi
  shift
done
echo "off=$DISABLE_PROMPT_CACHING ttl=$CLAUDE_CODE_PROMPT_CACHE_TTL" > "$call/cache"
reply='It is held for a person.'
answers="$(dirname "$0")/answers"
if ! head -c 13 "$call/system" | grep -Eq 'You (route|summarize)' && [ -s "$answers" ]; then
  reply="$(head -n 1 "$answers")"
  tail -n +2 "$answers" > "$answers.rest"
  mv "$answers.rest" "$answers"
fi
if head -c 19 "$call/system" | grep -q 'You route questions'; then
  reply="$(cat "$(dirname "$0")/pick")"
fi
printf '%s\n' "{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"result\":\"$reply\",\"total_cost_usd\":0.01,\"usage\":{\"input_tokens\":1,\"output_tokens\":1}}"
"#;

impl CliRig {
    #[cfg(unix)]
    pub(in crate::chat) async fn start() -> Self {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("calls")).unwrap();
        let program = dir.path().join("claude");
        std::fs::write(&program, PROGRAM).unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        let (base, state) = serve().await;
        let guards = (
            EnvGuard::set("CAMERATA_CLAUDE_PROGRAM", &program),
            EnvGuard::set("CAMERATA_BFF_URL", &base),
        );
        let project_id = new_project(&base).await;
        post(
            &format!("{base}/api/projects/{project_id}/client-engagement"),
            serde_json::json!({ "client_engagement": false }),
        )
        .await;
        post(
            &format!("{base}/api/projects/{project_id}/backend"),
            serde_json::json!({ "backend": "cli" }),
        )
        .await;
        let catalog = fetch_rules_catalog().await.expect("the rules catalog");
        Self {
            dir,
            project_id,
            state,
            catalog,
            _guards: guards,
        }
    }

    pub(in crate::chat) fn context(&self) -> ChatContext {
        context(&self.catalog, &self.project_id, false, "cli")
    }

    /// What the answering calls say from now on, one each, then the usual sentence.
    pub(in crate::chat) fn answers(&self, answers: &[&str]) {
        let lines: String = answers.iter().map(|a| format!("{a}\n")).collect();
        std::fs::write(self.dir.path().join("answers"), lines).unwrap();
    }

    /// The pieces the router names from now on.
    pub(in crate::chat) fn pick(&self, ids: &[String]) {
        let pick = serde_json::json!({ "pieces": ids }).to_string();
        // It stands inside a JSON string of the program's reply.
        let reply = pick.replace('"', "\\\"");
        std::fs::write(self.dir.path().join("pick"), reply).unwrap();
    }

    /// The calls so far, oldest first.
    pub(in crate::chat) fn calls(&self) -> Vec<CliCall> {
        let mut dirs: Vec<_> = std::fs::read_dir(self.dir.path().join("calls"))
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        dirs.sort();
        dirs.iter()
            .map(|d| {
                let read = |name: &str| std::fs::read_to_string(d.join(name)).unwrap_or_default();
                CliCall {
                    system: read("system"),
                    prompt: read("prompt"),
                    cache: read("cache").trim().to_string(),
                }
            })
            .collect()
    }
}

async fn new_project(base: &str) -> String {
    let made = post(
        &format!("{base}/api/projects"),
        serde_json::json!({ "name": "Acme Portal" }),
    )
    .await;
    made["project"]["id"].as_str().unwrap().to_string()
}

/// The server on a free port, a client project on the API backend and the stand-in model.
pub(in crate::chat) struct Rig {
    pub script: Script,
    pub project_id: String,
    pub state: camerata_server::AppState,
    catalog: String,
    _guards: (EnvGuard, EnvGuard, StubApiGuard),
    _api: wiremock::MockServer,
}

pub(in crate::chat) async fn post(url: &str, body: serde_json::Value) -> serde_json::Value {
    let r = reqwest::Client::new()
        .post(url)
        .json(&body)
        .send()
        .await
        .unwrap();
    assert!(r.status().is_success(), "{url}: {}", r.status());
    r.json().await.unwrap()
}

impl Rig {
    pub(in crate::chat) async fn api() -> Self {
        let api = wiremock::MockServer::start().await;
        let script = Script::default();
        wiremock::Mock::given(wiremock::matchers::path("/v1/messages"))
            .respond_with(script.clone())
            .mount(&api)
            .await;
        let (base, state) = serve().await;
        let guards = (
            EnvGuard::set("ANTHROPIC_API_KEY", "sk-test-not-real"),
            EnvGuard::set("CAMERATA_BFF_URL", &base),
            StubApiGuard::at(&api.uri()),
        );
        let project_id = new_project(&base).await;
        post(
            &format!("{base}/api/projects/{project_id}/backend"),
            serde_json::json!({ "backend": "api" }),
        )
        .await;
        let catalog = fetch_rules_catalog().await.expect("the rules catalog");
        Self {
            script,
            project_id,
            state,
            catalog,
            _guards: guards,
            _api: api,
        }
    }

    /// The chat of a client project with an inspection of 200 rows open, about one of its rows.
    pub(in crate::chat) fn context(&self) -> ChatContext {
        context(&self.catalog, &self.project_id, true, "api")
    }

    /// The requests of one question: the router's, the answer's and the summary's.
    pub(in crate::chat) async fn ask(
        &self,
        ctx: &ChatContext,
        question: &str,
        history: &mut Vec<ChatHistoryTurn>,
    ) -> Vec<Sent> {
        ask_turn(ctx, question, history).await;
        self.script.take()
    }
}

async fn serve() -> (String, camerata_server::AppState) {
    let state =
        camerata_server::AppState::new(Arc::new(camerata_worktracker::InMemoryStoryStore::new()));
    let kept = state.clone();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let app = camerata_server::router(state);
    tokio::spawn(async move { axum07::serve(listener, app).await.unwrap() });
    (base, kept)
}

pub(in crate::chat) fn context(
    catalog: &str,
    project: &str,
    client: bool,
    backend: &str,
) -> ChatContext {
    let mut scan = String::from("Total findings: 200\n");
    for i in 0..200 {
        scan.push_str(&format!(
            "- SEC-NO-RAW-SQL-CONCAT-1 high src/orders/file{}.rs:{} The query is built from the \
             caller's input, so a crafted value changes what it does ({i})\n",
            i % 40,
            10 + i
        ));
    }
    let mut code = String::new();
    for n in 70..=230 {
        code.push_str(&format!(
            "{} {n}:     let row_{n} = db.query(&format!(\"select * from orders where id = {{}}\", input))?;\n",
            if n == 150 { '>' } else { ' ' }
        ));
    }
    ChatContext {
        rules_catalog: catalog.to_string(),
        project_open: true,
        context_resolved: true,
        project: Some(OpenProject {
            id: project.to_string(),
            name: "Acme Portal".into(),
            client_engagement: client,
            backend: backend.into(),
            ..OpenProject::default()
        }),
        scan: Some(scan),
        selected_rules: Some("Total selected: 1 rule(s)\nSEC-NO-RAW-SQL-CONCAT-1\n".into()),
        ruleset: Some("SEC-NO-RAW-SQL-CONCAT-1: all repos\n".into()),
        finding: Some(FindingContext {
            rule_id: "SEC-NO-RAW-SQL-CONCAT-1".into(),
            severity: "high".into(),
            path: "src/orders/list.rs".into(),
            line: 150,
            snippet: "db.query(&format!(\"select * from orders where id = {}\", input))".into(),
            detail: "The query is built from the caller's input.".into(),
            repo: "acme/portal".into(),
            project_id: project.to_string(),
            focused: format!(
                "Rule SEC-NO-RAW-SQL-CONCAT-1: Never build SQL from strings\nWhy it is held: \
                 severe.\nThe code, lines 70 to 230 of src/orders/list.rs (around the cited \
                 line):\n{code}"
            ),
            site_key: "row-a".into(),
            serial: 1,
            code: Default::default(),
            inspection: String::new(),
        }),
        ..ChatContext::default()
    }
}

/// Ask one question the way the panel does: the turn, then its summary, both added to `history`.
pub(in crate::chat) async fn ask_turn(
    ctx: &ChatContext,
    question: &str,
    history: &mut Vec<ChatHistoryTurn>,
) -> ChatResp {
    let caller = HttpCaller(camerata_ui::app_folder::AppFolder::default());
    let settings = RouterSettings {
        budget: BUDGET,
        router_model: ROUTER_MODEL.into(),
    };
    let choice = ModelChoice {
        header_model: ANSWER_MODEL.into(),
        header_override: false,
        allowed_models: vec![ANSWER_MODEL.into()],
    };
    let resp = routed_turn(&caller, ctx, &settings, &choice, question, history.clone())
        .await
        .expect("the turn is answered");
    let mut turn = crate::chat::turn_summary::TurnRecord {
        user: question.to_string(),
        assistant: resp.text.clone(),
        summary: None,
    };
    let summary = crate::chat::turn_summary::summary_for(&caller, ctx, &settings, &turn).await;
    turn.summary = Some(summary);
    history.push(ChatHistoryTurn {
        role: "user",
        content: turn.user,
        summary: None,
        project: None,
        sent: SentPieces::default(),
    });
    history.push(ChatHistoryTurn {
        role: "assistant",
        content: turn.assistant,
        summary: turn.summary,
        project: ctx.project_id().map(str::to_string),
        sent: resp.sent.clone(),
    });
    resp
}
