//! The settings the code reads and those the example file names (#1808, slice 2): two spellings of
//! one name.
//!
//! The design is `docs/design/2026-12-23_compare-settings-and-schedules.md`. Readers turn files
//! into one form ([`form`]) that knows no framework; the comparison ([`compare`]) sees only that.
//!
//! | Reader | What it reads |
//! |---|---|
//! | [`example_file`] | the names in `.env.example` and files like it |
//! | [`code`] | `process.env`, `import.meta.env`, `Bun.env` and `Deno.env` in JavaScript and TypeScript: what reads a setting |
//! | [`python`] | `os.environ`, `os.getenv`, the packages that read settings, and classes of settings in Python |
//! | [`writes`] | the same code where it sets one, for itself or for a program it starts |
//! | [`set_by_code`] | a name with a mistake in it that the code itself sets |
//! | [`schema`] | the fields of a zod schema that the whole environment is handed to |
//! | [`unread_forms`] | which files read settings in a form no reader knows yet |
//! | [`mentions`] | names that stand as a word in any other file |
//! | [`by_word`] | code no reader knows that writes a name almost like one in an example |
//! | [`programs`] | which programs may run the code of a package, and what each is given |
//! | [`may_read`] | names in an example that something else than the code may read |
//! | [`documented`] | what a sentence of a page says about such a name |
//! | [`pages`] | the settings a README lists |
//! | [`workflows`] | what a workflow gives the code that it runs |
//! | [`installed`] | the packages in the manifests |
//! | [`parts`] | names that the code puts together while it runs |
//! | [`stops`] | whether a program stops without a setting as soon as a file is loaded |
//! | [`names`] | when two names are nearly one |
//! | [`short_words`] | two short words that differ in a letter and are both meant |
//! | [`taken_over`] | what a service of a compose file takes over from another part |
//!
//! # Never a value
//!
//! The form has no field for the value of a setting, a reason is a fixed text, and a name has to
//! look like one ([`form::SettingName`]). So no value can be stored, logged or shown.
//!
//! # The rule when in doubt
//!
//! Hosts keep settings outside the files, so "nothing sets it" alone is no fault. It is one when the
//! program can't start without the setting, or when the example names nearly all others. Another
//! spelling is certain when nothing uses the name in the example. It waits for a person when a
//! package, an image or a page may explain it, and code that may use or set any name leaves it open.
//! Every name of a package is counted once: names = agree + given + not needed + other names +
//! missing + not compared + left out + not stated.
//!
//! # The switch
//!
//! `CAMERATA_FEATURE_COMPARE_SETTINGS`, off by default. An inspection hands the operator
//! [`form::Comparison::lines`], and nothing becomes a finding yet: that needs the shared second look.

mod by_word;
mod code;
pub mod compare;
mod deployment;
mod documented;
mod example_file;
mod file_names;
mod first_places;
pub mod form;
mod handed_on;
mod images;
pub(crate) mod installed;
mod left_over;
mod lines;
mod loading;
mod lone_reads;
mod may_read;
mod mentions;
pub(crate) mod names;
mod odd_starts;
mod odd_words;
mod one_word;
mod pages;
mod parts;
mod programs;
mod prose;
mod python;
mod schema;
mod set_by_code;
mod short_words;
mod started;
mod stops;
mod taken_over;
mod tools;
mod unread_forms;
mod whole_ends;
mod without;
mod workflows;
mod writes;

#[cfg(test)]
mod tests;

use std::collections::BTreeSet;

use self::form::{Comparison, Ends, Need};
use crate::arch_checker::RepoView;
use crate::client_server::server::packages::Packages;
use crate::ends_files::{is_large_data, may_name_something, LONG_LINE, TOO_LARGE};

/// Endings of files that hold data when they are too large, or when a line in them is too long.
const DATA: [&str; 11] = [
    ".json", ".jsonl", ".ndjson", ".geojson", ".html", ".htm", ".log", ".sql", ".xml", ".ipynb",
    ".dat",
];

/// Whether a file that was not read, for the reason `why`, may use or set a setting. One that is too
/// large holds data when it ends like data. A script of that kind was built, by a tool or by somebody
/// else, and names no setting that the code of the app doesn't name. The notes of a coding agent set
/// nothing.
pub fn may_hold_a_setting(path: &str, why: &str) -> bool {
    let (folder, file) = path.rsplit_once('/').unwrap_or(("", path));
    let ends = |all: &[&str]| all.iter().any(|end| file.ends_with(end));
    // A program in `bin` may be all there is of its code.
    let is_script = ends(&[".js", ".mjs", ".cjs"]) && !format!("/{folder}/").contains("/bin/");
    let is_large_data =
        is_large_data(path, why, &DATA) || (is_script && [TOO_LARGE, LONG_LINE].contains(&why));
    let is_built = why == TOO_LARGE && (!file.contains('.') || ends(&[".yaml", ".yml"]));
    let is_note = format!("/{folder}/").contains("/.claude/skills/");
    may_name_something(path) && !is_large_data && !is_built && !is_note
}

/// Compare the settings of a repository, or do nothing while the switch is off. `files_whole` is
/// false when the list of files was cut off: then nothing is called a fault.
pub fn in_repo(repo: &RepoView<'_>, files_whole: bool, on: bool) -> Option<Comparison> {
    on.then(|| compare::compare(&read(repo), files_whole))
}

/// Read both ends of a repository.
pub fn read(repo: &RepoView<'_>) -> Ends {
    let files = crate::ends_files::without_marks(repo.files);
    let repo = &RepoView {
        spec: repo.spec,
        files: &files,
        highlight_budget: repo.highlight_budget,
    };
    let packages = Packages::read(repo.files);
    let mut ends = Ends::default();
    let programs = programs::Programs::read(repo.files, &packages);
    let tools = tools::Tools::read(repo.files, &packages, &programs);
    let mut loads = loading::Loads::default();
    code::read(repo.files, &packages, &tools, &mut ends, &mut loads);
    python::read(repo.files, &packages, &mut ends, &mut loads);
    let stops = ends.reads.iter().filter(|r| r.need >= Need::Must);
    let stops: BTreeSet<&str> = stops.map(|r| r.place.file.as_str()).collect();
    ends.on_demand = loads.on_demand(repo.files, &stops);
    unread_forms::read(repo.files, &mut ends);
    example_file::read(repo.files, &packages, &mut ends);
    pages::read(repo.files, &packages, &mut ends);
    programs.set(&mut ends);
    started::read(repo, &packages, &mut ends);
    workflows::read(repo.files, &packages, &mut ends);
    let read: BTreeSet<&str> = ends.reads.iter().map(|r| r.name.as_str()).collect();
    let is_of_others = |name: &str| may_read::is_of_the_system(name) && !read.contains(name);
    let (of_others, sets) = std::mem::take(&mut ends.sets)
        .into_iter()
        .partition(|s| is_of_others(s.name.as_str()));
    ends.sets = sets;
    ends.of_the_system = of_others;
    mentions::read(repo.files, &packages, &mut ends);
    handed_on::read(repo.files, &mut ends);
    whole_ends::read(repo.files, &mut ends);
    longer_names(&mut ends);
    by_word::read(repo.files, &packages, &mut ends);
    odd_words::read(repo.files, &mut ends);
    odd_starts::read(repo.files, &mut ends);
    lone_reads::read(repo.files, &mut ends);
    one_word::read(repo.files, &mut ends);
    short_words::read(repo.files, &mut ends);
    may_read::read(repo, &packages, &mut ends);
    documented::read(repo.files, &mut ends);
    ends
}

/// A setting that a file names with the longer name it may have there is given.
fn longer_names(ends: &mut Ends) {
    let named = |name: &&form::SettingName| ends.sets.iter().any(|s| s.name == **name);
    let longer: Vec<_> = ends.also.keys().filter(named).cloned().collect();
    for longer in longer {
        let name = ends.also.get(&longer);
        for read in ends.reads.iter_mut().filter(|r| Some(&r.name) == name) {
            read.need = read.need.min(Need::CanDoWithout);
        }
        ends.used.insert(longer);
    }
}
