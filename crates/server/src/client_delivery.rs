//! The operator's routes to a client's repository are closed until the approval step is built
//! (#785, the first branch of #408).
//!
//! # The rule
//!
//! Nothing reaches a client repository without the operator's explicit approval, and the approval
//! step (#408) is not built yet. Until it is, every route that can send code to a repository
//! refuses on a client engagement, BEFORE any network call to the code host: nothing is pushed,
//! no pull request is opened, no file is written through the code host's API. Local work (the
//! commit, the branch, the worktree) is never touched. Internal projects are unchanged.
//!
//! The governed runs have their own hold ([`crate::governed_push`], #415). Both read the same
//! engagement check, [`crate::governed_push::engagement_hold`], so a run and a route cannot
//! disagree about what a client engagement is.
//!
//! # The one guard
//!
//! [`refuse_client_delivery`] is THE decision. It is called at the lowest point the routes share:
//! [`delivery_gate`], a middleware layered on each route in [`GUARDED_ROUTES`] (and called by name
//! from the one route that is guarded only for some requests, `emit-local` with a push or a pull
//! request asked for). When #408 lands, this function is replaced by the approval check
//! (`client_push_allowed`) and the tests here move to it; no route changes.
//!
//! The guard FAILS CLOSED. A project that cannot be read (an unknown id, no active project, a
//! store that cannot be locked) is treated as a client engagement and refuses.
//!
//! # The refusal
//!
//! `409 Conflict` with `{ "ok": false, "refused": "client_delivery", "message": NOTICE, "error":
//! NOTICE }`. The UI shows [`NOTICE`] under the control that was clicked and sends nothing more.

use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use crate::governed_push::{engagement_hold, HoldReason};
use crate::project::ProjectStore;
use crate::AppState;

/// The sentence the operator sees (and a command line prints) when a delivery is refused. The
/// words are the owner's, from #785; the UI shows exactly this.
pub const NOTICE: &str = "Not sent. On a client engagement, delivery to the client's repository waits for the approval step, which is not built yet. Nothing left this machine.";

/// The `refused` value in a refusal body: how a client tells this refusal from any other 409.
pub const REFUSED: &str = "client_delivery";

/// Every route that can send code to a repository, as `(method, path)`. Each is layered with
/// [`delivery_gate`] in the router; a source scan in this module's tests keeps the list and the
/// router in step, and a second scan keeps every caller of a delivery primitive inside the
/// files these routes live in, so a new route cannot be added unguarded.
///
/// - `ship`, `git/push`: the operator's push and ship in Repository Workspace.
/// - `pr/open`: the per-unit pull request (the investigation's pull request action and the
///   Governed Development Push branch, Open PR and Ship all controls).
/// - `intake/ship`: the per-repo Ship of a unit.
/// - `onboard/open-pr`, `onboard/apply` (force pushes the governance branch), `onboard/arm`,
///   `onboard/ignore` (writes the baseline file) and `emit`: write governance files to the
///   repository through the code host.
///
/// `POST /api/projects/:id/emit-local` is also guarded, but only when the request asks for a push
/// or a pull request (a local-only emit sends nothing), so it calls the guard itself.
pub const GUARDED_ROUTES: &[(&str, &str)] = &[
    ("POST", "/api/projects/:id/ship"),
    ("POST", "/api/projects/:id/git/push"),
    ("POST", "/api/projects/:id/emit"),
    ("POST", "/api/uow/:story_id/pr/open"),
    ("POST", "/api/uow/:story_id/intake/ship"),
    ("POST", "/api/onboard/arm"),
    ("POST", "/api/onboard/apply"),
    ("POST", "/api/onboard/open-pr"),
    ("POST", "/api/onboard/ignore"),
];

/// Why a delivery was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Refusal(pub HoldReason);

impl Refusal {
    /// The JSON body of the refusal: the shape every guarded route answers with, so the UI reads
    /// one thing whichever control was clicked.
    pub fn body(&self) -> serde_json::Value {
        serde_json::json!({
            "ok": false,
            "refused": REFUSED,
            "message": NOTICE,
            "error": NOTICE,
        })
    }
}

impl IntoResponse for Refusal {
    fn into_response(self) -> Response {
        (StatusCode::CONFLICT, axum::Json(self.body())).into_response()
    }
}

/// THE guard (#785): may the operator deliver code to the repository of project `project_id`?
/// `None` means the active project. A client engagement refuses; so does a project that cannot be
/// read (fail closed). An internal project passes.
///
/// #408 replaces this body with the approval check; every caller stays as it is.
pub fn refuse_client_delivery(
    projects: &ProjectStore,
    project_id: Option<&str>,
) -> Result<(), Refusal> {
    let project = match project_id {
        Some(id) => projects.get(id),
        None => projects.active(),
    };
    match engagement_hold(project.as_ref()) {
        Some(reason) => Err(Refusal(reason)),
        None => Ok(()),
    }
}

/// The middleware: refuse a guarded route on a client engagement before its handler runs, so no
/// handler can reach the network first. The project is the one named in a `/api/projects/:id/...`
/// path, else the active project (the unit and onboarding routes work on the active project).
pub async fn delivery_gate(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Response {
    let named = crate::client_source::resolution::project_id_in_path(request.uri());
    match refuse_client_delivery(&state.projects, named.as_deref()) {
        Ok(()) => next.run(request).await,
        Err(refusal) => refusal.into_response(),
    }
}

#[cfg(test)]
mod tests;
