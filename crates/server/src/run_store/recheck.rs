//! The recheck of a saved, incomplete inspection (`camerata inspect --recheck-saved`): finish a run
//! on a newer build by re-running only what the newer build changed, using every saved model
//! result as it was saved.
//!
//! The run saved its sealed report (`report.json`), its ledger and its stored model replies. The
//! recheck reads them and does exactly two things, and nothing else (no tool preview, no
//! dependency audit, no finder, no fix stage, no group review):
//!
//! 1. The delta: each clone check part that failed because the judge's reply could not be read is
//!    redone from the run's own data ([`crate::onboard::clone_advisory::redo`]): its request is
//!    rebuilt exactly as the scan built it, its stored reply is read with the current reader (no
//!    call), and only with the operator's explicit flag, when no stored reply settles it, is it
//!    asked once more on the model the run started with.
//! 2. The final checks, on the rows as they now stand: the convention accounting, the pipeline
//!    integrity checks and the seal. The integrity failures the first build stored are replaced
//!    with this build's result of the same checks. The release gate and the export follow in the
//!    caller, which writes nothing when the gate refuses.
//!
//! A recheck also runs the secret search over the files the inspection never reads (build output,
//! vendored code, lockfiles: [`crate::onboard::secret_only`]) when the saved run was made by a
//! build without it ([`plan_secret_search`]): over the inspected clones at their recorded commits,
//! with no model call. A new row joins the report through the same deterministic steps as the rows
//! of the redone clone check ([`post_judge_steps`]), the stage is on the ledger so the row
//! accounting adds up, and "How this was done" names the classes of file searched.
//!
//! Both builds are recorded in the run, the ledger and "How this was done" ([`RerunRecord`]).
//!
//! A COMPLETE saved run is rechecked too (#646), for the deterministic checks only: it asks no
//! model unless the operator gives `--judge-rule-fits`, and [`prepare`] refuses it before anything
//! runs when a stage would need a call. Its report becomes a new sealed version that names the
//! version it replaces ([`ReportVersion`]); a recheck that changes nothing makes none
//! ([`Rechecked::unchanged`]). The caller keeps the earlier report under its seal
//! ([`super::keep_report_version`]) before it replaces it, and never writes over a released package.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use camerata_api_types::audit::FindingKind;
use camerata_checks::clone_rules::CloneRule;

use super::engine_pin::{
    check_pin_for_rerun, client_start_refusal, EnginePin, RecheckDetail, RedoHow, RedonePart,
    ReportVersion, RerunRecord, SecretSearchRedone,
};
use super::{
    check_repo_trees, decode_seed, read_record, runs_dir, tree_state, RunOrigin, RunStore,
    REPORT_FILE,
};
use crate::ai_audit::{FailedPass, FailureClass};
use crate::llm::LlmPort;
use crate::onboard::clone_advisory::redo::{self, PlannedBatch, RedoInput, RulePlan};
use crate::onboard::clone_advisory::FAILED_PASS_NAME;
use crate::onboard::secret_only::{self, SecretOnlyClass};
use crate::onboard::{ScanReport, SealedReport, SelectedRule};
use crate::scan_ledger::{ConventionsBlock, SecretOnlyRows, SecretOnlyTotals};

/// The most clone check parts `--reask-failed-judge` may ask again unless the flag carries its own
/// count.
pub const DEFAULT_MAX_REASKED_PARTS: usize = 5;

/// Whether the recheck may ask the model again for a clone check part its stored reply does not
/// settle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReaskFlag {
    /// Never: a part that cannot be settled from its stored reply refuses the recheck. The
    /// default; the recheck then makes no model call at all.
    Off,
    /// `--reask-failed-judge`: each such part may be asked once, up to `max_parts` of them.
    Allow { max_parts: usize },
}

/// Why a recheck did not run to the end. Nothing was exported in either case.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecheckError {
    /// The run, or its saved report, is already complete: there is nothing to finish.
    AlreadyComplete(String),
    /// The recheck was refused, in plain words, naming the cause.
    Refused(String),
}

impl std::fmt::Display for RecheckError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::AlreadyComplete(m) | Self::Refused(m) => write!(f, "{m}"),
        }
    }
}

impl std::error::Error for RecheckError {}

fn refused<T>(why: impl Into<String>) -> Result<T, RecheckError> {
    Err(RecheckError::Refused(why.into()))
}

/// What the recheck needs of the command and the build that runs it.
pub struct RecheckInputs<'a> {
    pub run_id: String,
    /// The `(name, folder)` of each repo, as the run named them.
    pub sources: &'a [(String, PathBuf)],
    /// The rules the run selected, derived the way the scan derived them.
    pub selected: &'a [SelectedRule],
    pub corpus: Option<&'a camerata_rules::RuleSet>,
    pub controls: &'a crate::cost_cap::RunControls,
    /// This build, and the rule library it loaded.
    pub pin: EnginePin,
    pub client_engagement: bool,
    /// Where the run's ledger was saved (`args.state_paths()`).
    pub ledger_file: &'a Path,
    pub reask: ReaskFlag,
    /// `--judge-rule-fits` (#616): the rule fit judge may be asked about the finder-named ids
    /// that have no recorded decision. Off (the default), the recheck applies the engine's own
    /// match and the decisions the run already records, and asks nothing.
    pub judge_rule_fits: bool,
    /// Where the recheck says which model calls it makes, once its checks have passed and before
    /// its first call (#863), so a caller that reads a credential for them names the real reason.
    /// `None`: nobody asks.
    pub model_calls: Option<&'a std::sync::OnceLock<ModelCalls>>,
}

/// The model calls a recheck makes, known before the first one (#863).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ModelCalls {
    /// Clone check parts asked again (`--reask-failed-judge`): parts, not batches. A part with at
    /// least one batch whose stored reply cannot be read counts once, however many of its
    /// batches are asked.
    pub clone_parts: usize,
    /// Finder-named ids the rule fit judge is asked about (`--judge-rule-fits`).
    pub rule_fit_ids: usize,
}

/// A recheck that reached its end: the report to export and the open run to finish.
pub struct Rechecked {
    /// The saved report with the clone check redone and the final checks run again, sealed.
    pub report: SealedReport,
    /// The run, held open. The caller exports, then calls [`finish_run`] and
    /// [`RunStore::commit_recheck`].
    pub store: Arc<RunStore>,
    /// What ran again, to put on the run once the export is written.
    pub record: RerunRecord,
    /// Plain lines for the operator: what was redone and how.
    pub lines: Vec<String>,
    /// A recheck of a complete run (#646) that changed nothing in the report but the record of
    /// the recheck itself: no new version is written. Always false for any other run.
    pub unchanged: bool,
    /// The seal of the released report to keep under its seal ([`super::keep_report_version`])
    /// before the report is replaced (#646). `None` when there is none, or when the saved report
    /// is a version not yet released (the released one was kept when that version replaced it).
    pub keep_released: Option<String>,
}

/// The ledger fields the first build's own pipeline adds or recomputes AFTER it saved the ledger
/// file (`save_ledger`, before the seal) and BEFORE it saved the report (`write_report`, after
/// it), or a recheck records. The seal records the path audit, the content check and the rows it
/// sets aside (`path_hygiene`, `content`, `discarded`), and its site keying rebuilds the review
/// tree, which records the fix merge and the place merge again (`fix_merge`, `place_merge`).
/// `rerun` is the recheck's own record. Read from the order of `run_inspect` and
/// `ScanReport::seal` at build a7e1e1d5; every other field of the two copies must match exactly.
const SEALED_LATER: [&str; 6] = [
    "path_hygiene",
    "content",
    "discarded",
    "rerun",
    "fix_merge",
    "place_merge",
];

fn without_sealed_later(mut v: serde_json::Value) -> serde_json::Value {
    if let Some(o) = v.as_object_mut() {
        for key in SEALED_LATER {
            o.remove(key);
        }
    }
    v
}

/// A report as JSON without the record of the recheck that made it (`ledger.rerun`): what a
/// recheck of a complete run compares to tell whether it changed anything (#646).
fn without_rerun(mut v: serde_json::Value) -> serde_json::Value {
    if let Some(ledger) = v
        .get_mut("ledger")
        .and_then(serde_json::Value::as_object_mut)
    {
        ledger.remove("rerun");
    }
    v
}

fn discarded_tally(ledger: &serde_json::Value) -> u64 {
    ledger["discarded"]["by_reason"].as_object().map_or(0, |m| {
        m.values().filter_map(serde_json::Value::as_u64).sum()
    })
}

/// The saved sealed report of a run, read back as a report, and held to the saved ledger file:
/// both must be there and readable, the report must carry the ledger, the set-aside rows and the
/// convention records the ledger file says the run had (a missing field would read as empty and
/// quietly weaken the checks), and the report's own ledger must be the file's. A field the first
/// build did not write at all reads as its default.
pub fn load_saved_report(run_dir: &Path, ledger_file: &Path) -> Result<ScanReport, RecheckError> {
    let path = run_dir.join(REPORT_FILE);
    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(e) => {
            return refused(format!(
                "the saved report of this run is missing or cannot be read ({}: {e}). A run saves \
                 its sealed report when it ends; without it this command cannot finish the run. \
                 Restore the saved report to the run folder, or start the inspection again.",
                path.display()
            ))
        }
    };
    let unreadable = |what: &str, p: &Path, e: &dyn std::fmt::Display| {
        RecheckError::Refused(format!(
            "the saved {what} of this run could not be read ({}: {e}); it was not changed",
            p.display()
        ))
    };
    let report_v: serde_json::Value =
        serde_json::from_slice(&bytes).map_err(|e| unreadable("report", &path, &e))?;
    let report: ScanReport =
        serde_json::from_value(report_v.clone()).map_err(|e| unreadable("report", &path, &e))?;
    let ledger_bytes = std::fs::read(ledger_file).map_err(|e| {
        RecheckError::Refused(format!(
            "the saved ledger of this run is missing or cannot be read ({}: {e}); there is \
             nothing to recheck without it",
            ledger_file.display()
        ))
    })?;
    let ledger_v: serde_json::Value =
        serde_json::from_slice(&ledger_bytes).map_err(|e| unreadable("ledger", ledger_file, &e))?;
    serde_json::from_value::<crate::scan_ledger::ScanLedger>(ledger_v.clone())
        .map_err(|e| unreadable("ledger", ledger_file, &e))?;
    let missing = |field: &str| {
        RecheckError::Refused(format!(
            "the saved report of this run has no {field} (or an empty one) while the saved ledger \
             says the run had one, so the report is not the one the ledger describes and the \
             checks would run on less than the first build had; it was not changed"
        ))
    };
    if report_v
        .get("ledger")
        .is_none_or(serde_json::Value::is_null)
    {
        return Err(missing("embedded ledger"));
    }
    if discarded_tally(&ledger_v) > 0 && report.discarded.is_empty() {
        return Err(missing("set-aside rows"));
    }
    let records = ledger_v["conventions"]["rules"]
        .as_array()
        .map_or(0, Vec::len);
    if records > 0 && report.conventions.is_empty() {
        return Err(missing("convention records"));
    }
    // Both sides as they were written, never through this build's ledger type: a field added
    // after the run was saved would read as a default on one side only (#619 added
    // `input.skipped_totals.secret_only`, and every run saved before it was refused), and a field
    // this build no longer knows still counts.
    let embedded = without_sealed_later(report_v["ledger"].clone());
    let on_file = without_sealed_later(ledger_v);
    if embedded != on_file {
        let keys: std::collections::BTreeSet<&str> = [&embedded, &on_file]
            .into_iter()
            .filter_map(serde_json::Value::as_object)
            .flat_map(|o| o.keys().map(String::as_str))
            .collect();
        let differs: Vec<&str> = keys
            .into_iter()
            .filter(|k| embedded.get(*k) != on_file.get(*k))
            .collect();
        return refused(format!(
            "the ledger inside the saved report does not match the saved ledger file ({}; \
             differing: {}), so one of them is not from the end of this run; it was not changed",
            ledger_file.display(),
            differs.join(", ")
        ));
    }
    Ok(report)
}

/// The failed parts of a report, by who may redo them.
struct Failures {
    /// Clone check parts whose reply could not be read.
    clone_parts: Vec<FailedPass>,
    /// Failed parts that are not redone here and stay as saved.
    others: Vec<FailedPass>,
}

fn partition_failures(report: &ScanReport) -> Failures {
    let mut out = Failures {
        clone_parts: Vec::new(),
        others: Vec::new(),
    };
    for fp in report.failed_passes.iter().filter(|f| !f.scope_note) {
        if fp.pass == crate::scan_ledger::integrity_pass_name("convention accounting") {
            continue; // replaced by this build's own result of the same check
        }
        if fp.pass == FAILED_PASS_NAME && fp.class == FailureClass::Content {
            out.clone_parts.push(fp.clone());
        } else {
            out.others.push(fp.clone());
        }
    }
    out
}

/// The reasons the run would still be incomplete if every integrity failure and every clone check
/// part were put right: what this command cannot change.
///
/// `undecided` is how many finder-named ids neither the engine's match nor a recorded decision
/// settles: recorded not judged, or with no decision at all (a run saved before rule fit
/// existed). With `judge_rule_fits` they are work this recheck does, so they are not counted;
/// without it they hold the run, and the reason names the flag.
fn reasons_left(
    report: &ScanReport,
    failures: &Failures,
    judge_rule_fits: bool,
    undecided: usize,
) -> Vec<String> {
    let mut probe = report.clone();
    probe.failed_passes = failures.others.clone();
    let mut out = probe.incomplete_reasons_besides_rule_fit();
    if !judge_rule_fits {
        out.extend(crate::rule_fit::hold_reason(undecided));
    }
    out
}

fn saved_rows_of<'a>(
    report: &'a ScanReport,
    repo: &'a str,
    rule: CloneRule,
) -> impl Iterator<Item = &'a crate::onboard::Finding> {
    report
        .findings
        .iter()
        .filter(move |f| f.repo == repo && f.rule_id == rule.id() && redo::is_clone_row(f))
}

/// One clone check part to redo, planned from the run's data.
struct PartPlan {
    plan: RulePlan,
    files: Vec<(String, String)>,
    /// The repo's folder, where the evidence check reads the files.
    dir: PathBuf,
}

/// The clone rules armed on `repo`: every selected clone rule that applies to it.
fn armed_on<'a>(selected: &'a [SelectedRule], repo: &str) -> HashSet<&'a str> {
    selected
        .iter()
        .filter(|r| r.applies_to(repo))
        .map(|r| r.id.as_str())
        .filter(|id| camerata_checks::clone_rules::RULE_IDS.contains(id))
        .collect()
}

/// Read the repo's files the way the scan read them.
async fn read_repo_files(
    dir: &Path,
    scope: crate::onboard::scope::RepoScope,
) -> Result<Vec<(String, String)>, RecheckError> {
    let dir = dir.to_path_buf();
    tokio::task::spawn_blocking(move || {
        crate::onboard::read_local_repo_files(&dir, &scope).map(|e| e.files)
    })
    .await
    .map_err(|e| {
        RecheckError::Refused(format!(
            "reading the repository failed: {}",
            crate::crash_text::of_join(&e)
        ))
    })?
    .map_err(|e| RecheckError::Refused(format!("the repository could not be read: {e:#}")))
}

/// The operator's list of what will be asked, before any call goes out.
fn render_asks(asks: &[(&RulePlan, &PlannedBatch)], model: &str) -> String {
    let mut out = format!(
        "Asking {} clone check part(s) again, once each, on {model}, the model this inspection \
         started with. These calls are made on this build and recorded in the run, the ledger \
         and the report:\n",
        asks.len()
    );
    for (plan, batch) in asks {
        out.push_str(&format!(
            "  - clone check for rule {} in {}, {}\n",
            plan.rule.id(),
            plan.repo,
            batch.describe()
        ));
    }
    out
}

/// What the checks of a recheck settle before anything is asked or written.
struct Prepared {
    record: super::RunRecord,
    saved_pin: EnginePin,
    report: ScanReport,
    parts: Vec<PartPlan>,
    judge_model: String,
    secret: SecretStep,
    /// For a run a client holds a package from (#646): the version the recheck's report would
    /// be, naming the released version it replaces.
    replaces: Option<ReportVersion>,
    /// The saved report is the released one (#646): a changed report is a new version, and the
    /// released report is kept under its seal before it is replaced. False when the saved report
    /// is a version not yet released, whose number, seal and date are carried forward.
    saved_is_released: bool,
}

/// What the recheck does about the secret search over files the inspection never reads.
enum SecretStep {
    /// The saved run already had it: nothing to add.
    AlreadySearched,
    /// It cannot be run on this checkout, said in plain words. The report is not changed by it
    /// and makes no claim about these files.
    NotRun(String),
    /// Run over the repositories: the rows it would add and what it opened.
    Planned(SecretPlan),
}

/// The secret search over build output, vendored code and lockfiles, done before anything is
/// written, so the dry run and the real recheck report the same rows.
struct SecretPlan {
    repos: Vec<RepoSecrets>,
    totals: SecretOnlyTotals,
    /// New rows by class: found there and not already a saved row at the same place. Counted as
    /// found; the dry run and the real run count them again after the merge steps (#647).
    new_rows: SecretOnlyRows,
}

struct RepoSecrets {
    repo: String,
    dir: PathBuf,
    /// The repo's audited files, as the scan read them (context for the new rows' steps).
    files: Vec<(String, String)>,
    rows: Vec<crate::onboard::Finding>,
}

/// The refusal for a batch whose stored reply the journal would hand back as its own.
fn replay_refusal(plan: &RulePlan, batch: &PlannedBatch) -> String {
    format!(
        "the stored reply for the clone check of rule {} in {} ({}) names no verdict for the \
         candidates asked about, and asking again would return the same stored reply. No export \
         was written.",
        plan.rule.id(),
        plan.repo,
        batch.describe()
    )
}

/// Every check and refusal of the recheck, in order, up to the point where it would make a model
/// call or write a file. The real recheck and the dry-run both go through here, so the dry-run
/// reports exactly the refusals the real run would. `llm_available` is whether a model would be
/// handed to the asks; `announce` is told what would be asked.
async fn prepare(
    inputs: &RecheckInputs<'_>,
    llm_available: bool,
    mut announce: Option<&mut (dyn FnMut(&str) + Send)>,
) -> Result<Prepared, RecheckError> {
    let run_id = inputs.run_id.as_str();
    let record = read_record(run_id).map_err(|e| RecheckError::Refused(e.to_string()))?;
    if record.origin == RunOrigin::Cockpit {
        return refused(format!(
            "run {run_id} was started from the cockpit; `camerata inspect --recheck-saved` \
             rechecks runs started from the command line"
        ));
    }
    // The finder-named ids neither the engine's match nor a recorded decision settles (#616).
    let undecided_ids = |report: &ScanReport| {
        crate::rule_fit::settle_by_engine(
            &report.findings,
            &mut report.ledger.rule_fit().clone(),
            inputs.corpus,
            inputs.selected,
            Some(&report.ledger),
        )
        .len()
    };
    // A complete run (#646) is rechecked for the deterministic checks only: it never asks a model
    // unless the operator gives `--judge-rule-fits` (#616), and it is refused below, before
    // anything runs, when any stage would need a call. A run left running by a killed recheck of
    // a complete run is still complete.
    let complete = record.settled_complete();
    // A client inspection is exported only from a build that can be named exactly.
    if let Some(why) = client_start_refusal(inputs.client_engagement, &inputs.pin.build) {
        return refused(why);
    }
    check_pin_for_rerun(
        record.pin.as_ref(),
        &inputs.pin.build,
        &inputs.pin.corpus_version,
    )
    .map_err(|why| {
        if record.export_part_failed_alone() && !record.export_held() {
            // The one way to import this run is a recheck that records why its export was
            // refused; saying so keeps the refusal from being a dead end.
            RecheckError::Refused(format!(
                "{why} This run's export was refused and its record does not say why (it was \
                 saved before the record kept the reason), so it cannot be imported until a \
                 recheck records it. With this recheck refused, either use a build and rule \
                 library that match the run's, or run a new inspection."
            ))
        } else {
            RecheckError::Refused(why)
        }
    })?;
    let Some(saved_pin) = record.pin.clone() else {
        return refused("this run did not record the build it started on");
    };
    let run_dir = runs_dir().join(run_id);
    let report = load_saved_report(&run_dir, inputs.ledger_file)?;
    // A held run (every part done, only the client release gate refused) has a report with nothing
    // unfinished, and is rechecked all the same: the final checks and the export run again on this
    // build, so a later fix to them reaches the saved run with no model call.
    // Finder-named ids nothing has settled are work too (#616): with `--judge-rule-fits` the
    // judge is asked; without it the recheck records them not judged, so the run says it is held.
    let undecided = undecided_ids(&report);
    // A complete run with finder-named ids nobody judged is not complete (#646): only the judge,
    // a model call, can finish them, and a plain recheck of a complete run asks nothing.
    if complete && undecided > 0 && !inputs.judge_rule_fits {
        return refused(format!(
            "run {run_id} is complete, but {undecided} finder-named id(s) have no rule fit \
             decision, and only the rule fit judge (a model call) can decide them. A recheck of a \
             complete run makes no model call unless --judge-rule-fits is given. Nothing was asked \
             and nothing was written."
        ));
    }
    if complete && undecided > 0 && !llm_available {
        return refused(
            "no model is available to ask the rule fit judge. Nothing was asked and nothing was \
             written.",
        );
    }
    if !complete
        && report.incomplete_reasons().is_empty()
        && record.incomplete_reasons.is_empty()
        && !record.export_held()
        && !record.export_part_failed_alone()
        && undecided == 0
    {
        return Err(RecheckError::AlreadyComplete(format!(
            "the saved report of run {run_id} has nothing left unfinished, so there is nothing \
             to recheck"
        )));
    }

    // What this command cannot change is named now, before anything is read or asked: a client
    // export would be refused for it at the end.
    let mut failures = partition_failures(&report);
    // A failed rule fit judge call (#616) is a part this recheck redoes when it may ask the judge.
    if inputs.judge_rule_fits {
        failures
            .others
            .retain(|f| !crate::rule_fit::judge::is_failed_pass(f));
    }
    let left = reasons_left(&report, &failures, inputs.judge_rule_fits, undecided);
    if inputs.client_engagement && !left.is_empty() {
        // Finder-named ids not judged are the one reason left that this same command finishes
        // with `--judge-rule-fits`; the refusal says so rather than that nothing can.
        let only_the_hold =
            !inputs.judge_rule_fits && reasons_left(&report, &failures, true, undecided).is_empty();
        return refused(format!(
            "this recheck redoes the final checks and a clone check part whose reply could not \
             be read, and the run has more that stays unfinished, so a client export would be \
             refused: {}. {}Nothing was asked and no export was written.",
            left.join("; "),
            if only_the_hold {
                ""
            } else {
                "This command cannot finish this run. "
            }
        ));
    }

    // ── The delta: the clone check parts that failed ──────────────────────────────────────────
    let mut parts: Vec<PartPlan> = Vec::new();
    let judge_model = saved_pin.clone_judge_model.trim().to_string();
    if !failures.clone_parts.is_empty() {
        if judge_model.is_empty() {
            return refused(
                "this run did not record the model its clone check used, so the failed clone \
                 check cannot be redone",
            );
        }
        // The clone check tells the first build's answers from a later recheck's own re-ask by
        // the saved report's seal time (#617). Without a readable one it cannot, so it refuses
        // rather than fall back to a rule that could take a re-ask for the original answer.
        let sealed_at = report.provenance.finished_at.trim();
        if chrono::DateTime::parse_from_rfc3339(sealed_at).is_err() {
            let read = if sealed_at.is_empty() {
                "it is empty".to_string()
            } else {
                format!("it reads `{sealed_at}`, which is not a time")
            };
            return refused(format!(
                "the saved report of run {run_id} does not record when it was sealed \
                 (provenance.finished_at: {read}), so the failed clone check cannot tell the \
                 first build's answers from a later recheck's own re-ask. Nothing was asked and \
                 no export was written. Run a new inspection to finish this work."
            ));
        }
        let trees = inputs
            .sources
            .iter()
            .map(|(name, dir)| (name.clone(), tree_state(dir)))
            .collect::<Vec<_>>();
        check_repo_trees(&record, &trees)
            .map_err(|e| RecheckError::Refused(format!("the clone check cannot be redone: {e}")))?;
        let seed = decode_seed(&record.nonce_seed);
        let mut files_by_repo: HashMap<String, Vec<(String, String)>> = HashMap::new();
        for fp in &failures.clone_parts {
            let Some(rule) = redo::rule_of_failure(&fp.reason) else {
                return refused(format!(
                    "the failed clone check part for {} names no clone rule this command knows \
                     ({}); it cannot be redone",
                    fp.repo, fp.reason
                ));
            };
            let Some((_, dir)) = inputs.sources.iter().find(|(name, _)| name == &fp.repo) else {
                return refused(format!(
                    "repository {} of the failed clone check was not given to this command",
                    fp.repo
                ));
            };
            if !files_by_repo.contains_key(&fp.repo) {
                let files = read_repo_files(dir, inputs.controls.scope.for_repo(&fp.repo)).await?;
                files_by_repo.insert(fp.repo.clone(), files);
            }
            let files = files_by_repo[&fp.repo].clone();
            let armed = armed_on(inputs.selected, &fp.repo);
            let mut plan = crate::prompt_frame::with_seed(Some(seed), async {
                redo::plan_rule(&RedoInput {
                    repo: &fp.repo,
                    files: &files,
                    armed: &armed,
                    rule,
                    judge_model: &judge_model,
                    corpus: inputs.corpus,
                    run_dir: &run_dir,
                    original: redo::OriginalReader::for_build(saved_pin.build.commit.as_deref()),
                    final_attempt: Some(record.attempt).filter(|a| *a > 0),
                    sealed_at: Some(sealed_at),
                })
            })
            .await;
            if plan.batches.is_empty() {
                return refused(format!(
                    "the clone search finds no candidates for rule {} in {} now, though the run \
                     found some: the repository is not the tree the run read. Nothing was asked \
                     and no export was written.",
                    rule.id(),
                    fp.repo
                ));
            }
            // A batch the scan never sent, or batched differently (its verdict cache held some
            // candidates and the run does not record which), has no stored call under its
            // rebuilt key. It is never asked.
            if let Some(batch) = plan.unsent().next() {
                return refused(format!(
                    "the clone check for rule {} in {} cannot be redone: {} has no call stored \
                     under its rebuilt request, so the batch layout of the first build cannot be \
                     reproduced (or that batch was never sent), and this command asks only batches \
                     the first build sent. Nothing was asked and no export was written.",
                    rule.id(),
                    fp.repo,
                    batch.describe()
                ));
            }
            // The saved rows of a part judged in part are tied to its batches by candidate id
            // before anything is redone; rows that cannot be tied refuse rather than risk a
            // second row for a candidate.
            let traces = redo::SavedTraces {
                rows: saved_rows_of(&report, &fp.repo, rule)
                    .filter(|r| !matches!(r.kind, Some(FindingKind::NotAssessed(_))))
                    .collect(),
                discarded: report
                    .discarded
                    .iter()
                    .filter(|f| {
                        f.repo == fp.repo && f.rule_id == rule.id() && redo::is_clone_row(f)
                    })
                    .collect(),
                folded: report
                    .findings
                    .iter()
                    .filter(|f| f.repo == fp.repo)
                    .flat_map(|f| &f.flagged_by)
                    .filter(|b| b.rule_id == rule.id() && redo::is_clone_source(b.tool.as_deref()))
                    .map(|b| (b.path.as_str(), b.line))
                    .collect(),
            };
            if let Err(why) = plan.tie_to_saved_rows(&traces) {
                return refused(format!(
                    "the clone check for rule {} in {} was judged in part by build {}, and its \
                     saved rows cannot be tied to its batches ({why}), so finishing it could \
                     count a candidate twice. Nothing was asked and no export was written.",
                    rule.id(),
                    fp.repo,
                    saved_pin.build.short_commit().unwrap_or_default()
                ));
            }
            parts.push(PartPlan {
                plan,
                files,
                dir: dir.clone(),
            });
        }
    }

    // What no stored reply settles may be asked once, with the operator's flag and no other way.
    let unread: Vec<(&RulePlan, &PlannedBatch)> = parts
        .iter()
        .flat_map(|p| p.plan.unread().map(move |b| (&p.plan, b)))
        .collect();
    // A complete run's recheck never asks the clone judge again (#646).
    if complete && !unread.is_empty() {
        return refused(format!(
            "run {run_id} is complete, and {} clone check part(s) could be settled only by asking \
             the model again. A recheck of a complete run makes no such call. Nothing was asked \
             and nothing was written.",
            unread.len()
        ));
    }
    if !unread.is_empty() {
        let max = match inputs.reask {
            ReaskFlag::Off => {
                let mut out = format!(
                    "{} clone check part(s) cannot be settled from the replies the run stored, \
                     and no model may be asked without --reask-failed-judge. Nothing was sent \
                     and no export was written. The parts:\n",
                    unread.len()
                );
                for (plan, batch) in &unread {
                    out.push_str(&format!(
                        "  - clone check for rule {} in {}, {}\n",
                        plan.rule.id(),
                        plan.repo,
                        batch.describe()
                    ));
                }
                out.push_str(&format!(
                    "With --reask-failed-judge each is asked once on {judge_model}, the model \
                     this inspection started with."
                ));
                return refused(out);
            }
            ReaskFlag::Allow { max_parts } => max_parts,
        };
        if unread.len() > max {
            return refused(format!(
                "{} clone check part(s) would be asked again, more than the {max} allowed. \
                 Nothing was sent and no export was written. Give --reask-failed-judge=<COUNT> \
                 to allow more.",
                unread.len()
            ));
        }
        if !llm_available {
            return refused(
                "no model is available to ask the clone check parts again. Nothing was sent and \
                 no export was written.",
            );
        }
        // A stored reply the journal would hand back as its own is the one that was read and
        // held no verdict: asking would return it again and be no call at all.
        if let Some((plan, batch)) = unread
            .iter()
            .find(|(_, b)| super::journal::stored_would_replay(&run_dir, b.request()))
        {
            return refused(replay_refusal(plan, batch));
        }
        check_spend(inputs, &run_dir, &unread)?;
        if let Some(say) = announce.as_mut() {
            say(&render_asks(&unread, &judge_model));
        }
    }
    drop(unread);
    // The rule fit judge on a complete run (#646): the estimate is said before any call.
    if complete && undecided > 0 {
        if let Some(say) = announce.as_mut() {
            let mut block = report.ledger.rule_fit().clone();
            let to_judge = crate::rule_fit::settle_by_engine(
                &report.findings,
                &mut block,
                inputs.corpus,
                inputs.selected,
                Some(&report.ledger),
            );
            say(&format!(
                "{}. This run is complete, and --judge-rule-fits sends these model calls now; \
                 the run record will note them.\n",
                crate::rule_fit::judge::plan_line(to_judge.len(), &block)
            ));
        }
    }
    // The version this recheck would make when a client holds a package from the run (#646),
    // decided from what outlives a recheck that ended held ([`super::RunRecord::released_seal`]),
    // never the status alone. While the saved report is the released one, a changed report is a
    // new version replacing it, dated as that version was dated. Once a recheck that ended held
    // or refused replaced it, the saved report is a version not yet released: its number, the
    // seal and the date it replaces are carried forward, since the report the client holds has
    // not changed.
    let mut saved_is_released = false;
    let replaces = if record.has_released_package() {
        let bytes = std::fs::read(run_dir.join(REPORT_FILE)).map_err(|e| {
            RecheckError::Refused(format!("the saved report could not be read: {e}"))
        })?;
        let current = super::report_seal(&bytes);
        let released = match (&record.released_seal, complete) {
            (Some(seal), false) => seal.clone(),
            _ => current.clone(),
        };
        let saved_version = report.ledger.rerun().and_then(|r| r.version.clone());
        if released == current {
            saved_is_released = true;
            Some(ReportVersion {
                number: saved_version.as_ref().map_or(1, |v| v.number) + 1,
                replaces_seal: current,
                replaces_dated: crate::report_export::version_dates(&report).dated,
                dated: String::new(),
            })
        } else {
            match saved_version {
                Some(v) if v.replaces_seal == released => Some(v),
                _ => {
                    return refused(format!(
                        "run {run_id} released a package, and its saved report is neither the \
                         released one nor a version made from it. Nothing was asked and nothing \
                         was written."
                    ))
                }
            }
        }
    } else {
        None
    };
    let secret = plan_secret_search(inputs, &record, &report).await;
    Ok(Prepared {
        record,
        saved_pin,
        report,
        parts,
        judge_model,
        secret,
        replaces,
        saved_is_released,
    })
}

/// Plan the secret search over build output, vendored code and lockfiles for a saved run made by a
/// build without it. Read-only and deterministic: the repositories are checked at the commits the
/// run recorded (the same test as the clone check), each file is opened one at a time by the
/// scan's own secret rules, and a row at the rule, path and line of a saved row is not added.
async fn plan_secret_search(
    inputs: &RecheckInputs<'_>,
    record: &super::RunRecord,
    report: &ScanReport,
) -> SecretStep {
    if report.ledger.input().skipped_totals.secret_only.ran {
        return SecretStep::AlreadySearched;
    }
    // A run that did not run the security floor did not search for secrets at all, so there is
    // nothing to extend: it is not made to.
    let floor_ran = |repo: &str| {
        crate::onboard::audit::SECRET_SHAPED_RULES
            .iter()
            .all(|rid| {
                report
                    .ledger
                    .rule_for_repo(rid, repo)
                    .is_some_and(|r| r.ran)
            })
    };
    if !inputs.sources.iter().all(|(name, _)| floor_ran(name)) {
        return SecretStep::NotRun(
            "the saved run did not run its secret checks on every repository, so it did not search for secrets and the search is not added to it"
                .to_string(),
        );
    }
    let trees = inputs
        .sources
        .iter()
        .map(|(name, dir)| (name.clone(), tree_state(dir)))
        .collect::<Vec<_>>();
    if let Err(e) = check_repo_trees(record, &trees) {
        return SecretStep::NotRun(format!(
            "the secret search over build output, vendored code and lockfiles was not run: {e}"
        ));
    }
    let saved: HashSet<(String, String, String, usize)> = report
        .findings
        .iter()
        .chain(report.discarded.iter())
        .map(|f| (f.repo.clone(), f.rule_id.clone(), f.path.clone(), f.line))
        .collect();
    let mut plan = SecretPlan {
        repos: Vec::new(),
        totals: SecretOnlyTotals::default(),
        new_rows: SecretOnlyRows::default(),
    };
    let mut used = 0u64;
    for (name, dir) in inputs.sources {
        let scope = inputs.controls.scope.for_repo(name);
        let (root, repo) = (dir.clone(), name.clone());
        let before = used;
        let done = tokio::task::spawn_blocking(move || {
            let extracted = crate::onboard::read_local_repo_files(&root, &scope)?;
            let mut used = before;
            let found = secret_only::search(
                &root,
                &repo,
                &extracted.secret_only,
                &extracted.secret_only_unnamed,
                &mut used,
                secret_only::MAX_SECRET_ONLY_TOTAL_BYTES,
            );
            Ok::<_, anyhow::Error>((extracted.files, found, used))
        })
        .await;
        let (files, mut found, spent) = match done {
            Ok(Ok(x)) => x,
            Ok(Err(e)) => {
                return SecretStep::NotRun(format!(
                    "the secret search was not run: the repository {name} could not be read ({e:#})"
                ))
            }
            Err(e) => {
                return SecretStep::NotRun(format!(
                    "the secret search was not run: reading {name} failed ({})",
                    crate::crash_text::of_join(&e)
                ))
            }
        };
        used = spent;
        crate::onboard::audit::enrich_secret_context(&mut found.findings, &files);
        crate::onboard::attach_secret_history_capture(&mut found.findings, dir).await;
        found.findings.retain(|f| {
            !saved.contains(&(f.repo.clone(), f.rule_id.clone(), f.path.clone(), f.line))
        });
        count_by_class(&mut plan.new_rows, &found.findings);
        plan.totals.add(found.totals);
        plan.repos.push(RepoSecrets {
            repo: name.clone(),
            dir: dir.clone(),
            files,
            rows: found.findings,
        });
    }
    SecretStep::Planned(plan)
}

/// Add `rows` to `counts` by the class of the path each was found at.
fn count_by_class(counts: &mut SecretOnlyRows, rows: &[crate::onboard::Finding]) {
    for f in rows {
        match secret_only::class_of_searched_path(&f.path) {
            Some(SecretOnlyClass::Generated) => counts.generated += 1,
            Some(SecretOnlyClass::Vendored) => counts.vendored += 1,
            Some(SecretOnlyClass::Lockfile) => counts.lockfile += 1,
            None => {}
        }
    }
}

/// The rows the secret search would add, by class, counted after the scan's own merge steps the
/// way the real run counts what it added (#647): the steps run on a copy of the saved report, so
/// a collapse or a stack exception that joins or sets aside a row found is counted as the real
/// run counts it. Read-only: the saved report is not changed.
fn count_after_merge_steps(
    report: &ScanReport,
    plan: &SecretPlan,
    corpus: Option<&camerata_rules::RuleSet>,
) -> SecretOnlyRows {
    let mut scratch = report.clone();
    let mut counts = SecretOnlyRows::default();
    for repo in &plan.repos {
        let rows = post_judge_steps(
            &mut scratch,
            &repo.repo,
            &repo.files,
            &repo.dir,
            repo.rows.clone(),
            corpus,
        );
        count_by_class(&mut counts, &rows);
    }
    counts
}

/// The operator's lines on the secret search: what it would add (dry run) or added.
fn secret_lines(step: &SecretStep, done: bool) -> Vec<String> {
    match step {
        SecretStep::AlreadySearched => vec![
            "secret search over build output, vendored code and lockfiles: the saved run already \
             had it, nothing to add"
                .to_string(),
        ],
        SecretStep::NotRun(why) => vec![format!(
            "secret search over build output, vendored code and lockfiles: {why}"
        )],
        SecretStep::Planned(plan) => {
            // Both count after the scan's own merge steps (#647): the dry run on a copy of the
            // saved report, the real run the rows it added.
            let (verb, note) = if done {
                ("added", "")
            } else {
                ("would add", " (counted after the merge steps)")
            };
            let mut lines = vec![format!(
                "secret search over build output, vendored code and lockfiles, on this build, no \
                 model call: {} file(s) opened, {verb} {} new row(s){note}",
                plan.totals.searched(),
                plan.new_rows.total()
            )];
            for c in SecretOnlyClass::ALL {
                let t = c.of(&plan.totals);
                let n = match c {
                    SecretOnlyClass::Generated => plan.new_rows.generated,
                    SecretOnlyClass::Vendored => plan.new_rows.vendored,
                    SecretOnlyClass::Lockfile => plan.new_rows.lockfile,
                };
                lines.push(format!(
                    "  {}: {} file(s) met, {} opened, {verb} {n} new row(s)",
                    c.label(),
                    t.files,
                    t.searched
                ));
            }
            lines
        }
    }
}

/// Whether `opened`, the record read under the run's lock, is the record `checked` that the
/// recheck's checks were made on. A record that cannot be compared (nothing was opened, or either
/// side cannot be written out) is not the same: the recheck is refused, never assumed to match.
fn opened_as_checked(checked: &super::RunRecord, opened: Option<&super::RunRecord>) -> bool {
    match (
        serde_json::to_value(checked),
        opened.map(serde_json::to_value),
    ) {
        (Ok(checked), Some(Ok(opened))) => checked == opened,
        _ => false,
    }
}

/// Finish an incomplete saved run on this build; see the module doc. `llm` is used only for the
/// parts [`ReaskFlag::Allow`] lets be asked again, once each, after `announce` has listed them.
pub async fn recheck_saved_run(
    inputs: &RecheckInputs<'_>,
    llm: Option<&dyn LlmPort>,
    announce: &mut (dyn FnMut(&str) + Send),
) -> Result<Rechecked, RecheckError> {
    let run_id = inputs.run_id.as_str();
    let Prepared {
        record,
        saved_pin,
        mut report,
        parts,
        judge_model,
        secret,
        replaces,
        saved_is_released,
    } = prepare(inputs, llm.is_some(), Some(announce)).await?;
    // Which model calls this recheck makes, said before the first (#863).
    if let (Some(cell), Some(_)) = (inputs.model_calls, llm) {
        let rule_fit_ids = if inputs.judge_rule_fits {
            crate::rule_fit::settle_by_engine(
                &report.findings,
                &mut report.ledger.rule_fit().clone(),
                inputs.corpus,
                inputs.selected,
                Some(&report.ledger),
            )
            .len()
        } else {
            0
        };
        let _ = cell.set(ModelCalls {
            clone_parts: parts
                .iter()
                .filter(|p| p.plan.unread().next().is_some())
                .count(),
            rule_fit_ids,
        });
    }
    // A complete run's report before the recheck, to tell whether the recheck changed anything
    // (#646): a recheck that changes nothing makes no new version.
    let complete = record.settled_complete();
    let before = complete.then(|| without_rerun(serde_json::to_value(&report).unwrap_or_default()));
    let keep_released = replaces
        .as_ref()
        .filter(|_| saved_is_released)
        .map(|v| v.replaces_seal.clone());

    // From here the run is opened (its lock held) and every way out finishes it.
    let store = RunStore::open(run_id).map_err(|e| RecheckError::Refused(e.to_string()))?;
    // A refusal from here on leaves the run's record as it was found under the lock (#644).
    store.restore_run_json_as_opened_on_drop();
    // Every check above was made on the record read before the lock: refuse if the run is not
    // that record any more (another process worked on it in between).
    if !opened_as_checked(&record, store.record_as_opened().as_ref()) {
        return Err(RecheckError::Refused(format!(
            "run {run_id} changed while the recheck was being prepared (another process worked \
             on it); nothing was changed, run the recheck again"
        )));
    }
    let abandon = |_store: &RunStore, _report: &ScanReport, why: String| RecheckError::Refused(why);

    let mut answers: Vec<Vec<crate::onboard::clone_advisory::prompt::ParsedBatch>> = Vec::new();
    let mut detail = RecheckDetail::default();
    let mut spent: Vec<redo::SpentCall> = Vec::new();
    {
        // The re-ask goes through the run's own seam, as every call of a run does: journaled,
        // with the long network wait around it, on the run's control when one is in scope (the
        // operator's stop refuses it and ends its wait).
        let control = crate::operator_stop::current_run_control()
            .unwrap_or_else(|| std::sync::Arc::new(crate::operator_stop::RunControl::new()));
        // A stop of the re-ask writes its failure report beside the run's ledger, and names the
        // run even once the folder was let go.
        control.set_ledger_file(inputs.ledger_file.to_path_buf());
        // The control lets go of the run's folder when the re-ask is over, whichever way it ends.
        let _release = crate::operator_stop::ReleaseStoreOnDrop(control.clone());
        let journaled = llm
            .map(|l| crate::network_wait::run_model_seam(l, Some(store.clone()), control.clone()));
        for part in &parts {
            let mut got = Vec::new();
            let mut asked_again = 0usize;
            let mut reasked_from: Option<String> = None;
            for batch in &part.plan.batches {
                if let Some(read) = &batch.read {
                    got.push(read.clone());
                    continue;
                }
                let Some(model) = journaled.as_deref() else {
                    return Err(abandon(
                        &store,
                        &report,
                        "no model is available".to_string(),
                    ));
                };
                // A stored reply the journal would hand back as its own is the one that was read
                // and held no verdict: asking would return it again and be no call at all.
                if model.replays(batch.request()) {
                    return Err(abandon(&store, &report, replay_refusal(&part.plan, batch)));
                }
                reasked_from.get_or_insert_with(super::now);
                let asked_call = crate::prompt_frame::with_seed(
                    Some(decode_seed(&record.nonce_seed)),
                    redo::ask_once(model, part.plan.rule, batch),
                )
                .await;
                spent.extend(asked_call.spent);
                match asked_call.read {
                    Ok(read) => {
                        asked_again += 1;
                        got.push(read);
                    }
                    Err(why) => {
                        return Err(abandon(
                            &store,
                            &report,
                            format!(
                                "the clone check for rule {} in {} ({}) was asked again once \
                                 and still could not be settled: {why}. No export was written.",
                                part.plan.rule.id(),
                                part.plan.repo,
                                batch.describe()
                            ),
                        ))
                    }
                }
            }
            detail.clone_parts.push(RedonePart {
                repo: part.plan.repo.clone(),
                rule: part.plan.rule.id().to_string(),
                candidates: part.plan.found(),
                batches: part.plan.batches.len(),
                asked_again,
                reasked_attempt: reasked_from.as_ref().map(|_| store.record().attempt),
                reasked_from,
                how: if asked_again == 0 {
                    RedoHow::ReadStored
                } else {
                    RedoHow::AskedAgain {
                        model: judge_model.clone(),
                    }
                },
            });
            answers.push(got);
        }
    }

    // ── Join the verdicts the way the scan does, then run the final checks ────────────────────
    let mut lines: Vec<String> = Vec::new();
    for (part, answered) in parts.into_iter().zip(answers) {
        let (repo, rule) = (part.plan.repo.clone(), part.plan.rule);
        let (outcome, counts) = redo::settle(
            part.plan,
            &answered,
            &part.files,
            &judge_model,
            inputs.corpus,
        );
        // A fresh clone row at the rule, path and line of a saved row would duplicate a place.
        // The saved rows are not changed and the fresh row is not folded into them: refused,
        // before anything is written, with the count only.
        let saved_places: HashSet<(&str, usize)> = report
            .findings
            .iter()
            .filter(|f| f.repo == repo && f.rule_id == rule.id() && f.line > 0)
            .map(|f| (f.path.as_str(), f.line))
            .collect();
        let duplicates = outcome
            .findings
            .iter()
            .filter(|f| saved_places.contains(&(f.path.as_str(), f.line)))
            .count();
        if duplicates > 0 {
            return Err(RecheckError::Refused(format!(
                "the clone check for rule {} in {} would add {duplicates} row(s) at the same \
                 rule, path and line as a saved row, which would show a place twice. Saved rows \
                 are not changed and fresh ones are not merged into them, so nothing was written \
                 and no export was made.",
                rule.id(),
                repo
            )));
        }
        let rows_in = report.findings.len();
        let removed = {
            let before = report.findings.len();
            report.findings.retain(|f| {
                !(f.repo == repo
                    && f.rule_id == rule.id()
                    && redo::is_clone_row(f)
                    && matches!(f.kind, Some(FindingKind::NotAssessed(_))))
            });
            before - report.findings.len()
        };
        let mut fresh = outcome.findings.clone();
        fresh.extend(outcome.not_assessed.iter().cloned());
        let fresh = post_judge_steps(
            &mut report,
            &repo,
            &part.files,
            &part.dir,
            fresh,
            inputs.corpus,
        );
        let added = fresh.len();
        report.findings.extend(fresh);
        let emitted = outcome
            .findings
            .iter()
            .filter(|f| f.rule_id == rule.id())
            .count();
        let fully = counts.coverage_gaps() == 0;
        report.ledger.settle_clone_rule(
            &repo,
            rule.id(),
            fully,
            (!fully).then(|| crate::onboard::clone_advisory::partial_skip_reason(&counts)),
            emitted,
        );
        report
            .ledger
            .note_model_took_part(&repo, rule.id(), counts.asked_a_model());
        let mut acc = crate::scan_ledger::StageAccounting::default();
        acc.other
            .push(("not_assessed_row_replaced".to_string(), removed));
        acc.push_added("clone_advisory_findings", added);
        report.ledger.record_stage_for_repo(
            &repo,
            "clone-advisory-recheck",
            rows_in,
            report.findings.len(),
            acc,
        );
        report.failed_passes.retain(|f| {
            !(f.pass == FAILED_PASS_NAME && f.repo == repo && f.reason.starts_with(rule.id()))
        });
        lines.push(format!(
            "clone check for rule {} in {}: {} judged, {} confirmed",
            rule.id(),
            repo,
            counts.judged,
            counts.confirmed
        ));
    }
    // ── The secret search over build output, vendored code and lockfiles ──────────────────────
    let mut secret = secret;
    if let SecretStep::Planned(plan) = &mut secret {
        // The rows the search ADDED, by class, counted from the rows the scan's own steps
        // returned (a collapse or a stack exception can join or set aside some of those found).
        plan.new_rows = SecretOnlyRows::default();
        for repo in std::mem::take(&mut plan.repos) {
            let rows_in = report.findings.len();
            let by_rule: Vec<String> = repo.rows.iter().map(|f| f.rule_id.clone()).collect();
            let rows = post_judge_steps(
                &mut report,
                &repo.repo,
                &repo.files,
                &repo.dir,
                repo.rows,
                inputs.corpus,
            );
            let added = rows.len();
            count_by_class(&mut plan.new_rows, &rows);
            // The rule ledger counts what each rule emitted at detection, as the scan does.
            let mut per_rule: std::collections::BTreeMap<&str, usize> =
                std::collections::BTreeMap::new();
            for rule in &by_rule {
                *per_rule.entry(rule.as_str()).or_insert(0) += 1;
            }
            for (rule, n) in per_rule {
                report.ledger.add_rule_rows(&repo.repo, rule, n);
            }
            report.findings.extend(rows);
            let mut acc = crate::scan_ledger::StageAccounting::default();
            acc.push_added("secret_only_findings", added);
            report.ledger.record_stage_for_repo(
                &repo.repo,
                "secret-search-recheck",
                rows_in,
                report.findings.len(),
                acc,
            );
        }
        report.ledger.record_secret_only_recheck(plan.totals);
        if plan.totals.any() {
            detail.secret_search = Some(SecretSearchRedone {
                files: plan.totals,
                new_rows: plan.new_rows,
            });
        }
    }
    lines.extend(secret_lines(&secret, true));
    add_spend(&mut report, &spent);
    // ── Rule fit (#616): the engine's match and the recorded decisions always; the judge only
    // with `--judge-rule-fits`, and then only for the ids with no recorded decision ────────────
    let fit = match (inputs.judge_rule_fits, llm) {
        (true, Some(model)) => {
            let journaled = super::journal::wrap(model, store.clone());
            // The judge is asked on the model the run pinned at its start; a run pinned before
            // rule fit existed has none and uses the model named now.
            let mut fit_controls = inputs.controls.clone();
            if let Some(note) = saved_pin.hold_rule_fit_model(&mut fit_controls) {
                lines.push(note);
            }
            // A run pinned before rule fit existed has no model pinned: the first recheck that
            // asks the judge pins the model it asked on, so every later recheck uses the same.
            if saved_pin.rule_fit_model.trim().is_empty() {
                if let Err(e) = store.pin_rule_fit_model(&fit_controls.rule_fit_model_for()) {
                    return Err(abandon(
                        &store,
                        &report,
                        format!("the rule fit model could not be pinned on the run: {e}"),
                    ));
                }
            }
            crate::prompt_frame::with_seed(
                Some(decode_seed(&record.nonce_seed)),
                crate::rule_fit::judge::fit_invented_rules(
                    &mut report,
                    journaled.as_ref(),
                    &fit_controls,
                    inputs.corpus,
                    inputs.selected,
                    true,
                    false,
                    None,
                    None,
                ),
            )
            .await
        }
        (asked, _) => {
            let left = crate::rule_fit::fit_without_judge(
                &mut report,
                inputs.corpus,
                inputs.selected,
                if asked {
                    "no model was available to ask"
                } else {
                    "the judge was not asked: this recheck ran without --judge-rule-fits"
                },
            );
            let summary = crate::rule_fit::judge::FitSummary::of(&report, 0, None);
            if !left.is_empty() {
                lines.push(format!(
                    "rule fit: {} finder-named id(s) have no decision; `--judge-rule-fits` asks \
                     the judge about them in {} call(s), and at most as many again to check the \
                     rules it names",
                    left.len(),
                    crate::rule_fit::expected_calls(left.len())
                ));
            }
            summary
        }
    };
    lines.push(fit.line());
    detail.rule_fit_calls = fit.calls;
    // The calls are on the run's record however the command ends from here, a refusal included
    // (#646): the rest of a refused recheck is put back, this note is not.
    if fit.calls > 0 {
        store.keep_note(&format!(
            "Recheck of a saved run: it made {} model call(s) to the rule fit judge \
             (--judge-rule-fits).",
            fit.calls
        ));
    }
    // The scan settles tool causes after its last row-adding stage, over the whole report.
    crate::settle_tool_causes(&mut report, inputs.corpus);
    // A development-only advisory is lowered from the clone's manifests and lockfiles, with no
    // model call (#692).
    crate::dep_scope::settle_dependency_scopes(&mut report, inputs.sources);
    crate::dep_upgrade_groups::settle_dependency_upgrades(&mut report, inputs.sources);
    run_integrity_checks(&mut report);

    let mut record_of_rerun = RerunRecord::for_recheck(&saved_pin.build, &inputs.pin.build, detail);
    // This version is dated the moment it is sealed (#720).
    record_of_rerun.version = replaces.map(|v| ReportVersion {
        dated: crate::report_export::version_date_now(),
        ..v
    });
    report.ledger.record_rerun(record_of_rerun.clone());
    let sealed = report.seal();
    let unchanged = before.is_some_and(|before| {
        before == without_rerun(serde_json::to_value(&sealed).unwrap_or_default())
    });
    if let Some(v) = &record_of_rerun.version {
        lines.push(if unchanged {
            "complete run: this build changed nothing in the report, so no new version is \
             written and the saved report stays as it is"
                .to_string()
        } else {
            format!(
                "complete run: the report is sealed as version {}; the version it replaces is \
                 kept beside it, and a package already released from the run stays as released",
                v.number
            )
        });
    }
    Ok(Rechecked {
        report: sealed,
        store,
        record: record_of_rerun,
        lines,
        unchanged,
        keep_released,
    })
}

/// `camerata inspect --recheck-saved <RUN> --dry-run`: what the recheck would do, from the saved
/// run alone. It runs the SAME checks as the real recheck ([`prepare`]) and stops where the real
/// one would make a call or write a file, so a refusal here is the refusal the real run makes.
/// Read-only: it opens no run, writes nothing, asks no model and needs no credential. The text
/// holds counts and repo names only: no paths and no finding text.
pub async fn plan_saved_run(inputs: &RecheckInputs<'_>) -> Result<String, RecheckError> {
    let mut out =
        String::from("recheck plan (read-only: no call, no credential, nothing written)\n");
    let may_ask = matches!(inputs.reask, ReaskFlag::Allow { .. });
    let prepared = match prepare(inputs, may_ask, None).await {
        Ok(p) => p,
        Err(RecheckError::AlreadyComplete(why)) | Err(RecheckError::Refused(why)) => {
            out.push_str(&format!("the recheck would refuse: {why}\n"));
            return Ok(out);
        }
    };
    let Prepared {
        report,
        parts,
        secret,
        replaces,
        ..
    } = prepared;
    if let Some(v) = &replaces {
        out.push_str(&format!(
            "complete run: deterministic checks only; if the report changes it is sealed as \
             version {}, the earlier version is kept, a package already released stays as \
             released, and a new export needs a file name that does not exist yet\n",
            v.number
        ));
    }
    let mut secret = secret;
    if let SecretStep::Planned(plan) = &mut secret {
        plan.new_rows = count_after_merge_steps(&report, plan, inputs.corpus);
    }
    for line in secret_lines(&secret, false) {
        out.push_str(&line);
        out.push('\n');
    }
    if parts.is_empty() {
        out.push_str("no failed clone check part: only the final checks would run again\n");
    }
    // Rule fit (#616): what the engine would settle and how many calls the judge would take.
    {
        let mut block = report.ledger.rule_fit().clone();
        let to_judge = crate::rule_fit::settle_by_engine(
            &report.findings,
            &mut block,
            inputs.corpus,
            inputs.selected,
            Some(&report.ledger),
        );
        out.push_str(&crate::rule_fit::judge::plan_line(to_judge.len(), &block));
        out.push_str(if inputs.judge_rule_fits {
            " (--judge-rule-fits is on: the real recheck sends them)\n"
        } else {
            " (the real recheck sends none without --judge-rule-fits)\n"
        });
    }
    for part in &parts {
        let plan = &part.plan;
        let same_rule: Vec<&crate::onboard::Finding> = report
            .findings
            .iter()
            .filter(|f| f.repo == plan.repo && f.rule_id == plan.rule.id())
            .collect();
        let clone_rows = same_rule.iter().filter(|f| redo::is_clone_row(f)).count();
        let families: HashSet<&String> = same_rule
            .iter()
            .filter(|f| redo::is_clone_row(f))
            .filter_map(|f| f.captures.get("family"))
            .collect();
        out.push_str(&format!(
            "clone check, rule {}, repo {}: {clone_rows} clone row(s), {} distinct candidate(s), {} \
             finder or other row(s) of the same rule ignored\n",
            plan.rule.id(),
            plan.repo,
            families.len(),
            same_rule.len() - clone_rows
        ));
        let merged = plan.batches.iter().filter(|b| b.merged).count();
        let failed: Vec<String> = plan
            .batches
            .iter()
            .filter(|b| !b.merged)
            .map(|b| b.asked_count().to_string())
            .collect();
        let unread = plan.unread().count();
        out.push_str(&format!(
            "  batches rebuilt: {}; with saved verdicts: {merged}; failed: {} (candidates per \
             failed batch: {})\n",
            plan.batches.len(),
            failed.len(),
            failed.join(", ")
        ));
        for state in plan.batch_states() {
            out.push_str(&format!("  {state}\n"));
        }
        let sites = plan.fresh_sites();
        let saved_places: HashSet<(&str, usize)> = report
            .findings
            .iter()
            .filter(|f| f.repo == plan.repo)
            .map(|f| (f.path.as_str(), f.line))
            .collect();
        let overlap = sites
            .iter()
            .filter(|(path, line)| saved_places.contains(&(*path, *line)))
            .count();
        out.push_str(&format!(
            "  fresh clone rows would be made at up to {} place(s); {overlap} of them at the same \
             path and line as a saved row (saved rows stay as they are; the real recheck \
             refuses if any of these become rows)\n",
            sites.len()
        ));
        out.push_str(&if unread == 0 {
            "  the recheck would: read again, every failed batch reads from its stored reply, no \
             call\n"
                .to_string()
        } else {
            format!("  the recheck would: ask {unread} batch(es) once each (the rest read again)\n")
        });
    }
    Ok(out)
}

/// The scan's own deterministic steps after the clone judge, applied to the rows the redone part
/// made, with the scan's own functions: the stack exceptions, the version defaults, the collapse and the grouping (the
/// sub-group ids continue after the saved tree's), the first-inspection record, the corpus
/// severity bounds and the evidence check. The fix stage and the group review are model work and
/// are not run again.
fn post_judge_steps(
    report: &mut ScanReport,
    repo: &str,
    files: &[(String, String)],
    dir: &Path,
    mut rows: Vec<crate::onboard::Finding>,
    corpus: Option<&camerata_rules::RuleSet>,
) -> Vec<crate::onboard::Finding> {
    if let Some(c) = corpus {
        let frameworks = report
            .stacks
            .iter()
            .find(|s| s.repo == repo)
            .map(|s| s.frameworks.clone())
            .unwrap_or_default();
        let rows_in = rows.len();
        let rows_ex = crate::ai_audit::apply_stack_exceptions(rows, &frameworks, c);
        let (excepted, kept) = crate::engine_discard::split_discarded(rows_ex);
        rows = kept;
        report.ledger.record_discarded(&excepted);
        report.discarded.extend(excepted);
        if rows_in != rows.len() {
            let mut acc = crate::scan_ledger::StageAccounting::default();
            acc.other
                .push(("stack_exception_excluded".to_string(), rows_in - rows.len()));
            report.ledger.record_stage_for_repo(
                repo,
                "stack-exception-filter",
                rows_in,
                rows.len(),
                acc,
            );
        }
    }
    rows = crate::version_defaults::settle(
        rows,
        repo,
        dir,
        &mut report.ledger,
        &mut report.discarded,
        &mut report.coverage_notes,
    );
    let tool_map = crate::review_tree::ToolMap::from_corpus(corpus);
    let rows_in = rows.len();
    let collapse = crate::review_tree::collapse_identical_in(rows, &tool_map, files);
    let acc = collapse.accounting();
    let collapsed_out = collapse.rows.len();
    report
        .ledger
        .record_stage_for_repo(repo, "collapse-identical", rows_in, collapsed_out, acc);
    let mut alloc = crate::review_tree::SubgroupAllocator::continuing_after(
        report.tree.as_ref().map_or(&[][..], |t| t.nodes.as_slice()),
    );
    let (mut rows, sub_nodes) =
        crate::review_tree::group_semantic(collapse.rows, files, &tool_map, &mut alloc);
    if let Some(tree) = report.tree.as_mut() {
        tree.nodes.extend(sub_nodes);
    }
    report.ledger.record_stage_for_repo(
        repo,
        "group",
        collapsed_out,
        rows.len(),
        crate::scan_ledger::StageAccounting::default(),
    );
    crate::onboard::audit::record_first_inspection(&mut rows, repo, files, &mut report.ledger);
    crate::severity_bounds::apply_scan_severity_bounds(&mut rows, corpus);
    crate::onboard::evidence_check::verify_and_record(
        &mut report.ledger,
        &mut rows,
        files,
        Some(dir),
    );
    rows
}

/// The spend limit for the asks: with a limit, what the run already spent plus the most each call
/// can cost must fit under it, and every call must be priceable.
fn check_spend(
    inputs: &RecheckInputs<'_>,
    run_dir: &Path,
    asks: &[(&RulePlan, &PlannedBatch)],
) -> Result<(), RecheckError> {
    let Some(limit) = inputs.controls.max_cost_usd else {
        return Ok(());
    };
    let mut total = super::journal::stored_spend(run_dir);
    for (plan, batch) in asks {
        match crate::ai_audit::request_ceiling_usd(batch.request()) {
            Some(c) => total += c,
            None => {
                return refused(format!(
                    "the clone check for rule {} in {} cannot be priced, so the spend limit \
                     cannot be kept. Nothing was sent and no export was written.",
                    plan.rule.id(),
                    plan.repo
                ))
            }
        }
    }
    if total > limit {
        return refused(
            "asking the clone check parts again could go over the spend limit. Nothing was sent \
             and no export was written. Give a higher --max-cost-usd to allow it.",
        );
    }
    Ok(())
}

/// The convention accounting on the rows as they now stand. What the first build stored for it is
/// replaced with this build's result of the same check, so a defect the new build fixed no longer
/// fails the run and one it still has still does. The ledger stage checks are NOT run again: they
/// read stage entries the first build saved, so their result is the one it stored, and a stage it
/// never checked is not a check this recheck adds.
pub fn run_integrity_checks(report: &mut ScanReport) {
    let pass = crate::scan_ledger::integrity_pass_name("convention accounting");
    report.failed_passes.retain(|f| f.pass != pass);
    let repo_label = report.repos.join(", ");
    let mut block =
        report.ledger.conventions().cloned().unwrap_or_else(|| {
            ConventionsBlock::from_records(&report.conventions, &report.findings)
        });
    let lost =
        block.check_finder_rows_kept(&report.conventions, &report.findings, &report.discarded);
    report.ledger.record_conventions(block);
    if let Some(failure) = crate::scan_ledger::convention_accounting_failure(&repo_label, &lost) {
        report.failed_passes.push(failure);
    }
}

/// Put what the asked calls cost on the run's usage and on the ledger's clone judge stage, so a
/// call made on this build is never invisible to either, and add the calls to the clone check of
/// the run's model stage record (#584), so the client report names the model they ran on.
fn add_spend(report: &mut ScanReport, spent: &[redo::SpentCall]) {
    use crate::stage_telemetry::{
        call_effort_key, mode_key_of, model_key_of, Stage, StageRecord, StageTelemetry, StageUsage,
    };
    if spent.is_empty() {
        return;
    }
    let mut usage = report
        .actual_usage
        .take()
        .unwrap_or(crate::ai_audit::ActualUsage {
            cost_complete: true,
            ..Default::default()
        });
    let mut stage = StageUsage::default();
    for call in spent {
        usage.calls += 1;
        usage.input_tokens += call.input_tokens;
        usage.output_tokens += call.output_tokens;
        usage.cache_read_input_tokens += call.cache_read_input_tokens;
        usage.cache_creation_input_tokens += call.cache_creation_input_tokens;
        stage.calls += 1;
        stage.input_tokens += call.input_tokens;
        stage.output_tokens += call.output_tokens;
        stage.cache_read_input_tokens += call.cache_read_input_tokens;
        stage.cache_creation_input_tokens += call.cache_creation_input_tokens;
        match call.cost_usd {
            Some(c) => {
                usage.cost_usd += c;
                stage.cost_usd += c;
                stage.cost_reported_calls += 1;
            }
            None => usage.cost_complete = false,
        }
        // Named as the stage meter names a call, so a CLI call carries `(requested)` here too.
        *stage
            .models
            .entry(model_key_of(&call.model, &call.backend))
            .or_insert(0) += 1;
        *stage
            .modes
            .entry(mode_key_of(&call.backend).to_string())
            .or_insert(0) += 1;
        if let Some(effort) = call_effort_key(Stage::CloneJudge, &call.model, &call.backend) {
            *stage.efforts.entry(effort).or_insert(0) += 1;
        }
    }
    report.actual_usage = Some(usage);
    let mut telemetry: StageTelemetry =
        report.ledger.stage_telemetry().cloned().unwrap_or_default();
    match telemetry
        .stages
        .iter_mut()
        .find(|r| r.stage == Stage::CloneJudge)
    {
        Some(record) => {
            let u = &mut record.usage;
            u.calls += stage.calls;
            u.input_tokens += stage.input_tokens;
            u.output_tokens += stage.output_tokens;
            u.cache_read_input_tokens += stage.cache_read_input_tokens;
            u.cache_creation_input_tokens += stage.cache_creation_input_tokens;
            u.cost_usd += stage.cost_usd;
            u.cost_reported_calls += stage.cost_reported_calls;
            for (m, n) in &stage.models {
                *u.models.entry(m.clone()).or_insert(0) += n;
            }
            for (m, n) in &stage.modes {
                *u.modes.entry(m.clone()).or_insert(0) += n;
            }
            for (e, n) in &stage.efforts {
                *u.efforts.entry(e.clone()).or_insert(0) += n;
            }
        }
        None => telemetry.stages.push(StageRecord {
            stage: Stage::CloneJudge,
            usage: stage.clone(),
        }),
    }
    report.ledger.record_stage_telemetry(telemetry);
    // The client-facing record: ADD the calls (the first build's clone check calls stay counted).
    // A run saved before the record existed starts a partial one.
    let mut stages = report
        .ledger
        .model_stages()
        .cloned()
        .unwrap_or_else(crate::stage_models::RecordedStageModels::partial);
    for call in spent {
        stages.add_calls(
            Stage::CloneJudge,
            &model_key_of(&call.model, &call.backend),
            mode_key_of(&call.backend),
            &call_effort_key(Stage::CloneJudge, &call.model, &call.backend).unwrap_or_default(),
            1,
        );
    }
    report.ledger.record_model_stages(stages);
}

#[cfg(test)]
mod tests;
