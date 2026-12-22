//! What the run status chip says (#1514, story S6 of #1178): where the inspection stands, on
//! every tab of the project. Pure: the screen passes what its run session holds.

/// Where a run stands, for a chip. `None` from [`run_status`] when there is nothing to say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunStatus {
    /// Running, with the parts done and in all once the server counted them.
    Running { parts: Option<(usize, usize)> },
    /// Paused before going over the approved amount: it waits for the operator.
    Paused,
    /// Contact was lost: the run may still be going, so this is never called a failure.
    LostContact,
    /// It failed, or could not be started.
    Failed,
}

/// What the run session knows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RunFacts {
    pub running: bool,
    /// Parts done and parts in all, as the progress line shows them.
    pub parts: Option<(usize, usize)>,
    /// The run stopped at its spend limit and the operator has not said "Stop here".
    pub paused: bool,
    pub lost_contact: bool,
    pub failed: bool,
}

/// The one thing the chip says. A run going comes first; a pause comes before a failure, because
/// an approval that could not start leaves the run paused.
#[must_use]
pub fn run_status(facts: RunFacts) -> Option<RunStatus> {
    if facts.running {
        Some(RunStatus::Running {
            parts: facts.parts.filter(|(_, total)| *total > 0),
        })
    } else if facts.paused {
        Some(RunStatus::Paused)
    } else if facts.lost_contact {
        Some(RunStatus::LostContact)
    } else if facts.failed {
        Some(RunStatus::Failed)
    } else {
        None
    }
}

impl RunStatus {
    #[must_use]
    pub fn label(self) -> String {
        match self {
            Self::Running {
                parts: Some((done, total)),
            } => {
                let noun = if total == 1 { "part" } else { "parts" };
                format!("Inspection running: {done} of {total} {noun}")
            }
            Self::Running { parts: None } => "Inspection running".to_string(),
            Self::Paused => "Paused at the spend limit".to_string(),
            Self::LostContact => "Lost contact with the inspection".to_string(),
            Self::Failed => "Inspection failed".to_string(),
        }
    }

    /// The `data-status` value the look and the tests read.
    #[must_use]
    pub fn slug(self) -> &'static str {
        match self {
            Self::Running { .. } => "running",
            Self::Paused => "paused",
            Self::LostContact => "lost-contact",
            Self::Failed => "failed",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn label(facts: RunFacts) -> Option<String> {
        run_status(facts).map(RunStatus::label)
    }

    #[test]
    fn nothing_is_said_when_no_run_is_going() {
        assert_eq!(run_status(RunFacts::default()), None);
        // Progress left behind by an ended run is not a run.
        let ended = RunFacts {
            parts: Some((40, 40)),
            ..RunFacts::default()
        };
        assert_eq!(run_status(ended), None);
    }

    #[test]
    fn a_running_inspection_says_its_parts_once_they_are_counted() {
        let running = |parts| RunFacts {
            running: true,
            parts,
            ..RunFacts::default()
        };
        let said = |parts| label(running(parts)).unwrap_or_default();
        assert_eq!(said(Some((12, 40))), "Inspection running: 12 of 40 parts");
        assert_eq!(said(Some((0, 1))), "Inspection running: 0 of 1 part");
        assert_eq!(said(Some((0, 0))), "Inspection running");
        assert_eq!(said(None), "Inspection running");
    }

    #[test]
    fn a_pause_a_failure_and_lost_contact_each_say_so() {
        let paused = RunFacts {
            paused: true,
            ..RunFacts::default()
        };
        let failed = RunFacts {
            failed: true,
            ..RunFacts::default()
        };
        assert_eq!(label(paused).as_deref(), Some("Paused at the spend limit"));
        assert_eq!(label(failed).as_deref(), Some("Inspection failed"));
        // The run may still be going and paying: never "failed".
        let lost = RunFacts {
            lost_contact: true,
            ..failed
        };
        assert_eq!(
            label(lost).as_deref(),
            Some("Lost contact with the inspection")
        );
    }

    #[test]
    fn a_run_going_comes_first_and_a_pause_before_a_failure() {
        let all = RunFacts {
            running: true,
            parts: Some((1, 2)),
            paused: true,
            lost_contact: true,
            failed: true,
        };
        assert_eq!(run_status(all).map(RunStatus::slug), Some("running"));
        let stopped = RunFacts {
            running: false,
            ..all
        };
        assert_eq!(run_status(stopped).map(RunStatus::slug), Some("paused"));
    }
}
