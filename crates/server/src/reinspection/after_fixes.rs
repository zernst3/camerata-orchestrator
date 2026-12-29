//! The inspection after the fixes (#394): every problem on the client's list gets a status at the
//! final commit, the owner confirms each critical and high one, and the client gets a report of
//! one or two pages. The design is `docs/design/inspection-after-fixes.md`.
//!
//! This is the only place in the product that matches findings between two inspections. The
//! monthly inspection of changed code matches nothing.
//!
//! - [`bounded_map`]: what changed between the two commits, within a time limit.
//! - [`evidence`]: what the later inspection saw, as plain records.
//! - [`statuses`]: the status of every delivered problem, from the frozen rows and the evidence.
//! - [`facts`] and [`claim`]: the counts, and the only sentences the report may claim.
//! - [`review`]: the owner's confirmations and corrections.
//! - [`page`]: the report's data. [`gate`]: the checks, and the only way to the finished report.
//! - [`routes`]: the server routes. No screen calls them yet.
//!
//! No model is called here. Nothing here asks the direct questions or starts an inspection.

pub mod bounded_map;
pub mod claim;
pub mod evidence;
pub mod facts;
pub mod gate;
mod matching;
pub mod page;
pub mod review;
pub mod routes;
pub mod statuses;

use serde::{Deserialize, Serialize};

/// What an inspection after the fixes keeps on its entry
/// ([`crate::inspections::InspectionEntry::after_fixes`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AfterFixes {
    pub verification: statuses::Verification,
    /// The owner's review, oldest first. Only ever added to.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub events: Vec<review::ReviewEvent>,
}

impl AfterFixes {
    /// Whether `report` is another one than the statuses were found from. They say nothing about
    /// it then, and neither does a confirmation of them.
    #[must_use]
    pub fn is_outdated(&self, report: &crate::onboard::ScanReport) -> bool {
        self.verification.report != evidence::ReportDigest::of(report)
    }

    /// The statuses with the owner's review applied.
    #[must_use]
    pub fn reviewed(&self) -> review::Reviewed {
        review::Reviewed::of(&self.verification, &self.events)
    }
}

/// Why an event was not kept.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ReviewError {
    #[error("This inspection has no fixes to confirm.")]
    NoSuchReview,
    #[error("The final inspection changed after its statuses were found. Find them again.")]
    Outdated,
    #[error("{0}")]
    Refused(review::ReviewRefusal),
    #[error("The decision could not be saved: {0}")]
    NotSaved(String),
}

#[cfg(test)]
#[path = "after_fixes/fixture.rs"]
pub(crate) mod fixture;

#[cfg(test)]
#[path = "after_fixes/example_tests.rs"]
mod example_tests;

#[cfg(test)]
#[path = "after_fixes/sample_repo_tests.rs"]
mod sample_repo_tests;
