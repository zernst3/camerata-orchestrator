//! Assembling the [`ReviewTree`] from a report's rows.
//!
//! The rows carry their place (`group_path`, written by [`super::grouping::group_semantic`] when
//! the scan ran). [`build_tree`] turns those paths into nodes and puts every row that has no valid
//! place (a row added after grouping, a row from an old inspection) in its rule's residual
//! sub-group, so every row is in exactly one sub-group and no row is dropped. It keeps what a
//! previous tree knew about a node that still exists (its label, cause, outliers, summary and
//! who wrote the summary), and rebuilding it from the same rows gives the same tree.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use camerata_api_types::areas;

use super::grouping::residual_sub_id;
use super::mapping::{place_row, RulePlacement, ToolMap};
use super::types::{
    GroupRole, NodeKind, NodeLevel, Outlier, OutlierReason, ReviewTree, TextSource, TreeNode,
};
use crate::ai_audit::{finding_class, primary_rank, FindingClass};
use crate::onboard::Finding;

/// The label of every rule's residual sub-group: the rows no shared cause was found for.
const RESIDUAL_LABEL: &str = "No shared cause found";

/// The label of a rule's `unplaced` sub-group when no previous tree named it.
const UNPLACED_LABEL: &str = "Not placed by the group reviewer";

/// Whether a set of rows is read site by site or decided as a batch: a node holding a
/// security-class row or a critical or high one is an escalation node, anything else is bulk.
pub fn kind_of<'a>(mut rows: impl Iterator<Item = &'a Finding>) -> NodeKind {
    if rows.any(|f| {
        #[cfg(test)]
        super::work_count::tick(super::work_count::Site::TreeAssembly);
        finding_class(f) == FindingClass::Security
            || matches!(f.severity.as_str(), "critical" | "high")
    }) {
        NodeKind::Escalation
    } else {
        NodeKind::Bulk
    }
}

/// The area each rule node hangs under, by the area's node id. One rule has one parent: a rule of
/// the library has the same area from every row, and a name no rule stands behind takes the one most
/// of its rows say (ties go to the first of the list). An area always wins over having none.
pub fn resolve_rule_areas(placements: &[RulePlacement]) -> HashMap<String, String> {
    let mut votes: BTreeMap<&str, BTreeMap<&str, usize>> = BTreeMap::new();
    for p in placements {
        #[cfg(test)]
        super::work_count::tick(super::work_count::Site::TreeAssembly);
        *votes
            .entry(p.rule.as_str())
            .or_default()
            .entry(p.area.as_str())
            .or_default() += 1;
    }
    votes
        .into_iter()
        .map(|(rule, said)| {
            #[cfg(test)]
            super::work_count::tick(super::work_count::Site::TreeAssembly);
            let best = said.into_iter().max_by_key(|(area, rows)| {
                #[cfg(test)]
                super::work_count::tick(super::work_count::Site::TreeAssembly);
                let known = areas::of_node_id(area).flatten().is_some();
                (known, *rows, Reverse(areas::rank_of_node_id(area)))
            });
            let best = best.map_or_else(|| areas::node_id(None), |(area, _)| area.to_string());
            (rule.to_string(), best)
        })
        .collect()
}

/// The label and cause of the dependency rule's `unplaced` sub-group: advisory rows that name no
/// package, so no upgrade can be named for them. The group reviewer does not place them.
const DEPENDENCY_UNPLACED_LABEL: &str = "Advisories with no package named";
const DEPENDENCY_UNPLACED_CAUSE: &str = "These advisory rows name no package and version, so no \
    upgrade can be named for them. Check the advisory source for each one.";

/// The summary of the dependency rule's `unplaced` sub-group.
fn dependency_unplaced_summary(count: usize) -> String {
    if count == 1 {
        "1 advisory row names no package and version, so no upgrade can be named for it."
            .to_string()
    } else {
        format!("{count} advisory rows name no package and version, so no upgrade can be named for them.")
    }
}

/// The last path segment of a rule's `unplaced` sub-group id (`sub:<rule>/unplaced`): the sites
/// the group reviewer's sub-groups did not name.
pub const UNPLACED_SEGMENT: &str = "unplaced";

/// Whether `sub` is a valid sub-group id under `rule`: `sub:<rule>/<digits>`, or the rule's
/// `unplaced` sub-group.
fn sub_belongs_to(sub: &str, rule: &str) -> bool {
    let prefix = format!("sub:{}/", rule.strip_prefix("rule:").unwrap_or(rule));
    sub.strip_prefix(&prefix).is_some_and(|rest| {
        rest == UNPLACED_SEGMENT || (!rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()))
    })
}

/// A row's `group_path` when it is a complete, well-formed place: an area node, a rule node and
/// a sub-group node of that rule.
fn valid_path(f: &Finding) -> Option<&[String; 3]> {
    let path: &[String; 3] = f.group_path.as_slice().try_into().ok()?;
    (path[0].starts_with("cat:")
        && path[1].starts_with("rule:")
        && sub_belongs_to(&path[2], &path[1]))
    .then_some(path)
}

/// The outlier reasons the engine reads off a row: stage 1's `severity_raise_held` capture, M4's
/// review flags (wording problems, never holds) and M5's unverified-evidence mark (design
/// section 8). None of them escalates a site on its own; the group reviewer may cite them.
pub fn engine_outlier_reasons(f: &Finding) -> Vec<OutlierReason> {
    let mut out = crate::ai_audit::outlier_reasons_of(f);
    for flag in crate::review_flags::flags_of(f) {
        let reason = match crate::review_flags::kind_of(&flag) {
            crate::review_flags::PRECONDITION_ADDED => OutlierReason::PreconditionAdded,
            crate::review_flags::UNVERIFIED_NAME => OutlierReason::UnverifiedName,
            crate::review_flags::FIX_UNGROUNDED => OutlierReason::FixUngrounded,
            crate::review_flags::CONTRADICTION => OutlierReason::Contradiction,
            crate::review_flags::METHODOLOGY_LEAK => OutlierReason::MethodologyLeak,
            _ => continue,
        };
        out.push(reason);
    }
    if f.captures
        .contains_key(crate::onboard::evidence_check::EVIDENCE_UNVERIFIED_CAPTURE)
    {
        out.push(OutlierReason::EvidenceUnverified);
    }
    out.sort();
    out.dedup();
    out
}

/// Whether the engine derives `reason` from a row's captures (so a rebuild recomputes it).
fn is_derived_from_captures(reason: OutlierReason) -> bool {
    matches!(
        reason,
        OutlierReason::SeverityRaiseHeld
            | OutlierReason::PreconditionAdded
            | OutlierReason::UnverifiedName
            | OutlierReason::FixUngrounded
            | OutlierReason::Contradiction
            | OutlierReason::MethodologyLeak
            | OutlierReason::EvidenceUnverified
    )
}

/// The outliers of a sub-group: what the previous tree knew about members that are still there
/// (the grouping pass's `different_object` marks and the group reviewer's marks), without the
/// marks derived from captures, which are read again from the rows so a cleared flag goes.
fn merged_outliers<'a>(
    old: Option<&TreeNode>,
    members: &BTreeSet<&str>,
    rows: impl Iterator<Item = &'a Finding>,
) -> Vec<Outlier> {
    let mut out: Vec<Outlier> = old
        .map(|o| {
            o.outliers
                .iter()
                .filter(|x| {
                    #[cfg(test)]
                    super::work_count::tick(super::work_count::Site::TreeAssembly);
                    members.contains(x.key.as_str())
                })
                .filter(|x| {
                    !(x.by == super::types::OutlierBy::Engine && is_derived_from_captures(x.reason))
                })
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    for f in rows {
        #[cfg(test)]
        super::work_count::tick(super::work_count::Site::TreeAssembly);
        for reason in engine_outlier_reasons(f) {
            #[cfg(test)]
            super::work_count::tick(super::work_count::Site::TreeAssembly);
            out.push(Outlier {
                key: f.site_key.clone(),
                reason,
                by: super::types::OutlierBy::Engine,
                why: String::new(),
            });
        }
    }
    out
}

/// The ordinal of a sub-group id (`sub:SEC-1/3` is 3). The `unplaced` sub-group sorts last.
fn sub_ordinal(sub: &str) -> u32 {
    match sub.rsplit('/').next() {
        Some(UNPLACED_SEGMENT) => u32::MAX,
        Some(d) => d.parse().unwrap_or(0),
        None => 0,
    }
}

/// Build the tree of `findings`, and write each row's `group_path` and `group_role` so they
/// agree with it. `discarded` is [`crate::onboard::ScanReport::discarded`] (A12): the rows the
/// engine threw out and kept. They are not findings and no export reads them, but they are in the
/// tree, under one `cat:<area>/thrown-out` node per area with a sub-group per reason, so
/// every row of the report is in exactly one node. Every row must have its site key (the caller assigns them first); a row
/// without one is given one here so no member is ever empty.
///
/// `prev` is the report's tree before this call: a node that is still there keeps its label,
/// cause, outliers (those whose site is still a member), summary and summary source.
pub fn build_tree(
    findings: &mut [Finding],
    discarded: &mut [Finding],
    prev: Option<&ReviewTree>,
    tools: &ToolMap,
    run_id: &str,
) -> ReviewTree {
    if findings.iter().any(|f| {
        #[cfg(test)]
        super::work_count::tick(super::work_count::Site::TreeAssembly);
        f.site_key.is_empty()
    }) {
        crate::inspections::backfill_site_keys(findings);
    }
    let n = findings.len();
    // A row that already has a valid place keeps it (it was placed when the scan ran, with the
    // corpus loaded); any other row is placed now and goes to its rule's residual sub-group.
    let mut placements: Vec<RulePlacement> = Vec::with_capacity(n);
    let mut row_sub: Vec<String> = Vec::with_capacity(n);
    for f in findings.iter() {
        #[cfg(test)]
        super::work_count::tick(super::work_count::Site::TreeAssembly);
        let fresh = place_row(f, tools);
        // A row whose invented id was fitted to a library rule after it was placed (#616) leaves
        // the model-named node it was placed under: it is placed again, in the library rule's
        // residual sub-group. A place a reviewer or the group reviewer gave it since is kept.
        let moved_by_fit = crate::rule_fit::fitted_rule(f).is_some()
            && f.group_path
                .get(1)
                .is_some_and(|rule| rule.starts_with("rule:ai/"));
        match valid_path(f).filter(|_| !moved_by_fit) {
            Some([_, rule, sub]) => {
                let rule_label = if fresh.rule == *rule {
                    fresh.rule_label
                } else {
                    rule.strip_prefix("rule:").unwrap_or(rule).to_string()
                };
                // The area is worked out again on every load: an inspection saved before a rule
                // changed its area, or before there was one list of areas, opens in today's areas.
                // The rule and the rule group, which decisions and texts hang on, stay as saved.
                placements.push(RulePlacement::under(rule.clone(), rule_label, f, tools));
                row_sub.push(sub.clone());
            }
            None => {
                row_sub.push(residual_sub_id(&fresh.rule));
                placements.push(fresh);
            }
        }
    }
    let rule_area = resolve_rule_areas(&placements);

    // Members of every sub-group, in row order.
    let mut subs: BTreeMap<(String, u32, String), Vec<usize>> = BTreeMap::new();
    for i in 0..n {
        #[cfg(test)]
        super::work_count::tick(super::work_count::Site::TreeAssembly);
        let rule = placements[i].rule.clone();
        subs.entry((rule, sub_ordinal(&row_sub[i]), row_sub[i].clone()))
            .or_default()
            .push(i);
    }

    let prev_nodes: HashMap<String, TreeNode> = prev
        .map(|t| {
            t.nodes
                .iter()
                .map(|n| {
                    #[cfg(test)]
                    super::work_count::tick(super::work_count::Site::TreeAssembly);
                    (n.id.clone(), n.clone())
                })
                .collect()
        })
        .unwrap_or_default();
    let group_reviewed = prev.is_some_and(|t| t.group_reviewed);
    let mut budget = prev.map(|t| t.budget).unwrap_or_default();
    // The candidates the group reviewer chose, for the rows that are still kept rows: a row the
    // seal threw out since is in a thrown-out node and is no longer asked about.
    let kept_keys: BTreeSet<&str> = findings
        .iter()
        .map(|f| {
            #[cfg(test)]
            super::work_count::tick(super::work_count::Site::TreeAssembly);
            f.site_key.as_str()
        })
        .collect();
    let candidates: Vec<camerata_api_types::review::EscalationCandidate> = prev
        .map(|t| {
            t.candidates
                .iter()
                .filter(|c| {
                    #[cfg(test)]
                    super::work_count::tick(super::work_count::Site::TreeAssembly);
                    kept_keys.contains(c.key.as_str())
                })
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    if prev.is_some_and(|t| t.candidates.len() != candidates.len()) {
        budget.candidates = candidates.len();
        budget.escalated = candidates
            .iter()
            .filter(|c| {
                #[cfg(test)]
                super::work_count::tick(super::work_count::Site::TreeAssembly);
                c.escalated
            })
            .count();
        budget.over_budget = budget.escalated.saturating_sub(budget.budget);
    }

    let mut sub_nodes: Vec<TreeNode> = Vec::new();
    for ((rule, ordinal, id), members) in &subs {
        #[cfg(test)]
        super::work_count::tick(super::work_count::Site::TreeAssembly);
        let keys: Vec<String> = members
            .iter()
            .map(|&i| {
                #[cfg(test)]
                super::work_count::tick(super::work_count::Site::TreeAssembly);
                findings[i].site_key.clone()
            })
            .collect();
        let key_set: BTreeSet<&str> = keys
            .iter()
            .map(|k| {
                #[cfg(test)]
                super::work_count::tick(super::work_count::Site::TreeAssembly);
                k.as_str()
            })
            .collect();
        let mut rule_ids: Vec<String> = members
            .iter()
            .flat_map(|&i| {
                #[cfg(test)]
                super::work_count::tick(super::work_count::Site::TreeAssembly);
                std::iter::once(findings[i].rule_id.clone()).chain(
                    findings[i].flagged_by.iter().map(|b| {
                        #[cfg(test)]
                        super::work_count::tick(super::work_count::Site::TreeAssembly);
                        b.rule_id.clone()
                    }),
                )
            })
            .collect();
        rule_ids.sort();
        rule_ids.dedup();
        let old = prev_nodes.get(id);
        let dependency_unplaced =
            *ordinal == u32::MAX && rule.as_str() == crate::dep_audit::DEP_AUDIT_RULE_NODE;
        let (label, cause) = match old {
            _ if dependency_unplaced => (
                DEPENDENCY_UNPLACED_LABEL.to_string(),
                Some(DEPENDENCY_UNPLACED_CAUSE.to_string()),
            ),
            Some(o) => (o.label.clone(), o.cause.clone()),
            None if *ordinal == 0 => (RESIDUAL_LABEL.to_string(), None),
            None if *ordinal == u32::MAX => (UNPLACED_LABEL.to_string(), None),
            None => (format!("Rule group {ordinal}"), None),
        };
        // The `unplaced` sub-group has no model summary: its summary is a fixed sentence naming
        // how many sites are in it, so it always agrees with the rows (A15).
        let (summary, summary_source) = if dependency_unplaced {
            (
                Some(dependency_unplaced_summary(keys.len())),
                TextSource::Model,
            )
        } else if *ordinal == u32::MAX {
            (Some(unplaced_summary(keys.len())), TextSource::Model)
        } else {
            (
                old.and_then(|o| o.summary.clone()),
                old.map_or(TextSource::Model, |o| o.summary_source),
            )
        };
        sub_nodes.push(TreeNode {
            id: id.clone(),
            level: NodeLevel::Subgroup,
            parent: Some(rule.clone()),
            label,
            rule_ids,
            kind: kind_of(members.iter().map(|&i| {
                #[cfg(test)]
                super::work_count::tick(super::work_count::Site::TreeAssembly);
                &findings[i]
            })),
            cause,
            members: keys.clone(),
            outliers: merged_outliers(
                old,
                &key_set,
                members.iter().map(|&i| {
                    #[cfg(test)]
                    super::work_count::tick(super::work_count::Site::TreeAssembly);
                    &findings[i]
                }),
            ),
            summary,
            summary_source,
            why_business: old.and_then(|o| o.why_business.clone()),
            why_technical: old.and_then(|o| o.why_technical.clone()),
            escalations: Vec::new(),
            flags: old.map(|o| o.flags.clone()).unwrap_or_default(),
        });
    }

    // Rule nodes and area nodes, from the sub-groups up.
    let mut rule_nodes: BTreeMap<String, TreeNode> = BTreeMap::new();
    let mut rule_label: HashMap<&str, &str> = HashMap::new();
    for p in &placements {
        #[cfg(test)]
        super::work_count::tick(super::work_count::Site::TreeAssembly);
        rule_label.insert(p.rule.as_str(), p.rule_label.as_str());
    }
    for s in &sub_nodes {
        #[cfg(test)]
        super::work_count::tick(super::work_count::Site::TreeAssembly);
        let rule = s.parent.clone().unwrap_or_default();
        let area = rule_area
            .get(&rule)
            .cloned()
            .unwrap_or_else(|| areas::node_id(None));
        let node = rule_nodes.entry(rule.clone()).or_insert_with(|| {
            let old = prev_nodes.get(&rule);
            TreeNode {
                id: rule.clone(),
                level: NodeLevel::Rule,
                parent: Some(area),
                label: rule_label
                    .get(rule.as_str())
                    .map_or_else(|| rule.clone(), |l| (*l).to_string()),
                rule_ids: Vec::new(),
                kind: NodeKind::Bulk,
                cause: None,
                members: Vec::new(),
                outliers: Vec::new(),
                summary: old.and_then(|o| o.summary.clone()),
                summary_source: old.map_or(TextSource::Model, |o| o.summary_source),
                why_business: None,
                why_technical: None,
                escalations: old.map(|o| o.escalations.clone()).unwrap_or_default(),
                flags: old.map(|o| o.flags.clone()).unwrap_or_default(),
            }
        });
        node.rule_ids.extend(s.rule_ids.iter().cloned());
        if s.kind == NodeKind::Escalation {
            node.kind = NodeKind::Escalation;
        }
    }
    let new_area_node = |area: &str| {
        let old = prev_nodes.get(area);
        TreeNode {
            id: area.to_string(),
            level: NodeLevel::Category,
            parent: None,
            label: areas::label_of(areas::of_node_id(area).flatten()).to_string(),
            rule_ids: Vec::new(),
            kind: NodeKind::Bulk,
            cause: None,
            members: Vec::new(),
            outliers: Vec::new(),
            summary: old.and_then(|o| o.summary.clone()),
            summary_source: old.map_or(TextSource::Model, |o| o.summary_source),
            why_business: None,
            why_technical: None,
            escalations: Vec::new(),
            flags: Vec::new(),
        }
    };
    let mut area_nodes: BTreeMap<String, TreeNode> = BTreeMap::new();
    for r in rule_nodes.values_mut() {
        #[cfg(test)]
        super::work_count::tick(super::work_count::Site::TreeAssembly);
        r.rule_ids.sort();
        r.rule_ids.dedup();
        let area = r.parent.clone().unwrap_or_default();
        let node = area_nodes
            .entry(area.clone())
            .or_insert_with(|| new_area_node(&area));
        node.rule_ids.extend(r.rule_ids.iter().cloned());
        if r.kind == NodeKind::Escalation {
            node.kind = NodeKind::Escalation;
        }
    }

    // A12: the rows the engine threw out, one node per area with a sub-group per reason.
    let thrown = thrown_out_nodes(
        discarded,
        tools,
        &rule_area,
        &prev_nodes,
        &mut area_nodes,
        &new_area_node,
    );

    for c in area_nodes.values_mut() {
        #[cfg(test)]
        super::work_count::tick(super::work_count::Site::TreeAssembly);
        c.rule_ids.sort();
        c.rule_ids.dedup();
    }

    // Write the place of every row.
    for i in 0..n {
        #[cfg(test)]
        super::work_count::tick(super::work_count::Site::TreeAssembly);
        let rule = placements[i].rule.clone();
        let area = rule_area
            .get(&rule)
            .cloned()
            .unwrap_or_else(|| placements[i].area.clone());
        findings[i].group_path = vec![area, rule, row_sub[i].clone()];
    }
    // The primary of each sub-group: the highest-ranked row, the earliest on a tie.
    for members in subs.values() {
        let primary = members
            .iter()
            .copied()
            .max_by_key(|&i| {
                #[cfg(test)]
                super::work_count::tick(super::work_count::Site::TreeAssembly);
                primary_rank(&findings[i], n, i)
            })
            .unwrap_or(members[0]);
        for &i in members {
            #[cfg(test)]
            super::work_count::tick(super::work_count::Site::TreeAssembly);
            findings[i].group_role = if i == primary {
                GroupRole::Primary
            } else {
                GroupRole::Member
            };
        }
    }

    let mut nodes: Vec<TreeNode> = Vec::new();
    let mut in_order: Vec<TreeNode> = area_nodes.into_values().collect();
    in_order.sort_by_key(|n| areas::rank_of_node_id(&n.id));
    nodes.extend(in_order);
    nodes.extend(rule_nodes.into_values());
    nodes.extend(thrown.rule_level);
    nodes.extend(sub_nodes);
    nodes.extend(thrown.subgroups);
    let mut tree = ReviewTree {
        run_id: run_id.to_string(),
        engine_version: env!("CARGO_PKG_VERSION").to_string(),
        nodes,
        budget,
        candidates,
        group_reviewed,
        fixes: Vec::new(),
        places: Vec::new(),
    };
    // The Fixes are worked out here, from the rows and the tree alone, so they are stored with it.
    tree.fixes = super::merge_fixes(&tree, findings);
    // The places come after the Fixes: each lists the Fixes of its rows.
    tree.places = super::merge_places(&tree, findings);
    tree
}

/// The id suffix of an area's thrown-out node.
pub const THROWN_OUT_SUFFIX: &str = "/thrown-out";

/// Whether `node_id` is a thrown-out node or one of its sub-groups.
pub fn is_thrown_out_id(node_id: &str) -> bool {
    node_id.contains(THROWN_OUT_SUFFIX)
}

/// The label of every area's thrown-out node.
const THROWN_OUT_LABEL: &str = "Thrown out by the engine";

/// The thrown-out nodes of a tree, kept apart until the tree is assembled.
struct ThrownOut {
    /// One node per area, `cat:<area>/thrown-out`.
    rule_level: Vec<TreeNode>,
    /// One sub-group per (area, reason).
    subgroups: Vec<TreeNode>,
}

/// A short, stable id fragment for a discard reason: its lowercase words joined by `-`.
fn reason_slug(reason: &str) -> String {
    let mut slug = String::new();
    for word in reason
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
    {
        if !slug.is_empty() {
            slug.push('-');
        }
        slug.push_str(&word.to_ascii_lowercase());
        if slug.len() >= 40 {
            break;
        }
    }
    if slug.is_empty() {
        "no-reason".to_string()
    } else {
        slug
    }
}

/// Place every row of `discarded` (writing its `group_path` and `group_role`) and make the nodes
/// that hold them. An area that has only thrown-out rows gets its area node here.
fn thrown_out_nodes(
    discarded: &mut [Finding],
    tools: &ToolMap,
    rule_area: &HashMap<String, String>,
    prev_nodes: &HashMap<String, TreeNode>,
    area_nodes: &mut BTreeMap<String, TreeNode>,
    new_area_node: &dyn Fn(&str) -> TreeNode,
) -> ThrownOut {
    let mut out = ThrownOut {
        rule_level: Vec::new(),
        subgroups: Vec::new(),
    };
    if discarded.is_empty() {
        return out;
    }
    if discarded.iter().any(|f| f.site_key.is_empty()) {
        crate::inspections::backfill_site_keys(discarded);
    }
    // (area, reason) -> row indexes, in row order.
    let mut groups: BTreeMap<(String, String), Vec<usize>> = BTreeMap::new();
    for (i, f) in discarded.iter().enumerate() {
        #[cfg(test)]
        super::work_count::tick(super::work_count::Site::TreeAssembly);
        let fresh = place_row(f, tools);
        let area = rule_area.get(&fresh.rule).cloned().unwrap_or(fresh.area);
        let reason = crate::engine_discard::reason_of(f)
            .unwrap_or("thrown out by the engine, no reason recorded")
            .to_string();
        groups.entry((area, reason)).or_default().push(i);
    }
    let mut slug_owner: HashMap<(String, String), String> = HashMap::new();
    let mut thrown_rule_ids: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for ((area, reason), members) in &groups {
        #[cfg(test)]
        super::work_count::tick(super::work_count::Site::TreeAssembly);
        let area_key = area.strip_prefix("cat:").unwrap_or(area);
        let thrown_id = format!("{area}{THROWN_OUT_SUFFIX}");
        // Two different reasons whose words slug alike keep distinct ids.
        let base = reason_slug(reason);
        let mut slug = base.clone();
        let mut n = 1;
        while slug_owner
            .get(&(area.clone(), slug.clone()))
            .is_some_and(|owner| owner != reason)
        {
            #[cfg(test)]
            super::work_count::tick(super::work_count::Site::TreeAssembly);
            n += 1;
            slug = format!("{base}-{n}");
        }
        slug_owner.insert((area.clone(), slug.clone()), reason.clone());
        let sub_id = format!("sub:{area_key}{THROWN_OUT_SUFFIX}/{slug}");
        let keys: Vec<String> = members
            .iter()
            .map(|&i| {
                #[cfg(test)]
                super::work_count::tick(super::work_count::Site::TreeAssembly);
                discarded[i].site_key.clone()
            })
            .collect();
        let mut rule_ids: Vec<String> = members
            .iter()
            .map(|&i| {
                #[cfg(test)]
                super::work_count::tick(super::work_count::Site::TreeAssembly);
                discarded[i].rule_id.clone()
            })
            .collect();
        rule_ids.sort();
        rule_ids.dedup();
        thrown_rule_ids
            .entry(area.clone())
            .or_default()
            .extend(rule_ids.iter().cloned());
        area_nodes
            .entry(area.clone())
            .or_insert_with(|| new_area_node(area))
            .rule_ids
            .extend(rule_ids.iter().cloned());
        let old = prev_nodes.get(&sub_id);
        for (k, &i) in members.iter().enumerate() {
            #[cfg(test)]
            super::work_count::tick(super::work_count::Site::TreeAssembly);
            discarded[i].group_path = vec![area.clone(), thrown_id.clone(), sub_id.clone()];
            discarded[i].group_role = if k == 0 {
                GroupRole::Primary
            } else {
                GroupRole::Member
            };
        }
        out.subgroups.push(TreeNode {
            id: sub_id,
            level: NodeLevel::Subgroup,
            parent: Some(thrown_id),
            label: reason.clone(),
            rule_ids,
            kind: NodeKind::Bulk,
            cause: Some(reason.clone()),
            members: keys,
            outliers: Vec::new(),
            summary: old.and_then(|o| o.summary.clone()),
            summary_source: old.map_or(TextSource::Model, |o| o.summary_source),
            why_business: None,
            why_technical: None,
            escalations: Vec::new(),
            flags: Vec::new(),
        });
    }
    for (area, rule_ids) in thrown_rule_ids {
        #[cfg(test)]
        super::work_count::tick(super::work_count::Site::TreeAssembly);
        let id = format!("{area}{THROWN_OUT_SUFFIX}");
        let old = prev_nodes.get(&id);
        out.rule_level.push(TreeNode {
            id,
            level: NodeLevel::Rule,
            parent: Some(area),
            label: THROWN_OUT_LABEL.to_string(),
            rule_ids: rule_ids.into_iter().collect(),
            kind: NodeKind::Bulk,
            cause: None,
            members: Vec::new(),
            outliers: Vec::new(),
            summary: old.and_then(|o| o.summary.clone()),
            summary_source: old.map_or(TextSource::Model, |o| o.summary_source),
            why_business: None,
            why_technical: None,
            escalations: Vec::new(),
            flags: Vec::new(),
        });
    }
    out
}

/// The summary of a rule's `unplaced` sub-group: a fixed sentence that names how many sites are in
/// it. The group reviewer never writes it (A15).
pub fn unplaced_summary(count: usize) -> String {
    if count == 1 {
        "1 site of this rule was not placed in a rule group by the group reviewer; it is kept here \
         for the architect to review."
            .to_string()
    } else {
        format!(
            "{count} sites of this rule were not placed in a rule group by the group reviewer; \
             they are kept together here for the architect to review."
        )
    }
}
