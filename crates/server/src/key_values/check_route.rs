//! `POST /api/projects/:id/key-value-check` (#1005): the key-value check of the project's saved
//! inspection ([`super::backfill`]), the action every export refusal for a missing record offers.
//!
//! Answers `200 { ok: true, message }` once the record is saved, or a refusal with a plain
//! `message` naming the repository and the problem: `404` (no such project, no saved
//! inspection), `409` (an inspection of the project is running, or the saved one already has its
//! run's record) or `422` (`gate: "key_value_check"`: a repository could not be read as the
//! inspection read it). Nothing is written on a refusal. No answer carries a value.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;

use super::backfill::{self, BackfillSource, SavedExclusions, WalkReach};
use super::KeyValueRecord;
use crate::AppState;

/// Why an earlier inspection's refusal offers no check, in place of the way out.
/// The product owner's sentence (PR 1017 ruling, round 2): it names the export that works.
pub const EARLIER_HAS_NO_CHECK: &str =
    "The key-value check covers only the latest inspection of a \
     project, so this earlier inspection cannot be checked and its exports stay refused. Open the \
     latest inspection to export.";

/// The route the action posts to, for `project_id`.
pub fn route_for(project_id: &str) -> String {
    format!("/api/projects/{project_id}/key-value-check")
}

/// The refusal of an export whose inspection has no readable key-value record (#924), with the
/// action that makes one: 422 `{ ok: false, gate: "key_values", message, key_value_check: {
/// label, route } }`. `None` when the record can be checked against (the export goes on, and the
/// sweep still refuses a file that holds a found value). Every export route asks this first, so
/// the refusal is the same sentence and the same offer whichever export was tried.
///
/// `earlier` is an earlier inspection opened by its id (#790), whose triage log may be exported:
/// the check makes the record of the latest inspection only, so an earlier one is offered no
/// check, and its sentence says why in place of the way out.
pub(crate) fn refuse_unrecorded(
    project_id: &str,
    record: &KeyValueRecord,
    earlier: bool,
) -> Option<Response> {
    let why = record.for_export().err()?;
    if earlier {
        let what = why
            .strip_suffix(super::KEY_VALUE_CHECK_WAY_OUT)
            .unwrap_or(&why)
            .trim_end();
        return Some(
            (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(serde_json::json!({
                    "ok": false,
                    "gate": "key_values",
                    "message": format!("{what} {EARLIER_HAS_NO_CHECK}"),
                })),
            )
                .into_response(),
        );
    }
    Some(
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(serde_json::json!({
                "ok": false,
                "gate": "key_values",
                "message": why,
                "key_value_check": {
                    "label": backfill::ACTION_LABEL,
                    "route": route_for(project_id),
                },
            })),
        )
            .into_response(),
    )
}

fn refuse(status: StatusCode, message: impl Into<String>, repo: Option<&str>) -> Response {
    (
        status,
        Json(serde_json::json!({
            "ok": false,
            "gate": "key_value_check",
            "repo": repo,
            "message": message.into(),
        })),
    )
        .into_response()
}

/// The handler. See the module docs.
pub(crate) async fn check_key_values(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    let Some(project) = state.projects.get(&id) else {
        return refuse(StatusCode::NOT_FOUND, "There is no such project.", None);
    };
    // A running inspection may move the checkout or save a new inspection under the check.
    if state.jobs.has_running_for_project(&id) {
        return refuse(
            StatusCode::CONFLICT,
            "An inspection of this project is running. Check this inspection for key values once \
             it ends.",
            None,
        );
    }
    let Some(report) = state.get_last_scan(&id) else {
        return refuse(
            StatusCode::NOT_FOUND,
            "This project has no saved inspection to check.",
            None,
        );
    };
    match report.ledger.key_values() {
        KeyValueRecord::SavedBeforeRecording | KeyValueRecord::Unreadable { .. } => {}
        // A record this check made may be made again (the checkout is still the same commit).
        KeyValueRecord::Recorded {
            backfill: Some(_), ..
        } => {}
        KeyValueRecord::Recorded { backfill: None, .. } => {
            return refuse(
                StatusCode::CONFLICT,
                "This inspection already has the key-value record its run made, so there is \
                 nothing to check.",
                None,
            )
        }
        KeyValueRecord::NotSearched => {
            return refuse(
                StatusCode::CONFLICT,
                "This inspection read no client file, so there is no key value to check for.",
                None,
            )
        }
    }
    let scope = match crate::onboard::scope::ScanScope::of_project(Some(&project)) {
        Ok(scope) => scope,
        Err(why) => {
            return refuse(
                StatusCode::UNPROCESSABLE_ENTITY,
                format!(
                    "The key-value check could not run: the project's exclusion list cannot be \
                     used ({why}). Nothing was written, and every export of this inspection \
                     stays refused."
                ),
                None,
            )
        }
    };
    let workspace_root = state.settings.workspace_root();
    let sources: Vec<BackfillSource> = report
        .provenance
        .audited_refs
        .iter()
        .map(|saved| BackfillSource {
            excluded_then: SavedExclusions::of(report.ledger.input(), &saved.repo),
            key_files_then: backfill::key_files_of(&report, &saved.repo),
            dir: crate::workspace::resolve_repo_dir(
                state.settings.repo_path(&saved.repo).as_deref(),
                workspace_root.as_deref(),
                &saved.repo,
            ),
            saved: saved.clone(),
        })
        .collect();
    let started_at = report.provenance.started_at.clone();
    let at = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    let record = match backfill::check_saved_inspection(
        sources,
        &scope,
        WalkReach::saved(report.ledger.input()),
        at,
    )
    .await
    {
        Ok(record) => record,
        Err(refusal) => {
            tracing::info!(
                project = id.as_str(),
                repo = refusal.repo.as_deref().unwrap_or(""),
                "the key-value check of a saved inspection refused; nothing was written"
            );
            return refuse(
                StatusCode::UNPROCESSABLE_ENTITY,
                refusal.to_string(),
                refusal.repo.as_deref(),
            );
        }
    };
    match state.record_backfilled_key_values(&id, &started_at, &record) {
        Ok(true) => {}
        Ok(false) => {
            return refuse(
                StatusCode::CONFLICT,
                "A newer inspection of this project was saved while the key-value check ran. \
                 Nothing was written.",
                None,
            )
        }
        Err(e) => {
            return refuse(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!(
                    "The key-value record could not be saved ({e}). Every export of this \
                     inspection stays refused."
                ),
                None,
            )
        }
    }
    tracing::info!(
        project = id.as_str(),
        repos = report.provenance.audited_refs.len(),
        "the key-value check of a saved inspection saved its record"
    );
    (
        StatusCode::OK,
        Json(serde_json::json!({
            "ok": true,
            "message": "This inspection was checked for key values with no model call. Every \
                        export of it is now checked against what was found.",
        })),
    )
        .into_response()
}
