//! The schedule history store and the mapping from a run's result to its outcome (#493).
//!
//! # The file
//!
//! One append-only JSON lines file per project,
//! `<data_dir>/camerata/schedule-history/<project_id>.jsonl` (the name through
//! [`crate::inspections::file_stem`], so any project id is one safe path component). One
//! [`HistoryLine`] per line. Lines are only ever added: a line is written whole in one write and
//! synced before [`ScheduleHistoryStore::append`] returns, so a claim survives a crash.
//!
//! Reading tolerates a torn last line (a write cut off by a crash or a full disk): the line is
//! skipped and reported in [`ReadHistory::torn_last_line`], every earlier line is kept. Any other
//! line that does not read is skipped and reported in [`ReadHistory::unreadable`]. A caller that
//! decides from the history (the due decision, #492) must refuse on an unreadable line, because
//! it may have been a claim.
//!
//! The history is for the operator only. Nothing in a client package reads it: the package is
//! built from the inspection report alone (`release_gate`), and a pin test proves a released zip
//! holds no file and no line of it (`release_gate/schedule_history_zip_tests.rs`).
//!
//! # The run mapping
//!
//! [`outcome_of_run`] turns a saved run into the outcome the history records. It decides nothing
//! about completeness itself: it reads the run's state ([`RunRecord::state`]) and the client
//! export's complete-run check ([`crate::report_export::require_complete_run`]) with the ledger's
//! stop flags behind it, and a run any of them calls partial maps to a partial outcome. A partial
//! run can never map to a complete outcome ([`Outcome::is_complete`]).

use std::path::{Path, PathBuf};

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
    Io { path: PathBuf, error: std::io::Error },
    /// A line could not be written as JSON (it holds nothing that can fail, so this is a bug).
    Encode(serde_json::Error),
}

impl std::fmt::Display for HistoryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoDataDir => f.write_str(
                "the data folder could not be worked out; set CAMERATA_DATA_DIR to choose one",
            ),
            Self::Io { path, error } => write!(f, "{}: {error}", path.display()),
            Self::Encode(e) => write!(f, "a schedule history line could not be written: {e}"),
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
    /// The last line, when it was cut off part way (no line end and it does not read).
    pub torn_last_line: Option<UnreadableLine>,
    /// Every other line that did not read.
    pub unreadable: Vec<UnreadableLine>,
}

impl ReadHistory {
    /// True when every line read.
    pub fn is_clean(&self) -> bool {
        self.torn_last_line.is_none() && self.unreadable.is_empty()
    }

    /// One row per slot, newest first ([`rows`]).
    pub fn rows(&self) -> Vec<SlotRow> {
        rows(&self.lines)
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
        let _ = project_id;
        todo!("file_for")
    }

    /// Add `line` to the end of `project_id`'s file, creating the folder and the file when they
    /// do not exist. Never rewrites what is there.
    pub async fn append(&self, project_id: &str, line: &HistoryLine) -> Result<(), HistoryError> {
        let _ = (project_id, line);
        todo!("append")
    }

    /// Every line of `project_id`'s file. A project with no file has an empty history.
    pub async fn read(&self, project_id: &str) -> Result<ReadHistory, HistoryError> {
        let _ = project_id;
        todo!("read")
    }
}

/// Read history file bytes: the pure part of [`ScheduleHistoryStore::read`].
pub fn parse_history(bytes: &[u8]) -> ReadHistory {
    let _ = bytes;
    todo!("parse_history")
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
pub fn outcome_of_run(
    record: &RunRecord,
    liveness: Liveness,
    report: Option<&ScanReport>,
) -> MappedOutcome {
    let _ = (record, liveness, report);
    todo!("outcome_of_run")
}

/// The history's view of the run store's [`Liveness`]: only a live process counts.
pub fn run_liveness(liveness: Liveness) -> RunLiveness {
    let _ = liveness;
    todo!("run_liveness")
}

#[cfg(test)]
#[path = "schedule_history_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "release_gate/schedule_history_zip_tests.rs"]
mod schedule_history_zip_tests;
