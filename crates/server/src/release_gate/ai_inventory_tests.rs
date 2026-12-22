//! The AI inventory in a real package (#463): the `ai-inventory` dataset, the `ai_inventory` key of
//! `json/inspection.json`, the manifest and the README, all from the one assembly
//! ([`crate::ai_inventory::section`]), and the gate's checks of them. The run's map is built from
//! the made-up `acme-ai-sample` files through the inspection's own entry point.

use std::collections::BTreeMap;

use camerata_api_types::ai_inventory::CALL_SITE_COLUMNS;
use camerata_api_types::package_paths::{csv_path, json_path, DS_AI_INVENTORY};
use serde_json::Value;

use super::needs_decision_tests::all_confirmed;
use super::tests::{client_options, rezip, scan_report};
use super::*;
use crate::ai_inventory::tests::{ai_stack, line_of, read, sample_files, AI_REPO, LITERAL_JS};
use crate::onboard::{Finding, RepoAiMapState, ScanReport};
use crate::report_export::{build_report_json, render_data_json, ReviewedReport};

const AI_RULE: &str = "AI-APP-NO-BROWSER-PROVIDER-CALLS-1";

fn ai_run() -> ScanReport {
    let mut report = scan_report();
    report.repos = vec![AI_REPO.to_string()];
    report.provenance.audited_refs[0].repo = AI_REPO.to_string();
    report.findings = vec![Finding {
        repo: AI_REPO.to_string(),
        path: "src/literal.js".to_string(),
        line: line_of(LITERAL_JS, "client.chat.completions.create") as usize,
        rule_id: AI_RULE.to_string(),
        severity: "high".to_string(),
        snippet: "client.chat.completions.create({".to_string(),
        detail: "a made-up finding at the call".to_string(),
        ..Finding::default()
    }];
    report.provenance.audited_rule_ids = vec![AI_RULE.to_string()];
    let m = crate::ai_inventory::repo_map(&ai_stack(AI_REPO), &sample_files(), read(AI_REPO))
        .expect("armed");
    report
        .ai_call_map
        .record(RepoAiMapState::Armed(Box::new(m)));
    report
}

fn package_of(report: ScanReport) -> ProductPackage {
    let decisions = all_confirmed(&report);
    let sealed = report.seal();
    let options = client_options();
    let reviewed = ReviewedReport::unreviewed(&sealed, &decisions);
    let json = build_report_json(&reviewed, None, &options);
    let data = render_data_json(&json).expect("data.json renders");
    assemble_package(
        &reviewed,
        None,
        &options,
        "acme-inspection",
        (json, data, b"%PDF-1.7 stand-in".to_vec()),
    )
    .expect("the package assembles")
}

fn dataset(package: &ProductPackage, path: &str) -> Option<Vec<u8>> {
    package
        .datasets
        .iter()
        .find(|(p, _)| p == path)
        .map(|(_, b)| b.clone())
}

fn entries_of(package: ProductPackage) -> BTreeMap<String, Vec<u8>> {
    let released = release(package).expect("the package clears the gate");
    read_zip_entries(&released.bytes).expect("zip")
}

#[test]
fn an_ai_run_package_carries_the_ai_inventory_files_with_one_row_per_call() {
    let package = package_of(ai_run());
    let json = dataset(&package, &json_path(DS_AI_INVENTORY)).expect("the json file");
    let csv = dataset(&package, &csv_path(DS_AI_INVENTORY)).expect("the csv file");
    let rows: Vec<Value> = serde_json::from_slice(&json).expect("parses");
    let section = package
        .report_json
        .ai_inventory
        .clone()
        .expect("the report data carries the section");
    assert_eq!(rows.len(), section.call_sites.len());
    assert!(rows.len() >= 4, "{rows:?}");
    // Every row has the dataset's columns, in order, and nothing else.
    for row in &rows {
        let keys: Vec<&str> = row
            .as_object()
            .expect("a row is an object")
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(keys, CALL_SITE_COLUMNS.to_vec());
    }
    let mut reader = csv::Reader::from_reader(csv.as_slice());
    let headers: Vec<String> = reader
        .headers()
        .expect("a header row")
        .iter()
        .map(String::from)
        .collect();
    assert_eq!(headers, CALL_SITE_COLUMNS.to_vec());
    assert_eq!(reader.records().count(), rows.len());
    // The finding at the call is on the row.
    let literal = rows
        .iter()
        .find(|r| r["file"] == "src/literal.js")
        .expect("the literal row");
    assert_eq!(literal["finding_count"], 1);
    assert_eq!(literal["findings"][0]["rule_id"], AI_RULE);
}

#[test]
fn the_package_has_no_reviewer_only_field_of_the_ai_section() {
    let package = package_of(ai_run());
    let json = String::from_utf8(dataset(&package, &json_path(DS_AI_INVENTORY)).expect("json"))
        .expect("utf8");
    let inspection = String::from_utf8(package.findings_json.clone()).expect("utf8");
    let data = package.data_json.clone();
    for (name, text) in [
        ("dataset", &json),
        ("inspection", &inspection),
        ("data", &data),
    ] {
        let value: Value = serde_json::from_str(text).expect("parses");
        let mut found = Vec::new();
        walk_keys(&value, &mut found);
        assert!(
            !found.iter().any(|k| k == "node_id"),
            "{name} has a reviewer-only node_id"
        );
    }
    let rows: Vec<Value> = serde_json::from_str(&json).expect("parses");
    for row in &rows {
        for f in row["findings"].as_array().expect("findings") {
            assert!(f.get("key").is_none(), "{f}");
            assert!(f.get("node_id").is_none(), "{f}");
        }
    }
}

fn walk_keys(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            for (k, v) in map {
                out.push(k.clone());
                walk_keys(v, out);
            }
        }
        Value::Array(items) => items.iter().for_each(|v| walk_keys(v, out)),
        _ => {}
    }
}

#[test]
fn inspection_json_holds_the_same_rows_under_ai_inventory() {
    let package = package_of(ai_run());
    let inspection: Value = serde_json::from_slice(&package.findings_json).expect("parses");
    let rows: Value =
        serde_json::from_slice(&dataset(&package, &json_path(DS_AI_INVENTORY)).expect("json"))
            .expect("parses");
    assert_eq!(inspection["ai_inventory"]["call_sites"], rows);
    assert_eq!(
        inspection["ai_inventory"]["repos"],
        serde_json::json!([AI_REPO])
    );
}

#[test]
fn the_released_ai_package_lists_the_files_in_the_manifest_and_the_readme() {
    let entries = entries_of(package_of(ai_run()));
    let manifest: Value = serde_json::from_slice(&entries[MANIFEST_JSON]).expect("manifest");
    let listed: Vec<&str> = manifest["files"]
        .as_array()
        .expect("files")
        .iter()
        .map(|f| f["path"].as_str().expect("path"))
        .collect();
    for path in [json_path(DS_AI_INVENTORY), csv_path(DS_AI_INVENTORY)] {
        assert!(entries.contains_key(&path), "{path} in the ZIP");
        assert!(listed.contains(&path.as_str()), "{path} in the manifest");
    }
    let readme = String::from_utf8(entries[README_TXT].clone()).expect("utf8");
    assert!(
        readme.contains(
            "json/ai-inventory.json and csv/ai-inventory.csv\n  Every place the app calls a model"
        ),
        "{readme}"
    );
    let rows: Vec<Value> =
        serde_json::from_slice(&entries[&json_path(DS_AI_INVENTORY)]).expect("rows");
    assert!(
        readme.contains(&format!("  {} call sites.\n", rows.len())),
        "{readme}"
    );
    // The released ZIP passes the standalone audit too.
    let report = audit_zip(&rezip(&entries), None);
    assert!(
        report.problems().next().is_none(),
        "{:?}",
        report.problems().collect::<Vec<_>>()
    );
}

#[test]
fn a_run_with_no_ai_use_has_no_ai_file_key_or_readme_paragraph() {
    let package = package_of(scan_report());
    assert!(dataset(&package, &json_path(DS_AI_INVENTORY)).is_none());
    assert!(dataset(&package, &csv_path(DS_AI_INVENTORY)).is_none());
    let inspection: Value = serde_json::from_slice(&package.findings_json).expect("parses");
    assert!(inspection.get("ai_inventory").is_none(), "{inspection}");
    assert!(
        !package.readme.contains("ai-inventory"),
        "{}",
        package.readme
    );
}

#[test]
fn the_ai_files_are_byte_identical_when_the_package_is_built_twice() {
    let first = package_of(ai_run());
    let second = package_of(ai_run());
    for path in [json_path(DS_AI_INVENTORY), csv_path(DS_AI_INVENTORY)] {
        assert_eq!(dataset(&first, &path), dataset(&second, &path), "{path}");
    }
}

#[test]
fn the_gate_refuses_an_ai_file_in_a_package_with_no_ai_section() {
    let mut entries = entries_of(package_of(scan_report()));
    assert!(
        super::consistency::dataset_set_problems(&entries).is_empty(),
        "control"
    );
    entries.insert(json_path(DS_AI_INVENTORY), b"[]".to_vec());
    let problems = super::consistency::dataset_set_problems(&entries);
    assert!(
        problems
            .iter()
            .any(|q| q.file == json_path(DS_AI_INVENTORY) && q.message.contains("unexpected")),
        "{problems:?}"
    );
}

#[test]
fn the_gate_refuses_a_package_with_an_ai_section_and_a_missing_ai_file() {
    let mut entries = entries_of(package_of(ai_run()));
    assert!(
        super::consistency::dataset_set_problems(&entries).is_empty(),
        "control"
    );
    entries.remove(&csv_path(DS_AI_INVENTORY));
    let problems = super::consistency::dataset_set_problems(&entries);
    assert!(
        problems
            .iter()
            .any(|q| q.file == csv_path(DS_AI_INVENTORY) && q.message.contains("missing")),
        "{problems:?}"
    );
}

#[test]
fn the_gate_refuses_an_ai_csv_that_disagrees_with_its_json() {
    let mut entries = entries_of(package_of(ai_run()));
    assert!(
        super::consistency::dataset_parity_problems(&entries).is_empty(),
        "control"
    );
    let csv = String::from_utf8(entries[&csv_path(DS_AI_INVENTORY)].clone()).expect("utf8");
    let edited = csv.replacen("acme-chat-large-2", "acme-chat-tiny-1", 1);
    assert_ne!(csv, edited, "the sample model id is in the csv");
    entries.insert(csv_path(DS_AI_INVENTORY), edited.into_bytes());
    let problems = super::consistency::dataset_parity_problems(&entries);
    assert!(
        problems.iter().any(|q| q.file == csv_path(DS_AI_INVENTORY)),
        "{problems:?}"
    );
}
