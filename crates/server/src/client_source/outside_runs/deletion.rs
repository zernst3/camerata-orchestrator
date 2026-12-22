//! Deleting saved runs outside every project: one, the ticked ones or every match (#1557).

use super::*;

/// Delete the saved run `run_id`, which must be outside every project: its Claude Code session
/// files (the ones its list names), then its folder, under its lock, the way a project delete
/// removes a saved run ([`crate::client_source::purge::remove_saved_run`]). Refused, with the reason and nothing
/// removed, for a run a project owns ([`RunOwnership::owner_of`]: a project started it, or a
/// project imported it), a run a
/// process works on, and a run whose session files could not all be removed.
pub async fn delete_outside_run(
    state: &AppState,
    owners: &RunOwnership,
    run_id: &str,
) -> Result<(), String> {
    let dir = crate::client_source::run_sessions::find_run_dir(state, run_id)
        .map_err(|refusal| refusal.message)?
        .ok_or_else(|| format!("No saved run {run_id} was found."))?;
    match crate::run_store::read_record_in(&dir) {
        Ok(record) => {
            if let Some(Owner::Started(_)) = owners.owner_of_record(&record) {
                return Err(format!(
                    "Run {run_id} belongs to a project. Delete it from the project instead."
                ));
            }
        }
        // Listed as unreadable (#997) only when it keeps a list of sessions.
        Err(_) if keeps_list(&dir) => {}
        Err(e) => {
            return Err(format!(
                "Run {run_id} could not be read ({e}), so it was kept."
            ))
        }
    }
    if owners.imported(run_id) {
        return Err(format!(
            "Run {run_id} was imported into a project. Delete it from that project instead."
        ));
    }
    let mut held = crate::client_source::purge::HeldRuns::take([dir.clone()]).map_err(|live| {
        format!(
            "Run {run_id} is being worked on right now ({}). Wait for it to finish or stop it, \
             then delete it again.",
            live.join(", ")
        )
    })?;
    let claude = state.storage_roots.claude_projects_dir.clone();
    let ids = if keeps_list(&dir) {
        let (claude_dir, run_dir) = (claude.clone(), dir.clone());
        tokio::task::spawn_blocking(move || {
            crate::client_source::run_sessions::remove_listed_session_ids(
                claude_dir.as_deref(),
                &run_dir,
            )
        })
        .await
        .unwrap_or_else(|e| Err(format!("the removal task failed ({e})")))
        .map(|(_, ids)| ids)
        .map_err(|why| {
            format!(
                "Run {run_id} was kept: its Claude Code session files could not be removed \
                 ({why})."
            )
        })?
    } else {
        Vec::new()
    };
    match crate::client_source::purge::remove_saved_run(&mut held, claude, dir, ids, None).await {
        PurgeOutcome::Removed | PurgeOutcome::AlreadyAbsent => Ok(()),
        PurgeOutcome::Failed { error } => Err(format!("Run {run_id} was kept: {error}")),
        other => Err(format!("Run {run_id} was kept: {other:?}")),
    }
}

/// What a delete of runs outside every project did.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct RunsDeleted {
    /// How many runs were deleted.
    pub deleted: usize,
    /// The runs that were kept, each with the reason.
    pub refused: Vec<RunRefused>,
}

/// One run a delete kept, and why.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunRefused {
    pub run_id: String,
    pub message: String,
}

/// Delete each of `run_ids` that is outside every project ([`delete_outside_run`]), one at a time
/// (one run's lock held at a time, whatever the count). Duplicates are deleted once.
pub async fn delete_outside_runs(state: &AppState, run_ids: &[String]) -> RunsDeleted {
    // Every project's repositories and the imports, read once for the whole delete. If they
    // cannot be read, nothing is deleted: an empty answer would read as "no project owns
    // anything".
    let reader = state.clone();
    let owners =
        match tokio::task::spawn_blocking(move || crate::routes::run_ownership(&reader)).await {
            Ok(owners) => owners,
            Err(e) => {
                return RunsDeleted {
                    deleted: 0,
                    refused: run_ids
                        .iter()
                        .map(|run_id| RunRefused {
                            run_id: run_id.clone(),
                            message: format!(
                            "Run {run_id} was kept: which project owns it could not be read ({e})."
                        ),
                        })
                        .collect(),
                }
            }
        };
    let mut done = RunsDeleted::default();
    let mut seen = BTreeSet::new();
    for run_id in run_ids {
        if !seen.insert(run_id.as_str()) {
            continue;
        }
        match delete_outside_run(state, &owners, run_id).await {
            Ok(()) => done.deleted += 1,
            Err(message) => done.refused.push(RunRefused {
                run_id: run_id.clone(),
                message,
            }),
        }
    }
    done
}

/// The body of `POST /api/inspections/outside/delete` (#1557): either the runs the owner selected
/// (`run_ids`), or every run a filter matches (`matching`) with the count he was shown and
/// confirmed (`expected`). A field it does not know is refused.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DeleteRunsBody {
    #[serde(default)]
    run_ids: Option<Vec<String>>,
    #[serde(default)]
    matching: Option<OutsideFilter>,
    #[serde(default)]
    expected: Option<usize>,
}

/// `POST /api/inspections/outside/delete`: delete saved runs outside every project, never
/// automatically and never by a guessed pattern (#1557). The app sends it only after the owner
/// confirmed what it names.
///
/// - `{"run_ids": [...]}` deletes those runs.
/// - `{"matching": {"status": ..., "backend": ..., "q": ...}, "expected": N}` deletes every run the
///   filter matches now, only when that is still `N` runs; otherwise nothing is deleted and the
///   answer (409, `list_changed`) says how many match now.
///
/// Each run is deleted as [`delete_outside_run`] does; a run a project owns, a live one and one
/// whose session files could not be removed are kept and named in `refused` with the reason. The
/// answer is `{"ok": true, "deleted": n, "refused": [{"run_id", "message"}]}`.
pub(crate) async fn delete_route(
    axum::extract::State(state): axum::extract::State<AppState>,
    body: axum::body::Bytes,
) -> axum::response::Response {
    use axum::http::StatusCode;
    use axum::response::IntoResponse;
    let body: DeleteRunsBody = match serde_json::from_slice(&body) {
        Ok(body) => body,
        Err(e) => {
            return bad_request(format!(
                "The delete request could not be read ({e}). Send {{\"run_ids\": [...]}} or \
                 {{\"matching\": {{...}}, \"expected\": <count>}}."
            ))
        }
    };
    let run_ids: Vec<String> = match (body.run_ids, body.matching, body.expected) {
        (Some(ids), None, None) => ids,
        (None, Some(filter), Some(expected)) => {
            let reader = state.clone();
            let matched = tokio::task::spawn_blocking(move || {
                let rows = outside_rows(&reader);
                filter.apply(&rows).map(|rows| {
                    rows.into_iter()
                        .map(|(run, _)| run.id.clone())
                        .collect::<Vec<_>>()
                })
            })
            .await
            .unwrap_or_else(|e| Err(format!("the list task failed ({e})")));
            let ids = match matched {
                Ok(ids) => ids,
                Err(message) => return bad_request(message),
            };
            if ids.len() != expected {
                return (
                    StatusCode::CONFLICT,
                    axum::Json(serde_json::json!({
                        "ok": false,
                        "code": "list_changed",
                        "matched": ids.len(),
                        "message": format!(
                            "The list changed since you looked: {} runs match now, not \
                             {expected}. Nothing was deleted. Look at the list again and confirm \
                             the new count.",
                            ids.len()
                        ),
                    })),
                )
                    .into_response();
            }
            ids
        }
        (None, Some(_), None) => {
            return bad_request(
                "A delete of every matching run needs \"expected\": the count you confirmed."
                    .to_string(),
            )
        }
        _ => {
            return bad_request(
                "Send either \"run_ids\", or \"matching\" with \"expected\", not both.".to_string(),
            )
        }
    };
    let done = delete_outside_runs(&state, &run_ids).await;
    axum::Json(serde_json::json!({
        "ok": true,
        "deleted": done.deleted,
        "refused": done.refused,
    }))
    .into_response()
}
