//! Tests for the schedule history store and the run mapping (#493). Made-up data only; every
//! time is passed in.

use chrono::{TimeZone, Utc};

use super::*;
use crate::ai_audit::{FailedPass, FailureClass};
use crate::run_store::{
    ModelsRecord, PartKind, PartRecord, PartStatus, ReopenedFrom, RunOrigin, RunStatus,
    STORE_SCHEMA_VERSION,
};

// ── Made-up data ─────────────────────────────────────────────────────────────────────────────

fn at(day: u32, hour: u32) -> HistoryTime {
    HistoryTime::new(Utc.with_ymd_and_hms(2026, 11, day, hour, 0, 0).unwrap())
}

fn month(text: &str) -> Slot {
    Slot::Month(MonthSlot::parse(text).unwrap())
}

fn line(slot: &str, event: Event, day: u32, reason: &str) -> HistoryLine {
    HistoryLine {
        slot: month(slot),
        trigger: Trigger::Monthly,
        at: at(day, 9),
        run_id: None,
        event,
        reason: reason.to_string(),
    }
}

/// Write `lines` the way production does: a line that opens a slot (the claim or Missed) through
/// the claim, every other line through the plain append.
async fn add(store: &ScheduleHistoryStore, project_id: &str, lines: &[HistoryLine]) {
    for l in lines {
        if transition(SlotState::Unclaimed, l.event).is_ok() {
            assert_eq!(
                store
                    .claim(project_id, std::slice::from_ref(l))
                    .await
                    .unwrap(),
                ClaimOutcome::Claimed
            );
        } else {
            store.append(project_id, l).await.unwrap();
        }
    }
}

fn record(status: RunStatus) -> RunRecord {
    RunRecord {
        more_ends: Default::default(),
        text_per_place: false,
        schema: STORE_SCHEMA_VERSION,
        run_id: "run-acme-1".to_string(),
        created_at: "2026-11-03T09:00:00Z".to_string(),
        updated_at: "2026-11-03T10:00:00Z".to_string(),
        status,
        origin: RunOrigin::Cockpit,
        project_id: Some("acme-shop".to_string()),
        attempt: 1,
        engine_version: "9.9.9".to_string(),
        pin: None,
        reruns: Vec::new(),
        released_seal: None,
        restarted_from: None,
        rescan: None,
        earlier: None,
        project_key: "k".to_string(),
        repos: Vec::new(),
        models: ModelsRecord {
            audit: "m".into(),
            calibration: "m".into(),
            fix: "m".into(),
            backend: "cli".into(),
            mode: "auto".into(),
            resolved: true,
            group_review: String::new(),
            finder: String::new(),
            finder_model: String::new(),
            scan_exclusions: Vec::new(),
            finder_rule_index: false,
            compare_app_and_server: false,
            app_and_server_nothing_to_compare: false,
            compare_app_and_database: false,
            trace_open_questions: false,
        },
        rules_fingerprint: String::new(),
        ai_scan_key: Default::default(),
        nonce_seed: String::new(),
        args: serde_json::Value::Null,
        estimate_usd: None,
        plan: Vec::new(),
        incomplete_reasons: Vec::new(),
        notes: Vec::new(),
        segments: Vec::new(),
        export_held: false,
        reopened_from: None,
        raw_model_input: None,
        inspection_started_at: None,
    }
}

fn incomplete(reason: &str) -> RunRecord {
    let mut r = record(RunStatus::Incomplete);
    r.incomplete_reasons = vec![reason.to_string()];
    r
}

fn not_run(class: FailureClass) -> FailedPass {
    FailedPass {
        repo: "acme/shop".to_string(),
        pass: "audit pass[rust] 1/2".to_string(),
        reason: "did not run".to_string(),
        files_not_reviewed: 3,
        class,
        files: vec!["src/db.rs".to_string()],
        attempts: Vec::new(),
        scope_note: false,
    }
}

fn clean_report() -> ScanReport {
    crate::release_gate::test_scan_report()
}

/// A report the spend limit stopped: the ledger says so and the parts it stopped are recorded,
/// as a real stop leaves them.
fn spend_limit_report() -> ScanReport {
    let mut r = clean_report();
    r.ledger.record_cost_cap(crate::cost_cap::CostCapRecord {
        repos_not_finished: vec!["acme/shop".to_string()],
        ..Default::default()
    });
    r.failed_passes.push(not_run(FailureClass::SpendLimit));
    r
}

/// A report a provider outage stopped.
fn outage_report() -> ScanReport {
    let mut r = clean_report();
    r.ledger.record_outage(crate::run_health::OutageRecord {
        trigger: crate::run_health::OutageTrigger {
            class: FailureClass::OutageStop,
            detail: "provider unreachable".to_string(),
            at: "2026-11-03T09:30:00Z".to_string(),
        },
        not_run_passes: Vec::new(),
        not_run_stages: Vec::new(),
        repos_not_finished: vec!["acme/shop".to_string()],
    });
    r.failed_passes.push(not_run(FailureClass::OutageStop));
    r
}

fn failed_part_report() -> ScanReport {
    let mut r = clean_report();
    r.failed_passes.push(not_run(FailureClass::Content));
    r
}

fn mapped(record: &RunRecord, liveness: Liveness, report: Option<&ScanReport>) -> Outcome {
    outcome_of_run(record, liveness, report).outcome
}

// ── The run mapping: one test per run result ─────────────────────────────────────────────────

#[test]
fn a_spend_limit_stop_maps_to_stopped_at_the_spend_limit() {
    let r = incomplete("the spend limit stopped the run");
    let got = outcome_of_run(&r, Liveness::None, Some(&spend_limit_report()));
    assert_eq!(got.outcome, Outcome::StoppedAtSpendLimit);
    assert!(
        got.reason.starts_with("Stopped at the spend limit."),
        "{}",
        got.reason
    );
    assert!(!got.outcome.is_complete());
}

#[test]
fn an_outage_maps_to_failed() {
    let r = incomplete("the run stopped because the provider was unreachable");
    let got = outcome_of_run(&r, Liveness::None, Some(&outage_report()));
    assert_eq!(got.outcome, Outcome::Failed);
    assert!(
        got.reason.starts_with("Stopped by a provider outage."),
        "{}",
        got.reason
    );
}

#[test]
fn a_failed_part_maps_to_failed() {
    let r = incomplete("1 part failed");
    let got = outcome_of_run(&r, Liveness::None, Some(&failed_part_report()));
    assert_eq!(got.outcome, Outcome::Failed);
    assert!(
        got.reason.starts_with("Did not run to completion."),
        "{}",
        got.reason
    );
    assert!(got.reason.contains("1 part failed"), "{}", got.reason);
}

#[test]
fn a_spend_limit_stop_during_an_outage_is_the_spend_limit_stop() {
    // Both stops on one report: the spend limit wins, because no automatic resume may follow it
    // (#504).
    let mut report = spend_limit_report();
    report
        .ledger
        .record_outage(crate::run_health::OutageRecord {
            trigger: crate::run_health::OutageTrigger {
                class: FailureClass::OutageStop,
                detail: "provider unreachable".to_string(),
                at: "2026-11-03T09:30:00Z".to_string(),
            },
            not_run_passes: Vec::new(),
            not_run_stages: Vec::new(),
            repos_not_finished: Vec::new(),
        });
    assert_eq!(
        mapped(&incomplete("stopped"), Liveness::None, Some(&report)),
        Outcome::StoppedAtSpendLimit
    );
}

#[test]
fn a_complete_run_is_a_draft_waiting_for_review() {
    let got = outcome_of_run(
        &record(RunStatus::Complete),
        Liveness::None,
        Some(&clean_report()),
    );
    assert_eq!(got.outcome, Outcome::WaitingForReview);
    assert_eq!(
        got.reason,
        "The run completed. Its draft is waiting for your review."
    );
    assert_eq!(
        mapped(&record(RunStatus::Complete), Liveness::None, None),
        Outcome::WaitingForReview,
        "the run store's complete state stands when no report is at hand"
    );
}

#[test]
fn a_held_run_is_waiting_for_review() {
    let mut held = record(RunStatus::Incomplete);
    held.export_held = true;
    let got = outcome_of_run(&held, Liveness::None, Some(&clean_report()));
    assert_eq!(got.outcome, Outcome::WaitingForReview);
    assert_eq!(
        got.reason,
        "Every part ran. Some rows need your decision before the package can be released."
    );
}

#[test]
fn a_live_run_is_running_and_a_dead_one_is_interrupted() {
    let r = record(RunStatus::Running);
    let got = outcome_of_run(&r, Liveness::Live, None);
    assert_eq!(got.outcome, Outcome::Running);
    assert_eq!(got.reason, "The run is working.");
    for gone in [Liveness::None, Liveness::Stale] {
        let got = outcome_of_run(&r, gone, Some(&clean_report()));
        assert_eq!(got.outcome, Outcome::Interrupted, "{gone:?}");
        assert_eq!(
            got.reason,
            camerata_app_core::schedule_history::INTERRUPTED_RUN
        );
    }
}

#[test]
fn an_incomplete_run_with_no_report_fails_closed() {
    let got = outcome_of_run(&incomplete("2 parts did not run"), Liveness::None, None);
    assert_eq!(got.outcome, Outcome::Failed);
    assert!(got.reason.contains("2 parts did not run"), "{}", got.reason);
    // An incomplete run whose report the check passes (its export alone was refused) is still
    // not complete.
    let mut refused = record(RunStatus::Incomplete);
    let part = |kind: PartKind, status: PartStatus| PartRecord {
        id: format!("{kind:?}"),
        repo: "acme/shop".to_string(),
        kind,
        status,
        calls_done: 0,
        calls_not_done: 0,
        updated_at: String::new(),
        note: None,
    };
    refused.plan = vec![
        part(PartKind::Scan, PartStatus::Done),
        part(PartKind::Export, PartStatus::Failed),
    ];
    assert!(refused.export_part_failed_alone());
    assert_eq!(
        mapped(&refused, Liveness::None, Some(&clean_report())),
        Outcome::Failed
    );
    assert_eq!(
        outcome_of_run(&incomplete(""), Liveness::None, None).reason,
        "Did not run to completion."
    );
}

#[test]
fn a_run_called_complete_whose_report_is_partial_is_never_complete() {
    // The run store and the report disagree (a report from another attempt, a hand edit): the
    // partial side wins.
    for (name, report, want) in [
        (
            "spend limit",
            spend_limit_report(),
            Outcome::StoppedAtSpendLimit,
        ),
        ("outage", outage_report(), Outcome::Failed),
        ("failed part", failed_part_report(), Outcome::Failed),
    ] {
        for status in [RunStatus::Complete, RunStatus::Incomplete] {
            let mut r = record(status);
            r.export_held = status == RunStatus::Incomplete;
            assert_eq!(
                mapped(&r, Liveness::None, Some(&report)),
                want,
                "{name} {status:?}"
            );
        }
    }
}

#[test]
fn a_ledger_stop_flag_alone_is_never_complete() {
    // The ledger says the spend limit stopped the run but no stopped part reached the report's
    // list of failed parts: the flag behind the check still makes it partial.
    let mut capped = clean_report();
    capped
        .ledger
        .record_cost_cap(crate::cost_cap::CostCapRecord {
            repos_not_finished: vec!["acme/shop".to_string()],
            ..Default::default()
        });
    assert!(capped.failed_passes.is_empty());
    assert_eq!(
        mapped(&record(RunStatus::Complete), Liveness::None, Some(&capped)),
        Outcome::StoppedAtSpendLimit
    );
    let mut outage = outage_report();
    outage.failed_passes.clear();
    assert_eq!(
        mapped(&record(RunStatus::Complete), Liveness::None, Some(&outage)),
        Outcome::Failed
    );
}

#[test]
fn a_rechecked_run_left_running_reads_as_it_was() {
    let mut r = record(RunStatus::Running);
    r.reopened_from = Some(ReopenedFrom::Complete);
    assert_eq!(
        mapped(&r, Liveness::None, Some(&clean_report())),
        Outcome::WaitingForReview
    );
    r.reopened_from = Some(ReopenedFrom::ExportRefused);
    assert_eq!(mapped(&r, Liveness::None, None), Outcome::Failed);
}

/// The property behind the mapping, over every combination the tests build: whenever the run
/// store or the complete-run check calls the run partial, the outcome is not a complete one.
#[test]
fn a_partial_run_never_maps_to_a_complete_outcome() {
    let reports: Vec<(&str, Option<ScanReport>)> = vec![
        ("no report", None),
        ("clean", Some(clean_report())),
        ("spend limit", Some(spend_limit_report())),
        ("outage", Some(outage_report())),
        ("failed part", Some(failed_part_report())),
    ];
    let mut records = Vec::new();
    for status in [
        RunStatus::Running,
        RunStatus::Complete,
        RunStatus::Incomplete,
    ] {
        for held in [false, true] {
            for reopened in [
                None,
                Some(ReopenedFrom::Held),
                Some(ReopenedFrom::ExportRefused),
                Some(ReopenedFrom::Complete),
            ] {
                let mut r = record(status);
                r.export_held = held;
                r.reopened_from = reopened;
                records.push(r);
            }
        }
    }
    let mut checked = 0;
    for r in &records {
        for liveness in [Liveness::None, Liveness::Live, Liveness::Stale] {
            for (name, report) in &reports {
                let got = mapped(r, liveness, report.as_ref());
                let state = r.state(liveness);
                let report_partial = report.as_ref().is_some_and(|rep| {
                    crate::report_export::require_complete_run(
                        rep,
                        &crate::report_export::ReportOptions::default(),
                    )
                    .is_err()
                        || rep.ledger.is_cost_capped()
                        || rep.ledger.is_outage_stopped()
                });
                let store_partial = matches!(
                    state,
                    crate::run_store::RunState::Incomplete
                        | crate::run_store::RunState::Interrupted
                        | crate::run_store::RunState::Running
                );
                if report_partial || store_partial {
                    assert!(
                        !got.is_complete(),
                        "{name}, {:?} {liveness:?} {:?}: {got:?}",
                        r.status,
                        r.reopened_from
                    );
                }
                checked += 1;
            }
        }
    }
    assert_eq!(checked, 3 * 2 * 4 * 3 * 5);
}

#[test]
fn only_a_live_process_is_a_live_run() {
    assert_eq!(run_liveness(Liveness::Live), RunLiveness::Live);
    assert_eq!(run_liveness(Liveness::None), RunLiveness::NotLive);
    assert_eq!(run_liveness(Liveness::Stale), RunLiveness::NotLive);
}

// ── The store ────────────────────────────────────────────────────────────────────────────────

#[test]
fn the_file_is_one_jsonl_per_project_named_through_the_file_stem() {
    let store = ScheduleHistoryStore::at(PathBuf::from("/data/camerata/schedule-history"));
    assert_eq!(
        store.file_for("acme-shop"),
        PathBuf::from("/data/camerata/schedule-history/acme-shop.jsonl")
    );
    assert_eq!(
        store.file_for("../etc/passwd"),
        PathBuf::from(format!(
            "/data/camerata/schedule-history/{}.jsonl",
            crate::inspections::file_stem("../etc/passwd")
        ))
    );
    assert_eq!(DIR_NAME, "schedule-history");
}

#[tokio::test]
async fn appended_lines_read_back_and_show_newest_first() {
    let dir = tempfile::tempdir().unwrap();
    let store = ScheduleHistoryStore::at(dir.path().join("schedule-history"));
    let written = vec![
        line("2026-09", Event::Claimed, 1, "Claimed."),
        line("2026-09", Event::Outcome(Outcome::Running), 1, "Started."),
        line(
            "2026-10",
            Event::Outcome(Outcome::Missed),
            2,
            "No check ran.",
        ),
        line("2026-11", Event::Claimed, 3, "Claimed."),
    ];
    add(&store, "acme-shop", &written).await;
    let read = store.read("acme-shop").await.unwrap();
    assert!(read.is_clean(), "{read:?}");
    assert_eq!(read.lines, written, "file order is the order appended");
    let slots: Vec<String> = read.rows().iter().map(|r| r.slot.to_string()).collect();
    assert_eq!(slots, ["2026-11", "2026-10", "2026-09"]);

    // A store opened afresh on the same folder reads the same history.
    let again = ScheduleHistoryStore::at(dir.path().join("schedule-history"));
    assert_eq!(again.read("acme-shop").await.unwrap(), read);

    // One line per append, each ending its line.
    let text = std::fs::read_to_string(store.file_for("acme-shop")).unwrap();
    assert_eq!(text.lines().count(), 4);
    assert!(text.ends_with('\n'));
    // Another project has its own file and its own (empty) history.
    assert_eq!(store.read("other").await.unwrap(), ReadHistory::default());
}

#[tokio::test]
async fn an_append_never_rewrites_what_is_there() {
    let dir = tempfile::tempdir().unwrap();
    let store = ScheduleHistoryStore::at(dir.path().to_path_buf());
    add(
        &store,
        "p",
        &[line("2026-11", Event::Claimed, 3, "Claimed.")],
    )
    .await;
    let before = std::fs::read(store.file_for("p")).unwrap();
    store
        .append(
            "p",
            &line("2026-11", Event::Outcome(Outcome::NotRun), 3, "Refused."),
        )
        .await
        .unwrap();
    let after = std::fs::read(store.file_for("p")).unwrap();
    assert!(
        after.starts_with(&before),
        "the earlier bytes are untouched"
    );
}

#[tokio::test]
async fn a_torn_last_line_is_reported_and_earlier_lines_kept() {
    let dir = tempfile::tempdir().unwrap();
    let store = ScheduleHistoryStore::at(dir.path().to_path_buf());
    let first = line("2026-10", Event::Claimed, 1, "Claimed.");
    let second = line("2026-10", Event::Outcome(Outcome::NotRun), 1, "Refused.");
    add(&store, "p", &[first.clone(), second.clone()]).await;
    let path = store.file_for("p");
    let mut bytes = std::fs::read(&path).unwrap();
    bytes.extend_from_slice(br#"{"slot":{"month":"2026-11"},"trigger":"mon"#);
    std::fs::write(&path, &bytes).unwrap();

    let read = store.read("p").await.unwrap();
    assert_eq!(read.lines, vec![first.clone(), second.clone()]);
    assert_eq!(
        read.torn.iter().map(|t| t.line_number).collect::<Vec<_>>(),
        vec![3],
        "the cut line is reported"
    );
    assert!(read.unreadable.is_empty());
    assert!(!read.is_clean());

    // The next write starts on a line of its own, so it is not glued to the cut one: it reads
    // back, and the cut line, now in the middle, is still torn and still reported (#492 round 2
    // ruling: a line cut off part way is torn wherever it sits).
    let third = line("2026-11", Event::Claimed, 3, "Claimed.");
    add(&store, "p", std::slice::from_ref(&third)).await;
    let read = store.read("p").await.unwrap();
    assert_eq!(read.lines, vec![first, second, third]);
    assert_eq!(
        read.torn.iter().map(|t| t.line_number).collect::<Vec<_>>(),
        vec![3]
    );
    assert!(read.unreadable.is_empty(), "{read:?}");
}

#[test]
fn parsing_keeps_every_line_that_reads_and_reports_the_rest() {
    let good = serde_json::to_string(&line("2026-11", Event::Claimed, 3, "Claimed.")).unwrap();
    // A whole last line with no line end (cut exactly before it) still reads.
    let read = parse_history(good.as_bytes());
    assert_eq!(read.lines.len(), 1);
    assert!(read.is_clean());

    let text = format!("{good}\nnot json\n\n{good}\n{{\"slot\":");
    let read = parse_history(text.as_bytes());
    assert_eq!(
        read.lines.len(),
        2,
        "blank lines are skipped, good lines kept"
    );
    assert_eq!(
        read.unreadable
            .iter()
            .map(|u| u.line_number)
            .collect::<Vec<_>>(),
        vec![2]
    );
    assert_eq!(
        read.torn.iter().map(|t| t.line_number).collect::<Vec<_>>(),
        vec![5]
    );

    // A bad line that ends its line and is whole JSON (a wrong value, not a cut) is unreadable,
    // not torn.
    let read = parse_history(format!("{good}\n{{\"slot\":7}}\n").as_bytes());
    assert!(read.torn.is_empty(), "{read:?}");
    assert_eq!(read.unreadable.len(), 1);

    assert_eq!(parse_history(b""), ReadHistory::default());
    let read = parse_history(b"\xff\xfe\n");
    assert_eq!(
        read.unreadable.len(),
        1,
        "bytes that are not text are one unreadable line"
    );
}

/// The #492 round 2 ruling: a line cut off part way by a write that never finished is torn
/// wherever it sits, and never started a run. Only a cut write ends early: JSON that runs out
/// before it closes, or that runs out into the zero bytes a crash can leave where the rest of the
/// write was to go. Every other line that does not read stays unreadable, because it may have
/// been a claim.
#[test]
fn a_line_cut_off_part_way_is_torn_wherever_it_sits() {
    let good = serde_json::to_string(&line("2026-11", Event::Claimed, 3, "Claimed.")).unwrap();
    let cut = &good[..good.len() / 2];
    let zeros = format!("{cut}\0\0\0\0");
    for (what, middle) in [
        ("cut off part way", cut.to_string()),
        ("cut off into zero bytes", zeros),
        ("only zero bytes", "\0\0\0".to_string()),
        ("cut before its first value", "{\"slot\":".to_string()),
    ] {
        let text = format!("{good}\n{middle}\n{good}\n");
        let read = parse_history(text.as_bytes());
        assert_eq!(read.lines.len(), 2, "{what}");
        assert_eq!(
            read.torn.iter().map(|t| t.line_number).collect::<Vec<_>>(),
            vec![2],
            "{what}: torn, though it is not the last line"
        );
        assert!(read.unreadable.is_empty(), "{what}: {read:?}");
        assert_eq!(read.for_due(PathBuf::from("/d/p.jsonl")).unreadable, None);
    }
    for (what, middle) in [
        ("not JSON", "not json"),
        ("whole JSON with a wrong value", "{\"slot\":7}"),
        ("a stray zero byte inside a value", "{\"slot\":\0}"),
        ("text after the end", "{} x"),
    ] {
        let text = format!("{good}\n{middle}\n{good}\n");
        let read = parse_history(text.as_bytes());
        assert!(read.torn.is_empty(), "{what}: {read:?}");
        assert_eq!(
            read.unreadable
                .iter()
                .map(|u| u.line_number)
                .collect::<Vec<_>>(),
            vec![2],
            "{what}: unreadable, it may have been a claim"
        );
    }
}

#[tokio::test]
async fn a_folder_that_cannot_be_read_is_an_error_not_an_empty_history() {
    let dir = tempfile::tempdir().unwrap();
    let store = ScheduleHistoryStore::at(dir.path().to_path_buf());
    // The project's file is a folder: reading it fails, and says where.
    std::fs::create_dir_all(store.file_for("p")).unwrap();
    let err = store.read("p").await.unwrap_err();
    assert!(matches!(err, HistoryError::Io { .. }), "{err}");
    assert!(err.to_string().contains("p.jsonl"), "{err}");
}

// ── The folder entry survives a crash ────────────────────────────────────────────────────────

#[test]
fn a_new_file_syncs_its_folder_and_a_new_folder_syncs_the_one_above() {
    let root = PathBuf::from("/d");
    let dir = root.join("camerata").join("schedule-history");
    // The file was already there: the data sync is enough.
    assert!(folders_to_sync(&dir, &[], false).is_empty());
    // A new file: its folder holds the new entry.
    assert_eq!(folders_to_sync(&dir, &[], true), vec![dir.clone()]);
    // A new file in new folders: each new folder's entry is in the folder above it.
    let created = vec![dir.clone(), root.join("camerata")];
    assert_eq!(
        folders_to_sync(&dir, &created, true),
        vec![dir.clone(), root.join("camerata"), root.clone()]
    );
}

#[tokio::test]
async fn the_first_write_creates_and_syncs_the_folders_and_later_appends_reuse_the_file() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("camerata").join("schedule-history");
    assert_eq!(
        missing_folders(&dir),
        vec![dir.clone(), tmp.path().join("camerata")],
        "the folders the first append makes, the history folder first"
    );
    let store = ScheduleHistoryStore::at(dir.clone());
    add(
        &store,
        "acme-shop",
        &[line("2026-11", Event::Claimed, 3, "Claimed.")],
    )
    .await;
    assert!(missing_folders(&dir).is_empty());
    let (_, created) = open_to_append(&store.file_for("acme-shop")).unwrap();
    assert!(!created, "the file is there now, so it is not new");
    let (_, created) = open_to_append(&store.file_for("acme-other")).unwrap();
    assert!(created, "a project with no file gets a new one");
    store
        .append(
            "acme-shop",
            &line("2026-11", Event::Outcome(Outcome::NotRun), 3, "Refused."),
        )
        .await
        .unwrap();
    assert_eq!(store.read("acme-shop").await.unwrap().lines.len(), 2);
}
