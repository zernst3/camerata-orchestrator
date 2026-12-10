//! `latest` for a resume (#622): the newest saved run that a resume or a rerun can take at all.
//!
//! [`super::resolve_run`] answers "the newest run with work left", which is what a recheck takes:
//! a held run is exactly what `--recheck-saved` finishes. A resume and a rerun refuse two kinds of
//! run whatever the folders and the build: a held run (every part done, only the client release
//! gate refused the export) and a run a client package was released from. So `--resume latest` and
//! `--rerun-deterministic latest` pass over those to an older run, and when every run with work
//! left is one of them, they say which and what to do instead of picking one and refusing it.

use super::{list_runs, load_record, resolve_run, runs_dir, RunOrigin, RunRecord, RunState};
use super::{RunStoreError, RunSummary};

/// Why `record` is never resumed or rerun, whatever the repository folders and the build are now:
/// the same two refusals [`super::check_resume`] makes first, in the same words. `None` when a
/// resume may still take it (its other checks are made when it is opened).
fn never_resumed(record: &RunRecord) -> Option<String> {
    if record.export_held() {
        return Some(format!(
            "run {} is held: every part is done; decide the held rows in the app, then export \
             there",
            record.run_id
        ));
    }
    if record.released_seal.is_some() {
        return Some(format!(
            "a client package was already released from run {}; use `camerata inspect \
             --recheck-saved` with a new --export name to make a new version",
            record.run_id
        ));
    }
    None
}

/// Resolve `run` (an id, or `latest`) for a resume or a rerun. An id is taken as given (the resume
/// refuses it in its own words if it must). `latest` is the newest run started from `origin` (of
/// `project_key`, when given) that still has work left and is neither held nor released
/// ([`never_resumed`]). When every such run is held or released the refusal names each and what
/// to do; with none at all it is [`resolve_run`]'s own.
pub fn resolve_run_to_resume(
    run: &str,
    project_key: Option<&str>,
    origin: RunOrigin,
) -> Result<String, RunStoreError> {
    if run != "latest" {
        return Ok(run.to_string());
    }
    let candidates: Vec<RunSummary> = list_runs()
        .into_iter()
        .filter(|r| {
            r.state != RunState::Complete
                && r.origin == origin
                && project_key.is_none_or(|k| r.project_key == k)
        })
        .collect();
    let mut passed_over = Vec::new();
    for summary in candidates {
        match load_record(&runs_dir().join(&summary.run_id)) {
            Ok(record) => match never_resumed(&record) {
                Some(why) => passed_over.push(why),
                None => return Ok(summary.run_id),
            },
            // Listed a moment ago and unreadable now: the resume reads it again and says why.
            Err(_) => return Ok(summary.run_id),
        }
    }
    if passed_over.is_empty() {
        return resolve_run(run, project_key, origin);
    }
    Err(RunStoreError::NotFound(format!(
        "no run started from the {} can be resumed: {}",
        origin.label(),
        passed_over.join("; ")
    )))
}

#[cfg(test)]
#[path = "resume_latest_tests.rs"]
mod tests;
