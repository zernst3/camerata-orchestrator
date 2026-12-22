//! A saved run with no report in the list.

use crate::inspection_history::{rows, HistoryState, NO_REPORT};
use crate::run_store::{InspectionStatus, InspectionSummary, RunOrigin};

use super::REPO;

/// A saved run that never produced a report is listed so the operator can see it was there, and
/// says why it cannot be opened; a run that did produce one is not listed twice.
#[test]
fn a_run_with_no_report_is_listed_and_cannot_be_opened() {
    fn run(id: &str, started: &str, status: InspectionStatus) -> InspectionSummary {
        InspectionSummary {
            id: id.to_string(),
            started: started.to_string(),
            repos: vec![REPO.to_string()],
            status,
            origin: RunOrigin::Cockpit,
            remaining_parts: 2,
            estimate_usd: 0.0,
            estimate_kind: camerata_api_types::inspection_estimate::EstimateKind::NotKnown,
            resumable_here: true,
            reasons: Vec::new(),
            started_on_build: None,
            built_from: None,
            other_build: false,
            build_refusal: None,
            can_delete_source: false,
            can_import: false,
            spend_limit_usd: None,
        }
    }
    let listed = rows(
        &[],
        &[
            run(
                "run-a",
                "2026-12-01T10:00:00Z",
                InspectionStatus::Interrupted,
            ),
            run(
                "run-b",
                "2026-12-02T10:00:00Z",
                InspectionStatus::Incomplete,
            ),
            run("run-c", "2026-12-03T10:00:00Z", InspectionStatus::Live),
        ],
    );
    let states: Vec<HistoryState> = listed.iter().map(|r| r.state).collect();
    assert_eq!(
        states,
        [
            HistoryState::Running,
            HistoryState::Failed,
            HistoryState::Stopped
        ]
    );
    for r in &listed {
        assert!(!r.can_open);
        assert_eq!(r.why_not_open.as_deref(), Some(NO_REPORT));
        assert_eq!(r.major_problems, None);
    }
}
