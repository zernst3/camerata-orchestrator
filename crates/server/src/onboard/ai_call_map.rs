//! The AI call map in the saved inspection (#1132).
//!
//! Every inspection builds the AI call map of each repository it reads
//! ([`camerata_checks::model_calls::model_call_inventory`], deterministic, no model) and saves it
//! on the report as [`ScanReport::ai_call_map`](super::ScanReport::ai_call_map).
//!
//! ```json
//! "ai_call_map": { "status": "built", "repos": [
//!   { "repo": "acme/shop", "status": "armed", "map": { ..., "coverage": { ... } } },
//!   { "repo": "acme/docs", "status": "not_armed" } ] }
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
//!   not read. An armed map with no call site is still not a statement that no model is called:
//!   read the coverage.

use camerata_checks::ai_app::inventory::AiInventory;
use camerata_checks::arch_checker::RepoView;
use camerata_checks::model_calls::{model_call_inventory, AiAppDomain};
use serde::{Deserialize, Serialize};

use super::RepoStack;

/// The `AI app` framework label stack detection sets when it finds AI use (#370).
const AI_APP_FRAMEWORK: &str = "AI app";

/// The AI call maps of one inspection.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum AiCallMap {
    /// The map was not built: a report saved before it existed, or a run that read no
    /// repository. The default, so an older saved inspection reads as this, never as "no calls".
    #[default]
    NotBuilt,
    /// The maps of the repositories the inspection read, in scan order.
    Built { repos: Vec<RepoAiMap> },
}

/// One repository's map state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RepoAiMap {
    /// `owner/repo`, as the inspection names it.
    pub repo: String,
    #[serde(flatten)]
    pub state: RepoAiMapState,
}

/// What the inspection found for one repository.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum RepoAiMapState {
    /// Stack detection found no AI use, so the `ai-app` domain is not armed and no map was built.
    NotArmed,
    /// The map and what it does not read.
    Armed { map: Box<AiInventory> },
}

impl AiCallMap {
    /// The map state of `repo`, when the inspection built maps and read that repository.
    pub fn repo(&self, repo: &str) -> Option<&RepoAiMapState> {
        match self {
            Self::NotBuilt => None,
            Self::Built { repos } => repos.iter().find(|r| r.repo == repo).map(|r| &r.state),
        }
    }

    /// The inspection's maps from the per-repository results, or `NotBuilt` when it read none.
    pub(super) fn from_repos(repos: Vec<RepoAiMap>) -> Self {
        if repos.is_empty() {
            Self::NotBuilt
        } else {
            Self::Built { repos }
        }
    }
}

/// Whether stack detection armed the `ai-app` domain on this repository.
fn domain_of(stack: &RepoStack) -> AiAppDomain {
    if stack.frameworks.iter().any(|f| f == AI_APP_FRAMEWORK) {
        AiAppDomain::Armed
    } else {
        AiAppDomain::NotArmed
    }
}

/// The map state of one repository read by the inspection. `walk_skipped` is the count of files
/// the walk named and did not read; `highlight_budget` is the run's Batch highlight budget per file.
pub(super) fn for_repo(
    spec: &str,
    files: &[(String, String)],
    stack: &RepoStack,
    walk_skipped: usize,
    highlight_budget: camerata_checks::extract::highlight_budget::HighlightBudget,
) -> RepoAiMap {
    let repo = RepoView {
        spec,
        files,
        highlight_budget,
    };
    let state = match model_call_inventory(&repo, domain_of(stack)) {
        None => RepoAiMapState::NotArmed,
        Some(inv) => RepoAiMapState::Armed {
            map: Box::new(inv.with_walk_skipped(walk_skipped).map),
        },
    };
    RepoAiMap {
        repo: spec.to_string(),
        state,
    }
}
