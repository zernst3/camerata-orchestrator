//! The form on a group and what the lane does with a check it took back.

use std::collections::BTreeSet;

use camerata_api_types::checks::record::CheckStanding;
use camerata_api_types::checks::wire::{ChecksReq, RowCheckView};
use camerata_api_types::decisions::DecisionState;
use camerata_ui::review_io::{RecordingWrites, Written};
use camerata_ui_core::depends_on_check::CheckAction;
use camerata_ui_core::test_support::review_fixtures::dataset_base;
use camerata_ui_core::tree::batch::batch_plan;
use camerata_ui_core::tree::state::TreeIndex;

use super::*;

/// Three ordinary rows of one rule group at `severities`.
fn rows(severities: [&str; 3]) -> Vec<SiteRow> {
    let base = dataset_base();
    severities
        .into_iter()
        .enumerate()
        .map(|(at, severity)| {
            let mut row = base.rows[0].clone();
            row.site_key = format!("k{at}");
            row.severity = severity.into();
            row.held = None;
            row.decision = None;
            row.stale_decision = None;
            row.merged_into = None;
            row.thrown_out_reason = None;
            row.markers = Vec::new();
            row.kind = Some(camerata_api_types::audit::FindingKind::Defect);
            row
        })
        .collect()
}

fn planned(rows: &[SiteRow]) -> BatchPlan {
    batch_plan("sub:X/1", &DecisionState::Confirmed, rows, &BTreeSet::new())
}

fn drawn(prompt: TreePrompt) -> String {
    let mut vdom = VirtualDom::new_with_props(
        |prompt: TreePrompt| {
            rsx! {
                super::super::TreePromptView {
                    prompt,
                    node_label: "Raw SQL".to_string(),
                    on_reason: |_| {},
                    on_text: |_| {},
                    on_commit: |_| {},
                    on_cancel: |_| {},
                }
            }
        },
        prompt,
    );
    vdom.rebuild_in_place();
    dioxus_ssr::render(&vdom)
}

#[test]
fn the_form_of_a_group_says_what_it_covers_and_keeps_each_rows_severity() {
    let rows = rows(["high", "medium", "medium"]);
    let prompt = GroupPress::Check.prompt("sub:X/1".into(), planned(&rows), &rows);
    assert!(prompt.is_untouched(&TreeIndex::default()));
    let html = drawn(prompt.clone());
    assert!(html.contains("1 high, 2 medium"), "{html}");
    assert!(html.contains("Keep each row"), "{html}");
    assert!(html.contains(&plan_sentence(&planned(&rows))), "{html}");
    let TreePrompt::Check {
        node,
        plan,
        draft,
        opened,
    } = prompt
    else {
        panic!("{prompt:?}");
    };
    let typed = TreePrompt::Check {
        node,
        plan,
        draft: Box::new(draft.apply(&CheckAction::How("Ask.".into()))),
        opened,
    };
    assert!(!typed.is_untouched(&TreeIndex::default()));
}

#[test]
fn an_ordinary_press_opens_the_ordinary_prompt() {
    let rows = rows(["high", "high", "high"]);
    for (press, state) in [
        (
            GroupPress::Decide(TriageState::Ignored),
            TriageState::Ignored,
        ),
        (GroupPress::DebtNow, TriageState::TechDebt),
    ] {
        let prompt = press.prompt("sub:X/1".into(), planned(&rows), &rows);
        assert!(
            matches!(&prompt, TreePrompt::Batch { state: s, .. } if *s == state),
            "{prompt:?}"
        );
        assert_eq!(press.refused_on("cat:security"), None);
    }
    assert!(GroupPress::Check.refused_on("cat:security").is_some());
    assert_eq!(GroupPress::Check.refused_on("fix:0123456789ab"), None);
}

fn taken_back(ids: &[&str]) -> Written {
    Written::UndoChecks(ChecksReq {
        checks: ids.iter().map(|i| i.to_string()).collect(),
        answer: false,
    })
}

#[tokio::test]
async fn the_undo_of_a_groups_check_takes_back_its_checks_and_not_the_decision_alone() {
    let writes = RecordingWrites::default();
    let bar = TreeUndo::for_checks("dec-1", vec!["chk-1".into(), "chk-2".into()], "Done.", 0);
    super::super::revoke_undo(&writes, &bar).await.unwrap();
    assert_eq!(*writes.log.borrow(), [taken_back(&["chk-1", "chk-2"])]);
}

#[tokio::test]
async fn move_to_unresolved_takes_an_open_check_back_too() {
    let mut row = rows(["high", "high", "high"]).remove(0);
    row.decision = dataset_base().rows.iter().find_map(|r| r.decision.clone());
    let id = row.decision.as_ref().expect("a decision").id.clone();
    let question = CheckDraft::for_row(&row).check().expect("a check").0;
    row.check = Some(RowCheckView {
        id: "chk-1".into(),
        standing: CheckStanding::Open,
        question,
        group: Vec::new(),
        answered: None,
        cut_short: None,
        problem: String::new(),
    });
    let writes = RecordingWrites::default();
    super::super::page::back_to_unresolved(&writes, &row)
        .await
        .unwrap();
    assert_eq!(
        *writes.log.borrow(),
        [Written::RevokeRow(id), taken_back(&["chk-1"])]
    );
}
