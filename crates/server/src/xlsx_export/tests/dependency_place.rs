//! A dependency advisory's place is its package in its lockfile, the same in the review tree and
//! in the workbook's Fix (#610). Every test runs the real path: the rows are regrouped by
//! `settle_dependency_upgrades` before they are exported, as a scan and a recheck do.

use super::tables::Cell;
use super::*;

fn advisory_at(lock: &str, coord: &str, severity: &str, id: &str) -> Finding {
    let mut f = Finding {
        repo: "owner/repo".to_string(),
        path: lock.to_string(),
        line: 0,
        rule_id: crate::dep_audit::DEP_AUDIT_RULE_ID.to_string(),
        severity: severity.to_string(),
        snippet: coord.to_string(),
        detail: format!("{id} affects {coord}"),
        status: "active".to_string(),
        kind: Some(camerata_api_types::audit::FindingKind::Defect),
        located: true,
        ..Finding::default()
    };
    f.captures.insert("advisory".to_string(), id.to_string());
    f.captures
        .insert("osv_fixed_version".to_string(), "9.9.9".to_string());
    f
}

fn advisory(coord: &str, severity: &str, id: &str) -> Finding {
    advisory_at("package-lock.json", coord, severity, id)
}

fn carried(mut f: Finding) -> Finding {
    f.status = "carried-baseline".to_string();
    f
}

/// The regrouped, sealed report's dependency Fixes in plan order, with the tree's place count.
fn dependency_fixes(
    report: ScanReport,
    sources: &[(String, std::path::PathBuf)],
) -> (usize, Vec<subgroups::FixFacts>) {
    let mut report = report;
    report.assign_site_keys();
    crate::dep_upgrade_groups::settle_dependency_upgrades(&mut report, sources);
    let tree_places = report.tree.as_ref().unwrap().places.len();
    let sealed = report.seal();
    let reviewed = crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new());
    let (rows, deps) = partition_rows_for(&reviewed, None, &HashMap::new(), false);
    let fixes = subgroups::plan_facts(&reviewed, &rows, &deps, None)
        .into_iter()
        .filter(|f| f.rule_id == crate::dep_audit::DEP_AUDIT_RULE_ID)
        .collect();
    (tree_places, fixes)
}

fn one_fix(report: ScanReport) -> (usize, subgroups::FixFacts) {
    let (places, mut fixes) = dependency_fixes(report, &[]);
    assert_eq!(fixes.len(), 1, "one upgrade, one Fix");
    (places, fixes.remove(0))
}

#[test]
fn a_package_at_two_versions_in_one_lockfile_is_one_place_in_the_tree_and_the_workbook() {
    let report = report_with(
        vec![
            advisory("lodash@4.17.0", "high", "G1"),
            advisory("lodash@3.10.1", "high", "G2"),
        ],
        vec![],
    );
    let (tree_places, fix) = one_fix(report);
    assert_eq!(tree_places, 1, "the tree");
    // The Fix lists each advisory (a dependency Fix never merges advisories into one site), so its
    // place set is read from the sites' place keys: both advisories are at one place.
    let places: std::collections::HashSet<_> =
        fix.to_do.iter().map(subgroups::SiteFact::place).collect();
    assert_eq!(fix.to_do.len(), 2, "both advisories stay listed");
    assert_eq!(places.len(), 1, "the workbook Fix's place set");
    assert_eq!(fix.ignored, 0, "the ignored count");
    assert_eq!(
        fix.to_do_places.len(),
        1,
        "the Places cell counts one package once"
    );
    assert_eq!(fix.found_places.len(), 1);
}

#[test]
fn a_dependency_fix_counts_places_by_package_in_a_lockfile_and_names_no_place_it_does_not_have() {
    // One upgrade (lodash) found in two lockfiles: three advisories, two places.
    let report = report_with(
        vec![
            advisory_at("a/package-lock.json", "lodash@4.17.0", "high", "G1"),
            advisory_at("a/package-lock.json", "lodash@4.17.0", "high", "G2"),
            advisory_at("b/package-lock.json", "lodash@4.16.0", "high", "G3"),
        ],
        vec![],
    );
    let (_, fix) = one_fix(report);
    assert_eq!(fix.to_do.len(), 3, "every advisory stays listed");
    assert_eq!(fix.to_do_places.len(), 2, "two lockfiles, two places");
    assert_eq!(fix.found_places.len(), 2);
    let rule = &fix.rules[0];
    assert_eq!(rule.places, 2);
    assert!(
        rule.only_at.is_empty(),
        "the rule is at every place of the Fix: {:?}",
        rule.only_at
    );
}

#[test]
fn a_dependency_fix_has_the_severity_of_its_highest_advisory() {
    let report = report_with(
        vec![
            advisory("qs@6.0.1", "medium", "G1"),
            advisory("qs@6.0.1", "critical", "G2"),
            advisory("qs@6.0.1", "low", "G3"),
        ],
        vec![],
    );
    let (_, fix) = one_fix(report);
    assert_eq!(fix.severity, "Critical");
}

#[test]
fn a_suppressed_advisory_is_shown_in_its_fix_but_drives_neither_severity_nor_places() {
    // One upgrade: a carried High beside an active Medium.
    let report = report_with(
        vec![
            carried(advisory("qs@6.0.1", "high", "G1")),
            advisory("qs@6.0.1", "medium", "G2"),
        ],
        vec![],
    );
    let (_, fix) = one_fix(report);
    assert_eq!(fix.severity, "Medium", "the carried High does not set it");
    assert_eq!(
        fix.to_do.len(),
        1,
        "only the active advisory is still to fix"
    );
    assert_eq!(fix.to_do_places.len(), 1);
    assert_eq!(
        fix.found_places.len(),
        1,
        "the carried one shares the place"
    );
}

#[test]
fn a_via_fix_with_one_suppressed_package_counts_only_the_places_still_to_fix() {
    // web brings in qs and minimist; the baseline carries the qs advisory.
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
    let report = report_with(
        vec![
            carried(advisory("qs@6.0.1", "high", "G1")),
            advisory("minimist@1.2.0", "medium", "G2"),
        ],
        vec![],
    );
    let sources = vec![("owner/repo".to_string(), dir.path().to_path_buf())];
    let (_, fixes) = dependency_fixes(report, &sources);
    assert_eq!(fixes.len(), 1, "both packages are one upgrade of web");
    assert_eq!(
        fixes[0].to_do_places.len(),
        1,
        "only minimist is still to fix"
    );
    assert_eq!(fixes[0].severity, "Medium");
    assert_eq!(fixes[0].found_places.len(), 2, "both are listed");
}

#[test]
fn a_dependency_fix_of_only_suppressed_advisories_is_not_in_the_plan() {
    // An old sealed report: every advisory of one upgrade carried by the baseline.
    let rows = vec![
        carried(advisory("qs@6.0.1", "high", "G1")),
        carried(advisory("qs@6.0.1", "high", "G2")),
    ];
    let mut report = report_with(rows, vec![]);
    report.assign_site_keys();
    crate::dep_upgrade_groups::settle_dependency_upgrades(&mut report, &[]);
    let sealed = report.seal();
    let reviewed = crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new());
    let (rows, deps) = partition_rows_for(&reviewed, None, &HashMap::new(), false);
    assert_eq!(deps.len(), 2, "the advisories are still exported");
    let plan = subgroups::plan_facts(&reviewed, &rows, &deps, None);
    assert!(
        plan.iter()
            .all(|f| f.rule_id != crate::dep_audit::DEP_AUDIT_RULE_ID),
        "a Fix of only suppressed advisories is not a change to make"
    );
}

#[test]
fn a_dependency_fix_with_one_live_advisory_among_suppressed_ones_is_in_the_plan() {
    let report = report_with(
        vec![
            carried(advisory("qs@6.0.1", "high", "G1")),
            advisory("qs@6.0.1", "high", "G2"),
        ],
        vec![],
    );
    let (_, fix) = one_fix(report);
    assert_eq!(fix.to_do.len(), 1);
}

/// The "Go to" cell of the one dependency Fix on the Fix plan, and the Dependencies rows (sorted,
/// as the sheet prints them) its link can land on.
fn go_cell_and_deps(report: ScanReport) -> (Cell, Vec<(String, bool)>) {
    let mut report = report;
    report.assign_site_keys();
    crate::dep_upgrade_groups::settle_dependency_upgrades(&mut report, &[]);
    let sealed = report.seal();
    let reviewed = crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new());
    let (rows, deps) = partition_rows_for(&reviewed, None, &HashMap::new(), false);
    let groups =
        subgroups::in_plan_order(subgroups::fix_facts(&reviewed, &rows, &deps, None, false));
    let sorted = sheets::sorted_deps(&deps);
    let lay = sheets::Layout::new(&rows, &groups, &sorted, false, false);
    let table = sheets::fix_plan_table(&lay, "");
    let col = table
        .cols
        .iter()
        .position(|c| c.header == vocabulary::H_GO_TO_PLACES)
        .expect("the Go to column");
    assert_eq!(table.rows.len(), 1, "one Fix in the plan");
    let deps_listed = sorted
        .iter()
        .map(|d| {
            (
                d.advisory.clone(),
                crate::finding_status::is_suppressed(&d.status),
            )
        })
        .collect();
    (table.rows[0][col].clone(), deps_listed)
}

#[test]
fn the_plan_link_counts_distinct_advisories_still_to_fix_once_each() {
    // One advisory found in two lockfiles, and a second advisory in one: three rows, two advisories.
    let report = report_with(
        vec![
            advisory_at("a/package-lock.json", "qs@6.0.1", "high", "GHSA-1"),
            advisory_at("b/package-lock.json", "qs@6.0.1", "high", "GHSA-1"),
            advisory_at("a/package-lock.json", "qs@6.0.1", "high", "GHSA-2"),
        ],
        vec![],
    );
    let (cell, _) = go_cell_and_deps(report);
    match cell {
        Cell::Link { text, .. } => assert_eq!(text, "2 advisories"),
        other => panic!("the cell is not a link: {other:?}"),
    }
    assert_eq!(sheets::dependency_go_text(1), "1 advisory");
}

#[test]
fn the_plan_link_of_a_mixed_fix_lands_on_the_first_advisory_still_to_fix() {
    // The carried High sorts first on the Dependencies sheet; the link must skip it.
    let report = report_with(
        vec![
            carried(advisory("qs@6.0.1", "high", "GHSA-1")),
            advisory("qs@6.0.1", "medium", "GHSA-2"),
        ],
        vec![],
    );
    let (cell, listed) = go_cell_and_deps(report);
    assert!(listed[0].1, "the carried advisory is first on the sheet");
    match cell {
        Cell::Link { row, text, .. } => {
            let first_open = listed
                .iter()
                .position(|(_, suppressed)| !suppressed)
                .unwrap();
            assert_eq!(row as usize, first_open + 1, "a row still to fix");
            assert_eq!(text, "1 advisory");
        }
        other => panic!("the cell is not a link: {other:?}"),
    }
}

#[test]
fn a_dependency_upgrade_found_in_two_repos_is_one_fix_in_each_after_the_regroup() {
    // The regroup already makes one group for each (repo, action), so the split by repository
    // (#612) finds a dependency Fix in one repository: two Fixes, none listing two repositories.
    let mut other = advisory("lodash@4.17.0", "high", "G2");
    other.repo = "other/repo".to_string();
    let mut report = report_with(vec![advisory("lodash@4.17.0", "high", "G1"), other], vec![]);
    report.repos.push("other/repo".to_string());
    let (_, fixes) = dependency_fixes(report, &[]);
    assert_eq!(
        fixes.len(),
        2,
        "{:?}",
        fixes.iter().map(|f| &f.repo).collect::<Vec<_>>()
    );
    for fx in &fixes {
        let repos: std::collections::HashSet<_> = fx.to_do.iter().map(|s| s.repo.clone()).collect();
        assert_eq!(repos.len(), 1, "no Fix lists two repositories");
    }
}
