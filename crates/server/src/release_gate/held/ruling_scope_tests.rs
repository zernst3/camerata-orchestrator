//! #333: the gate reads what each closing place ruling was about, from the package itself.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::release_gate::held::merged_without_decision_in_archive;
use camerata_api_types::package_paths::{DECISIONS_JSON, FALSE_POSITIVES_JSON, INSPECTION_JSON};

fn entries(rows: &Value, false_positives: &Value, decisions: &Value) -> BTreeMap<String, Vec<u8>> {
    BTreeMap::from([
        (
            INSPECTION_JSON.to_string(),
            serde_json::to_vec(&json!({ "findings": rows })).unwrap(),
        ),
        (
            FALSE_POSITIVES_JSON.to_string(),
            serde_json::to_vec(&false_positives).unwrap(),
        ),
        (
            DECISIONS_JSON.to_string(),
            serde_json::to_vec(&json!({ "decisions": decisions })).unwrap(),
        ),
    ])
}

fn row(id: &str, rule: &str, severity: &str) -> Value {
    json!({
        "site_id": id, "rule_id": rule, "severity": severity,
        "repo": "acme/app", "path": "src/place.rs", "line": 9,
    })
}

/// A place ruling and the per-site record it wrote for each site, as the package prints them.
fn place_ruling(state: &str, scope: &str, applies_to: &[&str]) -> Value {
    use crate::report_export::decisions_file::DecisionRowJson;
    let mut records = vec![DecisionRowJson {
        id: "dec-000001".into(),
        scope: "node".into(),
        node_id: "place:0123456789ab".into(),
        state: state.into(),
        applies_to: applies_to.iter().map(|s| (*s).to_string()).collect(),
        has_reason: true,
        ruling_scope: scope.into(),
        carrier: applies_to[0].into(),
        ..DecisionRowJson::default()
    }];
    for (i, id) in applies_to.iter().enumerate() {
        records.push(DecisionRowJson {
            id: format!("dec-000001.{i:05}"),
            scope: "site".into(),
            site_id: (*id).to_string(),
            state: state.into(),
            inherited_from: "dec-000001".into(),
            has_reason: true,
            ruling_scope: scope.into(),
            ..DecisionRowJson::default()
        });
    }
    serde_json::to_value(records).unwrap()
}

fn ruling_problems(entries: &BTreeMap<String, Vec<u8>>) -> Vec<String> {
    let all = merged_without_decision_in_archive(entries);
    assert!(
        all.iter().all(|p| !p.message.contains("cannot read")),
        "the fixture is a readable package: {all:?}"
    );
    all.into_iter()
        .filter(|p| p.location.contains("place ruling"))
        .map(|p| format!("{}: {}", p.location, p.message))
        .collect()
}

#[test]
fn a_whole_place_ruling_that_closed_a_carried_high_rule_is_refused() {
    let fps = json!([
        row("site-a", "SEC-1", "high"),
        row("site-b", "SEC-2", "high")
    ]);
    let e = entries(
        &json!([]),
        &fps,
        &place_ruling("false_positive", "whole_place", &["site-a", "site-b"]),
    );
    let problems = ruling_problems(&e);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("site-b"), "{problems:?}");
    assert!(problems[0].contains("High or Critical"), "{problems:?}");
}

#[test]
fn a_ruling_on_one_rule_that_closed_several_is_refused() {
    let rows = json!([
        row("site-a", "SEC-1", "medium"),
        row("site-b", "SEC-2", "low")
    ]);
    let e = entries(
        &rows,
        &json!([]),
        &place_ruling("ignored", "this_rule", &["site-a", "site-b"]),
    );
    let problems = ruling_problems(&e);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(
        problems[0].contains("only the rule it names"),
        "{problems:?}"
    );
}

/// A record with no carrier (written before the field) still cannot close two High rules: at
/// least one of them was carried.
#[test]
fn without_a_named_carrier_two_closed_high_rules_are_refused() {
    let fps = json!([
        row("site-a", "SEC-1", "high"),
        row("site-b", "SEC-2", "critical")
    ]);
    let mut records = place_ruling("false_positive", "whole_place", &["site-a", "site-b"]);
    records[0].as_object_mut().unwrap().remove("carrier");
    let e = entries(&json!([]), &fps, &records);
    assert_eq!(ruling_problems(&e).len(), 1, "{:?}", ruling_problems(&e));
}

#[test]
fn the_rulings_the_design_allows_pass() {
    // The whole place at a Medium carrier over a carried Low rule.
    let fps = json!([
        row("site-a", "SEC-1", "medium"),
        row("site-b", "SEC-2", "low")
    ]);
    let whole = entries(
        &json!([]),
        &fps,
        &place_ruling("false_positive", "whole_place", &["site-a", "site-b"]),
    );
    assert!(
        ruling_problems(&whole).is_empty(),
        "{:?}",
        ruling_problems(&whole)
    );
    // One rule by name.
    let one = entries(
        &json!([row("site-b", "SEC-2", "high")]),
        &json!([row("site-a", "SEC-1", "high")]),
        &place_ruling("false_positive", "this_rule", &["site-a"]),
    );
    assert!(
        ruling_problems(&one).is_empty(),
        "{:?}",
        ruling_problems(&one)
    );
    // A confirm covers every rule at the place, and a legacy record says nothing.
    let confirm = entries(
        &json!([
            row("site-a", "SEC-1", "high"),
            row("site-b", "SEC-2", "high")
        ]),
        &json!([]),
        &place_ruling("confirmed", "", &["site-a", "site-b"]),
    );
    assert!(ruling_problems(&confirm).is_empty());
}

/// Owner ruling 2026-11-30: no ruling on the whole place when the carrier itself is rated High or
/// Critical, whatever it carries.
#[test]
fn a_whole_place_ruling_at_a_high_or_critical_carrier_is_refused() {
    for carrier in ["high", "critical"] {
        let fps = json!([
            row("site-a", "SEC-1", carrier),
            row("site-b", "SEC-2", "low")
        ]);
        let e = entries(
            &json!([]),
            &fps,
            &place_ruling("ignored", "whole_place", &["site-a", "site-b"]),
        );
        let problems = ruling_problems(&e);
        assert_eq!(problems.len(), 1, "{carrier}: {problems:?}");
        assert!(problems[0].contains("site-a"), "{problems:?}");
    }
}
