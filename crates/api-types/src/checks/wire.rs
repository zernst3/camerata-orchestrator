//! What the screens and the server say to each other about checks.

use serde::{Deserialize, Serialize};

use super::record::{CheckRecord, CheckStanding, CutShort};
use super::{CheckQuestion, CheckResult};
use crate::decisions::{DecisionRecorded, NewDecisionReq};

/// `POST /api/projects/:id/checks`: a check with the Confirmed it belongs to, on one row or on a Fix
/// or a rule group. One request: everything is written or nothing is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewCheckReq {
    pub question: CheckQuestion,
    /// The severity that counts until somebody has checked. `None` keeps each row's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<CheckResult>,
    /// The ordinary decision request of the same row or group, Confirmed.
    pub decision: NewDecisionReq,
}

/// The answer to it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckRecorded {
    /// The checks written, one for each row.
    pub checks: Vec<String>,
    pub recorded: DecisionRecorded,
}

/// `POST /api/projects/:id/checks/answer`: what somebody found out, for the checks named.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnswerCheckReq {
    /// The checks the screen showed as open. All of them have the same question.
    pub checks: Vec<String>,
    /// The place of the answer in the question's list.
    pub answer: usize,
    pub said_by: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub by: String,
}

/// The answer to it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnswerRecorded {
    pub checks: Vec<String>,
    pub result: CheckResult,
}

/// `POST /api/projects/:id/checks/undo` and `/finish`: the checks to work on. An undo takes back the
/// last step of each: its answer when it has one, else the check with everything written with it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChecksReq {
    pub checks: Vec<String>,
    /// Undo only: take back an answer, and refuse when there is none. Without it the check itself is
    /// taken back, and one that is answered is refused.
    #[serde(default)]
    pub answer: bool,
}

/// The answer to both.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChecksDone {
    pub checks: Vec<String>,
}

/// `POST /api/projects/:id/checks/use-again`: bring a check that waits with its stale decision over
/// to the row the code is on now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UseCheckAgainReq {
    pub check: String,
    /// The ordinary request that reapplies the stale decision.
    pub decision: NewDecisionReq,
}

/// The check of a row, as its row carries it to the screen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RowCheckView {
    pub id: String,
    pub standing: CheckStanding,
    pub question: CheckQuestion,
    /// The checks written with it for one group that stand where it does (all of them open, or all of
    /// them cut short), this one included. Empty for a row's own and for one that is answered.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub group: Vec<String>,
    /// The answer that stands.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answered: Option<AnsweredView>,
    /// What was cut short, on a check that is unfinished.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cut_short: Option<CutShort>,
    /// Why it holds the export, in words; empty when it does not.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub problem: String,
}

/// An answer, as the screen shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnsweredView {
    pub answer: String,
    pub result: CheckResult,
    pub said_by: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    pub at: String,
    /// When the inspection it was recorded on started, if that is an earlier one than the one shown:
    /// what the answer rests on may have changed since. Empty when that moment is not known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub earlier_inspection: Option<String>,
}

/// The check that waits with a stale decision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StaleCheckView {
    pub id: String,
    pub what: String,
    /// Its answer was being taken back, so only the check comes over.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub answer_goes: bool,
}

impl RowCheckView {
    pub fn is_open(&self) -> bool {
        self.standing == CheckStanding::Open
    }
}

impl From<&CheckRecord> for StaleCheckView {
    fn from(c: &CheckRecord) -> Self {
        Self {
            id: c.id.clone(),
            what: c.question.what.clone(),
            answer_goes: c.cut_short() == Some(CutShort::UndoOfAnswer),
        }
    }
}
