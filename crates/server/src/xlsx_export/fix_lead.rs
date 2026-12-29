//! The rule group a Fix is called by.
//!
//! A Fix can hold several rule groups. The review screen names it in its tree and the workbook in
//! its plan, its tickets and every line that points to it, so which group that is, is worked out
//! here once for both: the group with something still to fix whose worst row is the most severe,
//! then the first by id. A Fix with nothing left to do keeps a name from its other rows.
//!
//! A group whose own name says nothing is called by a rule: the one that the row heading the group
//! in that Fix counts under, never the drawer of the tree the row is kept in.

use std::collections::HashMap;

use super::{row_places, severity_rank, vocabulary};
use crate::dep_audit::DEP_AUDIT_RULE_ID;
use crate::onboard::Finding;
use crate::report_export::{
    citation_for_finding, classify, finding_key, prose_checks::client_text, provenance_tier_rank,
    ReviewedReport,
};
use crate::review_tree::{FixNode, GroupRole, NodeLevel, Standing, TreeNode};
use crate::rule_fit::grouping_rule_id;

/// What the rule of a dependency row is called.
pub(super) const DEPENDENCY_TITLE: &str = "Known vulnerable dependency";

/// What a Fix is called by.
pub(crate) struct Lead<'a> {
    /// The leading rule group.
    pub group: &'a TreeNode,
    /// The title of the rule that names the Fix when the group's own name says nothing; empty when
    /// the group has a name.
    pub rule_title: String,
    /// The headline of the open question the Fix is; empty for any other Fix. The group of a
    /// question holds unrelated questions, so its name is not the name of one of them.
    pub question: String,
}

impl Lead<'_> {
    /// The name of the Fix, with `label` as the name of its group.
    pub fn name(&self, label: &str) -> String {
        if self.question.is_empty() {
            vocabulary::name_of_fix(label, &self.rule_title)
        } else {
            self.question.clone()
        }
    }
}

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
        Standing::Accepted | Standing::Question | Standing::NoProblem => 1,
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
) -> HashMap<&'a str, Lead<'a>> {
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
    let leads: Vec<(&FixNode, &TreeNode)> = fixes
        .iter()
        .filter_map(|fix| {
            let lead = fix
                .members
                .iter()
                .filter_map(|m| nodes.get(m.as_str()).copied())
                .min_by_key(|n| (of(fix, &n.id), n.id.as_str()))?;
            Some((fix, lead))
        })
        .collect();

    // The rows of the groups that need the title of a rule, by group and repository.
    let nameless = |group: &TreeNode| vocabulary::group_name_says_nothing(&group.label);
    let mut rows: HashMap<&str, HashMap<&str, Vec<&Finding>>> = leads
        .iter()
        .filter(|(_, group)| nameless(group))
        .map(|(_, group)| (group.id.as_str(), HashMap::new()))
        .collect();
    if !rows.is_empty() {
        for f in &report.findings {
            let group = f.group_path.get(2).map(String::as_str);
            if let Some(by_repo) = group.and_then(|g| rows.get_mut(g)) {
                by_repo.entry(f.repo.as_str()).or_default().push(f);
            }
        }
    }
    let questions: HashMap<&str, &Finding> = report
        .findings
        .iter()
        .filter(|f| crate::review_tree::questions::is_question(&f.rule_id))
        .map(|f| (f.site_key.as_str(), f))
        .collect();
    leads
        .into_iter()
        .map(|(fix, group)| {
            let key = match fix.site_keys.as_slice() {
                [key] => Some(key.as_str()),
                _ => group.members.first().map(String::as_str),
            };
            let question = key
                .filter(|_| fix.is_of_questions())
                .and_then(|k| questions.get(k))
                .map(|f| crate::ai_audit::finding_headline(f))
                .unwrap_or_default();
            let own = rows.get(group.id.as_str()).map(|by_repo| {
                by_repo
                    .iter()
                    .filter(|(repo, _)| !fix.is_split() || **repo == fix.repo)
                    .flat_map(|(_, rows)| rows.iter().copied())
                    .collect::<Vec<_>>()
            });
            let rule_title = own.map_or_else(String::new, |own| {
                // A group with no row in the report has only the rule it stands under.
                let rule = heading_rule(&own, reviewed, corpus).unwrap_or_else(|| {
                    let rule = group.parent.as_deref().unwrap_or_default();
                    rule.strip_prefix("rule:").unwrap_or(rule)
                });
                if rule == DEP_AUDIT_RULE_ID {
                    DEPENDENCY_TITLE.to_string()
                } else {
                    super::rule_own_name(rule, corpus).0
                }
            });
            (
                fix.id.as_str(),
                Lead {
                    group,
                    rule_title,
                    question,
                },
            )
        })
        .collect()
}

/// The rule that the row heading `rows` counts under. The row is the one the workbook takes
/// (`subgroups`): among those with something left to do, the one the grouping put first, else the
/// first in the order the workbook lists rows in.
fn heading_rule<'a>(
    rows: &[&'a Finding],
    reviewed: &ReviewedReport,
    corpus: Option<&camerata_rules::RuleSet>,
) -> Option<&'a str> {
    let first = grouping_rule_id(rows.first()?);
    if rows.iter().all(|f| grouping_rule_id(f) == first) {
        return Some(first);
    }
    let head = rows.iter().min_by_key(|f| {
        let (left, severity) = weight(f, reviewed, corpus);
        (
            left,
            f.group_role != GroupRole::Primary,
            severity,
            provenance_tier_rank(&citation_for_finding(f, corpus).kind),
            (&f.repo, &f.path, f.line),
        )
    })?;
    Some(grouping_rule_id(head))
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
