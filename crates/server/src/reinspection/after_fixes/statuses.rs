//! The status of every delivered problem at the final commit.
//!
//! | Status | When |
//! |---|---|
//! | Fixed | Every place of the problem was read in full at the final commit, the direct check says that the fault is gone, and nothing says otherwise |
//! | Still open | The fault is at one of its places |
//! | Moved | The fault is there, but only in other files than before |
//! | Regressed | The fault is there although the fix record says that it was fixed and merged |
//! | Not confirmed | Anything else. It says why ([`Why`]) |
//!
//! A row with several places is as good as its worst place, and a problem is as good as its worst
//! row. So a problem is only fixed when every place is.
//!
//! A file that was deleted can't be read. The commit itself shows that it is gone, so its fault is
//! gone too when every changed file was read in full and none of them has the quoted code.

use serde::{Deserialize, Serialize};

use super::evidence::{DirectAnswer, FileRead, RecordedFix, RulesUsed, Verdict};
use crate::fix_record_agreement::ReinspectionStatus;
use crate::reinspection::delivered::{DeliveredDecision, RowId, Severity};
use crate::reinspection::earlier::EarlierInspection;

mod verify;

pub use verify::{verify, VerifyRefusal};

/// The status of a delivered problem. See the module docs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FixStatus {
    Fixed,
    StillOpen,
    Moved,
    Regressed,
    NotConfirmed,
}

impl FixStatus {
    pub const ALL: [Self; 5] = [
        Self::Fixed,
        Self::StillOpen,
        Self::Moved,
        Self::Regressed,
        Self::NotConfirmed,
    ];

    /// The word the client reads.
    #[must_use]
    pub fn word(self) -> &'static str {
        match self {
            Self::Fixed => "Fixed",
            Self::StillOpen => "Still open",
            Self::Moved => "Moved",
            Self::Regressed => "Returned",
            Self::NotConfirmed => "Not confirmed",
        }
    }

    /// Whether the fault is in the code of the final commit.
    #[must_use]
    pub fn is_open(self) -> bool {
        matches!(self, Self::StillOpen | Self::Moved | Self::Regressed)
    }

    /// The status in the fix record check's words ([`crate::fix_record_agreement`]).
    #[must_use]
    pub fn as_reinspection(self) -> ReinspectionStatus {
        match self {
            Self::Fixed => ReinspectionStatus::Fixed,
            Self::StillOpen | Self::Moved | Self::Regressed => ReinspectionStatus::StillOpen,
            Self::NotConfirmed => ReinspectionStatus::NotReinspected,
        }
    }
}

/// Why a place is not confirmed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "why", rename_all = "snake_case")]
pub enum Why {
    NotRead,
    ReadInPart,
    NotChecked,
    CannotTell,
    /// The answer quotes code the file does not have.
    QuoteNotFound,
    /// The inspection reported the problem here, and the direct check says that it is gone.
    Contradicted,
    /// The quoted code is in a changed file that nothing was reported for.
    SameCodeIn {
        path: String,
    },
    /// Several delivered places have this code, and it is in fewer places now.
    CannotTellWhichMoved,
    /// The file is gone, and not every changed file was read in full.
    FileRemovedRestNotRead,
    RuleChanged {
        rule: String,
    },
    /// The place can't be followed to the final commit.
    NotFollowed,
}

impl Why {
    /// The sentence behind "Not confirmed".
    #[must_use]
    pub fn sentence(&self) -> String {
        match self {
            Self::NotRead => "The file was not read at the final commit.".to_string(),
            Self::ReadInPart => "Only a part of the file was read at the final commit.".to_string(),
            Self::NotChecked => "This place was not checked directly.".to_string(),
            Self::CannotTell => {
                "The direct check could not tell whether the problem is gone.".to_string()
            }
            Self::QuoteNotFound => {
                "The direct check quoted code that is not in the file.".to_string()
            }
            Self::Contradicted => {
                "The inspection reported the problem here, but the direct check says it is gone."
                    .to_string()
            }
            Self::SameCodeIn { path } => format!("The same code is in {path}."),
            Self::CannotTellWhichMoved => {
                "The same code is in another file, but it came from more than one place."
                    .to_string()
            }
            Self::FileRemovedRestNotRead => {
                "The file was removed, but not every changed file was read in full.".to_string()
            }
            Self::RuleChanged { rule } => {
                format!("The rule {rule} is not the one the original inspection used.")
            }
            Self::NotFollowed => {
                "This place could not be followed to the final commit.".to_string()
            }
        }
    }
}

/// A place at the final commit.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct At {
    pub repo: String,
    pub path: String,
    /// 0 when no line is known.
    pub line: usize,
}

/// What became of one place.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum PlaceOutcome {
    Gone,
    /// The commit shows that the file is gone.
    FileRemoved,
    Open {
        now_at: Vec<At>,
    },
    NotConfirmed(Why),
}

/// One place of a delivered row, with the evidence for its outcome.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaceStatus {
    pub row: RowId,
    pub original: At,
    /// The code the original report quoted.
    pub code: String,
    #[serde(flatten)]
    pub outcome: PlaceOutcome,
    /// How far the file was read. `None` for a removed file.
    pub read: Option<FileRead>,
    pub answer: Option<DirectAnswer>,
    /// Nothing within reach of the place changed between the two commits.
    pub code_unchanged: bool,
    /// What the later inspection reported and was matched with this place.
    pub reported: Vec<NewProblem>,
}

impl PlaceStatus {
    /// Whether the evidence the ruling asks for is there: read in full and the direct check says
    /// that the fault is gone, or the file itself is gone. Only then may the owner call it fixed.
    #[must_use]
    pub fn supports_fixed(&self) -> bool {
        match &self.outcome {
            PlaceOutcome::Gone | PlaceOutcome::FileRemoved => true,
            PlaceOutcome::NotConfirmed(Why::Contradicted | Why::SameCodeIn { .. }) => {
                self.read == Some(FileRead::InFull)
                    && self
                        .answer
                        .as_ref()
                        .is_some_and(|a| a.verdict == Verdict::NoLongerPresent)
            }
            PlaceOutcome::NotConfirmed(_) | PlaceOutcome::Open { .. } => false,
        }
    }
}

/// The status of one problem on the client's list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProblemStatus {
    /// The row the package counts the problem under.
    pub row: RowId,
    pub severity: Severity,
    pub rule_id: String,
    /// The headline the client read. For showing only.
    pub headline: String,
    pub status: FixStatus,
    /// Every place of the row and of the rows it carries.
    pub places: Vec<PlaceStatus>,
    /// The client's decision that the original report printed.
    pub decision: Option<DeliveredDecision>,
    pub fix: Option<RecordedFix>,
    /// Why the fix record and the status disagree. The owner settles it.
    pub disagrees: Option<String>,
}

impl ProblemStatus {
    /// Why it is not confirmed, by the first place that says so.
    #[must_use]
    pub fn why(&self) -> Option<&Why> {
        self.places.iter().find_map(|p| match &p.outcome {
            PlaceOutcome::NotConfirmed(why) => Some(why),
            _ => None,
        })
    }

    /// Where the fault is now.
    #[must_use]
    pub fn now_at(&self) -> Vec<&At> {
        let mut at: Vec<&At> = self
            .places
            .iter()
            .filter_map(|p| match &p.outcome {
                PlaceOutcome::Open { now_at } => Some(now_at),
                _ => None,
            })
            .flatten()
            .collect();
        at.sort();
        at.dedup();
        at
    }
}

/// A problem the later inspection reported that is not on the client's list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewProblem {
    pub row: RowId,
    pub severity: Severity,
    pub rule_id: String,
    pub headline: String,
    pub at: At,
    /// Its file changed between the two commits.
    pub in_changed_file: bool,
    /// The delivered problem it is a second copy of.
    pub copy_of: Option<RowId>,
    /// Set when it was matched to a delivered problem: that problem's severity then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matched: Option<Severity>,
}

/// A file that changed between the two commits and how far it was read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangedFile {
    pub repo: String,
    pub path: String,
    pub read: FileRead,
}

/// The whole result: what the owner reviews and the report is made from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Verification {
    pub original: EarlierInspection,
    /// When the later inspection finished (RFC 3339, UTC).
    pub inspected_at: String,
    /// In the package's order.
    pub problems: Vec<ProblemStatus>,
    pub new_problems: Vec<NewProblem>,
    pub changed: Vec<ChangedFile>,
    pub rules: RulesUsed,
    /// Whether there is a fix record to compare with.
    pub has_fix_record: bool,
}

#[cfg(test)]
#[path = "statuses_tests.rs"]
mod tests;
