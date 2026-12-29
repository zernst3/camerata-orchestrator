//! "Depends on a check" and "Use in Detail": what the pane draws, what Save writes, what it takes
//! back when a part is refused and what the one undo takes back.

use super::*;
use camerata_api_types::edits::EditField;
use camerata_api_types::review::{FpReason, PossibleFalsePositive};
use camerata_api_types::review_view::EditView;
use camerata_ui_core::depends_on_check::{CheckAction, CheckDraft, ReadyQuestion};

/// A row whose check changes its severity: Save writes three records.
fn doubtful() -> SiteRow {
    let mut row = plain();
    row.held = None;
    row.severity = "medium".into();
    row.category = Some("secret-exposure".into());
    row.possible_false_positive =
        PossibleFalsePositive::from_reasons(vec![FpReason::FinderUnsure, FpReason::ModelOnly]).map(
            |p| {
                p.with_specifics([(
                    FpReason::FinderUnsure,
                    "The file does not show what the payload holds.".to_string(),
                )])
            },
        );
    row
}

fn raised(row: &SiteRow) -> CheckDraft {
    CheckDraft::for_row(row)
        .apply(&CheckAction::Result(0, Some(CheckResult::High)))
        .apply(&CheckAction::Result(1, Some(CheckResult::Medium)))
}

use camerata_api_types::checks::CheckResult;

fn write_of(row: &SiteRow) -> DetailWrite {
    commit(
        &DetailMode::Check(Box::new(raised(row))),
        row,
        &ctx(),
        "insp-1",
    )
    .expect("the form is ready")
}

fn kinds(writes: &RecordingWrites) -> Vec<String> {
    writes
        .log
        .borrow()
        .iter()
        .map(|w| match w {
            Written::Edit(e) => format!("edit {}", e.field.wire_name()),
            Written::Decision(d) => format!("decide {:?}", d.state),
            Written::DiscardEdit(id) => format!("discard {id}"),
            Written::Revoke(id) => format!("revoke {id}"),
            other => format!("{other:?}"),
        })
        .collect()
}

#[test]
fn the_button_stands_with_the_decisions_and_opens_a_filled_in_form() {
    let row = doubtful();
    let html = page(row.clone(), DetailPanel::default());
    let button = html.find(check_form::CHECK_BUTTON).expect("the button");
    let actions = html.find("site-detail-actions").expect("the decisions");
    assert!(button > actions);
    let form = page(
        row.clone(),
        mode(DetailMode::Check(Box::new(CheckDraft::for_row(&row)))),
    );
    clean(&form);
    for text in [
        "Proposed, please read",
        "What can this value hold? The file does not show what the payload holds.",
        "Look at every place that sets this value and list what it can hold.",
        "Something others must not see",
        "Only harmless values today",
        "Until this is checked, we rate it medium.",
        "Save",
    ] {
        assert!(form.contains(text), "{text}: {form}");
    }
}

#[test]
fn the_button_is_off_on_a_row_held_for_another_reason_and_says_why() {
    let mut row = doubtful();
    row.held = Some(HoldReason::EvidenceUnverified);
    let html = page(row, DetailPanel::default());
    let at = html.find(check_form::CHECK_BUTTON).expect("the button");
    let tag = &html[html[..at].rfind('<').unwrap()..at + html[at..].find('>').unwrap()];
    assert!(tag.contains("disabled"), "{tag}");
    assert!(tag.contains("evidence unverified"), "{tag}");
}

#[test]
fn what_is_still_wrong_shows_while_it_is_typed() {
    let row = doubtful();
    let draft = CheckDraft::for_row(&row).apply(&CheckAction::What("Is it certified?".into()));
    let html = page(row, mode(DetailMode::Check(Box::new(draft))));
    assert!(html.contains("site-detail-check-so-far"), "{html}");
    assert!(html.contains("certified\u{201d}"), "{html}");
}

/// The first reviewer's note, the second reviewer's and the finder's doubt each have their button;
/// a reason the engine words by itself has none.
#[test]
fn each_stored_note_has_its_use_in_detail_button() {
    let mut row = doubtful();
    row.stage1.real = "yes".into();
    row.stage1.reason = "It is a literal.".into();
    let s2 = row.stage2.as_mut().expect("a second reviewer");
    s2.why = "Not shown.".into();
    let count = |row: SiteRow| {
        page(row, DetailPanel::default())
            .matches(&format!("data-control=\"{}\"", check_form::USE_NOTE))
            .count()
    };
    let shown = camerata_ui_core::edits::stage2_line(&row).is_some();
    assert_eq!(count(row.clone()), 2 + usize::from(shown));
    row.thrown_out_reason = Some("junk".into());
    assert_eq!(count(row), 0, "a thrown-out row takes no edit");
}

#[tokio::test]
async fn save_writes_all_three_and_one_undo_takes_back_all() {
    let row = doubtful();
    let writes = RecordingWrites::default();
    let write = write_of(&row);
    let posted = run_write(&writes, write.clone()).await.unwrap();
    assert_eq!(
        kinds(&writes),
        ["edit detail", "edit severity", "decide Confirmed"]
    );
    let outcome = after_write(&write, &posted);
    let (action, message) = outcome.undo.expect("one undo bar");
    assert_eq!(message, "Confirmed at high until it is checked.");
    let UndoAction::TakeBack { decision, edits } = action else {
        panic!("{action:?}");
    };
    check_form::take_back(&writes, &decision, &edits)
        .await
        .unwrap();
    assert_eq!(
        kinds(&writes)[3..],
        [
            format!("revoke {decision}"),
            format!("discard {}", edits[1]),
            format!("discard {}", edits[0]),
        ]
    );
    // The review timer hears of the decision, as of any other.
    assert_eq!(
        timed_decision(&posted, &row),
        Some(DetailTimed::Decided(Box::new(row)))
    );
}

#[tokio::test]
async fn a_part_that_is_refused_takes_the_earlier_ones_back() {
    let row = doubtful();
    for (refused_at, want) in [
        (0, vec![]),
        (1, vec!["edit detail", "discard edit-000001"]),
        (
            2,
            vec![
                "edit detail",
                "edit severity",
                "discard edit-000002",
                "discard edit-000001",
            ],
        ),
    ] {
        let writes = RecordingWrites::default();
        writes.refuse_one_after.set(Some(refused_at));
        let why = run_write(&writes, write_of(&row)).await.unwrap_err();
        assert_eq!(why, "This write was refused.");
        assert_eq!(kinds(&writes), want, "{refused_at}");
    }
}

#[tokio::test]
async fn a_part_that_cannot_be_taken_back_is_said() {
    let writes = RecordingWrites::default();
    *writes.refuse_after.borrow_mut() = Some(1);
    let why = run_write(&writes, write_of(&doubtful())).await.unwrap_err();
    assert!(why.contains("could not be taken back"), "{why}");
}

#[tokio::test]
async fn an_undo_after_another_decision_leaves_the_texts() {
    let writes = RecordingWrites::default();
    writes.refuse_one_after.set(Some(0));
    let edits = vec!["edit-000001".to_string()];
    check_form::take_back(&writes, "dec-000002", &edits)
        .await
        .unwrap_err();
    assert!(writes.log.borrow().is_empty());
}

/// Review 1, must-fix 1. The edit is stored and its answer is lost: the row's edits are read and
/// this Save's one is taken back with the others, for the Detail and for the severity.
#[tokio::test]
async fn an_edit_whose_answer_is_lost_is_taken_back() {
    let row = doubtful();
    for (at, back) in [
        (0, vec!["discard edit-000001"]),
        (1, vec!["discard edit-000002", "discard edit-000001"]),
    ] {
        let writes = RecordingWrites::default();
        writes.lose_answer_after.set(Some(at));
        let why = run_write(&writes, write_of(&row)).await.unwrap_err();
        assert_eq!(why, "The server did not answer.", "nothing is left to say");
        assert_eq!(kinds(&writes)[at + 1..], back, "{at}");
        // Nothing is on the row, so Save again writes all of it.
        assert!(writes.edits_on(&row.site_key).await.unwrap().is_empty());
        run_write(&writes, write_of(&row)).await.unwrap();
    }
}

/// The server keeps a text without the blanks around it: the edit is found all the same.
#[tokio::test]
async fn an_edit_of_a_detail_that_begins_with_a_blank_line_is_taken_back() {
    let mut row = doubtful();
    row.detail = format!("\n {}", row.detail);
    let writes = RecordingWrites::default();
    writes.lose_answer_after.set(Some(0));
    run_write(&writes, write_of(&row)).await.unwrap_err();
    let Written::Edit(sent) = writes.log.borrow()[0].clone() else {
        panic!("an edit");
    };
    assert!(sent.new.starts_with('\n'), "{:?}", sent.new);
    assert_eq!(kinds(&writes)[1..], ["discard edit-000001"]);
}

/// When nobody answers after that either, the words say it.
#[tokio::test]
async fn an_edit_that_may_be_saved_is_said_when_the_server_stays_away() {
    for at in [0, 1] {
        let writes = RecordingWrites::default();
        writes.lose_answer_after.set(Some(at));
        writes.away_once_lost.set(true);
        let why = run_write(&writes, write_of(&doubtful())).await.unwrap_err();
        assert!(why.contains("Look at the edits of this row"), "{at}: {why}");
    }
}

/// An edit with the same words that the row had before the Save is not this Save's.
#[tokio::test]
async fn an_edit_from_before_the_save_is_left_alone() {
    let mut row = doubtful();
    let writes = RecordingWrites::default();
    let DetailWrite::Check(first) = write_of(&row) else {
        panic!("a check");
    };
    writes.post_edit(first.edits[0].clone()).await.unwrap();
    row.edits = vec![EditView {
        id: "edit-000001".into(),
        field: EditField::Detail,
        old: String::new(),
        new: first.edits[0].new.clone(),
        reason: first.edits[0].reason.clone(),
        by: "reviewer".into(),
        at: String::new(),
        stale: false,
        current_value: String::new(),
        reapplied_from: None,
    }];
    writes.lose_answer_after.set(Some(1));
    run_write(&writes, write_of(&row)).await.unwrap_err();
    assert_eq!(kinds(&writes)[2..], ["discard edit-000002"]);
}

/// Nobody knows whether the decision was stored: the words say that too.
#[tokio::test]
async fn a_decision_that_may_be_saved_is_said() {
    let writes = RecordingWrites::default();
    *writes.refuse_after.borrow_mut() = Some(2);
    writes.away_after.set(true);
    let why = run_write(&writes, write_of(&doubtful())).await.unwrap_err();
    assert!(why.contains("Look at"), "{why}");
}

/// A row that has a check opens it as it stands, and the form does not call it proposed.
#[test]
fn the_form_opens_with_the_check_the_row_has() {
    let mut row = doubtful();
    let DetailWrite::Check(write) = write_of(&row) else {
        panic!("a check");
    };
    row.detail.clone_from(&write.edits[0].new);
    let form = mode(DetailMode::Check(Box::new(CheckDraft::for_row(&row))));
    let html = page(row, form);
    assert!(html.contains("The check this row has now."), "{html}");
    assert!(!html.contains("Proposed, please read"), "{html}");
}

#[test]
fn a_ready_question_over_a_typed_one_has_an_undo() {
    let row = doubtful();
    let mark = format!("data-control=\"{}\"", check_form::CHECK_BRING_BACK);
    let html = |draft: &CheckDraft| {
        page(
            row.clone(),
            mode(DetailMode::Check(Box::new(draft.clone()))),
        )
    };
    let typed = CheckDraft::for_row(&row).apply(&CheckAction::What("Is it cached?".into()));
    assert!(!html(&typed).contains(&mark));
    let other = typed.apply(&CheckAction::Ready(ReadyQuestion::OpenToEveryone));
    assert!(html(&other).contains(&mark));
}
