//! #856 story 3, review round 6: an import reads the run's mark of model redaction and makes the
//! importing process mask model-written text when the run may have had a model read raw code.
//! It changes no record: the run folder is read only.

use super::*;
use crate::onboard::redact::{forget_run_mark_for_test, mask_model_written};

fn quoted() -> (String, String) {
    let key = camerata_secrets::fixtures::wallet_hex_key(580);
    (format!("const k = \"{key}\";"), key)
}

fn masks(line: &str, key: &str) -> bool {
    let shown = mask_model_written(line);
    !shown.contains(&key[2..]) && shown.contains("private signing material")
}

/// Import the fixture run with `raw_model_input` set to `mark` (absent when `None`) in a process
/// that has no mark yet and whose switch is on.
fn import_with(mark: Option<bool>) {
    let mut record = run_record_json(RUN);
    if let Some(mark) = mark {
        record["raw_model_input"] = serde_json::json!(mark);
    }
    let folder = run_folder_with(&record, None);
    crate::run_store::write_report(&folder.dir.join(REPORT_FILE), &fixture_report().seal())
        .unwrap();
    forget_run_mark_for_test();
    let (line, key) = quoted();
    assert!(!masks(&line, &key), "precondition: no mark yet");
    let before = std::fs::read(folder.dir.join("run.json")).unwrap();
    let app = app();
    let _ = import_cli_run(&app.state, &request(&folder.dir));
    assert_eq!(
        before,
        std::fs::read(folder.dir.join("run.json")).unwrap(),
        "an import changes no record"
    );
}

#[test]
fn importing_a_run_marked_as_run_with_model_redaction_off_makes_the_process_mask() {
    import_with(Some(true));
    let (line, key) = quoted();
    assert!(masks(&line, &key));
}

#[test]
fn importing_a_run_with_no_record_of_the_switch_makes_the_process_mask() {
    import_with(None);
    let (line, key) = quoted();
    assert!(masks(&line, &key));
}

#[test]
fn importing_a_run_recorded_as_always_on_leaves_the_process_unmarked() {
    import_with(Some(false));
    let (line, key) = quoted();
    assert!(!masks(&line, &key));
    assert_eq!(mask_model_written(&line), line);
}
