//! What changed between the two commits of a repository, within a time limit.
//!
//! [`diff_map_between`] reads whole repositories, and a very large change could keep it busy
//! without end (#394, 2026-12-10). Past [`TIME_LIMIT`] the comparison is stopped and refused. A
//! part of a map is never used: a file it does not name would read as unchanged.

use std::path::Path;
use std::time::Duration;

use camerata_api_types::limits::Limits;

use crate::reinspection::diff_map::{diff_map_between, DiffMap, DiffMapError};
use crate::reinspection::earlier::CommitPair;

/// The longest one repository's comparison may take.
pub const TIME_LIMIT: Duration = Duration::from_secs(120);

/// Why there is no map. [`std::fmt::Display`] is the sentence the owner reads.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BoundedMapError {
    #[error(
        "Comparing the two commits of {repo} took longer than {seconds} seconds and was stopped. \
         No status was given to any problem."
    )]
    TookTooLong { repo: String, seconds: u64 },
    #[error("The two commits of {repo} could not be compared: {why}")]
    Failed { repo: String, why: DiffMapError },
}

/// The map of `pair` in the repository at `dir`, or a refusal after `limit`
/// ([`TIME_LIMIT`] outside tests).
///
/// # Errors
/// [`BoundedMapError`] when the time is over or the commits can't be compared.
pub async fn diff_map_within(
    dir: &Path,
    pair: &CommitPair,
    limits: &Limits,
    limit: Duration,
) -> Result<DiffMap, BoundedMapError> {
    let compared = diff_map_between(dir, pair.from.as_str(), pair.to.as_str(), limits);
    // Dropping the comparison at the limit stops it at its next check.
    match tokio::time::timeout(limit, compared).await {
        Ok(Ok(map)) => Ok(map),
        Ok(Err(why)) => Err(BoundedMapError::Failed {
            repo: pair.repo.clone(),
            why,
        }),
        Err(_) => Err(BoundedMapError::TookTooLong {
            repo: pair.repo.clone(),
            seconds: limit.as_secs(),
        }),
    }
}

#[cfg(test)]
#[path = "bounded_map_tests.rs"]
mod tests;
