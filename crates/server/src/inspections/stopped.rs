//! What becomes of the report of an inspection the person stopped.

use super::{is_finished, InspectionEntry, InspectionKind, InspectionStore};
use crate::onboard::ScanReport;
use crate::AppState;

impl InspectionStore {
    /// [`Self::append`] for an inspection the person stopped, with the entry also when it could not
    /// be written. Its report is saved and can be
    /// opened, and it never takes the place of a finished one: the project's latest inspection
    /// stays the latest, and the stopped one stands right before it.
    pub(crate) fn append_stopped(
        &self,
        entry: InspectionEntry,
    ) -> (InspectionEntry, Result<(), std::io::Error>) {
        let started_at = entry.started_at.clone();
        let unfinished = !is_finished(&entry.report);
        self.insert(entry, |latest| {
            is_finished(&latest.report) && (unfinished || latest.started_at > started_at)
        })
    }
}

impl AppState {
    /// Whether an inspection the person stopped is a finished one all the same: its report misses
    /// nothing, so it takes the place and leaves the evidence of any other. Not when a newer
    /// finished inspection of the project is there by now.
    pub(crate) fn missed_nothing(&self, project_id: Option<&str>, report: &ScanReport) -> bool {
        let latest = project_id.and_then(|id| self.inspections.latest(id));
        is_finished(report)
            && !latest.is_some_and(|latest| {
                is_finished(&latest.report) && latest.started_at > report.provenance.started_at
            })
    }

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
        let (entry, written) = self.inspections.append_stopped(entry);
        if let Err(e) = written {
            tracing::warn!(
                project = project_id,
                error = %e,
                "could not persist the stopped inspection; it will not survive a restart"
            );
        }
        // Asked after a failed write too: the copy in memory was made before it. By the entry's own
        // id, because an inspection whose run could not be saved has no run id.
        let is_this = |latest: InspectionEntry| latest.id == entry.id;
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
