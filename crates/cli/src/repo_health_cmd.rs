//! `camerata repo-health [--project ID] [--json]` (#834): the app's repo health on the command line.
//!
//! Each project's repos are resolved the way the app's repo health panel and readiness gate resolve
//! them (`client_source::resolution::resolve_all`), from the app's own store in its data folder
//! (`CAMERATA_DATA_DIR`). Nothing is changed. A repo that does not resolve needs attention; for a
//! saved local folder that is inside its repository, not its root (a folder saved before #788
//! refused such folders), the line names the root and the fix, which is the app's **Resolve…**: it
//! asks before it changes a folder another project uses, so the command line does not change it.
//!
//! The command exits 1 when any repo needs attention or the store cannot be read, so a script can
//! stop before it starts an inspection the app would refuse.

use serde::Serialize;

use camerata_server::workspace::RepoResolution;
use camerata_server::AppState;

/// One project's repos, as repo health resolves them.
#[derive(Serialize)]
pub struct ProjectHealth {
    pub id: String,
    pub name: String,
    pub repos: Vec<RepoResolution>,
}

/// The repo health of `project` (every project when `None`) in the app's store under `state`.
/// `Err` names an unknown project.
pub async fn report(state: &AppState, project: Option<&str>) -> Result<Vec<ProjectHealth>, String> {
    let projects = match project {
        Some(id) => vec![state
            .projects
            .get(id)
            .ok_or_else(|| format!("there is no project {id} in the app."))?],
        None => state.projects.list(),
    };
    let mut out = Vec::with_capacity(projects.len());
    for p in projects {
        let repos = camerata_server::client_source::resolution::resolve_all(state, &p).await;
        out.push(ProjectHealth {
            id: p.id.clone(),
            name: p.name.clone(),
            repos,
        });
    }
    Ok(out)
}

/// [`report`] over the app's store in its data folder.
pub async fn report_here(project: Option<&str>) -> Result<Vec<ProjectHealth>, String> {
    let dir = camerata_server::app_dirs::camerata_dir().ok_or_else(|| {
        "the app's data folder cannot be found; set CAMERATA_DATA_DIR to it.".to_string()
    })?;
    let state = AppState::from_data_dir(&dir);
    report(&state, project).await
}

/// Whether a repo needs attention: it does not resolve, and its source was not deleted on purpose
/// (that one comes back with Re-fetch source, not a folder).
fn needs_attention(r: &RepoResolution) -> bool {
    !r.resolved && !r.source_deleted
}

/// Whether any repo of `projects` needs attention.
pub fn any_needs_attention(projects: &[ProjectHealth]) -> bool {
    projects.iter().flat_map(|p| &p.repos).any(needs_attention)
}

/// The text report: a heading per project, then a line per repo.
pub fn render(projects: &[ProjectHealth]) -> String {
    if projects.is_empty() {
        return "There are no projects in the app.\n".to_string();
    }
    let mut out = String::new();
    for p in projects {
        out.push_str(&format!("{} ({})\n", p.name, p.id));
        if p.repos.is_empty() {
            out.push_str("  No repositories.\n");
        }
        for r in &p.repos {
            out.push_str(&format!("  {}\n", line(&p.name, r)));
        }
    }
    out
}

/// One repo's line.
fn line(project: &str, r: &RepoResolution) -> String {
    let path = r.path.as_deref().unwrap_or_default();
    if r.resolved {
        return format!("\u{2713} {}: {path}", r.repo);
    }
    if r.source_deleted {
        return format!("\u{2013} {}: {}", r.repo, r.reason);
    }
    if let Some(root) = &r.root {
        return format!(
            "\u{26a0} {repo}: needs attention. The saved folder {path} is inside the repository at \
             {root}, not its root. To fix it, open {project} in the app, click Resolve\u{2026} for \
             {repo} under Rules, repo health, and pick {root}. An inspection refuses this \
             repository until it is resolved.",
            repo = r.repo,
        );
    }
    format!("\u{26a0} {}: needs attention. {}", r.repo, r.reason)
}
