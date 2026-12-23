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
//! - [`settings`] says in which settings two runs differ: a baseline needs equal ones.
//! - [`verdict`] judges a run against a baseline of two or more.
//! - [`report`] writes the result as text.
//!
//! Exit codes: `0` compared (with `--baseline`: every other run is within the baseline), `1` a run
//! is outside the baseline or the deterministic tier differs, `2` the runs could not be compared
//! or the baseline could not be judged, `3` there are too few problems to tell whether a run is
//! within the baseline.

pub mod check;
pub mod differ;
pub mod load;
pub mod report;
pub mod settings;
pub mod verdict;

use std::fmt;

use serde::Serialize;

use differ::{DeterministicDifference, PairComparison, Presence};
use load::LoadedRun;
use verdict::{Answer, Baseline, Margin};

/// Exit code: compared, and within the baseline when one was given.
pub const EXIT_COMPARED: i32 = 0;
/// Exit code: a run is outside the baseline, or the deterministic tier differs.
pub const EXIT_DIFFERS: i32 = 1;
/// Exit code: the runs could not be compared, or the baseline could not be judged.
pub const EXIT_CANNOT_COMPARE: i32 = 2;
/// Exit code: too few problems to tell whether a run is within the baseline. This is no pass.
pub const EXIT_TOO_FEW: i32 = 3;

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

/// The runs of the baseline, given first, and the margin a later run is judged with.
#[derive(Debug, Clone, Copy)]
pub struct Against {
    pub runs: usize,
    pub margin: Margin,
}

/// Read, check and compare `runs`. With a baseline its runs come first and every later run is
/// judged against them.
pub fn compare(runs: &[String], baseline: Option<Against>) -> Result<Comparison, CompareError> {
    enough(runs.len(), baseline)?;
    let loaded = runs
        .iter()
        .enumerate()
        .map(|(n, given)| load::load(n + 1, given))
        .collect::<Result<Vec<_>, _>>()?;
    compare_loaded(&loaded, baseline)
}

/// Refuse too few runs.
fn enough(given: usize, baseline: Option<Against>) -> Result<(), CompareError> {
    let problem = match baseline {
        Some(b) if b.runs < 2 => "--baseline needs at least two different runs",
        Some(b) if given <= b.runs => {
            "--baseline needs another run to judge. It takes every run after it, so give the run to \
             judge before it: `camerata run compare RUN --baseline A B`"
        }
        None if given < 2 => "give at least two runs",
        _ => return Ok(()),
    };
    Err(CompareError::Usage(problem.to_string()))
}

/// [`compare`] over runs already read.
pub fn compare_loaded(
    runs: &[LoadedRun],
    baseline: Option<Against>,
) -> Result<Comparison, CompareError> {
    enough(runs.len(), baseline)?;
    check::check(runs)?;
    let pairings = differ::pair_all(runs);
    let pairs: Vec<PairComparison> = pairings
        .iter()
        .map(|p| differ::compare_pair(runs, p))
        .collect();
    let deterministic_differences = differ::deterministic_differences(runs);
    let groups = differ::group(runs, &pairings);
    let presence = if runs.len() > 2 {
        differ::presence(runs, &groups)
    } else {
        Vec::new()
    };
    let baseline = baseline.map_or_else(Vec::new, |b| {
        verdict::baselines(runs, &groups, b.runs, b.margin)
    });
    let deterministic_equal = deterministic_differences.is_empty();
    let any = |answer: Option<Answer>| baseline.iter().any(|b| b.answer == answer);
    let exit_code = if !deterministic_equal || any(Some(Answer::Outside)) {
        EXIT_DIFFERS
    } else if any(None) {
        EXIT_CANNOT_COMPARE
    } else if any(Some(Answer::TooFew)) {
        EXIT_TOO_FEW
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

/// The runs in the order they are compared: those of the baseline first, then the others. A run
/// of the baseline that was also given as a plain RUN is taken once.
pub fn ordered(runs: Vec<String>, baseline: &[String]) -> Vec<String> {
    let mut all = baseline.to_vec();
    all.extend(runs.into_iter().filter(|r| !baseline.contains(r)));
    all
}

/// Run `camerata run compare`; returns the exit code. The result goes to stdout, a refusal to
/// stderr.
pub fn run(runs: Vec<String>, baseline: Vec<String>, margin: Margin, json: bool) -> i32 {
    let against = (!baseline.is_empty()).then_some(Against {
        runs: baseline.len(),
        margin,
    });
    match compare(&ordered(runs, &baseline), against) {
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
#[cfg(test)]
mod tests_settings;
#[cfg(test)]
mod tests_simulation;
#[cfg(test)]
mod tests_verdict;
