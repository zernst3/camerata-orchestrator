//! The client report's list of model stages and the model each ran on (#584).
//!
//! Built once, here, from the run's own record ([`crate::scan_ledger::ScanLedger::model_stages`],
//! or for a run saved before that record existed, the single-model fields of
//! [`crate::onboard::ScanProvenance`]). Never from today's defaults or settings: a re-export of a
//! saved run names what that run ran on. The PDF data (`cover.model_stages`), the workbook's Start
//! here sheet and `json/inspection.json`'s `provenance` all carry the value this returns, so the
//! three cannot disagree.
//!
//! A stage that made no model call is left off. A stage the record shows ran but whose model it
//! did not save says "model and effort not recorded"; no stage is ever given a default model name.
//!
//! Each stage names the reasoning effort its calls were sent at next to its model (#661): an
//! inspection keeps a fixed effort per stage, recorded per call by the stage meter. A run that did
//! not record the effort of every call of a stage says "effort not recorded" for it, once, never a
//! guessed level (PO ruling on #584, 2026-12-01). A call through the Claude CLI reads "the Claude
//! CLI's default": the CLI takes no effort from the request. Such a stage is marked
//! ([`ModelStageJson::cli`]); client projects run on the API alone, so the release gate refuses a
//! client package that lists one and only an internal export prints it.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::stage_models::RecordedStageModels;
use crate::stage_telemetry::{Stage, EFFORT_CLI_DEFAULT, EFFORT_DEFAULT, MODE_BATCH, MODE_LIVE};

/// One model stage as the client report prints it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ModelStageJson {
    /// A stable key for machine readers: `finder`, `rule_matching`, `group_review`,
    /// `duplicate_check`, `clone_check`, `fix_text`, `calibration`, `finding_detail`,
    /// `alternatives`, `deep_review`.
    pub stage: &'static str,
    /// The stage's name in the report's words.
    pub label: String,
    /// `used` when the record names the model, `not_recorded` when the record shows the stage ran
    /// but did not save its model.
    pub status: &'static str,
    /// The model ids the stage's calls ran on, in id order. A CLI call's id carries
    /// ` (requested)`: the CLI says which model was asked for, not which one answered. Empty when
    /// not recorded.
    pub models: Vec<String>,
    /// The reasoning efforts the stage's calls ran at (#661), lowest first: `low`, `medium`,
    /// `high`, `xhigh`, `max`, then `default` for calls that set none and ran at the model's own
    /// default, then `cli_default` for calls through the Claude CLI. Empty when the run did not
    /// record the effort of every call of the stage: the report then says "effort not recorded".
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub efforts: Vec<String>,
    /// True when a call of the stage went through the Claude CLI. Only an internal export may
    /// carry such a stage: the release gate refuses a client package that does.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub cli: bool,
    /// `batch`, `live` or `batch and live`. `None` when the record does not say.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<&'static str>,
    /// For the fix text: how many findings ended on the rule's standard fix instead of a fix
    /// written for the codebase. `None` for every other stage, and when not recorded.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub standard_fix_fallbacks: Option<u64>,
    /// What the workbook prints beside the label: the models, the effort, the mode and the
    /// fallbacks.
    pub detail: String,
    /// The whole line the PDF prints: `label: detail.`
    pub line: String,
}

/// Every model stage of the run, and the note that goes under the list.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ModelStagesJson {
    pub stages: Vec<ModelStageJson>,
    /// Printed under the list: that no model was used, or that the run was saved before each
    /// stage's model was recorded. `None` otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// The note under the list of a run saved before each stage's model was recorded.
pub const OLDER_RUN_NOTE: &str = "This inspection was saved before the model and reasoning effort \
     of each stage were recorded. A stage that says model and effort not recorded ran, but its \
     model was not saved with the run.";

/// The note of a run that called no model but carried its model findings from an earlier
/// inspection (an incremental run whose files had not changed).
pub const CARRIED_ALL_NOTE: &str = "No model was called in this inspection. The problems the \
     models found were carried from an earlier inspection. That inspection's models are not \
     listed here.";

/// The note of a run that called models and also carried model findings from an earlier
/// inspection.
pub const CARRIED_SOME_NOTE: &str = "Some problems the models found were carried from an \
     earlier inspection. This list names only the models this inspection called.";

/// The note of a run that made no model call.
pub const NO_MODEL_NOTE: &str = "No model was called in this inspection.";

/// The run's model stages, from its own record. See the module doc.
pub fn model_stages(report: &crate::onboard::ScanReport) -> ModelStagesJson {
    let multi_repo = report.repos.len() > 1;
    // An incremental run carries the earlier inspection's model findings for the files that did
    // not change: those findings came from a model this run did not call.
    let carried = report
        .ledger
        .incremental()
        .is_some_and(|c| c.carried_findings > 0);
    match report.ledger.model_stages() {
        Some(record) if !record.partial => {
            let stages = from_record(record, multi_repo);
            let note = match (stages.is_empty(), carried) {
                (true, true) => Some(CARRIED_ALL_NOTE),
                (true, false) => Some(NO_MODEL_NOTE),
                (false, true) => Some(CARRIED_SOME_NOTE),
                (false, false) => None,
            };
            ModelStagesJson {
                stages,
                note: note.map(str::to_string),
            }
        }
        later => from_older_run(report, later, multi_repo, carried),
    }
}

/// A model stage as the client reads it. The finder is the rule scan passes and the agent finder
/// together (its joint checks across repositories are agent finder turns). Rule matching is the
/// rule fit judge (#616): whether a problem the finder named itself matches a library rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ClientStage {
    Finder,
    RuleMatching,
    GroupReview,
    DuplicateCheck,
    CloneCheck,
    FixText,
    Calibration,
    FindingDetail,
    Alternatives,
    DeepReview,
}

impl ClientStage {
    /// The order the list prints.
    const ALL: [ClientStage; 10] = [
        ClientStage::Finder,
        ClientStage::RuleMatching,
        ClientStage::GroupReview,
        ClientStage::DuplicateCheck,
        ClientStage::CloneCheck,
        ClientStage::FixText,
        ClientStage::Calibration,
        ClientStage::FindingDetail,
        ClientStage::Alternatives,
        ClientStage::DeepReview,
    ];

    fn key(self) -> &'static str {
        match self {
            ClientStage::Finder => "finder",
            ClientStage::RuleMatching => "rule_matching",
            ClientStage::GroupReview => "group_review",
            ClientStage::DuplicateCheck => "duplicate_check",
            ClientStage::CloneCheck => "clone_check",
            ClientStage::FixText => "fix_text",
            ClientStage::Calibration => "calibration",
            ClientStage::FindingDetail => "finding_detail",
            ClientStage::Alternatives => "alternatives",
            ClientStage::DeepReview => "deep_review",
        }
    }

    fn label(self, multi_repo: bool) -> &'static str {
        match self {
            ClientStage::Finder if multi_repo => "Finder and the checks across repos",
            ClientStage::Finder => "Finder",
            ClientStage::RuleMatching => "Rule matching",
            ClientStage::GroupReview => "Group review",
            ClientStage::DuplicateCheck => "Duplicate check",
            ClientStage::CloneCheck => "Clone check",
            ClientStage::FixText => "Fix text",
            ClientStage::Calibration => "Calibration",
            ClientStage::FindingDetail => "Problem detail",
            ClientStage::Alternatives => "Alternative options",
            ClientStage::DeepReview => "Deep compliance and security review",
        }
    }

    /// The client stage a pipeline stage's calls are part of. An exhaustive match, so a stage
    /// added to the pipeline does not compile until it is given a place on the client list.
    fn of(stage: Stage) -> ClientStage {
        match stage {
            Stage::ScanPass | Stage::Finder => ClientStage::Finder,
            Stage::RuleFit => ClientStage::RuleMatching,
            Stage::GroupReview => ClientStage::GroupReview,
            Stage::DuplicateCheck => ClientStage::DuplicateCheck,
            Stage::CloneJudge => ClientStage::CloneCheck,
            Stage::FixGeneration => ClientStage::FixText,
            Stage::Calibration => ClientStage::Calibration,
            Stage::DetailRegeneration => ClientStage::FindingDetail,
            Stage::Alternatives => ClientStage::Alternatives,
            Stage::DeepTier => ClientStage::DeepReview,
        }
    }

    /// The pipeline stages whose calls this client stage is made of, in pipeline order.
    fn stages(self) -> Vec<Stage> {
        Stage::ALL
            .into_iter()
            .filter(|s| Self::of(*s) == self)
            .collect()
    }
}

/// The list from a run that recorded its model stages: every client stage with at least one call.
fn from_record(record: &RecordedStageModels, multi_repo: bool) -> Vec<ModelStageJson> {
    let mut out = Vec::new();
    for stage in ClientStage::ALL {
        let records: Vec<_> = stage
            .stages()
            .iter()
            .filter_map(|s| record.stage(*s))
            .collect();
        if records.is_empty() {
            continue;
        }
        let mut models: BTreeMap<&str, u64> = BTreeMap::new();
        let mut modes: BTreeMap<&str, u64> = BTreeMap::new();
        let mut efforts: BTreeMap<&str, u64> = BTreeMap::new();
        for r in &records {
            for (effort, calls) in &r.efforts {
                *efforts.entry(effort.as_str()).or_default() += calls;
            }
            // A response that did not say which model answered has an empty id: it names no
            // model, and is never printed as an empty name.
            for (model, calls) in r.models.iter().filter(|(m, _)| !m.trim().is_empty()) {
                *models.entry(model.as_str()).or_default() += calls;
            }
            if let Some(mode) = stage_mode(&r.modes) {
                *modes.entry(mode).or_default() += 1;
            }
        }
        if models.is_empty() {
            let mut entry = not_recorded(stage, multi_repo);
            entry.cli = records
                .iter()
                .any(|r| r.efforts.contains_key(EFFORT_CLI_DEFAULT));
            out.push(entry);
            continue;
        }
        // A part of the stage copied from telemetry that predates the mode count leaves the mode
        // unsaid rather than half said.
        let mode = if records.iter().all(|r| !r.modes.is_empty()) {
            mode_words(&modes)
        } else {
            None
        };
        // The effort is named only when every call of the stage recorded one: a part copied from
        // telemetry that predates the effort count, or calls added to it later, leave it unsaid
        // rather than half said.
        let efforts = if records.iter().all(|r| effort_complete(r)) {
            effort_keys(&efforts)
        } else {
            Vec::new()
        };
        // A CLI call is keyed by the model it asked for, marked ` (requested)`, and counted
        // under the CLI's own effort.
        let cli = records.iter().any(|r| {
            r.efforts.contains_key(EFFORT_CLI_DEFAULT)
                || r.models.keys().any(|m| m.ends_with(CLI_MODEL_MARK))
        });
        let fallbacks = if stage == ClientStage::FixText {
            record.standard_fix_fallbacks
        } else {
            None
        };
        let mut entry = used(
            stage,
            multi_repo,
            models.keys().map(|m| (*m).to_string()).collect(),
            efforts,
            mode,
            fallbacks,
        );
        entry.cli = cli;
        out.push(entry);
    }
    out
}

/// The list from a run saved before its model stages were recorded: the stages the run's
/// provenance names a model for, and "model and effort not recorded" for each stage the run shows it ran
/// without naming the model. A stage the saved run gives no sign of is left off.
fn from_older_run(
    report: &crate::onboard::ScanReport,
    later: Option<&RecordedStageModels>,
    multi_repo: bool,
    carried: bool,
) -> ModelStagesJson {
    let p = &report.provenance;
    let named = |model: &Option<String>| -> Option<String> {
        model
            .as_deref()
            .map(str::trim)
            .filter(|m| !m.is_empty())
            .map(str::to_string)
    };
    // The stages a newer build ran on this run later (a partial record): each names its model.
    let later = later.map_or_else(Vec::new, |r| from_record(r, multi_repo));
    // Provenance stamps the configured calibration and group review models whether or not the
    // stage ran, so either is listed only when the run's stage record shows its calls. Only the
    // call count is read there, never a model or a figure.
    let ran = |stage: Stage| {
        report.ledger.stage_telemetry().is_some_and(|t| {
            t.stages
                .iter()
                .any(|s| s.stage == stage && s.usage.calls > 0)
        })
    };
    // `audit_model` is stamped only when a model call was made, so without it the scan made none.
    let scan_model = named(&p.audit_model);
    if scan_model.is_none() && later.is_empty() {
        let note = if carried {
            CARRIED_ALL_NOTE
        } else {
            NO_MODEL_NOTE
        };
        return ModelStagesJson {
            stages: Vec::new(),
            note: Some(note.to_string()),
        };
    }
    let mut stages = Vec::new();
    for stage in ClientStage::ALL {
        if let Some(entry) = later.iter().find(|e| e.stage == stage.key()) {
            stages.push(entry.clone());
            continue;
        }
        // `Some(Some(model))`: ran on a named model; `Some(None)`: ran, model not saved.
        let entry: Option<Option<String>> = match stage {
            ClientStage::Finder => scan_model.clone().map(Some),
            ClientStage::GroupReview => named(&p.group_review_model)
                .filter(|_| ran(Stage::GroupReview))
                .map(Some),
            ClientStage::CloneCheck => named(&p.clone_judge_model).map(Some),
            ClientStage::Calibration => named(&p.calibration_model)
                .filter(|_| ran(Stage::Calibration))
                .map(Some),
            // Each stored pair is a model's answer.
            ClientStage::DuplicateCheck => {
                (!report.ledger.duplicate_checks().pairs.is_empty()).then_some(None)
            }
            // A fix written for the codebase is the fix stage's output.
            ClientStage::FixText => report
                .findings
                .iter()
                .any(|f| f.fix_specific.is_some())
                .then_some(None),
            ClientStage::DeepReview => p.deep.then_some(None),
            // The rule fit judge keeps its own block: the model its calls ran on.
            ClientStage::RuleMatching => {
                let fit = report.ledger.rule_fit();
                (fit.calls > 0)
                    .then(|| Some(fit.model.trim().to_string()).filter(|m| !m.is_empty()))
            }
            // An older run keeps no sign of these two stages.
            ClientStage::FindingDetail | ClientStage::Alternatives => None,
        };
        // An older run kept no effort: "effort not recorded". Its model sessions are the Claude
        // CLI's, so on a run that has any, every stage ran through the CLI.
        let mut listed = match entry {
            Some(Some(model)) => used(stage, multi_repo, vec![model], Vec::new(), None, None),
            Some(None) => not_recorded(stage, multi_repo),
            None => continue,
        };
        listed.cli = !p.model_sessions.is_empty();
        stages.push(listed);
    }
    let note = if carried {
        format!("{OLDER_RUN_NOTE} {CARRIED_SOME_NOTE}")
    } else {
        OLDER_RUN_NOTE.to_string()
    };
    ModelStagesJson {
        stages,
        note: Some(note),
    }
}

/// The one mode a pipeline stage ran in: `batch` when any of its calls went through the Message
/// Batches API, else `live`. A batch stage's live calls (the cache warm call, a live second try
/// after a failed row) are part of its batch work: a resumed run skips the warm call, and its
/// export must read like the uninterrupted run's. The per-call counts stay in the operator's
/// telemetry. `None` when the record holds no mode.
fn stage_mode(modes: &BTreeMap<String, u64>) -> Option<&'static str> {
    let has = |mode: &str| modes.get(mode).is_some_and(|n| *n > 0);
    if has(MODE_BATCH) {
        Some(MODE_BATCH)
    } else if has(MODE_LIVE) {
        Some(MODE_LIVE)
    } else {
        None
    }
}

/// `batch`, `live` or `batch and live`, from the modes of the pipeline stages a client stage is
/// made of (the finder's scan passes in batch and its agent turns live read `batch and live`).
fn mode_words(modes: &BTreeMap<&str, u64>) -> Option<&'static str> {
    let has = |mode: &str| modes.get(mode).is_some_and(|n| *n > 0);
    match (has(MODE_BATCH), has(MODE_LIVE)) {
        (true, true) => Some("batch and live"),
        (true, false) => Some("batch"),
        (false, true) => Some("live"),
        (false, false) => None,
    }
}

/// Whether `record` holds the effort of every one of its calls that names a model: its effort
/// counts add up to that call count. A reply that named no model is counted under no effort (its
/// effort depends on the model), and is not printed. A record copied from telemetry written before
/// the effort was recorded holds none.
fn effort_complete(record: &crate::stage_models::StageModelRecord) -> bool {
    let calls: u64 = record
        .models
        .iter()
        .filter(|(m, _)| !m.trim().is_empty())
        .map(|(_, n)| n)
        .sum();
    let with_effort: u64 = record.efforts.values().sum();
    calls > 0 && with_effort == calls
}

/// The reasoning efforts a stage's calls ran at, lowest first, an effort the list does not know
/// next, then the model's own default ([`EFFORT_DEFAULT`]) and the Claude CLI's
/// ([`EFFORT_CLI_DEFAULT`]) last.
fn effort_keys(efforts: &BTreeMap<&str, u64>) -> Vec<String> {
    let mut keys: Vec<&str> = efforts
        .iter()
        .filter(|(e, n)| **n > 0 && !e.trim().is_empty())
        .map(|(e, _)| *e)
        .collect();
    // The known levels in order, then an unknown level, then the two defaults.
    let levels = EFFORT_WORDS.len() - 2;
    keys.sort_by_key(|e| {
        if *e == EFFORT_DEFAULT {
            levels + 1
        } else if *e == EFFORT_CLI_DEFAULT {
            levels + 2
        } else {
            EFFORT_WORDS[..levels]
                .iter()
                .position(|(key, _)| key == e)
                .unwrap_or(levels)
        }
    });
    keys.into_iter().map(str::to_string).collect()
}

/// Each effort key in the report's words, lowest first. `default`: the call set no effort and
/// the model ran at its own default. `cli_default`: the call went through the Claude CLI, which
/// takes no effort from the request.
const EFFORT_WORDS: [(&str, &str); 7] = [
    ("low", "low"),
    ("medium", "medium"),
    ("high", "high"),
    ("xhigh", "extra high"),
    ("max", "maximum"),
    (EFFORT_DEFAULT, "default"),
    (EFFORT_CLI_DEFAULT, "the Claude CLI's default"),
];

/// The mark a CLI call's model key carries ([`crate::stage_telemetry::model_key_of`]).
const CLI_MODEL_MARK: &str = " (requested)";

/// What a stage says when the run did not record the effort of every one of its calls.
const EFFORT_NOT_RECORDED: &str = "effort not recorded";

/// `high reasoning effort`, `low, high and default reasoning effort`: what the list prints for a
/// stage's efforts. "Reasoning effort", because the client package's "Effort" is the size of a
/// change.
fn effort_words(efforts: &[String]) -> String {
    let words: Vec<String> = efforts
        .iter()
        .map(|e| {
            EFFORT_WORDS
                .iter()
                .find(|(key, _)| key == e)
                .map_or_else(|| e.clone(), |(_, word)| (*word).to_string())
        })
        .collect();
    format!("{} reasoning effort", plain_list(&words))
}

/// `a`, `a and b`, `a, b and c`: a list with no serial comma.
fn plain_list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [head @ .., last] => format!("{} and {last}", head.join(", ")),
    }
}

fn used(
    stage: ClientStage,
    multi_repo: bool,
    models: Vec<String>,
    efforts: Vec<String>,
    mode: Option<&'static str>,
    standard_fix_fallbacks: Option<u64>,
) -> ModelStageJson {
    let mut detail = plain_list(&models);
    detail.push_str(", ");
    if efforts.is_empty() {
        detail.push_str(EFFORT_NOT_RECORDED);
    } else {
        detail.push_str(&effort_words(&efforts));
    }
    if let Some(mode) = mode {
        detail.push_str(", ");
        detail.push_str(mode);
    }
    if let Some(n) = standard_fix_fallbacks.filter(|n| *n > 0) {
        let n = usize::try_from(n).unwrap_or(usize::MAX);
        detail.push_str(&format!(
            ". {} the rule's standard fix",
            super::counts_prose::noun(n, "problem uses", "problems use")
        ));
    }
    entry(
        stage,
        multi_repo,
        "used",
        models,
        efforts,
        mode,
        standard_fix_fallbacks,
        detail,
    )
}

fn not_recorded(stage: ClientStage, multi_repo: bool) -> ModelStageJson {
    entry(
        stage,
        multi_repo,
        "not_recorded",
        Vec::new(),
        Vec::new(),
        None,
        None,
        "model and effort not recorded".to_string(),
    )
}

#[allow(clippy::too_many_arguments)]
fn entry(
    stage: ClientStage,
    multi_repo: bool,
    status: &'static str,
    models: Vec<String>,
    efforts: Vec<String>,
    mode: Option<&'static str>,
    standard_fix_fallbacks: Option<u64>,
    detail: String,
) -> ModelStageJson {
    let label = stage.label(multi_repo).to_string();
    ModelStageJson {
        stage: stage.key(),
        line: format!("{label}: {detail}."),
        label,
        status,
        models,
        efforts,
        cli: false,
        mode,
        standard_fix_fallbacks,
        detail,
    }
}

#[cfg(test)]
#[path = "model_stages_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "model_stages_effort_tests.rs"]
mod effort_tests;

#[cfg(test)]
#[path = "model_stages_rule_matching_tests.rs"]
mod rule_matching_tests;

#[cfg(test)]
#[path = "model_stages_export_surfaces.rs"]
pub(crate) mod export_surfaces;

#[cfg(test)]
#[path = "model_stages_before_after_tests.rs"]
mod before_after_tests;
