//! `--baseline`: runs with equal settings, and other runs beside them in one table.
//!
//! Every run is measured the same way, against the *others*: for a run of the baseline the other
//! runs of the baseline, for any other run all of them. So one sees whether a run stands out from
//! the equal ones. Nothing here judges: with two or three runs a count cannot say whether a
//! difference is chance.

use std::collections::{BTreeMap, BTreeSet};

use camerata_server::report_export::row_has_a_hold_of_its_own;
use serde::Serialize;

use super::differ::{major, place, severity_of, severity_order, Place};
use super::load::{LoadedRun, NotAssessedRow};
use super::settings::differences;
use super::CompareError;

/// The last line of the result: what the numbers are and what they leave out.
pub const NOTE: &str = "This is a count, not a verdict: it does not say whether a difference is \
    chance, because runs with equal settings differ too, or whether a problem is real, and it \
    leaves out conventions and rules a run did not assess.";

/// What one run has and lacks beside the others, for one group of severities.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Counted {
    /// The problems the run reports.
    pub reports: usize,
    /// The problems all the others report. The next four count of these.
    pub others_have: usize,
    pub lacks: usize,
    /// All the others rate it critical or high and this run lower, or the reverse.
    pub other_side: usize,
    /// The run holds it for review, whether or not the others do.
    pub holds: usize,
    /// At least one of the three, each problem counted once.
    pub any_of_the_three: usize,
    /// The problems the run reports and none of the others does.
    pub only_it: usize,
}

/// A problem at least one of the others rates critical or high, and what this run does with it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Named {
    /// Its place in the run, among the others, that rates it gravest.
    #[serde(flatten)]
    pub place: Place,
    /// The others that report it.
    pub reported_by: Vec<usize>,
    pub lacks: bool,
    /// The severity this run gives it, when it is lower than the gravest of the others.
    pub rates_lower: Option<String>,
    pub holds: bool,
}

/// One run of the table.
#[derive(Debug, Clone, Serialize)]
pub struct Row {
    pub run: usize,
    pub in_baseline: bool,
    /// The runs it is measured against.
    pub others: Vec<usize>,
    /// The problems at least one of the runs concerned rates critical or high.
    pub critical_and_high: Counted,
    pub all_severities: Counted,
    /// Those all the others report first.
    pub critical_and_high_by_name: Vec<Named>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Baseline {
    pub rows: Vec<Row>,
    pub note: &'static str,
}

/// Why the first `baseline` runs are none, or why a run cannot stand beside them: another setting,
/// a failed part, a rule that was not assessed or a reused answer makes runs differ, or agree, for
/// another reason than the model's answers.
fn refusal(runs: &[LoadedRun], baseline: usize) -> Option<String> {
    let mut why = Vec::new();
    if let Some((first, others)) = runs[..baseline].split_first() {
        for other in others {
            let differ = differences(first, other);
            if !differ.is_empty() {
                why.push(format!(
                    "runs {} and {} are no baseline, because it needs runs with equal settings: {}",
                    first.number,
                    other.number,
                    differ.join(", ")
                ));
            }
        }
    }
    // A row that says why the code could not be assessed there, the same one in every run: none of
    // them missed anything.
    let facts = runs
        .iter()
        .map(|r| {
            let rows = r.not_assessed().into_iter();
            rows.filter(NotAssessedRow::is_a_fact_about_the_code)
                .collect::<BTreeSet<_>>()
        })
        .reduce(|x, y| &x & &y)
        .unwrap_or_default();
    for run in runs {
        let n = run.number;
        if run.failed_part_changes_problems() {
            why.push(format!(
                "a part of run {n} failed, and what it did not read is no difference between \
                 answers"
            ));
        }
        let rows = run.not_assessed();
        let rules: BTreeSet<String> = rows.difference(&facts).map(NotAssessedRow::name).collect();
        if !rules.is_empty() {
            let rules: Vec<String> = rules.into_iter().collect();
            why.push(format!("run {n} did not assess {}", rules.join(", ")));
        }
        if run.files_reused() > 0 {
            why.push(format!(
                "run {n} took the problems of {} from an earlier inspection, so they are no \
                 answer of its own (start a run with `--full` for this)",
                crate::arch_proof::counted(run.files_reused(), "file", "files")
            ));
        }
    }
    (!why.is_empty()).then(|| why.join("; "))
}

/// The first `baseline` runs and every later one in one table. `found` is every problem as the row
/// of each run that reports it, from [`super::differ::group`].
pub fn table(
    runs: &[LoadedRun],
    found: &[BTreeMap<usize, usize>],
    baseline: usize,
) -> Result<Baseline, CompareError> {
    if let Some(why) = refusal(runs, baseline) {
        return Err(CompareError::NoBaseline(why));
    }
    let rows = (0..runs.len())
        .map(|run| {
            let others: Vec<usize> = (0..baseline).filter(|&o| o != run).collect();
            row(runs, found, run, run < baseline, &others)
        })
        .collect();
    Ok(Baseline { rows, note: NOTE })
}

fn row(
    runs: &[LoadedRun],
    found: &[BTreeMap<usize, usize>],
    run: usize,
    in_baseline: bool,
    others: &[usize],
) -> Row {
    let (mut serious, mut all) = (Counted::default(), Counted::default());
    let mut named = Vec::new();
    for rows in found {
        let finding = |r: usize| rows.get(&r).map(|&i| &runs[r].problems[i]);
        let here = finding(run);
        let there: Vec<_> = others.iter().filter_map(|&o| finding(o)).collect();
        let in_all = there.len() == others.len();
        let major_there = there.iter().any(|f| major(f));

        let holds = here.is_some_and(row_has_a_hold_of_its_own);
        let other_side = here.is_some_and(|h| there.iter().all(|t| major(t) != major(h)));
        let add = |c: &mut Counted, of_it: bool, of_them: bool| {
            if here.is_some() && of_it {
                c.reports += 1;
                c.only_it += usize::from(there.is_empty());
            }
            if in_all && of_them {
                c.others_have += 1;
                c.lacks += usize::from(here.is_none());
                c.other_side += usize::from(other_side);
                c.holds += usize::from(holds);
                c.any_of_the_three += usize::from(here.is_none() || other_side || holds);
            }
        };
        add(&mut serious, here.is_some_and(major), major_there);
        add(&mut all, true, true);

        let rank = |f| severity_order(&severity_of(f));
        let Some(gravest) = there.iter().min_by_key(|f| rank(f)).filter(|_| major_there) else {
            continue;
        };
        let rates_lower = here.filter(|h| rank(h) > rank(gravest)).map(severity_of);
        if here.is_none() || rates_lower.is_some() || holds {
            named.push(Named {
                place: place(gravest),
                reported_by: others
                    .iter()
                    .filter(|o| rows.contains_key(o))
                    .map(|&o| runs[o].number)
                    .collect(),
                lacks: here.is_none(),
                rates_lower,
                holds,
            });
        }
    }
    named.sort_by(|a, b| {
        let some_only = |n: &Named| n.reported_by.len() < others.len();
        (some_only(a), a.place.position()).cmp(&(some_only(b), b.place.position()))
    });
    Row {
        run: runs[run].number,
        in_baseline,
        others: others.iter().map(|&o| runs[o].number).collect(),
        critical_and_high: serious,
        all_severities: all,
        critical_and_high_by_name: named,
    }
}
