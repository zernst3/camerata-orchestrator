#![allow(clippy::unwrap_used)]
//! The client package says what the reviewer saw and decided in the review table. Every test
//! drives the server's own routes over a made-up project on disk and reads the package back.

#[path = "common/triaged.rs"]
mod triaged;

use camerata_api_types::review_view::AppliedBound;
use serde_json::{json, Value};
use triaged::{json_row, row, triaged, Triaged, FLOOR_RULE, PLAIN_RULE};

/// Make the saved rows of `paths` what an older build saved: medium, with no note of a rule limit.
fn as_an_older_build_saved(report: &mut Value, paths: &[&str]) {
    for f in report["findings"].as_array_mut().unwrap() {
        if paths.contains(&f["path"].as_str().unwrap()) {
            f["severity"] = json!("medium");
            if let Some(captures) = f["captures"].as_object_mut() {
                captures.remove("severity_adjustments");
                captures.remove("severity_raised_when_loaded");
            }
        }
    }
}

/// The sub-group node of the row at `path`.
async fn group_of(t: &Triaged, path: &str) -> String {
    let report = t.get("/reviewed-report").await;
    let row = report["findings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["path"] == path)
        .unwrap();
    row["group_path"][2].as_str().unwrap().to_string()
}

// ── 1. severity ───────────────────────────────────────────────────────────────────────────

/// An inspection an older build saved: its rows of a rule with a minimum of high are medium. The
/// table shows them high from the first read, says why, and the package says the same.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_row_of_an_older_inspection_is_raised_in_the_table_before_any_decision() {
    let t = triaged(vec![
        row(FLOOR_RULE, "src/old.rs", 4, "medium"),
        row(PLAIN_RULE, "src/plain.rs", 7, "medium"),
    ])
    .reopened(|r| as_an_older_build_saved(r, &["src/old.rs"]));

    let shown = t.row_at("src/old.rs").await;
    assert_eq!(shown.severity, "high", "the table shows the rule's minimum");
    let bounds = shown.severity_bounds.as_ref().unwrap();
    assert_eq!(bounds.applied[0].bound, AppliedBound::Floor);
    assert_eq!(bounds.applied[0].from, "medium");
    assert_eq!(t.row_at("src/plain.rs").await.severity, "medium");
    let gate = t.gate().await;
    assert_eq!(gate.held.len(), 1, "the raised row waits for a decision");
    assert_eq!(gate.held[0].key, shown.site_key);

    t.decide(json!("site"), &shown.site_key, "confirmed", "read it")
        .await;
    let files = t.package().await.unwrap();
    assert_eq!(json_row(&files, "src/old.rs")["severity"], "high");
    assert_eq!(json_row(&files, "src/plain.rs")["severity"], "medium");
}

/// A group decision made while the rows showed medium did not show them as high: each raised row
/// is asked about again, and a decision made since counts.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_group_decision_from_before_the_raise_does_not_count_and_one_after_it_does() {
    let t = triaged(vec![
        row(FLOOR_RULE, "src/a.rs", 4, "high"),
        row(FLOOR_RULE, "src/b.rs", 5, "high"),
    ]);
    let group = group_of(&t, "src/a.rs").await;
    t.decide(json!({ "node": group }), "", "tech_debt_later", "later")
        .await;
    assert!(t.gate().await.held.is_empty(), "decided with their group");

    // The app is opened again in a later second than the decision's, the unit times are kept in.
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    let t = t.reopened(|r| as_an_older_build_saved(r, &["src/a.rs", "src/b.rs"]));
    assert_eq!(t.gate().await.held.len(), 2, "neither was shown as high");
    let refused = t.package().await.unwrap_err();
    assert!(
        refused.contains("Its rule raised it after it was decided with its group"),
        "{refused}"
    );

    let group = group_of(&t, "src/a.rs").await;
    t.decide(
        json!({ "node": group }),
        "",
        "tech_debt_later",
        "seen as high",
    )
    .await;
    assert!(t.gate().await.held.is_empty(), "seen as high and decided");
    assert_eq!(
        json_row(&t.package().await.unwrap(), "src/a.rs")["severity"],
        "high"
    );
    // Another start does not ask again.
    let t = t.reopened(|_| {});
    assert!(t.gate().await.held.is_empty(), "asked once, not each start");
}

/// The reviewer's own severity stands, below the rule's minimum, in the table and the package.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_severity_the_reviewer_set_stays_through_a_reload_and_into_the_package() {
    let t = triaged(vec![row(FLOOR_RULE, "src/mine.rs", 4, "medium")]);
    let key = t.row_at("src/mine.rs").await.site_key;
    t.post(
        "/edits",
        json!({ "key": key, "field": "severity", "new": "low", "reason": "unreachable", "by": "reviewer" }),
    )
    .await;
    let t = t.reopened(|r| as_an_older_build_saved(r, &["src/mine.rs"]));
    let shown = t.row_at("src/mine.rs").await;
    assert_eq!(shown.severity, "low");
    assert!(t.gate().await.held.is_empty(), "their edit is the decision");
    assert_eq!(
        json_row(&t.package().await.unwrap(), "src/mine.rs")["severity"],
        "low"
    );
}

/// A row the reviewer gave to another rule takes that rule's minimum at once, in the table and in
/// the package, and waits for a decision as the high row it now is.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_row_moved_to_another_rule_takes_its_minimum_in_the_table_and_the_package() {
    let t = triaged(vec![row(PLAIN_RULE, "src/moved.rs", 4, "medium")]);
    let key = t.row_at("src/moved.rs").await.site_key;
    t.post(
        "/edits",
        json!({ "key": key, "field": "rule_id", "new": FLOOR_RULE, "reason": "fits better", "by": "reviewer" }),
    )
    .await;
    let shown = t.row_at("src/moved.rs").await;
    assert_eq!(shown.rule_id, FLOOR_RULE);
    assert_eq!(shown.severity, "high");
    for held in t.gate().await.held {
        t.decide(json!("site"), &held.key, "confirmed", "read it")
            .await;
    }
    let files = t.package().await.unwrap();
    assert_eq!(json_row(&files, "src/moved.rs")["severity"], "high");
}
