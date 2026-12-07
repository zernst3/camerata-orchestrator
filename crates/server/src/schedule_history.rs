//! The schedule history store and the mapping from a run's result to its outcome (#493).
//!
//! # The file
//!
//! One append-only JSON lines file per project,
//! `<data_dir>/camerata/schedule-history/<project_id>.jsonl` (the name through
//! [`crate::inspections::file_stem`], so any project id is one safe path component). One
//! [`HistoryLine`] per line. Lines are only ever added: a line is written whole in one write and
//! synced before [`ScheduleHistoryStore::append`] returns. When that append created the file (or
//! its folder), the folder that names it is synced too, so a claim survives a crash, the first
//! claim of a project included.
//!
//! Every write takes an exclusive lock on the file first (std `File::lock`). The claim (#492,
//! [`ScheduleHistoryStore::claim`]) reads the history again under that lock and writes every line
//! of one due decision only when none of their slots has a line, all or nothing, so a slot is
//! claimed at most once, whichever process checks. A slot's first line (the claim or Missed) is
//! written only that way: the plain append refuses it.
//!
//! Reading tolerates a torn line (a write cut off by a crash or a full disk) wherever it sits:
//! the line is skipped and reported in [`ReadHistory::torn`], every other line is kept. A cut
//! write never returned, so no run started from it. Any other line that does not read is skipped
//! and reported in [`ReadHistory::unreadable`]. A caller that decides from the history (the due
//! decision, #492) must refuse on an unreadable line, because it may have been a claim.
//!
//! The history is for the operator only. Nothing in a client package reads it: the package is
//! built from the inspection report alone (`release_gate`), and a pin test proves a released zip
//! holds no file and no line of it (`release_gate/schedule_history_zip_tests.rs`).
//!
//! # The run mapping
//!
//! [`outcome_of_run`] turns a saved run into the outcome the history records. It decides nothing
//! about completeness itself: it reads the run's state ([`RunRecord::state`]) and the client
//! export's complete-run check ([`crate::report_export::require_complete_run`]), whose refusal
//! carries the ledger's stop flags, and whichever of the two calls the run partial makes the
//! outcome partial. A partial run can never map to a complete outcome ([`Outcome::is_complete`]).
//!
//! The outcome is not enough to decide the #504 automatic resume. With no report at hand, an
//! incomplete run maps to Failed with the run's own reasons, even when the spend limit stopped it
//! (only the report's ledger says so). A spend limit stop must never be resumed automatically, so
//! the resume decision reads the run's ledger, never the outcome alone.

use std::path::{Path, PathBuf};

pub use camerata_app_core::schedule_due::{DueHistory, DueRefused, UnreadableHistory};
pub use camerata_app_core::schedule_history::{
    check_claim, first_refusal, latest_line, rows, transition, ClaimCheck, Event, HistoryLine,
    HistoryTime, MonthSlot, Outcome, ReleaseTag, RunId, RunLiveness, Slot, SlotRow, SlotState,
    Trigger,
};

use crate::onboard::ScanReport;
use crate::run_store::{Liveness, RunRecord};

/// The folder under `<data_dir>/camerata` that holds the history files.
pub const DIR_NAME: &str = "schedule-history";

/// The extension of one project's history file.
pub const FILE_EXTENSION: &str = "jsonl";

/// Why the history could not be read or written.
#[derive(Debug)]
pub enum HistoryError {
    /// The per-user data folder could not be worked out.
    NoDataDir,
    Io {
        path: PathBuf,
        error: std::io::Error,
    },
    /// A line could not be written as JSON (it holds nothing that can fail, so this is a bug).
    Encode(serde_json::Error),
    /// The plain append was given the claim or Missed, which only the claim may write.
    OpensASlot(Event),
}

impl std::fmt::Display for HistoryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoDataDir => f.write_str(
                "the data folder could not be worked out; set CAMERATA_DATA_DIR to choose one",
            ),
            Self::Io { path, error } => write!(f, "{}: {error}", path.display()),
            Self::Encode(e) => write!(f, "a schedule history line could not be written: {e}"),
            Self::OpensASlot(event) => write!(
                f,
                "{} opens a slot, so it is written only through the claim.",
                event.label()
            ),
        }
    }
}

impl std::error::Error for HistoryError {}

/// A line of the file that was skipped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnreadableLine {
    /// 1 based.
    pub line_number: usize,
    /// Why it did not read.
    pub error: String,
}

/// One project's history as read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReadHistory {
    /// Every line that read, in file order (oldest first).
    pub lines: Vec<HistoryLine>,
    /// Every line cut off part way by a write that never finished, wherever it sits.
    pub torn: Vec<UnreadableLine>,
    /// Every other line that did not read.
    pub unreadable: Vec<UnreadableLine>,
}

impl ReadHistory {
    /// True when every line read.
    pub fn is_clean(&self) -> bool {
        self.torn.is_empty() && self.unreadable.is_empty()
    }

    /// One row per slot, newest first ([`rows`]).
    pub fn rows(&self) -> Vec<SlotRow> {
        rows(&self.lines)
    }

    /// The history as the due decision reads it (#492): every line that read, and the first
    /// unreadable line, named in `file` (the project's history file). Torn lines are left out,
    /// wherever they sit: the crash came before any run started, so none is a claim.
    pub fn for_due(&self, file: PathBuf) -> DueHistory<'_> {
        DueHistory {
            lines: &self.lines,
            unreadable: self.unreadable.first().map(|u| UnreadableHistory {
                file,
                line_number: u.line_number,
            }),
        }
    }
}

/// What [`ScheduleHistoryStore::claim`] found under the lock. Every line of the decision was
/// written, or none was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClaimOutcome {
    /// No slot of the decision had a line. Every line was written and synced.
    Claimed,
    /// A slot of the decision already has a line, so nothing was written. Holds the latest line
    /// of the first such slot, in the decision's order.
    AlreadyClaimed(HistoryLine),
    /// A line of the decision is for a month older than the newest month in the history (held
    /// here), so nothing was written. A month before the newest is never due again (#492): the
    /// decision was stale, or its Missed lines came after their catch-up.
    Superseded(MonthSlot),
}

/// Why a claim wrote nothing and decided nothing.
#[derive(Debug)]
pub enum ClaimError {
    History(HistoryError),
    /// The history has an unreadable line (not a torn one), which may have been a claim.
    Refused(DueRefused),
    /// Only the claim or Missed may be a slot's first line.
    NotAFirstLine(Event),
    /// The lines are not one decision in the order `Due::lines` gives: none, a slot twice, the
    /// months out of order or the claim before another line.
    NotInWriteOrder,
}

impl std::fmt::Display for ClaimError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::History(e) => e.fmt(f),
            Self::Refused(refused) => refused.fmt(f),
            Self::NotAFirstLine(event) => write!(
                f,
                "{} cannot be the first line of a slot; only the claim or Missed can.",
                event.label()
            ),
            Self::NotInWriteOrder => f.write_str(
                "The lines to claim are not one decision in write order: at least one line, each slot once, the months oldest first and the claim last.",
            ),
        }
    }
}

impl std::error::Error for ClaimError {}

impl From<HistoryError> for ClaimError {
    fn from(e: HistoryError) -> Self {
        Self::History(e)
    }
}

/// The schedule history files of every project, in one folder.
#[derive(Debug, Clone)]
pub struct ScheduleHistoryStore {
    dir: PathBuf,
}

impl ScheduleHistoryStore {
    /// The store in `dir` (created on the first append).
    pub fn at(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// The store in `<data_dir>/camerata/schedule-history` (`CAMERATA_DATA_DIR` moves it).
    pub fn in_data_dir() -> Result<Self, HistoryError> {
        crate::app_dirs::camerata_dir()
            .map(|d| Self::at(d.join(DIR_NAME)))
            .ok_or(HistoryError::NoDataDir)
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The file of `project_id`.
    pub fn file_for(&self, project_id: &str) -> PathBuf {
        self.dir.join(format!(
            "{}.{FILE_EXTENSION}",
            crate::inspections::file_stem(project_id)
        ))
    }

    /// Add `line` to the end of `project_id`'s file, creating the folder and the file when they
    /// do not exist. A line that opens a slot (the claim or Missed) is refused and nothing is
    /// written ([`HistoryError::OpensASlot`]): those go only through [`Self::claim`], under the
    /// lock and after its re-read. Never rewrites what is there: the file is opened to append, the line is
    /// written in one write and synced to disk before this returns. When the file ends part way
    /// through a line (a write cut off earlier), the new line starts on a line of its own, so it
    /// is not glued to the cut one and lost with it.
    pub async fn append(&self, project_id: &str, line: &HistoryLine) -> Result<(), HistoryError> {
        if transition(SlotState::Unclaimed, line.event).is_ok() {
            return Err(HistoryError::OpensASlot(line.event));
        }
        let mut text = serde_json::to_string(line).map_err(HistoryError::Encode)?;
        text.push('\n');
        let path = self.file_for(project_id);
        let dir = self.dir.clone();
        tokio::task::spawn_blocking(move || append_text(&dir, &path, text))
            .await
            .map_err(|e| HistoryError::Io {
                path: self.file_for(project_id),
                error: std::io::Error::other(e),
            })?
    }

    /// Write every line of one due decision, all or nothing (#492): `lines` is
    /// [`Due::lines`](camerata_app_core::schedule_due::Due::lines), the Missed lines first and
    /// the claim last. Under an exclusive lock on `project_id`'s file the history is read again,
    /// and the lines are written in one write only when none of their slots has a line and none
    /// of their months is older than the newest month in the history. Otherwise nothing is
    /// written: [`ClaimOutcome::AlreadyClaimed`] holds the latest line of the first taken slot,
    /// and [`ClaimOutcome::Superseded`] the newest month. Two checks that both found a slot due,
    /// in this process or another, cannot both claim it, and two decisions that share a slot
    /// (December alone, and the January catch-up with December missed) cannot both start a run.
    ///
    /// The lines must be one decision in write order (at least one line, each slot once, the
    /// months oldest first and the claim last) and each must be the claim or a Missed record, the
    /// only two events that may open a slot; anything else is refused before the file is
    /// touched. A history with an unreadable line is refused and nothing is written: that line
    /// may have been a claim. A torn line is no claim, wherever it sits. The written lines are
    /// synced before this returns, so a run starts only after its claim is on disk.
    pub async fn claim(
        &self,
        project_id: &str,
        lines: &[HistoryLine],
    ) -> Result<ClaimOutcome, ClaimError> {
        check_one_decision(lines)?;
        let mut text = String::new();
        for line in lines {
            text.push_str(&serde_json::to_string(line).map_err(HistoryError::Encode)?);
            text.push('\n');
        }
        let path = self.file_for(project_id);
        let dir = self.dir.clone();
        let lines = lines.to_vec();
        tokio::task::spawn_blocking(move || claim_text(&dir, &path, &lines, text))
            .await
            .map_err(|e| {
                ClaimError::History(HistoryError::Io {
                    path: self.file_for(project_id),
                    error: std::io::Error::other(e),
                })
            })?
    }

    /// Every line of `project_id`'s file. A project with no file has an empty history; any other
    /// read failure is an error, never an empty history.
    pub async fn read(&self, project_id: &str) -> Result<ReadHistory, HistoryError> {
        let path = self.file_for(project_id);
        match tokio::fs::read(&path).await {
            Ok(bytes) => Ok(parse_history(&bytes)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(ReadHistory::default()),
            Err(error) => Err(HistoryError::Io { path, error }),
        }
    }
}

/// The blocking part of [`ScheduleHistoryStore::append`].
fn append_text(dir: &Path, path: &Path, text: String) -> Result<(), HistoryError> {
    locked_append(dir, path, |_| (Some(text), ()))
}

/// Refuse what is not one decision in write order: each line the claim or Missed (the only
/// events that may open a slot), at least one line, each slot once, the months oldest first and
/// the claim last.
fn check_one_decision(lines: &[HistoryLine]) -> Result<(), ClaimError> {
    if let Some(line) = lines
        .iter()
        .find(|l| transition(SlotState::Unclaimed, l.event).is_err())
    {
        return Err(ClaimError::NotAFirstLine(line.event));
    }
    let Some((_, before_last)) = lines.split_last() else {
        return Err(ClaimError::NotInWriteOrder);
    };
    let claim_before_last = before_last.iter().any(|l| l.event == Event::Claimed);
    let slot_twice = lines
        .iter()
        .enumerate()
        .any(|(i, l)| lines[..i].iter().any(|earlier| earlier.slot == l.slot));
    let months: Vec<MonthSlot> = lines.iter().filter_map(|l| month_of(&l.slot)).collect();
    let months_out_of_order = months.windows(2).any(|pair| pair[0] >= pair[1]);
    if claim_before_last || slot_twice || months_out_of_order {
        return Err(ClaimError::NotInWriteOrder);
    }
    Ok(())
}

fn month_of(slot: &Slot) -> Option<MonthSlot> {
    match slot {
        Slot::Month(month) => Some(*month),
        Slot::Release(_) => None,
    }
}

/// The blocking part of [`ScheduleHistoryStore::claim`]: under the lock, read the history again
/// and write `text` (`lines`, encoded) only when no slot of `lines` has a line and no month of
/// `lines` is older than the newest month in the history. One check of the whole decision and
/// one write, so it is claimed all or nothing.
fn claim_text(
    dir: &Path,
    path: &Path,
    lines: &[HistoryLine],
    text: String,
) -> Result<ClaimOutcome, ClaimError> {
    locked_append(dir, path, |bytes| {
        let read = parse_history(bytes);
        if let Some(unreadable) = read.unreadable.first() {
            let refused = DueRefused::UnreadableHistory(UnreadableHistory {
                file: path.to_path_buf(),
                line_number: unreadable.line_number,
            });
            return (None, Err(ClaimError::Refused(refused)));
        }
        if let Some(latest) = lines
            .iter()
            .find_map(|line| latest_line(&read.lines, &line.slot))
        {
            return (None, Ok(ClaimOutcome::AlreadyClaimed(latest.clone())));
        }
        let newest = read.lines.iter().filter_map(|l| month_of(&l.slot)).max();
        if let Some(newest) = newest {
            let superseded = lines
                .iter()
                .filter_map(|l| month_of(&l.slot))
                .any(|month| newest > month);
            if superseded {
                return (None, Ok(ClaimOutcome::Superseded(newest)));
            }
        }
        (Some(text), Ok(ClaimOutcome::Claimed))
    })?
}

/// Every write to a history file goes through here. Create the folder and the file when they do
/// not exist, take an exclusive lock on the file, read what is there and ask `decide` whether to
/// write and what to return. The lock is std's `File::lock` (an advisory `flock` on macOS
/// and Linux), held on this call's own handle until it is dropped at the end of the call, so
/// every append and claim of the file, from any process, runs one at a time and a claim's read
/// and its write are one step. Never rewrites what is there: the file is opened to append, the
/// text is written in one write and synced before this returns. When the file ends part way
/// through a line (a write cut off earlier), the new text starts on a line of its own, so it is
/// not glued to the cut one and lost with it. When this call created the file (or its folders),
/// the folders that name them are synced too.
fn locked_append<T>(
    dir: &Path,
    path: &Path,
    decide: impl FnOnce(&[u8]) -> (Option<String>, T),
) -> Result<T, HistoryError> {
    use std::io::{Read, Seek, SeekFrom, Write};
    let io = |error: std::io::Error| HistoryError::Io {
        path: path.to_path_buf(),
        error,
    };
    let created_folders = missing_folders(dir);
    std::fs::create_dir_all(dir).map_err(|error| HistoryError::Io {
        path: dir.to_path_buf(),
        error,
    })?;
    let (mut file, file_is_new) = open_to_append(path).map_err(io)?;
    file.lock().map_err(io)?;
    let mut bytes = Vec::new();
    file.seek(SeekFrom::Start(0)).map_err(io)?;
    file.read_to_end(&mut bytes).map_err(io)?;
    let (text, value) = decide(&bytes);
    if let Some(mut text) = text {
        if bytes.last().is_some_and(|last| *last != b'\n') {
            text.insert(0, '\n');
        }
        file.write_all(text.as_bytes()).map_err(io)?;
        file.sync_data().map_err(io)?;
    }
    for folder in folders_to_sync(dir, &created_folders, file_is_new) {
        std::fs::File::open(&folder)
            .and_then(|f| f.sync_all())
            .map_err(|error| HistoryError::Io {
                path: folder.clone(),
                error,
            })?;
    }
    Ok(value)
}

/// Open `path` to append and read, creating it when it does not exist. The flag says whether
/// this call created it: only then does a folder entry need to reach the disk. The file is
/// created with `create_new` first, so "created by this call" is the filesystem's own answer:
/// when it is already there (written before, or by another writer a moment ago) the existing
/// file is opened and is not new. There is no window between a check and a create.
fn open_to_append(path: &Path) -> std::io::Result<(std::fs::File, bool)> {
    let options = |create_new: bool| {
        let mut options = std::fs::OpenOptions::new();
        options.append(true).read(true).create_new(create_new);
        options
    };
    match options(true).open(path) {
        Ok(file) => Ok((file, true)),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            options(false).open(path).map(|file| (file, false))
        }
        Err(e) => Err(e),
    }
}

/// The folders `create_dir_all(dir)` would create, `dir` first.
fn missing_folders(dir: &Path) -> Vec<PathBuf> {
    dir.ancestors()
        .take_while(|folder| !folder.as_os_str().is_empty() && !folder.is_dir())
        .map(Path::to_path_buf)
        .collect()
}

/// The folders to sync after an append so the file's name survives a crash: `dir` when the file
/// is new (it holds the file's entry) and the parent of every folder the append created (each
/// holds the entry of the folder below it). Nothing when the file was already there.
fn folders_to_sync(dir: &Path, created_folders: &[PathBuf], file_is_new: bool) -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = Vec::new();
    if file_is_new {
        folders.push(dir.to_path_buf());
    }
    for created in created_folders {
        if let Some(parent) = created.parent().filter(|p| !p.as_os_str().is_empty()) {
            if !folders.iter().any(|f| f == parent) {
                folders.push(parent.to_path_buf());
            }
        }
    }
    folders
}

/// Read history file bytes: the pure part of [`ScheduleHistoryStore::read`]. Blank lines are
/// skipped. A line that does not read is torn when a write cut it off part way, wherever it sits
/// (the #492 round 2 ruling): the last line when the file does not end with a line end, or any
/// line that [`is_cut_off`]. Every other line that does not read is unreadable. A whole last line
/// cut off just before its line end still reads and is kept.
pub fn parse_history(bytes: &[u8]) -> ReadHistory {
    let mut read = ReadHistory::default();
    let ends_with_line_end = bytes.last().is_none_or(|b| *b == b'\n');
    let segments: Vec<&[u8]> = bytes.split(|b| *b == b'\n').collect();
    // `split` gives one empty segment after a final line end: it is not a line.
    let count = if ends_with_line_end {
        segments.len().saturating_sub(1)
    } else {
        segments.len()
    };
    for (index, segment) in segments.iter().take(count).enumerate() {
        let line_number = index + 1;
        let text = String::from_utf8_lossy(segment);
        if text.trim().is_empty() {
            continue;
        }
        match serde_json::from_str::<HistoryLine>(&text) {
            Ok(line) => read.lines.push(line),
            Err(e) => {
                let unreadable = UnreadableLine {
                    line_number,
                    error: e.to_string(),
                };
                let last_without_line_end = !ends_with_line_end && line_number == count;
                if last_without_line_end || is_cut_off(segment) {
                    read.torn.push(unreadable);
                } else {
                    read.unreadable.push(unreadable);
                }
            }
        }
    }
    read
}

/// Whether `segment`, a line that did not read, is a write cut off part way: its JSON runs out
/// before it closes, once the zero bytes a crash can leave where the rest of the write was to go
/// are taken off its end. A line of zero bytes only is one too. A cut write never returned, so
/// no run started from it. Anything else (not JSON, whole JSON with a wrong value, a stray byte)
/// is not a cut and stays unreadable, because it may have been a claim.
fn is_cut_off(segment: &[u8]) -> bool {
    let end = segment.iter().rposition(|b| *b != 0).map_or(0, |i| i + 1);
    let Some(kept) = segment.get(..end).filter(|kept| !kept.is_empty()) else {
        return true;
    };
    let text = String::from_utf8_lossy(kept);
    serde_json::from_str::<serde_json::Value>(&text).is_err_and(|e| e.is_eof())
}

// ── The run mapping ──────────────────────────────────────────────────────────────────────────

/// The outcome a run's result gives, with its reason sentence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MappedOutcome {
    pub outcome: Outcome,
    pub reason: String,
}

/// The outcome of the saved run `record`, given who works on it (`liveness`) and, when it is
/// available, its report. See the module docs: completeness is read from the run's state and the
/// client export's complete-run check, never decided here. Any of them saying partial wins.
///
/// | The run | Outcome |
/// |---|---|
/// | running with a live process | Running |
/// | running with no live process (and not a recheck left running) | Interrupted |
/// | partial, the spend limit stopped it | Stopped at the spend limit |
/// | partial, a provider outage stopped it | Failed |
/// | partial, anything else | Failed |
/// | every part done, held for the owner's decisions | Waiting for review |
/// | complete | Waiting for review |
///
/// Partial means either: the run store's state is incomplete, or the complete-run check refuses
/// the report (which counts the ledger's spend limit and outage stops). When the spend limit and
/// an outage both stopped it, the spend limit stop is the outcome, because no automatic
/// resume may follow it (#504).
///
/// With no report, an incomplete run is Failed with the run's own reasons: the run store does
/// not record which stop it was, so a spend limit stop reads as Failed here. Completeness stays
/// fail-closed, but the #504 resume decision must read the ledger, never this outcome alone: a
/// spend limit stop is never resumed automatically.
pub fn outcome_of_run(
    record: &RunRecord,
    liveness: Liveness,
    report: Option<&ScanReport>,
) -> MappedOutcome {
    use crate::run_store::RunState;
    let state = record.state(liveness);
    match state {
        RunState::Running => {
            return MappedOutcome {
                outcome: Outcome::Running,
                reason: "The run is working.".to_string(),
            };
        }
        RunState::Interrupted => {
            return MappedOutcome {
                outcome: Outcome::Interrupted,
                reason: camerata_app_core::schedule_history::INTERRUPTED_RUN.to_string(),
            };
        }
        RunState::Complete | RunState::Incomplete | RunState::ExportHeld => {}
    }
    let mut partial = report.and_then(partial_report);
    if partial.is_none() && state == RunState::Incomplete {
        partial = Some(Partial {
            spend_limit: false,
            outage: false,
            reasons: record.incomplete_reasons.clone(),
        });
    }
    if let Some(p) = partial {
        let (outcome, opening) = if p.spend_limit {
            (Outcome::StoppedAtSpendLimit, "Stopped at the spend limit.")
        } else if p.outage {
            (Outcome::Failed, "Stopped by a provider outage.")
        } else {
            (Outcome::Failed, "Did not run to completion.")
        };
        let reasons: Vec<&str> = p
            .reasons
            .iter()
            .map(|r| r.trim())
            .filter(|r| !r.is_empty())
            .collect();
        let reason = if reasons.is_empty() {
            opening.to_string()
        } else {
            format!("{opening} Not complete: {}.", reasons.join("; "))
        };
        return MappedOutcome { outcome, reason };
    }
    let reason = if state == RunState::ExportHeld {
        "Every part ran. Some rows need your decision before the package can be released."
    } else {
        "The run completed. Its draft is waiting for your review."
    };
    MappedOutcome {
        outcome: Outcome::WaitingForReview,
        reason: reason.to_string(),
    }
}

/// What made a run partial.
struct Partial {
    spend_limit: bool,
    outage: bool,
    reasons: Vec<String>,
}

/// The client export's complete-run check over `report`: `None` when the report is complete. The
/// check counts the ledger's stop flags itself (`ScanReport::incomplete_reasons`), and its refusal
/// says which stop it was, so nothing is read twice.
fn partial_report(report: &ScanReport) -> Option<Partial> {
    let client = crate::report_export::ReportOptions::default();
    crate::report_export::require_complete_run(report, &client)
        .err()
        .map(|refused| Partial {
            spend_limit: refused.cost_capped,
            outage: refused.outage,
            reasons: refused.reasons,
        })
}

/// The history's view of the run store's [`Liveness`]: only a live process counts. A stale lock
/// is a process that is gone or no longer beats, which the run store reads as not running too.
pub fn run_liveness(liveness: Liveness) -> RunLiveness {
    match liveness {
        Liveness::Live => RunLiveness::Live,
        Liveness::None | Liveness::Stale => RunLiveness::NotLive,
    }
}

#[cfg(test)]
#[path = "schedule_history_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "schedule_history_claim_tests.rs"]
mod claim_tests;

#[cfg(test)]
#[path = "schedule_history_claim_race_tests.rs"]
mod claim_race_tests;

#[cfg(test)]
#[path = "release_gate/schedule_history_zip_tests.rs"]
mod schedule_history_zip_tests;
