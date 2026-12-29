//! One made-up run of two repositories of different sizes, read from every place that says what it
//! will cost: the screen's estimate, the pre-flight's figure in the app, the command line's text,
//! the saved inspection offer and the resume plan. All of them read one number, and "at least"
//! where a part cannot be priced. No model is called.

use std::collections::HashMap;
use std::path::PathBuf;

use camerata_api_types::project::{ProjectBackend, CLONE_JUDGE_DEFAULT_MODEL};
use camerata_server::ai_audit::agent_finder::{finder_model_for, FinderChoice};
use camerata_server::ai_audit::ScanMode;
use camerata_server::cost_cap::RunControls;
use camerata_server::run_store::{ModelsRecord, NewRun, PartKind, PartStatus, RunOrigin, RunStore};
use camerata_ui_core::scan::inspection_run::RunFigure;
use serde_json::json;

const REPOS: [&str; 2] = ["acme/api", "acme/web"];
/// A plain rule and one the clone judge runs for.
const RULES: [&str; 2] = ["unchecked-input", "ARCH-SINGLE-SOURCE-LOGIC-1"];
const PRICED: &str = "claude-opus-5-5";

/// A repository with `files` source files, committed.
fn repo(files: usize) -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("a folder");
    for i in 0..files {
        std::fs::write(
            dir.path().join(format!("module_{i}.rs")),
            "pub fn handler(input: &str) -> String { input.to_string() }\n".repeat(60),
        )
        .expect("a source file");
    }
    for args in [
        vec!["init", "-q"],
        vec!["add", "."],
        vec![
            "-c",
            "user.name=a",
            "-c",
            "user.email=a@example.com",
            "commit",
            "-qm",
            "made up",
        ],
    ] {
        let done = camerata_test_env::offline_command("git")
            .args(camerata_server::test_git::DETERMINISTIC_GIT)
            .args(&args)
            .current_dir(dir.path())
            .status()
            .expect("git runs");
        assert!(done.success(), "git {args:?}");
    }
    dir
}

/// What each place says about the run.
struct Places {
    screen: String,
    screen_stages: String,
    pre_flight: RunFigure,
    /// The lowest spend limit the pre-flight accepts. The Engine finder's has none in real time,
    /// where it takes any.
    lowest_limit: Option<f64>,
    command_line: String,
    saved_offer_usd: f64,
    /// The sentence the offer says it in.
    saved_offer: String,
    resume_plan: String,
}

/// Read the run `controls` describes from every place, on the API backend, for two repositories of
/// 60 and 15 files. With `resumed`, the saved inspection has its finder done and its group review
/// failed, so the finder's stages are not counted again.
async fn places(controls: RunControls, resumed: bool) -> Places {
    places_on(ProjectBackend::Api, [60, 15], controls, resumed).await
}

/// [`places`] on a backend, for repositories of so many files.
async fn places_on(
    backend: ProjectBackend,
    files: [usize; 2],
    controls: RunControls,
    resumed: bool,
) -> Places {
    let mode = ScanMode::Parallel;
    places_of(backend, files, &RULES, controls, mode, resumed).await
}

/// [`places_on`] for these rules, and for the way the Engine finder calls the model.
async fn places_of(
    backend: ProjectBackend,
    files: [usize; 2],
    rules: &[&str],
    controls: RunControls,
    mode: ScanMode,
    resumed: bool,
) -> Places {
    let engine = controls.finder == FinderChoice::Engine;
    let mode_name = match mode {
        ScanMode::Batch => "batch",
        _ => "parallel",
    };
    let folders = files.map(repo);
    let sources: Vec<(String, PathBuf)> = REPOS
        .iter()
        .zip(&folders)
        .map(|(name, dir)| (name.to_string(), dir.path().to_path_buf()))
        .collect();
    let selected: Vec<camerata_server::onboard::SelectedRule> = rules
        .iter()
        .map(|id| camerata_server::onboard::SelectedRule {
            id: id.to_string(),
            directive: "Every input must be checked before it is used.".to_string(),
            repos: Vec::new(),
        })
        .collect();

    // The pre-flight: the app's panel reads its figure and the command line prints its text.
    let plan = camerata_server::run_plan::plan(camerata_server::run_plan::PlanInputs {
        sources: sources.clone(),
        selected: selected.clone(),
        corpus: None,
        corpus_load_failures: Vec::new(),
        controls: controls.clone(),
        backend,
        backend_resolution: match backend {
            ProjectBackend::Api => camerata_server::llm::BackendResolution::Api,
            ProjectBackend::Cli => camerata_server::llm::BackendResolution::Cli,
        },
        requested_mode: engine.then_some(mode),
        model: None,
        calibration_model: None,
        incremental: false,
        client_engagement: false,
        start_warnings: Vec::new(),
        stage_efforts: Default::default(),
    })
    .await
    .expect("the pre-flight");

    // The screen's estimate, from the sizes the server answers with.
    let facts =
        camerata_server::preflight::gather_scan_facts(&sources, &selected, None, &controls.scope)
            .await;
    let names: Vec<String> = REPOS.iter().map(|r| r.to_string()).collect();
    let sizes: Vec<super::audit_calls::RepoSizeView> = serde_json::from_value(
        serde_json::to_value(camerata_server::preflight::repo_sizes(
            &names,
            &facts,
            &[],
            Some(&finder_model_for(&controls)),
        ))
        .expect("the sizes serialize"),
    )
    .expect("the screen reads the sizes");
    let listed: Vec<serde_json::Value> = camerata_server::llm::models()
        .into_iter()
        .map(|m| {
            json!({
                "id": m.id, "label": m.id, "provider": "claude",
                "price_in": m.price_in, "price_out": m.price_out,
            })
        })
        .collect();
    let models: super::audit_calls::AuditModelsResp = serde_json::from_value(json!({
        "models": listed,
        "fix_model": controls.fix_model,
    }))
    .expect("the model list");
    let report: super::ScanReportView = serde_json::from_value(json!({
        "repos": REPOS, "files_scanned": 0, "findings": [], "proposed_rules": [], "gated": false,
    }))
    .expect("the report");
    let selection: HashMap<String, Vec<String>> = names
        .iter()
        .map(|r| (r.clone(), rules.iter().map(|id| id.to_string()).collect()))
        .collect();
    let sizes = Some(Some(sizes));
    let picked = rules.len() * REPOS.len();
    let screen = if engine {
        super::inspection_run::engine_estimate_block(
            &report,
            Some(&models),
            None,
            &sizes,
            &selection,
            picked,
            mode_name,
            backend,
            false,
            false,
        )
    } else {
        super::inspection_run::agent_estimate_block(
            &report,
            Some(&models),
            None,
            &sizes,
            &selection,
            picked,
            mode_name,
            backend,
            "the finder model",
        )
    };
    let screen_stages = match &screen.block {
        // The Engine finder's box names no figure for a stage.
        super::inspection_run::EstimateBlock::Engine { .. } => String::new(),
        super::inspection_run::EstimateBlock::Agent { text, .. } => text.stages.clone(),
        _ => panic!("the screen shows no figure: {}", screen.short),
    };

    // The saved inspection offer and its resume plan, over the plan the app's own start saves.
    let preflight = camerata_server::preflight::new_run_preflight(
        &controls,
        &sources,
        &selected,
        None,
        &camerata_server::preflight::NewRunCalls {
            backend,
            batch: mode == ScanMode::Batch,
            model: None,
            calibration_model: None,
            incremental: false,
            stage_efforts: Default::default(),
        },
    )
    .await
    .expect("the app's start");
    let pin = camerata_server::run_store::engine_pin::EnginePin::for_run(None, &controls);
    let backend_id = match backend {
        ProjectBackend::Api => "api",
        ProjectBackend::Cli => "cli",
    };
    let store = RunStore::create(NewRun {
        project_key: "one-figure".to_string(),
        repos: sources,
        models: ModelsRecord::from_picks(None, None, &controls, backend_id, mode_name),
        ai_scan_key: camerata_server::scan_cache::AiScanKey::new(PRICED, None, &[]),
        args: json!({ "repos": REPOS, "run_ai_review": true }),
        estimate_usd: preflight.estimate_usd,
        include_alternatives: false,
        origin: RunOrigin::Cockpit,
        restarted_from: None,
        project_id: None,
        pin,
        rules: None,
    })
    .expect("the run folder");
    let mut armed = controls.clone();
    armed.checkpoint.plan = preflight.plan;
    store.arm_checkpoint(&mut armed);
    if resumed {
        for name in REPOS {
            store.set_part(name, PartKind::Scan, PartStatus::Done, None);
        }
        store.set_part("", PartKind::GroupReview, PartStatus::Failed, None);
    }
    let id = store.run_id();
    drop(store);
    let listed = camerata_server::run_store::list_inspections_in(
        &camerata_server::run_store::runs_dir(),
        |_| true,
    )
    .into_iter()
    .find(|i| i.id == id)
    .expect("the saved inspection is listed");
    let saved_offer_usd = listed.estimate_usd;
    let saved_offer =
        serde_json::from_value::<camerata_ui_core::saved_inspections::SavedInspection>(
            serde_json::to_value(&listed).expect("the listed row serializes"),
        )
        .expect("the app reads the listed row")
        .summary();
    let resume_plan = camerata_server::run_store::preview_resume(&id)
        .expect("the resume plan")
        .text;

    Places {
        screen: screen.short.clone(),
        screen_stages,
        pre_flight: RunFigure {
            usd: plan.projected_usd.expect("a figure"),
            kind: plan.projected_kind,
        },
        lowest_limit: plan.minimum_limit_usd,
        command_line: plan.text,
        saved_offer_usd,
        saved_offer,
        resume_plan,
    }
}

/// Every place reads the pre-flight's words and number for a run that has not started.
fn assert_one_new_figure(places: &Places, qualifier: &str) {
    let words = places.pre_flight.words();
    assert!(words.starts_with(qualifier), "{words}");
    // What follows the figure on the command line, for the Agent finder and for the Engine finder.
    let after = if places.screen_stages.is_empty() {
        " ("
    } else {
        "."
    };
    assert_eq!(places.screen, words, "{}", places.screen_stages);
    assert!(
        places
            .command_line
            .to_lowercase()
            .contains(&format!("estimated cost: {words}{after}")),
        "{words} is not on the command line:\n{}",
        places.command_line
    );
    let usd = places.pre_flight.usd;
    assert_eq!(
        format!("{:.2}", places.saved_offer_usd),
        format!("{usd:.2}"),
        "the saved offer: {}",
        places.resume_plan
    );
    let plan_words = if qualifier == "about" {
        "about"
    } else {
        "at least"
    };
    assert!(
        places
            .resume_plan
            .contains(&format!("{plan_words} ${usd:.2}")),
        "the resume plan reads another figure than {usd:.2}:\n{}",
        places.resume_plan
    );
    let words = if qualifier.contains("at least") {
        "at least"
    } else {
        "about"
    };
    assert!(
        places
            .saved_offer
            .contains(&format!("finishing it should cost {words} ${usd:.2} more")),
        "{}",
        places.saved_offer
    );
}

fn controls(rule_index: bool, fix_model: &str) -> RunControls {
    let mut controls = RunControls {
        finder: FinderChoice::Agent,
        clone_judge_model: Some(CLONE_JUDGE_DEFAULT_MODEL.to_string()),
        fix_model: Some(fix_model.to_string()),
        ..RunControls::default()
    };
    controls.review.finder_rule_index = rule_index;
    controls
}

#[tokio::test(flavor = "multi_thread")]
#[serial_test::serial(process_env)]
async fn every_place_shows_one_figure_for_one_run() {
    let state = tempfile::tempdir().expect("a folder");
    let _state = camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", state.path());

    let plain = places(controls(false, PRICED), false).await;
    assert_one_new_figure(&plain, "about");
    assert!(
        plain.screen_stages.contains("clone judge about "),
        "{}",
        plain.screen_stages
    );
    let indexed = places(controls(true, PRICED), false).await;
    assert_one_new_figure(&indexed, "about");

    // A stage that cannot be priced makes every place say "at least".
    let unpriced = places(controls(false, "vendor/unpriced-model"), false).await;
    assert_one_new_figure(&unpriced, "at least");

    // Resumed: the finder's stages are done, so the offer and the plan read what is left.
    let resumed = places(controls(false, PRICED), true).await;
    assert!(
        resumed.saved_offer_usd < plain.saved_offer_usd,
        "{}",
        resumed.resume_plan
    );
    assert!(
        resumed
            .resume_plan
            .contains(&format!("about ${:.2}", resumed.saved_offer_usd)),
        "{}",
        resumed.resume_plan
    );
}

/// The pre-flight of a CLI run asks the program for its version, and nothing else: a program in
/// `folder` that answers it.
fn cli_program(folder: &std::path::Path) -> camerata_test_env::EnvGuard {
    let program = folder.join("claude");
    std::fs::write(&program, "#!/bin/sh\necho '99.0.0 (Claude Code)'\n").expect("a program");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755))
            .expect("it can be run");
    }
    camerata_test_env::EnvGuard::set("CAMERATA_CLAUDE_PROGRAM", &program)
}

/// The same run costs the same in every place whatever the project's backend: the box above the
/// button, the pre-flight, the command line's plan, the lowest limit that is accepted, the saved
/// offer and the plan of a resume all read the API prices.
#[tokio::test(flavor = "multi_thread")]
#[serial_test::serial(process_env)]
async fn the_backend_changes_no_figure_in_any_place() {
    let state = tempfile::tempdir().expect("a folder");
    let _state = camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", state.path());
    let _program = cli_program(state.path());

    // With fewer than three files the fixes cost under half a cent, and a resume then says "at
    // least" on both backends (#1104).
    for files in [[60, 15], [8, 3], [240, 90]] {
        for fix_model in ["claude-haiku-5-5", PRICED] {
            for resumed in [false, true] {
                let of = |backend| places_on(backend, files, controls(false, fix_model), resumed);
                let api = of(ProjectBackend::Api).await;
                let cli = of(ProjectBackend::Cli).await;
                let run = format!("{files:?} files, fixes on {fix_model}, resumed: {resumed}");
                if !resumed {
                    assert_one_new_figure(&api, "about");
                    assert_one_new_figure(&cli, "about");
                }
                assert_eq!(cli.screen, api.screen, "{run}");
                assert_eq!(cli.screen_stages, api.screen_stages, "{run}");
                assert_eq!(cli.pre_flight.words(), api.pre_flight.words(), "{run}");
                assert_eq!(cli.lowest_limit, api.lowest_limit, "{run}");
                assert_eq!(cli.saved_offer_usd, api.saved_offer_usd, "{run}");
                // The lowest limit is the run's own estimate, to the cent it is rounded up to.
                let over = cli.lowest_limit.expect("a lowest limit") - cli.pre_flight.usd;
                assert!((-0.005..=0.02).contains(&over), "{run}: {over} over");
                // Each stage after the finder reads the same in the box and on the command line.
                for stage in cli.screen_stages.split([',', ';']).map(str::trim) {
                    let Some((name, usd)) = stage.rsplit_once(" about $") else {
                        continue;
                    };
                    let usd = usd.trim_end_matches('.');
                    let name = name.rsplit(" and ").next().unwrap_or(name).trim();
                    if [
                        "group review",
                        "rule fit judge",
                        "duplicate check",
                        "fix stage",
                    ]
                    .iter()
                    .any(|s| name.ends_with(s))
                    {
                        let words = format!("{} about ${usd}", name.trim_start_matches("the "));
                        assert!(
                            cli.command_line.contains(&words),
                            "{run}: {words}\n{}",
                            cli.command_line
                        );
                    }
                }
            }
        }
    }
}

/// The Engine finder's run costs the same in every place too, in real time on both backends and as
/// a batch on the API. The rules make one rule group and none has a clone judge, so the box counts
/// what the pre-flight counts (`estimate_run_cost_by_repo` says where the two part by some cents).
#[tokio::test(flavor = "multi_thread")]
#[serial_test::serial(process_env)]
async fn every_place_shows_one_figure_for_a_run_of_the_engine_finder() {
    let state = tempfile::tempdir().expect("a folder");
    let _state = camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", state.path());
    let _program = cli_program(state.path());

    let engine = || RunControls {
        finder: FinderChoice::Engine,
        ..controls(false, PRICED)
    };
    let rules = [RULES[0]];
    for files in [[60, 15], [8, 3], [240, 90]] {
        let of = |backend, mode| places_of(backend, files, &rules, engine(), mode, false);
        let api = of(ProjectBackend::Api, ScanMode::Parallel).await;
        let cli = of(ProjectBackend::Cli, ScanMode::Parallel).await;
        let batch = of(ProjectBackend::Api, ScanMode::Batch).await;
        for places in [&api, &cli, &batch] {
            assert_one_new_figure(places, "about");
        }
        assert_eq!((api.lowest_limit, cli.lowest_limit), (None, None));
        // The gate of a batch takes the estimate itself, rounded up to the cent.
        let over = batch.lowest_limit.expect("a limit") - batch.pre_flight.usd;
        assert!((0.0..0.01).contains(&over), "{files:?}: {over}");
        assert_eq!(cli.screen, api.screen, "{files:?}");
        assert_eq!(cli.saved_offer_usd, api.saved_offer_usd, "{files:?}");
        assert!(batch.pre_flight.usd < api.pre_flight.usd, "{files:?}");
    }
}
