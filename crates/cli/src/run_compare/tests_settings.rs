//! Every field a run records is decided in the list at the top of `settings.rs`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// The records a run is saved in. A section of the list cannot be dropped unseen.
const RECORDS: [&str; 13] = [
    "RunRecord",
    "ModelsRecord",
    "EnginePin",
    "InspectArgs",
    "FinderArgs",
    "ScanProvenance",
    "ScanLedger",
    "ScanReport",
    "EngagementRecord",
    "ScanBuild",
    "RerunRecord",
    "RepoRecord",
    "AiScanKey",
];

/// The words between backticks.
fn quoted(text: &str) -> Vec<String> {
    let words = text.split('`').skip(1).step_by(2);
    words.map(str::to_string).collect()
}

/// The list: for each record its file and the fields it names, in order.
fn listed() -> BTreeMap<String, (String, Vec<String>)> {
    let mut out: BTreeMap<String, (String, Vec<String>)> = BTreeMap::new();
    let mut record = None;
    // The words before the colon are the decision, and may name fields of other records.
    let mut fields_started = false;
    for line in include_str!("settings.rs").lines() {
        let Some(line) = line.strip_prefix("//!") else {
            break;
        };
        let line = line.strip_prefix(' ').unwrap_or(line);
        if line.starts_with('`') && line.contains("` in `") {
            let words = quoted(line);
            out.insert(words[0].clone(), (words[1].clone(), Vec::new()));
            record = Some(words[0].clone());
            continue;
        }
        let Some(record) = &record else { continue };
        let mut text = line;
        if line.starts_with("- ") {
            fields_started = false;
        }
        if !fields_started {
            let Some((_, fields)) = line.split_once(':') else {
                continue;
            };
            (text, fields_started) = (fields, true);
        }
        out.get_mut(record)
            .expect("a record")
            .1
            .extend(quoted(text));
    }
    out
}

/// The fields a struct has in its source file. Private ones count: they are saved too.
fn fields(file: &str, record: &str) -> Vec<String> {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let source = std::fs::read_to_string(crates.join(file)).expect(file);
    let head = format!("pub struct {record} {{");
    let body = source.lines().skip_while(|l| *l != head).skip(1);
    body.take_while(|l| *l != "}")
        .filter_map(|l| l.strip_prefix("    "))
        .filter(|l| !l.starts_with([' ', '/', '#']))
        .filter_map(|l| l.split_once(": "))
        .filter_map(|(name, _)| name.split_whitespace().last())
        .map(str::to_string)
        .collect()
}

#[test]
fn every_field_a_run_records_is_decided_once() {
    let listed = listed();
    let names: BTreeSet<&str> = listed.keys().map(String::as_str).collect();
    assert_eq!(names, BTreeSet::from(RECORDS));
    for (record, (file, decided)) in &listed {
        let recorded = fields(file, record);
        assert!(!recorded.is_empty(), "{record} is not in {file}");
        let missing: Vec<_> = recorded.iter().filter(|f| !decided.contains(f)).collect();
        assert!(
            missing.is_empty(),
            "{record} records {missing:?}: say at the top of run_compare/settings.rs whether two \
             runs of a baseline must agree in it, and compare it there when they must"
        );
        let gone: Vec<_> = decided.iter().filter(|f| !recorded.contains(f)).collect();
        assert!(gone.is_empty(), "{record} has no field {gone:?}");
        let once: BTreeSet<_> = decided.iter().collect();
        assert_eq!(
            once.len(),
            decided.len(),
            "{record}: a field is listed twice"
        );
    }
}
