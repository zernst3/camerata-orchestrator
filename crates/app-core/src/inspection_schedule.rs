//! The schedule record of an inspection project (#491): when the project is re-inspected, and
//! whether that is paused. Pure: no clock, no file, no key. The server's `schedules` store
//! persists one record per project; the Schedule panel (#500) and `camerata schedule` sit on it
//! later.
//!
//! # What the record holds, and what it never holds
//!
//! Exactly five fields: the run kind, the day of the month (1 to 28), the local time, the
//! release tag pattern (only for the release kinds) and the paused flag. It never holds a model,
//! a rule, a spend figure or a secret: models and rules come from the project settings at run
//! time, the spend limit is the "Scheduled inspection spend limit" row of Settings, Limits
//! (#673) and the API key stays in the keychain. `#[serde(deny_unknown_fields)]` makes the
//! record's keys a closed set, so a file carrying anything else does not load.
//!
//! # Validation
//!
//! [`validate_save`] and [`validate_resume`] are pure functions of the caller's input and a
//! facts value the caller gathers ([`SaveFacts`], [`KeyCheck`]). Each refusal is one
//! [`Refusal`] with its exact sentence. The checks run in a fixed order and the first failure
//! is returned: released inspection, run kind, day, spend limit, API key.
//!
//! # Next due time
//!
//! [`next_due`] builds the `monthly day D HH:MM` string the routine scheduler already parses
//! and reuses [`crate::schedule::next_fire`], so there is one monthly calendar in the code.

use std::fmt;

use chrono::NaiveDateTime;
use serde::{Deserialize, Serialize};

/// The lowest day of the month a schedule may name.
pub const FIRST_DAY: u32 = 1;
/// The highest day of the month a schedule may name. Days 29 to 31 do not exist in every month,
/// and the owner ruled (#491, 2026-12-05) that there is no "last day of the month" choice.
pub const LAST_DAY: u32 = 28;

/// Shown when the saved schedule file exists but cannot be read. The schedule is then treated
/// as no schedule, never as due.
pub const UNREADABLE_SENTENCE: &str =
    "The saved schedule could not be read. It is treated as no schedule. Set it again.";

/// When the project is re-inspected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunKind {
    /// Once a month, on the record's day at its local time.
    Monthly,
    /// After each release whose tag matches the pattern (#498). Refused until #498 lands.
    AfterEachRelease,
    /// Monthly and after each release. Refused until #498 lands.
    Both,
}

impl RunKind {
    /// Whether this kind fires on a release, and so needs the release trigger (#498).
    pub fn uses_release_trigger(self) -> bool {
        match self {
            RunKind::Monthly => false,
            RunKind::AfterEachRelease | RunKind::Both => true,
        }
    }

    /// Whether this kind fires monthly.
    pub fn is_monthly(self) -> bool {
        match self {
            RunKind::Monthly | RunKind::Both => true,
            RunKind::AfterEachRelease => false,
        }
    }
}

/// A local wall-clock time of day, hour 0 to 23 and minute 0 to 59. Stored as `"HH:MM"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalTime {
    hour: u32,
    minute: u32,
}

impl LocalTime {
    /// `None` when the hour is above 23 or the minute above 59.
    pub fn new(hour: u32, minute: u32) -> Option<Self> {
        (hour <= 23 && minute <= 59).then_some(Self { hour, minute })
    }

    /// Parse exactly `HH:MM` (two digits each). Anything else is `None`.
    pub fn parse(text: &str) -> Option<Self> {
        let (hour, minute) = text.split_once(':')?;
        Self::new(two_digits(hour)?, two_digits(minute)?)
    }

    pub fn hour(self) -> u32 {
        self.hour
    }

    pub fn minute(self) -> u32 {
        self.minute
    }
}

impl fmt::Display for LocalTime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:02}:{:02}", self.hour, self.minute)
    }
}

/// Exactly two ASCII digits as a number. `u32::from_str` alone would also take `+5` and `5`.
fn two_digits(text: &str) -> Option<u32> {
    if text.len() == 2 && text.bytes().all(|b| b.is_ascii_digit()) {
        text.parse().ok()
    } else {
        None
    }
}

impl Serialize for LocalTime {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for LocalTime {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        LocalTime::parse(&text)
            .ok_or_else(|| serde::de::Error::custom("time is not a valid HH:MM local time"))
    }
}

/// The one schedule of a project, as stored. Build it with [`validate_save`]; a record read
/// from disk is checked with [`ScheduleRecord::is_well_formed`] before it is used.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScheduleRecord {
    pub kind: RunKind,
    /// Day of the month, [`FIRST_DAY`] to [`LAST_DAY`].
    pub day: u32,
    /// Local time of day.
    pub time: LocalTime,
    /// Git tag pattern for the release kinds; always `None` for [`RunKind::Monthly`].
    pub release_tag_pattern: Option<String>,
    /// A paused schedule runs nothing, records nothing as missed and has no next due time.
    pub paused: bool,
}

impl ScheduleRecord {
    /// The record obeys every rule a save enforces on its shape: the day is in range, a monthly
    /// record has no tag pattern and a release record has a non-blank one. A stored record
    /// that is not well formed is treated as unreadable, never as due.
    pub fn is_well_formed(&self) -> bool {
        let pattern_ok = if self.kind.uses_release_trigger() {
            self.release_tag_pattern
                .as_deref()
                .is_some_and(|p| !p.trim().is_empty())
        } else {
            self.release_tag_pattern.is_none()
        };
        day_in_range(self.day) && pattern_ok
    }
}

/// What the operator asked for: the form's fields or the command line's flags.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduleInput {
    pub kind: RunKind,
    /// As typed. Anything outside [`FIRST_DAY`] to [`LAST_DAY`] is refused.
    pub day: u32,
    pub time: LocalTime,
    /// Only read for the release kinds.
    pub release_tag_pattern: Option<String>,
}

/// The result of the key check (#505's function): whether the scheduled run could read the API
/// key without anyone at the keyboard. Never the key itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyCheck {
    /// The key reader returned a key without a prompt.
    Pass,
    /// Reading the key would show a keychain prompt.
    PromptNeeded,
    /// No API key is stored.
    NoKeyStored,
    /// The key reader is not installed at its stable path.
    ReaderNotInstalled,
}

/// The live facts a save depends on. The caller gathers them; this module only judges them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SaveFacts {
    /// The project has a released inspection (its package exported; the #420 definition).
    pub has_released_inspection: bool,
    /// The "Scheduled inspection spend limit" of Settings, Limits is set (#673). It has no
    /// default, so an unset limit refuses.
    pub spend_limit_set: bool,
    pub key_check: KeyCheck,
}

/// Why a schedule was not saved or not resumed. Each has exactly one sentence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    NoReleasedInspection,
    ReleaseTriggerNotAvailable,
    DayOutOfRange,
    SpendLimitNotSet,
    KeyNeedsPrompt,
    NoKeyStored,
    KeyReaderNotInstalled,
}

impl Refusal {
    /// The sentence shown to the operator, word for word.
    pub fn sentence(self) -> &'static str {
        match self {
            Refusal::NoReleasedInspection => {
                "A schedule needs a released inspection first. Release this project's inspection, then set the schedule."
            }
            Refusal::ReleaseTriggerNotAvailable => {
                "Not saved: the release trigger is not available yet."
            }
            Refusal::DayOutOfRange => "Not saved: pick a day from 1 to 28.",
            Refusal::SpendLimitNotSet => "Not saved: set the scheduled inspection spend limit first.",
            Refusal::KeyNeedsPrompt => {
                "Not saved: Camerata cannot read its API key without a keychain prompt."
            }
            Refusal::NoKeyStored => "Not saved: no API key is stored.",
            // Provisional: the flow gives #505's row sentence for this case but no save
            // sentence. Raised on the #491 PR; the refusal itself is not in doubt.
            Refusal::KeyReaderNotInstalled => {
                "Not saved: the key reader is not installed at its stable path."
            }
        }
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.sentence())
    }
}

impl std::error::Error for Refusal {}

/// Judge a save. On success returns the record to store, not paused (the store keeps the
/// paused flag of a schedule it replaces). On refusal nothing may be written.
pub fn validate_save(input: &ScheduleInput, facts: &SaveFacts) -> Result<ScheduleRecord, Refusal> {
    if !facts.has_released_inspection {
        return Err(Refusal::NoReleasedInspection);
    }
    if input.kind.uses_release_trigger() {
        return Err(Refusal::ReleaseTriggerNotAvailable);
    }
    if !day_in_range(input.day) {
        return Err(Refusal::DayOutOfRange);
    }
    if !facts.spend_limit_set {
        return Err(Refusal::SpendLimitNotSet);
    }
    check_key(facts.key_check)?;
    Ok(ScheduleRecord {
        kind: input.kind,
        day: input.day,
        time: input.time,
        // Only the release kinds carry a pattern, and they are refused above until #498.
        release_tag_pattern: None,
        paused: false,
    })
}

fn day_in_range(day: u32) -> bool {
    (FIRST_DAY..=LAST_DAY).contains(&day)
}

/// Judge the API key check on its own: `Ok` only for [`KeyCheck::Pass`].
pub fn check_key(key_check: KeyCheck) -> Result<(), Refusal> {
    match key_check {
        KeyCheck::Pass => Ok(()),
        KeyCheck::PromptNeeded => Err(Refusal::KeyNeedsPrompt),
        KeyCheck::NoKeyStored => Err(Refusal::NoKeyStored),
        KeyCheck::ReaderNotInstalled => Err(Refusal::KeyReaderNotInstalled),
    }
}

/// Judge a resume of `record`: the same key check as a save. On success returns the record
/// with the paused flag cleared.
pub fn validate_resume(
    record: &ScheduleRecord,
    key_check: KeyCheck,
) -> Result<ScheduleRecord, Refusal> {
    check_key(key_check)?;
    Ok(ScheduleRecord {
        paused: false,
        ..record.clone()
    })
}

/// `record` with the paused flag set. Pausing needs no check: it stops spend, it never starts
/// it.
pub fn pause(record: &ScheduleRecord) -> ScheduleRecord {
    ScheduleRecord {
        paused: true,
        ..record.clone()
    }
}

/// The routine scheduler's string for the monthly part of `record`: `monthly day D HH:MM`.
pub fn monthly_schedule_string(record: &ScheduleRecord) -> String {
    format!("monthly day {} {}", record.day, record.time)
}

/// The next time this schedule is due strictly after `now` (local time). `None` when paused,
/// when the kind has no monthly part or when the record is not well formed.
pub fn next_due(record: &ScheduleRecord, now: NaiveDateTime) -> Option<NaiveDateTime> {
    if record.paused || !record.kind.is_monthly() || !record.is_well_formed() {
        return None;
    }
    crate::schedule::next_fire(&monthly_schedule_string(record), now)
}

#[cfg(test)]
#[path = "inspection_schedule_tests.rs"]
mod tests;
