//! #479 golden test: every existing rule's citation text in the PDF data, the workbook and the
//! datasets (`json/` and `csv/`) is byte identical before and after framework mappings exist.
//!
//! Epic #386 adds a `[[frameworks]]` table to a rule: which framework item (an EU AI Act article,
//! a NIST AI RMF subcategory and so on) a finding under that rule is evidence for. A mapping is
//! not a source. `[[sources]]` says what grounds the rule, and the citation a client reads is
//! built from the sources alone. This test is written before any mapping code (#479) and stays
//! green through the whole epic: a mapping that leaked into the citation text of any rule would
//! change what the package tells a client about that rule's authority.
//!
//! The inputs are two saved inspections, each exported through every client surface:
//!
//! * `sample_inspection`: the sample inspection of `tests/generate_sample_report.rs`, the one
//!   #285's drift test reads (it holds AI-tier rows that borrow a citation by class, a
//!   dependency advisory and a ruled out row);
//! * `every_rule`: the same inspection with its findings replaced by one finding for each rule
//!   listed in the snapshot, so every rule's citation is pinned, not only the sample's ten.
//!
//! From each surface the test takes every citation it carries: in the PDF data,
//! `json/inspection.json` and the `json/` datasets every value under a key that names a
//! citation; in the workbook the "Standard cited" and "Standard links" columns; in the `csv/`
//! datasets the citation columns. Each one is filed under the rule of the row it sits on.
//! `framework_citations/before.json` holds, for each input and rule, the SHA-256 of that rule's
//! citations and the SHA-256 of the `[[sources]]` they were built from. It was written on the
//! commit before #479, and again on 2026-12-22 for version 1 of the rule library, whose rules have
//! new sources (227 of 473 rules could still be compared); with the library of the day before, the
//! engine still matched the old snapshot, and no mapping is in the new one's citations.
//! On 2026-12-26 it was written once more: the backticks around code in a citation are gone from
//! the plain text files and cells. Without its backticks, every old entry equals the new one.
//!
//! A rule whose `[[sources]]` changed since the snapshot is skipped and named in the output,
//! because a new source is meant to change its citation; mappings never touch sources (that is
//! the point), so a mapping can never use this escape. A rule added to the corpus after the
//! snapshot is not in it and is covered by `a_mapping_on_every_rule_changes_no_byte_of_any_
//! export` instead, which needs no snapshot.
//!
//! To write `before.json` again (only for a change that means to move a citation's text), run
//! this test with `CAMERATA_WRITE_FRAMEWORK_CITATIONS=1`. The test refuses to write when the `CI`
//! variable is set. On a mismatch every changed rule's citations are written to the temp folder,
//! so they can be compared with the same run on the commit before.

use std::collections::{BTreeMap, HashMap};

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use super::model_stages::export_surfaces::export_surfaces_with;
use crate::onboard::{Finding, ScanReport};
use crate::report_export::{DispositionWire, ReportOptions, ReviewedReport};
use crate::xlsx_export::vocabulary as v;

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");

/// The snapshot this test compares against.
fn golden_path() -> String {
    format!("{FIXTURES}/framework_citations/before.json")
}

/// The key a citation that sits on no rule's row is filed under (a document level note).
const DOCUMENT: &str = "_document";

/// One saved inspection: its report and the reviewer's dispositions.
struct Input {
    name: &'static str,
    report: ScanReport,
    dispositions: HashMap<String, DispositionWire>,
}

/// The sample inspection #285's drift test reads.
fn sample_inspection() -> Input {
    let doc: Value = serde_json::from_str(
        &std::fs::read_to_string(format!("{FIXTURES}/count_surfaces/sample_inspection.json"))
            .expect("the sample inspection fixture"),
    )
    .expect("the sample inspection is JSON");
    Input {
        name: "sample_inspection",
        report: serde_json::from_value(doc["report"].clone()).expect("the report reads"),
        dispositions: serde_json::from_value(doc["dispositions"].clone())
            .expect("the dispositions read"),
    }
}

/// The sample inspection with one finding for each of `rule_ids`, and no dispositions.
fn every_rule(rule_ids: &[String]) -> Input {
    let mut report = sample_inspection().report;
    report.findings = rule_ids
        .iter()
        .enumerate()
        .map(|(i, id)| Finding {
            repo: "acme-portal".to_string(),
            path: format!("src/rule_{i:04}.rs"),
            line: 10,
            rule_id: id.clone(),
            severity: "high".to_string(),
            detail: format!("Example finding {i} for the golden citation test."),
            ..Finding::default()
        })
        .collect();
    Input {
        name: "every_rule",
        report,
        dispositions: HashMap::new(),
    }
}

/// Every client surface of `input`'s export: the PDF data, `json/inspection.json` and the
/// workbook (as #584's harness reads them) plus every `json/` and `csv/` dataset.
fn export_all(
    input_report: &ScanReport,
    dispositions: &HashMap<String, DispositionWire>,
    corpus: &camerata_rules::RuleSet,
) -> Value {
    let mut surfaces = export_surfaces_with(input_report, dispositions, Some(corpus));
    let sealed = input_report.clone().seal();
    let reviewed = ReviewedReport::unreviewed(&sealed, dispositions);
    let opts = ReportOptions::default();
    let json_sets = crate::xlsx_export::build_json_exports(&reviewed, Some(corpus), &opts)
        .expect("the json datasets build");
    let csv_sets = crate::xlsx_export::build_csv_exports(&reviewed, Some(corpus), &opts)
        .expect("the csv datasets build");
    let mut datasets = serde_json::Map::new();
    for (path, bytes) in json_sets {
        let value: Value = serde_json::from_slice(&bytes).expect("a json dataset is JSON");
        datasets.insert(path, value);
    }
    let mut csvs = serde_json::Map::new();
    for (path, bytes) in csv_sets {
        csvs.insert(path, csv_rows(&bytes));
    }
    surfaces["datasets"] = Value::Object(datasets);
    surfaces["csv"] = Value::Object(csvs);
    surfaces
}

/// A CSV file as an array of `{header: cell}` rows.
fn csv_rows(bytes: &[u8]) -> Value {
    let mut reader = csv::Reader::from_reader(bytes);
    let headers: Vec<String> = reader
        .headers()
        .expect("a csv header row")
        .iter()
        .map(str::to_string)
        .collect();
    let rows: Vec<Value> = reader
        .records()
        .map(|record| {
            let record = record.expect("a csv row reads");
            let row: serde_json::Map<String, Value> = headers
                .iter()
                .zip(record.iter())
                .map(|(h, c)| (h.clone(), Value::String(c.to_string())))
                .collect();
            Value::Object(row)
        })
        .collect();
    Value::Array(rows)
}

/// Citations filed by rule id: `{rule id: [(where, value)]}`, in document order.
type ByRule = BTreeMap<String, Vec<(String, Value)>>;

/// Every value under a key that names a citation, filed under the rule of the nearest enclosing
/// object that carries a `rule_id`.
fn citations_in_json(value: &Value, at: &str, rule: &str, out: &mut ByRule) {
    match value {
        Value::Array(items) => {
            for (i, item) in items.iter().enumerate() {
                citations_in_json(item, &format!("{at}/{i}"), rule, out);
            }
        }
        Value::Object(map) => {
            let rule = map
                .get("rule_id")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .unwrap_or(rule);
            for (key, item) in map {
                let here = format!("{at}/{key}");
                if key.contains("citation") {
                    out.entry(rule.to_string())
                        .or_default()
                        .push((here, item.clone()));
                } else {
                    citations_in_json(item, &here, rule, out);
                }
            }
        }
        _ => {}
    }
}

/// The "Standard cited" and "Standard links" cells of every workbook table, filed under the rule
/// ids of their row (the "Rule id" or "Rule ids" column of the same table; the document key when
/// it has none). The Glossary sheet names the columns, it cites nothing, so it is not read.
fn citations_in_workbook(sheets: &Value, out: &mut ByRule) {
    for sheet in sheets.as_array().expect("sheets") {
        let name = sheet["name"].as_str().unwrap_or_default();
        if name == v::GLOSSARY {
            continue;
        }
        let mut cited: Vec<String> = Vec::new();
        let mut rule_col: Option<String> = None;
        for (r, row) in sheet["rows"].as_array().expect("rows").iter().enumerate() {
            let cells: Vec<(String, String)> = row
                .as_array()
                .expect("cells")
                .iter()
                .map(|c| {
                    (
                        c[0].as_str().unwrap_or_default().to_string(),
                        c[1].as_str().unwrap_or_default().to_string(),
                    )
                })
                .collect();
            let is_header = cells
                .iter()
                .any(|(_, t)| t == v::H_STANDARD_CITED || t == v::H_CITATION_LINKS);
            if is_header {
                cited = cells
                    .iter()
                    .filter(|(_, t)| t == v::H_STANDARD_CITED || t == v::H_CITATION_LINKS)
                    .map(|(c, _)| c.clone())
                    .collect();
                rule_col = cells
                    .iter()
                    .find(|(_, t)| t == v::H_RULE_ID || t == v::H_RULE_IDS)
                    .map(|(c, _)| c.clone());
                continue;
            }
            if cited.is_empty() {
                continue;
            }
            let rule = rule_col
                .as_ref()
                .and_then(|col| cells.iter().find(|(c, _)| c == col))
                .map(|(_, t)| t.clone())
                .unwrap_or_else(|| DOCUMENT.to_string());
            for (col, text) in cells.iter().filter(|(c, _)| cited.contains(c)) {
                out.entry(rule.clone())
                    .or_default()
                    .push((format!("workbook/{name}/{r}/{col}"), json!(text)));
            }
        }
    }
}

/// Every citation `surfaces` carries, filed by rule.
fn citations_of(surfaces: &Value) -> ByRule {
    let mut out = ByRule::new();
    for surface in ["pdf", "inspection", "datasets", "csv"] {
        citations_in_json(&surfaces[surface], surface, DOCUMENT, &mut out);
    }
    citations_in_workbook(&surfaces["workbook"], &mut out);
    out
}

fn sha256(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The SHA-256 of the `[[sources]]` a row under `key` takes its citation from: for each rule id
/// in `key` (a workbook row of a merged Fix lists several, comma separated), the rule's own (or
/// the rule an external tool's id is grounded in) and, for an AI-tier row that borrows a citation
/// by class, the grounding rule's. Empty for the document key.
fn sources_digest(key: &str, findings: &[Finding], corpus: &camerata_rules::RuleSet) -> String {
    if key == DOCUMENT {
        return String::new();
    }
    let mut sources: Vec<&camerata_rules::RuleSource> = Vec::new();
    for rule_id in key.split(',').map(str::trim) {
        sources.extend(rule_sources(rule_id, findings, corpus));
    }
    sha256(&serde_json::to_string(&sources).expect("sources serialize"))
}

/// The sources one rule id's citation is built from (see [`sources_digest`]).
fn rule_sources<'c>(
    rule_id: &str,
    findings: &[Finding],
    corpus: &'c camerata_rules::RuleSet,
) -> Vec<&'c camerata_rules::RuleSource> {
    let mut sources: Vec<&camerata_rules::RuleSource> = Vec::new();
    if let Some(rule) = super::corpus_rule_for(rule_id, Some(corpus)) {
        sources.extend(rule.sources.iter());
    }
    for f in findings
        .iter()
        .filter(|f| f.rule_id == rule_id && super::is_ai_tier(f))
    {
        if let Some(class) =
            super::classify_ai_finding(&f.rule_id, f.category.as_deref(), &f.detail)
        {
            if let Some(rule) = corpus.get_by_id(class.grounding_rule_id()) {
                sources.extend(rule.sources.iter());
            }
        }
    }
    sources
}

/// The snapshot of one input: `{rule id: {sources, citations, entries}}`.
fn snapshot(input: &Input, corpus: &camerata_rules::RuleSet) -> (Value, ByRule) {
    let surfaces = export_all(&input.report, &input.dispositions, corpus);
    let by_rule = citations_of(&surfaces);
    let mut snap = serde_json::Map::new();
    for (rule, entries) in &by_rule {
        snap.insert(
            rule.clone(),
            json!({
                "sources": sources_digest(rule, &input.report.findings, corpus),
                "citations": sha256(&serde_json::to_string(entries).expect("serializes")),
                "entries": entries.len(),
            }),
        );
    }
    (Value::Object(snap), by_rule)
}

async fn corpus() -> camerata_rules::RuleSet {
    let (corpus, errors) =
        camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    assert!(errors.is_empty(), "the corpus loads cleanly: {errors:?}");
    corpus
}

#[tokio::test]
async fn every_rule_cites_its_sources_in_every_surface_exactly_as_before_479() {
    let corpus = corpus().await;
    let golden = golden_path();
    if std::env::var_os("CAMERATA_WRITE_FRAMEWORK_CITATIONS").is_some() {
        refuse_to_write_in_ci(std::env::var_os("CI").is_some());
        let rule_ids: Vec<String> = corpus.iter().map(|r| r.id.0.clone()).collect();
        let mut now = serde_json::Map::new();
        now.insert("rule_ids".to_string(), json!(rule_ids));
        for input in [sample_inspection(), every_rule(&rule_ids)] {
            now.insert(input.name.to_string(), snapshot(&input, &corpus).0);
        }
        std::fs::create_dir_all(format!("{FIXTURES}/framework_citations"))
            .expect("the fixture folder");
        std::fs::write(
            &golden,
            serde_json::to_string_pretty(&Value::Object(now)).expect("serializes") + "\n",
        )
        .expect("before.json is written");
        return;
    }
    let before: Value =
        serde_json::from_str(&std::fs::read_to_string(&golden).expect("before.json"))
            .expect("before.json is JSON");
    let listed: Vec<&str> = before["rule_ids"]
        .as_array()
        .expect("the snapshot lists its rules")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    let rule_ids: Vec<String> = listed
        .iter()
        .filter(|id| corpus.get_by_id(id).is_some())
        .map(|id| id.to_string())
        .collect();

    let mut drifted = Vec::new();
    let mut skipped = Vec::new();
    let mut compared = 0usize;
    for input in [sample_inspection(), every_rule(&rule_ids)] {
        let (now, by_rule) = snapshot(&input, &corpus);
        let was = before[input.name]
            .as_object()
            .expect("the input is in the snapshot");
        // Anti-vacuity: the export carries citations, and the snapshot covers most rules.
        assert!(
            now.as_object().map_or(0, |o| o.len()) > 1,
            "{}: the export carries citations",
            input.name
        );
        for (rule, then) in was {
            let Some(is) = now.get(rule) else {
                let gone = rule
                    .split(',')
                    .map(str::trim)
                    .any(|id| listed.contains(&id) && corpus.get_by_id(id).is_none());
                if gone {
                    skipped.push(format!("{}: {rule} is no longer in the corpus", input.name));
                    continue;
                }
                drifted.push(format!(
                    "{}: {rule} carried {} citations and now carries none",
                    input.name, then["entries"]
                ));
                continue;
            };
            if then["sources"] != is["sources"] {
                skipped.push(format!(
                    "{}: {rule} has new [[sources]], so a new citation is expected",
                    input.name
                ));
                continue;
            }
            compared += 1;
            if then["citations"] != is["citations"] {
                let path = std::env::temp_dir().join(format!(
                    "framework-citations-{}-{}.json",
                    input.name,
                    rule.replace('/', "_")
                ));
                let _ = std::fs::write(
                    &path,
                    serde_json::to_string_pretty(&by_rule[rule]).unwrap_or_default(),
                );
                drifted.push(format!(
                    "{}: the citations of {rule} changed ({} entries now, {} before); every \
                     entry is in {}",
                    input.name,
                    is["entries"],
                    then["entries"],
                    path.display()
                ));
            }
        }
        for rule in now.as_object().expect("an object").keys() {
            if !was.contains_key(rule) && listed.contains(&rule.as_str()) {
                drifted.push(format!(
                    "{}: {rule} now carries citations it did not carry before",
                    input.name
                ));
            }
        }
    }
    if !skipped.is_empty() {
        eprintln!("skipped:\n{}", skipped.join("\n"));
    }
    assert!(
        compared * 10 >= rule_ids.len() * 9,
        "the snapshot still covers nine in ten rules ({compared} compared of {} listed)",
        rule_ids.len()
    );
    assert!(drifted.is_empty(), "{}", drifted.join("\n"));
}

/// Writing the golden is for a person at a desk: in CI it would turn the test into one that
/// passes on anything.
fn refuse_to_write_in_ci(ci: bool) {
    assert!(
        !ci,
        "CAMERATA_WRITE_FRAMEWORK_CITATIONS rewrites before.json and is refused when CI is set; \
         run it locally and say in the PR which citations moved and why"
    );
}

#[test]
#[should_panic(expected = "is refused when CI is set")]
fn writing_the_citation_golden_is_refused_in_ci() {
    refuse_to_write_in_ci(true);
}

#[test]
fn writing_the_citation_golden_is_allowed_outside_ci() {
    refuse_to_write_in_ci(false);
}

/// `corpus` with one `[[frameworks]]` mapping on every rule (#479).
fn with_a_mapping_on_every_rule(corpus: &camerata_rules::RuleSet) -> camerata_rules::RuleSet {
    let mut mapped = camerata_rules::RuleSet::default();
    for rule in corpus.iter() {
        let mut rule = rule.clone();
        rule.frameworks.push(camerata_rules::FrameworkRef {
            framework: "eu-ai-act".to_string(),
            reference: "Article 15(1)".to_string(),
            title: "Accuracy, robustness and cybersecurity".to_string(),
            url: "https://eur-lex.europa.eu/eli/reg/2024/1689/oj".to_string(),
            relation: "evidence for".to_string(),
            confirmed: "2026-12-01".to_string(),
        });
        mapped.push(rule);
    }
    mapped
}

/// The first place `a` and `b` differ, as a path with both values.
fn first_difference(a: &Value, b: &Value, at: &str) -> Option<String> {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for key in x.keys().chain(y.keys()) {
                let here = format!("{at}/{key}");
                match (x.get(key), y.get(key)) {
                    (Some(p), Some(q)) => {
                        if let Some(d) = first_difference(p, q, &here) {
                            return Some(d);
                        }
                    }
                    (p, q) => return Some(format!("{here}: {p:?} then {q:?}")),
                }
            }
            None
        }
        (Value::Array(x), Value::Array(y)) => {
            if x.len() != y.len() {
                return Some(format!("{at}: {} items then {}", x.len(), y.len()));
            }
            x.iter()
                .zip(y)
                .enumerate()
                .find_map(|(i, (p, q))| first_difference(p, q, &format!("{at}/{i}")))
        }
        _ => (a != b).then(|| format!("{at}: {a} then {b}")),
    }
}

/// The label the mapping of [`with_a_mapping_on_every_rule`] renders as (#488).
const MAPPING_LABEL: &str = "EU AI Act, Article 15(1) (evidence for)";

/// `surfaces` with what #488 adds for a mapping taken out, and how many of the label it held:
/// each row's `framework_references` and the `framework_references_note` in the JSON and the
/// datasets, the column of that name in the CSV, and in the workbook the Framework references
/// column (the columns to its right move back one letter) and the disclaimer row above All
/// problems.
fn without_framework_references(surfaces: &Value) -> (Value, usize) {
    fn strip_json(value: &mut Value, labels: &mut usize) {
        match value {
            Value::Object(map) => {
                map.remove("framework_references_note");
                // #490: the package by framework item (inspection.json and the PDF's data).
                map.remove("framework_items");
                if let Some(refs) = map.remove("framework_references") {
                    *labels += refs.to_string().matches(MAPPING_LABEL).count();
                }
                map.values_mut().for_each(|v| strip_json(v, labels));
            }
            Value::Array(items) => items.iter_mut().for_each(|v| strip_json(v, labels)),
            _ => {}
        }
    }
    fn letters_to_index(letters: &str) -> usize {
        letters
            .chars()
            .fold(0, |n, c| n * 26 + (c as usize - 'A' as usize + 1))
    }
    fn index_to_letters(mut n: usize) -> String {
        let mut out = Vec::new();
        while n > 0 {
            let rem = (n - 1) % 26;
            out.push((b'A' + rem as u8) as char);
            n = (n - 1) / 26;
        }
        out.iter().rev().collect()
    }
    let mut out = surfaces.clone();
    let mut labels = 0;
    for key in ["pdf", "inspection", "datasets", "csv"] {
        if let Some(v) = out.get_mut(key) {
            strip_json(v, &mut labels);
        }
    }
    if let Some(Value::Array(sheets)) = out.get_mut("workbook") {
        use crate::xlsx_export::vocabulary as v;
        // #490: the Framework items sheet, its line on Start here and the framework rows of the
        // Glossary (taken out first: one of them is the term "Framework references").
        sheets.retain(|sheet| sheet["name"] != v::FRAMEWORK_ITEMS);
        let terms: Vec<&str> = v::FRAMEWORK_GLOSSARY_ENTRIES
            .iter()
            .map(|e| e.term)
            .collect();
        for sheet in sheets.iter_mut() {
            let name = sheet["name"].as_str().unwrap_or("").to_string();
            let Some(Value::Array(rows)) = sheet.get_mut("rows") else {
                continue;
            };
            if name == v::GLOSSARY {
                rows.retain(|row| {
                    row.as_array()
                        .and_then(|cells| cells.first())
                        .is_none_or(|cell| !terms.iter().any(|t| cell[1] == *t))
                });
            }
            if name == v::START_HERE {
                rows.retain(|row| {
                    row.as_array()
                        .is_none_or(|cells| !cells.iter().any(|c| c[1] == v::FRAMEWORK_ITEMS))
                });
                for row in rows.iter_mut() {
                    let Value::Array(cells) = row else { continue };
                    if cells.first().is_none_or(|c| c[1] != v::GLOSSARY) {
                        continue;
                    }
                    for cell in cells.iter_mut() {
                        let count = cell[1].as_str().and_then(|t| t.parse::<i64>().ok());
                        if let (Some(n), true) = (count, cell[0] == "C") {
                            cell[1] = Value::from((n - terms.len() as i64).to_string());
                        }
                    }
                }
            }
            // The disclaimer row above the header.
            rows.retain(|row| {
                row.as_array().is_none_or(|cells| {
                    !(cells.len() == 1
                        && cells[0][1] == camerata_rules::FRAMEWORK_REFERENCES_DISCLAIMER)
                })
            });
            let column = rows.iter().find_map(|row| {
                row.as_array()?.iter().find_map(|cell| {
                    (cell[1] == crate::xlsx_export::vocabulary::H_FRAMEWORK_REFERENCES)
                        .then(|| letters_to_index(cell[0].as_str().unwrap_or("")))
                })
            });
            let Some(column) = column else { continue };
            for row in rows.iter_mut() {
                let Value::Array(cells) = row else { continue };
                cells.retain(|cell| {
                    let here = letters_to_index(cell[0].as_str().unwrap_or(""));
                    if here == column {
                        labels += cell[1]
                            .as_str()
                            .unwrap_or("")
                            .matches(MAPPING_LABEL)
                            .count();
                    }
                    here != column
                });
                for cell in cells.iter_mut() {
                    let here = letters_to_index(cell[0].as_str().unwrap_or(""));
                    if here > column {
                        cell[0] = Value::from(index_to_letters(here - 1));
                    }
                }
            }
        }
    }
    (out, labels)
}

/// #479, narrowed by #488: a mapping changes no byte of any client surface, for any rule, except
/// the framework references #488 renders from it. Stronger than the snapshot above (every byte of
/// the PDF data, `json/inspection.json`, the workbook and every `json/` and `csv/` dataset, not
/// only the citations) and needs no snapshot, so it covers a rule added after the snapshot was
/// written. The references are taken out of the export with the mapping before the comparison,
/// and the test first holds that they are there, so it cannot pass by rendering nothing.
#[tokio::test]
async fn a_mapping_on_every_rule_changes_no_byte_of_any_export() {
    let corpus = corpus().await;
    let mapped = with_a_mapping_on_every_rule(&corpus);
    assert!(mapped.len() == corpus.len() && mapped.iter().all(|r| r.frameworks.len() == 1));
    let ids: Vec<String> = corpus.iter().map(|r| r.id.0.clone()).collect();
    // A mapping is rule content, so the rule library's digest (printed on the cover as the
    // version of the rules used) moves with it, as it does for any revision. That one value is
    // read back under the digest of the corpus before the mapping; every other byte must match.
    let (digest, mapped_digest) = (
        camerata_rules::corpus_version(&corpus),
        camerata_rules::corpus_version(&mapped),
    );
    assert_ne!(
        digest, mapped_digest,
        "a mapping is part of the rule library's digest"
    );
    for input in [sample_inspection(), every_rule(&ids)] {
        let before = export_all(&input.report, &input.dispositions, &corpus);
        let after = export_all(&input.report, &input.dispositions, &mapped);
        assert!(
            before.get("pdf").is_some_and(|p| p.is_object()),
            "{}: the export has a PDF surface",
            input.name
        );
        let after_text = serde_json::to_string(&after).expect("serializes");
        assert!(
            after_text.contains(&mapped_digest),
            "{}: the export prints the rule library's digest",
            input.name
        );
        let after: Value =
            serde_json::from_str(&after_text.replace(&mapped_digest, &digest)).expect("still JSON");
        // #488: the references are there (in the JSON, the datasets, the CSV and the workbook),
        // and they are all the mapping changed.
        let (after, labels) = without_framework_references(&after);
        assert!(
            labels > 0,
            "{}: the export shows the mapping's framework references",
            input.name
        );
        let (_, before_labels) = without_framework_references(&before);
        assert_eq!(
            before_labels, 0,
            "{}: no reference without a mapping",
            input.name
        );
        if let Some(diff) = first_difference(&before, &after, input.name) {
            panic!("a framework mapping changed an export: {diff}");
        }
    }
}

/// #479: the citation resolver and `RuleSource` never name the mapping field, so a citation can
/// only ever be built from a rule's sources.
#[test]
fn the_citation_resolver_and_rule_source_never_read_frameworks() {
    let resolver = include_str!("citations_fixes.rs");
    assert!(
        !resolver.contains("frameworks") && !resolver.contains("FrameworkRef"),
        "report_export/citations_fixes.rs reads a framework mapping"
    );
    let rules = include_str!("../../../rules/src/lib.rs");
    let start = rules
        .find("pub struct RuleSource {")
        .expect("RuleSource is defined in the rules crate");
    let body = &rules[start..start + rules[start..].find("\n}\n").expect("its end")];
    assert!(
        !body.contains("frameworks") && !body.contains("FrameworkRef"),
        "RuleSource carries a framework mapping: {body}"
    );
}
