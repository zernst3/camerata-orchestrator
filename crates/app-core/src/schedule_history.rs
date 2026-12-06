//! Schedule history (#493): every scheduled slot ends with exactly one recorded outcome, kept for
//! the operator only, so a silent month looks different from a quiet one.
//!
//! Pure types and decisions; the server keeps the file (`camerata_server::schedule_history`):
//! one append-only JSON lines file per project, one [`HistoryLine`] per line, never part of any
//! client file.
//!
//! # The model
//!
//! - A [`Slot`] is one occurrence of a schedule: a calendar month (`2026-11`) for a monthly
//!   schedule, or a release tag (`v1.4.0`) for a release schedule. #492 reuses it for the due
//!   decision and the claim.
//! - A [`Trigger`] says why the slot came due: Monthly, Release or Catch-up. There is no "run now":
//!   the owner's "now" is the attended Re-inspect button (#271 judgment call 11).
//! - Each line records one [`Event`] of a slot: the claim, or an [`Outcome`]. A slot's outcome is
//!   its latest line ([`latest_line`]). Every line also carries the time, the run id once a run
//!   exists and one plain reason sentence.
//!
//! # The state machine
//!
//! [`transition`] says which event may follow which. A slot starts [`SlotState::Unclaimed`]; the
//! claim or a Missed record is the only way out of it. From the claim every path reaches exactly
//! one outcome that closes the slot ([`Outcome::closes_the_slot`]): Released, Nothing changed,
//! Skipped or Dismissed. Nothing may follow such an outcome. An outcome that ends the run but
//! needs the owner (Not run, Failed, Stopped at the spend limit, Stalled, Paused, Interrupted) may
//! be followed by a new run (Running) or by Skipped; Missed may be followed by Dismissed; Signed
//! off may be signed off again after a row changed (#501). The table is in [`transition`]'s body
//! and in `docs/TECHNICAL.md` section 6w.
//!
//! # The interrupted rule
//!
//! A slot whose latest line is the claim or Running, and whose run is not live, was cut off: the
//! check or the run's process ended before an outcome was written. [`check_claim`] then returns
//! the Interrupted line to append, which offers the run for resume. It never starts a run: a slot
//! can start at most one paid run on its own, and only an attended click starts another.

use std::fmt;

use chrono::{DateTime, NaiveDate, SecondsFormat, TimeZone, Utc};
use serde::{Deserialize, Serialize};

// ── Slot ─────────────────────────────────────────────────────────────────────────────────────

/// Why a slot, a release tag or a run id was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlotError {
    /// Not a calendar month written `YYYY-MM` (four digit year, month 01 to 12).
    NotAMonth(String),
    /// Not a usable release tag: it is empty, it is longer than [`ReleaseTag::MAX_LEN`] bytes or
    /// it holds a space or a control character.
    NotATag(String),
    /// An empty run id.
    EmptyRunId,
}

impl fmt::Display for SlotError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAMonth(s) => write!(f, "{s:?} is not a month written YYYY-MM"),
            Self::NotATag(s) => write!(f, "{s:?} is not a release tag"),
            Self::EmptyRunId => f.write_str("a run id cannot be empty"),
        }
    }
}

impl std::error::Error for SlotError {}

/// A calendar month, the slot of a monthly schedule. Written `YYYY-MM`. A slot is named by its
/// date, never its instant, so a clock change cannot make a second slot (#492).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct MonthSlot {
    year: u16,
    month: u8,
}

impl MonthSlot {
    /// The month `month` (1 to 12) of `year` (1000 to 9999, so it is always four digits).
    pub fn new(year: u16, month: u8) -> Result<Self, SlotError> {
        if (1000..=9999).contains(&year) && (1..=12).contains(&month) {
            Ok(Self { year, month })
        } else {
            Err(SlotError::NotAMonth(format!("{year}-{month}")))
        }
    }

    /// Parse exactly `YYYY-MM`: four digits, a dash, two digits, nothing else.
    pub fn parse(text: &str) -> Result<Self, SlotError> {
        let refused = || SlotError::NotAMonth(text.to_string());
        let bytes = text.as_bytes();
        let digits = |range: std::ops::Range<usize>| bytes[range].iter().all(u8::is_ascii_digit);
        if bytes.len() != 7 || bytes[4] != b'-' || !digits(0..4) || !digits(5..7) {
            return Err(refused());
        }
        let year = text[0..4].parse::<u16>().map_err(|_| refused())?;
        let month = text[5..7].parse::<u8>().map_err(|_| refused())?;
        Self::new(year, month).map_err(|_| refused())
    }

    /// The month of `date`.
    pub fn of_date(date: NaiveDate) -> Result<Self, SlotError> {
        use chrono::Datelike;
        let year = u16::try_from(date.year())
            .map_err(|_| SlotError::NotAMonth(date.format("%Y-%m").to_string()))?;
        let month = u8::try_from(date.month())
            .map_err(|_| SlotError::NotAMonth(date.format("%Y-%m").to_string()))?;
        Self::new(year, month)
    }

    pub fn year(self) -> u16 {
        self.year
    }

    pub fn month(self) -> u8 {
        self.month
    }
}

impl fmt::Display for MonthSlot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}", self.year, self.month)
    }
}

impl TryFrom<String> for MonthSlot {
    type Error = SlotError;
    fn try_from(text: String) -> Result<Self, Self::Error> {
        Self::parse(&text)
    }
}

impl From<MonthSlot> for String {
    fn from(slot: MonthSlot) -> Self {
        slot.to_string()
    }
}

/// A release tag, the slot of a release schedule (#498): a git tag name as it was read.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ReleaseTag(String);

impl ReleaseTag {
    /// The longest tag kept, in bytes. Git allows longer names; a slot name this long is a
    /// mistake, and the limit keeps one history line short.
    pub const MAX_LEN: usize = 255;

    /// A tag: not empty, at most [`Self::MAX_LEN`] bytes, no whitespace and no control
    /// character (git refuses both in a tag name, so such a value was not read from git).
    pub fn new(tag: impl Into<String>) -> Result<Self, SlotError> {
        let tag = tag.into();
        let usable = !tag.is_empty()
            && tag.len() <= Self::MAX_LEN
            && !tag.chars().any(|c| c.is_whitespace() || c.is_control());
        if usable {
            Ok(Self(tag))
        } else {
            Err(SlotError::NotATag(tag))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ReleaseTag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl TryFrom<String> for ReleaseTag {
    type Error = SlotError;
    fn try_from(text: String) -> Result<Self, Self::Error> {
        Self::new(text)
    }
}

impl From<ReleaseTag> for String {
    fn from(tag: ReleaseTag) -> Self {
        tag.0
    }
}

/// One occurrence of a schedule. On disk `{"month":"2026-11"}` or `{"release":"v1.4.0"}`: the
/// kind is named, so a tag that looks like a month is never read as one.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Slot {
    Month(MonthSlot),
    Release(ReleaseTag),
}

impl fmt::Display for Slot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Month(m) => m.fmt(f),
            Self::Release(t) => t.fmt(f),
        }
    }
}

// ── Trigger ──────────────────────────────────────────────────────────────────────────────────

/// Why a slot came due. No "run now" (#271, the reconciliation of #493).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Trigger {
    /// The monthly day and time passed.
    Monthly,
    /// A new release tag matched the pattern (#498).
    Release,
    /// The one run after missed slots (#492).
    CatchUp,
}

impl Trigger {
    /// Every trigger, in display order.
    pub const ALL: [Self; 3] = [Self::Monthly, Self::Release, Self::CatchUp];

    /// The label the operator reads.
    pub fn label(self) -> &'static str {
        match self {
            Self::Monthly => "Monthly",
            Self::Release => "Release",
            Self::CatchUp => "Catch-up",
        }
    }
}

// ── Outcome ──────────────────────────────────────────────────────────────────────────────────

/// What became of a slot, as the flow on #271 names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// The slot's run is working.
    Running,
    /// The run completed and is a draft waiting for the owner's review (#501).
    WaitingForReview,
    /// The owner signed the draft off; the package is not released yet (#503).
    SignedOff,
    /// The package was released through the normal export (#503).
    Released,
    /// Nothing changed since the last released inspection: the clean stop, no spend (#420).
    NothingChanged,
    /// The slot was refused before a run started; the reason says why. The owner may run it
    /// again or skip it (#496, #502).
    NotRun,
    /// The unattended run stopped on a question it may not wait on (#497).
    Paused,
    /// The run did not complete: a failed part or a provider outage (#504).
    Failed,
    /// The run stopped at the spend limit (#496).
    StoppedAtSpendLimit,
    /// The run stopped making progress (#497).
    Stalled,
    /// The claim or the run was cut off before an outcome was written ([`check_claim`]).
    Interrupted,
    /// The slot passed with no check (#505). The owner dismisses it with a reason (#502).
    Missed,
    /// The owner skipped the slot, with a reason (#504).
    Skipped,
    /// The owner dismissed the draft (#502).
    Dismissed,
}

impl Outcome {
    /// Every outcome, in the order the flow lists them.
    pub const ALL: [Self; 14] = [
        Self::Running,
        Self::WaitingForReview,
        Self::SignedOff,
        Self::Released,
        Self::NothingChanged,
        Self::NotRun,
        Self::Paused,
        Self::Failed,
        Self::StoppedAtSpendLimit,
        Self::Stalled,
        Self::Interrupted,
        Self::Missed,
        Self::Skipped,
        Self::Dismissed,
    ];

    /// The label the operator reads.
    pub fn label(self) -> &'static str {
        match self {
            Self::Running => "Running",
            Self::WaitingForReview => "Waiting for review",
            Self::SignedOff => "Signed off",
            Self::Released => "Released",
            Self::NothingChanged => "Nothing changed",
            Self::NotRun => "Not run",
            Self::Paused => "Paused",
            Self::Failed => "Failed",
            Self::StoppedAtSpendLimit => "Stopped at the spend limit",
            Self::Stalled => "Stalled",
            Self::Interrupted => "Interrupted",
            Self::Missed => "Missed",
            Self::Skipped => "Skipped",
            Self::Dismissed => "Dismissed",
        }
    }

    /// The name on disk (the serde name).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::WaitingForReview => "waiting_for_review",
            Self::SignedOff => "signed_off",
            Self::Released => "released",
            Self::NothingChanged => "nothing_changed",
            Self::NotRun => "not_run",
            Self::Paused => "paused",
            Self::Failed => "failed",
            Self::StoppedAtSpendLimit => "stopped_at_spend_limit",
            Self::Stalled => "stalled",
            Self::Interrupted => "interrupted",
            Self::Missed => "missed",
            Self::Skipped => "skipped",
            Self::Dismissed => "dismissed",
        }
    }

    /// True for every outcome but Running: no process is working on the slot's run any more.
    /// "Final for the run".
    pub fn ends_the_run(self) -> bool {
        self != Self::Running
    }

    /// True for the outcomes nothing may follow: Released, Nothing changed, Skipped and
    /// Dismissed. Every claimed slot ends with exactly one of them. Not run and Missed do not
    /// close the slot: the flow on #271 offers Run again and Skip this slot on a Not run row and
    /// Dismiss on a Missed item, and the lines those buttons write follow them.
    pub fn closes_the_slot(self) -> bool {
        matches!(
            self,
            Self::Released | Self::NothingChanged | Self::Skipped | Self::Dismissed
        )
    }

    /// True for the outcomes that say the run did all its work: Waiting for review, Signed off,
    /// Released and Nothing changed. A partial run never maps to one of these.
    pub fn is_complete(self) -> bool {
        matches!(
            self,
            Self::WaitingForReview | Self::SignedOff | Self::Released | Self::NothingChanged
        )
    }
}

// ── Event ────────────────────────────────────────────────────────────────────────────────────

/// What one history line records: the claim of the slot, or an outcome. On disk the string
/// `"claimed"` or the outcome's name ([`Outcome::as_str`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum Event {
    /// The slot was claimed: at most one claim per slot, written before any money is spent.
    Claimed,
    Outcome(Outcome),
}

impl Event {
    /// The name on disk.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Claimed => "claimed",
            Self::Outcome(o) => o.as_str(),
        }
    }

    /// The label the operator reads.
    pub fn label(self) -> &'static str {
        match self {
            Self::Claimed => "Claimed",
            Self::Outcome(o) => o.label(),
        }
    }

    /// The outcome, when this is one.
    pub fn outcome(self) -> Option<Outcome> {
        match self {
            Self::Claimed => None,
            Self::Outcome(o) => Some(o),
        }
    }
}

impl TryFrom<String> for Event {
    type Error = String;
    fn try_from(text: String) -> Result<Self, Self::Error> {
        if text == "claimed" {
            return Ok(Self::Claimed);
        }
        Outcome::ALL
            .into_iter()
            .find(|o| o.as_str() == text)
            .map(Self::Outcome)
            .ok_or_else(|| format!("{text:?} is not a schedule history event"))
    }
}

impl From<Event> for String {
    fn from(event: Event) -> Self {
        event.as_str().to_string()
    }
}

// ── Run id and time ──────────────────────────────────────────────────────────────────────────

/// The id of a saved run (`run_store`), as the history records it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct RunId(String);

impl RunId {
    pub fn new(id: impl Into<String>) -> Result<Self, SlotError> {
        let id = id.into();
        if id.trim().is_empty() {
            Err(SlotError::EmptyRunId)
        } else {
            Ok(Self(id))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for RunId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl TryFrom<String> for RunId {
    type Error = SlotError;
    fn try_from(text: String) -> Result<Self, Self::Error> {
        Self::new(text)
    }
}

impl From<RunId> for String {
    fn from(id: RunId) -> Self {
        id.0
    }
}

/// When a line was written, in UTC. On disk RFC 3339 to the second (`2026-11-03T09:00:00Z`).
/// Always passed in: nothing here reads the clock, nor the local time zone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct HistoryTime(DateTime<Utc>);

impl HistoryTime {
    pub fn new(at: DateTime<Utc>) -> Self {
        Self(at)
    }

    pub fn instant(self) -> DateTime<Utc> {
        self.0
    }

    /// The date in `zone`. The owner reads dates in their own zone (`chrono::Local` in the
    /// command and the view), so a release on a US evening is that day, not the next UTC one.
    pub fn date_in<Tz: TimeZone>(self, zone: &Tz) -> NaiveDate {
        self.0.with_timezone(zone).date_naive()
    }
}

impl fmt::Display for HistoryTime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0.to_rfc3339_opts(SecondsFormat::Secs, true))
    }
}

impl TryFrom<String> for HistoryTime {
    type Error = String;
    fn try_from(text: String) -> Result<Self, Self::Error> {
        DateTime::parse_from_rfc3339(&text)
            .map(|t| Self(t.with_timezone(&Utc)))
            .map_err(|e| format!("{text:?} is not an RFC 3339 time: {e}"))
    }
}

impl From<HistoryTime> for String {
    fn from(at: HistoryTime) -> Self {
        at.to_string()
    }
}

// ── The line ─────────────────────────────────────────────────────────────────────────────────

/// One line of a project's schedule history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryLine {
    pub slot: Slot,
    pub trigger: Trigger,
    /// When the event happened (the claim time on a claim line).
    pub at: HistoryTime,
    /// The run, once one exists; `None` on a claim and on outcomes recorded without a run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_id: Option<RunId>,
    pub event: Event,
    /// One plain sentence for the operator.
    pub reason: String,
}

// ── The state machine ────────────────────────────────────────────────────────────────────────

/// Where a slot stands: the event of its latest line, or unclaimed when it has none.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SlotState {
    Unclaimed,
    Claimed,
    Outcome(Outcome),
}

impl SlotState {
    /// The state a slot is in after `event`.
    pub fn of_event(event: Event) -> Self {
        match event {
            Event::Claimed => Self::Claimed,
            Event::Outcome(o) => Self::Outcome(o),
        }
    }

    /// A plain label.
    pub fn label(self) -> &'static str {
        match self {
            Self::Unclaimed => "Unclaimed",
            Self::Claimed => "Claimed",
            Self::Outcome(o) => o.label(),
        }
    }
}

/// An event that may not follow the slot's state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TransitionRefused {
    pub from: SlotState,
    pub event: Event,
}

impl fmt::Display for TransitionRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} cannot follow {}.",
            self.event.label(),
            self.from.label()
        )
    }
}

impl std::error::Error for TransitionRefused {}

/// The state after `event`, or the refusal when `event` may not follow `from`.
///
/// | From | May be followed by |
/// |---|---|
/// | Unclaimed | Claimed, Missed |
/// | Claimed | Running, Nothing changed, Not run, Failed, Interrupted |
/// | Running | Waiting for review, Nothing changed, Paused, Failed, Stopped at the spend limit, Stalled, Interrupted |
/// | Waiting for review | Signed off, Dismissed |
/// | Signed off | Signed off (again, after a row changed, #501), Released |
/// | Not run, Paused, Failed, Stopped at the spend limit, Stalled, Interrupted | Running (resume or run again), Skipped |
/// | Missed | Dismissed |
/// | Released, Nothing changed, Skipped, Dismissed | nothing: they close the slot |
pub fn transition(from: SlotState, event: Event) -> Result<SlotState, TransitionRefused> {
    use Outcome::*;
    let allowed = match (from, event) {
        (SlotState::Unclaimed, Event::Claimed | Event::Outcome(Missed)) => true,
        (SlotState::Unclaimed, Event::Outcome(_)) => false,
        (SlotState::Claimed | SlotState::Outcome(_), Event::Claimed) => false,
        (SlotState::Claimed, Event::Outcome(next)) => {
            matches!(
                next,
                Running | NothingChanged | NotRun | Failed | Interrupted
            )
        }
        (SlotState::Outcome(now), Event::Outcome(next)) => match now {
            Running => matches!(
                next,
                WaitingForReview
                    | NothingChanged
                    | Paused
                    | Failed
                    | StoppedAtSpendLimit
                    | Stalled
                    | Interrupted
            ),
            WaitingForReview => matches!(next, SignedOff | Dismissed),
            SignedOff => matches!(next, SignedOff | Released),
            NotRun | Paused | Failed | StoppedAtSpendLimit | Stalled | Interrupted => {
                matches!(next, Running | Skipped)
            }
            Missed => next == Dismissed,
            Released | NothingChanged | Skipped | Dismissed => false,
        },
    };
    if allowed {
        Ok(SlotState::of_event(event))
    } else {
        Err(TransitionRefused { from, event })
    }
}

/// The latest line of `slot` in `history` (file order): the slot's outcome.
pub fn latest_line<'a>(history: &'a [HistoryLine], slot: &Slot) -> Option<&'a HistoryLine> {
    history.iter().rev().find(|l| l.slot == *slot)
}

/// The first refused transition among `slot`'s lines, replayed in file order from Unclaimed.
/// `None` when every line followed the one before.
pub fn first_refusal(history: &[HistoryLine], slot: &Slot) -> Option<TransitionRefused> {
    let mut state = SlotState::Unclaimed;
    for line in history.iter().filter(|l| l.slot == *slot) {
        match transition(state, line.event) {
            Ok(next) => state = next,
            Err(refused) => return Some(refused),
        }
    }
    None
}

// ── The interrupted rule ─────────────────────────────────────────────────────────────────────

/// Whether a run has a live process working on it (the run store's lock and heartbeat).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunLiveness {
    Live,
    NotLive,
}

/// What [`check_claim`] found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClaimCheck {
    /// The slot has no line.
    NotClaimed,
    /// The slot's latest line is the claim or Running, and its run is live: leave it alone.
    InFlight,
    /// The slot's latest line already ended the run.
    Settled(Outcome),
    /// The claim or the run was cut off. Append `line` (Interrupted) and offer `resume`. Nothing
    /// is started: there is no variant that starts a run.
    Interrupted {
        line: HistoryLine,
        /// The run to offer for resume; `None` when the claim was cut off before a run started.
        resume: Option<RunId>,
    },
}

/// The interrupted rule. A slot whose latest line is the claim or Running, whose run is not live
/// (a claim with no run id has no run, so it is never live), was cut off: the line to append is
/// Interrupted, at `now`, with the run offered for resume. The caller holds the check lock (#499),
/// so no other check is between its claim and its run's start.
pub fn check_claim(
    history: &[HistoryLine],
    slot: &Slot,
    run_liveness: impl Fn(&RunId) -> RunLiveness,
    now: HistoryTime,
) -> ClaimCheck {
    let Some(latest) = latest_line(history, slot) else {
        return ClaimCheck::NotClaimed;
    };
    // Only an in-flight line (the claim or Running) can be cut off; every other line already
    // ended the run.
    if let Event::Outcome(o) = latest.event {
        if o.ends_the_run() {
            return ClaimCheck::Settled(o);
        }
    }
    let run = newest_run_id(history, slot);
    let live = run
        .as_ref()
        .is_some_and(|id| run_liveness(id) == RunLiveness::Live);
    if live {
        return ClaimCheck::InFlight;
    }
    let reason = if run.is_some() {
        INTERRUPTED_RUN
    } else {
        INTERRUPTED_BEFORE_RUN
    };
    ClaimCheck::Interrupted {
        line: HistoryLine {
            slot: slot.clone(),
            trigger: latest.trigger,
            at: now,
            run_id: run.clone(),
            event: Event::Outcome(Outcome::Interrupted),
            reason: reason.to_string(),
        },
        resume: run,
    }
}

/// The newest run id among `slot`'s lines.
fn newest_run_id(history: &[HistoryLine], slot: &Slot) -> Option<RunId> {
    history
        .iter()
        .rev()
        .filter(|l| l.slot == *slot)
        .find_map(|l| l.run_id.clone())
}

/// The reason sentence of an Interrupted line whose claim had no run yet.
pub const INTERRUPTED_BEFORE_RUN: &str =
    "The check stopped after claiming this slot and before its run started. No run was started again.";

/// The reason sentence of an Interrupted line whose run stopped without an outcome.
pub const INTERRUPTED_RUN: &str =
    "The run stopped without recording an outcome. Offered for resume; no run was started again.";

// ── Rows ─────────────────────────────────────────────────────────────────────────────────────

/// One slot as the history command and the view show it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotRow {
    pub slot: Slot,
    /// The trigger of the slot's latest line.
    pub trigger: Trigger,
    /// When the slot was claimed; `None` for a slot recorded without a claim (Missed).
    pub claimed_at: Option<HistoryTime>,
    /// The event of the slot's latest line: its outcome, or Claimed.
    pub latest: Event,
    /// The reason sentence of the latest line.
    pub reason: String,
    /// When the slot's Released line was written, when it has one. Shown as "Released on" in
    /// the owner's local date ([`HistoryTime::date_in`]).
    pub released_at: Option<HistoryTime>,
    /// The newest run id the slot's lines name.
    pub run_id: Option<RunId>,
    /// The first line that did not follow the one before it (a hand edit or a bug), so the
    /// operator sees it. The outcome is still the latest line.
    pub refused: Option<TransitionRefused>,
}

/// One row per slot, newest first. "Newest" is the order the slots first appear in the file,
/// reversed: the file is append-only, so its order is the order things happened, whatever the
/// clock said.
pub fn rows(history: &[HistoryLine]) -> Vec<SlotRow> {
    let mut slots: Vec<&Slot> = Vec::new();
    for line in history {
        if !slots.contains(&&line.slot) {
            slots.push(&line.slot);
        }
    }
    slots
        .into_iter()
        .rev()
        .filter_map(|slot| {
            let latest = latest_line(history, slot)?;
            let mine = || history.iter().filter(move |l| l.slot == *slot);
            Some(SlotRow {
                slot: slot.clone(),
                trigger: latest.trigger,
                claimed_at: mine().find(|l| l.event == Event::Claimed).map(|l| l.at),
                latest: latest.event,
                reason: latest.reason.clone(),
                released_at: mine()
                    .rev()
                    .find(|l| l.event == Event::Outcome(Outcome::Released))
                    .map(|l| l.at),
                run_id: newest_run_id(history, slot),
                refused: first_refusal(history, slot),
            })
        })
        .collect()
}

#[cfg(test)]
#[path = "schedule_history_tests.rs"]
mod tests;
