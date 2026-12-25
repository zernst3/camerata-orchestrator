//! Rules of one `one_speaker` group: at most one of them reports a place (#1221, 2026-12-22).
//! The four about a layer for the database, and the two about refresh tokens. Synthetic rows.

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
fn four_layer_rules_at_one_place_leave_one_row_under_the_first_of_the_order() {
    let rows = collapsed(vec![
        row("ARCH-SERVICE-DI-1", 12, "medium"),
        row("ARCH-REPO-RETURNS-DOMAIN-1", 12, "medium"),
        row("ARCH-REPO-PER-AGGREGATE-1", 12, "high"),
        row("ARCH-STRICT-LAYERING-1", 12, "medium"),
    ]);
    assert_eq!(at(&rows), vec![("ARCH-STRICT-LAYERING-1", 12)]);
    assert_eq!(rows[0].severity, "high", "the highest rating is kept");
    assert_eq!(rows[0].flagged_by.len(), 3, "every source stays listed");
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
        over("ARCH-REPO-PER-AGGREGATE-1", 10, 40),
        row("ARCH-STRICT-LAYERING-1", 31, "medium"),
    ]);
    assert_eq!(at(&rows), vec![("ARCH-STRICT-LAYERING-1", 31)]);
}

/// The pattern check for a call to the database had a rule of its own until it was merged into
/// ARCH-STRICT-LAYERING-1 (December 2026). The check names the call and the model the function
/// around it: still one row, and never one row for two calls.
#[test]
fn the_check_and_the_model_report_one_place_of_one_rule_once() {
    const RULE: &str = "ARCH-STRICT-LAYERING-1";
    let by_the_model = || {
        let mut f = over(RULE, 10, 40);
        f.confidence = Some("high".to_string());
        f
    };
    let rows = collapsed(vec![by_the_model(), row(RULE, 31, "medium")]);
    assert_eq!(at(&rows), vec![(RULE, 31)]);
    assert_eq!(rows[0].flagged_by.len(), 1, "the model's row stays listed");

    let rows = collapsed(vec![
        by_the_model(),
        row(RULE, 20, "medium"),
        row(RULE, 31, "medium"),
    ]);
    assert_eq!(at(&rows), vec![(RULE, 20), (RULE, 31)]);

    // Two rows of the model are two statements.
    let mut inner = row(RULE, 31, "medium");
    inner.confidence = Some("high".to_string());
    assert_eq!(collapsed(vec![by_the_model(), inner]).len(), 2);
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
        over("ARCH-REPO-PER-AGGREGATE-1", 10, 20),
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
    let mut held = row("ARCH-REPO-PER-AGGREGATE-1", 12, "medium");
    held.needs_review = true;
    let rows = collapsed(vec![held, row("ARCH-STRICT-LAYERING-1", 12, "medium")]);
    assert_eq!(rows.len(), 2);
}

/// The line of `supabase/config.toml` that switches rotation off, under `rule`.
fn rotation_off(rule: &str) -> Finding {
    let mut f = row(rule, 8, "high");
    f.path = "supabase/config.toml".to_string();
    f.snippet = "enable_refresh_token_rotation = false".to_string();
    f
}

#[test]
fn rotation_off_is_the_supabase_rules_finding_in_either_order() {
    const GENERAL: &str = "ARCH-TOKEN-REFRESH-ROTATION-1";
    const SUPABASE: &str = "SUPABASE-AUTH-SESSION-LIFETIME-1";
    for order in [[GENERAL, SUPABASE], [SUPABASE, GENERAL]] {
        let rows = collapsed(order.iter().map(|r| rotation_off(r)).collect());
        assert_eq!(at(&rows), vec![(SUPABASE, 8)], "{order:?}");
        assert_eq!(rows[0].flagged_by[0].rule_id, GENERAL);
    }
    // The Supabase rule is not selected: the general one speaks.
    let rows = collapsed(vec![rotation_off(GENERAL)]);
    assert_eq!(at(&rows), vec![(GENERAL, 8)]);
}

/// A row about all calls of a kind stands at its first call. Another row there says something else,
/// and a decision about one of them is none about the other.
#[test]
fn a_row_about_all_calls_is_never_folded_into_another_one() {
    let one = row("ARCH-APP-DATABASE-AGREE-1", 12, "high");
    let calls = |between: &str| Finding {
        all_calls: Some(camerata_api_types::site_key::AllCalls::new(
            between.to_string(),
            vec![camerata_api_types::site_key::OneCall {
                what: "read in `src/app.ts`".to_string(),
                line: 12,
            }],
        )),
        ..one.clone()
    };
    assert_eq!(collapsed(vec![one.clone(), one.clone()]).len(), 1);
    let rows = collapsed(vec![
        calls("the names of columns"),
        one.clone(),
        calls("the names of tables"),
    ]);
    assert_eq!(rows.len(), 3);
    assert_eq!(rows.iter().filter(|r| r.all_calls.is_some()).count(), 2);
}
