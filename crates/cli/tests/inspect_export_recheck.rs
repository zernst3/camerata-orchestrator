//! The headless client export re-checks each finding's evidence against the clone at the inspected
//! commit (#559), the same re-check the server's export routes run
//! (`camerata_server::export_recheck`). A refusal needs no Typst: the re-check and the release
//! gate's held-row checks run before the PDF is compiled.

use camerata::inspect_cmd::{release_product_export, InspectError};
use camerata_server::export_recheck::RepoClones;
use camerata_server::onboard::{AuditedRef, Finding, ScanProvenance, ScanReport};

const REPO: &str = "fixture/recheck";
const CLIENT: &str = "Example Client Ltd";

fn row(path: &str, line: usize) -> Finding {
    serde_json::from_value(serde_json::json!({
        "repo": REPO,
        "path": path,
        "line": line,
        "rule_id": "AI-RAW-SQL",
        "severity": "low",
        "snippet": "export const q = db.query(sql);",
        "detail": "Raw SQL: built from input.",
    }))
    .expect("a Finding deserializes from its required fields")
}

fn report(rows: Vec<Finding>, sha: &str) -> camerata_server::onboard::SealedReport {
    let repos = vec![REPO.to_string()];
    let mut report = ScanReport::gated(&repos);
    report.gated = false;
    report.message = None;
    report.files_scanned = 2;
    report.findings = rows;
    report.provenance = ScanProvenance {
        audited_refs: vec![AuditedRef {
            repo: REPO.to_string(),
            sha: Some(sha.to_string()),
            branch: Some("main".to_string()),
            dirty: false,
            ..AuditedRef::default()
        }],
        camerata_version: env!("CARGO_PKG_VERSION").to_string(),
        started_at: "2026-01-01T00:00:00Z".to_string(),
        finished_at: "2026-01-01T00:05:00Z".to_string(),
        ..Default::default()
    };
    // The fixture's row carries an invented id; the run compared it with the library and found
    // no fit, so the report is complete and the gate accepts its base form.
    let mut fit = camerata_server::rule_fit::RuleFitBlock::default();
    fit.set(camerata_server::rule_fit::RuleFitDecision {
        invented_id: "AI-RAW-SQL".to_string(),
        outcome: camerata_server::rule_fit::FitOutcome::NoFit,
        rule_id: String::new(),
        proposed: String::new(),
        reason: "no listed rule fits (test fixture)".to_string(),
        by: camerata_server::rule_fit::FitBy::Engine,
        model: String::new(),
        effort: String::new(),
    });
    report.ledger.record_rule_fit(fit);
    // The finder reviewed every file, so a model-written row is in the admitted set and only its
    // file and its quote are left to check.
    report.ledger.record_finder_coverage(
        REPO,
        [camerata_server::scan_ledger::FinderPieceCoverage {
            piece: "p1".to_string(),
            ..Default::default()
        }],
    );
    report.seal()
}

fn clone_with_commit() -> (tempfile::TempDir, String) {
    let dir = tempfile::tempdir().expect("temp dir");
    let sha = camerata_server::test_git::init_repo(
        dir.path(),
        &[("src/db.ts", "export const q = db.query(sql);\n")],
    );
    (dir, sha)
}

#[tokio::test]
async fn a_client_export_with_no_clone_is_refused_naming_the_repository() {
    let (_dir, sha) = clone_with_commit();
    let sealed = report(vec![row("src/db.ts", 1)], &sha);
    let err = release_product_export(
        &sealed,
        None,
        &Default::default(),
        None,
        CLIENT,
        false,
        &RepoClones::none(),
        &[],
    )
    .await
    .expect_err("no clone must refuse a client export");
    match err {
        InspectError::Failed(message) => {
            assert!(message.contains("could not be re-checked"), "{message}");
            assert!(message.contains(REPO), "{message}");
        }
        other => panic!("expected the re-check refusal, got {other}"),
    }
}

#[tokio::test]
async fn a_client_export_with_the_clone_at_another_commit_is_refused() {
    let (dir, sha) = clone_with_commit();
    camerata_server::test_git::write_file(dir.path(), "src/new.ts", "export const n = 1;\n");
    camerata_server::test_git::commit_all(dir.path(), "later");
    let sealed = report(vec![row("src/db.ts", 1)], &sha);
    let clones = RepoClones::from_sources([(REPO.to_string(), dir.path().to_path_buf())]);
    let err = release_product_export(
        &sealed,
        None,
        &Default::default(),
        None,
        CLIENT,
        false,
        &clones,
        &[],
    )
    .await
    .expect_err("a clone at another commit must refuse");
    assert!(err.to_string().contains("the clone is at"), "{err}");
}

#[tokio::test]
async fn a_client_export_holds_a_row_on_a_file_absent_at_the_commit() {
    let (dir, sha) = clone_with_commit();
    let sealed = report(vec![row("src/gone.ts", 4)], &sha);
    let clones = RepoClones::from_sources([(REPO.to_string(), dir.path().to_path_buf())]);
    let err = release_product_export(
        &sealed,
        None,
        &Default::default(),
        None,
        CLIENT,
        false,
        &clones,
        &[],
    )
    .await
    .expect_err("a held row with no reviewer decision must refuse the export");
    match err {
        InspectError::ReleaseBlocked(failure) => {
            assert!(
                failure.to_string().contains("src/gone.ts line 4"),
                "{failure}"
            );
            assert!(
                failure
                    .to_string()
                    .contains("is not a regular file at the inspected commit"),
                "{failure}"
            );
        }
        other => panic!("expected the release gate's refusal, got {other}"),
    }
}

#[tokio::test]
async fn a_client_export_holds_a_row_whose_quote_is_not_in_the_file_at_the_commit() {
    let (dir, sha) = clone_with_commit();
    let mut stale = row("src/db.ts", 1);
    stale.snippet = "export const q = db.exec(other);".to_string();
    let sealed = report(vec![stale], &sha);
    let clones = RepoClones::from_sources([(REPO.to_string(), dir.path().to_path_buf())]);
    let err = release_product_export(
        &sealed,
        None,
        &Default::default(),
        None,
        CLIENT,
        false,
        &clones,
        &[],
    )
    .await
    .expect_err("a held row with no reviewer decision must refuse the export");
    match err {
        InspectError::ReleaseBlocked(failure) => {
            assert!(
                failure.to_string().contains("quoted snippet was not found"),
                "{failure}"
            );
        }
        other => panic!("expected the release gate's refusal, got {other}"),
    }
}

/// The client's name goes into the package's punctuation on this route too: a dash in it never
/// refuses a package after the run was paid for.
#[tokio::test]
async fn a_dash_in_the_clients_name_does_not_refuse_the_package() {
    let (dir, sha) = clone_with_commit();
    let sealed = report(vec![row("src/db.ts", 1)], &sha);
    let clones = RepoClones::from_sources([(REPO.to_string(), dir.path().to_path_buf())]);
    let result = release_product_export(
        &sealed,
        None,
        &Default::default(),
        None,
        "Smith\u{2013}Jones \u{d7} Partners",
        false,
        &clones,
        &[],
    )
    .await;
    // A zip, or on a machine without Typst its error: never the check of a client file's text.
    if let Err(e) = result {
        let e = e.to_string();
        assert!(!e.contains("dash") && !e.contains("multiplication"), "{e}");
    }
}

#[tokio::test]
async fn an_internal_export_is_not_rechecked() {
    let (_dir, sha) = clone_with_commit();
    let sealed = report(vec![row("src/db.ts", 1)], &sha);
    // No clone at all: a client export would be refused. An internal one is not re-checked, so
    // whatever it returns (a zip, or a Typst error on a machine without Typst) is not the refusal.
    let result = release_product_export(
        &sealed,
        None,
        &Default::default(),
        None,
        CLIENT,
        true,
        &RepoClones::none(),
        &[],
    )
    .await;
    if let Err(e) = result {
        assert!(!e.to_string().contains("could not be re-checked"), "{e}");
    }
}

/// The client path cannot skip the re-check: the clones are a required argument of both export
/// entry points, and the real run passes the clones of its own sources. A call site that passed
/// nothing would not compile; these pins fail if the parameter turns optional again or the run
/// stops passing its sources.
#[test]
fn the_export_entry_points_require_the_clones_and_the_real_run_passes_its_sources() {
    let source = include_str!("../src/inspect_cmd.rs");
    for entry in [
        "pub async fn build_product_export_bytes(",
        "pub async fn release_product_export(",
    ] {
        let start = source
            .find(entry)
            .unwrap_or_else(|| panic!("{entry} exists"));
        let signature = &source[start..start + source[start..].find(") ->").unwrap()];
        assert!(
            signature.contains("clones: &camerata_server::export_recheck::RepoClones"),
            "{entry} must require the clones: {signature}"
        );
        assert!(
            !signature.contains("Option<&camerata_server::export_recheck"),
            "{signature}"
        );
    }
    let call = source
        .find("let released = match release_product_export(")
        .expect("the real run exports through release_product_export");
    let call = &source[call..call + 600];
    assert!(
        call.contains("RepoClones::from_sources(sources.iter().cloned())"),
        "the real run passes its own sources: {call}"
    );
    assert!(!call.contains("RepoClones::none()"), "{call}");
}
