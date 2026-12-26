//! What the Projects screen says of a project's inspections.
//!
//! A project holds no repository and nothing onboarded until its onboarding is completed, while
//! its inspections are kept by the server from the first run on. So the card reads both: with an
//! inspection it says so, and counts the repositories that inspection covered.
//!
//! Pure: the words and the count, from the page of inspections the server answers.

use crate::inspection_history::HistoryPage;

/// The badge while the server has not answered yet.
pub const READING: &str = "looking for inspections";

/// The badge when the inspections could not be read: the card does not claim there are none.
pub const UNREADABLE: &str = "inspections could not be read";

/// The badge of a project with no inspection and nothing onboarded.
pub const NOT_ONBOARDED: &str = "not yet onboarded";

/// How far a project's inspections have come, best first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InspectionStand {
    /// One is running now.
    Running,
    /// At least one is complete.
    Complete,
    /// None is complete, and at least one saved findings.
    InPart,
    /// Every one stopped before it saved any findings.
    NotFinished,
}

impl InspectionStand {
    /// Where the inspections of `page` stand; `None` when the project has none.
    pub fn of(page: &HistoryPage) -> Option<Self> {
        if page.counts.running > 0 {
            Some(Self::Running)
        } else if page.counts.complete > 0 {
            Some(Self::Complete)
        } else if page.rows.iter().any(|r| r.can_open) {
            Some(Self::InPart)
        } else if page.total > 0 {
            Some(Self::NotFinished)
        } else {
            None
        }
    }

    /// The words of the badge on the project's card.
    pub fn badge(self) -> &'static str {
        match self {
            Self::Running => "inspection running",
            Self::Complete => "inspected",
            Self::InPart => "inspected in part",
            Self::NotFinished => "inspection not finished",
        }
    }

    /// Whether there are findings to go back to.
    pub fn has_findings(self) -> bool {
        matches!(self, Self::Complete | Self::InPart)
    }
}

/// How many repositories the card counts: the project's own, or while it holds none, the ones
/// its inspections covered.
pub fn repo_count(project_repos: usize, page: Option<&HistoryPage>) -> usize {
    match page {
        Some(page) if project_repos == 0 => page.repos.len(),
        _ => project_repos,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(json: serde_json::Value) -> HistoryPage {
        serde_json::from_value(json).unwrap()
    }

    fn row(state: &str, can_open: bool) -> serde_json::Value {
        serde_json::json!({ "id": "i", "state": state, "can_open": can_open })
    }

    #[test]
    fn a_finished_inspection_is_named_on_the_card() {
        let one = page(serde_json::json!({
            "total": 2, "counts": { "complete": 1, "stopped": 1 },
            "repos": ["acme/api", "acme/web"],
            "rows": [row("stopped", false), row("complete", true)]
        }));
        let stand = InspectionStand::of(&one).unwrap();
        assert_eq!(stand, InspectionStand::Complete);
        assert_eq!(stand.badge(), "inspected");
        assert!(stand.has_findings());
    }

    #[test]
    fn an_inspection_that_is_not_complete_is_not_called_inspected() {
        let failed = page(serde_json::json!({
            "total": 1, "counts": { "failed": 1 }, "rows": [row("failed", true)]
        }));
        assert_eq!(
            InspectionStand::of(&failed).unwrap().badge(),
            "inspected in part"
        );
        let cut = page(serde_json::json!({
            "total": 1, "counts": { "stopped": 1 }, "rows": [row("stopped", false)]
        }));
        let stand = InspectionStand::of(&cut).unwrap();
        assert_eq!(stand.badge(), "inspection not finished");
        assert!(!stand.has_findings());
        let running = page(serde_json::json!({
            "total": 2, "counts": { "running": 1, "complete": 1 },
            "rows": [row("running", false), row("complete", true)]
        }));
        assert_eq!(
            InspectionStand::of(&running).unwrap().badge(),
            "inspection running"
        );
    }

    #[test]
    fn a_project_without_an_inspection_has_no_stand() {
        assert_eq!(InspectionStand::of(&HistoryPage::default()), None);
    }

    #[test]
    fn the_inspected_repositories_count_until_the_project_holds_its_own() {
        let inspected = page(serde_json::json!({
            "total": 1, "counts": { "complete": 1 },
            "repos": ["acme/api", "acme/web", "acme/docs"], "rows": [row("complete", true)]
        }));
        assert_eq!(repo_count(0, Some(&inspected)), 3);
        assert_eq!(repo_count(2, Some(&inspected)), 2);
        assert_eq!(repo_count(0, None), 0);
    }
}
