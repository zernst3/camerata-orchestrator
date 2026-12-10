//! Client engagements run only the development run until the governed path lands (#913).
//!
//! # The rule
//!
//! Three governed runs are not yet built to a client engagement's terms: PR feedback resolution
//! ([`crate::pr_resolve_run`]), the branch update ([`crate::update_branch_run`]) and the
//! investigation ([`crate::investigation_run`]). Each always runs on the `claude` command line
//! driver (the operator's Claude Code subscription) with the corpus rule subset, whatever the
//! project's backend and rule selection. A client project stays API only (#663), so on a client
//! engagement each of these runs REFUSES at start, before any model call and before any git
//! write. Only the development run, which follows the project's backend and rules, runs on a
//! client engagement. #663 and #662 lift this refusal when they build the governed path.
//!
//! # Where it is checked
//!
//! [`RunEngagement::refuse`] is THE decision. It is asked at every entry point:
//!
//! - the routes that start the runs (`pr/resolve`, `update-branch`, `begin-investigation`,
//!   `rerun-investigation`), first thing, before a stage moves, a run is created or the code host
//!   is asked anything;
//! - the start of each run's executor, before its live-mode check, its first git command and its
//!   driver, so a run that reaches its executor some other way refuses too;
//! - the resume of an investigation after a clarification is answered.
//!
//! There is no command line verb for these runs; the command line reaches them only through the
//! server, which refuses.
//!
//! # The decision
//!
//! It FAILS CLOSED, and it decides by the project AND by the repositories, as the delivery guard
//! does ([`crate::client_delivery`], #785):
//!
//! - no active project refuses (no setup says it is not client work);
//! - a project that cannot be read refuses (the engagement kind is unknown);
//! - a client engagement refuses;
//! - on an internal project, the run refuses when the unit's repository or any repository the
//!   project lists is also listed by a client engagement, or when that cannot be read (the store,
//!   or a client engagement entry that does not parse). A unit repository that is not a plain
//!   `owner/repo` refuses too. A repository no project lists does not refuse on an internal
//!   project: a run admits any repository, a delivery does not.
//!
//! # The refusal
//!
//! The shape of #785's: `409 Conflict` with `{ "ok": false, "refused": "client_engagement_run",
//! "message": notice, "error": notice, "reason": ..., "run": ... }`. The UI shows the notice
//! under the control that was clicked. An executor that refuses fails its run with the same
//! notice.

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};

use crate::project::ProjectStore;

/// The `refused` value in a refusal body: how a client tells this refusal from any other 409.
pub const REFUSED: &str = "client_engagement_run";

/// A run that client engagements do not run until the governed path lands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeldRun {
    /// The investigation (begin, re-run and the resume after a clarification).
    Investigation,
    /// The branch update (merge a branch into the unit's branch, an agent resolves conflicts).
    UpdateBranch,
    /// PR feedback resolution (an agent fixes review comments and failing checks).
    PrResolve,
}

impl HeldRun {
    /// The run's name inside a sentence.
    pub fn name(self) -> &'static str {
        match self {
            HeldRun::Investigation => "the investigation",
            HeldRun::UpdateBranch => "the branch update",
            HeldRun::PrResolve => "PR feedback resolution",
        }
    }

    /// The run's id in a refusal body.
    pub fn wire(self) -> &'static str {
        match self {
            HeldRun::Investigation => "investigation",
            HeldRun::UpdateBranch => "update_branch",
            HeldRun::PrResolve => "pr_resolve",
        }
    }
}

/// Why a run was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoldCause {
    /// The project, or a repository the run works in, is a client engagement's.
    ClientEngagement,
    /// There is no active project.
    NoActiveProject,
    /// Whether this is a client engagement could not be read.
    EngagementUnknown,
}

impl HoldCause {
    /// The cause's id in a refusal body.
    pub fn wire(self) -> &'static str {
        match self {
            HoldCause::ClientEngagement => "client_engagement",
            HoldCause::NoActiveProject => "no_active_project",
            HoldCause::EngagementUnknown => "engagement_unknown",
        }
    }
}

/// The part every notice shares: what waits, and why only the development run goes on.
const WAITS: &str = "waits for the governed path, which is not built yet: until it is, client \
                     engagements run only the development run. No model was called and nothing \
                     was written.";

/// The sentence the operator sees when `run` is refused for `cause`. It names the run, says
/// client engagements run only the development run until the governed path lands, and names the
/// way on.
pub fn notice(run: HeldRun, cause: HoldCause) -> String {
    let name = run.name();
    match cause {
        HoldCause::ClientEngagement => format!(
            "Not run. On a client engagement, {name} {WAITS} To go on, use the development run, \
             or turn off Client engagement in this project's Settings if this is your own \
             development."
        ),
        HoldCause::NoActiveProject => format!(
            "Not run. There is no active project, so this is treated as a client engagement, \
             where {name} {WAITS} To go on, create or select a project, and turn off Client \
             engagement in its Settings if this is your own development."
        ),
        HoldCause::EngagementUnknown => format!(
            "Not run. Whether this is a client engagement could not be read, so it is treated as \
             one, where {name} {WAITS} To go on, check the project's repository list in Settings \
             and try again."
        ),
    }
}

/// A refused run: which run, and why.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunRefusal {
    pub run: HeldRun,
    pub cause: HoldCause,
}

impl RunRefusal {
    /// The sentence the operator sees ([`notice`]).
    pub fn notice(&self) -> String {
        notice(self.run, self.cause)
    }

    /// The JSON body of the refusal, in the shape of #785's delivery refusal.
    pub fn body(&self) -> serde_json::Value {
        let notice = self.notice();
        serde_json::json!({
            "ok": false,
            "refused": REFUSED,
            "message": notice,
            "error": notice,
            "reason": self.cause.wire(),
            "run": self.run.wire(),
        })
    }
}

impl std::fmt::Display for RunRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.notice())
    }
}

impl std::error::Error for RunRefusal {}

impl IntoResponse for RunRefusal {
    fn into_response(self) -> Response {
        (StatusCode::CONFLICT, axum::Json(self.body())).into_response()
    }
}

/// What a run needs to know to ask [`RunEngagement::refuse`]: the project store, the run's
/// project (captured when the run was asked for, so the executor checks the same project) and
/// the unit's repository. Cheap to clone and owned, so it moves into a spawned run.
#[derive(Clone)]
pub struct RunEngagement {
    projects: ProjectStore,
    /// The run's project, as found when the run was asked for.
    project: RunProject,
    /// The unit's repository, when the run has one.
    repo: Option<String>,
}

/// The run's project, as found when the run was asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
enum RunProject {
    /// The project with this id.
    Id(String),
    /// There was no active project.
    NoActiveProject,
    /// The project store could not be read.
    Unreadable,
}

impl RunEngagement {
    /// The engagement of a run on the ACTIVE project, working in `repo` (the unit's repository,
    /// when it names one).
    pub fn active(projects: &ProjectStore, repo: Option<&str>) -> Self {
        // A store that cannot be read has no active project either: tell the two apart, so the
        // notice says the engagement could not be read rather than that there is no project.
        let project = match projects.active() {
            Some(p) => RunProject::Id(p.id),
            None if !projects.readable() => RunProject::Unreadable,
            None => RunProject::NoActiveProject,
        };
        Self {
            projects: projects.clone(),
            project,
            repo: repo.map(str::to_string),
        }
    }

    /// The engagement of a run of unit `story_id` on the ACTIVE project.
    pub fn for_unit(projects: &ProjectStore, uow: &crate::uow::UowStore, story_id: &str) -> Self {
        Self::active(projects, uow.repo_for(story_id).as_deref())
    }

    /// The engagement of a run on project `project_id`, working in `repo`.
    pub fn of(projects: &ProjectStore, project_id: Option<&str>, repo: Option<&str>) -> Self {
        Self {
            projects: projects.clone(),
            project: match project_id {
                Some(id) => RunProject::Id(id.to_string()),
                None => RunProject::NoActiveProject,
            },
            repo: repo.map(str::to_string),
        }
    }

    /// THE decision (#913): may `run` start? See the module docs for the rule. The store is read
    /// now, so an executor asking after the route sees the project as it is at its start.
    pub fn refuse(&self, run: HeldRun) -> Result<(), RunRefusal> {
        let refused = |cause| Err(RunRefusal { run, cause });
        let project_id = match &self.project {
            RunProject::Id(id) => id,
            RunProject::NoActiveProject => return refused(HoldCause::NoActiveProject),
            RunProject::Unreadable => return refused(HoldCause::EngagementUnknown),
        };
        // The project: it must be readable, and not a client engagement.
        let project = match self.projects.get(project_id) {
            Some(p) => p,
            None => return refused(HoldCause::EngagementUnknown),
        };
        if project.client_engagement {
            return refused(HoldCause::ClientEngagement);
        }
        // The repositories: the unit's own (which must be a plain owner/repo) and every one the
        // project lists (one it lists that does not parse is skipped, as the store's own listing
        // does for an internal project).
        let mut repos: Vec<String> = Vec::new();
        if let Some(repo) = self.repo.as_deref() {
            let normalized = crate::client_delivery::normalize_repo(repo);
            if camerata_api_types::uow::validate_repo_name(&normalized).is_err() {
                return refused(HoldCause::EngagementUnknown);
            }
            repos.push(normalized);
        }
        repos.extend(
            project
                .repos
                .iter()
                .map(|r| crate::client_delivery::normalize_repo(r))
                .filter(|r| camerata_api_types::uow::validate_repo_name(r).is_ok()),
        );
        for repo in &repos {
            match self.projects.repo_listing(repo) {
                None => return refused(HoldCause::EngagementUnknown),
                Some(listing) if listing.client => return refused(HoldCause::ClientEngagement),
                Some(_) => {}
            }
        }
        Ok(())
    }

    /// An internal project's engagement, for the tests of the runs themselves.
    #[cfg(test)]
    pub(crate) fn internal_for_test() -> Self {
        let projects = ProjectStore::with_internal_repos_for_test(&[]);
        Self::active(&projects, None)
    }
}

#[cfg(test)]
mod tests;
