//! The operator's record of one container check.
//!
//! What a client reads (a check's violations and its "Could not run" sentence) and what the
//! operator reads are kept apart. The record is the operator's: it names every file the copy left
//! out with the rule that matched, lists every file the job opted back in, names the engine
//! command and the version it reported, keeps the output tail of a phase that was stopped (its
//! timeout, the copy size cap) and any warning from cleaning up (a copy that could not be fully
//! deleted). The tail is never quoted in client text. Everything in it has passed the redaction
//! checkpoint.

use super::command::Phase;
use super::copy::LeftOutFile;

/// How many left-out files the record's lines name one by one; the rest are counted.
pub const LEFT_OUT_LINES_SHOWN: usize = 20;

/// The record of one container check.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ContainerRunRecord {
    /// Every file left out of the copy, with the rule that matched.
    pub left_out: Vec<LeftOutFile>,
    /// Every file the job opted back in and the copy therefore holds, with the rule that would
    /// have left it out.
    pub opted_in: Vec<LeftOutFile>,
    /// The job's opt-in entries that opted nothing in (a typo or a wrong folder leaves the file
    /// out; this names the entry so the miss is seen).
    pub opt_in_unmatched: Vec<String>,
    /// The container command that ran the checks (what the operator set).
    pub engine_command: String,
    /// The version that command's engine reported when it was asked, before any check.
    pub engine_version: String,
    /// What cleaning up could not do (a copy left in the temporary folder, a container that could
    /// not be removed before it), as plain sentences.
    pub cleanup_warnings: Vec<String>,
    /// The phase that was stopped before it ended (its timeout, the copy size cap).
    pub stopped_phase: Option<Phase>,
    /// The redacted tail of that phase's output so far. Operator-facing only.
    pub stopped_phase_tail: Option<String>,
}

impl ContainerRunRecord {
    /// One line per opt-in entry that matched nothing.
    pub fn opt_in_unmatched_lines(&self) -> Vec<String> {
        self.opt_in_unmatched
            .iter()
            .map(|e| {
                format!(
                    "Opt-in entry `{e}` matched no file that a rule leaves out, so nothing was \
                     opted in for it."
                )
            })
            .collect()
    }

    /// One line per file the job opted back in, with the rule that would have left it out.
    pub fn opted_in_lines(&self) -> Vec<String> {
        self.opted_in
            .iter()
            .map(|f| {
                format!(
                    "Opted in by the job and copied into the container: {} (it would have been \
                     left out as {})",
                    f.path,
                    f.rule.describe()
                )
            })
            .collect()
    }

    /// One line per file left out, with the rule that matched: the first
    /// [`LEFT_OUT_LINES_SHOWN`], then how many more.
    pub fn left_out_lines(&self) -> Vec<String> {
        let mut lines: Vec<String> = self
            .left_out
            .iter()
            .take(LEFT_OUT_LINES_SHOWN)
            .map(|f| {
                format!(
                    "Left out of the container's copy: {} ({})",
                    f.path,
                    f.rule.describe()
                )
            })
            .collect();
        let more = self.left_out.len().saturating_sub(LEFT_OUT_LINES_SHOWN);
        if more > 0 {
            lines.push(format!(
                "Left out of the container's copy: {more} more files, named in the run record."
            ));
        }
        lines
    }
}
