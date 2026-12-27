//! #635: a fresh inspection started from the app runs under the cost checkpoint's pre-flight plan,
//! the same plan the command line sets on a new run, built by the same function.
//!
//! The inspection goes through `POST /api/onboard/audit/start`, as the scan screen's Start sends
//! it, on the synthetic three-piece repository of [`crate::cockpit_stop_resume_tests`]. Its finder
//! runs on that module's scripted stand-in agent, built by a test factory that also reads the
//! run's own shared meter, so the test sees the plan the run's projection actually uses. The fake
//! `claude` plays the stages after the finder. No live or paid model call.

use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::http::{header, Request};
use tower::ServiceExt;

use super::*;
use crate::ai_audit::agent_finder::run::{with_agent_factory_override, AgentFactoryOverride};
use crate::ai_audit::agent_finder::PieceAgent;
use crate::ai_audit::UsageMeter;
use crate::cockpit_resume_tests::{body_json, finished};
use crate::cockpit_stop_resume_tests::{on_runtime_workers, request, rig};
use crate::cost_checkpoint::CheckpointPlan;

/// What the run's meter carried when the finder started: the plan, and the two controls the plan
/// is built from (the forced piece count and the finder model).
#[derive(Debug, Clone)]
struct Seen {
    plan: Option<CheckpointPlan>,
    /// The run's controls: the later stages of the plan are priced from the models they name.
    controls: crate::cost_cap::RunControls,
    force_pieces: Option<usize>,
    finder_model: String,
}

/// A fresh start from the app: the run's projection starts from the pre-flight plan of its three
/// pieces, equal to the plan the command line's producer builds from the same repository and
/// controls. Before #635 the app's run carried no plan, so a projection before the first piece
/// priced nothing.
#[test]
#[serial_test::serial(process_env)]
fn a_fresh_app_inspection_runs_under_the_preflight_checkpoint_plan() {
    on_runtime_workers(async {
        if !camerata_test_env::python3_on_path_for(
            "a_fresh_app_inspection_runs_under_the_preflight_checkpoint_plan",
        ) {
            return;
        }
        let rig = rig();
        let seen: Arc<Mutex<Vec<Seen>>> = Arc::default();
        let slot = seen.clone();
        let agent = rig.agent.clone();
        let factory: AgentFactoryOverride = Arc::new(move |meter: Arc<UsageMeter>| {
            let controls = meter.controls();
            slot.lock().unwrap().push(Seen {
                plan: controls.checkpoint.plan.clone(),
                controls: controls.clone(),
                force_pieces: controls.finder_force_pieces,
                finder_model: crate::ai_audit::agent_finder::finder_model_for(controls),
            });
            Arc::new(agent.clone()) as Arc<dyn PieceAgent>
        });

        let resp = with_agent_factory_override(
            factory,
            crate::router(rig.state.clone()).oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/onboard/audit/start")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        serde_json::to_string(&request(Some(100.0))).unwrap(),
                    ))
                    .unwrap(),
            ),
        )
        .await
        .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body = body_json(resp).await;
        let job_id = body["job_id"].as_str().expect("a job id").to_string();
        let job = finished(&rig.state, &job_id).await;
        assert_eq!(job.status, "done", "{:?}", job.message);
        assert_eq!(
            rig.agent.seen(),
            vec!["alpha", "beta", "gamma", "joints"],
            "the whole inspection ran"
        );

        let seen = seen.lock().unwrap().clone();
        let first = seen.first().expect("the run's finder started");

        // The command line's producer, on the facts the command line gathers for the same
        // repository, rules and controls.
        let repo = rig
            .state
            .settings
            .repo_path("acme/three")
            .expect("the rig sets the folder");
        let sources = vec![("acme/three".to_string(), std::path::PathBuf::from(repo))];
        let selected = vec![crate::onboard::SelectedRule {
            id: "unchecked-input".to_string(),
            directive: "Every input must be checked before it is used.".to_string(),
            repos: Vec::new(),
        }];
        let facts = crate::preflight::gather_scan_facts(
            &sources,
            &selected,
            None,
            &crate::onboard::scope::ScanScope::default(),
        )
        .await;
        // The models the job resolves from the project, on its backend, as the job prices them.
        let project = rig.state.projects.active().expect("the rig's project");
        let model =
            crate::project_step_model_or(Some(&project), crate::project::StepKind::Audit, None);
        let calibration_model = crate::project_step_model_or(
            Some(&project),
            crate::project::StepKind::Calibration,
            None,
        );
        let calls = crate::preflight::NewRunCalls {
            backend: project.backend,
            batch: false,
            model: Some(&model),
            calibration_model: Some(&calibration_model),
            incremental: false,
            stage_efforts: camerata_api_types::limits::StageEfforts::default(),
        };
        let inputs = crate::preflight::new_run_inputs(&first.controls, &facts, &selected, &calls);
        let expected = crate::preflight::wording::agent_finder_checkpoint_plan(
            &inputs,
            first.force_pieces,
            &first.finder_model,
        )
        .expect("three pieces are planned");
        assert!(
            expected.later_stages_usd > 0.0 && !expected.later_stages.is_empty(),
            "the stages after the finder are in the plan (#891): {expected:?}"
        );
        assert_eq!(expected.pieces, 3, "{expected:?}");

        for s in &seen {
            let plan = s
                .plan
                .as_ref()
                .expect("the app's run carries the pre-flight checkpoint plan");
            assert_eq!(plan, &expected, "the app's plan is the command line's");
        }
    });
}

/// What the plan changes in a run: a fresh app inspection whose limit is under the pre-flight
/// projection (three pieces at about $3.87, the joints and two checks, about $14.11, against $5)
/// pauses before its first piece, as the same run on the command line does. Started as a rescan is,
/// with no start spend checks, so the run's own checkpoint is what stops it. Before #635 the app's
/// run projected nothing before its first piece, so the first piece ran and was paid for.
#[test]
#[serial_test::serial(process_env)]
fn a_fresh_app_inspection_under_its_projection_pauses_before_the_first_piece() {
    on_runtime_workers(async {
        if !camerata_test_env::python3_on_path_for(
            "a_fresh_app_inspection_under_its_projection_pauses_before_the_first_piece",
        ) {
            return;
        }
        let rig = rig();
        let job_id = crate::ai_audit::agent_finder::run::with_agent_override(
            Arc::new(rig.agent.clone()) as Arc<dyn PieceAgent>,
            start_audit_job(&rig.state, request(Some(5.0)), AuditJobOptions::default()),
        )
        .await;
        let job = finished(&rig.state, &job_id).await;
        assert_eq!(job.status, "done", "{:?}", job.message);
        assert!(
            rig.agent.seen().is_empty(),
            "no piece is sent under the projection: {:?}",
            rig.agent.seen()
        );
        let pause = job
            .cost_checkpoint
            .clone()
            .expect("the job shows the checkpoint");
        assert!(pause.stopped, "{pause:?}");
        assert_eq!((pause.pieces_done, pause.pieces_left), (0, 3), "{pause:?}");
        assert!(pause.projected_usd > 5.0, "{pause:?}");
    });
}

/// Two made-up repositories of a few hundred lines each, in a folder of their own.
fn two_repos() -> (tempfile::TempDir, Vec<(String, std::path::PathBuf)>) {
    let root = tempfile::tempdir().unwrap();
    let mut sources = Vec::new();
    for (name, units) in [
        ("acme/api", ["routes", "store"]),
        ("acme/web", ["pages", "forms"]),
    ] {
        let dir = root.path().join(name.replace('/', "-"));
        for unit in units {
            let folder = dir.join(unit);
            std::fs::create_dir_all(&folder).unwrap();
            let text: String = (1..=300)
                .map(|i| format!("pub fn {unit}_item_{i:04}() -> u64 {{ {i} * 3 + 1 }}\n"))
                .collect();
            std::fs::write(folder.join("lib.rs"), text).unwrap();
        }
        sources.push((name.to_string(), dir));
    }
    (root, sources)
}

fn agent_controls(force_pieces: Option<usize>) -> crate::cost_cap::RunControls {
    crate::cost_cap::RunControls {
        finder: crate::ai_audit::agent_finder::FinderChoice::Agent,
        finder_force_pieces: force_pieces,
        max_cost_usd: Some(25.0),
        ..crate::cost_cap::RunControls::default()
    }
}

/// How a test run calls its models: the API backend in real time, the default models and efforts.
fn calls() -> crate::preflight::NewRunCalls<'static> {
    crate::preflight::NewRunCalls {
        backend: crate::llm::ProjectBackend::Api,
        batch: false,
        model: None,
        calibration_model: None,
        incremental: false,
        stage_efforts: camerata_api_types::limits::StageEfforts::default(),
    }
}

fn rules() -> Vec<crate::onboard::SelectedRule> {
    vec![crate::onboard::SelectedRule {
        id: "unchecked-input".to_string(),
        directive: "Every input must be checked before it is used.".to_string(),
        repos: Vec::new(),
    }]
}

/// The command line and the app build one plan for the same inputs: the app's fresh start
/// (`new_run_checkpoint_plan`, which gathers its own facts) and the command line's
/// (`checkpoint_plan_for_run` on the facts `camerata inspect` gathers) agree for every repository
/// and every forced piece count, with the forced count honoured.
#[tokio::test]
async fn the_command_line_and_the_app_build_one_plan_for_the_same_inputs() {
    let (_root, sources) = two_repos();
    let selected = rules();
    let mut pieces = Vec::new();
    for force_pieces in [None, Some(2)] {
        let controls = agent_controls(force_pieces);
        let app = crate::preflight::new_run_checkpoint_plan(
            &controls,
            &sources,
            &selected,
            None,
            &calls(),
        )
        .await
        .expect("both repositories can be read");
        let facts =
            crate::preflight::gather_scan_facts(&sources, &selected, None, &controls.scope).await;
        let cli = crate::preflight::checkpoint_plan_for_run(
            &controls,
            &crate::preflight::new_run_inputs(&controls, &facts, &selected, &calls()),
        )
        .expect("both repositories can be read");
        let app = app.expect("the agent finder plans its pieces");
        assert_eq!(Some(&app), cli.as_ref(), "force_pieces {force_pieces:?}");
        assert!(app.per_piece_usd > 0.0, "{app:?}");
        if let Some(n) = force_pieces {
            assert_eq!(app.pieces, 2 * n, "{app:?}");
        }
        pieces.push(app.pieces);
    }
    assert_ne!(
        pieces[0], pieces[1],
        "the forced piece count reaches the plan"
    );
    // The engine finder has no plan on either path, and the app reads nothing for one.
    let engine = crate::cost_cap::RunControls {
        finder: crate::ai_audit::agent_finder::FinderChoice::Engine,
        ..agent_controls(None)
    };
    let gone = vec![("acme/gone".to_string(), _root.path().join("not-here"))];
    assert_eq!(
        crate::preflight::new_run_checkpoint_plan(&engine, &gone, &selected, None, &calls()).await,
        Ok(None)
    );
}

/// Fail closed: a fresh app run whose plan cannot be built (a repository folder that is gone by
/// the time the job reads it) does not start, with a sentence that names the repository and why.
/// The command line's producer refuses the same input.
#[tokio::test]
async fn a_plan_that_cannot_be_built_refuses_the_start() {
    let (root, mut sources) = two_repos();
    sources.push(("acme/gone".to_string(), root.path().join("not-here")));
    let selected = rules();
    let controls = agent_controls(None);
    let why =
        crate::preflight::new_run_checkpoint_plan(&controls, &sources, &selected, None, &calls())
            .await
            .expect_err("a repository that cannot be read refuses the start");
    assert!(why.starts_with("This inspection did not start: "), "{why}");
    assert!(why.contains("acme/gone could not be read"), "{why}");
    assert!(why.contains("no model was called"), "{why}");
    assert!(!why.contains('\u{2014}'), "{why}");
    let facts =
        crate::preflight::gather_scan_facts(&sources, &selected, None, &controls.scope).await;
    assert!(crate::preflight::checkpoint_plan_for_run(
        &controls,
        &crate::preflight::new_run_inputs(&controls, &facts, &selected, &calls())
    )
    .is_err());
}

/// A current-thread runtime, unlike [`crate::cockpit_stop_resume_tests::on_runtime_workers`]: a
/// task the future spawns is not polled until the future itself waits, so a test can change the
/// disk between a job's spawn and the job's first step. The job then runs on the same thread as
/// the test's own future, a shape production never has, so this one keeps its larger stack.
fn on_one_thread_with_a_big_stack<F: std::future::Future<Output = ()> + 'static>(
    fut: impl FnOnce() -> F + Send + 'static,
) {
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(move || {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap()
                .block_on(fut());
        })
        .unwrap()
        .join()
        .unwrap();
}

/// Fail closed at job level (#635): a fresh app run whose plan cannot be built fails the job
/// with the plain sentence, before the run is saved or any model is called. The repository folder
/// passes the start checks and is removed after the job is spawned but before its first step runs
/// (the job runs on a current-thread runtime, so it is not polled until the test waits), which is
/// the only way left for the job's plan to fail once the start checks have read the folders.
#[test]
#[serial_test::serial(process_env)]
fn a_job_whose_plan_cannot_be_built_fails_before_anything_is_saved_or_called() {
    on_one_thread_with_a_big_stack(|| async {
        if !camerata_test_env::python3_on_path_for(
            "a_job_whose_plan_cannot_be_built_fails_before_anything_is_saved_or_called",
        ) {
            return;
        }
        let rig = rig();
        let repo = std::path::PathBuf::from(
            rig.state
                .settings
                .repo_path("acme/three")
                .expect("the rig sets the folder"),
        );
        let job_id = crate::ai_audit::agent_finder::run::with_agent_override(
            Arc::new(rig.agent.clone()) as Arc<dyn PieceAgent>,
            start_audit_job(&rig.state, request(Some(100.0)), AuditJobOptions::default()),
        )
        .await;
        // Nothing has awaited since the job was spawned, so its body has not run yet.
        std::fs::remove_dir_all(&repo).expect("the rig's repository folder is removed");
        let job = finished(&rig.state, &job_id).await;
        assert_eq!(job.status, "failed", "{:?}", job.message);
        let message = job.message.clone().unwrap_or_default();
        assert!(
            message.starts_with("This inspection did not start: "),
            "{message}"
        );
        assert!(message.contains("acme/three"), "{message}");
        assert!(
            rig.agent.seen().is_empty(),
            "no piece is sent: {:?}",
            rig.agent.seen()
        );
        let runs = crate::run_store::runs_dir();
        let saved: Vec<_> = std::fs::read_dir(&runs)
            .map(|entries| entries.filter_map(Result::ok).map(|e| e.path()).collect())
            .unwrap_or_default();
        assert!(saved.is_empty(), "nothing was saved: {saved:?}");
    });
}

/// `POST /api/onboard/plan` for `req` on the active project: the pre-flight's projected figure.
async fn plan_route_projection(state: &AppState, req: &AuditReq) -> f64 {
    let resp = crate::router(state.clone())
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/onboard/plan")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(serde_json::to_string(req).unwrap()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let body = body_json(resp).await;
    assert_eq!(body["ok"], true, "{body}");
    body["plan"]["projected_usd"]
        .as_f64()
        .unwrap_or_else(|| panic!("the pre-flight projects the run: {body}"))
}

/// The one run the state folder holds.
fn the_saved_run() -> crate::run_store::RunRecord {
    let runs: Vec<String> = std::fs::read_dir(crate::run_store::runs_dir())
        .expect("the job saved a run")
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(runs.len(), 1, "{runs:?}");
    crate::run_store::read_record(&runs[0]).unwrap()
}

/// #852: a fresh app inspection (the agent finder) saves its pre-flight estimate with its run, the
/// figure the pre-flight showed for the same request, built by the same function from the same
/// inputs as the command line's. Before #852 the app saved no estimate (`estimate_usd: None`), so a
/// resume of an app run that stopped early priced its unfinished stages at nothing.
#[test]
#[serial_test::serial(process_env)]
fn a_fresh_app_inspection_saves_its_preflight_estimate_with_the_run() {
    on_runtime_workers(async {
        if !camerata_test_env::python3_on_path_for(
            "a_fresh_app_inspection_saves_its_preflight_estimate_with_the_run",
        ) {
            return;
        }
        let rig = rig();
        let req = request(Some(100.0));
        let projected = plan_route_projection(&rig.state, &req).await;
        assert!(projected > 0.0, "{projected}");

        let resp = crate::ai_audit::agent_finder::run::with_agent_override(
            Arc::new(rig.agent.clone()) as Arc<dyn PieceAgent>,
            crate::router(rig.state.clone()).oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/onboard/audit/start")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(serde_json::to_string(&req).unwrap()))
                    .unwrap(),
            ),
        )
        .await
        .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let job_id = body_json(resp).await["job_id"]
            .as_str()
            .expect("a job id")
            .to_string();
        let job = finished(&rig.state, &job_id).await;
        assert_eq!(job.status, "done", "{:?}", job.message);

        let record = the_saved_run();
        assert_eq!(
            record.estimate_usd,
            Some(projected),
            "the run carries the pre-flight estimate"
        );
    });
}

/// #852 on the engine finder: its run saves the pre-flight estimate the same way.
#[test]
#[serial_test::serial(process_env)]
fn an_engine_finder_app_inspection_saves_its_preflight_estimate_with_the_run() {
    on_runtime_workers(async {
        if !camerata_test_env::python3_on_path_for(
            "an_engine_finder_app_inspection_saves_its_preflight_estimate_with_the_run",
        ) {
            return;
        }
        let rig = crate::cockpit_resume_tests::app_rig("down", false);
        let req = crate::cockpit_resume_tests::audit_request();
        let projected = plan_route_projection(&rig.state, &req).await;
        assert!(projected > 0.0, "{projected}");

        let job_id = start_audit_job(&rig.state, req, AuditJobOptions::default()).await;
        let job = finished(&rig.state, &job_id).await;
        assert_ne!(job.status, "running", "{:?}", job.message);

        let record = the_saved_run();
        assert_eq!(
            record.estimate_usd,
            Some(projected),
            "the run carries the pre-flight estimate"
        );
    });
}

/// #852 with the models the user picked: the saved estimate is priced on the request's own scan
/// and calibration models, the figure the pre-flight shows for that request, not the default
/// models' (found by cargo-mutants on `new_run_estimate`).
#[test]
#[serial_test::serial(process_env)]
fn an_app_inspection_on_picked_models_saves_the_estimate_for_those_models() {
    on_runtime_workers(async {
        if !camerata_test_env::python3_on_path_for(
            "an_app_inspection_on_picked_models_saves_the_estimate_for_those_models",
        ) {
            return;
        }
        let rig = crate::cockpit_resume_tests::app_rig("down", false);
        let default_projection =
            plan_route_projection(&rig.state, &crate::cockpit_resume_tests::audit_request()).await;
        let mut req = crate::cockpit_resume_tests::audit_request();
        req.model = Some("claude-haiku-5-5".to_string());
        req.calibration_model = Some("claude-haiku-5-5".to_string());
        let projected = plan_route_projection(&rig.state, &req).await;
        assert!(projected > 0.0, "{projected}");
        assert_ne!(
            projected, default_projection,
            "the picked models price differently from the defaults"
        );

        let job_id = start_audit_job(&rig.state, req, AuditJobOptions::default()).await;
        let job = finished(&rig.state, &job_id).await;
        assert_ne!(job.status, "running", "{:?}", job.message);

        let record = the_saved_run();
        assert_eq!(
            record.estimate_usd,
            Some(projected),
            "the run carries the pre-flight estimate for the picked models"
        );
    });
}

/// With the comparison of an app and its server on (#1776), the pieces write more and one more
/// call follows them: the estimate and the plan hold both. With it off they are as before.
#[tokio::test]
async fn the_comparison_of_app_and_server_is_in_the_estimate_and_in_the_plan() {
    let (_root, sources) = two_repos();
    let selected = rules();
    let price = |on: bool| {
        let controls = crate::cost_cap::RunControls {
            compare_app_and_server: on,
            ..agent_controls(None)
        };
        let (sources, selected) = (sources.clone(), selected.clone());
        async move {
            let priced =
                crate::preflight::new_run_preflight(&controls, &sources, &selected, None, &calls())
                    .await
                    .expect("both repositories can be read");
            (priced.plan.unwrap(), priced.estimate_usd.unwrap())
        }
    };
    // Nothing calls a server and nothing answers: there is nothing to compare and to pay.
    assert_eq!(price(false).await.1, price(true).await.1);
    let ends = [
        "app.get('/orders', (req, res) => res.json([]));\n",
        "export const orders = () => fetch('/orders');\n",
    ];
    for ((_, folder), text) in sources.iter().zip(ends) {
        std::fs::write(folder.join("orders.js"), text).unwrap();
    }
    let ((off, off_usd), (on, on_usd)) = (price(false).await, price(true).await);
    assert!(on.per_piece_usd > off.per_piece_usd, "longer answers");
    assert!(on.joints_usd > off.joints_usd, "one more call");
    let more = on.pieces as f64 * (on.per_piece_usd - off.per_piece_usd)
        + (on.joints_usd - off.joints_usd);
    assert!((on_usd - off_usd - more).abs() < 1e-6, "{on_usd} {off_usd}");
    assert_eq!(on.pieces, off.pieces);
}
