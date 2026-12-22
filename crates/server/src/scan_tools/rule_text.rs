//! Tool rows against the texts of the rules they stand for.
//!
//! ESLint and Ruff report every place of one shape. The rule texts call some of those places
//! correct and some "not determined". [`camerata_checks::text_fit`] answers that for one row;
//! this module applies the answer to a tool's rows: a correct place makes no row, an undecided
//! one is held for a reviewer (`needs_review`), a fault stays as the tool reported it.

use std::collections::HashMap;
use std::path::Path;

use camerata_checks::text_fit::{FileText, Fit};

use crate::onboard::Finding;

/// The word [`Finding::confidence`] carries for a row that waits for a reviewer.
const NEEDS_REVIEW: &str = "needs-review";

/// Hold one row for a reviewer and say what is open.
pub(crate) fn hold_for_review(finding: &mut Finding, open: &str) {
    finding.needs_review = true;
    finding.confidence = Some(NEEDS_REVIEW.to_string());
    finding.detail = format!("{} To be checked by a reader: {open}.", finding.detail);
}

/// The tool's own id as [`FileText::lint_row`] knows it, or `None` for a row of no such rule.
fn lint_of(finding: &Finding) -> Option<&str> {
    match finding.preview_tool.as_deref() {
        Some("eslint" | "ruff") => Some(finding.rule_id.as_str()),
        _ => None,
    }
}

/// Apply the rule texts to `rows`, whose paths are relative to `root`. A file that can't be read
/// keeps its rows as they are.
pub(crate) fn fit_rows_to_rule_texts(root: &Path, rows: Vec<Finding>) -> Vec<Finding> {
    let mut by_file: HashMap<String, Vec<(usize, Finding)>> = HashMap::new();
    let mut kept: Vec<(usize, Finding)> = Vec::new();
    for (at, row) in rows.into_iter().enumerate() {
        if lint_of(&row).is_some() {
            by_file.entry(row.path.clone()).or_default().push((at, row));
        } else {
            kept.push((at, row));
        }
    }
    for (path, rows) in by_file {
        let Ok(source) = std::fs::read_to_string(root.join(&path)) else {
            kept.extend(rows);
            continue;
        };
        let file = FileText::new(&path, &source);
        for (at, mut row) in rows {
            let lint = lint_of(&row).unwrap_or_default();
            match file.lint_row(lint, row.line, &row.detail) {
                Fit::Correct => continue,
                Fit::Unclear(open) => hold_for_review(&mut row, open),
                Fit::Fault => {}
            }
            kept.push((at, row));
        }
    }
    kept.sort_by_key(|(at, _)| *at);
    kept.into_iter().map(|(_, row)| row).collect()
}

/// `prefer-const` answers a question of habit: only a codebase that mixes the two habits is
/// reported. Where at least as many bindings that never change stand under `let` as under
/// `const`, `let` is the habit and no row is made.
pub(crate) fn keep_const_rows_of_a_mixed_codebase(
    rows: Vec<Finding>,
    const_declarations: usize,
) -> Vec<Finding> {
    const LINT: &str = "prefer-const";
    let under_let = rows.iter().filter(|r| r.rule_id == LINT).count();
    if const_declarations > under_let {
        return rows;
    }
    rows.into_iter().filter(|r| r.rule_id != LINT).collect()
}

/// How many `const` declarations the files at `paths` hold, counted by line.
pub(crate) fn count_const_declarations(paths: &[String]) -> usize {
    paths
        .iter()
        .filter_map(|p| std::fs::read_to_string(p).ok())
        .map(|source| {
            source
                .lines()
                .filter(|l| {
                    let l = l.trim_start();
                    let l = l.strip_prefix("export ").unwrap_or(l);
                    l.starts_with("const ") && !l.starts_with("const enum ")
                })
                .count()
        })
        .sum()
}
