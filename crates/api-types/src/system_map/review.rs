//! The architecture review (#1675): the main paths that were followed over the map, the problems
//! on them and the paths that were not followed.
//!
//! An inspection holds `Option<ArchitectureReview>` with `#[serde(default)]`, for the same reason as
//! the map: `None` is "this inspection has no architecture review", never "nothing was wrong".

use serde::{Deserialize, Serialize};
use std::fmt;

use super::{derived, id_type, CodeSpot, NotFollowedReason, PartId, ServiceId};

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

/// What the review of the main paths gave.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchitectureReview {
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
