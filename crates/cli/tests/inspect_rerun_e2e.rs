#![allow(clippy::unwrap_used)]
//! `camerata inspect --rerun-deterministic` (#588), end to end over the synthetic fixture repo with
//! a SCRIPTED agent and a SCRIPTED model (no network, no spend): a saved run's deterministic stages
//! are run again on a "newer build" with zero model calls.
//!
//! * A saved run that failed its pipeline integrity check (a bookkeeping defect injected on the
//!   build that made it) passes on a build without the defect, with zero calls counted on the
//!   scripted model and the scripted agent, and both builds are recorded.
//! * With one stored reply removed the rerun refuses as a whole, names the reply and sends nothing.
//! * A normal resume on another build is still refused.
//! * A rule library that changed since the run refuses the rerun, naming the cause.

mod checklist_text;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use async_trait::async_trait;
use camerata::inspect_cmd::finder::FinderArgs;
use camerata::inspect_cmd::{rerun_deterministic_inspect, resume_inspect};
use camerata::inspect_cmd::{run_inspect_pipeline_with, InspectArgs, InspectError, Seams};
use camerata_server::ai_audit::agent_finder::run::with_agent_override;
use camerata_server::ai_audit::agent_finder::{
    AgentRun, AgentStop, FinderChoice, FollowUp, PieceAgent, PieceLimits, Room, ScriptStep,
    ScriptedAgent, TurnUsage,
};
use camerata_server::llm::{LlmPort, LlmRequest, LlmResponse, ProjectBackend};
use camerata_server::run_store::{read_record, resolve_run, runs_dir, RunOrigin};
use checklist_text::whole_checklist;
use serde_json::{json, Value};

/// The scripted model for the stages that stay under the agent finder (group review, fix).
struct Scripted {
    calls: AtomicUsize,
    /// Answer a fix request with a fix for each finding it names, instead of an empty list.
    fixes: bool,
}

#[async_trait]
impl LlmPort for Scripted {
    async fn complete(&self, req: LlmRequest) -> anyhow::Result<LlmResponse> {
        // The rule fit judge (#616) is answered "no listed rule fits": this model scripts other stages.
        if let Some(reply) = camerata_server::rule_fit::judge::stand_in_response(&req) {
            return Ok(reply);
        }
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(LlmResponse {
            reported_model: None,
            cli_cost_usd: None,
            elapsed_ms: None,
            text: if self.fixes
                && camerata_server::run_store::journal::classify(&req).0
                    == camerata_server::run_store::PartKind::Fix
            {
                let ids: Vec<Value> = req
                    .prompt
                    .lines()
                    .filter_map(|l| l.strip_prefix('['))
                    .filter_map(|l| l.split_once("] rule "))
                    .map(|(id, _)| json!({"id": id, "fix": "Bind the value instead of building the text."}))
                    .collect();
                json!({ "fixes": ids }).to_string()
            } else {
                camerata_server::ai_audit::group_review::stand_in_reply(req.system.as_deref(), &req.prompt)
                .unwrap_or_else(|| r#"{"findings":[],"proposed_rules":[],"needs_files":[],"verdicts":[],"fixes":[],"recommendations":[]}"#.to_string())
            },
            model: req.model,
            backend: "stub".to_string(),
            cost_usd: Some(0.01),
            input_tokens: Some(1_000),
            output_tokens: Some(100),
            cache_read_input_tokens: 0,
            cache_creation_input_tokens: 0,
            or_cache_discount: None,
            truncated: false,
        })
    }
    async fn complete_streaming(
        &self,
        req: LlmRequest,
        on_delta: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> anyhow::Result<LlmResponse> {
        if let Some(reply) = camerata_server::rule_fit::judge::stand_in_response(&req) {
            on_delta(&reply.text);
            return Ok(reply);
        }
        let r = self.complete(req).await?;
        on_delta(&r.text);
        Ok(r)
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// A scripted agent that reads every file of its piece, writes `problems`, answers every rule on
/// the checklist it finds in its room `clean` at a line it read, and ends as `stop` says.
struct Reviewer {
    problems: Vec<Value>,
    stop: AgentStop,
    calls: Arc<AtomicUsize>,
    /// Cite problem 1 to the first two rules of the checklist (and answer them `problems`).
    cite_to_two_rules: bool,
    /// The rules problem 1 was cited to.
    cited_seen: Arc<std::sync::Mutex<Vec<String>>>,
}

impl Reviewer {
    fn new(problems: Vec<Value>) -> Self {
        Self {
            problems,
            stop: AgentStop::Finished,
            calls: Arc::new(AtomicUsize::new(0)),
            cite_to_two_rules: false,
            cited_seen: Arc::default(),
        }
    }

    fn script(&self, room: &Room) -> Vec<ScriptStep> {
        let counts = room.piece_line_counts();
        let mut steps: Vec<ScriptStep> = counts
            .iter()
            .map(|(p, n)| ScriptStep::Read {
                path: p.clone(),
                first_line: 1,
                count: *n,
            })
            .collect();
        let checklist = whole_checklist(room);
        let first = counts.first().map(|(p, _)| p.clone()).unwrap_or_default();
        let ids: Vec<String> = checklist
            .lines()
            .filter_map(|l| l.strip_prefix("## "))
            .filter_map(|l| l.split_once(": ").map(|(id, _)| id.to_string()))
            .collect();
        let cited: Vec<String> = if self.cite_to_two_rules {
            ids.iter().take(2).cloned().collect()
        } else {
            Vec::new()
        };
        (*self.cited_seen.lock().unwrap()).clone_from(&cited);
        let citations: Vec<Value> = cited.iter().map(|r| json!({"n": 1, "rule": r})).collect();
        let answers: Vec<Value> = checklist
            .lines()
            .filter_map(|l| l.strip_prefix("## "))
            .filter_map(|l| l.split_once(": ").map(|(id, _)| id.to_string()))
            .map(|id| {
                if cited.contains(&id) {
                    json!({"rule": id, "answer": "problems", "problems": [1]})
                } else {
                    json!({"rule": id, "answer": "clean", "places": [{"path": first, "line": 1}]})
                }
            })
            .collect();
        let out = |file: &str, v: &Value| ScriptStep::Write {
            path: format!("_camerata/out/{file}"),
            text: v.to_string(),
        };
        steps.push(out("problems-1.json", &Value::Array(self.problems.clone())));
        steps.push(out(
            "checklist.json",
            &json!({"citations": citations, "answers": answers}),
        ));
        steps.push(ScriptStep::Write {
            path: "_camerata/out/card.md".to_string(),
            text: "It trusts its callers.".to_string(),
        });
        steps.push(out("unread.json", &json!([])));
        steps
    }
}

#[async_trait]
impl PieceAgent for Reviewer {
    async fn run(
        &self,
        room: &Room,
        brief: &str,
        limits: &PieceLimits,
    ) -> anyhow::Result<AgentRun> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        ScriptedAgent::new(self.script(room))
            .with_stop(self.stop.clone())
            .with_usage(TurnUsage {
                input_tokens: 5_000,
                output_tokens: 500,
                cache_read_input_tokens: 0,
                cache_creation_input_tokens: 0,
                cost_usd: Some(0.05),
            })
            .run(room, brief, limits)
            .await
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

fn problem(n: u32, path: &str, line: usize, code: &str, label: &str) -> Value {
    json!({
        "n": n, "path": path, "line": line, "end_line": line, "severity": "high",
        "title": format!("Problem {n} in the example code"), "code": code,
        "what": "The query is built from the caller's text.", "why": "A caller can change the query.",
        "fix": "Bind the value instead.", "sure": "yes", "effort": "low", "label": label
    })
}

/// Run `fut` on a runtime with a large stack: the whole pipeline is one deep chain of futures and
/// the default test thread stack overflows in a debug build.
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

fn typst_available(test: &str) -> bool {
    camerata_test_env::typst_on_path_for(test)
}

const DECISION: &str = "pub fn FUNC(order: &Order, user: &User) -> f64 {\n    let base = order.subtotal * order.quantity as f64;\n    if user.is_premium {\n        let discount = base * RATE;\n        return base - discount;\n    }\n    if base > 100.0 && order.coupon.is_some() {\n        return base - 10.0;\n    }\n    base + order.shipping\n}\n";

fn stage_fixture_with(dest: &Path, clones: bool) {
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
    if clones {
        std::fs::write(
            dest.join("src/pricing.rs"),
            DECISION
                .replace("FUNC", "apply_discount")
                .replace("RATE", "0.2"),
        )
        .unwrap();
        std::fs::write(
            dest.join("src/quote.rs"),
            DECISION
                .replace("FUNC", "quote_total")
                .replace("RATE", "0.15"),
        )
        .unwrap();
    }
    let g = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .args(camerata_server::test_git::DETERMINISTIC_GIT)
            .current_dir(dest)
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}");
    };
    g(&["init", "-q", "-b", "main"]);
    g(&["config", "user.email", "agent-finder-e2e@camerata.local"]);
    g(&["config", "user.name", "Agent Finder E2E"]);
    g(&["add", "."]);
    g(&["commit", "-q", "-m", "fixture"]);
}

fn args(repo: &Path, export: &Path, client_engagement: bool) -> InspectArgs {
    InspectArgs {
        repo: repo.to_path_buf(),
        also_repos: Vec::new(),
        repo_names: Vec::new(),
        export: export.to_path_buf(),
        backend: ProjectBackend::Api,
        batch: false,
        realtime: true,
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
        client_engagement,
        run_client_tooling: false,
        consensus: false,
        finder: FinderArgs {
            finder: FinderChoice::Agent,
            ..FinderArgs::default()
        },
        exclude: Vec::new(),
    }
}

/// The environment of every run in this file: its own state folder, the dependency audit off, and
/// semgrep held off (#848). Every run passes `tools: None` and reads semgrep from the tooling
/// folder, the shared per-user one unless a test names another, which another test or process can
/// provision while these run. The switch keeps the real "did not run" disclosure the same in every
/// order, as `inspect_resume_e2e`'s helper does (#637).
fn env(state: &Path) -> Vec<camerata_test_env::EnvGuard> {
    vec![
        camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", state),
        camerata_test_env::EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1"),
        camerata_test_env::EnvGuard::set(camerata_server::scan_tools::DISABLE_SEMGREP_ENV_VAR, "1"),
    ]
}

/// A saved run that failed its pipeline integrity check: the state folder, the fixture repo and
/// the run's id. The run was made on this build with a lost-row defect injected, then its pin was
/// rewritten to name another build, so "this build" is the newer, fixed one.
struct Saved {
    run_id: String,
    repo: tempfile::TempDir,
    out: tempfile::TempDir,
    _state: tempfile::TempDir,
    _guards: Vec<camerata_test_env::EnvGuard>,
    /// How many agent turns and model calls the first run made, for the "stored" check.
    first_run_agent_calls: usize,
    ledger_path: PathBuf,
}

const BUILD_A: &str = "b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0";

fn patch_saved_run(run_id: &str, edit: impl FnOnce(&mut Value)) {
    let path = runs_dir().join(run_id).join("run.json");
    let mut v: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    edit(&mut v);
    std::fs::write(&path, serde_json::to_vec(&v).unwrap()).unwrap();
}

async fn saved_run_with_a_bookkeeping_defect() -> Saved {
    saved_run_with(false).await
}

/// [`saved_run_with_a_bookkeeping_defect`], with the first run's fix replies accepted by the fix
/// stage's checks when `accepted_fixes` is set.
async fn saved_run_with(accepted_fixes: bool) -> Saved {
    saved_run_full(accepted_fixes, false).await
}

async fn saved_run_full(accepted_fixes: bool, clones: bool) -> Saved {
    let state = tempfile::tempdir().unwrap();
    let guards = env(state.path());
    let repo = tempfile::tempdir().unwrap();
    stage_fixture_with(repo.path(), clones);
    let out = tempfile::tempdir().unwrap();
    let agent = Arc::new(Reviewer::new(vec![real_problem()]));
    let first_calls = agent.calls.clone();
    let llm = Scripted {
        calls: AtomicUsize::new(0),
        fixes: accepted_fixes,
    };
    let first = {
        // The defect is on only while the first run does its bookkeeping: "the older build".
        let _defect = camerata_server::test_defects::LostRowGuard::set();
        Box::pin(with_agent_override(
            agent,
            run_inspect_pipeline_with(
                args(repo.path(), &out.path().join("first.zip"), false),
                true,
                &camerata_server::credentials::MemoryCredentialStore::new(),
                Seams {
                    resume: None,
                    llm: Some(&llm),
                    preflight_sink: &|_| {},
                    tools: None,
                },
            ),
        ))
        .await
    };
    let outcome = first.expect("an internal run writes its package, marked incomplete");
    assert!(
        outcome
            .incomplete_reasons
            .iter()
            .any(|r| r.contains("pipeline integrity")),
        "the first run failed its integrity check for the injected defect: {:?}",
        outcome.incomplete_reasons
    );
    assert!(
        llm.calls.load(Ordering::SeqCst) > 0,
        "the first run asked the model"
    );
    let run_id = resolve_run("latest", None, RunOrigin::Cli).unwrap();
    // The run was made by another (older) build.
    patch_saved_run(&run_id, |v| {
        v["pin"]["build"]["commit"] = json!(BUILD_A);
        v["pin"]["build"]["dirty"] = json!(false);
    });
    Saved {
        run_id,
        repo,
        out,
        _state: state,
        _guards: guards,
        first_run_agent_calls: first_calls.load(Ordering::SeqCst),
        ledger_path: outcome.ledger_path,
    }
}

/// What a rerun did, and what the scripted model and agent were asked during it.
struct Rerun {
    result: Result<camerata::inspect_cmd::InspectOutcome, InspectError>,
    model_calls: usize,
    agent_calls: usize,
    export: PathBuf,
}

async fn rerun(saved: &Saved) -> Rerun {
    let export = saved.out.path().join("rerun.zip");
    let agent = Arc::new(Reviewer::new(vec![real_problem()]));
    let agent_calls = agent.calls.clone();
    let llm = Scripted {
        calls: AtomicUsize::new(0),
        fixes: false,
    };
    let result = Box::pin(with_agent_override(
        agent,
        rerun_deterministic_inspect(
            &saved.run_id,
            &[saved.repo.path().to_path_buf()],
            Some(export.clone()),
            &camerata_server::credentials::MemoryCredentialStore::new(),
            Seams {
                resume: None,
                llm: Some(&llm),
                preflight_sink: &|_| {},
                tools: None,
            },
        ),
    ))
    .await;
    Rerun {
        result,
        model_calls: llm.calls.load(Ordering::SeqCst),
        agent_calls: agent_calls.load(Ordering::SeqCst),
        export,
    }
}

fn ledger_of(
    outcome: &camerata::inspect_cmd::InspectOutcome,
) -> camerata_server::scan_ledger::ScanLedger {
    serde_json::from_slice(&std::fs::read(&outcome.ledger_path).unwrap()).unwrap()
}

fn real_problem() -> Value {
    problem(
        1,
        "src/db.rs",
        9,
        "format!(\"SELECT * FROM users WHERE id = {user_id}\")",
        "SEC-NO-RAW-SQL-CONCAT-1",
    )
}

/// The stored call files of the run whose stage is `kind` (`group_review`, `fix`, ...).
fn call_files_of(run_id: &str, kind: &str) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(runs_dir().join(run_id).join("calls"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| {
            let v: Value = serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap();
            v["kind"] == kind
        })
        .collect();
    found.sort();
    found
}

/// Acceptance 1: a saved run with an injected bookkeeping defect, rerun on a newer build, passes
/// the integrity gate with zero model calls and records both builds.
#[test]
#[serial_test::serial(process_env)]
fn a_saved_run_with_a_bookkeeping_defect_passes_on_a_newer_build_with_zero_model_calls() {
    on_a_big_stack(async {
        if !typst_available("a_saved_run_with_a_bookkeeping_defect_passes_on_a_newer_build") {
            return;
        }
        let saved = saved_run_with_a_bookkeeping_defect().await;
        assert!(
            saved.first_run_agent_calls > 0,
            "the first run reviewed the piece"
        );
        let done = rerun(&saved).await;
        let outcome = done
            .result
            .expect("the rerun on the fixed build passes the integrity gate");
        assert!(
            outcome.release_gate.starts_with("release gate: passed"),
            "{}",
            outcome.release_gate
        );
        assert!(
            outcome.incomplete_reasons.is_empty(),
            "{:?}",
            outcome.incomplete_reasons
        );
        assert!(done.export.exists(), "the corrected package is written");
        assert_eq!(done.model_calls, 0, "the scripted model was never asked");
        assert_eq!(done.agent_calls, 0, "the scripted agent was never asked");

        // Both builds are recorded in the run and in the ledger.
        let record = read_record(&saved.run_id).unwrap();
        assert_eq!(record.reruns.len(), 1, "{:?}", record.reruns);
        assert_eq!(
            record.reruns[0].model_build.commit.as_deref(),
            Some(BUILD_A)
        );
        let now = camerata_server::run_store::engine_pin::BuildId::current();
        assert_eq!(record.reruns[0].deterministic_build.commit, now.commit);
        assert_eq!(
            record.pin.as_ref().unwrap().build.commit.as_deref(),
            Some(BUILD_A),
            "the model work stays pinned to the build that made it"
        );
        let ledger = ledger_of(&outcome);
        let in_ledger = ledger.rerun().expect("the ledger names both builds");
        assert_eq!(in_ledger.model_build.commit.as_deref(), Some(BUILD_A));
        assert_eq!(in_ledger.deterministic_build.commit, now.commit);

        // The fix replies the run stored were all turned down by the stage's checks. The rerun
        // replays them, the checks turn them down again, and every row ends as the rule's own
        // standard fix with the reason kept: never a model-written fix.
        let saved_report: Value = serde_json::from_slice(
            &std::fs::read(
                runs_dir()
                    .join(&saved.run_id)
                    .join(camerata_server::run_store::REPORT_FILE),
            )
            .unwrap(),
        )
        .unwrap();
        let (mut rows, mut standard) = (0, 0);
        let mut walk = vec![&saved_report];
        while let Some(v) = walk.pop() {
            match v {
                Value::Object(m) => {
                    if let Some(c) = m.get("captures").and_then(Value::as_object) {
                        rows += 1;
                        if c.get("fix_source").and_then(Value::as_str) == Some("standard")
                            && c.get("fix_rejection")
                                .and_then(Value::as_str)
                                .is_some_and(|r| !r.is_empty())
                        {
                            standard += 1;
                        }
                    }
                    // The ledger keeps the AI review's rows that a check's row took in, as they
                    // were before the fix stage, for the next rescan. Nothing ships them.
                    walk.extend(m.iter().filter(|(k, _)| *k != "joined").map(|(_, v)| v));
                }
                Value::Array(a) => walk.extend(a.iter()),
                _ => {}
            }
        }
        assert!(rows > 0, "the saved report holds rows");
        assert_eq!(
            standard, rows,
            "every row ships the standard fix with its reason"
        );
        // The report's "How this was done" names both builds: see the report_export unit test
        // (the PDF's methodology text is not readable from the package).
    })
}

/// Acceptance 2: with one stored reply removed the rerun refuses, names it and makes no call.
#[test]
#[serial_test::serial(process_env)]
fn a_rerun_with_a_stored_reply_removed_refuses_names_it_and_makes_no_call() {
    on_a_big_stack(async {
        if !typst_available("a_rerun_with_a_stored_reply_removed_refuses") {
            return;
        }
        let saved = saved_run_with_a_bookkeeping_defect().await;
        let group_review = call_files_of(&saved.run_id, "group_review");
        assert!(
            !group_review.is_empty(),
            "the fixture run stored a group review reply"
        );
        std::fs::write(&group_review[0], b"{}").unwrap();
        let done = rerun(&saved).await;
        let err = done.result.expect_err("a missing reply refuses the rerun");
        let text = err.to_string();
        assert!(text.contains("This rerun was refused"), "{text}");
        assert!(
            text.contains("group review reply"),
            "names the missing reply: {text}"
        );
        assert!(text.contains("Nothing was sent"), "{text}");
        assert_eq!(done.model_calls, 0, "no model call");
        assert_eq!(done.agent_calls, 0, "no agent call");
        assert!(!done.export.exists(), "no export is written");
    })
}

/// The agent finder's twin: a stored piece removed is a miss too, and the scripted agent is never
/// asked.
#[test]
#[serial_test::serial(process_env)]
fn a_rerun_with_a_finder_piece_removed_refuses_and_never_asks_the_agent() {
    on_a_big_stack(async {
        if !typst_available("a_rerun_with_a_finder_piece_removed_refuses") {
            return;
        }
        let saved = saved_run_with_a_bookkeeping_defect().await;
        let checkpoints =
            camerata_server::checkpoint::checkpoint_dir_of(&runs_dir().join(&saved.run_id));
        let mut emptied = 0;
        for entry in std::fs::read_dir(&checkpoints).unwrap() {
            let path = entry.unwrap().path();
            if path
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("finder_")
            {
                std::fs::write(&path, b"").unwrap();
                emptied += 1;
            }
        }
        assert!(
            emptied > 0,
            "the run kept its finder pieces in {checkpoints:?}"
        );
        let done = rerun(&saved).await;
        let err = done.result.expect_err("a missing piece refuses the rerun");
        let text = err.to_string();
        assert!(
            text.contains("agent finder review of"),
            "names the piece: {text}"
        );
        assert_eq!(done.agent_calls, 0, "the scripted agent was never asked");
        assert_eq!(done.model_calls, 0, "no model call");
        assert!(!done.export.exists(), "no export is written");
    })
}

/// Acceptance 3: a normal resume on a different build is still refused.
#[test]
#[serial_test::serial(process_env)]
fn a_normal_resume_on_a_different_build_is_still_refused() {
    on_a_big_stack(async {
        let saved = saved_run_with_a_bookkeeping_defect().await;
        let llm = Scripted {
            calls: AtomicUsize::new(0),
            fixes: false,
        };
        let err = resume_inspect(
            &saved.run_id,
            &[saved.repo.path().to_path_buf()],
            Some(saved.out.path().join("resumed.zip")),
            None,
            true,
            &camerata_server::credentials::MemoryCredentialStore::new(),
            Seams {
                resume: None,
                llm: Some(&llm),
                preflight_sink: &|_| {},
                tools: None,
            },
        )
        .await
        .expect_err("a resume on another build is refused");
        let text = err.to_string();
        assert!(text.contains("must finish it"), "{text}");
        assert_eq!(llm.calls.load(Ordering::SeqCst), 0);
    })
}

/// Acceptance 4: a rule library change that alters what the finder is asked refuses the rerun and
/// names the cause.
#[test]
#[serial_test::serial(process_env)]
fn a_rule_library_change_refuses_the_rerun_and_names_the_cause() {
    on_a_big_stack(async {
        let saved = saved_run_with_a_bookkeeping_defect().await;
        patch_saved_run(&saved.run_id, |v| {
            v["pin"]["corpus_version"] = json!("a-different-rule-library-digest");
        });
        let done = rerun(&saved).await;
        let err = done
            .result
            .expect_err("a changed rule library refuses the rerun");
        let text = err.to_string();
        assert!(text.contains("rule library changed"), "{text}");
        assert!(text.contains("finder"), "{text}");
        assert_eq!(done.model_calls, 0);
        assert_eq!(done.agent_calls, 0);
        assert!(!done.export.exists());
        assert!(
            read_record(&saved.run_id).unwrap().reruns.is_empty(),
            "a refused rerun records nothing"
        );
    })
}

/// A reply build A accepted that build B's own checks turn down: the stage then asks again, with
/// the reason, a request the run never stored. That is a named miss and a refusal with no call,
/// never a row accepted on the strength of the stored status.
#[test]
#[serial_test::serial(process_env)]
fn a_reply_the_old_build_accepted_and_the_new_build_rejects_is_a_named_miss() {
    on_a_big_stack(async {
        if !typst_available("a_reply_the_old_build_accepted_and_the_new_build_rejects") {
            return;
        }
        let saved = saved_run_with(true).await;
        let stricter = camerata_server::test_defects::RejectFixGuard::set();
        let done = rerun(&saved).await;
        drop(stricter);
        let err = done
            .result
            .expect_err("a re-ask that was never stored refuses the rerun");
        let text = err.to_string();
        assert!(text.contains("This rerun was refused"), "{text}");
        assert!(
            text.contains("fix text reply"),
            "names the missing reply: {text}"
        );
        assert_eq!(done.model_calls, 0, "no model call");
        assert_eq!(done.agent_calls, 0, "no agent call");
        assert!(!done.export.exists(), "no export is written");
    })
}

/// A rerun that was refused is not a rerun the run went through: a resume on the original build
/// afterwards exports a report and a ledger that claim none.
#[test]
#[serial_test::serial(process_env)]
fn a_refused_rerun_then_a_resume_on_the_original_build_claims_no_rerun() {
    on_a_big_stack(async {
        if !typst_available("a_refused_rerun_then_a_resume_on_the_original_build") {
            return;
        }
        let saved = saved_run_with_a_bookkeeping_defect().await;
        let group_review = call_files_of(&saved.run_id, "group_review");
        std::fs::write(&group_review[0], b"{}").unwrap();
        rerun(&saved)
            .await
            .result
            .expect_err("the rerun is refused");
        let now = camerata_server::run_store::engine_pin::BuildId::current();
        patch_saved_run(&saved.run_id, |v| {
            v["pin"]["build"]["commit"] = json!(now.commit);
            v["pin"]["build"]["dirty"] = json!(now.dirty);
        });
        let llm = Scripted {
            calls: AtomicUsize::new(0),
            fixes: false,
        };
        let outcome = Box::pin(with_agent_override(
            Arc::new(Reviewer::new(vec![real_problem()])),
            resume_inspect(
                &saved.run_id,
                &[saved.repo.path().to_path_buf()],
                Some(saved.out.path().join("resumed.zip")),
                None,
                true,
                &camerata_server::credentials::MemoryCredentialStore::new(),
                Seams {
                    resume: None,
                    llm: Some(&llm),
                    preflight_sink: &|_| {},
                    tools: None,
                },
            ),
        ))
        .await
        .expect("the resume on the original build goes on");
        assert!(read_record(&saved.run_id).unwrap().reruns.is_empty());
        assert!(
            ledger_of(&outcome).rerun().is_none(),
            "the ledger claims no rerun"
        );
    })
}

/// A rerun makes no call, so a spend limit at or under the run's stored spend stops nothing.
#[test]
#[serial_test::serial(process_env)]
fn a_rerun_of_a_run_with_a_limit_under_its_stored_spend_runs_every_stage() {
    on_a_big_stack(async {
        if !typst_available("a_rerun_of_a_run_with_a_limit_under_its_stored_spend") {
            return;
        }
        let saved = saved_run_with_a_bookkeeping_defect().await;
        patch_saved_run(&saved.run_id, |v| {
            v["args"]["max_cost_usd"] = json!(0.01);
        });
        let done = rerun(&saved).await;
        let outcome = done.result.expect("the rerun runs every stage");
        assert!(
            outcome.incomplete_reasons.is_empty(),
            "{:?}",
            outcome.incomplete_reasons
        );
        assert_eq!(done.model_calls, 0);
    })
}

/// A refused rerun still records the end of the tree, as any run does, so the next one is not
/// refused on files its own tools left.
#[test]
#[serial_test::serial(process_env)]
fn a_refused_rerun_records_where_the_tree_ended() {
    on_a_big_stack(async {
        if !typst_available("a_refused_rerun_records_where_the_tree_ended") {
            return;
        }
        let saved = saved_run_with_a_bookkeeping_defect().await;
        patch_saved_run(&saved.run_id, |v| {
            v["repos"][0]["tree_at_end"] = Value::Null;
        });
        let group_review = call_files_of(&saved.run_id, "group_review");
        std::fs::write(&group_review[0], b"{}").unwrap();
        rerun(&saved)
            .await
            .result
            .expect_err("the rerun is refused");
        let record = read_record(&saved.run_id).unwrap();
        assert!(
            record.repos[0].tree_at_end.is_some(),
            "the end of the tree is recorded"
        );
    })
}

// ── `--recheck-saved`: finish the saved run from its sealed report ──────────────────────────────

async fn recheck(
    saved: &Saved,
    export: &Path,
) -> (
    Result<camerata::inspect_cmd::InspectOutcome, InspectError>,
    usize,
) {
    let llm = Scripted {
        calls: AtomicUsize::new(0),
        fixes: false,
    };
    let result = Box::pin(camerata::inspect_cmd::recheck_saved_inspect(
        &saved.run_id,
        &[saved.repo.path().to_path_buf()],
        Some(export.to_path_buf()),
        None,
        Some(5),
        false,
        &camerata_server::credentials::MemoryCredentialStore::new(),
        Seams {
            resume: None,
            llm: Some(&llm),
            preflight_sink: &|_| {},
            tools: None,
        },
    ))
    .await;
    (result, llm.calls.load(Ordering::SeqCst))
}

/// A saved run with a lost-row defect, rechecked on the fixed build: passes the gate with zero
/// model calls even with the re-ask flag (nothing needs asking), writes the export, and the
/// workbook and the ledger name both builds.
#[test]
#[serial_test::serial(process_env)]
fn a_recheck_of_a_saved_run_passes_the_gate_with_zero_calls_and_names_both_builds() {
    on_a_big_stack(async {
        if !typst_available("a_recheck_of_a_saved_run_passes_the_gate") {
            return;
        }
        let saved = saved_run_with_a_bookkeeping_defect().await;
        let export = saved.out.path().join("recheck.zip");
        let (result, calls) = recheck(&saved, &export).await;
        let outcome = result.expect("the recheck passes the gate");
        assert_eq!(calls, 0, "no model call");
        assert!(outcome.release_gate.starts_with("release gate: passed"));
        assert!(
            outcome.incomplete_reasons.is_empty(),
            "{:?}",
            outcome.incomplete_reasons
        );
        assert!(export.exists());
        let ledger = ledger_of(&outcome);
        let rerun = ledger.rerun().expect("the ledger names both builds");
        assert_eq!(rerun.model_build.commit.as_deref(), Some(BUILD_A));
        let zip = std::fs::read(&export).unwrap();
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(zip)).unwrap();
        let mut found = false;
        for i in 0..archive.len() {
            let mut f = archive.by_index(i).unwrap();
            if f.name().unwrap_or_default().ends_with(".xlsx") {
                let mut bytes = Vec::new();
                std::io::Read::read_to_end(&mut f, &mut bytes).unwrap();
                let grid =
                    camerata_server::release_gate::xlsx_sheet_grid(&bytes, "Start here").unwrap();
                found = grid.iter().any(|r| {
                    r.first().is_some_and(|c| c == "How this was done")
                        && r.get(1).is_some_and(|c| c.contains(&BUILD_A[..12]))
                });
            }
        }
        assert!(found, "the workbook states both builds");
    })
}

/// A recheck marks the escalation line again from the run's rules and settings before it builds
/// the package, as the app's exports do. The saved line was marked under a budget of twenty and
/// escalated the one row it nominated; the run's settings now give a budget of nothing, so the
/// rechecked client machine file carries no escalated row.
#[test]
#[serial_test::serial(process_env)]
fn a_recheck_marks_the_escalation_line_again_before_it_exports() {
    on_a_big_stack(async {
        if !typst_available("a_recheck_marks_the_escalation_line_again") {
            return;
        }
        let saved = saved_run_with_a_bookkeeping_defect().await;
        let escalated_in = |zip: &[u8]| {
            let mut archive = zip::ZipArchive::new(std::io::Cursor::new(zip.to_vec())).unwrap();
            let mut file = archive.by_name("json/all-findings.json").unwrap();
            let mut text = String::new();
            std::io::Read::read_to_string(&mut file, &mut text).unwrap();
            let rows: Value = serde_json::from_str(&text).unwrap();
            rows.as_array()
                .unwrap()
                .iter()
                .filter(|r| r["escalated"] == Value::Bool(true))
                .count()
        };
        let first = std::fs::read(saved.out.path().join("first.zip")).unwrap();
        assert_eq!(
            escalated_in(&first),
            1,
            "the first export carries the row the line nominated"
        );
        patch_saved_run(&saved.run_id, |v| {
            v["args"]["escalation_floor"] = json!(0);
            v["args"]["escalation_rate"] = json!(0.0);
        });
        let export = saved.out.path().join("recheck.zip");
        let (result, _calls) = recheck(&saved, &export).await;
        result.expect("the recheck passes the gate");
        assert_eq!(
            escalated_in(&std::fs::read(&export).unwrap()),
            0,
            "the rechecked export is marked with the run's settings, not the saved line"
        );
    })
}

/// If the release gate refuses for a reason that is NOT a missing reviewer decision (here a key in
/// a file name), the command exits with its refusal and writes no export, and the finished work is
/// saved: the rechecked report and ledger replace the saved ones and the run ends incomplete with
/// a reason that names the refusing check. It is never read as a held export, and a later recheck
/// of it is accepted (the final checks run again).
/// Changed on purpose (2026-11-28): a gate-only block used to leave every file byte-identical.
/// Changed on purpose (2026-11-29): only a block that is nothing but missing decisions is held;
/// any other block gives an incomplete run with a reason.
#[test]
#[serial_test::serial(process_env)]
fn a_recheck_the_release_gate_refuses_for_a_key_in_a_name_is_incomplete_with_a_reason_not_held() {
    on_a_big_stack(async {
        if !typst_available("a_recheck_the_release_gate_refuses") {
            return;
        }
        let saved = saved_run_with_a_bookkeeping_defect().await;
        // A path that carries a key reaches the package: the gate must stop it.
        let key =
            camerata_secrets::fixtures::planted(camerata_secrets::SecretShape::StripeLiveSecretKey)
                .value;
        patch_report(&saved, |v| {
            v["findings"][0]["path"] = json!(format!("src/{key}.rs"));
        });
        let export = saved.out.path().join("blocked.zip");
        let before = saved_files(&saved);
        let (result, calls) = recheck(&saved, &export).await;
        let err = result.expect_err("the gate refuses");
        assert!(matches!(err, InspectError::ReleaseBlocked(_)), "{err}");
        assert_eq!(calls, 0);
        assert!(!export.exists(), "a blocked export leaves nothing on disk");
        let after = saved_files(&saved);
        assert_ne!(after[0], before[0], "the run record carries the recheck");
        assert_ne!(after[2], before[2], "the ledger was saved");
        let rec = run_json(&saved);
        assert_eq!(rec["status"], "incomplete");
        assert_ne!(
            rec["export_held"], true,
            "a key in a name is not a held decision"
        );
        assert!(
            rec["incomplete_reasons"][0]
                .as_str()
                .is_some_and(|r| r.contains("release gate refused") && r.contains("secrets")),
            "{:?}",
            rec["incomplete_reasons"]
        );
        let record = camerata_server::run_store::read_record(&saved.run_id).unwrap();
        assert!(!record.export_held());
        assert!(
            rec["reruns"].as_array().is_some_and(|r| !r.is_empty()),
            "the recheck is recorded"
        );
        // A later recheck is accepted: the final checks run again, with no call.
        let (again, calls) = recheck(&saved, &export).await;
        let again = again.expect_err("the gate still blocks");
        assert!(matches!(again, InspectError::ReleaseBlocked(_)), "{again}");
        assert_eq!(calls, 0);
        assert_eq!(run_json(&saved)["reruns"].as_array().map(Vec::len), Some(2));
    })
}

/// A held run (every part done, only the client release gate refused: here made by marking a saved
/// run held, as a build that recorded the flag leaves it) is refused by a resume with the held
/// message, and a recheck of it is accepted: the final checks and the export run again with no
/// call, and the run completes when the gate passes.
#[test]
#[serial_test::serial(process_env)]
fn a_held_run_refuses_a_resume_with_the_held_message_and_is_rechecked_to_completion() {
    on_a_big_stack(async {
        if !typst_available("a_held_run_refuses_a_resume") {
            return;
        }
        let saved = saved_run_with_a_bookkeeping_defect().await;
        patch_saved_run(&saved.run_id, |v| {
            v["export_held"] = json!(true);
            v["incomplete_reasons"] = json!([]);
        });
        assert!(read_record(&saved.run_id).unwrap().export_held());
        let llm = Scripted {
            calls: AtomicUsize::new(0),
            fixes: false,
        };
        let refused = resume_inspect(
            &saved.run_id,
            &[saved.repo.path().to_path_buf()],
            Some(saved.out.path().join("resumed.zip")),
            None,
            true,
            &camerata_server::credentials::MemoryCredentialStore::new(),
            Seams {
                resume: None,
                llm: Some(&llm),
                preflight_sink: &|_| {},
                tools: None,
            },
        )
        .await
        .expect_err("a resume of a held run is refused");
        let text = refused.to_string();
        assert!(
            text.contains("every part is done; decide the held rows in the app, then export there"),
            "{text}"
        );
        assert_eq!(llm.calls.load(Ordering::SeqCst), 0);
        // A recheck is accepted and completes the run.
        let export = saved.out.path().join("held.zip");
        let (result, calls) = recheck(&saved, &export).await;
        let outcome = result.expect("a held run is rechecked");
        assert_eq!(calls, 0, "no model call");
        assert!(outcome.release_gate.starts_with("release gate: passed"));
        assert!(export.exists());
        let record = read_record(&saved.run_id).unwrap();
        assert!(!record.export_held(), "the run is complete now");
        assert_eq!(
            record.state(camerata_server::run_store::Liveness::None),
            camerata_server::run_store::RunState::Complete
        );
        assert_eq!(record.reruns.len(), 1);
    })
}

/// Patch the saved report of a run (it is read back whole by the recheck).
fn patch_report(saved: &Saved, edit: impl FnOnce(&mut Value)) {
    let path = runs_dir()
        .join(&saved.run_id)
        .join(camerata_server::run_store::REPORT_FILE);
    let mut v: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    edit(&mut v);
    std::fs::write(&path, serde_json::to_vec(&v).unwrap()).unwrap();
}

fn run_json(saved: &Saved) -> Value {
    serde_json::from_slice(&std::fs::read(runs_dir().join(&saved.run_id).join("run.json")).unwrap())
        .unwrap()
}

/// A normal inspection whose every part is done but whose gate block is a key in a file name (not a
/// missing reviewer decision), or whose zip cannot be written, is incomplete with a reason and never
/// read as held. (A decisions-only block is held: covered by the `finish_run` and gate-check unit
/// tests; an internal run needs no decisions, so no end-to-end run can make one here.)
#[test]
#[serial_test::serial(process_env)]
fn a_normal_inspection_the_gate_blocks_for_a_key_or_whose_zip_is_not_written_is_incomplete_not_held(
) {
    on_a_big_stack(async {
        if !typst_available("a_normal_inspection_the_gate_blocks_for_a_key") {
            return;
        }
        for case in ["key in a name", "zip not written"] {
            let state = tempfile::tempdir().unwrap();
            let _guards = env(state.path());
            let repo = tempfile::tempdir().unwrap();
            stage_fixture_with(repo.path(), false);
            if case == "key in a name" {
                // A file named after a key reaches the package, which the gate must stop.
                let key = camerata_secrets::fixtures::planted(
                    camerata_secrets::SecretShape::StripeLiveSecretKey,
                )
                .value;
                std::fs::write(repo.path().join(format!("src/{key}.rs")), "pub fn x() {}\n")
                    .unwrap();
                for args in [
                    ["add", "."].as_slice(),
                    ["commit", "-q", "-m", "a file named after a key"].as_slice(),
                ] {
                    let out = std::process::Command::new("git")
                        .args(camerata_server::test_git::DETERMINISTIC_GIT)
                        .current_dir(repo.path())
                        .args(args)
                        .output()
                        .unwrap();
                    assert!(out.status.success(), "git {args:?}");
                }
            }
            let out = tempfile::tempdir().unwrap();
            let export = out.path().join("first.zip");
            if case == "zip not written" {
                // A folder where the zip goes: the gate passes and the write fails.
                std::fs::create_dir(&export).unwrap();
            }
            let agent = Arc::new(Reviewer::new(vec![real_problem()]));
            let llm = Scripted {
                calls: AtomicUsize::new(0),
                fixes: false,
            };
            let fakes = camerata_server::pinned_tools::fixtures::FakeTools::new();
            let result = Box::pin(with_agent_override(
                agent,
                run_inspect_pipeline_with(
                    args(repo.path(), &export, false),
                    true,
                    &camerata_server::credentials::MemoryCredentialStore::new(),
                    Seams {
                        resume: None,
                        llm: Some(&llm),
                        preflight_sink: &|_| {},
                        tools: Some(&fakes.env),
                    },
                ),
            ))
            .await;
            assert!(result.is_err(), "{case}: no export is produced");
            let run_id = resolve_run("latest", None, RunOrigin::Cli).unwrap();
            let record = read_record(&run_id).unwrap();
            let json: Value = serde_json::from_slice(
                &std::fs::read(runs_dir().join(&run_id).join("run.json")).unwrap(),
            )
            .unwrap();
            assert_eq!(json["status"], "incomplete", "{case}");
            assert!(
                !record.incomplete_reasons.is_empty(),
                "{case}: a reason is recorded"
            );
            assert!(!record.export_held(), "{case}: never read as held");
            assert_eq!(
                record.state(camerata_server::run_store::Liveness::None),
                camerata_server::run_store::RunState::Incomplete
            );
        }
    })
}

/// The bytes of the run's record, its saved report and its ledger.
fn saved_files(saved: &Saved) -> Vec<Vec<u8>> {
    let dir = runs_dir().join(&saved.run_id);
    [
        dir.join("run.json"),
        dir.join(camerata_server::run_store::REPORT_FILE),
        saved.ledger_path.clone(),
    ]
    .iter()
    .map(|p| std::fs::read(p).unwrap())
    .collect()
}

/// #816: a recheck starts no run on a rule library that did not load in full either. It is
/// refused with the app's sentence, names the file, asks no model and changes nothing the run saved.
#[test]
#[serial_test::serial(process_env)]
fn a_recheck_on_a_short_rule_library_refuses_before_changing_anything() {
    on_a_big_stack(async {
        let saved = saved_run_with_a_bookkeeping_defect().await;
        let before = saved_files(&saved);
        let library = tempfile::tempdir().unwrap();
        let folder = library.path().join("principles");
        std::fs::create_dir_all(folder.join("made-up")).unwrap();
        let broken = folder.join("made-up/made-up-raised-1.toml");
        std::fs::write(
            &broken,
            "id = \"MADE-UP-RAISED-1\"\ntitle = \"T\nenforcement = \"prose\"\n",
        )
        .unwrap();
        let _corpus = camerata_test_env::EnvGuard::set("CAMERATA_CORPUS_PATH", &folder);
        let export = saved.out.path().join("recheck.zip");
        let (result, calls) = recheck(&saved, &export).await;
        let err = result.expect_err("refused").to_string();
        let lead = format!(
            "Not started: the rule library could not be fully loaded. {}: it is not valid TOML",
            broken.display()
        );
        assert!(err.starts_with(&lead), "{err}");
        assert!(err.ends_with(" Fix it and start again."), "{err}");
        assert_eq!(calls, 0, "no model call");
        assert!(!export.exists(), "no export is written");
        assert_eq!(saved_files(&saved), before, "the saved run is unchanged");
    })
}

/// An export in a folder that does not exist is refused up front: nothing the run saved is changed.
#[test]
#[serial_test::serial(process_env)]
fn a_recheck_with_an_export_in_a_missing_folder_refuses_before_changing_anything() {
    on_a_big_stack(async {
        let saved = saved_run_with_a_bookkeeping_defect().await;
        let before = saved_files(&saved);
        let export = saved.out.path().join("no-such-folder").join("recheck.zip");
        let (result, calls) = recheck(&saved, &export).await;
        let err = result.expect_err("refused");
        assert!(err.to_string().contains("folder"), "{err}");
        assert_eq!(calls, 0);
        assert_eq!(saved_files(&saved), before);
    })
}

/// A saved run whose clone check failed on an unreadable reply and whose integrity check failed on
/// the first build's defect: the recheck confirms the clone rows from the stored reply, makes no
/// call even with the flag, and the package passes the release gate (the merged-rule fix check and
/// the fix-parity checks included).
#[test]
#[serial_test::serial(process_env)]
fn a_recheck_that_confirms_clone_rows_passes_the_release_gate_with_zero_calls() {
    on_a_big_stack(async {
        if !typst_available("a_recheck_that_confirms_clone_rows") {
            return;
        }
        let saved = saved_run_full(false, true).await;
        let record = read_record(&saved.run_id).unwrap();
        // The first build could not read the judge's replies: it stored them and failed the part.
        let report_path = runs_dir()
            .join(&saved.run_id)
            .join(camerata_server::run_store::REPORT_FILE);
        let saved_report: Value =
            serde_json::from_slice(&std::fs::read(&report_path).unwrap()).unwrap();
        assert!(
            saved_report["failed_passes"]
                .as_array()
                .unwrap()
                .iter()
                .any(|f| f["pass"] == "clone-candidate judgment"),
            "the first run's clone check failed: {:?}",
            saved_report["failed_passes"]
        );
        // The stored replies are ones the current reader merges.
        let repo_name = record.repos[0].name.clone();
        let files = camerata_server::onboard::read_local_repo_files(
            saved.repo.path(),
            &camerata_server::onboard::scope::ScanScope::default().for_repo(&repo_name),
        )
        .unwrap()
        .files;
        let armed: std::collections::HashSet<&str> = camerata_checks::clone_rules::CloneRule::ALL
            .iter()
            .map(|r| r.id())
            .collect();
        let set = camerata_checks::clone_rules::candidates(&files, &armed);
        let answers: Vec<(String, &str)> = set
            .by_rule
            .iter()
            .flat_map(|(rule, list)| {
                list.iter()
                    .map(move |c| (c.id.clone(), rule.affirmative_word()))
            })
            .collect();
        assert!(!answers.is_empty(), "the fixture holds a clone candidate");
        let text = answers
            .iter()
            .map(|(id, word)| {
                json!({"verdicts": [{"id": id, "verdict": word, "concept": "the discount"}]})
                    .to_string()
            })
            .collect::<Vec<_>>()
            .join("\n");
        for entry in std::fs::read_dir(runs_dir().join(&saved.run_id).join("calls")).unwrap() {
            let path = entry.unwrap().path();
            let mut v: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            if v["owner"] == "clone_judge" {
                for e in v["entries"].as_object_mut().unwrap().values_mut() {
                    if e["response"].is_object() {
                        e["response"]["text"] = json!(text);
                    }
                }
                std::fs::write(&path, serde_json::to_vec(&v).unwrap()).unwrap();
            }
        }
        let export = saved.out.path().join("clones.zip");
        let (result, calls) = recheck(&saved, &export).await;
        let outcome = result.expect("the recheck passes the gate");
        assert_eq!(
            calls, 0,
            "the stored reply settles it: no call even with the flag"
        );
        assert!(
            outcome.release_gate.starts_with("release gate: passed"),
            "{}",
            outcome.release_gate
        );
        assert!(
            outcome.incomplete_reasons.is_empty(),
            "{:?}",
            outcome.incomplete_reasons
        );
        assert!(export.exists());
        let after: Value = serde_json::from_slice(&std::fs::read(&report_path).unwrap()).unwrap();
        let clone_rows = after["findings"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| f["rule_id"] == "ARCH-SINGLE-SOURCE-LOGIC-1")
            .count();
        assert!(
            clone_rows >= 2,
            "the confirmed candidate's rows are in the report: {clone_rows}"
        );
    })
}

/// The saved-run recheck runs no tool preview, so it never provisions or downloads a tool (#587):
/// with a fixture source that fails every fetch handed in, an empty tooling folder named by
/// `CAMERATA_TOOLING_DIR` and Camerata offline, nothing is fetched and nothing is installed,
/// whatever the recheck's outcome.
#[test]
#[serial_test::serial(process_env)]
fn a_recheck_never_provisions_or_downloads_a_tool() {
    on_a_big_stack(async {
        if !typst_available("a_recheck_never_provisions_or_downloads_a_tool") {
            return;
        }
        let saved = saved_run_with_a_bookkeeping_defect().await;
        let empty = tempfile::tempdir().unwrap();
        let _tooling = camerata_test_env::EnvGuard::set("CAMERATA_TOOLING_DIR", empty.path());
        let _offline = camerata_test_env::EnvGuard::set("CAMERATA_OFFLINE", "1");
        let fakes = camerata_server::pinned_tools::fixtures::FakeTools::new();
        fakes
            .source
            .fail_everything("the recheck must not fetch (fixture)");
        let llm = Scripted {
            calls: AtomicUsize::new(0),
            fixes: false,
        };
        let export = saved.out.path().join("recheck-tools.zip");
        let _ = Box::pin(camerata::inspect_cmd::recheck_saved_inspect(
            &saved.run_id,
            &[saved.repo.path().to_path_buf()],
            Some(export),
            None,
            None,
            false,
            &camerata_server::credentials::MemoryCredentialStore::new(),
            Seams {
                resume: None,
                llm: Some(&llm),
                preflight_sink: &|_| {},
                tools: Some(&fakes.env),
            },
        ))
        .await;
        assert!(fakes.source.fetched().is_empty(), "nothing was fetched");
        assert!(!fakes.tooling().exists(), "nothing was installed");
        assert_eq!(
            std::fs::read_dir(empty.path()).unwrap().count(),
            0,
            "the tooling folder stayed empty"
        );
    })
}

/// The same, structurally, on every machine (the behavioural test above needs Typst): the
/// recheck's code names no provisioning or tool-running function.
#[test]
fn the_recheck_code_names_no_provisioning_or_tool_run() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let files = [
        root.join("cli/src/inspect_cmd/recheck.rs"),
        root.join("server/src/run_store/recheck.rs"),
    ];
    for file in files {
        let text = std::fs::read_to_string(&file).unwrap();
        for forbidden in [
            "provision_run_tools",
            "provision_tool_set",
            "merge_scan_preview",
            "tool_phase",
            "run_scan_tools",
            "run_dep_audit",
            "pinned_tools",
            "ensure_eslint_with",
        ] {
            assert!(
                !text.contains(forbidden),
                "{} names `{forbidden}`: the recheck must not run or provision a tool",
                file.display()
            );
        }
    }
}

// ── #604: a recheck that makes no model call never reads a credential ───────────────────────────

/// A credential store that counts every question it is asked.
struct CountingStore {
    asked: AtomicUsize,
}

impl camerata_server::credentials::CredentialStore for CountingStore {
    fn set(&self, _: &str, _: &str) -> Result<(), camerata_server::credentials::CredentialError> {
        Ok(())
    }
    fn get(
        &self,
        _: &str,
    ) -> Result<Option<String>, camerata_server::credentials::CredentialError> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        Ok(None)
    }
    fn delete(&self, _: &str) -> Result<(), camerata_server::credentials::CredentialError> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

/// The zero-call recheck succeeds with the keychain unavailable and no key in the environment,
/// with and without `--reask-failed-judge`, and the credential store is never asked.
#[test]
#[serial_test::serial(process_env)]
fn a_recheck_that_makes_no_call_never_asks_the_credential_store() {
    on_a_big_stack(async {
        if !typst_available("a_recheck_that_makes_no_call_never_asks") {
            return;
        }
        let _no_keychain = camerata_test_env::EnvGuard::set("CAMERATA_NO_KEYCHAIN", "1");
        let _no_key = camerata_test_env::EnvGuard::remove("ANTHROPIC_API_KEY");
        for reask in [None, Some(5)] {
            let saved = saved_run_with_a_bookkeeping_defect().await;
            let export = saved.out.path().join("recheck.zip");
            let store = CountingStore {
                asked: AtomicUsize::new(0),
            };
            let outcome = Box::pin(camerata::inspect_cmd::run_recheck_saved_with_store(
                &store,
                &saved.run_id,
                &[saved.repo.path().to_path_buf()],
                Some(export),
                None,
                reask,
                false,
            ))
            .await
            .expect("the recheck passes with no key anywhere");
            assert!(outcome.release_gate.starts_with("release gate: passed"));
            assert_eq!(
                store.asked.load(Ordering::SeqCst),
                0,
                "the credential store was asked (reask {reask:?})"
            );
            // The production entry point too: its own keyring backing must not be read.
            let saved = saved_run_with_a_bookkeeping_defect().await;
            camerata_server::credentials::forbid_reads_for_tests(true);
            let direct = Box::pin(camerata::inspect_cmd::run_recheck_saved(
                &saved.run_id,
                &[saved.repo.path().to_path_buf()],
                Some(saved.out.path().join("direct.zip")),
                None,
                reask,
                false,
            ))
            .await;
            camerata_server::credentials::forbid_reads_for_tests(false);
            direct.expect("the production recheck passes without reading the keyring");
        }
    })
}

/// #863: a recheck whose only model calls are the rule fit judge's says, on the line that reads the
/// API key, that the key is read for the rule fit calls, never for a clone check part. The saved
/// run has no failed clone check part and one finder-named id with no rule fit decision.
#[test]
#[serial_test::serial(process_env)]
fn a_recheck_that_reads_the_key_for_rule_fit_calls_alone_says_so() {
    on_a_big_stack(async {
        let _no_keychain = camerata_test_env::EnvGuard::set("CAMERATA_NO_KEYCHAIN", "1");
        let _no_key = camerata_test_env::EnvGuard::remove("ANTHROPIC_API_KEY");
        // The model program the call would start does not exist, so no model is ever run.
        let _no_model = camerata_test_env::EnvGuard::set(
            "CAMERATA_CLAUDE_PROGRAM",
            "/nonexistent/camerata-recheck-test/claude",
        );
        let saved = saved_run_with_a_bookkeeping_defect().await;
        patch_report(&saved, |v| {
            let rows = v["findings"].as_array_mut().unwrap();
            let mut row = rows[0].clone();
            row["rule_id"] = json!("AI-SQL-QUERY-STRING-CONCATENATION");
            row["line"] = json!(3);
            row["detail"] = json!("SQL query built by string concatenation");
            rows.push(row);
        });
        let repos = [saved.repo.path().to_path_buf()];
        let plan = camerata::inspect_cmd::plan_saved_inspect(&saved.run_id, &repos, None, true)
            .await
            .expect("a plan");
        assert!(plan.contains("no failed clone check part"), "{plan}");
        assert!(
            plan.contains("1 to ask the judge about, 1 call(s)"),
            "the judge has one id to be asked about: {plan}"
        );
        let said: std::sync::Mutex<Vec<String>> = std::sync::Mutex::default();
        let sink = |text: &str| said.lock().unwrap().push(text.to_string());
        let store = CountingStore {
            asked: AtomicUsize::new(0),
        };
        let _ = Box::pin(camerata::inspect_cmd::recheck_saved_inspect(
            &saved.run_id,
            &repos,
            Some(saved.out.path().join("recheck.zip")),
            None,
            None,
            true,
            &store,
            Seams {
                resume: None,
                llm: None,
                preflight_sink: &sink,
                tools: None,
            },
        ))
        .await;
        assert!(
            store.asked.load(Ordering::SeqCst) > 0,
            "the key was read for the judge's call"
        );
        let said = said.lock().unwrap();
        let first = said.first().expect("a line was printed");
        assert!(first.contains("API key"), "{first}");
        assert!(first.contains("for the rule fit calls"), "{first}");
        assert!(!first.contains("clone check"), "{first}");
    })
}

// ── #633: a recheck checks and exports with the run's own rule library ─────────────────────────

/// A copy of the bundled rule library, changed by `edit` (given the copy's root folder).
fn library_copy(edit: impl FnOnce(&Path)) -> tempfile::TempDir {
    let bundled = Path::new(env!("CARGO_MANIFEST_DIR")).join("../rules/principles");
    let library = tempfile::tempdir().unwrap();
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
    copy(&bundled, library.path());
    edit(library.path());
    library
}

/// A copy of the bundled rule library with the title of the SQL rule changed: a library that
/// loads in full and is not the library the run ran with.
/// Returned with the title the bundled library gives the rule.
fn changed_library(title: &str) -> (tempfile::TempDir, String) {
    let mut bundled_title = String::new();
    let library = library_copy(|root| {
        let rule = root.join("universal/sec-no-raw-sql-concat-1.toml");
        let text = std::fs::read_to_string(&rule).unwrap();
        let line = text.lines().find(|l| l.starts_with("title = ")).unwrap();
        bundled_title = line["title = ".len()..].trim_matches('"').to_string();
        std::fs::write(
            &rule,
            text.replacen(line, &format!("title = \"{title}\""), 1),
        )
        .unwrap();
    });
    assert!(bundled_title.len() > 10, "a title: {bundled_title:?}");
    (library, bundled_title)
}

/// Every cell of every sheet of every workbook in the package.
fn workbook_cells(zip: &[u8]) -> Vec<String> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(zip)).unwrap();
    let mut cells = Vec::new();
    for i in 0..archive.len() {
        let mut f = archive.by_index(i).unwrap();
        if !f.name().unwrap_or_default().ends_with(".xlsx") {
            continue;
        }
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut f, &mut bytes).unwrap();
        for sheet in camerata_server::release_gate::xlsx_sheet_names(&bytes).unwrap() {
            let grid = camerata_server::release_gate::xlsx_sheet_grid(&bytes, &sheet).unwrap();
            cells.extend(grid.into_iter().flatten());
        }
    }
    cells
}

/// #633: the rule library changed since the run was made. The recheck is not refused for it: it
/// checks and exports with the run's own rule library as sealed (its snapshot), and the package
/// names the rule as the run's library named it, never as the live library does.
#[test]
#[serial_test::serial(process_env)]
fn a_recheck_after_the_rule_library_changed_exports_with_the_runs_own_rules() {
    on_a_big_stack(async {
        if !typst_available("a_recheck_after_the_rule_library_changed") {
            return;
        }
        let saved = saved_run_with_a_bookkeeping_defect().await;
        let pinned = read_record(&saved.run_id)
            .unwrap()
            .pin
            .unwrap()
            .corpus_version;
        let live_title = "Live library title the run never ran with";
        let (library, runs_title) = changed_library(live_title);
        let _corpus = camerata_test_env::EnvGuard::set("CAMERATA_CORPUS_PATH", library.path());
        let export = saved.out.path().join("recheck.zip");
        let (result, calls) = recheck(&saved, &export).await;
        let outcome = result.expect("the recheck uses the run's own rules");
        assert_eq!(calls, 0, "no model call");
        assert!(outcome.release_gate.starts_with("release gate: passed"));
        let cells = workbook_cells(&std::fs::read(&export).unwrap());
        assert!(
            !cells.iter().any(|c| c.contains(live_title)),
            "the live library's title reached the package"
        );
        assert!(
            cells.iter().any(|c| c.contains(&runs_title)),
            "the run's own title is in the package"
        );
        assert_eq!(
            read_record(&saved.run_id)
                .unwrap()
                .pin
                .unwrap()
                .corpus_version,
            pinned,
            "the run's pin still names its own library"
        );
    })
}

/// The Python rule the selection test moves, and the finder-named id the engine fits to it by name.
const MOVED_RULE: &str = "PYTHON-EXPLICIT-IMPORTS-1";
const MOVED_RULE_FINDER_ID: &str = "AI-PYTHON-EXPLICIT-IMPORTS";

/// The rule fit line of a recheck's dry run.
fn rule_fit_line(plan: &str) -> String {
    plan.lines()
        .find(|l| l.contains("rule fit:"))
        .unwrap_or_else(|| panic!("no rule fit line in the plan: {plan}"))
        .trim()
        .to_string()
}

/// #633: the live rule library moved a rule into a domain the scanned repository matches, so the
/// live library would select a rule the run never selected. The recheck uses the run's own
/// selection, made from the run's own rules: the dry run's rule fit line and the rechecked
/// report's rule fit decision are those of the run's own library. The finder-named id's words are
/// the moved rule's, so the engine fits it by name only while the rule is NOT on the repository's
/// checklist (as in the run); on the live library's checklist it would go to the judge instead.
#[test]
#[serial_test::serial(process_env)]
fn a_recheck_after_the_live_library_moved_a_rule_keeps_the_runs_own_selection() {
    on_a_big_stack(async {
        if !typst_available("a_recheck_after_the_live_library_moved_a_rule") {
            return;
        }
        let _no_keychain = camerata_test_env::EnvGuard::set("CAMERATA_NO_KEYCHAIN", "1");
        let _no_key = camerata_test_env::EnvGuard::remove("ANTHROPIC_API_KEY");
        // The model program a call would start does not exist, so no model is ever run.
        let _no_model = camerata_test_env::EnvGuard::set(
            "CAMERATA_CLAUDE_PROGRAM",
            "/nonexistent/camerata-recheck-test/claude",
        );
        let saved = saved_run_with_a_bookkeeping_defect().await;
        patch_report(&saved, |v| {
            let rows = v["findings"].as_array_mut().unwrap();
            let mut row = rows[0].clone();
            row["rule_id"] = json!(MOVED_RULE_FINDER_ID);
            row["category"] = Value::Null;
            row["line"] = json!(3);
            row["detail"] = json!("a star import hides where the names come from");
            rows.push(row);
        });
        let repos = [saved.repo.path().to_path_buf()];
        let own = camerata::inspect_cmd::plan_saved_inspect(&saved.run_id, &repos, None, true)
            .await
            .expect("a plan on the run's own library");
        assert!(
            rule_fit_line(&own).contains("(1 fitted, 0 with no fit); 0 to ask the judge about"),
            "the engine fits the id by name on the run's own library: {own}"
        );

        // The live library now files the Python rule under `universal/`, so it would be armed on
        // this Rust repository.
        let library = library_copy(|root| {
            let file = "python-explicit-imports-1.toml";
            std::fs::rename(
                root.join("python").join(file),
                root.join("universal").join(file),
            )
            .unwrap();
        });
        let _corpus = camerata_test_env::EnvGuard::set("CAMERATA_CORPUS_PATH", library.path());
        let live = camerata::inspect_cmd::plan_saved_inspect(&saved.run_id, &repos, None, true)
            .await
            .expect("a plan with the live library moved");
        assert_eq!(
            rule_fit_line(&live),
            rule_fit_line(&own),
            "the dry run's rule fit follows the live library's selection"
        );

        let export = saved.out.path().join("recheck.zip");
        let (result, calls) = recheck(&saved, &export).await;
        result.expect("the recheck uses the run's own selection");
        assert_eq!(calls, 0, "no model call");
        let report: Value = serde_json::from_slice(
            &std::fs::read(
                runs_dir()
                    .join(&saved.run_id)
                    .join(camerata_server::run_store::REPORT_FILE),
            )
            .unwrap(),
        )
        .unwrap();
        let decision = report["ledger"]["rule_fit"]["decisions"]
            .as_array()
            .and_then(|d| {
                d.iter()
                    .find(|d| d["invented_id"] == json!(MOVED_RULE_FINDER_ID))
            })
            .unwrap_or_else(|| panic!("no rule fit decision: {}", report["ledger"]["rule_fit"]))
            .clone();
        let decision: camerata_server::rule_fit::RuleFitDecision =
            serde_json::from_value(decision).unwrap();
        assert_eq!(
            decision.outcome,
            camerata_server::rule_fit::FitOutcome::Fit,
            "{decision:?}"
        );
        assert_eq!(decision.rule_id, MOVED_RULE, "{decision:?}");
        assert_eq!(
            decision.by,
            camerata_server::rule_fit::FitBy::Engine,
            "{decision:?}"
        );
    })
}

/// #633: a run's saved rules that do not verify are never replaced by the live library: the
/// recheck refuses, naming the cause, and changes nothing.
#[test]
#[serial_test::serial(process_env)]
fn a_recheck_of_a_run_whose_saved_rules_do_not_verify_refuses() {
    on_a_big_stack(async {
        let saved = saved_run_with_a_bookkeeping_defect().await;
        let rules = runs_dir().join(&saved.run_id).join("rules");
        for entry in std::fs::read_dir(&rules).unwrap() {
            std::fs::write(entry.unwrap().path(), b"{ not a snapshot").unwrap();
        }
        let before = saved_files(&saved);
        let export = saved.out.path().join("recheck.zip");
        let (result, calls) = recheck(&saved, &export).await;
        let err = result.expect_err("refused").to_string();
        assert!(err.contains("saved rules of run"), "{err}");
        assert!(err.contains("cannot be read"), "{err}");
        assert_eq!(calls, 0);
        assert!(!export.exists());
        assert_eq!(saved_files(&saved), before);
    })
}

// ── #594: a clone check part judged in part, three judge batches, through the release gate ──────

const JUDGED_RULE: &str = "ARCH-SINGLE-SOURCE-LOGIC-1";

/// One function whose statements follow a sequence unique to family `i`, so no two families share
/// a run of tokens long enough to be one clone candidate.
fn shaped_body(i: usize, name: &str, rate: &str) -> String {
    let shapes = [
        "    let v = order.a * user.b;\n",
        "    if order.a > user.b {\n        return order.c;\n    }\n",
        "    total = total + order.a - user.b;\n",
        "    for x in &order.items {\n        total += x.p;\n    }\n",
        "    if user.a && !order.b {\n        total = 0.0;\n    }\n",
        "    total = if order.a { user.b } else { order.c };\n",
    ];
    let mut s = (i as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let mut out = format!(
        "pub fn {name}(order: &Order, user: &User) -> f64 {{\n    let mut total = {rate};\n"
    );
    for _ in 0..14 {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        out.push_str(shapes[(s % 6) as usize]);
    }
    out.push_str("    total\n}\n");
    out
}

/// The ids a judge request asks about.
fn judge_ids(req: &LlmRequest) -> Vec<String> {
    req.prompt
        .split_once(camerata_server::onboard::clone_advisory::prompt::BATCH_MARKER)
        .map(|(_, rest)| rest)
        .unwrap_or_default()
        .lines()
        .filter(|l| l.starts_with('{'))
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter_map(|i| i["id"].as_str().map(str::to_string))
        .collect()
}

fn verdict_objects(ids: &[String]) -> String {
    ids.iter()
        .map(|id| {
            // The affirmative word of the rule the candidate belongs to.
            let word = camerata_checks::clone_rules::CloneRule::ALL
                .iter()
                .find(|r| id.starts_with(r.id()))
                .map_or("same_decision", |r| r.affirmative_word());
            json!({"verdicts": [{"id": id, "verdict": word, "concept": "the discount"}]})
                .to_string()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The scripted model of the first run: it answers the judge batch over `good` with verdicts (one
/// `different`, one `unsure`, the rest `same_decision`) and every other judge batch with the
/// stand-in reply the first build could not read. It logs each judge request's digest and ids.
struct JudgeScript {
    inner: Scripted,
    good: Vec<String>,
    log: std::sync::Mutex<Vec<(String, Vec<String>)>>,
}

#[async_trait]
impl LlmPort for JudgeScript {
    async fn complete(&self, req: LlmRequest) -> anyhow::Result<LlmResponse> {
        // The rule fit judge (#616) is answered "no listed rule fits": this model scripts other stages.
        if let Some(reply) = camerata_server::rule_fit::judge::stand_in_response(&req) {
            return Ok(reply);
        }
        let ids = judge_ids(&req);
        if ids.is_empty() {
            return self.inner.complete(req).await;
        }
        self.log.lock().unwrap().push((
            camerata_server::run_store::journal::request_key(&req),
            ids.clone(),
        ));
        let mut resp = self.inner.complete(req).await?;
        if ids == self.good {
            let verdicts: Vec<Value> = ids
                .iter()
                .enumerate()
                .map(|(i, id)| {
                    // One held candidate and the rest different, so no saved row sits at a place
                    // a fresh row of another candidate would land on.
                    let word = if i == 1 { "unsure" } else { "different" };
                    json!({"id": id, "verdict": word, "concept": "the discount"})
                })
                .collect();
            resp.text = json!({ "verdicts": verdicts }).to_string();
        }
        Ok(resp)
    }
    async fn complete_streaming(
        &self,
        req: LlmRequest,
        on_delta: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> anyhow::Result<LlmResponse> {
        if let Some(reply) = camerata_server::rule_fit::judge::stand_in_response(&req) {
            on_delta(&reply.text);
            return Ok(reply);
        }
        let r = self.complete(req).await?;
        on_delta(&r.text);
        Ok(r)
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// The model of the recheck: it answers any judge request with `same_decision` for every id and
/// records what it was asked.
struct ReaskModel {
    asked: std::sync::Mutex<Vec<Vec<String>>>,
}

#[async_trait]
impl LlmPort for ReaskModel {
    async fn complete(&self, req: LlmRequest) -> anyhow::Result<LlmResponse> {
        // The rule fit judge (#616) is answered "no listed rule fits": this model scripts other stages.
        if let Some(reply) = camerata_server::rule_fit::judge::stand_in_response(&req) {
            return Ok(reply);
        }
        let ids = judge_ids(&req);
        self.asked.lock().unwrap().push(ids.clone());
        Ok(LlmResponse {
            reported_model: None,
            cli_cost_usd: None,
            elapsed_ms: None,
            text: verdict_objects(&ids),
            model: req.model,
            backend: "stub".to_string(),
            cost_usd: Some(0.01),
            input_tokens: Some(1_000),
            output_tokens: Some(100),
            cache_read_input_tokens: 0,
            cache_creation_input_tokens: 0,
            or_cache_discount: None,
            truncated: false,
        })
    }
    async fn complete_streaming(
        &self,
        req: LlmRequest,
        on_delta: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> anyhow::Result<LlmResponse> {
        if let Some(reply) = camerata_server::rule_fit::judge::stand_in_response(&req) {
            on_delta(&reply.text);
            return Ok(reply);
        }
        let r = self.complete(req).await?;
        on_delta(&r.text);
        Ok(r)
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

struct ThreeBatchRun {
    saved: Saved,
    /// The candidate ids of each of the rule's three batches.
    batches: Vec<Vec<String>>,
}

/// A saved run whose clone check for one rule asked three judge batches: the first was answered
/// and merged, the second was answered with a reply the first build turned down and the current
/// reader reads, the third with one nothing reads.
async fn saved_run_three_batches() -> ThreeBatchRun {
    let state = tempfile::tempdir().unwrap();
    let guards = env(state.path());
    let repo = tempfile::tempdir().unwrap();
    stage_fixture_with(repo.path(), false);
    for i in 0..22 {
        for (dir, file, name, rate) in [
            ("a", "total.rs", format!("applyA{i}"), "0.2"),
            ("b", "summary.rs", format!("quoteB{i}"), "0.15"),
        ] {
            let d = repo.path().join(format!("src/{dir}{i}"));
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join(file), shaped_body(i, &name, rate)).unwrap();
        }
    }
    for g in [
        &["add", "."][..],
        &["commit", "-q", "-m", "clone families"][..],
    ] {
        let out = std::process::Command::new("git")
            .args(camerata_server::test_git::DETERMINISTIC_GIT)
            .current_dir(repo.path())
            .args(g)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {g:?}");
    }
    let files = camerata_server::onboard::read_local_repo_files(
        repo.path(),
        &camerata_server::onboard::scope::ScanScope::default().for_repo("x"),
    )
    .unwrap()
    .files;
    let armed: std::collections::HashSet<&str> = camerata_checks::clone_rules::CloneRule::ALL
        .iter()
        .map(|r| r.id())
        .collect();
    let set = camerata_checks::clone_rules::candidates(&files, &armed);
    let ids: Vec<String> = set.by_rule[&camerata_checks::clone_rules::CloneRule::SingleSourceLogic]
        .iter()
        .map(|c| c.id.clone())
        .collect();
    let size = camerata_server::onboard::clone_advisory::BATCH_SIZE;
    assert!(
        ids.len() > 2 * size && ids.len() <= 3 * size,
        "three batches of candidates: {}",
        ids.len()
    );
    let batches: Vec<Vec<String>> = ids.chunks(size).map(<[String]>::to_vec).collect();

    let out = tempfile::tempdir().unwrap();
    let agent = Arc::new(Reviewer::new(vec![real_problem()]));
    let first_calls = agent.calls.clone();
    let llm = JudgeScript {
        inner: Scripted {
            calls: AtomicUsize::new(0),
            fixes: false,
        },
        good: batches[0].clone(),
        log: std::sync::Mutex::new(Vec::new()),
    };
    let first = {
        let _defect = camerata_server::test_defects::LostRowGuard::set();
        Box::pin(with_agent_override(
            agent,
            run_inspect_pipeline_with(
                args(repo.path(), &out.path().join("first.zip"), false),
                true,
                &camerata_server::credentials::MemoryCredentialStore::new(),
                Seams {
                    resume: None,
                    llm: Some(&llm),
                    preflight_sink: &|_| {},
                    tools: None,
                },
            ),
        ))
        .await
    };
    let outcome = first.expect("an internal run writes its package, marked incomplete");
    let run_id = resolve_run("latest", None, RunOrigin::Cli).unwrap();
    // The first build turned the second batch's reply down; the current reader reads it. Replies of
    // the other rules' batches are made readable too, so only the third batch is left unread.
    let log = llm.log.lock().unwrap().clone();
    for entry in std::fs::read_dir(runs_dir().join(&run_id).join("calls")).unwrap() {
        let path = entry.unwrap().path();
        let mut v: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let Some((_, want)) = log.iter().find(|(k, _)| v["key"] == json!(k)) else {
            continue;
        };
        let other_rule = want.iter().any(|id| !id.starts_with(JUDGED_RULE));
        if *want == batches[1] || other_rule {
            let text = verdict_objects(want);
            for e in v["entries"].as_object_mut().unwrap().values_mut() {
                if e["response"].is_object() {
                    e["response"]["text"] = json!(text);
                }
            }
            std::fs::write(&path, serde_json::to_vec(&v).unwrap()).unwrap();
        }
    }
    patch_saved_run(&run_id, |v| {
        v["pin"]["build"]["commit"] = json!(BUILD_A);
        v["pin"]["build"]["dirty"] = json!(false);
    });
    ThreeBatchRun {
        saved: Saved {
            run_id,
            repo,
            out,
            _state: state,
            _guards: guards,
            first_run_agent_calls: first_calls.load(Ordering::SeqCst),
            ledger_path: outcome.ledger_path,
        },
        batches,
    }
}

async fn recheck_with(
    saved: &Saved,
    export: &Path,
    reask: Option<usize>,
    llm: Option<&dyn LlmPort>,
) -> Result<camerata::inspect_cmd::InspectOutcome, InspectError> {
    Box::pin(camerata::inspect_cmd::recheck_saved_inspect(
        &saved.run_id,
        &[saved.repo.path().to_path_buf()],
        Some(export.to_path_buf()),
        None,
        reask,
        false,
        &camerata_server::credentials::MemoryCredentialStore::new(),
        Seams {
            resume: None,
            llm,
            preflight_sink: &|_| {},
            tools: None,
        },
    ))
    .await
}

fn saved_bytes(saved: &Saved) -> Vec<Vec<u8>> {
    let dir = runs_dir().join(&saved.run_id);
    [
        dir.join(camerata_server::run_store::REPORT_FILE),
        dir.join("run.json"),
        saved.ledger_path.clone(),
    ]
    .iter()
    .map(|p| std::fs::read(p).unwrap())
    .collect()
}

/// Without the flag the unreadable third batch refuses the recheck, naming it: no call, and the
/// saved report, ledger and run record stay byte for byte as they were.
#[test]
#[serial_test::serial(process_env)]
fn a_part_with_one_unreadable_batch_refuses_without_the_flag_and_changes_nothing() {
    on_a_big_stack(async {
        if !typst_available("a_part_with_one_unreadable_batch_refuses") {
            return;
        }
        let run = saved_run_three_batches().await;
        let before = saved_bytes(&run.saved);
        let export = run.saved.out.path().join("refused.zip");
        let counting = ReaskModel {
            asked: std::sync::Mutex::new(Vec::new()),
        };
        let err = recheck_with(&run.saved, &export, None, Some(&counting))
            .await
            .expect_err("the unreadable batch refuses the recheck");
        let why = err.to_string();
        assert!(why.contains("batch 3 of 3"), "{why}");
        assert!(
            !why.contains("batch 1 of 3") && !why.contains("batch 2 of 3"),
            "{why}"
        );
        assert!(counting.asked.lock().unwrap().is_empty(), "zero calls");
        assert!(!export.exists(), "no export");
        assert_eq!(saved_bytes(&run.saved), before, "saved files untouched");
    })
}

/// With the flag exactly one call is made (the unreadable batch); the good batch is untouched and
/// the readable one is added with no call; the package passes the release gate, is written, and
/// "How this was done" carries the re-ask sentence.
#[test]
#[serial_test::serial(process_env)]
fn a_part_with_one_unreadable_batch_is_finished_with_one_call_and_passes_the_gate() {
    on_a_big_stack(async {
        if !typst_available("a_part_with_one_unreadable_batch_is_finished") {
            return;
        }
        let run = saved_run_three_batches().await;
        let export = run.saved.out.path().join("three.zip");
        let model = ReaskModel {
            asked: std::sync::Mutex::new(Vec::new()),
        };
        let outcome = recheck_with(&run.saved, &export, Some(5), Some(&model))
            .await
            .expect("the recheck passes the gate");
        assert_eq!(
            model.asked.lock().unwrap().as_slice(),
            &[run.batches[2].clone()],
            "exactly one call, for the unreadable batch"
        );
        assert!(
            outcome.release_gate.starts_with("release gate: passed"),
            "{}",
            outcome.release_gate
        );
        assert!(
            outcome.incomplete_reasons.is_empty(),
            "{:?}",
            outcome.incomplete_reasons
        );
        assert!(export.exists());
        // No candidate has a second row.
        let report: Value = serde_json::from_slice(
            &std::fs::read(
                runs_dir()
                    .join(&run.saved.run_id)
                    .join(camerata_server::run_store::REPORT_FILE),
            )
            .unwrap(),
        )
        .unwrap();
        let mut seen = std::collections::HashSet::new();
        for f in report["findings"].as_array().unwrap() {
            if f["rule_id"] == JUDGED_RULE {
                let key = (
                    f["captures"]["family"].to_string(),
                    f["path"].to_string(),
                    f["line"].to_string(),
                );
                assert!(seen.insert(key.clone()), "a second row for {key:?}");
            }
        }
        let zip = std::fs::read(&export).unwrap();
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(zip)).unwrap();
        let mut sentence = String::new();
        for i in 0..archive.len() {
            let mut f = archive.by_index(i).unwrap();
            if f.name().unwrap_or_default().ends_with(".xlsx") {
                let mut bytes = Vec::new();
                std::io::Read::read_to_end(&mut f, &mut bytes).unwrap();
                let grid =
                    camerata_server::release_gate::xlsx_sheet_grid(&bytes, "Start here").unwrap();
                for r in &grid {
                    if r.first().is_some_and(|c| c == "How this was done") {
                        sentence = r.get(1).cloned().unwrap_or_default();
                    }
                }
            }
        }
        assert!(sentence.contains(&BUILD_A[..12]), "{sentence}");
        assert!(
            sentence.contains(&format!(
                "was completed on build {}, by asking",
                camerata_server::run_store::engine_pin::BuildId::current()
                    .short_commit()
                    .unwrap()
            )) && sentence.contains("once more"),
            "the re-ask variant: {sentence}"
        );
    })
}

// ── `--recheck-saved --dry-run`: the read-only plan ─────────────────────────────────────────────

/// The plan prints counts, asks no model, reads no credential and writes nothing: the run record,
/// the saved report and the ledger stay byte for byte as they were, and no export appears.
#[test]
#[serial_test::serial(process_env)]
fn the_recheck_plan_is_read_only_and_prints_counts_only() {
    on_a_big_stack(async {
        if !typst_available("the_recheck_plan_is_read_only") {
            return;
        }
        let _no_key = camerata_test_env::EnvGuard::remove("ANTHROPIC_API_KEY");
        let run = saved_run_three_batches().await;
        let before = saved_bytes(&run.saved);
        camerata_server::credentials::forbid_reads_for_tests(true);
        let text = Box::pin(camerata::inspect_cmd::plan_saved_inspect(
            &run.saved.run_id,
            &[run.saved.repo.path().to_path_buf()],
            Some(5),
            false,
        ))
        .await;
        camerata_server::credentials::forbid_reads_for_tests(false);
        let text = text.expect("the plan prints");
        assert_eq!(saved_bytes(&run.saved), before, "nothing was written");
        assert!(
            text.contains("batches rebuilt: 3; with saved verdicts: 1; failed: 2"),
            "{text}"
        );
        assert!(text.contains("ask 1 batch(es) once each"), "{text}");
        assert!(
            text.contains("finder or other row(s) of the same rule ignored"),
            "{text}"
        );
        let repo = run.saved.repo.path().to_string_lossy().to_string();
        assert!(!text.contains(&repo), "no paths: {text}");
        assert!(!run.saved.out.path().join("plan.zip").exists());
    })
}

// ── #646: a recheck of a COMPLETE run ───────────────────────────────────────────────────────────

fn manifest_of(zip: &Path) -> Value {
    let bytes = std::fs::read(zip).unwrap();
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut f = archive.by_name("manifest.json").unwrap();
    let mut text = Vec::new();
    std::io::Read::read_to_end(&mut f, &mut text).unwrap();
    serde_json::from_slice(&text).unwrap()
}

/// A complete run (its package released) is rechecked for the deterministic checks only: an
/// export over any existing file is refused before anything changes, a recheck that changes
/// nothing writes nothing, and one that does (here the #619 secret search the saved run lacked)
/// seals a new report version with zero model calls, keeps the earlier one under its seal, leaves
/// the released package byte-identical and exports only through the release gate.
#[test]
#[serial_test::serial(process_env)]
fn a_complete_run_is_rechecked_into_a_new_version_and_its_released_package_stays_as_released() {
    on_a_big_stack(async {
        if !typst_available("a_complete_run_is_rechecked_into_a_new_version") {
            return;
        }
        let saved = saved_run_with_a_bookkeeping_defect().await;
        let released = saved.out.path().join("recheck.zip");
        let (first, calls) = recheck(&saved, &released).await;
        first.expect("the first recheck completes the run");
        assert_eq!(calls, 0);
        assert_eq!(run_json(&saved)["status"], "complete");
        let released_bytes = std::fs::read(&released).unwrap();

        // An export over the released package (or any existing file) is refused up front.
        let before = saved_files(&saved);
        let (over, calls) = recheck(&saved, &released).await;
        let err = over.expect_err("refused");
        assert!(err.to_string().contains("released package stays"), "{err}");
        assert_eq!(calls, 0);
        assert_eq!(saved_files(&saved), before, "nothing changed");
        assert_eq!(std::fs::read(&released).unwrap(), released_bytes);

        // Nothing changed on this build: no new version, no export.
        let v2 = saved.out.path().join("v2.zip");
        let (same, calls) = recheck(&saved, &v2).await;
        let same = same.expect_err("no new version");
        assert!(matches!(same, InspectError::AlreadyComplete(_)), "{same}");
        assert!(same.to_string().contains("no new report version"), "{same}");
        assert_eq!(calls, 0);
        assert!(!v2.exists());
        assert_eq!(saved_files(&saved), before, "nothing was written");

        // The saved run as a build without the secret search left it: a new version.
        patch_report(&saved, |v| {
            v["ledger"]["input"]["skipped_totals"]["secret_only"] = json!({});
        });
        let mut ledger: Value =
            serde_json::from_slice(&std::fs::read(&saved.ledger_path).unwrap()).unwrap();
        ledger["input"]["skipped_totals"]["secret_only"] = json!({});
        std::fs::write(&saved.ledger_path, serde_json::to_vec(&ledger).unwrap()).unwrap();
        let report_path = runs_dir()
            .join(&saved.run_id)
            .join(camerata_server::run_store::REPORT_FILE);
        let earlier = std::fs::read(&report_path).unwrap();
        let seal = camerata_server::run_store::report_seal(&earlier);
        let (newer, calls) = recheck(&saved, &v2).await;
        let outcome = newer.expect("the new version passes the release gate");
        assert_eq!(calls, 0, "no model call");
        assert!(outcome.release_gate.starts_with("release gate: passed"));
        assert!(v2.exists(), "the new export");
        assert_eq!(
            std::fs::read(&released).unwrap(),
            released_bytes,
            "the released package is byte-identical"
        );
        let kept =
            camerata_server::run_store::kept_report_path(&runs_dir().join(&saved.run_id), &seal);
        assert_eq!(
            std::fs::read(kept).unwrap(),
            earlier,
            "the earlier seal is kept"
        );
        assert_ne!(std::fs::read(&report_path).unwrap(), earlier);
        let rec = run_json(&saved);
        assert_eq!(rec["status"], "complete");
        let last = rec["reruns"].as_array().unwrap().last().unwrap().clone();
        assert_eq!(last["version"]["number"], 2);
        assert_eq!(last["version"]["replaces_seal"], seal.as_str());
        assert_eq!(
            last["model_build"]["commit"], BUILD_A,
            "both builds recorded"
        );
        // The internal package states the version and the seal it replaces.
        let manifest = manifest_of(&v2);
        assert_eq!(manifest["inspection"]["report_version"], 2);
        assert_eq!(
            manifest["inspection"]["replaces_report_seal"],
            seal.as_str()
        );
    })
}

/// Round 1 review item 1: a run that released a package and whose next recheck ended held (here
/// marked held as that recheck leaves it) still refuses an export over the released package or
/// any existing file, and two rechecks in a row keep each replaced report under its seal and
/// leave every released package byte-identical.
#[test]
#[serial_test::serial(process_env)]
fn a_released_run_held_since_keeps_its_packages_across_two_rechecks_in_a_row() {
    on_a_big_stack(async {
        if !typst_available("a_released_run_held_since_keeps_its_packages") {
            return;
        }
        let saved = saved_run_with_a_bookkeeping_defect().await;
        let released = saved.out.path().join("recheck.zip");
        recheck(&saved, &released).await.0.expect("complete");
        let forget = |saved: &Saved| {
            patch_report(saved, |v| {
                v["ledger"]["input"]["skipped_totals"]["secret_only"] = json!({});
            });
            let mut ledger: Value =
                serde_json::from_slice(&std::fs::read(&saved.ledger_path).unwrap()).unwrap();
            ledger["input"]["skipped_totals"]["secret_only"] = json!({});
            std::fs::write(&saved.ledger_path, serde_json::to_vec(&ledger).unwrap()).unwrap();
        };
        let dir = runs_dir().join(&saved.run_id);
        let report_path = dir.join(camerata_server::run_store::REPORT_FILE);
        forget(&saved);
        let v1 = std::fs::read(&report_path).unwrap();
        let v2_zip = saved.out.path().join("v2.zip");
        recheck(&saved, &v2_zip).await.0.expect("version 2");
        let v2_zip_bytes = std::fs::read(&v2_zip).unwrap();
        let released_bytes = std::fs::read(&released).unwrap();

        // The saved run as a build without the secret search released it, and the next recheck
        // ended held: the run is no longer complete.
        forget(&saved);
        let v2 = std::fs::read(&report_path).unwrap();
        patch_saved_run(&saved.run_id, |v| {
            v["status"] = json!("incomplete");
            v["export_held"] = json!(true);
            v["incomplete_reasons"] = json!([]);
            v["released_seal"] = json!(camerata_server::run_store::report_seal(&v2));
        });
        assert!(read_record(&saved.run_id).unwrap().export_held());
        for taken in [&released, &v2_zip] {
            let before = saved_files(&saved);
            let (over, calls) = recheck(&saved, taken).await;
            let err = over.expect_err("an export over a released package is refused");
            assert!(err.to_string().contains("released package stays"), "{err}");
            assert_eq!(calls, 0);
            assert_eq!(saved_files(&saved), before, "nothing changed");
        }
        assert_eq!(std::fs::read(&released).unwrap(), released_bytes);
        assert_eq!(std::fs::read(&v2_zip).unwrap(), v2_zip_bytes);

        // A recheck to a new file is written beside them as the next version.
        let v3_zip = saved.out.path().join("v3.zip");
        let (third, calls) = recheck(&saved, &v3_zip).await;
        third.expect("the new version passes the release gate");
        assert_eq!(calls, 0);
        let manifest = manifest_of(&v3_zip);
        assert_eq!(manifest["inspection"]["report_version"], 3);
        assert_eq!(
            manifest["inspection"]["replaces_report_seal"],
            camerata_server::run_store::report_seal(&v2).as_str()
        );
        for (bytes, what) in [(&v1, "version 1"), (&v2, "version 2")] {
            let kept = camerata_server::run_store::kept_report_path(
                &dir,
                &camerata_server::run_store::report_seal(bytes),
            );
            assert_eq!(&std::fs::read(kept).unwrap(), bytes, "{what} is kept");
        }
        assert_eq!(std::fs::read(&released).unwrap(), released_bytes);
        assert_eq!(std::fs::read(&v2_zip).unwrap(), v2_zip_bytes);
        let rec = run_json(&saved);
        assert!(
            rec["notes"].as_array().unwrap().iter().any(|n| n
                .as_str()
                .unwrap()
                .contains(&format!("Its export was written to {}", v3_zip.display()))),
            "{}",
            rec["notes"]
        );
    })
}

/// #646 round 3: a held version carried forward and then exported keeps its number and moves the
/// released seal to the report it exported; and an app export of a held version (recorded on the
/// run) makes the next command line recheck version 3.
#[test]
#[serial_test::serial(process_env)]
fn a_held_version_exported_keeps_its_number_and_an_app_export_makes_the_next_one() {
    on_a_big_stack(async {
        if !typst_available("a_held_version_exported_keeps_its_number") {
            return;
        }
        let saved = saved_run_with_a_bookkeeping_defect().await;
        let released = saved.out.path().join("recheck.zip");
        recheck(&saved, &released).await.0.expect("complete");
        let dir = runs_dir().join(&saved.run_id);
        let report_path = dir.join(camerata_server::run_store::REPORT_FILE);
        let seal_of = |p: &std::path::Path| {
            camerata_server::run_store::report_seal(&std::fs::read(p).unwrap())
        };
        let forget = |saved: &Saved| {
            patch_report(saved, |v| {
                v["ledger"]["input"]["skipped_totals"]["secret_only"] = json!({});
            });
            let mut ledger: Value =
                serde_json::from_slice(&std::fs::read(&saved.ledger_path).unwrap()).unwrap();
            ledger["input"]["skipped_totals"]["secret_only"] = json!({});
            std::fs::write(&saved.ledger_path, serde_json::to_vec(&ledger).unwrap()).unwrap();
        };
        forget(&saved);
        let v1_seal = seal_of(&report_path);
        recheck(&saved, &saved.out.path().join("v2.zip"))
            .await
            .0
            .expect("version 2");
        // Version 2 was made but the client holds version 1: the run reads held.
        patch_saved_run(&saved.run_id, |v| {
            v["status"] = json!("incomplete");
            v["export_held"] = json!(true);
            v["incomplete_reasons"] = json!([]);
            v["released_seal"] = json!(v1_seal);
        });
        let again = saved.out.path().join("v2-again.zip");
        recheck(&saved, &again).await.0.expect("exported");
        let manifest = manifest_of(&again);
        assert_eq!(manifest["inspection"]["report_version"], 2, "carried");
        assert_eq!(
            manifest["inspection"]["replaces_report_seal"],
            v1_seal.as_str()
        );
        assert_eq!(
            read_record(&saved.run_id).unwrap().released_seal.as_deref(),
            Some(seal_of(&report_path).as_str()),
            "the released seal moved to the exported report"
        );

        // The app exports the held version; the next command line recheck is version 3.
        forget(&saved);
        let v2_seal = seal_of(&report_path);
        patch_saved_run(&saved.run_id, |v| {
            v["status"] = json!("incomplete");
            v["export_held"] = json!(true);
            v["incomplete_reasons"] = json!([]);
            v["released_seal"] = json!(v1_seal);
        });
        camerata_server::run_store::record_release_from_app(&saved.run_id).unwrap();
        let third = saved.out.path().join("v3.zip");
        recheck(&saved, &third).await.0.expect("version 3");
        let manifest = manifest_of(&third);
        assert_eq!(manifest["inspection"]["report_version"], 3);
        assert_eq!(
            manifest["inspection"]["replaces_report_seal"],
            v2_seal.as_str()
        );
    })
}

/// #646 round 3: a run that released a package, and is neither complete nor held, is refused by
/// `--resume` and `--rerun-deterministic`, and the released package is not touched.
#[test]
#[serial_test::serial(process_env)]
fn a_run_that_released_a_package_is_neither_resumed_nor_rerun_by_the_command() {
    on_a_big_stack(async {
        let saved = saved_run_with_a_bookkeeping_defect().await;
        let released = saved.out.path().join("released.zip");
        std::fs::write(&released, b"the released package").unwrap();
        patch_saved_run(&saved.run_id, |v| {
            v["status"] = json!("incomplete");
            v["export_held"] = json!(false);
            v["released_seal"] = json!("a".repeat(64));
        });
        let llm = Scripted {
            calls: AtomicUsize::new(0),
            fixes: false,
        };
        let refused = resume_inspect(
            &saved.run_id,
            &[saved.repo.path().to_path_buf()],
            Some(released.clone()),
            None,
            true,
            &camerata_server::credentials::MemoryCredentialStore::new(),
            Seams {
                resume: None,
                llm: Some(&llm),
                preflight_sink: &|_| {},
                tools: None,
            },
        )
        .await
        .expect_err("a resume of a released run is refused");
        assert!(refused.to_string().contains("--recheck-saved"), "{refused}");
        let again = rerun(&saved).await;
        let text = again.result.expect_err("refused").to_string();
        assert!(text.contains("--recheck-saved"), "{text}");
        assert_eq!(std::fs::read(&released).unwrap(), b"the released package");
    })
}

/// The rerun tests hold semgrep off whatever the tooling folder holds (#848).
#[path = "inspect_rerun_e2e/semgrep_held_off.rs"]
mod semgrep_held_off;

// ---- #780 round 2: a run saved before the inspection date was recorded --------------------

/// Every text of the package at `path`, the workbooks' parts included, by name.
fn package_texts(path: &Path) -> Vec<(String, String)> {
    use std::io::Read;
    let mut archive = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut out = Vec::new();
    for i in 0..archive.len() {
        let mut file = archive.by_index(i).unwrap();
        let name = file.name().unwrap().to_string();
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).unwrap();
        if name.ends_with(".xlsx") {
            let mut book = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
            for j in 0..book.len() {
                let mut part = book.by_index(j).unwrap();
                let inner = format!("{name}!{}", part.name().unwrap());
                let mut text = String::new();
                let _ = part.read_to_string(&mut text);
                out.push((inner, text));
            }
        } else if !name.ends_with(".pdf") {
            out.push((name, String::from_utf8_lossy(&bytes).into_owned()));
        }
    }
    out
}

/// The round 2 ruling on #780: a run whose `run.json` has no inspection date (saved by a build
/// before #780), rerun with `--rerun-deterministic` after midnight, takes its date from its saved
/// report, saves it with the run and keeps it: the record, the manifest and every workbook
/// marking line name the day it started, never the day of the rerun.
#[test]
#[serial_test::serial(process_env)]
fn an_old_run_rerun_after_midnight_keeps_its_original_inspection_date() {
    use camerata_server::run_clock::TEST_CLOCK_ENV;
    on_a_big_stack(async {
        if !typst_available("an_old_run_rerun_after_midnight_keeps_its_original_inspection_date") {
            return;
        }
        // The library honours the fixed run clock only offline, as every spawned test sets it.
        // Offline nothing is downloaded, so the pinned tools are seeded as fakes under the real
        // pins first (the machine's Typst stands in for the pinned one), as the spawned tests do.
        let tooling = tempfile::tempdir().unwrap();
        camerata_server::pinned_tools::fixtures::seed_fakes_under_the_real_pins(tooling.path())
            .await;
        let _tooling = camerata_test_env::EnvGuard::set("CAMERATA_TOOLING_DIR", tooling.path());
        let _offline =
            camerata_test_env::EnvGuard::set(camerata_server::pinned_tools::OFFLINE_ENV, "1");
        let saved = {
            let _clock = camerata_test_env::EnvGuard::set(TEST_CLOCK_ENV, "2026-12-04T23:59:30Z");
            saved_run_with_a_bookkeeping_defect().await
        };
        // The run as a build before #780 saved it: no inspection date in run.json or the report.
        patch_saved_run(&saved.run_id, |v| {
            v.as_object_mut().unwrap().remove("inspection_started_at");
        });
        let report_path = runs_dir()
            .join(&saved.run_id)
            .join(camerata_server::run_store::REPORT_FILE);
        let mut report: Value = serde_json::from_slice(&std::fs::read(&report_path).unwrap())
            .expect("the first run saved its report");
        report["provenance"]
            .as_object_mut()
            .unwrap()
            .remove("inspection_started_at");
        assert_eq!(
            report["provenance"]["finished_at"],
            "2026-12-04T23:59:30+00:00"
        );
        std::fs::write(&report_path, serde_json::to_vec(&report).unwrap()).unwrap();
        assert_eq!(
            read_record(&saved.run_id).unwrap().inspection_started_at,
            None
        );

        // The rerun, on a later build, after midnight.
        let _clock = camerata_test_env::EnvGuard::set(TEST_CLOCK_ENV, "2026-12-05T00:00:30Z");
        let done = rerun(&saved).await;
        done.result.expect("the rerun writes its package");

        let mut manifest_dates = 0;
        let mut marked = 0;
        for (name, text) in package_texts(&done.export) {
            assert!(
                !text.contains("5 December 2026"),
                "{name} names the day of the rerun"
            );
            if name.ends_with(camerata_api_types::package_paths::MANIFEST_JSON) {
                let v: Value = serde_json::from_str(&text).unwrap();
                let date = v["inspection"]["inspection_date"]
                    .as_str()
                    .unwrap_or_default();
                assert!(date.starts_with("2026-12-04 "), "{name}: {date}");
                manifest_dates += 1;
            }
            if text.contains("prepared for Example Client Ltd on 4 December 2026") {
                marked += 1;
            }
        }
        assert_eq!(manifest_dates, 1, "the package carries its manifest");
        assert!(marked > 0, "the workbook carries the marking line");
        let record = read_record(&saved.run_id).unwrap();
        assert_eq!(
            record.inspection_started_at.as_deref(),
            Some("2026-12-04T23:59:30Z"),
            "the date the saved report states, saved with the run"
        );
    })
}
