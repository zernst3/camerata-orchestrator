//! `GET /api/projects/:id/rewrite-advisory`: the operator's rewrite advisory for the project's
//! latest inspection, or the one the `inspection` query names (#790), for the cockpit's internal
//! panel.
//!
//! OPERATOR ONLY, like the file `camerata inspect` writes beside the failure report. The answer
//! is [`crate::rewrite_advisory::compute`] over the inspection as it was stored at the end of the
//! run (the same pure function the command line writes to disk, so the two say the same), never
//! over the reviewer's decisions, and nothing here reaches an export: the export request has no
//! advisory field and the release gate refuses any package that names one.

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use camerata_api_types::review_view::ReviewViewError;

use crate::rewrite_advisory::{compute, AdvisoryDocument};
use crate::served_inspection::{served, InspectionQuery};
use crate::AppState;

/// The route, for the router to merge in.
pub(crate) fn rewrite_advisory_routes() -> Router<AppState> {
    Router::new().route(
        "/api/projects/:id/rewrite-advisory",
        get(get_rewrite_advisory),
    )
}

fn refusal(status: StatusCode, code: &str, message: &str) -> Response {
    (
        status,
        Json(ReviewViewError {
            ok: false,
            code: code.to_string(),
            message: message.to_string(),
        }),
    )
        .into_response()
}

/// `GET /api/projects/:id/rewrite-advisory`.
pub(crate) async fn get_rewrite_advisory(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(inspection): Query<InspectionQuery>,
) -> Response {
    if state.projects.get(&id).is_none() {
        return refusal(StatusCode::NOT_FOUND, "no_project", "no such project");
    }
    // The inspection the screen shows: the latest, or the one the id names (an unknown id is
    // refused here with its one sentence).
    let shown = match served(&state, &id, inspection.id()) {
        Ok(shown) => shown.map(|s| s.entry),
        Err(refused) => return refused,
    };
    let Some(shown) = shown else {
        return refusal(
            StatusCode::CONFLICT,
            "no_inspection",
            "This project has no completed inspection yet. Run an audit first.",
        );
    };
    // The rules give each rule its enforcement tier and each Fix its authored effort: the rules
    // the inspection ran with (its run's snapshot), never the live library. Without verified
    // rules both are left to the rows (#560).
    let corpus = crate::export_rules::rules_for_review(&state, &id, shown.report.run_id.as_deref());
    Json(AdvisoryDocument {
        rewrite_advisory: compute(&shown.report, corpus.as_ref()),
    })
    .into_response()
}
