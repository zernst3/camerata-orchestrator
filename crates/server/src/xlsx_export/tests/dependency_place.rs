//! A dependency advisory's place is its package in its lockfile, the same in the review tree and
//! in the workbook's Fix (#610).

use super::*;

fn advisory(coord: &str, severity: &str, id: &str) -> Finding {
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
        ..Finding::default()
    };
    f.captures.insert("advisory".to_string(), id.to_string());
    f.captures
        .insert("osv_fixed_version".to_string(), "9.9.9".to_string());
    f
}

fn dependency_fix(report: ScanReport) -> (usize, subgroups::FixFacts) {
    let mut report = report;
    report.assign_site_keys();
    report.attach_tree();
    let tree_places = report.tree.as_ref().unwrap().places.len();
    let sealed = report.seal();
    let reviewed = crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new());
    let (rows, deps) = partition_rows_for(&reviewed, None, &HashMap::new(), false);
    let fix = subgroups::plan_facts(&reviewed, &rows, &deps, None)
        .into_iter()
        .find(|f| f.rule_id == crate::dep_audit::DEP_AUDIT_RULE_ID)
        .expect("the dependency Fix is in the plan");
    (tree_places, fix)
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
    let (tree_places, fix) = dependency_fix(report);
    assert_eq!(tree_places, 1, "the tree");
    // The Fix lists each advisory (a dependency Fix never merges advisories into one site), so its
    // place set is read from the sites' place keys: both advisories are at one place.
    let places: std::collections::HashSet<_> =
        fix.open.iter().map(subgroups::SiteFact::place).collect();
    assert_eq!(fix.open.len(), 2, "both advisories stay listed");
    assert_eq!(places.len(), 1, "the workbook Fix's place set");
    assert_eq!(fix.ignored, 0, "the ignored count");
    assert_eq!(
        fix.open_site_total, 1,
        "the Places cell counts one package once"
    );
    assert_eq!(fix.live_sites, 1);
}

#[test]
fn a_dependency_fix_counts_places_by_package_and_names_no_place_it_does_not_have() {
    let report = report_with(
        vec![
            advisory("qs@6.0.1", "high", "G1"),
            advisory("qs@6.0.1", "high", "G2"),
            advisory("lodash@4.17.0", "high", "G3"),
        ],
        vec![],
    );
    let (_, fix) = dependency_fix(report);
    assert_eq!(fix.open.len(), 3, "every advisory stays listed");
    assert_eq!(fix.open_site_total, 2, "two packages, two places");
    assert_eq!(fix.live_sites, 2);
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
    let (_, fix) = dependency_fix(report);
    assert_eq!(fix.severity, "Critical");
}

#[test]
fn a_dependency_fix_of_only_suppressed_advisories_is_not_in_the_plan() {
    // An old sealed report: every advisory of one upgrade carried by the baseline.
    let mut rows = vec![
        advisory("qs@6.0.1", "high", "G1"),
        advisory("qs@6.0.1", "high", "G2"),
    ];
    for r in &mut rows {
        r.status = "suppressed-baseline".to_string();
    }
    let mut report = report_with(rows, vec![]);
    report.assign_site_keys();
    report.attach_tree();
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
    let mut carried = advisory("qs@6.0.1", "high", "G1");
    carried.status = "carried-baseline".to_string();
    let report = report_with(vec![carried, advisory("qs@6.0.1", "high", "G2")], vec![]);
    let (_, fix) = dependency_fix(report);
    assert_eq!(fix.open.len(), 2);
}
