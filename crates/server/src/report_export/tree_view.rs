//! The review tree as a client package prints it (design 3B): the category, rule and sub-group
//! nodes with their label, cause and summary, and the counts beside each, then one node for each
//! Fix, the sub-groups whose places are one change (item #1).
//!
//! How many places a node has is the count of the other sheets: the distinct places of its open
//! problems (#1772). The counts are read from the rows (A9 item 1), never from the group
//! reviewer's prose, and every text the group reviewer wrote passes M4's prose checks first
//! ([`super::prose_checks`]). A node
//! the engine threw out has no place here: the client export never reads `discarded`. An internal
//! package adds what the architect triages by: where each summary came from, the escalated,
//! below-the-line and outlier counts, and every review flag.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde::Serialize;

use camerata_api_types::audit::FindingKind;

use super::prose_checks::client_text;
use super::ReviewedReport;
use crate::onboard::Finding;
use crate::review_tree::{is_thrown_out_id, NodeLevel, TextSource, TreeNode};

/// One node as a client package prints it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct TreeNodeView {
    pub id: String,
    /// `category`, `rule`, `subgroup` or `fix`.
    pub level: String,
    pub parent: String,
    /// The Fix a rule group is in, or a Fix's own id. Empty above the rule groups.
    pub fix_id: String,
    /// Every Fix of a rule group that is in more than one (a group with rows in several
    /// repositories is in one Fix for each); empty when `fix_id` is its only Fix. `fix_id` is the
    /// first of them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub fix_ids: Vec<String>,
    pub label: String,
    /// Why the sites of a sub-group belong together; empty above the sub-group.
    pub cause: String,
    /// What the reviewer reads at the node; empty when none was written or the text was withheld.
    pub summary: String,
    /// The distinct places where a problem under the node is open. A followed convention, a file
    /// that was not read and a row the reviewer ruled out are none, and two problems on one line
    /// are one, as in the Fix plan and on All problems. The workbook's number: a machine file
    /// has the rows themselves, and `sites` counts those.
    #[serde(skip)]
    pub places: usize,
    /// Every row under the node: kept rows, false positives and dependency advisories.
    pub sites: usize,
    /// How many of those the reviewer marked a false positive.
    pub false_positives: usize,
    /// Sites under the node by review level wire name.
    pub review_levels: BTreeMap<String, usize>,
    /// For a Fix split by repository (#612): the other Fixes split from the same one, the same
    /// change in another repository. Empty otherwise.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub siblings: Vec<String>,
    /// The architect's triage of the node. Internal packages only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub internal: Option<NodeTriage>,
}

/// What an internal package adds to a node.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct NodeTriage {
    /// `model` or `reviewer`.
    pub summary_source: String,
    pub escalated: usize,
    pub below_the_line: usize,
    pub outliers: usize,
    pub unplaced: usize,
    /// Review flags on the node: the group reviewer's summary checks (A9) and the prose checks
    /// that withheld a text from client output.
    pub flags: Vec<String>,
}

/// A place as the Fix plan tells places apart ([`crate::review_tree::place_key`]).
type Place = (String, String, usize, String);

/// The places of `f`: its own, and those of what was merged into it. None when it names no
/// problem.
fn places_of(f: &Finding) -> Vec<Place> {
    if f.kind.as_ref().is_some_and(FindingKind::is_informational) {
        return Vec::new();
    }
    let key = |repo: &str, path: &str, line: usize, rule: &str, subject: &str| -> Place {
        let (repo, path, line, rule) =
            crate::review_tree::place_key(repo, path, line, rule, subject);
        (repo.to_string(), path.to_string(), line, rule.to_string())
    };
    let subject = crate::review_tree::place_subject(f);
    let mut out = vec![key(&f.repo, &f.path, f.line, &f.rule_id, subject)];
    for l in &f.also_locations {
        out.push(key(&l.repo, &l.path, l.line, &l.rule_id, ""));
    }
    for b in f.flagged_by.iter().filter(|b| b.line > 0) {
        out.push(key(&f.repo, &b.path, b.line, &b.rule_id, ""));
    }
    out
}

fn level_name(level: NodeLevel) -> &'static str {
    match level {
        NodeLevel::Category => "category",
        NodeLevel::Rule => "rule",
        NodeLevel::Subgroup => "subgroup",
    }
}

/// The tree of `reviewed` for a package, parents before children, thrown-out nodes left out.
pub fn tree_view(reviewed: &ReviewedReport, internal: bool) -> Vec<TreeNodeView> {
    let report = reviewed.report();
    let Some(tree) = report.tree.as_ref() else {
        return Vec::new();
    };
    // The open places per node id, those of a Fix under the id of the Fix.
    let mut places: HashMap<String, HashSet<Place>> = HashMap::new();
    // Rows, false positives and review levels per node id, counted from the rows.
    let mut sites: BTreeMap<&str, usize> = BTreeMap::new();
    let mut fps: BTreeMap<&str, usize> = BTreeMap::new();
    let mut levels: BTreeMap<&str, BTreeMap<String, usize>> = BTreeMap::new();
    let fixes = crate::review_tree::FixIndex::new(Some(tree), &report.findings);
    // The same three counts for each Fix split by repository: its members are shared, so a sum of
    // the members' counts would count the other repositories' rows too.
    let split_ids: BTreeSet<&str> = fixes
        .fixes()
        .iter()
        .filter(|fx| fx.is_split())
        .map(|fx| fx.id.as_str())
        .collect();
    let mut fix_sites: BTreeMap<String, usize> = BTreeMap::new();
    let mut fix_fps: BTreeMap<String, usize> = BTreeMap::new();
    let mut fix_levels: BTreeMap<String, BTreeMap<String, usize>> = BTreeMap::new();
    for f in &report.findings {
        let fp = reviewed
            .dispositions()
            .get(&super::finding_key(f))
            .is_some_and(|d| d.state == "FalsePositive");
        let level = reviewed
            .review_level(f)
            .map(camerata_api_types::review::ReviewLevel::as_wire);
        let fix_id = fixes.fix_id_of(f);
        if !fp {
            for at in places_of(f) {
                for id in f.group_path.iter().take(3).chain([&fix_id]) {
                    places.entry(id.clone()).or_default().insert(at.clone());
                }
            }
        }
        if split_ids.contains(fix_id.as_str()) {
            *fix_sites.entry(fix_id.clone()).or_default() += 1;
            if fp {
                *fix_fps.entry(fix_id.clone()).or_default() += 1;
            }
            if let Some(level) = &level {
                *fix_levels
                    .entry(fix_id)
                    .or_default()
                    .entry(level.clone())
                    .or_default() += 1;
            }
        }
        for id in f.group_path.iter().take(3) {
            *sites.entry(id.as_str()).or_default() += 1;
            if fp {
                *fps.entry(id.as_str()).or_default() += 1;
            }
            if let Some(level) = &level {
                *levels
                    .entry(id.as_str())
                    .or_default()
                    .entry(level.clone())
                    .or_default() += 1;
            }
        }
    }
    let places_at = |id: &str| places.get(id).map_or(0, HashSet::len);
    let mut out: Vec<TreeNodeView> = tree
        .nodes
        .iter()
        .filter(|n| !is_thrown_out_id(&n.id))
        .map(|n| {
            let (view_flags, label, cause, summary) = checked_text(n);
            // The summary is what the reviewer reads: only an internal package carries it.
            let summary = if internal { summary } else { String::new() };
            let counts = tree.counts(&n.id);
            TreeNodeView {
                id: n.id.clone(),
                level: level_name(n.level).to_string(),
                parent: n.parent.clone().unwrap_or_default(),
                fix_id: if n.level == NodeLevel::Subgroup {
                    fixes.fix_of_subgroup(&n.id).unwrap_or_default().to_string()
                } else {
                    String::new()
                },
                fix_ids: if n.level == NodeLevel::Subgroup
                    && fixes.fixes_of_subgroup(&n.id).len() > 1
                {
                    fixes
                        .fixes_of_subgroup(&n.id)
                        .iter()
                        .map(|(_, id)| id.clone())
                        .collect()
                } else {
                    Vec::new()
                },
                label,
                cause,
                summary,
                places: places_at(&n.id),
                sites: sites.get(n.id.as_str()).copied().unwrap_or(0),
                false_positives: fps.get(n.id.as_str()).copied().unwrap_or(0),
                review_levels: levels.get(n.id.as_str()).cloned().unwrap_or_default(),
                siblings: Vec::new(),
                internal: internal.then(|| NodeTriage {
                    summary_source: match n.summary_source {
                        TextSource::Model => "model",
                        TextSource::Reviewer => "reviewer",
                    }
                    .to_string(),
                    escalated: counts.escalated,
                    below_the_line: counts.below_the_line,
                    outliers: counts.outliers,
                    unplaced: counts.unplaced,
                    flags: n.flags.iter().cloned().chain(view_flags).collect(),
                }),
            }
        })
        .collect();
    // One node for each Fix, after the tree: it is named by its anchor rule group and counts every
    // row of the rule groups folded into it.
    for fx in fixes.fixes() {
        let members: Vec<&TreeNodeView> = out
            .iter()
            .filter(|n| n.level == "subgroup" && fx.members.contains(&n.id))
            .collect();
        let Some(anchor) = members.first() else {
            continue;
        };
        let mut review_levels: BTreeMap<String, usize> = BTreeMap::new();
        if fx.is_split() {
            review_levels = fix_levels.get(&fx.id).cloned().unwrap_or_default();
        } else {
            for m in &members {
                for (level, n) in &m.review_levels {
                    *review_levels.entry(level.clone()).or_default() += n;
                }
            }
        }
        let node = TreeNodeView {
            id: fx.id.clone(),
            level: "fix".to_string(),
            parent: String::new(),
            fix_id: fx.id.clone(),
            fix_ids: Vec::new(),
            label: anchor.label.clone(),
            cause: anchor.cause.clone(),
            summary: anchor.summary.clone(),
            places: places_at(&fx.id),
            sites: if fx.is_split() {
                fix_sites.get(&fx.id).copied().unwrap_or(0)
            } else {
                members.iter().map(|m| m.sites).sum()
            },
            false_positives: if fx.is_split() {
                fix_fps.get(&fx.id).copied().unwrap_or(0)
            } else {
                members.iter().map(|m| m.false_positives).sum()
            },
            review_levels,
            siblings: fx.siblings.clone(),
            internal: None,
        };
        out.push(node);
    }
    out
}

/// The flags the prose checks give a node's label, cause and summary, one per hit (`summary:
/// methodology_leak:the scanner`). The review screen shows them beside the node before any client
/// package is built, so they are worked out here once and read by the screen and the export alike.
pub(crate) fn prose_flags_of(n: &TreeNode) -> Vec<String> {
    checked_text(n).0
}

/// A node's flags from the prose checks, and its label, cause and summary as client output may
/// carry them. A withheld label falls back to the plain name of the level.
fn checked_text(n: &TreeNode) -> (Vec<String>, String, String, String) {
    let label = client_text("label", &n.label);
    let cause = client_text("cause", n.cause.as_deref().unwrap_or_default());
    let summary = client_text("summary", n.summary.as_deref().unwrap_or_default());
    let why_business = client_text(
        "why_business",
        n.why_business.as_deref().unwrap_or_default(),
    );
    let why_technical = client_text(
        "why_technical",
        n.why_technical.as_deref().unwrap_or_default(),
    );
    let flags: Vec<String> = label
        .flags
        .iter()
        .chain(&cause.flags)
        .chain(&summary.flags)
        .chain(&why_business.flags)
        .chain(&why_technical.flags)
        .cloned()
        .collect();
    let label_text = if label.flags.is_empty() {
        label.text
    } else {
        format!("{} group", level_name(n.level))
    };
    (flags, label_text, cause.text, summary.text)
}
