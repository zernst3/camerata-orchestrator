//! The routes of the checks findings depend on. Each is one request and one step for the reviewer:
//!
//! - `POST /api/projects/:id/checks`: a check with its severity and its Confirmed.
//! - `POST /api/projects/:id/checks/answer`: what somebody found out.
//! - `POST /api/projects/:id/checks/undo`: take back the answer or the check with all its parts.
//! - `POST /api/projects/:id/checks/finish`: write what is missing of a save that was cut short.
//! - `POST /api/projects/:id/checks/use-again`: bring a check over with its stale decision.
//!
//! The rows carry their checks to the screen ([`crate::review_view`]), so nothing is read here. What
//! is written stands in [`super::write`].

// A refusal is the whole response, as in the routes of the decisions and the edits.
#![allow(clippy::result_large_err)]

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use camerata_api_types::checks::wire::{
    AnswerCheckReq, ChecksDone, ChecksReq, NewCheckReq, UseCheckAgainReq,
};
use camerata_api_types::edits::EditError;

use super::write::Work;
use super::CheckStoreError;
use crate::served_inspection::{writable, InspectionQuery};
use crate::AppState;

pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route("/api/projects/:id/checks", post(post_check))
        .route("/api/projects/:id/checks/answer", post(post_answer))
        .route("/api/projects/:id/checks/undo", post(post_undo))
        .route("/api/projects/:id/checks/finish", post(post_finish))
        .route("/api/projects/:id/checks/use-again", post(post_use_again))
}

pub(super) fn refusal(status: StatusCode, code: &str, message: impl Into<String>) -> Response {
    (
        status,
        Json(EditError {
            ok: false,
            code: code.to_string(),
            message: message.into(),
        }),
    )
        .into_response()
}

pub(super) fn store_refusal(e: &CheckStoreError) -> Response {
    let code = match e {
        CheckStoreError::NotFound(_) => "not_found",
        CheckStoreError::TakenBack => "check_changed",
        CheckStoreError::Corrupt => return corrupt_response(),
        CheckStoreError::Persist(_) => "persist_failed",
    };
    refusal(StatusCode::from(e), code, e.to_string())
}

pub(super) fn no_inspection() -> Response {
    refusal(
        StatusCode::CONFLICT,
        "no_inspection",
        "This project has no completed inspection. Run an audit first.",
    )
}

/// The 503 for a project whose check file was damaged.
pub(crate) fn corrupt_response() -> Response {
    refusal(
        StatusCode::SERVICE_UNAVAILABLE,
        "store_corrupt",
        "The check file for this project is damaged and was moved aside (it is kept with a \
         .corrupt ending). Its checks are not loaded and nothing will be written over it. Restore \
         the file, then restart.",
    )
}

/// The checks every route starts with, and what it works on.
fn work<'a>(state: &'a AppState, id: &'a str, q: &InspectionQuery) -> Result<Work<'a>, Response> {
    if state.projects.get(id).is_none() {
        return Err(refusal(
            StatusCode::NOT_FOUND,
            "no_project",
            "no such project",
        ));
    }
    writable(state, id, q.id())?;
    if state.checks.is_corrupt(id) {
        return Err(corrupt_response());
    }
    if state.edits.is_corrupt(id) {
        return Err(crate::edits::routes::corrupt_response());
    }
    if state.decisions.is_corrupt(id) {
        return Err(crate::decisions::routes::corrupt_response());
    }
    Ok(Work {
        state,
        id,
        latest: state
            .inspections
            .named(id, None)
            .ok_or_else(no_inspection)?,
        now: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
    })
}

fn answered<T: serde::Serialize>(done: Result<T, Response>) -> Response {
    match done {
        Ok(done) => Json(done).into_response(),
        Err(refused) => refused,
    }
}

async fn post_check(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<InspectionQuery>,
    Json(req): Json<NewCheckReq>,
) -> Response {
    match work(&state, &id, &q) {
        Ok(work) => answered(work.save(&req).await),
        Err(refused) => refused,
    }
}

async fn post_answer(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<InspectionQuery>,
    Json(req): Json<AnswerCheckReq>,
) -> Response {
    answered(work(&state, &id, &q).and_then(|work| work.answer(&req)))
}

async fn post_undo(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<InspectionQuery>,
    Json(req): Json<ChecksReq>,
) -> Response {
    let done = work(&state, &id, &q).and_then(|work| {
        if req.answer {
            work.undo_answer(&req.checks)
        } else {
            work.undo_check(&req.checks)
        }
    });
    answered(done.map(|()| ChecksDone { checks: req.checks }))
}

async fn post_finish(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<InspectionQuery>,
    Json(req): Json<ChecksReq>,
) -> Response {
    match work(&state, &id, &q) {
        Ok(work) => answered(
            work.finish(&req.checks)
                .await
                .map(|checks| ChecksDone { checks }),
        ),
        Err(refused) => refused,
    }
}

async fn post_use_again(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<InspectionQuery>,
    Json(req): Json<UseCheckAgainReq>,
) -> Response {
    answered(work(&state, &id, &q).and_then(|work| work.use_again(&req)))
}
