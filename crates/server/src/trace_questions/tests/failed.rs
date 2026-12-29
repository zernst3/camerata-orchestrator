//! A call that fails leaves the findings as they are, says so and can be repeated.

use super::super::in_scan::KEY_START;
use super::support::*;
use crate::ai_audit::agent_finder::{AgentStop, ScriptedAgent, TurnUsage};
use crate::ai_audit::FailureClass;
use crate::checkpoint::{with_run_checkpoints, StageCheckpoint};
use crate::cost_cap::RunControls;

const FILES: Files<'_> = &[(JOB, JOB_CODE), ("web/finish.ts", SAFE_CODE)];

fn right() -> ScriptedAgent {
    says(&[no_fault(&[safe("1-shop/web/finish.ts")])]).with_usage(TurnUsage {
        input_tokens: 100,
        output_tokens: 10,
        ..Default::default()
    })
}

fn broken() -> ScriptedAgent {
    ScriptedAgent::new(Vec::new()).with_stop(AgentStop::TurnLimit("50 turns".to_string()))
}

fn as_they_were(after: &After) {
    assert_eq!(after.findings, [open_row()], "{:?}", after.lines);
    assert!(after.discarded.is_empty());
}

#[tokio::test]
async fn a_failed_call_changes_nothing_and_a_resume_asks_again_and_gives_up_the_second_time() {
    let folder = tempfile::tempdir().unwrap();
    let in_run = |agent| {
        let dir = Some(folder.path().to_path_buf());
        with_run_checkpoints(dir, run(FILES, vec![open_row()], agent))
    };
    let after = in_run(broken()).await;
    as_they_were(&after);
    assert_eq!(after.failed.len(), 1);
    let failed = &after.failed[0];
    assert!(
        failed.pass.contains("the open questions traced"),
        "{failed:?}"
    );
    assert!(failed.reason.contains("turn limit"), "{failed:?}");
    assert_eq!(after.open(), "the call for this question failed");

    // It fails again: the run is whole without it, and the notes say so.
    let after = in_run(broken()).await;
    as_they_were(&after);
    assert!(after.failed.is_empty(), "{:?}", after.failed);
    assert!(after.open().contains("failed again"), "{}", after.open());

    // The answer of a resume is stored: another one asks no agent.
    let after = in_run(right()).await;
    assert_eq!(after.discarded.len(), 1);
    let stored = StageCheckpoint::new(folder.path(), "finder_trace-questions").absorbed();
    assert!(stored.iter().all(|line| line.key.starts_with(KEY_START)));
    let after = in_run(broken()).await;
    assert_eq!(after.discarded.len(), 1, "{:?}", after.lines);
    assert!(after.failed.is_empty());
}

#[tokio::test]
async fn answers_of_a_call_whose_second_turn_failed_wait_for_the_resume() {
    let mut second = open_row();
    second.captures.insert(
        "finder-unsure-why".to_string(),
        "Who calls this helper is not settled.".to_string(),
    );
    // The first question is answered, the second is not, and asking again fails.
    let agent = right().with_follow_up(Vec::new(), AgentStop::Failed("gone".to_string()));
    let rows = vec![open_row(), second];
    let after = run(FILES, rows.clone(), agent).await;
    assert_eq!(after.findings, rows);
    assert!(after.discarded.is_empty());
    assert_eq!(after.failed.len(), 1);
}

#[tokio::test]
async fn at_the_spend_limit_no_call_is_made_and_the_run_says_so_once() {
    let controls = RunControls {
        max_cost_usd: Some(1.0),
        ..RunControls::default()
    };
    let rows: Vec<_> = (0..14)
        .map(|n| open_at(JOB, 6, &format!("Who sends the event is open, reason {n}.")))
        .collect();
    let repos = [(SHOP, FILES)];
    let after = run_with(&repos, rows.clone(), right(), controls, None, 2.0).await;
    assert_eq!(after.findings, rows);
    assert_eq!(after.failed.len(), 1, "{:?}", after.failed);
    assert_eq!(after.failed[0].class, FailureClass::SpendLimit);
    let stops = "before all open questions were traced";
    assert!(after.failed[0].reason.contains(stops), "{:?}", after.failed);
}

#[tokio::test]
async fn what_the_step_spends_is_in_the_figure_of_the_run() {
    let after = run(FILES, vec![open_row()], right()).await;
    let spent = after.meter.snapshot();
    assert_eq!((spent.input_tokens, spent.output_tokens), (100, 10));
}
