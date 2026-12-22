//! The highlight budget a checker reads a file within (#1023).
//!
//! The code viewer highlights a file within [`DEFAULT_BUDGET`] (250 ms) so opening a file never
//! waits. A checker that reads code tokens ([`crate::ai_app::patterns::code::CodeView`]) is not
//! interactive, so it reads within the budget its run was given, carried on
//! [`crate::arch_checker::RepoView`]:
//!
//! - **A batch inspection** reads within the project's **Batch highlight budget per file**
//!   (Settings, This project, Limits; default 5 seconds), read at the inspection start. The
//!   `camerata-check` binary, which has no project, reads within the same setting's default.
//! - **The write-time gate** keeps the viewer's 250 ms: it runs inside an agent's turn.
//!
//! A file past its budget is never read as clean: the rule that wanted it says so with a Not
//! assessed row whose reason names the budget ([`HighlightBudget::describe`]), so the coverage
//! statement can be checked against the run's own record of the budget it used.

use std::time::Duration;

use super::highlight::{HighlightClock, DEFAULT_BUDGET};

/// Which budget a run reads within: named in the reason of every file it could not read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BudgetKind {
    /// A batch inspection's setting, Batch highlight budget per file.
    Batch,
    /// The write-time gate's budget: the viewer's.
    WriteTimeGate,
}

/// How long a checker may spend highlighting one file, which budget that is, and the clock it is
/// measured on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HighlightBudget {
    per_file: Duration,
    kind: BudgetKind,
    clock: HighlightClock,
}

/// The setting's name as the Limits screen shows it.
pub const BATCH_SETTING_NAME: &str = "Batch highlight budget per file";

impl HighlightBudget {
    /// A batch inspection's budget: the value of its Batch highlight budget per file setting.
    pub fn batch(per_file: Duration) -> Self {
        Self {
            per_file,
            kind: BudgetKind::Batch,
            clock: HighlightClock::Wall,
        }
    }

    /// The write-time gate's budget: the viewer's [`DEFAULT_BUDGET`].
    pub fn write_time_gate() -> Self {
        Self {
            per_file: DEFAULT_BUDGET,
            kind: BudgetKind::WriteTimeGate,
            clock: HighlightClock::Wall,
        }
    }

    /// A batch budget of ten minutes, which no loaded machine reaches on a test's small files
    /// (#1009): for tests whose subject is what a rule reads, not the budget.
    pub fn unhurried() -> Self {
        Self::batch(Duration::from_secs(600))
    }

    /// The same budget measured on `clock` (tests charge a fixed time per step).
    pub fn with_clock(self, clock: HighlightClock) -> Self {
        Self { clock, ..self }
    }

    pub fn per_file(&self) -> Duration {
        self.per_file
    }

    pub fn kind(&self) -> BudgetKind {
        self.kind
    }

    pub fn clock(&self) -> HighlightClock {
        self.clock
    }

    /// The budget in a reason: "the Batch highlight budget per file (5 seconds)".
    pub fn describe(&self) -> String {
        let amount = amount(self.per_file);
        match self.kind {
            BudgetKind::Batch => format!("the {BATCH_SETTING_NAME} ({amount})"),
            BudgetKind::WriteTimeGate => {
                format!("the write-time gate's highlight budget ({amount})")
            }
        }
    }
}

/// "5 seconds", "1 second", or milliseconds for a budget that is not whole seconds.
fn amount(d: Duration) -> String {
    let ms = d.as_millis();
    match (ms % 1000, ms / 1000) {
        (0, 1) => "1 second".to_string(),
        (0, s) => format!("{s} seconds"),
        _ => format!("{ms} ms"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_budget_names_itself_in_plain_words() {
        assert_eq!(
            HighlightBudget::batch(Duration::from_secs(5)).describe(),
            "the Batch highlight budget per file (5 seconds)"
        );
        assert_eq!(
            HighlightBudget::batch(Duration::from_secs(1)).describe(),
            "the Batch highlight budget per file (1 second)"
        );
        assert_eq!(
            HighlightBudget::write_time_gate().describe(),
            "the write-time gate's highlight budget (250 ms)"
        );
    }

    #[test]
    fn the_gate_keeps_the_viewers_budget() {
        assert_eq!(
            HighlightBudget::write_time_gate().per_file(),
            DEFAULT_BUDGET
        );
        assert_eq!(DEFAULT_BUDGET, Duration::from_millis(250));
    }
}
