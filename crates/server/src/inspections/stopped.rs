//! What becomes of the report of an inspection the person stopped.

use super::{is_finished, InspectionEntry, InspectionKind, InspectionStore};
use crate::onboard::ScanReport;
use crate::AppState;

impl InspectionStore {
    /// [`Self::append`] for an inspection the person stopped. Its report is saved and can be
    /// opened, and it never takes the place of a finished one: the project's latest inspection
    /// stays the latest, and the stopped one stands right before it.
    pub(crate) fn append_stopped(
        &self,
        entry: InspectionEntry,
    ) -> Result<InspectionEntry, std::io::Error> {
        let started_at = entry.started_at.clone();
        let unfinished = !is_finished(&entry.report);
        self.insert(entry, |latest| {
            is_finished(&latest.report) && (unfinished || latest.started_at > started_at)
        })
    }
}

impl AppState {
    /// Save the report of an inspection the person stopped ([`InspectionStore::append_stopped`]).
    /// The screens show it only when the project has no finished inspection.
    pub(crate) fn set_stopped_scan(
        &self,
        project_id: &str,
        report: ScanReport,
        kind: InspectionKind,
    ) {
        let report = self.prepare_full_inspection(project_id, report);
        let Some(entry) = self.sealed_entry(project_id, &report, kind) else {
            return;
        };
        if let Err(e) = self.inspections.append_stopped(entry) {
            tracing::warn!(
                project = project_id,
                error = %e,
                "could not persist the stopped inspection; it will not survive a restart"
            );
        }
        // Asked after a failed write too: the copy in memory was made before it.
        let is_this = |latest: InspectionEntry| latest.report.run_id == report.run_id;
        if !self.inspections.latest(project_id).is_some_and(is_this) {
            return;
        }
        self.set_last_scan_in_memory(project_id.to_string(), report);
        self.adopt_last_scan_into_draft(project_id);
    }

    /// Put the project's last scan into its onboarding draft, when it has one for these
    /// repositories.
    pub(crate) fn adopt_last_scan_into_draft(&self, project_id: &str) {
        if let Some(stored) = self.get_last_scan(project_id) {
            self.draft.adopt_audit(
                project_id,
                &stored.repos,
                &stored.provenance.finished_at,
                || serde_json::to_value(&stored).unwrap_or(serde_json::Value::Null),
            );
        }
    }
}
