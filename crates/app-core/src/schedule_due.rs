//! When a scheduled inspection is due (#492): one pure function, [`due`], decides whether a
//! project's schedule is due now, and for which slot. A slot can start at most one paid run,
//! ever: a trigger that fires twice is a doubled bill, and one that never fires is a missed month.
//!
//! Pure: no clock, no file, no time zone. The caller passes the local wall-clock time `now`, the
//! project's [`ScheduleRecord`] (#491), its schedule history (#493) and the live facts
//! ([`DueFacts`]). The claim itself is the server's (`ScheduleHistoryStore::claim`): under an
//! exclusive file lock it re-reads the history and writes the claim only when the slot has no
//! line, so two checks that both found the slot due cannot both start it.
//!
//! # Slots are dates
//!
//! A monthly slot is the calendar month ([`MonthSlot`]), never an instant. Its slot time is the
//! record's day and local time in that month ([`slot_time`]). The decision compares local
//! wall-clock times only and never converts a zone, so a daylight saving change or a clock
//! correction can move `now` but cannot make a second slot: a month already in the history is
//! never due again, and neither is any month before the newest month in the history.
//!
//! # The order of the checks
//!
//! 1. The history has an unreadable line: refuse ([`DueRefused`]). The line may have been a
//!    claim, so deciding past it could start a second paid run. A torn line is not one, wherever
//!    it sits: a write cut off part way never returned, so no run started from it and it is no
//!    claim.
//! 2. The record is not well formed: refuse, as the schedule store does.
//! 3. Paused: not due, and nothing is missed.
//! 4. No monthly part (a release schedule, #498): not due.
//! 5. The pending slots: every month whose slot time has passed (at or before `now`), is after
//!    [`DueFacts::counting_from`] and is after the newest month in the history. None pending:
//!    the newest passed slot is already claimed, or it is not yet time. When the claimed
//!    month's own run stopped without finishing, that run is reported for resume instead of
//!    "already claimed" (round 1 ruling). A bare claim is not: its run may be starting in
//!    another process right now.
//! 6. Waiting: any re-inspection of the project is running or is a draft waiting for review,
//!    scheduled or started by hand. The slot comes due once that one is released, dismissed or
//!    skipped.
//! 7. Unfinished: a scheduled run of the project stopped without finishing. It is reported for
//!    resume, and nothing new starts.
//! 8. Due. One pending slot is due with trigger Monthly. Several pending slots (the machine was
//!    off for months) make one catch-up due, trigger Catch-up, for the newest; the older ones are
//!    returned to be recorded as Missed. The one catch-up reads every change since the last
//!    released inspection, so nothing is skipped (#271 Part F).

use std::fmt;
use std::path::PathBuf;

use chrono::{NaiveDate, NaiveDateTime};

use crate::inspection_schedule::{ScheduleRecord, UNREADABLE_SENTENCE};
use crate::schedule_history::{
    latest_line, Event, HistoryLine, HistoryTime, MonthSlot, Outcome, RunId, RunLiveness, Slot,
    Trigger,
};

/// The reason shown while an earlier re-inspection of the project is not released (#271).
pub const WAITING_SENTENCE: &str = "Waiting: an earlier re-inspection is not released yet.";

/// The reason on the claim line of a Monthly slot.
pub const MONTHLY_CLAIM_REASON: &str = "Claimed: the monthly slot came due.";

/// The reason on the claim line of a catch-up.
pub const CATCH_UP_CLAIM_REASON: &str = "Claimed as the one catch-up after missed months. It reads every change since the last released inspection.";

// ── Inputs ───────────────────────────────────────────────────────────────────────────────────

/// A line of the history file that did not read and is not torn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnreadableHistory {
    /// The project's history file, as the operator finds it.
    pub file: PathBuf,
    /// 1 based.
    pub line_number: usize,
}

/// The project's schedule history as the decision reads it.
#[derive(Debug, Clone)]
pub struct DueHistory<'a> {
    /// Every line that read, in file order.
    pub lines: &'a [HistoryLine],
    /// The first line that did not read and is not torn (#493's `ReadHistory::unreadable`). A
    /// torn line does not go here, wherever it sits: it is no claim.
    pub unreadable: Option<UnreadableHistory>,
}

/// The live facts the decision depends on. The caller gathers them; this module only judges
/// them.
#[derive(Clone, Copy)]
pub struct DueFacts<'a> {
    /// When the schedule was saved or last resumed, local time. Only slot times after it count,
    /// so a new schedule does not run for a slot that passed before it existed, and the months a
    /// schedule was paused are never recorded as missed.
    pub counting_from: NaiveDateTime,
    /// Any re-inspection of the project is running or is a draft waiting for review, whether
    /// scheduled or started by hand (the inspections table, #419).
    pub reinspection_unreleased: bool,
    /// Whether a run has a live process working on it (the run store's lock and heartbeat).
    pub run_liveness: &'a dyn Fn(&RunId) -> RunLiveness,
}

impl fmt::Debug for DueFacts<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DueFacts")
            .field("counting_from", &self.counting_from)
            .field("reinspection_unreleased", &self.reinspection_unreleased)
            .finish_non_exhaustive()
    }
}

// ── Outputs ──────────────────────────────────────────────────────────────────────────────────

/// The decision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    Due(Due),
    NotDue(NotDue),
}

/// A slot that is due. Pass every line of [`Due::lines`] to one `ScheduleHistoryStore::claim`
/// before any money is spent. The claim writes them all or none: if any slot among them already
/// has a line, the whole decision is refused, so a decision made beside another one (December
/// due, then the January catch-up with December missed) cannot start a second run. The order is
/// the Missed lines first, the claim last, and it matters even in one write: a crash can cut the
/// write, and what reaches the disk is its start. Cut after the Missed lines, the claim is torn
/// and no claim, and the next check finds the slot due again (as Monthly). With the claim first,
/// a cut could keep the claim and lose the missed months for good, because no month before the
/// newest in the history is ever due again. The claim refuses any other order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Due {
    /// The slot to claim.
    pub slot: MonthSlot,
    /// Monthly, or Catch-up when older slots were missed.
    pub trigger: Trigger,
    /// The older slots that passed unclaimed, oldest first: to be recorded as Missed, never run.
    pub missed: Vec<MonthSlot>,
}

impl Due {
    /// Every line to write, in the order to write them: [`Due::missed_lines`], then
    /// [`Due::claim_line`].
    pub fn lines(&self, at: HistoryTime) -> Vec<HistoryLine> {
        let mut lines = self.missed_lines(at);
        lines.push(self.claim_line(at));
        lines
    }

    /// The claim line for [`Due::slot`], at `at`.
    pub fn claim_line(&self, at: HistoryTime) -> HistoryLine {
        let reason = match self.trigger {
            Trigger::CatchUp => CATCH_UP_CLAIM_REASON,
            Trigger::Monthly | Trigger::Release => MONTHLY_CLAIM_REASON,
        };
        HistoryLine {
            slot: Slot::Month(self.slot),
            trigger: self.trigger,
            at,
            run_id: None,
            event: Event::Claimed,
            reason: reason.to_string(),
        }
    }

    /// One Missed line per missed slot, oldest first, at `at`. Each keeps its own trigger,
    /// Monthly, and names the catch-up that covers its changes.
    pub fn missed_lines(&self, at: HistoryTime) -> Vec<HistoryLine> {
        self.missed
            .iter()
            .map(|slot| HistoryLine {
                slot: Slot::Month(*slot),
                trigger: Trigger::Monthly,
                at,
                run_id: None,
                event: Event::Outcome(Outcome::Missed),
                reason: format!(
                    "Missed: this slot passed without a run. The catch-up for {} covers its changes.",
                    self.slot
                ),
            })
            .collect()
    }
}

/// Why the schedule is not due. Each has one sentence ([`NotDue::sentence`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotDue {
    /// The schedule is paused: nothing is due and nothing is recorded as missed.
    Paused,
    /// The schedule has no monthly part (after each release only, #498).
    NoMonthlySlot,
    /// The newest slot that has passed is already in the history, and its run is not stopped
    /// (or it has no run yet). `next` is the next slot time.
    AlreadyClaimed {
        slot: MonthSlot,
        next: Option<NaiveDateTime>,
    },
    /// An earlier re-inspection of the project is running or waiting for review.
    Waiting,
    /// A scheduled run of the project stopped without finishing; offer it for resume.
    Unfinished { slot: Slot, run_id: Option<RunId> },
    /// No slot has passed since the schedule began counting. `next` is the next slot time.
    NotYetTime { next: Option<NaiveDateTime> },
}

impl NotDue {
    /// The sentence shown to the operator, word for word.
    pub fn sentence(&self) -> String {
        match self {
            Self::Paused => "Not due: the schedule is paused.".to_string(),
            Self::NoMonthlySlot => {
                "Not due: this schedule runs after each release, and the release trigger is not available yet."
                    .to_string()
            }
            Self::AlreadyClaimed { slot, .. } => {
                format!("Not due: the {slot} slot is already claimed.")
            }
            Self::Waiting => WAITING_SENTENCE.to_string(),
            Self::Unfinished { slot, .. } => format!(
                "Not due: the scheduled run for {slot} did not finish. It is offered for resume."
            ),
            Self::NotYetTime { .. } => "Not due yet.".to_string(),
        }
    }

    /// The next slot time, when the reason has one ("Next:" in the Schedule panel, #500).
    pub fn next(&self) -> Option<NaiveDateTime> {
        match self {
            Self::AlreadyClaimed { next, .. } | Self::NotYetTime { next } => *next,
            Self::Paused | Self::NoMonthlySlot | Self::Waiting | Self::Unfinished { .. } => None,
        }
    }
}

/// Why nothing was decided. Nothing may be claimed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DueRefused {
    /// The history has an unreadable line (not a torn one); it may have been a claim.
    UnreadableHistory(UnreadableHistory),
    /// The schedule record breaks a rule a save enforces (#491). Treated as no schedule.
    ScheduleNotWellFormed,
}

impl DueRefused {
    /// The sentence shown to the operator, word for word.
    pub fn sentence(&self) -> String {
        match self {
            Self::UnreadableHistory(u) => format!(
                "Not decided: line {} of the schedule history {} cannot be read. It may have been a claim, so nothing is claimed for this project until that line is fixed.",
                u.line_number,
                u.file.display()
            ),
            Self::ScheduleNotWellFormed => UNREADABLE_SENTENCE.to_string(),
        }
    }
}

impl fmt::Display for DueRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.sentence())
    }
}

impl std::error::Error for DueRefused {}

// ── The decision ─────────────────────────────────────────────────────────────────────────────

/// Decide whether `schedule` is due at `now` (local wall-clock time). See the module docs for the
/// order of the checks.
pub fn due(
    now: NaiveDateTime,
    schedule: &ScheduleRecord,
    history: &DueHistory<'_>,
    facts: &DueFacts<'_>,
) -> Result<Decision, DueRefused> {
    if let Some(unreadable) = &history.unreadable {
        return Err(DueRefused::UnreadableHistory(unreadable.clone()));
    }
    if !schedule.is_well_formed() {
        return Err(DueRefused::ScheduleNotWellFormed);
    }
    if schedule.paused {
        return Ok(Decision::NotDue(NotDue::Paused));
    }
    if !schedule.kind.is_monthly() {
        return Ok(Decision::NotDue(NotDue::NoMonthlySlot));
    }
    let newest_recorded = newest_recorded_month(history.lines);
    let counts = |month: MonthSlot| {
        slot_time(schedule, month) > facts.counting_from
            && newest_recorded.is_none_or(|recorded| month > recorded)
    };
    let latest_passed = latest_passed_month(schedule, now);
    let pending = pending_months(latest_passed, counts);
    let Some((&newest, older)) = pending.split_last() else {
        let next = next_slot_time(schedule, now, counts);
        let claimed = newest_recorded
            .zip(latest_passed)
            .filter(|(recorded, passed)| recorded >= passed)
            .map(|(recorded, _)| recorded);
        let reason = match claimed {
            Some(slot) => stopped_run(history.lines, slot, facts.run_liveness)
                .unwrap_or(NotDue::AlreadyClaimed { slot, next }),
            None => NotDue::NotYetTime { next },
        };
        return Ok(Decision::NotDue(reason));
    };
    let states = slot_states(history.lines, facts.run_liveness);
    if facts.reinspection_unreleased || states.iter().any(|s| s.waiting) {
        return Ok(Decision::NotDue(NotDue::Waiting));
    }
    if let Some(unfinished) = states.into_iter().rev().find(|s| s.unfinished) {
        return Ok(Decision::NotDue(NotDue::Unfinished {
            slot: unfinished.slot.clone(),
            run_id: unfinished.run_id,
        }));
    }
    let trigger = if older.is_empty() {
        Trigger::Monthly
    } else {
        Trigger::CatchUp
    };
    Ok(Decision::Due(Due {
        slot: newest,
        trigger,
        missed: older.to_vec(),
    }))
}

/// The local time `month`'s slot comes due: the record's day and time in that month. The day is
/// 1 to 28 in a well formed record, so it exists in every month.
pub fn slot_time(schedule: &ScheduleRecord, month: MonthSlot) -> NaiveDateTime {
    NaiveDate::from_ymd_opt(
        i32::from(month.year()),
        u32::from(month.month()),
        schedule.day,
    )
    .and_then(|date| date.and_hms_opt(schedule.time.hour(), schedule.time.minute(), 0))
    // Only a record that is not well formed (a day above 28) lands here, and `due` refuses those
    // first. The latest instant keeps such a slot from ever counting as passed.
    .unwrap_or(NaiveDateTime::MAX)
}

/// The newest month whose slot time is at or before `now`: this month once its slot time came,
/// otherwise the month before. `None` only at the ends of the calendar `MonthSlot` can name.
fn latest_passed_month(schedule: &ScheduleRecord, now: NaiveDateTime) -> Option<MonthSlot> {
    let this_month = MonthSlot::of_date(now.date()).ok()?;
    if slot_time(schedule, this_month) <= now {
        Some(this_month)
    } else {
        previous_month(this_month)
    }
}

/// The months from `latest_passed` back that count, oldest first. Both rules `counts` applies
/// (after `counting_from`, after the newest recorded month) hold for a month only if they hold for
/// every later one, so the walk stops at the first month that does not count.
fn pending_months(
    latest_passed: Option<MonthSlot>,
    counts: impl Fn(MonthSlot) -> bool,
) -> Vec<MonthSlot> {
    let mut pending = Vec::new();
    let mut month = latest_passed;
    while let Some(m) = month.filter(|m| counts(*m)) {
        pending.push(m);
        month = previous_month(m);
    }
    pending.reverse();
    pending
}

/// The first slot time after `now` of a month that counts.
fn next_slot_time(
    schedule: &ScheduleRecord,
    now: NaiveDateTime,
    counts: impl Fn(MonthSlot) -> bool,
) -> Option<NaiveDateTime> {
    let mut month = MonthSlot::of_date(now.date()).ok();
    while let Some(m) = month {
        let at = slot_time(schedule, m);
        if at > now && counts(m) {
            return Some(at);
        }
        month = next_month(m);
    }
    None
}

/// The newest month any line of the history names.
fn newest_recorded_month(lines: &[HistoryLine]) -> Option<MonthSlot> {
    lines
        .iter()
        .filter_map(|line| match &line.slot {
            Slot::Month(month) => Some(*month),
            Slot::Release(_) => None,
        })
        .max()
}

fn previous_month(month: MonthSlot) -> Option<MonthSlot> {
    if month.month() == 1 {
        MonthSlot::new(month.year().checked_sub(1)?, 12).ok()
    } else {
        MonthSlot::new(month.year(), month.month() - 1).ok()
    }
}

fn next_month(month: MonthSlot) -> Option<MonthSlot> {
    if month.month() == 12 {
        MonthSlot::new(month.year().checked_add(1)?, 1).ok()
    } else {
        MonthSlot::new(month.year(), month.month() + 1).ok()
    }
}

/// Where one slot of the history stands, for the Waiting and Unfinished checks.
struct SlotStanding {
    slot: Slot,
    run_id: Option<RunId>,
    /// Its run is working or its draft is not released: a live claim or Running, Waiting for
    /// review or Signed off.
    waiting: bool,
    /// Its run stopped without finishing: a claim or Running with no live process, or an outcome
    /// that offers the run again (Interrupted, Failed, Stopped at the spend limit, Stalled,
    /// Paused). Not run and Missed have no run to resume, and every other outcome ended it.
    unfinished: bool,
}

/// One standing per slot of the history, in the order the slots first appear in the file.
fn slot_states(
    lines: &[HistoryLine],
    run_liveness: &dyn Fn(&RunId) -> RunLiveness,
) -> Vec<SlotStanding> {
    let mut slots: Vec<&Slot> = Vec::new();
    for line in lines {
        if !slots.contains(&&line.slot) {
            slots.push(&line.slot);
        }
    }
    slots
        .into_iter()
        .filter_map(|slot| standing(lines, slot, run_liveness))
        .collect()
}

/// Where `slot` stands, from its lines; `None` when it has none.
fn standing(
    lines: &[HistoryLine],
    slot: &Slot,
    run_liveness: &dyn Fn(&RunId) -> RunLiveness,
) -> Option<SlotStanding> {
    let latest = latest_line(lines, slot)?;
    let run_id = lines
        .iter()
        .rev()
        .filter(|l| l.slot == *slot)
        .find_map(|l| l.run_id.clone());
    let live = run_id
        .as_ref()
        .is_some_and(|id| run_liveness(id) == RunLiveness::Live);
    let (waiting, unfinished) = match latest.event {
        Event::Claimed | Event::Outcome(Outcome::Running) => (live, !live),
        Event::Outcome(o) => (
            matches!(o, Outcome::WaitingForReview | Outcome::SignedOff),
            matches!(
                o,
                Outcome::Interrupted
                    | Outcome::Failed
                    | Outcome::StoppedAtSpendLimit
                    | Outcome::Stalled
                    | Outcome::Paused
            ),
        ),
    };
    Some(SlotStanding {
        slot: slot.clone(),
        run_id,
        waiting,
        unfinished,
    })
}

/// The claimed month's run, when it stopped without finishing: offered for resume rather than
/// "already claimed" (the round 1 ruling on the PR's second question). A bare claim, whose latest
/// line is the claim itself, is left as claimed: its run may be starting in another process
/// right now, and nothing here can tell (the #499 note: resume re-checks under the lock).
fn stopped_run(
    lines: &[HistoryLine],
    month: MonthSlot,
    run_liveness: &dyn Fn(&RunId) -> RunLiveness,
) -> Option<NotDue> {
    let slot = Slot::Month(month);
    let standing = standing(lines, &slot, run_liveness)?;
    let bare_claim = latest_line(lines, &slot).is_some_and(|l| l.event == Event::Claimed);
    (standing.unfinished && !bare_claim).then_some(NotDue::Unfinished {
        slot,
        run_id: standing.run_id,
    })
}

#[cfg(test)]
#[path = "schedule_due_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "schedule_due_clock_tests.rs"]
mod clock_tests;

#[cfg(test)]
#[path = "schedule_due_held_tests.rs"]
mod held_tests;

#[cfg(test)]
#[path = "schedule_due_refusal_tests.rs"]
mod refusal_tests;

#[cfg(test)]
#[path = "schedule_due_sweep_tests.rs"]
mod sweep_tests;
