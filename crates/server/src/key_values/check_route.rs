//! `POST /api/projects/:id/key-value-check` (#1005): the key-value check of a saved inspection of
//! the project ([`super::backfill`]), the action every export and send refusal for a missing
//! record offers. `?inspection=<id>` names the inspection, an earlier one too; without it the
//! latest is checked.
//!
//! Answers `200 { ok: true, message }` once the record is saved, or a refusal with a plain
//! `message` naming the repository and the problem: `404` (no such project, no saved
//! inspection), `409` (an inspection of the project is running, or the saved one already has its
//! run's record) or `422` (`gate: "key_value_check"`: a repository could not be read as the
//! inspection read it). Nothing is written on a refusal. No answer carries a value.

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;

use super::backfill::{self, BackfillSource, Keeps, SavedExclusions, WalkReach};
use super::KeyValueRecord;
use crate::served_inspection::InspectionQuery;
use crate::AppState;

/// The route the action posts to, for `project_id`.
pub fn route_for(project_id: &str) -> String {
    format!("/api/projects/{project_id}/key-value-check")
}

/// The route that checks the inspection with the id `inspection` of `project_id`.
pub fn route_for_inspection(project_id: &str, inspection: &str) -> String {
    format!("{}?inspection={inspection}", route_for(project_id))
}

/// The refusal of an export whose inspection has no readable key-value record (#924), with the
/// action that makes one: 422 `{ ok: false, gate: "key_values", message, key_value_check: {
/// label, route } }`. `None` when the record can be checked against (the export goes on, and the
/// sweep still refuses a file that holds a found value). Every export route asks this first, so
/// the refusal is the same sentence and the same offer whichever export was tried. `earlier` is
/// the id of an earlier inspection opened by its id (#790), whose triage log may be exported:
/// its route checks that inspection.
pub(crate) fn refuse_unrecorded(
    project_id: &str,
    record: &KeyValueRecord,
    earlier: Option<&str>,
) -> Option<Response> {
    let why = record.for_export().err()?;
    let route = match earlier {
        Some(inspection) => route_for_inspection(project_id, inspection),
        None => route_for(project_id),
    };
    Some(
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(serde_json::json!({
                "ok": false,
                "gate": "key_values",
                "message": why,
                "key_value_check": {
                    "label": backfill::ACTION_LABEL,
                    "route": route,
                },
            })),
        )
            .into_response(),
    )
}

/// `GET /api/key-value-checks`: the inspections every send is refused on until they are
/// checked, each with its check's route, beside the action's words. A refused send offers one press
/// for all of them.
pub(crate) async fn list_unchecked(State(state): State<AppState>) -> Response {
    Json(serde_json::json!({
        "label": backfill::ACTION_LABEL,
        "inspections": super::unchecked_inspections(&state),
    }))
    .into_response()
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
    Query(wanted): Query<InspectionQuery>,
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
    // The inspection it is about: the one named (an earlier one too), else the latest.
    let entry = match wanted.id() {
        Some(wanted) => match state.inspections.get(&id, wanted) {
            Some(entry) => Some(entry),
            None => {
                return refuse(
                    StatusCode::NOT_FOUND,
                    format!("This project has no inspection {wanted}."),
                    None,
                )
            }
        },
        None => None,
    };
    let report = match &entry {
        Some(entry) => Some(entry.report.clone()),
        None => state.get_last_scan(&id),
    };
    let Some(report) = report else {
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
            // A named inspection is one a send or its own export refused on: when no check
            // can ever record it, say what is left.
            let message = match (refusal.keeps, entry.is_some()) {
                (Keeps::CommitGone, _) => format!("{refusal} {}", backfill::FETCH_OR_DELETE),
                (Keeps::Always, true) => format!("{refusal} {}", backfill::DELETE_WAY_OUT),
                (Keeps::Perhaps, true) => {
                    format!("{refusal} {}", backfill::DELETE_IF_NOT_PUT_RIGHT)
                }
                _ => refusal.to_string(),
            };
            return refuse(
                StatusCode::UNPROCESSABLE_ENTITY,
                message,
                refusal.repo.as_deref(),
            );
        }
    };
    let saved = match &entry {
        Some(entry) => state.record_backfilled_key_values_of(entry, &record),
        None => state.record_backfilled_key_values(&id, &started_at, &record),
    };
    match saved {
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
