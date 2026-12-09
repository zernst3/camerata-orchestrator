//! #849: an attempt stopped by an outage never says an external tool ran when it did not.
//!
//! The scan's CI-tier rule loop records every external-tool rule as "ran, 0 findings" before the
//! preview pass (the one that really runs the tools) starts. Only that pass's reconciliation
//! corrects the rows. After an outage stop the pass does not run (#582), so it must still
//! reconcile, with nothing attempted: every such row then reads "did not run". The saved report,
//! the integrity gate and the internal export all read the same rows.

use crate::scan_ledger::RuleTier;

const REPO: &str = "acme/app";
/// Two external-tool rules, one tracked for the repo and one for the whole project.
const RULES: [(&str, &str); 2] = [
    (REPO, "SEC-NO-RAW-SQL-CONCAT-1"),
    ("", "SEC-NO-COMMAND-INJECTION-1"),
];

/// An attempt the outage stop ended, with the tool rows the CI-tier loop speculatively recorded
/// as "ran, 0 findings" before the preview pass could run.
fn outage_stopped_report_with_tool_rows() -> crate::onboard::ScanReport {
    let mut report = crate::onboard::ScanReport::gated(&[REPO.to_string()]);
    for (repo, rule) in RULES {
        report
            .ledger
            .record_rule(repo, rule, RuleTier::ExternalTool, true, None, 3, 0);
    }
    report
        .ledger
        .record_outage(crate::run_health::OutageRecord {
            trigger: crate::run_health::OutageTrigger {
                class: crate::cost_cap::FailureClass::Transport,
                detail: "3 model calls in a row could not reach the provider".to_string(),
                at: "2026-12-01T10:00:00Z".to_string(),
            },
            not_run_passes: Vec::new(),
            not_run_stages: Vec::new(),
            repos_not_finished: Vec::new(),
        });
    report
}

/// Run the preview pass over the outage-stopped report, as every caller does (the app's job, the
/// synchronous route and the command line all call this one function).
async fn run_preview_pass(report: &mut crate::onboard::ScanReport) {
    let dir = tempfile::tempdir().expect("temp dir");
    std::fs::write(dir.path().join("app.py"), "print('acme')\n").expect("write");
    let sources = [(REPO.to_string(), dir.path().to_path_buf())];
    // Never used: the pass stops before it provisions anything.
    let tools = crate::pinned_tools::ToolEnv::product().expect("a data folder");
    crate::merge_scan_preview(
        report,
        &sources,
        &[],
        None,
        None,
        crate::client_lock::ClientTooling::INTERNAL,
        &crate::onboard::scope::ScanScope::none(),
        &tools,
    )
    .await
    .expect("after the outage stop no tool is provisioned, so nothing can stop it");
}

/// Red first: the saved report of an outage-stopped attempt has no "ran" row for a tool that
/// never started.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_outage_stopped_attempt_has_no_ran_row_for_a_tool_that_never_started() {
    let mut report = outage_stopped_report_with_tool_rows();
    // Twice: a caller can reach the stopped pass more than once, and nothing doubles.
    run_preview_pass(&mut report).await;
    run_preview_pass(&mut report).await;

    // The saved report is the JSON the run store keeps; read the rows back from it.
    let saved: crate::onboard::ScanReport =
        serde_json::from_str(&serde_json::to_string(&report).expect("serialise"))
            .expect("deserialise");
    for (repo, rule) in RULES {
        let row = saved
            .ledger
            .rules()
            .find(|r| r.rule_id == rule && r.repo == repo)
            .unwrap_or_else(|| panic!("{rule} is still on the ledger"));
        assert!(
            !row.ran,
            "{rule} must read as not run after the outage stop: {row:?}"
        );
        assert!(!row.verified_clean(), "{rule} is not clean: {row:?}");
        assert!(
            row.skip_reason
                .as_deref()
                .is_some_and(|r| r.contains("did not run")),
            "{rule} says why it did not run: {row:?}"
        );
    }
    for (_, rule) in RULES {
        let disclosed = saved
            .failed_passes
            .iter()
            .filter(|f| f.reason.starts_with(rule) && f.reason.contains("did not run"))
            .count();
        assert_eq!(
            disclosed, 1,
            "{rule} is disclosed as not run exactly once: {:?}",
            saved.failed_passes
        );
    }
    assert!(
        saved.ledger.healthy_rule_ids().is_empty(),
        "no tool rule is clean when no tool ran: {:?}",
        saved.ledger.healthy_rule_ids()
    );
    // The stop note is still written, once.
    assert_eq!(
        saved
            .ledger
            .runner_notes()
            .iter()
            .filter(|n| n.contains("preview checks: not run"))
            .count(),
        1,
        "{:?}",
        saved.ledger.runner_notes()
    );
}

/// The integrity gate over such a run shows the external-tool rules as not run.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_integrity_gate_over_an_outage_stopped_attempt_shows_no_tool_as_run() {
    let mut report = outage_stopped_report_with_tool_rows();
    run_preview_pass(&mut report).await;

    let verdict = crate::integrity_gate::evaluate(
        &report.ledger,
        &crate::integrity_gate::IntegrityGateOptions::smoke(),
    );
    let tier = verdict
        .tier_summary
        .iter()
        .find(|t| t.tier == RuleTier::ExternalTool)
        .expect("the external-tool tier is summarised");
    assert_eq!(tier.rules_recorded, RULES.len(), "{tier:?}");
    assert_eq!(tier.rules_ran, 0, "no tool ran: {tier:?}");
    assert!(
        !verdict.passed(),
        "a tool rule that did not run is not a pass: {verdict:?}"
    );
    for (_, rule) in RULES {
        assert!(
            verdict
                .failures
                .iter()
                .any(|f| f.code == "unjustified_skip" && f.detail.contains(rule)),
            "{rule} is named as not run: {:?}",
            verdict.failures
        );
    }
}

/// The internal export of such a run lists the tool rules as not run, never as clean.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_internal_export_of_an_outage_stopped_attempt_shows_no_tool_as_run() {
    let mut report = outage_stopped_report_with_tool_rows();
    run_preview_pass(&mut report).await;

    let opts = crate::report_export::ReportOptions {
        internal: true,
        ..crate::report_export::ReportOptions::default()
    };
    let json = crate::report_export::build_report_json(
        &crate::report_export::ReviewedReport::unreviewed(
            &report.seal(),
            &std::collections::HashMap::new(),
        ),
        None,
        &opts,
    );
    for (_, rule) in RULES {
        assert!(
            !json.whats_healthy.rules.iter().any(|r| r.rule_id == rule),
            "{rule} is not listed as clean: {:?}",
            json.whats_healthy.rules
        );
        let row = json
            .rules_not_run
            .iter()
            .find(|r| r.rule_id == rule)
            .unwrap_or_else(|| panic!("{rule} is listed as not run: {:?}", json.rules_not_run));
        assert!(row.reason.contains("did not run"), "{row:?}");
    }
}

/// #888, red first: a finding under a tool rule's id does not make the rule read as run when its
/// tool never started. The outage stop ends the attempt before the preview pass invokes any tool,
/// yet the report already holds a row under the rule's id (here a deterministic row folded under
/// it). The finding stays on the report; the rule's row says its tool did not run.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_finding_under_a_tool_rule_id_does_not_credit_a_tool_that_never_started() {
    let (repo, rule) = RULES[0];
    let mut report = outage_stopped_report_with_tool_rows();
    report.findings.push(crate::onboard::Finding {
        repo: REPO.to_string(),
        path: "app.py".to_string(),
        line: 1,
        rule_id: rule.to_string(),
        severity: "high".to_string(),
        ..crate::onboard::Finding::default()
    });
    // Twice: a caller can reach the stopped pass more than once, and nothing doubles.
    run_preview_pass(&mut report).await;
    run_preview_pass(&mut report).await;

    let saved: crate::onboard::ScanReport =
        serde_json::from_str(&serde_json::to_string(&report).expect("serialise"))
            .expect("deserialise");
    assert_eq!(
        saved
            .findings
            .iter()
            .filter(|f| f.rule_id == rule && f.repo == repo)
            .count(),
        1,
        "the finding is kept: {:?}",
        saved.findings
    );
    let row = saved
        .ledger
        .rules()
        .find(|r| r.rule_id == rule && r.repo == repo)
        .unwrap_or_else(|| panic!("{rule} is still on the ledger"));
    assert!(
        !row.ran,
        "{rule} must read as not run when its tool never started: {row:?}"
    );
    assert!(
        row.skip_reason
            .as_deref()
            .is_some_and(|r| r.contains("did not run")),
        "{rule} says its tool did not run: {row:?}"
    );
    assert!(
        matches!(
            row.cell_state(),
            crate::scan_ledger::CellState::NotReviewed { .. }
        ),
        "{rule} reads as not reviewed, never as violated by a run of its tool: {row:?}"
    );
    assert_eq!(
        saved
            .failed_passes
            .iter()
            .filter(|f| f.reason.starts_with(rule) && f.reason.contains("did not run"))
            .count(),
        1,
        "{rule} is disclosed as not run exactly once: {:?}",
        saved.failed_passes
    );

    let verdict = crate::integrity_gate::evaluate(
        &saved.ledger,
        &crate::integrity_gate::IntegrityGateOptions::smoke(),
    );
    let tier = verdict
        .tier_summary
        .iter()
        .find(|t| t.tier == RuleTier::ExternalTool)
        .expect("the external-tool tier is summarised");
    assert_eq!(tier.rules_ran, 0, "no tool ran: {tier:?}");
}
