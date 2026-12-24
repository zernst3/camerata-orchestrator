//! The app compared with its database (#1776): the queries it makes against the schema that the
//! files of its repositories describe.
//!
//! Code reads both sides ([`camerata_checks::app_database`]), so this asks no model and spends
//! nothing. What it finds is for the operator: the block `app_database` of the saved report and the
//! notes of the run. No finding, no export and no record of a rule changes because of it. The
//! design is `docs/design/2026-12-23_compare-app-and-database.md`.
//!
//! Off unless `CAMERATA_FEATURE_COMPARE_APP_AND_DATABASE=true`
//! ([`camerata_api_types::features::Feature::CompareAppAndDatabase`]).

mod notes;

#[cfg(test)]
mod tests;

pub use notes::notes;

use std::collections::BTreeMap;

use camerata_api_types::app_database::{RepoDatabase, Saved};
use camerata_checks::app_database as code;

use crate::onboard::ScanReport;

type Files = [(String, String)];

/// The files that the inspection did not read, each list with its reason.
pub(crate) struct LeftOut<'a> {
    pub(crate) files: [(&'static str, &'a Vec<String>); 7],
}

/// What one repository asks its database for and what its files say that the database holds.
/// `generated` are files that a tool wrote and that the inspection keeps apart: the types of the
/// live database may be one.
pub(crate) async fn of_repo(
    files: &Files,
    generated: &Files,
    left_out: &LeftOut<'_>,
) -> Saved<RepoDatabase> {
    let all: Vec<(String, String)> = files.iter().chain(generated).cloned().collect();
    let read = tokio::task::spawn_blocking(move || code::read(&all, &code::readers())).await;
    let mut found = read.unwrap_or_else(|e| {
        let why = crate::crash_text::of_join(&e);
        code::not_read_at_all(&format!("reading it failed: {why}"))
    });
    for (why, paths) in left_out.files {
        found.add(code::left_out(paths, why));
    }
    Saved::Read(found)
}

/// Compare the queries with the schemas, once every repository was read. With one missing nothing
/// is compared: its files may make what looks missing.
pub(crate) fn compare_in(report: &mut ScanReport) {
    let is_whole = report.repos_not_inspected.is_empty();
    let Some(both) = report.app_database.as_mut().filter(|_| is_whole) else {
        return;
    };
    let read = |(repo, saved): (&String, &Saved<RepoDatabase>)| {
        saved.read().map(|found| (repo.clone(), found.clone()))
    };
    let repos: BTreeMap<String, RepoDatabase> = both.repos.iter().filter_map(read).collect();
    both.comparison = Some(Saved::Read(code::compare::compare(&repos)));
}
