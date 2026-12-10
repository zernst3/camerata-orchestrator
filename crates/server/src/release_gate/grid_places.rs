//! The gate's own places for the severity by effort matrix (#850). The producer builds the grid
//! from the PDF data's matrix through `report_export::problem_places` (`review_tree::places_of`);
//! the gate groups the package's rows here, with its own key ([`place_key_of`]) and its own class
//! ([`place_rank`]). A gate that borrowed the producer's grouping would make the same places as a
//! producer with a grouping bug, agree with the grid built from them, and so could not catch one.

use std::collections::BTreeMap;

use serde_json::Value;

use super::counts_check::{place_key_of, place_rank, severity_slot, text};
use crate::report_export::GridTagJson;

/// What a grid tag can name of a place: (repo, path, line, and for a whole-file place its rule).
/// A grid tag carries no advisory package, so two whole-file places of one rule in one lockfile
/// share this key; they stay two entries, never one.
pub(super) type TagKey = (String, String, String, String);

/// One place of the package's problem rows, as the grid sees it.
pub(super) struct GridPlace {
    pub tag_key: TagKey,
    /// The tier of the worst row at the place (`critical` | `high` | `medium` | `low`), as the
    /// All problems sheet and the grid's rows file it.
    pub severity: &'static str,
    /// Whether the place is for action: no held row and no unknown bucket, and a row in First,
    /// Next or Later. The grid holds these places and leaves out the others.
    pub for_action: bool,
}

/// The places of `rows` (the rows of `json/all-findings.json`): one for each gate key of a row
/// of a kind the All problems sheet lists, in key order.
pub(super) fn grid_places(rows: &[Value]) -> Vec<GridPlace> {
    let mut at: BTreeMap<(String, String, String, String), Vec<&Value>> = BTreeMap::new();
    for row in rows.iter().filter(|r| {
        crate::xlsx_export::ALL_PROBLEMS_SHEET_KINDS.contains(&text(r, "kind").as_str())
    }) {
        at.entry(place_key_of(row)).or_default().push(row);
    }
    at.into_iter()
        .map(|((repo, path, line, rule), members)| {
            let worst = members
                .iter()
                .map(|m| severity_slot(&text(m, "severity")))
                .min()
                .unwrap_or(3);
            let buckets: Vec<String> = members.iter().map(|m| text(m, "bucket")).collect();
            // The gate's key puts an advisory's package after the rule; a grid tag has no package.
            let rule = rule.split('\n').next().unwrap_or_default().to_string();
            GridPlace {
                tag_key: (repo, path, line, rule),
                severity: ["critical", "high", "medium", "low"][worst.min(3)],
                for_action: place_rank(&buckets) < 3,
            }
        })
        .collect()
}

/// The key of the place a grid tag names, as [`GridPlace::tag_key`] makes it.
pub(super) fn tag_key(tag: &GridTagJson) -> TagKey {
    let rule = if tag.line == 0 {
        tag.rule_id.clone()
    } else {
        String::new()
    };
    (
        tag.repo.clone(),
        tag.path.clone(),
        tag.line.to_string(),
        rule,
    )
}
