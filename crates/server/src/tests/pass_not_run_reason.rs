//! #999 (owner ruling: yes): the Not reviewed text of a rule with no finding left says why its
//! pass did not run.
//!
//! #937 wrote "Not reviewed: <pass> did not run." for a rule whose tool did not run and that has
//! no finding left under its id in the final rows. The run ledger now saves the reason the pass did
//! not run, as the engine's own plain reason (a setting turned it off, its tool failed, its tool
//! could not run, it was not started, the inspection stopped first), never the
//! tool's own words, a path or a value, because the text reaches the client package. The text then
//! reads "Not reviewed: <pass> did not run because <reason>.". The field is additive: a ledger
//! saved before it loads, and its text stays "Not reviewed: <pass> did not run.".
//!
//! The mirror case: a rule with no finding at the preview pass that later gets a rule fit row
//! under it moves to the #911 text, as a rule with findings at the preview pass does.

use std::collections::HashMap;

use camerata_api_types::not_checked::not_reviewed_with_findings_from_other_checks;

use crate::scan_ledger::RuleTier;

const REPO: &str = "acme/app";
/// A Semgrep-backed rule, so its pass is the commodity taint pass.
const RULE: &str = "SEC-NO-RAW-SQL-CONCAT-1";
const PASS: &str = "commodity taint pass";

fn finding(line: usize) -> crate::onboard::Finding {
    crate::onboard::Finding {
        repo: REPO.to_string(),
        path: format!("app{line}.py"),
        line,
        rule_id: RULE.to_string(),
        severity: "high".to_string(),
        snippet: "q = \"SELECT * FROM t WHERE id = \" + id".to_string(),
        detail: "A query built by concatenation.".to_string(),
        ..crate::onboard::Finding::default()
    }
}

/// A rule fit row: a finder row rule fit filed under the rule.
fn rule_fit_row() -> crate::onboard::Finding {
    let mut row = finding(40);
    row.rule_id = "AI-SQL-BUILT-BY-HAND".to_string();
    row.captures.insert(
        crate::rule_fit::RULE_FIT_CAPTURE.to_string(),
        RULE.to_string(),
    );
    row
}

/// How the pass did not run, as the preview pass meets it.
#[derive(Clone, Copy, Debug)]
enum Cause {
    /// The tool was never started for the repository.
    NotStarted,
    /// A note for the tool that the client-tooling setting withheld it.
    SettingOff,
    /// A note for the tool that it was started and failed, in the tool's own words.
    Failed,
    /// A note for the tool that it could not run on the repository, in the tool's own words.
    CouldNotRun,
}

/// The tool's own words a note carries: a path of the operator's machine and a value, which must
/// never reach the client text.
const TOOL_WORDS: &str =
    "semgrep exited 2: cannot open /Users/auditor/scan-tmp/acme-app/rules.yml (errno 13)";

fn note(cause: Cause) -> Option<crate::onboard::CoverageNote> {
    let (message, tool_failed) = match cause {
        Cause::NotStarted => return None,
        Cause::SettingOff => (
            crate::scan_tools::client_tooling_skipped_message("semgrep", 1),
            false,
        ),
        Cause::Failed => (TOOL_WORDS.to_string(), true),
        Cause::CouldNotRun => (TOOL_WORDS.to_string(), false),
    };
    Some(crate::onboard::CoverageNote {
        tool: "semgrep".to_string(),
        message,
        repo: Some(REPO.to_string()),
        tool_failed,
    })
}

/// The tool rule recorded as "ran, 0 findings" before the preview pass, with `findings` rows under
/// its id from another check, reconciled with the tool not run for `cause`.
fn at_the_preview_pass(findings: usize, cause: Cause) -> crate::onboard::ScanReport {
    at_the_preview_pass_after(findings, cause, |_| {})
}

/// [`at_the_preview_pass`], with `before` done to the report before the reconciliation (an
/// outage stop recorded, for one).
fn at_the_preview_pass_after(
    findings: usize,
    cause: Cause,
    before: impl FnOnce(&mut crate::onboard::ScanReport),
) -> crate::onboard::ScanReport {
    let mut report = crate::onboard::ScanReport::gated(&[REPO.to_string()]);
    report
        .ledger
        .record_rule(REPO, RULE, RuleTier::ExternalTool, true, None, 3, 0);
    for line in 1..=findings {
        report.findings.push(finding(line));
    }
    report.coverage_notes.extend(note(cause));
    before(&mut report);
    let nothing_invoked: std::collections::HashSet<&str> = std::collections::HashSet::new();
    crate::reconcile_external_tool_ledger(&mut report, &nothing_invoked, None);
    report
}

/// What the client reads about the rule: the Not checked list entry of the sealed report (the
/// app's list), the PDF's "Not checked in full in this inspection" lines naming it, `rules_not_run` of the PDF
/// data (which `json/inspection.json` carries) and the workbook's text.
struct Surfaces {
    not_checked: String,
    pdf_lines: Vec<String>,
    json_not_run: String,
    workbook: String,
}

fn surfaces(report: crate::onboard::ScanReport) -> Surfaces {
    let sealed = report.seal();
    let reviewed = crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new());
    let opts = crate::report_export::ReportOptions::default();
    let json = crate::report_export::build_report_json(&reviewed, None, &opts);
    let bytes = crate::xlsx_export::build_workbook(&reviewed, None, &opts).expect("the workbook");
    let mut archive =
        zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("a workbook is a zip");
    let mut workbook = String::new();
    std::io::Read::read_to_string(
        &mut archive
            .by_name("xl/sharedStrings.xml")
            .expect("shared strings"),
        &mut workbook,
    )
    .expect("text");
    Surfaces {
        not_checked: not_checked(&sealed),
        pdf_lines: json
            .methodology
            .failed_passes
            .iter()
            .filter(|l| l.contains(RULE))
            .cloned()
            .collect(),
        json_not_run: json
            .rules_not_run
            .iter()
            .find(|r| r.rule_id == RULE)
            .map(|r| r.reason.clone())
            .unwrap_or_else(|| panic!("{RULE} in rules_not_run: {:?}", json.rules_not_run)),
        workbook,
    }
}

fn not_checked(report: &crate::onboard::ScanReport) -> String {
    report
        .ledger
        .excluded_rules()
        .iter()
        .find(|(id, _)| *id == RULE)
        .map(|(_, reason)| reason.to_string())
        .unwrap_or_else(|| {
            panic!(
                "{RULE} is not checked: {:?}",
                report.ledger.excluded_rules()
            )
        })
}

/// The row text as the client reads it (#1726): the tool's name in place of its pass's.
fn client(text: &str) -> String {
    text.replace(PASS, "the Semgrep check")
}

fn assert_every_surface_reads(s: &Surfaces, text: &str, case: &str) {
    assert_eq!(s.not_checked, text, "{case}: the Not checked list");
    assert_eq!(
        s.pdf_lines,
        vec![format!(
            "The Semgrep check on {REPO}, {RULE}: {}",
            client(text)
        )],
        "{case}: the PDF"
    );
    assert_eq!(s.json_not_run, client(text), "{case}: json/inspection.json");
    assert!(
        s.workbook.contains(&format!(">{}<", client(text))),
        "{case}: the workbook carries {text:?}"
    );
    for leak in ["/Users/auditor", "errno", "semgrep exited"] {
        for (surface, said) in [
            ("Not checked", s.not_checked.as_str()),
            ("json", s.json_not_run.as_str()),
            ("workbook", s.workbook.as_str()),
        ] {
            assert!(!said.contains(leak), "{case}: {surface} says {leak:?}");
        }
        assert!(
            s.pdf_lines.iter().all(|l| !l.contains(leak)),
            "{case}: the PDF says {leak:?}"
        );
    }
}

/// Red first: a rule with a finding at the preview pass and none left in the final rows says why
/// its pass did not run, in the engine's own plain words, on every surface.
#[test]
fn a_rule_with_no_finding_left_says_why_its_pass_did_not_run() {
    for (cause, because) in [
        (Cause::NotStarted, "its tool was not started"),
        (Cause::SettingOff, "a setting turned it off"),
        (Cause::Failed, "its tool failed"),
        (Cause::CouldNotRun, "its tool could not run"),
    ] {
        let mut report = at_the_preview_pass(1, cause);
        report.findings.clear();
        let text = format!("Not reviewed: {PASS} did not run because {because}.");
        assert_every_surface_reads(&surfaces(report), &text, &format!("{cause:?}"));
    }
}

/// The checks that sort a not run reason read the new text as a tool that did not run.
#[test]
fn the_integrity_gate_reads_the_reason_text_as_a_tool_that_did_not_run() {
    let text = format!("Not reviewed: {PASS} did not run because its tool failed.");
    assert_eq!(
        crate::integrity_gate::SkipClass::classify(Some(&text)),
        crate::integrity_gate::SkipClass::ToolFailed,
        "{text}"
    );
    assert!(camerata_api_types::not_checked::is_not_reviewed_row(&text));
    assert!(!crate::scan_ledger::is_out_of_scope_skip(Some(&text)));
}

/// Every key named `key` taken out of `value`, at any depth.
fn without_key(value: &mut serde_json::Value, key: &str) {
    match value {
        serde_json::Value::Object(map) => {
            map.remove(key);
            for item in map.values_mut() {
                without_key(item, key);
            }
        }
        serde_json::Value::Array(items) => {
            for item in items {
                without_key(item, key);
            }
        }
        _ => {}
    }
}

/// A ledger saved before the reason was saved still loads, and its text stays as today: "Not
/// reviewed: <pass> did not run.". A ledger saved now carries the reason.
#[test]
fn an_older_ledger_loads_and_keeps_the_text_without_a_reason() {
    let report = at_the_preview_pass(1, Cause::Failed);
    let mut saved = serde_json::to_value(&report).expect("the report serializes");
    assert!(
        saved.to_string().contains("\"pass_not_run\""),
        "a ledger saved now carries the reason"
    );
    without_key(&mut saved, "pass_not_run");
    let mut older: crate::onboard::ScanReport =
        serde_json::from_value(saved).expect("an older ledger still loads");
    older.findings.clear();
    assert_every_surface_reads(
        &surfaces(older),
        &format!("Not reviewed: {PASS} did not run."),
        "an older ledger",
    );
}

/// Red first, the mirror case: a rule with no finding at the preview pass that later gets a rule
/// fit row under it moves to the #911 text, on every surface.
#[test]
fn a_rule_with_no_finding_at_the_preview_pass_that_gets_a_rule_fit_row_moves_to_the_911_text() {
    for cause in [
        Cause::NotStarted,
        Cause::SettingOff,
        Cause::Failed,
        Cause::CouldNotRun,
    ] {
        let mut report = at_the_preview_pass(0, cause);
        assert!(
            !camerata_api_types::not_checked::is_not_reviewed_row(&not_checked(&report)),
            "{cause:?}: at the preview pass the row keeps its not run reason"
        );
        report.findings.push(rule_fit_row());
        assert_every_surface_reads(
            &surfaces(report),
            &not_reviewed_with_findings_from_other_checks(PASS, 1),
            &format!("{cause:?}"),
        );
    }
}

/// The mirror case on the report both app engine paths save: the Not checked list and the
/// Incomplete banner read the #911 text, once.
#[test]
fn the_mirror_case_reads_the_911_text_in_the_report_the_app_saves() {
    let mut report = at_the_preview_pass(0, Cause::NotStarted);
    report.findings.push(rule_fit_row());
    report.settle_for_the_app(None, &[]);
    let text = not_reviewed_with_findings_from_other_checks(PASS, 1);
    assert_eq!(not_checked(&report), text);
    let disclosures: Vec<&str> = report
        .failed_passes
        .iter()
        .filter(|f| f.reason.starts_with(RULE))
        .map(|f| f.reason.as_str())
        .collect();
    assert_eq!(disclosures, vec![format!("{RULE}: {text}")]);
}

/// A rule with no finding at the preview pass and none later keeps the row it has today.
#[test]
fn a_rule_with_no_finding_at_any_point_keeps_its_row() {
    let before = not_checked(&at_the_preview_pass(0, Cause::NotStarted));
    let s = surfaces(at_the_preview_pass(0, Cause::NotStarted));
    assert_eq!(s.not_checked, before);
    assert!(
        !camerata_api_types::not_checked::is_not_reviewed_row(&before),
        "{before}"
    );
}

/// PR 1029 round 1, must-fix 3: the outage trigger of "the inspection stopped before it ran". An
/// attempt an outage stopped reconciles the tool rows with nothing attempted (as
/// `merge_scan_preview` does after the stop); the rule's pass did not run because the inspection
/// stopped, not because its tool was never started.
#[test]
fn an_outage_stop_says_the_inspection_stopped_before_the_pass_ran() {
    let mut report = at_the_preview_pass_after(1, Cause::NotStarted, |report| {
        report
            .ledger
            .record_outage(crate::run_health::OutageRecord {
                trigger: crate::run_health::OutageTrigger {
                    class: crate::cost_cap::FailureClass::Transport,
                    detail: "3 model calls in a row could not reach the provider".to_string(),
                    at: "2026-12-11T10:00:00Z".to_string(),
                },
                not_run_passes: Vec::new(),
                not_run_stages: Vec::new(),
                repos_not_finished: Vec::new(),
            });
    });
    report.findings.clear();
    assert_every_surface_reads(
        &surfaces(report),
        &format!("Not reviewed: {PASS} did not run because the inspection stopped before it ran."),
        "an outage stop",
    );
}

/// PR 1029 round 1, must-fix 3: a saved reason survives a save and a load. The report is
/// written as the run store keeps it, read back untouched, and only then do its findings go;
/// every surface still says why.
#[test]
fn a_saved_reason_survives_a_save_and_a_load() {
    for (cause, because) in [
        (Cause::NotStarted, "its tool was not started"),
        (Cause::SettingOff, "a setting turned it off"),
        (Cause::Failed, "its tool failed"),
        (Cause::CouldNotRun, "its tool could not run"),
    ] {
        let report = at_the_preview_pass(1, cause);
        let saved = serde_json::to_string(&report).expect("the report serializes");
        let mut loaded: crate::onboard::ScanReport =
            serde_json::from_str(&saved).expect("the saved report loads");
        loaded.findings.clear();
        assert_every_surface_reads(
            &surfaces(loaded),
            &format!("Not reviewed: {PASS} did not run because {because}."),
            &format!("{cause:?} after a save and a load"),
        );
    }
}

/// A ruff-backed mechanical rule, for the provisioning stop: the repository is Python, so ruff
/// is the tool the run tries and fails to install.
const RUFF_RULE: &str = "PY-SQL-1";
const RUFF_PASS: &str = "the ruff preview pass";

fn ruff_corpus() -> camerata_rules::RuleSet {
    tool_corpus(RUFF_RULE, "Ruff: S608")
}

/// A corpus of one mechanical rule driven by the tool `linter` names.
fn tool_corpus(rule_id: &str, linter: &str) -> camerata_rules::RuleSet {
    let mut rule = camerata_rules::bare_rule(rule_id, "universal");
    rule.enforcement = camerata_rules::EnforcementKind::Mechanical;
    rule.verification = camerata_rules::Verification::Grounded;
    rule.sources = vec![camerata_rules::RuleSource {
        url: "https://example.com".to_string(),
        title: "src".to_string(),
        linter: Some(linter.to_string()),
        relevance: None,
    }];
    let mut set = camerata_rules::RuleSet::default();
    set.push(rule);
    set
}

/// PR 1029 round 1, must-fix 3: the provisioning stop trigger of "the inspection stopped before
/// it ran". Ruff cannot be installed, so the run stops on the repository; the rule had one finding
/// from another check there, and with none left its row says the inspection stopped first, on
/// every surface.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_provisioning_stop_says_the_inspection_stopped_before_the_pass_ran() {
    let corpus = ruff_corpus();
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(
        dir.path().join("app.py"),
        "import os\nq = \"SELECT * FROM t WHERE id = \" + os.environ[\"ID\"]\n",
    )
    .expect("write");
    let sources = [(REPO.to_string(), dir.path().to_path_buf())];
    let tools = crate::pinned_tools::fixtures::FakeTools::new();
    tools
        .source
        .fail_everything("network unreachable (fixture)");
    let preview_rules = [crate::onboard::SelectedRule {
        id: RUFF_RULE.to_string(),
        directive: "never build SQL by concatenation".to_string(),
        repos: Vec::new(),
    }];
    let mut report = crate::onboard::ScanReport::gated(&[REPO.to_string()]);
    report
        .ledger
        .record_rule(REPO, RUFF_RULE, RuleTier::ExternalTool, true, None, 1, 0);
    let mut from_another_check = finding(1);
    from_another_check.rule_id = RUFF_RULE.to_string();
    report.findings.push(from_another_check);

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
    assert_eq!(stop.repo, REPO);

    report.findings.retain(|f| f.rule_id != RUFF_RULE);
    let text = format!(
        "Not reviewed: {RUFF_PASS} did not run because the inspection stopped before it ran."
    );
    let sealed = report.seal();
    let reviewed = crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new());
    let opts = crate::report_export::ReportOptions::default();
    let json = crate::report_export::build_report_json(&reviewed, None, &opts);
    assert_eq!(
        sealed
            .ledger
            .excluded_rules()
            .iter()
            .find(|(id, _)| *id == RUFF_RULE)
            .map(|(_, reason)| reason.to_string()),
        Some(text.clone()),
        "the Not checked list"
    );
    assert_eq!(
        json.rules_not_run
            .iter()
            .find(|r| r.rule_id == RUFF_RULE)
            .map(|r| r.reason.clone()),
        Some(text.replace(RUFF_PASS, "the Ruff check")),
        "json/inspection.json"
    );
    let text = text.replace(RUFF_PASS, "the Ruff check");
    let lines: Vec<&String> = json
        .methodology
        .failed_passes
        .iter()
        .filter(|l| l.contains(RUFF_RULE))
        .collect();
    assert!(
        !lines.is_empty() && lines.iter().all(|l| l.ends_with(&format!(": {text}"))),
        "the PDF: {:?}",
        json.methodology.failed_passes
    );
    let bytes = crate::xlsx_export::build_workbook(&reviewed, None, &opts).expect("the workbook");
    let mut archive =
        zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("a workbook is a zip");
    let mut workbook = String::new();
    std::io::Read::read_to_string(
        &mut archive
            .by_name("xl/sharedStrings.xml")
            .expect("shared strings"),
        &mut workbook,
    )
    .expect("text");
    assert!(
        workbook.contains(&format!(">{text}<")),
        "the workbook carries {text:?}"
    );
}
