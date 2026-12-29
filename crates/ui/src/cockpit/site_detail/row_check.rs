//! The check of a row in the site detail: what is asked, the answer when it is in, and the form
//! "Record the answer". What they say and send is `camerata_ui_core::depends_on_check::answer`.

use camerata_api_types::checks::record::CheckStanding;
use camerata_api_types::checks::wire::UseCheckAgainReq;
use camerata_ui::review_io::ReviewWrites;
use camerata_ui_core::depends_on_check::answer::{
    check_lines, step_request, AnswerAction, AnswerForm, CheckStep, RECORD,
};
use camerata_ui_core::edits::{
    reapply_decision_request, reapply_done_message, DetailAction, UndoAction,
};
use dioxus::prelude::*;

use super::{
    key_in_field, DetailEvent, DetailNotice, FormFooter, Outcome, SiteRow, DETAIL_FORM_ID,
};

/// The `data-control` marks of the check, its buttons and the answer's form.
pub(crate) const ROW_CHECK: &str = "site-detail-row-check";
pub(crate) const RECORD_ANSWER: &str = "check-record-answer";
pub(crate) const ANSWER_WHO: &str = "check-answer-who";

/// The label and the `data-control` mark of a step's button.
fn step_button(step: CheckStep) -> (&'static str, &'static str) {
    match step {
        CheckStep::UndoAnswer => ("Undo the answer", "check-undo-answer"),
        CheckStep::TakeBack => ("Undo the check", "check-undo"),
        CheckStep::Finish => ("Finish it", "check-finish"),
        CheckStep::UndoUnfinished => ("Undo it", "check-undo-unfinished"),
    }
}

/// What the row's check says, with what can be done about it.
#[component]
pub(super) fn RowCheckLines(row: SiteRow, on_event: Callback<DetailEvent>) -> Element {
    let Some(check) = row.check.clone() else {
        return rsx! {};
    };
    let (label, steps): (&str, &[CheckStep]) = match check.standing {
        CheckStanding::Open => ("Check open", &[CheckStep::TakeBack]),
        CheckStanding::Answered => ("Check", &[CheckStep::UndoAnswer]),
        CheckStanding::Unfinished => (
            "Check cut short",
            &[CheckStep::Finish, CheckStep::UndoUnfinished],
        ),
    };
    rsx! {
        div { class: "site-detail-line site-detail-row-check", "data-control": ROW_CHECK,
            span { class: "site-detail-label", "{label}" }
            div { class: "site-detail-value",
                for (at , line) in check_lines(&row).into_iter().enumerate() {
                    p { key: "{at}", "{line}" }
                }
                div { class: "site-detail-check-until",
                    if check.is_open() {
                        button {
                            class: "btn-edit-sm",
                            "data-control": RECORD_ANSWER,
                            title: "Somebody has checked it: record what came out",
                            onclick: move |_| on_event.call(DetailEvent::Form(DetailAction::BeginAnswer)),
                            "{RECORD}"
                        }
                    }
                    for step in steps.iter().copied() {
                        button {
                            key: "{step_button(step).1}",
                            class: "btn-edit-sm",
                            "data-control": step_button(step).1,
                            onclick: move |_| on_event.call(DetailEvent::Check(step)),
                            "{step_button(step).0}"
                        }
                    }
                }
            }
        }
    }
}

/// The form "Record the answer".
#[component]
pub(super) fn AnswerFormView(
    form: AnswerForm,
    row: SiteRow,
    on_event: Callback<DetailEvent>,
) -> Element {
    let change =
        move |action: AnswerAction| on_event.call(DetailEvent::Form(DetailAction::Answer(action)));
    let commit = Callback::new(move |()| on_event.call(DetailEvent::Commit));
    let cancel = Callback::new(move |()| on_event.call(DetailEvent::Cancel));
    let Some(check) = row.check.clone() else {
        return rsx! {};
    };
    let of_group = check.group.len();
    rsx! {
        div { class: "queue-reason-prompt site-detail-form site-detail-check-form", id: "{DETAIL_FORM_ID}",
            span { class: "rule-modal-label", "{RECORD}" }
            p { class: "site-detail-check-from", "{check.question.what}" }
            div { class: "site-detail-check-until", role: "group", "aria-label": "The answer",
                for (at , answer) in check.question.answers.iter().enumerate() {
                    button {
                        key: "{at}",
                        class: "btn-edit-sm",
                        "data-control": "check-answer-{at}",
                        "aria-pressed": if form.picked == Some(at) { "true" } else { "false" },
                        onclick: move |_| change(AnswerAction::Pick(at)),
                        "{answer.text}: {answer.result.word()}"
                    }
                }
            }
            p { class: "site-detail-check-from",
                "Something else came out? Cancel this and decide the row as usual. That closes the check."
            }
            label { class: "rule-modal-label", r#for: ANSWER_WHO, "Who said it (stays in the app)" }
            input {
                id: ANSWER_WHO,
                class: "addressee-input site-detail-input",
                "data-control": ANSWER_WHO,
                r#type: "text",
                value: "{form.said_by}",
                oninput: move |e| change(AnswerAction::SaidBy(e.value())),
                onkeydown: move |e: KeyboardEvent| key_in_field(&e, false, commit, cancel),
            }
            label { class: "rule-modal-label", r#for: "check-answer-note", "Note (stays in the app)" }
            textarea {
                id: "check-answer-note",
                class: "addressee-input site-detail-input",
                rows: "2",
                value: "{form.note}",
                oninput: move |e| change(AnswerAction::Note(e.value())),
                onkeydown: move |e: KeyboardEvent| key_in_field(&e, true, commit, cancel),
                "{form.note}"
            }
            if of_group > 1 {
                label { class: "site-detail-line",
                    input {
                        r#type: "checkbox",
                        checked: form.for_all,
                        onchange: move |e| change(AnswerAction::ForAll(e.checked())),
                    }
                    " For all {of_group} rows of this rule group with this question open"
                }
            }
            FormFooter { error: form.error.clone(), commit_label: "Save", on_event }
        }
    }
}

// ── The writes with no form ───────────────────────────────────────────────────────────────

/// Do `step` on the check of `row`.
pub(crate) async fn run_step(
    writes: &dyn ReviewWrites,
    row: &SiteRow,
    step: CheckStep,
) -> Result<Outcome, String> {
    let req = step_request(step, row)
        .ok_or_else(|| "This check has changed meanwhile. Look at the row again.".to_string())?;
    let (done, text) = match step {
        CheckStep::Finish => (writes.finish_checks(req).await, "The check is complete."),
        CheckStep::UndoAnswer => (
            writes.undo_checks(req).await,
            "The answer is taken back. The check is open again.",
        ),
        CheckStep::TakeBack | CheckStep::UndoUnfinished => (
            writes.undo_checks(req).await,
            "The check is taken back, with its severity and its Confirmed.",
        ),
    };
    done.map_err(|e| e.message)?;
    Ok(Outcome {
        undo: None,
        notice: Some(DetailNotice {
            warn: false,
            text: text.to_string(),
        }),
    })
}

/// "Reapply" on a stale decision with a check: both come over to the code as it is now, and one
/// undo takes both back.
pub(super) async fn use_again(
    writes: &dyn ReviewWrites,
    row: &SiteRow,
    check: &str,
    run_id: &str,
) -> Result<Outcome, String> {
    let decision = reapply_decision_request(row, run_id)
        .ok_or_else(|| "This row has no stale decision to use again.".to_string())?;
    let req = UseCheckAgainReq {
        check: check.to_string(),
        decision,
    };
    let done = writes.use_check_again(req).await.map_err(|e| e.message)?;
    Ok(Outcome {
        undo: Some((
            UndoAction::Checks(camerata_api_types::checks::wire::ChecksReq {
                checks: done.checks,
                answer: false,
            }),
            format!("{} Its check came with it.", reapply_done_message(row)),
        )),
        notice: None,
    })
}
