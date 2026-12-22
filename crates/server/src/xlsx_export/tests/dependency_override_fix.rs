//! A dependency advisory on a transitive package that no direct dependency reaches is fixed by an
//! override (or resolution) entry, and its Fix says "Add an override" (#610). Before #828 the row
//! itself still said "Upgrade <package> to >= V": the text told the client to do something they
//! cannot do directly, the defect class of #643. Every surface that prints the row's action (the
//! row's own Fix the app's detail shows, the Dependencies sheet and its JSON dataset, the Fix and
//! its worked example in the workbook, and the PDF's data) now names the override, from the one
//! producer the Fix text reads. Every test runs the real path: the rows are regrouped by
//! `settle_dependency_upgrades` as a scan and a recheck do.

use super::*;

/// The sentence an override row and its Fix state.
const OVERRIDE_FIX: &str = "Add an override for orphan to >= 1.1.0.";

/// The per-row Fix the dependency check writes when it finds an advisory (`dep_audit`), before
/// the regroup knows the package is reached by no direct dependency.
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

/// A project whose only direct dependency is `web`; `orphan` is in the lockfile and no direct
/// dependency's tree reaches it.
fn project() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("package.json"),
        r#"{"dependencies":{"web":"^1.0.0"}}"#,
    )
    .unwrap();
    std::fs::write(
        dir.path().join("package-lock.json"),
        r#"{"lockfileVersion":3,"packages":{"":{"dependencies":{"web":"^1.0.0"}},
 "node_modules/web":{"version":"1.0.0"},
 "node_modules/orphan":{"version":"1.0.0"}}}"#,
    )
    .unwrap();
    dir
}

fn sources(dir: &tempfile::TempDir) -> Vec<(String, std::path::PathBuf)> {
    vec![("owner/repo".to_string(), dir.path().to_path_buf())]
}

fn settled(rows: Vec<Finding>, sources: &[(String, std::path::PathBuf)]) -> ScanReport {
    let mut report = report_with(rows, vec![]);
    report.assign_site_keys();
    crate::dep_upgrade_groups::settle_dependency_upgrades(&mut report, sources);
    report
}

/// Two advisories on `orphan`: the Fix names the higher fixed version, each row its own.
fn rows() -> Vec<Finding> {
    vec![
        advisory("orphan@1.0.0", "1.1.0", "high", "GHSA-1"),
        advisory("orphan@1.0.0", "1.0.5", "medium", "GHSA-2"),
    ]
}

fn row<'a>(report: &'a ScanReport, id: &str) -> &'a Finding {
    report
        .findings
        .iter()
        .find(|f| f.captures.get("advisory").map(String::as_str) == Some(id))
        .expect("the row")
}

/// The What to do cell of each `orphan` row on the Dependencies sheet, by advisory.
fn sheet_actions(deps: &[DepRow]) -> Vec<(String, String)> {
    let sorted = sheets::sorted_deps(deps);
    let table = sheets::dependencies_table(&sorted, String::new(), None);
    let col = table
        .cols
        .iter()
        .position(|c| c.header == vocabulary::H_WHAT_TO_DO)
        .expect("the What to do column");
    sorted
        .iter()
        .zip(&table.rows)
        .map(|(d, cells)| match &cells[col] {
            super::tables::Cell::Text(s) | super::tables::Cell::Wrap(s) => {
                (d.advisory_id.clone(), s.clone())
            }
            other => panic!("the What to do cell is not text: {other:?}"),
        })
        .collect()
}

#[test]
fn an_override_row_names_the_override_on_every_surface() {
    let dir = project();
    let report = settled(rows(), &sources(&dir));

    // The Fix itself, with the installed version (#1609).
    let node = report
        .tree
        .as_ref()
        .unwrap()
        .nodes
        .iter()
        .find(|n| n.id.starts_with("sub:DEP-AUDIT-1/"))
        .expect("the override Fix");
    assert_eq!(
        node.label,
        "Add an override for orphan from 1.0.0 to >= 1.1.0"
    );

    // The row's own Fix: what the app's detail shows (the Fix field) and the findings exports read.
    // Each row names its own advisory's fixed version, as a direct row does.
    for (id, want) in [
        ("GHSA-1", OVERRIDE_FIX),
        ("GHSA-2", "Add an override for orphan to >= 1.0.5."),
    ] {
        let f = row(&report, id);
        assert_eq!(f.fix_specific.as_deref(), Some(want), "{id}: the row's Fix");
        assert_eq!(
            crate::report_export::overlay::current_value(
                f,
                camerata_api_types::edits::EditField::Fix
            ),
            want,
            "{id}: the app's detail"
        );
    }

    let sealed = report.seal();
    let reviewed = crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new());
    let (rows, deps) = partition_rows_for(&reviewed, None, &HashMap::new(), false);

    // The Dependencies sheet and its JSON dataset.
    let mut actions = sheet_actions(&deps);
    actions.sort();
    assert_eq!(
        actions,
        vec![
            ("GHSA-1".to_string(), OVERRIDE_FIX.to_string()),
            (
                "GHSA-2".to_string(),
                "Add an override for orphan to >= 1.0.5.".to_string()
            ),
        ],
        "the Dependencies sheet"
    );
    let json = serde_json::to_value(&deps).unwrap();
    for d in json.as_array().unwrap() {
        let action = d["action"].as_str().unwrap_or_default();
        assert!(
            action.starts_with("Add an override for orphan to >= "),
            "dependencies.json: {d}"
        );
    }

    // The workbook's Fix: its fix and its worked example.
    let fixes = subgroups::fix_facts(&reviewed, &rows, &deps, None, true);
    let fix = fixes
        .iter()
        .find(|f| f.to_do.iter().any(|s| s.headline.starts_with("orphan@")))
        .expect("the orphan Fix");
    assert_eq!(
        fix.label,
        "Add an override for orphan from 1.0.0 to >= 1.1.0"
    );
    assert_eq!(
        fix.fix,
        format!("{OVERRIDE_FIX} This upgrade closes 2 advisories."),
        "the Fix's fix"
    );
    assert_eq!(fix.worked_example, OVERRIDE_FIX, "the worked example");
    for text in [&fix.label, &fix.summary, &fix.fix, &fix.worked_example] {
        assert!(!text.contains("Upgrade orphan"), "{text:?}");
        assert!(!text.contains("Upgrade each package"), "{text:?}");
    }

    // The PDF's data.
    let pdf = crate::report_export::build_report_json(
        &reviewed,
        None,
        &crate::report_export::ReportOptions::default(),
    );
    let pdf = serde_json::to_string(&pdf).unwrap();
    assert!(
        pdf.contains(OVERRIDE_FIX),
        "the PDF's data states the override"
    );
    assert!(!pdf.contains("Upgrade orphan"), "the PDF's data");
}

#[test]
fn a_saved_override_row_states_the_override_with_no_folder() {
    // The first regroup stores the action on the row; a later recheck of the saved run has no
    // folder and still states the override, even with the detected text back on the row.
    let dir = project();
    let first = settled(rows(), &sources(&dir));
    let mut saved = first.findings.clone();
    for f in &mut saved {
        f.fix_specific = Some(detected_fix("orphan", "1.1.0"));
    }
    let again = settled(saved, &[]);
    assert_eq!(
        row(&again, "GHSA-1").fix_specific.as_deref(),
        Some(OVERRIDE_FIX)
    );
}

#[test]
fn a_package_whose_tree_was_not_read_keeps_the_package_upgrade() {
    // No folder, no stored action: the stage cannot tell the package is reached by nothing, so
    // the row and the sheet keep the plain upgrade.
    let report = settled(rows(), &[]);
    assert_eq!(
        row(&report, "GHSA-1").fix_specific.as_deref(),
        Some(detected_fix("orphan", "1.1.0").as_str())
    );
    let sealed = report.seal();
    let reviewed = crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new());
    let (_, deps) = partition_rows_for(&reviewed, None, &HashMap::new(), false);
    for (_, action) in sheet_actions(&deps) {
        assert!(action.starts_with("Upgrade to >= "), "{action:?}");
    }
}

#[test]
fn a_row_whose_stored_override_names_another_package_never_states_that_override() {
    // A stored action is read back from the row on a recheck. One that names another package (an
    // edited or damaged capture) must not make the row tell the client to override that package.
    let mut f = advisory("orphan@1.0.0", "1.1.0", "high", "GHSA-1");
    f.captures.insert(
        crate::dep_upgrade_groups::UPGRADE_CAPTURE.to_string(),
        "override:lodash".to_string(),
    );
    assert_eq!(crate::dep_upgrade_groups::OverrideUpgrade::of(&f), None);
    assert_eq!(crate::dep_upgrade_groups::row_action_text(&f), None);
    // The row's own package is the override.
    f.captures.insert(
        crate::dep_upgrade_groups::UPGRADE_CAPTURE.to_string(),
        "override:orphan".to_string(),
    );
    assert_eq!(
        crate::dep_upgrade_groups::row_action_text(&f).as_deref(),
        Some(OVERRIDE_FIX)
    );
}

/// The worked example of a Fix whose every row is an override row states the Fix's own sentence,
/// the highest fixed version, even when the row with the lower version comes first.
#[test]
fn the_override_worked_example_names_the_highest_version_when_a_lower_row_comes_first() {
    let dir = project();
    let report = settled(
        vec![
            advisory("orphan@1.0.0", "1.0.5", "medium", "GHSA-2"),
            advisory("orphan@1.0.0", "1.1.0", "high", "GHSA-1"),
        ],
        &sources(&dir),
    );
    let sealed = report.seal();
    let reviewed = crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new());
    let (rows, deps) = partition_rows_for(&reviewed, None, &HashMap::new(), false);
    let fixes = subgroups::fix_facts(&reviewed, &rows, &deps, None, true);
    let fix = fixes
        .iter()
        .find(|f| f.to_do.iter().any(|s| s.headline.starts_with("orphan@")))
        .expect("the orphan Fix");
    assert_eq!(
        fix.fix,
        format!("{OVERRIDE_FIX} This upgrade closes 2 advisories."),
        "the Fix's fix"
    );
    assert_eq!(fix.worked_example, OVERRIDE_FIX, "the worked example");
}
