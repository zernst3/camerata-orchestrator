//! The upgrade-action grouping of dependency advisories (#610).

use super::*;
use std::path::Path;

fn advisory(
    repo: &str,
    lock: &str,
    coord: &str,
    fixed: Option<&str>,
    sev: &str,
    id: &str,
) -> Finding {
    let mut f = Finding {
        repo: repo.to_string(),
        path: lock.to_string(),
        line: 0,
        rule_id: DEP_AUDIT_RULE_ID.to_string(),
        severity: sev.to_string(),
        snippet: coord.to_string(),
        detail: format!("{id} affects {coord}"),
        status: "active".to_string(),
        kind: Some(camerata_api_types::audit::FindingKind::Defect),
        located: true,
        ..Finding::default()
    };
    f.captures.insert("advisory".to_string(), id.to_string());
    if let Some(v) = fixed {
        f.captures
            .insert("osv_fixed_version".to_string(), v.to_string());
    }
    f
}

fn report_of(rows: Vec<Finding>) -> crate::onboard::ScanReport {
    let mut report = crate::release_gate::test_scan_report();
    report.findings = rows;
    report.assign_site_keys();
    report.attach_tree();
    report
}

fn fix_count(report: &crate::onboard::ScanReport) -> usize {
    report
        .tree
        .as_ref()
        .map(|t| {
            t.fixes
                .iter()
                .filter(|f| f.rules.iter().any(|r| r == DEP_AUDIT_RULE_ID))
                .count()
        })
        .unwrap_or(0)
}

fn write(dir: &Path, rel: &str, text: &str) {
    let p = dir.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

const PKG_JSON: &str = r#"{"name":"app","dependencies":{"web":"^1.0.0","lodash":"^4.0.0"}}"#;
const NPM_LOCK: &str = r#"{"lockfileVersion":3,"packages":{
 "":{"name":"app","dependencies":{"web":"^1.0.0","lodash":"^4.0.0"}},
 "node_modules/web":{"version":"1.0.0","dependencies":{"qs":"^6.0.0"}},
 "node_modules/qs":{"version":"6.0.1"},
 "node_modules/lodash":{"version":"4.17.0"}}}"#;

fn npm_rows() -> Vec<Finding> {
    vec![
        advisory(
            "acme/app",
            "package-lock.json",
            "qs@6.0.1",
            Some("6.0.4"),
            "high",
            "GHSA-1",
        ),
        advisory(
            "acme/app",
            "package-lock.json",
            "qs@6.0.1",
            Some("6.2.0"),
            "critical",
            "GHSA-2",
        ),
        advisory(
            "acme/app",
            "package-lock.json",
            "lodash@4.17.0",
            Some("4.17.21"),
            "medium",
            "GHSA-3",
        ),
        advisory(
            "acme/app",
            "package-lock.json",
            "lodash@4.17.0",
            Some("4.17.5"),
            "low",
            "GHSA-4",
        ),
    ]
}

fn sources(dir: &Path) -> Vec<(String, PathBuf)> {
    vec![("acme/app".to_string(), dir.to_path_buf())]
}

#[test]
fn direct_and_transitive_advisories_make_one_fix_per_upgrade_action() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "package.json", PKG_JSON);
    write(dir.path(), "package-lock.json", NPM_LOCK);
    let mut report = report_of(npm_rows());
    let before = fix_count(&report);
    settle_dependency_upgrades(&mut report, &sources(dir.path()));
    // qs comes in through web (one Fix); lodash is direct (one Fix).
    assert_eq!(fix_count(&report), 2, "was {before} before the stage");
    let tree = report.tree.as_ref().unwrap();
    let labels: Vec<&str> = tree
        .nodes
        .iter()
        .filter(|n| n.id.starts_with("sub:DEP-AUDIT-1/"))
        .map(|n| n.label.as_str())
        .collect();
    assert!(
        labels.iter().any(|l| *l == "Upgrade lodash to >= 4.17.21"),
        "{labels:?}"
    );
    assert!(
        labels.iter().any(|l| l.starts_with("Upgrade web ")),
        "{labels:?}"
    );
    // every advisory row is in exactly one sub-group
    assert!(report.findings.iter().all(|f| f.group_path.len() == 3));
}

#[test]
fn a_package_in_two_lockfiles_of_one_repo_is_one_fix_with_the_highest_fixed_version() {
    let rows = vec![
        advisory(
            "acme/app",
            "a/package-lock.json",
            "lodash@4.17.0",
            Some("4.17.5"),
            "low",
            "G1",
        ),
        advisory(
            "acme/app",
            "b/package-lock.json",
            "lodash@4.16.0",
            Some("4.17.21"),
            "high",
            "G2",
        ),
        advisory(
            "acme/app",
            "b/package-lock.json",
            "lodash@4.16.0",
            Some("4.17.9"),
            "high",
            "G3",
        ),
    ];
    let mut report = report_of(rows);
    settle_dependency_upgrades(&mut report, &[]);
    assert_eq!(fix_count(&report), 1);
    let tree = report.tree.as_ref().unwrap();
    let node = tree
        .nodes
        .iter()
        .find(|n| n.id.starts_with("sub:DEP-AUDIT-1/"))
        .unwrap();
    assert_eq!(node.id, "sub:DEP-AUDIT-1/1");
    assert_eq!(node.label, "Upgrade lodash to >= 4.17.21");
    assert_eq!(
        node.members.len(),
        3,
        "every advisory stays visible in its Fix"
    );
}

#[test]
fn rows_with_no_fixed_version_are_their_own_group() {
    let rows = vec![
        advisory(
            "acme/app",
            "package-lock.json",
            "oldcrypt@1.0.0",
            None,
            "high",
            "G1",
        ),
        advisory(
            "acme/app",
            "package-lock.json",
            "tinyparse@1.0.0",
            Some("1.2.0"),
            "high",
            "G2",
        ),
        advisory(
            "acme/app",
            "package-lock.json",
            "tinyparse@1.0.0",
            None,
            "high",
            "G3",
        ),
    ];
    let mut report = report_of(rows);
    settle_dependency_upgrades(&mut report, &[]);
    assert_eq!(fix_count(&report), 3);
}

#[test]
fn the_same_package_in_two_repos_is_two_fixes() {
    let rows = vec![
        advisory(
            "acme/a",
            "package-lock.json",
            "lodash@4.17.0",
            Some("4.17.21"),
            "high",
            "G1",
        ),
        advisory(
            "acme/b",
            "package-lock.json",
            "lodash@4.17.0",
            Some("4.17.21"),
            "high",
            "G1",
        ),
    ];
    let mut report = report_of(rows);
    settle_dependency_upgrades(&mut report, &[]);
    assert_eq!(fix_count(&report), 2);
}

#[test]
fn a_saved_report_regroups_from_stored_rows_alone_and_matches_the_fresh_grouping() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "package.json", PKG_JSON);
    write(dir.path(), "package-lock.json", NPM_LOCK);
    let mut fresh = report_of(npm_rows());
    settle_dependency_upgrades(&mut fresh, &sources(dir.path()));
    // The saved report carries the stored action; no folder is needed to group it again.
    let mut saved = report_of(fresh.findings.clone());
    settle_dependency_upgrades(&mut saved, &[]);
    let paths = |r: &crate::onboard::ScanReport| -> Vec<Vec<String>> {
        r.findings.iter().map(|f| f.group_path.clone()).collect()
    };
    assert_eq!(fix_count(&saved), 2);
    assert_eq!(paths(&fresh), paths(&saved));
    assert!(
        !settle_dependency_upgrades(&mut saved, &[]),
        "a second pass moves nothing"
    );
}

#[test]
fn a_transitive_package_no_direct_dependency_reaches_gets_an_override() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "package.json",
        r#"{"dependencies":{"web":"^1.0.0"}}"#,
    );
    write(
        dir.path(),
        "package-lock.json",
        r#"{"lockfileVersion":3,"packages":{"":{},"node_modules/web":{"version":"1.0.0"},"node_modules/orphan":{"version":"1.0.0"}}}"#,
    );
    let rows = vec![advisory(
        "acme/app",
        "package-lock.json",
        "orphan@1.0.0",
        Some("1.1.0"),
        "high",
        "G1",
    )];
    let mut report = report_of(rows);
    settle_dependency_upgrades(&mut report, &sources(dir.path()));
    let tree = report.tree.as_ref().unwrap();
    let node = tree
        .nodes
        .iter()
        .find(|n| n.id.starts_with("sub:DEP-AUDIT-1/"))
        .unwrap();
    assert!(
        node.label.starts_with("Add an override for orphan"),
        "{}",
        node.label
    );
}

#[test]
fn a_classic_yarn_lock_is_read_for_its_tree() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "package.json",
        r#"{"dependencies":{"web":"^1.0.0"}}"#,
    );
    write(
        dir.path(),
        "yarn.lock",
        "# yarn lockfile v1\n\n\nqs@^6.0.0:\n  version \"6.0.1\"\n\nweb@^1.0.0:\n  version \"1.0.0\"\n  dependencies:\n    qs \"^6.0.0\"\n",
    );
    let rows = vec![advisory(
        "acme/app",
        "yarn.lock",
        "qs@6.0.1",
        Some("6.0.4"),
        "high",
        "G1",
    )];
    let mut report = report_of(rows);
    settle_dependency_upgrades(&mut report, &sources(dir.path()));
    let tree = report.tree.as_ref().unwrap();
    let node = tree
        .nodes
        .iter()
        .find(|n| n.id.starts_with("sub:DEP-AUDIT-1/"))
        .unwrap();
    assert!(node.label.starts_with("Upgrade web "), "{}", node.label);
}

#[test]
fn a_lockfile_path_that_leaves_the_repo_is_not_read() {
    let dir = tempfile::tempdir().unwrap();
    assert!(read_reach(dir.path(), "../package-lock.json").is_none());
    assert!(read_reach(dir.path(), "/etc/package-lock.json").is_none());
}
