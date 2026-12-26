//! The rule group a Fix is called by.
//!
//! A Fix can hold several rule groups. The review screen names it in its tree and the workbook in
//! its plan, its tickets and every line that points to it, so which group that is, is worked out
//! here once for both: the group with something still to fix whose worst row is the most severe,
//! then the first by id. A Fix with nothing left to do keeps a name from its other rows.

use std::collections::HashMap;

use super::{row_places, severity_rank, vocabulary};
use crate::onboard::Finding;
use crate::report_export::{classify, finding_key, prose_checks::client_text, ReviewedReport};
use crate::review_tree::{FixNode, NodeLevel, Standing, TreeNode};

/// How strongly a rule group names its Fix, the smallest first: what is left to do there, then the
/// worst severity among those rows.
type Weight = (u8, u8);

/// A group none of whose rows is in the report.
const NO_ROW: Weight = (3, u8::MAX);

fn weight(
    f: &Finding,
    reviewed: &ReviewedReport,
    corpus: Option<&camerata_rules::RuleSet>,
) -> Weight {
    let wire = reviewed.dispositions().get(&finding_key(f));
    let ruled_out = wire.is_some_and(|d| d.state == "FalsePositive");
    let disposition = (!ruled_out).then(|| classify(f, wire));
    let standing = row_places(f, ruled_out, disposition).standing;
    let left = match standing {
        Standing::ToDo => 0,
        Standing::Accepted | Standing::NoProblem => 1,
        Standing::RuledOut => 2,
    };
    let severity = crate::severity_bounds::bounded_severity(f, corpus);
    (left, severity_rank(&severity))
}

/// The leading rule group of each of `fixes`, by the Fix's id. A Fix none of whose rule groups is
/// in the tree has none.
pub(crate) fn leading_groups<'a>(
    reviewed: &'a ReviewedReport,
    fixes: &'a [FixNode],
    corpus: Option<&camerata_rules::RuleSet>,
) -> HashMap<&'a str, &'a TreeNode> {
    let report = reviewed.report();
    let Some(tree) = report.tree.as_ref() else {
        return HashMap::new();
    };
    let nodes: HashMap<&str, &TreeNode> = tree
        .nodes
        .iter()
        .filter(|n| n.level == NodeLevel::Subgroup)
        .map(|n| (n.id.as_str(), n))
        .collect();
    // Only a Fix with several groups has a choice, so only their rows are read, each once.
    let mut weights: HashMap<&str, HashMap<&str, Weight>> = HashMap::new();
    for m in fixes
        .iter()
        .filter(|fix| fix.members.len() > 1)
        .flat_map(|fix| &fix.members)
    {
        weights.entry(m.as_str()).or_default();
    }
    if !weights.is_empty() {
        for f in &report.findings {
            let group = f.group_path.get(2).map(String::as_str);
            let Some(by_repo) = group.and_then(|g| weights.get_mut(g)) else {
                continue;
            };
            let own = weight(f, reviewed, corpus);
            let kept = by_repo.entry(f.repo.as_str()).or_insert(NO_ROW);
            *kept = own.min(*kept);
        }
    }
    let of = |fix: &FixNode, group: &str| {
        weights
            .get(group)
            .into_iter()
            .flatten()
            .filter(|(repo, _)| !fix.is_split() || **repo == fix.repo)
            .map(|(_, w)| *w)
            .min()
            .unwrap_or(NO_ROW)
    };
    fixes
        .iter()
        .filter_map(|fix| {
            let lead = fix
                .members
                .iter()
                .filter_map(|m| nodes.get(m.as_str()).copied())
                .min_by_key(|n| (of(fix, &n.id), n.id.as_str()))?;
            Some((fix.id.as_str(), lead))
        })
        .collect()
}

/// The title of the rule `group` stands under.
pub(crate) fn rule_title(group: &TreeNode, corpus: Option<&camerata_rules::RuleSet>) -> String {
    let rule = group.parent.as_deref().unwrap_or_default();
    super::rule_own_name(rule.strip_prefix("rule:").unwrap_or(rule), corpus).0
}

/// The name of a group as a client file may print it: one the prose checks withhold is only "Fix".
pub(super) fn client_label(group: &TreeNode) -> String {
    let label = client_text("label", &group.label);
    if label.flags.is_empty() {
        label.text
    } else {
        vocabulary::H_FIX.to_string()
    }
}
