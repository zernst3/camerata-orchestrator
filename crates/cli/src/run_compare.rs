//! `camerata run compare`: compare two or more inspections that are already finished, for example
//! two through the Claude Code subscription and one through the API.
//!
//! `camerata repeatability` starts two new runs and compares them; this command starts nothing. It
//! reads saved runs, makes no model call and changes no run.
//!
//! - [`load`] reads a run in any form `camerata arch-proof compare` reads
//!   ([`crate::arch_proof::rows::run_from_path`]) or by its id. The findings always come from the
//!   saved report: a package shortens the quoted code, which the pairing needs whole.
//! - [`check`] refuses runs that cannot be compared: one run given twice, an unfinished run, runs
//!   of other code, of another rule library or of another rule selection.
//! - [`differ`] pairs the problems with [`camerata_server::repeatability::pair_runs`], the one rule
//!   for "the same problem in two runs", and counts what differs.
//! - [`settings`] says in which settings two runs differ: a baseline needs two equal ones.
//! - [`report`] writes the result as text.
//!
//! Exit codes: `0` compared (with `--baseline`: every other run is within the baseline), `1` a run
//! is outside the baseline or the deterministic tier differs, `2` the runs could not be compared
//! or the baseline could not be judged.

pub mod check;
pub mod differ;
pub mod load;
pub mod report;
pub mod settings;

use std::fmt;

use serde::Serialize;

use differ::{Baseline, DeterministicDifference, PairComparison, Presence};
use load::LoadedRun;

/// Exit code: compared, and within the baseline when one was given.
pub const EXIT_COMPARED: i32 = 0;
/// Exit code: a run is outside the baseline, or the deterministic tier differs.
pub const EXIT_DIFFERS: i32 = 1;
/// Exit code: the runs could not be compared, or the baseline could not be judged.
pub const EXIT_CANNOT_COMPARE: i32 = 2;

/// Why runs could not be compared, in plain words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompareError {
    /// Too few runs, or a baseline without another run.
    Usage(String),
    /// A run could not be read.
    Read { run: String, problem: String },
    /// One run given twice.
    SameRun {
        first: String,
        second: String,
        why: String,
    },
    /// The run did not finish.
    Unfinished { run: String, problem: String },
    /// Two runs did not inspect the same thing with the same rules.
    NotAlike {
        first: String,
        second: String,
        problem: String,
    },
}

impl fmt::Display for CompareError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Usage(problem) => write!(f, "{problem}"),
            Self::Read { run, problem } => write!(f, "{run}: {problem}"),
            Self::SameRun { first, second, why } => {
                write!(
                    f,
                    "{second} is {first} again ({why}): give each run only once"
                )
            }
            Self::Unfinished { run, problem } => {
                write!(
                    f,
                    "{run} is not a finished inspection: {problem}. Finish it first with `camerata inspect --resume`"
                )
            }
            Self::NotAlike {
                first,
                second,
                problem,
            } => write!(f, "{first} and {second} cannot be compared: {problem}"),
        }
    }
}

impl std::error::Error for CompareError {}

/// One run as the result shows it.
#[derive(Debug, Clone, Serialize)]
pub struct RunFacts {
    /// Its number in the result, from 1.
    pub run: usize,
    /// As it was given on the command line.
    pub given: String,
    pub run_id: String,
    pub started: Option<String>,
    /// `api` or `cli`.
    pub backend: String,
    /// The models and the finder, one `stage: model` each.
    pub models: Vec<String>,
    /// The Camerata build that made the run.
    pub build: String,
    /// The rows that report a problem.
    pub problems: usize,
    /// The other rows (a convention, no convention, a rule not assessed), which are not compared.
    pub other_rows: usize,
    /// Of those, the rows that say a rule was not assessed, as `rule in repository`.
    pub not_assessed: Vec<String>,
    /// Every part that failed, one line each.
    pub failed_parts: Vec<String>,
    /// Whether a failed part can change which problems the run reports. A failed fix text or hour
    /// estimate cannot.
    pub failed_part_changes_problems: bool,
    /// How many files took their problems from an earlier inspection instead of a model's answer
    /// (the result cache).
    pub files_reused: usize,
}

/// Everything the command reports.
#[derive(Debug, Clone, Serialize)]
pub struct Comparison {
    pub runs: Vec<RunFacts>,
    pub deterministic_equal: bool,
    /// What only one of two runs holds in the tier that must be equal.
    pub deterministic_differences: Vec<DeterministicDifference>,
    /// Every pair of runs, in order.
    pub pairs: Vec<PairComparison>,
    /// For three or more runs: each problem with the runs that found it. Empty for two.
    pub presence: Vec<Presence>,
    /// With `--baseline`: one verdict for each run that is not of the baseline.
    pub baseline: Vec<Baseline>,
    pub exit_code: i32,
}

/// Read, check and compare `runs`. With `baseline` the first two runs are the baseline and every
/// later one is judged against it.
pub fn compare(runs: &[String], baseline: bool) -> Result<Comparison, CompareError> {
    let loaded = runs
        .iter()
        .enumerate()
        .map(|(n, given)| load::load(n + 1, given))
        .collect::<Result<Vec<_>, _>>()?;
    compare_loaded(&loaded, baseline)
}

/// [`compare`] over runs already read.
pub fn compare_loaded(runs: &[LoadedRun], baseline: bool) -> Result<Comparison, CompareError> {
    let needed = if baseline { 3 } else { 2 };
    if runs.len() < needed {
        return Err(CompareError::Usage(if baseline {
            "--baseline needs a third run to compare with the two of the baseline".to_string()
        } else {
            "give at least two runs".to_string()
        }));
    }
    check::check(runs)?;
    let pairings = differ::pair_all(runs);
    let pairs: Vec<PairComparison> = pairings
        .iter()
        .map(|p| differ::compare_pair(runs, p))
        .collect();
    let deterministic_differences = differ::deterministic_differences(runs);
    let presence = if runs.len() > 2 {
        differ::presence(runs, &pairings)
    } else {
        Vec::new()
    };
    let baseline = if baseline {
        differ::baselines(runs, &pairs)
    } else {
        Vec::new()
    };
    let deterministic_equal = deterministic_differences.is_empty();
    let exit_code = if !deterministic_equal || baseline.iter().any(|b| b.within == Some(false)) {
        EXIT_DIFFERS
    } else if baseline.iter().any(|b| b.within.is_none()) {
        EXIT_CANNOT_COMPARE
    } else {
        EXIT_COMPARED
    };
    Ok(Comparison {
        runs: runs.iter().map(LoadedRun::facts).collect(),
        deterministic_equal,
        deterministic_differences,
        pairs,
        presence,
        baseline,
        exit_code,
    })
}

/// The runs in the order they are compared: the two of the baseline first, then the others. A run
/// of the baseline that was also given as a plain RUN is taken once.
pub fn ordered(runs: Vec<String>, baseline: &[String]) -> Vec<String> {
    let mut all = baseline.to_vec();
    all.extend(runs.into_iter().filter(|r| !baseline.contains(r)));
    all
}

/// Run `camerata run compare`; returns the exit code. The result goes to stdout, a refusal to
/// stderr.
pub fn run(runs: Vec<String>, baseline: Vec<String>, json: bool) -> i32 {
    let with_baseline = !baseline.is_empty();
    match compare(&ordered(runs, &baseline), with_baseline) {
        Ok(done) => {
            if json {
                match serde_json::to_string_pretty(&done) {
                    Ok(text) => println!("{text}"),
                    Err(e) => {
                        eprintln!("camerata run compare: the result could not be written: {e}");
                        return EXIT_CANNOT_COMPARE;
                    }
                }
            } else {
                print!("{}", report::text(&done));
            }
            done.exit_code
        }
        Err(e) => {
            eprintln!("camerata run compare: {e}");
            EXIT_CANNOT_COMPARE
        }
    }
}

#[cfg(test)]
mod test_runs;
#[cfg(test)]
mod tests_baseline;
#[cfg(test)]
mod tests_check;
#[cfg(test)]
mod tests_differ;
#[cfg(test)]
mod tests_report;
