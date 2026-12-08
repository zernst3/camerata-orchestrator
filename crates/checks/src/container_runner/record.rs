//! The operator's record of one container check.
//!
//! What a client reads (a check's violations and its "Could not run" sentence) and what the
//! operator reads are kept apart. The record is the operator's: it names every file the copy left
//! out with the rule that matched, says when a job opted `.npmrc` in, and keeps the output tail of
//! a phase that was stopped (its timeout, the copy size cap). The tail is never quoted in client
//! text. Everything in it has passed the redaction checkpoint.

use super::command::Phase;
use super::copy::LeftOutFile;

/// How many left-out files the record's lines name one by one; the rest are counted.
pub const LEFT_OUT_LINES_SHOWN: usize = 20;

/// The record of one container check.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ContainerRunRecord {
    /// Every file left out of the copy, with the rule that matched.
    pub left_out: Vec<LeftOutFile>,
    /// Whether the job opted `.npmrc` in.
    pub npmrc_opt_in: bool,
    /// The files copied only because of that opt-in.
    pub copied_by_opt_in: Vec<String>,
    /// The phase that was stopped before it ended (its timeout, the copy size cap).
    pub stopped_phase: Option<Phase>,
    /// The redacted tail of that phase's output so far. Operator-facing only.
    pub stopped_phase_tail: Option<String>,
}

impl ContainerRunRecord {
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
