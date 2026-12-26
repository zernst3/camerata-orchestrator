//! From what the server knows of an inspection to the [`Run`] the screen shows.
//!
//! The one place that does it, for the strip and for the list of inspections, so both say the same
//! word for the same inspection.

use crate::inspection_history::{HistoryRow, HistoryState};

use super::{Completeness, Parts, Run};

/// What the server knows of one inspection.
#[derive(Clone, Debug, PartialEq)]
pub struct ServerRun {
    pub state: HistoryState,
    /// Whether it saved a report.
    pub has_report: bool,
    /// It is going and waits at its spend limit for a person.
    pub waits_at_limit: bool,
    pub parts: Parts,
    /// When it ended (RFC 3339). Empty while it is going.
    pub ended: String,
    /// What it cost, so far while it is going. `None` when nothing is recorded, which for a run that
    /// is going means that nothing was spent yet.
    pub cost_usd: Option<f64>,
    /// The limit it was started with. `None` is no limit.
    pub limit_usd: Option<f64>,
    /// `None` when it did not record it.
    pub files_not_read: Option<u64>,
    /// Why it failed, in the words of the server.
    pub reason: String,
    /// Whether this app can go on with it.
    pub can_resume: bool,
}

impl ServerRun {
    /// An inspection of which nothing else is known.
    pub fn new(state: HistoryState, has_report: bool) -> Self {
        Self {
            state,
            has_report,
            waits_at_limit: false,
            parts: Parts { done: 0, total: 0 },
            ended: String::new(),
            cost_usd: None,
            limit_usd: None,
            files_not_read: None,
            reason: String::new(),
            can_resume: false,
        }
    }

    /// What a row of the list says of its inspection. Enough for [`Run::word`].
    pub fn of_row(row: &HistoryRow) -> Self {
        Self::new(row.state, row.can_open)
    }
}

impl Run {
    /// The run of an inspection. One that failed in part saved a report all the same: its results
    /// are there and something is missing, so it is incomplete and not failed.
    pub fn from_server(told: ServerRun) -> Self {
        let finished = |completeness| Self::Finished {
            at: told.ended.clone(),
            cost_usd: told.cost_usd,
            completeness,
            files_not_read: told.files_not_read,
        };
        match told.state {
            HistoryState::Running if told.waits_at_limit => Self::Paused {
                parts: told.parts,
                spent_usd: told.cost_usd.unwrap_or_default(),
                limit_usd: told.limit_usd,
            },
            HistoryState::Running => Self::Running {
                parts: told.parts,
                spent_usd: told.cost_usd.unwrap_or_default(),
                limit_usd: told.limit_usd,
            },
            HistoryState::Stopped => Self::Stopped {
                parts: told.parts,
                cost_usd: told.cost_usd,
                can_resume: told.can_resume,
            },
            HistoryState::Failed if told.has_report => finished(Completeness::Incomplete {
                missing_parts: told.parts.total.saturating_sub(told.parts.done),
                total_parts: told.parts.total,
            }),
            HistoryState::Failed => Self::Failed {
                reason: told.reason,
                cost_usd: told.cost_usd,
            },
            HistoryState::Complete => finished(Completeness::Complete),
        }
    }

    /// The word for its state. The Status slot starts with it, except before a run has said how
    /// many parts it has ("Starting").
    pub fn word(&self) -> &'static str {
        match self {
            Self::NotRun => "Not run yet",
            Self::Running { .. } => "Running",
            Self::Paused { .. } => super::PAUSED,
            Self::Stopped { .. } => "Stopped",
            Self::Failed { .. } => "Failed",
            Self::Finished {
                completeness: Completeness::Complete,
                ..
            } => "Finished",
            Self::Finished { .. } => "Incomplete",
        }
    }
}
