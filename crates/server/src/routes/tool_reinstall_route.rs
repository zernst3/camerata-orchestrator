//! `POST /api/tools/:tool/reinstall` (#1115): the app's "Reinstall <tool>" button, the way out of
//! a changed-install refusal (#709). The same reinstall as `camerata tools reinstall <tool>`
//! ([`crate::pinned_tools::reinstall::reinstall_tool`]): the changed folder is moved aside to
//! `changed/<tool>-<UTC time>` under the tooling folder, never deleted, and the pinned version is
//! installed fresh. Offline it refuses and touches nothing. Nothing else reinstalls a tool: no
//! inspection, resume or export calls this.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use camerata_api_types::tool_reinstall::{ReinstallAnswer, ROUTE};

use crate::pinned_tools::reinstall::{reinstall_tool, ReinstallError};
use crate::AppState;

/// The route, for the router to merge in.
pub(crate) fn tool_reinstall_routes() -> Router<AppState> {
    Router::new().route(ROUTE, post(post_tool_reinstall))
}

fn refusal(status: StatusCode, message: &str) -> Response {
    (status, Json(serde_json::json!({ "error": message }))).into_response()
}

/// `POST /api/tools/:tool/reinstall`.
pub(crate) async fn post_tool_reinstall(
    State(state): State<AppState>,
    Path(tool): Path<String>,
) -> Response {
    let env = match state.scan_tool_env() {
        Ok(env) => env,
        Err(why) => return refusal(StatusCode::INTERNAL_SERVER_ERROR, &why),
    };
    match reinstall_tool(&env, &tool).await {
        Ok(done) => Json(ReinstallAnswer {
            sentence: done.sentence(),
        })
        .into_response(),
        Err(e) => {
            let status = match &e {
                ReinstallError::UnknownTool { .. } => StatusCode::NOT_FOUND,
                ReinstallError::NotStarted(_) => StatusCode::CONFLICT,
                ReinstallError::InstallFailed { .. } => StatusCode::BAD_GATEWAY,
            };
            refusal(status, &e.sentence())
        }
    }
}
