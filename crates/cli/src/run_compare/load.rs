//! Reading a finished run: its proof of which run it is, its saved report and its record.

use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};

use camerata_api_types::audit::{FindingKind, NotAssessedReason};
use camerata_checks::clone_rules::CloneRule;
use camerata_rules::merged_ids::current_id;
use camerata_server::ai_audit::FailedPass;
use camerata_server::onboard::{Finding, ScanReport, ARCH_PREVIEW_TOOL};
use camerata_server::repeatability::finding_tier;
use camerata_server::run_store::{read_record_in, runs_dir, RunRecord};

use crate::arch_proof::rows::{run_from_path, RunInput};
use crate::arch_proof::ProofError;
use crate::repeatability_cmd::FINDING_NEUTRAL_PASSES;

use super::settings::differences;
use super::{CompareError, RunFacts};

/// A run as it is compared.
#[derive(Debug, Clone)]
pub struct LoadedRun {
    /// Its number in the result, from 1.
    pub number: usize,
    /// As it was given.
    pub given: String,
    /// Which run it is, as `camerata arch-proof` proves it.
    pub input: RunInput,
    pub report: ScanReport,
    pub record: RunRecord,
    /// The rows that report a problem, in the order of repository, file and line.
    pub problems: Vec<Finding>,
}

/// A row that says a rule was not assessed at one place. Two runs hold the same one when all of
/// this is equal.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct NotAssessedRow {
    rule: String,
    repo: String,
    path: String,
    line: usize,
    tool: Option<String>,
    reason: String,
    fact: bool,
}

impl NotAssessedRow {
    fn of(f: &Finding) -> Option<Self> {
        let Some(FindingKind::NotAssessed(n)) = &f.kind else {
            return None;
        };
        let id = current_id(&f.rule_id);
        let judged = CloneRule::ALL.iter().any(|r| current_id(r.id()) == id);
        Some(Self {
            rule: f.rule_id.clone(),
            repo: f.repo.clone(),
            path: f.path.clone(),
            line: f.line,
            tool: f.preview_tool.clone(),
            reason: format!("{:?}", n.reason),
            fact: match n.reason {
                NotAssessedReason::NoFilesMatched => true,
                NotAssessedReason::PassFailed => {
                    !judged && f.preview_tool.as_deref() == Some(ARCH_PREVIEW_TOOL)
                }
                _ => false,
            },
        })
    }

    /// How a message names it: `rule in repository`.
    pub fn name(&self) -> String {
        format!("{} in {}", self.rule, self.repo)
    }

    /// Whether the row follows from the code alone: no file is in the scope of the rule, or one of
    /// Camerata's own checkers cannot tell from what the code shows. The copied code rules report
    /// under the same tool, but there a model decides, so their row follows from a call.
    pub fn is_a_fact_about_the_code(&self) -> bool {
        self.fact
    }
}

/// Whether a row reports a problem. A convention, a missing convention and a rule that was not
/// assessed report none.
pub fn is_problem(f: &Finding) -> bool {
    finding_tier(f) != "convention"
}

/// The run folder of the saved run with this id, when there is one. Only a plain name is an id, so
/// a path never leads out of the runs folder.
fn saved_run_folder(id: &str) -> Option<PathBuf> {
    let mut parts = Path::new(id).components();
    let plain = matches!(parts.next(), Some(Component::Normal(_))) && parts.next().is_none();
    let dir = runs_dir().join(id);
    (plain && dir.join("run.json").is_file()).then_some(dir)
}

/// Why a run of a measuring command cannot be compared.
fn measurement(record: &RunRecord) -> Option<String> {
    record.origin.is_measurement().then(|| {
        format!(
            "it is not an inspection but a run of the {}",
            record.origin.label()
        )
    })
}

/// Read run number `number`, given as a path or as a saved run's id.
pub fn load(number: usize, given: &str) -> Result<LoadedRun, CompareError> {
    let fail = |problem: String| CompareError::Read {
        run: format!("run {number} ({given})"),
        problem,
    };
    let path = Path::new(given);
    let path = if path.exists() {
        path.to_path_buf()
    } else {
        saved_run_folder(given).ok_or_else(|| {
            fail(format!(
                "no such file or folder, and no saved run with this id under {}",
                runs_dir().display()
            ))
        })?
    };
    // A run of a measuring command has a record and no report: say what it is.
    if let Some(why) = read_record_in(&path).ok().as_ref().and_then(measurement) {
        return Err(fail(why));
    }
    let input = run_from_path(&path).map_err(|e| {
        fail(match e {
            ProofError::Run { problem, .. } => problem,
            other => other.to_string(),
        })
    })?;
    let Some(file) = input.report.clone() else {
        return Err(fail(
            "it holds the exported rows only, and an export shortens the quoted code that tells \
             whether two runs found the same problem. Give the saved run: its id, its run folder \
             or its state folder (a package is read too when its saved run is beside it, in the \
             folder `state`)"
                .to_string(),
        ));
    };
    let bytes = std::fs::read(&file).map_err(|e| fail(format!("{}: {e}", file.display())))?;
    let report: ScanReport = serde_json::from_slice(&bytes)
        .map_err(|e| fail(format!("{} does not read: {e}", file.display())))?;
    let folder = file.parent().unwrap_or(Path::new("."));
    if !folder.join("run.json").is_file() {
        return Err(fail(
            "its run.json is not beside its report, so which run it is and whether it finished \
             cannot be proven. Give the run folder"
                .to_string(),
        ));
    }
    let record = read_record_in(folder).map_err(|e| fail(e.to_string()))?;
    if let Some(why) = measurement(&record) {
        return Err(fail(why));
    }
    Ok(LoadedRun::new(number, given, input, report, record))
}

/// The parts of an inspection that failed. A disclosed limit of the scope is not one.
pub fn failed_parts(report: &ScanReport) -> impl Iterator<Item = &FailedPass> {
    report.failed_passes.iter().filter(|p| !p.scope_note)
}

/// Whether a failed part can change which problems an inspection reports. A failed fix text or
/// hour estimate cannot.
pub fn changes_problems(part: &FailedPass) -> bool {
    !FINDING_NEUTRAL_PASSES.contains(&part.pass.as_str())
}

impl LoadedRun {
    pub fn new(
        number: usize,
        given: &str,
        input: RunInput,
        report: ScanReport,
        record: RunRecord,
    ) -> Self {
        let mut problems: Vec<Finding> = report
            .findings
            .iter()
            .filter(|f| is_problem(f))
            .cloned()
            .collect();
        problems.sort_by(|a, b| {
            (&a.repo, &a.path, a.line, &a.rule_id).cmp(&(&b.repo, &b.path, b.line, &b.rule_id))
        });
        Self {
            number,
            given: given.to_string(),
            input,
            report,
            record,
            problems,
        }
    }

    /// How a message names the run.
    pub fn name(&self) -> String {
        format!("run {} ({})", self.number, self.given)
    }

    /// The parts that failed.
    fn failed(&self) -> impl Iterator<Item = &FailedPass> {
        failed_parts(&self.report)
    }

    /// Whether a failed part can change which problems the run reports.
    pub fn failed_part_changes_problems(&self) -> bool {
        self.failed().any(changes_problems)
    }

    /// The files a failed part left without a review, as repository and path.
    pub fn files_not_read(&self) -> BTreeSet<(&str, &str)> {
        self.failed()
            .filter(|p| p.files_not_reviewed > 0)
            .flat_map(|p| p.files.iter().map(|f| (p.repo.as_str(), f.as_str())))
            .collect()
    }

    /// The rows that say a rule was not assessed.
    pub fn not_assessed(&self) -> BTreeSet<NotAssessedRow> {
        self.report
            .findings
            .iter()
            .filter_map(NotAssessedRow::of)
            .collect()
    }

    /// The files whose problems came from an earlier inspection.
    pub fn files_reused(&self) -> usize {
        self.report
            .ledger
            .incremental()
            .map_or(0, |carry| carry.carried_files)
    }

    fn failed_lines(&self) -> Vec<String> {
        let mut lines: Vec<String> = self
            .failed()
            .map(|p| {
                let reason = p.reason.split_whitespace().collect::<Vec<_>>().join(" ");
                let files = match p.files_not_reviewed {
                    0 => String::new(),
                    n => format!(
                        "; {} not read by it",
                        crate::arch_proof::counted(n, "file", "files")
                    ),
                };
                format!("{}: {} failed ({reason}){files}", p.repo, p.pass)
            })
            .collect();
        // A run held for another reason than a failed part says so in its record.
        if lines.is_empty() {
            lines.extend(self.record.incomplete_reasons.iter().cloned());
        }
        lines
    }

    /// The run as the result shows it, with what its settings differ in from the `first` run.
    pub fn facts(&self, first: &LoadedRun) -> RunFacts {
        let m = &self.record.models;
        let mut models = Vec::new();
        let mut stage = |name: &str, model: &str| {
            if !model.is_empty() {
                models.push(format!("{name}: {model}"));
            }
        };
        stage("finder", &m.finder);
        stage("finder model", &m.finder_model);
        stage("audit", &m.audit);
        stage("calibration", &m.calibration);
        stage("group review", &m.group_review);
        stage("fix", &m.fix);
        stage("mode", &m.mode);
        RunFacts {
            run: self.number,
            given: self.given.clone(),
            run_id: self.record.run_id.clone(),
            started: self.input.proof.started.clone(),
            backend: m.backend.clone(),
            models,
            build: build_of(&self.report),
            other_settings: if self.number == first.number {
                Vec::new()
            } else {
                differences(first, self)
            },
            problems: self.problems.len(),
            other_rows: self.report.findings.len() - self.problems.len(),
            not_assessed: {
                let rows = self.not_assessed();
                let names: BTreeSet<String> = rows.iter().map(NotAssessedRow::name).collect();
                names.into_iter().collect()
            },
            failed_parts: self.failed_lines(),
            failed_part_changes_problems: self.failed_part_changes_problems(),
            files_reused: self.files_reused(),
        }
    }
}

/// The build that made the report, `not recorded` when it does not say.
fn build_of(report: &ScanReport) -> String {
    report
        .provenance
        .scanned_with
        .as_ref()
        .map_or_else(|| "not recorded".to_string(), |b| b.readme_label())
}
