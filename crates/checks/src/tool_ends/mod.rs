//! AI tools, both ends side by side (#1808): the name and the fields of a tool as a model is told
//! about it, and the code that runs it. Read from the code alone. No model, no network, no clock.
//!
//! The design is `docs/design/2026-12-23_compare-ai-tools-and-stored-data.md`. One reader for each
//! language fills the common form ([`form`]).
//!
//! Behind `CAMERATA_FEATURE_COMPARE_AI_TOOLS`, off by default, an inspection hands the operator
//! [`compare::Compared::lines`]. Nothing asks the questions of [`ask`] yet: that is a model call,
//! and those belong to the agent layer.
//!
//! # The rule when in doubt
//!
//! A difference is certain only when every use of the tool's name and of its arguments was
//! understood. A reader looks at each place where one of them stands and knows a short list of
//! things that can be done with it. Anything else is named with its line
//! ([`form::ToolEnds::loose`], [`form::Run::lost`]), and the answer is "can't tell". So is a part
//! that was not read ([`form::ToolEnds::unread`]) and a name that stands somewhere no reader
//! recognises ([`form::ToolEnds::mentions`]).

mod added;
mod arms;
pub mod ask;
mod asked;
mod by_hand;
pub mod compare;
mod ecma;
mod entered;
mod fits;
pub mod form;
mod inside;
mod kept;
mod left_out;
mod memo;
mod mentions;
mod names;
mod order;
mod parts;
mod python;
mod quick;
mod reasons;
mod refused_texts;
mod renames;
mod services;
mod set_on_call;
mod spoken;
mod together;
mod watching;
mod words;
mod written;

#[cfg(test)]
mod tests;

use self::form::ToolEnds;
use crate::arch_checker::RepoView;
use crate::model_calls::skipped;

/// What the names of test files end in beside `.test` and `.spec`.
const RUNNERS: &[&str] = &[
    "vitest",
    "clienttest",
    "servertest",
    "inttest",
    "unittest",
    "e2etest",
    "-test",
    "-spec",
];

/// Whether a file is no part of the product: a test, a copy, or what was built.
fn is_left_out(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or_default();
    // `chat.clienttest.ts` and `chat.vitest.ts`: tests that a runner of its own takes.
    let mut parts = name.split('.').skip(1);
    skipped(path) || parts.any(|part| RUNNERS.iter().any(|runner| part.ends_with(runner)))
}

pub(crate) use self::ecma::{fields_of_schema, fields_of_type};

/// Read both ends of the AI tools of a repository. Test code and vendored or built code are not
/// the product's own and are left out.
pub fn tool_ends(repo: &RepoView<'_>) -> ToolEnds {
    let mut ends = ecma::read(repo.files);
    ends.add(python::read(repo.files));
    let is_read = |path: &str| ecma::reads(path) || python::reads(path);
    mentions::find(repo.files, is_read, &mut ends);
    written::find(repo.files, &mut ends);
    renames::find(repo.files, &mut ends);
    ends
}
