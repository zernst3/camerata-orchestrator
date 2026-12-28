use super::*;
use crate::review_tree::{collapse_identical, ToolMap};

const RULE: &str = "SEC-NO-RAW-SQL-CONCAT-1";

fn row(line: usize, tier: Option<&str>) -> Finding {
    let mut f = Finding {
        repo: "acme/app".to_string(),
        path: "src/city.py".to_string(),
        line,
        rule_id: RULE.to_string(),
        severity: "medium".to_string(),
        snippet: "cursor.execute(sql + city)".to_string(),
        ..Finding::default()
    };
    if let Some(tier) = tier {
        f.captures
            .insert(PRODUCED_TIER_CAPTURE.to_string(), tier.to_string());
    }
    f
}

/// Collapse `rows` as the scan does; the row left and what is saved of the others.
fn collapsed(rows: Vec<Finding>) -> (Vec<Finding>, JoinedRows) {
    let before = BeforeCollapse::of(&rows);
    let outcome = collapse_identical(rows, &ToolMap::builtin());
    let joined = before.joined(&outcome);
    (outcome.rows, joined)
}

#[test]
fn the_reviewers_row_is_saved_whole_and_a_checks_row_is_only_named() {
    let mut reviewers = row(10, Some("semantic"));
    reviewers.severity = "critical".to_string();
    reviewers.confidence = Some("high".to_string());
    let (rows, joined) = collapsed(vec![row(10, Some("deterministic")), reviewers]);
    assert_eq!(rows.len(), 1);
    let taken = joined.taken_in_by(&rows[0]).expect("all on record");
    let severities: Vec<&str> = taken.iter().map(|f| f.severity.as_str()).collect();
    assert_eq!(severities, ["critical"]);

    // Two equal lines one under the other are two rows of one check, and no reviewer's.
    let (rows, joined) = collapsed(vec![
        row(10, Some("deterministic")),
        row(11, Some("deterministic")),
    ]);
    assert_eq!(rows.len(), 1);
    assert_eq!(
        joined.taken_in_by(&rows[0]).map(|taken| taken.len()),
        Some(0)
    );
    assert!(joined.reviewers.is_empty());
}

#[test]
fn a_source_nobody_can_place_is_not_taken_for_a_checks() {
    // A row from before rows said who made them.
    let (rows, joined) = collapsed(vec![row(10, Some("deterministic")), row(10, None)]);
    assert_eq!(rows.len(), 1);
    assert_eq!(joined.taken_in_by(&rows[0]).map(|taken| taken.len()), None);
    // An inspection saved before the record existed.
    let (rows, _) = collapsed(vec![
        row(10, Some("deterministic")),
        row(10, Some("semantic")),
    ]);
    assert!(JoinedRows::default().taken_in_by(&rows[0]).is_none());
}

#[test]
fn a_row_the_reviewer_made_needs_no_copy() {
    let mut confident = row(10, Some("semantic"));
    confident.confidence = Some("high".to_string());
    let (rows, joined) = collapsed(vec![confident, row(10, Some("semantic"))]);
    assert_eq!(rows.len(), 1);
    assert!(joined.reviewers.is_empty() && joined.checks.is_empty());
}

#[test]
fn a_row_a_tools_row_replaced_is_saved_and_the_diagnostic_copy_has_none() {
    let reviewers = row(10, Some("semantic"));
    let entry = FlaggedBy {
        rule_id: RULE.to_string(),
        tool: None,
        site_key: "key".to_string(),
        path: "src/city.py".to_string(),
        line: 10,
    };
    let mut joined = JoinedRows::default();
    joined.replaced(&reviewers, &entry);
    let mut host = row(10, None);
    host.preview = true;
    host.flagged_by = vec![entry];
    assert_eq!(joined.taken_in_by(&host).map(|taken| taken.len()), Some(1));

    let mut ledger = ScanLedger::default();
    ledger.record_joined(joined);
    let saved = serde_json::to_string(&ledger).unwrap();
    assert!(saved.contains("cursor.execute"));
    let given_away = serde_json::to_string(&ledger.without_joined_rows()).unwrap();
    assert!(!given_away.contains("cursor.execute"));
    assert!(
        !given_away.contains("joined"),
        "a run without any is saved as before"
    );
}
