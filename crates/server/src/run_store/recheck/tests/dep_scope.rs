//! The recheck settles the scope of a saved run's dependency advisories from the clone's
//! manifests and lockfiles, with no model call (#692). Synthetic data only (acme-*).

use super::*;

const MANIFEST: &str = r#"{
  "name": "acme-app",
  "dependencies": { "express": "^4.0.0" },
  "devDependencies": { "jest": "^29.0.0", "esbuild": "^0.19.0" }
}"#;

const LOCK: &str = r#"{
  "name": "acme-app",
  "lockfileVersion": 3,
  "packages": {
    "": { "name": "acme-app" },
    "node_modules/express": { "version": "4.0.0" },
    "node_modules/jest": { "version": "29.0.0", "dev": true },
    "node_modules/glob": { "version": "7.1.0", "dev": true },
    "node_modules/esbuild": { "version": "0.19.0", "dev": true, "hasInstallScript": true }
  }
}"#;

fn dep_row(coord: &str, severity: &str, id: &str) -> Finding {
    let mut f = Finding {
        repo: REPO.to_string(),
        path: "web/package-lock.json".to_string(),
        line: 0,
        rule_id: crate::dep_audit::DEP_AUDIT_RULE_ID.to_string(),
        severity: severity.to_string(),
        snippet: coord.to_string(),
        detail: format!("{id} affects {coord}, fixed in 9.9.9"),
        status: "active".to_string(),
        kind: Some(FindingKind::Defect),
        located: true,
        ..Finding::default()
    };
    f.captures.insert("advisory".to_string(), id.to_string());
    f.captures
        .insert("osv_fixed_version".to_string(), "9.9.9".to_string());
    f
}

/// Put the manifest and lockfile into the saved run's clone, commit them, and point the saved
/// run at that tree: the run "read" a clone that holds them.
fn plant(saved: &Saved, with_lock: bool) {
    let repo = saved.repo.path();
    std::fs::create_dir_all(repo.join("web")).unwrap();
    std::fs::write(repo.join("web/package.json"), MANIFEST).unwrap();
    if with_lock {
        std::fs::write(repo.join("web/package-lock.json"), LOCK).unwrap();
    }
    let g = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .args(crate::test_git::DETERMINISTIC_GIT)
            .current_dir(repo)
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}");
    };
    g(&["add", "."]);
    g(&["commit", "-q", "-m", "manifests"]);
    let now = crate::run_store::tree_state(repo);
    let path = crate::run_store::runs_dir()
        .join(&saved.run_id)
        .join("run.json");
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    for r in v["repos"].as_array_mut().unwrap() {
        r["commit"] = serde_json::json!(now.commit);
        r["tree_at_start"] = serde_json::json!(now.digest);
        r["tree_at_end"] = serde_json::json!(now.digest);
    }
    std::fs::write(&path, serde_json::to_vec(&v).unwrap()).unwrap();
    edit_saved_findings(&crate::run_store::runs_dir().join(&saved.run_id), |rows| {
        for row in [
            dep_row("jest@29.0.0", "high", "GHSA-jest"),
            dep_row("glob@7.1.0", "critical", "GHSA-glob"),
            dep_row("express@4.0.0", "high", "GHSA-express"),
            dep_row("esbuild@0.19.0", "high", "GHSA-esbuild"),
            dep_row("jest@29.0.0", "critical", "MAL-2025-0001"),
        ] {
            rows.push(serde_json::to_value(row).unwrap());
        }
    });
}

fn row<'a>(report: &'a ScanReport, coord: &str, id: &str) -> &'a Finding {
    report
        .findings
        .iter()
        .find(|f| f.snippet == coord && f.captures.get("advisory").map(String::as_str) == Some(id))
        .unwrap_or_else(|| panic!("no row {coord} {id}"))
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_saved_run_rechecks_into_the_development_only_severities_with_zero_calls() {
    let saved = saved_run(NORMAL).await;
    plant(&saved, true);
    let llm = Counting::garbage();
    let done = recheck(&saved, ReaskFlag::Off, &llm)
        .await
        .expect("the recheck passes");
    assert_eq!(llm.calls(), 0, "no model call at all");
    let report = &done.report;
    let jest = row(report, "jest@29.0.0", "GHSA-jest");
    assert_eq!(jest.severity, "medium", "high, one level down");
    assert_eq!(jest.captures["dep_scope"], "development");
    assert_eq!(jest.captures["dep_severity_original"], "high");
    assert_eq!(row(report, "glob@7.1.0", "GHSA-glob").severity, "high");
    assert_eq!(
        row(report, "express@4.0.0", "GHSA-express").severity,
        "high"
    );
    assert_eq!(
        row(report, "express@4.0.0", "GHSA-express").captures["dep_scope"],
        "production"
    );
    assert_eq!(
        row(report, "esbuild@0.19.0", "GHSA-esbuild").severity,
        "high",
        "an install script keeps the full severity"
    );
    assert_eq!(
        row(report, "jest@29.0.0", "MAL-2025-0001").severity,
        "critical",
        "a malware advisory keeps the full severity"
    );
    assert_eq!(report.ledger.total_unaccounted(), 0);
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_clone_with_no_lockfile_gives_unknown_scope_to_every_development_looking_package() {
    let saved = saved_run(NORMAL).await;
    plant(&saved, false);
    let llm = Counting::garbage();
    let done = recheck(&saved, ReaskFlag::Off, &llm)
        .await
        .expect("the recheck passes");
    assert_eq!(llm.calls(), 0);
    let glob = row(&done.report, "glob@7.1.0", "GHSA-glob");
    assert_eq!(glob.captures["dep_scope"], "unknown");
    assert_eq!(glob.severity, "critical", "unknown keeps the full severity");
    // The manifest alone never proves a package is development-only.
    let jest = row(&done.report, "jest@29.0.0", "GHSA-jest");
    assert_eq!(jest.captures["dep_scope"], "unknown");
    assert_eq!(jest.severity, "high");
    assert_eq!(
        row(&done.report, "express@4.0.0", "GHSA-express").captures["dep_scope"],
        "production"
    );
}
