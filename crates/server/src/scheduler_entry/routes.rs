//! The scheduler entry routes (#794): `GET` the row, `POST` install and `POST` remove.
//!
//! Each runs the host's file and launchd work on the blocking pool. A refused install or removal
//! answers `409` with the sentence to show and the row as it is after the refusal
//! ([`Refused`]); nothing is left half done.

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use camerata_api_types::scheduler_entry::{
    not_removed_because, InstallReq, Refused, RemoveReq, SchedulerEntryView, NOT_CONFIRMED_REASON,
};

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

/// The row after a done install or removal, or `409` with the refusal's sentence and the row as
/// it is after it.
fn answer(host: &SchedulerHost, outcome: Result<SchedulerEntryView, String>) -> Response {
    match outcome {
        Ok(view) => Json(view).into_response(),
        Err(error) => (
            StatusCode::CONFLICT,
            Json(Refused {
                error,
                view: host.view(),
            }),
        )
            .into_response(),
    }
}

/// `GET /api/schedule/scheduler-entry`: the row as it is now. Reads the file and, when it is what
/// Camerata installs, asks launchd whether it lists the job (#1002); writes nothing.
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
    on_pool(&state, move |host| {
        answer(host, host.install(&req.shown_text))
    })
    .await
    .unwrap_or_else(|resp| resp)
}

/// `POST /api/schedule/scheduler-entry/remove` with `{ "confirmed": true }`: unregister the entry
/// and delete its file. Only the owner's click on **Remove** in the question sends it; the JSON
/// body keeps a plain form post from another page out.
pub(crate) async fn remove_entry(
    State(state): State<AppState>,
    Json(req): Json<RemoveReq>,
) -> Response {
    on_pool(&state, move |host| {
        let outcome = if req.confirmed {
            host.remove()
        } else {
            Err(not_removed_because(NOT_CONFIRMED_REASON))
        };
        answer(host, outcome)
    })
    .await
    .unwrap_or_else(|resp| resp)
}
