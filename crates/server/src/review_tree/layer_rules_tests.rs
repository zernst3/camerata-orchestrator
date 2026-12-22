//! The five rules about a layer for the database: at most one of them reports a place (owner's
//! ruling, 2026-12-22, #1221). Synthetic rows.

use super::collapse::collapse_identical;
use super::mapping::ToolMap;
use crate::ai_audit::agent_finder::reply::FINDER_END_LINE_CAPTURE;
use crate::onboard::Finding;

const PATH: &str = "src/routes/orders.ts";
const CALL: &str = "db.query('select * from orders');";

fn row(rule: &str, line: usize, severity: &str) -> Finding {
    Finding {
        repo: "acme/portal".to_string(),
        path: PATH.to_string(),
        line,
        rule_id: rule.to_string(),
        severity: severity.to_string(),
        snippet: CALL.to_string(),
        located: true,
        ..Finding::default()
    }
}

/// A row whose place is the lines `from` to `to`, quoting its first line.
fn over(rule: &str, from: usize, to: usize) -> Finding {
    let mut f = row(rule, from, "medium");
    f.snippet = format!("export async function handler{from}() {{");
    f.captures
        .insert(FINDER_END_LINE_CAPTURE.to_string(), to.to_string());
    f
}

fn collapsed(rows: Vec<Finding>) -> Vec<Finding> {
    collapse_identical(rows, &ToolMap::builtin()).rows
}

fn at(rows: &[Finding]) -> Vec<(&str, usize)> {
    rows.iter().map(|f| (f.rule_id.as_str(), f.line)).collect()
}

#[test]
fn five_layer_rules_at_one_place_leave_one_row_under_the_first_of_the_order() {
    let rows = collapsed(vec![
        row("ARCH-SERVICE-DI-1", 12, "medium"),
        row("ARCH-REPO-RETURNS-DOMAIN-1", 12, "medium"),
        row("ARCH-REPO-PER-AGGREGATE-1", 12, "medium"),
        row("ARCH-HANDLER-NO-DB-1", 12, "high"),
        row("ARCH-STRICT-LAYERING-1", 12, "medium"),
    ]);
    assert_eq!(at(&rows), vec![("ARCH-STRICT-LAYERING-1", 12)]);
    assert_eq!(rows[0].severity, "high", "the highest rating is kept");
    assert_eq!(rows[0].flagged_by.len(), 4, "every source stays listed");
}

#[test]
fn the_order_decides_when_the_first_rule_is_silent() {
    let rows = collapsed(vec![
        row("ARCH-SERVICE-DI-1", 12, "high"),
        row("ARCH-REPO-PER-AGGREGATE-1", 12, "low"),
    ]);
    assert_eq!(at(&rows), vec![("ARCH-REPO-PER-AGGREGATE-1", 12)]);
}

#[test]
fn a_row_about_the_whole_function_and_one_about_the_call_in_it_are_one_place() {
    let rows = collapsed(vec![
        over("ARCH-HANDLER-NO-DB-1", 10, 40),
        row("ARCH-STRICT-LAYERING-1", 31, "medium"),
    ]);
    assert_eq!(at(&rows), vec![("ARCH-STRICT-LAYERING-1", 31)]);
}

#[test]
fn two_places_of_one_rule_are_never_made_one_by_a_row_that_covers_both() {
    let rows = collapsed(vec![
        over("ARCH-SERVICE-DI-1", 10, 80),
        row("ARCH-STRICT-LAYERING-1", 30, "medium"),
        row("ARCH-STRICT-LAYERING-1", 60, "medium"),
    ]);
    assert_eq!(
        at(&rows),
        vec![
            ("ARCH-STRICT-LAYERING-1", 30),
            ("ARCH-STRICT-LAYERING-1", 60)
        ]
    );
}

#[test]
fn layer_rules_at_different_places_stay_apart() {
    let rows = collapsed(vec![
        over("ARCH-HANDLER-NO-DB-1", 10, 20),
        row("ARCH-STRICT-LAYERING-1", 45, "medium"),
    ]);
    assert_eq!(rows.len(), 2);
}

#[test]
fn an_authorization_rule_at_the_same_place_keeps_its_own_row() {
    let rows = collapsed(vec![
        row("ARCH-STRICT-LAYERING-1", 12, "medium"),
        row("ARCH-SERVER-AUTHZ-1", 12, "high"),
    ]);
    assert_eq!(rows.len(), 2);
}

#[test]
fn a_held_layer_row_is_never_folded_into_an_asserted_one() {
    let mut held = row("ARCH-HANDLER-NO-DB-1", 12, "medium");
    held.needs_review = true;
    let rows = collapsed(vec![held, row("ARCH-STRICT-LAYERING-1", 12, "medium")]);
    assert_eq!(rows.len(), 2);
}
