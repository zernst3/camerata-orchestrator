//! How far the inspections of every project have come, for the cards of the Projects home.
//!
//! `GET /api/projects/inspections` answers counts only ([`ProjectInspections`]), for all projects
//! at once: the folder of runs is read once and no saved report is copied. The rows of one project
//! are `GET /api/projects/:id/inspection-history`.
//!
//! The kinds are the list's own ([`crate::inspection_history`]): a run that recorded its report
//! again counts by its newest record, and a run that saved no report counts from the run store. A
//! run that works now counts as running also when an earlier attempt of it saved a report.

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use camerata_api_types::project_inspections::{InspectionsByProject, ProjectInspections};

use crate::inspection_history::{state_of_report, HistoryState};
use crate::inspections::InspectionEntry;
use crate::run_store::{InspectionStatus, RunRecord};
use crate::AppState;

/// The counts of one project: `entries` are its saved inspections, oldest first, as the store
/// keeps them, and `runs` its saved runs, newest first.
fn counts<'a>(
    entries: &[InspectionEntry],
    runs: impl Iterator<Item = &'a (RunRecord, InspectionStatus)>,
) -> ProjectInspections {
    let mut out = ProjectInspections::default();
    let mut with_report: std::collections::HashSet<&str> = std::collections::HashSet::new();
    for entry in entries.iter().rev() {
        if let Some(run) = entry.report.run_id.as_deref() {
            if !with_report.insert(run) {
                continue;
            }
        }
        let newest = if state_of_report(&entry.report) == HistoryState::Complete {
            &mut out.complete
        } else {
            &mut out.in_part
        };
        newest.get_or_insert(entry.repos.len());
    }
    for (run, status) in runs {
        let newest = match status {
            InspectionStatus::Live => &mut out.running,
            InspectionStatus::Interrupted | InspectionStatus::Incomplete
                if !with_report.contains(run.run_id.as_str()) =>
            {
                &mut out.not_finished
            }
            _ => continue,
        };
        newest.get_or_insert(run.repos.len());
    }
    out
}

/// `GET /api/projects/inspections`: every project of this server with its counts.
async fn all_projects(State(state): State<AppState>) -> Response {
    let sets = crate::routes::project_repo_sets(&state);
    let read = tokio::task::spawn_blocking(move || {
        let runs = crate::run_store::saved_runs_in(&crate::run_store::runs_dir());
        sets.iter()
            .map(|set| {
                let of_project = runs.iter().filter(|(record, _)| {
                    crate::routes::run_belongs_to_project(&sets, &set.id, record)
                });
                let counts = state
                    .inspections
                    .read(&set.id, |entries| counts(entries, of_project));
                (set.id.clone(), counts)
            })
            .collect::<InspectionsByProject>()
    })
    .await;
    match read {
        Ok(all) => Json(all).into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

/// The route of the counts.
pub fn routes() -> Router<AppState> {
    Router::new().route("/api/projects/inspections", get(all_projects))
}

#[cfg(test)]
mod tests;
