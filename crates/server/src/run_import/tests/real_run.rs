//! The import of a run made the way `camerata inspect` makes it (#858): the record through
//! [`crate::run_store::RunStore::create`], the report through [`crate::onboard::audit_repos`], and
//! both fingerprints through the functions those use. No fingerprint and no audited id is set by
//! hand here: the hand-set placeholders the other tests used to share hid that the record's and
//! the report's fingerprints are of two different kinds, and that the scan drops the rules it
//! cannot assess from the report while the record keeps them. The fixture library holds such
//! rules ([`NEVER_SCANNED_IDS`]), and the scan's own filter drops them. Every folder is a
//! temporary one; the fixture repo holds made-up code and no model is called (the AI review is
//! off).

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

/// `selected` without the rule `id`.
fn without(
    selected: &[crate::onboard::SelectedRule],
    id: &str,
) -> Vec<crate::onboard::SelectedRule> {
    let out: Vec<_> = selected.iter().filter(|r| r.id != id).cloned().collect();
    assert_eq!(out.len() + 1, selected.len(), "{id} was selected");
    out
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
    let mut ids: Vec<&str> = selected.iter().map(|r| r.id.as_str()).collect();
    ids.sort_unstable();
    let mut every: Vec<&str> = RULE_IDS.iter().chain(&NEVER_SCANNED_IDS).copied().collect();
    every.sort_unstable();
    assert_eq!(ids, every, "the run starts with every rule of the library");
    let run_dir = inspected_run(&repo, &selected, &selected).await;
    let record = read_record_at(&run_dir).unwrap();
    assert!(record.settled_complete(), "the run is complete");
    let report = read_report(&record.run_id, &run_dir).unwrap();
    assert_ne!(
        report.provenance.rules_fingerprint, record.rules_fingerprint,
        "the report's and the record's fingerprints are of two kinds"
    );
    let mut audited = report.provenance.audited_rule_ids.clone();
    audited.sort_unstable();
    let mut scanned = RULE_IDS.to_vec();
    scanned.sort_unstable();
    assert_eq!(
        audited, scanned,
        "the scan drops the rules it cannot assess from the report"
    );
    assert!(
        report
            .stacks
            .iter()
            .any(|s| s.repo == REPO && s.languages.iter().any(|l| l == "Rust")),
        "the scan detects the repo's Rust stack: {:?}",
        report.stacks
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
    // The scan assessed one rule less than the run started with; every never-scanned rule is
    // still in both.
    let run_dir = inspected_run(&repo, &selected, &without(&selected, RULE_IDS[1])).await;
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
    let run_dir = inspected_run(&repo, &without(&selected, RULE_IDS[1]), &selected).await;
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
    // The run asked one rule under its other option: the same ids, another question. Every
    // never-scanned rule is in the selection, so only the scanned rule's directive differs.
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
    assert!(text.contains("do not hold"), "{text}");
}

#[test]
fn a_report_saying_it_scanned_a_rule_a_scan_cannot_assess_is_refused() {
    let mut report = fixture_report();
    report
        .provenance
        .audited_rule_ids
        .push(NEVER_SCANNED_IDS[0].to_string());
    let folder = saved_run(report);
    let app = app();
    let r = refused(&app, &request(&folder.dir));
    assert_eq!(r.code(), "engine_pin_mismatch");
    let text = r.to_string();
    assert!(text.contains(NEVER_SCANNED_IDS[0]), "{text}");
    assert!(text.contains("cannot assess"), "{text}");
}

/// A run record as builds before #858 wrote it, literal but for what the running build
/// computes: the store schema, the engine and build versions, the prompt schemas, the rule digest
/// and the scan key's directives fingerprint (the started selection's, as `camerata inspect`
/// computed it). It keeps one rule fingerprint and nothing else about the selection.
fn record_written_before_the_fix() -> String {
    r#"{
  "schema": @SCHEMA@,
  "run_id": "run-acme-20261126-0001",
  "created_at": "2026-11-26T20:00:00Z",
  "updated_at": "2026-11-26T20:40:00Z",
  "status": "complete",
  "origin": "cli",
  "attempt": 1,
  "engine_version": "@ENGINE@",
  "pin": {
    "build": {
      "version": "@VERSION@",
      "commit": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
      "dirty": false,
      "prompt_schema": @PROMPT@,
      "clone_prompt_schema": @CLONE_PROMPT@
    },
    "corpus_version": "@DIGEST@",
    "clone_judge_model": "claude-haiku-5-5"
  },
  "project_key": "acme-app-1234abcd",
  "repos": [
    {
      "name": "acme/app",
      "dir": "/Users/auditor/clients/acme-app",
      "commit": "0123456789abcdef0123456789abcdef01234567",
      "clean": true,
      "tree_at_start": "tree-digest"
    }
  ],
  "models": {
    "audit": "claude-sonnet-5-5",
    "calibration": "claude-sonnet-5-5",
    "fix": "claude-haiku-5-5",
    "backend": "api",
    "mode": "parallel",
    "resolved": true
  },
  "rules_fingerprint": "@FP@",
  "ai_scan_key": {
    "audit_model": "claude-sonnet-5-5",
    "calibration_model": "",
    "prompt_schema_version": @PROMPT@,
    "directives_fingerprint": "@FP@"
  },
  "nonce_seed": "00",
  "args": {},
  "plan": [
    {
      "id": "merge",
      "kind": "merge",
      "status": "done"
    }
  ]
}"#
    .replace(
        "@SCHEMA@",
        &crate::run_store::STORE_SCHEMA_VERSION.to_string(),
    )
    .replace("@ENGINE@", &crate::run_store::engine_version())
    .replace("@VERSION@", env!("CARGO_PKG_VERSION"))
    .replace(
        "@CLONE_PROMPT@",
        &crate::onboard::clone_advisory::cache::PROMPT_SCHEMA_VERSION.to_string(),
    )
    .replace(
        "@PROMPT@",
        &crate::ai_audit::AUDIT_PROMPT_SCHEMA_VERSION.to_string(),
    )
    .replace("@DIGEST@", &digest())
    .replace("@FP@", &record_fingerprint(&fixture_selection()))
}

#[test]
fn a_record_saved_before_the_fix_imports_without_a_rerun() {
    let text = record_written_before_the_fix();
    let record: serde_json::Value = serde_json::from_str(&text).expect("the old record parses");
    let report = fixture_report();
    assert_ne!(
        report.provenance.rules_fingerprint,
        record["rules_fingerprint"].as_str().unwrap(),
        "its report's fingerprint is of the other kind"
    );
    assert!(
        NEVER_SCANNED_IDS.iter().all(|id| !report
            .provenance
            .audited_rule_ids
            .iter()
            .any(|a| a == id)),
        "its report lists only the rules the scan assessed"
    );
    let folder = run_folder_with(&record, None);
    std::fs::write(folder.dir.join("run.json"), text.as_bytes()).unwrap();
    crate::run_store::write_report(&folder.dir.join(REPORT_FILE), &report.seal()).unwrap();
    let app = app();
    let done = import_cli_run(&app.state, &request(&folder.dir));
    assert!(done.is_ok(), "a run saved before the fix imports: {done:?}");
}

#[test]
fn a_record_that_started_without_a_rule_every_stack_selects_is_refused() {
    // The report is the fixture run's; the record's selection lacks a never-scanned rule the
    // curated selection picks for every stack, so it is not the selection that report's run
    // started with.
    let mut record = run_record_json(RUN);
    let fp = record_fingerprint(&without(&fixture_selection(), NEVER_SCANNED_IDS[0]));
    record["rules_fingerprint"] = fp.clone().into();
    record["ai_scan_key"]["directives_fingerprint"] = fp.into();
    let folder = run_folder_with(&record, None);
    crate::run_store::write_report(&folder.dir.join(REPORT_FILE), &fixture_report().seal())
        .unwrap();
    let app = app();
    let r = refused(&app, &request(&folder.dir));
    assert_eq!(r.code(), "engine_pin_mismatch");
    assert!(
        r.to_string().contains("rule selection is not the one"),
        "{r}"
    );
}

#[tokio::test(flavor = "multi_thread")]
#[serial_test::serial(process_env)]
async fn a_run_whose_live_library_has_since_gained_a_rule_imports_without_a_rerun() {
    let _dep = camerata_test_env::EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1");
    let (_state, _guard) = state_dir();
    let repo = fixture_repo();
    let selected = fixture_selection();
    let run_dir = inspected_run(&repo, &selected, &selected).await;
    // Days later the library holds one rule more, a scanned one the curated selection would now
    // pick: a fresh selection's fingerprint differs from the run's, the run's own rules do not.
    let mut grown = fixture_rules().clone();
    grown.push(library_rule("ACME-IMPORT-NEW-1", false));
    assert_ne!(
        record_fingerprint(&selection_from(&grown)),
        read_record_at(&run_dir).unwrap().rules_fingerprint
    );
    let app = app();
    let done = import_cli_run(
        &app.state,
        &ImportRequest {
            rules: Some(&grown),
            ..request(&run_dir)
        },
    );
    assert!(
        done.is_ok(),
        "the run imports with the rules it kept: {done:?}"
    );
}

/// #889: the sessions a command line run listed in its folder as it made its calls go onto the
/// project's inspection when the run is imported, so deleting the project's source removes them
/// even when the report itself never named them (stage 2's, an earlier attempt's).
#[tokio::test(flavor = "multi_thread")]
#[serial_test::serial(process_env)]
async fn an_import_carries_the_runs_session_list_onto_the_inspection() {
    let _dep = camerata_test_env::EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1");
    let (_state, _guard) = state_dir();
    let repo = fixture_repo();
    let selected = fixture_selection();
    let run_dir = inspected_run(&repo, &selected, &selected).await;
    let listed = [
        "5b0e1c52-9d3a-4c1e-8f60-0a1b2c3d4e5f",
        "6c1f2d63-ae4b-4d2f-9071-1b2c3d4e5f60",
    ];
    // What the sink wrote, one line per spawned call.
    let lines: Vec<String> = listed
        .iter()
        .map(|id| {
            serde_json::to_string(&camerata_llm::session_sink::ModelSession {
                session_id: (*id).to_string(),
                cwd: "/Users/auditor/clients/acme-app".to_string(),
                created_at: "2026-12-08T10:00:00Z".to_string(),
            })
            .unwrap()
        })
        .collect();
    std::fs::write(
        crate::session_lists::run_list_path(&run_dir),
        lines.join("\n") + "\n",
    )
    .unwrap();
    let app = app();

    import_cli_run(&app.state, &request(&run_dir)).expect("the run imports");

    let entry = app.state.inspections.latest(&app.project_id).unwrap();
    let on_entry: Vec<&str> = entry
        .model_sessions
        .iter()
        .map(|s| s.session_id.as_str())
        .collect();
    for id in listed {
        assert!(
            on_entry.contains(&id),
            "the listed session {id} is on the inspection: {on_entry:?}"
        );
    }
}
