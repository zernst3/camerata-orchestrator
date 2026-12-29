//! Open questions and the Fixes (the client package's point 1).
//!
//! A row of [`OPEN_QUESTION_RULE`] is a doubt one part of the review noted and no later step
//! settled. Such rows share a rule id and nothing else: two of them are about unrelated files, so
//! they are never one change. Three things follow, and each has one place:
//!
//! * the merge ([`super::merge_fixes`]) leaves them out: a question takes no problem in and is
//!   folded into none. Each question is a Fix node of its own ([`fixes_of_questions`]), with an id
//!   that does not depend on a decision, like every Fix id;
//! * while nobody decided it, a question is no change to make ([`is_unsettled`]): it is on no Fix
//!   plan, Task or ticket and it stands under "Needs a decision", where it is counted;
//! * once the reviewer decided it, its Fix is an ordinary Fix with the question's own words.

use std::collections::BTreeMap;

use super::fixes::{fix_id_of, FixNode, FixPlace};
use super::{is_thrown_out_id, NodeLevel, ReviewTree};
use crate::ai_audit::OPEN_QUESTION_RULE;
use crate::onboard::Finding;

/// Whether the row is an open question of the review, decided or not.
pub(crate) fn is_question(rule_id: &str) -> bool {
    rule_id == OPEN_QUESTION_RULE
}

/// Whether a row of `rule_id` in `bucket` is a question nobody has settled. The bucket says it: a
/// question waits in "held" until somebody decides it
/// ([`crate::report_export::is_held_for_review`]).
pub(crate) fn is_unsettled(rule_id: &str, bucket: &str) -> bool {
    is_question(rule_id) && bucket == "held"
}

/// Whether every row of a rule group is a question. The engine never mixes them with other rows;
/// a group that does (a tree made by hand) is merged like any other.
pub(super) fn all_questions(rows: &[&Finding]) -> bool {
    !rows.is_empty() && rows.iter().all(|f| is_question(&f.rule_id))
}

/// One Fix for each question of the rule group `subgroup`. A group of one keeps the id it has
/// always had; of several, each is split from the Fix the group was, so a decision recorded on
/// that one still reads on each ([`ReviewTree::decision_ids_of`]).
pub(super) fn fixes_of_questions(subgroup: &str, rows: &[&Finding]) -> Vec<FixNode> {
    let members = vec![subgroup.to_string()];
    let whole = fix_id_of(&members);
    let node = |f: &Finding| FixNode {
        id: whole.clone(),
        members: members.clone(),
        places: vec![FixPlace {
            repo: f.repo.clone(),
            path: f.path.clone(),
            line: f.line,
        }],
        rules: vec![crate::rule_fit::grouping_rule_id(f).to_string()],
        ..FixNode::default()
    };
    if let [only] = rows {
        return vec![node(only)];
    }
    // By site key, so the order of the report changes nothing and one key is one Fix.
    let by_key: BTreeMap<&str, &Finding> = rows.iter().map(|f| (f.site_key.as_str(), *f)).collect();
    by_key
        .into_iter()
        .inspect(|_| tick())
        .map(|(key, f)| FixNode {
            id: fix_id_of(&[subgroup.to_string(), format!("question:{key}")]),
            repo: f.repo.clone(),
            split_from: whole.clone(),
            site_keys: vec![key.to_string()],
            ..node(f)
        })
        .collect()
}

/// One row looked at, for the scale test ([`super::work_count`]).
fn tick() {
    #[cfg(test)]
    super::work_count::tick(super::work_count::Site::TreeAssembly);
}

impl FixNode {
    /// Whether the Fix holds open questions and nothing else.
    pub(crate) fn is_of_questions(&self) -> bool {
        !self.rules.is_empty() && self.rules.iter().all(|r| is_question(r))
    }
}

impl ReviewTree {
    /// Whether a stored Fix holds a question together with something else: a tree stored before
    /// each question was a Fix of its own. The Fixes are then worked out again.
    pub(super) fn questions_share_a_fix(&self) -> bool {
        let with_a_question: Vec<&FixNode> = self
            .fixes
            .iter()
            .inspect(|_| tick())
            .filter(|fx| fx.rules.iter().any(|r| is_question(r)))
            .collect();
        if with_a_question.is_empty() {
            return false;
        }
        // The rows of a group, for a Fix that was never split and so names no site.
        let rows_of: BTreeMap<&str, usize> = self
            .nodes
            .iter()
            .inspect(|_| tick())
            .filter(|n| n.level == NodeLevel::Subgroup && !is_thrown_out_id(&n.id))
            .map(|n| (n.id.as_str(), n.members.len()))
            .collect();
        with_a_question.iter().any(|fx| {
            let rows = if fx.is_split() {
                fx.site_keys.len()
            } else {
                fx.members
                    .iter()
                    .map(|m| rows_of.get(m.as_str()).copied().unwrap_or(0))
                    .sum()
            };
            !fx.is_of_questions() || fx.members.len() > 1 || rows > 1
        })
    }
}
