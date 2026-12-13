//! EM ruling round 1 on PR 930, must-fix 2: a list is removed only if it names no session the
//! delete did not plan for. Since #902 the project's own list has live writers (the project chat,
//! development console steps) that the delete's guard does not stop, so a session can be listed
//! after the plan read the list. Removing the list then would lose that id and the record would
//! read clean while its session file remains. The list is read again just before it is removed and
//! kept (failed) when it names a new id, so "Finish deleting" finds it (a kept list item is what
//! `plan_leftovers` re-reads).
//!
//! No `claude` is started: session files are synthetic files under the sandboxed Claude Code
//! folder.

use camerata_llm::session_sink::{ModelSession, SessionSink};

use super::guard::{guard, Intent};
use super::purge::{execute, plan, saved_runs, HeldRuns};
use super::records::PurgedKind;
use super::session_list_round2_tests::{session_file, S1, S2};
use super::test_support::{fixture, REPO};

fn record_on(list: &std::path::Path, id: &str) {
    SessionSink::journaled(list)
        .try_record(ModelSession {
            session_id: id.to_string(),
            cwd: "/work".to_string(),
            created_at: "2026-11-19T09:00:00Z".to_string(),
        })
        .unwrap();
}

#[tokio::test]
async fn a_session_listed_after_the_plan_keeps_the_projects_list_until_it_is_removed() {
    let fx = fixture();
    fx.mark_head_pushed();
    let state_dir = fx.roots().cli_state_dir.unwrap();
    let list = crate::session_lists::loose_list_in(&state_dir, &fx.project_id);
    let planned = session_file(&fx, "planned", S1);
    record_on(&list, S1);

    let target = guard(
        &fx.state,
        &fx.project_id,
        REPO,
        Intent::Delete {
            confirm: REPO,
            include_uncommitted: false,
        },
    )
    .await
    .unwrap_or_else(|r| panic!("the guard passed: {r:?}"));
    let purge_plan = plan(&fx.state, &target).await;
    // A development console step of the project starts after the plan read the list: its id goes
    // on the list before its call, and the call leaves a session file.
    record_on(&list, S2);
    let late = session_file(&fx, "late", S2);
    let mut held = HeldRuns::take(saved_runs(&purge_plan)).expect("no saved run is live");
    let items = execute(&fx.state, &target, purge_plan, &mut held).await;

    assert!(!planned.exists(), "the planned session is removed");
    assert!(late.exists(), "the late session was not planned");
    assert!(
        list.exists(),
        "the list that names the late session is kept: {items:?}"
    );
    let list_path = list.to_string_lossy().into_owned();
    let list_item = items
        .iter()
        .find(|i| i.kind == PurgedKind::ModelSessionList && i.path == list_path)
        .unwrap_or_else(|| panic!("the list is an item of the record: {items:?}"));
    assert!(
        !list_item.outcome.is_clear(),
        "and reads not removed: {list_item:?}"
    );
}
