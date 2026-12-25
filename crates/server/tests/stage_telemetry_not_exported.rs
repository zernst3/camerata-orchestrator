#![allow(clippy::unwrap_used)]
//! Per-stage cost telemetry is operator-only. The export format (manifest, README, workbook,
//! json/inspection.json) is a protected area, so recording telemetry on the scan ledger must not change
//! one byte of it. This pins that: the same scan, with and without telemetry on its ledger,
//! produces identical export content, and no cost term appears in it.
//!
//! The export deliberately carries the build identity (`cover.engine_commit`, the 40 hex digits of
//! the commit the binary was built from). That value is chosen by whichever commit the test binary
//! was built from, not by the test, so a commit such as `a4321...` contains the digits of a probe
//! term by chance and would fail the leak check on the wrong grounds (#1067). The scan therefore
//! removes that one exact string first (`without_build_identity`) and nothing else: every probe
//! term is still searched for in all the rest of the export, so a real leak still fails.

use std::collections::HashMap;

use camerata_server::onboard::{Finding, ScanProvenance, ScanReport};
use camerata_server::report_export::{build_report_json, ReportOptions};
use camerata_server::scan_ledger::ScanLedger;
use camerata_server::stage_telemetry::{Stage, StageMeter};
use camerata_server::xlsx_export::build_findings_export;

fn report(ledger: ScanLedger) -> ScanReport {
    ScanReport {
        run_id: None,
        tree: None,
        discarded: Vec::new(),
        repos_not_inspected: Vec::new(),
        recommendations_by_repo: Vec::new(),
        conventions: Vec::new(),
        patterns_across_services: Default::default(),
        system_map: None,
        architecture_review: None,
        app_server: None,
        app_database: None,
        volume_by_repo: Default::default(),
        repos: vec!["acme/portal".to_string()],
        stacks: Vec::new(),
        files_scanned: 10,
        test_file_count: 0,
        files_excluded: 0,
        excluded_noise_lines: None,
        code_chars: 5000,
        code_lines: 400,
        code_lines_by_language: Vec::new(),
        excluded_mechanical_rules: Vec::new(),
        findings: vec![Finding {
            repo: "acme/portal".to_string(),
            path: "src/db.rs".to_string(),
            line: 12,
            rule_id: "SEC-NO-RAW-SQL-CONCAT-1".to_string(),
            severity: "high".to_string(),
            snippet: "format!(\"select {}\", x)".to_string(),
            detail: "raw SQL concatenation".to_string(),
            ..Finding::default()
        }],
        proposed_rules: Vec::new(),
        gated: false,
        blocked: false,
        ai_blocked_reason: None,
        ai_error: None,
        message: None,
        actual_usage: None,
        deep: None,
        coverage_notes: Vec::new(),
        provenance: ScanProvenance {
            audit_model: None,
            calibration_model: None,
            clone_judge_model: None,
            mode: "parallel".to_string(),
            camerata_version: "0.0.0-test".to_string(),
            started_at: "2026-10-21T00:00:00Z".to_string(),
            finished_at: "2026-10-21T00:05:00Z".to_string(),
            ..ScanProvenance::default()
        },
        recommendations: HashMap::new(),
        failed_passes: Vec::new(),
        ledger,
        ai_call_map: Default::default(),
    }
}

/// `text` with every occurrence of the build's commit hash removed (an unset commit removes
/// nothing). Only the exact hash is removed, never a pattern, so a term hidden anywhere else in
/// the export is still found.
fn without_build_identity(text: &str) -> String {
    without_commit(text, camerata_server::ENGINE_COMMIT)
}

fn without_commit(text: &str, commit: Option<&str>) -> String {
    match commit {
        Some(commit) if !commit.is_empty() => text.replace(commit, ""),
        _ => text.to_string(),
    }
}

/// The probe terms found in `text`, in order. The leak check fails when this is not empty.
fn leaked_terms<'a>(text: &str, terms: &[&'a str]) -> Vec<&'a str> {
    terms
        .iter()
        .copied()
        .filter(|term| text.contains(term))
        .collect()
}

fn exported(report: ScanReport) -> (String, String) {
    let sealed = report.seal();
    let json = build_report_json(
        &camerata_server::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new()),
        None,
        &ReportOptions::default(),
    );
    let findings = build_findings_export(
        &camerata_server::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new()),
        None,
        &json,
        &HashMap::new(),
    );
    (
        serde_json::to_string(&json).unwrap(),
        serde_json::to_string(&findings).unwrap(),
    )
}

#[test]
fn recording_stage_telemetry_changes_nothing_in_the_client_export() {
    let meter = StageMeter::default();
    meter.record(
        Stage::ScanPass,
        &camerata_server::llm::LlmResponse {
            reported_model: None,
            cli_cost_usd: None,
            elapsed_ms: Some(4_321),
            text: String::new(),
            model: "telemetry-only-model-id".to_string(),
            backend: "api".to_string(),
            cost_usd: Some(1.25),
            input_tokens: Some(9_000),
            output_tokens: Some(700),
            cache_read_input_tokens: 4_000,
            cache_creation_input_tokens: 2_000,
            or_cache_discount: None,
            truncated: false,
        },
    );
    // The run's own timing, as `run.json` saves it: its keys and values must not reach the export.
    let segment = camerata_server::run_store::RunSegment {
        started_unix_ms: 1_700_000_123_456,
        finished_unix_ms: 1_700_000_130_000,
        elapsed_ms: 6_544,
    };
    let segment_json = serde_json::to_string(&segment).unwrap();
    assert!(segment_json.contains("started_unix_ms"), "{segment_json}");
    // #243: the cache hit share (4,000 of 9,000 billed input tokens) is operator-only too.
    let snapshot = meter.snapshot(400);
    let share = snapshot.cache_hit_share(Stage::ScanPass).unwrap();
    assert!((share - 4_000.0 / 9_000.0).abs() < 1e-9, "{share}");
    assert!(snapshot.render_table().contains("44.4%"));
    let mut with = ScanLedger::new();
    with.record_stage_telemetry(snapshot);
    with.record_ai_key(camerata_server::scan_cache::AiScanKey::new(
        "claude-sonnet-5",
        None,
        &[],
    ));
    assert!(with.stage_telemetry().is_some());

    let (report_with, findings_with) = exported(report(with));
    let (report_without, findings_without) = exported(report(ScanLedger::new()));

    assert_eq!(report_with, report_without, "report.json changed");
    assert_eq!(
        findings_with, findings_without,
        "json/inspection.json changed"
    );
    let report_with = without_build_identity(&report_with);
    let findings_with = without_build_identity(&findings_with);
    for term in [
        "stage_telemetry",
        "ai_key",
        "directives_fingerprint",
        "prompt_schema_version",
        "cache_creation",
        "wasted",
        "cost_per_1k",
        "1.25",
        // The run figures: timing, and the model ids the telemetry names.
        "elapsed_ms",
        "busy_ms",
        "cache_miss_turns",
        "first_call_unix_ms",
        "last_call_unix_ms",
        "started_unix_ms",
        "finished_unix_ms",
        "phases",
        "telemetry-only-model-id",
        "4321",
        "1700000123456",
        "1700000130000",
        "6544",
        // The cache hit share: its name, the table label, and the figure itself.
        "cache_hit_share",
        "cache-hit",
        "44.4%",
        "0.4444",
    ] {
        assert!(
            leaked_terms(&report_with, &[term]).is_empty()
                && leaked_terms(&findings_with, &[term]).is_empty(),
            "`{term}` leaked into the client export"
        );
    }
}

#[test]
fn a_ledger_written_before_telemetry_existed_still_loads() {
    let legacy = serde_json::to_string(&ScanLedger::new()).unwrap();
    let mut value: serde_json::Value = serde_json::from_str(&legacy).unwrap();
    value.as_object_mut().unwrap().remove("stage_telemetry");
    let back: ScanLedger = serde_json::from_value(value).expect("a legacy ledger deserializes");
    assert!(back.stage_telemetry().is_none());
}

/// The efficiency set and the spend-cap record (dollar figures, NOT RUN lists) ride on the same
/// operator ledger as the telemetry, so they obey the same rule: the client export is unchanged.
#[test]
fn recording_the_efficiency_set_and_a_cost_cap_changes_nothing_in_the_client_export() {
    let mut capped = ScanLedger::new();
    let mut efficiency = camerata_server::efficiency::EfficiencyConfig::default();
    efficiency.set("warm_schedule", false).unwrap();
    capped.record_efficiency(efficiency);
    capped.record_cost_cap(camerata_server::cost_cap::CostCapRecord {
        repos_not_finished: Vec::new(),
        cost_unknown: false,
        checkpoint: None,
        cap_usd: 7.77,
        spent_usd: 8.88,
        not_run_passes: vec![camerata_server::cost_cap::NotRunPass {
            files: Vec::new(),
            repo: "acme/portal".to_string(),
            group: "pass[all]".to_string(),
            chunk: 1,
            n_chunks: 1,
            rule_batch: 2,
            n_rule_batches: 2,
            rule_ids: vec!["ARCH-X-1".to_string()],
            class: camerata_server::cost_cap::FailureClass::SpendLimit,
        }],
        not_run_stages: Vec::new(),
        notes: vec!["batch NOT submitted".to_string()],
    });
    assert!(capped.is_cost_capped());

    let (report_with, findings_with) = exported(report(capped));
    let (report_without, findings_without) = exported(report(ScanLedger::new()));
    assert_eq!(report_with, report_without, "report.json changed");
    assert_eq!(
        findings_with, findings_without,
        "json/inspection.json changed"
    );
    let report_with = without_build_identity(&report_with);
    let findings_with = without_build_identity(&findings_with);
    for term in [
        "7.77",
        "8.88",
        "cost_cap",
        "max_cost",
        "efficiency",
        "warm_schedule",
    ] {
        assert!(
            leaked_terms(&report_with, &[term]).is_empty()
                && leaked_terms(&findings_with, &[term]).is_empty(),
            "`{term}` leaked into the client export"
        );
    }
}

/// #1067: the build commit is the only value in the export chosen by the build, and a hash such as
/// `a4321...6544...` holds the digits of probe terms by chance. Removing exactly that hash makes
/// the scan independent of which commit the binary was built from.
#[test]
fn a_build_commit_holding_probe_digits_is_not_a_leak() {
    let commit = "a4321b6544c0ffee00000000000000000000d00d";
    let export = format!(r#"{{"cover":{{"engine_commit":"{commit}"}},"rows":[]}}"#);
    let terms = ["4321", "6544", "1700000123456"];
    assert_eq!(leaked_terms(&export, &terms), vec!["4321", "6544"]);
    let cleaned = without_commit(&export, Some(commit));
    assert!(cleaned.contains("engine_commit"), "{cleaned}");
    assert!(leaked_terms(&cleaned, &terms).is_empty(), "{cleaned}");
}

/// Red-first for the fix above: removing the commit must not hide a real leak. Telemetry that
/// lands anywhere else in the export, even beside the commit or inside a longer token, is still
/// found, and so is a probe term that matches the commit only partly.
#[test]
fn removing_the_build_commit_still_catches_a_real_leak() {
    let commit = "a4321b6544c0ffee00000000000000000000d00d";
    let terms = ["4321", "6544", "elapsed_ms"];
    for leaky in [
        format!(r#"{{"engine_commit":"{commit}","note":"took 4321 ms"}}"#),
        format!(r#"{{"engine_commit":"{commit}","elapsed_ms":9}}"#),
        format!(r#"{{"engine_commit":"{commit}","id":"x6544y"}}"#),
        // A copy of the commit with one digit changed is not the build identity.
        format!(
            r#"{{"engine_commit":"{commit}","other":"{}"}}"#,
            commit.replace('d', "e")
        ),
    ] {
        let cleaned = without_commit(&leaky, Some(commit));
        assert!(
            !leaked_terms(&cleaned, &terms).is_empty(),
            "missed: {leaky}"
        );
    }
    // No commit recorded: nothing is removed.
    assert_eq!(without_commit("abc", None), "abc");
    assert_eq!(without_commit("abc", Some("")), "abc");
}
