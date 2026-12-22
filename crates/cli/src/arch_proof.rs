//! The proof apps of the architecture rules (#1663): made-up apps that hold a planted case of
//! every architecture fault, a `-right` twin of each with the same features and none of the
//! faults, a key per app that says where each fault is, and the command that compares a
//! finished inspection with the key.
//!
//! - [`key`] reads a key and finds each of its places in the app's own files. A key lives
//!   outside every app folder, so an inspection of an app never reads it.
//! - [`rows`] reads the problems a finished inspection exported (`json/all-findings.json`, from
//!   the client package or on its own).
//! - [`judge`] compares one run with the keys, rule by rule, and then several runs with the bar:
//!   a rule passes when every planted case is found in every run, there are at least as many
//!   runs as the bar asks and nothing of the rule is reported where nothing is planted (the
//!   twin, a trap or any other place).
//! - [`report`] writes the result for a person and as JSON.
//! - [`build`] turns each app folder into a git repository of its own, which is what
//!   `camerata inspect` reads.
//!
//! `camerata arch-proof build` and `camerata arch-proof compare` wire these to the command line.
//! No model is called anywhere here.

pub mod build;
pub mod cli;
pub mod judge;
pub mod key;
pub mod proof;
pub mod report;
pub mod rows;

use std::fmt;
use std::path::PathBuf;

/// Where the apps, the keys and the saved answers live in this repository.
pub fn fixtures_root() -> PathBuf {
    PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/arch-proof"
    ))
}

/// The folder that holds one folder per app. An inspection reads only these.
pub fn apps_root() -> PathBuf {
    fixtures_root().join("apps")
}

/// The folder of the keys, beside the apps and never inside one.
pub fn keys_root() -> PathBuf {
    fixtures_root().join("keys")
}

/// "1 run" or "n runs", for the report.
pub(crate) fn runs(n: usize) -> String {
    counted(n, "run", "runs")
}

/// `n` and the word for one or for several, for the report.
pub(crate) fn counted(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {many}")
    }
}

/// The bar a rule must pass when nothing else is asked: found in three runs out of three, with
/// its twin silent in all three (owner direction on #1663).
pub const DEFAULT_BAR: usize = 3;

/// How many lines a reported place may sit before or after a planted case and still be that
/// case, when nothing else is asked. A model quotes the line it means, but often the line
/// above or below it.
pub const DEFAULT_SLACK: usize = 3;

/// Why the proof could not be read or judged. Never a pass.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProofError {
    /// A key file is not valid: the file and what is wrong.
    Key { source: String, problem: String },
    /// A place of a key could not be found in its app: the case and why.
    Place { case: String, problem: String },
    /// A finished run could not be read: the run and why.
    Run { run: String, problem: String },
    /// Building an app into a repository failed.
    Build { app: String, problem: String },
    /// The notes of a compare could not be written: the path and why.
    Notes { path: String, problem: String },
    /// Two of the runs given are one run: both names and how they were told to be the same.
    SameRun {
        first: String,
        second: String,
        why: String,
    },
    /// A run cannot be counted: it did not finish, or read another version of an app or of the
    /// rule library.
    Refused { run: String, problem: String },
}

impl fmt::Display for ProofError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Key { source, problem } => write!(f, "key {source}: {problem}"),
            Self::Place { case, problem } => write!(f, "case {case}: {problem}"),
            Self::Run { run, problem } => write!(f, "run {run}: {problem}"),
            Self::Build { app, problem } => write!(f, "app {app}: {problem}"),
            Self::Notes { path, problem } => write!(f, "notes {path}: {problem}"),
            Self::SameRun { first, second, why } => write!(
                f,
                "{second} is {first} again ({why}): give each run once, the bar asks for different runs"
            ),
            Self::Refused { run, problem } => write!(f, "{run} cannot be counted: {problem}"),
        }
    }
}

impl std::error::Error for ProofError {}

#[cfg(test)]
mod tests_build;
#[cfg(test)]
mod tests_cli;
#[cfg(test)]
mod tests_judge;
#[cfg(test)]
mod tests_key;
#[cfg(test)]
mod tests_pair;
#[cfg(test)]
mod tests_proof;
#[cfg(test)]
mod tests_report;
#[cfg(test)]
mod tests_rows;
