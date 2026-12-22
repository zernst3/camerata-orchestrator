//! Which project owns a saved run (#1557): the one rule every place that places a run under a
//! project goes by, so the project's Inspection screen, resume, its plan, "Start again on this
//! build", the diagnostic bundle, "Delete source", the runs outside every project and a
//! project's delete can never disagree about whose run it is.
//!
//! A run is owned by a project when:
//! - it records that project's id AND every repository it inspected is one of that project's
//!   repositories (by name, or by folder, the way [`ProjectRepos::holds_all`] compares them); or
//! - that project's inspections hold a report of it (an import of a command line run).
//!
//! The project id alone is not enough. Project ids are per data folder (`proj-1` is the first
//! project of every data folder, a test's included), but the run store is one state folder that
//! every data folder of the user shares. On the owner's machine about 12,000 leftover test runs
//! recorded `proj-1`, the id of his real project too, over a repository his project does not
//! hold, and his project listed every one of them with "Start again on this build". A run that
//! records a project id but fails the repository check, or records an id no project here has, is
//! owned by no project: it is listed with the runs outside every project, where it can be
//! deleted, and no project screen offers to resume or start it again.
//!
//! A run that records no project belongs to no project unless a project imported it, whatever
//! it inspected. A pass of `camerata repeatability` is no inspection (#907): it is never a
//! project's own run.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use super::{RunOrigin, RunRecord};

/// One repository a saved run inspected, as its record names it: the name it was inspected
/// under and the folder it was read from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunRepo<'a> {
    pub name: &'a str,
    pub dir: &'a str,
}

/// What decides which project owns a saved run, borrowed from its record (or from the head of
/// its record, which a listing of thousands of runs reads instead of the whole of it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunFacts<'a> {
    pub run_id: &'a str,
    pub origin: RunOrigin,
    pub project_id: Option<&'a str>,
    pub repos: Vec<RunRepo<'a>>,
}

impl<'a> RunFacts<'a> {
    /// The facts of a whole record.
    pub fn of(record: &'a RunRecord) -> Self {
        Self {
            run_id: &record.run_id,
            origin: record.origin,
            project_id: record.project_id.as_deref(),
            repos: record
                .repos
                .iter()
                .map(|r| RunRepo {
                    name: &r.name,
                    dir: &r.dir,
                })
                .collect(),
        }
    }
}

/// The repositories one project holds, by name and by folder (each folder with every link
/// followed), for deciding which saved runs it owns.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProjectRepos {
    pub id: String,
    pub names: HashSet<String>,
    pub dirs: Vec<PathBuf>,
}

impl ProjectRepos {
    /// Whether every repository in `repos` is one of this project's, by name or by folder. A run
    /// that names no repository is no project's.
    pub fn holds_all(&self, repos: &[RunRepo<'_>]) -> bool {
        !repos.is_empty()
            && repos.iter().all(|repo| {
                self.names.contains(repo.name)
                    || self.dirs.contains(&canonical(Path::new(repo.dir)))
            })
    }

    /// Whether this project started the run `run`: the run records this project's id and every
    /// repository it inspected is this project's. Never a repeatability pass.
    pub fn started(&self, run: &RunFacts<'_>) -> bool {
        run.origin != RunOrigin::Repeatability
            && run.project_id == Some(self.id.as_str())
            && self.holds_all(&run.repos)
    }
}

/// `p` with every link followed, or as it is when it cannot be (a folder that is gone).
fn canonical(p: &Path) -> PathBuf {
    p.canonicalize().unwrap_or_else(|_| p.to_path_buf())
}

/// Why a project owns a saved run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owner<'a> {
    /// The project started it: the run records the project's id over the project's repositories.
    Started(&'a str),
    /// The project's inspections hold a report of it (an import).
    Imported(&'a str),
}

impl<'a> Owner<'a> {
    /// The id of the owning project.
    pub fn project_id(self) -> &'a str {
        match self {
            Self::Started(id) | Self::Imported(id) => id,
        }
    }
}

/// Every project of the data folder in use with its repositories, and the runs their
/// inspections imported: everything [`Self::owner_of`] needs, read once for a whole listing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunOwnership {
    pub projects: Vec<ProjectRepos>,
    /// Run id to the id of the project whose inspections hold its report
    /// ([`crate::inspections::InspectionStore::run_owners`]).
    pub imports: HashMap<String, String>,
}

impl RunOwnership {
    /// The project that owns the saved run `run`, or `None` when no project of this data folder
    /// does (see the module doc). The one rule: every caller places a run by this.
    pub fn owner_of(&self, run: &RunFacts<'_>) -> Option<Owner<'_>> {
        if run.project_id.is_some() {
            if let Some(project) = self.projects.iter().find(|p| p.started(run)) {
                return Some(Owner::Started(&project.id));
            }
        }
        self.imports
            .get(run.run_id)
            .map(|project| Owner::Imported(project.as_str()))
    }

    /// [`Self::owner_of`] for a whole record.
    pub fn owner_of_record(&self, record: &RunRecord) -> Option<Owner<'_>> {
        self.owner_of(&RunFacts::of(record))
    }

    /// Whether some project's inspections hold a report of the run `run_id`. Used for a run whose
    /// record cannot be read: an import is the only owner it can be shown to have.
    pub fn imported(&self, run_id: &str) -> bool {
        self.imports.contains_key(run_id)
    }

    /// The repositories of the project `project_id`, when this data folder has it.
    pub fn project(&self, project_id: &str) -> Option<&ProjectRepos> {
        self.projects.iter().find(|p| p.id == project_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(id: &str, names: &[&str], dirs: &[&Path]) -> ProjectRepos {
        ProjectRepos {
            id: id.to_string(),
            names: names.iter().map(|n| n.to_string()).collect(),
            dirs: dirs.iter().map(|d| canonical(d)).collect(),
        }
    }

    fn run<'a>(
        run_id: &'a str,
        origin: RunOrigin,
        project_id: Option<&'a str>,
        repos: &[(&'a str, &'a str)],
    ) -> RunFacts<'a> {
        RunFacts {
            run_id,
            origin,
            project_id,
            repos: repos
                .iter()
                .map(|&(name, dir)| RunRepo { name, dir })
                .collect(),
        }
    }

    /// The rule, case by case: the project id and every repository (by name or by folder), or an
    /// import; nothing else.
    #[test]
    fn a_run_is_owned_by_its_projects_id_and_repositories_or_by_an_import() {
        let checkout = tempfile::tempdir().unwrap();
        let folder = checkout.path().to_string_lossy().into_owned();
        let owners = RunOwnership {
            projects: vec![
                project("proj-1", &["acme/app"], &[checkout.path()]),
                project("proj-2", &["acme/other"], &[]),
            ],
            imports: [("imp".to_string(), "proj-1".to_string())]
                .into_iter()
                .collect(),
        };
        let owner = |facts: RunFacts<'_>| owners.owner_of(&facts).map(Owner::project_id);
        let cockpit = RunOrigin::Cockpit;

        // Its id and its repositories, by name or by folder.
        assert_eq!(
            owner(run("a", cockpit, Some("proj-1"), &[("acme/app", "/gone")])),
            Some("proj-1")
        );
        assert_eq!(
            owner(run("b", cockpit, Some("proj-1"), &[("renamed", &folder)])),
            Some("proj-1")
        );
        // Its id over a repository it does not hold (the leftover test runs), or over its own
        // and another: no project's.
        assert_eq!(
            owner(run(
                "c",
                cockpit,
                Some("proj-1"),
                &[("acme/stray", "/tmp/x")]
            )),
            None
        );
        assert_eq!(
            owner(run(
                "d",
                cockpit,
                Some("proj-1"),
                &[("acme/app", "/gone"), ("acme/other", "/gone")]
            )),
            None
        );
        // An id no project here has; no id; no repository at all.
        assert_eq!(
            owner(run("e", cockpit, Some("proj-9"), &[("acme/app", "/gone")])),
            None
        );
        assert_eq!(
            owner(run("f", cockpit, None, &[("acme/app", "/gone")])),
            None
        );
        assert_eq!(owner(run("g", cockpit, Some("proj-1"), &[])), None);
        // Another project's run is that project's, not the first's.
        assert_eq!(
            owner(run(
                "h",
                cockpit,
                Some("proj-2"),
                &[("acme/other", "/gone")]
            )),
            Some("proj-2")
        );
        // An import, whatever the record says; a repeatability pass is never started by one.
        assert_eq!(
            owners.owner_of(&run("imp", RunOrigin::Cli, None, &[("x/y", "/gone")])),
            Some(Owner::Imported("proj-1"))
        );
        assert_eq!(
            owner(run(
                "i",
                RunOrigin::Repeatability,
                Some("proj-1"),
                &[("acme/app", "/gone")]
            )),
            None
        );
        assert!(owners.imported("imp") && !owners.imported("a"));
        assert_eq!(
            owners.project("proj-2").map(|p| p.id.as_str()),
            Some("proj-2")
        );
    }
}
