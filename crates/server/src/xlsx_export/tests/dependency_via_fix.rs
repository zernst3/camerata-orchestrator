//! A dependency advisory that reaches the project through a parent package is fixed by upgrading
//! the parent, never by installing the transitive package's fixed version (#643). Every surface
//! that states the Fix (the row's own Fix the app's detail shows, the Dependencies sheet and its
//! JSON dataset, the Fix and its worked example in the workbook, and the PDF's data) says so in
//! one sentence from one producer. A direct dependency's text is unchanged. Every test runs the
//! real path: the rows are regrouped by `settle_dependency_upgrades` as a scan and a recheck do.

use super::*;

/// The sentence a via row's Fix states: the parent, its current version, the transitive package
/// and its minimum fixed version.
const VIA_FIX: &str = "Upgrade web from version 1.0.0 to a version that pulls in qs 6.2.0 or \
                       later. qs is not a direct dependency. It comes in through web, so web is \
                       the package to upgrade.";

/// The per-row Fix the dependency check writes when it finds an advisory (`dep_audit`), before
/// the regroup knows whether the package is direct.
fn detected_fix(package: &str, fixed: &str) -> String {
    format!("Upgrade {package} to >= {fixed} (the patched version).")
}

fn advisory(coord: &str, fixed: &str, severity: &str, id: &str) -> Finding {
    let package = coord.rsplit_once('@').map_or(coord, |(n, _)| n);
    let mut f = Finding {
        repo: "owner/repo".to_string(),
        path: "package-lock.json".to_string(),
        line: 0,
        rule_id: crate::dep_audit::DEP_AUDIT_RULE_ID.to_string(),
        severity: severity.to_string(),
        snippet: coord.to_string(),
        detail: format!("{id} affects {coord}"),
        status: "active".to_string(),
        kind: Some(camerata_api_types::audit::FindingKind::Defect),
        located: true,
        fix_specific: Some(detected_fix(package, fixed)),
        ..Finding::default()
    };
    f.captures.insert("advisory".to_string(), id.to_string());
    f.captures
        .insert("osv_fixed_version".to_string(), fixed.to_string());
    f
}

/// A project whose direct dependencies are `web` (which brings `qs` in) and `lodash`.
fn project() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("package.json"),
        r#"{"dependencies":{"web":"^1.0.0","lodash":"^4.0.0"}}"#,
    )
    .unwrap();
    std::fs::write(
        dir.path().join("package-lock.json"),
        r#"{"lockfileVersion":3,"packages":{
 "":{"dependencies":{"web":"^1.0.0","lodash":"^4.0.0"}},
 "node_modules/web":{"version":"1.0.0","dependencies":{"qs":"^6.0.0"}},
 "node_modules/qs":{"version":"6.0.1"},
 "node_modules/lodash":{"version":"4.17.0"}}}"#,
    )
    .unwrap();
    dir
}

fn sources(dir: &tempfile::TempDir) -> Vec<(String, std::path::PathBuf)> {
    vec![("owner/repo".to_string(), dir.path().to_path_buf())]
}

/// A via row (`qs` through `web`) and a direct row (`lodash`), regrouped and sealed.
fn settled(rows: Vec<Finding>, sources: &[(String, std::path::PathBuf)]) -> ScanReport {
    let mut report = report_with(rows, vec![]);
    report.assign_site_keys();
    crate::dep_upgrade_groups::settle_dependency_upgrades(&mut report, sources);
    report
}

fn rows() -> Vec<Finding> {
    vec![
        advisory("qs@6.0.1", "6.2.0", "high", "GHSA-1"),
        advisory("lodash@4.17.0", "4.17.21", "medium", "GHSA-2"),
    ]
}

fn row<'a>(report: &'a ScanReport, package: &str) -> &'a Finding {
    report
        .findings
        .iter()
        .find(|f| f.snippet.starts_with(&format!("{package}@")))
        .expect("the row")
}

/// The What to do cell of `package` on the Dependencies sheet.
fn sheet_action(deps: &[DepRow], package: &str) -> String {
    let sorted = sheets::sorted_deps(deps);
    let table = sheets::dependencies_table(&sorted, None);
    let col = table
        .cols
        .iter()
        .position(|c| c.header == vocabulary::H_WHAT_TO_DO)
        .expect("the What to do column");
    let at = sorted
        .iter()
        .position(|d| d.package.starts_with(&format!("{package}@")))
        .expect("the package's row");
    match &table.rows[at][col] {
        super::tables::Cell::Text(s) | super::tables::Cell::Wrap(s) => s.clone(),
        other => panic!("the What to do cell is not text: {other:?}"),
    }
}

/// The dependency Fix whose rows are `package`'s.
fn fix_of<'a>(fixes: &'a [subgroups::FixFacts], package: &str) -> &'a subgroups::FixFacts {
    fixes
        .iter()
        .find(|f| {
            f.open
                .iter()
                .any(|s| s.headline.starts_with(&format!("{package}@")))
        })
        .expect("the package's Fix")
}

#[test]
fn a_via_dependency_fix_names_the_parent_upgrade_on_every_surface() {
    let dir = project();
    let report = settled(rows(), &sources(&dir));

    // The row's own Fix: what the app's detail shows (the Fix field) and findings exports read.
    let qs = row(&report, "qs");
    assert_eq!(qs.fix_specific.as_deref(), Some(VIA_FIX));
    assert_eq!(
        crate::report_export::overlay::current_value(qs, camerata_api_types::edits::EditField::Fix),
        VIA_FIX,
        "the app's detail"
    );

    let sealed = report.seal();
    let reviewed = crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new());
    let (rows, deps) = partition_rows_for(&reviewed, None, &HashMap::new(), false);

    // The Dependencies sheet and its JSON dataset.
    assert_eq!(sheet_action(&deps, "qs"), VIA_FIX, "the Dependencies sheet");
    let json = serde_json::to_value(&deps).unwrap();
    let qs_json = json
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["package"] == "qs@6.0.1")
        .expect("the qs row in dependencies.json");
    assert_eq!(qs_json["action"], VIA_FIX, "dependencies.json");

    // The workbook's Fix: its fix, its worked example and its texts.
    let fixes = subgroups::fix_facts(&reviewed, &rows, &deps, None, true);
    let fix = fix_of(&fixes, "qs");
    assert_eq!(fix.worked_example, VIA_FIX, "the worked example");
    assert_eq!(fix.fix, VIA_FIX, "the Fix's fix");
    assert!(fix.summary.contains(VIA_FIX), "{:?}", fix.summary);
    assert!(fix.cause.contains(VIA_FIX), "{:?}", fix.cause);
    for text in [
        &fix.label,
        &fix.cause,
        &fix.summary,
        &fix.fix,
        &fix.worked_example,
    ] {
        assert!(!text.contains("Upgrade qs"), "{text:?}");
        assert!(!text.contains("override"), "{text:?}");
    }

    // The PDF's data.
    let pdf = crate::report_export::build_report_json(
        &reviewed,
        None,
        &crate::report_export::ReportOptions::default(),
    );
    let pdf = serde_json::to_string(&pdf).unwrap();
    assert!(
        pdf.contains(VIA_FIX),
        "the PDF's data states the parent upgrade"
    );
    assert!(!pdf.contains("Upgrade qs"), "the PDF's data");
}

#[test]
fn a_direct_dependency_fix_is_unchanged() {
    let dir = project();
    let report = settled(rows(), &sources(&dir));
    let lodash = row(&report, "lodash");
    assert_eq!(
        lodash.fix_specific.as_deref(),
        Some(detected_fix("lodash", "4.17.21").as_str())
    );
    let sealed = report.seal();
    let reviewed = crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new());
    let (rows, deps) = partition_rows_for(&reviewed, None, &HashMap::new(), false);
    assert_eq!(sheet_action(&deps, "lodash"), "Upgrade to >= 4.17.21.");
    let fixes = subgroups::fix_facts(&reviewed, &rows, &deps, None, true);
    let fix = fix_of(&fixes, "lodash");
    assert_eq!(fix.label, "Upgrade lodash to >= 4.17.21");
    assert_eq!(fix.worked_example, "Upgrade lodash@4.17.0 to 4.17.21.");
    assert!(
        fix.fix
            .starts_with("Upgrade each package to the patched version"),
        "{:?}",
        fix.fix
    );
}

#[test]
fn a_saved_via_row_states_the_parent_upgrade_with_no_folder() {
    // The first regroup stores the parent and its version on the row; a later recheck of the
    // saved run has no folder and still states the same Fix.
    let dir = project();
    let first = settled(rows(), &sources(&dir));
    let again = settled(first.findings.clone(), &[]);
    assert_eq!(row(&again, "qs").fix_specific.as_deref(), Some(VIA_FIX));
}

#[test]
fn a_run_saved_before_the_parent_version_was_stored_still_names_the_parent_upgrade() {
    // A row an earlier build regrouped: the parent is stored, its version is not, and the
    // recheck has no folder to read it from. The Fix names the parent and leaves the version out.
    let mut qs = advisory("qs@6.0.1", "6.2.0", "high", "GHSA-1");
    qs.captures
        .insert("dep_upgrade".to_string(), "via:web".to_string());
    let report = settled(vec![qs], &[]);
    assert_eq!(
        row(&report, "qs").fix_specific.as_deref(),
        Some(
            "Upgrade web to a version that pulls in qs 6.2.0 or later. qs is not a direct \
             dependency. It comes in through web, so web is the package to upgrade."
        )
    );
}

#[test]
fn a_fix_with_several_transitive_packages_names_each_minimum_once() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("package.json"),
        r#"{"dependencies":{"web":"^1.0.0"}}"#,
    )
    .unwrap();
    std::fs::write(
        dir.path().join("package-lock.json"),
        r#"{"lockfileVersion":3,"packages":{
 "":{"dependencies":{"web":"^1.0.0"}},
 "node_modules/web":{"version":"1.0.0","dependencies":{"qs":"^6.0.0","minimist":"^1.0.0"}},
 "node_modules/qs":{"version":"6.0.1"},
 "node_modules/minimist":{"version":"1.2.0"}}}"#,
    )
    .unwrap();
    let report = settled(
        vec![
            advisory("qs@6.0.1", "6.0.4", "high", "GHSA-1"),
            advisory("qs@6.0.1", "6.2.0", "high", "GHSA-2"),
            advisory("minimist@1.2.0", "1.2.6", "medium", "GHSA-3"),
        ],
        &sources(&dir),
    );
    let sealed = report.seal();
    let reviewed = crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new());
    let (rows, deps) = partition_rows_for(&reviewed, None, &HashMap::new(), false);
    let fixes = subgroups::fix_facts(&reviewed, &rows, &deps, None, true);
    let fix = fix_of(&fixes, "qs");
    assert_eq!(
        fix.fix,
        "Upgrade web from version 1.0.0 to a version that pulls in minimist 1.2.6 or later and \
         qs 6.2.0 or later. These packages are not direct dependencies. They come in through \
         web, so web is the package to upgrade."
    );
}
