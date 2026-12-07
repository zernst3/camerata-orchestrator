//! A first launch on a brand new data folder (#858): `serve` opens its stores in
//! `<data dir>/camerata`, which does not exist yet, and every store must open there. Before the
//! fix the governance event log, the feedback store and the orchestrator decision log warned that
//! they "could not open" and governance events went unrecorded for the session. Every folder is a
//! temporary one.

use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn every_store_opens_on_a_new_empty_data_folder_and_keeps_a_governance_event() {
    let data_dir = tempfile::tempdir().unwrap();
    let dir = data_dir.path().join("camerata");
    assert!(!dir.exists(), "the data folder is brand new");
    let mut state = AppState::new(Arc::new(InMemoryStoryStore::new()));
    state.open_data_folder(&dir);
    assert!(
        state.governance_log.is_some(),
        "the governance event log opened"
    );
    assert!(state.feedback_store.is_some(), "the feedback store opened");
    assert!(
        state.orchestrator_decisions.is_some(),
        "the orchestrator decision log opened"
    );
    assert!(dir.is_dir(), "the data folder was made");
    state
        .record_governance(camerata_persistence::GovernanceEvent::info(
            "run-acme-first-launch",
            "run_started",
            "system",
        ))
        .await;
    drop(state);
    // A later launch on the same folder reads the event back.
    let mut reopened = AppState::new(Arc::new(InMemoryStoryStore::new()));
    reopened.open_data_folder(&dir);
    let log = reopened
        .governance_log
        .as_ref()
        .expect("the log opens again");
    let events = log.by_run("run-acme-first-launch").await.unwrap();
    assert_eq!(events.len(), 1, "the governance event was kept");
    assert_eq!(events[0].kind, "run_started");
}

/// When the folder cannot be made the launch stays as loud as before: the app refuses to start
/// rather than run with stores that cannot keep anything (the work store says it cannot read its
/// file), and the governance log is never opened somewhere else in its place.
#[tokio::test(flavor = "multi_thread")]
#[should_panic(expected = "refusing to start")]
async fn a_data_folder_that_cannot_be_made_still_refuses_to_start() {
    let parent = tempfile::tempdir().unwrap();
    // A file where the folder's parent should be: the folder cannot be made, whoever runs this.
    let blocker = parent.path().join("not-a-folder");
    std::fs::write(&blocker, b"x").unwrap();
    let dir = blocker.join("camerata");
    let mut state = AppState::new(Arc::new(InMemoryStoryStore::new()));
    state.open_data_folder(&dir);
}
