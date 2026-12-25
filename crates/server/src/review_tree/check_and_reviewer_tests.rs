//! A check and the reviewer report one problem of one rule: one row, and nothing either said is
//! lost. Two problems stay two. The code and every value are made up.

use super::collapse::{collapse_identical, mark_located, CollapseOutcome};
use super::mapping::ToolMap;
use crate::ai_audit::agent_finder::reply::{
    FINDER_END_LINE_CAPTURE, FINDER_PROBLEM_CAPTURE, FINDER_WHY_CAPTURE,
};
use crate::ai_audit::HEADLINE_SEP;
use crate::onboard::evidence_check::MODEL_WRITTEN_CAPTURE;
use crate::onboard::Finding;

const PATH: &str = "src/forecast.ts";
const SQL: &str = "SEC-NO-RAW-SQL-CONCAT-1";
const SECRETS: &str = "SEC-NO-HARDCODED-SECRETS-1";
const WHY: &str = "Anyone who sends a city name can read the whole table.";

/// Twenty lines; the fourteenth holds what the check matched.
fn file() -> Vec<(String, String)> {
    let text: String = (1..=20)
        .map(|n| format!("    const step{n} = load({n});\n"))
        .collect();
    vec![(PATH.to_string(), text)]
}

fn line_text(n: usize) -> String {
    format!("const step{n} = load({n});")
}

fn check(rule: &str, line: usize) -> Finding {
    Finding {
        repo: "acme/weather".to_string(),
        path: PATH.to_string(),
        line,
        rule_id: rule.to_string(),
        severity: "high".to_string(),
        snippet: line_text(line),
        detail: "The rule in one sentence.".to_string(),
        located: true,
        ..Finding::default()
    }
}

/// The reviewer's row on the lines `from` to `to`, quoting `code`.
fn reviewer(rule: &str, from: usize, to: usize, code: &str) -> Finding {
    let mut f = check(rule, from);
    f.severity = "critical".to_string();
    f.confidence = Some("high".to_string());
    f.snippet = code.to_string();
    f.detail = format!("City names reach the query{HEADLINE_SEP}{WHY}");
    for (key, value) in [
        (MODEL_WRITTEN_CAPTURE, "1".to_string()),
        (FINDER_PROBLEM_CAPTURE, "1".to_string()),
        (FINDER_END_LINE_CAPTURE, to.to_string()),
        (
            FINDER_WHY_CAPTURE,
            "The query is built from text.".to_string(),
        ),
    ] {
        f.captures.insert(key.to_string(), value);
    }
    f
}

/// The reviewer's rows anchored to the file as its own stage does it, then both collapsed.
fn collapsed(checks: Vec<Finding>, mut reviewers: Vec<Finding>) -> CollapseOutcome {
    mark_located(&mut reviewers, &file());
    let mut rows = reviewers;
    rows.extend(checks);
    collapse_identical(rows, &ToolMap::builtin())
}

/// Quotes that are not one piece of the file: lines without their indentation, and a part left out.
fn quotes() -> [String; 2] {
    [
        format!("{}\n{}", line_text(14), line_text(15)),
        format!("{} ... {}", line_text(14), line_text(16)),
    ]
}

#[test]
fn a_reviewers_row_on_the_checks_line_is_one_row_with_it_however_it_quotes() {
    for quote in quotes().iter().chain([&line_text(14)]) {
        let out = collapsed(vec![check(SQL, 14)], vec![reviewer(SQL, 14, 16, quote)]);
        assert_eq!(out.rows.len(), 1, "{quote}");
        assert_eq!(out.collapsed.len(), 1, "{quote}");
    }
}

#[test]
fn a_reviewers_row_is_one_with_the_only_place_of_the_check_it_covers() {
    let out = collapsed(
        vec![check(SQL, 14)],
        vec![reviewer(SQL, 7, 18, &line_text(7))],
    );
    assert_eq!(out.rows.len(), 1, "seven lines apart, and covered");
    let out = collapsed(
        vec![check(SQL, 14)],
        vec![reviewer(SQL, 7, 9, &line_text(7))],
    );
    assert_eq!(out.rows.len(), 2, "seven lines apart, and not covered");
}

#[test]
fn the_joined_row_keeps_every_place_the_explanation_and_the_higher_severity() {
    let out = collapsed(
        vec![check(SQL, 14)],
        vec![reviewer(SQL, 10, 16, &quotes()[0])],
    );
    let row = &out.rows[0];
    assert_eq!((row.line, row.snippet.as_str()), (14, &*line_text(14)));
    assert_eq!(row.severity, "critical");
    assert!(row.detail.starts_with("The rule in one sentence."));
    assert!(row.detail.ends_with(WHY), "{}", row.detail);
    assert_eq!(row.flagged_by.len(), 1);
    assert_eq!(row.flagged_by[0].line, 10);
    assert_eq!(row.captures[FINDER_END_LINE_CAPTURE], "16");
    assert_eq!(
        row.captures[FINDER_WHY_CAPTURE],
        "The query is built from text."
    );
    assert!(
        !crate::possible_false_positive::is_agent_row(row),
        "it is still the check's row"
    );
}

/// The rows the collapse always joined lost the reviewer's explanation.
#[test]
fn a_reviewers_row_that_quotes_the_line_itself_keeps_its_explanation_too() {
    let out = collapsed(
        vec![check(SQL, 14)],
        vec![reviewer(SQL, 14, 14, &line_text(14))],
    );
    assert_eq!(out.rows.len(), 1);
    assert!(out.rows[0].detail.ends_with(WHY), "{}", out.rows[0].detail);
}

#[test]
fn two_problems_stay_two_rows() {
    let quote = &quotes()[0];
    // Two places of the check, one row over both.
    let out = collapsed(
        vec![check(SQL, 12), check(SQL, 14)],
        vec![reviewer(SQL, 10, 16, quote)],
    );
    assert_eq!(out.rows.len(), 3);
    // Two rows of the reviewer over one place: the check takes in one.
    let mut second = reviewer(SQL, 6, 18, &quotes()[1]);
    second
        .captures
        .insert(FINDER_PROBLEM_CAPTURE.to_string(), "2".to_string());
    let out = collapsed(
        vec![check(SQL, 14)],
        vec![reviewer(SQL, 10, 16, quote), second],
    );
    assert_eq!(out.rows.len(), 2);
    // Another rule, a row held for review, another object.
    let other_rule = reviewer("SEC-NO-DISABLED-TLS-1", 14, 16, quote);
    let mut held = reviewer(SQL, 14, 16, quote);
    held.needs_review = true;
    let mut other_object = reviewer(SQL, 10, 16, quote);
    other_object
        .captures
        .insert("table".to_string(), "cities".to_string());
    let mut on_orders = check(SQL, 14);
    on_orders
        .captures
        .insert("table".to_string(), "orders".to_string());
    for (check, reviewers) in [
        (check(SQL, 14), other_rule),
        (check(SQL, 14), held),
        (on_orders, other_object),
    ] {
        assert_eq!(collapsed(vec![check], vec![reviewers]).rows.len(), 2);
    }
}

/// The redacted forms a row carries; no value stands here.
const ONE_KEY: &str = "const forecastKey = \"fk_live_\u{2026}ab12 (32 chars)\";";
const OTHER_KEY: &str = "const mapsKey = \"mk_live_\u{2026}cd34 (32 chars)\";";

#[test]
fn two_secrets_are_one_row_only_when_they_are_the_same_credential() {
    let on = |line: usize, code: &str| {
        let mut f = check(SECRETS, line);
        f.snippet = code.to_string();
        f
    };
    let several = |code: &str| format!("{code}\nsend(forecast);");
    let rows =
        |check: Finding, reviewers: Finding| collapsed(vec![check], vec![reviewers]).rows.len();
    // On one line: the same credential, and a quote that shows none.
    assert_eq!(
        rows(
            on(14, ONE_KEY),
            reviewer(SECRETS, 14, 15, &several(ONE_KEY))
        ),
        1
    );
    assert_eq!(
        rows(
            on(14, ONE_KEY),
            reviewer(SECRETS, 14, 15, &several("forecastKey"))
        ),
        1
    );
    // On covered lines: the same credential only.
    assert_eq!(
        rows(
            on(14, ONE_KEY),
            reviewer(SECRETS, 12, 15, &several(ONE_KEY))
        ),
        1
    );
    assert_eq!(
        rows(
            on(14, ONE_KEY),
            reviewer(SECRETS, 12, 15, &several("forecastKey"))
        ),
        2
    );
    // Another credential, wherever the reviewer puts it.
    for from in [12, 14] {
        assert_eq!(
            rows(
                on(14, ONE_KEY),
                reviewer(SECRETS, from, 15, &several(OTHER_KEY))
            ),
            2
        );
    }
}
