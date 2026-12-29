//! The sub-groups the reviewer moves sites to (review UI spec, the split form), put into the tree
//! after it is built.
//!
//! A group is known to a person by its printed name, so one rule never has two groups of one name
//! (#1839): a site moved to a name goes to the group of the rule that already prints it, be it the
//! engine's or one another move made. Only a name no group has makes a new one.
//!
//! An upgrade is made for one repository and its name does not say which. So a problem of a
//! dependency goes only to the upgrade of that name in its own repository. The groups of every
//! other rule can hold problems of several repositories, and one name is one group there.

use std::collections::{BTreeMap, HashMap, HashSet};

use super::client_prose;
use camerata_api_types::edits::{Edit, EditField};

use crate::dep_audit::DEP_AUDIT_RULE_ID;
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

/// The repository of each site, by its key.
struct Repos<'a>(HashMap<&'a str, &'a str>);

impl<'a> Repos<'a> {
    fn of(rows: &'a [Finding]) -> Self {
        let rows = rows.iter();
        Self(
            rows.map(|f| (f.site_key.as_str(), f.repo.as_str()))
                .collect(),
        )
    }

    /// The repository a group under `rule_node` must be of to take the site `key`. Empty when one
    /// of any repository can.
    fn needed(&self, rule_node: &str, key: &str) -> &'a str {
        let upgrades = rule_node.strip_prefix("rule:") == Some(DEP_AUDIT_RULE_ID);
        let repo = self.0.get(key).filter(|_| upgrades);
        repo.copied().unwrap_or_default()
    }

    /// Whether the group `node` takes a site that needs one of `repo` ([`Self::needed`]).
    fn takes(&self, node: &TreeNode, repo: &str) -> bool {
        let mut members = node.members.iter();
        repo.is_empty() || members.any(|key| self.0.get(key.as_str()) == Some(&repo))
    }
}

/// The groups a person made (`edits` are the live node text edits) that hold a text of theirs. The
/// later edit of one text counts, so a text taken back is none.
pub(super) fn groups_with_a_text<'a>(edits: &[&'a Edit]) -> HashSet<&'a str> {
    // The text such a group has of its own is none.
    let was = super::summary_fingerprint("");
    let mut last: HashMap<(&str, EditField), &Edit> = HashMap::new();
    for e in edits {
        if is_named_by_a_split(&e.key) && e.fingerprint_at_edit == was {
            last.insert((e.key.as_str(), e.field), e);
        }
    }
    let texts = last.into_iter().filter(|(_, e)| !e.new.trim().is_empty());
    texts.map(|((group, _), _)| group).collect()
}

/// The other nodes `edits` write a text on: an upgrade of the engine with one keeps its problems.
pub(super) fn engines_nodes<'a>(
    edits: impl IntoIterator<Item = &'a str>,
) -> impl Iterator<Item = &'a str> {
    edits.into_iter().filter(|key| !is_named_by_a_split(key))
}

/// Whether the group `node`, which a person made, holds a text of theirs.
fn has_a_text(node: &TreeNode) -> bool {
    let texts = [&node.summary, &node.why_business, &node.why_technical];
    let mut texts = texts.into_iter().flatten();
    texts.any(|text| !text.trim().is_empty())
}

/// Whether a live decision or a text is saved on the group `id`: on the group itself, or on the Fix
/// it makes alone. `decided` are the ids of the nodes with one.
pub(super) fn is_decided(id: &str, decided: &HashSet<&str>) -> bool {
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
    repos: &Repos<'_>,
    decided: &HashSet<&str>,
) -> HashMap<String, String> {
    // The moves of each name, in the order they were made: the rule, the name and the repository.
    let mut of_a_name: BTreeMap<(&str, &str, &str), Vec<&SplitMove>> = BTreeMap::new();
    for (m, rule_node) in moves {
        let repo = repos.needed(rule_node, &m.key);
        let name = (rule_node.as_str(), m.label.as_str(), repo);
        of_a_name.entry(name).or_default().push(m);
    }
    let mut targets = HashMap::new();
    for ((rule_node, label, repo), moves) in of_a_name {
        let own_id = |m: &SplitMove| split_subgroup_id(rule_node, &m.typed);
        let mut own = moves.iter().map(|m| own_id(m));
        let first = own.clone().next().unwrap_or_default();
        let made = || {
            let nodes = tree.nodes.iter();
            let made = nodes.filter(|n| has_label(n, rule_node, label) && repos.takes(n, repo));
            made.map(|n| n.id.clone())
        };
        let id = made()
            .find(|id| is_decided(id, decided))
            .or_else(|| own.find(|id| is_decided(id, decided)))
            .or_else(|| made().next())
            .unwrap_or(first);
        for m in moves {
            let own = Some(own_id(m)).filter(|own| is_decided(own, decided));
            targets.insert(m.key.clone(), own.unwrap_or_else(|| id.clone()));
        }
    }
    targets
}

/// Move the split sites to the sub-groups they were moved to, as a post-pass over the built tree.
/// One sub-group per (rule node, printed name): a new one's members are the moved sites, it keeps
/// the kind of the sub-group they left, and its cause is its label (the reviewer's reason stays on
/// the edit record and reaches no output). A sub-group left with no site is removed. No site is
/// lost or added. `decided` are the ids of the nodes with a live decision or text.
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
    let targets = targets(tree, &live, &Repos::of(rows), decided);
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

/// Put the problems of each group a split made into the group of the engine that prints the same
/// name, and say whether any were. The engine names an upgrade by the advisories that are left
/// ([`crate::dep_upgrade_groups::UpgradeNames`]), so it can print a name that no group had when the
/// sites were moved: the person chose it from the list, and it is the one group they meant. A group
/// with a decision or a text of its own stays. `decided` are the ids of the nodes with one.
pub(super) fn join_by_printed_name(
    tree: &mut ReviewTree,
    rows: &mut [Finding],
    decided: &HashSet<&str>,
) -> bool {
    let repos = Repos::of(rows);
    // The group each site goes to, by the site's key.
    let mut joins: BTreeMap<String, String> = BTreeMap::new();
    let made_by_a_person = |n: &&TreeNode| {
        n.level == NodeLevel::Subgroup
            && is_named_by_a_split(&n.id)
            && !is_decided(&n.id, decided)
            && !has_a_text(n)
    };
    for from in tree.nodes.iter().filter(made_by_a_person) {
        let Some(rule_node) = from.parent.as_deref() else {
            continue;
        };
        let label = printed_label(&from.label);
        let of_the_engine: Vec<&TreeNode> = (tree.nodes.iter())
            .filter(|n| !is_named_by_a_split(&n.id) && has_label(n, rule_node, &label))
            .collect();
        for key in &from.members {
            let repo = repos.needed(rule_node, key);
            if let Some(to) = of_the_engine.iter().find(|n| repos.takes(n, repo)) {
                joins.insert(key.clone(), to.id.clone());
            }
        }
    }
    put_into(tree, rows, &joins);
    !joins.is_empty()
}

/// Put sites into other groups: `joins` is the id of the group each one goes to, by the site's key.
/// A group with no site left goes, as one a split emptied does.
pub(super) fn put_into(
    tree: &mut ReviewTree,
    rows: &mut [Finding],
    joins: &BTreeMap<String, String>,
) {
    if joins.is_empty() {
        return;
    }
    let (mut outliers, mut emptied) = (Vec::new(), HashSet::new());
    for from in &mut tree.nodes {
        let goes = |key: &String| joins.contains_key(key);
        if from.level == NodeLevel::Subgroup && from.members.iter().any(goes) {
            from.members.retain(|key| !joins.contains_key(key));
            if from.members.is_empty() {
                emptied.insert(from.id.clone());
            }
            let (gone, stay) = std::mem::take(&mut from.outliers)
                .into_iter()
                .partition(|o| joins.contains_key(&o.key));
            from.outliers = stay;
            outliers.extend::<Vec<_>>(gone);
        }
    }
    // Nothing is put into a group that was emptied: see the callers.
    tree.nodes.retain(|n| !emptied.contains(&n.id));
    for to in &mut tree.nodes {
        let mine = joins.iter().filter(|(_, id)| **id == to.id);
        let mine: Vec<String> = mine.map(|(key, _)| key.clone()).collect();
        if mine.is_empty() {
            continue;
        }
        let of_mine = outliers.iter().filter(|o| mine.contains(&o.key)).cloned();
        to.outliers.extend(of_mine);
        to.members.extend(mine);
        to.members.sort();
    }
    for f in rows {
        if let (Some(group), Some(to)) = (f.group_path.get_mut(2), joins.get(&f.site_key)) {
            group.clone_from(to);
        }
    }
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
