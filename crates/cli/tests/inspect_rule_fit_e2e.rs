#![allow(clippy::unwrap_used)]
//! `camerata inspect` with a rule fit judge that slips, end to end, no network and no spend. The
//! scripted agent finds three problems and gives each a name of its own; the scripted judge names
//! a rule that was not on the list for one of them and writes a line after its object.
//!
//! * The API way: the judge answers through a Message Batch.
//! * The CLI way: the judge is a fake `claude` on PATH, behind the real CLI transport.
//!
//! Both ways the other two answers count, only the one name is asked about again, and when that
//! has no usable answer either the name is not judged, by name, and the run is not complete.

mod checklist_text;

use std::path::Path;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use camerata::inspect_cmd::finder::FinderArgs;
use camerata::inspect_cmd::{run_inspect_pipeline_with, InspectArgs, InspectOutcome, Seams};
use camerata_server::ai_audit::agent_finder::run::with_agent_override;
use camerata_server::ai_audit::agent_finder::{
    AgentRun, FinderChoice, FollowUp, PieceAgent, PieceLimits, Room, ScriptStep, ScriptedAgent,
};
use camerata_server::ai_audit::{BatchApi, BatchSeam};
use camerata_server::llm::{
    BatchItem, BatchRequestCounts, BatchResultRow, BatchStatus, CacheTtl, LlmPort, LlmRequest,
    LlmResponse, ProjectBackend,
};
use camerata_server::rule_fit::{FitOutcome, RuleFitBlock};
use checklist_text::whole_checklist;
use serde_json::{json, Value};

/// The names the finder made up (the run puts the `AI-` in front), in the order the judge is asked about them.
const NAMES: [&str; 3] = [
    "AI-QUERY-SHAPE-ONE",
    "AI-QUERY-SHAPE-THREE",
    "AI-QUERY-SHAPE-TWO",
];
/// The one the judge slips on.
const SLIPS_ON: &str = "AI-QUERY-SHAPE-THREE";
const NOT_LISTED: &str = "ARCH-NOT-ON-THIS-LIST-1";

/// The fake `claude`: the judge that slips (each time while `FAKE_SLIPS_ALWAYS` is set, else only
/// when it is asked about several names), and plain answers for the other stages. Each judge call
/// adds the names it asked about, as one line, to `FAKE_JUDGE_LOG`.
const FAKE_CLAUDE: &str = r#"#!/usr/bin/env python3
import json, os, re, sys
args = sys.argv[1:]
if args == ["--version"]:
    print("2.1.321 (Claude Code)")
    sys.exit(0)
system = ""
if "--system-prompt-file" in args:
    with open(args[args.index("--system-prompt-file") + 1]) as f:
        system = f.read()
if os.environ.get("CAMERATA_FAKE_WARM"):
    sys.exit(0)
prompt = sys.stdin.read() if "-p" in args else ""
if "You sort findings from a code audit" in system:
    names = re.findall(r'^Item \d+\nName: (\S+)$', prompt, re.M)
    with open(os.environ["FAKE_JUDGE_LOG"], "a") as f:
        f.write(" ".join(names) + "\n")
    items = []
    for i, name in enumerate(names):
        rule = None
        if name == "AI-QUERY-SHAPE-ONE":
            rule = re.search(r'^Rules:\n  (\S+): ', prompt, re.M).group(1)
        if name == "AI-QUERY-SHAPE-THREE" and (len(names) > 1 or os.environ.get("FAKE_SLIPS_ALWAYS")):
            rule = "ARCH-NOT-ON-THIS-LIST-1"
        items.append({"n": i + 1, "rule": rule, "reason": "scripted"})
    text = json.dumps({"items": items}) + "\n\n}"
elif "architect's first reader of this rule group" in system:
    idx = [int(m) for m in re.findall(r'^(\d+): ', prompt, re.M)]
    text = json.dumps({"summary": "The sites share one cause.",
        "subgroups": [{"label": "All", "cause": "one shared cause", "summary": "One cause.", "members": idx}],
        "outliers": [], "escalations": [], "disagreements": []})
elif "ONE concrete, codebase-specific fix" in system:
    text = json.dumps({"fixes": [{"id": n, "fix": "Give the query a limit before it is run."}
        for n in re.findall(r'^<<<UNTRUSTED \S+ "finding ([^"]*)">>>$', prompt, re.M)]})
else:
    text = json.dumps({"findings": [], "proposed_rules": [], "needs_files": [], "verdicts": [],
                       "fixes": [], "recommendations": []})
print(json.dumps({"type": "result", "is_error": False, "result": text, "total_cost_usd": 0.01,
                  "usage": {"input_tokens": 1000, "output_tokens": 100}}))
"#;

fn response(text: String, backend: &str) -> LlmResponse {
    LlmResponse {
        reported_model: None,
        cli_cost_usd: None,
        elapsed_ms: None,
        text,
        model: "stub".to_string(),
        backend: backend.to_string(),
        cost_usd: Some(0.0),
        input_tokens: Some(1_000),
        output_tokens: Some(100),
        cache_read_input_tokens: 0,
        cache_creation_input_tokens: 0,
        or_cache_discount: None,
        truncated: false,
    }
}

/// The API's stand-in: the same judge as [`FAKE_CLAUDE`]'s, and plain answers otherwise.
struct Model {
    slips_always: bool,
    /// The names each judge call asked about.
    judged: Mutex<Vec<Vec<String>>>,
}

impl Model {
    fn answer(&self, req: &LlmRequest) -> String {
        let system = req.system.as_deref();
        if system.is_some_and(|s| s.contains("ONE concrete, codebase-specific fix")) {
            let fixes: Vec<Value> = req
                .prompt
                .lines()
                .filter(|l| l.starts_with("<<<UNTRUSTED "))
                .filter_map(|l| l.split_once(" \"finding ")?.1.strip_suffix("\">>>"))
                .map(|id| json!({"id": id, "fix": "Give the query a limit before it is run."}))
                .collect();
            return json!({ "fixes": fixes }).to_string();
        }
        if !camerata_server::rule_fit::judge::is_judge_request(req) {
            return camerata_server::ai_audit::group_review::stand_in_reply(system, &req.prompt)
                .unwrap_or_else(|| {
                    json!({"findings": [], "proposed_rules": [], "needs_files": [],
                           "verdicts": [], "fixes": [], "recommendations": []})
                    .to_string()
                });
        }
        let after = |head: &str| -> Vec<&str> {
            req.prompt
                .lines()
                .filter_map(|l| l.strip_prefix(head))
                .collect()
        };
        let names = after("Name: ");
        let listed = req.prompt.split_once("Rules:\n  ").unwrap().1;
        let listed = listed.split_once(": ").unwrap().0;
        let items: Vec<Value> = names
            .iter()
            .enumerate()
            .map(|(i, name)| {
                let slips = *name == SLIPS_ON && (names.len() > 1 || self.slips_always);
                let rule = match *name {
                    _ if slips => Some(NOT_LISTED),
                    "AI-QUERY-SHAPE-ONE" => Some(listed),
                    _ => None,
                };
                json!({"n": i + 1, "rule": rule, "reason": "scripted"})
            })
            .collect();
        let names = names.iter().map(ToString::to_string).collect();
        self.judged.lock().unwrap().push(names);
        format!("{}\n\n}}", json!({ "items": items }))
    }
}

#[async_trait]
impl LlmPort for Model {
    async fn complete(&self, req: LlmRequest) -> anyhow::Result<LlmResponse> {
        Ok(response(self.answer(&req), "api"))
    }
    async fn complete_streaming(
        &self,
        req: LlmRequest,
        on_delta: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> anyhow::Result<LlmResponse> {
        let r = self.complete(req).await?;
        on_delta(&r.text);
        Ok(r)
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// The request a batch item carries on the wire.
fn asked(params: &Value) -> LlmRequest {
    fn text(v: &Value) -> String {
        match v {
            Value::String(s) => s.clone(),
            Value::Array(blocks) => blocks.iter().map(text).collect(),
            Value::Object(o) => o
                .get("text")
                .or(o.get("content"))
                .map(text)
                .unwrap_or_default(),
            _ => String::new(),
        }
    }
    LlmRequest::new(text(&params["messages"])).with_system(text(&params["system"]))
}

/// The Message Batches API, answered by [`Model`].
struct Batches {
    model: Model,
    /// The answers of each submitted batch, by custom id.
    submitted: Mutex<Vec<Vec<(String, String)>>>,
}

#[async_trait]
impl BatchApi for Batches {
    fn has_api_key(&self) -> bool {
        true
    }
    fn realtime(&self) -> &dyn LlmPort {
        &self.model
    }
    async fn count_input_tokens(&self, _req: &LlmRequest, _model: &str) -> Option<u64> {
        None
    }
    async fn submit(&self, items: Vec<BatchItem>) -> anyhow::Result<String> {
        let answers = items
            .iter()
            .map(|i| {
                (
                    i.custom_id.clone(),
                    self.model
                        .answer(&asked(&serde_json::to_value(&i.params).unwrap())),
                )
            })
            .collect();
        let mut submitted = self.submitted.lock().unwrap();
        submitted.push(answers);
        Ok(format!("msgbatch_{}", submitted.len() - 1))
    }
    async fn poll(&self, _batch_id: &str) -> anyhow::Result<BatchStatus> {
        Ok(BatchStatus {
            processing_status: "ended".to_string(),
            request_counts: BatchRequestCounts::default(),
        })
    }
    async fn fetch(&self, batch_id: &str, _ttl: CacheTtl) -> anyhow::Result<Vec<BatchResultRow>> {
        let n: usize = batch_id.trim_start_matches("msgbatch_").parse()?;
        let answers = self.submitted.lock().unwrap()[n].clone();
        Ok(answers
            .into_iter()
            .map(|(custom_id, text)| BatchResultRow {
                custom_id,
                response: Some(response(text, "api/batch")),
                error: None,
                billed: None,
            })
            .collect())
    }
}

/// Reads its whole piece, reports one problem under each of [`NAMES`] and answers every rule on
/// its checklist `clean`.
struct Finder;

#[async_trait]
impl PieceAgent for Finder {
    async fn run(
        &self,
        room: &Room,
        brief: &str,
        limits: &PieceLimits,
    ) -> anyhow::Result<AgentRun> {
        let counts = room.piece_line_counts();
        let mut steps: Vec<ScriptStep> = counts
            .iter()
            .map(|(path, n)| ScriptStep::Read {
                path: path.clone(),
                first_line: 1,
                count: *n,
            })
            .collect();
        let first = counts.first().map(|(p, _)| p.clone()).unwrap_or_default();
        let answers: Vec<Value> = whole_checklist(room)
            .lines()
            .filter_map(|l| l.strip_prefix("## "))
            .filter_map(|l| l.split_once(": "))
            .map(|(id, _)| {
                json!({"rule": id, "answer": "clean", "places": [{"path": first, "line": 1}]})
            })
            .collect();
        let problems: Vec<Value> = [
            (
                "src/db.rs",
                8,
                "pub fn find_user_query(user_id: &str) -> String {",
            ),
            (
                "src/db.rs",
                9,
                "format!(\"SELECT * FROM users WHERE id = {user_id}\")",
            ),
            ("src/db.rs", 10, "}"),
        ]
        .iter()
        .zip(NAMES)
        .enumerate()
        .map(|(i, ((path, line, code), label))| {
            json!({
                "n": i + 1, "path": path, "line": line, "end_line": line, "severity": "medium",
                "title": format!("Query problem {}", i + 1), "code": code,
                "what": "The query returns every row.", "why": "A caller can ask for too much.",
                "fix": "Give the query a limit.", "sure": "yes", "effort": "low", "label": label.trim_start_matches("AI-")
            })
        })
        .collect();
        for (file, value) in [
            ("problems-1.json", json!(problems)),
            (
                "checklist.json",
                json!({"citations": [], "answers": answers}),
            ),
            ("unread.json", json!([])),
        ] {
            steps.push(ScriptStep::Write {
                path: format!("_camerata/out/{file}"),
                text: value.to_string(),
            });
        }
        steps.push(ScriptStep::Write {
            path: "_camerata/out/card.md".to_string(),
            text: "It trusts its callers.".to_string(),
        });
        ScriptedAgent::new(steps).run(room, brief, limits).await
    }

    async fn follow_up(
        &self,
        room: &Room,
        prior: &AgentRun,
        turn: &FollowUp,
        limits: &PieceLimits,
    ) -> anyhow::Result<AgentRun> {
        ScriptedAgent::new(vec![])
            .follow_up(room, prior, turn, limits)
            .await
    }
}

/// The whole pipeline is one deep chain of futures: the default test stack overflows in a debug
/// build.
fn on_a_big_stack<F: std::future::Future<Output = ()> + Send + 'static>(fut: F) {
    std::thread::Builder::new()
        .stack_size(128 * 1024 * 1024)
        .spawn(move || {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap()
                .block_on(fut);
        })
        .unwrap()
        .join()
        .unwrap();
}

fn stage_fixture(dest: &Path) {
    let root =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../server/tests/fixtures/e2e_report_repo");
    fn copy(src: &Path, dest: &Path) {
        std::fs::create_dir_all(dest).unwrap();
        for entry in std::fs::read_dir(src).unwrap() {
            let entry = entry.unwrap();
            let to = dest.join(entry.file_name());
            if entry.file_type().unwrap().is_dir() {
                copy(&entry.path(), &to);
            } else {
                std::fs::copy(entry.path(), to).unwrap();
            }
        }
    }
    copy(&root, dest);
    for args in [
        &["init", "-q", "-b", "main"][..],
        &["config", "user.email", "rule-fit-e2e@camerata.local"],
        &["config", "user.name", "Rule Fit E2E"],
        &["add", "."],
        &["commit", "-q", "-m", "fixture"],
    ] {
        let out = std::process::Command::new("git")
            .args(camerata_server::test_git::DETERMINISTIC_GIT)
            .current_dir(dest)
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}");
    }
}

/// One internal inspection of the fixture on `backend`, with `llm` in the model's place (`None`:
/// the backend's own client).
async fn inspect(backend: ProjectBackend, llm: Option<&dyn LlmPort>) -> InspectOutcome {
    let repo = tempfile::tempdir().unwrap();
    stage_fixture(repo.path());
    let out = tempfile::tempdir().unwrap();
    let args = InspectArgs {
        repo: repo.path().to_path_buf(),
        also_repos: Vec::new(),
        repo_names: Vec::new(),
        export: out.path().join("inspect.zip"),
        backend,
        batch: false,
        realtime: false,
        model: None,
        calibration_model: None,
        fix_model: None,
        clone_judge_model: None,
        group_review_model: None,
        dup_check_model: None,
        rule_fit_model: None,
        escalation_rate: None,
        escalation_floor: None,
        full: true,
        verbose: false,
        max_cost_usd: None,
        efficiency: vec!["warm_schedule=off".to_string()],
        client: "Example Client Ltd".to_string(),
        client_engagement: false,
        run_client_tooling: false,
        consensus: false,
        finder: FinderArgs {
            finder: FinderChoice::Agent,
            ..FinderArgs::default()
        },
        exclude: Vec::new(),
    };
    let outcome = Box::pin(with_agent_override(
        Arc::new(Finder),
        run_inspect_pipeline_with(
            args,
            true,
            &camerata_server::credentials::MemoryCredentialStore::new(),
            Seams {
                resume: None,
                llm,
                preflight_sink: &|_| {},
                tools: None,
            },
        ),
    ))
    .await
    .expect("an internal package is written");
    assert!(outcome.export_path.exists());
    outcome
}

/// The API way. Returns the outcome and the names each judge call asked about.
async fn over_the_api(slips_always: bool) -> (InspectOutcome, Vec<Vec<String>>) {
    let api = Arc::new(Batches {
        model: Model {
            slips_always,
            judged: Mutex::default(),
        },
        submitted: Mutex::default(),
    });
    let seam = BatchSeam::new(api.clone());
    let outcome = inspect(ProjectBackend::Api, Some(&seam)).await;
    assert!(outcome.batch, "the API way asks in batches");
    let judged = api.model.judged.lock().unwrap().clone();
    (outcome, judged)
}

/// The CLI way, over the real transport to a fake `claude`.
async fn over_the_cli(slips_always: bool) -> (InspectOutcome, Vec<Vec<String>>) {
    use std::os::unix::fs::PermissionsExt;
    let bin = tempfile::tempdir().unwrap();
    let claude = bin.path().join("claude");
    std::fs::write(&claude, FAKE_CLAUDE).unwrap();
    std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o755)).unwrap();
    // The OS checks a new executable the first time it runs.
    // not a Camerata binary: the fake model CLI.
    let _ = std::process::Command::new(&claude)
        .env("CAMERATA_FAKE_WARM", "1")
        .status();
    let log = bin.path().join("judge.log");
    let path = format!(
        "{}:{}",
        bin.path().display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let _path = camerata_test_env::EnvGuard::set("PATH", path);
    let _log = camerata_test_env::EnvGuard::set("FAKE_JUDGE_LOG", &log);
    let _slips = slips_always.then(|| camerata_test_env::EnvGuard::set("FAKE_SLIPS_ALWAYS", "1"));
    let outcome = inspect(ProjectBackend::Cli, None).await;
    let judged = std::fs::read_to_string(&log)
        .unwrap_or_default()
        .lines()
        .map(|l| l.split(' ').map(str::to_string).collect())
        .collect();
    (outcome, judged)
}

fn decisions(outcome: &InspectOutcome) -> RuleFitBlock {
    let ledger: camerata_server::scan_ledger::ScanLedger =
        serde_json::from_slice(&std::fs::read(&outcome.ledger_path).unwrap()).unwrap();
    ledger.rule_fit().clone()
}

fn check(slips_always: bool, outcome: &InspectOutcome, judged: &[Vec<String>]) {
    let failed = outcome.failure_lines.join("\n");
    assert_eq!(
        judged.len(),
        2,
        "one call, one for the slip: {judged:?} {failed}"
    );
    assert_eq!(judged[0], NAMES);
    assert_eq!(judged[1], [SLIPS_ON], "only the one name is asked again");
    let fits = decisions(outcome);
    let outcome_of = |name: &str| fits.of(name).unwrap().outcome;
    assert_eq!(outcome_of("AI-QUERY-SHAPE-ONE"), FitOutcome::Fit);
    assert_eq!(outcome_of("AI-QUERY-SHAPE-TWO"), FitOutcome::NoFit);
    let held = outcome.incomplete_reasons.join("\n");
    if slips_always {
        let open = fits.of(SLIPS_ON).unwrap();
        assert_eq!(open.outcome, FitOutcome::NotJudged);
        assert!(open.rule_id.is_empty(), "{open:?}");
        assert!(held.contains("1 problem name"), "{held}");
        assert!(failed.contains(SLIPS_ON), "the failure names it: {failed}");
        assert!(!failed.contains("AI-QUERY-SHAPE-ONE"), "{failed}");
    } else {
        assert_eq!(outcome_of(SLIPS_ON), FitOutcome::NoFit);
        assert_eq!(held, "", "nothing is left open");
    }
}

fn state() -> (tempfile::TempDir, [camerata_test_env::EnvGuard; 3]) {
    let dir = tempfile::tempdir().unwrap();
    let guards = [
        camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", dir.path()),
        camerata_test_env::EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1"),
        camerata_test_env::EnvGuard::set("CAMERATA_BATCH_POLL_SECS", "1"),
    ];
    (dir, guards)
}

#[test]
#[serial_test::serial(process_env)]
fn over_the_api_one_slip_costs_one_name() {
    if !camerata_test_env::typst_on_path_for("over_the_api_one_slip_costs_one_name") {
        return;
    }
    on_a_big_stack(async {
        for slips_always in [false, true] {
            let _state = state();
            let (outcome, judged) = Box::pin(over_the_api(slips_always)).await;
            check(slips_always, &outcome, &judged);
        }
    });
}

#[test]
#[serial_test::serial(process_env)]
fn over_the_cli_one_slip_costs_one_name() {
    let test = "over_the_cli_one_slip_costs_one_name";
    if !camerata_test_env::typst_on_path_for(test) || !camerata_test_env::python3_on_path_for(test)
    {
        return;
    }
    on_a_big_stack(async {
        for slips_always in [false, true] {
            let _state = state();
            let (outcome, judged) = Box::pin(over_the_cli(slips_always)).await;
            check(slips_always, &outcome, &judged);
        }
    });
}
