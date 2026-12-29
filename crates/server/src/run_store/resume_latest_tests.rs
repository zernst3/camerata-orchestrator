//! #622: `latest` for a resume passes over held and released runs and keeps to the asking place
//! and project. It says plainly when every run with work left is one it cannot take.

use super::super::*;
use super::resolve_run_to_resume;

fn state_dir() -> (tempfile::TempDir, camerata_test_env::EnvGuard) {
    let dir = tempfile::tempdir().unwrap();
    let guard = camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", dir.path());
    (dir, guard)
}

/// A saved run `id` of `project`, from `origin`, written as `status` (no process holds it).
fn saved(id: &str, project: &str, origin: RunOrigin, status: RunStatus) -> RunRecord {
    let record = RunRecord {
        more_ends: Default::default(),
        text_per_place: false,
        schema: STORE_SCHEMA_VERSION,
        run_id: id.to_string(),
        created_at: id.to_string(),
        updated_at: id.to_string(),
        status,
        origin,
        project_id: None,
        attempt: 1,
        engine_version: engine_version(),
        pin: None,
        reruns: Vec::new(),
        released_seal: None,
        restarted_from: None,
        rescan: None,
        earlier: None,
        project_key: project.to_string(),
        repos: Vec::new(),
        models: ModelsRecord {
            audit: "m".to_string(),
            calibration: "m".to_string(),
            fix: String::new(),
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
        rules_fingerprint: "fp".to_string(),
        ai_scan_key: AiScanKey::new("m", Some("m"), &[]),
        nonce_seed: "00".repeat(16),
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
    };
    write(&record);
    record
}

fn write(record: &RunRecord) {
    let dir = runs_dir().join(&record.run_id);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("run.json"), serde_json::to_vec(record).unwrap()).unwrap();
}

fn held(id: &str, project: &str) {
    let mut record = saved(id, project, RunOrigin::Cli, RunStatus::Incomplete);
    record.export_held = true;
    write(&record);
}

const OLD: &str = "20261201T090000Z-aaaaaa";
const MID: &str = "20261202T090000Z-bbbbbb";
const NEW: &str = "20261203T090000Z-cccccc";

#[test]
#[serial_test::serial(process_env)]
fn an_id_is_taken_as_given_even_when_that_run_is_held() {
    let (_s, _g) = state_dir();
    held(NEW, "p");
    assert_eq!(
        resolve_run_to_resume(NEW, None, RunOrigin::Cli).unwrap(),
        NEW
    );
}

#[test]
#[serial_test::serial(process_env)]
fn latest_is_the_newest_run_a_resume_can_take() {
    let (_s, _g) = state_dir();
    saved(OLD, "p", RunOrigin::Cli, RunStatus::Incomplete);
    saved(MID, "p", RunOrigin::Cli, RunStatus::Running);
    held(NEW, "p");
    assert_eq!(
        resolve_run_to_resume("latest", None, RunOrigin::Cli).unwrap(),
        MID,
        "the held run is passed over; the interrupted one below it is next"
    );
    // A recheck still finds the held run: it is what `--recheck-saved` finishes.
    assert_eq!(resolve_run("latest", None, RunOrigin::Cli).unwrap(), NEW);
}

#[test]
#[serial_test::serial(process_env)]
fn a_complete_run_a_cockpit_run_and_another_projects_run_are_never_latest() {
    let (_s, _g) = state_dir();
    saved(OLD, "p", RunOrigin::Cli, RunStatus::Incomplete);
    saved(MID, "p", RunOrigin::Cli, RunStatus::Complete);
    saved(NEW, "p", RunOrigin::Cockpit, RunStatus::Incomplete);
    saved(
        "20261204T090000Z-dddddd",
        "q",
        RunOrigin::Cli,
        RunStatus::Incomplete,
    );
    assert_eq!(
        resolve_run_to_resume("latest", Some("p"), RunOrigin::Cli).unwrap(),
        OLD
    );
}

#[test]
#[serial_test::serial(process_env)]
fn every_run_with_work_left_held_or_released_is_named_with_what_to_do() {
    let (_s, _g) = state_dir();
    held(OLD, "p");
    let mut released = saved(MID, "p", RunOrigin::Cli, RunStatus::Incomplete);
    released.released_seal = Some("sha256:acme".to_string());
    write(&released);
    // Another project's resumable run is not this project's latest.
    saved(NEW, "q", RunOrigin::Cli, RunStatus::Incomplete);

    let err = resolve_run_to_resume("latest", Some("p"), RunOrigin::Cli).unwrap_err();
    let RunStoreError::NotFound(why) = &err else {
        panic!("a plain not-found: {err:?}");
    };
    assert!(
        why.starts_with("no run started from the command line can be resumed: "),
        "{why}"
    );
    assert!(why.contains(&format!("run {OLD} is held")), "{why}");
    assert!(why.contains("decide the held rows in the app"), "{why}");
    assert!(why.contains(&format!("released from run {MID}")), "{why}");
    assert!(why.contains("--recheck-saved"), "{why}");
    assert!(
        why.find(MID) < why.find(OLD),
        "newest first, as the runs list: {why}"
    );
    assert!(!why.contains('\u{2014}'), "{why}");
}

#[test]
#[serial_test::serial(process_env)]
fn with_no_run_left_the_refusal_is_the_plain_one() {
    let (_s, _g) = state_dir();
    saved(OLD, "p", RunOrigin::Cockpit, RunStatus::Incomplete);
    let why = resolve_run_to_resume("latest", None, RunOrigin::Cli)
        .unwrap_err()
        .to_string();
    assert!(
        why.contains("is resumed in the place that started it"),
        "{why}"
    );
    let (_s2, _g2) = state_dir();
    let why = resolve_run_to_resume("latest", None, RunOrigin::Cli)
        .unwrap_err()
        .to_string();
    assert!(
        why.contains("there is no saved run that still has work left to do"),
        "{why}"
    );
}
