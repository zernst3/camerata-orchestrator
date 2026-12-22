//! The two routes behind "Add a repository by GitHub address" (#1186).
//!
//! - `POST /api/git/clone` reads the address, finds the folder, starts the clone and answers with
//!   its id. Refusals that need no network are answered here with a plain sentence and a `code`
//!   the screen branches on.
//! - `GET /api/git/clone/:id` answers how far the clone is, or how it ended. The read that sees
//!   the end drops the clone (see [`super::jobs`]).
//!
//! Neither route returns, logs or stores the token: it is read from the credential store inside
//! [`start_clone`], wrapped in a [`Token`], and goes to [`clone_repo`] only.

use std::path::{Path as FsPath, PathBuf};

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;

use super::address::parse_github_address;
use super::clone::{clone_repo, CloneJob};
use super::progress::CloneProgress;
use super::token_guard::Token;
use crate::AppState;

#[derive(serde::Deserialize)]
pub(crate) struct CloneRequest {
    /// The https address of the repository.
    pub(crate) url: String,
    /// The folder to clone under, when the operator chose one. Absent: the workspace folder.
    #[serde(default)]
    pub(crate) folder: Option<String>,
    /// The operator accepted this folder, so make it if it is not there. Never set by default.
    #[serde(default)]
    pub(crate) create_folder: bool,
}

fn refuse(status: StatusCode, code: &str, message: &str) -> Response {
    (
        status,
        Json(json!({ "ok": false, "code": code, "error": message })),
    )
        .into_response()
}

/// The folder the screen offers when no workspace folder is set: `<home>/Camerata/repos`. A
/// suggestion only: nothing is made, and nothing is saved, until the operator accepts it.
pub fn suggested_workspace_folder() -> Option<PathBuf> {
    dirs::home_dir().map(|home| home.join("Camerata").join("repos"))
}

/// `POST /api/git/clone`.
pub(crate) async fn start_clone(
    State(state): State<AppState>,
    Json(req): Json<CloneRequest>,
) -> Response {
    let repo = match parse_github_address(&req.url) {
        Ok(repo) => repo,
        Err(e) => return refuse(StatusCode::BAD_REQUEST, "bad_address", e.message()),
    };
    let full_name = repo.full_name();
    // Onboarding is one-time per repository (#50), the same rule the folder picker applies.
    if let Some(project) = state.projects.list().into_iter().find(|p| {
        p.onboarded
            .iter()
            .any(|r| r.eq_ignore_ascii_case(&full_name))
    }) {
        return refuse(
            StatusCode::CONFLICT,
            "already_onboarded",
            &format!(
                "{full_name} is already onboarded (project \u{201c}{}\u{201d}). Onboarding is \
                 one-time, so add it to your workspace to work on it, instead of re-onboarding.",
                project.name
            ),
        );
    }
    let picked = req
        .folder
        .as_deref()
        .map(str::trim)
        .filter(|f| !f.is_empty())
        .map(str::to_string);
    // The saved folder was accepted when it was saved, so it is made when it is missing, and a
    // failed clone leaves it: the setting still names it.
    let from_setting = picked.is_none();
    let chosen = picked.or_else(|| state.settings.workspace_root());
    let Some(folder) = chosen else {
        let suggested = suggested_workspace_folder().map(|p| p.to_string_lossy().into_owned());
        return (
            StatusCode::CONFLICT,
            Json(json!({
                "ok": false,
                "code": "needs_folder",
                "error": "No workspace folder is set yet, so there is nowhere to put the \
                          repository. Use the suggested folder, or choose another one.",
                "suggested_folder": suggested,
            })),
        )
            .into_response();
    };
    if !FsPath::new(&folder).is_absolute() {
        return refuse(
            StatusCode::BAD_REQUEST,
            "bad_folder",
            "The folder must be a full path. Choose it with the folder picker.",
        );
    }
    let token = state.github_token().and_then(|t| Token::new(&t));
    let job = CloneJob {
        remote_url: state
            .git_remotes
            .override_url(&full_name)
            .unwrap_or_else(|| crate::workspace::clean_url(&full_name)),
        repo,
        token,
        parent: PathBuf::from(folder),
        create_parent: req.create_folder || from_setting,
        keep_parent: from_setting,
    };
    let progress = CloneProgress::new();
    let Some(id) = state.clone_jobs.start(&full_name, progress.clone()) else {
        return refuse(
            StatusCode::CONFLICT,
            "already_running",
            &format!("{full_name} is already being cloned."),
        );
    };
    tracing::info!(repo = %full_name, "add by address: clone started");
    let (jobs, job_id) = (state.clone_jobs.clone(), id.clone());
    tokio::spawn(async move {
        let result = clone_repo(job, progress).await;
        jobs.finish(&job_id, result);
    });
    Json(json!({ "ok": true, "id": id, "repo": full_name })).into_response()
}

/// `GET /api/git/clone/:id`.
pub(crate) async fn read_clone(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.clone_jobs.read(&id) {
        Some(view) => Json(view).into_response(),
        None => refuse(
            StatusCode::NOT_FOUND,
            "unknown_clone",
            "That clone is not running any more.",
        ),
    }
}
