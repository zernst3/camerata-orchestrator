//! #584 and #661: the client report names each stage's reasoning effort next to its model, read
//! from the run's own record. An inspection's stages keep a fixed effort each; a run that did not
//! record the effort says nothing about it.

use std::collections::{BTreeMap, HashMap};

use super::super::tests::{finding, report_with};
use super::tests::{
    call, lines, older_run, pdf_data, run_with_mixed_stages, workbook, workbook_stage_rows,
};
use super::*;
use crate::onboard::ScanReport;
use crate::report_export::{build_report_json, ReportOptions, ReviewedReport};
use crate::stage_models::{RecordedStageModels, StageModelRecord};
use crate::stage_telemetry::{FixOutcome, Stage, StageMeter};

/// A run on catalog models, recorded the way the pipeline records it (the stage meter, then the
/// ledger), so each stage's effort is the one its calls were sent at.
fn run_on_catalog_models() -> ScanReport {
    let meter = StageMeter::default();
    meter.record(Stage::ScanPass, &call("claude-opus-5-5", "api/batch"));
    meter.record(
        Stage::Finder,
        &call("claude-opus-5-5", "anthropic/api/agentic"),
    );
    meter.record(Stage::GroupReview, &call("claude-opus-5-5", "api"));
    meter.record(
        Stage::DuplicateCheck,
        &call("claude-haiku-5-5", "api/batch"),
    );
    meter.record(Stage::CloneJudge, &call("claude-haiku-5-5", "api"));
    meter.record(Stage::FixGeneration, &call("claude-haiku-5-5", "api/batch"));
    meter.record_fix_outcome(FixOutcome {
        sent_to_model: 3,
        answered: 2,
        gave_up: 1,
        ..FixOutcome::default()
    });
    // The CLI takes no effort from the request: its calls ran at the model's own default.
    meter.record(Stage::Calibration, &call("claude-opus-5-5", "cli"));
    let mut report = report_with(
        vec![finding("SEC-1", "src/db.rs", 3, "high")],
        vec!["SEC-1"],
    );
    report
        .ledger
        .record_model_stages(RecordedStageModels::from_telemetry(&meter.snapshot(400)));
    report
}

fn record_of(stages: Vec<StageModelRecord>) -> ScanReport {
    let mut report = report_with(Vec::new(), Vec::new());
    report.ledger.record_model_stages(RecordedStageModels {
        stages,
        ..RecordedStageModels::default()
    });
    report
}

fn map(pairs: &[(&str, u64)]) -> BTreeMap<String, u64> {
    pairs.iter().map(|(k, v)| (k.to_string(), *v)).collect()
}

fn stage(
    stage: Stage,
    models: &[(&str, u64)],
    modes: &[(&str, u64)],
    efforts: &[(&str, u64)],
) -> StageModelRecord {
    StageModelRecord {
        stage,
        models: map(models),
        modes: map(modes),
        efforts: map(efforts),
    }
}

#[test]
fn each_stage_names_its_effort_next_to_its_model_in_the_pdf_data() {
    let json = pdf_data(&run_on_catalog_models());
    assert_eq!(
        lines(&json.cover.model_stages),
        vec![
            "Finder: claude-opus-5-5, high reasoning effort, batch and live.",
            "Group review: claude-opus-5-5, medium reasoning effort, live.",
            "Duplicate check: claude-haiku-5-5, high reasoning effort, batch.",
            "Clone check: claude-haiku-5-5, high reasoning effort, live.",
            "Fix text: claude-haiku-5-5, low reasoning effort, batch. 1 problem uses the rule's standard fix.",
            "Calibration: claude-opus-5-5 (requested), the Claude CLI's default reasoning effort, live.",
        ]
    );
}

#[test]
fn each_stage_names_its_effort_next_to_its_model_in_the_workbook() {
    let rows = workbook_stage_rows(&workbook(&run_on_catalog_models()));
    let want: Vec<(String, String)> = [
        (
            "Finder",
            "claude-opus-5-5, high reasoning effort, batch and live",
        ),
        (
            "Group review",
            "claude-opus-5-5, medium reasoning effort, live",
        ),
        (
            "Duplicate check",
            "claude-haiku-5-5, high reasoning effort, batch",
        ),
        (
            "Clone check",
            "claude-haiku-5-5, high reasoning effort, live",
        ),
        (
            "Fix text",
            "claude-haiku-5-5, low reasoning effort, batch. 1 problem uses the rule's standard fix",
        ),
        (
            "Calibration",
            "claude-opus-5-5 (requested), the Claude CLI's default reasoning effort, live",
        ),
    ]
    .iter()
    .map(|(a, b)| (a.to_string(), b.to_string()))
    .collect();
    assert_eq!(rows, want);
}

/// `json/inspection.json` carries each stage's efforts as keys, and the same list as the PDF data
/// and the workbook.
#[test]
fn the_json_carries_each_stage_s_effort_and_agrees_with_the_pdf_and_the_workbook() {
    let report = run_on_catalog_models();
    let sealed = report.clone().seal();
    let reviewed = ReviewedReport::unreviewed(&sealed, &HashMap::new());
    let json = build_report_json(&reviewed, None, &ReportOptions::default());
    let inspection =
        crate::xlsx_export::build_findings_export(&reviewed, None, &json, &HashMap::new());
    let inspection = serde_json::to_value(&inspection).expect("serializes");
    let stages = &inspection["provenance"]["model_stages"]["stages"];
    assert_eq!(stages[0]["efforts"], serde_json::json!(["high"]));
    assert_eq!(stages[5]["efforts"], serde_json::json!(["cli_default"]));
    assert_eq!(
        inspection["provenance"]["model_stages"],
        serde_json::to_value(&json.cover.model_stages).unwrap()
    );
    let rows = workbook_stage_rows(&workbook(&report));
    let from_pdf: Vec<(String, String)> = json
        .cover
        .model_stages
        .stages
        .iter()
        .map(|s| (s.label.clone(), s.detail.clone()))
        .collect();
    assert_eq!(rows, from_pdf);
}

/// The wording the owner's ruling gives: model, effort, mode.
#[test]
fn the_effort_reads_between_the_model_and_the_mode() {
    let report = record_of(vec![
        stage(
            Stage::ScanPass,
            &[("acme-scan-model", 2)],
            &[("batch", 2)],
            &[("high", 2)],
        ),
        stage(
            Stage::Finder,
            &[("acme-scan-model", 1)],
            &[("live", 1)],
            &[("high", 1)],
        ),
    ]);
    assert_eq!(
        lines(&model_stages(&report)),
        vec!["Finder: acme-scan-model, high reasoning effort, batch and live."]
    );
}

/// A stage that ran at several efforts names each, lowest first, the model's own default last,
/// with no serial comma; the API's higher levels read in plain words.
#[test]
fn a_stage_at_several_efforts_names_each_in_plain_words() {
    let report = record_of(vec![
        stage(
            Stage::ScanPass,
            &[("acme-scan-model", 3)],
            &[("live", 3)],
            &[("high", 1), ("low", 1), ("default", 1)],
        ),
        stage(
            Stage::GroupReview,
            &[("acme-review-model", 2)],
            &[("live", 2)],
            &[("max", 1), ("xhigh", 1)],
        ),
    ]);
    let stages = model_stages(&report);
    assert_eq!(
        lines(&stages),
        vec![
            "Finder: acme-scan-model, low, high and default reasoning effort, live.",
            "Group review: acme-review-model, extra high and maximum reasoning effort, live.",
        ]
    );
    assert_eq!(stages.stages[0].efforts, vec!["low", "high", "default"]);
    assert_eq!(stages.stages[1].efforts, vec!["xhigh", "max"]);
}

/// A run recorded before the effort was: the list names each model and mode as before and says
/// "effort not recorded" (PO ruling on #584, 2026-12-01), never a guessed level. So does a client
/// stage only part of whose calls carry an effort (a pipeline stage recorded before, another
/// after; a call added by a later build).
#[test]
fn a_stage_without_the_effort_of_every_call_says_effort_not_recorded() {
    let report = record_of(vec![
        stage(
            Stage::ScanPass,
            &[("acme-scan-model", 2)],
            &[("batch", 2)],
            &[("high", 2)],
        ),
        // The finder's agent turns, recorded before the effort was.
        stage(
            Stage::Finder,
            &[("acme-scan-model", 1)],
            &[("live", 1)],
            &[],
        ),
        stage(
            Stage::GroupReview,
            &[("acme-review-model", 1)],
            &[("live", 1)],
            &[],
        ),
        // Two calls from before the effort was recorded, one added later with it.
        stage(
            Stage::CloneJudge,
            &[("acme-small-model", 3)],
            &[("live", 3)],
            &[("high", 1)],
        ),
    ]);
    let stages = model_stages(&report);
    assert_eq!(
        lines(&stages),
        vec![
            "Finder: acme-scan-model, effort not recorded, batch and live.",
            "Group review: acme-review-model, effort not recorded, live.",
            "Clone check: acme-small-model, effort not recorded, live.",
        ]
    );
    assert!(stages.stages.iter().all(|s| s.efforts.is_empty()));
    let text = serde_json::to_string(&stages).unwrap();
    assert!(!text.contains("efforts"), "{text}");
}

/// A run saved before each stage's model was recorded keeps no effort: each stage says so once,
/// "effort not recorded" (PO ruling on #584, 2026-12-01), never a guessed level.
#[test]
fn an_older_run_says_effort_not_recorded_once_per_stage() {
    let stages = model_stages(&older_run());
    assert!(!stages.stages.is_empty());
    for s in &stages.stages {
        assert!(s.efforts.is_empty(), "{s:?}");
        assert_eq!(
            s.line.matches("effort not recorded").count(),
            1,
            "{}",
            s.line
        );
        assert!(!s.line.contains("reasoning effort"), "{}", s.line);
    }
}

/// A call through the Claude CLI takes no effort from the request, and the run cannot know the
/// CLI's own setting: its stage says "the Claude CLI's default" and the JSON marks it a CLI stage
/// (an internal run's; a client package with one is refused at the gate).
#[test]
fn a_cli_stage_says_the_claude_cli_s_default_and_is_marked() {
    let stages = model_stages(&run_on_catalog_models());
    let json = serde_json::to_value(&stages).unwrap();
    let marked: Vec<&str> = json["stages"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| s["cli"] == serde_json::json!(true))
        .map(|s| s["stage"].as_str().unwrap())
        .collect();
    assert_eq!(marked, vec!["calibration"]);
    let calibration = stages
        .stages
        .iter()
        .find(|s| s.stage == "calibration")
        .unwrap();
    assert_eq!(calibration.efforts, vec!["cli_default"]);
}

/// A reply that did not say which model answered names no model, so its effort is left unsaid
/// too: the stage reads the effort of the calls it can name, never "high and default".
#[test]
fn a_reply_with_no_model_id_leaves_its_effort_unsaid() {
    let meter = StageMeter::default();
    meter.record(Stage::ScanPass, &call("claude-opus-5-5", "api"));
    meter.record(Stage::ScanPass, &call("", "api"));
    let mut report = report_with(Vec::new(), Vec::new());
    report
        .ledger
        .record_model_stages(RecordedStageModels::from_telemetry(&meter.snapshot(400)));
    assert_eq!(
        lines(&model_stages(&report)),
        vec!["Finder: claude-opus-5-5, high reasoning effort, live."]
    );
}

/// The effort words follow the client-text rules: no dash, no serial comma, American English.
#[test]
fn the_effort_words_pass_the_client_text_rules() {
    let mut texts: Vec<String> = Vec::new();
    let mut multi = run_on_catalog_models();
    multi.repos = vec!["acme/api".to_string(), "acme/web".to_string()];
    let several = record_of(vec![stage(
        Stage::ScanPass,
        &[("acme-a", 2), ("acme-b", 1), ("acme-c", 1)],
        &[("live", 4)],
        &[("low", 1), ("medium", 1), ("high", 1), ("default", 1)],
    )]);
    for report in [
        run_on_catalog_models(),
        multi,
        several,
        run_with_mixed_stages(),
    ] {
        let stages = model_stages(&report);
        texts.extend(stages.stages.iter().map(|s| s.line.clone()));
        texts.extend(stages.stages.iter().map(|s| s.detail.clone()));
    }
    assert!(
        texts
            .iter()
            .filter(|t| t.contains(" reasoning effort"))
            .count()
            > 10,
        "{texts:?}"
    );
    for text in &texts {
        assert!(
            crate::client_text::banned_in(text).is_empty(),
            "a banned character in {text:?}"
        );
        assert!(
            !text.contains(", and ") && !text.contains(", or "),
            "a serial comma in {text:?}"
        );
    }
}
