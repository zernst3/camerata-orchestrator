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
//! gone too when every changed file was read in full and no direct check still finds it.
//!
//! For every place: the quoted code is nowhere else in the changed files, and nothing new was
//! reported there for the same rule.

use serde::{Deserialize, Serialize};

use super::evidence::{
    repo_key, CheckedBy, DirectAnswer, FileRead, RecordedFix, ReportDigest, RulesUsed, Verdict,
};
use crate::fix_record_agreement::{agrees, held_sentence, ReinspectionStatus};
use crate::reinspection::delivered::{DeliveredDecision, DeliveredList, RowId, Severity};
use crate::reinspection::earlier::EarlierInspection;

mod search;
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
    /// The code at the place is as it was, and the direct check says that the problem is gone. The
    /// fix can be in another place, which the owner settles.
    CodeUnchanged,
    /// The direct check says that the problem is gone, and nobody can say whether the old code is
    /// still there: the original report quotes none or names no line.
    OldCodeNotKnown,
    /// The quoted code is in a changed file, on a line that nothing was reported for. It can be
    /// the place's own file.
    SameCodeIn {
        path: String,
        line: usize,
    },
    /// One line of a quote of several is no longer at the place and is in a changed file.
    OneLineIn {
        path: String,
        line: usize,
    },
    /// A changed file has a new report of the same rule. It can be this problem in other words.
    SameRuleIn {
        path: String,
        line: usize,
    },
    /// There is a new report of the same rule that names no file.
    SameRuleNoFile,
    /// Several delivered places have this code, and it is in fewer places now.
    CannotTellWhichMoved,
    /// The file is gone, and a direct check still finds the problem.
    FileRemovedStillPresent,
    /// The file is gone, and not every changed file was read in full.
    FileRemovedRestNotRead,
    /// The file is gone, and the original row quotes no code or too little to find it again.
    FileRemovedShortCode,
    /// The file is gone, and a changed file has a new report of the same rule.
    FileRemovedSameRule {
        path: String,
        line: usize,
    },
    /// The problem holds two ends of the app against each other, and the check saw one of them.
    OtherEndNotCompared,
    /// A changed file was handed in without its text.
    NotSearched,
    RuleChanged {
        rule: String,
    },
    RuleNotCompleted {
        rule: String,
    },
    /// The place can't be followed to the final commit.
    NotFollowed,
}

impl Why {
    /// Whether the owner may call the problem fixed all the same, after reading the code. The
    /// others are gaps in the evidence, which only another check can fill.
    #[must_use]
    pub fn owner_may_settle(&self) -> bool {
        match self {
            Self::Contradicted
            | Self::CodeUnchanged
            | Self::OldCodeNotKnown
            | Self::SameCodeIn { .. }
            | Self::OneLineIn { .. }
            | Self::SameRuleIn { .. }
            | Self::SameRuleNoFile
            | Self::OtherEndNotCompared
            | Self::FileRemovedShortCode
            | Self::FileRemovedSameRule { .. } => true,
            Self::NotRead
            | Self::ReadInPart
            | Self::NotChecked
            | Self::CannotTell
            | Self::QuoteNotFound
            | Self::CannotTellWhichMoved
            | Self::FileRemovedStillPresent
            | Self::FileRemovedRestNotRead
            | Self::NotSearched
            | Self::RuleChanged { .. }
            | Self::RuleNotCompleted { .. }
            | Self::NotFollowed => false,
        }
    }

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
            Self::CodeUnchanged => {
                "The code at this place did not change, but the direct check says that the problem \
                 is gone."
                    .to_string()
            }
            Self::OldCodeNotKnown => {
                "The direct check says that the problem is gone, but the original report does not \
                 show which code to compare."
                    .to_string()
            }
            Self::SameCodeIn { path, line } => {
                format!("The same code is in {}.", file_and_line(path, *line))
            }
            Self::OneLineIn { path, line } => format!(
                "One line of this code is in {} now.",
                file_and_line(path, *line)
            ),
            Self::SameRuleIn { path, line } => format!(
                "The inspection reported a new problem of the same rule in {}.",
                file_and_line(path, *line)
            ),
            Self::SameRuleNoFile => {
                "The inspection reported a new problem of the same rule that names no file."
                    .to_string()
            }
            Self::OtherEndNotCompared => {
                "The problem is between two parts of the app, and only this part was checked."
                    .to_string()
            }
            Self::CannotTellWhichMoved => {
                "The same code is in another file, but it came from more than one place."
                    .to_string()
            }
            Self::FileRemovedStillPresent => {
                "The file was removed, but the direct check says that the problem is still there."
                    .to_string()
            }
            Self::FileRemovedRestNotRead => {
                "The file was removed, but not every changed file was read in full.".to_string()
            }
            Self::FileRemovedShortCode => {
                "The file was removed, and the original report quotes too little code to look for \
                 it elsewhere."
                    .to_string()
            }
            Self::FileRemovedSameRule { path, line } => format!(
                "The file was removed, and the inspection reported a problem of the same rule in \
                 {}.",
                file_and_line(path, *line)
            ),
            Self::NotSearched => {
                "Not every changed file could be searched for this code.".to_string()
            }
            Self::RuleNotCompleted { rule } => {
                format!("The rule {rule} could not be completed at the final commit.")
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

/// `src/a.ts:10`, or the file alone when no line is known.
fn file_and_line(path: &str, line: usize) -> String {
    if line > 0 {
        format!("{path}:{line}")
    } else {
        path.to_string()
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

impl At {
    /// `src/a.ts:10`, with the repository when a reader needs it.
    #[must_use]
    pub fn shown(&self, with_repo: bool) -> String {
        let repo = if with_repo {
            format!("{} ", self.repo)
        } else {
            String::new()
        };
        format!("{repo}{}", file_and_line(&self.path, self.line))
    }

    fn same_file(&self, other: &Self) -> bool {
        self.path == other.path && repo_key(&self.repo) == repo_key(&other.repo)
    }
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
    /// With every reason that was found, never only the first: the owner decides on all of them.
    NotConfirmed {
        reasons: Vec<Why>,
    },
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
    /// What the direct checks of this place come to together.
    pub answer: Option<DirectAnswer>,
    /// Every answer that was given about this place at the final commit.
    pub answers: Vec<DirectAnswer>,
    /// Nothing within reach of the place changed between the two commits.
    pub code_unchanged: bool,
    /// What the later inspection reported and was matched with this place.
    pub reported: Vec<NewProblem>,
    /// The new problems of the same rule that are a doubt here. The reasons name their places, and
    /// two of them can be at one place.
    pub new_of_rule: Vec<NewProblem>,
}

/// Whether so much was read that `answer` can carry a fix: the whole file. A check that ran again
/// reads its own kind of file, such as a lock file, which counts as no source code.
fn read_enough(read: Option<FileRead>, answer: Option<&DirectAnswer>) -> bool {
    match read {
        Some(FileRead::InFull) => true,
        Some(FileRead::NotCode) => answer.is_some_and(|a| a.by == CheckedBy::SameCheckAgain),
        Some(FileRead::InPart | FileRead::NotRead) | None => false,
    }
}

impl PlaceStatus {
    /// Whether the evidence the ruling asks for is there: read in full and the direct check says
    /// that the fault is gone, or the file itself is gone and every changed file was read in full.
    /// Only then may the owner call it fixed, and only when every reason against it is one that
    /// the owner may settle ([`Why::owner_may_settle`]).
    #[must_use]
    pub fn supports_fixed(&self) -> bool {
        match &self.outcome {
            PlaceOutcome::Gone | PlaceOutcome::FileRemoved => true,
            PlaceOutcome::NotConfirmed { reasons } => {
                let checked = read_enough(self.read, self.answer.as_ref())
                    && self
                        .answer
                        .as_ref()
                        .is_some_and(|a| a.verdict == Verdict::NoLongerPresent);
                // Only a removed file has no answer to how far it was read; a place that can't be
                // followed has none either, and that is a reason of its own.
                (checked || self.read.is_none()) && reasons.iter().all(Why::owner_may_settle)
            }
            PlaceOutcome::Open { .. } => false,
        }
    }
}

/// The status of one problem on the client's list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProblemStatus {
    /// The row the package counts the problem under.
    pub row: RowId,
    /// Its list in the package, which counts a dependency advisory apart from its problems.
    pub list: DeliveredList,
    pub severity: Severity,
    pub rule_id: String,
    /// The headline the client read. For showing only.
    pub headline: String,
    pub status: FixStatus,
    /// Every place of the row and of the rows it carries.
    pub places: Vec<PlaceStatus>,
    /// The client's decision that the original report printed.
    pub decision: Option<DeliveredDecision>,
    /// What the fix record says about the row and the rows it carries. `None`: there is no fix
    /// record.
    pub fixes: Option<Vec<RecordedFix>>,
    /// Why the fix record and the status disagree. The owner settles it.
    pub disagrees: Option<String>,
}

/// Whether the fault is at one of `places` now, and each time in another file than before.
fn only_in_other_files(places: &[PlaceStatus]) -> bool {
    let mut open = places
        .iter()
        .filter_map(|p| match &p.outcome {
            PlaceOutcome::Open { now_at } => Some((p, now_at)),
            _ => None,
        })
        .peekable();
    open.peek().is_some()
        && open.all(|(p, now_at)| now_at.iter().all(|at| !at.same_file(&p.original)))
}

impl ProblemStatus {
    /// Every line of the fix record that disagrees with `status`, or that the record does not name
    /// the problem.
    #[must_use]
    pub fn disagreement(&self, status: FixStatus) -> Option<String> {
        let status = status.as_reinspection();
        let fixes = self.fixes.as_ref()?;
        if fixes.is_empty() {
            return Some("The fix record does not name this problem.".to_string());
        }
        let mut held: Vec<String> = fixes
            .iter()
            .filter(|f| !agrees(f.claim, status))
            .map(|f| held_sentence(&f.line, status))
            .collect();
        held.dedup();
        (!held.is_empty()).then(|| held.join(" "))
    }

    /// Whether it is a dependency advisory, which the package lists and counts separately.
    #[must_use]
    pub fn is_advisory(&self) -> bool {
        self.list == DeliveredList::Dependencies
    }

    /// Every reason why it is not confirmed, of all its places, each with its place.
    #[must_use]
    pub fn reasons(&self) -> Vec<(&At, &Why)> {
        self.places
            .iter()
            .filter_map(|p| match &p.outcome {
                PlaceOutcome::NotConfirmed { reasons } => Some((&p.original, reasons)),
                _ => None,
            })
            .flat_map(|(at, reasons)| reasons.iter().map(move |why| (at, why)))
            .collect()
    }

    /// `sentence` about the original place `at`, which is named when it is not the problem's
    /// first: that is the only one a reader sees beside the headline.
    #[must_use]
    pub fn about(&self, at: &At, sentence: &str, with_repo: bool) -> String {
        if self.places.first().is_some_and(|p| p.original == *at) {
            sentence.to_string()
        } else {
            format!("At {}: {sentence}", at.shown(with_repo))
        }
    }

    /// Whether the fault was found, and only in other files than before.
    #[must_use]
    pub fn only_in_other_files(&self) -> bool {
        only_in_other_files(&self.places)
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
    /// The final report the statuses were found from.
    pub report: ReportDigest,
    /// When the later inspection finished (RFC 3339, UTC).
    pub inspected_at: String,
    /// In the package's order.
    pub problems: Vec<ProblemStatus>,
    pub new_problems: Vec<NewProblem>,
    pub changed: Vec<ChangedFile>,
    pub rules: RulesUsed,
    /// The rules the later inspection could not complete.
    pub not_completed: Vec<String>,
    /// Whether there is a fix record to compare with.
    pub has_fix_record: bool,
}

#[cfg(test)]
#[path = "statuses_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "looks_fixed_tests.rs"]
mod looks_fixed_tests;

#[cfg(test)]
#[path = "still_there_tests.rs"]
mod still_there_tests;
