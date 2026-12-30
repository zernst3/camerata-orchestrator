//! The client-export evidence re-check (#559), against real git repositories.
//!
//! Every fixture is a throwaway repository with one commit; the stored report records that commit
//! in `provenance.audited_refs`, the way a scan does. Names are neutral (`acme/portal`).

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use super::*;
use crate::onboard::evidence_check::{self, EVIDENCE_UNVERIFIED_CAPTURE};
use crate::onboard::{AuditedRef, Finding, MergedLocation, ScanReport};
use crate::release_gate::tests::scan_report;
use crate::report_export::{finding_key, DispositionWire, ReportOptions, ReviewedReport};
use crate::scan_ledger::{FinderPieceCoverage, RuleTier};

mod earlier;
mod quotes;

const REPO: &str = "acme/portal";
/// When the holds of these tests were first recorded.
const HOLD_TIME: &str = "2026-11-26T09:00:00Z";
const DET_RULE: &str = "SEC-NO-RAW-SQL-CONCAT-1";

/// A repository holding `src/db.ts` and `src/app.ts`; the commit's sha.
fn fixture() -> (tempfile::TempDir, String) {
    let dir = tempfile::tempdir().expect("temp dir");
    let sha = crate::test_git::init_repo(
        dir.path(),
        &[
            ("src/db.ts", "export const q = db.query(sql);\n"),
            ("src/app.ts", "export const app = 1;\n"),
            ("src/skipped.ts", "export const skipped = 1;\n"),
        ],
    );
    (dir, sha)
}

fn model_row(path: &str, line: usize, snippet: &str) -> Finding {
    Finding {
        repo: REPO.to_string(),
        path: path.to_string(),
        line,
        rule_id: "AI-RAW-SQL".to_string(),
        severity: "low".to_string(),
        snippet: snippet.to_string(),
        detail: "Raw SQL \u{2014} Built from input.".to_string(),
        ..Finding::default()
    }
}

fn det_row(path: &str, line: usize, snippet: &str) -> Finding {
    Finding {
        rule_id: DET_RULE.to_string(),
        severity: "high".to_string(),
        ..model_row(path, line, snippet)
    }
}

/// A sealed report of `rows` whose inspection read `sha`.
fn sealed_with(rows: Vec<Finding>, sha: Option<&str>, dirty: bool) -> SealedReport {
    let mut report: ScanReport = scan_report();
    report.findings = rows;
    report.provenance.audited_refs = vec![AuditedRef {
        repo: REPO.to_string(),
        sha: sha.map(str::to_string),
        branch: Some("main".to_string()),
        dirty,
        ..AuditedRef::default()
    }];
    report
        .ledger
        .record_rule(REPO, DET_RULE, RuleTier::Deterministic, true, None, 1, 1);
    // The fixture's model rows carry an invented id; the run compared it with the library and
    // found no fit, so the report is complete and the gate accepts its base form.
    let mut fit = crate::rule_fit::RuleFitBlock::default();
    fit.set(crate::rule_fit::RuleFitDecision {
        invented_id: "AI-RAW-SQL".to_string(),
        outcome: crate::rule_fit::FitOutcome::NoFit,
        rule_id: String::new(),
        proposed: String::new(),
        reason: "no listed rule fits (test fixture)".to_string(),
        by: crate::rule_fit::FitBy::Engine,
        model: String::new(),
        effort: String::new(),
    });
    report.ledger.record_rule_fit(fit);
    report.ledger.record_finder_coverage(
        REPO,
        [FinderPieceCoverage {
            piece: "p1".to_string(),
            not_reviewed: 1,
            not_reviewed_files: vec!["src/skipped.ts".to_string()],
            ..FinderPieceCoverage::default()
        }],
    );
    report.seal()
}

fn clones(dir: &Path) -> RepoClones {
    RepoClones::from_sources([(REPO.to_string(), dir.to_path_buf())])
}

fn row<'a>(report: &'a SealedReport, path: &str, rule: &str) -> &'a Finding {
    report
        .findings
        .iter()
        .find(|f| f.path == path && f.rule_id == rule)
        .unwrap_or_else(|| panic!("no {rule} row on {path} in the sealed report"))
}

fn hold_reason<'a>(report: &'a SealedReport, path: &str, rule: &str) -> Option<&'a str> {
    row(report, path, rule)
        .captures
        .get(EVIDENCE_UNVERIFIED_CAPTURE)
        .map(String::as_str)
}

/// The re-check over the sealed report's own rows, marked as an export would mark them.
async fn recheck_for_client_export(
    sealed: &SealedReport,
    clones: &RepoClones,
) -> Result<SealedReport, RecheckRefusal> {
    let found = find_holds(sealed, &sealed.findings, clones).await?;
    Ok(sealed.overlaid(|r| mark_rows(&mut r.findings, &records_at(&found, HOLD_TIME))))
}

async fn refusal(report: &SealedReport, clones: &RepoClones) -> RecheckRefusal {
    recheck_for_client_export(report, clones)
        .await
        .expect_err("the re-check must refuse")
}

// ── The hold on a file that is absent at the commit ────────────────────────────────────────

#[tokio::test]
async fn a_model_row_on_a_file_absent_at_the_commit_is_held_with_the_path_and_commit() {
    let (dir, sha) = fixture();
    let sealed = sealed_with(
        vec![model_row("src/gone.ts", 4, "db.query(sql)")],
        Some(&sha),
        false,
    );
    let out = recheck_for_client_export(&sealed, &clones(dir.path()))
        .await
        .expect("the clone is at the commit");
    let reason = hold_reason(&out, "src/gone.ts", "AI-RAW-SQL").expect("the row is held");
    assert!(reason.contains("src/gone.ts"), "{reason}");
    assert!(reason.contains(&sha[..12]), "{reason}");
    assert!(
        !reason.contains("missing file or setting"),
        "a row that is not an absence finding gets the plain reason: {reason}"
    );
}

#[tokio::test]
async fn a_row_on_a_file_present_at_the_commit_is_not_held() {
    let (dir, sha) = fixture();
    let sealed = sealed_with(
        vec![
            model_row("src/db.ts", 1, "db.query(sql)"),
            det_row("src/app.ts", 1, "export const app = 1;"),
        ],
        Some(&sha),
        false,
    );
    let out = recheck_for_client_export(&sealed, &clones(dir.path()))
        .await
        .expect("ok");
    assert_eq!(hold_reason(&out, "src/db.ts", "AI-RAW-SQL"), None);
    assert_eq!(hold_reason(&out, "src/app.ts", DET_RULE), None);
}

#[tokio::test]
async fn the_hold_adds_a_mark_and_changes_nothing_else_in_the_report() {
    let (dir, sha) = fixture();
    let sealed = sealed_with(
        vec![
            model_row("src/gone.ts", 4, "db.query(sql)"),
            model_row("src/db.ts", 1, "db.query(sql)"),
        ],
        Some(&sha),
        false,
    );
    let out = recheck_for_client_export(&sealed, &clones(dir.path()))
        .await
        .expect("ok");
    assert_eq!(
        out.findings.len(),
        sealed.findings.len(),
        "no row is dropped"
    );
    let strip = |findings: &[Finding]| {
        let mut rows = findings.to_vec();
        for f in &mut rows {
            f.captures.remove(EVIDENCE_UNVERIFIED_CAPTURE);
            f.captures.remove(RECHECK_SINCE_CAPTURE);
        }
        serde_json::to_value(&rows).expect("rows serialize")
    };
    assert_eq!(
        strip(&out.findings),
        strip(&sealed.findings),
        "line, quote, text and every other field are unchanged"
    );
    assert_eq!(
        serde_json::to_value(&out.discarded).unwrap(),
        serde_json::to_value(&sealed.discarded).unwrap()
    );
    assert_eq!(out.provenance, sealed.provenance);
}

/// Changed in round 2 of #559: the earlier version of this test expected NO re-check hold on any
/// row the scan had marked. That was wrong for a row the scan marked for a snippet mismatch: the
/// scan said nothing about the file, so a file the commit does not hold still needs its own hold.
#[tokio::test]
async fn a_row_the_scan_marked_for_a_snippet_mismatch_is_still_held_for_a_missing_file() {
    let (dir, sha) = fixture();
    let mut stored = model_row("src/gone.ts", 4, "db.query(sql)");
    stored.captures.insert(
        EVIDENCE_UNVERIFIED_CAPTURE.to_string(),
        "the quoted snippet was not found near line 4".to_string(),
    );
    let sealed = sealed_with(vec![stored], Some(&sha), false);
    let out = recheck_for_client_export(&sealed, &clones(dir.path()))
        .await
        .expect("ok");
    let held = row(&out, "src/gone.ts", "AI-RAW-SQL");
    assert!(
        held.captures.contains_key(RECHECK_SINCE_CAPTURE),
        "the missing file is held in its own right, with the time it was found"
    );
    assert_eq!(
        hold_reason(&out, "src/gone.ts", "AI-RAW-SQL"),
        Some("the quoted snippet was not found near line 4"),
        "the reason the row already carries is kept"
    );
}

#[tokio::test]
async fn a_row_the_scan_marked_for_the_same_missing_file_gets_no_second_hold() {
    let (dir, sha) = fixture();
    for scan_reason in [
        crate::onboard::evidence_check::missing_file_text("src/gone.ts"),
        crate::onboard::evidence_check::not_admitted_text("src/gone.ts"),
    ] {
        let mut stored = model_row("src/gone.ts", 4, "db.query(sql)");
        stored
            .captures
            .insert(EVIDENCE_UNVERIFIED_CAPTURE.to_string(), scan_reason);
        let sealed = sealed_with(vec![stored], Some(&sha), false);
        let found = find_holds(&sealed, &sealed.findings, &clones(dir.path()))
            .await
            .expect("ok");
        assert!(found.is_empty(), "{found:?}");
    }
}

#[tokio::test]
async fn a_scan_marked_row_with_an_absorbed_place_the_scan_did_not_list_is_still_held() {
    let (dir, sha) = fixture();
    let mut stored = model_row("src/app.ts", 1, "app");
    stored.captures.insert(
        EVIDENCE_UNVERIFIED_CAPTURE.to_string(),
        "the scan's own reason".to_string(),
    );
    stored.also_locations.push(MergedLocation::site(
        REPO,
        "src/gone.ts",
        2,
        "AI-RAW-SQL",
        "db.query(sql)",
        false,
    ));
    let sealed = sealed_with(vec![stored], Some(&sha), false);
    let found = find_holds(&sealed, &sealed.findings, &clones(dir.path()))
        .await
        .expect("ok");
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].sites, vec!["src/gone.ts:2".to_string()]);
}

#[tokio::test]
async fn a_deterministic_row_on_an_absent_file_is_held_too() {
    let (dir, sha) = fixture();
    let sealed = sealed_with(
        vec![det_row("src/gone.ts", 4, "db.query(sql)")],
        Some(&sha),
        false,
    );
    let out = recheck_for_client_export(&sealed, &clones(dir.path()))
        .await
        .expect("ok");
    assert!(hold_reason(&out, "src/gone.ts", DET_RULE).is_some());
}

#[tokio::test]
async fn the_file_is_read_at_the_commit_not_in_the_working_tree() {
    let (dir, sha) = fixture();
    // Untracked, never committed: absent at the commit although it is on disk.
    crate::test_git::write_file(dir.path(), "src/untracked.ts", "export const u = 1;\n");
    // Committed, then deleted from the working tree: present at the commit.
    std::fs::remove_file(dir.path().join("src/app.ts")).expect("delete in the working tree");
    let sealed = sealed_with(
        vec![
            model_row("src/untracked.ts", 1, "export const u = 1;"),
            model_row("src/app.ts", 1, "export const app = 1;"),
        ],
        Some(&sha),
        false,
    );
    let out = recheck_for_client_export(&sealed, &clones(dir.path()))
        .await
        .expect("a clone dirty now is read at the commit, so it does not refuse");
    assert!(hold_reason(&out, "src/untracked.ts", "AI-RAW-SQL").is_some());
    assert_eq!(hold_reason(&out, "src/app.ts", "AI-RAW-SQL"), None);
}

#[tokio::test]
async fn a_path_the_row_writes_with_dot_segments_is_read_as_the_file_it_names() {
    let (dir, sha) = fixture();
    let sealed = sealed_with(
        vec![
            model_row("./src//db.ts", 1, "db.query(sql)"),
            model_row("../outside.ts", 1, "db.query(sql)"),
            model_row("/etc/passwd", 1, "db.query(sql)"),
        ],
        Some(&sha),
        false,
    );
    let out = recheck_for_client_export(&sealed, &clones(dir.path()))
        .await
        .expect("ok");
    assert_eq!(hold_reason(&out, "./src//db.ts", "AI-RAW-SQL"), None);
    assert!(hold_reason(&out, "../outside.ts", "AI-RAW-SQL").is_some());
    assert!(hold_reason(&out, "/etc/passwd", "AI-RAW-SQL").is_some());
}

#[tokio::test]
async fn a_placeholder_path_names_no_file_and_needs_no_clone() {
    let sealed = sealed_with(vec![model_row("(repo)", 0, "no lockfile")], None, false);
    let out = recheck_for_client_export(&sealed, &RepoClones::none())
        .await
        .expect("a row on no file is not checked");
    assert_eq!(hold_reason(&out, "(repo)", "AI-RAW-SQL"), None);
}

// ── Absence findings ─────────────────────────────────────────────────────────────────────

#[tokio::test]
async fn an_absence_finding_is_held_and_the_reason_says_the_finding_is_about_a_missing_file() {
    let (dir, sha) = fixture();
    let mut absent = model_row(
        ".github/workflows/ci.yml",
        0,
        "no CI configuration committed",
    );
    absent.located = false;
    let sealed = sealed_with(vec![absent], Some(&sha), false);
    let out = recheck_for_client_export(&sealed, &clones(dir.path()))
        .await
        .expect("ok");
    let reason = hold_reason(&out, ".github/workflows/ci.yml", "AI-RAW-SQL").expect("held");
    assert!(reason.contains("missing file or setting"), "{reason}");
    assert!(reason.contains(".github/workflows/ci.yml"), "{reason}");
}

#[tokio::test]
async fn a_row_with_no_cited_line_on_an_absent_file_reads_as_an_absence_finding() {
    let (dir, sha) = fixture();
    // `located` is true by default; the missing line alone marks it.
    let absent = model_row("package-lock.json", 0, "no lockfile committed");
    let sealed = sealed_with(vec![absent], Some(&sha), false);
    let out = recheck_for_client_export(&sealed, &clones(dir.path()))
        .await
        .expect("ok");
    let reason = hold_reason(&out, "package-lock.json", "AI-RAW-SQL").expect("held");
    assert!(reason.contains("missing file or setting"), "{reason}");
}

// ── Absorbed places ──────────────────────────────────────────────────────────────────────

#[tokio::test]
async fn an_absorbed_place_on_an_absent_file_holds_the_row_and_names_the_place() {
    let (dir, sha) = fixture();
    let mut merged = model_row("src/db.ts", 1, "db.query(sql)");
    merged.also_locations = vec![
        MergedLocation::site(
            REPO,
            "src/app.ts",
            1,
            "AI-RAW-SQL",
            "export const app = 1;",
            false,
        ),
        MergedLocation::site(REPO, "src/gone.ts", 7, "AI-RAW-SQL", "db.query(sql)", false),
    ];
    let sealed = sealed_with(vec![merged], Some(&sha), false);
    let out = recheck_for_client_export(&sealed, &clones(dir.path()))
        .await
        .expect("ok");
    let held = row(&out, "src/db.ts", "AI-RAW-SQL");
    assert!(held.captures.contains_key(EVIDENCE_UNVERIFIED_CAPTURE));
    assert_eq!(
        held.captures
            .get(EVIDENCE_UNVERIFIED_SITES_CAPTURE)
            .map(String::as_str),
        Some("src/gone.ts:7"),
        "only the absent place is named"
    );
}

// ── Not-reviewed files: the approximation of "outside the admitted set" ──────────────────

#[tokio::test]
async fn a_model_row_on_a_not_reviewed_file_is_held_with_the_approximation_reason() {
    let (dir, sha) = fixture();
    let sealed = sealed_with(
        vec![model_row("src/skipped.ts", 1, "export const skipped = 1;")],
        Some(&sha),
        false,
    );
    let out = recheck_for_client_export(&sealed, &clones(dir.path()))
        .await
        .expect("ok");
    let reason = hold_reason(&out, "src/skipped.ts", "AI-RAW-SQL").expect("held");
    assert!(reason.contains("approximate"), "{reason}");
    assert!(reason.contains("not reviewed"), "{reason}");
}

#[tokio::test]
async fn a_deterministic_row_on_the_same_not_reviewed_file_is_unchanged() {
    let (dir, sha) = fixture();
    let sealed = sealed_with(
        vec![
            model_row("src/skipped.ts", 1, "export const skipped = 1;"),
            det_row("src/skipped.ts", 1, "export const skipped = 1;"),
        ],
        Some(&sha),
        false,
    );
    let out = recheck_for_client_export(&sealed, &clones(dir.path()))
        .await
        .expect("ok");
    assert!(hold_reason(&out, "src/skipped.ts", "AI-RAW-SQL").is_some());
    assert_eq!(
        hold_reason(&out, "src/skipped.ts", DET_RULE),
        None,
        "a deterministic row keeps today's behavior on a not-reviewed file"
    );
}

#[tokio::test]
async fn a_model_row_on_a_reviewed_file_is_not_held_by_another_files_not_reviewed_entry() {
    let (dir, sha) = fixture();
    let sealed = sealed_with(
        vec![model_row("src/db.ts", 1, "db.query(sql)")],
        Some(&sha),
        false,
    );
    let out = recheck_for_client_export(&sealed, &clones(dir.path()))
        .await
        .expect("ok");
    assert_eq!(hold_reason(&out, "src/db.ts", "AI-RAW-SQL"), None);
}

#[tokio::test]
async fn a_reviewer_written_row_counts_as_deterministic_for_the_not_reviewed_check() {
    let (dir, sha) = fixture();
    let mut by_hand = model_row("src/skipped.ts", 1, "export const skipped = 1;");
    by_hand.rule_id = "AI-BY-HAND".to_string();
    by_hand.captures.insert(
        crate::report_export::overlay::PROVENANCE_CAPTURE.to_string(),
        crate::report_export::overlay::REVIEWER_PROVENANCE.to_string(),
    );
    let sealed = sealed_with(vec![by_hand], Some(&sha), false);
    let out = recheck_for_client_export(&sealed, &clones(dir.path()))
        .await
        .expect("ok");
    assert_eq!(hold_reason(&out, "src/skipped.ts", "AI-BY-HAND"), None);
}

// ── The clone is a precondition ──────────────────────────────────────────────────────────

#[tokio::test]
async fn a_missing_clone_refuses_naming_the_repository() {
    let (_dir, sha) = fixture();
    let sealed = sealed_with(
        vec![model_row("src/db.ts", 1, "db.query(sql)")],
        Some(&sha),
        false,
    );
    let refused = refusal(
        &sealed,
        &RepoClones::none().with_missing(REPO, "no local folder is set"),
    )
    .await;
    assert_eq!(refused.reasons.len(), 1, "{refused}");
    assert!(refused.reasons[0].starts_with(REPO), "{refused}");
    assert!(refused.reasons[0].contains("no clone"), "{refused}");
    assert!(
        refused.reasons[0].contains("no local folder is set"),
        "{refused}"
    );
}

#[tokio::test]
async fn a_folder_that_is_not_a_git_clone_refuses() {
    let (_dir, sha) = fixture();
    let plain = tempfile::tempdir().expect("temp dir");
    let sealed = sealed_with(
        vec![model_row("src/db.ts", 1, "db.query(sql)")],
        Some(&sha),
        false,
    );
    let refused = refusal(&sealed, &clones(plain.path())).await;
    assert!(refused.reasons[0].contains("not a git clone"), "{refused}");
}

#[tokio::test]
async fn a_clone_at_another_commit_refuses_naming_both_commits() {
    let (dir, sha) = fixture();
    crate::test_git::write_file(dir.path(), "src/new.ts", "export const n = 1;\n");
    let later = crate::test_git::commit_all(dir.path(), "later");
    assert_ne!(later, sha);
    let sealed = sealed_with(
        vec![model_row("src/db.ts", 1, "db.query(sql)")],
        Some(&sha),
        false,
    );
    let refused = refusal(&sealed, &clones(dir.path())).await;
    assert!(refused.reasons[0].contains("the clone is at"), "{refused}");
    assert!(refused.reasons[0].contains(&later[..12]), "{refused}");
    assert!(refused.reasons[0].contains(&sha[..12]), "{refused}");
}

#[tokio::test]
async fn an_inspection_of_a_dirty_tree_refuses_with_that_reason() {
    let (dir, sha) = fixture();
    let sealed = sealed_with(
        vec![model_row("src/db.ts", 1, "db.query(sql)")],
        Some(&sha),
        true,
    );
    let refused = refusal(&sealed, &clones(dir.path())).await;
    assert!(
        refused.reasons[0].contains("uncommitted changes"),
        "{refused}"
    );
}

#[tokio::test]
async fn a_report_with_no_recorded_commit_refuses() {
    let (dir, _sha) = fixture();
    let sealed = sealed_with(
        vec![model_row("src/db.ts", 1, "db.query(sql)")],
        None,
        false,
    );
    let refused = refusal(&sealed, &clones(dir.path())).await;
    assert!(
        refused.reasons[0].contains("no inspected commit"),
        "{refused}"
    );
}

#[tokio::test]
async fn every_unreadable_repository_is_named_in_one_refusal() {
    let (dir, sha) = fixture();
    let mut other = model_row("src/x.ts", 1, "x");
    other.repo = "acme/billing".to_string();
    let sealed = sealed_with(
        vec![model_row("src/db.ts", 1, "db.query(sql)"), other],
        Some(&sha),
        false,
    );
    let refused = refusal(&sealed, &clones(dir.path())).await;
    assert_eq!(refused.reasons.len(), 1, "{refused}");
    assert!(refused.reasons[0].starts_with("acme/billing"), "{refused}");
}

#[tokio::test]
async fn a_dirty_clone_now_does_not_refuse_because_the_read_is_at_the_commit() {
    let (dir, sha) = fixture();
    crate::test_git::write_file(dir.path(), "src/db.ts", "export const changed = 1;\n");
    let sealed = sealed_with(
        vec![model_row("src/db.ts", 1, "db.query(sql)")],
        Some(&sha),
        false,
    );
    assert!(recheck_for_client_export(&sealed, &clones(dir.path()))
        .await
        .is_ok());
}

// ── The release gate: refused, then passes after a reviewer decision ─────────────────────

fn client_options() -> ReportOptions {
    ReportOptions {
        client_name: "Example Client Ltd".to_string(),
        ..ReportOptions::default()
    }
}

fn gate_result(
    sealed: &SealedReport,
    dispositions: &HashMap<String, DispositionWire>,
) -> Result<crate::release_gate::ReleasedZip, crate::release_gate::ReleaseError> {
    let reviewed = ReviewedReport::unreviewed(sealed, dispositions);
    let options = client_options();
    let json = crate::report_export::build_report_json(&reviewed, None, &options);
    let data = crate::report_export::render_data_json(&json).expect("data.json renders");
    let package = crate::release_gate::assemble_package(
        &reviewed,
        None,
        &options,
        "acme-inspection",
        (json, data, b"%PDF-1.7 stand-in for the gate tests".to_vec()),
    )
    .expect("the package assembles");
    crate::release_gate::release(package)
}

/// The release gate over the reviewer's stored decision records (not the request's dispositions).
fn gate_result_with_records(
    sealed: &SealedReport,
    records: &[camerata_api_types::decisions::Decision],
) -> Result<crate::release_gate::ReleasedZip, crate::release_gate::ReleaseError> {
    let reviewed = crate::report_export::overlay::apply_overlay(sealed, records, &[], &[]);
    let options = client_options();
    let json = crate::report_export::build_report_json(&reviewed, None, &options);
    let data = crate::report_export::render_data_json(&json).expect("data.json renders");
    let package = crate::release_gate::assemble_package(
        &reviewed,
        None,
        &options,
        "acme-inspection",
        (json, data, b"%PDF-1.7 stand-in for the gate tests".to_vec()),
    )
    .expect("the package assembles");
    crate::release_gate::release(package)
}

/// A stored Confirmed decision on the row at `path`, made at `at` by `by`.
fn stored_decision(
    sealed: &SealedReport,
    path: &str,
    at: &str,
    by: &str,
) -> camerata_api_types::decisions::Decision {
    use camerata_api_types::decisions::{Decision, DecisionState, Scope};
    Decision {
        id: format!("d-{path}"),
        key: finding_key(row(sealed, path, "AI-RAW-SQL")),
        state: DecisionState::Confirmed,
        reason: "read it".to_string(),
        scope: Scope::Site,
        applies_to: Vec::new(),
        except: Vec::new(),
        inherited_from: None,
        decided_by: by.to_string(),
        decided_at: at.to_string(),
        run_id: "run-1".to_string(),
        engine_version: "test".to_string(),
        needed_me: None,
        sample_verdict: None,
        confirmed_by_client: None,
        revoked_at: None,
        ruling_scope: None,
        kept_own: Vec::new(),
        replaces: None,
    }
}

const AFTER_HOLD: &str = "2026-11-28T09:00:00Z";
const BEFORE_HOLD: &str = "2026-11-20T09:00:00Z";

fn decided(sealed: &SealedReport, path: &str) -> HashMap<String, DispositionWire> {
    HashMap::from([(
        finding_key(row(sealed, path, "AI-RAW-SQL")),
        DispositionWire {
            state: "Confirmed".to_string(),
            reason: "read it".to_string(),
            ..DispositionWire::default()
        },
    )])
}

#[tokio::test]
async fn a_held_row_refuses_the_client_export_and_a_reviewer_decision_releases_it() {
    let (dir, sha) = fixture();
    let sealed = sealed_with(
        vec![model_row("src/gone.ts", 4, "db.query(sql)")],
        Some(&sha),
        false,
    );
    // Before the re-check, the stored row carries no mark: the gate passes it.
    let base = gate_result(&sealed, &HashMap::new());
    assert!(
        base.is_ok(),
        "the stored report passes the gate: {:?}",
        base.err()
    );
    let out = recheck_for_client_export(&sealed, &clones(dir.path()))
        .await
        .expect("ok");
    match gate_result(&out, &HashMap::new()) {
        Err(crate::release_gate::ReleaseError::Blocked(failure)) => {
            assert!(
                failure.to_string().contains("src/gone.ts line 4"),
                "{failure}"
            );
        }
        other => panic!("a row on an absent file must refuse the client export: {other:?}"),
    }
    let released = gate_result_with_records(
        &out,
        &[stored_decision(&out, "src/gone.ts", AFTER_HOLD, "zach")],
    );
    assert!(
        released.is_ok(),
        "a reviewer decision made after the hold releases the row: {:?}",
        released.err()
    );
}

#[tokio::test]
async fn the_requests_own_dispositions_never_release_a_rechecked_hold() {
    let (dir, sha) = fixture();
    let sealed = sealed_with(
        vec![model_row("src/gone.ts", 4, "db.query(sql)")],
        Some(&sha),
        false,
    );
    let out = recheck_for_client_export(&sealed, &clones(dir.path()))
        .await
        .expect("ok");
    // The same old request, sent again: it says nothing about when it was decided.
    assert!(
        gate_result(&out, &decided(&out, "src/gone.ts")).is_err(),
        "a legacy disposition made no decision after the hold"
    );
}

#[tokio::test]
async fn a_decision_made_before_the_hold_or_migrated_from_the_draft_does_not_release_it() {
    let (dir, sha) = fixture();
    let sealed = sealed_with(
        vec![model_row("src/gone.ts", 4, "db.query(sql)")],
        Some(&sha),
        false,
    );
    let out = recheck_for_client_export(&sealed, &clones(dir.path()))
        .await
        .expect("ok");
    let before = stored_decision(&out, "src/gone.ts", BEFORE_HOLD, "zach");
    assert!(gate_result_with_records(&out, &[before]).is_err());
    // A migrated record with no original time was stamped when the migration ran: that says
    // nothing about when the reviewer decided, so it never releases a hold made before it.
    let migrated = stored_decision(
        &out,
        "src/gone.ts",
        AFTER_HOLD,
        crate::decisions::MIGRATED_BY,
    );
    assert!(gate_result_with_records(&out, &[migrated]).is_err());
}

#[tokio::test]
async fn an_absence_finding_is_released_by_a_reviewer_decision() {
    let (dir, sha) = fixture();
    let mut absent = model_row("package-lock.json", 0, "no lockfile committed");
    absent.located = false;
    let sealed = sealed_with(vec![absent], Some(&sha), false);
    let out = recheck_for_client_export(&sealed, &clones(dir.path()))
        .await
        .expect("ok");
    assert!(matches!(
        gate_result(&out, &HashMap::new()),
        Err(crate::release_gate::ReleaseError::Blocked(_))
    ));
    assert!(gate_result_with_records(
        &out,
        &[stored_decision(
            &out,
            "package-lock.json",
            AFTER_HOLD,
            "zach"
        )]
    )
    .is_ok());
}

// ── The server routes and the internal export ────────────────────────────────────────────

fn route_state(sealed_report: ScanReport, clone: Option<&Path>) -> (crate::AppState, String) {
    let state = crate::AppState::new(std::sync::Arc::new(crate::InMemoryStoryStore::new()))
        .with_export_recheck(true);
    let project = state
        .projects
        .create("Acme", vec![REPO.to_string()])
        .expect("project created");
    let project = state
        .projects
        .update(&project.id, |p| {
            p.client_name = "Example Client Ltd".to_string()
        })
        .expect("project exists");
    if let Some(dir) = clone {
        state
            .settings
            .set_repo_path(REPO, Some(dir.display().to_string()));
    }
    state.set_last_scan(project.id.clone(), sealed_report);
    crate::export_rules::test_support::attach_bundled_rules(&state, &project.id);
    (state, project.id)
}

fn stored_report(rows: Vec<Finding>, sha: &str) -> ScanReport {
    let sealed = sealed_with(rows, Some(sha), false);
    sealed.as_scan_report().clone()
}

async fn body_json(resp: axum::response::Response) -> (axum::http::StatusCode, serde_json::Value) {
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .expect("body");
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null),
    )
}

fn request(dispositions: HashMap<String, DispositionWire>) -> axum::Json<crate::AuditReportReq> {
    axum::Json(crate::AuditReportReq {
        dispositions,
        options: ReportOptions::default(),
    })
}

#[tokio::test]
async fn the_package_route_refuses_when_the_project_has_no_clone() {
    let (_dir, sha) = fixture();
    let (state, id) = route_state(
        stored_report(vec![model_row("src/db.ts", 1, "db.query(sql)")], &sha),
        None,
    );
    let resp = crate::export_product(
        axum::extract::State(state),
        axum::extract::Path(id),
        axum::extract::Query(Default::default()),
        request(HashMap::new()),
    )
    .await;
    let (status, body) = body_json(resp).await;
    assert_eq!(status, axum::http::StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["gate"], "evidence_recheck", "{body}");
    assert!(body["message"].as_str().unwrap().contains(REPO), "{body}");
}

#[tokio::test]
async fn the_package_route_records_a_new_hold_refuses_it_and_releases_it_once_decided() {
    let (dir, sha) = fixture();
    let rows = || vec![model_row("src/gone.ts", 4, "db.query(sql)")];
    let (state, id) = route_state(stored_report(rows(), &sha), Some(dir.path()));
    // First attempt: the hold is new, so the attempt is refused and the hold is recorded.
    let resp = crate::export_product(
        axum::extract::State(state.clone()),
        axum::extract::Path(id.clone()),
        axum::extract::Query(Default::default()),
        request(HashMap::new()),
    )
    .await;
    let (status, body) = body_json(resp).await;
    assert_eq!(status, axum::http::StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["gate"], "evidence_recheck_hold", "{body}");
    assert_eq!(body["holds"][0]["path"], "src/gone.ts", "{body}");
    let recorded = state.recheck_holds().get(&id);
    assert_eq!(recorded.len(), 1, "the hold is recorded: {recorded:?}");

    // Second attempt: nothing new, so the release gate holds the undecided row.
    let resp = crate::export_product(
        axum::extract::State(state.clone()),
        axum::extract::Path(id.clone()),
        axum::extract::Query(Default::default()),
        request(HashMap::new()),
    )
    .await;
    let (status, body) = body_json(resp).await;
    assert_eq!(status, axum::http::StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["gate"], "release", "{body}");
    let message = body["message"].as_str().unwrap();
    assert!(message.contains("src/gone.ts line 4"), "{body}");
    assert!(message.contains("first held at"), "{body}");

    // Decided: the gate passes. With Typst the export is the zip; without it the route reaches
    // the PDF compile and fails there, never at the gate.
    // The decision's time is a whole second and one in the hold's own second releases nothing, so
    // this one is dated a second after the hold: a reviewer needs longer, a test does not.
    let since = &recorded.values().next().expect("the hold").since;
    let since = chrono::DateTime::parse_from_rfc3339(since).expect("a time");
    let after = (since + chrono::Duration::seconds(1)).to_rfc3339();
    let sealed = sealed_with(rows(), Some(&sha), false);
    state
        .decisions
        .record_site(
            &id,
            &camerata_api_types::decisions::NewDecisionReq {
                seen_severity: None,
                scope: camerata_api_types::decisions::Scope::Site,
                key: finding_key(row(&sealed, "src/gone.ts", "AI-RAW-SQL")),
                state: camerata_api_types::decisions::DecisionState::Confirmed,
                reason: "read it".to_string(),
                decided_by: "zach".to_string(),
                needed_me: None,
                sample_verdict: None,
                except: Vec::new(),
                run_id: String::new(),
                decided_at: String::new(),
                ruling_scope: None,
                replaces: None,
                seen_members: None,
                seen_decision: None,
            },
            crate::decisions::DecisionCtx {
                run_id: "run-1",
                engine_version: "test",
                now: &after,
            },
        )
        .expect("the decision is stored");
    let resp = crate::export_product(
        axum::extract::State(state),
        axum::extract::Path(id),
        axum::extract::Query(Default::default()),
        request(HashMap::new()),
    )
    .await;
    assert_exported_or_stopped_at_typst(resp).await;
}

/// The exact success of a decided export: a 200 with a zip when Typst is installed; otherwise the
/// compile's own 500 naming Typst (the gate cleared, the PDF could not be made).
async fn assert_exported_or_stopped_at_typst(resp: axum::response::Response) {
    if camerata_test_env::typst_on_path() {
        assert_eq!(resp.status(), axum::http::StatusCode::OK);
        assert_eq!(
            resp.headers()
                .get(axum::http::header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok()),
            Some("application/zip")
        );
    } else {
        let (status, body) = body_json(resp).await;
        assert_eq!(
            status,
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            "{body}"
        );
        assert!(body["gate"].is_null(), "not a gate refusal: {body}");
        assert!(
            body["message"]
                .as_str()
                .unwrap_or_default()
                .to_lowercase()
                .contains("typst"),
            "{body}"
        );
    }
}

#[tokio::test]
async fn a_hold_the_recheck_drops_no_longer_refuses_the_next_export() {
    let (dir, sha) = fixture();
    let rows = || vec![model_row("src/gone.ts", 4, "db.query(sql)")];
    let (state, id) = route_state(stored_report(rows(), &sha), Some(dir.path()));
    // First attempt: the hold is new, so the attempt is refused and the hold is recorded.
    let resp = crate::export_product(
        axum::extract::State(state.clone()),
        axum::extract::Path(id.clone()),
        axum::extract::Query(Default::default()),
        request(HashMap::new()),
    )
    .await;
    let (status, body) = body_json(resp).await;
    assert_eq!(status, axum::http::StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["gate"], "evidence_recheck_hold", "{body}");
    assert_eq!(state.recheck_holds().get(&id).len(), 1);

    // A newer inspection whose commit holds the cited file: the re-check finds no hold, so the
    // store drops the old one and the same export attempt succeeds on its first try.
    // The row's quote is at its line, or the re-check of the quote would hold it.
    crate::test_git::write_file(
        dir.path(),
        "src/gone.ts",
        "\n\n\nconst g = db.query(sql);\n",
    );
    let newer = crate::test_git::commit_all(dir.path(), "add the cited file");
    state.set_last_scan(id.clone(), stored_report(rows(), &newer));
    crate::export_rules::test_support::attach_bundled_rules(&state, &id);
    let resp = crate::export_product(
        axum::extract::State(state.clone()),
        axum::extract::Path(id.clone()),
        axum::extract::Query(Default::default()),
        request(HashMap::new()),
    )
    .await;
    assert_exported_or_stopped_at_typst(resp).await;
    assert!(
        state.recheck_holds().get(&id).is_empty(),
        "the dropped hold is gone"
    );
}

#[tokio::test]
async fn a_hold_that_cannot_be_recorded_answers_500_and_keeps_no_hold() {
    let (dir, sha) = fixture();
    let rows = || vec![model_row("src/gone.ts", 4, "db.query(sql)")];
    let (mut state, id) = route_state(stored_report(rows(), &sha), Some(dir.path()));
    // A regular file where the holds folder would go: creating the folder fails.
    let blocker = dir.path().join("holds-blocked");
    std::fs::write(&blocker, "not a folder").expect("write blocker");
    state.recheck_holds = RecheckHoldStore::at(blocker);
    let resp = crate::export_product(
        axum::extract::State(state.clone()),
        axum::extract::Path(id.clone()),
        axum::extract::Query(Default::default()),
        request(HashMap::new()),
    )
    .await;
    let (status, body) = body_json(resp).await;
    assert_eq!(
        status,
        axum::http::StatusCode::INTERNAL_SERVER_ERROR,
        "{body}"
    );
    assert!(
        body["message"]
            .as_str()
            .unwrap_or_default()
            .contains("could not record the evidence re-check holds"),
        "{body}"
    );
    assert!(state.recheck_holds().get(&id).is_empty());
}

#[tokio::test]
async fn the_pdf_route_refuses_when_the_project_has_no_clone() {
    let (_dir, sha) = fixture();
    let (state, id) = route_state(
        stored_report(vec![model_row("src/db.ts", 1, "db.query(sql)")], &sha),
        None,
    );
    let resp = crate::export_audit_report(
        axum::extract::State(state),
        axum::extract::Path(id),
        axum::extract::Query(Default::default()),
        request(HashMap::new()),
    )
    .await;
    let (status, body) = body_json(resp).await;
    assert_eq!(status, axum::http::StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["gate"], "evidence_recheck", "{body}");
}

#[tokio::test]
async fn the_pdf_route_records_a_new_hold_then_holds_it_at_the_gate_until_decided() {
    let (dir, sha) = fixture();
    let rows = || vec![model_row("src/gone.ts", 4, "db.query(sql)")];
    let (state, id) = route_state(stored_report(rows(), &sha), Some(dir.path()));
    let resp = crate::export_audit_report(
        axum::extract::State(state.clone()),
        axum::extract::Path(id.clone()),
        axum::extract::Query(Default::default()),
        request(HashMap::new()),
    )
    .await;
    let (status, body) = body_json(resp).await;
    assert_eq!(status, axum::http::StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["gate"], "evidence_recheck_hold", "{body}");

    let resp = crate::export_audit_report(
        axum::extract::State(state.clone()),
        axum::extract::Path(id.clone()),
        axum::extract::Query(Default::default()),
        request(HashMap::new()),
    )
    .await;
    let (status, body) = body_json(resp).await;
    assert_eq!(status, axum::http::StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["gate"], "release", "{body}");
    assert!(
        body["message"]
            .as_str()
            .unwrap()
            .contains("src/gone.ts line 4"),
        "{body}"
    );
}

fn reviewed_of(state: &crate::AppState, id: &str, sealed: &SealedReport) -> ReviewedReport {
    crate::reviewed_for_export(state, id, sealed, &HashMap::new()).expect("readable stamps")
}

fn audit_req(internal: bool) -> crate::AuditReportReq {
    crate::AuditReportReq {
        dispositions: HashMap::new(),
        options: ReportOptions {
            internal,
            ..client_options()
        },
    }
}

#[tokio::test]
async fn an_internal_export_is_not_rechecked() {
    let (_dir, sha) = fixture();
    let sealed = sealed_with(
        vec![model_row("src/gone.ts", 1, "db.query(sql)")],
        Some(&sha),
        false,
    );
    let (state, id) = route_state(sealed.as_scan_report().clone(), None);
    let reviewed = reviewed_of(&state, &id, &sealed);
    let before = serde_json::to_value(&reviewed.report().findings).unwrap();
    let out = crate::recheck_reviewed(&state, &id, &sealed, reviewed, &audit_req(true), false)
        .await
        .expect("an internal export needs no clone");
    assert_eq!(
        serde_json::to_value(&out.report().findings).unwrap(),
        before,
        "an internal export is exactly the stored report"
    );
    assert!(
        state.recheck_holds().get(&id).is_empty(),
        "nothing is recorded"
    );
}

#[tokio::test]
async fn a_client_export_is_rechecked_and_a_state_with_the_check_off_is_not() {
    let (_dir, sha) = fixture();
    let sealed = sealed_with(
        vec![model_row("src/db.ts", 1, "db.query(sql)")],
        Some(&sha),
        false,
    );
    let (state, id) = route_state(sealed.as_scan_report().clone(), None);
    let reviewed = reviewed_of(&state, &id, &sealed);
    assert!(
        crate::recheck_reviewed(
            &state,
            &id,
            &sealed,
            reviewed.clone(),
            &audit_req(false),
            false
        )
        .await
        .is_err(),
        "no clone refuses a client export"
    );
    assert!(crate::recheck_reviewed(
        &state.clone().with_export_recheck(false),
        &id,
        &sealed,
        reviewed,
        &audit_req(false),
        false
    )
    .await
    .is_ok());
}

#[tokio::test]
async fn a_hold_recorded_by_a_concurrent_export_is_marked_on_the_report_this_one_returns() {
    let (dir, sha) = fixture();
    let sealed = sealed_with(
        vec![model_row("src/gone.ts", 4, "db.query(sql)")],
        Some(&sha),
        false,
    );
    let (state, id) = route_state(sealed.as_scan_report().clone(), Some(dir.path()));
    // Export B builds its overlay while the hold store is still empty.
    let reviewed = reviewed_of(&state, &id, &sealed);
    assert!(!row(reviewed.report(), "src/gone.ts", "AI-RAW-SQL")
        .captures
        .contains_key(EVIDENCE_UNVERIFIED_CAPTURE));
    // Export A records the hold first.
    let found = find_holds(&sealed, &reviewed.report().findings, &clones(dir.path()))
        .await
        .expect("the clone is at the commit");
    let first = state
        .recheck_holds()
        .sync(&id, &found, HOLD_TIME)
        .expect("recorded");
    assert_eq!(first.newly_held.len(), 1);
    // Export B syncs the same hold: nothing new and nothing released, yet its report must carry
    // the hold the store now holds.
    let out = crate::recheck_reviewed(&state, &id, &sealed, reviewed, &audit_req(false), false)
        .await
        .expect("no new hold refuses this attempt");
    let held = row(out.report(), "src/gone.ts", "AI-RAW-SQL");
    assert_eq!(held.captures[RECHECK_SINCE_CAPTURE], HOLD_TIME);
    assert!(held.captures.contains_key(EVIDENCE_UNVERIFIED_CAPTURE));
    assert_eq!(
        undecided_count(&out),
        1,
        "the gate refuses the undecided hold"
    );
}

#[tokio::test]
async fn a_semantic_row_under_a_floor_rule_id_is_model_written_for_the_not_reviewed_check() {
    let (dir, sha) = fixture();
    // The ledger records DET_RULE as Deterministic, but this row says the model produced it.
    let mut engine_row = det_row("src/skipped.ts", 1, "export const skipped = 1;");
    engine_row.captures.insert(
        crate::onboard::PRODUCED_TIER_CAPTURE.to_string(),
        "semantic".to_string(),
    );
    let sealed = sealed_with(vec![engine_row], Some(&sha), false);
    let out = recheck_for_client_export(&sealed, &clones(dir.path()))
        .await
        .expect("ok");
    let reason = hold_reason(&out, "src/skipped.ts", DET_RULE).expect("held");
    assert!(reason.contains("approximate"), "{reason}");
}

#[tokio::test]
async fn an_agent_finder_row_is_model_written_even_under_a_deterministic_rule_id() {
    let (dir, sha) = fixture();
    let mut finder_row = det_row("src/skipped.ts", 1, "export const skipped = 1;");
    finder_row.captures.insert(
        crate::ai_audit::agent_finder::reply::FINDER_PIECE_CAPTURE.to_string(),
        "p1".to_string(),
    );
    let sealed = sealed_with(vec![finder_row], Some(&sha), false);
    let out = recheck_for_client_export(&sealed, &clones(dir.path()))
        .await
        .expect("ok");
    assert!(hold_reason(&out, "src/skipped.ts", DET_RULE).is_some());
}

#[tokio::test]
async fn an_absorbed_place_on_a_not_reviewed_file_holds_a_model_row() {
    let (dir, sha) = fixture();
    let mut merged = model_row("src/db.ts", 1, "db.query(sql)");
    merged.also_locations = vec![MergedLocation::site(
        REPO,
        "src/skipped.ts",
        1,
        "AI-RAW-SQL",
        "export const skipped = 1;",
        false,
    )];
    let sealed = sealed_with(vec![merged], Some(&sha), false);
    let out = recheck_for_client_export(&sealed, &clones(dir.path()))
        .await
        .expect("ok");
    let held = row(&out, "src/db.ts", "AI-RAW-SQL");
    assert!(held.captures[EVIDENCE_UNVERIFIED_CAPTURE].contains("approximate"));
    assert_eq!(
        held.captures[EVIDENCE_UNVERIFIED_SITES_CAPTURE],
        "src/skipped.ts:1"
    );
}

#[tokio::test]
async fn an_absorbed_place_on_a_not_reviewed_file_leaves_a_deterministic_row_alone() {
    let (dir, sha) = fixture();
    let mut merged = det_row("src/db.ts", 1, "db.query(sql)");
    merged.also_locations = vec![MergedLocation::site(
        REPO,
        "src/skipped.ts",
        1,
        DET_RULE,
        "export const skipped = 1;",
        false,
    )];
    let sealed = sealed_with(vec![merged], Some(&sha), false);
    let out = recheck_for_client_export(&sealed, &clones(dir.path()))
        .await
        .expect("ok");
    assert_eq!(hold_reason(&out, "src/db.ts", DET_RULE), None);
}

// ── A hold outlives the export: decisions before it do not release it ────────────────────

fn decision(
    key: &str,
    at: &str,
    scope: camerata_api_types::decisions::Scope,
    inherited_from: Option<&str>,
    applies_to: Vec<String>,
) -> camerata_api_types::decisions::Decision {
    camerata_api_types::decisions::Decision {
        id: format!("d-{key}-{at}"),
        key: key.to_string(),
        state: camerata_api_types::decisions::DecisionState::Confirmed,
        reason: "read it".to_string(),
        scope,
        applies_to,
        except: Vec::new(),
        inherited_from: inherited_from.map(str::to_string),
        decided_by: "reviewer".to_string(),
        decided_at: at.to_string(),
        run_id: "insp-1".to_string(),
        engine_version: "0.0.0-test".to_string(),
        needed_me: None,
        sample_verdict: None,
        confirmed_by_client: None,
        revoked_at: None,
        ruling_scope: None,
        kept_own: Vec::new(),
        replaces: None,
    }
}

const BEFORE: &str = "2026-11-25T10:00:00Z";
const AFTER: &str = "2026-11-27T10:00:00Z";

/// A sealed report with one model row on an absent file, and the hold the re-check recorded for it
/// at [`HOLD_TIME`].
fn held_sealed() -> (SealedReport, String, BTreeMap<String, HoldRecord>) {
    let sealed = sealed_with(
        vec![model_row("src/gone.ts", 4, "db.query(sql)")],
        Some("0123456789abcdef0123456789abcdef01234567"),
        false,
    );
    let key = finding_key(row(&sealed, "src/gone.ts", "AI-RAW-SQL"));
    let holds = BTreeMap::from([(
        key.clone(),
        HoldRecord {
            since: HOLD_TIME.to_string(),
            path: "src/gone.ts".to_string(),
            reason: "the cited file src/gone.ts is not a regular file at the inspected commit"
                .to_string(),
            sites: Vec::new(),
        },
    )]);
    (sealed, key, holds)
}

fn reviewed_with(
    sealed: &SealedReport,
    decisions: &[camerata_api_types::decisions::Decision],
    holds: &BTreeMap<String, HoldRecord>,
) -> ReviewedReport {
    crate::report_export::apply_overlay(sealed, decisions, &[], &[]).with_recheck_holds(holds)
}

fn undecided_count(reviewed: &ReviewedReport) -> usize {
    crate::release_gate::evidence::undecided_unverified(&reviewed.report().findings, reviewed)
        .count()
}

#[test]
fn a_decision_made_before_the_hold_does_not_release_it() {
    let (sealed, key, holds) = held_sealed();
    let early = decision(
        &key,
        BEFORE,
        camerata_api_types::decisions::Scope::Site,
        None,
        Vec::new(),
    );
    let reviewed = reviewed_with(&sealed, &[early], &holds);
    assert_eq!(undecided_count(&reviewed), 1);
    let problems = crate::release_gate::evidence::unverified_without_decision(
        &reviewed.report().findings,
        &reviewed,
    );
    let message = &problems[0].message;
    assert!(message.contains("re-check at export"), "{message}");
    assert!(message.contains(HOLD_TIME), "{message}");
    assert!(!message.contains("quoted evidence"), "{message}");
}

#[test]
fn an_offset_time_decision_before_the_hold_does_not_release_it() {
    let (sealed, key, holds) = held_sealed();
    // 10:00 at +10:00 is 00:00 UTC, nine hours before HOLD_TIME, but sorts after it as a string.
    let early = decision(
        &key,
        "2026-11-26T10:00:00+10:00",
        camerata_api_types::decisions::Scope::Site,
        None,
        Vec::new(),
    );
    assert_eq!(
        undecided_count(&reviewed_with(&sealed, &[early], &holds)),
        1
    );
}

#[test]
fn a_decision_with_an_unreadable_time_does_not_release_a_hold() {
    let (sealed, key, holds) = held_sealed();
    let malformed = decision(
        &key,
        "not a time",
        camerata_api_types::decisions::Scope::Site,
        None,
        Vec::new(),
    );
    assert_eq!(
        undecided_count(&reviewed_with(&sealed, &[malformed], &holds)),
        1
    );
}

#[test]
fn a_decision_made_after_the_hold_releases_it() {
    let (sealed, key, holds) = held_sealed();
    let late = decision(
        &key,
        AFTER,
        camerata_api_types::decisions::Scope::Site,
        None,
        Vec::new(),
    );
    assert_eq!(undecided_count(&reviewed_with(&sealed, &[late], &holds)), 0);
}

#[test]
fn a_decision_made_at_the_moment_of_the_hold_does_not_release_it() {
    let (sealed, key, holds) = held_sealed();
    let same = decision(
        &key,
        HOLD_TIME,
        camerata_api_types::decisions::Scope::Site,
        None,
        Vec::new(),
    );
    assert_eq!(undecided_count(&reviewed_with(&sealed, &[same], &holds)), 1);
}

fn group_decisions(key: &str, at: &str) -> Vec<camerata_api_types::decisions::Decision> {
    use camerata_api_types::decisions::Scope;
    let node = "rule:AI-RAW-SQL";
    vec![
        decision(
            node,
            at,
            Scope::Node(node.to_string()),
            None,
            vec![key.to_string()],
        ),
        decision(
            key,
            at,
            Scope::Site,
            Some(&format!("d-{node}-{at}")),
            Vec::new(),
        ),
    ]
}

#[test]
fn a_group_decision_made_before_the_hold_does_not_release_it() {
    let (sealed, key, holds) = held_sealed();
    let reviewed = reviewed_with(&sealed, &group_decisions(&key, BEFORE), &holds);
    assert_eq!(undecided_count(&reviewed), 1);
}

#[test]
fn a_group_decision_made_after_the_hold_does_not_release_it() {
    let (sealed, key, holds) = held_sealed();
    let reviewed = reviewed_with(&sealed, &group_decisions(&key, AFTER), &holds);
    assert_eq!(
        undecided_count(&reviewed),
        1,
        "a place-wide answer never releases a hold; only a decision on the row by name does"
    );
}

#[test]
fn a_recorded_hold_shows_on_the_review_data_and_keeps_the_row_out_of_a_batch() {
    let (sealed, key, holds) = held_sealed();
    let reviewed = reviewed_with(&sealed, &[], &holds);
    let held = crate::release_gate::holds::hold_set(&reviewed);
    assert!(held.awaiting_a_ruling.contains(&key), "{held:?}");
    assert!(held.kept_out_of_a_batch.contains(&key), "{held:?}");
    assert!(held.reasons.contains_key(&key), "{held:?}");
    assert!(
        reviewed
            .review_level(row(reviewed.report(), "src/gone.ts", "AI-RAW-SQL"))
            .is_none(),
        "a held row is not engine verified"
    );
    // The same report with no hold: nothing is held.
    let clear = reviewed_with(&sealed, &[], &BTreeMap::new());
    assert!(crate::release_gate::holds::hold_set(&clear)
        .awaiting_a_ruling
        .is_empty());
}

#[test]
fn a_pre_hold_decision_keeps_the_row_out_of_the_batch_too() {
    let (sealed, key, holds) = held_sealed();
    let early = decision(
        &key,
        BEFORE,
        camerata_api_types::decisions::Scope::Site,
        None,
        Vec::new(),
    );
    let reviewed = reviewed_with(&sealed, &[early], &holds);
    let held = crate::release_gate::holds::hold_set(&reviewed);
    assert!(held.awaiting_a_ruling.contains(&key), "{held:?}");
}

#[tokio::test]
async fn the_review_data_of_a_project_reads_the_recorded_holds_without_a_clone() {
    let (sealed, key, _holds) = held_sealed();
    // No clone anywhere: the review screens read the store, not the source.
    let (state, id) = route_state(sealed.as_scan_report().clone(), None);
    let found = FoundHold {
        key: key.clone(),
        path: "src/gone.ts".to_string(),
        reason: "the cited file src/gone.ts is not a regular file at the inspected commit"
            .to_string(),
        sites: Vec::new(),
    };
    state
        .recheck_holds()
        .sync(&id, &[found], HOLD_TIME)
        .expect("recorded");
    let reviewed = reviewed_of(&state, &id, &sealed);
    let held = crate::release_gate::holds::hold_set(&reviewed);
    assert!(held.awaiting_a_ruling.contains(&key), "{held:?}");
}

// ── The hold store ───────────────────────────────────────────────────────────────────────

fn found(key: &str) -> FoundHold {
    FoundHold {
        key: key.to_string(),
        path: "src/gone.ts".to_string(),
        reason: "the cited file is not a regular file".to_string(),
        sites: Vec::new(),
    }
}

#[test]
fn a_hold_keeps_the_time_it_was_first_recorded_and_a_new_one_is_reported() {
    let store = RecheckHoldStore::new();
    let first = store
        .sync("p", &[found("k1")], "2026-11-26T09:00:00Z")
        .unwrap();
    assert_eq!(first.newly_held.len(), 1);
    let second = store
        .sync("p", &[found("k1"), found("k2")], "2026-11-26T10:00:00Z")
        .unwrap();
    assert_eq!(second.newly_held.len(), 1, "only the new key is new");
    assert_eq!(store.get("p")["k1"].since, "2026-11-26T09:00:00Z");
    assert_eq!(store.get("p")["k2"].since, "2026-11-26T10:00:00Z");
    let third = store
        .sync("p", &[found("k2")], "2026-11-26T11:00:00Z")
        .unwrap();
    assert_eq!(third.released, 1);
    assert!(!store.get("p").contains_key("k1"));
}

#[test]
fn a_hold_that_grows_a_new_place_or_a_new_reason_is_a_new_hold_with_a_new_time() {
    let store = RecheckHoldStore::new();
    store
        .sync("p", &[found("k1")], "2026-11-26T09:00:00Z")
        .unwrap();
    // A new absent absorbed place on the same row.
    let mut grown = found("k1");
    grown.sites = vec!["src/gone.ts:7".to_string()];
    let out = store
        .sync("p", &[grown.clone()], "2026-11-26T10:00:00Z")
        .unwrap();
    assert_eq!(out.newly_held.len(), 1, "a grown hold is reported as new");
    assert_eq!(store.get("p")["k1"].since, "2026-11-26T10:00:00Z");
    // The same again: nothing grew, the time stays.
    let out = store
        .sync("p", &[grown.clone()], "2026-11-26T11:00:00Z")
        .unwrap();
    assert!(out.newly_held.is_empty());
    assert_eq!(store.get("p")["k1"].since, "2026-11-26T10:00:00Z");
    // A place dropped from the hold is not growth.
    let out = store
        .sync("p", &[found("k1")], "2026-11-26T12:00:00Z")
        .unwrap();
    assert!(out.newly_held.is_empty());
    assert_eq!(store.get("p")["k1"].since, "2026-11-26T10:00:00Z");
    // A different reason is a different hold.
    let mut other = found("k1");
    other.reason = "another reason".to_string();
    let out = store.sync("p", &[other], "2026-11-26T13:00:00Z").unwrap();
    assert_eq!(out.newly_held.len(), 1);
    assert_eq!(store.get("p")["k1"].since, "2026-11-26T13:00:00Z");
}

#[test]
fn recorded_holds_survive_a_restart() {
    let dir = tempfile::tempdir().expect("temp dir");
    let store = RecheckHoldStore::at(dir.path().join("holds"));
    store.sync("proj-1", &[found("k1")], HOLD_TIME).unwrap();
    let reopened = RecheckHoldStore::at(dir.path().join("holds"));
    assert_eq!(reopened.get("proj-1")["k1"].since, HOLD_TIME);
    assert!(reopened.get("other").is_empty());
}

#[test]
fn a_hold_file_that_does_not_parse_is_moved_aside_and_its_holds_dropped() {
    let dir = tempfile::tempdir().expect("temp dir");
    let holds = dir.path().join("holds");
    std::fs::create_dir_all(&holds).expect("holds dir");
    let file = holds.join("proj-1.json");
    std::fs::write(&file, "{ not json").expect("write unparseable holds file");
    let store = RecheckHoldStore::at(holds.clone());
    assert!(
        store.get("proj-1").is_empty(),
        "a corrupt file records no holds"
    );
    assert!(!file.exists(), "the unparseable file is moved aside");
    assert!(
        holds.join("proj-1.json.corrupt").exists(),
        "it is kept as .json.corrupt"
    );
}

// ── Rows added by the reviewer are re-checked ────────────────────────────────────────────

#[tokio::test]
async fn a_finding_the_reviewer_added_is_rechecked_after_the_overlay() {
    let (dir, sha) = fixture();
    let sealed = sealed_with(
        vec![model_row("src/db.ts", 1, "db.query(sql)")],
        Some(&sha),
        false,
    );
    let added = crate::edits::AddedFinding {
        finding: model_row("src/ghost.ts", 2, "ghost()"),
        reason: "the engine missed it".to_string(),
        by: "reviewer".to_string(),
        at: BEFORE.to_string(),
        run_id: "insp-1".to_string(),
    };
    let reviewed = crate::report_export::apply_overlay(&sealed, &[], &[], &[added]);
    // The sealed rows alone are clean; the overlay's rows are not.
    assert!(find_holds(&sealed, &sealed.findings, &clones(dir.path()))
        .await
        .unwrap()
        .is_empty());
    let holds = find_holds(&sealed, &reviewed.report().findings, &clones(dir.path()))
        .await
        .unwrap();
    assert_eq!(holds.len(), 1);
    assert_eq!(holds[0].path, "src/ghost.ts");
}

// ── Classification, files, paths, coverage ───────────────────────────────────────────────

#[tokio::test]
async fn a_finder_row_under_the_dependency_rule_id_is_model_written() {
    let (dir, sha) = fixture();
    let mut finder_row = model_row("src/skipped.ts", 1, "export const skipped = 1;");
    finder_row.rule_id = crate::dep_audit::DEP_AUDIT_RULE_ID.to_string();
    finder_row.captures.insert(
        crate::ai_audit::agent_finder::reply::FINDER_PIECE_CAPTURE.to_string(),
        "p1".to_string(),
    );
    let mut dep_row = model_row("src/skipped.ts", 1, "export const skipped = 1;");
    dep_row.rule_id = crate::dep_audit::DEP_AUDIT_RULE_ID.to_string();
    let sealed = sealed_with(vec![finder_row, dep_row], Some(&sha), false);
    let found = find_holds(&sealed, &sealed.findings, &clones(dir.path()))
        .await
        .unwrap();
    assert_eq!(
        found.len(),
        1,
        "only the finder row is held; the dependency pass's own row is not: {found:?}"
    );
    assert!(found[0].reason.contains("approximate"));
}

fn fixture_with_link() -> (tempfile::TempDir, String) {
    let (dir, _sha) = fixture();
    std::os::unix::fs::symlink("app.ts", dir.path().join("src/link.ts")).expect("symlink");
    let sha = crate::test_git::commit_all(dir.path(), "add a link");
    (dir, sha)
}

#[tokio::test]
async fn a_link_a_directory_and_a_trailing_slash_directory_are_not_files() {
    let (dir, sha) = fixture_with_link();
    let sealed = sealed_with(
        vec![
            model_row("src/link.ts", 1, "x"),
            model_row("src", 1, "x"),
            model_row("src/", 1, "x"),
            model_row("src/app.ts", 1, "export const app = 1;"),
        ],
        Some(&sha),
        false,
    );
    let out = recheck_for_client_export(&sealed, &clones(dir.path()))
        .await
        .expect("ok");
    for path in ["src/link.ts", "src", "src/"] {
        let reason = hold_reason(&out, path, "AI-RAW-SQL").unwrap_or_else(|| panic!("{path}"));
        assert!(reason.contains("not a regular file"), "{path}: {reason}");
    }
    assert_eq!(hold_reason(&out, "src/app.ts", "AI-RAW-SQL"), None);
}

#[tokio::test]
async fn only_the_defined_placeholders_skip_the_check() {
    let (dir, sha) = fixture();
    let sealed = sealed_with(
        vec![
            model_row("(repo)", 0, "a"),
            model_row("(scan preview)", 0, "b"),
            model_row("(unknown lockfile)", 0, "c"),
            model_row("(somewhere else)", 0, "d"),
        ],
        Some(&sha),
        false,
    );
    let out = recheck_for_client_export(&sealed, &clones(dir.path()))
        .await
        .expect("ok");
    for path in ["(repo)", "(scan preview)", "(unknown lockfile)"] {
        assert_eq!(hold_reason(&out, path, "AI-RAW-SQL"), None, "{path}");
    }
    assert!(
        hold_reason(&out, "(somewhere else)", "AI-RAW-SQL").is_some(),
        "any other parenthesised path is checked like a file"
    );
}

#[tokio::test]
async fn a_report_with_no_finder_coverage_holds_its_model_rows_with_the_approximation_reason() {
    let (dir, sha) = fixture();
    let sealed = sealed_with(
        vec![
            model_row("src/db.ts", 1, "db.query(sql)"),
            det_row("src/app.ts", 1, "export const app = 1;"),
        ],
        Some(&sha),
        false,
    );
    // The same report as an Engine-finder run leaves it: rules recorded, no finder coverage.
    let sealed = sealed.overlaid(|r| {
        let mut ledger = crate::scan_ledger::ScanLedger::new();
        ledger.record_rule(REPO, DET_RULE, RuleTier::Deterministic, true, None, 1, 1);
        r.ledger = ledger;
    });
    let out = recheck_for_client_export(&sealed, &clones(dir.path()))
        .await
        .expect("ok");
    let reason = hold_reason(&out, "src/db.ts", "AI-RAW-SQL").expect("held, never skipped");
    assert!(reason.contains("approximate"), "{reason}");
    assert!(reason.contains("no record of which files"), "{reason}");
    assert_eq!(
        hold_reason(&out, "src/app.ts", DET_RULE),
        None,
        "a deterministic row is not held for the missing coverage"
    );
}

#[test]
fn marking_extends_the_absorbed_places_a_row_already_carries() {
    let mut row = model_row("src/db.ts", 1, "db.query(sql)");
    row.captures.insert(
        EVIDENCE_UNVERIFIED_SITES_CAPTURE.to_string(),
        "src/a.ts:1".to_string(),
    );
    let key = finding_key(&row);
    let holds = BTreeMap::from([(
        key,
        HoldRecord {
            since: HOLD_TIME.to_string(),
            path: "src/db.ts".to_string(),
            reason: "why".to_string(),
            sites: vec!["src/gone.ts:7".to_string()],
        },
    )]);
    let mut rows = vec![row];
    mark_rows(&mut rows, &holds);
    assert_eq!(
        rows[0].captures[EVIDENCE_UNVERIFIED_SITES_CAPTURE],
        "src/a.ts:1\nsrc/gone.ts:7"
    );
    assert_eq!(rows[0].captures[RECHECK_SINCE_CAPTURE], HOLD_TIME);
}

#[tokio::test]
async fn a_birth_marked_model_row_with_no_finder_coverage_is_left_to_the_scans_own_check() {
    let (dir, sha) = fixture();
    let mut marked = model_row("src/app.ts", 1, "app");
    marked.captures.insert(
        crate::onboard::evidence_check::MODEL_WRITTEN_CAPTURE.to_string(),
        "1".to_string(),
    );
    let unmarked = model_row("src/db.ts", 1, "db.query(sql)");
    let sealed = sealed_with(vec![marked, unmarked], Some(&sha), false);
    let sealed = sealed.overlaid(|r| {
        let mut ledger = crate::scan_ledger::ScanLedger::new();
        ledger.record_rule(REPO, DET_RULE, RuleTier::Deterministic, true, None, 1, 1);
        r.ledger = ledger;
    });
    let out = recheck_for_client_export(&sealed, &clones(dir.path()))
        .await
        .expect("ok");
    assert_eq!(hold_reason(&out, "src/app.ts", "AI-RAW-SQL"), None);
    assert!(hold_reason(&out, "src/db.ts", "AI-RAW-SQL").is_some());
}

// ── The quoted code at the commit ────────────────────────────────────────────────────────

/// The holds of `rows` in the fixture repository plus `extra` files, re-checked at its commit.
async fn holds_with_files(extra: &[(&str, &str)], rows: Vec<Finding>) -> Vec<FoundHold> {
    let (dir, mut sha) = fixture();
    for (path, text) in extra {
        crate::test_git::write_file(dir.path(), path, text);
        sha = crate::test_git::commit_all(dir.path(), "one more file");
    }
    let sealed = sealed_with(rows, Some(&sha), false);
    find_holds(&sealed, &sealed.findings, &clones(dir.path()))
        .await
        .expect("the clone is at the commit")
}

#[tokio::test]
async fn a_row_whose_quote_is_not_in_the_file_is_held_and_says_so() {
    for row in [
        model_row("src/db.ts", 1, "db.exec(other)"),
        det_row("src/db.ts", 1, "db.exec(other)"),
    ] {
        let holds = holds_with_files(&[], vec![row]).await;
        assert_eq!(holds.len(), 1, "{holds:?}");
        assert!(
            holds[0].reason.contains("quoted snippet was not found")
                && holds[0].reason.contains("at the inspected commit"),
            "{holds:?}"
        );
    }
}

#[tokio::test]
async fn a_row_whose_quote_is_far_from_its_line_is_held_and_one_near_it_is_not() {
    let text = "export const q = db.query(sql);\n".to_string() + &"\n".repeat(20);
    let extra = [("src/long.ts", text.as_str())];
    let far = holds_with_files(&extra, vec![model_row("src/long.ts", 15, "db.query(sql)")]).await;
    assert_eq!(far.len(), 1, "{far:?}");
    assert!(far[0].reason.contains("of line 15"), "{far:?}");
    let near = holds_with_files(&extra, vec![model_row("src/long.ts", 3, "db.query(sql)")]).await;
    assert!(near.is_empty(), "{near:?}");
}

#[tokio::test]
async fn a_row_that_quotes_no_code_is_not_held_for_its_quote() {
    let mut dependency = model_row("src/db.ts", 1, "left-pad@1.0.0");
    dependency.rule_id = crate::dep_audit::DEP_AUDIT_RULE_ID.to_string();
    let holds = holds_with_files(
        &[],
        vec![
            model_row("src/db.ts", 0, "no error handler anywhere"),
            model_row("src/app.ts", 1, ""),
            dependency,
        ],
    )
    .await;
    assert!(holds.is_empty(), "{holds:?}");
}

/// A stored snippet has its secrets masked and the file at the commit does not.
#[tokio::test]
async fn a_quote_with_a_masked_secret_matches_the_raw_line_at_the_commit() {
    let line = format!(
        "const key = \"{}{}\";",
        "ghp_",
        "a1B2c3D4e5F6g7H8i9J0".repeat(2)
    );
    let masked = crate::onboard::redact::snippet_from_line(&line, 400);
    assert_ne!(masked, line, "the fixture's line holds a secret");
    let holds = holds_with_files(
        &[("src/key.ts", &format!("{line}\n"))],
        vec![model_row("src/key.ts", 1, &masked)],
    )
    .await;
    assert!(holds.is_empty(), "{holds:?}");
}

#[tokio::test]
async fn a_quote_in_a_utf16_file_is_read_as_the_scan_reads_it() {
    let (dir, _) = fixture();
    let mut bytes = vec![0xFF, 0xFE];
    for unit in "export const wide = 1;\n".encode_utf16() {
        bytes.extend(unit.to_le_bytes());
    }
    std::fs::write(dir.path().join("src/wide.ts"), bytes).unwrap();
    let sha = crate::test_git::commit_all(dir.path(), "a UTF-16 file");
    let sealed = sealed_with(
        vec![model_row("src/wide.ts", 1, "export const wide = 1;")],
        Some(&sha),
        false,
    );
    let holds = find_holds(&sealed, &sealed.findings, &clones(dir.path()))
        .await
        .unwrap();
    assert!(holds.is_empty(), "{holds:?}");
}

#[tokio::test]
async fn a_row_on_a_file_too_large_to_read_is_held_and_says_so() {
    let size = usize::try_from(evidence_check::MAX_EVIDENCE_FILE_BYTES).unwrap();
    let text = format!("export const big = 1;\n{}", "\n".repeat(size));
    let holds = holds_with_files(
        &[("src/big.ts", &text)],
        vec![model_row("src/big.ts", 1, "export const big = 1;")],
    )
    .await;
    assert_eq!(holds.len(), 1, "{holds:?}");
    assert!(holds[0].reason.contains("too large"), "{holds:?}");
}

#[tokio::test]
async fn a_row_the_scan_marked_for_its_quote_gets_no_second_hold_and_one_marked_for_a_place_does() {
    let marked = |why: String| {
        let mut f = model_row("src/db.ts", 1, "db.exec(other)");
        f.captures
            .insert(EVIDENCE_UNVERIFIED_CAPTURE.to_string(), why);
        f
    };
    let same = holds_with_files(&[], vec![marked(evidence_check::quote_reason(1))]).await;
    assert!(same.is_empty(), "{same:?}");
    let other = marked(evidence_check::ABSORBED_SITE_REASON.to_string());
    let other = holds_with_files(&[], vec![other]).await;
    assert_eq!(
        other.len(),
        1,
        "the scan said nothing about the row's own quote"
    );
}

#[tokio::test]
async fn an_absorbed_place_whose_quote_is_not_in_its_file_holds_the_row_and_names_the_place() {
    let with_place = |consequence: bool| {
        let mut f = model_row("src/db.ts", 1, "db.query(sql)");
        f.also_locations = vec![
            MergedLocation::site(REPO, "src/app.ts", 1, "AI-RAW-SQL", "app = 1", false),
            MergedLocation::site(REPO, "src/app.ts", 2, "AI-RAW-SQL", "gone()", consequence),
        ];
        f
    };
    let holds = holds_with_files(&[], vec![with_place(false)]).await;
    assert_eq!(holds.len(), 1, "{holds:?}");
    assert_eq!(holds[0].reason, evidence_check::ABSORBED_SITE_REASON);
    assert_eq!(holds[0].sites, vec!["src/app.ts:2".to_string()]);
    // A consequence describes an impact: it quotes no code.
    let holds = holds_with_files(&[], vec![with_place(true)]).await;
    assert!(holds.is_empty(), "{holds:?}");
}

#[tokio::test]
async fn two_rows_with_one_site_key_give_one_hold() {
    let mut a = model_row("src/gone.ts", 4, "db.query(sql)");
    a.site_key = "one-key".to_string();
    let mut b = model_row("src/db.ts", 1, "db.exec(other)");
    b.site_key = "one-key".to_string();
    let (dir, sha) = fixture();
    let sealed = sealed_with(Vec::new(), Some(&sha), false);
    let holds = find_holds(&sealed, &[a, b], &clones(dir.path()))
        .await
        .unwrap();
    assert_eq!(holds.len(), 1, "{holds:?}");
    assert!(holds[0].reason.contains("src/gone.ts"), "{holds:?}");
}

// ── Rows the scan's own check never saw, and places in another repository ────────────────

/// Issue #559, gap 2: the rows added after the scan's evidence check.
#[tokio::test]
async fn a_dependency_a_runtime_and_a_convention_row_on_a_missing_file_are_held() {
    use camerata_api_types::audit::{ConventionObservedKind, FindingKind};
    let with_rule = |rule: &str| {
        let mut f = model_row("gone.lock", 0, "left-pad@1.0.0");
        f.rule_id = rule.to_string();
        f
    };
    let mut convention = model_row("gone.lock", 6, "uses a repository layer everywhere");
    convention.kind = Some(FindingKind::ConventionObserved(ConventionObservedKind {
        convention_option_id: "repo".to_string(),
        convention_label: "Repository layer".to_string(),
        standard_source: None,
        differs_from_default: None,
        other_places: 0,
        open_places: 0,
        checked_places: None,
    }));
    for row in [
        with_rule(crate::dep_audit::DEP_AUDIT_RULE_ID),
        with_rule(crate::runtime_audit::EOL_RULE_ID),
        with_rule(crate::runtime_audit::VULN_RULE_ID),
        convention,
    ] {
        let rule = row.rule_id.clone();
        let holds = holds_with_files(&[], vec![row]).await;
        assert_eq!(holds.len(), 1, "{rule}: {holds:?}");
        assert!(holds[0].reason.contains("gone.lock"), "{rule}: {holds:?}");
    }
}

/// Issue #559, gap 3: a place in another repository is read in that repository, at its commit.
#[tokio::test]
async fn a_place_in_another_repository_is_checked_against_that_repository() {
    const OTHER: &str = "acme/web";
    let (dir, sha) = fixture();
    let other = tempfile::tempdir().unwrap();
    let other_sha =
        crate::test_git::init_repo(other.path(), &[("src/page.ts", "export const page = 1;\n")]);
    let report = |path: &str, snippet: &str, not_reviewed: &[&str]| {
        let mut f = model_row("src/db.ts", 1, "db.query(sql)");
        f.also_locations = vec![MergedLocation::site(
            OTHER,
            path,
            1,
            "AI-RAW-SQL",
            snippet,
            false,
        )];
        let mut report = stored_report(vec![f], &sha);
        report.provenance.audited_refs.push(AuditedRef {
            repo: OTHER.to_string(),
            sha: Some(other_sha.clone()),
            branch: Some("main".to_string()),
            ..AuditedRef::default()
        });
        report.ledger.record_finder_coverage(
            OTHER,
            [FinderPieceCoverage {
                piece: "p1".to_string(),
                not_reviewed_files: not_reviewed.iter().map(|p| p.to_string()).collect(),
                ..FinderPieceCoverage::default()
            }],
        );
        report.seal()
    };
    let both = RepoClones::from_sources([
        (REPO.to_string(), dir.path().to_path_buf()),
        (OTHER.to_string(), other.path().to_path_buf()),
    ]);
    let good = "export const page = 1;";
    let cases: [(&str, SealedReport, Option<&str>); 4] = [
        ("there and reviewed", report("src/page.ts", good, &[]), None),
        // The row's own repository holds this file; the place's does not.
        (
            "missing",
            report("src/app.ts", "export const app = 1;", &[]),
            Some("not a regular file"),
        ),
        (
            "another quote",
            report("src/page.ts", "export const app = 1;", &[]),
            Some("quoted snippet"),
        ),
        (
            "not reviewed",
            report("src/page.ts", good, &["src/page.ts"]),
            Some("not reviewed"),
        ),
    ];
    for (name, sealed, held) in cases {
        let holds = find_holds(&sealed, &sealed.findings, &both).await.unwrap();
        let reason = holds.first().map(|h| h.reason.as_str());
        match held {
            None => assert_eq!(reason, None, "{name}"),
            Some(why) => assert!(
                reason.is_some_and(|r| r.contains(why)),
                "{name}: {reason:?}"
            ),
        }
    }
    // With no clone of the other repository the export is refused and names it.
    let sealed = report("src/page.ts", good, &[]);
    let refused = refusal(&sealed, &clones(dir.path())).await;
    assert!(refused.to_string().contains(OTHER), "{refused}");
}

// ── The report an export returns holds the rows it checked ───────────────────────────────

#[tokio::test]
async fn the_package_route_holds_a_row_whose_quote_no_longer_matches_the_code() {
    let (dir, sha) = fixture();
    let rows = vec![model_row("src/db.ts", 1, "db.exec(other)")];
    let (state, id) = route_state(stored_report(rows, &sha), Some(dir.path()));
    for gate in ["evidence_recheck_hold", "release"] {
        let resp = crate::export_product(
            axum::extract::State(state.clone()),
            axum::extract::Path(id.clone()),
            axum::extract::Query(Default::default()),
            request(HashMap::new()),
        )
        .await;
        let (status, body) = body_json(resp).await;
        assert_eq!(status, axum::http::StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(body["gate"], gate, "{body}");
    }
}

/// A finding the reviewer adds while an export runs was not checked by it, so the report that
/// export releases does not hold it.
#[tokio::test]
async fn a_row_added_after_the_recheck_started_is_not_in_the_report_it_returns() {
    let (dir, sha) = fixture();
    let sealed = sealed_with(
        vec![model_row("src/db.ts", 1, "db.query(sql)")],
        Some(&sha),
        false,
    );
    let (state, id) = route_state(sealed.as_scan_report().clone(), Some(dir.path()));
    let reviewed = reviewed_of(&state, &id, &sealed);
    state
        .edits
        .add_finding(
            &id,
            crate::edits::AddedFinding {
                finding: Finding {
                    kind: Some(camerata_api_types::audit::FindingKind::Defect),
                    ..model_row("src/ghost.ts", 2, "ghost()")
                },
                reason: "the engine missed it".to_string(),
                by: "reviewer".to_string(),
                at: BEFORE.to_string(),
                run_id: "insp-1".to_string(),
            },
        )
        .expect("the finding is stored");
    let out = crate::recheck_reviewed(&state, &id, &sealed, reviewed, &audit_req(false), false)
        .await
        .expect("the row that was checked is fine");
    let paths: Vec<&str> = out
        .report()
        .findings
        .iter()
        .map(|f| f.path.as_str())
        .collect();
    assert_eq!(paths, ["src/db.ts"], "only the rows that were checked");
}

/// Fourteen rules of the library are named `AI-` too. For them the ledger says who checked, as for
/// every library rule; a made-up name is the model's, whatever the ledger says.
#[test]
fn only_a_made_up_ai_name_says_that_a_model_wrote_the_row() {
    let library_rule = "AI-APP-NO-DANGEROUS-SETTINGS-1";
    assert!(!crate::rule_fit::names_no_library_rule(library_rule));
    let row_of = |rule: &str| Finding {
        rule_id: rule.to_string(),
        ..model_row("src/db.ts", 1, "db.query(sql)")
    };
    let checked: BTreeSet<String> = [library_rule, "AI-RAW-SQL"].map(String::from).into();
    assert!(is_deterministic(&row_of(library_rule), &checked));
    assert!(!is_deterministic(&row_of("AI-RAW-SQL"), &checked));
    // Judged by the reviewer only: no deterministic tier in the ledger, so a model wrote it.
    assert!(!is_deterministic(&row_of(library_rule), &BTreeSet::new()));
}

/// Dependencies and runtimes are judged by their own passes and by nothing else, so such a row is
/// no text of a model, also when the ledger does not list its rule.
#[test]
fn a_row_of_a_dependency_or_a_runtime_is_no_text_of_a_model() {
    let nothing = BTreeSet::new();
    for rule in [
        crate::dep_audit::DEP_AUDIT_RULE_ID,
        crate::runtime_audit::EOL_RULE_ID,
        crate::runtime_audit::VULN_RULE_ID,
    ] {
        let row = Finding {
            rule_id: rule.to_string(),
            ..model_row("package.json", 1, "\"node\": \"14\"")
        };
        let unmarked = Finding {
            captures: Default::default(),
            ..row.clone()
        };
        assert!(is_deterministic(&unmarked, &nothing), "{rule}");
        let mut by_model = unmarked;
        by_model.captures.insert(
            crate::onboard::PRODUCED_TIER_CAPTURE.to_string(),
            "semantic".to_string(),
        );
        assert!(
            !is_deterministic(&by_model, &nothing),
            "{rule}: a model wrote it"
        );
    }
}
