//! The architecture review (#1675): the main paths that were followed over the map, the problems
//! on them and the paths that were not followed.
//!
//! An inspection holds `Option<ArchitectureReview>` with `#[serde(default)]`, for the same reason as
//! the map: `None` is "this inspection has no architecture review", never "nothing was wrong". It has
//! a version of its own, because it changes at other times than the map.

use std::collections::BTreeSet;
use std::fmt;

use serde::{Deserialize, Serialize};

use super::ids::{derived, id_type};
use super::{
    named, placed, CodeSpot, MapFault, NotFollowedReason, PartId, ServiceId, SystemMap, ID_VERSION,
    REVIEW_SCHEMA_VERSION,
};

id_type! {
    /// The id of a [`Flow`]: `flow-` and 16 hex digits. It holds within one inspection. A second
    /// inspection may name the same path in other words.
    FlowId
}

impl FlowId {
    /// The id of the path `name` of one service.
    pub fn derive(repository: &str, service: Option<&ServiceId>, name: &str) -> Self {
        let service = service.map_or("", ServiceId::as_str);
        FlowId(derived("flow", &[repository, service, name]))
    }
}

id_type! {
    /// A problem of the inspection, by the key of its row ([`crate::site_key::site_key`]). The
    /// problem has one entry in the report. This only points to it.
    ProblemId
}

impl ProblemId {
    /// The problem whose row has this site key.
    pub fn from_site_key(key: impl Into<String>) -> Self {
        ProblemId(key.into())
    }
}

/// What the review of the main paths gave. Make one with [`ArchitectureReview::new`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(remote = "Self")]
pub struct ArchitectureReview {
    /// [`REVIEW_SCHEMA_VERSION`] of the build that made the review.
    pub schema_version: u32,
    /// [`ID_VERSION`] of the map the steps point into.
    #[serde(default)]
    pub id_version: u32,
    /// The paths that were followed, the most important first.
    #[serde(default)]
    pub flows: Vec<Flow>,
    /// Every problem that the review found or met on a path, each once. A problem that is on no
    /// path is only here.
    #[serde(default)]
    pub problem_ids: Vec<ProblemId>,
    /// The paths that were not followed, or not to the end.
    #[serde(default)]
    pub not_followed: Vec<NotFollowed>,
    /// The review as it was saved, for one that this build cannot read whole.
    #[serde(skip)]
    pub(super) kept: Option<serde_json::Value>,
}

impl Default for ArchitectureReview {
    /// A review that followed nothing and says nothing about why.
    fn default() -> Self {
        ArchitectureReview {
            schema_version: REVIEW_SCHEMA_VERSION,
            id_version: ID_VERSION,
            flows: Vec::new(),
            problem_ids: Vec::new(),
            not_followed: Vec::new(),
            kept: None,
        }
    }
}

impl ArchitectureReview {
    /// The review of paths over `map`. Refused when a step is not in the map, when a place is
    /// outside its repository or when a name is empty.
    pub fn new(
        map: &SystemMap,
        flows: Vec<Flow>,
        problem_ids: Vec<ProblemId>,
        not_followed: Vec<NotFollowed>,
    ) -> Result<Self, MapFault> {
        let parts = map.parts_by_id();
        let services: BTreeSet<&ServiceId> = map.services.iter().map(|s| &s.id).collect();
        let in_map = |id: &Option<ServiceId>| match id {
            Some(id) if !services.contains(id) => Err(MapFault::NoSuchService(id.clone())),
            _ => Ok(()),
        };
        for flow in &flows {
            named(&flow.name)?;
            named(&flow.repository)?;
            in_map(&flow.service)?;
            for step in &flow.steps {
                if !parts.contains_key(&step.part) {
                    return Err(MapFault::NoSuchPart(step.part.clone()));
                }
                step.at.iter().try_for_each(placed)?;
            }
        }
        for path in &not_followed {
            named(&path.repository)?;
            path.name.iter().try_for_each(|n| named(n))?;
            in_map(&path.service)?;
        }
        Ok(ArchitectureReview {
            id_version: map.id_version,
            flows,
            problem_ids,
            not_followed,
            ..ArchitectureReview::default()
        })
    }

    /// Whether a newer build made this review, so this build may not know all it says.
    pub fn is_from_a_newer_build(&self) -> bool {
        self.schema_version > REVIEW_SCHEMA_VERSION
    }
}

/// One main path of the app, from start to end.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Flow {
    pub id: FlowId,
    /// Such as "Checkout".
    pub name: String,
    pub repository: String,
    /// The service the path starts in, in a repository with several.
    #[serde(default)]
    pub service: Option<ServiceId>,
    /// Why this is a main path, in one line.
    #[serde(default)]
    pub why: String,
    /// In the order they happen.
    pub steps: Vec<FlowStep>,
    /// Every problem on the path, each once, the ones of its steps included.
    #[serde(default)]
    pub problem_ids: Vec<ProblemId>,
}

/// One step of a path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlowStep {
    pub part: PartId,
    /// Where the step happens, in the repository of the part. `None`: the place of the part itself.
    #[serde(default)]
    pub at: Option<CodeSpot>,
    /// The problems of the path that are at this step.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub problem_ids: Vec<ProblemId>,
}

/// A path that was not followed, with the reason.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotFollowed {
    /// The name of the path. `None` when the review ended before it picked its paths.
    #[serde(default)]
    pub name: Option<String>,
    pub repository: String,
    #[serde(default)]
    pub service: Option<ServiceId>,
    pub reason: NotFollowedReason,
}
