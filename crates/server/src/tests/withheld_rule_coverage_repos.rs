//! #1099, PR 1150 review: a tool that failed on one repository says nothing about the rule on
//! another.
//!
//! The preview pass builds every tool note with no repository (`repo: None`): the withheld note,
//! the failed-tool note and the eslint gap notes. A note that names no repository is about the
//! whole scan, so the reconciliation reads it for every repository. Each note therefore names the
//! repository it is about before it joins the report: `run_scan_tools` stamps the notes it
//! returns, and `merge_scan_preview` stamps every note it appends for the repository it merges.
//!
//! This test runs the real preview pass over two repositories with a fake ruff that runs with a
//! finding on one and fails on the other, then reads both rows.

use crate::scan_ledger::RuleTier;

const RUNS: &str = "acme/runs";
const FAILS: &str = "acme/fails";
/// A ruff-backed mechanical rule.
const RULE: &str = "PY-SQL-1";
const PASS: &str = "the ruff preview pass";
/// The file whose presence makes the fake ruff fail in that repository.
const FAIL_MARKER: &str = "make_ruff_fail.py";

/// A fake ruff: in a folder holding [`FAIL_MARKER`] it writes output nobody can read and exits 2
/// (a tool that was started and failed), elsewhere it reports one finding of the selected code.
const RUFF_FAILS_ON_ONE_REPO: &str = r#"#!/bin/sh
echo "$PATH" >> "$0.runs"
if [ "$1" = "--version" ]; then echo "ruff 0.17.5"; exit 0; fi
if [ -f make_ruff_fail.py ]; then echo "fake ruff crashed" >&2; echo "not json"; exit 2; fi
sel=""; prev=""
for a in "$@"; do if [ "$prev" = "--select" ]; then sel="$a"; fi; prev="$a"; done
code="${sel%%,*}"
printf '[{"code":"%s","filename":"%s/app.py","location":{"row":2,"column":1},"message":"fake ruff finding"}]\n' "$code" "$PWD"
"#;

fn ruff_corpus() -> camerata_rules::RuleSet {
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

/// A finding under the rule's id on `repo`.
fn finding(repo: &str) -> crate::onboard::Finding {
    crate::onboard::Finding {
        repo: repo.to_string(),
        path: "app.py".to_string(),
        line: 2,
        rule_id: RULE.to_string(),
        severity: "high".to_string(),
        snippet: "q = \"SELECT * FROM t WHERE id = \" + os.environ[\"ID\"]".to_string(),
        detail: "A query built by concatenation.".to_string(),
        ..crate::onboard::Finding::default()
    }
}

fn python_repo(fails: bool) -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(
        dir.path().join("app.py"),
        "import os\nq = \"SELECT * FROM t WHERE id = \" + os.environ[\"ID\"]\n",
    )
    .expect("write");
    if fails {
        std::fs::write(dir.path().join(FAIL_MARKER), "x = 1\n").expect("write");
    }
    dir
}

fn row(report: &crate::onboard::ScanReport, repo: &str) -> crate::scan_ledger::RuleLedgerEntry {
    report
        .ledger
        .rules()
        .find(|r| r.rule_id == RULE && r.repo == repo)
        .unwrap_or_else(|| panic!("{RULE} has a row for {repo}"))
        .clone()
}

/// Two repositories, one rule: ruff runs with a finding on one and is started and fails on the
/// other. The repository where ruff ran stays credited as run, with its findings and no failed
/// part; only the other reads not run, as a failed part.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_tool_that_failed_on_one_repo_leaves_the_other_repo_credited_as_run() {
    let corpus = ruff_corpus();
    let runs = python_repo(false);
    let fails = python_repo(true);
    let sources = [
        (RUNS.to_string(), runs.path().to_path_buf()),
        (FAILS.to_string(), fails.path().to_path_buf()),
    ];
    let tools = crate::pinned_tools::fixtures::FakeTools::with_tool_script(
        crate::pinned_tools::Artifact::Ruff,
        RUFF_FAILS_ON_ONE_REPO,
    );
    let preview_rules = [crate::onboard::SelectedRule {
        id: RULE.to_string(),
        directive: "never build SQL by concatenation".to_string(),
        repos: Vec::new(),
    }];
    let mut report = crate::onboard::ScanReport::gated(&[RUNS.to_string(), FAILS.to_string()]);
    for repo in [RUNS, FAILS] {
        report
            .ledger
            .record_rule(repo, RULE, RuleTier::ExternalTool, true, None, 1, 0);
        // A finding under the rule's id on each repository, so the failed repository's rule has
        // a finding from another check and the running one has a finding the tool backs.
        report.findings.push(finding(repo));
    }

    crate::merge_scan_preview(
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
    .expect("no provisioning stop");

    // Precondition: ruff failed on one repository, and the note says it was started and failed.
    let failed_note = report
        .coverage_notes
        .iter()
        .find(|n| n.tool == "ruff")
        .unwrap_or_else(|| panic!("ruff's failure is noted: {:?}", report.coverage_notes));
    assert!(failed_note.tool_failed, "{failed_note:?}");
    assert_eq!(
        report
            .coverage_notes
            .iter()
            .filter(|n| n.tool == "ruff")
            .count(),
        1,
        "ruff failed on one repository only: {:?}",
        report.coverage_notes
    );

    let ran = row(&report, RUNS);
    assert!(
        ran.ran,
        "ruff ran on {RUNS}: its rule must read as run, not \"{:?}\"",
        ran.skip_reason
    );
    assert!(ran.findings_emitted >= 1, "{ran:?}");
    assert!(ran.pass_not_run.is_none(), "{ran:?}");
    assert!(
        !report.failed_passes.iter().any(|f| f.repo == RUNS),
        "no failed part for the repository where ruff ran: {:?}",
        report.failed_passes
    );

    let failed = row(&report, FAILS);
    assert!(!failed.ran, "{failed:?}");
    assert_eq!(
        failed.pass_not_run.as_ref().map(|p| p.why),
        Some(camerata_api_types::not_checked::PassNotRunWhy::ToolFailed),
        "{failed:?}"
    );
    assert!(
        report
            .failed_passes
            .iter()
            .any(|f| f.repo == FAILS && f.pass == PASS && !f.scope_note),
        "ruff failing on {FAILS} is a failed part there: {:?}",
        report.failed_passes
    );

    // Every note the preview pass appended names its repository.
    assert!(
        report
            .coverage_notes
            .iter()
            .filter(|n| n.tool == "ruff")
            .all(|n| n.repo.as_deref() == Some(FAILS)),
        "{:?}",
        report.coverage_notes
    );
}
