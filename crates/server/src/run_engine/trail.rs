//! The trail of one governed run: its numbered events, its line in the unit's history and its end.
//!
//! Every run that writes (development, PR-resolve, update-branch) reports through one
//! [`RunTrail`], so an event's number always follows the one before it and a failed or stopped
//! run ends the same way whichever kind it is.

use std::sync::atomic::{AtomicUsize, Ordering};

use super::GovernedRunKind;
use crate::run::{GateEvent, RunStatus, RunStore};
use crate::uow::UowStore;

/// How a run kind names itself on its trail.
struct Words {
    /// The `layer` of its own events.
    layer: &'static str,
    /// The kind of its entries in the unit's history.
    history: &'static str,
    /// What its history entry says before the reason when it fails.
    failed: &'static str,
}

fn words(kind: GovernedRunKind) -> Words {
    match kind {
        GovernedRunKind::Implement => Words {
            layer: "dev-implement",
            history: "dev_implement",
            failed: "Brownfield implement failed",
        },
        GovernedRunKind::PrResolve => Words {
            layer: "pr-resolve",
            history: "pr_resolve",
            failed: "Resolve PR feedback failed",
        },
        GovernedRunKind::UpdateBranch => Words {
            layer: "update-branch",
            history: "update_branch",
            failed: "Update branch failed",
        },
        GovernedRunKind::Investigation => Words {
            layer: "investigation",
            history: "note",
            failed: "Investigation run failed",
        },
    }
}

/// One run's trail. The stores are shared; the event counter is this run's own.
pub(crate) struct RunTrail {
    runs: RunStore,
    uow: UowStore,
    run_id: String,
    unit: String,
    words: Words,
    seq: AtomicUsize,
}

impl RunTrail {
    pub(crate) fn new(
        kind: GovernedRunKind,
        runs: &RunStore,
        uow: &UowStore,
        run_id: &str,
        unit: &str,
    ) -> Self {
        Self {
            runs: runs.clone(),
            uow: uow.clone(),
            run_id: run_id.to_string(),
            unit: unit.to_string(),
            words: words(kind),
            seq: AtomicUsize::new(0),
        }
    }

    pub(crate) fn runs(&self) -> &RunStore {
        &self.runs
    }

    pub(crate) fn uow(&self) -> &UowStore {
        &self.uow
    }

    /// The number of the run's next event, from 1.
    pub(crate) fn next_seq(&self) -> usize {
        self.seq.fetch_add(1, Ordering::SeqCst) + 1
    }

    /// An event of `layer`, naming the rule it is about when there is one.
    pub(crate) fn push(&self, layer: &str, verdict: &str, rule: Option<&str>, detail: String) {
        self.runs.push_event(
            &self.run_id,
            GateEvent {
                seq: self.next_seq(),
                layer: layer.to_string(),
                verdict: verdict.to_string(),
                rule: rule.map(str::to_string),
                detail,
                content_hash: None,
            },
        );
    }

    /// An event of the run itself.
    pub(crate) fn event(&self, verdict: &str, detail: String) {
        self.push(self.words.layer, verdict, None, detail);
    }

    /// An entry in the unit's history.
    pub(crate) fn history(&self, text: &str) {
        self.uow
            .append_history(&self.unit, self.words.history, text);
    }

    /// End the run as failed. A failure is a genuine `Failed` terminal state, never a silent
    /// AwaitingQa (LIFECYCLE-2).
    pub(crate) fn fail(&self, detail: String) {
        self.event("error", detail.clone());
        self.history(&format!("{}: {detail}", self.words.failed));
        self.runs.fail_with_reason(&self.run_id, detail);
    }

    /// End the run as finished: its work waits for the operator.
    pub(crate) fn finish(&self) {
        self.runs
            .set_status(&self.run_id, RunStatus::AwaitingQa, true);
    }

    /// Park the run on a question for a human. It is not done.
    pub(crate) fn park_for_review(&self) {
        self.runs
            .set_status(&self.run_id, RunStatus::AwaitingReview, false);
    }

    /// Whether the operator stopped the run (LIFECYCLE-1).
    pub(crate) fn is_cancelled(&self) -> bool {
        self.runs.is_cancelled(&self.run_id)
    }

    /// True when the operator stopped the run, which is then recorded: the caller must return
    /// without another git change. `RunStore::cancel` has already ended the run.
    pub(crate) fn stop_if_cancelled(&self, when: &str) -> bool {
        if !self.is_cancelled() {
            return false;
        }
        self.event(
            "info",
            format!("Run cancelled {when}; stopped before any git mutation."),
        );
        self.history(&format!("Cancelled {when}."));
        true
    }
}
