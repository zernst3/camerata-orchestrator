//! AI tools, both ends side by side (#1808): the name and the fields of a tool as a model is told
//! about it, and the code that runs it. Read from the code alone. No model, no network, no clock.
//!
//! The design is `docs/design/2026-12-23_compare-ai-tools-and-stored-data.md`. One reader for each
//! language fills the common form ([`form`]). Nothing calls this outside its tests yet: the
//! switch and the lines for the operator come with the step that joins it to an inspection.
//!
//! # The rule when in doubt
//!
//! A wrong problem costs more than a missed one. What the code does not show is a value of its own
//! and never an absence: a list that is not whole, a tool that may run under any name
//! ([`form::Dispatch::any_name`]), a name that stands somewhere the reader does not recognise
//! ([`form::ToolEnds::mentions`]).

pub mod compare;
mod ecma;
pub mod form;
mod mentions;
mod python;

#[cfg(test)]
mod tests;

use self::form::ToolEnds;
use crate::arch_checker::RepoView;

/// Read both ends of the AI tools of a repository. Test code and vendored or built code are not
/// the product's own and are left out.
pub fn tool_ends(repo: &RepoView<'_>) -> ToolEnds {
    let mut ends = ecma::read(repo.files);
    ends.add(python::read(repo.files));
    let is_read = |path: &str| ecma::reads(path) || python::reads(path);
    mentions::find(repo.files, is_read, &mut ends);
    ends
}
