//! `delete-preview` and `delete`: the operator-facing flow around the guard and the purge.
//!
//! Preview runs the guard (minus the typed confirmation) and builds the plan WITHOUT removing
//! anything; delete runs the whole guard, executes the plan, clears the in-memory copies, writes
//! the deletion record (even when some item could not be removed: the record is the truth) and
//! reports. Calling delete again on a repo that is already deleted is not an error and writes
//! no second record.

use axum::extract::{Path, State};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;

use super::guard::{guard, leftovers_target, GuardedTarget, Intent};
use super::purge::{
    calls_running_refusal, execute, live_runs_refusal, plan, plan_leftovers, plan_lists,
    saved_runs, HeldRuns,
};
use super::records::{
    format_bytes, group_thousands, now_rfc3339, residual_other_projects, DeletionRecord,
    PurgeOutcome, PurgedItem, PurgedKind, RecordNotSaved, RetriedItem, METHOD_SENTENCE,
    RESIDUAL_BACKUPS, RESIDUAL_EXCERPTS, RESIDUAL_MODEL_SESSIONS, RESIDUAL_MOVED_CHECKOUT,
    RESIDUAL_UNCOMMITTED, RESIDUAL_UNRECORDED_SESSIONS, RESIDUAL_UNTRACKED_SESSIONS,
};
use super::status::{inspected_entry, project_and_repo, source_status, RepoSourceStatus};
use super::Refusal;
use crate::inspections::InspectionEntry;
use crate::project::ProjectBackend;
use crate::AppState;

/// Body of `POST .../source/delete`.
#[derive(Debug, Deserialize)]
pub struct DeleteRequest {
    /// The repository name exactly as the dialog displays it.
    pub confirm: String,
    /// The second, explicit tick: remove uncommitted changes and unpushed commits too.
    #[serde(default)]
    pub include_uncommitted: bool,
}

/// What a delete call ended in.
pub enum DeleteOutcome {
    /// The repo was already deleted; the existing record is returned, nothing was touched.
    AlreadyDeleted(Box<DeletionRecord>),
    /// The purge ran. `partial` when at least one item could not be removed.
    Done {
        record: Box<DeletionRecord>,
        partial: bool,
        /// Set when the record could not be persisted (it is still returned).
        record_not_saved: Option<String>,
    },
}

/// Delete the source of `repo` in `project_id`. See the module docs.
pub async fn delete_source(
    state: &AppState,
    project_id: &str,
    repo_param: &str,
    req: &DeleteRequest,
) -> Result<DeleteOutcome, Refusal> {
    let (project, repo) = project_and_repo(state, project_id, repo_param)?;
    let mut standing: Option<DeletionRecord> = None;
    if let RepoSourceStatus::Deleted { record_id, .. } =
        source_status(state, &project.id, &repo).await
    {
        if let Some(record) = state.source_records.deletion(&project.id, &record_id) {
            // A deletion that could not remove a Claude Code session file, or the run folder or
            // list that holds its ids, is finished by asking again (#889): those are kept until
            // every session they name is clear, and the checkout being gone does not end it.
            if !left_session_items(&record) {
                return Ok(DeleteOutcome::AlreadyDeleted(Box::new(record)));
            }
            standing = Some(record);
        }
    }

    let requested_at = now_rfc3339();
    let Some(standing) = standing else {
        return full_delete(state, project_id, repo_param, req, requested_at).await;
    };
    // The retry is built from the standing record, never from the repo's folder setting of today.
    let target =
        leftovers_target(state, project_id, repo_param, &req.confirm, &standing.path).await?;
    let purge_plan = plan_leftovers(state, &target, &standing).await;
    // Every saved run it removes is locked first; a live one refuses it all (#815).
    let mut held = HeldRuns::take(saved_runs(&purge_plan))
        .map_err(|live| live_runs_refusal("repository", &live))?;
    // A model call in flight on a list it removes refuses it all, before anything is removed
    // (#1042).
    refuse_while_a_call_runs(&purge_plan)?;
    let items = execute(state, &target, purge_plan, &mut held).await;
    forget_cleared_sessions(state, project_id, &items);
    let record = carry_forward(standing, items, now_rfc3339());
    let partial = record.items.iter().any(|i| !i.outcome.is_clear());
    match state.source_records.replace_deletion(project_id, record) {
        Ok(record) => Ok(DeleteOutcome::Done {
            record: Box::new(record),
            partial,
            record_not_saved: None,
        }),
        Err(unsaved) => {
            let RecordNotSaved { record, error } = *unsaved;
            tracing::error!(error = %error, "could not persist the deletion record");
            Ok(DeleteOutcome::Done {
                record: Box::new(record),
                partial,
                record_not_saved: Some(error.to_string()),
            })
        }
    }
}

/// Refuse the whole delete when a model call is in flight on a list `plan` removes (#1042): the
/// look runs before any step, so the refusal changes nothing on disk.
fn refuse_while_a_call_runs(plan: &super::purge::PurgePlan) -> Result<(), Refusal> {
    calls_running_refusal(plan_lists(plan)).map_or(Ok(()), Err)
}

/// The ids on the project's inspections are forgotten once every session file is clear, so the
/// next deletion of another repo of the project does not list them again.
fn forget_cleared_sessions(state: &AppState, project_id: &str, items: &[PurgedItem]) {
    let cleared_sessions: Vec<String> = state
        .inspections
        .list(project_id)
        .into_iter()
        .flat_map(|e| e.model_sessions)
        .map(|s| s.session_id)
        .collect();
    if !cleared_sessions.is_empty() && items_clear(items, PurgedKind::ModelSessionFile) {
        if let Err(e) = state
            .inspections
            .forget_model_sessions(project_id, &cleared_sessions)
        {
            tracing::warn!(error = %e, "could not persist the cleared model-session ids");
        }
    }
}

/// The standing record with a retry's items folded in: everything the first attempt recorded
/// stays (the checkout, the origin, HEAD, every item and its outcome); an uncleared item the retry
/// reached takes the retry's outcome and keeps the first attempt's words in `retried`. An item the
/// retry added that is not clear is kept too, so the record never reads clean with a file left; one
/// the retry removed is listed; one that was already clear is not. The totals are recomputed and the
/// retry's date is added.
///
/// A retried session file matches a standing item by its exact path only (#923). Only a pattern
/// item (`<claude dir>/*/<id>.jsonl`, written when the walk finds no file of the id) stands for every
/// file of its id, and settles a recorded file only when nothing is at that file's path. A retried
/// file at a path the record never listed is an item of its own: its failure can never land on
/// another file of the same id and then be overwritten by that file's removal.
/// A standing file the retry walked past (its id was retried, its path was not) settles as already
/// gone only when nothing is at its path any more ([`gone_from_disk`]).
fn carry_forward(mut record: DeletionRecord, retry: Vec<PurgedItem>, at: String) -> DeletionRecord {
    let first_attempt_at = record
        .later_attempts
        .last()
        .cloned()
        .unwrap_or_else(|| record.completed_at.clone());
    // The session id a path names: `<id>` (a folder) and `<id>.jsonl` (a file) are one id.
    fn session_id(path: &str) -> String {
        let name = std::path::Path::new(path)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        name.strip_suffix(".jsonl").unwrap_or(&name).to_string()
    }
    fn reason_of(item: &PurgedItem) -> String {
        match &item.outcome {
            PurgeOutcome::Failed { error } => error.clone(),
            PurgeOutcome::Skipped { reason } => reason.clone(),
            _ => "not removed".to_string(),
        }
    }
    let note = |record: &mut DeletionRecord, i: usize, outcome: PurgeOutcome| {
        let old = &record.items[i];
        let entry = RetriedItem {
            kind: old.kind,
            path: old.path.clone(),
            first_attempt_at: first_attempt_at.clone(),
            first_reason: reason_of(old),
            retried_at: at.clone(),
        };
        record.retried.push(entry);
        record.items[i].outcome = outcome;
    };
    // The ids the retry reached through a real path: each of their files was walked.
    let walked: std::collections::BTreeSet<String> = retry
        .iter()
        .filter(|n| n.kind == PurgedKind::ModelSessionFile && !n.path.contains('*'))
        .map(|n| session_id(&n.path))
        .collect();
    let retried_paths: std::collections::BTreeSet<String> = retry
        .iter()
        .filter(|n| n.kind == PurgedKind::ModelSessionFile)
        .map(|n| n.path.clone())
        .collect();
    for new in retry {
        // The exact path first. Only a pattern (`*` in the path, no file of the id is left) stands
        // for every file of its id, so it settles every uncleared item of the id. A real path that
        // matches no standing item is kept as an item of its own (#923).
        let exact = record
            .items
            .iter()
            .position(|o| !o.outcome.is_clear() && o.kind == new.kind && o.path == new.path);
        let hits: Vec<usize> = match exact {
            Some(i) => vec![i],
            None if new.kind == PurgedKind::ModelSessionFile && new.path.contains('*') => {
                // The walk found no file of the id, but it never follows a link and cannot read a
                // folder it may not open: a recorded file settles only when nothing is at its path.
                let id = session_id(&new.path);
                record
                    .items
                    .iter()
                    .enumerate()
                    .filter(|(_, o)| {
                        !o.outcome.is_clear()
                            && o.kind == PurgedKind::ModelSessionFile
                            && session_id(&o.path) == id
                            && gone_from_disk(std::path::Path::new(&o.path))
                    })
                    .map(|(i, _)| i)
                    .collect()
            }
            None => Vec::new(),
        };
        if hits.is_empty() {
            if !new.outcome.is_clear() || new.outcome == PurgeOutcome::Removed {
                record.items.push(new);
            }
            continue;
        }
        for i in hits {
            note(&mut record, i, new.outcome.clone());
        }
    }
    // A standing session file whose id the retry walked, at a path the walk did not find: it was
    // removed by hand or its folder moved. It settles as already gone only when nothing is at its
    // path now; a file still there (behind a link the walk never follows) stays not removed.
    for i in 0..record.items.len() {
        let item = &record.items[i];
        if item.outcome.is_clear()
            || item.kind != PurgedKind::ModelSessionFile
            || item.path.contains('*')
            || retried_paths.contains(&item.path)
            || !walked.contains(&session_id(&item.path))
            || !gone_from_disk(std::path::Path::new(&item.path))
        {
            continue;
        }
        note(&mut record, i, PurgeOutcome::AlreadyAbsent);
    }
    // A session item that stands for a list or a run whose list could not be read is settled by
    // that list or run once it is clear.
    for i in 0..record.items.len() {
        if record.items[i].outcome.is_clear()
            || record.items[i].kind != PurgedKind::ModelSessionFile
        {
            continue;
        }
        let path = std::path::PathBuf::from(&record.items[i].path);
        let settled = record.items.iter().find_map(|h| {
            let holder = matches!(h.kind, PurgedKind::SavedRun | PurgedKind::ModelSessionList)
                && h.outcome.is_clear()
                && (std::path::Path::new(&h.path) == path
                    || path.parent() == Some(std::path::Path::new(&h.path)));
            holder.then(|| h.outcome.clone())
        });
        if let Some(outcome) = settled {
            note(&mut record, i, outcome);
        }
    }
    record.later_attempts.push(at.clone());
    let (files, bytes) = record
        .items
        .iter()
        .filter(|i| i.outcome == PurgeOutcome::Removed)
        .fold((0, 0), |(f, b), i| (f + i.files, b + i.bytes));
    record.total_files = files;
    record.total_bytes = bytes;
    record
}

/// Whether nothing is at `path` now (not a file, a folder or a link). Any other answer, an
/// unreadable parent included, is not proof that the file is gone, so the item stays not removed.
fn gone_from_disk(path: &std::path::Path) -> bool {
    matches!(
        std::fs::symlink_metadata(path),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound
    )
}

/// The first deletion of a repo's source (the guard, the plan, the purge, a new record).
async fn full_delete(
    state: &AppState,
    project_id: &str,
    repo_param: &str,
    req: &DeleteRequest,
    requested_at: String,
) -> Result<DeleteOutcome, Refusal> {
    let target = guard(
        state,
        project_id,
        repo_param,
        Intent::Delete {
            confirm: &req.confirm,
            include_uncommitted: req.include_uncommitted,
        },
    )
    .await?;

    let purge_plan = plan(state, &target).await;
    // Every saved run it removes is locked before anything is removed; a live one refuses it all,
    // and a run that turns live after the plan is caught by its lock, not by a look (#815).
    let mut held = HeldRuns::take(saved_runs(&purge_plan))
        .map_err(|live| live_runs_refusal("repository", &live))?;
    refuse_while_a_call_runs(&purge_plan)?;
    let had_recorded_sessions = purge_plan
        .steps
        .iter()
        .any(|s| s.item.kind == PurgedKind::ModelSessionFile);
    let items = execute(state, &target, purge_plan, &mut held).await;
    forget_cleared_sessions(state, project_id, &items);

    let completed_at = now_rfc3339();
    let record = build_record(
        state,
        &target,
        req,
        requested_at,
        completed_at,
        items,
        had_recorded_sessions,
    )
    .await;
    let partial = record.items.iter().any(|i| !i.outcome.is_clear());
    match state.source_records.add_deletion(project_id, record) {
        Ok(record) => Ok(DeleteOutcome::Done {
            record: Box::new(record),
            partial,
            record_not_saved: None,
        }),
        Err(unsaved) => {
            let RecordNotSaved { record, error } = *unsaved;
            tracing::error!(error = %error, "could not persist the deletion record");
            Ok(DeleteOutcome::Done {
                record: Box::new(record),
                partial,
                record_not_saved: Some(error.to_string()),
            })
        }
    }
}

/// Whether the record has a Claude Code session file, session list or saved run that could not be
/// removed (#889).
pub(super) fn left_session_items(record: &DeletionRecord) -> bool {
    record.items.iter().any(|i| {
        !i.outcome.is_clear()
            && matches!(
                i.kind,
                PurgedKind::ModelSessionFile | PurgedKind::ModelSessionList | PurgedKind::SavedRun
            )
    })
}

/// Whether every item of `kind` ended up clear (removed or already absent).
fn items_clear(items: &[PurgedItem], kind: PurgedKind) -> bool {
    items
        .iter()
        .filter(|i| i.kind == kind)
        .all(|i| i.outcome.is_clear())
}

async fn build_record(
    state: &AppState,
    target: &GuardedTarget,
    req: &DeleteRequest,
    requested_at: String,
    completed_at: String,
    items: Vec<PurgedItem>,
    had_recorded_sessions: bool,
) -> DeletionRecord {
    let removed: Vec<&PurgedItem> = items
        .iter()
        .filter(|i| i.outcome == PurgeOutcome::Removed)
        .collect();
    let total_files = removed.iter().map(|i| i.files).sum();
    let total_bytes = removed.iter().map(|i| i.bytes).sum();

    let entry = inspected_entry(state, &target.project_id, &target.repo);
    let residuals = residual_sentences(state, target, req, had_recorded_sessions);
    let sanitised: String = target
        .repo
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let compact: String = completed_at.chars().filter(char::is_ascii_digit).collect();
    DeletionRecord {
        id: format!("del-{}-{sanitised}-{compact}", target.project_id),
        seq: 0,
        project_id: target.project_id.clone(),
        repo: target.repo.clone(),
        origin_url: target.origin_url.clone(),
        path: target.path.to_string_lossy().into_owned(),
        inspected_sha: entry
            .as_ref()
            .and_then(|e| e.sha_for(&target.repo))
            .map(str::to_string),
        inspection_id: entry.as_ref().map(|e| e.id.clone()),
        head_sha_at_deletion: target.head_sha.clone(),
        requested_at,
        completed_at,
        confirmed_with: req.confirm.clone(),
        include_uncommitted: req.include_uncommitted,
        items,
        total_files,
        total_bytes,
        method: METHOD_SENTENCE.to_string(),
        residuals,
        camerata_version: env!("CARGO_PKG_VERSION").to_string(),
        machine: machine_name().await,
        later_attempts: Vec::new(),
        retried: Vec::new(),
    }
}

/// The sentences a record carries for what a deletion cannot cover. Each is present only when
/// its condition holds where Camerata can know it, and otherwise generic.
fn residual_sentences(
    state: &AppState,
    target: &GuardedTarget,
    req: &DeleteRequest,
    had_recorded_sessions: bool,
) -> Vec<String> {
    let mut residuals = vec![RESIDUAL_BACKUPS.to_string(), RESIDUAL_EXCERPTS.to_string()];
    if had_recorded_sessions {
        residuals.push(RESIDUAL_MODEL_SESSIONS.to_string());
    }
    // Claude Code writes session files only on the Cli backend.
    let cli = state
        .projects
        .get(&target.project_id)
        .is_none_or(|p| p.backend == ProjectBackend::Cli);
    if cli {
        let entries = state.inspections.list(&target.project_id);
        if entries.is_empty() || entries.iter().any(InspectionEntry::sessions_unrecorded) {
            residuals.push(RESIDUAL_UNRECORDED_SESSIONS.to_string());
        }
        residuals.push(RESIDUAL_UNTRACKED_SESSIONS.to_string());
    }
    residuals.push(RESIDUAL_MOVED_CHECKOUT.to_string());
    let others = other_projects_caching(state, target);
    if !others.is_empty() {
        residuals.push(residual_other_projects(&others));
    }
    if req.include_uncommitted {
        residuals.push(RESIDUAL_UNCOMMITTED.to_string());
    }
    residuals
}

/// The names of the OTHER projects that use the target's repo and hold an incremental-scan
/// cache slice for it (a deletion removes only its own project's slice).
fn other_projects_caching(state: &AppState, target: &GuardedTarget) -> Vec<String> {
    super::read::other_projects_using(state, &target.project_id, &target.repo)
        .into_iter()
        .filter(|p| state.scan_cache.peek_repo(&p.id, &target.repo).had_entry)
        .map(|p| p.name)
        .collect()
}

/// This machine's host name, for the client's record.
async fn machine_name() -> String {
    let from_command = tokio::process::Command::new("hostname")
        .kill_on_drop(true)
        .output()
        .await
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty());
    from_command
        .or_else(|| std::env::var("HOSTNAME").ok())
        .or_else(|| std::env::var("COMPUTERNAME").ok())
        .unwrap_or_else(|| "unknown".to_string())
}

/// `POST /api/projects/:id/repos/:repo/source/delete-preview` — run the guard and show the plan.
pub async fn delete_preview(
    State(state): State<AppState>,
    Path((id, repo)): Path<(String, String)>,
) -> Response {
    let (project, repo) = match project_and_repo(&state, &id, &repo) {
        Ok(found) => found,
        Err(refusal) => return refusal.into_response(),
    };
    if source_status(&state, &project.id, &repo)
        .await
        .deleted()
        .is_some()
    {
        return Refusal::conflict(
            "already_deleted",
            format!("The source of {repo} was already deleted from this machine."),
        )
        .into_response();
    }
    let target = match guard(&state, &id, &repo, Intent::Preview).await {
        Ok(t) => t,
        Err(refusal) => return refusal.into_response(),
    };
    let purge_plan = plan(&state, &target).await;
    let items = purge_plan.items();
    let total_files: u64 = items.iter().map(|i| i.files).sum();
    let total_bytes: u64 = items.iter().map(|i| i.bytes).sum();

    let mut warnings = Vec::new();
    let uncommitted = target.dirty_files + target.stashes;
    if uncommitted > 0 {
        warnings.push(format!(
            "This checkout has uncommitted changes ({uncommitted} {})",
            if uncommitted == 1 { "item" } else { "items" }
        ));
    }
    for u in &target.unpushed {
        warnings.push(format!(
            "{} has {} commits not on GitHub",
            u.branch, u.ahead
        ));
    }
    // The dialog's item list, worded by the same formatter as the record it will produce.
    let item_view: Vec<serde_json::Value> = items
        .iter()
        .map(|i| {
            serde_json::json!({
                "label": i.kind.label(),
                "path": i.path,
                "counts": i.counts_text(),
            })
        })
        .collect();
    let total_summary = format!(
        "{} files, {}",
        group_thousands(total_files),
        format_bytes(total_bytes)
    );
    Json(serde_json::json!({
        "ok": true,
        "plan": {
            "repo": target.repo,
            "path": target.path.to_string_lossy(),
            "origin_url": target.origin_url,
            "head_sha": target.head_sha,
            "dirty": uncommitted > 0,
            "dirty_files": target.dirty_files,
            "stashes": target.stashes,
            "unpushed": target.unpushed,
            "items": items,
            "item_view": item_view,
            "total_summary": total_summary,
            "total_files": total_files,
            "total_bytes": total_bytes,
            "warnings": warnings,
            "method": METHOD_SENTENCE,
        },
    }))
    .into_response()
}

/// `POST /api/projects/:id/repos/:repo/source/delete` — delete the source. See the module docs.
pub async fn delete(
    State(state): State<AppState>,
    Path((id, repo)): Path<(String, String)>,
    Json(req): Json<DeleteRequest>,
) -> Response {
    match delete_source(&state, &id, &repo, &req).await {
        Err(refusal) => refusal.into_response(),
        Ok(DeleteOutcome::AlreadyDeleted(record)) => Json(serde_json::json!({
            "ok": true,
            "code": "already_deleted",
            "record": record,
        }))
        .into_response(),
        Ok(DeleteOutcome::Done {
            record,
            partial,
            record_not_saved,
        }) => {
            let status = source_status(&state, &id, &record.repo).await;
            let failed = record
                .items
                .iter()
                .filter(|i| !i.outcome.is_clear())
                .count();
            if partial {
                return Json(serde_json::json!({
                    "ok": false,
                    "code": "partial",
                    "record": record,
                    "status": status,
                    "message": format!(
                        "{failed} {} could not be removed; see the record.",
                        if failed == 1 { "location" } else { "locations" }
                    ),
                }))
                .into_response();
            }
            Json(serde_json::json!({
                "ok": true,
                "record": record,
                "status": status,
                "record_not_saved": record_not_saved,
            }))
            .into_response()
        }
    }
}
