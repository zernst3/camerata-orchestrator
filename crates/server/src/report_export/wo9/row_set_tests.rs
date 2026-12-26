//! WO9, design 3B: every output renders the same reviewed rows. Row count, count per review level
//! and count per sub-group are equal across `json/inspection.json`, the JSON and CSV datasets and the
//! workbook, and the manifest lists every file.

use std::collections::BTreeMap;

use serde_json::Value;

use super::support::*;
use crate::release_gate::{read_zip_entries, release, ProductPackage};
use crate::report_export::apply_overlay;

type Tally = BTreeMap<String, usize>;

fn tally(rows: &[Value], key: &str) -> Tally {
    let mut out = Tally::new();
    for row in rows {
        let value = row[key].as_str().unwrap_or("<missing>").to_string();
        *out.entry(value).or_default() += 1;
    }
    out
}

fn json_rows(entries: &BTreeMap<String, Vec<u8>>, name: &str) -> Vec<Value> {
    let value: Value = serde_json::from_slice(&entries[name]).expect("json");
    match value {
        Value::Array(rows) => rows,
        other => other["findings"]
            .as_array()
            .cloned()
            .expect("a findings array"),
    }
}

fn csv_rows(entries: &BTreeMap<String, Vec<u8>>, name: &str) -> Vec<Value> {
    let mut reader = csv::Reader::from_reader(entries[name].as_slice());
    let headers = reader.headers().expect("headers").clone();
    reader
        .records()
        .map(|record| {
            let record = record.expect("a csv row");
            let mut row = serde_json::Map::new();
            for (h, v) in headers.iter().zip(record.iter()) {
                row.insert(h.to_string(), Value::String(v.to_string()));
            }
            Value::Object(row)
        })
        .collect()
}

fn sites_sheet_rows(entries: &BTreeMap<String, Vec<u8>>) -> Vec<Value> {
    let xlsx = entries
        .iter()
        .find(|(name, _)| name.ends_with(".xlsx"))
        .map(|(_, bytes)| bytes.clone())
        .expect("a workbook");
    let grid = sheet_table(&xlsx, "All source rows");
    let header = &grid[0];
    let col = |name: &str| {
        header
            .iter()
            .position(|h| h == name)
            .unwrap_or_else(|| panic!("All source rows has no {name:?} column: {header:?}"))
    };
    let (site, level, group) = (col("Row role"), col("Review level"), col("Fix id"));
    grid.iter()
        .skip(1)
        .filter(|r| r[site] == "Primary")
        .map(|r| serde_json::json!({ "review_level": r[level], "fix_id": r[group] }))
        .collect()
}

/// The levels as the workbook says them.
fn in_words(levels: &Tally) -> Tally {
    let mut out = Tally::new();
    for (level, n) in levels {
        let words = crate::xlsx_export::vocabulary::review_level_words(level);
        *out.entry(words.to_string()).or_default() += n;
    }
    out
}

#[test]
fn every_export_renders_the_same_reviewed_row_set() {
    let sealed = mixed_sealed();
    let (records, edits) = mixed_review(&sealed);
    let reviewed = apply_overlay(&sealed, &records, &edits, &[]);
    let options = client_options();
    let package = package_of(&reviewed, &options);
    let pdf = serde_json::to_value(&package.report_json).expect("the PDF data");
    let entries = read_zip_entries(&release(package).expect("clears the gate").bytes).expect("zip");

    // The rows of the report: kept rows, false positives and dependency advisories.
    let total = sealed.findings.len();
    assert_eq!(total, 6);
    let of_json = |rows: Vec<Value>| rows;
    let json_all: Vec<Value> = [
        json_rows(&entries, "json/all-findings.json"),
        json_rows(&entries, "json/false-positives.json"),
        json_rows(&entries, "json/dependencies.json"),
    ]
    .concat();
    let findings_json: Vec<Value> = [
        json_rows(&entries, "json/inspection.json"),
        json_rows(&entries, "json/false-positives.json"),
        json_rows(&entries, "json/dependencies.json"),
    ]
    .concat();
    let csv_all: Vec<Value> = [
        csv_rows(&entries, "csv/all-findings.csv"),
        csv_rows(&entries, "csv/false-positives.csv"),
        csv_rows(&entries, "csv/dependencies.csv"),
    ]
    .concat();
    let sites = sites_sheet_rows(&entries);

    let outputs: [(&str, Vec<Value>); 4] = [
        ("json/inspection.json", of_json(findings_json)),
        ("json datasets", json_all),
        ("csv datasets", csv_all),
        ("Sites sheet", sites),
    ];
    let want_levels = tally(&outputs[0].1, "review_level");
    let want_groups = tally(&outputs[0].1, "group");
    let want_fixes = tally(&outputs[0].1, "fix_id");
    assert_eq!(
        want_levels,
        Tally::from([
            ("engine_verified".to_string(), 2),
            ("personally_reviewed".to_string(), 2),
            (
                "reviewed_as_pattern:rule:SEC-NO-RAW-SQL-CONCAT-1".to_string(),
                2
            ),
        ]),
        "{want_levels:?}"
    );
    assert!(
        want_groups.keys().all(|g| g.starts_with("sub:")),
        "{want_groups:?}"
    );
    for (name, rows) in &outputs {
        assert_eq!(rows.len(), total, "{name}: row count");
        // The sheet says the level in words; the data files keep its name.
        let want: Tally = if *name == "Sites sheet" {
            in_words(&want_levels)
        } else {
            want_levels.clone()
        };
        assert_eq!(tally(rows, "review_level"), want, "{name}: levels");
        assert_eq!(tally(rows, "fix_id"), want_fixes, "{name}: fixes");
        // The sheet names the Fix of a row, not its rule group.
        if *name != "Sites sheet" {
            assert_eq!(tally(rows, "group"), want_groups, "{name}: sub-groups");
        }
    }

    // The tree in json/inspection.json counts the same rows in each sub-group.
    let findings: Value = serde_json::from_slice(&entries["json/inspection.json"]).unwrap();
    let nodes = findings["tree"]["nodes"].as_array().expect("the tree");
    let tree_groups: Tally = nodes
        .iter()
        .filter(|n| n["level"] == "subgroup")
        .map(|n| {
            (
                n["id"].as_str().unwrap().to_string(),
                n["sites"].as_u64().unwrap() as usize,
            )
        })
        .collect();
    assert_eq!(
        tree_groups, want_groups,
        "json/inspection.json tree: sub-groups"
    );

    // The PDF's patterns describe the sites that are not false positives, in the same
    // sub-groups and at the same review levels.
    let not_false_positive: Vec<Value> = [
        json_rows(&entries, "json/inspection.json"),
        json_rows(&entries, "json/dependencies.json"),
    ]
    .concat();
    let pattern_groups: Tally = pdf["sub_group_patterns"]
        .as_array()
        .expect("patterns in the PDF data")
        .iter()
        .map(|p| {
            (
                p["group"].as_str().unwrap().to_string(),
                p["site_count"].as_u64().unwrap() as usize,
            )
        })
        .collect();
    assert_eq!(
        pattern_groups,
        tally(&not_false_positive, "fix_id"),
        "PDF patterns: fixes"
    );
    let mut pattern_levels = Tally::new();
    for p in pdf["sub_group_patterns"].as_array().unwrap() {
        for (level, n) in p["review_levels"].as_object().unwrap() {
            *pattern_levels.entry(level.clone()).or_default() += n.as_u64().unwrap() as usize;
        }
    }
    assert_eq!(
        pattern_levels,
        tally(&not_false_positive, "review_level"),
        "PDF patterns: review levels"
    );

    // The manifest lists every file of the package but itself.
    let manifest: Value = serde_json::from_slice(&entries["manifest.json"]).unwrap();
    let listed: std::collections::BTreeSet<String> = manifest["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["path"].as_str().unwrap().to_string())
        .collect();
    let present: std::collections::BTreeSet<String> = entries
        .keys()
        .filter(|n| *n != "manifest.json")
        .cloned()
        .collect();
    assert_eq!(listed, present, "the manifest lists every file");
}

#[allow(dead_code)]
fn unused(_: &ProductPackage) {}
