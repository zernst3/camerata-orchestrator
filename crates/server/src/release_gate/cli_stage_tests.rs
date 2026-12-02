//! #584 PO ruling (2026-12-01): client projects run on the Anthropic API alone, so a client
//! package never names a stage that ran through the Claude CLI. A package that would is a client
//! lock failure and is refused; an internal one is released and says "the Claude CLI's default"
//! for that stage's reasoning effort. Synthetic rows only.

use std::collections::HashMap;

use super::tests::{client_options, scan_report};
use super::*;
use crate::llm::LlmResponse;
use crate::onboard::ScanReport;
use crate::report_export::{build_report_json, render_data_json, ReportOptions};
use crate::stage_models::RecordedStageModels;
use crate::stage_telemetry::{Stage, StageMeter};

const STEM: &str = "acme-inspection";
const STAND_IN_PDF: &[u8] = b"%PDF-1.7 stand-in for the gate tests";

fn call(model: &str, backend: &str) -> LlmResponse {
    LlmResponse {
        reported_model: None,
        cli_cost_usd: None,
        elapsed_ms: Some(10),
        text: String::new(),
        model: model.to_string(),
        backend: backend.to_string(),
        cost_usd: Some(0.01),
        input_tokens: Some(100),
        output_tokens: Some(10),
        cache_read_input_tokens: 0,
        cache_creation_input_tokens: 0,
        or_cache_discount: None,
        truncated: false,
    }
}

/// The gate's clean report, whose calibration ran through the Claude CLI.
fn report_with_a_cli_stage() -> ScanReport {
    let meter = StageMeter::default();
    meter.record(Stage::ScanPass, &call("claude-opus-5-5", "api"));
    meter.record(Stage::Calibration, &call("claude-opus-5-5", "cli"));
    let mut report = scan_report();
    report
        .ledger
        .record_model_stages(RecordedStageModels::from_telemetry(&meter.snapshot(400)));
    report
}

fn package_of(report: &ScanReport, options: &ReportOptions) -> ProductPackage {
    let sealed = report.clone().seal();
    let reviewed = crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new());
    let json = build_report_json(&reviewed, None, options);
    let data = render_data_json(&json).expect("data.json renders");
    assemble_package(
        &reviewed,
        None,
        options,
        STEM,
        (json, data, STAND_IN_PDF.to_vec()),
    )
    .expect("the package assembles")
}

#[test]
fn a_client_package_of_a_run_with_a_cli_stage_is_refused() {
    let package = package_of(&report_with_a_cli_stage(), &client_options());
    let Err(ReleaseError::Blocked(failure)) = release(package) else {
        panic!("a client package naming a stage run through the Claude CLI must be refused");
    };
    let messages: Vec<String> = failure
        .report
        .problems()
        .map(|(_, p)| p.message.clone())
        .collect();
    assert!(
        messages
            .iter()
            .any(|m| m.contains("Claude CLI") && m.contains("Calibration")),
        "{messages:?}"
    );
}

#[test]
fn an_internal_package_of_that_run_is_released_and_names_the_claude_cli_s_default() {
    let options = ReportOptions {
        internal: true,
        ..client_options()
    };
    let package = package_of(&report_with_a_cli_stage(), &options);
    let line = package
        .report_json
        .cover
        .model_stages
        .stages
        .iter()
        .find(|s| s.stage == "calibration")
        .map(|s| s.line.clone());
    assert_eq!(
        line.as_deref(),
        Some("Calibration: claude-opus-5-5 (requested), the Claude CLI's default reasoning effort, live.")
    );
    release_internal(package).expect("an internal package may name a CLI stage");
}

#[test]
fn a_client_package_of_an_api_run_is_released() {
    let meter = StageMeter::default();
    meter.record(Stage::ScanPass, &call("claude-opus-5-5", "api"));
    meter.record(Stage::Calibration, &call("claude-opus-5-5", "api"));
    let mut report = scan_report();
    report
        .ledger
        .record_model_stages(RecordedStageModels::from_telemetry(&meter.snapshot(400)));
    release(package_of(&report, &client_options())).expect("an API run's package clears the gate");
}
