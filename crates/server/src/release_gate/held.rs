//! Rows held for a ruling of their own that the reviewer's overlay produces (review-tree design
//! 5.3 and A12 item 2).
//!
//! - [`merged_without_decision`] (`CheckId::MergedWithoutDecision`): a merge is a decision with a
//!   reason, so every merged row in the package must have the decision record behind it, and every
//!   group decision must have written the per-site record of each site it covers. A pointer with
//!   no record is a claim nobody made; a group decision missing a member's record would hide a
//!   site nobody looked at behind a ruling that does not name it.
//! - [`restored_without_decision`] (`CheckId::RestoredWithoutDecision`): a finding the engine
//!   threw out and the reviewer put back is held until the reviewer decides it. The restore is
//!   not a ruling.
//! - [`split_out_without_decision`] (`CheckId::SplitOutWithoutDecision`): a problem split out of
//!   one the reviewer ruled out is held until it has a decision of its own; the ruling on the
//!   first did not cover it, and a group decision never does.
//!
//! The evidence-unverified check of design 5.3 (`EvidenceUnverifiedWithoutDecision`) is NOT
//! repeated here: [`super::evidence::unverified_without_decision`] (`CheckId::EvidenceUnverified`,
//! M5) already refuses every `evidence_unverified` row that carries no decision, which is exactly
//! that check.
//!
//! The merge check reads the package itself: the merged rows of `json/inspection.json` and the records of
//! `json/decisions.json`, so what is checked is what the client receives. They are mechanical and hard.

use std::collections::HashSet;

use serde::Deserialize;

use super::evidence::ReviewerDecisions;
use super::reading::{count, json_of, Rows, Work};
use super::Problem;
use crate::engine_discard::ENGINE_RESTORED_CAPTURE;
use crate::onboard::Finding;
use crate::report_export::decisions_file::{DecisionRowJson, DECISIONS_FILE};
use crate::report_export::unfold::UNFOLDED_FROM_CAPTURE;
use camerata_api_types::package_paths::DECISIONS_JSON;
use camerata_api_types::package_paths::INSPECTION_JSON;

/// One problem per merged row that has no decision record naming it, that state and a reason,
/// and one per site a live group decision covers that has no per-site record. Read from the
/// package's own files: the merged rows of `json/inspection.json` and the records of `json/decisions.json`.
/// A merged row is one whose `merged_into` names the row it points to.
pub fn merged_without_decision_in_archive(
    entries: &std::collections::BTreeMap<String, Vec<u8>>,
) -> Vec<Problem> {
    let mut problems = Vec::new();
    // A check that cannot read its evidence refuses (fail closed): an absent, unparseable or
    // malformed file is one problem naming it, never "no merged rows, nothing to check".
    let unreadable = |file: &str, why: &str| {
        Problem::new(
            file,
            "merge check",
            format!(
                "the merge check cannot read {file} ({why}), so it cannot confirm that every \
                 merged row has its decision. Rebuild the package"
            ),
            None,
        )
    };
    let rows = match entries.get(INSPECTION_JSON) {
        None => {
            problems.push(unreadable(INSPECTION_JSON, "it is absent"));
            Rows::default()
        }
        Some(bytes) => match json_of(bytes) {
            Err(_) => {
                problems.push(unreadable(INSPECTION_JSON, "it does not parse"));
                Rows::default()
            }
            Ok(v) if v["findings"].is_array() => Rows::under(v, "findings"),
            Ok(_) => {
                problems.push(unreadable(INSPECTION_JSON, "its findings are not a list"));
                Rows::default()
            }
        },
    };
    let records: Vec<DecisionRowJson> = match entries.get(DECISIONS_FILE) {
        None => {
            problems.push(unreadable(DECISIONS_FILE, "it is absent"));
            Vec::new()
        }
        Some(bytes) => match json_of(bytes) {
            Err(_) => {
                problems.push(unreadable(DECISIONS_FILE, "it does not parse"));
                Vec::new()
            }
            Ok(v) if !v["decisions"].is_array() => {
                problems.push(unreadable(DECISIONS_FILE, "its decisions are not a list"));
                Vec::new()
            }
            Ok(v) => match Vec::<DecisionRowJson>::deserialize(&v["decisions"]) {
                Ok(records) => records,
                Err(_) => {
                    problems.push(unreadable(DECISIONS_FILE, "a decision record is malformed"));
                    Vec::new()
                }
            },
        },
    };

    let merges = Merges::of(&records);
    for row in rows.iter() {
        let target = row["merged_into"].as_str().unwrap_or_default();
        if target.is_empty() {
            continue;
        }
        let id = row["site_id"].as_str().unwrap_or_default();
        if !merges.back(id, target) {
            problems.push(Problem::new(
                INSPECTION_JSON,
                format!(
                    "{} line {}",
                    row["path"].as_str().unwrap_or_default(),
                    row["line"]
                ),
                format!(
                    "this finding exports as \"{}\" but {DECISIONS_JSON} holds no merge decision \
                     with a reason for it. Merge it again, with the reason",
                    row["disposition_label"]
                        .as_str()
                        .or_else(|| row["status"].as_str())
                        .unwrap_or("merged")
                ),
                row["rule_id"].as_str().map(str::to_string),
            ));
        }
    }

    // Every live group decision has one per-site record for each site it covers. A per-site
    // record the reviewer revoked on its own (an undo of one site of a batch) is still a record:
    // the site was accounted for, and it is simply undecided again.
    for gap in group_decision_gaps(&records) {
        problems.push(Problem::new(
            DECISIONS_FILE,
            format!("group decision {} on {}", gap.decision_id, gap.node_id),
            format!(
                "the group decision covers a site with no record of its own for it ({}). \
                 Decide the group again so every site it covers holds the decision",
                gap.site_id
            ),
            None,
        ));
    }
    // A closing ruling at a place closed what it says it was about (#333).
    problems.extend(ruling_scope::place_ruling_problems(entries, &records));
    problems
}

/// The merges a reviewer decided. The archive check and the review screen's export panel both ask
/// here whether a merged row has its decision.
pub(crate) struct Merges<'a>(HashSet<(&'a str, &'a str)>);

impl<'a> Merges<'a> {
    /// The merges of `records`: each live site-scope record of the state `merged_into` that has a
    /// reason, by the row it names and the target.
    pub(crate) fn of(records: &'a [DecisionRowJson]) -> Self {
        count(Work::RowCompared, records.len());
        Self(
            records
                .iter()
                .filter(|d| {
                    !d.revoked && d.scope == "site" && d.state == "merged_into" && d.has_reason
                })
                .map(|d| (d.site_id.as_str(), d.merged_into.as_str()))
                .collect(),
        )
    }

    /// Whether a merged row (the row `site_id`, merged into `target`) has the decision behind it.
    pub(crate) fn back(&self, site_id: &str, target: &str) -> bool {
        self.0.contains(&(site_id, target))
    }
}

/// One site a live group decision covers that has no per-site record of its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct GroupDecisionGap {
    pub decision_id: String,
    pub node_id: String,
    /// The site's id ([`crate::report_export::site_id`]).
    pub site_id: String,
}

/// Every site a live group decision covers that holds no per-site record, in record order.
pub(crate) fn group_decision_gaps(records: &[DecisionRowJson]) -> Vec<GroupDecisionGap> {
    let own_records: HashSet<(&str, &str)> = records
        .iter()
        .filter(|d| d.scope == "site")
        .map(|d| (d.inherited_from.as_str(), d.site_id.as_str()))
        .collect();
    count(Work::RowCompared, records.len());
    let mut gaps = Vec::new();
    for node in records.iter().filter(|d| d.scope == "node" && !d.revoked) {
        for covered in &node.applies_to {
            if !own_records.contains(&(node.id.as_str(), covered.as_str())) {
                gaps.push(GroupDecisionGap {
                    decision_id: node.id.clone(),
                    node_id: node.node_id.clone(),
                    site_id: covered.clone(),
                });
            }
        }
    }
    gaps
}

/// The rows the reviewer restored after the engine threw them out that `decisions` has not
/// decided since: what [`restored_without_decision`] refuses, as rows.
pub fn undecided_restored<'a>(
    findings: &'a [Finding],
    decisions: &'a dyn ReviewerDecisions,
) -> impl Iterator<Item = &'a Finding> {
    findings
        .iter()
        .filter(|f| f.captures.contains_key(ENGINE_RESTORED_CAPTURE))
        .filter(|f| !decisions.has_decision(f))
}

/// The problems split out of one the reviewer ruled out ([`UNFOLDED_FROM_CAPTURE`]) that
/// `decisions` has not decided: what [`split_out_without_decision`] refuses, as rows. A group
/// decision never counts as the problem's own decision ([`crate::decisions::held_keys`]).
pub fn undecided_split_out<'a>(
    findings: &'a [Finding],
    decisions: &'a dyn ReviewerDecisions,
) -> impl Iterator<Item = &'a Finding> {
    findings
        .iter()
        .filter(|f| f.captures.contains_key(UNFOLDED_FROM_CAPTURE))
        .filter(|f| !decisions.has_decision(f))
}

/// One problem per problem split out of a ruled-out one that `decisions` has not decided.
pub fn split_out_without_decision(
    findings: &[Finding],
    decisions: &dyn ReviewerDecisions,
) -> Vec<Problem> {
    undecided_split_out(findings, decisions)
        .map(|f| {
            Problem::new(
                INSPECTION_JSON,
                format!("{} line {}", f.path, f.line),
                "this problem was grouped with one the reviewer ruled out, so it was split out \
                 into a problem of its own, and no reviewer decision is recorded for it. Open it, \
                 then confirm it, correct it or mark it a false positive",
                Some(f.rule_id.clone()),
            )
        })
        .collect()
}

/// One problem per row the reviewer restored after the engine threw it out that `decisions` has
/// not decided since.
pub fn restored_without_decision(
    findings: &[Finding],
    decisions: &dyn ReviewerDecisions,
) -> Vec<Problem> {
    undecided_restored(findings, decisions)
        .map(|f| {
            Problem::new(
                INSPECTION_JSON,
                format!("{} line {}", f.path, f.line),
                "the engine threw this finding out and the reviewer put it back, and no reviewer \
                 decision is recorded for it since. Open it, then confirm it, correct it or mark \
                 it a false positive",
                Some(f.rule_id.clone()),
            )
        })
        .collect()
}

#[cfg(test)]
mod fixes_tests;
mod ruling_scope;
#[cfg(test)]
mod ruling_scope_tests;
