//! The rows of the AI review that a check's row took in, saved whole for the next "Rescan changes"
//! (#1839).
//!
//! Two rows at one place about one thing become one row (`review_tree::collapse`), and the check's
//! row can be the one that is left. Its check finds it again in every run, without the reviewer's
//! part. A rescan that knows the reviewer's row carries it on with the file's other rows; one that
//! does not has to have the file read again. So each collapse says which rows it took in: the
//! reviewer's, kept here whole, and those of a check, named by their key. A source that is on
//! neither list came from somewhere else, and nobody may assume that it was only a check's.

use serde::{Deserialize, Serialize};

use super::ScanLedger;
use crate::onboard::{Finding, PRODUCED_TIER_CAPTURE};
use crate::review_tree::{CollapseOutcome, FlaggedBy};

/// What the rows of checks and tools took in, over the whole report. Operator only: no export
/// reads it.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct JoinedRows {
    /// The reviewer's rows as they were, each with the site key its `flagged_by` entry names.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    reviewers: Vec<Finding>,
    /// The site keys and the lines of the rows of a check among them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    checks: Vec<(String, usize)>,
}

/// Who made a row.
fn made_by_the_reviewer(f: &Finding) -> Option<bool> {
    if f.preview {
        return Some(false);
    }
    let tier = f.captures.get(PRODUCED_TIER_CAPTURE)?;
    Some(tier == "semantic")
}

/// The rows of one repository before a collapse. Taken while each still says who made it.
pub(crate) struct BeforeCollapse {
    keys: Vec<String>,
    lines: Vec<usize>,
    by_reviewer: Vec<Option<bool>>,
    /// The reviewer's rows, by their place in the list.
    rows: Vec<Option<Finding>>,
}

impl BeforeCollapse {
    pub(crate) fn of(rows: &[Finding]) -> Self {
        let by_reviewer: Vec<Option<bool>> = rows.iter().map(made_by_the_reviewer).collect();
        Self {
            keys: crate::inspections::site_keys_of(rows),
            lines: rows.iter().map(|f| f.line).collect(),
            rows: rows
                .iter()
                .zip(&by_reviewer)
                .map(|(f, by)| (*by == Some(true)).then(|| f.clone()))
                .collect(),
            by_reviewer,
        }
    }

    /// What `outcome`, the collapse of these rows, took into rows that are not the reviewer's.
    pub(crate) fn joined(mut self, outcome: &CollapseOutcome) -> JoinedRows {
        let mut joined = JoinedRows::default();
        for c in &outcome.collapsed {
            if self.by_reviewer[c.into] == Some(true) {
                continue;
            }
            let key = std::mem::take(&mut self.keys[c.from]);
            match self.by_reviewer[c.from] {
                Some(true) => joined
                    .reviewers
                    .extend(self.rows[c.from].take().map(|row| kept_as(row, key))),
                Some(false) => joined.checks.push((key, self.lines[c.from])),
                None => {}
            }
        }
        joined
    }
}

/// `row` as it is saved: under the key its `flagged_by` entry has, and without a secret in it.
fn kept_as(row: Finding, key: String) -> Finding {
    let mut row = Finding {
        site_key: key,
        group_path: Vec::new(),
        ..row
    };
    crate::onboard::redact::redact_finding(&mut row);
    row
}

impl JoinedRows {
    /// A tool's row took the place of `row`, whose entry on it is `entry`.
    pub(crate) fn replaced(&mut self, row: &Finding, entry: &FlaggedBy) {
        match made_by_the_reviewer(row) {
            Some(true) => {
                self.reviewers
                    .push(kept_as(row.clone(), entry.site_key.clone()));
            }
            Some(false) => self.checks.push((entry.site_key.clone(), entry.line)),
            None => {}
        }
    }

    /// Whether no row took in another one. A run without any is saved as it always was.
    pub(crate) fn is_empty(&self) -> bool {
        self.reviewers.is_empty() && self.checks.is_empty()
    }

    pub(crate) fn extend(&mut self, more: Self) {
        self.reviewers.extend(more.reviewers);
        self.checks.extend(more.checks);
    }

    /// The reviewer's rows that `host`, a row of a check or a tool, took in. `None` when one of
    /// the rows it took in may be the reviewer's and is not here.
    pub(crate) fn taken_in_by(&self, host: &Finding) -> Option<Vec<&Finding>> {
        let mut rows = Vec::new();
        for entry in host.flagged_by.iter().filter(|by| by.tool.is_none()) {
            let of_the_entry =
                |row: &&Finding| row.site_key == entry.site_key && row.line == entry.line;
            let of_a_check =
                |(key, line): &(String, usize)| *key == entry.site_key && *line == entry.line;
            match self.reviewers.iter().find(of_the_entry) {
                Some(row) => rows.push(row),
                None if self.checks.iter().any(of_a_check) => {}
                None => return None,
            }
        }
        Some(rows)
    }
}

impl ScanLedger {
    pub(crate) fn record_joined(&mut self, joined: JoinedRows) {
        self.joined.extend(joined);
    }

    pub(crate) fn joined(&self) -> &JoinedRows {
        &self.joined
    }

    /// This ledger without the rows kept for the next rescan, which hold a client's code.
    pub(crate) fn without_joined_rows(&self) -> Self {
        Self {
            joined: JoinedRows::default(),
            ..self.clone()
        }
    }
}

#[cfg(test)]
#[path = "joined_tests.rs"]
mod tests;
