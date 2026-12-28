//! #1726: when a tool did not run, the client reads why in plain words. No engine word, no
//! setting name, no tool output, and no promise about the client's own build; one line for each
//! tool and repository, with the rules it covers.
//!
//! Each reason is stored as the tools store it (the note on the run) and read from the files a
//! client opens. The raw reason stays on the run and in the app.

use crate::onboard::CoverageNote;
use crate::scan_ledger::RuleTier;
use crate::xlsx_export::vocabulary as v;

const REPO: &str = "acme/core";

/// Every reason `scan_tools/invoke.rs` can give, as it is written there, and what the client
/// reads after "did not run".
fn reasons() -> Vec<(&'static str, String, &'static str)> {
    let wrapped = |tool: &str, e: &str| {
        format!("Could not preview 2 rule(s) with {tool}: {e}. It enforces once wired into CI.")
    };
    vec![
        (
            "clippy",
            wrapped(
                "clippy",
                "cargo clippy could not run: this repository has no Cargo.toml at its root to build",
            ),
            "the repo has no Cargo.toml at its root, so there was nothing to build",
        ),
        (
            "clippy",
            wrapped(
                "clippy",
                "clippy did not finish building this repository (cargo exited with an error), so \
                 it checked none of the rules it was asked to preview.",
            ),
            "the code could not be built in the inspection",
        ),
        (
            "clippy",
            wrapped(
                "clippy",
                "clippy was stopped before it finished building this repository (cargo was \
                 killed, for example for lack of memory), so it checked none of the rules it was \
                 asked to preview",
            ),
            "it stopped before it finished",
        ),
        (
            "clippy",
            crate::scan_tools::client_tooling_skipped_message("cargo clippy", 2),
            "it runs the repo's own build code, which this inspection does only with your \
             permission",
        ),
        (
            "semgrep",
            wrapped(
                "semgrep",
                "semgrep disabled via CAMERATA_DISABLE_SEMGREP (test isolation)",
            ),
            "it was turned off for this inspection",
        ),
        (
            "semgrep",
            wrapped("semgrep", "semgrep provisioning: no build for this platform"),
            "it was not available for this inspection",
        ),
        (
            "semgrep",
            wrapped("semgrep", "No such file or directory (os error 2)"),
            "it was not available for this inspection",
        ),
        (
            "semgrep",
            wrapped(
                "semgrep",
                "semgrep produced NO output at all (exit without a result document, which a JSON \
                 output format never does on a successful run). Tool stderr: Traceback",
            ),
            "it stopped before it finished",
        ),
        (
            "semgrep",
            wrapped(
                "semgrep",
                "could not parse semgrep output (expected value). Tool stderr: Traceback",
            ),
            "it stopped before it finished",
        ),
        (
            "ruff",
            wrapped("ruff", "no ruff rule codes derived from the selection"),
            "it has no check for the selected rules",
        ),
        (
            "eslint",
            wrapped("eslint", "no eslint rule ids derived from the selection"),
            "it has no check for the selected rules",
        ),
        (
            "eslint",
            wrapped("eslint", "eslint workspace: npm install failed"),
            "it was not available for this inspection",
        ),
        (
            "eslint",
            wrapped(
                "eslint",
                "none of the 2 selected eslint rule(s) could be resolved: every one needs a \
                 plugin package that is not installed in Camerata's eslint workspace",
            ),
            "it needs a plugin that was not available for this inspection",
        ),
        (
            "eslint",
            wrapped(
                "eslint",
                "the repository holds 900 symbolic links (limit 500); eslint is not run because \
                 it would follow them",
            ),
            "the repo holds too many links to other files",
        ),
        (
            "eslint",
            "eslint could not PARSE any of the 3 file(s) it read, so none of the 2 selected \
             rule(s) was actually evaluated \u{2014} a parser for this repo's sources is missing \
             from Camerata's eslint workspace. These rules enforce once wired into CI."
                .to_string(),
            "it could not read the repo's files",
        ),
        (
            "semgrep",
            wrapped("semgrep", "a reason nobody has written down yet"),
            "it could not run on this repo",
        ),
    ]
}

/// Words of the engine, of a setting and of a promise about the client's build.
const NOT_FOR_A_CLIENT: [&str; 15] = [
    "rule(s)",
    "preview pass",
    "taint pass",
    "Could not preview",
    "wired into CI",
    "CAMERATA_",
    "stderr",
    "provisioning",
    "workspace",
    "opt-in",
    "never invoked",
    "test isolation",
    "Traceback",
    "nobody has written",
    "os error",
];

fn client_name(tool: &str) -> &'static str {
    match tool {
        "clippy" => "Clippy",
        "semgrep" => "Semgrep",
        "eslint" => "ESLint",
        _ => "Ruff",
    }
}

/// Two rules of `tool` in the library, so a line has rules to name.
fn rules_of(tool: &str, corpus: &camerata_rules::RuleSet) -> Vec<String> {
    let mut ids: Vec<String> = corpus
        .iter()
        .filter(|r| crate::scan_tools::tool_for_rule(r).is_some_and(|t| t.name() == tool))
        .map(|r| r.id.0.clone())
        .collect();
    ids.sort();
    ids.truncate(2);
    ids
}

struct Read {
    /// "Not run" lines of the PDF.
    pdf: Vec<String>,
    /// Why, on the Not checked sheet and in json/inspection.json's list, for the first rule.
    json: String,
    not_checked: Vec<Vec<String>>,
}

fn read(report: crate::onboard::ScanReport, corpus: &camerata_rules::RuleSet, rule: &str) -> Read {
    let sealed = report.seal();
    let reviewed = crate::report_export::ReviewedReport::unreviewed(
        &sealed,
        &std::collections::HashMap::new(),
    );
    let opts = crate::report_export::ReportOptions::default();
    let json = crate::report_export::build_report_json(&reviewed, Some(corpus), &opts);
    let book =
        crate::xlsx_export::build_workbook(&reviewed, Some(corpus), &opts).expect("the workbook");
    assert_eq!(
        json.methodology.failed_passes, json.executive_summary.failed_passes,
        "the summary and the method print the same lines"
    );
    Read {
        json: json
            .rules_not_run
            .iter()
            .find(|r| r.rule_id == rule)
            .map(|r| r.reason.clone())
            .unwrap_or_default(),
        pdf: json.methodology.failed_passes,
        not_checked: crate::release_gate::xlsx_sheet_grid(&book, v::NOT_CHECKED).unwrap(),
    }
}

/// A run where `tool` left `message` for `REPO`, and nothing else happened.
fn run_with(
    tool: &str,
    message: &str,
    rules: &[String],
    corpus: &camerata_rules::RuleSet,
) -> crate::onboard::ScanReport {
    let mut report = crate::onboard::ScanReport::gated(&[REPO.to_string()]);
    for rule in rules {
        report
            .ledger
            .record_rule(REPO, rule, RuleTier::ExternalTool, true, None, 3, 0);
    }
    if !message.is_empty() {
        report.coverage_notes.push(CoverageNote {
            tool: tool.to_string(),
            message: message.to_string(),
            repo: Some(REPO.to_string()),
            tool_failed: false,
        });
    }
    let nothing: std::collections::HashSet<&str> = std::collections::HashSet::new();
    crate::reconcile_external_tool_ledger(&mut report, &nothing, Some(corpus));
    report
}

async fn library() -> camerata_rules::RuleSet {
    camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path())
        .await
        .0
}

#[tokio::test]
async fn every_reason_a_tool_can_give_is_one_plain_line_for_the_client() {
    let corpus = library().await;
    let mut wrong: Vec<String> = Vec::new();
    for (tool, raw, why) in reasons() {
        let rules = rules_of(tool, &corpus);
        assert_eq!(rules.len(), 2, "anti-vacuity: {tool} has rules");
        let got = read(run_with(tool, &raw, &rules, &corpus), &corpus, &rules[0]);
        let name = client_name(tool);
        let line = format!(
            "The {name} check did not run on {REPO}: {why}. It covers 2 rules: {} and {}.",
            rules[0], rules[1]
        );
        let lines: Vec<&String> = got.pdf.iter().filter(|l| l.contains(name)).collect();
        if lines != vec![&line] || got.pdf.len() != 1 {
            wrong.push(format!("PDF: {:?}\n  want {line:?}", got.pdf));
        }
        let reason = format!("The {name} check did not run: {why}.");
        if got.json != reason {
            wrong.push(format!("json: {:?}\n  want {reason:?}", got.json));
        }
        let sheet: Vec<String> = got.not_checked.iter().flatten().cloned().collect();
        if !sheet.contains(&reason) {
            wrong.push(format!("Not checked lacks {reason:?}"));
        }
        for word in NOT_FOR_A_CLIENT {
            for text in got.pdf.iter().chain(&sheet).chain([&got.json]) {
                if text.contains(word) {
                    wrong.push(format!("{word:?} in {text:?}"));
                }
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} problems:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// Semgrep is a second check for four rules our own code checks as well. When it did not run, its
/// line names those too: they read as clean on the strength of one check, and the client has to
/// know that the other one is missing.
#[tokio::test]
async fn a_tool_that_did_not_run_names_the_rules_another_check_covered_too() {
    use crate::scan_ledger::RuleTier;
    const BOTH: [&str; 4] = [
        "SEC-NO-DISABLED-TLS-1",
        "SEC-NO-HARDCODED-SECRETS-1",
        "SEC-NO-RAW-SQL-CONCAT-1",
        "SEC-NO-UNSAFE-DESERIALIZATION-1",
    ];
    let corpus = library().await;
    let alone = [
        "SEC-NO-COMMAND-INJECTION-1".to_string(),
        "SEC-NO-SENSITIVE-DATA-IN-LOGS-1".to_string(),
    ];
    let raw = "Could not preview 6 rule(s) with semgrep: semgrep disabled via \
               CAMERATA_DISABLE_SEMGREP (test isolation). It enforces once wired into CI.";
    let mut report = run_with("semgrep", raw, &alone, &corpus);
    for rule in BOTH {
        report
            .ledger
            .record_rule(REPO, rule, RuleTier::Deterministic, true, None, 3, 0);
    }
    // Neither a rule of another repo nor one of our own that Semgrep has no check for belongs here.
    report.ledger.record_rule(
        REPO,
        "SEC-NO-PRIVATE-KEY-1",
        RuleTier::Deterministic,
        true,
        None,
        3,
        0,
    );
    let got = read(report, &corpus, &alone[0]);
    let line = format!(
        "The Semgrep check did not run on {REPO}: it was turned off for this inspection. It \
         covers 6 rules: SEC-NO-COMMAND-INJECTION-1, SEC-NO-DISABLED-TLS-1, \
         SEC-NO-HARDCODED-SECRETS-1, SEC-NO-RAW-SQL-CONCAT-1, SEC-NO-SENSITIVE-DATA-IN-LOGS-1 \
         and SEC-NO-UNSAFE-DESERIALIZATION-1. Another automatic check ran for \
         SEC-NO-DISABLED-TLS-1, SEC-NO-HARDCODED-SECRETS-1, SEC-NO-RAW-SQL-CONCAT-1 and \
         SEC-NO-UNSAFE-DESERIALIZATION-1: what only Semgrep would have found there is not in \
         this report."
    );
    assert_eq!(got.pdf, vec![line.clone()]);
    let sheet: Vec<String> = got.not_checked.iter().flatten().cloned().collect();
    assert!(sheet.contains(&line), "Not checked: {sheet:#?}");
}

#[tokio::test]
async fn a_tool_that_was_never_started_says_so_plainly() {
    let corpus = library().await;
    let rules = rules_of("semgrep", &corpus);
    let got = read(run_with("semgrep", "", &rules, &corpus), &corpus, &rules[0]);
    assert_eq!(
        got.json,
        "The Semgrep check did not run: it was not started for this repo."
    );
    assert_eq!(got.pdf.len(), 1, "{:?}", got.pdf);
}

/// A rule checked in one repository and not in another keeps both facts, in plain words.
#[tokio::test]
async fn a_rule_that_ran_in_one_repo_only_names_the_other_plainly() {
    let corpus = library().await;
    let rules = rules_of("clippy", &corpus);
    let mut report = run_with("clippy", &reasons()[0].1, &rules[..1], &corpus);
    report.repos.push("acme/web".to_string());
    report.ledger.record_rule(
        "acme/web",
        &rules[0],
        RuleTier::ExternalTool,
        true,
        None,
        3,
        0,
    );
    let got = read(report, &corpus, &rules[0]);
    assert_eq!(
        got.json,
        "checked on acme/web only; not run for acme/core: the Clippy check did not run: the repo \
         has no Cargo.toml at its root, so there was nothing to build."
    );
}

/// The heading over the lines is true of a check that ran in part, too.
#[test]
fn the_heading_does_not_say_that_nothing_ran() {
    let template = include_str!("../../templates/audit_report.typ");
    assert!(!template.contains("Not run this inspection"));
    assert_eq!(
        template
            .matches("Not checked in full in this inspection")
            .count(),
        1,
        "the lines of the tools stand once, at the back"
    );
}

/// A new reason in the tool code must be added to [`reasons`]: this counts where they are made.
#[test]
fn the_list_of_reasons_is_the_list_in_the_tool_code() {
    let code = include_str!("../scan_tools/invoke.rs");
    assert_eq!(
        (
            code.matches("tool_not_run(").count(),
            code.matches("anyhow::anyhow!(").count(),
        ),
        (REASONS_NOT_RUN, REASONS_FAILED),
        "a reason was added or removed in scan_tools/invoke.rs: keep `reasons` in step"
    );
}
/// The definition of `tool_not_run` is one of the ten.
const REASONS_NOT_RUN: usize = 10;
const REASONS_FAILED: usize = 4;
