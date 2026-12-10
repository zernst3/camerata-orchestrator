//! The scheduler entry routes (#794): `GET` the row, `POST` install and `POST` remove.
//!
//! Each runs the host's file and launchd work on the blocking pool. A refused install or removal
//! answers `409` with the sentence to show and the row as it is after the refusal
//! ([`Refused`]); nothing is left half done.

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use camerata_api_types::scheduler_entry::{InstallReq, Refused, SchedulerEntryView};

use super::SchedulerHost;
use crate::AppState;

/// The sentence when the work could not finish on the blocking pool (it panicked or the server
/// is shutting down). Nothing is claimed done.
const NOT_FINISHED: &str = "Camerata could not finish checking the scheduler entry. Try again.";

async fn on_pool<T: Send + 'static>(
    state: &AppState,
    work: impl FnOnce(&SchedulerHost) -> T + Send + 'static,
) -> Result<T, Response> {
    let host = state.scheduler_host();
    tokio::task::spawn_blocking(move || work(&host))
        .await
        .map_err(|_| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": NOT_FINISHED })),
            )
                .into_response()
        })
}

fn answer(outcome: Result<SchedulerEntryView, (String, SchedulerEntryView)>) -> Response {
    match outcome {
        Ok(view) => Json(view).into_response(),
        Err((error, view)) => (StatusCode::CONFLICT, Json(Refused { error, view })).into_response(),
    }
}

/// `GET /api/schedule/scheduler-entry`: the row as it is now. Reads the file; writes nothing and
/// asks launchd nothing.
pub(crate) async fn get_entry(State(state): State<AppState>) -> Response {
    match on_pool(&state, SchedulerHost::view).await {
        Ok(view) => Json(view).into_response(),
        Err(resp) => resp,
    }
}

/// `POST /api/schedule/scheduler-entry/install`: write, register and read back the text the
/// dialog showed. Only the owner's click on **Install** sends it.
pub(crate) async fn install_entry(
    State(state): State<AppState>,
    Json(req): Json<InstallReq>,
) -> Response {
    let outcome = on_pool(&state, move |host| {
        host.install(&req.shown_text)
            .map_err(|error| (error, host.view()))
    })
    .await;
    match outcome {
        Ok(outcome) => answer(outcome),
        Err(resp) => resp,
    }
}

/// `POST /api/schedule/scheduler-entry/remove`: unregister the entry and delete its file. Only
/// the owner's click on **Remove** in the question sends it.
pub(crate) async fn remove_entry(State(state): State<AppState>) -> Response {
    let outcome = on_pool(&state, |host| {
        host.remove().map_err(|error| (error, host.view()))
    })
    .await;
    match outcome {
        Ok(outcome) => answer(outcome),
        Err(resp) => resp,
    }
}
