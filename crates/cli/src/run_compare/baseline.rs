//! `--baseline`: runs with equal settings, and other runs beside them in one table.
//!
//! Every row is measured against all runs of the baseline but one, the *others*. A run of the
//! baseline leaves itself out. Any other run gets one row for each group that leaves one out: with
//! a baseline of A and B, one against A and one against B, as A and B stand against each other. So
//! no row looks better only because more runs must agree on a problem before it counts, and one sees
//! whether a run stands out from the equal ones. Nothing here judges: with two or three runs a
//! count cannot say whether a difference is chance.

use std::collections::{BTreeMap, BTreeSet};

use camerata_server::onboard::Finding;
use camerata_server::report_export::row_has_a_hold_of_its_own;
use serde::Serialize;

use super::differ::{beside, major, place, severity_of, severity_order, Paired, Place};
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

/// One row of the table.
#[derive(Debug, Clone, Serialize)]
pub struct Row {
    pub run: usize,
    pub in_baseline: bool,
    /// The runs it is measured against.
    pub others: Vec<usize>,
    /// The problems at least one of the runs concerned rates critical or high.
    pub critical_and_high: Counted,
    pub all_severities: Counted,
}

/// The critical and high problems one run does something else with.
#[derive(Debug, Clone, Serialize)]
pub struct ByName {
    pub run: usize,
    /// The runs of the baseline without the run itself.
    pub others: Vec<usize>,
    /// Those all the others report first.
    pub problems: Vec<Named>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Baseline {
    pub rows: Vec<Row>,
    /// One list for each run.
    pub by_name: Vec<ByName>,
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

/// The first `baseline` runs and every later one in one table. Each row and each list counts from
/// the pairings of its own runs ([`beside`]).
pub fn table(
    runs: &[LoadedRun],
    pairings: &[Paired],
    baseline: usize,
) -> Result<Baseline, CompareError> {
    if let Some(why) = refusal(runs, baseline) {
        return Err(CompareError::NoBaseline(why));
    }
    let without = |out: usize| -> Vec<usize> { (0..baseline).filter(|&o| o != out).collect() };
    let mut rows: Vec<Row> = (0..baseline)
        .map(|run| row(runs, pairings, run, true, &without(run)))
        .collect();
    for run in baseline..runs.len() {
        // The last one out first, so the rows begin with run 1.
        let groups = (0..baseline).rev().map(without);
        rows.extend(groups.map(|others| row(runs, pairings, run, false, &others)));
    }
    Ok(Baseline {
        rows,
        by_name: (0..runs.len())
            .map(|run| by_name(runs, pairings, run, &without(run)))
            .collect(),
        note: NOTE,
    })
}

/// A problem as one run and the others report it.
struct Beside<'a> {
    here: Option<&'a Finding>,
    there: Vec<&'a Finding>,
}

impl<'a> Beside<'a> {
    fn of(
        runs: &'a [LoadedRun],
        rows: &BTreeMap<usize, usize>,
        run: usize,
        others: &[usize],
    ) -> Self {
        let finding = |r: usize| rows.get(&r).map(|&i| &runs[r].problems[i]);
        Self {
            here: finding(run),
            there: others.iter().filter_map(|&o| finding(o)).collect(),
        }
    }

    fn holds(&self) -> bool {
        self.here.is_some_and(row_has_a_hold_of_its_own)
    }
}

fn numbers(runs: &[LoadedRun], of: &[usize]) -> Vec<usize> {
    of.iter().map(|&r| runs[r].number).collect()
}

fn row(
    runs: &[LoadedRun],
    pairings: &[Paired],
    run: usize,
    in_baseline: bool,
    others: &[usize],
) -> Row {
    let (mut serious, mut all) = (Counted::default(), Counted::default());
    for rows in &beside(runs, pairings, run, others) {
        let problem = Beside::of(runs, rows, run, others);
        let (here, there) = (problem.here, &problem.there);
        let holds = problem.holds();
        let other_side = here.is_some_and(|h| there.iter().all(|t| major(t) != major(h)));
        let add = |c: &mut Counted, of_it: bool, of_them: bool| {
            if here.is_some() && of_it {
                c.reports += 1;
                c.only_it += usize::from(there.is_empty());
            }
            if there.len() == others.len() && of_them {
                c.others_have += 1;
                c.lacks += usize::from(here.is_none());
                c.other_side += usize::from(other_side);
                c.holds += usize::from(holds);
                c.any_of_the_three += usize::from(here.is_none() || other_side || holds);
            }
        };
        let major_there = there.iter().any(|f| major(f));
        add(&mut serious, here.is_some_and(major), major_there);
        add(&mut all, true, true);
    }
    Row {
        run: runs[run].number,
        in_baseline,
        others: numbers(runs, others),
        critical_and_high: serious,
        all_severities: all,
    }
}

fn by_name(runs: &[LoadedRun], pairings: &[Paired], run: usize, others: &[usize]) -> ByName {
    let rank = |f: &Finding| severity_order(&severity_of(f));
    let mut problems: Vec<Named> = beside(runs, pairings, run, others)
        .iter()
        .filter_map(|rows| {
            let problem = Beside::of(runs, rows, run, others);
            let gravest = problem.there.iter().copied().min_by_key(|f| rank(f))?;
            let named = Named {
                place: place(gravest),
                reported_by: others
                    .iter()
                    .filter(|o| rows.contains_key(o))
                    .map(|&o| runs[o].number)
                    .collect(),
                lacks: problem.here.is_none(),
                rates_lower: problem
                    .here
                    .filter(|h| rank(h) > rank(gravest))
                    .map(severity_of),
                holds: problem.holds(),
            };
            let differs = named.lacks || named.rates_lower.is_some() || named.holds;
            (major(gravest) && differs).then_some(named)
        })
        .collect();
    problems.sort_by(|a, b| {
        let some_only = |n: &Named| n.reported_by.len() < others.len();
        (some_only(a), a.place.position()).cmp(&(some_only(b), b.place.position()))
    });
    ByName {
        run: runs[run].number,
        others: numbers(runs, others),
        problems,
    }
}
