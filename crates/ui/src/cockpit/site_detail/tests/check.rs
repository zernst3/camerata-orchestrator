//! "Depends on a check" and "Use in Detail": what the pane draws, the one request Save sends, the
//! check on the row with its answer, and what each undo names.

use super::*;
use camerata_api_types::checks::record::{CheckStanding, CutShort};
use camerata_api_types::checks::wire::{AnsweredView, ChecksReq, RowCheckView, StaleCheckView};
use camerata_api_types::checks::CheckResult;
use camerata_api_types::review::{FpReason, PossibleFalsePositive};
use camerata_ui_core::depends_on_check::answer::{AnswerAction, CheckStep};
use camerata_ui_core::depends_on_check::{CheckAction, CheckDraft, ReadyQuestion};

/// A row whose check changes its severity.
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

/// A row with a stale decision waiting.
fn stale_decided() -> SiteRow {
    let mut row = doubtful();
    row.decision = None;
    row.stale_decision = camerata_ui_core::test_support::review_fixtures::dataset_base()
        .rows
        .iter()
        .find_map(|r| r.stale_decision.clone())
        .map(|mut d| {
            d.state = camerata_api_types::decisions::DecisionState::Confirmed;
            d
        });
    assert!(row.stale_decision.is_some());
    row
}

fn write_of(row: &SiteRow) -> DetailWrite {
    commit(
        &DetailMode::Check(Box::new(raised(row))),
        row,
        &ctx(),
        "insp-1",
    )
    .expect("the form is ready")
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
async fn save_is_one_request_and_one_undo_takes_the_whole_check_back() {
    let row = doubtful();
    let writes = RecordingWrites::default();
    let write = write_of(&row);
    let posted = run_write(&writes, write.clone()).await.unwrap();
    let log = writes.log.borrow().clone();
    let [Written::Check(req)] = log.as_slice() else {
        panic!("{log:?}");
    };
    assert_eq!(req.until, Some(CheckResult::High));
    assert_eq!(req.decision.key, row.site_key);
    let (action, message) = after_write(&write, &posted).undo.expect("one undo bar");
    assert_eq!(message, "Confirmed at high until it is checked.");
    assert_eq!(
        action,
        UndoAction::Checks(ChecksReq {
            checks: vec!["chk-000001".into()],
            answer: false
        })
    );
    // The review timer hears of the decision, as of any other.
    assert_eq!(
        timed_decision(&posted, &row),
        Some(DetailTimed::Decided(Box::new(row)))
    );
}

#[tokio::test]
async fn a_refusal_comes_back_in_the_servers_words() {
    let writes = RecordingWrites::default();
    writes.refuse_one_after.set(Some(0));
    let why = run_write(&writes, write_of(&doubtful())).await.unwrap_err();
    assert_eq!(why, "This write was refused.");
    assert!(writes.log.borrow().is_empty());
}

/// Nobody knows whether it was stored: the words say it, for the check and for its answer.
#[tokio::test]
async fn a_check_whose_answer_is_lost_is_said_to_be_perhaps_saved() {
    let writes = RecordingWrites::default();
    writes.away.set(true);
    let row = checked(CheckStanding::Open);
    let answer = AnswerAction::Pick(1);
    let form = reduce(
        DetailMode::Viewing,
        &DetailAction::BeginAnswer,
        &row,
        &ctx(),
    );
    let form = reduce(form, &DetailAction::Answer(answer), &row, &ctx());
    let who = AnswerAction::SaidBy("The team of the service".into());
    let form = reduce(form, &DetailAction::Answer(who), &row, &ctx());
    let answer = commit(&form, &row, &ctx(), "insp-1").expect("complete");
    for write in [write_of(&doubtful()), answer] {
        let why = run_write(&writes, write).await.unwrap_err();
        assert!(why.contains("may be saved"), "{why}");
    }
}

/// A row that has a check opens it as it stands, and the form does not call it proposed.
#[test]
fn the_form_opens_with_the_check_the_row_has() {
    let mut row = doubtful();
    let (check, _) = raised(&row).check().expect("a whole check");
    row.detail = check.paragraph("high");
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

// ── The check on the row ──────────────────────────────────────────────────────────────────

fn checked(standing: CheckStanding) -> SiteRow {
    let mut row = doubtful();
    row.severity = "high".into();
    row.check = Some(RowCheckView {
        id: "chk-1".into(),
        standing,
        question: raised(&doubtful()).check().expect("a check").0,
        group: vec!["chk-1".into(), "chk-2".into()],
        answered: None,
        cut_short: None,
        problem: String::new(),
    });
    if standing == CheckStanding::Answered {
        let check = row.check.as_mut().unwrap();
        check.group = Vec::new();
        check.answered = Some(AnsweredView {
            answer: "Something others must not see".into(),
            result: CheckResult::High,
            said_by: "The product owner".into(),
            note: String::new(),
            at: "2026-11-05T10:00:00Z".into(),
            earlier_inspection: None,
        });
    }
    row
}

fn has(html: &str, control: &str) -> bool {
    html.contains(&format!("data-control=\"{control}\""))
}

#[test]
fn a_row_shows_its_check_and_the_steps_that_fit_where_it_stands() {
    let open = page(checked(CheckStanding::Open), DetailPanel::default());
    clean(&open);
    for text in [
        "The file does not show what the payload holds.",
        "If something others must not see: high.",
        "Until this is checked, we rate it high.",
        "open on 2 rows",
    ] {
        assert!(open.contains(text), "{text}: {open}");
    }
    assert!(has(&open, row_check::RECORD_ANSWER) && has(&open, "check-undo"));

    let answered = page(checked(CheckStanding::Answered), DetailPanel::default());
    assert!(answered.contains("Checked: Something others must not see"));
    assert!(answered.contains("The product owner said so"));
    assert!(has(&answered, "check-undo-answer"));
    assert!(!has(&answered, row_check::RECORD_ANSWER));

    let cut = page(checked(CheckStanding::Unfinished), DetailPanel::default());
    assert!(has(&cut, "check-finish") && has(&cut, "check-undo-unfinished"));
    assert!(!has(&cut, row_check::RECORD_ANSWER));
    // A part of it is gone, so an undo has only its rest left.
    let mut half = checked(CheckStanding::Unfinished);
    let check = half.check.as_mut().unwrap();
    check.cut_short = Some(CutShort::UndoOfAnswer);
    check.problem = CutShort::UndoOfAnswer.words().to_string();
    let half = page(half, DetailPanel::default());
    assert!(!has(&half, "check-finish") && has(&half, "check-undo-unfinished"));
    assert!(half.contains("Undo the rest"), "{half}");
    // A row without a check has none of it.
    assert!(!has(
        &page(doubtful(), DetailPanel::default()),
        row_check::ROW_CHECK
    ));
}

#[tokio::test]
async fn the_answer_is_picked_with_who_said_it_and_its_undo_opens_the_check_again() {
    let row = checked(CheckStanding::Open);
    let mut open = reduce(
        DetailMode::Viewing,
        &DetailAction::BeginAnswer,
        &row,
        &ctx(),
    );
    let html = page(row.clone(), mode(open.clone()));
    clean(&html);
    assert!(
        html.contains("Only harmless values today: medium"),
        "{html}"
    );
    assert!(html.contains("For all 2 rows"), "{html}");
    assert!(commit(&open, &row, &ctx(), "insp-1").is_err());
    for change in [
        AnswerAction::Pick(1),
        AnswerAction::SaidBy("The product owner".into()),
    ] {
        open = reduce(open, &DetailAction::Answer(change), &row, &ctx());
    }
    let write = commit(&open, &row, &ctx(), "insp-1").expect("complete");
    let writes = RecordingWrites::default();
    let posted = run_write(&writes, write.clone()).await.unwrap();
    let log = writes.log.borrow().clone();
    let [Written::CheckAnswer(req)] = log.as_slice() else {
        panic!("{log:?}");
    };
    assert_eq!((req.answer, req.checks.len()), (1, 2));
    let (action, _) = after_write(&write, &posted).undo.expect("an undo bar");
    let UndoAction::Checks(undo) = action else {
        panic!("{action:?}");
    };
    assert!(undo.answer);
    assert_eq!(undo.checks, ["chk-1", "chk-2"]);
}

#[tokio::test]
async fn each_step_sends_its_own_request() {
    let writes = RecordingWrites::default();
    for (standing, step) in [
        (CheckStanding::Open, CheckStep::TakeBack),
        (CheckStanding::Answered, CheckStep::UndoAnswer),
        (CheckStanding::Unfinished, CheckStep::Finish),
        (CheckStanding::Unfinished, CheckStep::UndoUnfinished),
    ] {
        row_check::run_step(&writes, &checked(standing), step)
            .await
            .unwrap();
    }
    let req = |ids: &[&str], answer| ChecksReq {
        checks: ids.iter().map(|i| i.to_string()).collect(),
        answer,
    };
    assert_eq!(
        *writes.log.borrow(),
        [
            Written::UndoChecks(req(&["chk-1"], false)),
            Written::UndoChecks(req(&["chk-1"], true)),
            Written::FinishChecks(req(&["chk-1", "chk-2"], false)),
            Written::UndoChecks(req(&["chk-1", "chk-2"], false)),
        ]
    );
    // The row changed since it was drawn: nothing is sent.
    let gone = row_check::run_step(&writes, &doubtful(), CheckStep::TakeBack).await;
    assert!(gone.unwrap_err().contains("changed"));
    assert_eq!(writes.log.borrow().len(), 4);
}

#[tokio::test]
async fn a_stale_decision_brings_its_check_with_it() {
    let mut row = stale_decided();
    row.stale_check = Some(StaleCheckView {
        id: "chk-9".into(),
        what: "Can it hold a link?".into(),
        answer_goes: false,
    });
    let writes = RecordingWrites::default();
    let outcome = reapply_stale_decision(&writes, &row, "insp-2")
        .await
        .unwrap();
    let said = |o: &Outcome| o.undo.as_ref().map(|(_, m)| m.clone()).unwrap();
    assert!(said(&outcome).contains("Its check came with it."));
    let log = writes.log.borrow().clone();
    let [Written::UseCheckAgain(req)] = log.as_slice() else {
        panic!("{log:?}");
    };
    assert_eq!(req.check, "chk-9");
    assert_eq!(req.decision.key, row.site_key);
    assert!(matches!(outcome.undo, Some((UndoAction::Checks(_), _))));

    // An answer that was being taken back stays behind, and the pane says so before and after.
    let line = |row: &SiteRow| decision_line(row, &DetailContext::default()).text;
    assert!(!line(&row).contains("without it"));
    row.stale_check.as_mut().unwrap().answer_goes = true;
    assert!(line(&row).contains("Reapply brings the check back without it"));
    let outcome = reapply_stale_decision(&writes, &row, "insp-2")
        .await
        .unwrap();
    assert!(said(&outcome).contains("open again, without its answer"));
}
