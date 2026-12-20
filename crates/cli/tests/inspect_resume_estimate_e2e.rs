#![allow(clippy::unwrap_used)]
//! The resume estimate and the spend a resume counts (#576), through the real
//! `camerata inspect --resume` code with a stand-in model (no network, no spend).
//!
//! * A run whose first attempt stored no model call is priced from its own pre-flight figure,
//!   never "up to $0.00", and a resume with only the export left still says $0.00.
//! * The agent finder's stored pieces are counted on their own line, and "already spent" holds
//!   what they cost, so the spend limit sees the whole run.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use camerata::inspect_cmd::finder::FinderArgs;
use camerata::inspect_cmd::{
    resume_inspect, run_inspect_pipeline_with, InspectArgs, InspectError, Seams,
};
use camerata_server::ai_audit::agent_finder::run::with_agent_override;
use camerata_server::ai_audit::agent_finder::{
    AgentRun, FinderChoice, FollowUp, PieceAgent, PieceLimits, Room, ScriptStep, ScriptedAgent,
    TurnUsage,
};
use camerata_server::llm::{LlmPort, LlmRequest, LlmResponse, ProjectBackend};
use serde_json::{json, Value};

/// The stand-in model. While `down` is set every request fails like an unreachable provider,
/// the rule fit judge's included; otherwise it answers each stage with its stand-in reply.
struct Model {
    down: AtomicBool,
    /// Requests that reached the model, failed or answered.
    calls: AtomicUsize,
}

impl Model {
    fn new(down: bool) -> Self {
        Self {
            down: AtomicBool::new(down),
            calls: AtomicUsize::new(0),
        }
    }
}

#[async_trait]
impl LlmPort for Model {
    async fn complete(&self, req: LlmRequest) -> anyhow::Result<LlmResponse> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if self.down.load(Ordering::SeqCst) {
            return Err(anyhow::Error::new(
                camerata_server::failure::LlmCallFailure::new(
                    camerata_server::failure::FailureClass::Transport,
                    "Anthropic API HTTP 529: overloaded",
                ),
            ));
        }
        if let Some(reply) = camerata_server::rule_fit::judge::stand_in_response(&req) {
            return Ok(reply);
        }
        Ok(LlmResponse {
            reported_model: None,
            cli_cost_usd: None,
            elapsed_ms: None,
            text: camerata_server::ai_audit::group_review::stand_in_reply(
                req.system.as_deref(),
                &req.prompt,
            )
            .unwrap_or_else(|| {
                r#"{"findings":[],"proposed_rules":[],"needs_files":[],"verdicts":[],"fixes":[],"recommendations":[]}"#
                    .to_string()
            }),
            model: req.model.clone(),
            backend: "api".to_string(),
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
        let r = self.complete(req).await?;
        on_delta(&r.text);
        Ok(r)
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// What one finder piece costs in these tests.
const PIECE_USD: f64 = 0.05;

/// A stand-in finder agent: it reads every file of its piece and answers every rule on its
/// checklist `clean` at the first line of the first file, finding no problem. Each piece is
/// billed [`PIECE_USD`].
struct CleanReader {
    pieces: Arc<AtomicUsize>,
}

impl CleanReader {
    fn script(room: &Room) -> Vec<ScriptStep> {
        let counts = room.piece_line_counts();
        let mut steps: Vec<ScriptStep> = counts
            .iter()
            .map(|(p, n)| ScriptStep::Read {
                path: p.clone(),
                first_line: 1,
                count: *n,
            })
            .collect();
        let first = counts.first().map(|(p, _)| p.clone()).unwrap_or_default();
        let checklist = room
            .read("_camerata/checklist.md", 1, 100_000)
            .map(|r| r.text)
            .unwrap_or_default();
        let answers: Vec<Value> = checklist
            .lines()
            .filter_map(|l| l.split_once('\t').map(|(_, rest)| rest))
            .filter_map(|l| l.strip_prefix("## "))
            .filter_map(|l| l.split_once(": ").map(|(id, _)| id.to_string()))
            .map(
                |id| json!({"rule": id, "answer": "clean", "places": [{"path": first, "line": 1}]}),
            )
            .collect();
        let out = |file: &str, text: String| ScriptStep::Write {
            path: format!("_camerata/out/{file}"),
            text,
        };
        steps.push(out("problems-1.json", "[]".to_string()));
        steps.push(out(
            "checklist.json",
            json!({"citations": [], "answers": answers}).to_string(),
        ));
        steps.push(out("card.md", "It reads its input once.".to_string()));
        steps.push(out("unread.json", "[]".to_string()));
        steps
    }
}

#[async_trait]
impl PieceAgent for CleanReader {
    async fn run(
        &self,
        room: &Room,
        brief: &str,
        limits: &PieceLimits,
    ) -> anyhow::Result<AgentRun> {
        self.pieces.fetch_add(1, Ordering::SeqCst);
        ScriptedAgent::new(Self::script(room))
            .with_usage(TurnUsage {
                input_tokens: 5_000,
                output_tokens: 500,
                cache_read_input_tokens: 0,
                cache_creation_input_tokens: 0,
                cost_usd: Some(PIECE_USD),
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

fn typst_available(test: &str) -> bool {
    camerata_test_env::typst_on_path_for(test)
}

/// The synthetic fixture repo, committed at a fixed time.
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
    let g = |args: &[&str]| {
        let out = camerata_test_env::offline_command("git")
            .args(camerata_server::test_git::DETERMINISTIC_GIT)
            .current_dir(dest)
            .args(args)
            .env("GIT_AUTHOR_DATE", "2026-01-01T00:00:00Z")
            .env("GIT_COMMITTER_DATE", "2026-01-01T00:00:00Z")
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}");
    };
    g(&["init", "-q", "-b", "main"]);
    g(&["config", "user.email", "resume-estimate-e2e@camerata.local"]);
    g(&["config", "user.name", "Resume Estimate E2E"]);
    g(&["add", "."]);
    g(&["commit", "-q", "-m", "fixture"]);
}

fn args(repo: &Path, export: &Path, finder: FinderChoice) -> InspectArgs {
    InspectArgs {
        repo: repo.to_path_buf(),
        also_repos: Vec::new(),
        repo_names: vec!["acme/one".to_string()],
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
        efficiency: vec![
            "warm_schedule=off".to_string(),
            "terse_output=off".to_string(),
        ],
        client: "Example Client Ltd".to_string(),
        client_engagement: true,
        run_client_tooling: false,
        consensus: false,
        finder: FinderArgs {
            finder,
            ..FinderArgs::default()
        },
        exclude: Vec::new(),
    }
}

/// The state folder, the switches that keep the run off the network and its waits instant.
struct Env {
    _state: tempfile::TempDir,
    _guards: Vec<camerata_test_env::EnvGuard>,
    _span: camerata_server::run_health::OutageSpanGuard,
}

fn env() -> Env {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| std::mem::forget(camerata_server::network_wait::InstantWaits::install()));
    let state = tempfile::tempdir().unwrap();
    let guards = vec![
        camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", state.path()),
        camerata_test_env::EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1"),
        camerata_test_env::EnvGuard::set(camerata_server::scan_tools::DISABLE_SEMGREP_ENV_VAR, "1"),
    ];
    Env {
        _state: state,
        _guards: guards,
        _span: camerata_server::run_health::OutageSpanGuard::set(std::time::Duration::ZERO),
    }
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

/// Rewrite the run's kept plan as a run started before #891 kept it: no figures for the stages
/// after the finder. Such a run's resume cannot price them.
fn keep_a_plan_from_before_the_later_stages_were_priced(run_id: &str) {
    let path = camerata_server::run_store::runs_dir()
        .join(run_id)
        .join(camerata_server::cost_checkpoint::PREFLIGHT_PLAN_FILE);
    let mut plan: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let kept = plan.as_object_mut().expect("the plan is an object");
    assert!(
        kept.remove("later_stages").is_some(),
        "this build's plan prices the later stages: {path:?}"
    );
    kept.insert("later_stages_usd".to_string(), json!(0.0));
    kept.insert("assumed_problems".to_string(), Value::Null);
    std::fs::write(&path, serde_json::to_string(&plan).unwrap()).unwrap();
}

fn the_run_id(err: &InspectError) -> String {
    match err {
        InspectError::IncompleteRun(run) => run.run_id.clone().expect("the run was saved"),
        other => panic!("expected an incomplete, saved run, got {other}"),
    }
}

fn saved_record(run_id: &str) -> Value {
    let path = camerata_server::run_store::runs_dir()
        .join(run_id)
        .join("run.json");
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

/// Rewrite the saved record of `run_id`.
fn patch_saved_run(run_id: &str, patch: impl FnOnce(&mut Value)) {
    let path = camerata_server::run_store::runs_dir()
        .join(run_id)
        .join("run.json");
    let mut value: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    patch(&mut value);
    std::fs::write(&path, serde_json::to_vec_pretty(&value).unwrap()).unwrap();
}

/// Resume `run_id` with `model`, under `max_cost_usd`; the text the resume printed before any
/// model call, and the outcome.
async fn resume_text(
    model: &Model,
    run_id: &str,
    export: &Path,
    max_cost_usd: Option<f64>,
) -> (String, Result<(), InspectError>) {
    let sink: &'static Mutex<Vec<String>> = Box::leak(Box::new(Mutex::new(Vec::new())));
    let result = resume_inspect(
        run_id,
        &[],
        Some(export.to_path_buf()),
        max_cost_usd,
        true,
        &camerata_server::credentials::MemoryCredentialStore::new(),
        Seams {
            resume: None,
            llm: Some(model),
            preflight_sink: Box::leak(Box::new(move |text: &str| {
                sink.lock().unwrap().push(text.to_string());
            })),
            tools: None,
        },
    )
    .await
    .map(|_| ());
    let text = sink.lock().unwrap().join("");
    (text, result)
}

/// The line of `text` that starts with `prefix` (after its indent).
fn line<'a>(text: &'a str, prefix: &str) -> &'a str {
    text.lines()
        .map(str::trim_start)
        .find(|l| l.starts_with(prefix))
        .unwrap_or_else(|| panic!("no line starting {prefix:?} in:\n{text}"))
}

/// The issue's run: the provider refused every call of the first attempt, so nothing was stored.
/// The resume prices what remains from the run's own pre-flight figure (the figure `--plan-only`
/// prints for these stages), never "up to $0.00".
#[test]
#[serial_test::serial(process_env)]
fn a_resume_with_no_stored_call_is_priced_from_the_preflight_never_zero() {
    if !typst_available("a_resume_with_no_stored_call_is_priced_from_the_preflight") {
        return;
    }
    on_a_big_stack(async {
        let _env = env();
        let repo = tempfile::tempdir().unwrap();
        stage_fixture(repo.path());
        let out = tempfile::tempdir().unwrap();
        let export = out.path().join("inspect.zip");
        let model = Model::new(true);
        let err = run_inspect_pipeline_with(
            args(repo.path(), &export, FinderChoice::Engine),
            true,
            &camerata_server::credentials::MemoryCredentialStore::new(),
            Seams {
                resume: None,
                llm: Some(&model),
                preflight_sink: &|_| {},
                tools: None,
            },
        )
        .await
        .expect_err("a run whose every call failed is not exported");
        let run_id = the_run_id(&err);
        assert!(
            model.calls.load(Ordering::SeqCst) > 0,
            "the model was asked"
        );
        let preflight = saved_record(&run_id)["estimate_usd"]
            .as_f64()
            .expect("the command line records its pre-flight estimate");
        assert!(preflight > 0.0, "{preflight}");

        // The provider is still down: only the text printed before the first call matters here.
        let (text, _) = resume_text(&model, &run_id, &export, None).await;
        let estimate = line(&text, "estimated cost of the remaining work:");
        assert!(
            !estimate.contains("up to $0.00") && !estimate.contains("$0.0000 average"),
            "a resume with every AI stage left is never priced at nothing:\n{text}"
        );
        assert!(
            estimate.contains(&format!("up to ${preflight:.2}")),
            "{text}"
        );
        assert!(
            estimate.contains(&format!("${preflight:.2}")),
            "the figure is the run's own pre-flight one, ${preflight:.2}:\n{text}"
        );
        assert!(
            estimate.contains("projected") && estimate.contains("API prices"),
            "the figure says it is a projection at API prices:\n{text}"
        );
        assert!(!text.contains('\u{2014}'), "{text}");
    });
}

/// With only the export left, nothing a model does remains: the figure is $0.00.
#[test]
#[serial_test::serial(process_env)]
fn a_resume_with_only_the_export_left_is_priced_at_nothing() {
    if !typst_available("a_resume_with_only_the_export_left_is_priced_at_nothing") {
        return;
    }
    on_a_big_stack(async {
        let _env = env();
        let repo = tempfile::tempdir().unwrap();
        stage_fixture(repo.path());
        let out = tempfile::tempdir().unwrap();
        let export = out.path().join("inspect.zip");
        let model = Model::new(true);
        let err = run_inspect_pipeline_with(
            args(repo.path(), &export, FinderChoice::Engine),
            true,
            &camerata_server::credentials::MemoryCredentialStore::new(),
            Seams {
                resume: None,
                llm: Some(&model),
                preflight_sink: &|_| {},
                tools: None,
            },
        )
        .await
        .expect_err("a run whose every call failed is not exported");
        let run_id = the_run_id(&err);
        // Every part but the export is done (the export failed, say, on a full disk).
        patch_saved_run(&run_id, |v| {
            for part in v["plan"].as_array_mut().unwrap() {
                let export = part["kind"] == "export";
                part["status"] = json!(if export { "failed" } else { "done" });
            }
        });
        let (text, _) = resume_text(&model, &run_id, &export, None).await;
        let estimate = line(&text, "estimated cost of the remaining work:");
        assert!(estimate.contains("up to $0.00"), "{text}");
    });
}

/// The agent finder's pieces are kept in its own checkpoint, not with the other stored calls. A
/// resume counts them on a line of their own, and "already spent" holds what they cost, so the
/// spend limit counts the whole run.
#[test]
#[serial_test::serial(process_env)]
fn a_resume_counts_the_finders_stored_pieces_and_what_they_cost() {
    if !typst_available("a_resume_counts_the_finders_stored_pieces") {
        return;
    }
    on_a_big_stack(async {
        let _env = env();
        let repo = tempfile::tempdir().unwrap();
        stage_fixture(repo.path());
        let out = tempfile::tempdir().unwrap();
        let export = out.path().join("inspect.zip");
        // The finder runs and is paid for; every later model call fails.
        let pieces = Arc::new(AtomicUsize::new(0));
        let agent: Arc<dyn PieceAgent> = Arc::new(CleanReader {
            pieces: pieces.clone(),
        });
        let model = Model::new(true);
        let err = with_agent_override(
            agent.clone(),
            Box::pin(run_inspect_pipeline_with(
                args(repo.path(), &export, FinderChoice::Agent),
                true,
                &camerata_server::credentials::MemoryCredentialStore::new(),
                Seams {
                    resume: None,
                    llm: Some(&model),
                    preflight_sink: &|_| {},
                    tools: None,
                },
            )),
        )
        .await
        .expect_err("a run whose group review failed is not exported");
        let run_id = the_run_id(&err);
        let paid = pieces.load(Ordering::SeqCst);
        assert!(paid > 0, "the finder ran");
        let finder_usd = paid as f64 * PIECE_USD;

        let (text, _) = with_agent_override(
            agent,
            Box::pin(resume_text(&model, &run_id, &export, Some(100.0))),
        )
        .await;
        // The pieces are counted apart from the other calls.
        let finder = line(&text, "finder:");
        assert!(
            finder.contains(&format!("{paid} piece(s) stored")),
            "the stored pieces are counted:\n{text}"
        );
        // "Already spent" holds the pieces.
        let estimate = line(&text, "estimated cost of the remaining work:");
        assert!(
            !estimate.contains("less the $0.00 already spent"),
            "the finder's pieces were paid for:\n{text}"
        );
        assert!(
            !estimate.contains("up to $0.00"),
            "the group review and the fix text are left to do:\n{text}"
        );
        let stored = line(&text, "the stored calls cost");
        assert!(
            stored.contains(&format!("${finder_usd:.2}")),
            "the stored figure holds the {paid} piece(s):\n{text}"
        );
        // The limit counts them before any call.
        assert!(
            text.contains(&format!("${finder_usd:.2} is already spent")),
            "the limit counts the stored pieces:\n{text}"
        );
    });
}

/// The product owner's ruling on #576: under a spend limit, a resume whose estimate nothing can
/// price says so in plain words ("Estimate not known. The run stops if it reaches your spend
/// limit."), and the run-time spend guard then stops it at that limit. The first attempt stored
/// the finder's pieces and no other call, and its plan is one kept before the pre-flight priced
/// the stages after the finder (#891), so nothing prices the group review and the fix text.
#[test]
#[serial_test::serial(process_env)]
fn a_resume_whose_estimate_is_not_known_says_so_and_stops_at_the_spend_limit() {
    if !typst_available("a_resume_whose_estimate_is_not_known_stops_at_the_limit") {
        return;
    }
    on_a_big_stack(async {
        let _env = env();
        let repo = tempfile::tempdir().unwrap();
        stage_fixture(repo.path());
        let out = tempfile::tempdir().unwrap();
        let export = out.path().join("inspect.zip");
        let pieces = Arc::new(AtomicUsize::new(0));
        let agent: Arc<dyn PieceAgent> = Arc::new(CleanReader {
            pieces: pieces.clone(),
        });
        let model = Model::new(true);
        let err = with_agent_override(
            agent.clone(),
            Box::pin(run_inspect_pipeline_with(
                args(repo.path(), &export, FinderChoice::Agent),
                true,
                &camerata_server::credentials::MemoryCredentialStore::new(),
                Seams {
                    resume: None,
                    llm: Some(&model),
                    preflight_sink: &|_| {},
                    tools: None,
                },
            )),
        )
        .await
        .expect_err("a run whose group review failed is not exported");
        let run_id = the_run_id(&err);
        let stored_usd = pieces.load(Ordering::SeqCst) as f64 * PIECE_USD;
        assert!(stored_usd > 0.0, "the finder ran");
        keep_a_plan_from_before_the_later_stages_were_priced(&run_id);

        // The provider is back, each call billed $0.01. The limit leaves one call's worth for
        // what remains: the guard admits the first call and nothing once it is spent.
        model.down.store(false, Ordering::SeqCst);
        let before = model.calls.load(Ordering::SeqCst);
        let limit = stored_usd + 0.01;
        let (text, result) = with_agent_override(
            agent,
            Box::pin(resume_text(&model, &run_id, &export, Some(limit))),
        )
        .await;
        assert!(
            line(&text, "estimated cost of the remaining work:").contains("not known"),
            "nothing prices the stages left:\n{text}"
        );
        assert!(
            text.contains("Estimate not known. The run stops if it reaches your spend limit."),
            "the pre-flight says the limit is what holds the spend:\n{text}"
        );
        assert!(!text.contains('\u{2014}'), "{text}");

        // The guard held the limit: the run stopped there, incomplete, one call past it at most.
        let err = result.expect_err("the spend limit stops the resume before the work is done");
        assert!(
            matches!(err, InspectError::IncompleteRun(_)),
            "the run is saved as incomplete: {err}"
        );
        let reasons = saved_record(&run_id)["incomplete_reasons"].to_string();
        assert!(
            reasons.contains("the spend limit stopped the run"),
            "the spend limit is named as the stop: {reasons}"
        );
        let sent = model.calls.load(Ordering::SeqCst) - before;
        assert!(
            stored_usd + sent as f64 * 0.01 <= limit + 0.01 + 1e-9,
            "{sent} call(s) sent past a limit of ${limit:.3} with ${stored_usd:.2} stored"
        );
    });
}
