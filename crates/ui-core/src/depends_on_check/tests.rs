use super::*;
use crate::edits::{
    commit, reduce, DetailAction, DetailContext, DetailMode, DetailWrite, SEVERITIES,
};
use crate::test_support::review_fixtures::dataset_base;
use camerata_api_types::checks::record::{CheckStanding, CutShort};
use camerata_api_types::checks::wire::{AnsweredView, RowCheckView};
use camerata_api_types::edits::EditField;
use camerata_api_types::review::{EscalationState, PossibleFalsePositive, Stage2Disagreement};
use camerata_api_types::review_view::{HoldReason, MergedIntoView, Stage2View};

/// A row nobody decided, at `severity`, in `category`, with no word of a reviewer on it.
fn row(severity: &str, category: Option<&str>) -> SiteRow {
    let mut row = dataset_base().rows.remove(0);
    row.rule_id = "APP-RULE-1".into();
    row.severity = severity.into();
    row.category = category.map(str::to_string);
    row.detail = "The job writes its payload to the log.".into();
    row.stage2 = None;
    row.possible_false_positive = None;
    row.held = None;
    row.merged_into = None;
    row.thrown_out_reason = None;
    row.decision = None;
    row.stale_decision = None;
    row.check = None;
    row.stale_check = None;
    row
}

fn second_reviewer(reason: EscalationReason, why: &str, mine: Option<&str>) -> Stage2View {
    Stage2View {
        state: EscalationState::Escalated,
        reason: Some(reason),
        why: why.into(),
        stage2_rank: None,
        global_rank: None,
        over_budget_reason: None,
        outlier_reason: None,
        outlier_why: String::new(),
        subgroup_label: String::new(),
        subgroup_cause: String::new(),
        disagreements: mine
            .map(|mine| Stage2Disagreement {
                field: DisagreementField::Severity,
                stage1: "high".into(),
                mine: mine.into(),
                why: String::new(),
            })
            .into_iter()
            .collect(),
    }
}

fn unsure(why: &str) -> Option<PossibleFalsePositive> {
    PossibleFalsePositive::from_reasons(vec![FpReason::FinderUnsure])
        .map(|p| p.with_specifics([(FpReason::FinderUnsure, why.to_string())]))
}

fn results(draft: &CheckDraft) -> Vec<Option<CheckResult>> {
    draft.answers.iter().map(|a| a.result).collect()
}

fn ctx() -> DetailContext {
    DetailContext::default()
}

// ── The first text ────────────────────────────────────────────────────────────────────────

#[test]
fn each_kind_of_finding_gets_its_ready_question() {
    for (category, want) in [
        (Some("secret-exposure"), ReadyQuestion::ValueHolds),
        (Some("authorization"), ReadyQuestion::OpenToEveryone),
        (Some("authentication"), ReadyQuestion::OpenToEveryone),
        (Some("input-validation"), ReadyQuestion::PreventedElsewhere),
        (Some("injection"), ReadyQuestion::PreventedElsewhere),
        (None, ReadyQuestion::PreventedElsewhere),
    ] {
        assert_eq!(
            ReadyQuestion::for_row(&row("high", category)),
            want,
            "{category:?}"
        );
    }
    // A log rule is about the value that is logged, whatever its area; LOGIN is no log.
    let mut logged = row("high", Some("error-handling"));
    logged.rule_id = "SEC-NO-PII-IN-LOGS-1".into();
    assert_eq!(ReadyQuestion::for_row(&logged), ReadyQuestion::ValueHolds);
    logged.rule_id = "SEC-LOGIN-RATE-1".into();
    assert_eq!(
        ReadyQuestion::for_row(&logged),
        ReadyQuestion::PreventedElsewhere
    );
    // Escalated because anyone can reach it: that is the question, whatever the rule.
    let mut open = row("high", Some("input-validation"));
    open.stage2 = Some(second_reviewer(
        EscalationReason::UnauthenticatedReach,
        "no login in front",
        None,
    ));
    assert_eq!(ReadyQuestion::for_row(&open), ReadyQuestion::OpenToEveryone);
}

/// The approved questions, ways to check and answers, word for word.
#[test]
fn the_ready_questions_are_the_approved_ones() {
    let all: Vec<_> = ReadyQuestion::ALL
        .iter()
        .map(|r| (r.question(), r.how(), r.answers()))
        .collect();
    assert_eq!(
        all,
        [
            (
                "What can this value hold?",
                "Look at every place that sets this value and list what it can hold.",
                [
                    "Something others must not see",
                    "Only harmless values today"
                ],
            ),
            (
                "Is this meant to be open to everyone?",
                "Ask the person who decides what the product offers without a login.",
                ["No", "Yes"],
            ),
            (
                "Is this already prevented somewhere else?",
                "Look at the code that runs before this line, up to where the input comes in.",
                ["No", "Yes"],
            ),
        ]
    );
}

#[test]
fn the_finders_doubt_follows_the_question_and_the_second_reviewers_stands_in_for_it() {
    let mut r = row("high", Some("secret-exposure"));
    assert_eq!(CheckDraft::for_row(&r).what, "What can this value hold?");
    r.stage2 = Some(second_reviewer(
        EscalationReason::NeedsMoreCode,
        "The code that queues the job was not shown.",
        None,
    ));
    let draft = CheckDraft::for_row(&r);
    assert_eq!(
        draft.what,
        "What can this value hold? The code that queues the job was not shown."
    );
    assert!(draft.what_from().contains("second reviewer"));
    r.possible_false_positive = unsure("The file does not show what the payload holds.");
    let draft = CheckDraft::for_row(&r);
    assert_eq!(
        draft.what,
        "What can this value hold? The file does not show what the payload holds."
    );
    assert!(draft.what_from().contains("finder"));
    // A reason that is not about missing code says nothing about the open question.
    r.possible_false_positive = None;
    r.stage2 = Some(second_reviewer(
        EscalationReason::UnauthenticatedReach,
        "Anyone can call it.",
        None,
    ));
    assert_eq!(
        CheckDraft::for_row(&r).what,
        "Is this meant to be open to everyone?"
    );
}

#[test]
fn the_answers_start_with_both_severities_and_the_highest_counts() {
    let mut r = row("medium", Some("secret-exposure"));
    assert_eq!(
        results(&CheckDraft::for_row(&r)),
        [Some(CheckResult::Medium), Some(CheckResult::Low)]
    );
    // The second reviewer rates it higher: the worse answer still comes first, and counts.
    r.stage2 = Some(second_reviewer(
        EscalationReason::NeedsMoreCode,
        "",
        Some("critical"),
    ));
    let draft = CheckDraft::for_row(&r);
    assert_eq!(
        results(&draft),
        [Some(CheckResult::Critical), Some(CheckResult::Medium)]
    );
    assert_eq!(draft.until(), Some(CheckResult::Critical));
}

#[test]
fn no_problem_is_never_a_start() {
    for severity in SEVERITIES.iter().chain(&["info", ""]) {
        for category in [None, Some("secret-exposure"), Some("authorization")] {
            let draft = CheckDraft::for_row(&row(severity, category));
            assert!(
                !results(&draft).contains(&Some(CheckResult::NoProblem)),
                "{severity}"
            );
        }
    }
    // Below low there is no severity, so the reviewer has to say what the answer means.
    let low = CheckDraft::for_row(&row("low", None));
    assert_eq!(results(&low), [Some(CheckResult::Low), None]);
    assert!(low.check().unwrap_err().contains("what each answer means"));
}

#[test]
fn the_filled_in_form_can_be_saved_as_it_is() {
    for severity in ["critical", "high", "medium"] {
        for category in [None, Some("secret-exposure"), Some("authorization")] {
            assert!(CheckDraft::for_row(&row(severity, category))
                .check()
                .is_ok());
        }
    }
}

// ── The form ──────────────────────────────────────────────────────────────────────────────

#[test]
fn another_ready_question_changes_the_texts_and_keeps_the_results() {
    let mut r = row("high", Some("secret-exposure"));
    r.possible_false_positive = unsure("Unknown.");
    let draft = CheckDraft::for_row(&r)
        .apply(&CheckAction::AddAnswer)
        .apply(&CheckAction::Ready(ReadyQuestion::OpenToEveryone));
    assert_eq!(draft.what, "Is this meant to be open to everyone? Unknown.");
    assert_eq!(draft.how, ReadyQuestion::OpenToEveryone.how());
    assert_eq!(draft.answers.len(), 2);
    assert_eq!(draft.answers[0].text, "No");
    assert_eq!(
        results(&draft),
        [Some(CheckResult::High), Some(CheckResult::Medium)]
    );
}

#[test]
fn the_severity_that_counts_follows_the_answers() {
    let draft = CheckDraft::for_row(&row("high", None));
    let picked = draft.apply(&CheckAction::Until(CheckResult::Medium));
    assert_eq!(picked.until(), Some(CheckResult::Medium));
    // No answer leads to medium any more: the highest counts again.
    let changed = picked.apply(&CheckAction::Result(1, Some(CheckResult::NoProblem)));
    assert_eq!(changed.until(), Some(CheckResult::High));
    assert_eq!(changed.until_choices(), [CheckResult::High]);
}

#[test]
fn a_check_has_two_or_three_answers() {
    let draft = CheckDraft::for_row(&row("high", None));
    let two = draft.apply(&CheckAction::RemoveAnswer(0));
    assert_eq!(two.answers.len(), 2);
    let three = two
        .apply(&CheckAction::AddAnswer)
        .apply(&CheckAction::AddAnswer);
    assert_eq!(three.answers.len(), 3);
    assert!(three.check().is_err(), "the third has no words yet");
    assert_eq!(three.apply(&CheckAction::RemoveAnswer(2)).answers.len(), 2);
}

// ── Which rows take one ───────────────────────────────────────────────────────────────────

#[test]
fn a_row_held_for_another_reason_refuses_the_form_and_says_why() {
    for hold in HoldReason::ALL {
        let mut r = row("high", None);
        r.held = Some(hold);
        let opened = reduce(DetailMode::Viewing, &DetailAction::BeginCheck, &r, &ctx());
        if hold.needs_own_decision() {
            assert_eq!(refused(&r), None, "{hold:?}");
            assert!(matches!(opened, DetailMode::Check(_)), "{hold:?}");
        } else {
            assert!(refused(&r).expect("why").contains(hold.phrase()));
            assert_eq!(opened, DetailMode::Viewing, "{hold:?}");
        }
    }
    let mut merged = row("high", None);
    merged.merged_into = Some(MergedIntoView {
        key: "other".into(),
        label: "a.ts:3".into(),
        rule_id: String::new(),
        group_id: String::new(),
    });
    assert!(refused(&merged).is_some());
    let mut out = row("high", None);
    out.thrown_out_reason = Some("junk".into());
    assert!(refused(&out).is_some());
}

// ── What Save writes ──────────────────────────────────────────────────────────────────────

fn saved(draft: CheckDraft, r: &SiteRow) -> CheckWrite {
    match commit(&DetailMode::Check(Box::new(draft)), r, &ctx(), "insp-1") {
        Ok(DetailWrite::Check(w)) => *w,
        other => panic!("{other:?}"),
    }
}

#[test]
fn save_is_one_request_with_the_check_its_severity_and_a_confirmed_on_this_row_only() {
    let mut r = row("medium", Some("secret-exposure"));
    r.stage2 = Some(second_reviewer(
        EscalationReason::NeedsMoreCode,
        "",
        Some("high"),
    ));
    let write = saved(CheckDraft::for_row(&r), &r);
    let req = &write.req;
    assert_eq!(req.question.what, "What can this value hold?");
    assert_eq!(req.question.how, ReadyQuestion::ValueHolds.how());
    assert_eq!(
        req.question.answers,
        [
            CheckAnswer {
                text: "Something others must not see".into(),
                result: CheckResult::High
            },
            CheckAnswer {
                text: "Only harmless values today".into(),
                result: CheckResult::Medium
            },
        ]
    );
    assert_eq!(req.until, Some(CheckResult::High));
    assert_eq!(req.decision.state, DecisionState::Confirmed);
    assert_eq!(req.decision.key, r.site_key);
    assert_eq!(
        req.decision.scope,
        camerata_api_types::decisions::Scope::Site
    );
    assert_eq!(write.done, "Confirmed at high until it is checked.");
}

#[test]
fn a_convention_and_a_package_advisory_refuse_the_form() {
    let mut advisory = row("high", None);
    advisory.rule_id = PACKAGE_ADVISORY_RULE.into();
    assert_eq!(refused(&advisory).as_deref(), Some(NOT_A_PROBLEM));
    let mut convention = row("medium", None);
    convention.kind = Some(FindingKind::NoConvention(
        camerata_api_types::audit::NoConventionKind {
            observed_options: Vec::new(),
            left_to_client: false,
        },
    ));
    assert_eq!(refused(&convention).as_deref(), Some(NOT_A_PROBLEM));
    let mut problem = row("medium", None);
    problem.kind = Some(FindingKind::Defect);
    assert_eq!(refused(&problem), None);
}

#[test]
fn the_text_of_an_earlier_check_in_the_detail_is_named() {
    let mut r = row("high", None);
    assert_eq!(detail_has_a_check(&r), None);
    r.detail = format!("It logs.\n\n{CHECK_FIRST} Is it cached?");
    assert!(detail_has_a_check(&r).is_some());
}

// ── The check a row has ───────────────────────────────────────────────────────────────────

fn question() -> CheckQuestion {
    let answer = |text: &str, result| CheckAnswer {
        text: text.into(),
        result,
    };
    CheckQuestion {
        what: "Can the payload hold a working link?".into(),
        how: "Read every caller.".into(),
        answers: vec![
            answer("A working link", CheckResult::High),
            answer("Only names", CheckResult::NoProblem),
        ],
    }
}

/// `row` with a check `chk-1` at `standing`, one of `group`.
fn checked(severity: &str, standing: CheckStanding, group: &[&str]) -> SiteRow {
    let mut r = row(severity, None);
    r.check = Some(RowCheckView {
        id: "chk-1".into(),
        standing,
        question: question(),
        group: group.iter().map(|id| id.to_string()).collect(),
        answered: None,
        cut_short: None,
        problem: String::new(),
    });
    r
}

#[test]
fn the_form_opens_with_the_open_check_of_the_row() {
    let r = checked("high", CheckStanding::Open, &[]);
    let draft = CheckDraft::for_row(&r);
    assert_eq!(draft.check(), Ok((question(), CheckResult::High)));
    assert!(draft.saved);
    // An answered one is over: a new check starts from the ready question.
    let done = checked("high", CheckStanding::Answered, &[]);
    assert_eq!(
        CheckDraft::for_row(&done).what,
        ReadyQuestion::for_row(&done).question()
    );
}

#[test]
fn an_answer_needs_a_pick_and_a_name_and_goes_to_the_whole_group_unless_told_otherwise() {
    use answer::{answer_write, AnswerAction as Do, AnswerForm};
    let r = checked("high", CheckStanding::Open, &["chk-1", "chk-2"]);
    let form = AnswerForm::for_row(&r).expect("an open check");
    assert!(answer_write(&form, &r).unwrap_err().contains("Pick"));
    let form = form.apply(&Do::Pick(0));
    assert!(answer_write(&form, &r).unwrap_err().contains("who said it"));
    let form = form
        .apply(&Do::SaidBy(" The product owner ".into()))
        .apply(&Do::Note(" By phone. ".into()));
    let all = answer_write(&form, &r).unwrap();
    assert_eq!(all.req.checks, ["chk-1", "chk-2"]);
    assert_eq!(all.req.answer, 0);
    assert_eq!(all.req.said_by, "The product owner");
    assert_eq!(all.req.note, "By phone.");
    assert_eq!(all.done, "Checked. 2 rows are high.");
    let one = form.apply(&Do::ForAll(false)).apply(&Do::Pick(1));
    let one = answer_write(&one, &r).unwrap();
    assert_eq!(one.req.checks, ["chk-1"]);
    assert_eq!(one.done, "Checked. The row is ruled out.");
    for standing in [CheckStanding::Answered, CheckStanding::Unfinished] {
        assert_eq!(AnswerForm::for_row(&checked("high", standing, &[])), None);
    }
}

#[test]
fn a_step_is_only_for_the_checks_that_stand_there() {
    use answer::{step_request, CheckStep};
    let group = ["chk-1", "chk-2"];
    let open = checked("high", CheckStanding::Open, &group);
    let back = step_request(CheckStep::TakeBack, &open).unwrap();
    assert_eq!(
        (back.checks, back.answer),
        (vec!["chk-1".to_string()], false)
    );
    assert_eq!(step_request(CheckStep::UndoAnswer, &open), None);
    assert_eq!(step_request(CheckStep::Finish, &open), None);
    let answered = checked("high", CheckStanding::Answered, &[]);
    assert!(
        step_request(CheckStep::UndoAnswer, &answered)
            .unwrap()
            .answer
    );
    assert_eq!(step_request(CheckStep::TakeBack, &answered), None);
    // One press finishes or undoes the whole group that was cut short.
    let cut = checked("high", CheckStanding::Unfinished, &group);
    for step in [CheckStep::Finish, CheckStep::UndoUnfinished] {
        assert_eq!(step_request(step, &cut).unwrap().checks, group);
    }
    // What the undo of a cut short check says depends on what was cut short.
    for (cut_short, says) in [
        (CutShort::Check, "The check is taken back"),
        (CutShort::UndoOfCheck, "The check is taken back"),
        (CutShort::Answer, "The answer is taken back"),
        (CutShort::UndoOfAnswer, "The answer is taken back"),
    ] {
        let mut row = cut.clone();
        row.check.as_mut().unwrap().cut_short = Some(cut_short);
        assert!(answer::step_done(CheckStep::UndoUnfinished, &row).starts_with(says));
        let steps = answer::steps_of(row.check.as_ref().unwrap());
        assert_eq!(steps.contains(&CheckStep::Finish), !cut_short.is_undo());
    }
}

#[test]
fn an_answer_of_an_earlier_inspection_says_so() {
    let mut r = checked("high", CheckStanding::Answered, &[]);
    r.check.as_mut().unwrap().answered = Some(AnsweredView {
        answer: "A working link".into(),
        result: CheckResult::High,
        said_by: "The product owner".into(),
        note: String::new(),
        at: "2026-11-05T10:00:00Z".into(),
        earlier_inspection: Some("2026-11-01T10:00:00Z".into()),
    });
    let lines = answer::check_lines(&r).join("\n");
    for part in [
        "Checked: A working link",
        "The product owner said so",
        "This answer is from the inspection of",
    ] {
        assert!(lines.contains(part), "{lines}");
    }
    r.check
        .as_mut()
        .unwrap()
        .answered
        .as_mut()
        .unwrap()
        .earlier_inspection = None;
    assert!(!answer::check_lines(&r)
        .join("\n")
        .contains("This answer is from"));
}

// ── A group ───────────────────────────────────────────────────────────────────────────────

fn plan_of(rows: &[SiteRow]) -> crate::tree::batch::BatchPlan {
    crate::tree::batch::batch_plan(
        "sub:X/1",
        &DecisionState::Confirmed,
        rows,
        &Default::default(),
    )
}

fn group_rows(severities: &[&str]) -> Vec<SiteRow> {
    severities
        .iter()
        .enumerate()
        .map(|(at, severity)| {
            let mut r = row(severity, None);
            r.site_key = format!("k{at}");
            r.markers = Vec::new();
            r
        })
        .collect()
}

#[test]
fn a_group_whose_rows_differ_starts_with_each_rows_own_severity() {
    use group::group_write;
    let rows = group_rows(&["medium", "high", "medium"]);
    let plan = plan_of(&rows);
    assert_eq!(plan.keys.len(), 3, "{plan:?}");
    let draft = CheckDraft::for_group(&plan, &rows).unwrap();
    let of = draft.group.clone().unwrap();
    assert_eq!(of.severities, "1 high, 2 medium");
    assert!(of.differ && of.keep_own);
    let write = group_write(&draft, &plan, "insp-1").unwrap();
    assert_eq!(write.req.until, None);
    assert_eq!(write.req.decision.reason, write.req.question.what);
    assert!(
        write.done.contains("each at its own severity"),
        "{}",
        write.done
    );
    // A severity picked is for all of them, and "keep" takes that back.
    let picked = draft.apply(&CheckAction::Until(CheckResult::High));
    assert_eq!(
        group_write(&picked, &plan, "insp-1").unwrap().req.until,
        Some(CheckResult::High)
    );
    assert!(picked.apply(&CheckAction::KeepOwn).keeps_own());
}

#[test]
fn a_group_of_one_severity_asks_for_one() {
    let rows = group_rows(&["high", "high"]);
    let plan = plan_of(&rows);
    let draft = CheckDraft::for_group(&plan, &rows).unwrap();
    assert!(!draft.keeps_own());
    let write = group::group_write(&draft, &plan, "insp-1").unwrap();
    assert_eq!(write.req.until, Some(CheckResult::High));
    assert_eq!(
        write.done,
        "2 rows confirmed at high until this is checked."
    );
}

#[test]
fn one_check_covers_a_fix_or_a_rule_group_only() {
    for (node, can) in [("fix:abc", true), ("sub:X/1", true), ("rule:X", false)] {
        assert_eq!(group::can_cover(node), can, "{node}");
    }
}

#[test]
fn a_form_that_is_not_ready_writes_nothing() {
    let r = row("high", None);
    let draft = CheckDraft::for_row(&r).apply(&CheckAction::How(String::new()));
    let why = commit(&DetailMode::Check(Box::new(draft)), &r, &ctx(), "insp-1").unwrap_err();
    assert!(why.contains("how to check"), "{why}");
}

// ── Use in Detail ─────────────────────────────────────────────────────────────────────────

#[test]
fn a_note_goes_below_the_detail_and_nothing_is_saved_by_itself() {
    let r = row("high", None);
    let note = "The file does not show what the payload holds.";
    let open = reduce(
        DetailMode::Viewing,
        &DetailAction::UseNote(note.into()),
        &r,
        &ctx(),
    );
    let DetailMode::Edit(draft) = &open else {
        panic!("{open:?}");
    };
    assert_eq!(draft.field, EditField::Detail);
    assert_eq!(draft.value, format!("{}\n\n{note}", r.detail));
    assert_eq!(draft.reason, "Taken from a reviewer's note");
    assert_eq!(
        reduce(open, &DetailAction::Cancel, &r, &ctx()),
        DetailMode::Viewing
    );
    assert_eq!(with_note("  ", note), note);
}

#[test]
fn the_notes_are_the_reviewers_words_without_their_grades() {
    let mut r = row("high", None);
    r.stage1.real = "yes".into();
    r.stage1.reason = " It is a literal. ".into();
    let mut s2 = second_reviewer(EscalationReason::NeedsMoreCode, "Not shown.", Some("low"));
    s2.disagreements[0].why = "Only a date.".into();
    r.stage2 = Some(s2);
    r.possible_false_positive = unsure("Unknown.");
    use crate::edits::{finder_note, stage1_note, stage2_note};
    assert_eq!(stage1_note(&r).as_deref(), Some("It is a literal."));
    assert_eq!(
        stage2_note(&r).as_deref(),
        Some("Not shown.\n\nOnly a date.")
    );
    assert_eq!(finder_note(&r).as_deref(), Some("Unknown."));
    assert_eq!(stage2_note(&row("high", None)), None);
}

// ── The check a row has already ───────────────────────────────────────────────────────────

/// The Detail of `row` with the check as text, the way it was saved before the app kept checks of
/// their own.
fn as_text(draft: &CheckDraft, row: &SiteRow) -> String {
    let (check, until) = draft.check().expect("a whole check");
    let others = row.detail.split("\n\n");
    let others: Vec<_> = others.filter(|p| !p.starts_with(CHECK_FIRST)).collect();
    with_note(&others.join("\n\n"), &check.paragraph(until.word()))
}

/// `D` on a row whose check was saved as text opens that check, also with a question of several sentences, three
/// answers, a sentence after an answer and a severity that is not the highest.
#[test]
fn a_row_with_a_check_opens_it_as_it_stands() {
    let mut r = row("high", None);
    let draft = CheckDraft::for_row(&r)
        .apply(&CheckAction::What(
            "Can the payload hold a link? The file does not show it.".into(),
        ))
        .apply(&CheckAction::How("Ask whoever queues the job.".into()))
        .apply(&CheckAction::AddAnswer)
        .apply(&CheckAction::Answer(
            0,
            "Yes, a working one. It is logged too.".into(),
        ))
        .apply(&CheckAction::Answer(1, "Only an old one".into()))
        .apply(&CheckAction::Answer(2, "API names only".into()))
        .apply(&CheckAction::Result(0, Some(CheckResult::Critical)))
        .apply(&CheckAction::Result(1, Some(CheckResult::Medium)))
        .apply(&CheckAction::Result(2, Some(CheckResult::NoProblem)))
        .apply(&CheckAction::Until(CheckResult::Medium));
    r.detail = as_text(&draft, &r);
    r.severity = "medium".into();
    let open = CheckDraft::for_row(&r);
    assert!(open.saved);
    assert_eq!((&open.what, &open.how), (&draft.what, &draft.how));
    assert_eq!(open.answers, draft.answers);
    assert_eq!(open.until(), Some(CheckResult::Medium));
    assert_eq!(open.what_from(), "The check this row has now.");
    assert_eq!(as_text(&open, &r), r.detail, "nothing has changed");
}

#[test]
fn every_ready_question_is_read_back_and_a_changed_paragraph_is_not() {
    for ready in ReadyQuestion::ALL {
        let mut r = row("high", None);
        let draft = CheckDraft::for_row(&r).apply(&CheckAction::Ready(ready));
        let detail = as_text(&draft, &r);
        r.detail = format!("{detail}\n\nA line below.");
        let open = CheckDraft::for_row(&r);
        assert!(open.saved, "{ready:?}");
        assert_eq!((&open.what, &open.how), (&draft.what, &draft.how));
        assert_eq!(open.answers, draft.answers);
        r.detail = format!("{detail} And a sentence by hand.");
        assert!(!CheckDraft::for_row(&r).saved, "{ready:?}");
        r.detail = "Check this first: the log.".into();
        assert!(!CheckDraft::for_row(&r).saved);
    }
}

/// A ready question takes the place of typed texts only with a way back, also after a second one.
#[test]
fn a_ready_question_keeps_what_it_took_the_place_of() {
    let r = row("high", None);
    let start = CheckDraft::for_row(&r);
    let ready = |d: CheckDraft, q| d.apply(&CheckAction::Ready(q));
    assert_eq!(
        ready(start.clone(), ReadyQuestion::OpenToEveryone).replaced,
        None,
        "nothing of the reviewer's was there"
    );
    let typed = start
        .apply(&CheckAction::What("Is it cached?".into()))
        .apply(&CheckAction::AddAnswer)
        .apply(&CheckAction::Answer(2, "Sometimes".into()));
    let twice = ready(
        ready(typed.clone(), ReadyQuestion::OpenToEveryone),
        ReadyQuestion::ValueHolds,
    );
    assert!(twice.what.starts_with("What can this value hold?"));
    let back = twice.apply(&CheckAction::BringBack);
    assert_eq!((&back.what, &back.answers), (&typed.what, &typed.answers));
    assert_eq!(back.replaced, None);
}
