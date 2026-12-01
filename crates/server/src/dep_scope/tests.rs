//! The scope of a dependency advisory and the one-level lowering of a development-only one
//! (#692). Synthetic folders only (acme-*).

use super::*;
use std::path::Path;

const REPO: &str = "acme/app";

fn advisory(lock: &str, coord: &str, sev: &str, id: &str) -> Finding {
    let mut f = Finding {
        repo: REPO.to_string(),
        path: lock.to_string(),
        line: 0,
        rule_id: DEP_AUDIT_RULE_ID.to_string(),
        severity: sev.to_string(),
        snippet: coord.to_string(),
        detail: format!("{id} affects {coord}, fixed in 9.9.9"),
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

fn report_of(rows: Vec<Finding>) -> crate::onboard::ScanReport {
    let mut report = crate::release_gate::test_scan_report();
    report.findings = rows;
    report.assign_site_keys();
    report.attach_tree();
    report
}

fn write(dir: &Path, rel: &str, text: &str) {
    let p = dir.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

fn sources(dir: &Path) -> Vec<(String, PathBuf)> {
    vec![(REPO.to_string(), dir.to_path_buf())]
}

/// Settle one row against `dir` and return it.
fn settled(dir: &Path, row: Finding) -> Finding {
    let mut report = report_of(vec![row]);
    settle_dependency_scopes(&mut report, &sources(dir));
    report.findings.remove(0)
}

fn scope_of(f: &Finding) -> &str {
    f.captures.get(SCOPE_CAPTURE).map_or("", String::as_str)
}

// ── npm ──────────────────────────────────────────────────────────────────────────────────────

const NPM_MANIFEST: &str = r#"{
  "name": "acme-app",
  "dependencies": { "express": "^4.0.0" },
  "devDependencies": { "jest": "^29.0.0" }
}"#;

fn npm_lock(entries: &str) -> String {
    format!(
        r#"{{
  "name": "acme-app",
  "lockfileVersion": 3,
  "packages": {{
    "": {{ "name": "acme-app", "dependencies": {{ "express": "^4.0.0" }}, "devDependencies": {{ "jest": "^29.0.0" }} }},
    {entries}
  }}
}}"#
    )
}

fn npm_dir(entries: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "package.json", NPM_MANIFEST);
    write(dir.path(), "package-lock.json", &npm_lock(entries));
    dir
}

#[test]
fn a_direct_dev_dependency_is_development_and_one_level_lower() {
    let dir = npm_dir(
        r#""node_modules/express": { "version": "4.0.0" },
    "node_modules/jest": { "version": "29.0.0", "dev": true }"#,
    );
    let f = settled(
        dir.path(),
        advisory("package-lock.json", "jest@29.0.0", "high", "GHSA-aaaa"),
    );
    assert_eq!(scope_of(&f), "development");
    assert_eq!(f.severity, "medium");
    assert_eq!(f.captures[ORIGINAL_SEVERITY_CAPTURE], "high");
}

#[test]
fn a_transitive_dev_package_is_development_by_the_lockfile_flag() {
    let dir = npm_dir(
        r#""node_modules/express": { "version": "4.0.0" },
    "node_modules/jest": { "version": "29.0.0", "dev": true, "dependencies": { "glob": "^7.0.0" } },
    "node_modules/glob": { "version": "7.1.0", "dev": true }"#,
    );
    let f = settled(
        dir.path(),
        advisory("package-lock.json", "glob@7.1.0", "critical", "GHSA-bbbb"),
    );
    assert_eq!(scope_of(&f), "development");
    assert_eq!(f.severity, "high");
}

#[test]
fn a_dev_optional_package_is_development() {
    let dir = npm_dir(r#""node_modules/fsevents": { "version": "2.3.0", "devOptional": true }"#);
    let f = settled(
        dir.path(),
        advisory("package-lock.json", "fsevents@2.3.0", "high", "GHSA-cccc"),
    );
    assert_eq!(scope_of(&f), "development");
    assert_eq!(f.severity, "medium");
}

#[test]
fn a_production_package_keeps_its_severity_and_says_production() {
    let dir = npm_dir(r#""node_modules/express": { "version": "4.0.0" }"#);
    let f = settled(
        dir.path(),
        advisory("package-lock.json", "express@4.0.0", "high", "GHSA-dddd"),
    );
    assert_eq!(scope_of(&f), "production");
    assert_eq!(f.severity, "high");
    assert!(!f.captures.contains_key(ORIGINAL_SEVERITY_CAPTURE));
}

#[test]
fn a_package_installed_twice_is_production_when_one_copy_ships() {
    let dir = npm_dir(
        r#""node_modules/qs": { "version": "6.0.0" },
    "node_modules/jest/node_modules/qs": { "version": "6.0.0", "dev": true }"#,
    );
    let f = settled(
        dir.path(),
        advisory("package-lock.json", "qs@6.0.0", "high", "GHSA-eeee"),
    );
    assert_eq!(scope_of(&f), "production");
    assert_eq!(f.severity, "high");
}

#[test]
fn a_version_one_lockfile_reads_the_nested_dev_flag() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "package.json", NPM_MANIFEST);
    write(
        dir.path(),
        "package-lock.json",
        r#"{ "lockfileVersion": 1, "dependencies": {
            "jest": { "version": "29.0.0", "dev": true,
              "dependencies": { "glob": { "version": "7.1.0", "dev": true } } },
            "express": { "version": "4.0.0" } } }"#,
    );
    let f = settled(
        dir.path(),
        advisory("package-lock.json", "glob@7.1.0", "high", "GHSA-ffff"),
    );
    assert_eq!(scope_of(&f), "development");
    assert_eq!(f.severity, "medium");
}

// ── Cargo ────────────────────────────────────────────────────────────────────────────────────

fn cargo_dir() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "Cargo.toml",
        r#"[package]
name = "acme-app"
version = "0.1.0"

[dependencies]
serde = "1"

[dev-dependencies]
proptest = "1"
"#,
    );
    write(
        dir.path(),
        "Cargo.lock",
        r#"version = 3

[[package]]
name = "acme-app"
version = "0.1.0"
dependencies = ["proptest", "serde"]

[[package]]
name = "proptest"
version = "1.0.0"
source = "registry+https://github.com/rust-lang/crates.io-index"
dependencies = ["rand 0.8.0", "serde"]

[[package]]
name = "rand"
version = "0.8.0"
source = "registry+https://github.com/rust-lang/crates.io-index"

[[package]]
name = "serde"
version = "1.0.0"
source = "registry+https://github.com/rust-lang/crates.io-index"
"#,
    );
    dir
}

#[test]
fn a_cargo_dev_dependency_and_what_only_it_brings_in_are_development() {
    let dir = cargo_dir();
    let direct = settled(
        dir.path(),
        advisory("Cargo.lock", "proptest@1.0.0", "high", "RUSTSEC-2000-0001"),
    );
    assert_eq!(scope_of(&direct), "development");
    assert_eq!(direct.severity, "medium");
    let transitive = settled(
        dir.path(),
        advisory("Cargo.lock", "rand@0.8.0", "high", "RUSTSEC-2000-0002"),
    );
    assert_eq!(scope_of(&transitive), "development");
    assert_eq!(transitive.severity, "medium");
}

#[test]
fn a_cargo_package_a_normal_dependency_also_needs_is_production() {
    let dir = cargo_dir();
    // `serde` is both a normal dependency and a dependency of the dev dependency.
    let f = settled(
        dir.path(),
        advisory("Cargo.lock", "serde@1.0.0", "high", "RUSTSEC-2000-0003"),
    );
    assert_eq!(scope_of(&f), "production");
    assert_eq!(f.severity, "high");
}

#[test]
fn a_cargo_workspace_member_dev_dependency_is_development() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "Cargo.toml",
        "[workspace]\nmembers = [\"crates/*\"]\n",
    );
    write(
        dir.path(),
        "crates/core/Cargo.toml",
        "[package]\nname = \"acme-core\"\nversion = \"0.1.0\"\n\n[dev-dependencies]\ncriterion = \"0.5\"\n",
    );
    write(
        dir.path(),
        "Cargo.lock",
        r#"version = 3

[[package]]
name = "acme-core"
version = "0.1.0"
dependencies = ["criterion"]

[[package]]
name = "criterion"
version = "0.5.0"
source = "registry+https://github.com/rust-lang/crates.io-index"
"#,
    );
    let f = settled(
        dir.path(),
        advisory(
            "Cargo.lock",
            "criterion@0.5.0",
            "critical",
            "RUSTSEC-2000-0004",
        ),
    );
    assert_eq!(scope_of(&f), "development");
    assert_eq!(f.severity, "high");
}

// ── pub ──────────────────────────────────────────────────────────────────────────────────────

const PUBSPEC_LOCK: &str = r#"# Generated by pub
packages:
  http:
    dependency: "direct main"
    description:
      name: http
    source: hosted
    version: "1.0.0"
  test:
    dependency: "direct dev"
    description:
      name: test
    source: hosted
    version: "1.24.0"
  async:
    dependency: transitive
    description:
      name: async
    source: hosted
    version: "2.11.0"
sdks:
  dart: ">=3.0.0 <4.0.0"
"#;

#[test]
fn a_pub_direct_dev_dependency_is_development_and_a_direct_main_one_is_production() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "pubspec.lock", PUBSPEC_LOCK);
    let dev = settled(
        dir.path(),
        advisory("pubspec.lock", "test@1.24.0", "high", "GHSA-pub-1"),
    );
    assert_eq!(scope_of(&dev), "development");
    assert_eq!(dev.severity, "medium");
    let main = settled(
        dir.path(),
        advisory("pubspec.lock", "http@1.0.0", "high", "GHSA-pub-2"),
    );
    assert_eq!(scope_of(&main), "production");
    assert_eq!(main.severity, "high");
}

#[test]
fn a_pub_transitive_package_is_unknown_while_a_dev_dependency_exists() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "pubspec.lock", PUBSPEC_LOCK);
    let f = settled(
        dir.path(),
        advisory("pubspec.lock", "async@2.11.0", "high", "GHSA-pub-3"),
    );
    assert_eq!(scope_of(&f), "unknown");
    assert_eq!(f.severity, "high", "unknown scope keeps the full severity");
}

#[test]
fn a_pub_transitive_package_is_production_when_there_is_no_dev_dependency() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "pubspec.lock",
        &PUBSPEC_LOCK.replace("direct dev", "direct main"),
    );
    let f = settled(
        dir.path(),
        advisory("pubspec.lock", "async@2.11.0", "high", "GHSA-pub-4"),
    );
    assert_eq!(scope_of(&f), "production");
}

// ── Yarn ─────────────────────────────────────────────────────────────────────────────────────

#[test]
fn a_yarn_package_reached_only_by_a_dev_dependency_is_development() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "package.json",
        r#"{ "dependencies": { "express": "^4.0.0" }, "devDependencies": { "jest": "^29.0.0" } }"#,
    );
    write(
        dir.path(),
        "yarn.lock",
        r#"# yarn lockfile v1

express@^4.0.0:
  version "4.0.0"

jest@^29.0.0:
  version "29.0.0"
  dependencies:
    glob "^7.0.0"

glob@^7.0.0:
  version "7.1.0"
"#,
    );
    let transitive = settled(
        dir.path(),
        advisory("yarn.lock", "glob@7.1.0", "high", "GHSA-yarn-1"),
    );
    assert_eq!(scope_of(&transitive), "development");
    assert_eq!(transitive.severity, "medium");
    let prod = settled(
        dir.path(),
        advisory("yarn.lock", "express@4.0.0", "high", "GHSA-yarn-2"),
    );
    assert_eq!(scope_of(&prod), "production");
    assert_eq!(prod.severity, "high");
}

// ── The levels ───────────────────────────────────────────────────────────────────────────────

fn dev_dir() -> tempfile::TempDir {
    npm_dir(r#""node_modules/jest": { "version": "29.0.0", "dev": true }"#)
}

#[test]
fn a_development_advisory_is_lowered_one_level_and_never_below_low() {
    let dir = dev_dir();
    for (from, to) in [
        ("critical", "high"),
        ("high", "medium"),
        ("medium", "low"),
        ("low", "low"),
    ] {
        let f = settled(
            dir.path(),
            advisory("package-lock.json", "jest@29.0.0", from, "GHSA-lvl"),
        );
        assert_eq!(f.severity, to, "{from}");
    }
}

#[test]
fn the_original_severity_is_kept_and_stated_beside_the_new_one() {
    let dir = dev_dir();
    let f = settled(
        dir.path(),
        advisory("package-lock.json", "jest@29.0.0", "high", "GHSA-state"),
    );
    assert_eq!(f.captures[ORIGINAL_SEVERITY_CAPTURE], "high");
    let notes = crate::severity_bounds::recorded_adjustments(&f);
    assert_eq!(
        notes,
        vec!["severity lowered from high to medium: development-only package".to_string()]
    );
    assert!(f.detail.contains("Dependency scope: development."));
    assert!(
        f.detail
            .contains("Severity lowered from high to medium: development-only package."),
        "{}",
        f.detail
    );
}

#[test]
fn a_malware_advisory_in_a_dev_package_keeps_its_full_severity() {
    let dir = dev_dir();
    let f = settled(
        dir.path(),
        advisory(
            "package-lock.json",
            "jest@29.0.0",
            "critical",
            "MAL-2025-1234",
        ),
    );
    assert_eq!(scope_of(&f), "development");
    assert_eq!(f.severity, "critical");
    assert!(!f.captures.contains_key(ORIGINAL_SEVERITY_CAPTURE));
}

#[test]
fn a_dev_package_that_runs_an_install_script_keeps_its_full_severity() {
    let dir = npm_dir(
        r#""node_modules/esbuild": { "version": "0.19.0", "dev": true, "hasInstallScript": true }"#,
    );
    let f = settled(
        dir.path(),
        advisory("package-lock.json", "esbuild@0.19.0", "high", "GHSA-inst"),
    );
    assert_eq!(scope_of(&f), "development");
    assert_eq!(f.captures[INSTALL_SCRIPT_CAPTURE], "true");
    assert_eq!(f.severity, "high");
}

#[test]
fn a_known_exploited_dev_advisory_and_a_placeholder_severity_are_not_lowered() {
    let dir = dev_dir();
    let mut kev = advisory("package-lock.json", "jest@29.0.0", "critical", "GHSA-kev");
    kev.captures.insert(
        crate::vuln_intel::KNOWN_EXPLOITED_CAPTURE.to_string(),
        "CVE-2025-0001".to_string(),
    );
    assert_eq!(settled(dir.path(), kev).severity, "critical");
    let mut unrated = advisory("package-lock.json", "jest@29.0.0", "medium", "GHSA-unrated");
    unrated.detail.push_str(SEVERITY_UNKNOWN_NOTE);
    assert_eq!(settled(dir.path(), unrated).severity, "medium");
}

#[test]
fn an_unknown_scope_keeps_the_full_severity() {
    // The lockfile is a format this stage does not read.
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "pnpm-lock.yaml", "lockfileVersion: '9.0'\n");
    let f = settled(
        dir.path(),
        advisory("pnpm-lock.yaml", "jest@29.0.0", "high", "GHSA-unk"),
    );
    assert_eq!(scope_of(&f), "unknown");
    assert_eq!(f.severity, "high");
    // A transitive package of a clone with no lockfile at all.
    let empty = tempfile::tempdir().unwrap();
    let f = settled(
        empty.path(),
        advisory("package-lock.json", "glob@7.1.0", "high", "GHSA-unk2"),
    );
    assert_eq!(scope_of(&f), "unknown");
    assert_eq!(f.severity, "high");
    assert!(!f.detail.contains("Dependency scope"));
}

#[test]
fn a_package_the_lockfile_does_not_list_is_unknown() {
    let dir = dev_dir();
    let f = settled(
        dir.path(),
        advisory("package-lock.json", "left-pad@1.0.0", "high", "GHSA-gone"),
    );
    assert_eq!(scope_of(&f), "unknown");
    assert_eq!(f.severity, "high");
}

// ── Repeatable ───────────────────────────────────────────────────────────────────────────────

#[test]
fn a_second_pass_changes_nothing_and_the_original_stays_the_base() {
    let dir = dev_dir();
    let mut report = report_of(vec![advisory(
        "package-lock.json",
        "jest@29.0.0",
        "high",
        "GHSA-twice",
    )]);
    assert!(settle_dependency_scopes(&mut report, &sources(dir.path())));
    let once = serde_json::to_value(&report.findings[0]).unwrap();
    settle_dependency_scopes(&mut report, &sources(dir.path()));
    settle_dependency_scopes(&mut report, &sources(dir.path()));
    assert_eq!(serde_json::to_value(&report.findings[0]).unwrap(), once);
    assert_eq!(report.findings[0].severity, "medium");
    assert_eq!(
        report.findings[0]
            .detail
            .matches("Dependency scope")
            .count(),
        1
    );
}

#[test]
fn a_row_that_is_no_longer_development_goes_back_to_its_original_severity() {
    let dir = dev_dir();
    let mut report = report_of(vec![advisory(
        "package-lock.json",
        "jest@29.0.0",
        "high",
        "GHSA-back",
    )]);
    settle_dependency_scopes(&mut report, &sources(dir.path()));
    assert_eq!(report.findings[0].severity, "medium");
    // The lockfile now ships the package.
    write(
        dir.path(),
        "package-lock.json",
        &npm_lock(r#""node_modules/jest": { "version": "29.0.0" }"#),
    );
    settle_dependency_scopes(&mut report, &sources(dir.path()));
    let f = &report.findings[0];
    assert_eq!(f.severity, "high");
    assert_eq!(scope_of(f), "production");
    assert!(!f.captures.contains_key(ORIGINAL_SEVERITY_CAPTURE));
    assert!(crate::severity_bounds::recorded_adjustments(f).is_empty());
}

#[test]
fn a_stored_scope_is_kept_when_the_clone_has_no_lockfile_any_more() {
    let dir = dev_dir();
    let mut report = report_of(vec![advisory(
        "package-lock.json",
        "jest@29.0.0",
        "high",
        "GHSA-kept",
    )]);
    settle_dependency_scopes(&mut report, &sources(dir.path()));
    let empty = tempfile::tempdir().unwrap();
    settle_dependency_scopes(&mut report, &sources(empty.path()));
    assert_eq!(scope_of(&report.findings[0]), "development");
    assert_eq!(report.findings[0].severity, "medium");
}

#[test]
fn a_row_saved_before_scopes_existed_still_loads_and_is_settled() {
    // The row as an older build saved it: no scope, no original severity, no adjustments.
    let old = serde_json::json!({
        "repo": REPO, "path": "package-lock.json", "line": 0, "rule_id": DEP_AUDIT_RULE_ID,
        "severity": "high", "snippet": "jest@29.0.0", "detail": "GHSA-old affects jest@29.0.0",
        "status": "active", "captures": { "advisory": "GHSA-old" }
    });
    let row: Finding = serde_json::from_value(old).expect("an older row loads");
    let dir = dev_dir();
    let f = settled(dir.path(), row);
    assert_eq!(scope_of(&f), "development");
    assert_eq!(f.severity, "medium");
}

// ── Where it runs ────────────────────────────────────────────────────────────────────────────

#[test]
fn a_scan_and_a_recheck_both_settle_scopes_before_they_group_the_fixes() {
    for (name, text) in [
        ("lib.rs", include_str!("../lib.rs")),
        (
            "run_store/recheck.rs",
            include_str!("../run_store/recheck.rs"),
        ),
    ] {
        let calls: Vec<usize> = text
            .match_indices("settle_dependency_scopes(")
            .map(|(i, _)| i)
            .collect();
        let groups: Vec<usize> = text
            .match_indices("settle_dependency_upgrades(")
            .map(|(i, _)| i)
            .collect();
        assert!(!calls.is_empty(), "{name} never settles scopes");
        assert_eq!(
            calls.len(),
            groups.len(),
            "{name}: one scope pass per grouping"
        );
        for (c, g) in calls.iter().zip(&groups) {
            assert!(c < g, "{name}: scopes settle before the Fixes are grouped");
        }
    }
}
