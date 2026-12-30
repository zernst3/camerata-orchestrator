//! What Semgrep leaves out by itself, from the client's folder to the package: a fault in a file of
//! that kind is found, or the file is named and no rule of its checks is called clean.
//!
//! Synthetic code only.

use std::collections::BTreeMap;
use std::path::Path;

use super::client_reading_tests::sheet;
use super::fix_heading_tests::{built, library};
use super::tests::scan_report;
use super::*;
use crate::onboard::{ScanReport, SelectedRule};
use crate::pinned_tools::fixtures::FakeTools;
use crate::scan_ledger::{CellState, RuleTier};
use crate::xlsx_export::vocabulary as v;

const RULE: &str = "SEC-NO-COMMAND-INJECTION-1";
const OTHER: &str = "SEC-NO-OPEN-REDIRECT-1";
const REPO: &str = "acme/web";
const FAULT: &str =
    "import cp from 'node:child_process';\nexport const run = (name) => cp.exec(name);\n";

fn write(dir: &Path, name: &str, text: &str) {
    let path = dir.join(name);
    std::fs::create_dir_all(path.parent().expect("a folder")).expect("folder");
    std::fs::write(path, text).expect("write");
}

/// Every file and folder of `dir` with its content, its size and when it was changed.
fn everything_in(dir: &Path) -> BTreeMap<String, (Vec<u8>, std::time::SystemTime)> {
    let mut all = BTreeMap::new();
    let mut folders = vec![dir.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).expect("reads").flatten() {
            let path = entry.path();
            let of_it = entry.metadata().expect("metadata");
            let content = if of_it.is_dir() {
                folders.push(path.clone());
                Vec::new()
            } else {
                std::fs::read(&path).expect("reads")
            };
            let changed = of_it.modified().expect("a time");
            all.insert(path.to_string_lossy().into_owned(), (content, changed));
        }
    }
    all
}

/// The preview pass of an inspection of the folder `root` for the two rules.
async fn inspected(corpus: &camerata_rules::RuleSet, root: &Path, tools: &FakeTools) -> ScanReport {
    let mut report = scan_report();
    report.findings.clear();
    report.repos = vec![REPO.to_string()];
    report.provenance.audited_rule_ids = vec![RULE.to_string(), OTHER.to_string()];
    report.provenance.audited_refs[0].repo = REPO.to_string();
    let mut selected = Vec::new();
    for rule in [RULE, OTHER] {
        // What the audit writes before the tools run (`onboard::audit_repos`).
        report
            .ledger
            .record_rule(REPO, rule, RuleTier::ExternalTool, true, None, 1, 0);
        selected.push(SelectedRule {
            id: rule.to_string(),
            directive: "no value from outside".to_string(),
            repos: Vec::new(),
        });
    }
    preview(&mut report, &selected, corpus, root, tools).await;
    crate::rule_fit::judge_every_id_no_fit(&mut report);
    report
}

async fn preview(
    report: &mut ScanReport,
    selected: &[SelectedRule],
    corpus: &camerata_rules::RuleSet,
    root: &Path,
    tools: &FakeTools,
) {
    crate::merge_scan_preview(
        report,
        &[(REPO.to_string(), root.to_path_buf())],
        selected,
        Some(corpus),
        None,
        crate::client_lock::ClientTooling::INTERNAL,
        &crate::onboard::scope::ScanScope::none(),
        &tools.env,
    )
    .await
    .expect("no provisioning stop");
}

fn unfinished(report: &ScanReport) -> Vec<&str> {
    report
        .coverage_notes
        .iter()
        .filter(|n| n.tool == crate::scan_tools::UNFINISHED_CHECK_NOTE_TOOL)
        .map(|n| n.message.as_str())
        .collect()
}

/// The files with a row of `rule`'s check.
fn found_in(report: &ScanReport, check: &str) -> Vec<String> {
    let mut found: Vec<String> = report
        .findings
        .iter()
        .filter(|f| f.rule_id == check || f.also_matches.iter().any(|a| a == check))
        .map(|f| f.path.clone())
        .collect();
    found.sort();
    found.dedup();
    found
}

/// The whole pass with the real Semgrep, over a repository whose own ignore files name everything.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn live_semgrep_leaves_nothing_out_without_a_word() {
    let test = "live_semgrep_leaves_nothing_out_without_a_word";
    let Some(semgrep) = crate::scan_tools::live_semgrep::program(test) else {
        return;
    };
    let corpus = library().await;
    let client = tempfile::tempdir().expect("tempdir");
    let root = client.path();
    let read = [
        "_build/run.js",
        "src/between.js",
        "src/run.js",
        "test/run.js",
        "tests/run.js",
        "testsuite/run.js",
    ];
    for name in read {
        write(root, name, FAULT);
    }
    // Over Semgrep's size limit and under ours. One comment and not 60,000 of them: those alone take
    // Semgrep 7 seconds to parse, and more than the 30 that a check has on a busy machine.
    let padding = format!("/*{}*/\n", "one more word\n".repeat(73_000));
    write(root, "src/between.js", &format!("{FAULT}{padding}"));
    // The client's own ignore files decide nothing.
    write(root, ".semgrepignore", "*\n");
    write(root, "tests/.semgrepignore", "*\n");
    // Outside code and build output stay out on purpose.
    write(root, "vendor/lib/run.js", FAULT);
    write(root, "node_modules/lib/run.js", FAULT);
    write(root, "static/lib.min.js", FAULT);
    // Semgrep opens no file of these kinds, and the inspection says that it reads them.
    write(root, "src/run.mts", FAULT);
    write(root, "web/App.vue", "<script>\nconst a = 1;\n</script>\n");

    let before = everything_in(root);
    let tools = FakeTools::with_semgrep_program(&semgrep);
    let report = inspected(&corpus, root, &tools).await;
    assert!(
        everything_in(root) == before,
        "something in the inspected folder changed"
    );

    let check = "camerata.security.taint-command-injection-js";
    assert_eq!(
        found_in(&report, check),
        read,
        "{:#?} {:#?}",
        report.findings,
        report.coverage_notes
    );
    let notes = unfinished(&report);
    assert_eq!(notes.len(), 1, "{notes:#?}");
    assert!(notes[0].contains(" did not look at src/run.mts, web/App.vue. "));
    for out in ["vendor", "node_modules", "lib.min.js", ".semgrepignore"] {
        assert!(!notes[0].contains(out), "{out}: {}", notes[0]);
    }
    // The rule with no row at all is not clean either: nobody looked at the two files.
    assert_eq!(
        report.ledger.cell_state(OTHER, REPO, true),
        CellState::NotReviewed {
            reason: "the Semgrep check taint-open-redirect-js did not look at src/run.mts, \
                     web/App.vue"
                .to_string()
        }
    );
}

/// The whole pass with the real Semgrep and a file that it is not done with in more than 25 minutes:
/// 60,000 calls in one chain.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn live_semgrep_is_ended_when_one_file_takes_too_long() {
    let test = "live_semgrep_is_ended_when_one_file_takes_too_long";
    let Some(semgrep) = crate::scan_tools::live_semgrep::program(test) else {
        return;
    };
    let corpus = library().await;
    let client = tempfile::tempdir().expect("tempdir");
    write(client.path(), "src/run.js", FAULT);
    let chain = ".then(go)".repeat(60_000);
    write(
        client.path(),
        "src/chain.js",
        &format!("{FAULT}x{chain};\n"),
    );
    let mut tools = FakeTools::with_semgrep_program(&semgrep);
    tools.env.semgrep_time = Some(std::time::Duration::from_secs(20));
    let report = inspected(&corpus, client.path(), &tools).await;
    let check = "camerata.security.taint-command-injection-js";
    assert_eq!(found_in(&report, check), ["src/run.js"]);
    let notes = unfinished(&report);
    assert_eq!(notes.len(), 1, "{notes:#?}");
    assert!(notes[0].contains(" ran out of time and did not look at src/chain.js. "));
}

/// What the client's package says of a file that Semgrep did not open.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_file_that_semgrep_did_not_open_leaves_its_rules_clean_nowhere() {
    let corpus = library().await;
    let client = tempfile::tempdir().expect("tempdir");
    write(client.path(), "src/run.js", "export const a = 1;\n");
    write(client.path(), "src/run.mts", "export const a = 1;\n");
    let tools = FakeTools::with_semgrep_record("run.mts", "[]");
    let report = inspected(&corpus, client.path(), &tools).await;
    is_clean_nowhere(report, &corpus, "did not look at src/run.mts");
}

/// A client's name for a file that looks like a word of ours is no reason to refuse the package.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_file_with_an_odd_name_that_was_not_checked_does_not_hold_the_package() {
    let corpus = library().await;
    let client = tempfile::tempdir().expect("tempdir");
    let odd = ["homework (problem 3) solution/a.vue", "non_github/a.vue"];
    for name in odd {
        write(client.path(), name, "<script>\nconst a = 1;\n</script>\n");
    }
    let tools = FakeTools::with_semgrep_record("*.vue", "[]");
    let report = inspected(&corpus, client.path(), &tools).await;
    is_clean_nowhere(report, &corpus, &odd.join(", "));

    let given_up = odd.map(|name| {
        format!(
            r#"{{"message":"at {name}:1:0 [rules: 2, first: a.camerata.security.taint-command-injection-js]","location":{{"path":"{name}"}}}}"#
        )
    });
    let tools = FakeTools::with_semgrep_record("none", &format!("[{}]", given_up.join(",")));
    let report = inspected(&corpus, client.path(), &tools).await;
    is_clean_nowhere(report, &corpus, &odd.join(", "));
}

/// The same for a check that gave up on a function, sure for the one that Semgrep names and open for
/// the others.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_function_that_was_not_followed_leaves_its_rules_clean_nowhere() {
    let corpus = library().await;
    let client = tempfile::tempdir().expect("tempdir");
    write(client.path(), "src/run.js", "export const a = 1;\n");
    let given_up = r#"[{"message":"Fixpoint timeout while performing taint analysis at src/run.js:1:0 [rules: 2, first: a.camerata.security.taint-command-injection-js]","location":{"path":"src/run.js"}}]"#;
    let tools = FakeTools::with_semgrep_record("none", given_up);
    let report = inspected(&corpus, client.path(), &tools).await;
    let why = report.ledger.rule(RULE).unwrap().unfinished_check.clone();
    assert_eq!(
        why.as_deref(),
        Some(
            "the Semgrep check taint-command-injection-js did not finish on every function in \
             src/run.js"
        )
    );
    let why = report.ledger.rule(OTHER).unwrap().unfinished_check.clone();
    assert_eq!(
        why.as_deref(),
        Some(
            "the Semgrep check taint-open-redirect-js may not have finished on every function in \
             src/run.js"
        )
    );
    is_clean_nowhere(report, &corpus, "finish");
}

/// The same for a file that Semgrep opened and could read nothing of. It is told once.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_file_that_could_not_be_read_at_all_leaves_its_rules_clean_nowhere() {
    let corpus = library().await;
    let client = tempfile::tempdir().expect("tempdir");
    write(client.path(), "src/run.js", "export const a = 1;\n");
    let errors = r#"[{"type":"Syntax error","path":"src/run.js"}]"#;
    let tools = FakeTools::with_semgrep_errors(errors);
    let report = inspected(&corpus, client.path(), &tools).await;
    assert_eq!(unfinished(&report).len(), 1);
    is_clean_nowhere(report, &corpus, "could read nothing of src/run.js");
}

/// A file that Semgrep is never done with: the run is ended, the rest is checked without the large
/// files, and those are named.
#[cfg(unix)]
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_file_that_takes_too_long_leaves_its_rules_clean_nowhere() {
    let corpus = library().await;
    let client = tempfile::tempdir().expect("tempdir");
    write(client.path(), "src/run.js", "export const a = 1;\n");
    let large = "// one more line\n".repeat(5_000);
    write(client.path(), "src/large.js", &large);
    let tools = with_time(
        FakeTools::with_semgrep_never_done("*\"--max-target-bytes 1048576\"*"),
        20,
    );
    let report = inspected(&corpus, client.path(), &tools).await;
    is_clean_nowhere(
        report,
        &corpus,
        "ran out of time and did not look at src/large.js",
    );
}

/// Each file that was left out stands in the machine-readable file, also those that the notes only
/// count, and none of their names is taken for a word of ours.
#[cfg(unix)]
#[tokio::test]
#[serial_test::serial(process_env)]
async fn every_file_that_takes_too_long_is_in_the_machine_readable_file() {
    let corpus = library().await;
    let client = tempfile::tempdir().expect("tempdir");
    let mut names: Vec<String> = (10..20).map(|n| format!("app/{n}.js")).collect();
    names.push("homework (problem 3) solution/a.js".to_string());
    names.push("non_github/a.js".to_string());
    let large = "// one more line\n".repeat(5_000);
    for name in &names {
        write(client.path(), name, &large);
    }
    let tools = with_time(
        FakeTools::with_semgrep_never_done("*\"--max-target-bytes 1048576\"*"),
        20,
    );
    let report = inspected(&corpus, client.path(), &tools).await;
    let notes = unfinished(&report).concat();
    assert!(notes.contains("app/19.js and 2 more. "), "{notes}");
    assert!(!notes.contains("non_github"), "{notes}");
    let (package, _) = built(report, Some(&corpus));
    let released = release(package).expect("the package can be released");
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(released.bytes)).expect("a ZIP");
    let json = zip.by_name("json/inspection.json").expect("it is there");
    let whole: serde_json::Value = serde_json::from_reader(json).expect("JSON");
    let expected: Vec<_> = names
        .iter()
        .map(|path| serde_json::json!({ "repo": REPO, "path": path }))
        .collect();
    assert_eq!(
        whole["files_left_out_for_time"],
        serde_json::json!(expected)
    );
}

/// When the rest is not done in its time either, Semgrep did not finish: no rule of it is clean, and
/// the package is held like that of every tool that failed.
#[cfg(unix)]
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_semgrep_that_is_never_done_is_a_tool_that_failed() {
    let corpus = library().await;
    let client = tempfile::tempdir().expect("tempdir");
    write(client.path(), "src/run.js", "export const a = 1;\n");
    let tools = with_time(
        FakeTools::with_semgrep_never_done("*\"--max-target-bytes\"*"),
        1,
    );
    let report = inspected(&corpus, client.path(), &tools).await;
    let note = report
        .coverage_notes
        .iter()
        .find(|n| n.tool == "semgrep")
        .expect("a note on the tool");
    assert!(note.tool_failed, "{note:?}");
    assert!(note.message.contains("was not done after 1 seconds"));
    for rule in [RULE, OTHER] {
        let entry = report.ledger.rule(rule).expect("the rule was selected");
        assert!(!entry.ran && !entry.verified_clean(), "{rule}");
    }
    let (package, _) = built(report, Some(&corpus));
    assert!(release(package).is_err(), "a failed tool holds the package");
}

#[cfg(unix)]
fn with_time(mut tools: FakeTools, seconds: u64) -> FakeTools {
    tools.env.semgrep_time = Some(std::time::Duration::from_secs(seconds));
    tools
}

/// A rule with several checks names the files once.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_rule_with_several_checks_names_the_files_once() {
    let corpus = library().await;
    let client = tempfile::tempdir().expect("tempdir");
    write(client.path(), "src/run.mts", "export const a = 1;\n");
    let tools = FakeTools::with_semgrep_record("*.mts", "[]");
    let mut report = scan_report();
    report.findings.clear();
    report.repos = vec![REPO.to_string()];
    let rule = "SEC-NO-SENSITIVE-DATA-IN-LOGS-1";
    report
        .ledger
        .record_rule(REPO, rule, RuleTier::ExternalTool, true, None, 1, 0);
    let selected = [SelectedRule {
        id: rule.to_string(),
        directive: "no secret in a log".to_string(),
        repos: Vec::new(),
    }];
    preview(&mut report, &selected, &corpus, client.path(), &tools).await;
    let entry = report.ledger.rule(rule).expect("the rule was selected");
    assert_eq!(
        entry.unfinished_check.as_deref(),
        Some(
            "the Semgrep checks taint-log-pii-js, taint-log-secret-js did not look at src/run.mts"
        )
    );
}

/// A run in which every file was read to the end has no such note, and its rules are clean.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_run_that_read_everything_is_clean() {
    let corpus = library().await;
    let client = tempfile::tempdir().expect("tempdir");
    write(client.path(), "src/run.js", "export const a = 1;\n");
    let report = inspected(&corpus, client.path(), &FakeTools::new()).await;
    assert_eq!(unfinished(&report), Vec::<&str>::new());
    assert!(report.ledger.rule(RULE).unwrap().verified_clean());
}

fn is_clean_nowhere(report: ScanReport, corpus: &camerata_rules::RuleSet, why: &str) {
    for rule in [RULE, OTHER] {
        let entry = report.ledger.rule(rule).expect("the rule was selected");
        assert!(entry.ran && !entry.verified_clean(), "{rule}");
        assert_eq!(entry.partial_reason, None, "it is no failed part");
    }
    let notes: Vec<String> = unfinished(&report).iter().map(|n| n.to_string()).collect();
    let (package, _) = built(report, Some(corpus));
    let json = &package.report_json;
    assert_eq!(json.whats_healthy.rules.len(), 0);
    assert_eq!(json.counts.other.rules_with_gap, 2);
    let told = json.executive_summary.failed_passes.join("\n");
    for note in &notes {
        assert!(told.contains(note), "{note}: {told}");
    }
    let not_checked = sheet(&package, v::NOT_CHECKED);
    for rule in [RULE, OTHER] {
        let row = not_checked
            .iter()
            .find(|r| r[v::H_RULE_ID] == rule)
            .unwrap_or_else(|| panic!("{rule} is not on the sheet"));
        assert_eq!(row[v::H_GAP], v::GAP_RULE_PART_OF_FILES);
        assert!(row[v::H_WHY].contains(why), "{}", row[v::H_WHY]);
    }
    release(package).expect("the package can be released");
}
