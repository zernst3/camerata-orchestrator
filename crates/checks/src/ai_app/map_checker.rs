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
//! never a finding, and the row says why the rule has no answer there.
//!
//! The write-time gate does not run it: a call that has no limit yet is unfinished work, not a
//! violation to bounce. The inspection and the CI check do.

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
        if found.map.call_sites().is_empty() && found.unread.is_empty() {
            return Vec::new();
        }
        let report = run_checks(&found.map, repo, &registered_checks());
        let mut rows = report.violations;
        for note in report.coverage_notes {
            let at = note.entry.as_ref().and_then(|id| place(&found.map, id));
            rows.push(not_assessed(
                &note.rule_id,
                at,
                format!("Not determined for this model call: {}.", note.reason),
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

    fn runs_at_write_time(&self) -> bool {
        false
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
