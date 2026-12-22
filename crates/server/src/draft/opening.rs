//! The draft a project opens on when it has a finished saved inspection (#1556), and the rule
//! table it opens with (#1602).
//!
//! The Inspection screen's "Choose rules" table is the scan's `proposed_rules`, ticked per repo
//! from the draft's `repo_selection` (and each rule's option from `chosen`). An opening draft
//! used to carry the audit report as its scan, whose `proposed_rules` is the short list built from
//! the findings, the same for every repo, with nothing ticked. It now carries the whole rule
//! library for the report's stacks (the proposal a fresh scan shows) and each repo's selection
//! from the inspection's own record ([`crate::inspections::InspectionEntry::selected_rules`]).
//! A draft saved from the old opening is repaired when it is read ([`needs_rule_repair`]).

use crate::inspections::{InspectionEntry, OpeningRules};

use super::FROM_INSPECTION;

/// The key the screen keeps a single-repo selection under (`SINGLE_REPO_SELECTION_KEY` in the
/// app: a real `owner/repo` never holds a NUL, so it cannot collide with one).
pub const SINGLE_REPO_SELECTION_KEY: &str = "\u{0}__single_repo__";

/// The draft field holding the line shown above the rules table when the selection was rebuilt
/// from the inspection's record.
pub const RULE_SELECTION_NOTE: &str = "rule_selection_note";

/// The key the screen keeps a repo's option choice under (`chosen_key` in the app).
fn chosen_key(repo: &str, rule_id: &str) -> String {
    format!("{repo}\u{0}{rule_id}")
}

/// A project's saved inspection as the draft its screen opens on (#1556): the report is the
/// review (`audit`) exactly as saved, and the scan the screen shows (`scan`), with its proposed
/// rules replaced by the whole rule library for the report's stacks (#1602). The scan is
/// otherwise not trimmed: the screen judges a scan's shape (a scan with no findings, no file read
/// and a message reads as a refused one), so a trimmed copy could show a finished inspection as
/// "Scan blocked". Each repo's rule selection (`repo_selection`, and `chosen` for an option that
/// is not the rule's default) is the inspection's own. `inspection_id` goes in
/// [`FROM_INSPECTION`]. `audit_adopted` marks the review as the inspection's, not the operator's,
/// so a newer run of the same repos replaces it ([`super::DraftStore::adopt_audit`]).
pub fn draft_from_inspection(
    inspection_id: &str,
    report: &crate::onboard::ScanReport,
    opening: &OpeningRules,
) -> serde_json::Value {
    let audit = serde_json::to_value(report).unwrap_or(serde_json::Value::Null);
    let mut draft = serde_json::json!({
        "scan": audit.clone(),
        "audit": audit,
        "audit_adopted": true,
        FROM_INSPECTION: inspection_id,
    });
    seed_rules(&mut draft, &report.repos, opening);
    draft
}

/// Put `opening` into `draft`: the scan's proposed rules, each repo's selection, the option
/// chosen for each selected rule and the rebuilt line. Every other field of the draft is left as
/// it is.
fn seed_rules(draft: &mut serde_json::Value, repos: &[String], opening: &OpeningRules) {
    let Some(obj) = draft.as_object_mut() else {
        return;
    };
    if let Some(scan) = obj.get_mut("scan").and_then(|s| s.as_object_mut()) {
        scan.insert(
            "proposed_rules".to_string(),
            serde_json::to_value(&opening.proposed).unwrap_or_default(),
        );
    }
    // Each repo's selection, in the order the inspection recorded it. A repo it ran no rule on
    // still gets its (empty) entry, so the screen does not tick its recommended rules instead.
    let single = repos.len() <= 1;
    let mut selection = serde_json::Map::new();
    if !single {
        for repo in repos {
            selection.insert(repo.clone(), serde_json::json!([]));
        }
    }
    let mut chosen = obj
        .get("chosen")
        .and_then(|c| c.as_object())
        .cloned()
        .unwrap_or_default();
    for rule in &opening.selected {
        let key = if single {
            SINGLE_REPO_SELECTION_KEY.to_string()
        } else {
            rule.repo.clone()
        };
        let ids = selection
            .entry(key)
            .or_insert_with(|| serde_json::json!([]));
        if let Some(list) = ids.as_array_mut() {
            if !list.iter().any(|v| v.as_str() == Some(rule.id.as_str())) {
                list.push(serde_json::json!(rule.id));
            }
        }
        // The option whose directive the rule ran under, when the rule has options.
        let option = opening
            .proposed
            .iter()
            .find(|p| p.id == rule.id)
            .and_then(|p| p.options.iter().find(|o| o.directive == rule.directive));
        if let Some(option) = option {
            chosen.insert(
                chosen_key(&rule.repo, &rule.id),
                serde_json::json!(option.id),
            );
        }
    }
    obj.insert(
        "repo_selection".to_string(),
        serde_json::Value::Object(selection),
    );
    obj.insert("chosen".to_string(), serde_json::Value::Object(chosen));
    match crate::inspections::selected_rules::rebuilt_line(&opening.selected) {
        Some(line) => {
            obj.insert(RULE_SELECTION_NOTE.to_string(), serde_json::json!(line));
        }
        None => {
            obj.remove(RULE_SELECTION_NOTE);
        }
    }
}

/// Whether a saved draft opened from the inspection `entry_id` still carries the old opening's
/// rule table (#1602): its scan's proposed rules are the report's own short list built from the
/// findings (`shortlist`, the inspection report's `proposed_rules` ids), or no repo has a rule
/// ticked. Such a draft is repaired ([`repair_rule_selection`]). A draft the operator's own scan
/// began, or one opened from another inspection, is never touched.
pub fn needs_rule_repair(draft: &serde_json::Value, entry_id: &str, shortlist: &[String]) -> bool {
    if draft.get(FROM_INSPECTION).and_then(|v| v.as_str()) != Some(entry_id) {
        return false;
    }
    let shown: Vec<&str> = draft
        .get("scan")
        .and_then(|s| s.get("proposed_rules"))
        .and_then(|r| r.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|r| r.get("id").and_then(|i| i.as_str()))
                .collect()
        })
        .unwrap_or_default();
    let nothing_ticked = draft
        .get("repo_selection")
        .and_then(|s| s.as_object())
        .is_none_or(|m| {
            m.values()
                .all(|v| v.as_array().is_none_or(|a| a.is_empty()))
        });
    shown
        .iter()
        .copied()
        .eq(shortlist.iter().map(String::as_str))
        || nothing_ticked
}

/// Repair a saved draft opened from an inspection ([`needs_rule_repair`]): its scan's proposed
/// rules, each repo's selection and the chosen options are set from `opening`, and everything
/// else the operator did (the review, its log, the view) is kept. `true` when the draft changed.
pub fn repair_rule_selection(
    draft: &mut serde_json::Value,
    entry: &InspectionEntry,
    opening: &OpeningRules,
) -> bool {
    let before = draft.clone();
    let repos: Vec<String> = draft
        .get("scan")
        .and_then(|s| s.get("repos"))
        .and_then(|r| serde_json::from_value(r.clone()).ok())
        .unwrap_or_else(|| entry.report.repos.clone());
    seed_rules(draft, &repos, opening);
    *draft != before
}
