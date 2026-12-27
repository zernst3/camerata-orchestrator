//! The recheck of a COMPLETE saved run (#646): deterministic checks only, no model call unless the
//! operator gives `--judge-rule-fits`, a new sealed report version that names the version it
//! replaces, and a kill midway that leaves the run complete. Synthetic data only (acme-*).

use super::*;
use crate::run_store::engine_pin::ReportVersion;

/// Save `spec`'s run, then finish it the way the command finishes a recheck whose export was
/// written: the report and the ledger saved, the recheck recorded, the run complete.
async fn complete_run(spec: Spec) -> Saved {
    let saved = saved_run(spec).await;
    let llm = Counting::garbage();
    let done = recheck(&saved, ReaskFlag::Off, &llm)
        .await
        .expect("the first recheck finishes the run");
    assert_eq!(llm.calls(), 0);
    commit_as_the_command_does(&saved, done, true);
    let record = read_record(&saved.run_id).unwrap();
    assert_eq!(record.status, RunStatus::Complete, "the run is complete");
    saved
}

/// What `camerata inspect --recheck-saved` writes when its export was written (`exported`) or held
/// for decisions: the earlier version kept first for a complete run, then the report, the ledger
/// and the run record.
fn commit_as_the_command_does(saved: &Saved, done: Rechecked, exported: bool) {
    let Rechecked {
        report,
        store,
        record,
        keep_released,
        ..
    } = done;
    if let Some(seal) = &keep_released {
        crate::run_store::keep_report_version(store.dir(), seal).unwrap();
    }
    if !exported {
        store.hold_complete_before_replacing().unwrap();
    }
    crate::run_store::write_report(&store.dir().join(REPORT_FILE), &report).unwrap();
    std::fs::write(
        &saved.ledger_file,
        serde_json::to_vec(&report.ledger).unwrap(),
    )
    .unwrap();
    store.keep_changes();
    store
        .commit_recheck(record, exported.then(|| std::path::Path::new("acme-v.zip")))
        .unwrap();
    let refusal = if exported {
        ExportRefusal::None
    } else {
        ExportRefusal::HeldForDecisions
    };
    finish_run(&store, &report, exported, refusal).unwrap();
}

/// Make the complete run read as one saved by a build without the #619 secret search: the saved
/// report and the ledger file both say the search never ran.
fn forget_the_secret_search(saved: &Saved) {
    let path = crate::run_store::runs_dir()
        .join(&saved.run_id)
        .join(REPORT_FILE);
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    v["ledger"]["input"]["skipped_totals"]["secret_only"] = serde_json::json!({});
    std::fs::write(&path, serde_json::to_vec(&v).unwrap()).unwrap();
    let mut l: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&saved.ledger_file).unwrap()).unwrap();
    l["input"]["skipped_totals"]["secret_only"] = serde_json::json!({});
    std::fs::write(&saved.ledger_file, serde_json::to_vec(&l).unwrap()).unwrap();
}

fn report_bytes(saved: &Saved) -> Vec<u8> {
    std::fs::read(
        crate::run_store::runs_dir()
            .join(&saved.run_id)
            .join(REPORT_FILE),
    )
    .unwrap()
}

const SEARCHED: Spec = Spec {
    planted_secrets: true,
    searched_before: true,
    ..NORMAL
};

/// The owner's acceptance case: a complete run made by a build without the secret search gains
/// the #619 rows on this build with ZERO model calls, the row accounting adds up, and the report
/// is a new sealed version naming the seal and the date of the version it replaces.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_complete_run_gains_the_secret_rows_with_zero_calls_as_a_new_sealed_version() {
    let saved = complete_run(SEARCHED).await;
    forget_the_secret_search(&saved);
    let earlier = report_bytes(&saved);
    let earlier_report = load_saved_report(
        &crate::run_store::runs_dir().join(&saved.run_id),
        &saved.ledger_file,
    )
    .unwrap();
    for (path, _, _) in PLANTED {
        assert!(secret_rows(&earlier_report, path).is_empty(), "{path}");
    }
    let llm = Counting::garbage();
    let done = recheck(&saved, ReaskFlag::Off, &llm)
        .await
        .expect("a complete run is rechecked");
    assert_eq!(llm.calls(), 0, "no model call at all");
    assert!(!done.unchanged, "the secret rows are a change");
    let report = &done.report;
    for (path, line, _) in PLANTED {
        let rows = secret_rows(report, path);
        assert_eq!(rows.len(), 1, "{path}: one new row");
        assert_eq!(rows[0].line, line);
    }
    assert!(
        report.failed_passes.is_empty(),
        "{:?}",
        report.failed_passes
    );
    assert!(report.incomplete_reasons().is_empty());
    // The bookkeeping check: every stage adds up.
    assert!(report.ledger.stages().iter().all(|s| s.unaccounted == 0));
    assert_eq!(report.ledger.total_unaccounted(), 0);
    // Version 1 was sealed when the inspection ended: the date it replaces is that date (#720).
    // This version is dated the moment it was sealed.
    let dated = done.record.version.as_ref().unwrap().dated.clone();
    assert!(!dated.is_empty(), "the new version is dated");
    let expected = ReportVersion {
        number: 2,
        replaces_seal: crate::run_store::report_seal(&earlier),
        replaces_dated: crate::report_export::generated_at_label(&earlier_report.provenance),
        dated,
    };
    assert_eq!(done.record.version.as_ref(), Some(&expected));
    assert_eq!(
        report.ledger.rerun().and_then(|r| r.version.as_ref()),
        Some(&expected),
        "the new report names the version it replaces"
    );
    assert_eq!(
        done.record.model_build.commit.as_deref(),
        Some(BUILD_A),
        "both builds are recorded"
    );
    // Saved as the command saves it: the earlier report is kept under its seal, byte for byte.
    let dir = crate::run_store::runs_dir().join(&saved.run_id);
    commit_as_the_command_does(&saved, done, true);
    let kept = crate::run_store::kept_report_path(&dir, &expected.replaces_seal);
    assert_eq!(
        std::fs::read(&kept).unwrap(),
        earlier,
        "the earlier seal is kept"
    );
    assert_ne!(
        report_bytes(&saved),
        earlier,
        "report.json is the new version"
    );
    let record = read_record(&saved.run_id).unwrap();
    assert_eq!(record.status, RunStatus::Complete);
    assert_eq!(
        record.reruns.last().and_then(|r| r.version.as_ref()),
        Some(&expected)
    );
    assert!(
        record
            .notes
            .iter()
            .any(|n| n.contains("sealed report version 2") && n.contains(&expected.replaces_seal)),
        "{:?}",
        record.notes
    );
}

/// A recheck that changes nothing in the report makes no new version: the result says so and
/// the caller writes nothing.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_recheck_of_a_complete_run_that_changes_nothing_makes_no_new_version() {
    let saved = complete_run(SEARCHED).await;
    let before = saved_bytes(&saved);
    let llm = Counting::garbage();
    let done = recheck(&saved, ReaskFlag::Off, &llm)
        .await
        .expect("a complete run is rechecked");
    assert_eq!(llm.calls(), 0);
    assert!(done.unchanged, "nothing changed: {:?}", done.lines);
    assert!(
        done.lines.iter().any(|l| l.contains("no new version")),
        "{:?}",
        done.lines
    );
    drop(done);
    assert_eq!(saved_bytes(&saved), before, "nothing was written");
}

/// A plain recheck of a complete run is strictly zero-call: finder-named ids nobody judged need the
/// rule fit judge, so the recheck is refused before anything runs, naming the flag.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_complete_run_with_ids_not_judged_is_refused_before_anything_runs() {
    let saved = complete_run(NORMAL).await;
    add_finder_named_rows(&saved);
    let before = saved_bytes(&saved);
    let library = fit_library();
    let llm = fit_judge();
    let Err(RecheckError::Refused(why)) = recheck_fit(&saved, &library, false, &llm).await else {
        panic!("expected a refusal");
    };
    assert!(
        why.contains("complete") && why.contains("--judge-rule-fits"),
        "{why}"
    );
    assert!(why.contains("Nothing was asked"), "{why}");
    assert_eq!(llm.calls(), 0);
    assert_eq!(saved_bytes(&saved), before, "nothing was written");
    // The dry run says the same refusal.
    let c = ctx(&saved);
    let plan = plan_saved_run(&RecheckInputs {
        corpus: Some(&library),
        ..inputs(&saved, &c, ReaskFlag::Off, false)
    })
    .await
    .unwrap();
    assert!(
        plan.contains(&format!("the recheck would refuse: {why}")),
        "{plan}"
    );
}

/// A complete run whose clone check part could be settled only by asking the model again is
/// refused before anything runs, even with `--reask-failed-judge`.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_complete_run_whose_clone_part_needs_a_call_is_refused_even_with_the_reask_flag() {
    let saved = saved_run(UNREADABLE).await;
    mark_complete(&saved);
    let before = saved_bytes(&saved);
    let llm = Counting::garbage();
    let Err(RecheckError::Refused(why)) =
        recheck(&saved, ReaskFlag::Allow { max_parts: 5 }, &llm).await
    else {
        panic!("expected a refusal");
    };
    assert!(
        why.contains("is complete") && why.contains("asking the model again"),
        "{why}"
    );
    assert_eq!(llm.calls(), 0);
    assert_eq!(saved_bytes(&saved), before);
}

/// With `--judge-rule-fits` a complete run keeps the #616 path: the estimate is said before any
/// call, and the run record notes the calls the recheck made.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn with_the_judge_flag_the_estimate_comes_before_the_call_and_the_record_notes_the_calls() {
    let saved = complete_run(NORMAL).await;
    add_finder_named_rows(&saved);
    let library = fit_library();
    let llm = fit_judge();
    let c = ctx(&saved);
    let inputs = RecheckInputs {
        corpus: Some(&library),
        judge_rule_fits: true,
        ..inputs(&saved, &c, ReaskFlag::Off, false)
    };
    let said: std::sync::Mutex<Vec<(String, usize)>> = std::sync::Mutex::new(Vec::new());
    let done = recheck_saved_run(&inputs, Some(&llm), &mut |text| {
        said.lock().unwrap().push((text.to_string(), llm.calls()));
    })
    .await
    .expect("the recheck runs the judge");
    assert_eq!(llm.calls(), 2, "one judge call and the check of its answer");
    let said = said.into_inner().unwrap();
    let estimate = said
        .iter()
        .find(|(t, _)| t.contains("to ask the judge about"))
        .expect("the estimate is said");
    assert_eq!(estimate.1, 0, "said before any call: {said:?}");
    assert!(estimate.0.contains("1 call(s)"), "{}", estimate.0);
    assert_eq!(done.record.recheck.as_ref().unwrap().rule_fit_calls, 2);
    commit_as_the_command_does(&saved, done, true);
    let record = read_record(&saved.run_id).unwrap();
    assert!(
        record
            .notes
            .iter()
            .any(|n| n.contains("2 model call(s) to the rule fit judge")),
        "{:?}",
        record.notes
    );
}

/// A recheck killed after it opened a complete run leaves it complete: read as complete, a resume
/// refused as complete, and a recheck still accepted.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_complete_run_whose_recheck_was_killed_after_it_opened_the_run_stays_complete() {
    let saved = complete_run(NORMAL).await;
    kill_after_open(&saved.run_id);
    let record = read_record(&saved.run_id).unwrap();
    assert_eq!(record.status, RunStatus::Running, "left running");
    assert!(record.settled_complete());
    assert!(!record.export_held());
    assert_eq!(
        record.state(crate::run_store::Liveness::None),
        crate::run_store::RunState::Complete
    );
    let preview = crate::run_store::preview_resume(&saved.run_id).unwrap();
    assert!(
        preview
            .refusal
            .as_deref()
            .is_some_and(|r| r.contains("already complete")),
        "{:?}",
        preview.refusal
    );
    let llm = Counting::garbage();
    let done = recheck(&saved, ReaskFlag::Off, &llm)
        .await
        .expect("a recheck of the killed complete run is accepted");
    assert_eq!(llm.calls(), 0);
    assert!(done.unchanged);
}

/// Records saved before report versions existed still load: no version, no judge calls. (Such a
/// record is exactly what this build writes for a rerun with neither, since both fields are left
/// out when empty.)
#[test]
fn a_rerun_record_saved_before_versions_loads_with_none() {
    let build = BuildId::current();
    let older = RerunRecord::for_recheck(&build, &build, RecheckDetail::default());
    let json = serde_json::to_value(&older).unwrap();
    assert!(json.get("version").is_none(), "{json}");
    assert!(json["recheck"].get("rule_fit_calls").is_none(), "{json}");
    let record: RerunRecord = serde_json::from_value(json).unwrap();
    assert!(record.version.is_none());
    assert_eq!(record.recheck.unwrap().rule_fit_calls, 0);
}

/// The kept copy refuses a report that changed since the recheck read it, and never overwrites a
/// copy already kept.
#[test]
fn the_earlier_version_is_kept_only_when_it_is_the_report_the_recheck_read() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(REPORT_FILE), b"{\"v\":1}").unwrap();
    let seal = crate::run_store::report_seal(b"{\"v\":1}");
    let kept = crate::run_store::keep_report_version(dir.path(), &seal).unwrap();
    assert_eq!(std::fs::read(&kept).unwrap(), b"{\"v\":1}");
    std::fs::write(dir.path().join(REPORT_FILE), b"{\"v\":2}").unwrap();
    assert!(crate::run_store::keep_report_version(dir.path(), &seal).is_err());
    assert_eq!(
        std::fs::read(&kept).unwrap(),
        b"{\"v\":1}",
        "never overwritten"
    );
}

/// Round 1 review item 1: once a complete run's recheck ends held, the run is no longer complete,
/// but a client still holds the released package. Every later recheck carries the version forward
/// (the same number, seal and replaced date), keeps nothing new and never forgets the run released
/// a package; a second held recheck in a row leaves the kept released report byte-identical.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn two_rechecks_in_a_row_after_one_ends_held_carry_the_released_version_forward() {
    let saved = complete_run(SEARCHED).await;
    forget_the_secret_search(&saved);
    let released = report_bytes(&saved);
    let seal = crate::run_store::report_seal(&released);
    let llm = Counting::garbage();
    let first = recheck(&saved, ReaskFlag::Off, &llm)
        .await
        .expect("a complete run is rechecked");
    let v2 = first.record.version.clone().expect("a new version");
    assert_eq!(v2.number, 2);
    assert_eq!(first.keep_released.as_deref(), Some(seal.as_str()));
    commit_as_the_command_does(&saved, first, false);
    let record = read_record(&saved.run_id).unwrap();
    assert!(!record.settled_complete(), "held, not complete");
    assert!(record.export_held());
    assert!(record.has_released_package(), "a client still holds it");
    assert_eq!(record.released_seal.as_deref(), Some(seal.as_str()));

    for round in 0..2 {
        let again = recheck(&saved, ReaskFlag::Off, &llm)
            .await
            .expect("a held run is rechecked");
        assert_eq!(llm.calls(), 0);
        assert!(
            !again.unchanged,
            "round {round}: only a complete run stops early"
        );
        let v = again
            .record
            .version
            .clone()
            .expect("the version is carried");
        assert_eq!(v.number, 2, "round {round}: the same number");
        assert_eq!(
            v.replaces_seal, seal,
            "round {round}: the same released seal"
        );
        assert_eq!(v.replaces_dated, v2.replaces_dated, "round {round}");
        assert!(!v.dated.is_empty(), "round {round}");
        assert_eq!(
            again.report.ledger.rerun().and_then(|r| r.version.as_ref()),
            Some(&v),
            "round {round}: the cover line stays"
        );
        assert!(
            again.keep_released.is_none(),
            "round {round}: the released report was kept already"
        );
        commit_as_the_command_does(&saved, again, false);
        let record = read_record(&saved.run_id).unwrap();
        assert!(record.has_released_package(), "round {round}");
        assert_eq!(
            std::fs::read(crate::run_store::kept_report_path(
                &crate::run_store::runs_dir().join(&saved.run_id),
                &seal
            ))
            .unwrap(),
            released,
            "round {round}: the released report stays byte-identical"
        );
    }
}

/// Two exported rechecks in a row: each keeps the report it replaced under its seal, version 3
/// replaces version 2 and names the date version 2 was sealed (#720).
#[tokio::test]
#[serial_test::serial(process_env)]
async fn two_exported_rechecks_in_a_row_keep_both_earlier_versions() {
    let saved = complete_run(SEARCHED).await;
    forget_the_secret_search(&saved);
    let v1 = report_bytes(&saved);
    let llm = Counting::garbage();
    let first = recheck(&saved, ReaskFlag::Off, &llm).await.unwrap();
    let v2_version = first.record.version.clone().unwrap();
    commit_as_the_command_does(&saved, first, true);
    forget_the_secret_search(&saved);
    let v2 = report_bytes(&saved);
    let second = recheck(&saved, ReaskFlag::Off, &llm).await.unwrap();
    let v3_version = second.record.version.clone().unwrap();
    assert_eq!(v3_version.number, 3);
    assert_eq!(v3_version.replaces_seal, crate::run_store::report_seal(&v2));
    assert_eq!(
        v3_version.replaces_dated, v2_version.dated,
        "the date version 2 was sealed"
    );
    commit_as_the_command_does(&saved, second, true);
    let dir = crate::run_store::runs_dir().join(&saved.run_id);
    for bytes in [&v1, &v2] {
        let kept = crate::run_store::kept_report_path(&dir, &crate::run_store::report_seal(bytes));
        assert_eq!(&std::fs::read(kept).unwrap(), bytes);
    }
    let record = read_record(&saved.run_id).unwrap();
    assert!(
        record
            .notes
            .iter()
            .any(|n| n.contains("Its export was written to acme-v.zip")),
        "the export is named: {:?}",
        record.notes
    );
}

/// #646 round 3: the app exported the held version. The run record learns it, as it does from the
/// command's own export, so the next recheck makes version 3 and never a second version 2.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_app_export_of_a_held_version_makes_the_next_recheck_version_three() {
    let saved = complete_run(SEARCHED).await;
    forget_the_secret_search(&saved);
    let llm = Counting::garbage();
    let first = recheck(&saved, ReaskFlag::Off, &llm).await.unwrap();
    commit_as_the_command_does(&saved, first, false);
    let v2 = report_bytes(&saved);
    assert!(read_record(&saved.run_id).unwrap().export_held());
    crate::run_store::record_release_from_app(&saved.run_id).unwrap();
    let record = read_record(&saved.run_id).unwrap();
    assert_eq!(
        record.released_seal.as_deref(),
        Some(crate::run_store::report_seal(&v2).as_str())
    );
    let next = recheck(&saved, ReaskFlag::Off, &llm).await.unwrap();
    let v = next.record.version.as_ref().expect("a version");
    assert_eq!(v.number, 3);
    assert_eq!(v.replaces_seal, crate::run_store::report_seal(&v2));
}

/// Round 1 review item 2: a kill after the held version replaced the report and before the run's
/// end was written leaves the run reading held (a version not yet released), never complete. The
/// next recheck carries the version forward instead of answering that nothing changed.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_kill_after_the_held_version_replaced_the_report_leaves_the_run_held() {
    let saved = complete_run(SEARCHED).await;
    forget_the_secret_search(&saved);
    let seal = crate::run_store::report_seal(&report_bytes(&saved));
    let llm = Counting::garbage();
    let done = recheck(&saved, ReaskFlag::Off, &llm).await.unwrap();
    // The command's held path through the report and ledger writes, then the process dies before
    // the run's end is written.
    crate::run_store::keep_report_version(done.store.dir(), done.keep_released.as_ref().unwrap())
        .unwrap();
    done.store.hold_complete_before_replacing().unwrap();
    crate::run_store::write_report(&done.store.dir().join(REPORT_FILE), &done.report).unwrap();
    std::fs::write(
        &saved.ledger_file,
        serde_json::to_vec(&done.report.ledger).unwrap(),
    )
    .unwrap();
    done.store.keep_changes();
    drop(done);
    let record = read_record(&saved.run_id).unwrap();
    assert_eq!(record.status, RunStatus::Running, "left running");
    assert!(!record.settled_complete(), "never complete with version 2");
    assert!(record.export_held(), "read as held");
    assert_eq!(
        record.state(crate::run_store::Liveness::None),
        crate::run_store::RunState::ExportHeld
    );
    assert_eq!(record.released_seal.as_deref(), Some(seal.as_str()));
    let again = recheck(&saved, ReaskFlag::Off, &llm)
        .await
        .expect("the held run is rechecked");
    assert!(!again.unchanged, "not answered as unchanged");
    let v = again.record.version.as_ref().unwrap();
    assert_eq!((v.number, v.replaces_seal.as_str()), (2, seal.as_str()));
}

/// Round 1 review item 3: judge calls made by a recheck of a complete run stay noted on the run
/// record when the command then refuses and puts everything else back.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_judge_calls_stay_noted_when_the_command_then_refuses() {
    let saved = complete_run(NORMAL).await;
    add_finder_named_rows(&saved);
    let library = fit_library();
    let llm = fit_judge();
    let done = recheck_fit(&saved, &library, true, &llm)
        .await
        .expect("the recheck runs the judge");
    assert_eq!(llm.calls(), 2);
    // The command refuses (say the gate blocks for something other than decisions): the store is
    // dropped without keeping its changes.
    drop(done);
    let record = read_record(&saved.run_id).unwrap();
    assert_eq!(
        record.status,
        RunStatus::Complete,
        "everything else put back"
    );
    assert!(record.reruns.iter().all(|r| r.version.is_none()));
    assert!(
        record
            .notes
            .iter()
            .any(|n| n.contains("2 model call(s) to the rule fit judge")),
        "{:?}",
        record.notes
    );
}
