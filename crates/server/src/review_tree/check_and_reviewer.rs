//! One problem, reported by a check and by the reviewer under the same rule.
//!
//! The check names the line it matched. The reviewer names a line or a run of lines, and quotes
//! what it read, often over several lines or with parts left out. Such a quote is not one piece of
//! the file, so the row does not count as located and the collapse by identity
//! ([`super::collapse`]) never looks at it, even on the check's own line. Here the two are joined
//! by what they say of themselves: the same rule, and the check's line inside the lines the
//! reviewer's row covers.
//!
//! What keeps two problems two rows:
//!
//! - a row whose quote is not in the file where the row stands is joined to nothing: the evidence
//!   check holds it for a person, and folded into a check's row its words and its severity would
//!   pass unseen ([`crate::onboard::evidence_check::quotes_are_found`]);
//! - a row that covers several places the check reports is joined to none of them, unless it stands
//!   on the line of one;
//! - a check's row takes in one row of the reviewer here, never a second one;
//! - two secrets off the same line are one only when both quotes show the same credential, and two
//!   quotes that show different ones are not joined here on the same line either;
//! - rows whose detectors named different objects stay apart off the same line;
//! - a row held for review is never joined to an asserted one
//!   ([`crate::ai_audit::kinds_merge_compatible`]).

use std::collections::{BTreeMap, HashSet};

use super::collapse::UnionFind;
use super::mapping::is_external_tool_row;
use crate::ai_audit::agent_finder::reply::{
    FINDER_BUSINESS_CAPTURE, FINDER_END_LINE_CAPTURE, FINDER_UNSURE_WHY_CAPTURE, FINDER_WHY_CAPTURE,
};
use crate::ai_audit::{
    credential_fingerprints, finding_origin, is_secret_rule, kind_actionability_rank,
    kinds_merge_compatible, normalized_capture_values, same_credential, shared_captured_object,
    title_and_explanation, Origin, HEADLINE_SEP,
};
use crate::conventions::row_range;
use crate::onboard::evidence_check::{is_marked_model_written, quotes_are_found};
use crate::onboard::Finding;

/// What a reviewer's row says beside its title and explanation. The row that takes it in keeps
/// these where it has none of its own.
pub(crate) const REVIEWER_WORDS_CAPTURES: &[&str] = &[
    FINDER_END_LINE_CAPTURE,
    FINDER_WHY_CAPTURE,
    FINDER_BUSINESS_CAPTURE,
    FINDER_UNSURE_WHY_CAPTURE,
];

fn is_reviewers(f: &Finding) -> bool {
    is_marked_model_written(f) || finding_origin(f) != Origin::Deterministic
}

fn may_join(f: &Finding) -> bool {
    f.all_calls.is_none() && f.line != 0 && kind_actionability_rank(f) != 0
}

/// Whether the row of a check and a row of the reviewer that covers its line are one problem.
fn is_one_problem(check: &Finding, reviewers: &Finding) -> bool {
    if !kinds_merge_compatible(check, reviewers) {
        return false;
    }
    let on_its_line = check.line == reviewers.line;
    if is_secret_rule(&check.rule_id) {
        return same_credential(check, reviewers) && !shows_another_credential(check, reviewers);
    }
    on_its_line
        || normalized_capture_values(check).is_empty()
        || normalized_capture_values(reviewers).is_empty()
        || shared_captured_object(check, reviewers)
}

fn shows_another_credential(a: &Finding, b: &Finding) -> bool {
    let (a, b) = (credential_fingerprints(a), credential_fingerprints(b));
    !a.is_empty() && !b.is_empty() && a.is_disjoint(&b)
}

/// Join each reviewer's row to the check's row of the same rule it is about, where the collapse by
/// identity left them apart. Linear: rows are bucketed by repo, file and rule. `files` are the
/// ones the quotes are looked for in; without them only a row that is located counts as quoting
/// its file.
pub(super) fn join_checks_and_reviewers(
    findings: &[Finding],
    files: Option<&[(String, String)]>,
    uf: &mut UnionFind,
) {
    #[derive(Default)]
    struct Rows {
        checks: Vec<usize>,
        reviewers: Vec<usize>,
    }
    let mut buckets: BTreeMap<(&str, &str, String), Rows> = BTreeMap::new();
    for (i, f) in findings.iter().enumerate().filter(|(_, f)| may_join(f)) {
        let rows = buckets
            .entry((&f.repo, &f.path, f.rule_id.to_ascii_uppercase()))
            .or_default();
        if is_reviewers(f) {
            rows.reviewers.push(i);
        } else if f.located && !is_external_tool_row(f) {
            rows.checks.push(i);
        }
    }
    buckets.retain(|_, rows| !rows.checks.is_empty() && !rows.reviewers.is_empty());
    let asked: Vec<usize> = buckets.values().flat_map(|r| r.reviewers.clone()).collect();
    let quoted: HashSet<usize> = match files {
        Some(files) => {
            let rows: Vec<&Finding> = asked.iter().map(|&i| &findings[i]).collect();
            let found = quotes_are_found(&rows, files);
            let found = asked.iter().zip(found).filter(|(_, found)| *found);
            found.map(|(&i, _)| i).collect()
        }
        None => asked.into_iter().filter(|&i| findings[i].located).collect(),
    };
    for Rows {
        mut checks,
        mut reviewers,
    } in buckets.into_values()
    {
        checks.sort_by_key(|&i| (findings[i].line, i));
        // A row on the check's own line comes before one that only covers it.
        let on_a_line = |i: usize| {
            checks
                .binary_search_by_key(&findings[i].line, |&c| findings[c].line)
                .is_ok()
        };
        reviewers.sort_by_key(|&i| (!on_a_line(i), findings[i].line, i));
        let mut with_check: HashSet<usize> = checks.iter().map(|&i| uf.find(i)).collect();
        let mut with_reviewer: HashSet<usize> = reviewers.iter().map(|&i| uf.find(i)).collect();
        for r in reviewers {
            #[cfg(test)]
            super::work_count::tick(super::work_count::Site::CollapseFollower);
            let root = uf.find(r);
            if with_check.contains(&root) || !quoted.contains(&r) {
                continue;
            }
            let (from, to) = row_range(&findings[r]);
            let first = checks.partition_point(|&c| findings[c].line < from);
            let last = checks.partition_point(|&c| findings[c].line <= to);
            let on_its_line = checks.partition_point(|&c| findings[c].line <= from);
            // The checks on its own line; without one, the only one it covers.
            let candidates = match (&checks[first..on_its_line], &checks[first..last]) {
                ([], [only]) => std::slice::from_ref(only),
                (on_line, _) => on_line,
            };
            let about = candidates.iter().copied().find(|&check| {
                !with_reviewer.contains(&uf.find(check))
                    && is_one_problem(&findings[check], &findings[r])
            });
            if let Some(check) = about {
                uf.union(check, r);
                with_check.insert(uf.find(check));
                with_reviewer.insert(uf.find(check));
            }
        }
    }
}

/// When a check's row and a reviewer's row of one rule become one, the row that is left keeps the
/// explanation of the other behind its own text, and what the other says beside it. A check's text
/// is its rule's, so without this the reviewer's reasons would be gone.
pub(super) fn carry_words(row: &mut Finding, source: &Finding) {
    if !row.rule_id.eq_ignore_ascii_case(&source.rule_id)
        || is_reviewers(row)
        || !is_reviewers(source)
    {
        return;
    }
    let (_, explanation) = title_and_explanation(source);
    if !explanation.is_empty() && !row.detail.contains(explanation) {
        let own = title_and_explanation(row);
        let between = if own.0.is_empty() {
            HEADLINE_SEP
        } else {
            "\n\n"
        };
        row.detail = format!("{}{between}{explanation}", row.detail.trim_end());
    }
    for key in REVIEWER_WORDS_CAPTURES {
        if let Some(said) = source.captures.get(*key) {
            row.captures
                .entry((*key).to_string())
                .or_insert_with(|| said.clone());
        }
    }
}
