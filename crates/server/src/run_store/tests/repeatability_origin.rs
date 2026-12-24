//! #907: each pass of `camerata repeatability` on the Claude Code backend is a saved run with the
//! origin [`RunOrigin::Repeatability`], kept for the list of its Claude Code sessions. It has no
//! report and no work a resume could do, so `latest` never takes it. The run listing says what it
//! is and its origin reads back from the record on disk.

use super::{git_repo, key, models, state_dir};
use crate::run_store::{
    list_runs, read_record, resolve_run, NewRun, RunOrigin, RunStore, REPEATABILITY_PASS_NOTE,
    RULE_PROOF_NOTE,
};

fn pass_run(repo: &tempfile::TempDir, project_key: &str) -> String {
    measuring_run(repo, project_key, RunOrigin::Repeatability)
}

fn measuring_run(repo: &tempfile::TempDir, project_key: &str, origin: RunOrigin) -> String {
    let store = RunStore::create(NewRun {
        pin: crate::run_store::engine_pin::EnginePin::for_run(None, &Default::default()),
        rules: None,
        project_key: project_key.to_string(),
        repos: vec![("acme/api".to_string(), repo.path().to_path_buf())],
        models: models(),
        ai_scan_key: key(),
        args: serde_json::json!({"command": "repeatability", "pass": 1}),
        estimate_usd: None,
        include_alternatives: false,
        origin,
        restarted_from: None,
        project_id: None,
    })
    .unwrap();
    let id = store.run_id();
    drop(store);
    id
}

#[test]
#[serial_test::serial(process_env)]
fn a_repeatability_pass_is_never_the_latest_run_to_resume() {
    let (_s, _g) = state_dir();
    let repo = git_repo();
    let id = pass_run(&repo, "repeatability-acme");

    for key in [None, Some("repeatability-acme")] {
        let err = resolve_run("latest", key, RunOrigin::Cli).expect_err("nothing to resume");
        assert!(
            err.to_string()
                .contains("there is no saved run that still has work left to do"),
            "{err}"
        );
        let err = resolve_run("latest", key, RunOrigin::Cockpit).expect_err("nothing to resume");
        assert!(
            err.to_string()
                .contains("there is no saved run that still has work left to do"),
            "{err}"
        );
    }
    // The pass is still a saved run: its record reads back with its own origin.
    assert_eq!(read_record(&id).unwrap().origin, RunOrigin::Repeatability);
    let on_disk: serde_json::Value = serde_json::from_slice(
        &std::fs::read(crate::run_store::runs_dir().join(&id).join("run.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(on_disk["origin"], "repeatability");
}

#[test]
#[serial_test::serial(process_env)]
fn the_run_listing_says_what_a_repeatability_pass_is() {
    let (_s, _g) = state_dir();
    let repo = git_repo();
    let id = pass_run(&repo, "repeatability-acme");
    let listed = list_runs();
    let pass = listed.iter().find(|r| r.run_id == id).expect("listed");
    assert_eq!(pass.origin, RunOrigin::Repeatability);
    assert_eq!(pass.note.as_deref(), Some(REPEATABILITY_PASS_NOTE));
    assert_eq!(RunOrigin::Repeatability.label(), "repeatability command");
}

/// A pass is no inspection: no cockpit project lists or resumes it, even one that holds its repo.
/// (The project's "Delete source" still reaches it through `runs_of_project`, which goes by the
/// checkouts a run covers, whatever its origin.)
#[test]
#[serial_test::serial(process_env)]
fn no_project_lists_a_repeatability_pass_but_its_deletion_reaches_it() {
    let (_s, _g) = state_dir();
    let repo = git_repo();
    let id = pass_run(&repo, "repeatability-acme");
    let record = read_record(&id).unwrap();
    let holder = crate::routes::ProjectRepoSet {
        id: "proj-acme".to_string(),
        names: ["acme/api".to_string()].into_iter().collect(),
        dirs: vec![repo.path().canonicalize().unwrap()],
    };
    assert!(holder.holds_all_repos_of(&record));
    assert!(!crate::routes::run_belongs_to_project(
        &[holder],
        "proj-acme",
        &record
    ));
    let runs = crate::run_store::runs_of_project(
        &crate::run_store::runs_dir(),
        "proj-acme",
        &[repo.path().to_path_buf()],
        &[],
    );
    assert_eq!(runs.mine, [crate::run_store::runs_dir().join(&id)]);
}

/// An inspection of `camerata prove-rule` on the Claude Code backend is kept apart in the same
/// way: never the run to resume, listed as what it is, in no project, and its origin reads back.
#[test]
#[serial_test::serial(process_env)]
fn a_rule_proof_is_kept_apart_like_a_repeatability_pass() {
    let (_s, _g) = state_dir();
    let repo = git_repo();
    let id = measuring_run(&repo, "rule-proofs", RunOrigin::RuleProof);
    for want in [RunOrigin::Cli, RunOrigin::Cockpit] {
        assert!(resolve_run("latest", None, want).is_err());
    }
    let listed = list_runs();
    let run = listed.iter().find(|r| r.run_id == id).expect("listed");
    assert_eq!(run.origin, RunOrigin::RuleProof);
    assert_eq!(run.note.as_deref(), Some(RULE_PROOF_NOTE));
    assert_eq!(run.origin.label(), "prove-rule command");
    let record = read_record(&id).unwrap();
    let holder = crate::routes::ProjectRepoSet {
        id: "proj-acme".to_string(),
        names: ["acme/api".to_string()].into_iter().collect(),
        dirs: vec![repo.path().canonicalize().unwrap()],
    };
    assert!(!crate::routes::run_belongs_to_project(
        &[holder],
        "proj-acme",
        &record
    ));
    let on_disk = std::fs::read_to_string(crate::run_store::runs_dir().join(&id).join("run.json"));
    assert!(on_disk.unwrap().contains("\"rule_proof\""));
    let measures = |o: RunOrigin| o.is_measurement();
    assert!(measures(RunOrigin::RuleProof) && measures(RunOrigin::Repeatability));
    assert!(!measures(RunOrigin::Cli) && !measures(RunOrigin::Cockpit));
}
