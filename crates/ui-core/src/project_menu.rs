//! The project menu: which entries it lists, in which order, and why one cannot be opened (#1179,
//! navigation plan A3).
//!
//! Opening a project shows one entry for each console, then the way back to the projects. A part
//! that is switched off ([`Feature`]) is not listed. Routines is never an entry (#288). The order
//! is the one of #1253. The keys are not here: [`enabled`] gives the flags that
//! [`MenuCursor`] moves over.
//!
//! What can be read without the repositories on this machine stays open. The Inspection of a project
//! that has none yet is only a start, so it is closed and says why (rule 8 of
//! `docs/NAVIGATION_MAP.md`), but only once repositories are chosen in Repository Workspace
//! (#1180). Until then the Inspection is where the first one is added, so a menu that
//! closed it would lock the project ([`RepoStep`]).

use camerata_api_types::features::Feature;

use crate::console_nav::{MenuCursor, NavPlace};
use crate::readiness::ProjectReadiness;

/// One entry of the project menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MenuEntry {
    Inspection,
    GovernedDevelopment,
    Rules,
    RepositoryWorkspace,
    DesignCanvas,
    Docs,
    Settings,
    /// The last entry: up to the projects, not a console.
    BackToProjects,
}

impl NavPlace for MenuEntry {
    const ALL: &'static [Self] = &[
        Self::Inspection,
        Self::GovernedDevelopment,
        Self::Rules,
        Self::RepositoryWorkspace,
        Self::DesignCanvas,
        Self::Docs,
        Self::Settings,
        Self::BackToProjects,
    ];

    fn slug(self) -> &'static str {
        match self {
            Self::Inspection => "inspection",
            Self::GovernedDevelopment => "governed-development",
            Self::Rules => "rules",
            Self::RepositoryWorkspace => "repository-workspace",
            Self::DesignCanvas => "design-canvas",
            Self::Docs => "docs",
            Self::Settings => "settings",
            Self::BackToProjects => "back-to-projects",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Inspection => "Inspection",
            Self::GovernedDevelopment => "Governed Development",
            Self::Rules => "Rules",
            Self::RepositoryWorkspace => "Repository Workspace",
            Self::DesignCanvas => "Design Canvas",
            Self::Docs => "Docs",
            Self::Settings => "Settings",
            Self::BackToProjects => "Back to Projects",
        }
    }
}

impl MenuEntry {
    /// The part that has to be switched on for this entry to be listed. `None` is always listed.
    fn part(self) -> Option<Feature> {
        match self {
            Self::GovernedDevelopment => Some(Feature::GovernedDevelopment),
            Self::DesignCanvas => Some(Feature::DesignCanvas),
            Self::Inspection
            | Self::Rules
            | Self::RepositoryWorkspace
            | Self::Docs
            | Self::Settings
            | Self::BackToProjects => None,
        }
    }

    /// Whether the console is about the repositories of the project: without one there is nothing
    /// in it. Repository Workspace is where they are added and linked, so it is always open.
    fn needs_a_repository(self) -> bool {
        match self {
            Self::Inspection | Self::GovernedDevelopment | Self::Rules | Self::DesignCanvas => true,
            Self::RepositoryWorkspace | Self::Docs | Self::Settings | Self::BackToProjects => false,
        }
    }
}

/// Where a project gets its repositories.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RepoStep {
    /// In the Inspection, as today. No entry is closed: each console shows its own gate.
    Inspection,
    /// In Repository Workspace, once #1180 has moved the step there.
    RepositoryWorkspace,
}

/// What the menu needs to know about the project.
#[derive(Clone, Copy, Debug)]
pub struct MenuFacts<'a> {
    /// The parts that are switched on.
    pub parts_on: &'a [Feature],
    /// How many repositories the project has.
    pub repos: usize,
    /// Whether they are on this machine. `None` while that is still being checked: no entry is
    /// closed on a guess.
    pub readiness: Option<ProjectReadiness>,
    /// Whether the project has an inspection or a run, whatever became of it. `None` while that is
    /// still being read: the Inspection is not closed on a guess.
    pub has_inspection: Option<bool>,
    pub repo_step: RepoStep,
}

/// One line of the menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MenuLine {
    pub entry: MenuEntry,
    /// Why the entry cannot be opened, in words for the person. `None`: it opens.
    pub closed_because: Option<&'static str>,
}

/// The lines of the menu, top to bottom.
pub fn lines(facts: &MenuFacts) -> Vec<MenuLine> {
    MenuEntry::ALL
        .iter()
        .copied()
        .filter(|entry| entry.part().is_none_or(|p| facts.parts_on.contains(&p)))
        .map(|entry| MenuLine {
            entry,
            closed_because: closed_because(entry, facts),
        })
        .collect()
}

/// Why an entry cannot be opened, if it cannot. What can be read without the folder stays open
/// (owner's decision of 2026-12-26), and the console holds the actions that need the folder:
///
/// - The Inspection with an inspection or a run: results, export and the run itself. Without one
///   there is only a start, and that needs the folder.
/// - Rules, Governed Development and Design Canvas: the rules, the units of work and the designs
///   are the project's own and are read without the folder.
fn closed_because(entry: MenuEntry, facts: &MenuFacts) -> Option<&'static str> {
    if facts.repo_step == RepoStep::Inspection || !entry.needs_a_repository() {
        return None;
    }
    let only_a_start = entry == MenuEntry::Inspection && facts.has_inspection == Some(false);
    match (facts.repos, facts.readiness) {
        (0, _) if entry != MenuEntry::Inspection || only_a_start => {
            Some("Add a repository in Repository Workspace first.")
        }
        (0, _) | (_, None | Some(ProjectReadiness::Ready)) => None,
        _ if !only_a_start => None,
        (1, _) => Some("Link the repository in Repository Workspace first."),
        (_, Some(ProjectReadiness::Unlinked)) => {
            Some("Link the repositories in Repository Workspace first.")
        }
        (_, Some(ProjectReadiness::Partial)) => {
            Some("Link every repository in Repository Workspace first.")
        }
    }
}

/// One flag for each line, for [`MenuCursor`]: true when it opens.
pub fn enabled(lines: &[MenuLine]) -> Vec<bool> {
    lines
        .iter()
        .map(|line| line.closed_because.is_none())
        .collect()
}

/// The cursor for a person who comes back from `entry`. When the entry is no longer listed or no
/// longer opens, it is the nearest one that does.
pub fn cursor_on(entry: MenuEntry, lines: &[MenuLine]) -> MenuCursor {
    let place = |e: MenuEntry| MenuEntry::ALL.iter().position(|x| *x == e);
    let at = lines
        .iter()
        .position(|line| place(line.entry) >= place(entry))
        .unwrap_or(lines.len());
    MenuCursor::on(at, &enabled(lines))
}

#[cfg(test)]
mod tests;
