//! Tool rows against the texts of the rules they stand for.
//!
//! ESLint, Ruff and Semgrep report every place of one shape. The rule texts call some of those places
//! correct and some "not determined". [`camerata_checks::text_fit`] answers that for one row;
//! this module applies the answer to a tool's rows: a correct place makes no row, an undecided
//! one is held for a reviewer (`needs_review`), a fault stays as the tool reported it.

use std::collections::HashMap;
use std::path::Path;

use camerata_checks::text_fit::{FileText, Fit};

use crate::onboard::Finding;

/// The word [`Finding::confidence`] carries for a row that waits for a reviewer.
const NEEDS_REVIEW: &str = "needs-review";

/// Stands in the detail of a row between what the check says and what is open.
const OPEN_MARK: &str = " To be checked by a reader: ";

/// `source` was folded into `row`, both of one rule at one place. A check that has followed the
/// value (a taint search) and is not in doubt answers what the held row left open.
pub(crate) fn settle_open_question(row: &mut Finding, source: &Finding) {
    if source.needs_review || !row.needs_review {
        return;
    }
    if let Some(at) = row.detail.find(OPEN_MARK) {
        row.detail.truncate(at);
        row.needs_review = false;
        row.confidence = None;
    }
}

/// Hold one row for a reviewer and say what is open.
pub(crate) fn hold_for_review(finding: &mut Finding, open: &str) {
    finding.needs_review = true;
    finding.confidence = Some(NEEDS_REVIEW.to_string());
    finding.detail = format!("{}{OPEN_MARK}{open}.", finding.detail);
}

/// Whether [`fit_of`] has a reader for the rows of this tool.
fn has_reader(finding: &Finding) -> bool {
    matches!(
        finding.preview_tool.as_deref(),
        Some("eslint" | "ruff" | "semgrep")
    )
}

fn fit_of(file: &FileText, row: &Finding) -> Fit {
    if row.preview_tool.as_deref() == Some("semgrep") {
        file.semgrep_row(&row.rule_id, row.line)
    } else {
        file.lint_row(&row.rule_id, row.line, &row.detail)
    }
}

/// Give one row the answer of its rule's text. `None` when the text calls the place correct.
pub(crate) fn apply_fit(mut row: Finding, fit: Fit) -> Option<Finding> {
    match fit {
        Fit::Correct => return None,
        Fit::Unclear(open) => hold_for_review(&mut row, open),
        Fit::Low(why) => {
            row.severity = "low".to_string();
            row.detail = format!("{} Low: {why}.", row.detail);
        }
        Fit::Fault => {}
    }
    Some(row)
}

/// Apply the rule texts to `rows`, whose paths are relative to `root`. A file that can't be read
/// keeps its rows as they are.
pub(crate) fn fit_rows_to_rule_texts(root: &Path, rows: Vec<Finding>) -> Vec<Finding> {
    let mut by_file: HashMap<String, Vec<(usize, Finding)>> = HashMap::new();
    let mut kept: Vec<(usize, Finding)> = Vec::new();
    for (at, row) in rows.into_iter().enumerate() {
        if has_reader(&row) {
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
        for (at, row) in rows {
            let fit = fit_of(&file, &row);
            kept.extend(apply_fit(row, fit).map(|row| (at, row)));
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
