//! The answer that comes in: what the row says of its check, the form "Record the answer" and what
//! the presses on a check write.

use camerata_api_types::checks::record::{CheckStanding, CutShort};
use camerata_api_types::checks::wire::{AnswerCheckReq, ChecksReq, RowCheckView};
use camerata_api_types::checks::{until_checked, CheckAnswer};
use camerata_api_types::review_view::SiteRow;

/// The button and the name of the form.
pub const RECORD: &str = "Record the answer";

/// The open form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnswerForm {
    /// The place of the answer picked in the question's list.
    pub picked: Option<usize>,
    pub said_by: String,
    pub note: String,
    /// The answer is for every row the question was written for and that is still open.
    pub for_all: bool,
    pub error: Option<String>,
}

/// One change of the form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AnswerAction {
    Pick(usize),
    SaidBy(String),
    Note(String),
    ForAll(bool),
}

impl AnswerForm {
    /// The form for the open check of `row`. `None` for a row without one.
    pub fn for_row(row: &SiteRow) -> Option<Self> {
        let check = row.check.as_ref().filter(|c| c.is_open())?;
        Some(Self {
            picked: None,
            said_by: String::new(),
            note: String::new(),
            for_all: check.group.len() > 1,
            error: None,
        })
    }

    /// The form after `action`.
    #[must_use]
    pub fn apply(mut self, action: &AnswerAction) -> Self {
        self.error = None;
        match action {
            AnswerAction::Pick(at) => self.picked = Some(*at),
            AnswerAction::SaidBy(text) => self.said_by.clone_from(text),
            AnswerAction::Note(text) => self.note.clone_from(text),
            AnswerAction::ForAll(all) => self.for_all = *all,
        }
        self
    }
}

/// What the form records.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnswerWrite {
    pub req: AnswerCheckReq,
    pub done: String,
}

/// What Save records for the check of `row`, or what is still missing.
pub fn answer_write(form: &AnswerForm, row: &SiteRow) -> Result<AnswerWrite, String> {
    let check = row
        .check
        .as_ref()
        .filter(|c| c.is_open())
        .ok_or_else(|| "This check is not open any more. Look again.".to_string())?;
    let picked = form
        .picked
        .and_then(|at| Some((at, check.question.answers.get(at)?)));
    let Some((at, answer)) = picked else {
        return Err("Pick the answer.".to_string());
    };
    if form.said_by.trim().is_empty() {
        return Err("Write who said it.".to_string());
    }
    let checks = if form.for_all {
        with_its_group(check)
    } else {
        vec![check.id.clone()]
    };
    Ok(AnswerWrite {
        done: match (answer.result.severity(), checks.len()) {
            (Some(severity), 1) => format!("Checked. The row is {severity}."),
            (Some(severity), n) => format!("Checked. {n} rows are {severity}."),
            (None, 1) => "Checked. The row is ruled out.".to_string(),
            (None, n) => format!("Checked. {n} rows are ruled out."),
        },
        req: AnswerCheckReq {
            checks,
            answer: at,
            said_by: form.said_by.trim().to_string(),
            note: form.note.trim().to_string(),
            by: String::new(),
        },
    })
}

/// The check and the ones of its group that stand where it does.
fn with_its_group(check: &RowCheckView) -> Vec<String> {
    if check.group.is_empty() {
        vec![check.id.clone()]
    } else {
        check.group.clone()
    }
}

/// A press on the check of a row that writes with no form in between.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckStep {
    /// Take the answer back: the check is open again.
    UndoAnswer,
    /// Take the check of this row back, with its severity and its Confirmed.
    TakeBack,
    /// Write what is missing of a check that was cut short.
    Finish,
    /// Take back what there is of one that was cut short.
    UndoUnfinished,
}

/// The steps the check of a row offers, by where it stands. An undo that was cut short has only the
/// rest of it left: finishing it is the same press.
pub fn steps_of(check: &RowCheckView) -> &'static [CheckStep] {
    match check.standing {
        CheckStanding::Open => &[CheckStep::TakeBack],
        CheckStanding::Answered => &[CheckStep::UndoAnswer],
        CheckStanding::Unfinished if check.cut_short.is_some_and(CutShort::is_undo) => {
            &[CheckStep::UndoUnfinished]
        }
        CheckStanding::Unfinished => &[CheckStep::Finish, CheckStep::UndoUnfinished],
    }
}

/// What a step says when it is done on `row`.
pub fn step_done(step: CheckStep, row: &SiteRow) -> &'static str {
    let cut = row.check.as_ref().and_then(|c| c.cut_short);
    match step {
        CheckStep::Finish => "The check is complete.",
        CheckStep::UndoUnfinished if !cut.is_some_and(CutShort::is_of_answer) => TAKEN_BACK,
        CheckStep::TakeBack => TAKEN_BACK,
        CheckStep::UndoAnswer | CheckStep::UndoUnfinished => {
            "The answer is taken back. The check is open again."
        }
    }
}

const TAKEN_BACK: &str = "The check is taken back, with its severity and its Confirmed.";

/// The checks `step` is about on `row`. `None` when the row's check does not stand there any more.
pub fn step_request(step: CheckStep, row: &SiteRow) -> Option<ChecksReq> {
    let check = row.check.as_ref()?;
    let (standing, checks) = match step {
        CheckStep::UndoAnswer => (CheckStanding::Answered, vec![check.id.clone()]),
        CheckStep::TakeBack => (CheckStanding::Open, vec![check.id.clone()]),
        CheckStep::Finish | CheckStep::UndoUnfinished => {
            (CheckStanding::Unfinished, with_its_group(check))
        }
    };
    (check.standing == standing).then_some(ChecksReq {
        checks,
        answer: step == CheckStep::UndoAnswer,
    })
}

/// What the row says of its check, a line for each thing.
pub fn check_lines(row: &SiteRow) -> Vec<String> {
    let Some(check) = &row.check else {
        return Vec::new();
    };
    let mut lines = vec![check.question.what_and_how()];
    match (&check.answered, check.standing) {
        (Some(given), _) => {
            let when = crate::tree::short_date(&given.at);
            lines.push(format!("Checked: {}", given.answer.trim()));
            lines.push(format!("{} said so, recorded {when}.", given.said_by));
            if !given.note.is_empty() {
                lines.push(given.note.clone());
            }
            if let Some(started) = &given.earlier_inspection {
                lines.push(from_earlier(started));
            }
        }
        (None, CheckStanding::Open) => {
            lines.extend(check.question.answers.iter().map(CheckAnswer::line));
            lines.push(until_checked(&row.severity.to_ascii_lowercase()));
            if check.group.len() > 1 {
                lines.push(format!(
                    "The same question is open on {} rows of this rule group.",
                    check.group.len()
                ));
            }
        }
        (None, _) => lines.push(check.problem.clone()),
    }
    lines
}

/// What a row says of an answer an earlier inspection was given.
fn from_earlier(started: &str) -> String {
    let of = match crate::tree::short_date(started) {
        date if date.is_empty() => "an earlier inspection".to_string(),
        date => format!("the inspection of {date}"),
    };
    format!(
        "This answer is from {of}. What it rests on may be in another file and may have changed \
         since."
    )
}
