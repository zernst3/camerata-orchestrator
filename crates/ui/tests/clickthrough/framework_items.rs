//! #490: the Framework items view, clicked through in the real app.
//!
//! The clean seed is loaded from the rule library of the #488 click-through, in which
//! SEC-NO-RAW-SQL-CONCAT-1 relates to EU AI Act Article 9, Article 50 and NIST AI RMF MEASURE 2.7,
//! and SEC-NO-UNSAFE-HTML-SINK-1 is evidence for Article 50 (test data only). The Export button's
//! package lists each item once with the problems that relate to it; a reviewer then rules one of
//! the SQL rule's problems out in the tree, and the next export counts one problem fewer for each
//! of the three items.

use serde_json::Value;

use super::framework_refs::{mapped_rules, zip_json, DISCLAIMER, HTML_RULE, SQL_RULE};
use super::support::{Seed, Stack};
use super::{export_zip, open_site, pdf_text, workbook_sheet_rows, Model};

/// The limits note of #487, as the client reads it.
const LIMITS_NOTE: &str = "An inspection of code shows part of the picture. Many framework items \
                           depend on documents, processes and decisions that a code inspection \
                           does not see.";

const EU: &str = "EU AI Act";
const NIST: &str = "Artificial Intelligence Risk Management Framework (AI RMF 1.0)";

/// One row of the Framework items sheet: framework, reference, relation, the problem count and
/// the Row ids.
#[derive(Debug, Clone, PartialEq)]
struct Item {
    framework: String,
    reference: String,
    relation: String,
    problems: usize,
    row_ids: Vec<String>,
}

/// The Row ids of All problems whose Rule ids name one of `rules`.
fn problems_of(zip_bytes: &[u8], rules: &[&str]) -> Vec<String> {
    let rows = workbook_sheet_rows(zip_bytes, "All problems");
    let header_at = rows
        .iter()
        .position(|r| r.iter().any(|c| c == "Rule ids"))
        .expect("the All problems header");
    let col = |name: &str| {
        rows[header_at]
            .iter()
            .position(|c| c == name)
            .unwrap_or_else(|| panic!("All problems has {name}"))
    };
    let (row_id, rule_ids) = (col("Row id"), col("Rule ids"));
    rows[header_at + 1..]
        .iter()
        .filter(|r| {
            let ids = r.get(rule_ids).cloned().unwrap_or_default();
            rules.iter().any(|rule| ids.contains(rule))
        })
        .map(|r| r[row_id].clone())
        .collect()
}

/// The Framework items sheet: its two notes above the header, then its rows.
fn framework_items_sheet(zip_bytes: &[u8]) -> Vec<Item> {
    let rows = workbook_sheet_rows(zip_bytes, "Framework items");
    let header_at = rows
        .iter()
        .position(|r| r.first().is_some_and(|c| c == "Framework"))
        .expect("the Framework items header");
    assert_eq!(
        &rows[header_at][..6],
        [
            "Framework",
            "Reference",
            "Title",
            "Relation",
            "Problems",
            "Row ids"
        ],
        "the sheet's columns"
    );
    let notes: Vec<&String> = rows[..header_at]
        .iter()
        .flatten()
        .filter(|c| !c.is_empty())
        .collect();
    assert_eq!(
        notes,
        [DISCLAIMER, LIMITS_NOTE],
        "the disclaimer and the limits note sit above the header"
    );
    rows[header_at + 1..]
        .iter()
        .filter(|r| r.first().is_some_and(|c| !c.is_empty()))
        .map(|r| Item {
            framework: r[0].clone(),
            reference: r[1].clone(),
            relation: r[3].clone(),
            problems: r[4].parse().expect("a count of problems"),
            row_ids: r[5].split(", ").map(str::to_string).collect(),
        })
        .collect()
}

/// The `framework_items` list of `json/inspection.json`, in the sheet's shape.
fn json_items(zip_bytes: &[u8]) -> Vec<Item> {
    let doc = zip_json(zip_bytes, "json/inspection.json");
    let name = |id: &str| match id {
        "eu-ai-act" => EU.to_string(),
        "nist-ai-rmf" => NIST.to_string(),
        other => panic!("an unexpected framework {other}"),
    };
    doc["framework_items"]
        .as_array()
        .expect("json/inspection.json lists the framework items")
        .iter()
        .map(|item: &Value| {
            let ids: Vec<String> = item["finding_ids"]
                .as_array()
                .expect("finding ids")
                .iter()
                .map(|id| id.as_str().expect("an id").to_string())
                .collect();
            Item {
                framework: name(item["framework"].as_str().expect("a framework")),
                reference: item["reference"].as_str().expect("a reference").to_string(),
                relation: item["relation"].as_str().expect("a relation").to_string(),
                problems: ids.len(),
                row_ids: ids,
            }
        })
        .collect()
}

/// What the sheet should hold, worked out from All problems: Article 9 and MEASURE 2.7 for the
/// SQL rule's problems, Article 50 (evidence for) for those of both rules.
fn expected_items(zip_bytes: &[u8]) -> Vec<Item> {
    let sql = problems_of(zip_bytes, &[SQL_RULE]);
    let both = problems_of(zip_bytes, &[SQL_RULE, HTML_RULE]);
    let item = |framework: &str, reference: &str, relation: &str, ids: &Vec<String>| Item {
        framework: framework.to_string(),
        reference: reference.to_string(),
        relation: relation.to_string(),
        problems: ids.len(),
        row_ids: ids.clone(),
    };
    vec![
        item(EU, "Article 9", "relates to", &sql),
        item(EU, "Article 50", "evidence for", &both),
        item(NIST, "MEASURE 2.7", "relates to", &sql),
    ]
}

/// The PDF's text with its line breaks read as spaces.
fn pdf_words(zip_bytes: &[u8]) -> String {
    pdf_text(zip_bytes)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Export the mapped seed: the Framework items sheet, `json/inspection.json` and the PDF list the
/// same three items with the problems of All problems. Rule out a problem of the SQL rule in the
/// tree and export again: each of the three items counts one problem fewer, and the PDF's
/// sentences still name two items of the EU AI Act and one of the AI RMF.
#[test]
fn the_framework_items_sheet_counts_open_problems_and_a_ruled_out_one_drops_out() {
    let model = Model::load();
    let stack = Stack::open(Seed::Clean.with_rules(mapped_rules));
    let first = export_zip(&stack);

    let expected = expected_items(&first);
    assert!(
        expected[0].problems > 1,
        "the seed holds more than one problem of the SQL rule: {expected:?}"
    );
    assert!(
        expected[1].problems > expected[0].problems,
        "Article 50 also counts the problems of the HTML rule: {expected:?}"
    );
    let sheet = framework_items_sheet(&first);
    assert_eq!(sheet, expected, "the Framework items sheet");
    assert_eq!(json_items(&first), expected, "json/inspection.json");
    let pdf = pdf_words(&first);
    for sentence in [
        format!("Findings in this inspection relate to 2 items of the {EU}."),
        format!("Findings in this inspection relate to 1 item of the {NIST}."),
    ] {
        assert_eq!(
            pdf.matches(&sentence).count(),
            1,
            "the PDF says {sentence:?}"
        );
    }

    // Rule out sql-05, a problem of the SQL rule alone at its place, with a reason.
    let site = model.site("sql-05");
    let place = format!(
        "{}:{}",
        site["path"].as_str().unwrap(),
        site["line"].as_u64().unwrap()
    );
    open_site(&stack, "cat:security", SQL_RULE, &place);
    stack.click(".site-detail-actions .pane-dispose", "False positive");
    stack.wait_for("the reason prompt", "T.count('.queue-reason-input') === 1");
    let reason = "the table name comes from the deployment, not from a request";
    stack.type_into(".queue-reason-input", "", reason);
    stack.read_the_plan();
    stack.click(".queue-prompt-commit", "");
    stack.wait_for("the undo bar", "T.has('.tree-undo-dock', 'Undo')");
    let decisions = stack.store("decisions");
    assert!(
        decisions["decisions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["state"] == "false_positive" && d["reason"] == reason),
        "the ruling is on file: {decisions}"
    );

    let second = export_zip(&stack);
    let after = framework_items_sheet(&second);
    assert_eq!(after, expected_items(&second), "the sheet after the ruling");
    assert_eq!(
        json_items(&second),
        after,
        "json/inspection.json after the ruling"
    );
    assert_eq!(after.len(), sheet.len(), "the same three items");
    for (before, now) in sheet.iter().zip(&after) {
        assert_eq!(
            now.problems + 1,
            before.problems,
            "one problem fewer relates to {} {}",
            now.framework,
            now.reference
        );
    }
    stack.assert_no_model_calls();
}
