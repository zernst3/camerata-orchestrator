//! #902: a dev console model step (decomposition, clarification, story authoring, review) of a
//! project on the Claude Code backend puts its session id on the project's own list BEFORE the
//! call is made, so "Delete project and all its data" removes that session file. A list that
//! cannot be written refuses the call: nothing is sent to the model.
//!
//! The model is the session-writing stand-in `claude` of `stage2_sessions_tests` (no network, no
//! spend); its session files are synthetic and live in the test's sandboxed Claude Code folder.

use axum::extract::{Path as AxPath, State};
use camerata_worktracker::StoryStore;

use super::delete_project::{delete_all, DeleteAllRequest};
use super::stage2_sessions_tests::{rig, session_files, Rig};

/// Put a story on the active project's board and return its id.
async fn a_story(rig: &Rig) -> String {
    let story = camerata_worktracker::InMemoryStoryStore::seeded()
        .list()
        .await
        .unwrap()
        .remove(0);
    let id = story.id.clone();
    rig.fx.state.stories.upsert(story).await.unwrap();
    id
}

/// The dev console's "suggest clarifying questions" step, as its button calls it.
async fn suggest_clarifications(rig: &Rig, story_id: &str) {
    let _ = crate::routes::suggest_clarifications(
        State(rig.fx.state.clone()),
        AxPath(story_id.to_string()),
    )
    .await
    .map_err(|e| e.err.to_string())
    .unwrap_or_else(|e| panic!("the step ran: {e}"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn a_dev_console_steps_session_is_listed_and_project_delete_removes_it() {
    if !camerata_test_env::python3_on_path_for(
        "a_dev_console_steps_session_is_listed_and_project_delete_removes_it",
    ) {
        return;
    }
    let rig = rig();
    let story = a_story(&rig).await;
    suggest_clarifications(&rig, &story).await;

    let written = session_files(&rig.projects_dir);
    assert!(
        !written.is_empty(),
        "the step ran on the Claude Code backend and left a session file"
    );
    let state_dir = rig.fx.roots().cli_state_dir.unwrap();
    let list = crate::session_lists::loose_list_in(&state_dir, &rig.fx.project_id);
    let listed: Vec<String> = crate::session_lists::read_list(&list)
        .unwrap_or_else(|e| panic!("the project's list exists: {e}"))
        .into_iter()
        .map(|s| s.session_id)
        .collect();
    for id in written.keys() {
        assert!(
            listed.contains(id),
            "session {id} is on the project's list: {listed:?}"
        );
    }

    let out = delete_all(
        &rig.fx.state,
        &rig.fx.project_id,
        &DeleteAllRequest {
            confirm: "Acme".to_string(),
        },
    )
    .await
    .unwrap_or_else(|r| panic!("the project delete ran: {r:?}"));
    assert!(!out.partial, "{:?}", out.record.items);
    let left: Vec<String> = session_files(&rig.projects_dir)
        .into_iter()
        .map(|(id, (path, _))| format!("{id} at {}", path.display()))
        .collect();
    assert!(left.is_empty(), "no session file is left: {left:?}");
    assert!(!list.exists(), "the project's list goes with its sessions");
}

/// A list that cannot be written means the call is not made: the step reports the refusal and the
/// stand-in `claude` never writes a session.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn a_dev_console_step_whose_list_cannot_be_written_makes_no_model_call() {
    if !camerata_test_env::python3_on_path_for(
        "a_dev_console_step_whose_list_cannot_be_written_makes_no_model_call",
    ) {
        return;
    }
    let rig = rig();
    // The folder of the lists is a plain file, so no list can be written in it.
    let state_dir = rig.fx.roots().cli_state_dir.unwrap();
    std::fs::create_dir_all(&state_dir).unwrap();
    std::fs::write(
        state_dir.join(crate::session_lists::LOOSE_DIR),
        "not a folder",
    )
    .unwrap();

    let llm = rig.fx.state.step_llm().expect("the project's backend runs");
    let model = crate::routes::step_model(&rig.fx.state, crate::project::StepKind::Clarification);
    let err = crate::llm::LlmPort::complete(
        &llm,
        crate::llm::LlmRequest::new("A question.").with_model(model),
    )
    .await
    .expect_err("the call is refused");
    let said = err.to_string();
    assert!(
        said.contains("session"),
        "the refusal names the list: {said}"
    );
    assert!(
        session_files(&rig.projects_dir).is_empty(),
        "nothing was sent to the model"
    );
}
