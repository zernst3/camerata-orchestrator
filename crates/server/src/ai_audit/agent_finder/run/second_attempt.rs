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
//!    it anew. The second attempt replaces the first when it ended as a reviewed part, and also
//!    when more problems can be read of it than of the first: then with its own failures, so the
//!    part stays a failed part. Else, and when the run may not start it, the first one stands as
//!    the failed part it is. What could be read of either is sound, so the report keeps the one
//!    that found more. Only a second attempt that left its room never replaces the first.

use super::super::cli_agent::OUTSIDE_ROOM_PREFIX;
use super::super::{AgentRun, AgentStop, TurnUsage};
use super::piece::{response_of, Shared};
use crate::ai_audit::{AttemptRecord, FailedPass, FailureClass, PassPermit};
use crate::stage_telemetry::Stage;

/// Why the first attempt stands after all.
#[derive(Debug)]
pub(super) enum After {
    /// The second attempt did not end as a reviewed part either, and it named no more problems
    /// than the first one: why, and how many it had named.
    Failed(Unusable),
    /// The run may not start one: the cause.
    NotStarted(String),
}

impl After {
    /// Say in each failure of the first attempt what became of the second one. Why it did not
    /// count is told once, in the first of them.
    pub(super) fn add_to(&self, shared: &Shared<'_>, failures: &mut [FailedPass]) {
        for (i, failure) in failures.iter_mut().enumerate() {
            let reason = failure.reason.trim_end_matches('.');
            failure.reason = match self {
                After::Failed(Unusable { why, problems }) => {
                    // An error may come with line breaks.
                    let why = why.split_whitespace().collect::<Vec<_>>().join(" ");
                    let mut record =
                        AttemptRecord::new(&shared.options.backend, &shared.options.model);
                    record.error_type = Some("second_attempt".to_string());
                    record.second_try = true;
                    record.message = camerata_llm::failure::scrub_message(
                        &why,
                        camerata_llm::failure::MAX_RECORD_MESSAGE_CHARS,
                    );
                    failure.attempts.push(record);
                    let why = if i == 0 {
                        let had = had_named(*problems, "first");
                        let dot = if had.is_empty() { "" } else { "." };
                        format!(": {}{dot}{had}", why.trim_end_matches('.'))
                    } else {
                        String::new()
                    };
                    format!(
                        "{reason}. A second attempt from the start could not be used either{why}"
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

/// How many problems could be read of an attempt whose problems are not in the report, as a
/// sentence to add. Empty for none. `counts` says which attempt is in the report.
fn had_named(problems: usize, counts: &str) -> String {
    match problems {
        0 => String::new(),
        1 => format!(
            " It had named 1 problem that could be read, which counts only if the {counts} \
             attempt found it too."
        ),
        n => format!(
            " It had named {n} problems that could be read, which count only if the {counts} \
             attempt found them too."
        ),
    }
}

/// Judge the second attempt after a `first` one that [may stand](Discarded::may_stand):
/// `not_reviewed` says why its conversation is no reviewed part and how many problems can be read
/// of it. `None` when the second attempt replaces the first one, with whatever failures it has.
pub(super) fn outcome(
    shared: &Shared<'_>,
    first: &Discarded,
    second: &Result<Vec<AgentRun>, anyhow::Error>,
    not_reviewed: impl FnOnce(&[AgentRun]) -> Option<Unusable>,
) -> Option<After> {
    let runs = match second {
        Ok(runs) => runs,
        Err(e) => {
            if let Some(m) = shared.meter {
                m.record_failed(Stage::Finder, e);
            }
            return Some(After::Failed(Unusable {
                why: e.to_string(),
                problems: 0,
            }));
        }
    };
    let mut second = not_reviewed(runs)?;
    if left_the_room(runs).is_some() {
        // Nothing of an attempt that left its room is used, so its problems are not counted.
        second.problems = 0;
    } else if second.problems > first.problems {
        return None;
    }
    if let Some(run) = runs.iter().find(|r| !r.stop.is_finished()) {
        second.why = super::piece::stop_reason(&run.stop);
    }
    let usage: Vec<TurnUsage> = runs.iter().flat_map(|r| r.usage.iter().cloned()).collect();
    record_wasted(shared, &usage);
    Some(After::Failed(second))
}

/// A first attempt that was thrown away.
#[derive(Debug)]
pub(super) struct Discarded {
    why: String,
    /// Whether what could be read of it still counts when the second attempt brings nothing.
    pub may_stand: bool,
    /// How many problems could be read of an attempt that may stand.
    problems: usize,
    record: AttemptRecord,
}

/// An attempt that does not count as reviewed.
#[derive(Debug)]
pub(super) struct Unusable {
    pub why: String,
    /// How many problems can be read of it all the same.
    pub problems: usize,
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
    fn of(shared: &Shared<'_>, why: &str, readable: Option<usize>) -> Self {
        let mut record = AttemptRecord::new(&shared.options.backend, &shared.options.model);
        record.error_type = Some("discarded".to_string());
        record.message = camerata_llm::failure::scrub_message(
            &format!("this attempt was discarded: {why}"),
            camerata_llm::failure::MAX_RECORD_MESSAGE_CHARS,
        );
        Self {
            why: why.to_string(),
            may_stand: readable.is_some(),
            problems: readable.unwrap_or(0),
            record,
        }
    }

    /// The line for the run's record when the part was run again. `part` names the part.
    pub(super) fn note(&self, part: &str) -> String {
        let had = had_named(self.problems, "second");
        format!(
            "{part}: the first attempt at this part was discarded because {}. The part was \
             reviewed again from the start in a fresh room, and nothing of the first attempt is \
             in the findings.{had}",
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
    unusable: impl FnOnce(&[AgentRun]) -> Option<Unusable>,
) -> Next {
    let discarded = if let Some(why) = left_the_room(runs) {
        Discarded::of(shared, why, None)
    } else if runs.is_empty() || runs.iter().any(|r| !r.stop.is_finished()) {
        return Next::Keep;
    } else if let Some(u) = unusable(runs) {
        Discarded::of(shared, &u.why, Some(u.problems))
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
