//! #488: the references of one finding, their order, their CSV cell and the registry gate a
//! package runs before it renders any of them.

use super::*;
use camerata_rules::FrameworkRef;
use serde_json::json;

fn mapping(framework: &str, reference: &str, relation: &str) -> FrameworkRef {
    FrameworkRef {
        framework: framework.to_string(),
        reference: reference.to_string(),
        title: format!("{reference} title"),
        url: match framework {
            "eu-ai-act" => "https://eur-lex.europa.eu/eli/reg/2024/1689/oj",
            _ => "https://nvlpubs.nist.gov/nistpubs/ai/NIST.AI.100-1.pdf",
        }
        .to_string(),
        relation: relation.to_string(),
        confirmed: "2026-12-01".to_string(),
    }
}

/// A snapshot of one rule, `RULE-1`, with `mappings`.
fn snapshot(mappings: Vec<FrameworkRef>) -> RuleSet {
    let mut rule = camerata_rules::bare_rule("RULE-1", "universal");
    rule.frameworks = mappings;
    let mut set = RuleSet::default();
    set.push(rule);
    set
}

#[test]
fn the_label_is_the_fixed_text_form() {
    assert_eq!(
        label("EU AI Act", "Article 50", "relates to"),
        "EU AI Act, Article 50 (relates to)"
    );
}

#[test]
fn references_come_from_the_snapshot_in_registry_then_natural_order() {
    let set = snapshot(vec![
        mapping("nist-ai-rmf", "MEASURE 2.7", "relates to"),
        mapping("eu-ai-act", "Article 50", "relates to"),
        mapping("eu-ai-act", "Article 9", "evidence for"),
    ]);
    let refs = references_of("RULE-1", Some(&set));
    assert_eq!(
        labels(&refs),
        [
            "EU AI Act, Article 9 (evidence for)",
            "EU AI Act, Article 50 (relates to)",
            "Artificial Intelligence Risk Management Framework (AI RMF 1.0), MEASURE 2.7 \
             (relates to)",
        ]
    );
    assert_eq!(refs[0].framework, "eu-ai-act");
    assert_eq!(refs[0].framework_name, "EU AI Act");
    assert_eq!(refs[0].title, "Article 9 title");
}

#[test]
fn a_rule_the_snapshot_does_not_hold_or_no_snapshot_has_no_reference() {
    let set = snapshot(vec![mapping("eu-ai-act", "Article 50", "relates to")]);
    assert!(references_of("AI-FINDER-NAMED", Some(&set)).is_empty());
    assert!(references_of("RULE-1", None).is_empty());
    assert!(references_of("RULE-1", Some(&snapshot(Vec::new()))).is_empty());
}

#[test]
fn the_csv_cell_joins_the_labels_and_refuses_what_is_not_a_reference_list() {
    let value = json!([
        {"label": "EU AI Act, Article 9 (relates to)"},
        {"label": "EU AI Act, Article 50 (relates to)"}
    ]);
    assert_eq!(
        csv_cell(&value).as_deref(),
        Some("EU AI Act, Article 9 (relates to); EU AI Act, Article 50 (relates to)")
    );
    assert_eq!(csv_cell(&json!([])).as_deref(), Some(""));
    assert_eq!(csv_cell(&json!([{"title": "no label"}])), None);
    assert_eq!(csv_cell(&json!("text")), None);
}

#[test]
fn a_csv_cell_that_starts_with_a_formula_character_is_escaped() {
    // A label is the registry's name first, and no registry name starts with a formula
    // character; the writer still puts the apostrophe in front of one, like any cell.
    let rows = json!([{
        "site_id": "S1",
        "framework_references": [{"label": "=HYPERLINK(\"x\"), Article 9 (relates to)"}]
    }]);
    let csv = crate::xlsx_export::json_array_to_csv("all-findings", &rows).expect("the CSV writes");
    let mut reader = csv::Reader::from_reader(csv.as_slice());
    let record = reader.records().next().expect("a row").expect("reads");
    assert_eq!(&record[1], "'=HYPERLINK(\"x\"), Article 9 (relates to)");
    // And the gate's parity check reads the escaped cell as the JSON's.
    let problems = crate::release_gate::compare_csv_to_json(
        "all-findings",
        &csv,
        &serde_json::to_vec(&rows).expect("JSON"),
    );
    assert!(problems.is_empty(), "{problems:?}");
}

#[test]
fn a_snapshot_with_no_mapping_needs_no_registry_and_passes() {
    assert!(require_valid_mappings(Some(&snapshot(Vec::new())), (2026, 12, 11)).is_ok());
    assert!(require_valid_mappings(None, (2026, 12, 11)).is_ok());
}

#[test]
fn a_mapping_the_registry_refuses_refuses_the_package_naming_the_rule() {
    let ok = snapshot(vec![mapping("eu-ai-act", "Article 50", "relates to")]);
    assert!(require_valid_mappings(Some(&ok), (2026, 12, 11)).is_ok());
    for bad in [
        mapping("eu-ai-act", "Article 999", "relates to"),
        mapping("not-a-framework", "Article 50", "relates to"),
        mapping("eu-ai-act", "Article 50", "is about"),
        mapping("owasp-llm-2025", "LLM01:2025", "relates to"),
    ] {
        let set = snapshot(vec![bad.clone()]);
        let error = require_valid_mappings(Some(&set), (2026, 12, 11))
            .expect_err("a bad mapping refuses the package")
            .to_string();
        assert!(error.contains("RULE-1"), "{error}");
    }
    // A confirmation dated after the day of the export is refused too.
    let mut future = mapping("eu-ai-act", "Article 50", "relates to");
    future.confirmed = "2027-01-01".to_string();
    assert!(require_valid_mappings(Some(&snapshot(vec![future])), (2026, 12, 11)).is_err());
}
