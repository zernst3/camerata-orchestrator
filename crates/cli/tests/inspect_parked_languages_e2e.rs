#![allow(clippy::unwrap_used)]
//! Smoke test of the switched-off languages (#1787), over the whole command line path:
//! `camerata inspect` of a small made-up Go app with a planted key, as shipped. The key is found,
//! no Go rule is checked, and the package's data file says that the Go rules were not applied.
//! With Go switched on the line is gone. No model is called.

use std::io::Read;
use std::path::Path;

use camerata::inspect_cmd::{run_inspect_with_key_presence, InspectArgs};
use camerata_secrets::{fixtures::planted, SecretShape};
use camerata_server::llm::ProjectBackend;
use camerata_test_env::EnvGuard;

const LINE: &str = "Go: read under the general rules only; the rules for Go were not applied in \
                    this inspection.";

fn go_app(dir: &Path) {
    let key = planted(SecretShape::AwsAccessKeyId).value;
    std::fs::write(dir.join("go.mod"), "module example.test/app\n\ngo 1.22\n").unwrap();
    std::fs::write(
        dir.join("main.go"),
        format!("package main\n\nconst key = \"{key}\"\n\nfunc main() {{}}\n"),
    )
    .unwrap();
    for args in [
        &["init", "-q", "-b", "main"][..],
        &["config", "user.email", "parked-smoke@example.test"],
        &["config", "user.name", "Parked Smoke"],
        &["add", "."],
        &["commit", "-q", "-m", "fixture"],
    ] {
        let out = std::process::Command::new("git")
            .args(camerata_server::test_git::DETERMINISTIC_GIT)
            .current_dir(dir)
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}");
    }
}

/// The arguments of a run whose AI review is left out by the API backend having no key, so no
/// model is called (as in `inspect_e2e.rs`).
fn floor_only_args(repo: &Path, export: &Path) -> InspectArgs {
    InspectArgs {
        repo: repo.to_path_buf(),
        also_repos: Vec::new(),
        repo_names: Vec::new(),
        export: export.to_path_buf(),
        backend: ProjectBackend::Api,
        batch: false,
        realtime: false,
        model: None,
        calibration_model: None,
        fix_model: None,
        clone_judge_model: None,
        group_review_model: None,
        dup_check_model: None,
        rule_fit_model: None,
        escalation_rate: None,
        escalation_floor: None,
        full: true,
        verbose: false,
        max_cost_usd: None,
        efficiency: Vec::new(),
        client: "Example Client Ltd".to_string(),
        client_engagement: false,
        run_client_tooling: false,
        consensus: false,
        finder: Default::default(),
        exclude: Vec::new(),
    }
}

/// `json/inspection.json` of the package the command writes for the Go app, with the setting in
/// force.
async fn inspected() -> serde_json::Value {
    let root = tempfile::tempdir().unwrap();
    let app = root.path().join("app");
    std::fs::create_dir(&app).unwrap();
    go_app(&app);
    let export = root.path().join("inspection.zip");
    run_inspect_with_key_presence(floor_only_args(&app, &export), false)
        .await
        .unwrap();
    let bytes = std::fs::read(&export).unwrap();
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut text = String::new();
    archive
        .by_name("json/inspection.json")
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    serde_json::from_str(&text).unwrap()
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_go_app_is_inspected_without_the_go_rules_and_the_package_says_so() {
    if !camerata_test_env::typst_on_path() {
        eprintln!("skipping a_go_app_is_inspected_without_the_go_rules: no typst");
        return;
    }
    let _dep_audit = EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1");
    let _semgrep = EnvGuard::set("CAMERATA_DISABLE_SEMGREP", "1");
    let _as_shipped = EnvGuard::remove("CAMERATA_FEATURE_PARKED_LANGUAGES");
    let data = inspected().await.to_string();
    assert!(data.contains(LINE), "{data}");
    assert!(
        data.contains("main.go") && data.contains("SEC-NO-"),
        "the planted key is found: {data}"
    );
    assert!(!data.contains("\"GO-"), "no Go rule is named: {data}");

    let _go = EnvGuard::set("CAMERATA_FEATURE_PARKED_LANGUAGES_GO", "true");
    let on = inspected().await.to_string();
    assert!(!on.contains(LINE), "{on}");
    assert!(on.contains("main.go"), "{on}");
}
