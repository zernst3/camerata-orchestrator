//! #939: a pass of `camerata repeatability` is saved as a run of its own origin (#907,
//! `RunOrigin::Repeatability`). Given by its id to `camerata inspect --resume`,
//! `--rerun-deterministic` or `--recheck-saved`, it is refused, as before, but now with words
//! that name it as a repeatability pass and say what to run instead, not the vague "did not save
//! the arguments it was started with". The refusal sends nothing to a model and leaves the
//! saved run as it was.
//!
//! The pass's run is made here by the command's own code (`create_pass_runs`), so the record
//! has the exact shape a real pass saves.

use std::path::{Path, PathBuf};

use camerata::inspect_cmd::{
    recheck_saved_inspect, rerun_deterministic_inspect, resume_inspect, InspectError, Seams,
};
use camerata::repeatability_cmd::pass_run::{create_pass_runs, measuring_run, PassRunInputs};

/// The state folder of one test.
struct Env {
    _state: tempfile::TempDir,
    _guard: camerata_test_env::EnvGuard,
}

fn env() -> Env {
    let state = tempfile::tempdir().expect("a state folder");
    let guard = camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", state.path());
    Env {
        _state: state,
        _guard: guard,
    }
}

/// One saved run of a repeatability pass over `repo`, made as the command makes it. Returns its
/// id; the run is finished as a pass that completed, as the command leaves it.
fn a_repeatability_pass(repo: &Path) -> String {
    let controls = camerata_server::cost_cap::RunControls::default();
    let sources = vec![("acme/one".to_string(), repo.to_path_buf())];
    let inputs = PassRunInputs {
        repo,
        sources: &sources,
        selected: &[],
        model: None,
        calibration_model: None,
        controls: &controls,
        corpus: None,
        estimate_usd: None,
        client_engagement: false,
    };
    let runs = create_pass_runs(&inputs, 1).expect("the pass's run is saved");
    let store = &runs[0];
    camerata::repeatability_cmd::pass_run::finish_pass_run(store, true, &[]);
    store.run_id()
}

fn saved_record(run_id: &str) -> Vec<u8> {
    std::fs::read(
        camerata_server::run_store::runs_dir()
            .join(run_id)
            .join("run.json"),
    )
    .expect("the saved record")
}

fn seams() -> Seams<'static> {
    Seams {
        resume: None,
        llm: None,
        preflight_sink: Box::leak(Box::new(|_: &str| {})),
        tools: None,
    }
}

/// The words every refusal of a repeatability pass carries: it names the run and the pass, says
/// it has no report to carry on, says what to run instead and keeps out the vague old sentence.
fn assert_names_the_pass(why: &str, run_id: &str, flag: &str) {
    assert!(why.contains(run_id), "names the run: {why}");
    assert!(
        why.contains("is a pass of `camerata repeatability`"),
        "names it as a repeatability pass: {why}"
    );
    assert!(why.contains(flag), "names the flag that refused it: {why}");
    assert!(
        why.contains("run `camerata repeatability` again"),
        "says what to run to measure again: {why}"
    );
    assert!(
        why.contains("start an inspection with `camerata inspect`"),
        "says what to run for a report: {why}"
    );
    assert!(
        !why.contains("did not save the arguments"),
        "not the vague sentence: {why}"
    );
    assert!(!why.contains('\u{2014}'), "no em dash: {why}");
}

fn the_refusal(result: Result<camerata::inspect_cmd::InspectOutcome, InspectError>) -> String {
    match result {
        Err(InspectError::Failed(why)) => why,
        Err(other) => panic!("expected a plain refusal, got {other}"),
        Ok(_) => panic!("a repeatability pass is never carried on"),
    }
}

fn repo_dir() -> (tempfile::TempDir, PathBuf) {
    let repo = tempfile::tempdir().expect("a repository folder");
    let path = repo.path().to_path_buf();
    (repo, path)
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn resume_refuses_a_repeatability_pass_by_name() {
    let _env = env();
    let (_repo, repo) = repo_dir();
    let run_id = a_repeatability_pass(&repo);
    let before = saved_record(&run_id);
    let why = the_refusal(
        resume_inspect(
            &run_id,
            std::slice::from_ref(&repo),
            None,
            None,
            true,
            &camerata_server::credentials::MemoryCredentialStore::new(),
            seams(),
        )
        .await,
    );
    assert_names_the_pass(&why, &run_id, "--resume");
    assert_eq!(saved_record(&run_id), before, "the run is left as it was");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn rerun_deterministic_refuses_a_repeatability_pass_by_name() {
    let _env = env();
    let (_repo, repo) = repo_dir();
    let run_id = a_repeatability_pass(&repo);
    let before = saved_record(&run_id);
    let why = the_refusal(
        rerun_deterministic_inspect(
            &run_id,
            std::slice::from_ref(&repo),
            None,
            &camerata_server::credentials::MemoryCredentialStore::new(),
            seams(),
        )
        .await,
    );
    assert_names_the_pass(&why, &run_id, "--rerun-deterministic");
    assert_eq!(saved_record(&run_id), before, "the run is left as it was");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn recheck_saved_refuses_a_repeatability_pass_by_name() {
    let _env = env();
    let (_repo, repo) = repo_dir();
    let run_id = a_repeatability_pass(&repo);
    let before = saved_record(&run_id);
    let why = the_refusal(
        recheck_saved_inspect(
            &run_id,
            std::slice::from_ref(&repo),
            None,
            None,
            None,
            false,
            &camerata_server::credentials::MemoryCredentialStore::new(),
            seams(),
        )
        .await,
    );
    assert_names_the_pass(&why, &run_id, "--recheck-saved");
    assert_eq!(saved_record(&run_id), before, "the run is left as it was");
}

/// An inspection of `camerata prove-rule` on the Claude Code backend is refused in the same three
/// places, by its own name.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_inspection_of_prove_rule_is_never_carried_on() {
    let _env = env();
    let (_repo, repo) = repo_dir();
    let controls = camerata_server::cost_cap::RunControls::default();
    let sources = vec![("acme-one".to_string(), repo.clone())];
    let run_id = measuring_run(
        &PassRunInputs {
            repo: &repo,
            sources: &sources,
            selected: &[],
            model: None,
            calibration_model: None,
            controls: &controls,
            corpus: None,
            estimate_usd: None,
            client_engagement: false,
        },
        "rule-proofs",
        camerata_server::run_store::RunOrigin::RuleProof,
        serde_json::json!({"command": "prove-rule"}),
    )
    .expect("saved")
    .run_id();
    let creds = camerata_server::credentials::MemoryCredentialStore::new();
    let repos = std::slice::from_ref(&repo);
    let refusals = [
        (
            "--resume",
            resume_inspect(&run_id, repos, None, None, true, &creds, seams()).await,
        ),
        (
            "--rerun-deterministic",
            rerun_deterministic_inspect(&run_id, repos, None, &creds, seams()).await,
        ),
        (
            "--recheck-saved",
            recheck_saved_inspect(&run_id, repos, None, None, None, false, &creds, seams()).await,
        ),
    ];
    for (flag, result) in refusals {
        let why = the_refusal(result);
        assert!(why.contains(&run_id) && why.contains(flag), "{why}");
        assert!(
            why.contains("is an inspection of `camerata prove-rule`"),
            "{why}"
        );
    }
}
