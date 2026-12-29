//! The app compared with its database (#1776): the queries it makes against the schema that the
//! files of its repositories describe.
//!
//! Code reads both sides ([`camerata_checks::app_database`]), which asks no model and spends
//! nothing. In an inspection with a review a reviewer then reads each difference again
//! ([`in_scan`]), and what it confirms is a row under [`RULE`]. Without one the differences are for
//! the operator alone: the block `app_database` of the saved report and the notes of the run. The
//! design is `docs/design/2026-12-23_compare-app-and-database.md`.
//!
//! Off unless `CAMERATA_FEATURE_COMPARE_APP_AND_DATABASE=true`
//! ([`camerata_api_types::features::Feature::CompareAppAndDatabase`]).

pub(crate) mod in_scan;
mod model_rules;
mod notes;
pub(crate) mod read_here;
mod review;
mod rows;

#[cfg(test)]
mod tests;

pub use notes::note_in_scan;

use std::collections::BTreeMap;

use camerata_api_types::app_database::{AppDatabase, RepoDatabase, Saved};
use camerata_checks::app_database as code;

/// The rule a difference between an app and its database falls under.
pub const RULE: &str = "ARCH-APP-DATABASE-AGREE-1";

type Files = [(String, String)];

/// The files that the inspection did not read, each list with its reason.
pub(crate) struct LeftOut<'a> {
    pub(crate) files: [(&'static str, &'a Vec<String>); 7],
    /// Those of them that are read here after all.
    pub(crate) read_here: Vec<(String, String)>,
}

/// What one repository asks its database for and what its files say that the database holds.
/// `generated` are files that a tool wrote and that the inspection keeps apart: the types of the
/// live database may be one. Its queries are no problem of the app: the tool writes them again.
pub(crate) async fn of_repo(
    files: &Files,
    generated: &Files,
    left_out: &LeftOut<'_>,
) -> Saved<RepoDatabase> {
    let all: Vec<(String, String)> = [files, generated, &left_out.read_here].concat();
    let read = tokio::task::spawn_blocking(move || code::read(&all, &code::readers())).await;
    let mut found = read.unwrap_or_else(|e| {
        let why = crate::crash_text::of_join(&e);
        code::not_read_at_all(&format!("reading it failed: {why}"))
    });
    found = code::without_queries_of(found, generated.iter().map(|(path, _)| path.as_str()));
    for (why, paths) in left_out.files {
        let is_read = |path: &&String| left_out.read_here.iter().any(|(read, _)| read == *path);
        let paths: Vec<String> = paths.iter().filter(|p| !is_read(p)).cloned().collect();
        found.add(code::left_out(&paths, why));
    }
    Saved::Read(found)
}

/// Compare the queries with the schemas. Only once every repository was read: the files of a missing
/// one may make what looks missing.
pub(crate) fn compare(both: &mut AppDatabase) {
    let read = |(repo, saved): (&String, &Saved<RepoDatabase>)| {
        saved.read().map(|found| (repo.clone(), found.clone()))
    };
    let repos: BTreeMap<String, RepoDatabase> = both.repos.iter().filter_map(read).collect();
    both.comparison = Some(Saved::Read(code::compare::compare(&repos)));
}

/// How many differences a repository gives when it is compared alone, for the estimate before the
/// start. An app whose SQL files stand in another repository gives none, here and in the inspection.
pub(crate) fn differences_of(facts: &crate::preflight::RepoScanFacts) -> usize {
    let read = code::read(&facts.files, &code::readers());
    let alone = BTreeMap::from([(facts.repo.clone(), read)]);
    code::compare::compare(&alone).differences.len()
}
