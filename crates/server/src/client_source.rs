//! Deleting and re-fetching a client's source code.
//!
//! After an inspection is delivered the client's code should not stay on the operator's machine.
//! This module owns the whole lifecycle (docs/design/2026-10-24_delete-and-refetch-client-
//! source.md): what is on disk now ([`status`]), the proof that it was removed ([`records`]),
//! the guard that decides whether a folder may be deleted at all, the purge of every copy
//! Camerata made, re-fetching, the delta rescan, and the git-object reader the code viewer
//! uses.
//!
//! The split follows the concerns, one file each, so no concern is implemented twice:
//!
//! - [`git`]: read-only git probes over a checkout.
//! - [`records`]: the deletion and re-fetch records and their store.
//! - [`status`]: the derived per-repo source status.
//! - [`storage`]: every location deletion may touch besides the checkout, injected, and the
//!   guard that keeps a test from deleting a real one.
//! - [`ops`]: in-flight claims, so delete, re-fetch, rescan and scans never overlap.
//! - [`guard`]: the thirteen ordered reasons a folder is refused.
//! - [`delete_project`]: the separate "delete this project and all its data" action.
//! - [`purge`] and [`delete`]: the plan, the removal in a fixed order, and the two endpoints.
//! - [`resolution`]: readiness and the checkout list, read through the source status.
//! - [`read`]: where a finding's code may be read from (the inspected commit, never a missing
//!   folder).
//! - [`remote`] and [`refetch`]: the network git steps and the re-fetch and probe endpoints.
//! - [`rescan`]: "Rescan changes", the delta retest through a synthetic prior.
//! - [`handlers`]: the HTTP surface of status and records.

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;

pub mod delete;
pub mod delete_project;
pub mod git;
pub mod git_requirement;
pub mod guard;
pub mod handlers;
pub mod ops;
pub mod outside_runs;
pub(crate) mod own_filters;
pub mod purge;
pub mod read;
pub mod records;
pub mod refetch;
pub mod remote;
pub mod rescan;
mod rescan_rules;
pub mod resolution;
pub mod run_sessions;
pub mod status;
pub mod storage;

#[cfg(test)]
mod calls_in_flight_tests;
#[cfg(test)]
mod current_folder_tests;
#[cfg(test)]
mod delete_tests;
#[cfg(test)]
mod dev_console_sessions_tests;
#[cfg(test)]
mod e2e_tests;
#[cfg(test)]
mod exclusion_tests;
#[cfg(test)]
mod finding_context_batch_tests;
#[cfg(test)]
mod guard_tests;
#[cfg(test)]
mod list_lock_race_tests;
#[cfg(test)]
mod list_reread_tests;
#[cfg(test)]
mod outside_runs_tests;
#[cfg(test)]
mod outside_runs_unplaced_tests;
#[cfg(test)]
mod outside_runs_unreadable_tests;
#[cfg(all(test, unix))]
mod own_filters_tests;
#[cfg(test)]
mod read_tests;
#[cfg(test)]
mod readiness_tests;
#[cfg(test)]
mod refetch_no_git_tests;
#[cfg(test)]
mod refetch_tests;
#[cfg(test)]
mod rescan_app_server_tests;
#[cfg(test)]
mod rescan_diff_tests;
#[cfg(test)]
mod rescan_hidden_index_tests;
#[cfg(test)]
mod rescan_importers_tests;
#[cfg(test)]
mod rescan_judgment_tests;
#[cfg(test)]
mod rescan_mending_tests;
#[cfg(test)]
mod rescan_moved_calls_tests;
#[cfg(test)]
mod rescan_not_read_tests;
#[cfg(test)]
mod rescan_one_story_tests;
#[cfg(test)]
mod rescan_rules_tests;
#[cfg(test)]
mod rescan_same_finding_tests;
#[cfg(test)]
mod rescan_statement_tests;
#[cfg(test)]
mod rescan_stopped_tests;
#[cfg(test)]
mod rescan_tests;
#[cfg(test)]
mod resurrection_tests;
#[cfg(test)]
mod run_lock_delete_tests;
#[cfg(test)]
mod session_id_fallback_tests;
#[cfg(test)]
mod session_list_round2_tests;
#[cfg(test)]
mod session_list_tests;
#[cfg(test)]
mod source_file_tests;
#[cfg(test)]
mod stage2_sessions_tests;
#[cfg(test)]
mod status_tests;
#[cfg(test)]
mod symbol_refs_tests;
#[cfg(test)]
pub(crate) mod test_support;

pub use records::{DeletionRecord, PurgeOutcome, PurgedItem, PurgedKind, RefetchRecord};
pub use status::RepoSourceStatus;

/// A refusal or failure the endpoints report as `{ "ok": false, "code": "...", "message": "..." }`.
/// `code` is a stable snake_case identifier the UI and tests match on; `message` is one plain
/// sentence for the operator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    pub status: StatusCode,
    pub code: &'static str,
    pub message: String,
    /// The rule file a refusal on a rule library that did not load in full stopped on (#816), for
    /// the app's **Show**. `None` for every other refusal and when only the folder is the problem.
    pub rule_file: Option<crate::RuleFileProblem>,
    /// The inspection because of which another one was not started, for the app to show.
    pub running_job: Option<String>,
}

impl Refusal {
    /// A refusal because the request is well-formed but the repo is not in a state to allow it.
    pub fn conflict(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::CONFLICT,
            code,
            message: message.into(),
            rule_file: None,
            running_job: None,
        }
    }

    /// The named thing does not exist.
    pub fn not_found(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::NOT_FOUND,
            code,
            message: message.into(),
            rule_file: None,
            running_job: None,
        }
    }

    /// The request itself is malformed.
    pub fn bad_request(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            code,
            message: message.into(),
            rule_file: None,
            running_job: None,
        }
    }

    /// The refusal names `file` as the one to show (#816).
    #[must_use]
    pub fn with_rule_file(mut self, file: Option<crate::RuleFileProblem>) -> Self {
        self.rule_file = file;
        self
    }

    /// The refusal is because of the inspection `job`.
    #[must_use]
    pub fn with_running_job(mut self, job: Option<String>) -> Self {
        self.running_job = job;
        self
    }

    /// The JSON body every error response carries.
    pub fn body(&self) -> serde_json::Value {
        let mut body =
            serde_json::json!({ "ok": false, "code": self.code, "message": self.message });
        if let Some(file) = &self.rule_file {
            body["rule_file"] = serde_json::json!(file);
        }
        if let Some(job) = &self.running_job {
            body["running_job"] = serde_json::json!(job);
        }
        body
    }
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl IntoResponse for Refusal {
    fn into_response(self) -> Response {
        (self.status, Json(self.body())).into_response()
    }
}

#[cfg(test)]
mod delete_project_tests;
