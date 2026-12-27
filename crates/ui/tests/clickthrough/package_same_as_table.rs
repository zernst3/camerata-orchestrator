//! The package says what the reviewer saw and decided in the table, clicked through in a real
//! browser: a severity raised by its rule shows before a decision and in the package, two problems
//! of one rule at one line both stand in it, and the report states the day it was made.

use std::path::Path;

use serde_json::json;

use super::framework_refs::{mapped_rules, zip_json, HTML_RULE};
use super::major_held::site_key;
use super::result_texts::pane_of;
use super::review_queue_parity::{pick_order, wait_flat};
use super::support::{Seed, SeededProject, Stack};
use super::{export_zip, pdf_text, workbook_sheet_rows};

/// A row of the HTML rule the inspection rated medium.
const RAISED: (&str, u64) = ("web/src/profile.js", 61);
/// A place with one problem.
const TWO: (&str, u64) = ("src/orders/export.rs", 31);
const TWO_RULE: &str = "SEC-NO-RAW-SQL-CONCAT-1";
const UNDECIDED: &str = "Reported by the inspection, not individually reviewed";

/// The bundled rules, with a minimum severity of high on the HTML rule.
fn html_rule_is_at_least_high(to: &Path) {
    mapped_rules(to);
    let path = to.join("universal").join("sec-no-unsafe-html-sink-1.toml");
    let text = std::fs::read_to_string(&path).expect("the rule file");
    assert!(!text.contains("min_severity"), "the test sets the minimum");
    std::fs::write(&path, format!("min_severity = \"high\"\n{text}"))
        .expect("the rule file writes");
}

/// The reviewer renames the problem at [`TWO`] and adds a second one of its rule at its line.
fn rename_one_and_add_another(project: &SeededProject) {
    let (path, line) = TWO;
    let report = super::support::get_json(&format!("{}/reviewed-report", project.api));
    let snippet = report["findings"]
        .as_array()
        .expect("rows")
        .iter()
        .find(|f| f["path"] == path && f["line"] == line)
        .expect("the row")["snippet"]
        .clone();
    let key = site_key(project.api, path, line);
    project.post(
        &format!("/api/projects/{}/edits", project.project),
        &json!({
            "key": key, "field": "headline", "new": "The first problem, renamed",
            "reason": "clearer", "by": "reviewer"
        }),
    );
    project.post(
        &format!("/api/projects/{}/added-findings", project.project),
        &json!({
            "repo": "acme/portal", "path": path, "line": line, "rule_id": TWO_RULE,
            "severity": "medium", "snippet": snippet,
            "headline": "The second problem, added",
            "detail": "What the reviewer saw beside the first.",
            "kind": { "kind": "defect" }, "reason": "missed", "by": "reviewer"
        }),
    );
}

/// The flat table with only the rows of the file `name`: it draws the rows on the screen alone.
fn only_rows_of(stack: &Stack, name: &str) {
    pick_order(stack, "flat");
    wait_flat(stack);
    stack.type_into(".review-search", "", name);
}

fn at((path, line): (&str, u64)) -> String {
    format!("{path}:{line}")
}

/// The cells of the row of All problems at `place`, by header.
fn problem_at(zip: &[u8], place: (&str, u64)) -> std::collections::BTreeMap<String, String> {
    let rows = workbook_sheet_rows(zip, "All problems");
    let head = rows
        .iter()
        .find(|r| r.iter().any(|c| c == "File"))
        .expect("the header")
        .clone();
    rows.iter()
        .map(|r| {
            head.iter()
                .cloned()
                .zip(r.iter().cloned())
                .collect::<std::collections::BTreeMap<_, _>>()
        })
        .find(|r| {
            r.get("File").is_some_and(|f| f == place.0)
                && r.get("Line").is_some_and(|l| *l == place.1.to_string())
        })
        .unwrap_or_else(|| panic!("{} is on All problems", at(place)))
}

#[test]
fn a_severity_its_rule_raises_shows_in_the_table_and_in_the_package() {
    let stack = Stack::open(Seed::Clean.with_rules(html_rule_is_at_least_high));
    only_rows_of(&stack, "profile.js");
    // Both rows of the file read High in the table, the one rated medium too.
    stack.wait_for(
        "the raised row to read High",
        "T.count('.review-table .site-row') === 2 \
         && T.all('.review-table .site-row').every(e => e.textContent.includes('High'))",
    );
    let pane = pane_of(
        &stack,
        &at(RAISED),
        "raised from medium by the rule's floor",
    );
    assert!(pane.contains("High"), "{pane}");
    for held in stack.gate_held() {
        let (status, body) = super::support::post_json(
            &format!("{}/decisions", stack.api),
            &json!({
                "scope": "site", "key": held["key"], "state": "confirmed", "reason": "read it",
                "decided_by": "reviewer", "except": [], "run_id": "", "decided_at": ""
            }),
        );
        assert_eq!(status, 200, "{body}");
    }
    let zip = export_zip(&stack);
    assert_eq!(problem_at(&zip, RAISED)["Severity"].to_lowercase(), "high");
    let doc = zip_json(&zip, "json/inspection.json");
    let rows = doc["findings"].as_array().expect("rows");
    let html: Vec<_> = rows.iter().filter(|r| r["rule_id"] == HTML_RULE).collect();
    assert!(!html.is_empty());
    assert!(html.iter().all(|r| r["severity"] == "high"), "{html:?}");
    stack.assert_no_model_calls();
}

#[test]
fn two_problems_at_one_line_both_stand_and_the_report_says_when_it_was_made() {
    let stack = Stack::open(Seed::Clean.then(rename_one_and_add_another));
    only_rows_of(&stack, "orders/export.rs");
    // The table leads with the one the reviewer renamed.
    pane_of(&stack, &at(TWO), "The first problem, renamed");

    let zip = export_zip(&stack);
    let place = problem_at(&zip, TWO);
    assert!(
        place["Problem"].starts_with("The first problem, renamed"),
        "{place:?}"
    );
    assert!(
        place["Problem"].contains("The second problem, added"),
        "{place:?}"
    );
    assert!(
        place["More detail"].contains("What the reviewer saw beside the first."),
        "{place:?}"
    );

    let doc = zip_json(&zip, "json/inspection.json");
    let made = doc["provenance"]["package_made_on"]
        .as_str()
        .expect("the day the package was made");
    let pdf = pdf_text(&zip)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(pdf.contains(&format!("Package made on {made}")), "{pdf}");
    assert!(pdf.contains("Inspected on "), "{pdf}");
    let undecided = &doc["counts"]["review"]["not_individually_reviewed"];
    if undecided["problems"].as_u64() > Some(0) {
        assert!(pdf.contains(UNDECIDED), "{pdf}");
    }
    stack.assert_no_model_calls();
}
