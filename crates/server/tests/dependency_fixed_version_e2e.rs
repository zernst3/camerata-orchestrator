#![allow(clippy::unwrap_used)]
//! The version that fixes a dependency problem, from the scanner's output to every file of the
//! client's package: it is the one of the range that holds the installed version, one version
//! solves all advisories of a package, and an inspection saved with a wrong version names none.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use camerata_server::dep_audit::parse_osv_json;
use camerata_server::dep_upgrade_groups::settle_dependency_upgrades;
use camerata_server::onboard::{AuditedRef, ScanReport};
use camerata_server::release_gate::{
    build_product_package, read_zip_entries, release, xlsx_sheet_grid,
};
use camerata_server::report_export::{ReportOptions, ReviewedReport};
use serde_json::{json, Value};

/// `(introduced, fixed)` for each release line of the package.
fn advisory(id: &str, package: &str, lines: &[(&str, &str)]) -> Value {
    json!({
        "id": id,
        "summary": "A made-up problem",
        "database_specific": { "severity": "MODERATE" },
        "affected": lines.iter().map(|(from, fixed)| json!({
            "package": { "name": package, "ecosystem": "npm" },
            "ranges": [{ "type": "SEMVER", "events": [{ "introduced": from }, { "fixed": fixed }] }],
        })).collect::<Vec<_>>(),
    })
}

fn package(name: &str, version: &str, advisories: Vec<Value>) -> Value {
    json!({
        "package": { "name": name, "version": version, "ecosystem": "npm" },
        "vulnerabilities": advisories,
    })
}

/// What the scanner prints for one lockfile: `cross-spawn` in the line whose patch is the higher
/// one, `vite` with two advisories no single patch of one of them solves, and `left` with no patch
/// for the installed line.
fn scanner_output() -> String {
    json!({"results": [{
        "source": { "path": "/w/package-lock.json", "type": "lockfile" },
        "packages": [
            package("cross-spawn", "7.0.3", vec![
                advisory("GHSA-aaaa", "cross-spawn", &[("7.0.0", "7.0.5"), ("0", "6.0.6")]),
            ]),
            package("vite", "5.4.19", vec![
                advisory("GHSA-bbbb", "vite", &[("0", "5.4.21"), ("6.0.0", "6.4.1")]),
                advisory("GHSA-cccc", "vite", &[("0", "6.1.0")]),
            ]),
            package("left", "2.0.0", vec![
                advisory("GHSA-dddd", "left", &[("0", "1.5.1")]),
            ]),
        ],
    }]})
    .to_string()
}

fn report_with(findings: Vec<camerata_server::onboard::Finding>) -> ScanReport {
    let mut report = ScanReport::gated(&["acme/web".to_string()]);
    report.gated = false;
    report.message = None;
    report.files_scanned = 3;
    report.findings = findings;
    report.provenance.audited_refs = vec![AuditedRef {
        repo: "acme/web".to_string(),
        sha: Some("abcdef1234567890".to_string()),
        branch: Some("main".to_string()),
        ..AuditedRef::default()
    }];
    report.provenance.started_at = "2026-11-02T10:00:00Z".to_string();
    report.provenance.finished_at = "2026-11-02T10:05:00Z".to_string();
    settle_dependency_upgrades(&mut report, &[]);
    report
}

/// The text of every file of the package, the workbook's Dependencies sheet and the PDF included.
async fn package_of(report: ScanReport) -> BTreeMap<String, String> {
    let options = ReportOptions {
        client_name: "Example Client".to_string(),
        project_title: "Example".to_string(),
        ..ReportOptions::default()
    };
    let reviewed = ReviewedReport::unreviewed(&report.seal(), &HashMap::new());
    let built = build_product_package(&reviewed, None, &options)
        .await
        .unwrap_or_else(|e| panic!("the package is built: {e}"));
    let released = release(built).unwrap_or_else(|e| panic!("the package is released: {e}"));
    read_zip_entries(&released.bytes)
        .unwrap()
        .into_iter()
        .map(|(name, bytes)| {
            let text = if name.ends_with(".pdf") {
                pdf_extract::extract_text_from_mem(&bytes).unwrap()
            } else if name.ends_with(".xlsx") {
                let rows = |sheet| {
                    xlsx_sheet_grid(&bytes, sheet)
                        .unwrap()
                        .iter()
                        .map(|r| r.join(" | "))
                        .collect::<Vec<_>>()
                        .join("\n")
                };
                format!("{}\n{}", rows("Dependencies"), rows("Fix plan"))
            } else {
                String::from_utf8_lossy(&bytes).into_owned()
            };
            (name, text.split_whitespace().collect::<Vec<_>>().join(" "))
        })
        .collect()
}

fn ending<'a>(files: &'a BTreeMap<String, String>, suffix: &str) -> &'a str {
    files
        .iter()
        .find(|(name, _)| name.ends_with(suffix))
        .map(|(_, text)| text.as_str())
        .unwrap_or_else(|| panic!("no {suffix} in {:?}", files.keys()))
}

/// The rows of `json/dependencies.json` by advisory.
fn dependencies(files: &BTreeMap<String, String>) -> BTreeMap<String, Value> {
    let rows: Vec<Value> = serde_json::from_str(ending(files, "json/dependencies.json")).unwrap();
    rows.into_iter()
        .map(|row| {
            let said = row["advisory"].as_str().unwrap().to_string();
            (said.split([':', ' ']).next().unwrap().to_string(), row)
        })
        .collect()
}

#[tokio::test]
async fn the_package_names_the_version_of_the_installed_release_line() {
    if !camerata_test_env::typst_on_path() {
        return;
    }
    let findings = parse_osv_json("acme/web", Path::new("/w"), &scanner_output()).unwrap();
    let files = package_of(report_with(findings)).await;

    let rows = dependencies(&files);
    assert_eq!(rows["GHSA-aaaa"]["fixed_version"], "7.0.5");
    assert_eq!(rows["GHSA-bbbb"]["fixed_version"], "5.4.21");
    assert_eq!(rows["GHSA-cccc"]["fixed_version"], "6.1.0");
    assert!(rows["GHSA-dddd"]
        .get("fixed_version")
        .is_none_or(Value::is_null));
    assert!(rows["GHSA-dddd"]["advisory"]
        .as_str()
        .unwrap()
        .contains("no patched version available yet"));
    // One upgrade solves both advisories of vite: 6.1.0 would leave the first one open.
    for id in ["GHSA-bbbb", "GHSA-cccc"] {
        assert_eq!(rows[id]["action"], "Upgrade to >= 6.4.1.", "{id}");
    }
    let one = "Upgrade vite from 5.4.19 to >= 6.4.1";
    for file in [".pdf", ".xlsx", "json/inspection.json"] {
        let text = ending(&files, file);
        assert!(text.contains(one), "{file} names one version: {text}");
        assert!(
            text.contains("Upgrade cross-spawn from 7.0.3 to >= 7.0.5"),
            "{file}: {text}"
        );
    }
    for (name, text) in &files {
        // The other release line's patch is in the client's package nowhere.
        assert!(!text.contains("6.0.6"), "{name}: {text}");
        assert!(!text.contains("1.5.1"), "{name}: {text}");
        assert!(
            !text.contains("osv_"),
            "{name} holds an internal key: {text}"
        );
    }
}

/// The report as a build before this one saved it: the smallest fixed version of the whole
/// advisory, and no affected versions.
fn saved_before() -> String {
    let mut findings = parse_osv_json("acme/web", Path::new("/w"), &scanner_output()).unwrap();
    findings.retain(|f| !f.snippet.starts_with("left@"));
    for f in &mut findings {
        let was = match f.snippet.as_str() {
            "cross-spawn@7.0.3" => "6.0.6",
            _ if f.captures["advisory"] == "GHSA-bbbb" => "5.4.21",
            _ => "1.5.1",
        };
        let now = f.captures["osv_fixed_version"].clone();
        f.detail = f
            .detail
            .replace(&format!("fixed in {now}"), &format!("fixed in {was}"));
        f.fix_specific = f.fix_specific.as_ref().map(|t| t.replace(&now, was));
        f.captures
            .insert("osv_fixed_version".to_string(), was.to_string());
        f.captures.remove("osv_affected_versions");
    }
    serde_json::to_string(&report_with(findings)).unwrap()
}

#[tokio::test]
async fn an_inspection_saved_with_a_wrong_version_names_none_when_it_is_exported_now() {
    if !camerata_test_env::typst_on_path() {
        return;
    }
    let saved = saved_before();
    assert!(saved.contains("fixed in 6.0.6") && saved.contains(">= 6.0.6"));
    let report: ScanReport = serde_json::from_str(&saved).unwrap();
    let was: Value = serde_json::from_str(&saved).unwrap();
    // No row moved, so a decision made on a Fix is still on it.
    for (row, before) in report
        .findings
        .iter()
        .zip(was["findings"].as_array().unwrap())
    {
        assert_eq!(json!(row.group_path), before["group_path"]);
        assert_eq!(json!(row.site_key), before["site_key"]);
    }
    let files = package_of(report).await;
    let rows = dependencies(&files);
    // Above the installed version: it stays.
    assert_eq!(rows["GHSA-bbbb"]["fixed_version"], "5.4.21");
    for id in ["GHSA-aaaa", "GHSA-cccc"] {
        let row = &rows[id];
        assert!(row.get("fixed_version").is_none_or(Value::is_null), "{row}");
        assert_eq!(row["ownership"], "client_owned", "{row}");
        assert!(
            row["action"]
                .as_str()
                .unwrap()
                .contains("its advisory names"),
            "{row}"
        );
    }
    for (name, text) in &files {
        for wrong in [
            "6.0.6",
            "1.5.1",
            "no patched version available",
            "No patched version is",
        ] {
            assert!(!text.contains(wrong), "{name} says {wrong}: {text}");
        }
    }
}
