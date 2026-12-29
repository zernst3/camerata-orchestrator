//! What the inspection after the fixes saw at the final commit, as plain records. A real run
//! fills them in; until one exists, tests and the example do.
//!
//! Every record is positive evidence. A file with no [`FinalFile`] was not read. A place with no
//! [`DirectAnswer`] was not checked. Neither is ever read as "the problem is gone".

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::ai_audit::agent_finder::run::scoped::Answered;
use crate::fix_record_agreement::{FixRecord, RecordClaim, RecordError};
use crate::fix_verification_start::HandOver;
use crate::onboard::ScanReport;
use crate::reinspection::delivered::{DeliveredRow, RowId};
use crate::reinspection::earlier::{CommitId, EarlierInspection};

/// How far a file of the final commit was read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileRead {
    /// Every line was read.
    InFull,
    /// Only a part was read, for example because of its size.
    InPart,
    NotRead,
    /// Not source code (an image, a lock file). No rule reads it, so it takes nothing away from
    /// what the report says about the changed code. The dependency check does read a lock file:
    /// there an answer by [`CheckedBy::SameCheckAgain`] counts.
    NotCode,
}

/// A file of the final commit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FinalFile {
    pub repo: String,
    pub path: String,
    pub read: FileRead,
    /// Its text at the final commit. Used to check that an answer quotes code that is there, and
    /// never saved.
    #[serde(skip)]
    pub text: Option<String>,
}

/// What the direct check of one place said.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    StillPresent,
    NoLongerPresent,
    CannotTell,
}

/// Who did the direct check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckedBy {
    /// The AI review was asked about this one problem and quoted the current code (#424).
    Question,
    /// The check that found the problem ran again on this file. Only for a problem that a check
    /// without a model found: the same code always gives it the same result.
    SameCheckAgain,
}

/// The direct check of one place of a delivered row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DirectAnswer {
    pub row: RowId,
    /// The place's position in [`DeliveredRow::places`].
    pub place: usize,
    /// The commit whose code was looked at.
    pub commit: CommitId,
    pub by: CheckedBy,
    pub verdict: Verdict,
    /// The current code the answer quotes. An answer that quotes code the file does not have
    /// counts as [`Verdict::CannotTell`].
    pub quote: String,
    /// One sentence that says why.
    pub says: String,
    /// Of a [`CheckedBy::Question`]: whether the code the original report quoted still stands at
    /// its place. `None`: nobody can say. Unless it is `Some(false)`, a "no longer present" is a
    /// doubt that the owner settles.
    #[serde(default)]
    pub old_code_unchanged: Option<bool>,
}

impl DirectAnswer {
    /// What the reviewer answered about place `place` of `row` at `commit`. `None` when there is
    /// no answer: the place was not checked then.
    #[must_use]
    pub fn of_question(
        row: &RowId,
        place: usize,
        commit: &CommitId,
        answered: &Answered,
    ) -> Option<Self> {
        let (verdict, quote, says, old_code_unchanged) = match answered {
            Answered::StillPresent { code, why, .. } => (Verdict::StillPresent, code, why, None),
            Answered::NoLongerPresent {
                code,
                why,
                old_code_unchanged,
                ..
            } => (Verdict::NoLongerPresent, code, why, *old_code_unchanged),
            Answered::CannotTell { why } => (Verdict::CannotTell, &String::new(), why, None),
            Answered::Open { .. } => return None,
        };
        Some(Self {
            row: row.clone(),
            place,
            commit: commit.clone(),
            by: CheckedBy::Question,
            verdict,
            quote: quote.clone(),
            says: says.clone(),
            old_code_unchanged,
        })
    }
}

/// What the fix record says about one delivered row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordedFix {
    pub row: RowId,
    pub claim: RecordClaim,
    /// The fix record's own line ([`FixRecord::line`]).
    pub line: String,
}

/// The rows of a hand-over as [`RecordedFix`]es. Until the fix record export exists (#413), only
/// made-up hand-overs reach this.
///
/// # Errors
/// [`RecordError`] when a line can't be written: the record is refused, never guessed.
pub fn recorded_fixes(hand_over: &HandOver) -> Result<Vec<RecordedFix>, RecordError> {
    let record = FixRecord::new(hand_over);
    hand_over
        .findings
        .iter()
        .map(|work| {
            Ok(RecordedFix {
                row: RowId(work.row_id.clone()),
                claim: RecordClaim::of(&work.outcome),
                line: record.line(work)?,
            })
        })
        .collect()
}

/// The rule library the later inspection ran with, against the original's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RulesUsed {
    /// The digest of the rules it ran with.
    pub digest: String,
    /// The original rules that it did not have, had switched off or had with another text. `None`:
    /// nobody compared them, so every rule counts as changed when the digest differs.
    pub changed: Option<Vec<String>>,
}

impl RulesUsed {
    /// Whether this is the library of the original inspection.
    #[must_use]
    pub fn same_as(&self, original: &EarlierInspection) -> bool {
        original.rule_digest.as_deref() == Some(self.digest.as_str())
    }

    /// Whether `rule` was checked as the original inspection checked it.
    #[must_use]
    pub fn has_unchanged(&self, rule: &str, original: &EarlierInspection) -> bool {
        // The digest covers the whole library, not which of its rules ran. So a rule named here
        // counts, whatever the digest says.
        match &self.changed {
            Some(changed) => !changed.iter().any(|c| c == rule),
            None => self.same_as(original),
        }
    }
}

/// Which report the statuses were found from, as a hash of its content. An import of a rechecked
/// run puts another report under the same inspection, and the statuses say nothing about that one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ReportDigest(pub String);

impl ReportDigest {
    #[must_use]
    pub fn of(report: &ScanReport) -> Self {
        let mut json = serde_json::to_value(report).unwrap_or_default();
        // Written by the check of a saved inspection when it is opened. It changes no row.
        if let Some(ledger) = json.get_mut("ledger").and_then(Value::as_object_mut) {
            ledger.remove("key_values");
        }
        let mut hash = Sha256::new();
        hash_sorted(&json, &mut hash);
        Self(format!("sha256:{:x}", hash.finalize()))
    }
}

/// Feed `value` to `hash` with the keys of every object in order: a report holds maps whose order
/// differs from one load to the next.
fn hash_sorted(value: &Value, hash: &mut Sha256) {
    match value {
        Value::Object(map) => {
            let sorted: BTreeMap<&String, &Value> = map.iter().collect();
            hash.update(b"{");
            for (key, value) in sorted {
                hash.update(Value::from(key.as_str()).to_string());
                hash.update(b":");
                hash_sorted(value, hash);
                hash.update(b",");
            }
            hash.update(b"}");
        }
        Value::Array(items) => {
            hash.update(b"[");
            for item in items {
                hash_sorted(item, hash);
                hash.update(b",");
            }
            hash.update(b"]");
        }
        _ => hash.update(value.to_string()),
    }
}

/// Everything the later inspection saw. See the module docs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Evidence {
    /// The report all of this was read from.
    pub report: ReportDigest,
    /// When it finished (RFC 3339, UTC).
    pub inspected_at: String,
    pub files: Vec<FinalFile>,
    /// Every row it reported at the final commit, after review.
    pub found: Vec<DeliveredRow>,
    pub answers: Vec<DirectAnswer>,
    /// `None` when there is no fix record, for example because the client made the fixes.
    pub fixes: Option<Vec<RecordedFix>>,
    pub rules: RulesUsed,
}

/// A repository name as a key: its case does not count.
pub(super) fn repo_key(repo: &str) -> String {
    repo.to_ascii_lowercase()
}

/// The files of the final commit by repository and path.
pub(super) struct Files<'a>(BTreeMap<(String, &'a str), &'a FinalFile>);

impl<'a> Files<'a> {
    pub(super) fn new(files: &'a [FinalFile]) -> Self {
        Self(
            files
                .iter()
                .map(|f| ((repo_key(&f.repo), f.path.as_str()), f))
                .collect(),
        )
    }

    pub(super) fn get(&self, repo: &str, path: &str) -> Option<&'a FinalFile> {
        self.0.get(&(repo_key(repo), path)).copied()
    }

    pub(super) fn read(&self, repo: &str, path: &str) -> FileRead {
        self.get(repo, path).map_or(FileRead::NotRead, |f| f.read)
    }
}
