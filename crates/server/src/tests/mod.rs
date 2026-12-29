//! Handler tests for `lib.rs`, grouped by area. Shared helpers live here so every group can use them.

use super::*;
use axum::body::Body;
use axum::http::Request;
use http_body_util::BodyExt;
use tower::ServiceExt;

/// Make an internal project (Client engagement off) the active one. The client-delivery guard
/// (#785) fails closed with no readable project, so a test of a guarded route's own validation
/// (a missing token, an empty body) runs under one, as in real use.
fn activate_internal_project(state: &AppState) {
    let project = state.projects.create("Own project", Vec::new()).unwrap();
    state
        .projects
        .update(&project.id, |p| p.client_engagement = false)
        .unwrap();
    state.projects.set_active(&project.id);
}

async fn body_json(resp: Response) -> serde_json::Value {
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap()
}

mod chat_ask_finding;
mod chat_router_lock;
pub(crate) mod client_package;
mod credentials_engagement;
mod delivered_rows_export;
mod exec_receivers;
mod exports_context;
mod governance_write;
mod lint_merge_severity;
mod network_steps;
mod old_project_defaults;
mod other_check_row_text;
mod other_check_row_text_final;
mod other_check_row_text_repos;
mod outage_tool_rows;
mod pass_not_run_reason;
mod pass_not_run_reason_repos;
mod place_words_in_package;
mod provisioning_stop_tool_rows;
mod rule_snapshot_export;
mod runs_feedback;
mod scan_dedup_ci;
mod settings_projects;
mod tool_reason_words;
mod uow_design_drift;
mod withheld_rule_coverage;
mod withheld_rule_coverage_eslint;
mod withheld_rule_coverage_repos;
mod workitems_chat;

fn arm_rule(id: &str, scope: &str, repos: &[&str]) -> crate::arm::ArmRule {
    crate::arm::ArmRule {
        id: id.to_string(),
        title: format!("T {id}"),
        directive: format!("D {id}"),
        option: None,
        enforcement: "structured".to_string(),
        scope: scope.to_string(),
        conformance: None,
        repos: repos.iter().map(|s| s.to_string()).collect(),
    }
}

/// Helper: build a minimal ScanReport with one active finding. The row is medium: a major
/// row (critical or high) is held from export until it is decided (#1133), and these tests
/// export with no decisions.
fn make_scan_report(rule_id: &str) -> crate::onboard::ScanReport {
    crate::onboard::ScanReport {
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
        repos: vec!["owner/repo".to_string()],
        stacks: Vec::new(),
        files_scanned: 1,
        test_file_count: 0,
        files_excluded: 0,
        excluded_noise_lines: None,
        code_chars: 100,
        code_lines: 10,
        code_lines_by_language: Vec::new(),
        excluded_mechanical_rules: Vec::new(),
        findings: vec![crate::onboard::Finding {
            could_be_intentional: false,
            site_key: String::new(),
            group_path: Vec::new(),
            group_role: crate::review_tree::GroupRole::Primary,
            review: Default::default(),
            flagged_by: Vec::new(),
            possible_duplicate_of: None,
            repo: "owner/repo".to_string(),
            kind: None,
            path: "src/main.rs".to_string(),
            line: 42,
            rule_id: rule_id.to_string(),
            severity: "medium".to_string(),
            snippet: String::new(),
            detail: "test finding".to_string(),
            status: "active".to_string(),
            also_matches: Vec::new(),
            preview: false,
            preview_tool: None,
            tool_fixable: None,
            in_test: false,
            needs_review: false,
            confidence: None,
            effort: None,
            category: None,
            located: true,
            captures: Default::default(),
            evaluated_option_id: None,
            also_locations: Vec::new(),
            compared_with: None,
            all_calls: None,
            fix_specific: None,
            calibration_rationale: None,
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
        // A fixed scan time (#780): an export dates the package by it, never by the clock.
        provenance: crate::onboard::ScanProvenance {
            started_at: "2026-10-21T10:00:00Z".to_string(),
            finished_at: "2026-10-21T10:05:00Z".to_string(),
            ..Default::default()
        },
        recommendations: std::collections::HashMap::new(),
        failed_passes: Vec::new(),
        ledger: crate::scan_ledger::ScanLedger::new(),
        ai_call_map: Default::default(),
    }
}

mod package_row_parity;
/// The made-up triaged project the end to end tests of the package use too.
#[path = "../../tests/common/triaged.rs"]
mod triaged;
