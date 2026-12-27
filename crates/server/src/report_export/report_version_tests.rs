//! A new report version of a complete run (#646) tells the client the date of the report it
//! replaces, and every report states its version, the date it was sealed and the inspection date
//! (#720), read by the cover, the manifest and the README from one source. The replaced version's
//! seal stays in the operator's files.

use std::collections::HashMap;

use super::tests::{empty_opts, finding, report_with};
use super::*;
use crate::run_store::engine_pin::{BuildId, ReportVersion, RerunRecord};

fn version() -> ReportVersion {
    ReportVersion {
        number: 2,
        replaces_seal: "ab".repeat(32),
        replaces_dated: "2026-11-03 14:20 UTC".to_string(),
        dated: "2026-12-01 09:05 UTC".to_string(),
    }
}

fn report(version: Option<ReportVersion>) -> crate::onboard::ScanReport {
    let mut report = report_with(
        vec![finding("SEC-NO-HARDCODED-SECRETS-1", "src/a.rs", 1, "high")],
        vec!["SEC-NO-HARDCODED-SECRETS-1"],
    );
    let mut rerun = RerunRecord::new(&BuildId::current(), &BuildId::current());
    rerun.version = version;
    report.ledger.record_rerun(rerun);
    report
}

#[test]
fn a_new_version_says_which_report_it_replaces_in_one_line_and_names_no_seal() {
    let json = build_report_json(
        &ReviewedReport::unreviewed(&report(Some(version())).seal(), &HashMap::new()),
        None,
        &empty_opts(),
    );
    assert_eq!(
        json.cover.replaces_note.as_deref(),
        Some("Replaces the report dated 2026-11-03 14:20 UTC.")
    );
    let text = serde_json::to_string(&json).unwrap();
    assert!(!text.contains(&version().replaces_seal), "no seal");
}

#[test]
fn any_other_report_has_no_replaces_line() {
    let json = build_report_json(
        &ReviewedReport::unreviewed(&report(None).seal(), &HashMap::new()),
        None,
        &empty_opts(),
    );
    assert!(json.cover.replaces_note.is_none());
    let text = serde_json::to_string(&json.cover).unwrap();
    assert!(
        !text.contains("replaces_note"),
        "the cover data is unchanged"
    );
}

/// Changed on purpose (#720, PO ruling 2026-12-02): the manifest used to state a version only on
/// an internal package of a new version. Every manifest now carries the version number and both
/// dates as named fields; only the replaced version's seal stays internal.
#[test]
fn every_manifest_states_the_version_and_both_dates_and_only_an_internal_one_the_seal() {
    let json = build_report_json(
        &ReviewedReport::unreviewed(&report(Some(version())).seal(), &HashMap::new()),
        None,
        &empty_opts(),
    );
    let mut provenance = crate::ManifestProvenance::from_cover(&json.cover);
    let manifest = provenance.inspection_json();
    assert_eq!(manifest["report_version"], 2);
    assert_eq!(manifest["report_version_dated"], "2026-12-01 09:05 UTC");
    assert_eq!(
        manifest["inspection_date"],
        json.cover.generated_at.as_str()
    );
    assert!(
        manifest.get("replaces_report_seal").is_none(),
        "client: no seal"
    );
    let lines = provenance.readme_lines();
    assert!(
        lines.contains("Report version: 2, inspection finished 2026-12-01 09:05 UTC\n"),
        "{lines}"
    );
    assert!(
        lines.contains(&format!("Inspection date: {}\n", json.cover.generated_at)),
        "{lines}"
    );
    provenance.replaces_report_seal = Some(version().replaces_seal);
    let manifest = provenance.inspection_json();
    assert_eq!(manifest["replaces_report_seal"], version().replaces_seal);
    assert!(provenance.readme_lines().contains(&format!(
        "Report version: 2, inspection finished 2026-12-01 09:05 UTC, replacing the version sealed {}\n",
        version().replaces_seal
    )));
}

/// #720: the cover states "Report version N, dated <the date it was sealed>" and the inspection
/// date on its own line; a new version replaces a date that is the replaced version's sealed date.
#[test]
fn the_cover_states_the_version_its_sealed_date_and_the_inspection_date() {
    let sealed = report(Some(version())).seal();
    let json = build_report_json(
        &ReviewedReport::unreviewed(&sealed, &HashMap::new()),
        None,
        &empty_opts(),
    );
    assert_eq!(json.cover.report_version, 2);
    assert_eq!(json.cover.version_dated, "2026-12-01 09:05 UTC");
    assert_eq!(
        json.cover.generated_at,
        generated_at_label(&sealed.provenance),
        "the inspection date"
    );
    assert_eq!(
        version_line(json.cover.report_version, &json.cover.version_dated),
        "Report version 2, dated 2026-12-01 09:05 UTC"
    );
    assert_ne!(
        json.cover.replaces_note.as_deref(),
        Some(format!("Replaces the report dated {}.", json.cover.version_dated).as_str()),
        "never this version's own date"
    );
}

/// #720: version 1 states its version and its sealed date too, which is the inspection date.
#[test]
fn version_one_states_its_version_and_both_dates_even_on_the_same_day() {
    let sealed = report(None).seal();
    let dates = version_dates(&sealed);
    let inspection = generated_at_label(&sealed.provenance);
    assert_eq!(
        dates,
        VersionDates {
            number: 1,
            dated: inspection.clone(),
            inspection_date: inspection.clone(),
        }
    );
    let json = build_report_json(
        &ReviewedReport::unreviewed(&sealed, &HashMap::new()),
        None,
        &empty_opts(),
    );
    assert_eq!(json.cover.report_version, 1);
    assert_eq!(json.cover.version_dated, inspection);
    let template = include_str!("../../templates/audit_report.typ");
    // #780 round 2: each row's label says which date it shows, the version's seal and the
    // inspection's start.
    assert!(
        template.contains(
            "[*Report version*], [#d.cover.report_version, inspection finished #d.cover.version_dated]"
        ) && template.contains("[*Inspected on*], [#d.cover.generated_at]")
            && template.contains("[*Package made on*], [#d.cover.package_made_on]"),
        "the cover prints both rows for every version, each naming its date"
    );
}

/// #780 round 2 ruling: version 1 is dated by its finish, when it was sealed, as every version
/// date is; the inspection date stays the start saved with the run. A run started before
/// midnight and finished after it states both days, each under its own label.
#[test]
fn version_one_is_dated_by_its_finish_while_the_inspection_date_stays_the_start() {
    let mut report = report(None);
    report.provenance.inspection_started_at = Some("2026-12-04T23:59:30Z".to_string());
    report.provenance.started_at = "2026-12-05T00:00:30Z".to_string();
    report.provenance.finished_at = "2026-12-05T00:05:30Z".to_string();
    let sealed = report.seal();
    assert_eq!(
        version_dates(&sealed),
        VersionDates {
            number: 1,
            dated: "2026-12-05 00:05 UTC".to_string(),
            inspection_date: "2026-12-04 23:59 UTC".to_string(),
        }
    );
    let json = build_report_json(
        &ReviewedReport::unreviewed(&sealed, &HashMap::new()),
        None,
        &empty_opts(),
    );
    assert_eq!(json.cover.version_dated, "2026-12-05 00:05 UTC");
    assert_eq!(json.cover.generated_at, "2026-12-04 23:59 UTC");
    // A finish that does not read leaves version 1 dated by the inspection date, never by today.
    let mut unfinished = report_with(
        vec![finding("SEC-NO-HARDCODED-SECRETS-1", "src/a.rs", 1, "high")],
        vec!["SEC-NO-HARDCODED-SECRETS-1"],
    );
    unfinished.provenance.inspection_started_at = Some("2026-12-04T23:59:30Z".to_string());
    unfinished.provenance.finished_at = "late".to_string();
    assert_eq!(version_dates(&unfinished).dated, "2026-12-04 23:59 UTC");
}

/// #720: the release gate refuses a cover whose version or dates disagree with the manifest, a
/// manifest whose generated_at is not its inspection date, and a README whose version line or
/// inspection date disagrees.
#[test]
fn the_release_gate_refuses_a_version_or_a_date_that_disagrees() {
    let json = build_report_json(
        &ReviewedReport::unreviewed(&report(Some(version())).seal(), &HashMap::new()),
        None,
        &empty_opts(),
    );
    let data = render_data_json(&json).unwrap();
    let mut provenance = crate::ManifestProvenance::from_cover(&json.cover);
    provenance.replaces_report_seal = Some(version().replaces_seal);
    let manifest = serde_json::json!({
        "generated_at": provenance.generated_at,
        "inspection": provenance.inspection_json(),
    });
    assert!(crate::release_gate::version_date_problems(&data, &manifest).is_empty());
    let readme = provenance.readme_lines();
    let readme_problems = |text: &str| {
        crate::release_gate::verify_readme_provenance(text, &manifest)
            .into_iter()
            .map(|p| format!("{p:?}"))
            .filter(|p| {
                ["Report version", "Inspection date", "Package made on"]
                    .iter()
                    .any(|what| p.contains(what))
            })
            .count()
    };
    assert_eq!(readme_problems(&readme), 0, "{readme}");

    let mut other = manifest.clone();
    other["inspection"]["report_version_dated"] = serde_json::json!("2026-12-02 00:00 UTC");
    assert!(!crate::release_gate::version_date_problems(&data, &other).is_empty());
    let mut other = manifest.clone();
    other["inspection"]["report_version"] = serde_json::json!(3);
    assert!(!crate::release_gate::version_date_problems(&data, &other).is_empty());
    let mut other = manifest.clone();
    other["generated_at"] = serde_json::json!("2026-12-02 00:00 UTC");
    assert!(!crate::release_gate::version_date_problems(&data, &other).is_empty());

    let tampered = readme.replace("Report version: 2,", "Report version: 3,");
    assert!(readme_problems(&tampered) > 0, "{tampered}");
    let tampered = readme.replace("Inspection date: ", "Inspection date: 1999-01-01 ");
    assert!(readme_problems(&tampered) > 0, "{tampered}");
    let tampered = readme.replace("Package made on: ", "Package made on: 1999-01-01 ");
    assert!(readme_problems(&tampered) > 0, "{tampered}");
    let mut other = manifest.clone();
    other["inspection"]["package_made_on"] = serde_json::json!("2026-12-02 00:00 UTC");
    assert!(!crate::release_gate::version_date_problems(&data, &other).is_empty());
}

/// The closing block says who reviewed the report, so it prints the day the package was made with
/// their decisions, from the same field as the cover's line, and not the day the inspection ran or
/// finished. (#1107: "reviewed", not "signed off".)
#[test]
fn the_closing_block_prints_the_day_the_package_was_made() {
    let template = include_str!("../../templates/audit_report.typ");
    let at = template
        .find("Prepared and reviewed by:")
        .expect("the closing block");
    let block = &template[at..at + 300];
    assert!(
        block.contains("#d.cover.package_made_on") && !block.contains("#d.cover.generated_at"),
        "the closing block reads the day the package was made: {block}"
    );
}

/// #646 round 3: the version check fails closed. A manifest that is missing or unreadable is a
/// refusal, not a skipped check.
#[test]
fn the_version_check_refuses_when_the_manifest_cannot_be_read() {
    let json = build_report_json(
        &ReviewedReport::unreviewed(&report(None).seal(), &HashMap::new()),
        None,
        &empty_opts(),
    );
    let data = render_data_json(&json).unwrap();
    assert!(!crate::release_gate::cover_version_problems(&data, None).is_empty());
    let garbage = b"not json".to_vec();
    assert!(!crate::release_gate::cover_version_problems(&data, Some(&garbage)).is_empty());
}

/// #646 round 3: every file of a client zip of a new version, read whole, carries no trace of the
/// replaced version's seal (the manifest test above reads the manifest alone).
#[test]
fn no_file_of_a_client_zip_carries_the_replaced_seal() {
    use std::io::Read;
    let json = build_report_json(
        &ReviewedReport::unreviewed(&report(Some(version())).seal(), &HashMap::new()),
        None,
        &empty_opts(),
    );
    let data = render_data_json(&json).unwrap();
    let provenance = crate::ManifestProvenance::from_cover(&json.cover);
    let readme = format!("Client README\n{}", provenance.readme_lines());
    let bytes = crate::build_product_zip(
        "acme-v2",
        data.as_bytes(),
        b"workbook",
        serde_json::to_string(&json).unwrap().as_bytes(),
        &readme,
        &[("data.json".to_string(), data.clone().into_bytes())],
        &provenance,
    )
    .unwrap();
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    assert!(archive.len() >= 4);
    for i in 0..archive.len() {
        let mut file = archive.by_index(i).unwrap();
        let mut body = Vec::new();
        file.read_to_end(&mut body).unwrap();
        let text = String::from_utf8_lossy(&body);
        assert!(
            !text.contains(&version().replaces_seal),
            "file {i} carries the replaced seal"
        );
    }
}
