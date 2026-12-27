//! The rules' severity bounds on the inspections this store holds.
//!
//! An inspection an older build saved holds the severities that build gave its rows. Every export
//! applies today's bounds with the inspection's own rules, so the store applies them too, the
//! moment it holds an entry and its rules together: when the store opens, when an entry is added
//! or its report replaced, and when the rules are kept later. Every reader then gets one severity
//! for a row, before any decision is made on it.

use super::{InspectionEntry, InspectionStore};
use crate::onboard::ScanReport;
use crate::run_store::rule_snapshot;
use crate::severity_bounds::settle::{mark_raised_since, settle_saved_report};

/// This moment in whole seconds, as the decisions it is compared with are stamped.
fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

impl InspectionStore {
    /// Settle `entry` under the rules kept for it. `false` when nothing changed, or when its rules
    /// are not kept, do not verify or did not load in full (its export refuses then, and says why).
    /// `earlier` is the report this one replaces.
    pub(super) fn settle(&self, entry: &mut InspectionEntry, earlier: Option<&ScanReport>) -> bool {
        self.settle_at(entry, earlier, &now())
    }

    /// Settle an entry that takes the place of, or follows, the reports in `earlier` (the newest
    /// first), and mark the rows that were less severe there
    /// ([`crate::severity_bounds::settle::mark_raised_since`]). That needs no rules: the new
    /// report may have found the row more severe by itself.
    pub(super) fn settle_after<'a>(
        &self,
        entry: &mut InspectionEntry,
        earlier: impl IntoIterator<Item = &'a ScanReport>,
    ) {
        let now = now();
        let mut earlier = earlier.into_iter().peekable();
        self.settle_at(entry, earlier.peek().copied(), &now);
        mark_raised_since(&mut entry.report, earlier, &now);
    }

    fn settle_at(
        &self,
        entry: &mut InspectionEntry,
        earlier: Option<&ScanReport>,
        now: &str,
    ) -> bool {
        let Some(digest) = entry.rule_digest.as_deref() else {
            return false;
        };
        if rule_snapshot::refuse_unloaded_rules(&entry.report).is_err() {
            return false;
        }
        let Ok(Some(bytes)) = self.rule_snapshot_bytes(digest) else {
            return false;
        };
        let Ok(rules) = rule_snapshot::decode_shared(&bytes, digest) else {
            return false;
        };
        settle_saved_report(&mut entry.report, &rules, earlier, now)
    }

    /// Keep the rules of an entry recorded before they were kept beside it, when its run's folder
    /// still holds them: what its first export would do ([`crate::export_rules`]), done before the
    /// first screen. `true` when the entry names its rules now and did not before.
    fn adopt_run_rules(&self, entry: &mut InspectionEntry) -> bool {
        if entry.rule_digest.is_some() {
            return false;
        }
        let Some(run_id) = entry.report.run_id.as_deref() else {
            return false;
        };
        // No run, or one that kept no rules: the export says so, and there is nothing to settle.
        let Ok(snapshot) = rule_snapshot::read_run(run_id) else {
            return false;
        };
        if let Err(e) = self.keep_rule_snapshot(&snapshot.digest, &snapshot.bytes) {
            tracing::warn!(run = run_id, error = %e, "could not keep the rules beside the inspection");
            return false;
        }
        entry.rule_digest = Some(snapshot.digest);
        true
    }

    /// [`Self::settle`] over every entry read from disk. A project whose entries changed is saved
    /// at once, so the moment a row was raised is the first time the app opened with it and not
    /// each start.
    pub(super) fn settle_loaded(&self) {
        let mut guard = self.lock();
        for (project_id, list) in guard.iter_mut() {
            let mut changed = 0;
            for entry in list.iter_mut() {
                let named = self.adopt_run_rules(entry);
                if self.settle(entry, None) || named {
                    changed += 1;
                }
            }
            if changed == 0 {
                continue;
            }
            tracing::info!(
                project = project_id.as_str(),
                inspections = changed,
                "brought inspections an older build saved up to their rules' severity limits"
            );
            if let Err(e) = self.persist_locked(project_id, list) {
                tracing::warn!(
                    project = project_id.as_str(),
                    error = %e,
                    "could not save the severities the rules gave to saved inspections"
                );
            }
        }
    }
}

#[cfg(test)]
#[path = "settled_severities_tests.rs"]
mod tests;
