//! The data of the report's pages (#445): one or two pages the client can hand on, and an annex
//! when the list is long. The template only lays it out; every sentence is made here.

use serde::{Deserialize, Serialize};

use super::claim::claim;
use super::evidence::CheckedBy;
use super::facts::{Facts, StatusCounts};
use super::review::{Reviewed, ReviewedProblem};
use super::statuses::{FixStatus, NewProblem, PlaceOutcome, ProblemStatus};
use crate::reinspection::earlier::naming::long_day;

/// Critical and high problems the first two pages list. More go on the annex page.
pub const MAIN_ROWS: usize = 25;

/// Who the report is for and from. Resolved by the caller as for the inspection report.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Names {
    pub client_name: String,
    pub brand: Option<String>,
    pub prepared_by: String,
}

/// One repository and the commit each inspection read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoLine {
    pub name: String,
    pub original_commit: String,
    pub final_commit: String,
}

/// A cell of a counts table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Count {
    pub label: String,
    pub count: usize,
}

/// One critical or high problem of the original report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedProblem {
    /// The id the original package prints for it.
    pub id: String,
    pub severity: String,
    /// The headline of the original report, word for word.
    pub headline: String,
    pub place: String,
    pub status: String,
    /// Where it is now, or why it is not confirmed.
    pub detail: String,
    /// What the client had decided, for one that is not fixed.
    pub decision: String,
}

/// A new critical or high problem.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedNew {
    pub severity: String,
    pub headline: String,
    pub place: String,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cover {
    pub brand: Option<String>,
    pub client_name: String,
    /// When the report was made, in the form the PDF's own time is read from.
    pub generated_at: String,
}

/// Everything the template prints. See the module docs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Page {
    pub cover: Cover,
    pub brand_mark: bool,
    /// Marks every page as an example made from made-up data.
    pub example: bool,
    pub original_date: String,
    pub final_date: String,
    /// The original package's SHA-256: which report "the original report" is.
    pub original_package: String,
    pub repos: Vec<RepoLine>,
    pub claim: Vec<String>,
    pub original_counts: Vec<Count>,
    pub major_counts: Vec<Count>,
    pub problems: Vec<ListedProblem>,
    pub new_problems: Vec<ListedNew>,
    /// How many of `problems` and `new_problems`, in this order, the first two pages list.
    pub main_rows: usize,
    pub remaining: Vec<String>,
    pub checked: Vec<String>,
    pub prepared: String,
    pub confidential: String,
    pub facts: Facts,
}

/// "2 critical" style counts for a table.
fn counts(facts: &Facts) -> Vec<Count> {
    let o = &facts.original;
    [
        ("Critical", o.critical),
        ("High", o.high),
        ("Medium", o.medium),
        ("Low", o.low),
        ("Total", o.total()),
    ]
    .map(|(label, count)| Count {
        label: label.to_string(),
        count,
    })
    .to_vec()
}

fn status_counts(counts: &StatusCounts) -> Vec<Count> {
    FixStatus::ALL
        .map(|status| Count {
            label: status.word().to_string(),
            count: counts.of(status),
        })
        .to_vec()
}

/// Beside a status the owner corrected.
const SET_BY_THE_REVIEWER: &str = "Set by the reviewer after reading the code.";

/// How many reasons are printed beside a problem that is not confirmed.
const REASONS: usize = 3;

/// Beside a dependency advisory.
const ADVISORY: &str = "Dependency advisory.";

/// How many commits the report is about, as the claim names them.
#[must_use]
pub fn commit_name(reviewed: &Reviewed) -> String {
    match reviewed.verification.original.repos.as_slice() {
        [one] => format!("commit {}", one.to.short()),
        _ => "the final commits listed above".to_string(),
    }
}

/// The sentence behind a status. A status the owner set has always one: the evidence often has
/// no words for it.
fn detail(problem: &ReviewedProblem, several: bool) -> String {
    let said = status_detail(problem, several);
    // It is on the list and not in the counts of the problems above it.
    if problem.found.is_advisory() {
        format!("{ADVISORY} {said}").trim_end().to_string()
    } else {
        said
    }
}

fn status_detail(problem: &ReviewedProblem, several: bool) -> String {
    let from_evidence = evidence_detail(problem, several);
    let own_reason = problem.status == FixStatus::NotConfirmed || from_evidence.is_empty();
    if problem.corrected && own_reason {
        SET_BY_THE_REVIEWER.to_string()
    } else {
        from_evidence
    }
}

fn evidence_detail(problem: &ReviewedProblem, several: bool) -> String {
    let now: Vec<String> = problem
        .found
        .now_at()
        .into_iter()
        .map(|p| p.shown(several))
        .collect();
    let now = crate::report_export::counts_prose::join_and(&now);
    match problem.status {
        FixStatus::Fixed => {
            let removed = problem
                .found
                .places
                .iter()
                .all(|p| p.outcome == PlaceOutcome::FileRemoved);
            if removed {
                "The file was removed.".to_string()
            } else {
                String::new()
            }
        }
        // The owner corrected it to open; no place is known.
        FixStatus::StillOpen | FixStatus::Moved | FixStatus::Regressed if now.is_empty() => {
            String::new()
        }
        FixStatus::StillOpen => format!("At {now}."),
        FixStatus::Moved => format!("Still open, now at {now}."),
        FixStatus::Regressed => format!("Fixed before, and in the code again at {now}."),
        FixStatus::NotConfirmed => reasons(&problem.found, several),
    }
}

/// The first [`REASONS`] reasons why `problem` is not confirmed, and how many more there are. The
/// owner reads all of them in the review.
fn reasons(problem: &ProblemStatus, several: bool) -> String {
    let all = problem.reasons();
    let mut out: Vec<String> = all
        .iter()
        .take(REASONS)
        .map(|(at, why)| problem.about(at, &why.sentence(), several))
        .collect();
    match all.len().saturating_sub(REASONS) {
        0 => {}
        1 => out.push("There is 1 more reason.".to_string()),
        n => out.push(format!("There are {n} more reasons.")),
    }
    out.join(" ")
}

fn listed(problem: &ReviewedProblem, several: bool) -> ListedProblem {
    let decision = problem.found.decision.as_ref();
    ListedProblem {
        id: problem.found.row.0.clone(),
        severity: problem.found.severity.word().to_string(),
        headline: problem.found.headline.clone(),
        place: problem
            .found
            .places
            .first()
            .map(|p| p.original.shown(several))
            .unwrap_or_default(),
        status: problem.status.word().to_string(),
        detail: detail(problem, several),
        decision: decision
            .filter(|d| problem.status != FixStatus::Fixed && d.agreed_not_to_fix())
            .map(|d| d.label.clone())
            .unwrap_or_default(),
    }
}

fn listed_new(new: &NewProblem, several: bool) -> ListedNew {
    let mut detail = if new.in_changed_file {
        "In a file that changed.".to_string()
    } else {
        "In a file that did not change.".to_string()
    };
    if new.copy_of.is_some() {
        detail.push_str(" The same code as a problem in the original report.");
    }
    if let Some(severity) = new.matched {
        detail.push_str(&format!(
            " Matched to a problem that the original report lists as {}.",
            severity.word()
        ));
    }
    ListedNew {
        severity: new.severity.word().to_string(),
        headline: new.headline.clone(),
        place: new.at.shown(several),
        detail,
    }
}

/// `1 problem`, `2 problems`.
fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn remaining(facts: &Facts) -> Vec<String> {
    let r = &facts.remaining;
    let left = r.to_fix + r.fix_later + r.accepted_risk;
    let o = &facts.other;
    let mut out = Vec::new();
    if o.total() > 0 {
        out.push(format!(
            "{} in the original report: {} fixed, {} open and {} not confirmed.",
            count(
                o.total(),
                "medium or low problem",
                "medium and low problems"
            ),
            o.fixed,
            o.open(),
            o.not_confirmed
        ));
    }
    if left > 0 {
        let parts: Vec<String> = [
            (r.to_fix, "to be fixed"),
            (r.fix_later, "planned for later"),
            (r.accepted_risk, "accepted by the client"),
        ]
        .into_iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, words)| format!("{n} {words}"))
        .collect();
        out.push(format!(
            "The {} of any severity not shown as fixed: {}.",
            count(left, "problem", "problems"),
            crate::report_export::counts_prose::join_and(&parts)
        ));
    }
    let minor = facts.new.medium + facts.new.low;
    if minor > 0 {
        out.push(format!(
            "The inspection also found {}.",
            count(
                minor,
                "new medium or low problem",
                "new medium and low problems"
            )
        ));
    }
    if out.is_empty() {
        out.push(
            if facts.original.total() > 0 {
                "Every problem in the original report is fixed."
            } else {
                "The original report listed no problems."
            }
            .to_string(),
        );
    }
    let apart = facts.advisories();
    if apart.total() > 0 {
        out.push(format!(
            "The original report lists {} separately: {} fixed, {} open and {} not confirmed.",
            count(
                apart.total(),
                "dependency advisory",
                "dependency advisories"
            ),
            apart.fixed,
            apart.open(),
            apart.not_confirmed
        ));
    }
    out
}

fn checked(reviewed: &Reviewed, facts: &Facts) -> Vec<String> {
    let asked = reviewed
        .problems
        .iter()
        .flat_map(|p| &p.found.places)
        .filter_map(|p| p.answer.as_ref())
        .fold((0, 0), |(asked, again), a| match a.by {
            CheckedBy::Question => (asked + 1, again),
            CheckedBy::SameCheckAgain => (asked, again + 1),
        });
    let mut out = vec![
        "A problem is shown as fixed only when its original place was read in full at the final \
         commit and a direct check says that the fault is gone, or when its file was removed."
            .to_string(),
        format!(
            "Direct checks: {} by a question about that one problem, {} by running the same \
             check again.",
            asked.0, asked.1
        ),
        format!(
            "Changed files read in full: {} of {}.",
            facts.changed_files - facts.changed_not_read,
            facts.changed_files
        ),
    ];
    let rules = &reviewed.verification.rules;
    out.push(if facts.same_rules {
        format!(
            "Rule library: the same as in the original inspection ({}).",
            short_digest(&rules.digest)
        )
    } else if rules.same_as(&reviewed.verification.original) {
        format!(
            "Rule library: the one of the original inspection ({}), but {} not used as before.",
            short_digest(&rules.digest),
            count(facts.rules_changed, "rule was", "rules were")
        )
    } else {
        format!(
            "Rule library: {} (not the one of the original inspection, {}).",
            short_digest(&rules.digest),
            short_digest(
                reviewed
                    .verification
                    .original
                    .rule_digest
                    .as_deref()
                    .unwrap_or("not kept")
            )
        )
    });
    out
}

/// The first 12 characters after `sha256:`, as the page prints a digest.
fn short_digest(digest: &str) -> String {
    digest
        .strip_prefix("sha256:")
        .unwrap_or(digest)
        .chars()
        .take(12)
        .collect()
}

/// The page of `reviewed`, made at `now`, with `main_rows` rows before the annex.
#[must_use]
pub fn build(
    reviewed: &Reviewed,
    names: &Names,
    now: chrono::DateTime<chrono::Utc>,
    example: bool,
    main_rows: usize,
) -> Page {
    let facts = Facts::of(reviewed);
    let original = &reviewed.verification.original;
    let several = original.repos.len() > 1;
    let today = now.format("%Y-%m-%d").to_string();
    let mut major: Vec<&ReviewedProblem> = reviewed
        .problems
        .iter()
        .filter(|p| p.found.severity.is_major())
        .collect();
    // The worst first; what is not fixed before what is.
    major.sort_by_key(|p| (p.found.severity, p.status == FixStatus::Fixed));
    let client = names.client_name.trim();
    Page {
        cover: Cover {
            brand: names.brand.clone(),
            client_name: client.to_string(),
            generated_at: now
                .format(crate::report_export::GENERATED_AT_FORMAT)
                .to_string(),
        },
        brand_mark: crate::report_export::brand_kit_matches(names.brand.as_deref()),
        example,
        original_date: long_day(&original.inspected_at),
        final_date: long_day(&reviewed.verification.inspected_at),
        original_package: original.package.0.clone(),
        repos: original
            .repos
            .iter()
            .map(|pair| RepoLine {
                name: pair.repo.clone(),
                original_commit: pair.from.short().to_string(),
                final_commit: pair.to.short().to_string(),
            })
            .collect(),
        claim: claim(&facts, &commit_name(reviewed)),
        original_counts: counts(&facts),
        major_counts: status_counts(&facts.major),
        problems: major.iter().map(|p| listed(p, several)).collect(),
        new_problems: reviewed
            .new_problems()
            .into_iter()
            .filter(|n| n.severity.is_major())
            .map(|n| listed_new(n, several))
            .collect(),
        main_rows,
        remaining: remaining(&facts),
        checked: checked(reviewed, &facts),
        prepared: format!(
            "Prepared and reviewed by {} on {}.",
            names.prepared_by.trim(),
            long_day(&today)
        ),
        confidential: if client.is_empty() {
            String::new()
        } else {
            format!("Prepared for {client} on {}", long_day(&today))
        },
        facts,
    }
}

#[cfg(test)]
#[path = "page_tests.rs"]
mod tests;
