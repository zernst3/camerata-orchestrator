//! #1005: an inspection saved by a build before #924 has no record of the key values its secret
//! search found, so every export of it is refused. The refusal offers "Check this inspection for
//! key values", which makes the record with no model call; the export then goes ahead.
//!
//! Seed: `camerata seed-review --variant clean-before-key-values`, the `clean` project (every held
//! row released, its repository a real git clone at the commit the inspection read) with the
//! inspection's key-value record taken out of its saved file, as an older build saved it.

use serde_json::json;

use super::support::{Seed, Stack};

#[allow(non_upper_case_globals)]
impl Seed {
    /// The clean project, its inspection saved before key values were recorded.
    pub const CleanBeforeKeyValues: Seed = Seed::variant("clean-before-key-values");
}

const DOWNLOAD: &str = "[data-control='download-triage-log']";
const CHECK: &str = "[data-control='key-value-check']";

#[test]
fn a_saved_inspection_with_no_key_value_record_is_checked_and_then_exports() {
    let stack = Stack::open(Seed::CleanBeforeKeyValues);
    let saved = stack.store("inspections");
    let entry = saved["entries"]
        .as_array()
        .and_then(|e| e.last())
        .expect("one saved inspection");
    assert!(
        entry["report"]["ledger"].get("key_values").is_none(),
        "the seed saved a key-value record"
    );

    // The export is refused, with the action under the sentence. Nothing is saved.
    let calls_before = stack.platform_calls().len();
    let path = stack.data.path().join("triage-log.csv");
    stack.script_platform(&json!({ "saves": [path] }));
    stack.click(DOWNLOAD, "Download triage log");
    stack.wait_text(
        ".key-value-check-refusal",
        "did not record the key values its secret search found",
    );
    stack.wait_text(CHECK, "Check this inspection for key values");
    assert_eq!(
        stack.platform_calls().len(),
        calls_before,
        "a refused export saved something"
    );

    // The check: the refusal goes, and the record is saved with the inspection, marked as the
    // check's.
    stack.click(CHECK, "Check this inspection for key values");
    stack.wait_for(
        "the refusal to go once the check is done",
        "!document.querySelector('.key-value-check-refusal')",
    );
    let saved = stack.store("inspections");
    let record = &saved["entries"]
        .as_array()
        .and_then(|e| e.last())
        .expect("entry")["report"]["ledger"]["key_values"];
    assert_eq!(record["state"], "recorded", "{record}");
    assert!(
        record["backfill"]["at"].is_string(),
        "the record does not say it came from the check: {record}"
    );

    // The export, tried again, goes ahead.
    stack.click(DOWNLOAD, "Download triage log");
    let save =
        stack.wait_for_platform_call("the triage log to be saved", calls_before, "save_file");
    assert_eq!(save["outcome"], "Saved", "{save}");
    let csv = std::fs::read_to_string(&path).expect("the triage log was written");
    assert!(csv.starts_with("INTERNAL"), "not the triage log");
    stack.assert_no_model_calls();
}
