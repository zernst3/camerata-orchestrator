use crate::reinspection::earlier::{
    CommitId, CommitPair, EarlierInspection, InspectionId, LinkPurpose, PackageHash,
};
use crate::run_store::{read_record, RunStore, RunStoreError};

fn earlier(id: &str) -> EarlierInspection {
    let commit = |c: &str| CommitId::new(&c.repeat(40)).expect("a full commit");
    EarlierInspection {
        inspection: InspectionId(id.to_string()),
        package: PackageHash("ab".repeat(32)),
        purpose: LinkPurpose::AfterFixes,
        inspected_at: "2026-11-02T10:00:00Z".to_string(),
        released_at: "2026-11-05T12:00:00Z".to_string(),
        repos: vec![CommitPair {
            repo: "acme/api".to_string(),
            from: commit("1"),
            to: commit("2"),
        }],
        rules_fingerprint: "rules-1".to_string(),
        rule_digest: Some("sha256:rules".to_string()),
    }
}

#[test]
#[serial_test::serial(process_env)]
fn the_link_is_saved_before_any_model_call_and_a_resume_keeps_it() {
    let state = tempfile::tempdir().expect("state");
    let _guard = camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", state.path());
    let repo = tempfile::tempdir().expect("repo");
    let store = crate::run_store::rule_snapshot::tests::new_run(repo.path(), None, None)
        .expect("the run is created");
    let run = store.run_id();

    // A run that continues from nothing says nothing about it.
    let first = std::fs::read_to_string(store.dir().join("run.json")).expect("run.json");
    assert!(!first.contains("\"earlier\""), "{first}");

    store.record_earlier(earlier("insp-1")).expect("recorded");
    let saved = read_record(&run).expect("reads back");
    assert_eq!(saved.earlier, Some(earlier("insp-1")));
    // The same again is fine; another inspection is not.
    store.record_earlier(earlier("insp-1")).expect("the same");
    let refused = store
        .record_earlier(earlier("insp-2"))
        .expect_err("refused");
    assert!(matches!(refused, RunStoreError::Refused(_)), "{refused}");
    drop(store);

    let resumed = RunStore::open(&run).expect("the run opens again");
    assert_eq!(resumed.record().earlier, Some(earlier("insp-1")));
    let refused = resumed.record_earlier(earlier("insp-2"));
    assert!(refused.is_err(), "a resume never picks a newer inspection");
    assert_eq!(
        read_record(&run).expect("reads back").earlier,
        Some(earlier("insp-1"))
    );
}

#[test]
#[serial_test::serial(process_env)]
fn a_run_that_has_begun_takes_no_link() {
    let state = tempfile::tempdir().expect("state");
    let _guard = camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", state.path());
    let repo = tempfile::tempdir().expect("repo");
    let store = crate::run_store::rule_snapshot::tests::new_run(repo.path(), None, None)
        .expect("the run is created");
    store.lock_state().asked.insert("a request".to_string(), 1);
    assert!(store.record_earlier(earlier("insp-1")).is_err());
    assert_eq!(store.record().earlier, None);
}

#[test]
#[serial_test::serial(process_env)]
fn a_rescan_takes_no_link() {
    let state = tempfile::tempdir().expect("state");
    let _guard = camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", state.path());
    let repo = tempfile::tempdir().expect("repo");
    let store = crate::run_store::rule_snapshot::tests::new_run(repo.path(), None, None)
        .expect("the run is created");
    let rescan = crate::DeltaRetest {
        base_inspection_id: "insp-1".to_string(),
        from_sha: "1".repeat(40),
        to_sha: "2".repeat(40),
        importers_read: 0,
        notes: Vec::new(),
    };
    store.start_rescan(Some(&rescan)).expect("recorded");
    let refused = store
        .record_earlier(earlier("insp-1"))
        .expect_err("refused");
    assert!(refused.to_string().contains("rescan"), "{refused}");
    assert_eq!(store.record().earlier, None);
}

#[test]
#[serial_test::serial(process_env)]
fn the_finished_inspection_has_the_link_of_its_run() {
    use crate::inspections::InspectionKind;
    let state = tempfile::tempdir().expect("state");
    let _guard = camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", state.path());
    let repo = tempfile::tempdir().expect("repo");
    let store = crate::run_store::rule_snapshot::tests::new_run(repo.path(), None, None)
        .expect("the run is created");
    store.record_earlier(earlier("insp-1")).expect("recorded");

    let data = tempfile::tempdir().expect("data");
    let app = crate::AppState::from_data_dir(data.path());
    let mut report = crate::tests::client_package::inspected("acme/api", Vec::new());
    report.provenance.audited_refs = vec![crate::onboard::AuditedRef {
        repo: "acme/api".to_string(),
        ..Default::default()
    }];
    report.run_id = Some(store.run_id());
    let kept = |report: &crate::onboard::ScanReport| {
        app.try_record_inspection("p", report, InspectionKind::Full)
            .expect("written")
            .expect("an inspection")
    };
    assert_eq!(kept(&report).earlier, Some(earlier("insp-1")));
    report.run_id = None;
    assert_eq!(kept(&report).earlier, None);
}

/// "Run what remains": the run is opened again, and the inspection that the stop left and the one
/// that the resume finishes both have the link.
#[test]
#[serial_test::serial(process_env)]
fn a_stopped_inspection_and_the_one_that_finishes_it_have_the_link() {
    use crate::inspections::InspectionKind;
    let state = tempfile::tempdir().expect("state");
    let _guard = camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", state.path());
    let repo = tempfile::tempdir().expect("repo");
    let store = crate::run_store::rule_snapshot::tests::new_run(repo.path(), None, None)
        .expect("the run is created");
    let run = store.run_id();
    store.record_earlier(earlier("insp-1")).expect("recorded");
    drop(store);

    let data = tempfile::tempdir().expect("data");
    let app = crate::AppState::from_data_dir(data.path());
    let mut report = crate::tests::client_package::inspected("acme/api", Vec::new());
    report.provenance.audited_refs = vec![crate::onboard::AuditedRef {
        repo: "acme/api".to_string(),
        ..Default::default()
    }];
    report.run_id = Some(run.clone());
    app.set_stopped_scan("p", report.clone(), InspectionKind::Full);
    drop(RunStore::open(&run).expect("the run opens again"));
    app.record_inspection("p", &report, InspectionKind::Full);

    let links: Vec<_> = app
        .inspections
        .list("p")
        .into_iter()
        .map(|entry| entry.earlier.map(|e| e.inspection.0))
        .collect();
    assert_eq!(links, [Some("insp-1".into()), Some("insp-1".into())]);
}
