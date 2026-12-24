//! The problems a finished inspection exported, as the compare needs them.
//!
//! A run is read from its client package (the ZIP `camerata inspect --export` writes), from its
//! saved `report.json` (all a run held for reviewer decisions leaves) or from its
//! `json/all-findings.json` on its own. The file is read loosely: only the fields the
//! compare needs, so a field a later version adds does not break it. A row that lacks one of
//! them fails the read, naming the row.

use std::path::{Path, PathBuf};

use camerata_api_types::app_server::{AppServer, What};
use camerata_api_types::package_paths::{ALL_FINDINGS_JSON, INSPECTION_JSON, MANIFEST_JSON};
use camerata_server::ai_audit::agent_finder::reply::FINDER_RULES_CAPTURE;
use camerata_server::app_server::stage::RULE as APP_SERVER_RULE;
use camerata_server::onboard::Finding;
use camerata_server::rule_fit::unmarked_rule_id;
use camerata_server::run_store::REPORT_FILE;
use serde_json::Value;

use super::proof::{Form, RunProof, STATE_BESIDE};
use super::ProofError;

/// The kinds of row that report no problem: the rule could not be assessed, the code follows a
/// convention, or it follows none.
const NOT_A_REPORT: [&str; 3] = ["not_assessed", "convention_observed", "no_convention"];

/// A place a row also points to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlsoAt {
    pub repo: String,
    pub path: String,
    pub line: usize,
}

/// One exported row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// The repository's name, `owner/name` or `name`.
    pub repo: String,
    pub path: String,
    pub line: usize,
    /// The rule the row counts under (the library rule it was fitted to, else its own), then any
    /// rule folded into it. A rule the finder named itself counts under the name it gave, without
    /// the export's `AI-` mark.
    pub rules: Vec<String>,
    pub severity: String,
    /// The row's kind: `defect`, `deviation`, `not_assessed` and so on.
    pub kind: String,
    /// Why a not assessed row could not assess its place (its `reason_detail`); empty otherwise.
    pub reason: String,
    pub also: Vec<AlsoAt>,
    /// Rules the finder cited for the row but did not file it under. A case of one of them
    /// that the row sits on is named as found under the row's rule, and still counts as missed.
    pub cited: Vec<String>,
}

impl Row {
    /// Whether the row reports a problem. A not assessed row, an observed convention and a row
    /// that says there is no convention report none.
    pub fn is_report(&self) -> bool {
        !NOT_A_REPORT.contains(&self.kind.as_str())
    }

    /// The app the row's repository belongs to.
    pub fn app(&self) -> &str {
        app_of(&self.repo)
    }
}

/// What the compare reads of one finished run.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RunInput {
    pub rows: Vec<Row>,
    /// Every repository the run inspected, from the package's provenance. A clean repository has no
    /// row, so the rows alone cannot say it was inspected.
    pub repos: Vec<String>,
    /// The calls the comparison of an app with its server could not follow (#1776), each as a not
    /// assessed row with its reason. Apart from the rows: a client gets no row for them, and they
    /// say something only of a place the key marks as not followed.
    pub not_compared: Vec<Row>,
    /// Which run it is and what it read, as far as the form it came in says.
    pub proof: super::proof::RunProof,
    /// The saved report of the run (`report.json`): the one the rows were read from, or for a
    /// package the one beside it. `None` when only exported rows were given.
    pub report: Option<PathBuf>,
}

/// The rows of `json/all-findings.json`. `run` names the run in an error.
pub fn rows_from_json(text: &str, run: &str) -> Result<Vec<Row>, ProofError> {
    let fail = |problem: String| ProofError::Run {
        run: run.to_string(),
        problem,
    };
    let value: Value = serde_json::from_str(text)
        .map_err(|e| fail(format!("{ALL_FINDINGS_JSON} is not JSON: {e}")))?;
    let Some(items) = value.as_array() else {
        return Err(fail(format!("{ALL_FINDINGS_JSON} is not a list of rows")));
    };
    items
        .iter()
        .enumerate()
        .map(|(n, item)| {
            row_of(item).map_err(|field| fail(format!("row {} has no {field}", n + 1)))
        })
        .collect()
}

/// A rule id without the mark the export puts before a rule the finder named itself, one the
/// library does not have. A rule of a key not yet in the library comes back under it in the
/// playback. A library rule whose own id starts with `AI-` keeps its id.
fn unmarked(id: &str) -> String {
    unmarked_rule_id(id).to_string()
}

/// One row, or the first field it lacks.
fn row_of(item: &Value) -> Result<Row, &'static str> {
    let text = |field: &'static str| item[field].as_str().map(str::to_string).ok_or(field);
    let line = item["line"].as_u64().ok_or("line")? as usize;
    let own = text("rule_id")?;
    let fitted = item["fitted_rule_id"].as_str().unwrap_or_default();
    let first = if fitted.is_empty() {
        own.as_str()
    } else {
        fitted
    };
    let mut rules = vec![unmarked(first)];
    for folded in item["fix_merged_rules"].as_array().into_iter().flatten() {
        if let Some(id) = folded.as_str().map(unmarked) {
            if !rules.contains(&id) {
                rules.push(id);
            }
        }
    }
    // The other side of a problem two places make together is a place of the case as well.
    let also = item["also_locations"]
        .as_array()
        .into_iter()
        .flatten()
        .chain(item.get("compared_with"))
        .filter_map(|a| {
            Some(AlsoAt {
                repo: a["repo"].as_str()?.to_string(),
                path: a["path"].as_str()?.to_string(),
                line: a["line"].as_u64()? as usize,
            })
        })
        .collect();
    Ok(Row {
        repo: text("repo")?,
        path: text("path")?,
        line,
        rules,
        severity: text("severity")?.to_ascii_lowercase(),
        kind: text("kind")?,
        reason: item["reason_detail"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
        also,
        // A findings file has no list of cited rules.
        cited: Vec::new(),
    })
}

/// The repositories of a package's `json/inspection.json` (`provenance.repos`).
pub fn repos_from_inspection_json(text: &str, run: &str) -> Result<Vec<String>, ProofError> {
    let fail = |problem: String| ProofError::Run {
        run: run.to_string(),
        problem,
    };
    let value: Value = serde_json::from_str(text)
        .map_err(|e| fail(format!("{INSPECTION_JSON} is not JSON: {e}")))?;
    let repos = value["provenance"]["repos"]
        .as_array()
        .ok_or_else(|| fail(format!("{INSPECTION_JSON} names no inspected repository")))?;
    Ok(repos
        .iter()
        .filter_map(|r| r.as_str().map(str::to_string))
        .collect())
}

/// A finished run, read from any of the forms a run leaves:
/// - its client package (`.zip`), read whole;
/// - its run folder, or the `report.json` in it: the saved report, which a run held for reviewer
///   decisions keeps although the release gate wrote no package; or the state folder the run
///   was saved under, when it holds that one run;
/// - an `all-findings.json` on its own, whose repositories are then the ones its rows name (a
///   clean repository is then not seen, which the compare says);
/// - two or more of these joined by `+` (`app/state+twin/state`), read as one run: an app and
///   its server are inspected as one project and their twins as another, so one run of such a
///   key is two inspections. A path that exists is read as it is, even when it holds a `+`.
pub fn run_from_path(path: &Path) -> Result<RunInput, ProofError> {
    let whole = path.to_string_lossy();
    if !path.exists() && whole.contains('+') {
        let mut joined = RunInput::default();
        let mut proofs = Vec::new();
        for part in whole.split('+') {
            let input = run_part(Path::new(part))?;
            proofs.push(input.proof);
            joined.rows.extend(input.rows);
            joined.not_compared.extend(input.not_compared);
            for repo in input.repos {
                if !joined.repos.contains(&repo) {
                    joined.repos.push(repo);
                }
            }
        }
        joined.proof = RunProof::join(proofs, &whole)?;
        return Ok(joined);
    }
    run_part(path)
}

/// One run in one of the forms [`run_from_path`] reads.
fn run_part(path: &Path) -> Result<RunInput, ProofError> {
    let run = path.display().to_string();
    let fail = |problem: String| ProofError::Run {
        run: run.clone(),
        problem,
    };
    let file = if path.is_dir() {
        saved_report_in(path).map_err(&fail)?
    } else {
        path.to_path_buf()
    };
    let bytes = std::fs::read(&file).map_err(|e| fail(format!("{}: {e}", file.display())))?;
    if file.extension().is_some_and(|x| x == "json") {
        let text = String::from_utf8(bytes).map_err(|e| fail(e.to_string()))?;
        // A saved report is an object; an exported findings file is a list.
        if text.trim_start().starts_with('{') {
            let mut input = rows_from_report(&text, &run)?;
            input.proof = with_record(input.proof, &file, &run)?;
            input.report = Some(file);
            return Ok(input);
        }
        let rows = rows_from_json(&text, &run)?;
        let mut repos: Vec<String> = rows.iter().map(|r| r.repo.clone()).collect();
        repos.sort();
        repos.dedup();
        return Ok(RunInput {
            rows,
            repos,
            not_compared: Vec::new(),
            proof: RunProof::default(),
            report: None,
        });
    }
    let entries = camerata_server::release_gate::read_zip_entries(&bytes)
        .map_err(|e| fail(format!("not a client package: {e}")))?;
    let entry = |name: &str| -> Result<String, ProofError> {
        let bytes = entries
            .get(name)
            .ok_or_else(|| fail(format!("the package has no {name}")))?;
        String::from_utf8(bytes.clone()).map_err(|e| fail(format!("{name}: {e}")))
    };
    let rows = rows_from_json(&entry(ALL_FINDINGS_JSON)?, &run)?;
    let inspection = entry(INSPECTION_JSON)?;
    let repos = repos_from_inspection_json(&inspection, &run)?;
    let provenance = serde_json::from_str::<Value>(&inspection)
        .map(|v| v["provenance"].clone())
        .unwrap_or(Value::Null);
    let manifest = entries
        .get(MANIFEST_JSON)
        .and_then(|b| serde_json::from_slice::<Value>(b).ok())
        .unwrap_or(Value::Null);
    let mut proof = RunProof::from_package(&provenance, &manifest).map_err(&fail)?;
    let mut report = None;
    if let Some((saved, at)) = saved_beside(path, &proof)? {
        proof = proof.with_saved_beside(&saved, &at);
        report = Some(at.join(REPORT_FILE));
    }
    // A package holds no list of calls: that is for the operator, in the saved run.
    Ok(RunInput {
        rows,
        repos,
        not_compared: Vec::new(),
        proof,
        report,
    })
}

/// The saved inspection a package was exported from, when the folder of the package holds it
/// under `state` (the layout the printed lines make): the saved run that started in the same
/// minute on the same commits. A saved run there that does not read fails, naming it.
fn saved_beside(
    package: &Path,
    proof: &RunProof,
) -> Result<Option<(RunProof, PathBuf)>, ProofError> {
    let Some(state) = package.parent().map(|p| p.join(STATE_BESIDE)) else {
        return Ok(None);
    };
    for report in saved_reports_under(&state) {
        let run = report.display().to_string();
        let text = std::fs::read_to_string(&report).map_err(|e| ProofError::Run {
            run: run.clone(),
            problem: e.to_string(),
        })?;
        let value: Value = serde_json::from_str(&text).map_err(|e| ProofError::Run {
            run: run.clone(),
            problem: format!("{REPORT_FILE} is not JSON: {e}"),
        })?;
        let saved = RunProof::from_provenance(Form::SavedRun, &value["provenance"]);
        let saved = with_record(saved, &report, &run)?;
        if proof.exported_from(&saved) {
            let folder = report.parent().map_or(report.clone(), Path::to_path_buf);
            return Ok(Some((saved, folder)));
        }
    }
    Ok(None)
}

/// The record (`run.json`) beside a saved report, read into its proof. A report without one
/// proves less, and the compare says so; a record that does not read fails, naming it.
fn with_record(proof: RunProof, report: &Path, run: &str) -> Result<RunProof, ProofError> {
    let record = report.with_file_name("run.json");
    if !record.is_file() {
        return Ok(proof.without_record());
    }
    let fail = |problem: String| ProofError::Run {
        run: run.to_string(),
        problem: format!("{}: {problem}", record.display()),
    };
    let text = std::fs::read_to_string(&record).map_err(|e| fail(e.to_string()))?;
    let value: Value = serde_json::from_str(&text).map_err(|e| fail(e.to_string()))?;
    Ok(proof.with_record(&value))
}

/// The rows and the repositories of a saved run's `report.json` (the run folder's sealed report,
/// which a run held for reviewer decisions keeps although it wrote no package).
///
/// Each finding is read as the run store wrote it and counted as its export row would be: under
/// the library rule it was fitted to, else its own; then the rules of the finder's rows folded
/// into it (a tool's rows are not rules). The severity is the row's saved one, which the scan
/// already bounded by its rule; the export's own bounds that need no rule (the deviation ceiling,
/// the unlocated downgrade) do not touch a located problem, which is what a planted case is.
pub fn rows_from_report(text: &str, run: &str) -> Result<RunInput, ProofError> {
    let fail = |problem: String| ProofError::Run {
        run: run.to_string(),
        problem,
    };
    let value: Value =
        serde_json::from_str(text).map_err(|e| fail(format!("{REPORT_FILE} is not JSON: {e}")))?;
    let repos = value["repos"]
        .as_array()
        .ok_or_else(|| fail(format!("{REPORT_FILE} has no repos")))?
        .iter()
        .filter_map(|r| r.as_str().map(str::to_string))
        .collect();
    let findings = value["findings"]
        .as_array()
        .ok_or_else(|| fail(format!("{REPORT_FILE} has no findings")))?;
    let rows = findings
        .iter()
        .enumerate()
        .map(|(n, item)| {
            serde_json::from_value::<Finding>(item.clone())
                .map(|f| saved_row(&f))
                .map_err(|e| fail(format!("finding {} does not read: {e}", n + 1)))
        })
        .collect::<Result<_, _>>()?;
    Ok(RunInput {
        rows,
        repos,
        not_compared: not_compared(&value["app_server"]),
        proof: RunProof::from_provenance(Form::SavedRun, &value["provenance"]),
        report: None,
    })
}

/// The calls a saved report says it could not compare, and the ones where nobody confirmed that the
/// server lacks the address or the method, for the rule they fall under. A block this
/// build cannot read says nothing, so its places stay silent.
fn not_compared(app_server: &Value) -> Vec<Row> {
    let Ok(lists) = serde_json::from_value::<AppServer>(app_server.clone()) else {
        return Vec::new();
    };
    let comparison = lists.comparison.as_ref().and_then(|c| c.read());
    let left = comparison.into_iter().flat_map(|c| &c.not_compared);
    let left = left.map(|n| (&n.repo, &n.place, &n.reason));
    let look = comparison.and_then(|c| c.second_look.as_ref());
    let open = look.into_iter().flat_map(|look| &look.not_confirmed);
    let open = open
        .filter(|n| matches!(n.difference.what, What::MissingAddress | What::WrongMethod))
        .map(|n| (&n.difference.repo, &n.difference.place, &n.why));
    left.chain(open)
        .map(|(repo, place, reason)| Row {
            repo: repo.clone(),
            path: place.path.clone(),
            line: place.line,
            rules: vec![APP_SERVER_RULE.to_string()],
            severity: String::new(),
            kind: "not_assessed".to_string(),
            reason: reason.clone(),
            also: Vec::new(),
            cited: Vec::new(),
        })
        .collect()
}

/// One saved finding as the compare counts it.
pub(crate) fn saved_row(f: &Finding) -> Row {
    let own = camerata_server::rule_fit::grouping_rule_id(f);
    let mut rules = vec![unmarked(own)];
    for folded in f.flagged_by.iter().filter(|b| b.tool.is_none()) {
        let id = unmarked(&folded.rule_id);
        if !rules.contains(&id) {
            rules.push(id);
        }
    }
    // The kind as the export writes it: its tag, and `defect` for a row with none; and the
    // reason a not assessed row gives.
    let tagged = f.kind.as_ref().and_then(|k| serde_json::to_value(k).ok());
    let kind = tagged
        .as_ref()
        .and_then(|v| v["kind"].as_str().map(str::to_string))
        .unwrap_or_else(|| "defect".to_string());
    // The rules the finder cited, less those the row is filed under.
    let cited = f
        .captures
        .get(FINDER_RULES_CAPTURE)
        .into_iter()
        .flat_map(|c| c.split(','))
        .map(|r| unmarked(r.trim()))
        .filter(|r| !r.is_empty() && !rules.contains(r))
        .fold(Vec::new(), |mut all: Vec<String>, r| {
            if !all.contains(&r) {
                all.push(r);
            }
            all
        });
    let reason = tagged
        .as_ref()
        .and_then(|v| v["reason_detail"].as_str().map(str::to_string))
        .unwrap_or_default();
    Row {
        repo: f.repo.clone(),
        path: f.path.clone(),
        line: f.line,
        rules,
        severity: f.severity.to_ascii_lowercase(),
        kind,
        reason,
        also: f
            .also_locations
            .iter()
            .map(|a| AlsoAt {
                repo: a.repo.clone(),
                path: a.path.clone(),
                line: a.line,
            })
            .chain(f.compared_with.iter().map(|to| AlsoAt {
                repo: to.repo.clone(),
                path: to.path.clone(),
                line: to.line,
            }))
            .collect(),
        cited,
    }
}

/// The saved report a folder holds: a run folder's own, or that of the one run under a state
/// folder's `runs/` (an inspection run with a new, empty `CAMERATA_STATE_DIR`). A state folder
/// with more than one run fails: which run is meant is not guessed.
fn saved_report_in(dir: &Path) -> Result<std::path::PathBuf, String> {
    let own = dir.join(REPORT_FILE);
    if own.is_file() {
        return Ok(own);
    }
    let mut runs = saved_reports_under(dir);
    match runs.len() {
        1 => Ok(runs.remove(0)),
        0 => Err(format!(
            "no {REPORT_FILE} in it or in a run under its runs folder"
        )),
        n => Err(format!(
            "{n} saved runs under its runs folder: name the run folder"
        )),
    }
}

/// The saved reports of the runs a state folder holds: under `camerata/runs/<id>` as a run with
/// `CAMERATA_STATE_DIR` set to the folder leaves them (the state folder of the printed lines), or
/// under `runs/<id>` when the folder given is that `camerata` folder itself. Sorted.
fn saved_reports_under(dir: &Path) -> Vec<PathBuf> {
    let app_folder = camerata_api_types::state_dir::dir_from(Some(dir.as_os_str()), None, None);
    let mut reports: Vec<PathBuf> = [app_folder.join("runs"), dir.join("runs")]
        .iter()
        .flat_map(|runs| std::fs::read_dir(runs).into_iter().flatten().flatten())
        .map(|e| e.path().join(REPORT_FILE))
        .filter(|p| p.is_file())
        .collect();
    reports.sort();
    reports.dedup();
    reports
}

/// The app a repository name belongs to: its last part.
pub fn app_of(repo: &str) -> &str {
    repo.rsplit('/').next().unwrap_or(repo)
}
