//! The repo path rule (#788, PO ruling of 2026-12-05): which local folder may be saved for a
//! repository, and when saving one needs the operator's say-so.
//!
//! 1. **A folder inside a repository is refused.** Git finds a repository by walking up from a
//!    folder, so a folder picked inside a repository reads as that repository. Saving it would
//!    make the repository's history, branches and commits come from a folder that is not its
//!    root, and the row would show a name the operator did not pick. The refusal names the
//!    enclosing repository and its root, so the app can offer **Use <name> instead**.
//! 2. **Changing a repository's saved local folder is never silent.** The saved folder is one per
//!    repository on this machine, shared by every project that has the repository. A change to the
//!    folder another project reads (the saved one, or with nothing saved the workspace's own
//!    checkout) is refused until the operator confirms it, naming those projects. A project counts
//!    when it lists the repository, has it in its saved onboarding draft or has any inspection of
//!    it (#1160: a project made on the Inspection screen keeps `repos` empty). Nothing is saved
//!    on a refusal.
//!
//! The rule is enforced where a path is saved (`POST /api/repo-path` and the readiness gate's
//! `POST /api/projects/:id/repos/:repo/link`) and where a picked folder is identified
//! (`POST /api/git/detect-repo`), so every caller gets it, not only the onboarding picker. When
//! the check itself cannot run, the pick is refused with a sentence that says why.

use std::path::{Path, PathBuf};

use axum::http::StatusCode;
use serde_json::json;

use camerata_app_core::project::Project;

use crate::AppState;

/// The refusal code for a folder inside a repository whose own folder is elsewhere.
pub const INSIDE_REPOSITORY: &str = "inside_repository";
/// The refusal code for a change to a saved local folder that another project would see.
pub const CONFIRM_CHANGE: &str = "confirm_change";
/// The refusal code for a folder the rule could not be checked on.
pub const UNCHECKED: &str = "repo_path_unchecked";
/// The repo health code for a saved local folder that is inside its repository, not its root: a
/// folder saved before rule 1 existed (#834).
pub const NOT_REPO_ROOT: &str = "not_repo_root";

/// A picked folder that sits inside a repository whose own folder (its git root) is above it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InsideRepository {
    /// The enclosing repository's name, as a row would show it had its own folder been picked.
    pub name: String,
    /// The enclosing repository's own folder.
    pub root: PathBuf,
}

impl InsideRepository {
    /// The notice the app shows under the picker, in the PO's words.
    pub fn notice(&self) -> String {
        format!(
            "This folder is inside the repository {} ({}). Pick the repository's own folder.",
            self.name,
            self.root.display()
        )
    }

    /// The JSON a route answers with: `ok: false`, the code, the enclosing repository's name and
    /// root (what **Use <name> instead** picks), and the notice.
    pub fn refusal(&self) -> serde_json::Value {
        json!({
            "ok": false,
            "code": INSIDE_REPOSITORY,
            "repo": self.name,
            "root": self.root.to_string_lossy(),
            "message": self.notice(),
        })
    }
}

/// Why a folder inside its repository cannot be used as the repository's folder, naming the root
/// and the fix (#834): "<folder> is inside the repository at <root>, not its root. Resolve it to
/// <root>". Repo health prefixes "the saved folder"; an inspection's refusal uses it as it is.
pub fn not_root_reason(folder: &Path, root: &Path) -> String {
    format!(
        "{} is inside the repository at {}, not its root. Resolve it to {}",
        folder.display(),
        root.display(),
        root.display()
    )
}

/// [`enclosing_root_blocking`] off the async runtime: the root of the repository `folder` is
/// inside when that is not `folder` itself. `Err` when the check could not run.
pub async fn enclosing_root(folder: &Path) -> Result<Option<PathBuf>, String> {
    let dir = folder.to_path_buf();
    tokio::task::spawn_blocking(move || enclosing_root_blocking(&dir))
        .await
        .map_err(|e| {
            format!(
                "the repository check stopped ({})",
                crate::crash_text::of_join(&e)
            )
        })?
}

/// The folder `path` resolves to for comparison: its canonical form when it exists (symlinks and
/// `..` resolved), else the path as given with trailing separators dropped.
fn comparable(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| {
        let text = path.to_string_lossy();
        let trimmed = text.trim().trim_end_matches(['/', '\\']);
        PathBuf::from(if trimmed.is_empty() { "/" } else { trimmed })
    })
}

/// Whether two saved-folder strings name the same folder.
pub fn same_folder(a: &str, b: &str) -> bool {
    comparable(Path::new(a.trim())) == comparable(Path::new(b.trim()))
}

/// The root of the repository `picked` is inside, when that root is not `picked` itself.
///
/// `Ok(None)` when `picked` is a repository's own folder, or is in no repository at all (the
/// normal identification then accepts or refuses it as before). `Err` when a repository is there
/// but could not be read, so the caller refuses rather than guess. Blocking: it reads through
/// gitoxide, the way every other repository read here does (no system git, #587).
pub fn enclosing_root_blocking(picked: &Path) -> Result<Option<PathBuf>, String> {
    let dir = camerata_checks::repo_path::absolute_for_gix(picked)?;
    let repo = match gix::discover(&dir) {
        Ok(repo) => repo,
        Err(why) if crate::client_source::git::in_a_repository(&dir) => {
            return Err(format!(
                "could not tell which repository {} belongs to ({why})",
                dir.display()
            ));
        }
        Err(_) => return Ok(None),
    };
    // A bare repository has no working folder: its own folder is the repository.
    let root = repo
        .workdir()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| repo.git_dir().to_path_buf());
    if comparable(&root) == comparable(&dir) {
        Ok(None)
    } else {
        Ok(Some(comparable(&root)))
    }
}

/// Whether `picked` sits inside a repository whose own folder is elsewhere, and which. The
/// enclosing repository is named the way picking its own folder would name it; when that cannot
/// be read, by its folder's name (the button then goes through the normal identification, which
/// says what is wrong with it).
pub async fn inside_repository(picked: &Path) -> Result<Option<InsideRepository>, String> {
    let dir = picked.to_path_buf();
    let root = tokio::task::spawn_blocking(move || enclosing_root_blocking(&dir))
        .await
        .map_err(|e| {
            format!(
                "the repository check stopped ({})",
                crate::crash_text::of_join(&e)
            )
        })??;
    let Some(root) = root else {
        return Ok(None);
    };
    let name = match crate::workspace::detect_inspection_repo(&root).await {
        Ok(found) => found.name,
        Err(_) => root
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| root.to_string_lossy().into_owned()),
    };
    Ok(Some(InsideRepository { name, root }))
}

/// The refusal for a picked folder that breaks rule 1, or `None` when the folder may be used.
/// A folder the check could not run on is refused too (fail closed), with the reason.
pub async fn refuse_inside_repository(picked: &str) -> Option<serde_json::Value> {
    match inside_repository(Path::new(picked.trim())).await {
        Ok(None) => None,
        Ok(Some(inside)) => Some(inside.refusal()),
        Err(why) => Some(json!({
            "ok": false,
            "code": UNCHECKED,
            "message": format!("This folder can't be used: {why}."),
        })),
    }
}

/// The folder `repo` resolves to with nothing saved for it: the workspace's own checkout
/// `<workspace_root>/<owner>/<repo>`, when it is a checkout of `repo`. `None` when nothing
/// resolves (no workspace root, no folder there or a folder that is not this repository).
async fn default_checkout(state: &AppState, repo: &str) -> Option<String> {
    let root = state.settings.workspace_root();
    let found = crate::workspace::repo_resolution(None, root.as_deref(), repo).await;
    if found.resolved {
        found.path
    } else {
        None
    }
}

/// The projects, other than `for_project`, that would see a change of `repo`'s local folder to
/// `new_path` (empty clears the saved one), by name. The folder they read now is the saved one,
/// or, with nothing saved, the workspace's own checkout when it is a checkout of `repo` (a first
/// save then still changes what they read). Empty when nothing resolves, when the same folder is
/// picked again, when nothing saved is cleared or when no other project has the repository.
pub async fn projects_affected(
    state: &AppState,
    repo: &str,
    new_path: &str,
    for_project: Option<&str>,
) -> Vec<String> {
    let clearing = new_path.trim().is_empty();
    let current = match state.settings.repo_path(repo) {
        Some(saved) => saved,
        // Clearing when nothing is saved changes nothing.
        None if clearing => return Vec::new(),
        None => match default_checkout(state, repo).await {
            Some(default) => default,
            None => return Vec::new(),
        },
    };
    if !clearing && same_folder(&current, new_path) {
        return Vec::new();
    }
    state
        .projects
        .list()
        .into_iter()
        .filter(|p| Some(p.id.as_str()) != for_project)
        .filter(|p| project_has_repo(state, p, repo))
        .map(|p| p.name)
        .collect()
}

/// Whether `project` has `repo` (#1160), compared without case. The "never silent" rule protects
/// every project that relies on the saved folder, so a project counts when ANY of these holds:
/// its `repos` or `onboarded` list holds the repository, its saved onboarding draft lists it
/// (`scan.repos`), or any of its inspections audited it. A project made on the Inspection screen
/// keeps `repos` empty, so the draft and the inspections are what mark it. The rule leans toward
/// asking: a needless confirm costs a click, a silent change can point a project at the wrong
/// folder.
pub fn project_has_repo(state: &AppState, project: &Project, repo: &str) -> bool {
    let repo = repo.trim();
    let same = |r: &str| r.trim().eq_ignore_ascii_case(repo);
    if project
        .repos
        .iter()
        .chain(project.onboarded.iter())
        .any(|r| same(r))
    {
        return true;
    }
    let in_draft = state
        .draft
        .load(&project.id)
        .and_then(|d| d.get("scan")?.get("repos")?.as_array().cloned())
        .is_some_and(|repos| repos.iter().filter_map(|r| r.as_str()).any(same));
    in_draft || state.inspections.any_audits(&project.id, repo)
}

/// Whether a new (greenfield) repository named `name` would take over a name already in use: one
/// with a saved local folder, or one another project than the active one lists. `Some(message)`
/// is the plain refusal; nothing may be written. The scaffold never re-points a saved folder.
pub fn greenfield_name_in_use(state: &AppState, name: &str) -> Option<String> {
    let name = name.trim();
    let active = state.projects.active().map(|p| p.id);
    let listed = state
        .projects
        .list()
        .into_iter()
        .any(|p| Some(&p.id) != active.as_ref() && project_has_repo(state, &p, name));
    if state.settings.repo_path(name).is_some() || listed {
        return Some(format!(
            "A repository named {name} is already in use. Choose another name for the new repo."
        ));
    }
    None
}

/// The confirm text, in the PO's words.
pub fn change_notice(repo: &str, projects: &[String]) -> String {
    format!(
        "This changes the local folder of {repo} for: {}.",
        projects.join(", ")
    )
}

/// Check a request to save `path` as `repo`'s local folder against both rules. `None` when it may
/// be saved; otherwise the refusal the route answers with, and nothing is saved.
///
/// `for_project` is the project the pick was made for (it is not "another project");
/// `confirmed` is the operator's **Change for all**.
pub async fn check_save(
    state: &AppState,
    repo: &str,
    path: &str,
    for_project: Option<&str>,
    confirmed: bool,
) -> Option<serde_json::Value> {
    if !path.trim().is_empty() {
        if let Some(refusal) = refuse_inside_repository(path).await {
            return Some(refusal);
        }
    }
    if confirmed {
        return None;
    }
    let projects = projects_affected(state, repo, path, for_project).await;
    if projects.is_empty() {
        return None;
    }
    Some(json!({
        "ok": false,
        "code": CONFIRM_CHANGE,
        "repo": repo,
        "projects": projects,
        "message": change_notice(repo, &projects),
    }))
}

/// [`check_save`] for the link route (`POST /api/projects/:id/repos/:repo/link`, the readiness
/// gate's **Select existing clone…**): the refusal with the route's own `error` field beside the
/// `message`, and its status: 409 for a change that needs the operator's confirm, 400 otherwise.
/// `project` is the project the link is for; it is not "another project".
pub async fn check_link(
    state: &AppState,
    repo: &str,
    path: &str,
    project: &str,
    confirmed: bool,
) -> Option<(StatusCode, serde_json::Value)> {
    let mut refusal = check_save(state, repo, path, Some(project), confirmed).await?;
    refusal["error"] = refusal["message"].clone();
    let status = if refusal["code"] == CONFIRM_CHANGE {
        StatusCode::CONFLICT
    } else {
        StatusCode::BAD_REQUEST
    };
    Some((status, refusal))
}

#[cfg(test)]
mod tests;
