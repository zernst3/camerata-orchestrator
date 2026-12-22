//! #285 drift test: one definition of places, the class of a place and a Fix, and "to do" must
//! leave every count the client reads where it was.
//!
//! The inputs are saved inspections, each exported here through the three client surfaces (the
//! PDF data, `json/inspection.json` and the workbook, by [`export_surfaces_with`]):
//!
//! * `sample_inspection`: the sample inspection of `tests/generate_sample_report.rs` (its
//!   hand-built report and the reviewer's dispositions), saved as JSON;
//! * `rehearsal_full`: the saved report of the full-size rehearsal
//!   (`crates/cli/tests/scan_rehearsal_e2e.rs`, kept with `CAMERATA_REHEARSAL_KEEP_REPORT`),
//!   saved as a zip because it is large;
//! * the two saved runs of the model stages before and after test, which are already here.
//!
//! From each surface the test takes every count it carries: each number, each text that holds a
//! digit (a count sentence, a place, a covers line) and each Fix order or class word, keyed by
//! where it is. `count_surfaces/before.json` holds, for each input, the `counts` objects of the
//! PDF data and of `json/inspection.json` as they are, and the number and SHA-256 of those
//! entries for each surface. It was written on the commit before #285 and the test must match it
//! after. It was written again on 2026-12-22 for version 1 of the rule library: with the library of
//! the day before, the engine still matched the old snapshot to the byte, and with the new one no
//! `counts` object moved, only rule texts, citations, rule groups and authored efforts. The rule corpus version in a surface is read as the snapshot's own
//! ([`SNAPSHOT_CORPUS_VERSION`]): it is a provenance hash of the rule library, not a count, and
//! moves whenever a rule's wording changes, so a wording change does not rewrite the snapshot.
//!
//! Two keys of the PDF data were renamed by #285 and are read under their old names here, with
//! their values unchanged: a pattern's `fix_order` (once `sequence`, named for a rule that no
//! longer exists) and its `to_do_places` (once `open_sites`).
//!
//! Any PR that means to move a count rewrites `before.json` and must paste the entry diff in its
//! PR body, because the snapshot holds only a number and a SHA-256 for each surface and a
//! reviewer could not otherwise see what moved.
//!
//! To write `before.json` again (only for a change that means to move a count), run this test
//! with `CAMERATA_WRITE_COUNT_SURFACES=1`. The test refuses to write when the `CI` variable is
//! set, so a stray variable in CI cannot make it pass on anything. On a mismatch the entries are written to the temp
//! folder, one file for each input and surface, so they can be compared with the same run on
//! the commit before.

use std::collections::HashMap;
use std::io::Read as _;

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use super::model_stages::export_surfaces::export_surfaces_with;
use crate::onboard::ScanReport;
use crate::report_export::DispositionWire;
use crate::xlsx_export::vocabulary as v;

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/count_surfaces");
const SAVED_RUNS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/model_stages_before_after/saved_runs.json"
);

/// The PDF data keys #285 renamed, read under the names the commit before wrote: (new, old).
const RENAMED_PATTERN_KEYS: [(&str, &str); 2] =
    [("fix_order", "sequence"), ("to_do_places", "open_sites")];

/// The fixed stand-in for the rule corpus version in `before.json`: the version it was first
/// written with. A surface carries today's corpus
/// version (the hash of the rule library, provenance like the build commit, not a count); the
/// snapshot holds the counts as they were, so the test reads today's version as this one.
const SNAPSHOT_CORPUS_VERSION: &str =
    "sha256:44e1cf9b640a001c086931d7b1f1939e9af7b812d6a3ec9ef46dd180660e2502";

/// Every word a Fix order or class prints as.
fn class_words() -> [&'static str; 6] {
    [
        v::FIX_ORDER_FIRST,
        v::FIX_ORDER_NEXT,
        v::FIX_ORDER_LATER,
        v::FIX_CLASS_NEEDS_DECISION,
        v::FIX_CLASS_INFORMATION_ONLY,
        v::FIX_CLASS_ACCEPTED,
    ]
}

/// One saved inspection: its report and the reviewer's dispositions.
struct Input {
    name: String,
    report: ScanReport,
    dispositions: HashMap<String, DispositionWire>,
}

fn input_of(name: &str, doc: Value) -> Input {
    let dispositions = match doc.get("dispositions") {
        Some(d) => serde_json::from_value(d.clone()).expect("the dispositions read"),
        None => HashMap::new(),
    };
    Input {
        name: name.to_string(),
        report: serde_json::from_value(doc["report"].clone()).expect("the report reads"),
        dispositions,
    }
}

fn inputs() -> Vec<Input> {
    let sample: Value = serde_json::from_str(
        &std::fs::read_to_string(format!("{FIXTURES}/sample_inspection.json"))
            .expect("the sample inspection fixture"),
    )
    .expect("the sample inspection is JSON");
    let rehearsal: Value = {
        let bytes = std::fs::read(format!("{FIXTURES}/rehearsal_full.zip"))
            .expect("the full-size rehearsal fixture");
        let mut archive =
            zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("the fixture is a zip");
        let mut text = String::new();
        archive
            .by_name("report.json")
            .expect("the zip holds report.json")
            .read_to_string(&mut text)
            .expect("UTF-8");
        json!({ "report": serde_json::from_str::<Value>(&text).expect("the report is JSON") })
    };
    let saved: Value = serde_json::from_str(
        &std::fs::read_to_string(SAVED_RUNS).expect("the model stages saved runs"),
    )
    .expect("the saved runs are JSON");
    let mut out = vec![
        input_of("sample_inspection", sample),
        input_of("rehearsal_full", rehearsal),
    ];
    for name in ["older_run", "recorded_run"] {
        out.push(input_of(
            &format!("saved_{name}"),
            json!({ "report": saved[name] }),
        ));
    }
    out
}

/// Every count `value` carries, as `(where, value)` in document order. The current
/// `corpus_version` is read as [`SNAPSHOT_CORPUS_VERSION`].
fn counts_in(
    value: &Value,
    at: &str,
    in_pattern: bool,
    corpus_version: &str,
    out: &mut Vec<(String, Value)>,
) {
    match value {
        Value::Number(_) => out.push((at.to_string(), value.clone())),
        Value::String(s) => {
            let s = s.replace(corpus_version, SNAPSHOT_CORPUS_VERSION);
            if s.chars().any(|c| c.is_ascii_digit()) || class_words().contains(&s.as_str()) {
                out.push((at.to_string(), Value::String(s)));
            }
        }
        Value::Array(items) => {
            for (i, item) in items.iter().enumerate() {
                counts_in(item, &format!("{at}/{i}"), in_pattern, corpus_version, out);
            }
        }
        Value::Object(map) => {
            for (key, item) in map {
                let key = if in_pattern {
                    RENAMED_PATTERN_KEYS
                        .iter()
                        .find(|(new, _)| new == key)
                        .map_or(key.as_str(), |(_, old)| old)
                } else {
                    key.as_str()
                };
                let pattern = in_pattern || (at == "pdf" && key == "sub_group_patterns");
                counts_in(item, &format!("{at}/{key}"), pattern, corpus_version, out);
            }
        }
        Value::Bool(_) | Value::Null => {}
    }
}

fn digest(entries: &[(String, Value)]) -> String {
    let text = serde_json::to_string(entries).expect("serializes");
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Every count of one surface: `(where, value)` in document order.
type Entries = Vec<(String, Value)>;

/// The snapshot of one input, and every entry of each surface (for the temp files on a mismatch).
fn snapshot(surfaces: &Value, corpus_version: &str) -> (Value, Vec<(&'static str, Entries)>) {
    let mut snap = serde_json::Map::new();
    let mut all = Vec::new();
    for surface in ["pdf", "inspection", "workbook"] {
        let mut entries = Vec::new();
        counts_in(
            &surfaces[surface],
            surface,
            false,
            corpus_version,
            &mut entries,
        );
        snap.insert(
            surface.to_string(),
            json!({
                "counts": surfaces[surface].get("counts").cloned().unwrap_or(Value::Null),
                "entries": entries.len(),
                "sha256": digest(&entries),
            }),
        );
        all.push((surface, entries));
    }
    (Value::Object(snap), all)
}

#[tokio::test]
async fn every_count_of_the_pdf_data_the_workbook_and_the_json_is_as_it_was_before_285() {
    let (corpus, errors) =
        camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    assert!(errors.is_empty(), "the corpus loads cleanly: {errors:?}");
    let corpus_version = camerata_rules::corpus_version(&corpus);
    let mut now = serde_json::Map::new();
    let mut entries_of = HashMap::new();
    for input in inputs() {
        let surfaces = export_surfaces_with(&input.report, &input.dispositions, Some(&corpus));
        let (snap, all) = snapshot(&surfaces, &corpus_version);
        // Anti-vacuity: every input exports problems, and every surface carries counts.
        for (surface, entries) in &all {
            assert!(
                entries.len() > 10,
                "{}: the {surface} surface carries counts",
                input.name
            );
        }
        now.insert(input.name.clone(), snap);
        entries_of.insert(input.name.clone(), all);
    }
    let now = Value::Object(now);
    let golden = format!("{FIXTURES}/before.json");
    if std::env::var_os("CAMERATA_WRITE_COUNT_SURFACES").is_some() {
        refuse_to_write_in_ci(std::env::var_os("CI").is_some());
        std::fs::write(
            &golden,
            serde_json::to_string_pretty(&now).expect("serializes") + "\n",
        )
        .expect("before.json is written");
        return;
    }
    let before: Value =
        serde_json::from_str(&std::fs::read_to_string(&golden).expect("before.json"))
            .expect("before.json is JSON");
    let mut drifted = Vec::new();
    for (name, snap) in now.as_object().expect("an object") {
        for surface in ["pdf", "inspection", "workbook"] {
            let (was, is) = (&before[name][surface], &snap[surface]);
            assert_eq!(
                was["counts"], is["counts"],
                "{name}: the {surface} counts object moved"
            );
            if was != is {
                let entries = &entries_of[name]
                    .iter()
                    .find(|(s, _)| *s == surface)
                    .expect("the surface")
                    .1;
                let path =
                    std::env::temp_dir().join(format!("count-surfaces-{name}-{surface}.json"));
                let _ = std::fs::write(
                    &path,
                    serde_json::to_string_pretty(entries).unwrap_or_default(),
                );
                drifted.push(format!(
                    "{name}: the {surface} counts drifted ({} entries now, {} before); every \
                     entry is in {}",
                    is["entries"],
                    was["entries"],
                    path.display()
                ));
            }
        }
    }
    assert!(
        before.as_object().map(|o| o.len()) == Some(now.as_object().map_or(0, |o| o.len())),
        "before.json holds the same inputs"
    );
    assert!(drifted.is_empty(), "{}", drifted.join("\n"));
}

/// Writing the golden is for a person at a desk: in CI it would turn the drift test into a test
/// that passes on anything.
fn refuse_to_write_in_ci(ci: bool) {
    assert!(
        !ci,
        "CAMERATA_WRITE_COUNT_SURFACES rewrites before.json and is refused when CI is set; \
         run it locally and paste the entry diff in the PR body"
    );
}

#[test]
#[should_panic(expected = "is refused when CI is set")]
fn writing_the_golden_is_refused_in_ci() {
    refuse_to_write_in_ci(true);
}

#[test]
fn writing_the_golden_is_allowed_outside_ci() {
    refuse_to_write_in_ci(false);
}
