#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The orchestrator chat starts a governed run for a change it was asked to make: that start is
//! held to the open project's Agents at once like any other (#673, round 2 must-fix 2).

use std::sync::Arc;

use camerata_api_types::limits::{LimitKey, SaveLimitsReq};
use camerata_orchestrator_core::turn::{ProposedChange, TurnExecutor as _};
use camerata_worktracker::InMemoryStoryStore;

use super::RealTurnExecutor;
use crate::run::RunKind;
use crate::AppState;

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_change_the_chat_starts_is_refused_at_two_of_two() {
    let _scripted = camerata_test_env::EnvGuard::remove("CAMERATA_LIVE_BUILD");
    let state = AppState::new(Arc::new(InMemoryStoryStore::new()));
    let project = state
        .projects
        .create("Acme", vec!["acme/app".to_string()])
        .expect("project");
    let mut req = SaveLimitsReq::defaults();
    req.run.insert(LimitKey::AgentsAtOnce, Some(2));
    state
        .projects
        .update(&project.id, |p| p.limits = req.to_saved());
    state.runs.create("S-1", "scripted", RunKind::Watched);
    state.runs.create("S-2", "scripted", RunKind::Watched);

    let executor = RealTurnExecutor {
        state: state.clone(),
        repo: "acme/app".to_string(),
    };
    let change = ProposedChange {
        title: "Add a health route".to_string(),
        description: "Answer GET /health with 200.".to_string(),
        touches: vec![],
        assumption: None,
    };
    let err = executor
        .execute(&change)
        .await
        .expect_err("the third start is refused");
    assert!(
        err.to_string().ends_with(
            "failed: Not started: 2 of 2 agents are already running, and Agents at once is 2 \
             on this project. Wait for one to finish, or raise Agents at once in Settings, This \
             project, Limits."
        ),
        "{err}"
    );
}
