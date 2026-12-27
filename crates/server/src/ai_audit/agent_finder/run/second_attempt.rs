//! One more attempt, from the start and in a fresh room, for a part whose first attempt cannot be
//! used. A part gets exactly one, whatever the reason, so its cost stays bounded. The spend limit
//! and the run's stops are asked before it as before any part, and what both attempts cost is
//! counted. There are two reasons.
//!
//! 1. The agent named a path outside its review room. Such a part is never counted as reviewed: the
//!    transport fails it (`cli_agent.rs`), and nothing of it is used. Naming the path is often a
//!    slip (a file of the room given with a wrong folder in front). The record says that the
//!    attempt was discarded and why. When the second attempt brings nothing either, or may not
//!    start, the part is a failed part.
//! 2. The agent wrote an output file that cannot be read, and again after the one request to write
//!    it anew. The second attempt replaces the first when its own output can be read. Else, and
//!    when the run may not start it, the first one stands as the failed part it is: what could be
//!    read of it is sound, so none of its findings are lost.

use super::super::cli_agent::OUTSIDE_ROOM_PREFIX;
use super::super::{AgentRun, AgentStop, TurnUsage};
use super::piece::{response_of, Shared};
use crate::ai_audit::{AttemptRecord, FailedPass, FailureClass, PassPermit};
use crate::stage_telemetry::Stage;

/// Why the first attempt stands after all.
#[derive(Debug)]
pub(super) enum After {
    /// The second attempt brought no output that can be read either: why.
    Failed(String),
    /// The run may not start one: the cause.
    NotStarted(String),
}

impl After {
    /// Say in each failure of the first attempt what became of the second one.
    pub(super) fn add_to(&self, shared: &Shared<'_>, failures: &mut [FailedPass]) {
        for failure in failures {
            let reason = failure.reason.trim_end_matches('.');
            failure.reason = match self {
                After::Failed(why) => {
                    let mut record =
                        AttemptRecord::new(&shared.options.backend, &shared.options.model);
                    record.error_type = Some("second_attempt".to_string());
                    record.second_try = true;
                    record.message = camerata_llm::failure::scrub_message(
                        why,
                        camerata_llm::failure::MAX_RECORD_MESSAGE_CHARS,
                    );
                    failure.attempts.push(record);
                    format!(
                        "{reason}. A second attempt from the start could not be used either: {why}"
                    )
                }
                After::NotStarted(cause) => {
                    format!("{reason}. No second attempt was started: {cause}")
                }
            };
        }
    }
}

/// Record turns that brought nothing that is kept. They are on the meter as spent already.
fn record_wasted(shared: &Shared<'_>, usage: &[TurnUsage]) {
    let Some(m) = shared.meter else { return };
    for usage in usage {
        m.record_wasted(Stage::Finder, &response_of(shared.options, usage));
    }
}

/// Judge the second attempt after a first one that [may stand](Discarded::may_stand):
/// `unusable` says why its output cannot be read. `None` when it replaces the first one.
pub(super) fn outcome(
    shared: &Shared<'_>,
    second: &Result<Vec<AgentRun>, anyhow::Error>,
    unusable: impl FnOnce(&[AgentRun]) -> Option<String>,
) -> Option<After> {
    let runs = match second {
        Ok(runs) => runs,
        Err(e) => {
            if let Some(m) = shared.meter {
                m.record_failed(Stage::Finder, e);
            }
            return Some(After::Failed(e.to_string()));
        }
    };
    let why = match runs.iter().find(|r| !r.stop.is_finished()) {
        Some(run) => super::piece::stop_reason(&run.stop),
        None => unusable(runs)?,
    };
    let usage: Vec<TurnUsage> = runs.iter().flat_map(|r| r.usage.iter().cloned()).collect();
    record_wasted(shared, &usage);
    Some(After::Failed(why))
}

/// A first attempt that was thrown away.
#[derive(Debug)]
pub(super) struct Discarded {
    why: String,
    /// Whether what could be read of it still counts when the second attempt brings nothing.
    pub may_stand: bool,
    record: AttemptRecord,
}

/// Why no second attempt was started.
#[derive(Debug)]
pub(super) struct Refused {
    pub class: FailureClass,
    /// Why, as the start of a sentence.
    pub cause: String,
    /// True when the operator stopped the run, false when its meter refused the part.
    pub by_operator: bool,
}

/// What to do after the first attempt at a part.
#[derive(Debug)]
pub(super) enum Next {
    /// The attempt stands, whatever it ended with.
    Keep,
    /// Run the part again from the start, in a fresh room.
    Again(Discarded),
    /// The attempt is discarded and the run may not start another one.
    Stopped(Discarded, Refused),
}

impl Discarded {
    fn of(shared: &Shared<'_>, why: &str, may_stand: bool) -> Self {
        let mut record = AttemptRecord::new(&shared.options.backend, &shared.options.model);
        record.error_type = Some("discarded".to_string());
        record.message = camerata_llm::failure::scrub_message(
            &format!("this attempt was discarded: {why}"),
            camerata_llm::failure::MAX_RECORD_MESSAGE_CHARS,
        );
        Self {
            why: why.to_string(),
            may_stand,
            record,
        }
    }

    /// The line for the run's record when the part was run again. `part` names the part.
    pub(super) fn note(&self, part: &str) -> String {
        format!(
            "{part}: the first attempt at this part was discarded because {}. The part was \
             reviewed again from the start in a fresh room, and nothing of the first attempt is \
             in the findings.",
            self.why
        )
    }

    /// Say in each failure of the part that an attempt went before it and was discarded.
    pub(super) fn add_to(&self, failures: &mut [FailedPass]) {
        for failure in failures {
            failure.attempts.insert(0, self.record.clone());
            failure.reason = format!(
                "{}. The first attempt at this part was discarded because {}",
                failure.reason.trim_end_matches('.'),
                self.why
            );
        }
    }
}

impl Refused {
    /// The reason of the part that was not run again.
    pub(super) fn reason(&self) -> String {
        format!(
            "NOT RUN: {} before this part was reviewed a second time. This inspection is \
             incomplete.",
            self.cause
        )
    }
}

/// Why the conversation is discarded: one of its steps named a path outside the room.
fn left_the_room(runs: &[AgentRun]) -> Option<&str> {
    runs.iter().find_map(|r| match &r.stop {
        AgentStop::Failed(why) if why.starts_with(OUTSIDE_ROOM_PREFIX) => Some(why.as_str()),
        _ => None,
    })
}

/// Judge the first attempt at a part, and ask the run for a second one when it needs it. `permit`
/// is the one the first attempt ran under; the second gets its own, so the limit sees what the
/// first one cost. `projected` also asks the projection of the run's cost, as before a piece.
/// `unusable` says why an attempt that ended well left output that cannot be read.
pub(super) async fn next<'a>(
    shared: &Shared<'a>,
    runs: &[AgentRun],
    permit: &mut Option<PassPermit<'a>>,
    projected: bool,
    unusable: impl FnOnce(&[AgentRun]) -> Option<String>,
) -> Next {
    let discarded = if let Some(why) = left_the_room(runs) {
        Discarded::of(shared, why, false)
    } else if runs.is_empty() || runs.iter().any(|r| !r.stop.is_finished()) {
        return Next::Keep;
    } else if let Some(why) = unusable(runs) {
        Discarded::of(shared, &why, true)
    } else {
        return Next::Keep;
    };
    let usage: Vec<TurnUsage> = runs.iter().flat_map(|r| r.usage.iter().cloned()).collect();
    record_wasted(shared, &usage);
    drop(permit.take());
    // The command line transport does not go through the run's model seam, so the operator's stop
    // is asked here.
    if let Some(control) = crate::operator_stop::current_run_control() {
        if control.refuses_sends() {
            return Next::Stopped(
                discarded,
                Refused {
                    class: FailureClass::OutageStop,
                    cause: control.refusal().to_string(),
                    by_operator: control.is_stopped(),
                },
            );
        }
    }
    let Some(m) = shared.meter else {
        return Next::Again(discarded);
    };
    let admitted = if projected && m.projection_stops_piece() {
        None
    } else {
        m.admit().await.ok()
    };
    if let Some(admitted) = admitted {
        *permit = Some(admitted);
        return Next::Again(discarded);
    }
    let refused = if m.outage_stopped() {
        Refused {
            class: FailureClass::OutageStop,
            cause: format!("the run stopped because {}", m.stop_phrase()),
            by_operator: false,
        }
    } else {
        Refused {
            class: FailureClass::SpendLimit,
            cause: m.stop_cause().to_string(),
            by_operator: false,
        }
    };
    Next::Stopped(discarded, refused)
}
