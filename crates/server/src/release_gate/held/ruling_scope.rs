//! A closing ruling at a place closes what it says it was about (#333).
//!
//! Read from the package's own files: the place records of `json/decisions.json` (their
//! `ruling_scope`, `applies_to` and `carrier`) and the severities of the rows in
//! `json/inspection.json` and `json/false_positives.json`.
//!
//! * A `this_rule` ruling on a place closes only the rule it names: a record of one that covers
//!   more than one row is a problem.
//! * A `whole_place` ruling may not close a carried rule rated High or Critical: a record that
//!   covers such a row, other than the place's carrier, is a problem. A record that names no
//!   carrier (written before the field) is a problem when it covers two or more such rows, since
//!   at least one of them was carried.
//!
//! A legacy record (no `ruling_scope`) and a ruling that closes nothing are not checked here.

use std::collections::{BTreeMap, HashMap};

use serde_json::Value;

use super::super::Problem;
use crate::report_export::decisions_file::{DecisionRowJson, DECISIONS_FILE};
use crate::review_tree::PLACE_PREFIX;
use camerata_api_types::package_paths::{FALSE_POSITIVES_JSON, INSPECTION_JSON};

/// The severity of every row the package prints, by its site id.
fn severities(entries: &BTreeMap<String, Vec<u8>>) -> HashMap<String, String> {
    let rows_of = |name: &str| -> Vec<Value> {
        let Some(v) = entries
            .get(name)
            .and_then(|b| serde_json::from_slice::<Value>(b).ok())
        else {
            return Vec::new();
        };
        match v {
            Value::Array(rows) => rows,
            other => other["findings"]
                .as_array()
                .or_else(|| other["rows"].as_array())
                .cloned()
                .unwrap_or_default(),
        }
    };
    rows_of(INSPECTION_JSON)
        .into_iter()
        .chain(rows_of(FALSE_POSITIVES_JSON))
        .filter_map(|r| {
            let id = r["site_id"].as_str()?.to_string();
            let severity = r["severity"].as_str().unwrap_or_default().to_string();
            Some((id, severity))
        })
        .collect()
}

fn is_high_or_critical(severity: &str) -> bool {
    matches!(
        severity.trim().to_ascii_lowercase().as_str(),
        "high" | "critical"
    )
}

/// One problem per live closing place ruling that closed more than it says it was about.
pub(super) fn place_ruling_problems(
    entries: &BTreeMap<String, Vec<u8>>,
    records: &[DecisionRowJson],
) -> Vec<Problem> {
    let place_rulings: Vec<&DecisionRowJson> = records
        .iter()
        .filter(|r| r.scope == "node" && r.node_id.starts_with(PLACE_PREFIX) && !r.revoked)
        .filter(|r| r.state == "false_positive" || r.state == "ignored")
        .filter(|r| !r.ruling_scope.is_empty())
        .collect();
    if place_rulings.is_empty() {
        return Vec::new();
    }
    let severity = severities(entries);
    let mut problems = Vec::new();
    for r in place_rulings {
        let location = format!("place ruling {} on {}", r.id, r.node_id);
        match r.ruling_scope.as_str() {
            "this_rule" if r.applies_to.len() > 1 => problems.push(Problem::new(
                DECISIONS_FILE,
                &location,
                format!(
                    "a ruling about one rule closes only the rule it names, but this one closed \
                     {} rows ({}). Rule the others by name, or rule on the whole place",
                    r.applies_to.len(),
                    r.applies_to.join(", ")
                ),
                None,
            )),
            "whole_place" => {
                let high: Vec<&String> = r
                    .applies_to
                    .iter()
                    .filter(|id| severity.get(*id).is_some_and(|s| is_high_or_critical(s)))
                    .collect();
                let carried_high: Vec<&String> = if r.carrier.is_empty() {
                    if high.len() > 1 {
                        high
                    } else {
                        Vec::new()
                    }
                } else {
                    high.into_iter().filter(|id| **id != r.carrier).collect()
                };
                if !carried_high.is_empty() {
                    problems.push(Problem::new(
                        DECISIONS_FILE,
                        &location,
                        format!(
                            "a ruling on the whole place closed a carried rule rated High or \
                             Critical ({}). Rule each of those out by name",
                            carried_high
                                .iter()
                                .map(|s| s.as_str())
                                .collect::<Vec<_>>()
                                .join(", ")
                        ),
                        None,
                    ));
                }
            }
            _ => {}
        }
    }
    problems
}
