//! The sub-groups the reviewer moves sites to (review UI spec, the split form), put into the tree
//! after it is built.
//!
//! A group is known to a person by its printed name, so one rule never has two groups of one name
//! (#1839): a site moved to a name goes to the group of the rule that already prints it, be it the
//! engine's or one another move made. Only a name no group has makes a new one.

use std::collections::{HashMap, HashSet};

use super::client_prose;
use crate::onboard::Finding;
use crate::review_tree::{fix_id_of, NodeLevel, ReviewTree, TextSource, TreeNode, FIX_PREFIX};

/// One site moved to a sub-group by a Subgroup edit.
#[derive(Debug, Clone)]
pub(super) struct SplitMove {
    pub(super) key: String,
    /// The name as the reviewer typed it: the id of a new group is made from it.
    pub(super) typed: String,
    /// The name as the client's files print it.
    pub(super) label: String,
}

/// A group name as the client's files print it.
pub(crate) fn printed_label(typed: &str) -> String {
    client_prose(typed.trim()).trim().to_string()
}

/// Whether `node` is a group under `rule_node` that prints as `label`.
fn has_label(node: &TreeNode, rule_node: &str, label: &str) -> bool {
    node.level == NodeLevel::Subgroup
        && node.parent.as_deref() == Some(rule_node)
        && printed_label(&node.label) == label
}

/// Whether a live decision is saved on the group `id`: on the group itself, or on the Fix it makes
/// alone. `decided` are the ids of the nodes with one.
fn is_decided(id: &str, decided: &HashSet<&str>) -> bool {
    let fix = format!("{FIX_PREFIX}{}", fix_id_of(&[id.to_string()]));
    decided.contains(id) || decided.contains(fix.as_str())
}

/// The id of the group each move goes to, by the moved site's key.
///
/// A name that has a decision of its own saved keeps its own group, or the decision would be about
/// nothing. Otherwise the site goes to the group that already prints the name: one with a decision
/// first, then the engine's, then the one of the first move to it.
fn targets(
    tree: &ReviewTree,
    moves: &[(&SplitMove, String)],
    decided: &HashSet<&str>,
) -> HashMap<String, String> {
    let mut by_name: HashMap<(&str, &str), String> = HashMap::new();
    for (m, rule_node) in moves {
        let name = (rule_node.as_str(), m.label.as_str());
        if by_name.contains_key(&name) {
            continue;
        }
        let of_the_name = moves
            .iter()
            .filter(|(other, parent)| parent == rule_node && other.label == m.label);
        let mut own = of_the_name.map(|(other, _)| split_subgroup_id(rule_node, &other.typed));
        let first = own.clone().next().unwrap_or_default();
        let made = || {
            let nodes = tree.nodes.iter();
            let made = nodes.filter(|n| has_label(n, rule_node, &m.label));
            made.map(|n| n.id.clone())
        };
        let id = made()
            .find(|id| is_decided(id, decided))
            .or_else(|| own.find(|id| is_decided(id, decided)))
            .or_else(|| made().next())
            .unwrap_or(first);
        by_name.insert(name, id);
    }
    moves
        .iter()
        .map(|(m, rule_node)| {
            let own = split_subgroup_id(rule_node, &m.typed);
            let id = if is_decided(&own, decided) {
                own
            } else {
                by_name[&(rule_node.as_str(), m.label.as_str())].clone()
            };
            (m.key.clone(), id)
        })
        .collect()
}

/// Move the split sites to the sub-groups they were moved to, as a post-pass over the built tree.
/// One sub-group per (rule node, printed name): a new one's members are the moved sites, it keeps
/// the kind of the sub-group they left, and its cause is its label (the reviewer's reason stays on
/// the edit record and reaches no output). A sub-group left with no site is removed. No site is
/// lost or added. `decided` are the ids of the nodes with a live decision.
pub(super) fn apply_splits(
    tree: &mut ReviewTree,
    rows: &mut [Finding],
    moves: &[SplitMove],
    decided: &HashSet<&str>,
) {
    // The later split of a site wins.
    let mut last: HashMap<&str, &SplitMove> = HashMap::new();
    for m in moves {
        last.insert(m.key.as_str(), m);
    }
    let holder = |tree: &ReviewTree, key: &str| {
        let holds = |n: &TreeNode| {
            n.level == NodeLevel::Subgroup && n.members.iter().any(|member| member == key)
        };
        tree.nodes.iter().position(holds)
    };
    // In the order the moves were made, so a group's first move names it.
    let live: Vec<(&SplitMove, String)> = moves
        .iter()
        .filter(|m| std::ptr::eq(last[m.key.as_str()], *m))
        .filter_map(|m| {
            let from = &tree.nodes[holder(tree, &m.key)?];
            Some((m, from.parent.clone()?))
        })
        .collect();
    let targets = targets(tree, &live, decided);
    let mut keys: Vec<&str> = live.iter().map(|(m, _)| m.key.as_str()).collect();
    keys.sort_unstable();
    for key in keys {
        let m = last[key];
        let Some(from_at) = holder(tree, key) else {
            continue;
        };
        let from = tree.nodes[from_at].clone();
        let (Some(parent), Some(id)) = (from.parent.clone(), targets.get(key).cloned()) else {
            continue;
        };
        if id == from.id {
            continue;
        }
        if let Some(n) = tree.nodes.iter_mut().find(|n| n.id == from.id) {
            n.members.retain(|k| k != key);
            n.outliers.retain(|o| o.key != key);
        }
        let moved_outliers: Vec<_> = from
            .outliers
            .iter()
            .filter(|o| o.key == key)
            .cloned()
            .collect();
        match tree.nodes.iter_mut().find(|n| n.id == id) {
            Some(existing) => {
                existing.members.push(key.to_string());
                existing.members.sort();
                existing.outliers.extend(moved_outliers);
            }
            None => {
                let at = tree
                    .nodes
                    .iter()
                    .rposition(|n| n.parent.as_deref() == Some(parent.as_str()))
                    .map_or(from_at + 1, |p| p + 1);
                tree.nodes.insert(
                    at,
                    TreeNode {
                        id: id.clone(),
                        level: NodeLevel::Subgroup,
                        parent: Some(parent.clone()),
                        label: m.label.clone(),
                        rule_ids: from.rule_ids.clone(),
                        kind: from.kind,
                        // The label, never the reviewer's reason: a sub-group's cause is read by
                        // whoever reads the tree (and exported), and the reason stays on the edit
                        // record.
                        cause: Some(m.label.clone()),
                        members: vec![key.to_string()],
                        outliers: moved_outliers,
                        summary: None,
                        summary_source: TextSource::Reviewer,
                        why_business: None,
                        why_technical: None,
                        escalations: Vec::new(),
                        flags: Vec::new(),
                    },
                );
            }
        }
        if let Some(row) = rows.iter_mut().find(|f| f.site_key == key) {
            if row.group_path.len() >= 3 {
                row.group_path[2].clone_from(&id);
            }
        }
        // A sub-group the split emptied goes; the rule above it stays.
        tree.nodes
            .retain(|n| !(n.id == from.id && n.members.is_empty()));
    }
}

/// Put each group a split made into the group of the engine that prints the same name, and say
/// whether one was. The engine names an upgrade by the advisories that are left
/// ([`crate::dep_upgrade_groups::name_by_what_is_left`]), so it can print a name that no group had
/// when the sites were moved: the person chose it from the list, and it is the one group they meant.
/// A group with a decision of its own stays. `decided` are the ids of the nodes with one.
pub(super) fn join_by_printed_name(
    tree: &mut ReviewTree,
    rows: &mut [Finding],
    decided: &HashSet<&str>,
) -> bool {
    let of_the_engine: HashMap<(String, String), String> = tree
        .nodes
        .iter()
        .filter(|n| n.level == NodeLevel::Subgroup && !is_named_by_a_split(&n.id))
        .filter_map(|n| Some(((n.parent.clone()?, printed_label(&n.label)), n.id.clone())))
        .collect();
    let joins: HashMap<String, String> = tree
        .nodes
        .iter()
        .filter(|n| is_named_by_a_split(&n.id) && !is_decided(&n.id, decided))
        .filter_map(|n| {
            let name = (n.parent.clone()?, printed_label(&n.label));
            Some((n.id.clone(), of_the_engine.get(&name)?.clone()))
        })
        .collect();
    if joins.is_empty() {
        return false;
    }
    let (gone, mut kept): (Vec<TreeNode>, Vec<TreeNode>) = std::mem::take(&mut tree.nodes)
        .into_iter()
        .partition(|n| joins.contains_key(&n.id));
    for from in gone {
        if let Some(to) = kept.iter_mut().find(|n| n.id == joins[&from.id]) {
            to.members.extend(from.members);
            to.members.sort();
            to.outliers.extend(from.outliers);
        }
    }
    tree.nodes = kept;
    for group in rows.iter_mut().filter_map(|f| f.group_path.get_mut(2)) {
        if let Some(to) = joins.get(group) {
            group.clone_from(to);
        }
    }
    true
}

/// The group a split of the site `key` to the name `typed` put it in, in the reviewed `tree`: the
/// group that holds the site when it prints that name, else the id a group of the name gets.
/// `None` for a site the tree does not have.
pub(crate) fn split_group_of(tree: &ReviewTree, key: &str, typed: &str) -> Option<String> {
    let holder = tree
        .nodes
        .iter()
        .find(|n| n.level == NodeLevel::Subgroup && n.members.iter().any(|member| member == key))?;
    let rule_node = holder.parent.as_deref()?;
    Some(if has_label(holder, rule_node, &printed_label(typed)) {
        holder.id.clone()
    } else {
        split_subgroup_id(rule_node, typed)
    })
}

/// The sub-group id a split to `label` makes under the rule node `rule_node_id`. `label` is the
/// name as it was typed, never as a file prints it, so a decision saved on the group keeps its id.
pub(crate) fn split_subgroup_id(rule_node_id: &str, label: &str) -> String {
    let rule_part = rule_node_id.strip_prefix("rule:").unwrap_or(rule_node_id);
    format!("sub:{rule_part}/split:{}", slug(label.trim()))
}

/// Whether the group `id` was made and named by the reviewer ([`split_subgroup_id`]).
pub(crate) fn is_named_by_a_split(id: &str) -> bool {
    id.contains("/split:")
}

/// A node-id-safe form of a sub-group name.
fn slug(label: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for c in label.chars() {
        if c.is_alphanumeric() {
            if dash && !out.is_empty() {
                out.push('-');
            }
            dash = false;
            out.extend(c.to_lowercase());
        } else {
            dash = true;
        }
    }
    if out.is_empty() {
        "group".to_string()
    } else {
        out
    }
}

#[cfg(test)]
#[path = "splits_tests.rs"]
mod tests;
