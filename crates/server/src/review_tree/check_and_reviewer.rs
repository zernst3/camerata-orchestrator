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
//!   pass unseen ([`crate::onboard::evidence_check::quoted_lines`]);
//! - a row that was moved to where its quote starts goes by the lines the reviewer named
//!   ([`lines_covered`]): the line it stands on now is not one the reviewer named;
//! - a row that covers several places the check reports is joined to none of them, unless it stands
//!   on the line of one;
//! - a row whose quote starts below the first line the reviewer named, without the check's line in
//!   it, is about something else inside these lines ([`Quote::allows`]);
//! - a check's row takes in one row of the reviewer here, never a second one;
//! - two secrets off the same line are one only when both quotes show the same credential, or when
//!   the reviewer's quote holds the check's line and no other place of the check; two quotes that
//!   show different ones are not joined here on the same line either;
//! - the engine's own row about a place that departs is no row of a check for a problem that the
//!   finder wrote. For a fault that the rule's text names, neither is a check's row that is already one
//!   with it;
//! - rows whose detectors named different objects stay apart off the same line;
//! - a row held for review is never joined to an asserted one
//!   ([`crate::ai_audit::kinds_merge_compatible`]).

use std::collections::{BTreeMap, HashMap, HashSet};

use super::collapse::UnionFind;
use super::mapping::is_external_tool_row;
use crate::ai_audit::agent_finder::reply::{
    FINDER_BUSINESS_CAPTURE, FINDER_END_LINE_CAPTURE, FINDER_NAMED_FAULT_CAPTURE,
    FINDER_START_LINE_CAPTURE, FINDER_UNSURE_WHY_CAPTURE, FINDER_WHY_CAPTURE,
};
use crate::ai_audit::{
    credential_fingerprints, dedup_snippet_key, finding_origin, is_secret_rule,
    kind_actionability_rank, kinds_merge_compatible, normalized_capture_values, same_credential,
    shared_captured_object, title_and_explanation, told_line, Origin, HEADLINE_SEP,
};
use crate::conventions::{
    is_engine_departure, is_named_fault_of, is_the_finders_problem, row_range,
};
use crate::onboard::evidence_check::{
    is_marked_model_written, quoted_lines, EVIDENCE_WINDOW_LINES,
};
use crate::onboard::Finding;

/// What a reviewer's row says beside its title and explanation. The row that takes it in keeps
/// these where it has none of its own. The line a moved row was named at is not among them: the
/// check's row was never moved.
pub(crate) const REVIEWER_WORDS_CAPTURES: &[&str] = &[
    FINDER_START_LINE_CAPTURE,
    FINDER_END_LINE_CAPTURE,
    FINDER_WHY_CAPTURE,
    FINDER_BUSINESS_CAPTURE,
    FINDER_UNSURE_WHY_CAPTURE,
    // That the rule's text names the fault. The engine's row about a departing place is told apart
    // from such a fault, and a check's row that is one with it is no deviation either.
    FINDER_NAMED_FAULT_CAPTURE,
    // What the reviewer left open, and what following it back showed.
    crate::trace_questions::record::TRACED_CAPTURE,
];

fn is_reviewers(f: &Finding) -> bool {
    is_marked_model_written(f) || finding_origin(f) != Origin::Deterministic
}

fn may_join(f: &Finding) -> bool {
    f.all_calls.is_none() && f.line != 0 && kind_actionability_rank(f) != 0
}

/// Whether a row still stands on the line the reviewer named. One that was moved to where its quote
/// starts has no line of its own.
fn is_on_its_line(reviewers: &Finding) -> bool {
    told_line(reviewers) == reviewers.line
}

/// The lines a check's row may stand on to be one with a row of the reviewer: the lines the
/// reviewer named, with the first line of the quote when it starts close to them. `None` when the
/// quote stands further off, so the row's own two places do not agree.
fn lines_covered(reviewers: &Finding) -> Option<(usize, usize)> {
    let (from, to) = row_range(reviewers);
    let told = told_line(reviewers);
    if is_on_its_line(reviewers) || from == told {
        return Some((from, to));
    }
    // The end line was moved along with the line.
    let told_end = told + (to - reviewers.line);
    (told.abs_diff(reviewers.line) <= EVIDENCE_WINDOW_LINES)
        .then(|| (told.min(reviewers.line), told_end.max(reviewers.line)))
}

/// The first and the last line a reviewer's quote covers in its file.
#[derive(Clone, Copy)]
struct Quote {
    from: usize,
    to: usize,
}

impl Quote {
    /// Whether the quote shows the check's line. A line that the reviewer left out with dots
    /// stands between the quoted ones and is not shown, unless the check's own quote is there.
    fn shows(self, check: &Finding, reviewers: &Finding) -> bool {
        let is_gap = |line: &str| matches!(line.trim(), "..." | "\u{2026}");
        let code = dedup_snippet_key(&check.snippet);
        (self.from..=self.to).contains(&check.line)
            && (!reviewers.snippet.lines().any(is_gap)
                || (!code.is_empty() && dedup_snippet_key(&reviewers.snippet).contains(&code)))
    }

    /// Whether the quote leaves it open that the row is about the check's line: it shows the line,
    /// or it is the head of the lines the reviewer named, which start at `named`.
    fn allows(self, check: &Finding, reviewers: &Finding, named: usize) -> bool {
        self.from <= named || self.shows(check, reviewers)
    }
}

/// Whether the row of a check and a row of the reviewer that covers its line are one problem.
/// `shown_alone` says that the reviewer's quote shows the check's line and no other place of the
/// check. For two secrets that proves the credential, also when no part of its value is shown.
fn is_one_problem(check: &Finding, reviewers: &Finding, shown_alone: bool) -> bool {
    if !kinds_merge_compatible(check, reviewers) {
        return false;
    }
    let on_its_line = check.line == reviewers.line && is_on_its_line(reviewers);
    if is_secret_rule(&check.rule_id) {
        return (shown_alone || same_credential(check, reviewers))
            && !shows_another_credential(check, reviewers);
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
    let quotes: HashMap<usize, Quote> = match files {
        Some(files) => {
            let rows: Vec<&Finding> = asked.iter().map(|&i| &findings[i]).collect();
            let found = asked.iter().zip(quoted_lines(&rows, files));
            found
                .filter_map(|(&i, lines)| lines.map(|(from, to)| (i, Quote { from, to })))
                .collect()
        }
        // Where the quote ends is not known here.
        None => asked
            .into_iter()
            .filter(|&i| findings[i].located)
            .map(|i| {
                let line = findings[i].line;
                let quote = Quote {
                    from: line,
                    to: line,
                };
                (i, quote)
            })
            .collect(),
    };
    for Rows {
        mut checks,
        mut reviewers,
    } in buckets.into_values()
    {
        checks.sort_by_key(|&i| (findings[i].line, i));
        // A row on the check's own line comes before one that only covers it.
        let on_a_line = |i: usize| {
            is_on_its_line(&findings[i])
                && checks
                    .binary_search_by_key(&findings[i].line, |&c| findings[c].line)
                    .is_ok()
        };
        reviewers.sort_by_key(|&i| (!on_a_line(i), findings[i].line, i));
        let mut with_check: HashSet<usize> = checks.iter().map(|&i| uf.find(i)).collect();
        let mut with_reviewer: HashSet<usize> = reviewers.iter().map(|&i| uf.find(i)).collect();
        let mut with_note: HashSet<usize> = (checks.iter())
            .filter(|&&i| is_engine_departure(&findings[i]))
            .map(|&i| uf.find(i))
            .collect();
        // The rows that a check itself wrote. The engine's note, when it is one with such a row, is
        // not the one that stays.
        let mut with_own_check: HashSet<usize> = (checks.iter())
            .filter(|&&i| !is_engine_departure(&findings[i]))
            .map(|&i| uf.find(i))
            .collect();
        for r in reviewers {
            #[cfg(test)]
            super::work_count::tick(super::work_count::Site::CollapseFollower);
            let root = uf.find(r);
            let is_named = is_named_fault_of(&findings[r], &findings[r].rule_id);
            let is_written = is_the_finders_problem(&findings[r]);
            if with_check.contains(&root) {
                continue;
            }
            let Some(quote) = quotes.get(&r) else {
                continue;
            };
            let Some((from, to)) = lines_covered(&findings[r]) else {
                continue;
            };
            let up_to = |line: usize| checks.partition_point(|&c| findings[c].line <= line);
            let before = |line: usize| checks.partition_point(|&c| findings[c].line < line);
            // The checks on its own line; without one, the only one it covers.
            let own = findings[r].line;
            let candidates = match &checks[before(from)..up_to(to)] {
                [only] => std::slice::from_ref(only),
                _ if on_a_line(r) => &checks[before(own)..up_to(own)],
                _ => &[],
            };
            let quoted_checks = before(quote.to + 1).saturating_sub(before(quote.from));
            let about = candidates.iter().copied().find(|&i| {
                let (check, reviewers) = (&findings[i], &findings[r]);
                let shown_alone = quoted_checks == 1 && quote.shows(check, reviewers);
                let root = uf.find(i);
                let is_a_note = with_note.contains(&root)
                    && (is_named || (is_written && !with_own_check.contains(&root)));
                !with_reviewer.contains(&root)
                    && !is_a_note
                    && quote.allows(check, reviewers, from)
                    && is_one_problem(check, reviewers, shown_alone)
            });
            if let Some(check) = about {
                let root = uf.find(check);
                let (has_note, has_check) =
                    (with_note.contains(&root), with_own_check.contains(&root));
                uf.union(check, r);
                if has_note {
                    with_note.insert(uf.find(check));
                }
                if has_check {
                    with_own_check.insert(uf.find(check));
                }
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
    // The engine's own row at a place that is always wrong waits because nobody looked at the place.
    // The check did, so that is no reason for the row that is left.
    let was_only_counted = crate::conventions::is_wrong_way_row(source);
    for key in REVIEWER_WORDS_CAPTURES {
        if was_only_counted && *key == FINDER_UNSURE_WHY_CAPTURE {
            continue;
        }
        if let Some(said) = source.captures.get(*key) {
            row.captures
                .entry((*key).to_string())
                .or_insert_with(|| said.clone());
        }
    }
}
