//! The map checks as one checker the inspection runs (#382).
//!
//! A map check ([`AiMapCheck`](super::registry::AiMapCheck)) reads the AI surface map, not files.
//! The inspection runs [`ArchChecker`]s over files. [`AiMapChecker`] stands between them: it
//! builds the map from the files it is handed, runs every registered map check over it and hands
//! back their rows. A rule it answers is therefore never sent to a model (owner ruling on #369),
//! and a rule that lands in a [`CHECK_SLOTS`](super::registry::CHECK_SLOTS) slot runs in the
//! inspection by adding its id to [`MAP_RULE_IDS`], one line.
//!
//! A coverage note becomes a `NotAssessed` row at the call it is about, with the reason. It is
//! never a finding, and the row says why the rule has no answer there. Calls with the same open
//! question for the same reason are one row, which lists every one of them ([`places_of`]).
//!
//! Like every checker, it also runs in the CI check and at write time, where a `NotAssessed` row
//! never bounces an agent.

use super::checks::unbounded_use;
use super::inventory::Location;
use super::patterns::browser_provider::BrowserProviderChecker;
use super::registry::{registered_checks, run_checks};
use crate::arch_checker::{ArchChecker, ArchViolation, RepoView, ViolationGrade, SEVERITY_INFO};
use crate::model_calls::{model_call_inventory, AiAppDomain};

/// The rules the registered map checks answer.
pub const MAP_RULE_IDS: &[&str] = &[super::checks::unbounded_use::RULE_MODEL_USE_BOUNDED];

/// The languages the map reads.
const MAP_GLOBS: &[&str] = &[
    "**/*.ts", "**/*.tsx", "**/*.mts", "**/*.cts", "**/*.js", "**/*.jsx", "**/*.mjs", "**/*.cjs",
    "**/*.py",
];

/// Every registered map check, as one checker.
#[derive(Debug, Clone, Copy, Default)]
pub struct AiMapChecker;

impl ArchChecker for AiMapChecker {
    fn rule_ids(&self) -> &'static [&'static str] {
        MAP_RULE_IDS
    }

    fn interest_globs(&self) -> &'static [&'static str] {
        MAP_GLOBS
    }

    /// Where a call runs is on the map, and it is decided from the same files the browser rule
    /// asks for.
    fn extra_interest_paths(&self, files: &[(String, String)]) -> Vec<String> {
        BrowserProviderChecker.extra_interest_paths(files)
    }

    fn check(&self, repo: &RepoView<'_>) -> Vec<ArchViolation> {
        // The rules are armed only where stack detection found AI use, and a repository with
        // none has no call site, so an armed map is never wrong here.
        let Some(found) = model_call_inventory(repo, AiAppDomain::Armed) else {
            return Vec::new();
        };
        // An agent library the map does not read is named once, where it is loaded.
        let mut rows: Vec<ArchViolation> = unbounded_use::agent_libraries(repo)
            .into_iter()
            .map(|used| ArchViolation {
                file: used.file,
                line: used.line,
                ..not_assessed(
                    unbounded_use::RULE_MODEL_USE_BOUNDED,
                    None,
                    format!(
                        "This app uses {}. Its step limits were not looked at.",
                        used.library
                    ),
                )
            })
            .collect();
        if found.map.call_sites().is_empty() && found.unread.is_empty() {
            return rows;
        }
        let report = run_checks(&found.map, repo, &registered_checks());
        rows.extend(report.violations);
        // Calls with one open question for one reason are one row, at the first of them.
        let mut open: Vec<((String, String), Vec<&Location>)> = Vec::new();
        for note in report.coverage_notes {
            let at = note.entry.as_ref().and_then(|id| place(&found.map, id));
            let question = (note.rule_id, note.reason.to_string());
            match open.iter_mut().find(|(asked, _)| *asked == question) {
                Some((_, places)) => places.extend(at),
                None => open.push((question, at.into_iter().collect())),
            }
        }
        for ((rule, reason), mut places) in open {
            places.sort_by(|a, b| (a.file.as_str(), a.line).cmp(&(b.file.as_str(), b.line)));
            rows.push(not_assessed(
                &rule,
                places.first().copied(),
                open_message(&reason, &places),
            ));
        }
        // A file the map could not read may hold a call: each rule says so once, at the file.
        for file in &found.unread {
            for rule in MAP_RULE_IDS {
                rows.push(ArchViolation {
                    file: file.file.clone(),
                    line: 1,
                    ..not_assessed(
                        rule,
                        None,
                        format!("Not determined for this file: {}.", file.reason),
                    )
                });
            }
        }
        rows
    }
}

fn place<'m>(
    map: &'m super::inventory::AiInventory,
    id: &super::inventory::EntryId,
) -> Option<&'m Location> {
    map.call_site(id).map(|s| s.location()).or_else(|| {
        map.vector_stores()
            .iter()
            .find(|s| s.id() == id)
            .map(|s| s.location())
    })
}

/// Words before the places of a row that stands for several calls.
const THE_CALLS: &str = " The calls: ";

fn open_message(reason: &str, places: &[&Location]) -> String {
    if places.len() < 2 {
        return format!("Not determined for this model call: {reason}.");
    }
    let shown: Vec<String> = places
        .iter()
        .map(|at| format!("{}:{}", at.file.as_str(), at.line))
        .collect();
    let (last, first) = shown.split_last().map_or(("", &[][..]), |(l, f)| (l, f));
    format!(
        "Not determined for {} model calls: {reason}.{THE_CALLS}{} and {last}.",
        places.len(),
        first.join(", ")
    )
}

/// Every place a row stands for: the calls it lists, or its own line.
pub fn places_of(row: &ArchViolation) -> Vec<(String, usize)> {
    let listed = (row.grade == ViolationGrade::NotAssessed)
        .then(|| row.message.rsplit_once(THE_CALLS))
        .flatten();
    let Some((_, calls)) = listed else {
        return vec![(row.file.clone(), row.line)];
    };
    calls
        .trim_end_matches('.')
        .split(", ")
        .flat_map(|part| part.split(" and "))
        .filter_map(|part| {
            let (file, line) = part.rsplit_once(':')?;
            Some((file.to_string(), line.parse().ok()?))
        })
        .collect()
}

/// The one place a map check's open question becomes a row.
fn not_assessed(rule: &str, at: Option<&Location>, message: String) -> ArchViolation {
    ArchViolation {
        grade: ViolationGrade::NotAssessed,
        rule_id: rule.to_string(),
        file: at.map(|l| l.file.as_str().to_string()).unwrap_or_default(),
        line: at.map_or(0, |l| l.line as usize),
        object: None,
        message,
        severity: SEVERITY_INFO,
    }
}

#[cfg(test)]
mod tests;
