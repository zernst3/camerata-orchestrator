//! #762: the framework references a review row carries, and the snapshot view the Queue and the
//! Rule Hub read. Both come from the rule snapshot the composer is handed (the inspection's own),
//! through the one derivation the export uses, so the app shows what the package prints.

use camerata_api_types::review_view::SiteRow;
use camerata_rules::{FrameworkRef, FRAMEWORK_REFERENCES_DISCLAIMER};

use super::test_support::{compose, row, sealed, Stores};
use crate::framework_refs::{app_text_problems, labels, references_of_finding};
use crate::onboard::Finding;
use crate::report_export::apply_overlay;

const MAPPED: &str = "LIB-MAPPED-1";
const UNMAPPED: &str = "LIB-PLAIN-1";
const INVENTED_FITTED: &str = "AI-FITTED-TO-MAPPED";
const INVENTED_ALONE: &str = "AI-NAMED-BY-THE-FINDER";

fn mapping(framework: &str, reference: &str, title: &str, relation: &str) -> FrameworkRef {
    FrameworkRef {
        framework: framework.to_string(),
        reference: reference.to_string(),
        title: title.to_string(),
        url: match framework {
            "eu-ai-act" => "https://eur-lex.europa.eu/eli/reg/2024/1689/oj",
            _ => "https://nvlpubs.nist.gov/nistpubs/ai/NIST.AI.100-1.pdf",
        }
        .to_string(),
        relation: relation.to_string(),
        confirmed: "2026-12-01".to_string(),
    }
}

/// The inspection's rule snapshot: one rule mapped to three items on two frameworks (written out
/// of order, one with a long title), one rule with no mapping.
fn snapshot() -> camerata_rules::RuleSet {
    let mut mapped = camerata_rules::bare_rule(MAPPED, "universal");
    mapped.frameworks = vec![
        mapping(
            "nist-ai-rmf",
            "MEASURE 2.7",
            "AI system security and resilience, as identified in the MAP function, are evaluated \
             and documented, with the measurement approaches and their limits recorded",
            "relates to",
        ),
        mapping(
            "eu-ai-act",
            "Article 50",
            "Transparency obligations for providers and deployers of certain AI systems",
            "relates to",
        ),
        mapping(
            "eu-ai-act",
            "Article 9",
            "Risk management system",
            "evidence for",
        ),
    ];
    let mut set = camerata_rules::RuleSet::default();
    set.push(mapped);
    set.push(camerata_rules::bare_rule(UNMAPPED, "universal"));
    set
}

/// The labels the mapped rule's rows carry, in the order every surface lists them.
const MAPPED_LABELS: [&str; 3] = [
    "EU AI Act, Article 9 (evidence for)",
    "EU AI Act, Article 50 (relates to)",
    "Artificial Intelligence Risk Management Framework (AI RMF 1.0), MEASURE 2.7 (relates to)",
];

fn fitted(mut f: Finding, to: &str) -> Finding {
    f.captures.insert(
        crate::rule_fit::RULE_FIT_CAPTURE.to_string(),
        to.to_string(),
    );
    f
}

fn findings() -> Vec<Finding> {
    vec![
        row(MAPPED, "src/a.rs", 10, "high"),
        row(UNMAPPED, "src/b.rs", 20, "high"),
        fitted(row(INVENTED_FITTED, "src/c.rs", 30, "medium"), MAPPED),
        row(INVENTED_ALONE, "src/d.rs", 40, "medium"),
    ]
}

/// Every row as the review screens read it, by rule id, composed over the snapshot.
fn rows_by_rule(corpus: Option<camerata_rules::RuleSet>) -> Vec<(String, SiteRow, Finding)> {
    let sealed = sealed(findings(), |r| r.run_id = Some("run-762".to_string()));
    let reviewed = apply_overlay(&sealed, &[], &[], &[]);
    let stores = Stores {
        corpus,
        ..Stores::default()
    };
    compose(&reviewed, &stores, |c| {
        reviewed
            .report()
            .as_scan_report()
            .findings
            .iter()
            .map(|f| (f.rule_id.clone(), c.site_row(f), f.clone()))
            .collect()
    })
}

fn labels_of(row: &SiteRow) -> Vec<String> {
    row.framework_references
        .as_ref()
        .map(|v| v.references.iter().map(|r| r.label.clone()).collect())
        .unwrap_or_default()
}

#[test]
fn a_mapped_row_carries_its_rules_references_in_the_export_order_with_the_disclaimer_once() {
    let set = snapshot();
    let rows = rows_by_rule(Some(set.clone()));
    let (_, mapped, finding) = rows.iter().find(|(r, _, _)| r == MAPPED).expect("mapped");
    let view = mapped
        .framework_references
        .as_ref()
        .expect("a mapped row carries its references");
    assert_eq!(labels_of(mapped), MAPPED_LABELS);
    // The labels are the export's own, from the same derivation the workbook cell is built from.
    assert_eq!(
        labels_of(mapped),
        labels(&references_of_finding(finding, Some(&set)))
    );
    assert_eq!(view.note, FRAMEWORK_REFERENCES_DISCLAIMER);
    let first = &view.references[0];
    assert_eq!(
        (
            first.framework.as_str(),
            first.framework_name.as_str(),
            first.reference.as_str(),
            first.title.as_str(),
            first.relation.as_str(),
        ),
        (
            "eu-ai-act",
            "EU AI Act",
            "Article 9",
            "Risk management system",
            "evidence for"
        )
    );
    // A long title travels whole.
    assert!(view.references[2].title.ends_with("their limits recorded"));
}

#[test]
fn an_unmapped_row_has_no_references_and_reads_on_the_wire_exactly_as_before() {
    let rows = rows_by_rule(Some(snapshot()));
    for rule in [UNMAPPED, INVENTED_ALONE] {
        let (_, row, _) = rows.iter().find(|(r, _, _)| r == rule).expect("row");
        assert_eq!(row.framework_references, None, "{rule}");
        let json = serde_json::to_string(row).unwrap();
        assert!(!json.contains("framework_references"), "{rule}: {json}");
    }
}

#[test]
fn a_row_moved_by_rule_fit_carries_its_new_rules_references() {
    let rows = rows_by_rule(Some(snapshot()));
    let (_, row, _) = rows
        .iter()
        .find(|(r, _, _)| r == INVENTED_FITTED)
        .expect("fitted");
    assert_eq!(labels_of(row), MAPPED_LABELS);
}

#[test]
fn with_no_snapshot_no_row_carries_a_reference() {
    for (rule, row, _) in rows_by_rule(None) {
        assert_eq!(row.framework_references, None, "{rule}");
    }
}

#[test]
fn the_snapshot_view_lists_the_mapped_rules_and_the_rows_by_the_rule_they_count_under() {
    let set = snapshot();
    let sealed = sealed(findings(), |r| r.run_id = Some("run-762".to_string()));
    let reviewed = apply_overlay(&sealed, &[], &[], &[]);
    let stores = Stores {
        corpus: Some(set),
        ..Stores::default()
    };
    let (view, keys) = compose(&reviewed, &stores, |c| {
        let keys: Vec<(String, String)> = reviewed
            .report()
            .as_scan_report()
            .findings
            .iter()
            .map(|f| (f.rule_id.clone(), f.site_key.clone()))
            .collect();
        (c.framework_references(), keys)
    });
    let key = |rule: &str| {
        keys.iter()
            .find(|(r, _)| r == rule)
            .map(|(_, k)| k.clone())
            .unwrap()
    };
    assert_eq!(view.run_id, "run-762");
    assert_eq!(view.note, FRAMEWORK_REFERENCES_DISCLAIMER);
    assert_eq!(
        view.rules.keys().collect::<Vec<_>>(),
        [MAPPED],
        "only a mapped rule is listed"
    );
    let rule_labels: Vec<&str> = view.rules[MAPPED]
        .iter()
        .map(|r| r.label.as_str())
        .collect();
    assert_eq!(rule_labels, MAPPED_LABELS);
    assert_eq!(
        view.sites.get(&key(MAPPED)).map(String::as_str),
        Some(MAPPED)
    );
    assert_eq!(
        view.sites.get(&key(INVENTED_FITTED)).map(String::as_str),
        Some(MAPPED),
        "a fitted row counts under its library rule"
    );
    assert!(!view.sites.contains_key(&key(UNMAPPED)));
    assert!(!view.sites.contains_key(&key(INVENTED_ALONE)));
    let block = view.for_site(&key(MAPPED)).expect("the mapped row's block");
    assert_eq!(block.note, FRAMEWORK_REFERENCES_DISCLAIMER);
    assert_eq!(block.references.len(), 3);
    assert_eq!(view.for_site(&key(UNMAPPED)), None);
    assert_eq!(view.for_rule(UNMAPPED), None);
}

#[test]
fn every_line_the_block_shows_passes_the_wording_contract_and_the_client_text_style() {
    let rows = rows_by_rule(Some(snapshot()));
    let (_, mapped, _) = rows.iter().find(|(r, _, _)| r == MAPPED).expect("mapped");
    let view = mapped.framework_references.clone().expect("refs");
    let mut lines = vec!["Framework references".to_string(), view.note.clone()];
    lines.extend(view.references.iter().map(|r| r.label.clone()));
    lines.extend(view.references.iter().map(|r| r.title.clone()));
    for line in &lines {
        assert_eq!(app_text_problems(line), Vec::<String>::new(), "{line:?}");
    }
}

#[test]
fn the_app_text_check_refuses_a_contract_word_a_claim_near_a_framework_and_a_dash() {
    for (text, why) in [
        ("These items are certified.", "certified"),
        ("The product meets the EU AI Act, Article 50.", "meets"),
        ("EU AI Act \u{2014} Article 50", "em dash"),
        ("Article 9 \u{2013} 15", "en dash"),
    ] {
        let problems = app_text_problems(text);
        assert!(!problems.is_empty(), "{text:?} should be refused ({why})");
        assert!(
            problems.iter().any(|p| p.contains(why)),
            "{text:?}: {problems:?} should name {why}"
        );
    }
    // Outside a sentence that names a framework, a claim phrase stays allowed (#487).
    assert!(app_text_problems("The check passes.").is_empty());
}
