//! The comparison of two runs for the operator: what one run found that the other did not.
//!
//! Which problems are the same is not decided here. The pairs come from the shared pairing,
//! [`crate::review_tree::match_runs`], the one `camerata repeatability` and the review tree use:
//! the same repository, file and fingerprint of rule and quoted code at any distance, else the
//! same repository, file and rule within [`crate::repeatability::RUN_MATCH_WINDOW`] lines. This
//! module only words the result. A problem in only one run is never silent: it is listed in the
//! note. The note is for the operator-only folder and is never written into a client file.

use std::collections::{HashMap, HashSet};

use crate::onboard::Finding;

/// One problem that appears in only one of two runs.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DiffEntry {
    pub rule_id: String,
    pub path: String,
    pub line: usize,
    pub severity: String,
    pub title: String,
}

/// A problem both runs hold, rated differently.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SeverityChange {
    pub rule_id: String,
    pub path: String,
    pub line: usize,
    pub title: String,
    /// The severity in run A.
    pub in_a: String,
    /// The severity in run B.
    pub in_b: String,
}

/// The difference between run A and run B.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RunDiff {
    /// Problems present in A and absent from B.
    pub only_in_a: Vec<DiffEntry>,
    /// Problems present in B and absent from A.
    pub only_in_b: Vec<DiffEntry>,
    /// How many problems both runs hold.
    pub in_both: usize,
    /// Problems both runs hold whose severity differs.
    pub severity_changed: Vec<SeverityChange>,
}

impl RunDiff {
    /// Whether the two runs hold the same problems at the same severities.
    pub fn is_empty(&self) -> bool {
        self.only_in_a.is_empty() && self.only_in_b.is_empty() && self.severity_changed.is_empty()
    }
}

fn entry(f: &Finding) -> DiffEntry {
    DiffEntry {
        rule_id: f.rule_id.clone(),
        path: f.path.clone(),
        line: f.line,
        severity: f.severity.clone(),
        title: title_of(f),
    }
}

/// The problem's title: the first line of its explanation, else its quoted code.
fn title_of(f: &Finding) -> String {
    let first = f.detail.lines().next().unwrap_or("").trim();
    if first.is_empty() {
        f.snippet.trim().to_string()
    } else {
        first.to_string()
    }
}

/// Compare the problems of two runs. The pairs are the shared pairing's
/// ([`crate::review_tree::match_runs`]); each pair counts once in [`RunDiff::in_both`] and is
/// listed under [`RunDiff::severity_changed`] when its two severities differ. Every row of
/// either run that is in no pair is listed, in the order the run gives it.
pub fn diff_runs(a: &[Finding], b: &[Finding]) -> RunDiff {
    let matched = crate::review_tree::match_runs(a, b);
    // The same keys `match_runs` gives each row: it computes them with this function on the rows
    // in the order given, before it sorts them. Rows that tie on everything a key reads get
    // their ordinals by that order, so both calls must see the rows in the same order.
    let keys_a = crate::inspections::site_keys_of(a);
    let keys_b = crate::inspections::site_keys_of(b);
    let row_of_b: HashMap<&str, usize> = keys_b
        .iter()
        .enumerate()
        .map(|(i, k)| (k.as_str(), i))
        .collect();
    let partner_of_a: HashMap<&str, usize> = matched
        .exact
        .iter()
        .chain(&matched.moved)
        .filter_map(|l| {
            row_of_b
                .get(l.new_key.as_str())
                .map(|&j| (l.old_key.as_str(), j))
        })
        .collect();
    let mut taken_b: HashSet<usize> = HashSet::new();
    let mut diff = RunDiff::default();
    // A row of A without a partner is listed, never dropped, even if a key went astray.
    for (fa, key) in a.iter().zip(&keys_a) {
        match partner_of_a.get(key.as_str()) {
            Some(&j) if taken_b.insert(j) => {
                diff.in_both += 1;
                let fb = &b[j];
                if fb.severity != fa.severity {
                    diff.severity_changed.push(SeverityChange {
                        rule_id: fa.rule_id.clone(),
                        path: fa.path.clone(),
                        line: fa.line,
                        title: title_of(fa),
                        in_a: fa.severity.clone(),
                        in_b: fb.severity.clone(),
                    });
                }
            }
            _ => diff.only_in_a.push(entry(fa)),
        }
    }
    for (j, fb) in b.iter().enumerate() {
        if !taken_b.contains(&j) {
            diff.only_in_b.push(entry(fb));
        }
    }
    diff
}

fn place(e: &DiffEntry) -> String {
    format!("{} line {}", e.path, e.line)
}

/// The note shown to the operator for a difference between two runs (never silent). Plain words.
/// For the operator-only folder; never written into a client file.
pub fn operator_note(diff: &RunDiff) -> String {
    let mut out = String::from(
        "# Difference between two runs\n\nFor the operator only. This note is never part of a client file.\n\n",
    );
    if diff.is_empty() {
        out.push_str(&format!(
            "The two runs found the same problems at the same severities ({} in each).\n",
            diff.in_both
        ));
        return out;
    }
    out.push_str(&format!(
        "{} problem(s) are in both runs. The rest differ.\n\n",
        diff.in_both
    ));
    if !diff.only_in_a.is_empty() {
        out.push_str(&format!(
            "## Only in the first run ({})\n\nThe second run did not report these.\n\n",
            diff.only_in_a.len()
        ));
        for e in &diff.only_in_a {
            out.push_str(&format!(
                "- {} at {}, rated {}: {}\n",
                e.rule_id,
                place(e),
                e.severity,
                e.title
            ));
        }
        out.push('\n');
    }
    if !diff.only_in_b.is_empty() {
        out.push_str(&format!(
            "## Only in the second run ({})\n\nThe first run did not report these.\n\n",
            diff.only_in_b.len()
        ));
        for e in &diff.only_in_b {
            out.push_str(&format!(
                "- {} at {}, rated {}: {}\n",
                e.rule_id,
                place(e),
                e.severity,
                e.title
            ));
        }
        out.push('\n');
    }
    if !diff.severity_changed.is_empty() {
        out.push_str(&format!(
            "## Rated differently ({})\n\nBoth runs report these, with a different severity.\n\n",
            diff.severity_changed.len()
        ));
        for c in &diff.severity_changed {
            out.push_str(&format!(
                "- {} at {} line {}: {} in the first run, {} in the second: {}\n",
                c.rule_id, c.path, c.line, c.in_a, c.in_b, c.title
            ));
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
#[path = "run_diff_tests.rs"]
mod tests;
