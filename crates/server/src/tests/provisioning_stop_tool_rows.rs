//! #910: a run stopped because a tool could not be provisioned never says a tool rule ran when
//! its tool did not.
//!
//! The scan's CI-tier rule loop records every external-tool rule as "ran, 0 findings" before the
//! preview pass (the one that really runs the tools) starts, and only that pass's reconciliation
//! corrects the rows. The synchronous app route returns the report of a run the provisioning stop
//! ended (#587) to the screen, so the stop must reconcile the rows before it returns: every rule
//! of a tool that never ran then reads "did not run". When it is not known whether a tool ran,
//! the row says not run.

use crate::pinned_tools::fixtures::FakeTools;
use crate::scan_ledger::RuleTier;

/// The repo the stop happens on: a Python repo, so ruff is the tool that cannot be provisioned.
const STOPPED: &str = "acme/api";
/// A repo after it, which the stopped run never reaches.
const NOT_REACHED: &str = "acme/web";
const RULE: &str = "PY-SQL-1";
/// A repo before the stop with Go code and no Python file, so ruff is never asked to run there.
const BEFORE: &str = "acme/docs";

/// A corpus of one ruff-backed mechanical rule.
fn corpus() -> camerata_rules::RuleSet {
    let mut rule = camerata_rules::bare_rule(RULE, "universal");
    rule.enforcement = camerata_rules::EnforcementKind::Mechanical;
    rule.verification = camerata_rules::Verification::Grounded;
    rule.sources = vec![camerata_rules::RuleSource {
        url: "https://example.com".to_string(),
        title: "src".to_string(),
        linter: Some("Ruff: S608".to_string()),
        relevance: None,
    }];
    let mut set = camerata_rules::RuleSet::default();
    set.push(rule);
    set
}

fn python_repo() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(
        dir.path().join("app.py"),
        "import os\nq = \"SELECT * FROM t WHERE id = \" + os.environ[\"ID\"]\n",
    )
    .expect("write");
    dir
}

/// The report as the CI-tier loop leaves it: the tool rule recorded as "ran, 0 findings" for
/// each repo and for the whole project, before any tool started.
fn report_with_placeholder_rows() -> crate::onboard::ScanReport {
    let mut report =
        crate::onboard::ScanReport::gated(&[STOPPED.to_string(), NOT_REACHED.to_string()]);
    for repo in [STOPPED, NOT_REACHED, ""] {
        report
            .ledger
            .record_rule(repo, RULE, RuleTier::ExternalTool, true, None, 1, 0);
    }
    report
}

/// Red first (#910): the report the stop returns shows the rule of each tool that never ran as
/// not run, on the repo it stopped on, on the repo it never reached and for the whole project.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_provisioning_stop_returns_a_report_with_no_ran_row_for_a_tool_that_never_ran() {
    let corpus = corpus();
    let stopped = python_repo();
    let not_reached = python_repo();
    let sources = [
        (STOPPED.to_string(), stopped.path().to_path_buf()),
        (NOT_REACHED.to_string(), not_reached.path().to_path_buf()),
    ];
    let tools = FakeTools::new();
    tools
        .source
        .fail_everything("network unreachable (fixture)");
    let preview_rules = [crate::onboard::SelectedRule {
        id: RULE.to_string(),
        directive: "never build SQL by concatenation".to_string(),
        repos: Vec::new(),
    }];
    let mut report = report_with_placeholder_rows();

    let stop = crate::merge_scan_preview(
        &mut report,
        &sources,
        &preview_rules,
        Some(&corpus),
        None,
        crate::client_lock::ClientTooling::INTERNAL,
        &crate::onboard::scope::ScanScope::none(),
        &tools.env,
    )
    .await
    .expect_err("ruff cannot be provisioned, so the run stops");
    assert_eq!(stop.tool, "ruff");
    assert_eq!(stop.repo, STOPPED);

    for repo in [STOPPED, NOT_REACHED, ""] {
        let row = report
            .ledger
            .rules()
            .find(|r| r.rule_id == RULE && r.repo == repo)
            .unwrap_or_else(|| panic!("{RULE} is still on the ledger for {repo:?}"));
        assert!(
            !row.ran,
            "{RULE} must read as not run for {repo:?} after the provisioning stop: {row:?}"
        );
        assert!(!row.verified_clean(), "{RULE} is not clean: {row:?}");
        let reason = row.skip_reason.as_deref().unwrap_or_default();
        assert!(
            reason.contains("did not run"),
            "{RULE} says why it did not run for {repo:?}: {row:?}"
        );
    }
    assert!(
        report.ledger.healthy_rule_ids().is_empty(),
        "no tool rule is clean when no tool ran: {:?}",
        report.ledger.healthy_rule_ids()
    );
    // Every export reads the same rows: the rule is listed as not run.
    assert!(
        report
            .ledger
            .excluded_rules()
            .iter()
            .any(|(id, reason)| *id == RULE && reason.contains("did not run")),
        "{RULE} is listed as not run: {:?}",
        report.ledger.excluded_rules()
    );
}

/// Round 2 (PR 933, EM ruling round 1, must-fix 2): the reason names the stop. The stop happens on
/// the second repository: the repository before it finished (ruff had nothing to check there) and
/// keeps its own reason; the repository the run stopped on, the one it never reached and the
/// whole project say the inspection stopped, with the stop's own words, and still read as a tool
/// that did not run.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_reason_names_the_stop_on_every_row_it_left_unchecked() {
    let corpus = corpus();
    let before = tempfile::tempdir().expect("tempdir");
    std::fs::write(
        before.path().join("main.go"),
        "package main\n\nfunc main() {}\n",
    )
    .expect("write");
    let stopped = python_repo();
    let not_reached = python_repo();
    let sources = [
        (BEFORE.to_string(), before.path().to_path_buf()),
        (STOPPED.to_string(), stopped.path().to_path_buf()),
        (NOT_REACHED.to_string(), not_reached.path().to_path_buf()),
    ];
    let tools = FakeTools::new();
    tools
        .source
        .fail_everything("network unreachable (fixture)");
    let preview_rules = [crate::onboard::SelectedRule {
        id: RULE.to_string(),
        directive: "never build SQL by concatenation".to_string(),
        repos: Vec::new(),
    }];
    let mut report = crate::onboard::ScanReport::gated(&[
        BEFORE.to_string(),
        STOPPED.to_string(),
        NOT_REACHED.to_string(),
    ]);
    for repo in [BEFORE, STOPPED, NOT_REACHED, ""] {
        report
            .ledger
            .record_rule(repo, RULE, RuleTier::ExternalTool, true, None, 1, 0);
    }

    let stop = crate::merge_scan_preview(
        &mut report,
        &sources,
        &preview_rules,
        Some(&corpus),
        None,
        crate::client_lock::ClientTooling::INTERNAL,
        &crate::onboard::scope::ScanScope::none(),
        &tools.env,
    )
    .await
    .expect_err("ruff cannot be provisioned on the second repository, so the run stops");
    assert_eq!(stop.repo, STOPPED);
    let stop_words = stop.to_string();

    let reason_of = |repo: &str| {
        report
            .ledger
            .rules()
            .find(|r| r.rule_id == RULE && r.repo == repo)
            .and_then(|r| r.skip_reason.clone())
            .unwrap_or_else(|| panic!("{RULE} has a reason for {repo:?}"))
    };
    for repo in [STOPPED, NOT_REACHED, ""] {
        let reason = reason_of(repo);
        assert_eq!(
            reason,
            format!("the ruff preview pass did not run: {stop_words}"),
            "{repo:?}"
        );
        assert!(!reason.contains("was never invoked"), "{repo:?}: {reason}");
        assert_eq!(
            crate::integrity_gate::SkipClass::classify(Some(&reason)),
            crate::integrity_gate::SkipClass::ToolFailed,
            "{repo:?}: {reason}"
        );
        assert!(
            report
                .failed_passes
                .iter()
                .any(|f| f.reason == format!("{RULE}: {reason}")),
            "{repo:?} is disclosed with the stop: {:?}",
            report.failed_passes
        );
    }
    let before_reason = reason_of(BEFORE);
    assert!(
        !before_reason.contains(&stop_words),
        "the repository before the stop keeps its own reason: {before_reason}"
    );
    assert!(before_reason.contains("did not run:"), "{before_reason}");
}
