//! A check as the project keeps it, beside its decisions and edits.
//!
//! The finding's decision and severity stay ordinary records that every version of the app reads. A
//! check only names them, so without it the finding is still there, still confirmed and still at the
//! severity the reviewer chose. It is never a second copy of the severity: the row's own counts.
//!
//! A check is open while its Confirmed is the decision in force on the row. Any later decision closes
//! it, one made in an older version of the app too, which knows nothing of checks. That is worked
//! out from the records and never written down.

use serde::{Deserialize, Serialize};

use super::{CheckQuestion, CheckResult};

/// The check of one finding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckRecord {
    /// `chk-000001`; a group's rows are `chk-000002.00000` and on.
    pub id: String,
    /// The finding's site key.
    pub key: String,
    #[serde(flatten)]
    pub question: CheckQuestion,
    /// The group it was written for. Its rows share one question.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<CheckGroup>,
    /// The severity it asked for, when the row had another one. The severity that counts is the
    /// row's own; this says which part to look for when a write was cut short.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<CheckResult>,
    /// Who wrote it. It stays in the app.
    pub by: String,
    /// When. The severity and the decision written with it carry the same moment.
    pub at: String,
    /// The inspection it was written on.
    #[serde(default)]
    pub run_id: String,
    /// What was written with it. Absent while the write is not finished.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parts: Option<CheckParts>,
    /// Every answer, the last one last. One taken back stays, stamped.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub answers_given: Vec<AnswerGiven>,
    /// The check this one was brought over from, for a finding whose code changed or moved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_check: Option<String>,
    /// When its undo began. Written before anything is taken back, so an undo that was cut short
    /// says so ([`CutShort::UndoOfCheck`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undo_begun_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taken_back_at: Option<String>,
}

/// The Fix or rule group a check was written for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckGroup {
    /// Shared by the checks of one group.
    pub id: String,
    pub node_id: String,
}

/// The records written together with a check or with an answer.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckParts {
    /// The decision on the row: the Confirmed of a check, the False positive of a "no problem".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decision: Option<String>,
    /// The change of the severity, when the row had another one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edit: Option<String>,
}

/// The answer somebody gave.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnswerGiven {
    /// The answer's words, as the check had them.
    pub answer: String,
    pub result: CheckResult,
    /// Who said it. It stays in the app.
    pub said_by: String,
    /// The reviewer's note. It stays in the app.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    /// Who recorded it, and when.
    pub by: String,
    pub at: String,
    /// The inspection it was recorded on. The fact behind an answer is often in another file, so a
    /// later inspection says that the answer is an earlier one's.
    #[serde(default)]
    pub run_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parts: Option<CheckParts>,
    /// As [`CheckRecord::undo_begun_at`], for the answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undo_begun_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taken_back_at: Option<String>,
}

impl CheckRecord {
    pub fn is_active(&self) -> bool {
        self.taken_back_at.is_none()
    }

    /// The answer that stands.
    pub fn answer(&self) -> Option<&AnswerGiven> {
        self.answers_given
            .iter()
            .rev()
            .find(|a| a.taken_back_at.is_none())
    }

    /// The write that was begun on it and is not complete, if any.
    pub fn cut_short(&self) -> Option<CutShort> {
        if self.undo_begun_at.is_some() {
            return Some(CutShort::UndoOfCheck);
        }
        if self.parts.is_none() {
            return Some(CutShort::Check);
        }
        let answer = self.answer()?;
        if answer.undo_begun_at.is_some() {
            return Some(CutShort::UndoOfAnswer);
        }
        answer.parts.is_none().then_some(CutShort::Answer)
    }

    /// The Confirmed it belongs to, once it is written.
    pub fn decision(&self) -> Option<&str> {
        self.parts.as_ref()?.decision.as_deref()
    }

    /// The decision that is in force on the row while this check still says something of it: the
    /// False positive of an answer, else its Confirmed.
    pub fn stands_on(&self) -> Option<&str> {
        let answered = self.answer().and_then(|a| a.parts.as_ref());
        answered
            .and_then(|p| p.decision.as_deref())
            .or_else(|| self.decision())
    }
}

/// Where a check stands on its row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckStanding {
    /// Nobody has checked yet.
    Open,
    /// Somebody has, and the row says what came of it.
    Answered,
    /// A write was cut short: a part of it is missing, or still there ([`CutShort`]). It holds the
    /// export.
    Unfinished,
}

/// What was cut short on a check that is [`CheckStanding::Unfinished`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CutShort {
    /// The check was being saved.
    Check,
    /// Its answer was being saved.
    Answer,
    /// The check was being taken back. A part of it is gone, so only the rest can go too.
    UndoOfCheck,
    /// Its answer was being taken back.
    UndoOfAnswer,
}

impl CutShort {
    pub fn is_undo(self) -> bool {
        matches!(self, Self::UndoOfCheck | Self::UndoOfAnswer)
    }

    pub fn is_of_answer(self) -> bool {
        matches!(self, Self::Answer | Self::UndoOfAnswer)
    }

    /// What the row says of it.
    pub fn words(self) -> &'static str {
        match self {
            Self::Check => {
                "Saving this check was cut short and a part of it is missing. Finish it or undo it."
            }
            Self::Answer => {
                "Saving the answer to this check was cut short and a part of it is missing. Finish \
                 it or undo it."
            }
            Self::UndoOfCheck => {
                "Undoing this check was cut short and a part of it is still there. Undo the rest."
            }
            Self::UndoOfAnswer => {
                "Undoing the answer to this check was cut short and a part of it is still there. \
                 Undo the rest."
            }
        }
    }
}
