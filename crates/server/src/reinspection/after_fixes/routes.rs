//! The server routes of the inspection after the fixes. All of them are behind the switch
//! `inspection_after_fixes` ([`crate::feature_gate::ROUTE_TABLE`]), and no screen calls them yet.
//!
//! - `GET  .../after-fixes`: every status with its evidence, and what waits for the owner.
//! - `POST .../after-fixes/review`: confirm, revoke or correct one status.
//! - `POST .../after-fixes/report`: the finished report as a PDF, or every reason against it.

use axum::extract::{Path, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;

use super::gate::{release, ReleaseError};
use super::page::Names;
use super::review::{Action, ReviewEvent};
use super::{AfterFixes, ReviewError};
use crate::reinspection::delivered::{DeliveredRows, RowId};
use crate::AppState;

/// The body of a review request. The time is the server's.
#[derive(Debug, Deserialize)]
pub struct ReviewReq {
    pub row: RowId,
    #[serde(flatten)]
    pub action: Action,
    #[serde(default)]
    pub reason: String,
    pub by: String,
}

fn refused(status: StatusCode, message: &str) -> Response {
    let body = serde_json::json!({ "ok": false, "message": message });
    (status, Json(body)).into_response()
}

fn not_found() -> Response {
    refused(
        StatusCode::NOT_FOUND,
        &ReviewError::NoSuchReview.to_string(),
    )
}

/// What the owner reads: the reviewed statuses, the counts and the claim they allow today.
/// `outdated`: they were found from another report than the inspection has now.
fn answer(kept: &AfterFixes, outdated: bool) -> Response {
    let reviewed = kept.reviewed();
    let facts = super::facts::Facts::of(&reviewed);
    let waiting: Vec<&RowId> = reviewed
        .waiting()
        .into_iter()
        .map(|p| &p.found.row)
        .collect();
    Json(serde_json::json!({
        "ok": true,
        "outdated": outdated,
        "problems": reviewed.problems,
        "new_problems": reviewed.new_problems(),
        "changed": kept.verification.changed,
        "waiting": waiting,
        "claim": super::claim::claim(&facts, &super::page::commit_name(&reviewed)),
        "facts": facts,
        "not_completed": kept.verification.not_completed,
        "events": kept.events,
    }))
    .into_response()
}

/// `GET /api/projects/:id/inspections/:inspection/after-fixes`.
pub(crate) async fn read(
    State(state): State<AppState>,
    Path((project, inspection)): Path<(String, String)>,
) -> Response {
    match kept(&state, &project, &inspection) {
        Some(found) => answer(&found.review, found.outdated),
        None => not_found(),
    }
}

/// `POST /api/projects/:id/inspections/:inspection/after-fixes/review`.
pub(crate) async fn review(
    State(state): State<AppState>,
    Path((project, inspection)): Path<(String, String)>,
    Json(req): Json<ReviewReq>,
) -> Response {
    let event = ReviewEvent {
        row: req.row,
        action: req.action,
        reason: req.reason,
        by: req.by,
        at: crate::client_source::records::now_rfc3339(),
    };
    match state
        .inspections
        .review_after_fixes(&project, &inspection, event)
    {
        Ok(kept) => answer(&kept, false),
        Err(ReviewError::NoSuchReview) => not_found(),
        Err(why @ ReviewError::Outdated) => refused(StatusCode::CONFLICT, &why.to_string()),
        Err(why @ ReviewError::Refused(_)) => {
            refused(StatusCode::UNPROCESSABLE_ENTITY, &why.to_string())
        }
        Err(why @ ReviewError::NotSaved(_)) => {
            refused(StatusCode::INTERNAL_SERVER_ERROR, &why.to_string())
        }
    }
}

/// `POST /api/projects/:id/inspections/:inspection/after-fixes/report`.
pub(crate) async fn report(
    State(state): State<AppState>,
    Path((project, inspection)): Path<(String, String)>,
) -> Response {
    let Some(found) = kept(&state, &project, &inspection) else {
        return not_found();
    };
    if found.outdated {
        return refused(StatusCode::CONFLICT, &ReviewError::Outdated.to_string());
    }
    let Some(delivered) = found.delivered else {
        return refused(
            StatusCode::UNPROCESSABLE_ENTITY,
            &crate::reinspection::earlier::LinkRefusal::NothingDelivered.to_string(),
        );
    };
    let Some(project) = state.projects.get(&project) else {
        return not_found();
    };
    let mut options = crate::report_export::ReportOptions::default();
    options.apply_env_defaults();
    let names = Names {
        client_name: crate::report_export::clean_client_name(&project.client_name),
        brand: Some(options.brand).filter(|b| !b.trim().is_empty()),
        prepared_by: options.prepared_by,
    };
    match release(
        &found.review.reviewed(),
        &delivered,
        &names,
        chrono::Utc::now(),
        false,
    )
    .await
    {
        Ok(report) => (
            [
                (header::CONTENT_TYPE, "application/pdf"),
                (
                    header::CONTENT_DISPOSITION,
                    "attachment; filename=\"inspection-after-the-fixes.pdf\"",
                ),
            ],
            report.pdf,
        )
            .into_response(),
        Err(ReleaseError::Refused(problems)) => (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(serde_json::json!({
                "ok": false,
                "gate": "inspection_after_fixes",
                "message": ReleaseError::Refused(problems.clone()).to_string(),
                "problems": problems,
            })),
        )
            .into_response(),
        Err(why @ ReleaseError::Compile(_)) => {
            refused(StatusCode::INTERNAL_SERVER_ERROR, &why.to_string())
        }
    }
}

/// What the routes read of one inspection.
struct Kept {
    review: AfterFixes,
    /// The inspection has another report than the one the statuses were found from.
    outdated: bool,
    /// The rows its original package was delivered with.
    delivered: Option<DeliveredRows>,
}

fn kept(state: &AppState, project: &str, inspection: &str) -> Option<Kept> {
    state.inspections.read(project, |entries| {
        let entry = entries.iter().find(|e| e.id == inspection)?;
        let review = entry.after_fixes.clone()?;
        let original = &review.verification.original;
        let delivered = entries
            .iter()
            .find(|e| e.id == original.inspection.0)
            .and_then(|e| e.delivered.iter().find(|d| d.package == original.package))
            .cloned();
        Some(Kept {
            outdated: review.is_outdated(&entry.report),
            review,
            delivered,
        })
    })
}

#[cfg(test)]
#[path = "routes_tests.rs"]
mod tests;
