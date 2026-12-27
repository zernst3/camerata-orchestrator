//! A closing ruling at a place closes what it says it was about (#333).
//!
//! Read from the package's own files: the place records of `json/decisions.json` (their
//! `ruling_scope`, `applies_to` and `carrier`) and the severities of the rows in
//! `json/inspection.json` and `json/false-positives.json`.
//!
//! * A `this_rule` ruling on a place closes only the rule it names: a record of one that covers
//!   more than one row is a problem.
//! * A `whole_place` ruling is never made over a rule rated High or Critical, the head included
//!   (owner ruling 2026-11-30): a record that covers such a row, or names such a head, is a
//!   problem.
//!
//! A legacy record (no `ruling_scope`) and a ruling that closes nothing are not checked here.

use std::collections::{BTreeMap, HashMap};

use super::super::reading::{json_of, Rows};
use super::super::Problem;
use crate::report_export::decisions_file::{DecisionRowJson, DECISIONS_FILE};
use crate::review_tree::PLACE_PREFIX;
use camerata_api_types::package_paths::{FALSE_POSITIVES_JSON, INSPECTION_JSON};

/// The severity of every row the package prints, by its site id.
fn severities(entries: &BTreeMap<String, Vec<u8>>) -> HashMap<String, String> {
    let rows_of = |name: &str| -> Rows {
        match entries.get(name).and_then(|b| json_of(b).ok()) {
            None => Rows::default(),
            Some(doc) if doc.is_array() => Rows::of(doc),
            Some(doc) if doc["findings"].is_array() => Rows::under(doc, "findings"),
            Some(doc) => Rows::under(doc, "rows"),
        }
    };
    let (inspected, ruled_out) = (rows_of(INSPECTION_JSON), rows_of(FALSE_POSITIVES_JSON));
    inspected
        .iter()
        .chain(ruled_out.iter())
        .filter_map(|r| {
            let id = r["site_id"].as_str()?.to_string();
            let severity = r["severity"].as_str().unwrap_or_default().to_string();
            Some((id, severity))
        })
        .collect()
}

fn is_high_or_critical(severity: &str) -> bool {
    crate::decisions::routes::whole_place_blocked(severity)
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
                // Owner ruling 2026-11-30: never a ruling on the whole place that closes a rule
                // rated High or Critical, nor one at a place whose carrier is so rated.
                let mut blocked: Vec<&String> = r
                    .applies_to
                    .iter()
                    .filter(|id| severity.get(*id).is_some_and(|s| is_high_or_critical(s)))
                    .collect();
                if !r.carrier.is_empty()
                    && !blocked.contains(&&r.carrier)
                    && severity
                        .get(&r.carrier)
                        .is_some_and(|s| is_high_or_critical(s))
                {
                    blocked.push(&r.carrier);
                }
                if !blocked.is_empty() {
                    problems.push(Problem::new(
                        DECISIONS_FILE,
                        &location,
                        format!(
                            "a ruling on the whole place is never made over a rule rated High or \
                             Critical, the carrier included ({}). Decide each of those rules on \
                             its own",
                            blocked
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
