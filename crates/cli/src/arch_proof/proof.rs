//! Which run a run is, and whether it may be counted (#1663, review of PR 1702).
//!
//! The bar asks for three different runs. A run is known by what its own form records: a saved
//! run by its record (`run.json`: its id, when it started, whether it finished, the rule library
//! it loaded) and its report's provenance (the commit of each repository it read); a client
//! package by its provenance (when the inspection started, the commits, the rule library). A
//! findings file on its own records none of it and is known by its rows only.
//!
//! Two runs are one run when they share an id, or the same start on the same commits, or, when
//! either of them proves neither, the same rows: a state folder, its `report.json` and its package
//! are one run in three forms. A run that did not finish, that loaded another rule library than
//! the compare reads or that read another version of an app than the other runs (or than this
//! checkout builds) is refused, naming the run and the reason.

use std::collections::BTreeMap;

use serde_json::Value;

use super::rows::{app_of, RunInput};
use super::ProofError;

/// The form a run came in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Form {
    /// A findings file on its own: it records nothing about its run.
    #[default]
    FindingsFile,
    /// A saved run: its folder, its `report.json` or the state folder that holds it.
    SavedRun,
    /// A client package.
    Package,
}

/// Whether the run finished, as its record says.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Finished {
    /// The form does not say.
    #[default]
    NotKnown,
    /// Every part done.
    Yes,
    /// Every part done and the release gate held the package for the reviewer's decisions: a
    /// planted case rated high has none on the command line, so a real run of the proof ends so.
    HeldForDecisions,
    /// It stopped half way or was still running, with the reason.
    No(String),
}

/// What a run proves about itself.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RunProof {
    pub form: Form,
    pub run_id: Option<String>,
    /// When the inspection started (RFC 3339).
    pub started: Option<String>,
    /// The commit of each repository it read, by app.
    pub commits: BTreeMap<String, String>,
    /// The rule library it loaded (`camerata_rules::corpus_version`); empty when it loaded none.
    pub corpus_version: Option<String>,
    pub finished: Finished,
    /// A saved report without its `run.json` beside it.
    pub no_record: bool,
}

fn text(v: &Value) -> Option<String> {
    v.as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

impl RunProof {
    /// From the `provenance` of a saved report or of a package's inspection document.
    pub fn from_provenance(form: Form, provenance: &Value) -> Self {
        let started =
            text(&provenance["inspection_started_at"]).or_else(|| text(&provenance["started_at"]));
        let commits = provenance["audited_refs"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|r| Some((app_of(r["repo"].as_str()?).to_string(), text(&r["sha"])?)))
            .collect();
        let corpus_version = provenance["scanned_with"]["corpus_version"]
            .as_str()
            .map(|v| v.trim().to_string());
        Self {
            form,
            run_id: None,
            started,
            commits,
            corpus_version,
            // A package is written only for a run that finished.
            finished: if form == Form::Package {
                Finished::Yes
            } else {
                Finished::NotKnown
            },
            no_record: false,
        }
    }

    /// Add what the run's own record (`run.json`) says: its id, its start, the rule library it
    /// loaded and whether it finished.
    pub fn with_record(mut self, record: &Value) -> Self {
        self.run_id = text(&record["run_id"]);
        self.started = text(&record["inspection_started_at"])
            .or_else(|| self.started.take())
            .or_else(|| text(&record["created_at"]));
        if let Some(version) = record["pin"]["corpus_version"].as_str() {
            self.corpus_version = Some(version.trim().to_string());
        }
        let reasons: Vec<String> = record["incomplete_reasons"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(text)
            .collect();
        self.finished = match record["status"].as_str() {
            Some("complete") => Finished::Yes,
            Some("incomplete") if record["export_held"].as_bool() == Some(true) => {
                Finished::HeldForDecisions
            }
            Some("incomplete") if reasons.is_empty() => {
                Finished::No("it ended incomplete".to_string())
            }
            Some("incomplete") => Finished::No(reasons.join("; ")),
            Some("running") => Finished::No("it was still running".to_string()),
            other => Finished::No(format!(
                "its record gives no known status ({})",
                other.unwrap_or("none")
            )),
        };
        self
    }

    /// A saved report whose record is missing.
    pub fn without_record(mut self) -> Self {
        self.no_record = true;
        self
    }

    /// Whether the run proves which run it is: by its id or its start.
    pub fn proven(&self) -> bool {
        self.run_id.is_some() || self.started.is_some()
    }
}

/// The rows of a run as a sorted list, to tell two unproven runs apart by what they found.
fn rows_key(input: &RunInput) -> (Vec<String>, Vec<String>) {
    let mut rows: Vec<String> = input.rows.iter().map(|r| format!("{r:?}")).collect();
    rows.sort();
    let mut repos = input.repos.clone();
    repos.sort();
    (rows, repos)
}

/// Why `a` and `b` are one run, when they are.
pub fn same_run(a: &RunInput, b: &RunInput) -> Option<String> {
    let (pa, pb) = (&a.proof, &b.proof);
    if let (Some(x), Some(y)) = (&pa.run_id, &pb.run_id) {
        if x == y {
            return Some(format!("the same run id {x}"));
        }
    }
    if let (Some(x), Some(y)) = (&pa.started, &pb.started) {
        if x == y && pa.commits == pb.commits {
            return Some(format!("the same start {x} on the same commits"));
        }
    }
    if (!pa.proven() || !pb.proven()) && rows_key(a) == rows_key(b) {
        return Some("the same findings".to_string());
    }
    None
}

/// Check the runs before they are judged: no run twice, every run finished, every run made with
/// the rule library the compare reads and every run of the same version of each app (the one
/// this checkout builds, when `built` gives it). Returns a line for each run that proves less
/// than a saved run does.
pub fn check_runs(
    runs: &[(String, RunInput)],
    corpus_version: &str,
    built: Option<&BTreeMap<String, String>>,
) -> Result<Vec<String>, ProofError> {
    for (i, (second, b)) in runs.iter().enumerate() {
        for (first, a) in &runs[..i] {
            if let Some(why) = same_run(a, b) {
                return Err(ProofError::SameRun {
                    first: first.clone(),
                    second: second.clone(),
                    why,
                });
            }
        }
    }
    let refuse = |run: &str, problem: String| ProofError::Refused {
        run: run.to_string(),
        problem,
    };
    let mut seen: BTreeMap<&str, (&str, &str)> = BTreeMap::new();
    let mut not_proven = Vec::new();
    for (name, input) in runs {
        let proof = &input.proof;
        if let Finished::No(reason) = &proof.finished {
            return Err(refuse(name, format!("it did not finish: {reason}")));
        }
        match proof.corpus_version.as_deref() {
            Some("") => {
                return Err(refuse(
                    name,
                    "it was inspected with no rule library loaded".to_string(),
                ))
            }
            Some(v) if v != corpus_version => {
                return Err(refuse(
                    name,
                    format!(
                        "it was inspected with the rule library {v}, and this compare reads \
                         {corpus_version}: another rule text"
                    ),
                ))
            }
            _ => {}
        }
        for (app, commit) in &proof.commits {
            if let Some(want) = built.and_then(|b| b.get(app)) {
                if want != commit {
                    return Err(refuse(
                        name,
                        format!(
                            "it read {app} at {commit}, and the {app} of this checkout builds \
                             to {want}: another version of the app"
                        ),
                    ));
                }
            }
            match seen.get(app.as_str()) {
                Some((other, at)) if at != commit => {
                    return Err(refuse(
                        name,
                        format!("it read {app} at {commit}, and {other} read it at {at}"),
                    ))
                }
                Some(_) => {}
                None => {
                    seen.insert(app, (name, commit));
                }
            }
        }
        let short = name.split(' ').next().unwrap_or(name);
        if proof.form == Form::FindingsFile {
            not_proven.push(format!(
                "{short} is a findings file on its own: which run it is, what it read and \
                 whether it finished are not proven"
            ));
        } else if proof.no_record {
            not_proven.push(format!(
                "{short} is a saved report without its run.json: its id and whether it \
                 finished are not proven"
            ));
        } else if !proof.proven() {
            not_proven.push(format!("{short} records neither its id nor its start"));
        }
    }
    Ok(not_proven)
}
