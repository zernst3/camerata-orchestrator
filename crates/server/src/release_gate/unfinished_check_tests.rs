//! A Semgrep check that did not finish on a file: no part of the package calls its rule clean.
//!
//! Semgrep ran, so this is no failed part and the package can be released. But a file on which
//! the check ran out of time has no row, just as a clean one, and the rule was then listed under
//! the strengths as verified. The preview pass, the export and the release check run as in an
//! inspection, over what a fake semgrep writes.
//!
//! Synthetic code only.

use std::collections::{BTreeMap, HashMap};

use serde_json::{json, Value};

use super::client_reading_tests::{csv_rows, json_of, of_rule, sheet, Row};
use super::fix_heading_tests::{built, library};
use super::tests::{client_options, scan_report};
use super::*;
use crate::onboard::ScanReport;
use crate::pinned_tools::fixtures::FakeTools;
use crate::scan_ledger::{CellState, RuleTier, ScanLedger};
use crate::xlsx_export::vocabulary as v;

const RULE: &str = "SEC-NO-COMMAND-INJECTION-1";
/// Another rule that Semgrep has a check for. That check finishes everywhere.
const OTHER: &str = "SEC-NO-OPEN-REDIRECT-1";
const CHECK: &str = "camerata.security.taint-command-injection-js";
const API: &str = "acme/api";
const WEB: &str = "acme/web";
/// The file the check runs out of time on. Only the repos given as `slow` hold it.
const SLOW: &str = "src/bundle.js";
/// What the rule says of itself then.
const REASON: &str = "the Semgrep check taint-command-injection-js ran out of time and did not \
                      finish on src/bundle.js";
/// What the client reads of the check.
const NOTE: &str = "The Semgrep check taint-command-injection-js ran out of time and did not \
                    finish on src/bundle.js. A problem of its kind in there may be missing from \
                    this report.";

/// What semgrep writes: a row on each of `lines` of `src/run.js`, and each of `stopped` as a kind of
/// error and its text.
fn sarif(lines: &[usize], stopped: &[(&str, String)]) -> String {
    let results: Vec<Value> = lines
        .iter()
        .map(|line| {
            json!({
                "ruleId": CHECK,
                "level": "error",
                "message": { "text": "Possible command injection" },
                "locations": [{ "physicalLocation": {
                    "artifactLocation": { "uri": "src/run.js" },
                    "region": { "startLine": line },
                } }],
            })
        })
        .collect();
    let notifications: Vec<Value> = stopped
        .iter()
        .map(|(kind, text)| {
            json!({ "descriptor": { "id": kind }, "level": "warning", "message": { "text": text } })
        })
        .collect();
    json!({ "version": "2.1.0", "runs": [{
        "results": results,
        "invocations": [{
            "executionSuccessful": true,
            "toolExecutionNotifications": notifications,
        }],
    }] })
    .to_string()
}

fn out_of_time() -> (&'static str, String) {
    (
        "Timeout",
        format!("Timeout when running Users.a.tooling.{CHECK} on {SLOW}:"),
    )
}

/// An inspection of `repos` for the two rules. Semgrep writes `sarif` for each of the repos in
/// `slow` and finds nothing in the others.
async fn inspected(
    corpus: &camerata_rules::RuleSet,
    repos: &[&str],
    slow: &[&str],
    sarif: &str,
) -> ScanReport {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut sources = Vec::new();
    let mut report = scan_report();
    report.findings.clear();
    report.repos = repos.iter().map(ToString::to_string).collect();
    report.provenance.audited_rule_ids = vec![RULE.to_string(), OTHER.to_string()];
    let commit = report.provenance.audited_refs.remove(0);
    for repo in repos {
        let root = dir.path().join(repo);
        std::fs::create_dir_all(root.join("src")).expect("folder");
        let run =
            "import cp from 'node:child_process';\nexport const run = (name) => cp.exec(name);\n";
        std::fs::write(root.join("src/run.js"), run).expect("write");
        if slow.contains(repo) {
            std::fs::write(root.join(SLOW), "export const all = [];\n").expect("write");
        }
        sources.push((repo.to_string(), root));
        report
            .provenance
            .audited_refs
            .push(crate::onboard::AuditedRef {
                repo: repo.to_string(),
                ..commit.clone()
            });
        // What the audit writes before the tools run (`onboard::audit_repos`).
        for rule in [RULE, OTHER] {
            report
                .ledger
                .record_rule(repo, rule, RuleTier::ExternalTool, true, None, 1, 0);
        }
    }
    let selected = |id: &str| crate::onboard::SelectedRule {
        id: id.to_string(),
        directive: "no value from outside".to_string(),
        repos: Vec::new(),
    };
    let tools = FakeTools::with_semgrep_sarif_where(SLOW, sarif);
    crate::merge_scan_preview(
        &mut report,
        &sources,
        &[selected(RULE), selected(OTHER)],
        Some(corpus),
        None,
        crate::client_lock::ClientTooling::INTERNAL,
        &crate::onboard::scope::ScanScope::none(),
        &tools.env,
    )
    .await
    .expect("no provisioning stop");
    crate::rule_fit::judge_every_id_no_fit(&mut report);
    report
}

/// What the package says of the rules, each surface by itself.
struct Said {
    /// The rules under "Strengths" of the PDF.
    healthy: Vec<String>,
    /// The scorecard over its areas: clean rules and rules not checked in full.
    scorecard: (usize, usize),
    counted_gaps: usize,
    summary: String,
    /// The list "Not checked in full in this inspection" of the PDF.
    not_in_full: Vec<String>,
    /// Rules checked, by rule id.
    results: BTreeMap<String, String>,
    not_checked: Vec<Row>,
    /// `result` and `not_fully_checked` of the coverage file.
    coverage: BTreeMap<String, (String, bool)>,
}

fn said(report: ScanReport, corpus: &camerata_rules::RuleSet) -> Said {
    let (package, entries) = built(report, Some(corpus));
    let json = &package.report_json;
    let areas = &json.scorecard.rows;
    let coverage: Value = serde_json::from_slice(&entries["json/coverage.json"]).unwrap();
    let csv = csv_rows(&entries, "csv/coverage.csv");
    let coverage = [RULE, OTHER]
        .map(|rule| {
            let row = json_of(&coverage, rule);
            let result = row["result"].as_str().unwrap().to_string();
            let open = row["not_fully_checked"].as_bool().unwrap();
            let row = of_rule(&csv, "rule_id", rule);
            assert_eq!(row["result"], result, "the CSV of {rule}");
            assert_eq!(row["not_fully_checked"], open.to_string());
            (rule.to_string(), (result, open))
        })
        .into();
    let said = Said {
        healthy: (json.whats_healthy.rules.iter())
            .map(|r| r.rule_id.clone())
            .collect(),
        scorecard: (
            areas.iter().map(|r| r.clean_rules).sum(),
            areas.iter().map(|r| r.rules_with_gap).sum(),
        ),
        counted_gaps: json.counts.other.rules_with_gap,
        summary: json.executive_summary.narrative.clone(),
        not_in_full: json.executive_summary.failed_passes.clone(),
        results: sheet(&package, v::RULES_CHECKED)
            .iter()
            .map(|r| (r[v::H_RULE_ID].clone(), r[v::H_RESULT].clone()))
            .collect(),
        not_checked: sheet(&package, v::NOT_CHECKED),
        coverage,
    };
    // It is no failed part: the release check holds nothing back.
    release(package).expect("the package can be released");
    said
}

impl Said {
    /// The rows of the Not checked sheet of one kind: rule id, what and why.
    fn gaps(&self, kind: &str) -> Vec<(&str, &str, &str)> {
        self.not_checked
            .iter()
            .filter(|r| r[v::H_GAP] == kind)
            .map(|r| {
                (
                    r[v::H_RULE_ID].as_str(),
                    r[v::H_WHAT].as_str(),
                    r[v::H_WHY].as_str(),
                )
            })
            .collect()
    }
}

fn finishes_the_integrity_check(ledger: &ScanLedger) -> bool {
    let options = crate::integrity_gate::IntegrityGateOptions::default();
    let verdict = crate::integrity_gate::evaluate(ledger, &options);
    !crate::integrity_gate::render(&verdict).contains(RULE)
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_check_out_of_time_with_no_row_leaves_its_rule_clean_nowhere() {
    let corpus = library().await;
    let report = inspected(&corpus, &[WEB], &[WEB], &sarif(&[], &[out_of_time()])).await;
    let merged = report.ledger.rule(RULE).expect("the rule was selected");
    assert!(merged.ran, "Semgrep ran it");
    assert_eq!(merged.partial_reason, None, "it is no failed part");
    assert!(!merged.verified_clean());
    assert!(finishes_the_integrity_check(&report.ledger));
    assert!(
        report.failed_passes.is_empty(),
        "{:#?}",
        report.failed_passes
    );

    let said = said(report, &corpus);
    assert_eq!(said.healthy, [OTHER]);
    assert_eq!(said.scorecard, (1, 1));
    assert_eq!(said.counted_gaps, 1);
    assert_eq!(
        said.summary,
        "The inspection found no problems to review in this run. 1 rule was not fully checked, so \
         there may be problems this report does not show. The Not checked sheet names it."
    );
    assert_eq!(said.not_in_full, [NOTE]);
    assert_eq!(said.coverage[RULE], ("partly_checked".to_string(), true));
    assert_eq!(said.coverage[OTHER], ("clean".to_string(), false));
    assert_eq!(said.results[OTHER], "Clean");
    assert!(
        said.results[RULE].contains("see the Not checked sheet"),
        "{}",
        said.results[RULE]
    );
    let title = &corpus.get_by_id(RULE).unwrap().title;
    assert_eq!(
        said.gaps(v::GAP_RULE_PART_OF_FILES),
        [(RULE, title.as_str(), REASON)]
    );
    assert_eq!(said.gaps(v::GAP_CHECK_NOT_FINISHED), [("", NOTE, "")]);
    assert_eq!(said.gaps(v::GAP_TOOL_NOTE), [], "Semgrep did run");
}

/// The rows stay, and the rule still says that a file is open.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_check_out_of_time_beside_its_rows_says_both() {
    let corpus = library().await;
    let mut report = inspected(&corpus, &[WEB], &[WEB], &sarif(&[2], &[out_of_time()])).await;
    assert_eq!(report.findings.len(), 1, "{:#?}", report.findings);
    assert_eq!(
        report.ledger.cell_state(RULE, WEB, true),
        CellState::Violated { sites: 1 }
    );
    // A high one is held until a person has ruled on it, which is not what this is about.
    report.findings[0].severity = "medium".to_string();
    let said = said(report, &corpus);
    assert_eq!(said.healthy, [OTHER]);
    assert_eq!(said.scorecard, (1, 1));
    assert_eq!(said.not_in_full, [NOTE]);
    assert_eq!(said.coverage[RULE], ("found".to_string(), true));
    assert_eq!(
        said.results[RULE],
        "Found 1 place\nNot fully checked, see the Not checked sheet"
    );
    assert_eq!(said.gaps(v::GAP_RULE_PART_OF_FILES).len(), 1);
}

/// One repo says nothing of another: only the one with the file is open.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_check_out_of_time_in_one_repo_leaves_the_other_as_it_is() {
    let corpus = library().await;
    let late = sarif(&[], &[out_of_time()]);
    let report = inspected(&corpus, &[API, WEB], &[WEB], &late).await;
    assert_eq!(
        report.ledger.cell_state(RULE, WEB, true),
        CellState::NotReviewed {
            reason: REASON.to_string()
        }
    );
    assert_eq!(report.ledger.cell_state(RULE, API, true), CellState::Clean);
    let said = said(report, &corpus);
    assert_eq!(said.healthy, [OTHER]);
    assert_eq!(said.scorecard, (1, 1));
    assert_eq!(said.not_in_full, [format!("In {WEB}: {NOTE}")]);
    let why = format!("{WEB}: {REASON}");
    let title = &corpus.get_by_id(RULE).unwrap().title;
    assert_eq!(
        said.gaps(v::GAP_RULE_PART_OF_FILES),
        [(RULE, title.as_str(), why.as_str())]
    );
}

/// Every way to stop counts, each with its own words. A file that Semgrep could not read whole says
/// nothing of one rule, so it keeps its note only.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_check_that_stopped_counts_and_a_file_read_in_part_is_only_told() {
    let corpus = library().await;
    let stopped = [
        out_of_time(),
        (
            "Out of memory",
            format!("Out of memory when running a.{CHECK} on src/run.js:"),
        ),
    ];
    let report = inspected(&corpus, &[WEB], &[WEB], &sarif(&[], &stopped)).await;
    let why = report.ledger.rule(RULE).unwrap().unfinished_check.clone();
    let and_the_other = format!(
        "{REASON}; the Semgrep check taint-command-injection-js stopped with \"Out of memory\" on \
         src/run.js"
    );
    assert_eq!(why, Some(and_the_other));

    let unread = [("Syntax error", format!("Syntax error at line {SLOW}:2:"))];
    let report = inspected(&corpus, &[WEB], &[WEB], &sarif(&[], &unread)).await;
    let said = said(report, &corpus);
    assert_eq!(said.scorecard, (2, 0));
    let told = said.gaps(v::GAP_CHECK_NOT_FINISHED);
    assert_eq!(told.len(), 1);
    assert!(told[0].1.starts_with("Semgrep could not read every part"));
    assert_eq!(said.gaps(v::GAP_TOOL_NOTE), []);
}

/// A saved inspection keeps the mark, and one saved before there was a mark reads as it did.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_saved_inspection_keeps_the_mark_and_an_older_one_reads_as_before() {
    let corpus = library().await;
    let late = sarif(&[], &[out_of_time()]);
    let mut report = inspected(&corpus, &[WEB], &[WEB], &late).await;
    let mut saved = serde_json::to_value(&report.ledger).unwrap();
    let read: ScanLedger = serde_json::from_value(saved.clone()).unwrap();
    assert!(!read.rule(RULE).unwrap().verified_clean());

    let mut marks = 0;
    for entry in saved["rules"].as_array_mut().expect("the rules") {
        let entry = entry.as_object_mut().unwrap();
        // Written only where a check did not finish.
        marks += usize::from(entry.remove("unfinished_check").is_some());
    }
    assert_eq!(marks, 1, "{saved:#}");
    report.ledger = serde_json::from_value(saved).unwrap();
    assert!(report.ledger.rule(RULE).unwrap().verified_clean());
    let mut healthy = said(report, &corpus).healthy;
    healthy.sort();
    assert_eq!(healthy, [RULE, OTHER]);
}

/// The names of the client's files that read like a word of ours stand whole in the note, beside
/// the name of the repository, and the package can be released.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_note_keeps_the_names_of_the_clients_files_in_a_package_of_two_repos() {
    let corpus = library().await;
    let odd = ["homework (problem 3) solution/a.js", "non_github/a.js"];
    let late = odd.map(|file| {
        (
            "Timeout",
            format!("Timeout when running Users.a.tooling.{CHECK} on {file}:"),
        )
    });
    for (web, named) in [(WEB, WEB), ("non_github/shop", "shop")] {
        let report = inspected(&corpus, &[API, web], &[web], &sarif(&[], &late)).await;
        assert!(!report.ledger.rule(RULE).unwrap().verified_clean());
        // The reviewed report as an export names its repositories.
        let sealed = report.seal();
        let reviewed = crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new());
        let renamed = reviewed
            .with_client_repo_names(&client_options())
            .expect("the names");
        let report = renamed.map_or_else(
            || sealed.as_scan_report().clone(),
            |(reviewed, _)| reviewed.report().as_scan_report().clone(),
        );
        let said = said(report, &corpus);
        let note = format!(
            "In {named}: The Semgrep check taint-command-injection-js ran out of time and did not \
             finish on {}, {}. A problem of its kind in there may be missing from this report.",
            odd[0], odd[1]
        );
        assert_eq!(said.not_in_full, [note.as_str()]);
        assert_eq!(
            said.gaps(v::GAP_CHECK_NOT_FINISHED),
            [("", note.as_str(), "")]
        );
        assert_eq!(said.healthy, [OTHER]);
        let why = &said.gaps(v::GAP_RULE_PART_OF_FILES)[0].2;
        assert!(why.starts_with(&format!("{named}: ")), "{why}");
        assert!(why.contains(odd[0]) && why.contains(odd[1]), "{why}");
    }
}
