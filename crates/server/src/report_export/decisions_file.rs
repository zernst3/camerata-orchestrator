//! The package's `json/decisions.json` and Decisions sheet (design 5.3 and WO9).
//!
//! Every decision record the report was reviewed with, as the client package states it: which
//! site or tree node it is on, what was ruled, which sites a group decision covers and which
//! per-site records it wrote. The release gate reads this file, not the records the package was
//! built from, to check that a merge has its decision and a group decision has one record per
//! site ([`crate::release_gate::held`]).
//!
//! Reviewer text stays in the store. A record says only THAT a reason was recorded
//! (`has_reason`). In this file the reason itself is printed for a false positive, and for an
//! accepted risk once the client has confirmed it ("Accepted risk: <reason>", design 5.4). Other
//! files of the package print a proposed risk's reason before that, as the reviewer's proposed
//! rationale. It is printed in the client files' punctuation
//! ([`crate::report_export::client_prose`]), and the store keeps what was typed. A reviewer's name and the time are never printed.

use camerata_api_types::decisions::{Decision, DecisionState, Scope};
use serde::{Deserialize, Serialize};

use super::{site_id, ReviewedReport};

/// One decision record as the package prints it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DecisionRowJson {
    pub id: String,
    /// `site` or `node`.
    pub scope: String,
    /// The site's id ([`site_id`]); empty on a node record.
    pub site_id: String,
    /// The tree node a group decision was made on; empty on a site record.
    pub node_id: String,
    /// `confirmed`, `ignored`, `false_positive`, `tech_debt_now`, `tech_debt_later`,
    /// `merged_into`, `engine_restored` or `severity_set` (the reviewer changed the row's
    /// severity themselves; the edit is the row's decision).
    pub state: String,
    /// The [`site_id`] of the row a merge points to; empty for any other state.
    pub merged_into: String,
    /// Node record: the [`site_id`] of every site the decision covers.
    pub applies_to: Vec<String>,
    /// The id of the group decision a per-site record was written by; empty otherwise.
    pub inherited_from: String,
    /// A reason was recorded.
    pub has_reason: bool,
    /// The reason, only where the client already sees it; empty otherwise.
    pub reason: String,
    pub confirmed_by_client: bool,
    /// The record was undone. It stays in the file: the record that was undone is part of the
    /// history of the ruling.
    pub revoked: bool,
    /// A ruling on the standard of a rule with options: the rule. Empty on every other record.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub rule_id: String,
    /// A ruling that set a standard: the option's label. Empty otherwise.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub option_label: String,
    /// A closing ruling (False positive or Ignored): what it was about. `this_rule` closes only
    /// the rule it names, so other rules at its place stay open; `whole_place` says nothing is
    /// wrong at the place for any rule. Absent on a record that closes nothing and on one written
    /// before the field existed.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub ruling_scope: String,
    /// A closing ruling on a place (`place:<id>`): the [`site_id`] of the row that headed the
    /// place when the ruling was made (the stored carrier, or the promoted row once the carrier
    /// was ruled out by name: [`crate::review_tree::PlaceNode::head_when`], the head the decision
    /// route checked the ruling against). The gate reads it to check that no whole-place ruling
    /// was made at a place headed by a rule rated High or Critical. Empty on every other record.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub carrier: String,
}

/// The name of a ruling scope in the file.
pub fn ruling_scope_name(scope: camerata_api_types::decisions::RulingScope) -> &'static str {
    use camerata_api_types::decisions::RulingScope;
    match scope {
        RulingScope::ThisRule => "this_rule",
        RulingScope::WholePlace => "whole_place",
    }
}

/// The state of a ruling that set the convention of a rule.
pub const STANDARD_SET: &str = "standard_set";
/// The state of a ruling that left a rule's choice to the client.
pub const STANDARD_LEFT_TO_CLIENT: &str = "left_to_client";

/// The state's name in the file.
pub fn state_name(state: &DecisionState) -> &'static str {
    match state {
        DecisionState::Confirmed => "confirmed",
        DecisionState::Ignored => "ignored",
        DecisionState::FalsePositive => "false_positive",
        DecisionState::TechDebtNow => "tech_debt_now",
        DecisionState::TechDebtLater => "tech_debt_later",
        DecisionState::MergedInto(_) => "merged_into",
        DecisionState::EngineRestored => "engine_restored",
    }
}

fn row_of(d: &Decision) -> DecisionRowJson {
    let confirmed_by_client = d.confirmed_by_client.is_some();
    let (scope, site, node) = match &d.scope {
        Scope::Site => ("site", site_id(&d.key), String::new()),
        Scope::Node(node) => ("node", String::new(), node.clone()),
    };
    // The reasons this file prints: a false positive's, and an accepted risk's once the client has
    // confirmed it. A ruling the reviewer undid is no longer one the client reads: its
    // reason is reviewer text for nothing, so the record keeps `has_reason` and prints none.
    let shown = match &d.state {
        DecisionState::FalsePositive => true,
        DecisionState::Ignored => confirmed_by_client,
        _ => false,
    };
    DecisionRowJson {
        id: d.id.clone(),
        scope: scope.to_string(),
        site_id: site,
        node_id: node,
        state: state_name(&d.state).to_string(),
        merged_into: match &d.state {
            DecisionState::MergedInto(target) => site_id(target),
            _ => String::new(),
        },
        applies_to: d.applies_to.iter().map(|k| site_id(k)).collect(),
        inherited_from: d.inherited_from.clone().unwrap_or_default(),
        has_reason: !d.reason.trim().is_empty(),
        reason: if shown && d.is_active() {
            crate::client_text::without_code_marks(&crate::report_export::client_prose(
                d.reason.trim(),
            ))
            .into_owned()
        } else {
            String::new()
        },
        confirmed_by_client,
        revoked: !d.is_active(),
        rule_id: String::new(),
        option_label: String::new(),
        ruling_scope: d
            .ruling_scope
            .filter(|_| d.state.is_closing())
            .map(ruling_scope_name)
            .unwrap_or_default()
            .to_string(),
        carrier: String::new(),
    }
}

/// One live ruling on a standard as the package prints it (convention model design, section 5):
/// the rule and the option's label. The reviewer's name and the time are not printed, like every
/// other record of this file.
fn standard_row(
    r: &camerata_api_types::decisions::StandardRuling,
    reviewed: &ReviewedReport,
) -> DecisionRowJson {
    use camerata_api_types::decisions::StandardChoice;
    let (state, label) = match &r.choice {
        StandardChoice::Accept { option_id } => (
            STANDARD_SET,
            reviewed
                .report()
                .conventions
                .iter()
                .filter(|c| c.repo == r.repo && c.rule_id.eq_ignore_ascii_case(&r.rule_id))
                .flat_map(|c| c.options.iter())
                .find(|o| &o.option_id == option_id)
                .map_or_else(|| option_id.clone(), |o| o.label.clone()),
        ),
        StandardChoice::LeaveToClient => (STANDARD_LEFT_TO_CLIENT, String::new()),
    };
    DecisionRowJson {
        id: r.id.clone(),
        scope: "rule".to_string(),
        state: state.to_string(),
        has_reason: !r.reason.trim().is_empty(),
        rule_id: r.rule_id.clone(),
        option_label: label,
        ..DecisionRowJson::default()
    }
}

/// The state a severity edit is recorded under.
pub const SEVERITY_SET: &str = "severity_set";

/// A severity edit the reviewer made on a row, as the package records it: the row's decision.
fn severity_edit_row(n: usize, e: &super::AppliedEdit) -> DecisionRowJson {
    DecisionRowJson {
        // Edit ids are structured data of the findings files only, never of the decisions file:
        // the record is numbered in its own series.
        id: format!("severity-set-{n:06}"),
        scope: "site".to_string(),
        site_id: site_id(&e.key),
        state: SEVERITY_SET.to_string(),
        has_reason: e.has_reason,
        ..DecisionRowJson::default()
    }
}

/// Every record `reviewed` was reviewed with, revoked ones included, in the order they were
/// written, then one record per severity edit the reviewer made on a row: the edit is that row's
/// decision (Zach, 2026-11-20), so the package says so. The reason stays in the store.
pub fn decision_rows(reviewed: &ReviewedReport) -> Vec<DecisionRowJson> {
    let tree = reviewed.report().tree.as_ref();
    let history = reviewed.all_records();
    let mut rows: Vec<DecisionRowJson> = history
        .iter()
        .enumerate()
        .map(|(at, d)| {
            let mut row = row_of(d);
            if let (Scope::Node(node), true, Some(tree)) = (&d.scope, d.state.is_closing(), tree) {
                if let Some(place) = tree
                    .place(node)
                    .filter(|_| node.starts_with(crate::review_tree::PLACE_PREFIX))
                {
                    // The row that headed the place when the ruling was made: the head the
                    // decision route checked it against (`PlaceNode::head_when`), the stored
                    // carrier or, once that was ruled out by name, the promoted row.
                    row.carrier = site_id(place.head_when(history, at));
                }
            }
            row
        })
        .collect();
    rows.extend(
        reviewed
            .applied_edits()
            .iter()
            .filter(|e| e.field == camerata_api_types::edits::EditField::Severity)
            .enumerate()
            .map(|(i, e)| severity_edit_row(i + 1, e)),
    );
    rows.extend(
        reviewed
            .standards()
            .iter()
            .map(|r| standard_row(r, reviewed)),
    );
    rows
}

/// The file's path in the package.
pub use camerata_api_types::package_paths::DECISIONS_JSON as DECISIONS_FILE;

/// The bytes of `json/decisions.json`.
pub fn decisions_json(reviewed: &ReviewedReport) -> anyhow::Result<Vec<u8>> {
    let mut bytes = serde_json::to_vec_pretty(&serde_json::json!({
        "decisions": decision_rows(reviewed),
    }))?;
    bytes.push(b'\n');
    Ok(bytes)
}
