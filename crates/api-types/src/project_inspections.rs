//! What `GET /api/projects/inspections` answers: for each project, how far its inspections have
//! come and how many repositories they covered. Counts only, for the cards of the Projects home;
//! the inspections themselves are listed by `GET /api/projects/:id/inspection-history`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The inspections of one project. Each field is the number of repositories of the newest
/// inspection of its kind, over every inspection of the project, or `None` when there is none.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectInspections {
    /// One that runs now.
    #[serde(default)]
    pub running: Option<usize>,
    /// One that is complete.
    #[serde(default)]
    pub complete: Option<usize>,
    /// One that is not complete and saved its findings, so it can be opened.
    #[serde(default)]
    pub in_part: Option<usize>,
    /// One that stopped before it saved any findings.
    #[serde(default)]
    pub not_finished: Option<usize>,
}

/// The answer: every project of the server by its id.
pub type InspectionsByProject = BTreeMap<String, ProjectInspections>;
