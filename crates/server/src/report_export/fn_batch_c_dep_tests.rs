//! False-negative audit, Batch C, M9 to M12: the dependency section never reads clean when it
//! was not fully checked, never buries an advisory by merging it with another, and never rates
//! an advisory it cannot score as medium without saying so.

use std::collections::HashMap;
use std::path::Path;

use super::tests::{empty_opts, finding, report_with};
use super::*;
use crate::dep_audit::parse_osv_json;
use crate::onboard::CoverageNote;

/// One package with two advisories at the same version in one lockfile.
fn two_advisories_one_package() -> &'static str {
    r#"{"results":[{"source":{"path":"/w/Cargo.lock","type":"lockfile"},
      "packages":[{"package":{"name":"time","version":"0.1.45","ecosystem":"crates.io"},
      "vulnerabilities":[
        {"id":"RUSTSEC-2020-0071","summary":"first","database_specific":{"severity":"HIGH"}},
        {"id":"RUSTSEC-2021-0001","summary":"second","database_specific":{"severity":"HIGH"}}
      ]}]}]}"#
}

/// The rows as the pipeline hands them on: keyed, so the two advisories (one snippet, one
/// file) are told apart by the ordinal in their site key, in advisory-id order.
fn dep_rows() -> Vec<crate::onboard::Finding> {
    let mut rows =
        parse_osv_json("acme/api", Path::new("/w"), two_advisories_one_package()).unwrap();
    crate::inspections::backfill_site_keys(&mut rows);
    rows
}

fn false_positive() -> DispositionWire {
    DispositionWire {
        state: "FalsePositive".to_string(),
        reason: "not reachable".to_string(),
        bucket: String::new(),
        confirmed_by_client: false,
    }
}

// ── M9: two advisories on one package are two findings ───────────────────────────────────────

#[test]
fn each_dependency_row_records_its_advisory_id() {
    let rows = dep_rows();
    assert_eq!(rows.len(), 2);
    assert_eq!(
        rows[0].captures.get("advisory").map(String::as_str),
        Some("RUSTSEC-2020-0071")
    );
    assert_eq!(
        rows[1].captures.get("advisory").map(String::as_str),
        Some("RUSTSEC-2021-0001")
    );
}

#[test]
fn two_advisories_on_one_package_version_have_different_keys() {
    let rows = dep_rows();
    assert_eq!(rows[0].snippet, rows[1].snippet);
    assert_ne!(finding_key(&rows[0]), finding_key(&rows[1]));
}

#[test]
fn a_row_that_is_not_a_dependency_advisory_ignores_a_capture_of_the_same_name() {
    let f = finding("RULE-X", "src/a.rs", 7, "high");
    // The exact bytes of an ordinary row's key: repo, path, fingerprint of rule and snippet,
    // ordinal; no line.
    assert_eq!(
        finding_key(&f),
        "owner/repo\u{0}src/a.rs\u{0}66dd93459448b64b\u{0}0"
    );
    // A non-dependency row with an unrelated capture of the same name keeps its key.
    let mut g = f.clone();
    g.captures.insert("advisory".to_string(), "X".to_string());
    assert_eq!(finding_key(&g), finding_key(&f));
    // Also once the rows are keyed the way the pipeline keys them: the capture does not decide
    // the ordinal of a row that is not a dependency advisory.
    let mut keyed = vec![f.clone()];
    crate::inspections::backfill_site_keys(&mut keyed);
    let mut keyed_g = vec![g];
    crate::inspections::backfill_site_keys(&mut keyed_g);
    assert_eq!(finding_key(&keyed_g[0]), finding_key(&keyed[0]));
    assert_eq!(finding_key(&keyed[0]), finding_key(&f));
}

#[test]
fn marking_one_advisory_a_false_positive_leaves_the_other_in_the_report() {
    let rows = dep_rows();
    let mut dispositions = HashMap::new();
    dispositions.insert(finding_key(&rows[0]), false_positive());
    let mut report = report_with(Vec::new(), Vec::new());
    report.findings = rows;
    let json = build_report_json(
        &crate::report_export::ReviewedReport::unreviewed(&report.seal(), &dispositions),
        None,
        &empty_opts(),
    );
    assert_eq!(
        json.dependency_snapshot.rows.len(),
        1,
        "{:?}",
        json.dependency_snapshot
    );
    assert!(json.dependency_snapshot.rows[0]
        .advisory
        .contains("RUSTSEC-2021-0001"));
    assert!(!json.dependency_snapshot.clean);
}

// ── M11: clean means checked ─────────────────────────────────────────────────────────────────

fn osv_note(message: &str) -> CoverageNote {
    CoverageNote {
        tool_failed: false,
        repo: None,
        tool: "osv-scanner".to_string(),
        message: message.to_string(),
    }
}

fn clean_report_with_note(note: Option<CoverageNote>) -> crate::onboard::ScanReport {
    let mut report = report_with(
        vec![finding("SEC-NO-HARDCODED-SECRETS-1", "src/a.rs", 1, "high")],
        vec!["SEC-NO-HARDCODED-SECRETS-1"],
    );
    report.coverage_notes.extend(note);
    report
}

#[test]
fn no_rows_and_no_note_is_clean() {
    let json = build_report_json(
        &crate::report_export::ReviewedReport::unreviewed(
            &clean_report_with_note(None).seal(),
            &HashMap::new(),
        ),
        None,
        &empty_opts(),
    );
    assert!(json.dependency_snapshot.clean);
    assert!(json.whats_healthy.dependency_clean);
}

#[test]
fn a_dependency_audit_that_did_not_run_is_not_clean() {
    let note = osv_note("dependency audit (osv-scanner) did not run: no network");
    let json = build_report_json(
        &crate::report_export::ReviewedReport::unreviewed(
            &clean_report_with_note(Some(note)).seal(),
            &HashMap::new(),
        ),
        None,
        &empty_opts(),
    );
    assert!(!json.dependency_snapshot.clean);
    assert!(!json.whats_healthy.dependency_clean);
}

#[test]
fn a_dependency_audit_that_found_no_lockfiles_still_counts_as_checked() {
    let note = osv_note("dependency audit (osv-scanner) found no lockfiles in acme/api");
    let json = build_report_json(
        &crate::report_export::ReviewedReport::unreviewed(
            &clean_report_with_note(Some(note)).seal(),
            &HashMap::new(),
        ),
        None,
        &empty_opts(),
    );
    assert!(json.dependency_snapshot.clean);
}

#[test]
fn a_note_about_unaudited_manifests_is_not_clean() {
    let note = osv_note(
        "Dependency manifests not audited (no lockfile): package.json. osv-scanner reads \
         lockfiles, so the packages these declare were not checked for known vulnerabilities.",
    );
    let json = build_report_json(
        &crate::report_export::ReviewedReport::unreviewed(
            &clean_report_with_note(Some(note)).seal(),
            &HashMap::new(),
        ),
        None,
        &empty_opts(),
    );
    assert!(!json.dependency_snapshot.clean);
}

#[test]
fn a_dependency_audit_that_did_not_run_is_listed_under_coverage() {
    let note = osv_note("dependency audit (osv-scanner) did not run: no network");
    let report = clean_report_with_note(Some(note));
    let gaps = super::coverage_gaps::coverage_gaps(&report);
    assert!(
        gaps.dependency_gaps
            .iter()
            .any(|l| l.contains("ependency audit") && l.contains("no network")),
        "{gaps:?}"
    );
    // A repo with no lockfiles is checked, not a gap.
    let report = clean_report_with_note(Some(osv_note(
        "dependency audit (osv-scanner) found no lockfiles in acme/api",
    )));
    assert!(super::coverage_gaps::coverage_gaps(&report)
        .dependency_gaps
        .is_empty());
}

#[tokio::test]
async fn the_pdf_does_not_say_no_vulnerable_dependencies_when_the_audit_did_not_run() {
    if super::tests::which_typst().is_none() {
        eprintln!("skipping the PDF dependency test: typst not on PATH");
        return;
    }
    let note = osv_note("dependency audit (osv-scanner) did not run: no network");
    let json = build_report_json(
        &crate::report_export::ReviewedReport::unreviewed(
            &clean_report_with_note(Some(note)).seal(),
            &HashMap::new(),
        ),
        None,
        &empty_opts(),
    );
    let pdf = compile_pdf(&json).await.expect("the PDF compiles");
    let text = pdf_extract::extract_text_from_mem(&pdf).unwrap_or_default();
    let joined: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    assert!(
        !joined.contains("Noknownvulnerabledependenciesdetected"),
        "{text}"
    );
    assert!(joined.contains("Dependencieswerenotfullychecked"), "{text}");
    assert!(joined.contains("dependencyaudit"), "{text}");
}

// ── Which dependency files were checked ─────────────────────────────────────────────────────

fn audited(path: &str, vendored: bool) -> crate::scan_ledger::AuditedDependencyFile {
    crate::scan_ledger::AuditedDependencyFile {
        repo: "acme/api".to_string(),
        path: path.to_string(),
        vendored,
    }
}

/// A root lockfile and a vendored one are both listed, only the second marked, with the exact
/// words the client reads.
#[test]
fn the_dependency_section_lists_the_dependency_files_checked_and_marks_vendored_ones() {
    let mut report = report_with(Vec::new(), Vec::new());
    report.ledger.record_audited_dependency_files(vec![
        audited("package-lock.json", false),
        audited("vendor/acme-x/package-lock.json", true),
    ]);
    let json = build_report_json(
        &crate::report_export::ReviewedReport::unreviewed(&report.clone().seal(), &HashMap::new()),
        None,
        &empty_opts(),
    );
    let snap = &json.dependency_snapshot;
    assert_eq!(
        snap.checked_line,
        "Dependency files checked: 2. 1 of them is vendored, meaning inside a folder of bundled \
         outside code such as a vendor folder."
    );
    assert_eq!(
        snap.checked_listed,
        [
            "vendor/acme-x/package-lock.json (vendored)",
            "package-lock.json"
        ]
    );
    assert!(snap.checked_more_line.is_empty());
    assert_eq!(snap.audited_files.len(), 2);
    assert!(!snap.audited_files[0].vendored && snap.audited_files[1].vendored);
    let note = crate::report_export::audited_dependencies_note(
        report.ledger.audited_dependency_files(),
        false,
    )
    .expect("workbook note");
    assert!(note.starts_with("Dependency files checked: 2."), "{note}");
    // One order in both: vendored first, as the PDF lists them.
    let lines: Vec<&str> = note.lines().skip(1).collect();
    assert_eq!(
        lines,
        [
            "vendor/acme-x/package-lock.json (vendored)",
            "package-lock.json"
        ],
        "{note}"
    );
    assert!(!note.contains('\u{2014}') && !note.contains('\u{2013}'));
}

#[test]
fn no_dependency_files_checked_says_nothing_extra() {
    let report = report_with(Vec::new(), Vec::new());
    let json = build_report_json(
        &crate::report_export::ReviewedReport::unreviewed(&report.seal(), &HashMap::new()),
        None,
        &empty_opts(),
    );
    assert!(json.dependency_snapshot.checked_line.is_empty());
    assert!(json.dependency_snapshot.audited_files.is_empty());
    assert!(crate::report_export::audited_dependencies_note(&[], false).is_none());
}

/// A pom.xml among the checked files adds one Maven sentence to the dependency section and to
/// the method text; without one neither mentions Maven.
#[test]
fn a_checked_pom_adds_the_maven_sentence_and_no_pom_adds_none() {
    let build = |paths: &[&str]| {
        let mut report = report_with(Vec::new(), Vec::new());
        report
            .ledger
            .record_audited_dependency_files(paths.iter().map(|p| audited(p, false)).collect());
        build_report_json(
            &crate::report_export::ReviewedReport::unreviewed(&report.seal(), &HashMap::new()),
            None,
            &empty_opts(),
        )
    };
    let sentence = "Dependencies declared with an explicit version in pom.xml files were checked. Dependencies whose version comes from a parent POM, and the dependencies they pull in, were not.";
    let with = build(&["package-lock.json", "svc/pom.xml"]);
    assert!(
        with.dependency_snapshot.checked_line.ends_with(sentence),
        "{}",
        with.dependency_snapshot.checked_line
    );
    assert!(
        with.methodology.deterministic_note.ends_with(sentence),
        "{}",
        with.methodology.deterministic_note
    );
    let without = build(&["package-lock.json"]);
    assert!(!without.dependency_snapshot.checked_line.contains("pom.xml"));
    assert!(!without.methodology.deterministic_note.contains("pom.xml"));
    assert!(!sentence.contains('\u{2014}') && !sentence.contains(" - "));
}

/// The note about files that could not be copied is shown to the client with the files named, not
/// as a tool called "private-copy" that "did not fully run".
#[test]
fn a_not_copied_note_reaches_the_client_with_the_file_names() {
    let note = crate::scan_mirror::not_copied_note(
        "acme/api",
        crate::scan_mirror::MIRROR_NOTE_TOOL,
        &["src/acme-a.js".to_string(), "src/acme-b.js".to_string()],
    )
    .expect("note");
    let lines = super::marking::tool_coverage_disclosures(&[note], 1);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(
        lines[0].contains("src/acme-a.js") && lines[0].contains("src/acme-b.js"),
        "{lines:?}"
    );
    assert!(lines[0].contains("could not be copied"), "{lines:?}");
    assert!(!lines[0].contains("static-analysis"), "{lines:?}");
    assert!(!lines[0].contains("private-copy"), "{lines:?}");
    assert!(!lines[0].contains('\u{2014}'));
}
