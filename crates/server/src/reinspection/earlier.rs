//! The earlier inspection an inspection continues from (#416).
//!
//! An inspection after the fixes (#394) and the monthly inspection of changed code both start
//! from an inspection whose report was delivered. [`EarlierInspection`] is the record of that
//! link: which inspection, which delivered package, which two commits per repository and which
//! rule library. The run holds it from its start ([`crate::run_store::RunRecord::earlier`]) and
//! the completed inspection keeps a copy ([`crate::inspections::InspectionEntry::earlier`]), so a
//! resume never looks for a newer one and later work reads one field.
//!
//! [`link`] is the only function that makes the record. It refuses, with one sentence, an earlier
//! inspection that can't carry the claim made about it later. A first inspection has no record,
//! and neither has anything saved before this existed.

use serde::{Deserialize, Serialize};

use super::delivered::DeliveredRows;
use crate::client_source::git::is_full_sha;
use crate::inspections::{InspectionEntry, InspectionKind};

pub mod naming;

/// The id of a completed inspection ([`InspectionEntry::id`]). Internal: no client file names it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct InspectionId(pub String);

/// The SHA-256 of a delivered package, lowercase hex ([`crate::inspections::PackageRecord`]).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PackageHash(pub String);

/// A full commit id.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct CommitId(String);

impl CommitId {
    /// A full commit id, or `None` for anything shorter or not hexadecimal.
    #[must_use]
    pub fn new(sha: &str) -> Option<Self> {
        is_full_sha(sha).then(|| Self(sha.to_ascii_lowercase()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The first 12 characters, as a client file prints a commit.
    #[must_use]
    pub fn short(&self) -> &str {
        self.0.get(..12).unwrap_or(&self.0)
    }
}

/// What the later inspection is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkPurpose {
    /// Every delivered problem gets a status (#394). The only purpose that matches findings
    /// between two inspections.
    AfterFixes,
    /// Only the code that changed is inspected (the monthly inspection). It matches nothing.
    ChangedCode,
}

/// One repository of both inspections: the commit each one read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitPair {
    pub repo: String,
    /// The commit the earlier inspection read.
    pub from: CommitId,
    /// The commit the later inspection reads.
    pub to: CommitId,
}

/// The link from an inspection to the earlier one it continues from. See the module docs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EarlierInspection {
    pub inspection: InspectionId,
    /// The delivered package the client holds. Its rows are frozen under this hash
    /// ([`InspectionEntry::delivered`]).
    pub package: PackageHash,
    pub purpose: LinkPurpose,
    /// When the earlier inspection ran (RFC 3339, UTC): the date its report prints.
    pub inspected_at: String,
    /// When that package was generated (RFC 3339, UTC).
    pub released_at: String,
    /// One pair per repository, in the earlier inspection's order.
    pub repos: Vec<CommitPair>,
    /// The fingerprint of the rules the earlier inspection ran with.
    pub rules_fingerprint: String,
    /// The digest of the rules kept beside the earlier inspection. An inspection after the fixes
    /// runs with these rules. `None` when none were kept, which only [`LinkPurpose::ChangedCode`]
    /// allows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule_digest: Option<String>,
}

impl EarlierInspection {
    /// The pair of `repo` (the case of the name does not count).
    #[must_use]
    pub fn pair(&self, repo: &str) -> Option<&CommitPair> {
        self.repos
            .iter()
            .find(|p| p.repo.eq_ignore_ascii_case(repo))
    }
}

/// Why an inspection can't continue from an earlier one. [`std::fmt::Display`] is the sentence
/// the owner reads.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LinkRefusal {
    #[error(
        "The earlier inspection has no kept copy of what was delivered. Export its package \
         again, then start from it."
    )]
    NothingDelivered,
    #[error("The earlier inspection did not record a date, so it cannot be named.")]
    NoDate,
    #[error("The earlier inspection read {repo} without a full commit, so nothing can be compared with it.")]
    NoCommit { repo: String },
    #[error(
        "The earlier inspection read {repo} with uncommitted changes, so its commit does not \
         say what was inspected."
    )]
    UncommittedChanges { repo: String },
    #[error("No commit to inspect was given for {repo}.")]
    RepoMissing { repo: String },
    #[error("{repo} was not part of the earlier inspection.")]
    RepoAdded { repo: String },
    #[error("{given:?} is not a full commit id.")]
    NotACommit { given: String },
    #[error(
        "The rules of the earlier inspection were not kept, so the fixes cannot be checked \
         against the same rules."
    )]
    RulesNotKept,
}

/// The kept rows of the package `entry` released last. `None` when that package's rows were not
/// kept, also when an older package has some: the client holds the newest one.
fn delivered_last(entry: &InspectionEntry) -> Option<&DeliveredRows> {
    let package = entry.package.as_ref()?;
    entry
        .delivered
        .iter()
        .find(|rows| rows.package.0 == package.zip_sha256)
}

/// The link from a new inspection of `commits` (repository, full commit id) to `earlier`, by the
/// package it released last.
///
/// # Errors
/// [`LinkRefusal`] when the earlier inspection can't carry the link.
pub fn link(
    earlier: &InspectionEntry,
    commits: &[(String, String)],
    purpose: LinkPurpose,
) -> Result<EarlierInspection, LinkRefusal> {
    let delivered = delivered_last(earlier).ok_or(LinkRefusal::NothingDelivered)?;
    let inspected_at = crate::report_export::scan_instant(&earlier.report.provenance)
        .ok_or(LinkRefusal::NoDate)?
        .to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    if purpose == LinkPurpose::AfterFixes && earlier.rule_digest.is_none() {
        return Err(LinkRefusal::RulesNotKept);
    }
    if let Some((repo, _)) = commits
        .iter()
        .find(|(repo, _)| earlier.audited_ref(repo).is_none())
    {
        return Err(LinkRefusal::RepoAdded { repo: repo.clone() });
    }
    let repos = earlier
        .repos
        .iter()
        .map(|read| {
            let repo = read.repo.clone();
            let from = read.sha.as_deref().and_then(CommitId::new);
            let from = from.ok_or_else(|| LinkRefusal::NoCommit { repo: repo.clone() })?;
            if read.dirty {
                return Err(LinkRefusal::UncommittedChanges { repo });
            }
            let (_, given) = commits
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(&repo))
                .ok_or_else(|| LinkRefusal::RepoMissing { repo: repo.clone() })?;
            let to = CommitId::new(given).ok_or_else(|| LinkRefusal::NotACommit {
                given: given.clone(),
            })?;
            Ok(CommitPair { repo, from, to })
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(EarlierInspection {
        inspection: InspectionId(earlier.id.clone()),
        package: delivered.package.clone(),
        purpose,
        inspected_at,
        released_at: delivered.released_at.clone(),
        repos,
        rules_fingerprint: earlier.rules_fingerprint.clone(),
        rule_digest: earlier.rule_digest.clone(),
    })
}

/// The inspection `entry` continues from, by id: the record, or the base an entry saved by the
/// earlier delta retest names. `None` for a first inspection.
#[must_use]
pub fn linked_to(entry: &InspectionEntry) -> Option<InspectionId> {
    if let Some(earlier) = &entry.earlier {
        return Some(earlier.inspection.clone());
    }
    match &entry.kind {
        InspectionKind::DeltaRetest {
            base_inspection_id, ..
        } => Some(InspectionId(base_inspection_id.clone())),
        InspectionKind::Full => None,
    }
}

/// The inspection a new one continues from when the owner picks none: the newest whose last
/// package has its rows kept. `entries` are oldest first.
#[must_use]
pub fn default_earlier(entries: &[InspectionEntry]) -> Option<&InspectionEntry> {
    entries.iter().rev().find(|e| delivered_last(e).is_some())
}

#[cfg(test)]
#[path = "earlier_tests.rs"]
mod tests;
