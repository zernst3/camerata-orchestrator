//! The import of a run made the way `camerata inspect` makes it (#858): the record through
//! [`crate::run_store::RunStore::create`], the report through [`crate::onboard::audit_repos`], and
//! both fingerprints through the functions those use. No fingerprint is set by hand here: the
//! hand-set placeholders the other tests used to share hid that the record's and the report's
//! fingerprints are of two different kinds. Every folder is a temporary one; the fixture repo
//! holds made-up code and no model is called (the AI review is off).

use super::*;

/// A made-up repo for the scan: two small source files and no git history.
fn fixture_repo() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join(".git")).unwrap();
    std::fs::create_dir_all(dir.path().join("src")).unwrap();
    std::fs::write(
        dir.path().join("src/lib.rs"),
        "pub fn total(a: u32, b: u32) -> u32 {\n    a + b\n}\n",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("src/main.rs"),
        "fn main() {\n    println!(\"{}\", acme::total(1, 2));\n}\n",
    )
    .unwrap();
    dir
}

/// A complete command line run of the fixture repo with the rule selection `camerata inspect`
/// makes from [`fixture_rules`], its record started with `record_selection` and its report made
/// by the real scan of `report_selection` (the same selection on a real run). Returns the run's
/// folder; the state folder lives as long as the guard.
async fn inspected_run(
    repo: &tempfile::TempDir,
    record_selection: &[crate::onboard::SelectedRule],
    report_selection: &[crate::onboard::SelectedRule],
) -> PathBuf {
    let sources = vec![(REPO.to_string(), repo.path().to_path_buf())];
    let controls = crate::cost_cap::RunControls::default();
    let pin = crate::run_store::engine_pin::EnginePin::for_run(Some(fixture_rules()), &controls);
    let store = crate::run_store::RunStore::create(crate::run_store::NewRun {
        project_key: "acme-app-real".to_string(),
        repos: sources.clone(),
        models: crate::run_store::ModelsRecord::from_picks(
            Some("claude-sonnet-5-5"),
            None,
            &controls,
            "api",
            "parallel",
        ),
        ai_scan_key: crate::scan_cache::AiScanKey::new(
            &crate::ai_audit::resolve_audit_model(Some("claude-sonnet-5-5")),
            None,
            record_selection,
        ),
        args: serde_json::json!({ "client_engagement": true }),
        estimate_usd: None,
        include_alternatives: true,
        origin: crate::run_store::RunOrigin::Cli,
        project_id: None,
        pin: pin.clone(),
        rules: Some(fixture_rules()),
        restarted_from: None,
    })
    .expect("the run is created");
    let (mut report, _manifest) = crate::onboard::audit_repos(
        &crate::credentials::MemoryCredentialStore::new(),
        &sources,
        report_selection,
        Vec::new(),
        Some("claude-sonnet-5-5"),
        None,
        crate::ai_audit::ScanMode::Parallel,
        false,
        None,
        None,
        None,
        false,
        true,
        false, // run_ai_review off: no model call
        true,  // the deterministic floor runs
        None,
        crate::llm::BackendResolution::Api,
        Some(fixture_rules()),
        &std::collections::HashMap::new(),
    )
    .await;
    // What `camerata inspect` stamps before it seals and saves the report.
    report.run_id = Some(store.run_id());
    report.provenance.scanned_with = Some(crate::run_store::engine_pin::ScanBuild::from_pin(&pin));
    let sealed = report.seal();
    crate::run_store::write_report(&store.dir().join(REPORT_FILE), &sealed).unwrap();
    crate::run_store::finish_run(&store, &sealed, true, crate::run_store::ExportRefusal::None)
        .expect("the run finishes");
    let dir = store.dir().to_path_buf();
    drop(store);
    dir
}

fn state_dir() -> (tempfile::TempDir, camerata_test_env::EnvGuard) {
    let dir = tempfile::tempdir().unwrap();
    let guard = camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", dir.path());
    (dir, guard)
}

#[tokio::test(flavor = "multi_thread")]
#[serial_test::serial(process_env)]
async fn a_run_saved_by_inspect_imports_and_a_second_import_changes_nothing() {
    let _dep = camerata_test_env::EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1");
    let (_state, _guard) = state_dir();
    let repo = fixture_repo();
    let selected = fixture_selection();
    assert_eq!(selected.len(), 2, "both library rules are selected");
    let run_dir = inspected_run(&repo, &selected, &selected).await;
    let record = read_record_at(&run_dir).unwrap();
    assert!(record.settled_complete(), "the run is complete");
    let report = read_report(&record.run_id, &run_dir).unwrap();
    assert_ne!(
        report.provenance.rules_fingerprint, record.rules_fingerprint,
        "the report's and the record's fingerprints are of two kinds"
    );
    let app = app();
    let first = import_cli_run(&app.state, &request(&run_dir));
    assert!(first.is_ok(), "a run saved by inspect imports: {first:?}");
    let first = first.unwrap();
    assert!(!first.already_imported);
    assert_eq!(first.run_id, record.run_id);
    assert!(
        first.message().starts_with("Imported run"),
        "{}",
        first.message()
    );
    let second = import_cli_run(&app.state, &request(&run_dir)).expect("second import");
    assert!(second.already_imported, "the second import changes nothing");
    assert_eq!(second.entry_id, first.entry_id);
    assert!(second.message().contains("Nothing was changed"));
    assert_eq!(app.state.inspections.list(&app.project_id).len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
#[serial_test::serial(process_env)]
async fn a_report_with_a_rule_less_than_the_run_is_refused() {
    let _dep = camerata_test_env::EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1");
    let (_state, _guard) = state_dir();
    let repo = fixture_repo();
    let selected = fixture_selection();
    let run_dir = inspected_run(&repo, &selected, &selected[..1]).await;
    let app = app();
    let r = refused(&app, &request(&run_dir));
    assert_eq!(r.code(), "engine_pin_mismatch");
    assert!(
        r.to_string()
            .contains("the report's rule selection is not the one the run was started with"),
        "{r}"
    );
}

#[tokio::test(flavor = "multi_thread")]
#[serial_test::serial(process_env)]
async fn a_report_with_a_rule_more_than_the_run_is_refused() {
    let _dep = camerata_test_env::EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1");
    let (_state, _guard) = state_dir();
    let repo = fixture_repo();
    let selected = fixture_selection();
    let run_dir = inspected_run(&repo, &selected[..1], &selected).await;
    let app = app();
    let r = refused(&app, &request(&run_dir));
    assert_eq!(r.code(), "engine_pin_mismatch");
    assert!(
        r.to_string().contains("rule selection is not the one"),
        "{r}"
    );
}

#[tokio::test(flavor = "multi_thread")]
#[serial_test::serial(process_env)]
async fn a_run_started_with_another_directive_is_refused() {
    let _dep = camerata_test_env::EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1");
    let (_state, _guard) = state_dir();
    let repo = fixture_repo();
    let selected = fixture_selection();
    // The run asked one rule under its other option: the same ids, another question.
    let mut other = selected.clone();
    let with_options = other
        .iter_mut()
        .find(|r| r.id == RULE_IDS[0])
        .expect("the rule with options");
    with_options.directive = format!("Check {} the first way.", RULE_IDS[0]);
    let run_dir = inspected_run(&repo, &other, &other).await;
    let app = app();
    let r = refused(&app, &request(&run_dir));
    assert_eq!(r.code(), "engine_pin_mismatch");
    assert!(
        r.to_string().contains("rule selection is not the one"),
        "{r}"
    );
}

#[test]
fn a_report_naming_a_rule_the_library_does_not_hold_is_refused() {
    let mut report = fixture_report();
    report
        .provenance
        .audited_rule_ids
        .push("ACME-NOT-IN-LIBRARY-1".to_string());
    let folder = saved_run(report);
    let app = app();
    let r = refused(&app, &request(&folder.dir));
    assert_eq!(r.code(), "engine_pin_mismatch");
    let text = r.to_string();
    assert!(text.contains("ACME-NOT-IN-LIBRARY-1"), "{text}");
    assert!(text.contains("does not hold"), "{text}");
}

#[test]
fn a_record_saved_before_the_fix_imports_without_a_rerun() {
    // The record exactly as runs saved before #858 hold it: one rule fingerprint, the scan key's
    // directives fingerprint, and nothing else about the selection.
    let record = run_record_json(RUN);
    assert_eq!(
        record["rules_fingerprint"],
        record["ai_scan_key"]["directives_fingerprint"]
    );
    let keys: Vec<&String> = record.as_object().unwrap().keys().collect();
    assert!(
        !keys.iter().any(|k| k.contains("selection")),
        "the record holds no field added by the fix: {keys:?}"
    );
    let report = fixture_report();
    assert_ne!(
        report.provenance.rules_fingerprint,
        record["rules_fingerprint"].as_str().unwrap(),
        "its report's fingerprint is of the other kind"
    );
    let folder = saved_run(report);
    let app = app();
    let done = import_cli_run(&app.state, &request(&folder.dir));
    assert!(done.is_ok(), "a run saved before the fix imports: {done:?}");
}
