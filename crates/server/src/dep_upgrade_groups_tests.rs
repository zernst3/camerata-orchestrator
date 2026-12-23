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
    // qs comes in through web, whose range allows both fixed versions (one Fix, a lockfile
    // refresh, #827); lodash is direct (one Fix).
    assert_eq!(fix_count(&report), 2, "was {before} before the stage");
    let tree = report.tree.as_ref().unwrap();
    let labels: Vec<&str> = tree
        .nodes
        .iter()
        .filter(|n| n.id.starts_with("sub:DEP-AUDIT-1/"))
        .map(|n| n.label.as_str())
        .collect();
    assert!(
        labels.contains(&"Upgrade lodash from 4.17.0 to >= 4.17.21"),
        "{labels:?}"
    );
    assert!(
        labels.contains(&"Update the lockfile to move qs from 6.0.1 to >= 6.2.0"),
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
    assert_eq!(node.label, "Upgrade lodash from 4.16.0 to >= 4.17.21");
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
    // web asks for qs at `range`: the tree says web brings qs in, and the range says whether a
    // lockfile refresh reaches the fixed version (#827).
    for (range, label) in [
        (
            "^6.0.0",
            "Update the lockfile to move qs from 6.0.1 to >= 6.0.4",
        ),
        (
            "~6.0.0",
            "Update the lockfile to move qs from 6.0.1 to >= 6.0.4",
        ),
        (
            "6.0.1",
            "Upgrade web from 1.0.0 to pull in qs 6.0.4 or later",
        ),
    ] {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            "package.json",
            r#"{"dependencies":{"web":"^1.0.0"}}"#,
        );
        write(
            dir.path(),
            "yarn.lock",
            &format!(
                "# yarn lockfile v1\n\n\nqs@{range}:\n  version \"6.0.1\"\n\nweb@^1.0.0:\n  \
                 version \"1.0.0\"\n  dependencies:\n    qs \"{range}\"\n"
            ),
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
        assert_eq!(node.label, label, "{range}");
    }
}

#[test]
fn advisories_a_refresh_fixes_and_ones_that_need_the_parent_are_two_fixes() {
    // web asks for qs ~6.0.0: the advisory fixed in 6.0.4 is fixed by a lockfile refresh, the one
    // fixed in 6.2.0 needs a web upgrade. They are two actions, so two Fixes, and each row says
    // its own (#827).
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "package.json", PKG_JSON);
    write(
        dir.path(),
        "package-lock.json",
        &NPM_LOCK.replace(r#""qs":"^6.0.0""#, r#""qs":"~6.0.0""#),
    );
    let mut report = report_of(npm_rows());
    settle_dependency_upgrades(&mut report, &sources(dir.path()));
    let tree = report.tree.as_ref().unwrap();
    let labels: Vec<&str> = tree
        .nodes
        .iter()
        .filter(|n| n.id.starts_with("sub:DEP-AUDIT-1/"))
        .map(|n| n.label.as_str())
        .collect();
    assert!(
        labels.contains(&"Update the lockfile to move qs from 6.0.1 to >= 6.0.4"),
        "{labels:?}"
    );
    assert!(
        labels.contains(&"Upgrade web from 1.0.0 to pull in qs 6.2.0 or later"),
        "{labels:?}"
    );
    assert_eq!(fix_count(&report), 3, "{labels:?}");
    let chain_of = |id: &str| -> Option<String> {
        report
            .findings
            .iter()
            .find(|f| f.captures.get("advisory").map(String::as_str) == Some(id))
            .and_then(|f| {
                f.captures
                    .get(crate::dep_upgrade_groups::CHAIN_CAPTURE)
                    .cloned()
            })
    };
    assert_eq!(chain_of("GHSA-1").as_deref(), Some("refresh"));
    assert_eq!(chain_of("GHSA-2").as_deref(), Some("upgrade:web"));
}

#[test]
fn a_lockfile_path_that_leaves_the_repo_is_not_read() {
    let dir = tempfile::tempdir().unwrap();
    assert!(read_reach(dir.path(), "../package-lock.json").is_none());
    assert!(read_reach(dir.path(), "/etc/package-lock.json").is_none());
}

fn sub_of<'a>(report: &'a crate::onboard::ScanReport, key: &str) -> &'a str {
    report
        .findings
        .iter()
        .find(|f| f.site_key == key)
        .map(|f| f.group_path[2].as_str())
        .expect("the row is in the report")
}

#[test]
fn every_advisory_row_is_in_exactly_one_sub_group_of_its_own_action() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "package.json", PKG_JSON);
    write(dir.path(), "package-lock.json", NPM_LOCK);
    let mut report = report_of(npm_rows());
    settle_dependency_upgrades(&mut report, &sources(dir.path()));
    let keys: Vec<String> = report.findings.iter().map(|f| f.site_key.clone()).collect();
    let qs: Vec<&str> = keys[..2].iter().map(|k| sub_of(&report, k)).collect();
    let lodash: Vec<&str> = keys[2..].iter().map(|k| sub_of(&report, k)).collect();
    assert_eq!(qs[0], qs[1], "both qs advisories are one upgrade");
    assert_eq!(
        lodash[0], lodash[1],
        "both lodash advisories are one upgrade"
    );
    assert_ne!(qs[0], lodash[0], "two upgrades, two groups");
    // Each row is a member of exactly one dependency node, and that node is its own group.
    let tree = report.tree.as_ref().unwrap();
    for key in &keys {
        let holders: Vec<&str> = tree
            .nodes
            .iter()
            .filter(|n| n.id.starts_with("sub:DEP-AUDIT-1/") && n.members.contains(key))
            .map(|n| n.id.as_str())
            .collect();
        assert_eq!(holders, vec![sub_of(&report, key)], "row {key}");
    }
}

#[test]
fn a_row_the_regroup_skips_never_stays_on_an_old_path_that_a_new_group_reuses() {
    // A row with no package coordinate is skipped, and its old path names the ordinal a new group
    // takes.
    let mut stale = advisory(
        "acme/app",
        "package-lock.json",
        "",
        Some("4.17.21"),
        "low",
        "G-old",
    );
    stale.group_path = vec![
        "cat:dependencies".to_string(),
        "rule:DEP-AUDIT-1".to_string(),
        "sub:DEP-AUDIT-1/1".to_string(),
    ];
    let live = advisory(
        "acme/app",
        "package-lock.json",
        "qs@6.0.1",
        Some("6.0.4"),
        "high",
        "G-new",
    );
    let mut report = report_of(vec![stale, live]);
    settle_dependency_upgrades(&mut report, &[]);
    let stale_sub = sub_of(&report, &report.findings[0].site_key.clone()).to_string();
    let live_sub = sub_of(&report, &report.findings[1].site_key.clone()).to_string();
    assert_ne!(
        stale_sub, live_sub,
        "the skipped row left the new group's id"
    );
    let tree = report.tree.as_ref().unwrap();
    let node = tree.nodes.iter().find(|n| n.id == live_sub).unwrap();
    assert_eq!(
        node.label, "Upgrade qs from 6.0.1 to >= 6.0.4",
        "the label names its own package"
    );
    assert_eq!(node.members.len(), 1);
}

#[test]
fn a_row_with_no_package_sits_in_a_group_whose_text_says_why() {
    let rows = vec![advisory(
        "acme/app",
        "package-lock.json",
        "",
        Some("1.0.0"),
        "high",
        "G1",
    )];
    let mut report = report_of(rows);
    settle_dependency_upgrades(&mut report, &[]);
    let tree = report.tree.as_ref().unwrap();
    let node = tree
        .nodes
        .iter()
        .find(|n| n.id == "sub:DEP-AUDIT-1/unplaced")
        .expect("the row is in the unplaced group");
    let text = format!(
        "{} {} {}",
        node.label,
        node.cause.clone().unwrap_or_default(),
        node.summary.clone().unwrap_or_default()
    );
    assert!(!text.contains("group reviewer"), "{text}");
    assert!(!text.contains("architect"), "{text}");
    assert!(text.contains("no package"), "{text}");
}

#[test]
fn a_carried_or_waived_advisory_is_grouped_with_its_upgrade_not_set_aside() {
    let mut carried = advisory(
        "acme/app",
        "package-lock.json",
        "qs@6.0.1",
        Some("6.0.4"),
        "high",
        "G1",
    );
    carried.status = "carried-baseline".to_string();
    let live = advisory(
        "acme/app",
        "package-lock.json",
        "qs@6.0.1",
        Some("6.0.5"),
        "high",
        "G2",
    );
    let mut report = report_of(vec![carried, live]);
    settle_dependency_upgrades(&mut report, &[]);
    let keys: Vec<String> = report.findings.iter().map(|f| f.site_key.clone()).collect();
    assert_eq!(sub_of(&report, &keys[0]), sub_of(&report, &keys[1]));
    assert_ne!(sub_of(&report, &keys[0]), "sub:DEP-AUDIT-1/unplaced");
    let tree = report.tree.as_ref().unwrap();
    let node = tree
        .nodes
        .iter()
        .find(|n| n.id == sub_of(&report, &keys[0]))
        .unwrap();
    assert_eq!(node.label, "Upgrade qs from 6.0.1 to >= 6.0.5");
}

#[test]
fn a_scoped_package_name_is_kept_whole() {
    let rows = vec![advisory(
        "acme/app",
        "package-lock.json",
        "@scope/pkg@1.2.3",
        Some("1.3.0"),
        "high",
        "G1",
    )];
    let mut report = report_of(rows);
    settle_dependency_upgrades(&mut report, &[]);
    let tree = report.tree.as_ref().unwrap();
    let node = tree
        .nodes
        .iter()
        .find(|n| n.id.starts_with("sub:DEP-AUDIT-1/"))
        .unwrap();
    assert_eq!(node.label, "Upgrade @scope/pkg from 1.2.3 to >= 1.3.0");
}

#[test]
fn a_row_with_no_package_name_is_left_out_of_every_upgrade_group_and_one_with_no_version_is_not() {
    let rows = vec![
        advisory(
            "acme/app",
            "package-lock.json",
            "",
            Some("1.0.0"),
            "high",
            "G1",
        ),
        advisory(
            "acme/app",
            "package-lock.json",
            "qs@",
            Some("1.0.0"),
            "high",
            "G2",
        ),
        advisory(
            "acme/app",
            "package-lock.json",
            "noversion",
            Some("1.0.0"),
            "high",
            "G3",
        ),
        advisory(
            "acme/app",
            "package-lock.json",
            "qs@6.0.1",
            Some("6.0.4"),
            "high",
            "G4",
        ),
    ];
    let mut report = report_of(rows);
    settle_dependency_upgrades(&mut report, &[]);
    let keys: Vec<String> = report.findings.iter().map(|f| f.site_key.clone()).collect();
    let live = sub_of(&report, &keys[3]).to_string();
    for k in [&keys[0], &keys[2]] {
        assert_ne!(
            sub_of(&report, k),
            live,
            "a row with no package name is not in the qs group"
        );
        assert_eq!(sub_of(&report, k), "sub:DEP-AUDIT-1/unplaced");
    }
    assert_eq!(
        sub_of(&report, &keys[1]),
        live,
        "a row with a package and no version joins that package's group"
    );
    let tree = report.tree.as_ref().unwrap();
    assert_eq!(
        tree.nodes
            .iter()
            .find(|n| n.id == live)
            .unwrap()
            .members
            .len(),
        2
    );
}

#[test]
fn a_package_at_two_versions_is_one_upgrade() {
    let rows = vec![
        advisory(
            "acme/app",
            "package-lock.json",
            "lodash@4.17.0",
            Some("4.17.21"),
            "high",
            "G1",
        ),
        advisory(
            "acme/app",
            "package-lock.json",
            "lodash@3.10.1",
            Some("4.17.5"),
            "high",
            "G2",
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
    assert_eq!(node.label, "Upgrade lodash from 3.10.1 to >= 4.17.21");
}

#[cfg(unix)]
#[test]
fn a_lockfile_reached_through_a_symlinked_directory_outside_the_repo_is_not_read() {
    let outside = tempfile::tempdir().unwrap();
    write(outside.path(), "package.json", PKG_JSON);
    write(outside.path(), "package-lock.json", NPM_LOCK);
    let repo = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(outside.path(), repo.path().join("linked")).unwrap();
    assert!(read_reach(repo.path(), "linked/package-lock.json").is_none());
    // The same file inside the repo is read, so the refusal is the symlink and not the format.
    write(repo.path(), "inside/package.json", PKG_JSON);
    write(repo.path(), "inside/package-lock.json", NPM_LOCK);
    assert!(read_reach(repo.path(), "inside/package-lock.json").is_some());
}

#[cfg(unix)]
#[test]
fn a_symlinked_lockfile_or_manifest_is_not_followed_out_of_the_repo() {
    let outside = tempfile::tempdir().unwrap();
    write(outside.path(), "package.json", PKG_JSON);
    write(outside.path(), "package-lock.json", NPM_LOCK);
    // A lockfile that is a link to a file outside the repository.
    let repo = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(
        outside.path().join("package-lock.json"),
        repo.path().join("package-lock.json"),
    )
    .unwrap();
    assert!(read_reach(repo.path(), "package-lock.json").is_none());
    // A manifest that is a link to a file outside: it is not read, so the direct dependencies
    // come from the lockfile's own root entry (lodash only), and qs is not reached through web.
    let repo2 = tempfile::tempdir().unwrap();
    write(
        repo2.path(),
        "package-lock.json",
        r#"{"lockfileVersion":3,"packages":{
 "":{"dependencies":{"lodash":"^4.0.0"}},
 "node_modules/web":{"version":"1.0.0","dependencies":{"qs":"^6.0.0"}},
 "node_modules/qs":{"version":"6.0.1"},
 "node_modules/lodash":{"version":"4.17.0"}}}"#,
    );
    std::os::unix::fs::symlink(
        outside.path().join("package.json"),
        repo2.path().join("package.json"),
    )
    .unwrap();
    let reach = read_reach(repo2.path(), "package-lock.json").expect("the lockfile is read");
    assert!(
        !reach
            .map
            .contains_key(&("qs".to_string(), "6.0.1".to_string())),
        "the outside manifest named web, and it was used: {reach:?}"
    );
}

fn tree_label_of(report: &crate::onboard::ScanReport, key_idx: usize) -> String {
    let key = report.findings[key_idx].site_key.clone();
    let sub = sub_of(report, &key).to_string();
    report
        .tree
        .as_ref()
        .unwrap()
        .nodes
        .iter()
        .find(|n| n.id == sub)
        .map(|n| format!("{} {}", n.label, n.cause.clone().unwrap_or_default()))
        .unwrap()
}

const MEMBER_LOCK: &str = r#"{"lockfileVersion":3,"packages":{
 "":{"name":"root","workspaces":["packages/*"]},
 "packages/app":{"name":"app","version":"1.0.0","dependencies":{"qs":"^6.0.0"}},
 "node_modules/app":{"resolved":"packages/app","link":true},
 "node_modules/qs":{"version":"6.0.1"}}}"#;

#[test]
fn an_npm_workspace_members_direct_dependency_is_an_upgrade_not_an_override() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "package.json",
        r#"{"name":"root","workspaces":["packages/*"]}"#,
    );
    write(dir.path(), "package-lock.json", MEMBER_LOCK);
    let rows = vec![advisory(
        "acme/app",
        "package-lock.json",
        "qs@6.0.1",
        Some("6.0.4"),
        "high",
        "G1",
    )];
    let mut report = report_of(rows);
    settle_dependency_upgrades(&mut report, &sources(dir.path()));
    assert_eq!(
        report.findings[0]
            .captures
            .get(UPGRADE_CAPTURE)
            .map(String::as_str),
        Some("direct:qs"),
        "the member's dependency is direct"
    );
    let text = tree_label_of(&report, 0);
    assert!(
        text.starts_with("Upgrade qs from 6.0.1 to >= 6.0.4"),
        "{text}"
    );
    assert!(!text.contains("override"), "{text}");
}

#[test]
fn a_yarn_workspace_members_direct_dependency_is_an_upgrade_not_an_override() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "package.json",
        r#"{"name":"root","dependencies":{"lodash":"^4.0.0"},"workspaces":{"packages":["packages/*"]}}"#,
    );
    write(
        dir.path(),
        "packages/app/package.json",
        r#"{"name":"app","dependencies":{"qs":"^6.0.0"}}"#,
    );
    write(
        dir.path(),
        "yarn.lock",
        "# yarn lockfile v1\n\n\nlodash@^4.0.0:\n  version \"4.17.0\"\n\nqs@^6.0.0:\n  version \"6.0.1\"\n",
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
    assert_eq!(
        report.findings[0]
            .captures
            .get(UPGRADE_CAPTURE)
            .map(String::as_str),
        Some("direct:qs"),
        "the member's dependency is direct"
    );
    let text = tree_label_of(&report, 0);
    assert!(
        text.starts_with("Upgrade qs from 6.0.1 to >= 6.0.4"),
        "{text}"
    );
    assert!(!text.contains("override"), "{text}");
}

#[test]
fn workspaces_that_cannot_be_resolved_never_claim_no_direct_dependency_reaches_a_package() {
    let dir = tempfile::tempdir().unwrap();
    // A glob this stage does not resolve: the member's dependency is not read.
    write(
        dir.path(),
        "package.json",
        r#"{"name":"root","dependencies":{"lodash":"^4.0.0"},"workspaces":["apps/**"]}"#,
    );
    write(
        dir.path(),
        "yarn.lock",
        "# yarn lockfile v1\n\n\nlodash@^4.0.0:\n  version \"4.17.0\"\n\nqs@^6.0.0:\n  version \"6.0.1\"\n",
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
    let text = tree_label_of(&report, 0);
    assert!(!text.contains("override"), "{text}");
    assert!(!text.contains("no direct dependency"), "{text}");
}

#[cfg(unix)]
#[test]
fn a_workspace_member_that_is_a_link_out_of_the_repo_is_not_read() {
    let outside = tempfile::tempdir().unwrap();
    write(
        outside.path(),
        "app/package.json",
        r#"{"name":"app","dependencies":{"qs":"^6.0.0"}}"#,
    );
    let repo = tempfile::tempdir().unwrap();
    write(
        repo.path(),
        "package.json",
        r#"{"workspaces":["packages/app"]}"#,
    );
    std::fs::create_dir_all(repo.path().join("packages")).unwrap();
    std::os::unix::fs::symlink(outside.path().join("app"), repo.path().join("packages/app"))
        .unwrap();
    let (members, complete) = workspace_manifests(
        repo.path(),
        &std::fs::canonicalize(repo.path()).unwrap(),
        r#"{"workspaces":["packages/app"]}"#,
    );
    assert!(members.is_empty(), "{members:?}");
    assert!(
        !complete,
        "a listed member that was not read makes the tree incomplete"
    );
}

fn root_real_of(dir: &Path) -> PathBuf {
    std::fs::canonicalize(dir).unwrap()
}

#[test]
fn a_listed_member_with_no_package_json_makes_the_tree_incomplete() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "packages/ok/package.json", r#"{"name":"ok"}"#);
    std::fs::create_dir_all(dir.path().join("packages/empty")).unwrap();
    let root = r#"{"workspaces":["packages/*"]}"#;
    let (members, complete) = workspace_manifests(dir.path(), &root_real_of(dir.path()), root);
    assert_eq!(members.len(), 1);
    assert!(
        !complete,
        "the folder with no package.json was listed and not read"
    );
    // An explicit path with no manifest is the same.
    let (_, complete) = workspace_manifests(
        dir.path(),
        &root_real_of(dir.path()),
        r#"{"workspaces":["packages/missing"]}"#,
    );
    assert!(!complete);
}

#[test]
fn a_listed_member_whose_package_json_does_not_parse_makes_the_tree_incomplete() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "packages/bad/package.json", "{ not json");
    let (members, complete) = workspace_manifests(
        dir.path(),
        &root_real_of(dir.path()),
        r#"{"workspaces":["packages/bad"]}"#,
    );
    assert!(members.is_empty());
    assert!(!complete);
}

#[test]
fn every_member_read_leaves_the_tree_complete() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "packages/a/package.json", r#"{"name":"a"}"#);
    write(dir.path(), "packages/b/package.json", r#"{"name":"b"}"#);
    let (members, complete) = workspace_manifests(
        dir.path(),
        &root_real_of(dir.path()),
        r#"{"workspaces":["packages/*"]}"#,
    );
    assert_eq!(members.len(), 2);
    assert!(complete);
}

#[cfg(unix)]
#[test]
fn a_workspace_folder_that_is_a_link_out_of_the_repo_is_not_listed() {
    let outside = tempfile::tempdir().unwrap();
    write(outside.path(), "secret-a/package.json", r#"{"name":"a"}"#);
    let repo = tempfile::tempdir().unwrap();
    // `packages` itself is a link to a folder outside the repo.
    std::os::unix::fs::symlink(outside.path(), repo.path().join("packages")).unwrap();
    let (members, complete) = workspace_manifests(
        repo.path(),
        &root_real_of(repo.path()),
        r#"{"workspaces":["packages/*"]}"#,
    );
    assert!(members.is_empty(), "nothing outside is read");
    assert!(!complete);
    // A linked entry inside a folder that is inside the repo is not followed either.
    let repo2 = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(repo2.path().join("packages")).unwrap();
    std::os::unix::fs::symlink(
        outside.path().join("secret-a"),
        repo2.path().join("packages/a"),
    )
    .unwrap();
    let (members, complete) = workspace_manifests(
        repo2.path(),
        &root_real_of(repo2.path()),
        r#"{"workspaces":["packages/*"]}"#,
    );
    assert!(members.is_empty());
    assert!(!complete);
}

#[test]
fn a_package_with_no_version_is_classed_like_the_same_package_with_one() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "package.json", PKG_JSON);
    write(dir.path(), "package-lock.json", NPM_LOCK);
    let rows = vec![
        advisory(
            "acme/app",
            "package-lock.json",
            "lodash@",
            Some("4.17.5"),
            "high",
            "G1",
        ),
        advisory(
            "acme/app",
            "package-lock.json",
            "lodash@4.17.0",
            Some("4.17.21"),
            "high",
            "G2",
        ),
    ];
    let mut report = report_of(rows);
    settle_dependency_upgrades(&mut report, &sources(dir.path()));
    let keys: Vec<String> = report.findings.iter().map(|f| f.site_key.clone()).collect();
    assert_eq!(
        sub_of(&report, &keys[0]),
        sub_of(&report, &keys[1]),
        "one upgrade, one Fix"
    );
    assert_eq!(fix_count(&report), 1);
}

#[test]
fn a_workspaces_entry_that_is_not_a_string_makes_the_tree_incomplete() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "packages/a/package.json", r#"{"name":"a"}"#);
    let (members, complete) = workspace_manifests(
        dir.path(),
        &root_real_of(dir.path()),
        r#"{"workspaces":[1,"packages/a"]}"#,
    );
    assert_eq!(members.len(), 1, "the readable entry is still read");
    assert!(
        !complete,
        "the entry that cannot be interpreted is a member not read"
    );
    // A workspaces field of another shape is the same.
    for root in [
        r#"{"workspaces":"packages/a"}"#,
        r#"{"workspaces":{"nohoist":["x"]}}"#,
    ] {
        let (_, complete) = workspace_manifests(dir.path(), &root_real_of(dir.path()), root);
        assert!(!complete, "{root}");
    }
    // No workspaces at all is complete.
    let (_, complete) =
        workspace_manifests(dir.path(), &root_real_of(dir.path()), r#"{"name":"x"}"#);
    assert!(complete);
}

#[cfg(unix)]
#[test]
fn a_workspace_folder_that_cannot_be_listed_makes_the_tree_incomplete() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "packages/a/package.json", r#"{"name":"a"}"#);
    let packages = dir.path().join("packages");
    std::fs::set_permissions(&packages, std::fs::Permissions::from_mode(0o000)).unwrap();
    let readable = std::fs::read_dir(&packages).is_ok();
    let (members, complete) = workspace_manifests(
        dir.path(),
        &root_real_of(dir.path()),
        r#"{"workspaces":["packages/*"]}"#,
    );
    // Put the folder back so the temporary folder can be removed.
    std::fs::set_permissions(&packages, std::fs::Permissions::from_mode(0o755)).unwrap();
    if readable {
        // Running with rights that ignore permissions (root): nothing to prove here.
        return;
    }
    assert!(members.is_empty());
    assert!(!complete, "the folder could not be listed");
}

#[test]
fn versions_of_reads_one_version_by_lookup_and_every_version_when_none_is_stored() {
    // Two workspace members: a has web 1.0.0 (brings qs 6.0.1 in), b has web 2.0.0 (brings qs
    // 6.2.0 in). With a version, only the web versions that reach that qs are named; with no
    // version (a row an earlier build stored as `qs@`), every web version that reaches any qs.
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "package.json", r#"{"workspaces":["a","b"]}"#);
    write(
        dir.path(),
        "package-lock.json",
        r#"{"lockfileVersion":3,"packages":{
 "":{"workspaces":["a","b"]},
 "a":{"dependencies":{"web":"^1.0.0"}},
 "b":{"dependencies":{"web":"^2.0.0"}},
 "a/node_modules/web":{"version":"1.0.0","dependencies":{"qs":"^6.0.0"}},
 "b/node_modules/web":{"version":"2.0.0","dependencies":{"qs":"^6.2.0"}},
 "node_modules/qs":{"version":"6.0.1"},
 "b/node_modules/qs":{"version":"6.2.0"}}}"#,
    );
    let reach = read_reach(dir.path(), "package-lock.json").expect("the tree");
    let set = |vs: &[&str]| {
        vs.iter()
            .map(|v| v.to_string())
            .collect::<BTreeSet<String>>()
    };
    assert_eq!(reach.versions_of("web", "qs", "6.0.1"), set(&["1.0.0"]));
    assert_eq!(reach.versions_of("web", "qs", "6.2.0"), set(&["2.0.0"]));
    assert_eq!(reach.versions_of("web", "qs", ""), set(&["1.0.0", "2.0.0"]));
    assert!(reach.versions_of("web", "qs", "9.9.9").is_empty());
    assert!(reach.versions_of("lodash", "qs", "6.0.1").is_empty());
    assert!(reach.versions_of("lodash", "qs", "").is_empty());
}
