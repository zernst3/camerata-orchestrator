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
//! # The repository check
//!
//! The route gate decides by a project (the one in the URL, else the active one), but a request
//! names its repository in the body, so a gate keyed on the project alone can be walked around: a
//! client repository named under an internal project id. [`refuse_client_repo`] decides by the
//! repository instead (is any client engagement listing it, or can the store not be read), and it
//! sits INSIDE every delivery primitive (push, ship, pull request, file write, comment, issue
//! write), which is the real stop. The route gate stays for the early refusal with the notice.
//!
//! # The refusal
//!
//! (`emit-local` is the one exception: like all its other errors it answers `200` with the same body.)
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
/// - `onboard/ticket`, `onboard/ci-rules`: file an issue on the repository (round 3).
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
    ("POST", "/api/onboard/ticket"),
    ("POST", "/api/onboard/ci-rules"),
    // Pull request comments (round 2): the Ship panel's "Comment link on story".
    ("POST", "/api/uow/:story_id/pr/comment"),
    // Issue writes on the client's repository (round 2): comment, assign, sub-issue link, and
    // the two publishes that create issues (a unit's, a design tree's).
    ("POST", "/api/workitems/comment"),
    ("POST", "/api/workitems/assign"),
    ("POST", "/api/workitems/set-parent"),
    ("POST", "/api/uow/:story_id/publish"),
    ("POST", "/api/designs/:id/publish"),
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
            // Why, for a log or a test: the notice is the owner's one sentence either way.
            "reason": match self.0 {
                HoldReason::ClientEngagement => "client_engagement",
                HoldReason::EngagementUnknown => "engagement_unknown",
            },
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

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(NOTICE)
    }
}

impl std::error::Error for Refusal {}

/// The refusal inside `err`, when `err` is one a delivery primitive raised (so a route can answer
/// 409 with the notice instead of a generic failure).
pub fn refusal_in(err: &anyhow::Error) -> Option<Refusal> {
    err.downcast_ref::<Refusal>().copied()
}

/// The answer to a send a primitive refused, of either kind: this guard's refusal, or the
/// key-value check's (#1006, [`crate::key_values::KeyValueRefusal::send_response`]). `None` for any
/// other error, which the route answers as it always has.
pub fn refused_response(err: &anyhow::Error) -> Option<Response> {
    if let Some(refusal) = refusal_in(err) {
        return Some(refusal.into_response());
    }
    crate::key_values::send_refusal_in(err).map(crate::key_values::KeyValueRefusal::send_response)
}

/// The failed result of ONE repository, for a route that reports each repository on its own
/// (Apply, Open governance PR, Emit rules locally): `{ repo, ok: false, message }`. When `err` is a
/// delivery refusal the entry also carries `refused` (#814), so the screen shows the notice under
/// the control it came from, as it does for a refusal of the whole request, and not a line in a
/// toast. A key-value refusal (#1006) is marked the same way with `refused: "key_values"` and
/// carries the check's own sentence, never a value. Any other failure keeps its words and no mark.
pub fn repo_failure(repo: &str, err: &anyhow::Error) -> serde_json::Value {
    if let Some(refusal) = crate::key_values::send_refusal_in(err) {
        return serde_json::json!({
            "repo": repo,
            "ok": false,
            "message": refusal.to_string(),
            "refused": crate::key_values::SEND_REFUSED,
        });
    }
    let mut entry = serde_json::json!({ "repo": repo, "ok": false, "message": format!("{err}") });
    if refusal_in(err).is_some() {
        entry["refused"] = REFUSED.into();
    }
    entry
}

/// The repository a name stands for, normalized so two spellings of one repository compare equal:
/// trimmed and lower-cased (the hosting service treats names case-insensitively), then a URL
/// scheme (`https://`, `http://`, `ssh://`, `git://`), user info (`git@`, `user:token@`), a host
/// (`github.com`, `www.github.com`, with a `/` or `:` after it) and a trailing `/` or `.git`
/// dropped. What is left is NOT checked here: [`refuse_client_repo`] requires it to be a plain
/// `owner/repo`.
pub fn normalize_repo(repo: &str) -> String {
    let mut r = repo.trim().to_ascii_lowercase();
    for scheme in ["git+ssh://", "https://", "http://", "ssh://", "git://"] {
        if let Some(rest) = r.strip_prefix(scheme) {
            r = rest.to_string();
            break;
        }
    }
    // User info ends at the `@` before the first `/` (`git@github.com:acme/api`).
    if let Some(at) = r.find('@') {
        if at < r.find('/').unwrap_or(r.len()) {
            r = r[at + 1..].to_string();
        }
    }
    for host in ["www.github.com", "github.com"] {
        if let Some(rest) = r.strip_prefix(host) {
            if rest.starts_with('/') || rest.starts_with(':') {
                r = rest[1..].to_string();
                break;
            }
        }
    }
    let r = r.trim_end_matches('/');
    let r = r.strip_suffix(".git").unwrap_or(r);
    r.trim_end_matches('/').to_string()
}

/// THE repository-keyed guard (#785, rounds 2 and 3): may the operator deliver to `repo`? It
/// decides by the repository the bytes go to, NOT by the project a request names, and it FAILS
/// CLOSED: a write passes only when the repository, after normalizing, is a plain `owner/repo`
/// that an internal project (Client engagement off) lists and that no client engagement lists.
/// Refused: a repository a client engagement lists, one that no project lists, one that is not a
/// plain `owner/repo` (`acme/../acme/api`, a percent-encoded name), and any state that cannot be
/// read (the store, or a client engagement entry that does not parse). The delivery primitives
/// (push, ship, pull request, file write, comment, issue write) call it first, so it is the real
/// stop; the route gate is the early refusal that shows the notice. #408 replaces this body with
/// the approval check.
pub fn refuse_client_repo(projects: &ProjectStore, repo: &str) -> Result<(), Refusal> {
    let normalized = normalize_repo(repo);
    if camerata_api_types::uow::validate_repo_name(&normalized).is_err() {
        return Err(Refusal(HoldReason::EngagementUnknown));
    }
    match projects.repo_listing(&normalized) {
        None => Err(Refusal(HoldReason::EngagementUnknown)),
        Some(listing) if listing.client => Err(Refusal(HoldReason::ClientEngagement)),
        Some(listing) if listing.internal => Ok(()),
        Some(_) => Err(Refusal(HoldReason::EngagementUnknown)),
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
