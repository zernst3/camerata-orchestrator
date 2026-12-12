//! #762, the product owner's ruling: the reviewer sees framework references per finding, the unit
//! the reviewer decides on, and the workbook's All problems row for a place lists the references
//! of every finding at that place (one row per place, #488). Neither is word for word the other
//! where two mapped rules flag one line, and this pins both.

use camerata_api_types::review_view::SiteRow;
use camerata_rules::FrameworkRef;

use super::test_support::{compose, row, sealed, Stores};
use crate::report_export::{apply_overlay, ReportOptions};
use crate::xlsx_export::vocabulary as v;

const FIRST: &str = "LIB-PLACE-FIRST-1";
const SECOND: &str = "LIB-PLACE-SECOND-1";
const FIRST_LABEL: &str = "EU AI Act, Article 50 (relates to)";
const SECOND_LABEL: &str = "EU AI Act, Article 9 (evidence for)";

fn mapped(id: &str, reference: &str, title: &str, relation: &str) -> camerata_rules::Rule {
    let mut rule = camerata_rules::bare_rule(id, "universal");
    rule.frameworks = vec![FrameworkRef {
        framework: "eu-ai-act".to_string(),
        reference: reference.to_string(),
        title: title.to_string(),
        url: "https://eur-lex.europa.eu/eli/reg/2024/1689/oj".to_string(),
        relation: relation.to_string(),
        confirmed: "2026-12-01".to_string(),
    }];
    rule
}

/// Two rules, each mapped to its own item of the EU AI Act.
fn snapshot() -> camerata_rules::RuleSet {
    let mut set = camerata_rules::RuleSet::default();
    set.push(mapped(
        FIRST,
        "Article 50",
        "Transparency obligations for providers and deployers of certain AI systems",
        "relates to",
    ));
    set.push(mapped(
        SECOND,
        "Article 9",
        "Risk management system",
        "evidence for",
    ));
    set
}

fn labels_of(row: &SiteRow) -> Vec<String> {
    row.framework_references
        .as_ref()
        .map(|v| v.references.iter().map(|r| r.label.clone()).collect())
        .unwrap_or_default()
}

#[test]
fn two_findings_at_one_place_show_their_own_references_and_the_workbook_row_lists_both() {
    let set = snapshot();
    // One place: the same repo, file and line, flagged by both rules.
    let sealed = sealed(
        vec![
            row(FIRST, "src/a.rs", 10, "high"),
            row(SECOND, "src/a.rs", 10, "high"),
        ],
        |r| r.run_id = Some("run-762".to_string()),
    );
    let reviewed = apply_overlay(&sealed, &[], &[], &[]);

    // The review: each finding's block lists its own rule's reference only.
    let stores = Stores {
        corpus: Some(set.clone()),
        ..Stores::default()
    };
    let rows: Vec<(String, SiteRow)> = compose(&reviewed, &stores, |c| {
        reviewed
            .report()
            .as_scan_report()
            .findings
            .iter()
            .map(|f| (f.rule_id.clone(), c.site_row(f)))
            .collect()
    });
    let block = |rule: &str| {
        rows.iter()
            .find(|(r, _)| r == rule)
            .map(|(_, row)| labels_of(row))
            .unwrap_or_else(|| panic!("a row of {rule}"))
    };
    assert_eq!(block(FIRST), [FIRST_LABEL], "the first finding's block");
    assert_eq!(block(SECOND), [SECOND_LABEL], "the second finding's block");

    // The workbook: one All problems row for the place, listing both, in the order every surface
    // lists references (Article 9 before Article 50).
    let xlsx = crate::xlsx_export::build_workbook(
        &reviewed,
        Some(&set),
        &ReportOptions {
            client_name: "Example Client Ltd".to_string(),
            ..ReportOptions::default()
        },
    )
    .expect("the workbook builds");
    let grid = crate::release_gate::xlsx_sheet_grid(&xlsx, v::ALL_PROBLEMS).expect("the sheet");
    let header = &grid[0];
    let at = |name: &str| {
        header
            .iter()
            .position(|h| h == name)
            .unwrap_or_else(|| panic!("a {name} column: {header:?}"))
    };
    let (refs_at, rules_at) = (at(v::H_FRAMEWORK_REFERENCES), at(v::H_RULE_IDS));
    let places: Vec<&Vec<String>> = grid
        .iter()
        .skip(1)
        .filter(|r| {
            r.get(rules_at)
                .is_some_and(|c| c.contains(FIRST) || c.contains(SECOND))
        })
        .collect();
    assert_eq!(places.len(), 1, "one row for the place: {grid:?}");
    let place = places[0];
    assert!(
        place[rules_at].contains(FIRST) && place[rules_at].contains(SECOND),
        "the row names both rules: {place:?}"
    );
    assert_eq!(
        place[refs_at],
        [SECOND_LABEL, FIRST_LABEL].join("\n"),
        "the workbook cell lists the references of both findings"
    );
}
