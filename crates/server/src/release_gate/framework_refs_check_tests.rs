//! #488: framework references on each finding, end to end through the production assembly and
//! the release gate, on a fixture rule snapshot (`tests/fixtures/framework_refs/mappings.toml`):
//! two rules of the bundled corpus given mappings on two frameworks. Synthetic rows only.

use std::collections::{BTreeMap, HashMap};

use serde_json::Value;

use super::super::archive::{xlsx_sheet_grid, xlsx_sheet_grid_with_notes};
use super::super::tests::{client_options, rezip, scan_report};
use super::super::*;
use super::archive_problems;
use crate::onboard::{Finding, ScanReport};
use crate::report_export::{build_report_json, render_data_json, ReportOptions};
use crate::rule_fit::{FitBy, FitOutcome, RuleFitBlock, RuleFitDecision};
use crate::xlsx_export::vocabulary as v;
use camerata_api_types::package_paths::{ALL_FINDINGS_CSV, ALL_FINDINGS_JSON, INSPECTION_JSON};
use camerata_rules::{FrameworkRef, RuleSet, FRAMEWORK_REFERENCES_DISCLAIMER};

pub(in crate::release_gate) const STEM: &str = "acme-inspection";

pub(in crate::release_gate) const SQL_RULE: &str = "SEC-NO-RAW-SQL-CONCAT-1";
pub(in crate::release_gate) const FIT_TARGET: &str = "ARCH-CURSOR-PAGINATION-1";
pub(in crate::release_gate) const UNMAPPED_RULE: &str = "SEC-NO-HARDCODED-SECRETS-1";
pub(in crate::release_gate) const FITTED_ID: &str = "AI-PAGINATION-ABSENT";
pub(in crate::release_gate) const FINDER_NAMED_ID: &str = "AI-TENANT-LEAK";

pub(in crate::release_gate) const NIST: &str =
    "Artificial Intelligence Risk Management Framework (AI RMF 1.0)";

/// The SQL rule's labels, in the order every surface lists them: the EU AI Act before NIST (the
/// registry's order), Article 9 before Article 50 (natural order). The fixture writes them in
/// another order.
fn sql_labels() -> Vec<String> {
    vec![
        "EU AI Act, Article 9 (relates to)".to_string(),
        "EU AI Act, Article 50 (relates to)".to_string(),
        format!("{NIST}, MEASURE 2.7 (relates to)"),
    ]
}

fn fit_labels() -> Vec<String> {
    vec!["EU AI Act, Article 50 (evidence for)".to_string()]
}

#[derive(serde::Deserialize)]
struct Fixture {
    rule: Vec<FixtureRule>,
}

#[derive(serde::Deserialize)]
struct FixtureRule {
    id: String,
    frameworks: Vec<FrameworkRef>,
}

/// The bundled corpus, read once.
async fn bundled() -> &'static RuleSet {
    static CORPUS: tokio::sync::OnceCell<RuleSet> = tokio::sync::OnceCell::const_new();
    CORPUS
        .get_or_init(|| async {
            let (corpus, errors) =
                camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
            assert!(errors.is_empty(), "the corpus loads cleanly: {errors:?}");
            corpus
        })
        .await
}

/// The fixture snapshot: the rules the fixture names plus the unmapped rule, each as the corpus
/// has it, with the fixture's mappings when `mapped`.
pub(in crate::release_gate) async fn snapshot(mapped: bool) -> RuleSet {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/framework_refs/mappings.toml"
    ))
    .expect("the fixture reads");
    let fixture: Fixture = toml::from_str(&text).expect("the fixture parses");
    let corpus = bundled().await;
    let mut set = RuleSet::default();
    for id in [SQL_RULE, FIT_TARGET, UNMAPPED_RULE] {
        let mut rule = corpus
            .get_by_id(id)
            .expect("the rule is in the corpus")
            .clone();
        assert!(
            rule.frameworks.is_empty(),
            "{id} carries no mapping of its own"
        );
        if mapped {
            if let Some(f) = fixture.rule.iter().find(|r| r.id == id) {
                rule.frameworks = f.frameworks.clone();
            }
        }
        set.push(rule);
    }
    set
}

pub(in crate::release_gate) fn row(
    rule_id: &str,
    path: &str,
    line: usize,
    severity: &str,
) -> Finding {
    Finding {
        repo: "acme/portal".to_string(),
        path: path.to_string(),
        line,
        rule_id: rule_id.to_string(),
        severity: severity.to_string(),
        snippet: format!("call_at_{line}()"),
        detail: format!(
            "The handler at line {line} needs a change{}It is reachable from the public handler.",
            crate::ai_audit::HEADLINE_SEP
        ),
        kind: Some(camerata_api_types::audit::FindingKind::Defect),
        ..Finding::default()
    }
}

pub(in crate::release_gate) fn decision(
    id: &str,
    outcome: FitOutcome,
    rule: &str,
) -> RuleFitDecision {
    RuleFitDecision {
        invented_id: id.to_string(),
        outcome,
        rule_id: rule.to_string(),
        proposed: String::new(),
        reason: "the judge's reason".to_string(),
        by: FitBy::Model,
        model: "claude-sonnet-5-5".to_string(),
        effort: "medium".to_string(),
    }
}

/// The SQL row of the clean report, a row of an unmapped rule, a finder-named row fitted to the
/// pagination rule and a finder-named row with no fit.
fn report() -> ScanReport {
    let mut report = scan_report();
    report.findings.extend([
        row(UNMAPPED_RULE, "src/config.rs", 5, "medium"),
        row(FITTED_ID, "src/list.rs", 12, "medium"),
        row(FINDER_NAMED_ID, "src/tenant.rs", 30, "medium"),
    ]);
    report.assign_site_keys();
    let mut block = RuleFitBlock::default();
    block.set(decision(FITTED_ID, FitOutcome::Fit, FIT_TARGET));
    block.set(decision(FINDER_NAMED_ID, FitOutcome::NoFit, ""));
    block.calls = 1;
    block.model = "claude-sonnet-5-5".to_string();
    crate::rule_fit::finish(&mut report, block, None);
    report
}

fn package_of(report: ScanReport, rules: &RuleSet, options: &ReportOptions) -> ProductPackage {
    try_package_of(report, rules, options).expect("the package assembles")
}

fn try_package_of(
    report: ScanReport,
    rules: &RuleSet,
    options: &ReportOptions,
) -> anyhow::Result<ProductPackage> {
    let sealed = report.seal();
    let reviewed = || crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new());
    let json = build_report_json(&reviewed(), Some(rules), options);
    let data = render_data_json(&json).expect("data.json renders");
    assemble_package(
        &reviewed(),
        Some(rules),
        options,
        STEM,
        (json, data, b"%PDF-1.7 stand-in for the gate tests".to_vec()),
    )
}

/// The released package's members.
async fn released(mapped: bool) -> BTreeMap<String, Vec<u8>> {
    let rules = snapshot(mapped).await;
    let package = package_of(report(), &rules, &client_options());
    let zip = release(package).unwrap_or_else(|e| panic!("the gate releases the package: {e}"));
    read_zip_entries(&zip.bytes).expect("the zip reads")
}

pub(in crate::release_gate) fn workbook(entries: &BTreeMap<String, Vec<u8>>) -> &[u8] {
    entries
        .iter()
        .find(|(name, _)| name.ends_with(".xlsx"))
        .map(|(_, bytes)| bytes.as_slice())
        .expect("the package has a workbook")
}

pub(in crate::release_gate) fn inspection(entries: &BTreeMap<String, Vec<u8>>) -> Value {
    serde_json::from_slice(&entries[INSPECTION_JSON]).expect("inspection.json is JSON")
}

fn finding<'a>(doc: &'a Value, rule_id: &str) -> &'a Value {
    doc["findings"]
        .as_array()
        .expect("findings")
        .iter()
        .find(|r| r["rule_id"] == rule_id)
        .unwrap_or_else(|| panic!("a finding of {rule_id}"))
}

fn labels(row: &Value) -> Vec<String> {
    row["framework_references"]
        .as_array()
        .unwrap_or_else(|| panic!("the row carries framework_references: {row}"))
        .iter()
        .map(|r| r["label"].as_str().expect("a label").to_string())
        .collect()
}

/// The CSV as `{site_id: {column: cell}}` plus its header.
fn csv_rows(bytes: &[u8]) -> (Vec<String>, BTreeMap<String, BTreeMap<String, String>>) {
    let mut reader = csv::Reader::from_reader(bytes);
    let headers: Vec<String> = reader
        .headers()
        .expect("a header")
        .iter()
        .map(String::from)
        .collect();
    let mut out = BTreeMap::new();
    for record in reader.records() {
        let record = record.expect("a row");
        let row: BTreeMap<String, String> = headers
            .iter()
            .cloned()
            .zip(record.iter().map(String::from))
            .collect();
        out.insert(row["site_id"].clone(), row);
    }
    (headers, out)
}

/// A sheet's rows as `{id: {header: cell}}`, keyed by the `id_header` column.
fn sheet_rows(
    xlsx: &[u8],
    sheet: &str,
    id_header: &str,
) -> (Vec<String>, BTreeMap<String, BTreeMap<String, String>>) {
    let grid = xlsx_sheet_grid(xlsx, sheet).expect("the sheet reads");
    let header = grid[0].clone();
    let id_at = header
        .iter()
        .position(|h| h == id_header)
        .expect("an id column");
    let mut out = BTreeMap::new();
    for row in grid.iter().skip(1) {
        let id = row.get(id_at).cloned().unwrap_or_default();
        if id.is_empty() {
            continue;
        }
        let cells: BTreeMap<String, String> = header
            .iter()
            .cloned()
            .zip(row.iter().cloned())
            .filter(|(h, _)| !h.is_empty())
            .collect();
        out.insert(id, cells);
    }
    (header, out)
}

// ── Acceptance ──────────────────────────────────────────────────────────────────────────

#[tokio::test]
async fn mapped_findings_carry_the_same_references_in_json_csv_and_workbook_in_order() {
    let entries = released(true).await;
    let doc = inspection(&entries);
    let sql = finding(&doc, SQL_RULE);
    assert_eq!(labels(sql), sql_labels());
    // Every field of an entry, from the registry and the snapshot's mapping.
    let first = &sql["framework_references"][0];
    assert_eq!(first["framework"], "eu-ai-act");
    assert_eq!(first["framework_name"], "EU AI Act");
    assert_eq!(first["reference"], "Article 9");
    assert_eq!(first["title"], "Risk management system");
    assert_eq!(
        first["url"],
        "https://eur-lex.europa.eu/eli/reg/2024/1689/oj"
    );
    assert_eq!(first["relation"], "relates to");
    assert_eq!(first["label"], "EU AI Act, Article 9 (relates to)");
    let sql_id = sql["site_id"].as_str().expect("a Row id").to_string();

    // json/all-findings.json: the same rows.
    let all: Value = serde_json::from_slice(&entries[ALL_FINDINGS_JSON]).expect("JSON");
    let all_sql = all
        .as_array()
        .expect("rows")
        .iter()
        .find(|r| r["site_id"] == sql_id.as_str())
        .expect("the SQL row");
    assert_eq!(labels(all_sql), sql_labels());

    // csv/all-findings.csv: the labels joined with "; ".
    let (_, csv) = csv_rows(&entries[ALL_FINDINGS_CSV]);
    assert_eq!(
        csv[&sql_id]["framework_references"],
        sql_labels().join("; ")
    );

    // The workbook: one label per line on All problems and on the row's Fix.
    let xlsx = workbook(&entries);
    let (header, problems) = sheet_rows(xlsx, v::ALL_PROBLEMS, v::H_ROW_ID);
    let cited = header
        .iter()
        .position(|h| h == v::H_STANDARD_CITED)
        .expect("Standard cited");
    assert_eq!(
        header.get(cited + 1).map(String::as_str),
        Some(v::H_FRAMEWORK_REFERENCES),
        "the column sits after Standard cited"
    );
    assert_eq!(
        problems[&sql_id][v::H_FRAMEWORK_REFERENCES],
        sql_labels().join("\n")
    );
    let fix_id = problems[&sql_id][v::H_FIX_ID].clone();
    let (_, plan) = sheet_rows(xlsx, v::FIX_PLAN, v::H_FIX_ID);
    assert_eq!(
        plan[&fix_id][v::H_FRAMEWORK_REFERENCES],
        sql_labels().join("\n")
    );

    // The smoke test: filtering for Article 50 finds exactly the fixture's two findings.
    let article_50: Vec<&String> = problems
        .iter()
        .filter(|(_, cells)| cells[v::H_FRAMEWORK_REFERENCES].contains("Article 50"))
        .map(|(id, _)| id)
        .collect();
    assert_eq!(article_50.len(), 2, "{article_50:?}");

    // And the gate's own parity check finds nothing.
    let problems = archive_problems(&entries);
    assert!(problems.is_empty(), "{problems:#?}");
}

#[tokio::test]
async fn the_disclaimer_is_above_all_problems_and_in_the_json_once_each() {
    let entries = released(true).await;
    let doc = inspection(&entries);
    assert_eq!(
        doc["framework_references_note"],
        FRAMEWORK_REFERENCES_DISCLAIMER
    );
    let raw = xlsx_sheet_grid_with_notes(workbook(&entries), v::ALL_PROBLEMS).expect("reads");
    assert_eq!(raw[0][0], FRAMEWORK_REFERENCES_DISCLAIMER);
    assert!(raw[0].iter().skip(1).all(String::is_empty));
    assert_eq!(
        raw[1][0],
        v::H_FIX_ORDER,
        "the header is right under the note"
    );
    // Once each: no other sheet and no other cell of the JSON repeats it.
    let text = String::from_utf8_lossy(&entries[INSPECTION_JSON]);
    assert_eq!(text.matches(FRAMEWORK_REFERENCES_DISCLAIMER).count(), 1);
    let plan = xlsx_sheet_grid_with_notes(workbook(&entries), v::FIX_PLAN).expect("reads");
    assert!(plan
        .iter()
        .flatten()
        .all(|c| c != FRAMEWORK_REFERENCES_DISCLAIMER));
    // The README says where the references are, and the README of a package with none does not.
    let readme = String::from_utf8_lossy(&entries[camerata_api_types::package_paths::README_TXT])
        .to_string();
    assert!(
        readme.contains(&crate::framework_refs::readme_paragraph(true)),
        "{readme}"
    );
    let base = released(false).await;
    let base_readme =
        String::from_utf8_lossy(&base[camerata_api_types::package_paths::README_TXT]).to_string();
    assert!(
        !base_readme.contains(v::H_FRAMEWORK_REFERENCES),
        "{base_readme}"
    );
    assert_eq!(
        readme.replace(&crate::framework_refs::readme_paragraph(true), ""),
        base_readme,
        "the paragraph is all the README adds"
    );
}

#[tokio::test]
async fn the_links_into_all_problems_land_on_their_rows_below_the_note() {
    let entries = released(true).await;
    let xlsx = workbook(&entries);
    let raw = xlsx_sheet_grid_with_notes(xlsx, v::ALL_PROBLEMS).expect("reads");
    let fix_at = raw[1]
        .iter()
        .position(|h| h == v::H_FIX_ID)
        .expect("Fix id");
    let plan = xlsx_sheet_grid(xlsx, v::FIX_PLAN).expect("reads");
    let plan_fix_at = plan[0]
        .iter()
        .position(|h| h == v::H_FIX_ID)
        .expect("Fix id");
    let links = sheet_links(xlsx, v::FIX_PLAN);
    let into_problems: Vec<&(usize, String, usize)> = links
        .iter()
        .filter(|(_, sheet, _)| sheet == v::ALL_PROBLEMS)
        .collect();
    assert!(
        !into_problems.is_empty(),
        "anti-vacuity: Fix plan links to All problems"
    );
    for (from_row, _, to_row) in into_problems {
        let fix = &plan[*from_row - 1][plan_fix_at];
        let landed = &raw[*to_row - 1];
        assert!(
            landed[fix_at].split(", ").any(|id| id == fix),
            "the link of Fix {fix} lands on row {to_row}, which is {landed:?}"
        );
    }
}

/// `(zero-based-row + 1 of the cell, target sheet, 1-based target row)` of every link on `sheet`.
fn sheet_links(xlsx: &[u8], sheet: &str) -> Vec<(usize, String, usize)> {
    use std::io::Read as _;
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(xlsx)).expect("a zip");
    let mut workbook = String::new();
    archive
        .by_name("xl/workbook.xml")
        .expect("workbook")
        .read_to_string(&mut workbook)
        .expect("text");
    let index = workbook
        .split("<sheet name=\"")
        .skip(1)
        .position(|c| c.starts_with(&format!("{sheet}\"")))
        .expect("the sheet");
    let mut xml = String::new();
    archive
        .by_name(&format!("xl/worksheets/sheet{}.xml", index + 1))
        .expect("the sheet part")
        .read_to_string(&mut xml)
        .expect("text");
    let mut out = Vec::new();
    for chunk in xml.split("<hyperlink ").skip(1) {
        let attr = |name: &str| -> Option<String> {
            let key = format!("{name}=\"");
            let at = chunk.find(&key)? + key.len();
            Some(chunk[at..at + chunk[at..].find('"')?].to_string())
        };
        let (Some(cell), Some(location)) = (attr("ref"), attr("location")) else {
            continue;
        };
        let (name, at) = location.rsplit_once('!').expect("a sheet and a cell");
        let name = name.trim_matches('\'').replace("''", "'");
        let to: usize = at
            .trim_start_matches(|c: char| c.is_ascii_alphabetic())
            .parse()
            .expect("a row");
        let from: usize = cell
            .trim_start_matches(|c: char| c.is_ascii_alphabetic())
            .parse()
            .expect("a row");
        out.push((from, name, to));
    }
    out
}

#[tokio::test]
async fn an_unmapped_finding_has_an_empty_list_and_an_empty_cell_and_every_other_value_is_as_before(
) {
    let mapped = released(true).await;
    let base = released(false).await;
    let (doc, base_doc) = (inspection(&mapped), inspection(&base));
    let secret = finding(&doc, UNMAPPED_RULE);
    assert_eq!(secret["framework_references"], serde_json::json!([]));
    let secret_id = secret["site_id"].as_str().expect("a Row id").to_string();

    // json/inspection.json: every row is the base row plus the field, and the document is the
    // base document plus the note.
    let strip = |doc: &Value| -> Value {
        let mut doc = doc.clone();
        doc.as_object_mut()
            .expect("an object")
            .remove("framework_references_note");
        // #490: the package by framework item rides with the references.
        doc.as_object_mut()
            .expect("an object")
            .remove("framework_items");
        for row in doc["findings"].as_array_mut().expect("findings") {
            row.as_object_mut()
                .expect("a row")
                .remove("framework_references");
        }
        doc
    };
    // The rule library digest covers the mappings, so it is the one other value that moves.
    let mut stripped = strip(&doc);
    stripped["provenance"]["corpus_version"] = base_doc["provenance"]["corpus_version"].clone();
    assert_ne!(
        doc["provenance"]["corpus_version"], base_doc["provenance"]["corpus_version"],
        "the mapped snapshot is a different rule library"
    );
    assert_eq!(stripped, base_doc);

    // The CSV: an empty cell for the unmapped row; every other column of every row as before.
    let (headers, csv) = csv_rows(&mapped[ALL_FINDINGS_CSV]);
    let (base_headers, base_csv) = csv_rows(&base[ALL_FINDINGS_CSV]);
    assert_eq!(csv[&secret_id]["framework_references"], "");
    let without: Vec<&String> = headers
        .iter()
        .filter(|h| *h != "framework_references")
        .collect();
    assert_eq!(without, base_headers.iter().collect::<Vec<_>>());
    for (id, row) in &csv {
        let mut row = row.clone();
        row.remove("framework_references");
        assert_eq!(&row, &base_csv[id], "row {id}");
    }

    // The workbook: an empty cell, and every other column of All problems and Fix plan as before.
    let (xlsx, base_xlsx) = (workbook(&mapped), workbook(&base));
    for (sheet, id) in [(v::ALL_PROBLEMS, v::H_ROW_ID), (v::FIX_PLAN, v::H_FIX_ID)] {
        let (header, rows) = sheet_rows(xlsx, sheet, id);
        let (base_header, base_rows) = sheet_rows(base_xlsx, sheet, id);
        let without: Vec<&String> = header
            .iter()
            .filter(|h| *h != v::H_FRAMEWORK_REFERENCES)
            .collect();
        assert_eq!(without, base_header.iter().collect::<Vec<_>>(), "{sheet}");
        assert_eq!(rows.len(), base_rows.len(), "{sheet}");
        for (key, cells) in &rows {
            let mut cells = cells.clone();
            cells.remove(v::H_FRAMEWORK_REFERENCES);
            assert_eq!(&cells, &base_rows[key], "{sheet} row {key}");
        }
    }
    let (_, problems) = sheet_rows(xlsx, v::ALL_PROBLEMS, v::H_ROW_ID);
    assert_eq!(problems[&secret_id][v::H_FRAMEWORK_REFERENCES], "");
}

#[tokio::test]
async fn a_fitted_finding_carries_its_new_rules_references_and_a_finder_named_one_none() {
    let entries = released(true).await;
    let doc = inspection(&entries);
    let fitted = finding(&doc, FITTED_ID);
    assert_eq!(
        fitted["fitted_rule_id"], FIT_TARGET,
        "the fixture fitted the row"
    );
    assert_eq!(labels(fitted), fit_labels());
    let finder_named = finding(&doc, FINDER_NAMED_ID);
    assert_eq!(finder_named["framework_references"], serde_json::json!([]));
}

#[tokio::test]
async fn a_snapshot_with_no_mapping_exports_no_field_no_column_no_note_and_no_error() {
    let entries = released(false).await;
    for (name, bytes) in &entries {
        let text = String::from_utf8_lossy(bytes);
        assert!(
            !text.contains("framework_references"),
            "{name} names the field"
        );
        assert!(
            !text.contains(FRAMEWORK_REFERENCES_DISCLAIMER),
            "{name} carries the note"
        );
    }
    let xlsx = workbook(&entries);
    for sheet in [v::ALL_PROBLEMS, v::FIX_PLAN] {
        let raw = xlsx_sheet_grid_with_notes(xlsx, sheet).expect("reads");
        assert!(
            raw.iter().flatten().all(|c| c != v::H_FRAMEWORK_REFERENCES),
            "{sheet} has the column"
        );
        assert_eq!(
            raw[0][0],
            xlsx_sheet_grid(xlsx, sheet).expect("reads")[0][0]
        );
    }
    assert!(archive_problems(&entries).is_empty());
}

#[tokio::test]
async fn a_package_whose_snapshot_holds_a_mapping_the_registry_refuses_is_not_made() {
    let mut rules = snapshot(true).await;
    let mut bad = rules.get_by_id(SQL_RULE).expect("the rule").clone();
    bad.frameworks[0].reference = "Article 999".to_string();
    let mut broken = RuleSet::default();
    for rule in rules.iter() {
        broken.push(if rule.id.0 == SQL_RULE {
            bad.clone()
        } else {
            rule.clone()
        });
    }
    rules = broken;
    let error = match try_package_of(report(), &rules, &client_options()) {
        Ok(_) => panic!("a package was made from a mapping the registry refuses"),
        Err(e) => e.to_string(),
    };
    assert!(
        error.contains(SQL_RULE) && error.contains("Article 999"),
        "{error}"
    );
}

// ── Tampering ───────────────────────────────────────────────────────────────────────────

/// The problems of the parity check, after `edit` changed the released package.
async fn tampered(edit: impl FnOnce(&mut BTreeMap<String, Vec<u8>>)) -> Vec<Problem> {
    let mut entries = released(true).await;
    edit(&mut entries);
    // Through the whole gate, so the check is wired: its problems are under its own name.
    let report = audit_zip(&rezip(&entries), None);
    report
        .problems()
        .filter(|(check, _)| *check == CheckId::FrameworkReferenceParity)
        .map(|(_, p)| p.clone())
        .collect()
}

fn sql_id(entries: &BTreeMap<String, Vec<u8>>) -> String {
    finding(&inspection(entries), SQL_RULE)["site_id"]
        .as_str()
        .expect("a Row id")
        .to_string()
}

#[tokio::test]
async fn a_label_removed_from_the_csv_is_refused_naming_the_finding_and_the_file() {
    let problems = tampered(|entries| {
        let id = sql_id(entries);
        let text = String::from_utf8(entries[ALL_FINDINGS_CSV].clone()).expect("UTF-8");
        let full = sql_labels().join("; ");
        let shorter = sql_labels()[..2].join("; ");
        assert!(
            text.contains(&full),
            "anti-vacuity: the CSV holds the labels"
        );
        entries.insert(
            ALL_FINDINGS_CSV.to_string(),
            text.replacen(&full, &shorter, 1).into_bytes(),
        );
        assert!(!id.is_empty());
    })
    .await;
    assert!(
        problems
            .iter()
            .any(|p| p.file == ALL_FINDINGS_CSV && p.location.contains("Row id")),
        "{problems:#?}"
    );
}

#[tokio::test]
async fn a_changed_label_in_the_json_is_refused_naming_the_finding() {
    let problems = tampered(|entries| {
        let mut doc = inspection(entries);
        let rows = doc["findings"].as_array_mut().expect("findings");
        let sql = rows
            .iter_mut()
            .find(|r| r["rule_id"] == SQL_RULE)
            .expect("the SQL row");
        sql["framework_references"][1]["label"] = Value::from("EU AI Act, Article 51 (relates to)");
        entries.insert(
            INSPECTION_JSON.to_string(),
            serde_json::to_vec_pretty(&doc).expect("JSON"),
        );
    })
    .await;
    assert!(
        problems
            .iter()
            .any(|p| p.file == INSPECTION_JSON && p.location.contains("Row id")),
        "{problems:#?}"
    );
}

#[tokio::test]
async fn a_dropped_reference_in_all_findings_json_is_refused() {
    let problems = tampered(|entries| {
        let mut rows: Value = serde_json::from_slice(&entries[ALL_FINDINGS_JSON]).expect("JSON");
        let sql = rows
            .as_array_mut()
            .expect("rows")
            .iter_mut()
            .find(|r| r["rule_id"] == SQL_RULE)
            .expect("the SQL row");
        sql["framework_references"]
            .as_array_mut()
            .expect("a list")
            .pop();
        entries.insert(
            ALL_FINDINGS_JSON.to_string(),
            serde_json::to_vec_pretty(&rows).expect("JSON"),
        );
    })
    .await;
    assert!(
        problems.iter().any(|p| p.file == ALL_FINDINGS_JSON),
        "{problems:#?}"
    );
}

/// Rewrite one shared string of the workbook.
pub(in crate::release_gate) fn edit_shared_string(
    entries: &mut BTreeMap<String, Vec<u8>>,
    from: &str,
    to: &str,
) {
    let name = entries
        .keys()
        .find(|n| n.ends_with(".xlsx"))
        .expect("a workbook")
        .clone();
    let xlsx = entries[&name].clone();
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(xlsx)).expect("a zip");
    let mut parts: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for i in 0..archive.len() {
        use std::io::Read as _;
        let mut file = archive.by_index(i).expect("a part");
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).expect("reads");
        parts.insert(file.name().expect("a part name").to_string(), bytes);
    }
    let strings = String::from_utf8(parts["xl/sharedStrings.xml"].clone()).expect("UTF-8");
    assert!(
        strings.contains(from),
        "anti-vacuity: the workbook holds {from:?}"
    );
    parts.insert(
        "xl/sharedStrings.xml".to_string(),
        strings.replacen(from, to, 1).into_bytes(),
    );
    entries.insert(name, rezip(&parts));
}

#[tokio::test]
async fn a_changed_cell_on_all_problems_is_refused_naming_the_row() {
    let problems = tampered(|entries| {
        let cell = sql_labels().join("\n");
        let changed = sql_labels()[1..].join("\n");
        edit_shared_string(entries, &xml_text(&cell), &xml_text(&changed));
    })
    .await;
    assert!(
        problems.iter().any(
            |p| p.file.contains(v::ALL_PROBLEMS) && p.location.contains("Row id")
                || p.file.contains(v::FIX_PLAN) && p.location.contains("Fix id")
        ),
        "{problems:#?}"
    );
}

#[tokio::test]
async fn a_removed_disclaimer_is_refused() {
    let problems = tampered(|entries| {
        let mut doc = inspection(entries);
        doc.as_object_mut()
            .expect("an object")
            .remove("framework_references_note");
        entries.insert(
            INSPECTION_JSON.to_string(),
            serde_json::to_vec_pretty(&doc).expect("JSON"),
        );
    })
    .await;
    assert!(
        problems
            .iter()
            .any(|p| p.file == INSPECTION_JSON && p.location == "framework_references_note"),
        "{problems:#?}"
    );
}

#[tokio::test]
async fn a_changed_disclaimer_is_refused() {
    let problems = tampered(|entries| {
        let mut doc = inspection(entries);
        doc["framework_references_note"] = Value::String(
            "These references name the published framework items each finding relates to."
                .to_string(),
        );
        entries.insert(
            INSPECTION_JSON.to_string(),
            serde_json::to_vec_pretty(&doc).expect("JSON"),
        );
    })
    .await;
    assert!(
        problems.iter().any(|p| p.file == INSPECTION_JSON
            && p.location == "framework_references_note"
            && p.message.contains("is not the fixed sentence")),
        "{problems:#?}"
    );
}

/// Every finding carries the field with nothing in it, and the note is gone: the package shows
/// the field without a reference, which is refused as such (not as a missing disclaimer).
#[tokio::test]
async fn findings_that_all_carry_an_empty_list_are_refused() {
    let problems = tampered(|entries| {
        let mut doc = inspection(entries);
        for row in doc["findings"].as_array_mut().expect("findings") {
            row["framework_references"] = Value::Array(Vec::new());
        }
        doc.as_object_mut()
            .expect("an object")
            .remove("framework_references_note");
        entries.insert(
            INSPECTION_JSON.to_string(),
            serde_json::to_vec_pretty(&doc).expect("JSON"),
        );
    })
    .await;
    assert!(
        problems.iter().any(|p| p.file == INSPECTION_JSON
            && p.message
                .contains("every finding carries an empty framework_references")),
        "{problems:#?}"
    );
    assert!(
        !problems
            .iter()
            .any(|p| p.location == "framework_references_note"),
        "no reference, so no disclaimer is asked for: {problems:#?}"
    );
}

/// A JSON value is read as its text: a number or a boolean as written, anything else as nothing.
#[test]
fn a_json_value_is_read_as_its_text() {
    let row = serde_json::json!({ "s": "F-1", "n": 12, "b": true, "z": null, "a": [1] });
    assert_eq!(super::text(&row, "s"), "F-1");
    assert_eq!(super::text(&row, "n"), "12");
    assert_eq!(super::text(&row, "b"), "true");
    assert_eq!(super::text(&row, "z"), "");
    assert_eq!(super::text(&row, "a"), "");
    assert_eq!(super::text(&row, "missing"), "");
}

/// How the workbook writes `text` in its shared strings.
fn xml_text(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[tokio::test]
async fn the_new_text_passes_the_wording_contract_and_the_client_text_rules() {
    // The package released above passed every client text check: the wording contract (#487),
    // the text style, the client name. The fixed sentence and every label on their own as well.
    let entries = released(true).await;
    let registry = crate::framework_refs::registry().expect("the registry reads");
    let doc = inspection(&entries);
    let mut texts: Vec<String> = vec![FRAMEWORK_REFERENCES_DISCLAIMER.to_string()];
    for row in doc["findings"].as_array().expect("findings") {
        texts.extend(labels(row));
    }
    assert!(texts.len() > 1, "anti-vacuity");
    for text in &texts {
        let hits = camerata_rules::framework_claim_hits(text, registry);
        assert!(hits.is_empty(), "{text:?}: {hits:?}");
        assert!(
            !text.contains('\u{2014}') && !text.contains('\u{2013}'),
            "{text:?}"
        );
    }
}
