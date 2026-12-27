//! One more attempt for a part whose agent named a path outside its review room.
//!
//! Such a part is never counted as reviewed: the transport fails it (`cli_agent.rs`), and nothing
//! of it is used. Naming the path is often a slip (a file of the room given with a wrong folder in
//! front), so the part is run once more from the start, in a fresh room, before the run gives up
//! on it. The spend limit and the run's stops are asked before that attempt as before any part,
//! what the discarded attempt cost stays counted, and the record says that it was discarded and
//! why. A second attempt that ends the same way is a failed part.

use super::super::cli_agent::OUTSIDE_ROOM_PREFIX;
use super::super::{AgentRun, AgentStop};
use super::piece::{response_of, Shared};
use crate::ai_audit::{AttemptRecord, FailedPass, FailureClass, PassPermit};
use crate::stage_telemetry::Stage;

/// A first attempt that was thrown away.
#[derive(Debug)]
pub(super) struct Discarded {
    why: String,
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
    fn of(shared: &Shared<'_>, why: &str) -> Self {
        let mut record = AttemptRecord::new(&shared.options.backend, &shared.options.model);
        record.error_type = Some("discarded".to_string());
        record.message = camerata_llm::failure::scrub_message(
            &format!("this attempt was discarded: {why}"),
            camerata_llm::failure::MAX_RECORD_MESSAGE_CHARS,
        );
        Self {
            why: why.to_string(),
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
pub(super) async fn next<'a>(
    shared: &Shared<'a>,
    runs: &[AgentRun],
    permit: &mut Option<PassPermit<'a>>,
    projected: bool,
) -> Next {
    let Some(why) = left_the_room(runs) else {
        return Next::Keep;
    };
    let discarded = Discarded::of(shared, why);
    if let Some(m) = shared.meter {
        // Paid for nothing that is kept. The turns themselves are on the meter already.
        for usage in runs.iter().flat_map(|r| &r.usage) {
            m.record_wasted(Stage::Finder, &response_of(shared.options, usage));
        }
    }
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
