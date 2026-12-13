#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A development run reads the project's limits first, at its start (#673, round 2 must-fix
//! 4): a saved limit that cannot be read fails the run with the sentence naming it before any
//! branch, session or agent is made.

use std::sync::Arc;

use super::*;

#[tokio::test(flavor = "multi_thread")]
#[serial_test::serial(process_env)]
async fn an_unreadable_saved_limit_fails_the_dev_run_by_name_before_anything_is_made() {
    // Live mode on: without the limits read first, the run would go on to make a branch.
    let _live = camerata_test_env::EnvGuard::set("CAMERATA_LIVE_BUILD", "1");
    let projects = crate::project::ProjectStore::new();
    let project = projects
        .create("Acme", vec!["acme/api".to_string()])
        .unwrap();
    projects.update(&project.id, |p| {
        p.limits
            .run
            .insert("agent_turns".into(), serde_json::json!("forty"));
    });
    let dir = tempfile::tempdir().unwrap();
    let runs = RunStore::new();
    let uow = UowStore::new();
    let run_id = runs.create("acme/api#42", "dev-implement", crate::run::RunKind::Watched);

    execute_dev_implement_run(
        runs.clone(),
        uow.clone(),
        run_id.clone(),
        "acme/api#42".to_string(),
        "Add user login".to_string(),
        "Support email and password login.".to_string(),
        "acme/api".to_string(),
        dir.path().to_path_buf(),
        "camerata/story-42".to_string(),
        Vec::new(),
        None,
        "claude-opus-5".to_string(),
        1,
        false,
        None,
        Vec::new(),
        None,
        None,
        Vec::new(),
        crate::model_registry::ModelRegistry::new(),
        crate::provider_policy::ProviderPolicy::default(),
        Arc::new(crate::credentials::MemoryCredentialStore::new()),
        Arc::new(crate::rate_limit::ProviderRateLimiter::new()),
        crate::escalation::EscalationStore::new(),
        crate::checkpoint::CheckpointStore::new(),
        None,
        Vec::new(),
        projects.clone(),
        Some(project.id.clone()),
        None,
        crate::key_values::FoundKeyValues::none(),
    )
    .await;

    let run = runs.get(&run_id).expect("run exists");
    assert_eq!(
        run.failure_reason.as_deref(),
        Some(
            "The saved Agent turns setting is \"forty\", which is not a whole number. Nothing \
             was started. Set it again in Settings, This project, Limits."
        )
    );
    assert_eq!(
        run.events.len(),
        1,
        "the refusal is the only thing the run did: {:?}",
        run.events
            .iter()
            .map(|e| e.detail.clone())
            .collect::<Vec<_>>()
    );
    assert!(
        std::fs::read_dir(dir.path()).unwrap().next().is_none(),
        "nothing was made in the worktree"
    );
}
