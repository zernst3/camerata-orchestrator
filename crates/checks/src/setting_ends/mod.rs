//! The settings the code reads and those the example file names (#1808, slice 2). Two faults are
//! looked for: two names that were meant to be one, and a needed name that no file mentions.
//!
//! The design is `docs/design/2026-12-23_compare-settings-and-schedules.md`. Readers turn files
//! into one form ([`form`]) that knows no framework; the comparison ([`compare`]) sees only that.
//!
//! | Reader | What it reads |
//! |---|---|
//! | [`example_file`] | the names in `.env.example` and files like it |
//! | [`code`] | `process.env`, `import.meta.env`, `Bun.env` and `Deno.env` in JavaScript and TypeScript, with [`need`] for how each name is used |
//! | [`schema`] | the fields of a zod schema that the whole environment is handed to |
//! | [`other_languages`] | which files read settings in a language no reader knows yet |
//! | [`mentions`] | names that stand as a word in any other file |
//! | [`names`] | what platforms set, what libraries read, and when two names are nearly one |
//!
//! # Never a value
//!
//! The form has no field for the value of a setting, a reason is a fixed text, and a name has to
//! look like one ([`form::SettingName`]). So no value can be stored, logged or shown.
//!
//! # The rule when in doubt
//!
//! What the files do not show is "not compared" with its reason and never a fault. Every name is
//! counted once: names = agree + quiet + missing + other names + not compared.
//!
//! # The switch
//!
//! Off unless [`SWITCH`] is exactly `true`. Nothing calls this module yet: the results are for the
//! operator, and the caller comes with the shared second look.

mod code;
pub mod compare;
mod example_file;
pub mod form;
mod mentions;
mod names;
mod need;
mod other_languages;
mod schema;

#[cfg(test)]
mod tests;

use self::form::{Comparison, Ends};
use crate::arch_checker::RepoView;
use crate::client_server::server::packages::Packages;

/// The environment variable that switches the comparison on.
pub const SWITCH: &str = "CAMERATA_FEATURE_COMPARE_SETTINGS";

/// Whether the environment switches the comparison on.
pub fn is_on() -> bool {
    std::env::var(SWITCH).is_ok_and(|v| v == "true")
}

/// Compare the settings of a repository, or do nothing while the switch is off. `files_whole` is
/// false when the list of files was cut off: then nothing is called missing.
pub fn in_repo(repo: &RepoView<'_>, files_whole: bool, on: bool) -> Option<Comparison> {
    on.then(|| compare::compare(&read(repo), files_whole))
}

/// Read both ends of a repository.
pub fn read(repo: &RepoView<'_>) -> Ends {
    let packages = Packages::read(repo.files);
    let mut ends = Ends::default();
    code::read(repo.files, &packages, &mut ends);
    other_languages::read(repo.files, &mut ends);
    example_file::read(repo.files, &packages, &mut ends);
    mentions::read(repo.files, &mut ends);
    ends
}
