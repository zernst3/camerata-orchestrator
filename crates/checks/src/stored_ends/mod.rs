//! Cookies and browser storage, counted (#1808): which keys the code writes, reads and removes,
//! and every pair of loose ends, which is a key that is written and that no file reads beside one
//! that is read and that no file writes.
//!
//! This claims no difference. The count is to be looked at on real apps before anybody decides
//! whether a comparison is worth building, so it lists everything and judges nothing. What stands
//! inside a stored value is not looked at. Read from the code alone: no model, no network, no
//! clock. Behind `CAMERATA_FEATURE_COUNT_STORED_DATA`, off by default, an inspection hands the
//! operator [`count::Count::lines`].
//!
//! The design is `docs/design/2026-12-23_compare-ai-tools-and-stored-data.md`, slice 5.
//!
//! - [`form`]: what a reader fills in.
//! - [`ecma`], [`python`]: the readers.
//! - [`count`]: the loose ends and their pairs.

pub mod count;
mod ecma;
pub mod form;
mod packages;
mod python;

#[cfg(test)]
mod tests;

use self::form::StoredEnds;
use crate::arch_checker::RepoView;

/// Read the cookies and the browser storage of a repository. Test code and vendored or built code
/// are not the product's own and are left out.
pub fn stored_ends(repo: &RepoView<'_>) -> StoredEnds {
    let mut ends = ecma::read(repo.files);
    ends.add(python::read(repo.files));
    ends
}
