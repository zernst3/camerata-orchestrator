//! #937: the Not reviewed row of a rule whose tool did not run but which has findings from another
//! check (#911) chooses singular or plural from the FINAL rows, on every surface, never from the
//! count the preview pass took.
//!
//! Each case reconciles a report at the preview pass, then changes the rows the way a later stage
//! does (rule fit files a finder row under the rule, the duplicate check merges a row away, a
//! reviewer rules one out), and reads the row where each surface reads it: the sealed report (the
//! app's scan screen shows the report the same step writes again at the end of its engine path:
//! its Incomplete banner and its Not checked list), the PDF data (`methodology.failed_passes` and
//! `rules_not_run`, which `json/inspection.json` carries too) and the workbook's Not checked
//! sheet. The banner itself prints the text as written (`banners_panels_other_check_tests.rs`).

use std::collections::HashMap;

use camerata_api_types::decisions::{Decision, DecisionState, Scope};
use camerata_api_types::not_checked::{
    not_reviewed_with_findings_from_other_checks, not_reviewed_with_no_finding_left_because,
    PassNotRunWhy,
};

use crate::scan_ledger::RuleTier;

const REPO: &str = "acme/app";
/// A Semgrep-backed rule, so its pass is the commodity taint pass.
const RULE: &str = "SEC-NO-RAW-SQL-CONCAT-1";
const PASS: &str = "commodity taint pass";

/// The text the final rows call for: none left, singular or plural. With none left the row says
/// why the pass did not run (#999): in these cases semgrep was never started on the repository.
fn expected(final_findings: usize) -> String {
    if final_findings == 0 {
        not_reviewed_with_no_finding_left_because(PASS, Some(PassNotRunWhy::NotStarted))
    } else {
        not_reviewed_with_findings_from_other_checks(PASS, final_findings)
    }
}

fn finding(repo: &str, line: usize) -> crate::onboard::Finding {
    crate::onboard::Finding {
        repo: repo.to_string(),
        path: format!("app{line}.py"),
        line,
        rule_id: RULE.to_string(),
        severity: "high".to_string(),
        snippet: "q = \"SELECT * FROM t WHERE id = \" + id".to_string(),
        detail: "A query built by concatenation.".to_string(),
        ..crate::onboard::Finding::default()
    }
}

/// `repos`, the tool rule recorded on each as "ran, 0 findings" before the preview pass, with
/// `findings[i]` rows under the rule's id from another check on `repos[i]`, reconciled with the
/// tool invoked on the repos in `invoked` only. This is the report as the preview pass leaves it.
fn at_the_preview_pass(
    repos: &[&str],
    findings: &[usize],
    invoked: &[&str],
) -> crate::onboard::ScanReport {
    let names: Vec<String> = repos.iter().map(|r| r.to_string()).collect();
    let mut report = crate::onboard::ScanReport::gated(&names);
    let mut attempted: HashMap<String, std::collections::HashSet<&'static str>> = HashMap::new();
    for (repo, n) in repos.iter().zip(findings) {
        report
            .ledger
            .record_rule(repo, RULE, RuleTier::ExternalTool, true, None, 3, 0);
        for line in 1..=*n {
            report.findings.push(finding(repo, line));
        }
        let tools = attempted.entry(repo.to_string()).or_default();
        if invoked.contains(repo) {
            tools.insert("semgrep");
        }
    }
    crate::reconcile_external_tool_ledger(&mut report, &attempted, None);
    report
}

/// What every surface says about the rule.
struct Surfaces {
    /// The sealed report's pass disclosures for the rule, as the app's Incomplete banner gets them.
    app_disclosures: Vec<String>,
    /// The sealed report's Not checked list entry, as the app's list gets it.
    app_not_checked: String,
    /// The PDF's "Not checked in full in this inspection" lines naming the rule.
    pdf_lines: Vec<String>,
    /// `rules_not_run` of the PDF data, which `json/inspection.json` carries.
    json_not_run: String,
    /// The workbook's text.
    workbook: String,
}

fn surfaces(
    sealed: &crate::onboard::SealedReport,
    reviewed: &crate::report_export::ReviewedReport,
) -> Surfaces {
    let opts = crate::report_export::ReportOptions::default();
    let json = crate::report_export::build_report_json(reviewed, None, &opts);
    let bytes = crate::xlsx_export::build_workbook(reviewed, None, &opts).expect("the workbook");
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
        app_disclosures: sealed
            .failed_passes
            .iter()
            .filter(|f| f.reason.starts_with(RULE))
            .map(|f| f.reason.clone())
            .collect(),
        app_not_checked: excluded(sealed),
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

fn excluded(report: &crate::onboard::ScanReport) -> String {
    report
        .ledger
        .excluded_rules()
        .iter()
        .find(|(id, _)| *id == RULE)
        .map(|(_, reason)| reason.to_string())
        .unwrap_or_else(|| {
            panic!(
                "{RULE} is listed as not checked: {:?}",
                report.ledger.excluded_rules()
            )
        })
}

/// The row text as the client reads it (#1726): the tool's name in place of its pass's.
fn client(text: &str) -> String {
    text.replace(PASS, "the Semgrep check")
}

/// Every surface of a one-repository report reads `text`, and none reads another form.
fn assert_every_surface_reads(s: &Surfaces, text: &str, case: &str) {
    assert_eq!(
        s.app_disclosures,
        vec![format!("{RULE}: {text}")],
        "{case}: the app's banner"
    );
    assert_eq!(
        s.app_not_checked, text,
        "{case}: the app's Not checked list"
    );
    assert_eq!(
        s.pdf_lines,
        vec![format!(
            "The Semgrep check on {REPO}, {RULE}: {}",
            client(text)
        )],
        "{case}: the PDF"
    );
    assert_eq!(s.json_not_run, client(text), "{case}: json/inspection.json");
    // Whole cells: the text with no finding left is the start of the other two.
    let cell = |t: &str| format!(">{t}<");
    assert!(
        s.workbook.contains(&cell(&client(text))),
        "{case}: the workbook carries {text:?}"
    );
    for other in [0, 1, 2]
        .map(expected)
        .iter()
        .filter(|o| o.as_str() != text)
    {
        assert!(
            !s.workbook.contains(&cell(&client(other))),
            "{case}: the workbook still carries {other:?}"
        );
    }
    assert_eq!(
        crate::integrity_gate::SkipClass::classify(Some(text)),
        crate::integrity_gate::SkipClass::ToolFailed,
        "{case}: still a tool that did not run"
    );
}

fn unreviewed(sealed: &crate::onboard::SealedReport) -> crate::report_export::ReviewedReport {
    crate::report_export::ReviewedReport::unreviewed(sealed, &HashMap::new())
}

/// Red first: a rule whose finding count changes after the preview pass reads correctly, from
/// the final rows, on every surface. The preview pass wrote the text for its own count; the
/// later stage changed it.
#[test]
fn a_rule_whose_finding_count_changes_after_the_preview_pass_reads_from_the_final_rows() {
    for (case, at_preview, later_stage, final_findings) in later_stages() {
        let mut report = at_the_preview_pass(&[REPO], &[at_preview], &[]);
        assert_eq!(
            excluded(&report),
            expected(at_preview),
            "{case}: the preview pass wrote its own count"
        );
        later_stage(&mut report.findings);
        let sealed = report.seal();
        let s = surfaces(&sealed, &unreviewed(&sealed));
        assert_every_surface_reads(&s, &expected(final_findings), case);
    }
}

type Stage = fn(&mut Vec<crate::onboard::Finding>);

/// The stages after the preview pass that change how many findings sit under the rule:
/// (case, findings at the preview pass, the later stage, findings in the final rows).
fn later_stages() -> [(&'static str, usize, Stage, usize); 4] {
    [
        (
            "the duplicate check merges one of two rows away",
            2,
            |rows| {
                rows.pop();
            },
            1,
        ),
        (
            "rule fit files a finder row under the rule",
            1,
            |rows| {
                let mut row = finding(REPO, 40);
                row.rule_id = "AI-SQL-BUILT-BY-HAND".to_string();
                row.captures.insert(
                    crate::rule_fit::RULE_FIT_CAPTURE.to_string(),
                    RULE.to_string(),
                );
                rows.push(row);
            },
            2,
        ),
        (
            "the one row is merged away",
            1,
            |rows| {
                rows.clear();
            },
            0,
        ),
        (
            "two rows are merged into one row that names the rule",
            2,
            |rows| {
                let merged = rows.pop().expect("a second row");
                let head = rows.first_mut().expect("a first row");
                head.also_matches.push(merged.rule_id);
            },
            1,
        ),
    ]
}

/// The EM's round 1 must-fix on PR 955: the app's scan screen reads the report its engine path
/// saves, before any seal. That path (`start_audit_job`, the one app path since #829) ends with
/// [`crate::onboard::ScanReport::settle_for_the_app`], so the report it saves carries the
/// final form: in the rule's `skip_reason` (the Not checked list) and in its pass disclosure (the
/// Incomplete banner).
#[test]
fn the_report_the_app_engine_path_saves_reads_from_the_final_rows() {
    for (case, at_preview, later_stage, final_findings) in later_stages() {
        let mut report = at_the_preview_pass(&[REPO], &[at_preview], &[]);
        later_stage(&mut report.findings);
        report.settle_for_the_app(None, &[]);
        let text = expected(final_findings);
        let skip_reasons: Vec<Option<String>> = report
            .ledger
            .rules()
            .filter(|e| e.rule_id == RULE)
            .map(|e| e.skip_reason.clone())
            .collect();
        assert_eq!(
            skip_reasons,
            vec![Some(text.clone())],
            "{case}: skip_reason"
        );
        assert_eq!(excluded(&report), text, "{case}: the Not checked list");
        let disclosures: Vec<&str> = report
            .failed_passes
            .iter()
            .filter(|f| f.reason.starts_with(RULE))
            .map(|f| f.reason.as_str())
            .collect();
        assert_eq!(
            disclosures,
            vec![format!("{RULE}: {text}")],
            "{case}: the Incomplete banner"
        );
    }
}

/// The app's engine path (`start_audit_job`, the one app path since #829 removed the synchronous
/// route) ends with the one settle function and calls no step of it on its own, so it cannot drop
/// a step.
#[test]
fn the_app_engine_path_ends_with_the_one_settle_function() {
    let lib = include_str!("../lib.rs");
    let calls = lib
        .matches("report.settle_for_the_app(corpus.as_ref(), &sources);")
        .count();
    assert_eq!(
        calls, 1,
        "start_audit_job settles the report it saves, once"
    );
    for step in [
        "settle_tool_causes(&mut report",
        "settle_dependency_scopes(&mut report",
        "settle_dependency_upgrades(&mut report",
        "report.restate_not_reviewed_rows(",
    ] {
        assert!(
            !lib.contains(step),
            "{step} is a step of settle_for_the_app; call that instead"
        );
    }
}

/// The EM's round 1 question on PR 955: a resume builds its report afresh, so no saved line is
/// carried into a run that writes the line again. Were one carried, with the count of an earlier
/// pass, the restate would make it the same as the new line; the banner and the PDF list it once.
#[test]
fn a_carried_line_for_the_same_rule_is_listed_once() {
    let mut report = at_the_preview_pass(&[REPO], &[2], &[]);
    let mut carried = report
        .failed_passes
        .iter()
        .find(|f| f.reason.starts_with(RULE))
        .cloned()
        .expect("the preview pass's line");
    carried.reason = format!("{RULE}: {}", expected(1));
    report.failed_passes.insert(0, carried);
    report.settle_for_the_app(None, &[]);
    let lines: Vec<&str> = report
        .failed_passes
        .iter()
        .filter(|f| f.reason.starts_with(RULE))
        .map(|f| f.reason.as_str())
        .collect();
    assert_eq!(lines, vec![format!("{RULE}: {}", expected(2))]);
    let sealed = report.seal();
    let s = surfaces(&sealed, &unreviewed(&sealed));
    assert_every_surface_reads(&s, &expected(2), "a carried line");
}

/// A reviewer ruling a finding out changes the count the export reads, through the store's
/// decisions and an older client's dispositions alike. Ruling both out leaves none.
#[test]
fn a_reviewer_ruling_a_finding_out_is_counted_at_export() {
    let sealed = at_the_preview_pass(&[REPO], &[2], &[]).seal();
    let keys: Vec<String> = sealed
        .findings
        .iter()
        .filter(|f| f.rule_id == RULE)
        .map(crate::report_export::finding_key)
        .collect();
    assert_eq!(keys.len(), 2);
    for ruled_out in [1, 2] {
        let case = format!("{ruled_out} of 2 ruled out");
        let text = expected(2 - ruled_out);

        let decisions: Vec<Decision> = keys[..ruled_out]
            .iter()
            .enumerate()
            .map(|(i, key)| false_positive(&format!("d{i}"), key))
            .collect();
        let reviewed = crate::report_export::apply_overlay(&sealed, &decisions, &[], &[]);
        assert_eq!(excluded(reviewed.report()), text, "{case}: store decisions");
        let json = crate::report_export::build_report_json(
            &reviewed,
            None,
            &crate::report_export::ReportOptions::default(),
        );
        assert_eq!(
            json.rules_not_run
                .iter()
                .find(|r| r.rule_id == RULE)
                .map(|r| r.reason.clone()),
            Some(client(&text)),
            "{case}: json/inspection.json"
        );
        assert!(
            json.methodology
                .failed_passes
                .iter()
                .any(|l| l == &format!("The Semgrep check on {REPO}, {RULE}: {}", client(&text))),
            "{case}: the PDF: {:?}",
            json.methodology.failed_passes
        );

        let dispositions: HashMap<String, crate::report_export::DispositionWire> = keys
            [..ruled_out]
            .iter()
            .map(|key| {
                (
                    key.clone(),
                    crate::report_export::DispositionWire {
                        state: "FalsePositive".to_string(),
                        ..crate::report_export::DispositionWire::default()
                    },
                )
            })
            .collect();
        let legacy = crate::report_export::ReviewedReport::unreviewed(&sealed, &dispositions);
        assert_eq!(
            excluded(legacy.report()),
            text,
            "{case}: older dispositions"
        );
    }
    // The sealed report itself is unchanged by a ruling: the next export counts from it again.
    assert_eq!(excluded(&sealed), expected(2));
}

fn false_positive(id: &str, key: &str) -> Decision {
    Decision {
        ruling_scope: None,
        id: id.to_string(),
        key: key.to_string(),
        state: DecisionState::FalsePositive,
        reason: "not a query".to_string(),
        scope: Scope::Site,
        applies_to: Vec::new(),
        except: Vec::new(),
        inherited_from: None,
        decided_by: "reviewer".to_string(),
        decided_at: "2026-12-10T00:00:00Z".to_string(),
        run_id: "insp-1".to_string(),
        engine_version: "0.0.0-test".to_string(),
        needed_me: None,
        sample_verdict: None,
        confirmed_by_client: None,
        kept_own: Vec::new(),
        replaces: None,
        revoked_at: None,
    }
}

/// PR 933 round 2: two repositories that were not checked, each with one finding from another
/// check, beside a third the tool ran on, read the plural in the partial row: two findings, one
/// text for both repositories.
#[test]
fn two_unchecked_repositories_with_one_finding_each_read_the_plural_in_the_partial_row() {
    const A: &str = "acme/api";
    const B: &str = "acme/web";
    const C: &str = "acme/worker";
    let sealed = at_the_preview_pass(&[A, B, C], &[1, 1, 1], &[C]).seal();
    let want = format!("checked on {C} only; not run for {A}, {B}: {}", expected(2));
    assert_eq!(excluded(&sealed), want, "the app's Not checked list");
    let reviewed = unreviewed(&sealed);
    let json = crate::report_export::build_report_json(
        &reviewed,
        None,
        &crate::report_export::ReportOptions::default(),
    );
    assert_eq!(
        json.rules_not_run
            .iter()
            .find(|r| r.rule_id == RULE)
            .map(|r| r.reason.clone()),
        Some(client(&want)),
        "json/inspection.json"
    );
    // Each repository's own row still reads its own finding, in the singular.
    for repo in [A, B] {
        let row = sealed
            .ledger
            .rules()
            .find(|r| r.rule_id == RULE && r.repo == repo)
            .expect("the repository's row");
        assert_eq!(row.skip_reason.as_deref(), Some(expected(1).as_str()));
    }
}

/// PR 933 round 2: a ledger with a row of no single repository beside the per-repository rows
/// counts each finding once. One finding in all, so the singular, never "findings" for one.
#[test]
fn a_project_row_beside_repository_rows_counts_each_finding_once() {
    const A: &str = "acme/api";
    const B: &str = "acme/web";
    let mut report = crate::onboard::ScanReport::gated(&[A.to_string(), B.to_string()]);
    for repo in ["", A, B] {
        report
            .ledger
            .record_rule(repo, RULE, RuleTier::ExternalTool, true, None, 3, 0);
    }
    report.findings.push(finding(A, 1));
    let nothing: HashMap<String, std::collections::HashSet<&'static str>> = HashMap::new();
    crate::reconcile_external_tool_ledger(&mut report, &nothing, None);
    let sealed = report.seal();
    assert_eq!(excluded(&sealed), expected(1), "the merged row");
    assert_eq!(
        excluded(unreviewed(&sealed).report()),
        expected(1),
        "the export"
    );
}
