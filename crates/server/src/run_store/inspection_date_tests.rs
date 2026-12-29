//! #780: a package carries one inspection date, fixed when the run starts and saved with the run.
//! A run started before midnight UTC and resumed after it keeps the start date in the PDF, the
//! workbook and the manifest. Every clock here is fixed; no test reads the wall clock. Synthetic
//! data only.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;
use std::sync::Arc;

use camerata_test_env::EnvGuard;

use super::*;
use crate::report_export::ReportOptions;
use crate::run_store::{ModelsRecord, NewRun, RunOrigin, RunStore};
use crate::scan_cache::AiScanKey;

/// The run starts 30 seconds before midnight UTC.
const STARTED: &str = "2026-12-04T23:59:30Z";
/// The resume runs 30 seconds after it, and its own scan finishes five minutes later.
const RESUMED: &str = "2026-12-05T00:00:30Z";
const RESUME_FINISHED: &str = "2026-12-05T00:05:30Z";

const START_MARKING: &str = "Confidential, prepared for Example Client Ltd on 4 December 2026";
const START_COVER: &str = "2026-12-04 23:59 UTC";

/// The run clock fixed at `at`.
fn clock_at(at: &str) -> EnvGuard {
    EnvGuard::set(crate::run_clock::TEST_CLOCK_ENV, at)
}

fn git_repo() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let g = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .args(crate::test_git::DETERMINISTIC_GIT)
            .current_dir(dir.path())
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}");
    };
    g(&["init", "-q", "-b", "main"]);
    g(&["config", "user.email", "t@example.com"]);
    g(&["config", "user.name", "T"]);
    std::fs::write(dir.path().join("a.txt"), "one\n").unwrap();
    g(&["add", "."]);
    g(&["commit", "-q", "-m", "one"]);
    dir
}

fn new_run(repo: &tempfile::TempDir) -> Result<Arc<RunStore>, crate::run_store::RunStoreError> {
    RunStore::create(NewRun {
        pin: crate::run_store::engine_pin::EnginePin::for_run(None, &Default::default()),
        rules: None,
        project_key: "proj-780".to_string(),
        repos: vec![("acme/portal".to_string(), repo.path().to_path_buf())],
        models: ModelsRecord {
            audit: "claude-a".to_string(),
            calibration: "claude-a".to_string(),
            fix: "claude-a".to_string(),
            backend: "api".to_string(),
            mode: "parallel".to_string(),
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
        ai_scan_key: AiScanKey::default(),
        args: serde_json::json!({"client": "Example Client Ltd"}),
        estimate_usd: None,
        include_alternatives: false,
        origin: RunOrigin::Cli,
        restarted_from: None,
        project_id: None,
    })
}

/// A run created before midnight, then opened again after it (the resume): the record saved the
/// start, and the resume read it back unchanged.
fn record_started_before_midnight_and_reopened_after() -> (tempfile::TempDir, RunRecord) {
    let state = tempfile::tempdir().unwrap();
    let _state = EnvGuard::set("CAMERATA_STATE_DIR", state.path());
    let repo = git_repo();
    let id = {
        let _clock = clock_at(STARTED);
        new_run(&repo).unwrap().run_id()
    };
    let _clock = clock_at(RESUMED);
    let record = RunStore::open(&id).unwrap().record();
    (state, record)
}

/// The report a resume after midnight builds: its own scan started and finished after midnight.
fn resumed_scan_report() -> crate::onboard::ScanReport {
    let mut report = crate::release_gate::tests::scan_report();
    report.provenance.started_at = RESUMED.to_string();
    report.provenance.finished_at = RESUME_FINISHED.to_string();
    report
}

#[test]
#[serial_test::serial(process_env)]
fn the_run_record_saves_the_start_and_a_resume_after_midnight_keeps_it() {
    let (state, record) = record_started_before_midnight_and_reopened_after();
    assert_eq!(record.inspection_started_at.as_deref(), Some(STARTED));
    // It is on disk, in run.json, not only in memory.
    let run_json = std::fs::read_to_string(
        state
            .path()
            .join("camerata/runs")
            .join(&record.run_id)
            .join("run.json"),
    )
    .unwrap();
    assert!(
        run_json.contains(&format!("\"inspection_started_at\": \"{STARTED}\"")),
        "{run_json}"
    );
}

/// The finder hears the day of the first start, also in a run resumed after midnight.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_resume_after_midnight_tells_the_finder_the_day_of_the_first_start() {
    let day_in = |dir: std::path::PathBuf| {
        let checkpoints = crate::checkpoint::checkpoint_dir_of(&dir);
        crate::checkpoint::with_run_checkpoints(Some(checkpoints), async { start_day_in_scope() })
    };
    let day = |text: &str| Some(text.parse::<chrono::NaiveDate>().unwrap());
    let (state, record) = record_started_before_midnight_and_reopened_after();
    let _clock = clock_at(RESUMED);
    let run = state.path().join("camerata/runs").join(&record.run_id);
    assert_eq!(day_in(run.clone()).await, day("2026-12-04"));
    // A scan that saved no run has the clock's day.
    assert_eq!(start_day_in_scope(), day("2026-12-05"));
    // A run whose record cannot be read names no day rather than today's.
    std::fs::write(run.join("run.json"), "not a record").unwrap();
    assert_eq!(day_in(run).await, None);
}

#[test]
#[serial_test::serial(process_env)]
fn an_unreadable_test_clock_refuses_the_run_before_anything_is_saved() {
    let state = tempfile::tempdir().unwrap();
    let _state = EnvGuard::set("CAMERATA_STATE_DIR", state.path());
    let repo = git_repo();
    let _clock = clock_at("not a time");
    let refused = new_run(&repo)
        .err()
        .expect("the run is refused")
        .to_string();
    assert!(refused.contains("CAMERATA_TEST_CLOCK"), "{refused}");
    assert!(
        !state.path().join("camerata/runs").exists()
            || std::fs::read_dir(state.path().join("camerata/runs"))
                .unwrap()
                .next()
                .is_none(),
        "no run folder was made"
    );
}

#[test]
fn a_saved_run_stamps_its_start_on_the_report() {
    let mut report = resumed_scan_report();
    let record = RunRecord {
        more_ends: Default::default(),
        text_per_place: false,
        inspection_started_at: Some(STARTED.to_string()),
        ..record_template()
    };
    stamp_inspection_date(&mut report, Some(&record));
    assert_eq!(
        report.provenance.inspection_started_at.as_deref(),
        Some(STARTED)
    );
}

#[test]
fn a_run_saved_before_the_start_was_recorded_keeps_the_date_its_report_states() {
    let mut report = resumed_scan_report();
    stamp_inspection_date(&mut report, Some(&record_template()));
    assert_eq!(report.provenance.inspection_started_at, None);
    // So the report reads as it always did: its finish time.
    assert_eq!(
        crate::report_export::scan_instant(&report.provenance).map(|t| t.to_rfc3339()),
        Some("2026-12-05T00:05:30+00:00".to_string())
    );
}

#[test]
fn a_scan_with_no_saved_run_is_dated_by_its_own_start() {
    let mut report = resumed_scan_report();
    stamp_inspection_date(&mut report, None);
    assert_eq!(
        report.provenance.inspection_started_at.as_deref(),
        Some(RESUMED)
    );
    // A report with no start time at all stamps nothing (the export then refuses).
    let mut blank = resumed_scan_report();
    blank.provenance.started_at = String::new();
    stamp_inspection_date(&mut blank, None);
    assert_eq!(blank.provenance.inspection_started_at, None);
}

/// The PO ruling of 2026-12-05, end to end through the one package assembly: the PDF (compiled
/// by Typst), every workbook sheet footer and the manifest name the day the run started.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_run_started_before_midnight_and_resumed_after_it_prints_the_start_date_everywhere() {
    if !camerata_test_env::typst_on_path_for("a_run_started_before_midnight_and_resumed_after_it") {
        return;
    }
    let (_state, record) = record_started_before_midnight_and_reopened_after();
    let mut report = resumed_scan_report();
    stamp_inspection_date(&mut report, Some(&record));
    let sealed = report.seal();
    let options = ReportOptions {
        client_name: "Example Client Ltd".to_string(),
        ..ReportOptions::default()
    };
    let package = crate::release_gate::build_product_package_with_stem(
        &crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new()),
        None,
        &options,
        "acme-inspection",
    )
    .await
    .expect("the package builds");

    // The PDF: the cover's inspection date and every page footer.
    assert_eq!(package.report_json.cover.generated_at, START_COVER);
    assert_eq!(package.report_json.confidentiality.line, START_MARKING);
    let text = pdf_extract::extract_text_from_mem(&package.pdf).expect("the PDF's text extracts");
    let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(flat.contains("4 December 2026"), "{flat}");
    assert!(flat.contains(START_COVER), "{flat}");
    assert!(!flat.contains("5 December 2026"), "{flat}");
    // The finish day appears only as the day the inspection finished (below), never as the inspection's.
    assert!(
        flat.match_indices("2026-12-05")
            .all(|(at, _)| flat[..at].ends_with("inspection finished ")),
        "{flat}"
    );

    // The workbook: every sheet footer.
    let footers = crate::release_gate::xlsx_header_footers(&package.xlsx).expect("footers");
    let sheet_footers: Vec<_> = footers.iter().filter(|f| f.part == "footer").collect();
    assert!(sheet_footers.len() > 3, "anti-vacuity: many sheets");
    for footer in sheet_footers {
        assert_eq!(footer.left, START_MARKING, "sheet {:?}", footer.sheet);
    }
    // The Index row that states the inspection date says it is the start, as the cover does.
    let shared = {
        use std::io::Read;
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(&package.xlsx)).unwrap();
        let mut text = String::new();
        archive
            .by_name("xl/sharedStrings.xml")
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        text
    };
    assert!(shared.contains("Inspected on"), "{shared}");
    assert!(!shared.contains(">Generated<"), "{shared}");

    // The manifest: the inspection date and the generated-at it is held equal to.
    let manifest = package.provenance.inspection_json();
    assert_eq!(manifest["inspection_date"], START_COVER, "{manifest}");
    assert_eq!(package.provenance.generated_at, START_COVER);
    // Version 1 is dated by its finish, when it was sealed (#780 round 2 ruling); the inspection
    // date stays the start. The cover says which date each row shows.
    assert_eq!(package.provenance.version.dated, "2026-12-05 00:05 UTC");
    assert_eq!(
        package.report_json.cover.version_dated,
        "2026-12-05 00:05 UTC"
    );
    assert!(
        flat.contains("Report version 1, inspection finished 2026-12-05 00:05 UTC"),
        "{flat}"
    );
    assert!(
        flat.contains(&format!("Inspected on {START_COVER}")),
        "{flat}"
    );
}

/// The package of `report` under the client's options, or the refusal's message.
async fn package_or_refusal(report: crate::onboard::ScanReport) -> Result<(), String> {
    let sealed = report.seal();
    let options = ReportOptions {
        client_name: "Example Client Ltd".to_string(),
        ..ReportOptions::default()
    };
    crate::release_gate::build_product_package_with_stem(
        &crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new()),
        None,
        &options,
        "acme-inspection",
    )
    .await
    .map(|_| ())
    .map_err(|e| e.to_string())
}

/// Fail closed: a saved start that does not read never falls back to the finish time or the
/// clock. The refusal comes before Typst is run, so it needs none.
#[tokio::test]
async fn a_saved_start_that_does_not_read_refuses_the_package_and_never_falls_back() {
    let mut report = resumed_scan_report();
    report.provenance.inspection_started_at = Some("4 Dec, late".to_string());
    assert_eq!(
        crate::report_export::scan_instant(&report.provenance),
        None,
        "the readable finish time is not used in its place"
    );
    let refused = package_or_refusal(report).await.expect_err("refused");
    assert!(
        refused.contains("The inspection date saved with this run (\"4 Dec, late\")"),
        "{refused}"
    );
    assert!(refused.contains("No package was written."), "{refused}");
}

#[tokio::test]
async fn a_report_with_no_time_at_all_refuses_the_package_rather_than_using_today() {
    let mut report = resumed_scan_report();
    report.provenance.started_at = String::new();
    report.provenance.finished_at = String::new();
    let refused = package_or_refusal(report).await.expect_err("refused");
    assert!(
        refused.contains("This inspection recorded no start or finish time"),
        "{refused}"
    );
}

/// The app's export route answers a package it cannot date with a 422 naming the gate, not a 500.
#[tokio::test]
async fn the_export_route_refuses_an_undated_report_with_a_422() {
    let state = crate::AppState::new(Arc::new(crate::InMemoryStoryStore::new()));
    let project = state
        .projects
        .create("Acme", vec!["acme/portal".to_string()])
        .expect("project created");
    let project = state
        .projects
        .update(&project.id, |p| {
            p.client_name = "Example Client Ltd".to_string()
        })
        .expect("project exists");
    let mut report = resumed_scan_report();
    report.provenance.inspection_started_at = Some("not a time".to_string());
    state.set_last_scan(project.id.clone(), report);
    crate::export_rules::test_support::attach_bundled_rules(&state, &project.id);
    let resp = crate::export_product(
        axum::extract::State(state),
        axum::extract::Path(project.id.clone()),
        axum::extract::Query(Default::default()),
        axum::Json(crate::AuditReportReq {
            dispositions: HashMap::new(),
            options: ReportOptions::default(),
        }),
    )
    .await;
    assert_eq!(resp.status(), axum::http::StatusCode::UNPROCESSABLE_ENTITY);
    let body = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(body["gate"], "inspection_date", "{body}");
    assert!(
        body["message"]
            .as_str()
            .unwrap()
            .contains("cannot be dated"),
        "{body}"
    );
}

/// A report saved before #780 (no saved start) still exports, with the date it always stated, so
/// a package sealed then is exported again unchanged.
#[test]
fn a_report_saved_before_the_start_was_recorded_still_reads_its_finish_time() {
    let report = resumed_scan_report();
    assert!(crate::release_gate::require_inspection_date(&report).is_ok());
    assert_eq!(
        crate::report_export::generated_at_label(&report.provenance),
        "2026-12-05 00:05 UTC"
    );
}

/// A record with every field at a plain value and no saved start (a run saved before #780).
fn record_template() -> RunRecord {
    serde_json::from_value(serde_json::json!({
        "schema": crate::run_store::STORE_SCHEMA_VERSION,
        "run_id": "run-acme-780",
        "created_at": "2026-12-04T23:59:30Z",
        "updated_at": "2026-12-05T00:05:30Z",
        "status": "incomplete",
        "attempt": 2,
        "engine_version": "9.9.9",
        "project_key": "proj-780",
        "repos": [],
        "models": {
            "audit": "m", "calibration": "m", "fix": "m", "backend": "cli", "mode": "auto",
            "resolved": true
        },
        "rules_fingerprint": "",
        "ai_scan_key": AiScanKey::default(),
        "nonce_seed": "",
        "args": null,
        "plan": []
    }))
    .expect("a run.json saved before #780 still reads")
}

// ── A run saved before #780, opened again for a resume or a rerun (round 2 ruling) ────────────

/// The day an old run's saved report states: its scan finished before midnight.
const OLD_REPORT_FINISHED: &str = "2026-12-04T23:59:50Z";

/// A run created before midnight whose `run.json` is then rewritten the way a build before #780
/// saved it: no `inspection_started_at`, and `created_at` as given. Returns the state folder, its
/// guard and the run's id; the caller writes a saved report into the run's folder or not.
fn old_run(created_at: &str) -> (tempfile::TempDir, EnvGuard, tempfile::TempDir, String) {
    let state = tempfile::tempdir().unwrap();
    let guard = EnvGuard::set("CAMERATA_STATE_DIR", state.path());
    let repo = git_repo();
    let id = {
        let _clock = clock_at(STARTED);
        new_run(&repo).unwrap().run_id()
    };
    let path = crate::run_store::runs_dir().join(&id).join("run.json");
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    v.as_object_mut().unwrap().remove("inspection_started_at");
    v["created_at"] = serde_json::json!(created_at);
    std::fs::write(&path, serde_json::to_vec_pretty(&v).unwrap()).unwrap();
    (state, guard, repo, id)
}

/// Writes the run's saved report, which a build before #780 sealed: no saved start, its own scan
/// started and finished before midnight.
fn save_old_report(id: &str) {
    let mut report = crate::release_gate::tests::scan_report();
    report.provenance.started_at = "2026-12-04T23:50:00Z".to_string();
    report.provenance.finished_at = OLD_REPORT_FINISHED.to_string();
    report.provenance.inspection_started_at = None;
    std::fs::write(
        crate::run_store::runs_dir()
            .join(id)
            .join(crate::run_store::REPORT_FILE),
        serde_json::to_vec(&report).unwrap(),
    )
    .unwrap();
}

fn saved_start_on_disk(id: &str) -> Option<String> {
    crate::run_store::read_record(id)
        .unwrap()
        .inspection_started_at
}

/// An old run opened after midnight takes the date its saved report states (what every package
/// sealed before #780 printed) and saves it, so a resume or a rerun never dates it by the day it
/// was opened.
#[test]
#[serial_test::serial(process_env)]
fn an_old_run_opened_after_midnight_takes_its_date_from_its_saved_report_and_saves_it() {
    let (_state, _guard, _repo, id) = old_run("2026-12-04T23:40:00Z");
    save_old_report(&id);
    let _clock = clock_at(RESUMED);
    let record = RunStore::open(&id).unwrap().record();
    assert_eq!(
        record.inspection_started_at.as_deref(),
        Some(OLD_REPORT_FINISHED)
    );
    assert_eq!(
        saved_start_on_disk(&id).as_deref(),
        Some(OLD_REPORT_FINISHED),
        "saved in run.json, not only in memory"
    );
}

/// With no saved report (the run stopped before its export), the record's own `created_at`.
#[test]
#[serial_test::serial(process_env)]
fn an_old_run_with_no_saved_report_takes_its_date_from_when_the_record_was_created() {
    let (_state, _guard, _repo, id) = old_run("2026-12-04T23:40:00Z");
    let _clock = clock_at(RESUMED);
    let record = RunStore::open(&id).unwrap().record();
    assert_eq!(
        record.inspection_started_at.as_deref(),
        Some("2026-12-04T23:40:00Z")
    );
    assert_eq!(
        saved_start_on_disk(&id).as_deref(),
        Some("2026-12-04T23:40:00Z")
    );
}

/// Neither a saved report nor a `created_at` that reads: the run is refused in plain words and
/// `run.json` is left as it was, never dated by today.
#[test]
#[serial_test::serial(process_env)]
fn an_old_run_with_no_date_to_read_is_refused_in_plain_words_and_left_unchanged() {
    let (_state, _guard, _repo, id) = old_run("not a time");
    let path = crate::run_store::runs_dir().join(&id).join("run.json");
    let before = std::fs::read(&path).unwrap();
    let _clock = clock_at(RESUMED);
    let refused = RunStore::open(&id)
        .err()
        .expect("the run is refused")
        .to_string();
    assert!(
        refused.contains("was saved before Camerata recorded when an inspection started"),
        "{refused}"
    );
    assert!(refused.contains("cannot be dated"), "{refused}");
    assert_eq!(std::fs::read(&path).unwrap(), before, "run.json unchanged");
}

/// A saved report whose own times do not read falls to the record's `created_at`.
#[test]
#[serial_test::serial(process_env)]
fn an_old_run_whose_saved_report_has_no_readable_time_takes_the_record_date() {
    let (_state, _guard, _repo, id) = old_run("2026-12-04T23:40:00Z");
    let mut report = crate::release_gate::tests::scan_report();
    report.provenance.started_at = String::new();
    report.provenance.finished_at = "late".to_string();
    report.provenance.inspection_started_at = None;
    std::fs::write(
        crate::run_store::runs_dir()
            .join(&id)
            .join(crate::run_store::REPORT_FILE),
        serde_json::to_vec(&report).unwrap(),
    )
    .unwrap();
    let _clock = clock_at(RESUMED);
    assert_eq!(
        RunStore::open(&id)
            .unwrap()
            .record()
            .inspection_started_at
            .as_deref(),
        Some("2026-12-04T23:40:00Z")
    );
}
