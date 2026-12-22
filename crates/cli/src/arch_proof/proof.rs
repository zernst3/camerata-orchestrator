//! Which run a run is, and whether it may be counted (#1663, review of PR 1702).
//!
//! The bar asks for three different runs. A run is known by what its own form records: a saved
//! run by its record (`run.json`: its id, when it started, whether it finished, the rule library
//! it loaded) and its report's provenance (the commit of each repository it read); a client
//! package by what the export writes in `json/inspection.json` (`provenance`): the minute the
//! inspection started (`generated_at`), the commits (`audited_refs`), the rule library
//! (`scanned_with`) and, on the operator's own package of a run that did not finish, why
//! (`internal_incomplete`). The export writes no run id, so a package takes its id and whether
//! its run finished from the saved inspection beside it (`state` in the folder of the package,
//! the layout `camerata arch-proof build` prints), never from a field added to what a client
//! gets. A findings file on its own records none of it and is known by its rows only.
//!
//! Two runs are one run when they share an id, or the same start on the same commits (to the
//! minute when one of them is a package that knows its start only to the minute), or, when either
//! of them proves neither, the same rows: a state folder, its `report.json` and its package are
//! one run in three forms. A run that did not finish, that loaded another rule library than
//! the compare reads or that read another version of an app than the other runs (or than this
//! checkout builds) is refused, naming the run and the reason.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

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
    /// For a package: the saved inspection beside it that it was matched to, which gave it its id
    /// and whether it finished. `None` for a package without one, which proves less.
    pub saved_beside: Option<PathBuf>,
    /// The inspections of a run read as one (`app/state+twin/state`), each with what it proves.
    /// Empty for a run of one inspection.
    pub parts: Vec<RunProof>,
}

/// How the export writes the start of an inspection (`generated_at`; the export's own
/// `GENERATED_AT_FORMAT`).
pub const PACKAGE_START_FORMAT: &str = "%Y-%m-%d %H:%M UTC";

/// The folder beside a package that holds its saved inspection, as the printed lines lay a run
/// out (`run/inspection.zip`, `run/state`).
pub const STATE_BESIDE: &str = "state";

/// A start to the minute, as the export writes it: from a saved run's RFC 3339 start or from a
/// package's `generated_at`. `None` when it reads as neither.
pub fn start_minute(start: &str) -> Option<String> {
    let start = start.trim();
    if let Ok(at) = chrono::DateTime::parse_from_rfc3339(start) {
        return Some(
            at.with_timezone(&chrono::Utc)
                .format(PACKAGE_START_FORMAT)
                .to_string(),
        );
    }
    chrono::NaiveDateTime::parse_from_str(start, PACKAGE_START_FORMAT)
        .ok()
        .map(|at| at.format(PACKAGE_START_FORMAT).to_string())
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
            finished: Finished::NotKnown,
            no_record: false,
            saved_beside: None,
            parts: Vec::new(),
        }
    }

    /// From a package's `json/inspection.json` provenance and its `manifest.json`: the start to
    /// the minute, the commits, the rule library, and whether it finished (a package records why
    /// a run did not finish only on the operator's own package of such a run). A package whose
    /// start does not read is refused: it cannot be told apart from another run.
    pub fn from_package(provenance: &Value, manifest: &Value) -> Result<Self, String> {
        let mut proof = Self::from_provenance(Form::Package, provenance);
        let written = text(&provenance["generated_at"]).or_else(|| text(&manifest["generated_at"]));
        proof.started = Some(written.as_deref().and_then(start_minute).ok_or_else(|| {
            format!(
                "its {} gives no start that reads ({}): which run it is cannot be proven, give \
                 the run folder",
                camerata_api_types::package_paths::INSPECTION_JSON,
                written.as_deref().unwrap_or("none")
            )
        })?);
        let mut reasons: Vec<String> = text(&provenance["internal_incomplete"])
            .into_iter()
            .collect();
        for reason in manifest["inspection"]["incomplete"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(text)
        {
            if !reasons.contains(&reason) {
                reasons.push(reason);
            }
        }
        proof.finished = if reasons.is_empty() {
            Finished::Yes
        } else {
            Finished::No(reasons.join("; "))
        };
        Ok(proof)
    }

    /// The package's run as the saved inspection beside it records it: its id, its start and
    /// whether it finished. The package keeps its own commits and rule library, and its own mark
    /// of a run that did not finish: a package exported while the run was stopped holds the rows
    /// of the stopped run, even when the run was resumed and finished since.
    pub fn with_saved_beside(mut self, saved: &RunProof, at: &Path) -> Self {
        self.run_id.clone_from(&saved.run_id);
        self.started.clone_from(&saved.started);
        if !matches!(self.finished, Finished::No(_)) {
            self.finished = saved.finished.clone();
        }
        self.saved_beside = Some(at.to_path_buf());
        self
    }

    /// Whether a saved run is the run this package was exported from: the same start to the
    /// minute on the same commits.
    pub fn exported_from(&self, saved: &RunProof) -> bool {
        let minute = |p: &RunProof| p.started.as_deref().and_then(start_minute);
        minute(self).is_some() && minute(self) == minute(saved) && self.commits == saved.commits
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

    /// The inspections the run is made of: its parts, or itself.
    fn inspections(&self) -> Vec<&RunProof> {
        if self.parts.is_empty() {
            vec![self]
        } else {
            self.parts.iter().collect()
        }
    }

    /// One run of two or more inspections (an app and its server inspected as one project, their
    /// twins as another). It is as proven as its least proven part: it finished when every part
    /// did, it has an id when every part has one. Parts that are one inspection, that loaded
    /// different rule libraries or that read one app at two commits are refused.
    pub fn join(parts: Vec<RunProof>, run: &str) -> Result<Self, ProofError> {
        let refuse = |problem: String| ProofError::Refused {
            run: run.to_string(),
            problem,
        };
        for (i, b) in parts.iter().enumerate() {
            for a in &parts[..i] {
                if let Some(why) = same_inspection(a, b) {
                    return Err(refuse(format!(
                        "two of its parts are one inspection ({why})"
                    )));
                }
            }
        }
        let all = |f: fn(&RunProof) -> Option<&String>| -> Option<String> {
            parts
                .iter()
                .map(f)
                .collect::<Option<Vec<&String>>>()
                .map(|v| v.iter().map(|s| s.as_str()).collect::<Vec<_>>().join("+"))
        };
        let run_id = all(|p| p.run_id.as_ref());
        let started = all(|p| p.started.as_ref());
        let mut commits: BTreeMap<String, String> = BTreeMap::new();
        for part in &parts {
            for (app, commit) in &part.commits {
                match commits.get(app) {
                    Some(at) if at != commit => {
                        return Err(refuse(format!(
                            "its parts read {app} at {at} and at {commit}"
                        )))
                    }
                    Some(_) => {}
                    None => {
                        commits.insert(app.clone(), commit.clone());
                    }
                }
            }
        }
        let mut versions: Vec<Option<&String>> =
            parts.iter().map(|p| p.corpus_version.as_ref()).collect();
        versions.dedup();
        if versions.len() > 1 {
            return Err(refuse(
                "its parts were inspected with different rule libraries".to_string(),
            ));
        }
        let corpus_version = versions.first().copied().flatten().cloned();
        // The least finished part says how far the run got.
        let rank = |f: &Finished| match f {
            Finished::No(_) => 0,
            Finished::NotKnown => 1,
            Finished::HeldForDecisions => 2,
            Finished::Yes => 3,
        };
        let finished = parts
            .iter()
            .map(|p| &p.finished)
            .min_by_key(|f| rank(f))
            .cloned()
            .unwrap_or_default();
        let form = parts
            .iter()
            .map(|p| p.form)
            .find(|f| *f == Form::FindingsFile)
            .or_else(|| parts.first().map(|p| p.form))
            .unwrap_or_default();
        Ok(RunProof {
            form,
            run_id,
            started,
            commits,
            corpus_version,
            finished,
            no_record: parts.iter().any(|p| p.no_record),
            // A package part without its saved run beside it leaves the run less proven.
            saved_beside: if parts
                .iter()
                .all(|p| p.form != Form::Package || p.saved_beside.is_some())
            {
                parts.iter().find_map(|p| p.saved_beside.clone())
            } else {
                None
            },
            parts,
        })
    }
}

/// Why two inspections are one, when they are: the same id, or the same start on the same
/// commits.
fn same_inspection(a: &RunProof, b: &RunProof) -> Option<String> {
    if let (Some(x), Some(y)) = (&a.run_id, &b.run_id) {
        // Two ids decide: a run id is never shared by two runs.
        return (x == y).then(|| format!("the same run id {x}"));
    }
    if let (Some(x), Some(y)) = (&a.started, &b.started) {
        // A package without its saved run knows its start to the minute only, so the two are
        // compared to the minute then: two runs that start in one minute on the same commits read
        // as one, which errs on the safe side (their run folders tell them apart).
        let coarse = [a, b]
            .iter()
            .any(|p| p.form == Form::Package && p.saved_beside.is_none());
        let (x, y) = if coarse {
            (
                start_minute(x).unwrap_or_else(|| x.clone()),
                start_minute(y).unwrap_or_else(|| y.clone()),
            )
        } else {
            (x.clone(), y.clone())
        };
        if x == y && a.commits == b.commits {
            return Some(format!("the same start {x} on the same commits"));
        }
    }
    None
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
    // A run of two inspections shares one with another run when any of their parts is one.
    for x in pa.inspections() {
        for y in pb.inspections() {
            if let Some(why) = same_inspection(x, y) {
                return Some(why);
            }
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
        } else if proof.form == Form::Package && proof.saved_beside.is_none() {
            not_proven.push(format!(
                "{short} is a package without its saved inspection beside it ({STATE_BESIDE} in \
                 its folder): its run id is not proven, and it is told apart from other runs by \
                 its start to the minute and its commits"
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
