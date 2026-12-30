//! The form "Depends on a check" (`docs/design/2026-12-29_depends-on-a-check.md`, Part A).
//!
//! A finding can depend on something the code around it does not show: what a value may hold, or
//! whether an endpoint is meant to be open. The form says what to check, how, what each answer
//! means and which severity counts until then. It opens filled in from what the inspection already
//! stored, with no further AI call, and nothing is written before Save.
//!
//! Saving is one request: the check with the severity that counts and a Confirmed. The two are
//! ordinary records every version of the app reads. The answer that comes in later is
//! [`answer`]'s, the form on a group is [`group`]'s.
//!
//! No screen and no network here: [`CheckDraft`] is the form, [`CheckDraft::apply`] is what a press
//! does to it and [`check_write`] is what Save sends.

use camerata_api_types::audit::FindingKind;
use camerata_api_types::checks::wire::NewCheckReq;
use camerata_api_types::checks::{
    CheckAnswer, CheckQuestion, CheckResult, CHECK_FIRST, MAX_ANSWERS, MIN_ANSWERS,
};
use camerata_api_types::decisions::DecisionState;
use camerata_api_types::review::{DisagreementField, EscalationReason, FpReason};
use camerata_api_types::review_view::SiteRow;

use crate::edits::is_thrown_out;

mod standing;

/// The button's and the form's name.
pub const TERM: &str = "Depends on a check";
/// What the form says of its texts until the reviewer saves them.
pub const PROPOSED: &str = "Proposed, please read";
/// The button beside a stored note.
pub const USE_IN_DETAIL: &str = "Use in Detail";
/// The reason an edit gets that took a stored note over. It stays in the app.
pub const NOTE_REASON: &str = "Taken from a reviewer's note";

pub mod answer;
pub mod group;
pub mod half_typed;

// ── The ready questions ───────────────────────────────────────────────────────────────────

/// A question the app has ready, with its way to check and the words of its two answers. The
/// owner approved these texts with the client's sentences.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadyQuestion {
    /// Exposed data: what a value can hold.
    ValueHolds,
    /// Login and access: whether everyone is meant to reach it.
    OpenToEveryone,
    /// Everything else: whether something before the line already prevents it.
    PreventedElsewhere,
}

impl ReadyQuestion {
    /// In the order the form lists them.
    pub const ALL: [ReadyQuestion; 3] = [
        Self::ValueHolds,
        Self::OpenToEveryone,
        Self::PreventedElsewhere,
    ];

    pub fn question(self) -> &'static str {
        match self {
            Self::ValueHolds => "What can this value hold?",
            Self::OpenToEveryone => "Is this meant to be open to everyone?",
            Self::PreventedElsewhere => "Is this already prevented somewhere else?",
        }
    }

    pub fn how(self) -> &'static str {
        match self {
            Self::ValueHolds => {
                "Look at every place that sets this value and list what it can hold."
            }
            Self::OpenToEveryone => {
                "Ask the person who decides what the product offers without a login."
            }
            Self::PreventedElsewhere => {
                "Look at the code that runs before this line, up to where the input comes in."
            }
        }
    }

    /// The two answers, the one that makes the finding worse first.
    pub fn answers(self) -> [&'static str; 2] {
        match self {
            Self::ValueHolds => [
                "Something others must not see",
                "Only harmless values today",
            ],
            Self::OpenToEveryone | Self::PreventedElsewhere => ["No", "Yes"],
        }
    }

    /// The kind of finding the app picks it for, in the words of the form.
    pub fn picked_for(self) -> &'static str {
        match self {
            Self::ValueHolds => "exposed data",
            Self::OpenToEveryone => "login and access",
            Self::PreventedElsewhere => "other findings",
        }
    }

    /// The question that fits `row`. What the second reviewer escalated it for says more than its
    /// rule, and a rule about logs says more than a category, which often names the area only.
    pub fn for_row(row: &SiteRow) -> Self {
        if row
            .stage2
            .as_ref()
            .is_some_and(|s| s.reason == Some(EscalationReason::UnauthenticatedReach))
        {
            return Self::OpenToEveryone;
        }
        let of_logs = row.rule_id.split(['-', '_', '/', '.']).any(|word| {
            ["log", "logs", "logging", "pii"]
                .iter()
                .any(|w| word.eq_ignore_ascii_case(w))
        });
        if of_logs {
            return Self::ValueHolds;
        }
        match row.category.as_deref() {
            Some("secret-exposure") => Self::ValueHolds,
            Some("authorization" | "authentication" | "rls-policy" | "resource-exposure") => {
                Self::OpenToEveryone
            }
            _ => Self::PreventedElsewhere,
        }
    }
}

/// Where the second half of the first text came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoteFrom {
    /// The finder's sentence on what it could not settle.
    Finder,
    /// The second reviewer's, who asked for code it was not shown.
    SecondReviewer,
}

/// What `row` already says about the open question, and who said it.
fn open_note(row: &SiteRow) -> Option<(NoteFrom, String)> {
    let finder = row
        .possible_false_positive
        .as_ref()
        .and_then(|p| p.specifics.get(&FpReason::FinderUnsure))
        .map(|t| t.trim())
        .filter(|t| !t.is_empty());
    if let Some(text) = finder {
        return Some((NoteFrom::Finder, text.to_string()));
    }
    row.stage2
        .as_ref()
        .filter(|s| s.reason == Some(EscalationReason::NeedsMoreCode))
        .map(|s| s.why.trim())
        .filter(|t| !t.is_empty())
        .map(|t| (NoteFrom::SecondReviewer, t.to_string()))
}

/// The severities the two answers start with, the worse one first: the row's and the second
/// reviewer's when they differ, else the row's and the one below it. The second is empty when
/// there is none below: the form never starts with "no problem", the reviewer says that.
fn first_results(row: &SiteRow) -> [Option<CheckResult>; 2] {
    let own = CheckResult::of_severity(&row.severity);
    let other = row
        .stage2
        .as_ref()
        .and_then(|s| {
            s.disagreements
                .iter()
                .find(|d| d.field == DisagreementField::Severity)
        })
        .and_then(|d| CheckResult::of_severity(&d.mine));
    match (own, other) {
        (Some(a), Some(b)) if a != b => {
            let (worse, better) = if a.rank() < b.rank() { (a, b) } else { (b, a) };
            [Some(worse), Some(better)]
        }
        (Some(a), _) => [Some(a), a.one_below()],
        (None, other) => [other, other.and_then(CheckResult::one_below)],
    }
}

// ── The form ──────────────────────────────────────────────────────────────────────────────

/// One answer of the form. Its result is empty until something is picked.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AnswerDraft {
    pub text: String,
    pub result: Option<CheckResult>,
}

/// The texts of the form that a ready question took the place of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplacedTexts {
    ready: ReadyQuestion,
    saved: bool,
    what: String,
    how: String,
    answers: Vec<AnswerDraft>,
}

/// The open form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckDraft {
    /// The ready question it was filled in from.
    pub ready: ReadyQuestion,
    /// The stored sentence that follows a ready question, and whose it is.
    pub note: Option<(NoteFrom, String)>,
    /// The texts are the ones the row's check has, and not proposed ones.
    pub saved: bool,
    /// What the reviewer had in the form before a ready question took its place.
    pub replaced: Option<ReplacedTexts>,
    pub what: String,
    pub how: String,
    pub answers: Vec<AnswerDraft>,
    /// The severity the reviewer picked to count until then; empty for the highest answer.
    pub until: Option<CheckResult>,
    /// What the form says of the rows it covers, on a group.
    pub group: Option<group::GroupOf>,
    pub error: Option<String>,
}

/// One change of the form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckAction {
    /// Another ready question: its texts take the place of those that are there.
    Ready(ReadyQuestion),
    /// Undo beside the ready questions: the texts from before.
    BringBack,
    What(String),
    How(String),
    Answer(usize, String),
    Result(usize, Option<CheckResult>),
    AddAnswer,
    RemoveAnswer(usize),
    Until(CheckResult),
    /// On a group: every row keeps the severity it has.
    KeepOwn,
}

impl CheckDraft {
    /// The form for `row`: its open check, to change it, else filled in from what is stored. A check
    /// that was saved as text, before the app kept checks of their own, is read from the Detail.
    pub fn for_row(row: &SiteRow) -> Self {
        let mut draft = Self::filled_in(row, open_note(row));
        let open = row.check.as_ref().filter(|c| c.is_open());
        let standing = match open {
            Some(check) => Some((
                check.question.clone(),
                CheckResult::of_severity(&row.severity),
            )),
            None => standing::standing_check(&row.detail)
                .filter(|_| row.check.is_none())
                .map(|(question, until)| (question, Some(until))),
        };
        if let Some((question, until)) = standing {
            draft.what = question.what;
            draft.how = question.how;
            draft.answers = question
                .answers
                .into_iter()
                .map(|a| AnswerDraft {
                    text: a.text,
                    result: Some(a.result),
                })
                .collect();
            draft.until = until;
            draft.saved = true;
        }
        draft
    }

    /// A form with the ready question that fits `row`, followed by `note`.
    fn filled_in(row: &SiteRow, note: Option<(NoteFrom, String)>) -> Self {
        let mut draft = Self {
            ready: ReadyQuestion::for_row(row),
            note,
            saved: false,
            replaced: None,
            what: String::new(),
            how: String::new(),
            answers: first_results(row)
                .into_iter()
                .map(|result| AnswerDraft {
                    text: String::new(),
                    result,
                })
                .collect(),
            until: None,
            group: None,
            error: None,
        };
        draft.fill(draft.ready);
        draft
    }

    /// The texts of `ready`, with the results as they are.
    fn fill(&mut self, ready: ReadyQuestion) {
        self.ready = ready;
        self.saved = false;
        self.what = match &self.note {
            Some((_, note)) => format!("{} {note}", ready.question()),
            None => ready.question().to_string(),
        };
        self.how = ready.how().to_string();
        self.answers.truncate(MIN_ANSWERS);
        self.answers.resize_with(MIN_ANSWERS, AnswerDraft::default);
        for (answer, words) in self.answers.iter_mut().zip(ready.answers()) {
            answer.text = words.to_string();
        }
    }

    /// Whether the texts are other ones than the ready question's own.
    fn has_own_texts(&self) -> bool {
        let mut ready = self.clone();
        ready.fill(self.ready);
        let words = |d: &Self| d.answers.iter().map(|a| a.text.clone()).collect::<Vec<_>>();
        self.what != ready.what || self.how != ready.how || words(self) != words(&ready)
    }

    /// The texts as they are now, when a ready question would lose something.
    fn own_texts(&self) -> Option<ReplacedTexts> {
        self.has_own_texts().then(|| ReplacedTexts {
            ready: self.ready,
            saved: self.saved,
            what: self.what.clone(),
            how: self.how.clone(),
            answers: self.answers.clone(),
        })
    }

    /// The form after `action`.
    #[must_use]
    pub fn apply(mut self, action: &CheckAction) -> Self {
        self.error = None;
        match action {
            CheckAction::Ready(ready) => {
                // A second ready question keeps what the first one took the place of.
                self.replaced = self.own_texts().or(self.replaced);
                self.fill(*ready);
            }
            CheckAction::BringBack => {
                let now = self.own_texts();
                if let Some(before) = std::mem::replace(&mut self.replaced, now) {
                    self.ready = before.ready;
                    self.saved = before.saved;
                    self.what = before.what;
                    self.how = before.how;
                    self.answers = before.answers;
                }
            }
            CheckAction::What(text) => self.what.clone_from(text),
            CheckAction::How(text) => self.how.clone_from(text),
            CheckAction::Answer(at, text) => {
                if let Some(answer) = self.answers.get_mut(*at) {
                    answer.text.clone_from(text);
                }
            }
            CheckAction::Result(at, result) => {
                if let Some(answer) = self.answers.get_mut(*at) {
                    answer.result = *result;
                }
            }
            CheckAction::AddAnswer => {
                if self.can_add_answer() {
                    self.answers.push(AnswerDraft::default());
                }
            }
            CheckAction::RemoveAnswer(at) => {
                if self.can_remove_answer() && *at < self.answers.len() {
                    self.answers.remove(*at);
                }
            }
            CheckAction::Until(result) => {
                self.until = Some(*result);
                self.keep_own(false);
            }
            CheckAction::KeepOwn => self.keep_own(true),
        }
        self
    }

    pub fn can_add_answer(&self) -> bool {
        self.answers.len() < MAX_ANSWERS
    }

    pub fn can_remove_answer(&self) -> bool {
        self.answers.len() > MIN_ANSWERS
    }

    /// The severities that can count until then: those of the answers, the worst first.
    pub fn until_choices(&self) -> Vec<CheckResult> {
        CheckResult::ALL
            .into_iter()
            .filter(|r| r.severity().is_some())
            .filter(|r| self.answers.iter().any(|a| a.result == Some(*r)))
            .collect()
    }

    /// The severity that counts until then: the reviewer's pick while an answer still leads to it,
    /// else the highest. `None` while no answer has a severity.
    pub fn until(&self) -> Option<CheckResult> {
        let choices = self.until_choices();
        self.until
            .filter(|r| choices.contains(r))
            .or_else(|| choices.first().copied())
    }

    /// Where the first text of "What to check" came from, for the line under the field.
    pub fn what_from(&self) -> String {
        if self.saved {
            return "The check this row has now.".to_string();
        }
        let ready = format!("Ready question for {}", self.ready.picked_for());
        match &self.note {
            Some((NoteFrom::Finder, _)) => format!("{ready}, then the finder's own sentence."),
            Some((NoteFrom::SecondReviewer, _)) => {
                format!("{ready}, then the second reviewer's sentence.")
            }
            None => format!("{ready}."),
        }
    }

    /// The check as it would be saved and the severity that counts, or what is still wrong.
    pub fn check(&self) -> Result<(CheckQuestion, CheckResult), String> {
        let mut answers = Vec::with_capacity(self.answers.len());
        for answer in &self.answers {
            let Some(result) = answer.result else {
                return Err("Pick what each answer means.".to_string());
            };
            answers.push(CheckAnswer {
                text: answer.text.trim().to_string(),
                result,
            });
        }
        let check = CheckQuestion {
            what: self.what.trim().to_string(),
            how: self.how.trim().to_string(),
            answers,
        };
        if let Some(why) = check.problem() {
            return Err(why);
        }
        let until = self
            .until()
            .ok_or_else(|| "One answer needs a severity.".to_string())?;
        Ok((check, until))
    }
}

/// What the form says on a row no file of the client's has a place for a check on.
const NOT_A_PROBLEM: &str = "A check belongs to a problem. An advisory of a package and a \
     convention have no place for one in the client's files. Decide this one without a check.";

/// The rule every advisory of a package is listed under.
const PACKAGE_ADVISORY_RULE: &str = "DEP-AUDIT-1";

/// Whether `row` stands in the client's list of problems, where a check has its columns. The server
/// refuses a check on any other row.
fn is_a_problem(row: &SiteRow) -> bool {
    row.rule_id != PACKAGE_ADVISORY_RULE
        && matches!(
            row.kind,
            None | Some(FindingKind::Defect | FindingKind::Deviation(_))
        )
}

/// What the form says while the row's Detail still has the paragraph of a check that was saved as
/// text, before the app kept checks of their own.
pub fn detail_has_a_check(row: &SiteRow) -> Option<&'static str> {
    let has = |part: &str| part.trim_start().starts_with(CHECK_FIRST);
    row.detail.split("\n\n").any(has).then_some(
        "The Detail still has the text of an earlier check. Take it out there (E, then D), or the \
         client reads both.",
    )
}

/// Why the form does not open on `row`, in words; `None` when it does. A check says that the
/// finding is a problem unless the answer says otherwise, so it never settles what holds a row for
/// another reason.
pub fn refused(row: &SiteRow) -> Option<String> {
    if is_thrown_out(row) {
        return Some(crate::edits::THROWN_OUT_REFUSAL.to_string());
    }
    if !is_a_problem(row) {
        return Some(NOT_A_PROBLEM.to_string());
    }
    if row.merged_into.is_some() {
        return Some("This row is merged into another. Write the check on that one.".to_string());
    }
    let held = row.held.filter(|h| !h.needs_own_decision())?;
    Some(format!(
        "This row is held for another reason: {}. Decide that first, a check does not settle it.",
        held.phrase()
    ))
}

// ── The text ──────────────────────────────────────────────────────────────────────────────

/// `detail` with `note` below it.
pub fn with_note(detail: &str, note: &str) -> String {
    let (detail, note) = (detail.trim_end(), note.trim());
    if detail.is_empty() {
        note.to_string()
    } else {
        format!("{detail}\n\n{note}")
    }
}

// ── What Save writes ──────────────────────────────────────────────────────────────────────

/// The one request a Save makes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckWrite {
    pub req: NewCheckReq,
    pub done: String,
}

/// What Save writes for `row`, or what is still wrong with the form.
pub fn check_write(draft: &CheckDraft, row: &SiteRow, run_id: &str) -> Result<CheckWrite, String> {
    if let Some(why) = refused(row) {
        return Err(why);
    }
    let (question, until) = draft.check()?;
    Ok(CheckWrite {
        done: format!("Confirmed at {} until it is checked.", until.word()),
        req: NewCheckReq {
            question,
            until: Some(until),
            decision: crate::tree::batch::site_decision_request(
                &crate::tree::batch::seen_member(row),
                DecisionState::Confirmed,
                "",
                run_id,
            ),
        },
    })
}

#[cfg(test)]
mod tests;
