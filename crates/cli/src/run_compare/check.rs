//! Which runs may be compared. Two runs say something about two answers only when they read the
//! same code with the same rules and both finished; every other difference between them would be
//! counted as a difference between the answers. Another model or another backend is allowed: that
//! is what the comparison is for.

use std::collections::BTreeSet;

use camerata_server::ai_audit::FailureClass;
use camerata_server::run_store::{PartKind, PartStatus, RepoRecord, RunStatus};

use crate::arch_proof::proof::same_run;

use super::load::LoadedRun;
use super::CompareError;

/// Check every run, then every run against the first.
pub fn check(runs: &[LoadedRun]) -> Result<(), CompareError> {
    for (i, second) in runs.iter().enumerate() {
        for first in &runs[..i] {
            if let Some(why) = same_run(&first.input, &second.input) {
                return Err(CompareError::SameRun {
                    first: first.name(),
                    second: second.name(),
                    why,
                });
            }
        }
    }
    for run in runs {
        if let Some(problem) = unfinished(run) {
            return Err(CompareError::Unfinished {
                run: run.name(),
                problem,
            });
        }
    }
    let Some((first, others)) = runs.split_first() else {
        return Ok(());
    };
    for second in others {
        let problem = other_code(first, second)
            .or_else(|| other_library(first, second))
            .or_else(|| other_rules(first, second));
        if let Some(problem) = problem {
            return Err(CompareError::NotAlike {
                first: first.name(),
                second: second.name(),
                problem,
            });
        }
    }
    Ok(())
}

/// Why the run is not finished, when it is not. A run that reached its end with a failed part is
/// finished: the part is shown above the numbers. One that stopped half way (a spend limit, an
/// outage, a kill) or that never had an answer from the AI review is not.
fn unfinished(run: &LoadedRun) -> Option<String> {
    let (report, record) = (&run.report, &run.record);
    if record.status == RunStatus::Running {
        return Some("it is still running, or it was stopped before its end".to_string());
    }
    if let Some(why) = report
        .ai_error
        .as_ref()
        .or(report.ai_blocked_reason.as_ref())
    {
        return Some(format!("its AI review did not run ({why})"));
    }
    if let Some((repo, why)) = report.repos_not_inspected.first() {
        return Some(format!("{repo} was not inspected ({why})"));
    }
    let stopped = |class| matches!(class, FailureClass::SpendLimit | FailureClass::OutageStop);
    if report.ledger.is_cost_capped()
        || report.ledger.is_outage_stopped()
        || report.failed_passes.iter().any(|p| stopped(p.class))
    {
        return Some(match record.incomplete_reasons.first() {
            Some(reason) => format!("it stopped before its end ({reason})"),
            None => "a spend limit or an outage stopped it before its end".to_string(),
        });
    }
    record
        .plan
        .iter()
        .filter(|p| p.kind != PartKind::Export)
        .find(|p| matches!(p.status, PartStatus::Pending | PartStatus::Running))
        .map(|p| {
            let of = if p.repo.is_empty() {
                String::new()
            } else {
                format!(" of {}", p.repo)
            };
            format!("the part \"{}\"{of} did not run", p.kind.label())
        })
}

/// Whether two records of one repository stand for the same files: both clean at the same
/// commit, or the same uncommitted changes. An inspection can leave files behind, so the state one
/// run left counts as well, as it does for a resume.
fn same_tree(a: &RepoRecord, b: &RepoRecord) -> bool {
    let left = |r: &RepoRecord, digest: &str| {
        r.tree_at_start == digest || r.tree_at_end.as_deref() == Some(digest)
    };
    (a.clean && b.clean) || left(a, &b.tree_at_start) || left(b, &a.tree_at_start)
}

/// How the code the two runs read differs, when it does.
fn other_code(a: &LoadedRun, b: &LoadedRun) -> Option<String> {
    let names = |r: &LoadedRun| -> BTreeSet<String> {
        r.record.repos.iter().map(|x| x.name.clone()).collect()
    };
    let (in_a, in_b) = (names(a), names(b));
    if in_a != in_b {
        let list = |s: &BTreeSet<String>| s.iter().cloned().collect::<Vec<_>>().join(", ");
        return Some(format!(
            "they inspected other repositories ({} and {})",
            list(&in_a),
            list(&in_b)
        ));
    }
    for x in &a.record.repos {
        let Some(y) = b.record.repos.iter().find(|y| y.name == x.name) else {
            continue;
        };
        match (&x.commit, &y.commit) {
            (Some(p), Some(q)) if p == q => {}
            (Some(p), Some(q)) => {
                return Some(format!("they read {} at two commits, {p} and {q}", x.name))
            }
            _ => {
                return Some(format!(
                    "the commit of {} is not recorded, so whether they read the same code cannot \
                     be proven",
                    x.name
                ))
            }
        }
        if !same_tree(x, y) {
            return Some(format!(
                "they read {} at the same commit with other uncommitted changes",
                x.name
            ));
        }
    }
    let excluded = |r: &LoadedRun| -> BTreeSet<String> {
        r.record.models.scan_exclusions.iter().cloned().collect()
    };
    if excluded(a) != excluded(b) {
        return Some("they left out other files (`--exclude`)".to_string());
    }
    None
}

/// How their rule libraries differ, when they do.
fn other_library(a: &LoadedRun, b: &LoadedRun) -> Option<String> {
    let version = |r: &LoadedRun| {
        r.input
            .proof
            .corpus_version
            .clone()
            .filter(|v| !v.is_empty())
    };
    match (version(a), version(b)) {
        (Some(x), Some(y)) if x == y => None,
        (Some(x), Some(y)) => Some(format!("they used two rule libraries, {x} and {y}")),
        _ => Some(
            "the rule library is not recorded in both, so whether they used the same one cannot \
             be proven"
                .to_string(),
        ),
    }
}

/// How their rule selections differ, when they do.
fn other_rules(a: &LoadedRun, b: &LoadedRun) -> Option<String> {
    let ids = |r: &LoadedRun| -> BTreeSet<String> {
        r.report
            .provenance
            .audited_rule_ids
            .iter()
            .cloned()
            .collect()
    };
    let (in_a, in_b) = (ids(a), ids(b));
    if in_a.is_empty() || in_b.is_empty() {
        return Some("the selected rules are not recorded in both".to_string());
    }
    if in_a != in_b {
        let only = |x: &BTreeSet<String>, y: &BTreeSet<String>| {
            let ids: Vec<&str> = x.difference(y).map(String::as_str).collect();
            let shown = ids.iter().take(3).copied().collect::<Vec<_>>().join(", ");
            match ids.len() {
                0 => "none".to_string(),
                n if n > 3 => format!("{shown} and {} more", n - 3),
                _ => shown,
            }
        };
        return Some(format!(
            "they used two rule selections (only in the first: {}; only in the second: {})",
            only(&in_a, &in_b),
            only(&in_b, &in_a)
        ));
    }
    let print = |r: &LoadedRun| r.report.provenance.rules_fingerprint.clone();
    (print(a) != print(b)).then(|| {
        "they used the same rule ids for other repositories of the project or with other rule texts"
            .to_string()
    })
}
