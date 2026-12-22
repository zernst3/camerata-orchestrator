//! The AI call map in the saved inspection (#1132): the one record every reader of the AI layer
//! uses (the AI inventory, the review screen's AI lane and the AI coverage statement).
//!
//! Every inspection builds the AI call map of each repository it reads
//! ([`crate::ai_inventory::repo_map`], deterministic, no model) and saves it on the report as
//! [`ScanReport::ai_call_map`](super::ScanReport::ai_call_map).
//!
//! ```json
//! "ai_call_map": { "status": "built", "repos": [
//!   { "status": "armed", "repo": "acme/shop", "map": { ..., "coverage": { ... } },
//!     "unread": [], "incomplete": [], "call_lines": [ ... ] },
//!   { "status": "not_armed", "repo": "acme/docs" } ] }
//! ```
//!
//! Three states, and none of them reads as "no model calls":
//!
//! - [`AiCallMap::NotBuilt`] is the default. An inspection saved before the map existed, a run
//!   that read no repository and a report built by hand carry it. A reader says "the map was not
//!   built", never "this app calls no model".
//! - [`RepoAiMapState::NotArmed`]: stack detection found no AI use in the repository (no `AI app`
//!   framework), so no map was built for it. That is the existing gate, stated.
//! - [`RepoAiMapState::Armed`]: the map, whose coverage statement names the file kinds it does
//!   not read, with every file and reason that keeps it from being the whole answer. An armed map
//!   with no call site is still not a statement that no model is called: read the coverage.

use serde::{Deserialize, Serialize};

use super::RepoStack;
use crate::ai_inventory::{repo_map, MapRead, RepoAiMap};

/// The AI call maps of one inspection.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum AiCallMap {
    /// The map was not built: a report saved before it existed, or a run that read no
    /// repository. The default, so an older saved inspection reads as this, never as "no calls".
    #[default]
    NotBuilt,
    /// The maps of the repositories the inspection read, in scan order.
    Built { repos: Vec<RepoAiMapState> },
}

/// What the inspection found for one repository.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum RepoAiMapState {
    /// Stack detection found no AI use, so the `ai-app` domain is not armed and no map was built.
    NotArmed {
        /// `owner/repo`, as the inspection names it.
        repo: String,
    },
    /// The map and what it does not read.
    Armed(Box<RepoAiMap>),
}

impl RepoAiMapState {
    /// `owner/repo`, as the inspection names it.
    pub fn repo(&self) -> &str {
        match self {
            Self::NotArmed { repo } => repo,
            Self::Armed(map) => &map.repo,
        }
    }
}

impl AiCallMap {
    /// The map state of `repo`, when the inspection built maps and read that repository.
    pub fn repo(&self, repo: &str) -> Option<&RepoAiMapState> {
        match self {
            Self::NotBuilt => None,
            Self::Built { repos } => repos.iter().find(|r| r.repo() == repo),
        }
    }

    /// The maps of the repositories whose stack armed the `ai-app` domain, in scan order. Empty
    /// for a run with no AI use and for one with no map.
    pub fn armed(&self) -> Vec<&RepoAiMap> {
        match self {
            Self::NotBuilt => Vec::new(),
            Self::Built { repos } => repos
                .iter()
                .filter_map(|r| match r {
                    RepoAiMapState::Armed(map) => Some(map.as_ref()),
                    RepoAiMapState::NotArmed { .. } => None,
                })
                .collect(),
        }
    }

    /// Record one repository's state. A repository recorded again replaces its earlier state.
    pub fn record(&mut self, state: RepoAiMapState) {
        let mut repos = match std::mem::take(self) {
            Self::NotBuilt => Vec::new(),
            Self::Built { repos } => repos,
        };
        repos.retain(|r| r.repo() != state.repo());
        repos.push(state);
        *self = Self::Built { repos };
    }

    /// The inspection's maps from the per-repository results, or `NotBuilt` when it read none.
    pub(super) fn from_repos(repos: Vec<RepoAiMapState>) -> Self {
        if repos.is_empty() {
            Self::NotBuilt
        } else {
            Self::Built { repos }
        }
    }
}

/// The map state of one repository read by the inspection, from the files it read and how the
/// walk went ([`MapRead`]).
pub fn for_repo(
    stack: &RepoStack,
    files: &[(String, String)],
    read: MapRead<'_>,
) -> RepoAiMapState {
    match repo_map(stack, files, read) {
        None => RepoAiMapState::NotArmed {
            repo: read.repo.to_string(),
        },
        Some(map) => RepoAiMapState::Armed(Box::new(map)),
    }
}
