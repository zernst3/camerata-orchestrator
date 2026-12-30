//! Which inspection a review, decision or export route serves (#790).
//!
//! Every review, decision and export route of a project takes an optional `inspection` query
//! parameter: the id of one of the project's saved inspections ([`InspectionEntry::id`]). Without
//! it the route serves the latest inspection, exactly as before. With it:
//!
//! - an id the project does not have is refused with one sentence ([`unknown_inspection`]), and
//!   nothing else happens;
//! - the latest inspection's own id is the same as no id;
//! - an earlier inspection is served READ ONLY. A read composes the earlier inspection's own
//!   report; a write is refused with "This is an earlier inspection. It is read only."
//!   ([`READ_ONLY`]) before anything is read or written.
//!
//! # Why every earlier inspection is read only
//!
//! The story (#790) says an earlier inspection that a later one was compared with is read only.
//! Every later inspection of a project is compared with the earlier ones: the decisions, edits and
//! Engine Check verdicts are the project's, recorded against the latest inspection and carried to
//! each later one by site key (`review_tree::match_runs`). No route records anything against an
//! earlier inspection, so a write "on" an earlier one would land on the latest. That path is not
//! built, and it refuses (fail closed). The predecessor record of #416 will name the comparison
//! explicitly; it does not change this rule.
//!
//! # The route list
//!
//! [`INSPECTION_ROUTES`] lists every route that serves an inspection, with what it does to it.
//! [`NOT_AN_INSPECTION`] lists the routes whose path reads like review, decision or export work
//! but that serve no inspection, each with the reason. The route-list test
//! (`served_inspection/route_list_tests.rs`) fails when a route of that kind is registered in
//! neither list, and calls every listed route with an id the project does not have: a route that
//! reads the latest without taking an id answers with the latest, and fails.

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;

use crate::inspections::{InspectionEntry, NamedEntry};
use crate::AppState;

/// What a route does with the inspection it serves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    /// Reads it. An earlier inspection is served.
    Read,
    /// Writes to the project's review of it. An earlier inspection is refused with [`READ_ONLY`].
    Write,
    /// Reads something kept for the latest inspection only. An earlier inspection is refused with
    /// [`NOT_KEPT`]: nothing of it is kept to serve.
    LatestOnly,
    /// Exports the inspection. An earlier inspection is exported again from its own saved report,
    /// with the rules frozen with it (#560) and the decisions and edits it had when the next
    /// inspection replaced it (#1189). It is not refused.
    Export,
}

/// One route that serves an inspection: its method, its path as the router registers it, and
/// what it does to the inspection.
#[derive(Debug, Clone, Copy)]
pub struct InspectionRoute {
    pub method: &'static str,
    pub path: &'static str,
    pub access: Access,
}

const fn route(method: &'static str, path: &'static str, access: Access) -> InspectionRoute {
    InspectionRoute {
        method,
        path,
        access,
    }
}

/// Every review, decision and export route. Each takes the `inspection` query parameter.
pub const INSPECTION_ROUTES: &[InspectionRoute] = &[
    // The review read model (`routes/review_routes.rs`).
    route("GET", "/api/projects/:id/review", Access::Read),
    route("GET", "/api/projects/:id/review/tree", Access::Read),
    route("GET", "/api/projects/:id/review/sites", Access::Read),
    route("GET", "/api/projects/:id/review/queue", Access::Read),
    route("GET", "/api/projects/:id/review/engine-check", Access::Read),
    route(
        "POST",
        "/api/projects/:id/review/engine-check/:key",
        Access::Write,
    ),
    route("GET", "/api/projects/:id/review/export-gate", Access::Read),
    route(
        "GET",
        "/api/projects/:id/review/framework-references",
        Access::Read,
    ),
    route("GET", "/api/projects/:id/review/settings", Access::Read),
    route(
        "POST",
        "/api/projects/:id/escalation-budget/preview",
        Access::Read,
    ),
    route("POST", "/api/projects/:id/escalation-budget", Access::Write),
    route("POST", "/api/projects/:id/sample-size", Access::Write),
    // The decisions (`decisions/routes.rs`).
    route("GET", "/api/projects/:id/decisions", Access::Read),
    route("POST", "/api/projects/:id/decisions", Access::Write),
    route(
        "POST",
        "/api/projects/:id/decisions/:decision_id/revoke",
        Access::Write,
    ),
    route(
        "POST",
        "/api/projects/:id/decisions/:decision_id/apply-to-kept",
        Access::Write,
    ),
    route(
        "POST",
        "/api/projects/:id/decisions/:decision_id/needed-me",
        Access::Write,
    ),
    route(
        "POST",
        "/api/projects/:id/decisions/:decision_id/client-ack",
        Access::Write,
    ),
    route("GET", "/api/projects/:id/standards", Access::Read),
    route("POST", "/api/projects/:id/standards", Access::Write),
    route(
        "POST",
        "/api/projects/:id/standards/:ruling_id/revoke",
        Access::Write,
    ),
    // The reviewer's edits (`edits/routes.rs`).
    route("GET", "/api/projects/:id/edits", Access::Read),
    route("POST", "/api/projects/:id/edits", Access::Write),
    route("GET", "/api/projects/:id/client-texts", Access::Read),
    route("POST", "/api/projects/:id/client-texts", Access::Write),
    route("POST", "/api/projects/:id/edits/split", Access::Write),
    route(
        "POST",
        "/api/projects/:id/edits/group-severity",
        Access::Write,
    ),
    route(
        "POST",
        "/api/projects/:id/edits/groups/:group_id/discard",
        Access::Write,
    ),
    route(
        "POST",
        "/api/projects/:id/edits/:edit_id/reapply",
        Access::Write,
    ),
    route(
        "POST",
        "/api/projects/:id/edits/:edit_id/discard",
        Access::Write,
    ),
    route("POST", "/api/projects/:id/added-findings", Access::Write),
    route("POST", "/api/projects/:id/merge", Access::Write),
    // The checks findings depend on (`checks/routes.rs`).
    route("POST", "/api/projects/:id/checks", Access::Write),
    route("POST", "/api/projects/:id/checks/answer", Access::Write),
    route("POST", "/api/projects/:id/checks/undo", Access::Write),
    route("POST", "/api/projects/:id/checks/finish", Access::Write),
    route("POST", "/api/projects/:id/checks/use-again", Access::Write),
    route("GET", "/api/projects/:id/reviewed-report", Access::Read),
    route("GET", "/api/projects/:id/chat/finding", Access::Read),
    route("POST", "/api/projects/:id/chat/look-up", Access::Read),
    // The operator's rewrite advisory, computed from one inspection's report
    // (`routes/rewrite_advisory_route.rs`).
    route("GET", "/api/projects/:id/rewrite-advisory", Access::Read),
    // The exports (`lib.rs`).
    route("POST", "/api/projects/:id/audit-report", Access::Export),
    // Records the released package on the inspection it came from.
    route("POST", "/api/projects/:id/product-export", Access::Export),
    route(
        "GET",
        concat!(
            "/api/projects/:id/",
            camerata_api_types::pkg_triage_log_file!()
        ),
        Access::Read,
    ),
    // The deep report is the project's newest deep audit job, not a record of an inspection.
    route("GET", "/api/projects/:id/deep-report", Access::LatestOnly),
];

/// Routes whose path reads like review, decision or export work but that serve no inspection, or
/// that name theirs in the path and so never fall back to the latest one.
pub const NOT_AN_INSPECTION: &[(&str, &str)] = &[
    (
        "/api/projects/:id/export",
        "the project's settings as a backup file; it holds no inspection",
    ),
    (
        "/api/projects/:id/l3-review",
        "the project's reviewer policy setting; it reads no inspection",
    ),
    (
        "/api/projects/:id/product-export/progress",
        "how far a running export is; of the inspection it says only the id, null for an unknown one",
    ),
    (
        "/api/projects/:id/inspections/:inspection/after-fixes/review",
        "its path must name the inspection, and the review is kept on that inspection (#394)",
    ),
    (
        "/api/projects/:id/inspections/:inspection/after-fixes/report",
        "its path must name the inspection, and the report is made from that one's review (#394)",
    ),
];

/// The refusal of a write to an earlier inspection, word for word as the story gives it.
pub const READ_ONLY: &str = camerata_api_types::review_view::EARLIER_INSPECTION_READ_ONLY;

/// The refusal of a read of something only the latest inspection keeps.
pub const NOT_KEPT: &str =
    "Only the latest inspection's deep report is kept, so this earlier inspection has none to show.";

/// The refusal of an id the project does not have: one sentence.
pub fn unknown_inspection(id: &str) -> String {
    format!("This project has no inspection {id}.")
}

/// The `inspection` query parameter every route of [`INSPECTION_ROUTES`] takes. Blank is the
/// same as none.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct InspectionQuery {
    #[serde(default)]
    pub inspection: Option<String>,
    /// What the screen that starts an export calls it, to ask for that one and not for another
    /// window's. Only the export and its progress read it.
    #[serde(default)]
    pub export: Option<String>,
}

impl InspectionQuery {
    pub(crate) fn id(&self) -> Option<&str> {
        wanted(self.inspection.as_deref())
    }

    pub(crate) fn export_name(&self) -> Option<&str> {
        wanted(self.export.as_deref())
    }
}

fn wanted(id: Option<&str>) -> Option<&str> {
    id.map(str::trim).filter(|i| !i.is_empty())
}

/// The inspection a read serves, and whether it is an earlier one.
#[derive(Debug, Clone)]
pub(crate) struct Served {
    pub entry: InspectionEntry,
    /// True when `entry` is not the project's latest inspection: it is read only.
    pub earlier: bool,
}

/// The inspection of `project_id` a read serves: the latest without an id, the one named by
/// `id` with one. `Ok(None)` when no id was given and the project has no inspection (each route
/// answers that in its own words, as before). An id the project does not have is refused.
#[allow(clippy::result_large_err)]
pub(crate) fn served(
    state: &AppState,
    project_id: &str,
    id: Option<&str>,
) -> Result<Option<Served>, Response> {
    let latest = state.inspections.latest(project_id);
    let Some(id) = wanted(id) else {
        return Ok(latest.map(|entry| Served {
            entry,
            earlier: false,
        }));
    };
    if let Some(entry) = latest.filter(|l| l.id == id) {
        return Ok(Some(Served {
            entry,
            earlier: false,
        }));
    }
    match state.inspections.get(project_id, id) {
        Some(entry) => Ok(Some(Served {
            entry,
            earlier: true,
        })),
        None => Err(refusal(
            StatusCode::NOT_FOUND,
            "no_such_inspection",
            &unknown_inspection(id),
        )),
    }
}

/// [`served`] by name alone: which inspection is served, without a copy of its report.
#[allow(clippy::result_large_err)]
pub(crate) fn served_name(
    state: &AppState,
    project_id: &str,
    id: Option<&str>,
) -> Result<Option<NamedEntry>, Response> {
    let wanted = wanted(id);
    match (state.inspections.named(project_id, wanted), wanted) {
        (None, Some(id)) => Err(refusal(
            StatusCode::NOT_FOUND,
            "no_such_inspection",
            &unknown_inspection(id),
        )),
        (named, _) => Ok(named),
    }
}

/// Whether a write may go ahead on the inspection `id` names: yes with no id or the latest's own
/// id; an earlier inspection is refused with [`READ_ONLY`] and an unknown id with its one
/// sentence. Called before anything is read or written.
#[allow(clippy::result_large_err)]
pub(crate) fn writable(
    state: &AppState,
    project_id: &str,
    id: Option<&str>,
) -> Result<(), Response> {
    match served_name(state, project_id, id)? {
        Some(s) if s.earlier => Err(refusal(StatusCode::CONFLICT, "read_only", READ_ONLY)),
        _ => Ok(()),
    }
}

/// The refusal of a read of something only the latest inspection keeps.
pub(crate) fn not_kept() -> Response {
    refusal(StatusCode::CONFLICT, "not_kept", NOT_KEPT)
}

/// `{ ok: false, code, message }`, the shape every review, decision and edit route refuses with.
fn refusal(status: StatusCode, code: &str, message: &str) -> Response {
    (
        status,
        Json(serde_json::json!({ "ok": false, "code": code, "message": message })),
    )
        .into_response()
}

#[cfg(test)]
mod route_list_tests;

#[cfg(test)]
mod route_tests;
