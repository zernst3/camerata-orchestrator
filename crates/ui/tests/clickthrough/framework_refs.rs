//! #488: framework references on each finding, clicked through in the real app.
//!
//! The clean seed is loaded from a copy of the bundled rule library in which two of its rules carry
//! framework mappings (test data only, the same shape as
//! `crates/server/tests/fixtures/framework_refs/mappings.toml`): SEC-NO-RAW-SQL-CONCAT-1 relates
//! to three items, written out of order, and SEC-NO-UNSAFE-HTML-SINK-1 is evidence for one. The
//! inspection's rule snapshot is that library, so the Export button's package carries the
//! references. Every other rule of the seed has none.

use std::path::Path;

use serde_json::Value;

use super::support::{Seed, Stack};
use super::{export_zip, workbook_sheet_rows};

pub(crate) const SQL_RULE: &str = "SEC-NO-RAW-SQL-CONCAT-1";
pub(crate) const HTML_RULE: &str = "SEC-NO-UNSAFE-HTML-SINK-1";

/// The SQL rule's labels, in the package's order: the registry's order of frameworks (EU AI Act
/// first), then natural order of references (Article 9 before Article 50).
pub(crate) const SQL_LABELS: [&str; 3] = [
    "EU AI Act, Article 9 (relates to)",
    "EU AI Act, Article 50 (relates to)",
    "Artificial Intelligence Risk Management Framework (AI RMF 1.0), MEASURE 2.7 (relates to)",
];
pub(crate) const HTML_LABEL: &str = "EU AI Act, Article 50 (evidence for)";

/// The fixed disclaimer of #487, as the client reads it.
pub(crate) const DISCLAIMER: &str =
    "These references name the published framework items each finding \
                          relates to. They are material for your own review and say nothing \
                          about whether your product or organization follows any framework.";

/// The `[[frameworks]]` block of one mapping, in the rule file's own TOML.
fn mapping(framework: &str, reference: &str, title: &str, url: &str, relation: &str) -> String {
    format!(
        "\n[[frameworks]]\nframework = {framework:?}\nreference = {reference:?}\n\
         title = {title:?}\nurl = {url:?}\nrelation = {relation:?}\nconfirmed = \"2026-12-01\"\n"
    )
}

const EU_URL: &str = "https://eur-lex.europa.eu/eli/reg/2024/1689/oj";
const NIST_URL: &str = "https://nvlpubs.nist.gov/nistpubs/ai/NIST.AI.100-1.pdf";

/// Copy the bundled rule library into `to`, then give the two rules their mappings.
pub fn mapped_rules(to: &Path) {
    fn copy(from: &Path, to: &Path) {
        std::fs::create_dir_all(to).expect("a rule folder");
        for entry in std::fs::read_dir(from).expect("the bundled rule library") {
            let entry = entry.expect("an entry");
            let path = entry.path();
            let target = to.join(entry.file_name());
            if path.is_dir() {
                copy(&path, &target);
            } else {
                std::fs::copy(&path, &target).expect("a rule file copies");
            }
        }
    }
    let bundled = Path::new(env!("CARGO_MANIFEST_DIR")).join("../rules/principles");
    copy(&bundled, to);
    let append = |file: &str, blocks: &[String]| {
        let path = to.join("universal").join(file);
        let mut text = std::fs::read_to_string(&path).expect("the rule file");
        for block in blocks {
            text.push_str(block);
        }
        std::fs::write(&path, text).expect("the rule file writes");
    };
    append(
        "sec-no-raw-sql-concat-1.toml",
        &[
            mapping(
                "nist-ai-rmf",
                "MEASURE 2.7",
                "AI system security and resilience are evaluated and documented",
                NIST_URL,
                "relates to",
            ),
            mapping(
                "eu-ai-act",
                "Article 50",
                "Transparency obligations for providers and deployers of certain AI systems",
                EU_URL,
                "relates to",
            ),
            mapping(
                "eu-ai-act",
                "Article 9",
                "Risk management system",
                EU_URL,
                "relates to",
            ),
        ],
    );
    append(
        "sec-no-unsafe-html-sink-1.toml",
        &[mapping(
            "eu-ai-act",
            "Article 50",
            "Transparency obligations for providers and deployers of certain AI systems",
            EU_URL,
            "evidence for",
        )],
    );
}

/// A text file of the export zip.
pub fn zip_file(zip_bytes: &[u8], name: &str) -> String {
    use std::io::Read;
    let mut outer = zip::ZipArchive::new(std::io::Cursor::new(zip_bytes)).unwrap();
    let mut data = String::new();
    outer
        .by_name(name)
        .unwrap_or_else(|e| panic!("{name} is in the package: {e}"))
        .read_to_string(&mut data)
        .unwrap();
    data
}

/// A JSON file of the export zip.
pub fn zip_json(zip_bytes: &[u8], name: &str) -> Value {
    serde_json::from_str(&zip_file(zip_bytes, name)).unwrap()
}

/// The labels of a finding's `framework_references`.
fn labels_of(finding: &Value) -> Vec<String> {
    finding["framework_references"]
        .as_array()
        .unwrap_or_else(|| panic!("every finding carries the field: {finding}"))
        .iter()
        .map(|r| r["label"].as_str().expect("a label").to_string())
        .collect()
}

/// Press Export on the clean seed with two mapped rules; filter All problems for "Article 50" and
/// find exactly the problems of the two rules; find the same labels in `json/inspection.json`, in
/// order, and nothing on a finding of an unmapped rule.
#[test]
fn the_export_shows_each_findings_framework_references_on_all_problems_and_in_the_json() {
    let stack = Stack::open(Seed::Clean.with_rules(mapped_rules));
    let zip_bytes = export_zip(&stack);

    // json/inspection.json: the note once, and every finding's labels from its own rule.
    let doc = zip_json(&zip_bytes, "json/inspection.json");
    assert!(
        doc["framework_references_note"]
            .as_str()
            .is_some_and(|n| !n.is_empty()),
        "the disclaimer rides with the references: {}",
        doc["framework_references_note"]
    );
    let findings = doc["findings"].as_array().expect("findings");
    let mut seen = [0usize; 3];
    for finding in findings {
        let rule = finding["rule_id"].as_str().unwrap_or_default();
        let labels = labels_of(finding);
        match rule {
            SQL_RULE => {
                assert_eq!(labels, SQL_LABELS, "{finding}");
                seen[0] += 1;
            }
            HTML_RULE => {
                assert_eq!(labels, [HTML_LABEL], "{finding}");
                seen[1] += 1;
            }
            _ => {
                assert!(labels.is_empty(), "an unmapped rule has none: {finding}");
                seen[2] += 1;
            }
        }
    }
    assert!(
        seen.iter().all(|n| *n > 0),
        "the seed holds findings of both mapped rules and of an unmapped one: {seen:?}"
    );

    // All problems: the disclaimer above the header, the column, and a filter for "Article 50"
    // that finds exactly the problems of the two mapped rules.
    let rows = workbook_sheet_rows(&zip_bytes, "All problems");
    let header_at = rows
        .iter()
        .position(|r| r.iter().any(|c| c == "Framework references"))
        .expect("All problems has the Framework references column");
    assert!(header_at > 0, "the disclaimer sits above the header");
    assert!(
        rows[..header_at].iter().flatten().any(|c| c == DISCLAIMER),
        "the disclaimer is above the table: {:?}",
        &rows[..header_at]
    );
    assert_eq!(doc["framework_references_note"], DISCLAIMER);
    let header = &rows[header_at];
    let col = |name: &str| {
        header
            .iter()
            .position(|c| c == name)
            .unwrap_or_else(|| panic!("All problems has {name}: {header:?}"))
    };
    let (refs, rule_ids) = (col("Framework references"), col("Rule ids"));
    let cell = |row: &Vec<String>, at: usize| row.get(at).cloned().unwrap_or_default();
    let problems: Vec<&Vec<String>> = rows[header_at + 1..]
        .iter()
        .filter(|r| !cell(r, rule_ids).is_empty())
        .collect();
    let mapped = |row: &Vec<String>| {
        let ids = cell(row, rule_ids);
        ids.contains(SQL_RULE) || ids.contains(HTML_RULE)
    };
    let article_50: Vec<&&Vec<String>> = problems
        .iter()
        .filter(|r| cell(r, refs).contains("Article 50"))
        .collect();
    assert!(
        !article_50.is_empty(),
        "the filter finds the mapped problems"
    );
    assert_eq!(
        article_50.len(),
        problems.iter().filter(|r| mapped(r)).count(),
        "filtering for Article 50 finds exactly the problems of the two mapped rules"
    );
    for row in &problems {
        let text = cell(row, refs);
        if !mapped(row) {
            assert_eq!(text, "", "an unmapped problem has an empty cell: {row:?}");
        } else if cell(row, rule_ids).contains(SQL_RULE) {
            assert!(
                SQL_LABELS.iter().all(|l| text.contains(l)),
                "the SQL rule's labels: {text}"
            );
        }
    }
}
