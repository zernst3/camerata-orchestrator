//! #490: the package by framework item, end to end through the production assembly and the
//! release gate, on the fixture rule snapshot of #488 (`tests/fixtures/framework_refs/mappings.toml`,
//! test data only). Synthetic rows only.
//!
//! The report has three places of SEC-NO-RAW-SQL-CONCAT-1 (EU AI Act Article 9 and Article 50,
//! NIST AI RMF MEASURE 2.7, all "relates to"), one finder-named row fitted to
//! ARCH-CURSOR-PAGINATION-1 (Article 50, "evidence for"), one row of an unmapped rule and one
//! finder-named row with no fit: three items.

use std::collections::{BTreeMap, HashMap};

use serde_json::Value;

use super::super::archive::{xlsx_sheet_grid, xlsx_sheet_grid_with_notes, xlsx_sheet_names};
use super::super::framework_refs_check::tests as fx;
use super::super::tests::{client_options, rezip, scan_report};
use super::super::*;
use super::{archive_problems, pdf_data_problems};
use crate::framework_items::FrameworkItem;
use crate::onboard::ScanReport;
use crate::report_export::{build_report_json, render_data_json, DispositionWire};
use crate::rule_fit::{FitOutcome, RuleFitBlock};
use crate::xlsx_export::framework_item_builds;
use crate::xlsx_export::vocabulary as v;
use camerata_api_types::package_paths::INSPECTION_JSON;
use camerata_rules::{FRAMEWORK_LIMITS_NOTE, FRAMEWORK_REFERENCES_DISCLAIMER};

/// The check the agreement is recorded under.
const CHECK: &str = "framework reference parity";

const ARTICLE_9_TITLE: &str = "Risk management system";
const ARTICLE_50_TITLE: &str =
    "Transparency obligations for providers and deployers of certain AI systems";
const MEASURE_TITLE: &str = "AI system security and resilience are evaluated and documented";

/// The SQL places, as (path, line).
const SQL_PLACES: [(&str, usize); 3] = [("src/db.rs", 12), ("src/db.rs", 40), ("src/orders.rs", 7)];
const FITTED_PLACE: (&str, usize) = ("src/list.rs", 12);

fn report() -> ScanReport {
    let mut report = scan_report();
    report.findings.extend([
        fx::row(fx::SQL_RULE, SQL_PLACES[1].0, SQL_PLACES[1].1, "medium"),
        fx::row(fx::SQL_RULE, SQL_PLACES[2].0, SQL_PLACES[2].1, "medium"),
        fx::row(fx::UNMAPPED_RULE, "src/config.rs", 5, "medium"),
        fx::row(fx::FITTED_ID, FITTED_PLACE.0, FITTED_PLACE.1, "medium"),
        fx::row(fx::FINDER_NAMED_ID, "src/tenant.rs", 30, "medium"),
    ]);
    report.assign_site_keys();
    let mut block = RuleFitBlock::default();
    block.set(fx::decision(fx::FITTED_ID, FitOutcome::Fit, fx::FIT_TARGET));
    block.set(fx::decision(fx::FINDER_NAMED_ID, FitOutcome::NoFit, ""));
    block.calls = 1;
    block.model = "claude-sonnet-5-5".to_string();
    crate::rule_fit::finish(&mut report, block, None);
    report
}

/// The package before release, with the rows at `ruled_out` ruled out in triage.
async fn package(mapped: bool, ruled_out: &[(&str, usize)]) -> ProductPackage {
    let rules = fx::snapshot(mapped).await;
    let sealed = report().seal();
    let mut dispositions = HashMap::new();
    for (path, line) in ruled_out {
        let row = sealed
            .findings
            .iter()
            .find(|f| f.path == *path && f.line == *line)
            .unwrap_or_else(|| panic!("a row at {path}:{line}"));
        dispositions.insert(
            crate::report_export::finding_key(row),
            DispositionWire {
                state: "FalsePositive".to_string(),
                reason: "the value is a constant".to_string(),
                ..Default::default()
            },
        );
    }
    let reviewed = || crate::report_export::ReviewedReport::unreviewed(&sealed, &dispositions);
    let options = client_options();
    let json = build_report_json(&reviewed(), Some(&rules), &options);
    let data = render_data_json(&json).expect("data.json renders");
    assemble_package(
        &reviewed(),
        Some(&rules),
        &options,
        fx::STEM,
        (json, data, b"%PDF-1.7 stand-in for the gate tests".to_vec()),
    )
    .expect("the package assembles")
}

struct Released {
    entries: BTreeMap<String, Vec<u8>>,
    data_json: String,
}

async fn released(mapped: bool, ruled_out: &[(&str, usize)]) -> Released {
    let package = package(mapped, ruled_out).await;
    let data_json = package.data_json.clone();
    let zip = release(package).unwrap_or_else(|e| panic!("the gate releases the package: {e}"));
    Released {
        entries: read_zip_entries(&zip.bytes).expect("the zip reads"),
        data_json,
    }
}

/// The Row id of the row at `place`.
fn row_id(entries: &BTreeMap<String, Vec<u8>>, (path, line): (&str, usize)) -> String {
    fx::inspection(entries)["findings"]
        .as_array()
        .expect("findings")
        .iter()
        .find(|r| r["path"] == path && r["line"] == line)
        .and_then(|r| r["site_id"].as_str())
        .unwrap_or_else(|| panic!("a row at {path}:{line}"))
        .to_string()
}

/// All problems' Row ids, in its order.
fn all_problems_ids(entries: &BTreeMap<String, Vec<u8>>) -> Vec<String> {
    let grid = xlsx_sheet_grid(fx::workbook(entries), v::ALL_PROBLEMS).expect("All problems");
    let at = grid[0]
        .iter()
        .position(|h| h == v::H_ROW_ID)
        .expect("a Row id column");
    grid.iter()
        .skip(1)
        .filter_map(|r| r.get(at).filter(|id| !id.is_empty()).cloned())
        .collect()
}

/// The Row ids of `places`, in All problems' order.
fn in_package_order(entries: &BTreeMap<String, Vec<u8>>, places: &[(&str, usize)]) -> Vec<String> {
    let ids: Vec<String> = places.iter().map(|p| row_id(entries, *p)).collect();
    all_problems_ids(entries)
        .into_iter()
        .filter(|id| ids.contains(id))
        .collect()
}

fn items_json(entries: &BTreeMap<String, Vec<u8>>) -> Option<Vec<FrameworkItem>> {
    fx::inspection(entries)
        .get("framework_items")
        .map(|v| serde_json::from_value(v.clone()).expect("a list of framework items"))
}

/// The Framework items sheet: its notes and its rows (header first).
fn items_sheet(entries: &BTreeMap<String, Vec<u8>>) -> (Vec<String>, Vec<Vec<String>>) {
    let raw = xlsx_sheet_grid_with_notes(fx::workbook(entries), v::FRAMEWORK_ITEMS)
        .expect("the Framework items sheet");
    let notes: Vec<String> = raw
        .iter()
        .take_while(|r| super::super::archive::is_note_row(r))
        .map(|r| r[0].clone())
        .collect();
    let rows = raw[notes.len()..].to_vec();
    (notes, rows)
}

fn sheet_names(entries: &BTreeMap<String, Vec<u8>>) -> Vec<String> {
    xlsx_sheet_names(fx::workbook(entries)).expect("the sheet names")
}

fn glossary_terms(entries: &BTreeMap<String, Vec<u8>>) -> Vec<String> {
    xlsx_sheet_grid(fx::workbook(entries), v::GLOSSARY)
        .expect("the Glossary")
        .iter()
        .map(|r| r[0].clone())
        .collect()
}

fn readme(entries: &BTreeMap<String, Vec<u8>>) -> String {
    String::from_utf8(entries["README.txt"].clone()).expect("UTF-8")
}

fn data_paragraph(data_json: &str) -> Option<Value> {
    serde_json::from_str::<Value>(data_json)
        .expect("data.json")
        .get("framework_items")
        .cloned()
}

fn eu(n: usize) -> String {
    crate::framework_items::pdf_sentence(n, "EU AI Act")
}

fn nist(n: usize) -> String {
    crate::framework_items::pdf_sentence(n, fx::NIST)
}

// ── Acceptance ──────────────────────────────────────────────────────────────────────────

/// Fixture findings mapped to three items give three rows with the right counts, ids and
/// relation, on the sheet, in `framework_items` and in the PDF's paragraph.
#[tokio::test]
async fn three_mapped_items_give_three_rows_with_their_counts_ids_and_relation_everywhere() {
    let r = released(true, &[]).await;
    let sql = in_package_order(&r.entries, &SQL_PLACES);
    let mut with_fitted = SQL_PLACES.to_vec();
    with_fitted.push(FITTED_PLACE);
    let art_50 = in_package_order(&r.entries, &with_fitted);
    assert_eq!(sql.len(), 3);
    assert_eq!(art_50.len(), 4);

    let want = vec![
        FrameworkItem {
            framework: "eu-ai-act".to_string(),
            reference: "Article 9".to_string(),
            title: ARTICLE_9_TITLE.to_string(),
            relation: "relates to".to_string(),
            finding_ids: sql.clone(),
        },
        FrameworkItem {
            framework: "eu-ai-act".to_string(),
            reference: "Article 50".to_string(),
            title: ARTICLE_50_TITLE.to_string(),
            relation: "evidence for".to_string(),
            finding_ids: art_50.clone(),
        },
        FrameworkItem {
            framework: "nist-ai-rmf".to_string(),
            reference: "MEASURE 2.7".to_string(),
            title: MEASURE_TITLE.to_string(),
            relation: "relates to".to_string(),
            finding_ids: sql.clone(),
        },
    ];
    assert_eq!(items_json(&r.entries), Some(want));

    let (notes, rows) = items_sheet(&r.entries);
    assert_eq!(
        notes,
        [FRAMEWORK_REFERENCES_DISCLAIMER, FRAMEWORK_LIMITS_NOTE]
    );
    // Start here lists the sheet with its purpose and its three rows.
    let start = xlsx_sheet_grid(fx::workbook(&r.entries), v::START_HERE).expect("Start here");
    let listed = start
        .iter()
        .find(|row| row.first().is_some_and(|c| c == v::FRAMEWORK_ITEMS))
        .expect("Start here lists Framework items");
    let purpose = v::SHEETS
        .iter()
        .find(|s| s.name == v::FRAMEWORK_ITEMS)
        .expect("the sheet is in the list")
        .purpose;
    assert_eq!(listed[1..3], [purpose.to_string(), "3".to_string()]);
    // No package has an inventory yet (#463, #465), so no Inventory entries column: the header
    // is the six columns and the link back to Start here that follows them on every sheet.
    assert!(
        !rows[0].iter().any(|c| c.contains("Inventory")),
        "no Inventory entries column without an inventory: {:?}",
        rows[0]
    );
    assert_eq!(rows[0].len(), 7, "{:?}", rows[0]);
    let rows: Vec<Vec<String>> = rows.into_iter().map(|r| r[..6].to_vec()).collect();
    assert_eq!(
        rows,
        vec![
            vec![
                "Framework",
                "Reference",
                "Title",
                "Relation",
                "Problems",
                "Row ids"
            ]
            .into_iter()
            .map(String::from)
            .collect::<Vec<_>>(),
            vec![
                "EU AI Act".to_string(),
                "Article 9".to_string(),
                ARTICLE_9_TITLE.to_string(),
                "relates to".to_string(),
                "3".to_string(),
                sql.join(", "),
            ],
            vec![
                "EU AI Act".to_string(),
                "Article 50".to_string(),
                ARTICLE_50_TITLE.to_string(),
                "evidence for".to_string(),
                "4".to_string(),
                art_50.join(", "),
            ],
            vec![
                fx::NIST.to_string(),
                "MEASURE 2.7".to_string(),
                MEASURE_TITLE.to_string(),
                "relates to".to_string(),
                "3".to_string(),
                sql.join(", "),
            ],
        ]
    );

    // The PDF's paragraph: one sentence per framework, singular for one item, the disclaimer once.
    assert_eq!(
        data_paragraph(&r.data_json),
        Some(serde_json::json!({
            "sentences": [eu(2), nist(1)],
            "disclaimer": FRAMEWORK_REFERENCES_DISCLAIMER,
        }))
    );
    assert_eq!(
        nist(1),
        format!(
            "Findings in this inspection relate to 1 item of the {}.",
            fx::NIST
        )
    );

    // The sheet sits in What we checked, after Rules checked; the Glossary and the README name it.
    let names = sheet_names(&r.entries);
    let at = |name: &str| names.iter().position(|n| n == name).expect(name);
    assert_eq!(
        at(v::FRAMEWORK_ITEMS),
        at(v::RULES_CHECKED) + 1,
        "{names:?}"
    );
    let terms = glossary_terms(&r.entries);
    assert!(terms.iter().any(|t| t == v::FRAMEWORK_ITEMS), "{terms:?}");
    assert!(
        terms.iter().any(|t| t == v::H_FRAMEWORK_REFERENCES),
        "{terms:?}"
    );
    assert!(readme(&r.entries).contains(&crate::framework_refs::readme_paragraph(true)));
}

/// An item mapped as "relates to" by one rule and "evidence for" by another shows "evidence for".
#[tokio::test]
async fn an_item_one_rule_relates_to_and_another_is_evidence_for_shows_evidence_for() {
    let r = released(true, &[]).await;
    let items = items_json(&r.entries).expect("the field");
    let art_50 = items
        .iter()
        .find(|i| i.reference == "Article 50")
        .expect("Article 50");
    assert_eq!(art_50.relation, "evidence for");
    let (_, rows) = items_sheet(&r.entries);
    let row = rows.iter().find(|r| r[1] == "Article 50").expect("its row");
    assert_eq!(row[3], "evidence for");

    // Without the evidence-for rule's problem, the same item relates to.
    let r = released(true, &[FITTED_PLACE]).await;
    let items = items_json(&r.entries).expect("the field");
    let art_50 = items
        .iter()
        .find(|i| i.reference == "Article 50")
        .expect("Article 50");
    assert_eq!(art_50.relation, "relates to");
}

/// A finding ruled out in triage is not counted: its Row id leaves every item, and the counts drop
/// by one on the sheet, in `framework_items`; the paragraph still counts items, not problems.
#[tokio::test]
async fn a_finding_ruled_out_in_triage_is_not_counted() {
    let before = released(true, &[]).await;
    let ruled_out_id = row_id(&before.entries, SQL_PLACES[2]);
    let after = released(true, &[SQL_PLACES[2]]).await;
    let counts = |r: &Released| -> Vec<(String, usize)> {
        items_json(&r.entries)
            .expect("the field")
            .iter()
            .map(|i| (i.reference.clone(), i.finding_ids.len()))
            .collect()
    };
    assert_eq!(
        counts(&before),
        [
            ("Article 9".to_string(), 3),
            ("Article 50".to_string(), 4),
            ("MEASURE 2.7".to_string(), 3)
        ]
    );
    assert_eq!(
        counts(&after),
        [
            ("Article 9".to_string(), 2),
            ("Article 50".to_string(), 3),
            ("MEASURE 2.7".to_string(), 2)
        ]
    );
    assert!(items_json(&after.entries)
        .expect("the field")
        .iter()
        .all(|i| !i.finding_ids.contains(&ruled_out_id)));
    let (_, rows) = items_sheet(&after.entries);
    assert_eq!(rows[1][4], "2");
    assert!(!rows[1][5].contains(&ruled_out_id));
}

/// No mapped findings: no sheet, no paragraph, no field (absent, not empty), no Glossary row and no
/// README sentence. The same when the snapshot maps rules but every finding of them is ruled out.
#[tokio::test]
async fn no_mapped_finding_no_sheet_no_paragraph_no_field() {
    let mut all_mapped = SQL_PLACES.to_vec();
    all_mapped.push(FITTED_PLACE);
    for r in [
        released(false, &[]).await,
        released(true, &all_mapped).await,
    ] {
        assert!(!sheet_names(&r.entries)
            .iter()
            .any(|n| n == v::FRAMEWORK_ITEMS));
        assert!(fx::inspection(&r.entries).get("framework_items").is_none());
        assert_eq!(data_paragraph(&r.data_json), None);
        assert!(!glossary_terms(&r.entries)
            .iter()
            .any(|t| t == v::FRAMEWORK_ITEMS || t == v::H_FRAMEWORK_REFERENCES));
        assert!(!readme(&r.entries).contains(v::FRAMEWORK_ITEMS));
    }
}

/// Never a clean bill: only the three items are listed, every one with at least one problem, and
/// no file of the package says "none found", "no issues" or a zero count for an item.
#[tokio::test]
async fn an_item_with_no_finding_is_absent_everywhere_and_nothing_says_none_found() {
    let r = released(true, &[]).await;
    let items = items_json(&r.entries).expect("the field");
    assert_eq!(items.len(), 3);
    assert!(items.iter().all(|i| !i.finding_ids.is_empty()));
    let (_, rows) = items_sheet(&r.entries);
    assert_eq!(
        rows.len(),
        4,
        "the header and the three items, nothing for Article 10"
    );
    assert!(rows.iter().skip(1).all(|r| r[4] != "0"));

    let mut texts: Vec<(String, String)> = r
        .entries
        .iter()
        .filter(|(name, _)| !name.ends_with(".xlsx") && !name.ends_with(".pdf"))
        .map(|(name, bytes)| (name.clone(), String::from_utf8_lossy(bytes).into_owned()))
        .collect();
    for s in super::super::archive::xlsx_strings(fx::workbook(&r.entries)).expect("strings") {
        texts.push(("workbook".to_string(), s));
    }
    texts.push(("data.json".to_string(), r.data_json.clone()));
    for (name, text) in &texts {
        let lower = text.to_lowercase();
        for phrase in ["none found", "no issues", "relate to 0 items", "0 items of"] {
            assert!(!lower.contains(phrase), "{name} says {phrase:?}");
        }
    }
}

// ── The gate ────────────────────────────────────────────────────────────────────────────

fn problems_of(entries: &BTreeMap<String, Vec<u8>>) -> Vec<String> {
    let parts: BTreeMap<String, Vec<u8>> = entries.clone();
    let report = audit_zip(&rezip(&parts), None);
    report
        .checks
        .iter()
        .filter(|o| o.check.label() == CHECK)
        .flat_map(|o| o.problems.iter())
        .map(|p| format!("{} | {} | {}", p.file, p.location, p.message))
        .collect()
}

/// The worksheet part of `sheet`, edited by `edit`.
fn edit_sheet_xml(
    entries: &mut BTreeMap<String, Vec<u8>>,
    sheet: &str,
    edit: impl FnOnce(String) -> String,
) {
    let name = entries
        .keys()
        .find(|n| n.ends_with(".xlsx"))
        .expect("a workbook")
        .clone();
    let mut archive =
        zip::ZipArchive::new(std::io::Cursor::new(entries[&name].clone())).expect("a zip");
    let mut parts: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for i in 0..archive.len() {
        use std::io::Read as _;
        let mut file = archive.by_index(i).expect("a part");
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).expect("reads");
        parts.insert(file.name().expect("a part name").to_string(), bytes);
    }
    let at = sheet_names(entries)
        .iter()
        .position(|n| n == sheet)
        .expect("the sheet");
    let part = format!("xl/worksheets/sheet{}.xml", at + 1);
    let xml = String::from_utf8(parts[&part].clone()).expect("UTF-8");
    let edited = edit(xml.clone());
    assert_ne!(edited, xml, "anti-vacuity: the edit changed the sheet");
    parts.insert(part, edited.into_bytes());
    entries.insert(name, rezip(&parts));
}

#[tokio::test]
async fn the_released_package_passes_the_check() {
    let r = released(true, &[]).await;
    assert_eq!(problems_of(&r.entries), Vec::<String>::new());
    let data = pdf_data_problems(&r.entries, &r.data_json);
    assert!(data.is_empty(), "{data:?}");
    let r = released(false, &[]).await;
    assert_eq!(problems_of(&r.entries), Vec::<String>::new());
}

/// Tamper: a changed count on the sheet refuses the package, naming the sheet and the item.
#[tokio::test]
async fn a_changed_count_on_the_sheet_is_refused() {
    let mut entries = released(true, &[]).await.entries;
    // Row 4 is Article 9 (two notes, the header, then the items); E is its Problems column.
    edit_sheet_xml(&mut entries, v::FRAMEWORK_ITEMS, |xml| {
        let cell = xml.find("r=\"E4\"").expect("the count cell");
        let open = cell + xml[cell..].find("<v>").expect("its value") + 3;
        let close = open + xml[open..].find("</v>").expect("its end");
        format!("{}9{}", &xml[..open], &xml[close..])
    });
    let problems = problems_of(&entries);
    assert!(
        problems.iter().any(|p| p.contains("Framework items")
            && p.contains("EU AI Act, Article 9")
            && p.contains("counts")),
        "{problems:?}"
    );
}

/// Tamper: a Row id removed from `framework_items` refuses the package, naming the item.
#[tokio::test]
async fn a_finding_id_removed_from_framework_items_is_refused() {
    let mut entries = released(true, &[]).await.entries;
    let mut doc = fx::inspection(&entries);
    let ids = doc["framework_items"][1]["finding_ids"]
        .as_array_mut()
        .expect("Article 50's ids");
    assert!(ids.pop().is_some());
    entries.insert(
        INSPECTION_JSON.to_string(),
        serde_json::to_vec_pretty(&doc).expect("JSON"),
    );
    let problems = problems_of(&entries);
    assert!(
        problems.iter().any(|p| p.starts_with(INSPECTION_JSON)
            && p.contains("EU AI Act, Article 50")
            && p.contains("3 problems and 4 relate to it")),
        "{problems:?}"
    );
}

/// Tamper: an item no problem relates to, added with no problem, is refused: the gate never lets
/// a "none found" entry through.
#[tokio::test]
async fn an_added_item_with_no_problem_is_refused() {
    let mut entries = released(true, &[]).await.entries;
    let mut doc = fx::inspection(&entries);
    doc["framework_items"]
        .as_array_mut()
        .expect("the items")
        .push(serde_json::json!({
            "framework": "eu-ai-act",
            "reference": "Article 10",
            "title": "Data and data governance",
            "relation": "relates to",
            "finding_ids": [],
        }));
    entries.insert(
        INSPECTION_JSON.to_string(),
        serde_json::to_vec_pretty(&doc).expect("JSON"),
    );
    let problems = problems_of(&entries);
    assert!(
        problems.iter().any(|p| p.contains("EU AI Act, Article 10")
            && p.contains("no problem of the package relates to this item")),
        "{problems:?}"
    );
}

/// Tamper: an item whose Row ids, relation or title differ in `framework_items`, its count
/// unchanged, is refused naming what differs.
#[tokio::test]
async fn an_item_with_another_row_id_relation_or_title_in_framework_items_is_refused() {
    let r = released(true, &[]).await;
    let doc = fx::inspection(&r.entries);
    let art_50: Vec<String> = doc["framework_items"][1]["finding_ids"]
        .as_array()
        .expect("Article 50's ids")
        .iter()
        .map(|id| id.as_str().expect("an id").to_string())
        .collect();
    let other = all_problems_ids(&r.entries)
        .into_iter()
        .find(|id| !art_50.contains(id))
        .expect("a problem Article 50 does not relate to");
    let tampers: [(&str, Value, &str); 3] = [
        (
            "finding_ids",
            Value::from(
                art_50[..art_50.len() - 1]
                    .iter()
                    .cloned()
                    .chain([other])
                    .collect::<Vec<_>>(),
            ),
            "its Row ids are",
        ),
        ("relation", Value::from("relates to"), "its relation is"),
        ("title", Value::from("Another title"), "its title is"),
    ];
    for (field, value, says) in tampers {
        let mut doc = doc.clone();
        assert_ne!(doc["framework_items"][1][field], value, "anti-vacuity");
        doc["framework_items"][1][field] = value;
        let mut entries = r.entries.clone();
        entries.insert(
            INSPECTION_JSON.to_string(),
            serde_json::to_vec_pretty(&doc).expect("JSON"),
        );
        let problems = problems_of(&entries);
        assert!(
            problems.iter().any(|p| p.starts_with(INSPECTION_JSON)
                && p.contains("EU AI Act, Article 50")
                && p.contains(says)),
            "{field}: {problems:?}"
        );
    }
}

/// The sheet's row `n` (its `<row>` element), cut out of `xml`.
fn without_row(xml: &str, n: usize) -> String {
    let start = xml
        .find(&format!("<row r=\"{n}\""))
        .unwrap_or_else(|| panic!("row {n}"));
    let end = start + xml[start..].find("</row>").expect("its end") + "</row>".len();
    format!("{}{}", &xml[..start], &xml[end..])
}

/// `xml` without the cell `reference`.
fn without_cell(xml: &str, reference: &str) -> String {
    let start = xml
        .find(&format!("<c r=\"{reference}\""))
        .unwrap_or_else(|| panic!("cell {reference}"));
    let tag_end = start + xml[start..].find('>').expect("its tag");
    let end = if xml[..tag_end].ends_with('/') {
        tag_end + 1
    } else {
        tag_end + xml[tag_end..].find("</c>").expect("its end") + "</c>".len()
    };
    format!("{}{}", &xml[..start], &xml[end..])
}

/// Tamper: a renamed column refuses the package at the sheet's header.
#[tokio::test]
async fn a_renamed_column_on_the_sheet_is_refused() {
    let mut entries = released(true, &[]).await.entries;
    // Row 3 is the header (two notes above it); E is Problems.
    edit_sheet_xml(&mut entries, v::FRAMEWORK_ITEMS, |xml| {
        let at = xml.find("<c r=\"E3\"").expect("the Problems header");
        let cut = without_cell(&xml, "E3");
        format!(
            "{}<c r=\"E3\" t=\"inlineStr\"><is><t>Count</t></is></c>{}",
            &cut[..at],
            &cut[at..]
        )
    });
    let problems = problems_of(&entries);
    assert!(
        problems
            .iter()
            .any(|p| p.contains("Framework items\" | header") && p.contains("\"Count\"")),
        "{problems:?}"
    );
}

/// Tamper: a sheet without its Row ids column is refused at its header (it is read as five
/// columns, not cut short); one without only the link back to Start here keeps its six columns,
/// and that link is not this check's.
#[tokio::test]
async fn the_header_is_held_to_its_six_columns() {
    let released = released(true, &[]).await.entries;
    let mut entries = released.clone();
    edit_sheet_xml(&mut entries, v::FRAMEWORK_ITEMS, |xml| {
        ["F3", "G3", "F4", "F5", "F6"]
            .iter()
            .fold(xml, |xml, cell| without_cell(&xml, cell))
    });
    let problems = problems_of(&entries);
    assert!(
        problems
            .iter()
            .any(|p| p.contains("Framework items\" | header")),
        "{problems:?}"
    );

    let mut entries = released;
    edit_sheet_xml(&mut entries, v::FRAMEWORK_ITEMS, |xml| {
        without_cell(&xml, "G3")
    });
    assert_eq!(problems_of(&entries), Vec::<String>::new());
}

/// Tamper: the last item's row deleted from the sheet is refused, naming the item as missing.
#[tokio::test]
async fn a_row_deleted_from_the_sheet_is_refused_as_a_missing_item() {
    let mut entries = released(true, &[]).await.entries;
    // Rows 4 to 6 are the three items; 6 is NIST AI RMF MEASURE 2.7.
    edit_sheet_xml(&mut entries, v::FRAMEWORK_ITEMS, |xml| without_row(&xml, 6));
    let problems = problems_of(&entries);
    assert!(
        problems.iter().any(|p| p.contains("after the last row")
            && p.contains("MEASURE 2.7")
            && p.contains("the item is missing")),
        "{problems:?}"
    );
}

/// A blank row inside the table is not an item: with the last item moved one row down, the
/// sheet still agrees with the package.
#[tokio::test]
async fn a_blank_row_inside_the_table_is_skipped() {
    let mut entries = released(true, &[]).await.entries;
    edit_sheet_xml(&mut entries, v::FRAMEWORK_ITEMS, |xml| {
        assert!(!xml.contains("<row r=\"7\""), "the table ends at row 6");
        let mut xml = xml.replace("<row r=\"6\"", "<row r=\"7\"");
        for col in ["A", "B", "C", "D", "E", "F", "G"] {
            xml = xml.replace(&format!("r=\"{col}6\""), &format!("r=\"{col}7\""));
        }
        xml
    });
    assert_eq!(problems_of(&entries), Vec::<String>::new());
}

/// Tamper: the PDF's data or its text saying another count is refused; the right text passes.
#[tokio::test]
async fn the_pdf_paragraph_is_held_to_the_items() {
    let r = released(true, &[]).await;
    let tampered = r.data_json.replace(&eu(2), &eu(3));
    assert_ne!(tampered, r.data_json, "anti-vacuity");
    let problems = pdf_data_problems(&r.entries, &tampered);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert_eq!(problems[0].location, "framework_items");

    let good = format!(
        "Summary\n{}\n{}\n{}",
        eu(2),
        nist(1),
        FRAMEWORK_REFERENCES_DISCLAIMER
    );
    let clean = archive_problems(&r.entries, Some(&good), &BTreeMap::new());
    assert!(clean.is_empty(), "{clean:?}");
    for bad in [
        good.replace(&eu(2), &eu(3)),
        good.replace(&nist(1), ""),
        good.replace(FRAMEWORK_REFERENCES_DISCLAIMER, ""),
        format!(
            "{good}\n{}",
            crate::framework_items::pdf_sentence(0, "OWASP Top 10 for LLM Applications")
        ),
    ] {
        let problems = archive_problems(&r.entries, Some(&bad), &BTreeMap::new());
        assert!(
            problems
                .iter()
                .any(|p| p.location == "framework items paragraph"),
            "{bad:?}: {problems:?}"
        );
    }
    // With no item, any such sentence is refused.
    let none = released(false, &[]).await;
    let problems = archive_problems(&none.entries, Some(&eu(1)), &BTreeMap::new());
    assert!(!problems.is_empty());
}

/// The compiled PDF prints the paragraph and the gate reads it back from the PDF's own text.
/// Needs typst (CI installs the pinned version); it never skips.
#[tokio::test]
async fn the_compiled_pdf_prints_the_paragraph_and_the_gate_reads_it_back() {
    camerata_test_env::require_typst(
        "the_compiled_pdf_prints_the_paragraph_and_the_gate_reads_it_back",
    );
    let r = released(true, &[]).await;
    let pdf = compile_without_the_gate(&r.data_json)
        .await
        .expect("the PDF compiles");
    let super::super::text_style::PdfText::Pages(pages) = super::super::text_style::pdf_text(&pdf)
    else {
        panic!("the PDF's text reads");
    };
    let text = pages.join("\n");
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    for sentence in [eu(2), nist(1)] {
        assert!(flat.contains(&sentence), "the PDF says {sentence:?}");
    }
    let clean = archive_problems(&r.entries, Some(&text), &BTreeMap::new());
    assert!(clean.is_empty(), "{clean:?}");
}

/// The wording contract (#487) and the client text rules hold on the new text: the sheet, its
/// Glossary rows, every sentence the paragraph can print and the README paragraph. The released
/// package above passed both checks of the gate as a whole.
#[test]
fn the_new_text_passes_the_wording_contract() {
    let registry = crate::framework_refs::registry().expect("the registry");
    // The workbook's words: no retired word ("finding" is retired for "Problem" there).
    let mut workbook: Vec<String> = vec![
        v::FRAMEWORK_ITEMS.to_string(),
        v::H_FRAMEWORK.to_string(),
        v::H_REFERENCE.to_string(),
        v::H_TITLE.to_string(),
        v::H_RELATION.to_string(),
        v::H_PROBLEMS.to_string(),
        v::H_ROW_IDS.to_string(),
        v::sheet_info(v::FRAMEWORK_ITEMS)
            .expect("the sheet")
            .purpose
            .to_string(),
    ];
    for e in v::FRAMEWORK_GLOSSARY_ENTRIES {
        workbook.extend([e.term, e.meaning, e.where_you_meet_it].map(String::from));
    }
    for text in &workbook {
        assert_eq!(v::banned_synonym_in(text), None, "{text:?}");
    }
    let mut texts = workbook;
    texts.push(crate::framework_refs::readme_paragraph(true));
    for id in registry.ids_in_file_order() {
        let name = crate::framework_items::framework_name(id);
        texts.push(crate::framework_items::pdf_sentence(1, &name));
        texts.push(crate::framework_items::pdf_sentence(4, &name));
    }
    for text in &texts {
        let hits = camerata_rules::framework_claim_hits(text, registry);
        assert!(hits.is_empty(), "{text:?}: {hits:?}");
        assert!(!text.contains('\u{2014}'), "no dash: {text:?}");
    }
}

/// The size the testing standard names, 13 repositories and 8,500 findings under mapped rules:
/// each item's Row ids are far past what a cell holds. The cell is cut and says where the rest
/// is, the gate's framework checks read the same form and pass it, and the items are built once.
#[tokio::test]
async fn a_package_with_thousands_of_problems_per_item_clears_the_framework_checks_built_once() {
    const FINDINGS: usize = 8_500;
    let rules = fx::snapshot(true).await;
    let mut report = scan_report();
    report.repos = (0..13).map(|i| format!("acme/app{i}")).collect();
    report.findings = (0..FINDINGS)
        .map(|i| {
            let mut f = fx::row(fx::SQL_RULE, &format!("src/q{i}.rs"), 7, "medium");
            f.repo = report.repos[i % 13].clone();
            f
        })
        .collect();
    report.assign_site_keys();
    let sealed = report.seal();
    let dispositions = HashMap::new();
    let reviewed = || crate::report_export::ReviewedReport::unreviewed(&sealed, &dispositions);
    let options = client_options();
    framework_item_builds::taken();
    let json = build_report_json(&reviewed(), Some(&rules), &options);
    let data = render_data_json(&json).expect("data.json renders");
    let package = assemble_package(
        &reviewed(),
        Some(&rules),
        &options,
        fx::STEM,
        (json, data, b"%PDF-1.7 stand-in for the gate tests".to_vec()),
    )
    .expect("the package assembles");
    assert_eq!(framework_item_builds::taken(), 1);
    // The checks that read these cells, not the whole gate: in a test build its secret scan
    // alone takes many minutes over this many rows.
    let zip = zip_package(&package, &package.pdf).expect("the package zips");
    let entries = read_zip_entries(&zip).expect("the zip reads");
    for problems in [
        archive_problems(&entries, None, &BTreeMap::new()),
        pdf_data_problems(&entries, &package.data_json),
        super::super::framework_refs_check::archive_problems(&entries),
    ] {
        assert!(problems.is_empty(), "{problems:?}");
    }

    let listed = fx::inspection(&entries)["framework_items"][0]["finding_ids"]
        .as_array()
        .expect("the ids")
        .len();
    assert_eq!(listed, FINDINGS, "the JSON file lists every one");
    let grid = xlsx_sheet_grid(fx::workbook(&entries), v::FRAMEWORK_ITEMS).expect("the sheet");
    let at = grid[0]
        .iter()
        .position(|h| h == v::H_ROW_IDS)
        .expect("a Row ids column");
    let cell = &grid[1][at];
    let shown = cell.matches(", ").count();
    assert!(cell.chars().count() <= 8_000, "{}", cell.chars().count());
    assert!(
        cell.ends_with(&format!(
            " and {} more rows, see {INSPECTION_JSON}",
            crate::report_export::coverage_gaps::group_digits(FINDINGS - shown)
        )),
        "{}",
        &cell[cell.len() - 80..]
    );
}

#[tokio::test]
async fn a_package_whose_rules_map_nothing_builds_no_items() {
    framework_item_builds::taken();
    released(false, &[]).await;
    assert_eq!(framework_item_builds::taken(), 0);
}
