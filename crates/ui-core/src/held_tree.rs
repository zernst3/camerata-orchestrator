//! The export-blocked panel's held work as ONE tree (#613, owner ruling 2026-11-28): Area, Rule,
//! Rule group, Fix, place, row, with the count of held rows at each level, so the reviewer works
//! Fix by Fix.
//!
//! Rows are named by their counted rule (#616, #696): the library rule a row was fitted to
//! (`ExportGateView::fitted_rules`), else its own.
//!
//! Pure: it reads the rows the gate holds ([`ExportGateView`]) and the review tree's nodes
//! ([`TreeView`]) for the Area, Rule and Rule group above each row. Nothing is recomputed about
//! which rows are held: the rows are exactly the gate's. A row the gate refuses twice is one row
//! naming both reasons. A row with no place in the tree sits under "Not in a rule group".

use std::collections::HashMap;

use camerata_api_types::review_view::{ExportGateView, HeldRow, HoldReason, TreeLevel, TreeView};

use crate::tree::export::Door;

/// The label of the branch a row with no rule group sits under, at every level above the place.
pub const NOT_PLACED: &str = "Not in a rule group";
/// The label of the Fix level for a rule group that is in no Fix.
pub const NO_FIX: &str = "No Fix";

/// The level of a node of the held tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum HeldLevel {
    Area,
    Rule,
    RuleGroup,
    Fix,
    Place,
    Row,
}

impl HeldLevel {
    /// The level's name as the panel shows it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Area => "Area",
            Self::Rule => "Rule",
            Self::RuleGroup => "Rule group",
            Self::Fix => "Fix",
            Self::Place => "Place",
            Self::Row => "Row",
        }
    }
}

/// One node of the held tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeldNode {
    pub level: HeldLevel,
    /// Unique among its siblings: the tree node id, the Fix id, `path:line`, or the site key.
    pub id: String,
    pub label: String,
    /// Held rows under this node (1 for a row).
    pub count: usize,
    pub children: Vec<HeldNode>,
    /// A row only: why it is held, in words, and where its button goes.
    pub reason: String,
    pub door: Option<Door>,
}

impl HeldNode {
    fn branch(level: HeldLevel, id: &str, label: &str) -> Self {
        Self {
            level,
            id: id.to_string(),
            label: label.to_string(),
            count: 0,
            children: Vec::new(),
            reason: String::new(),
            door: None,
        }
    }

    fn child(&mut self, level: HeldLevel, id: &str, label: &str) -> &mut HeldNode {
        let at = match self.children.iter().position(|c| c.id == id) {
            Some(i) => i,
            None => {
                self.children.push(Self::branch(level, id, label));
                self.children.len() - 1
            }
        };
        &mut self.children[at]
    }

    /// The `count` line the panel shows beside the label: "3 held".
    pub fn count_text(&self) -> String {
        format!("{} held", crate::tree::thousands(self.count))
    }
}

/// The gate's rows, one per site key, in the gate's order (held first, then merged without a
/// decision), with every reason that holds each.
fn gate_rows(gate: &ExportGateView) -> Vec<(HeldRow, Vec<HoldReason>, Vec<String>)> {
    let mut rows: Vec<(HeldRow, Vec<HoldReason>, Vec<String>)> = Vec::new();
    for r in gate.held.iter().chain(&gate.merged_without_decision) {
        let words = if r.detail.is_empty() {
            r.reason.phrase().to_string()
        } else {
            r.detail.clone()
        };
        match rows.iter_mut().find(|(row, _, _)| row.key == r.key) {
            Some((_, reasons, all_words)) => {
                reasons.push(r.reason);
                if !all_words.contains(&words) {
                    all_words.push(words);
                }
            }
            None => rows.push((r.clone(), vec![r.reason], vec![words])),
        }
    }
    rows
}

/// Where a row's button goes: the Engine Check card for a row held only for an uncorrected
/// Engine Check No, else the row in the tree.
fn door_of(row: &HeldRow, reasons: &[HoldReason]) -> Door {
    if reasons
        .iter()
        .all(|r| *r == HoldReason::EngineCheckNoWithoutCorrection)
    {
        Door::EngineCard {
            key: row.key.clone(),
        }
    } else {
        Door::Site {
            key: row.key.clone(),
            rule_id: row.rule_id.clone(),
            node_id: row.node_id.clone(),
        }
    }
}

/// A row's name: its counted rule, with the finder's own name as detail when the row was fitted to
/// a library rule (the workbook's wording, `xlsx_export::vocabulary::fitted_rule_ids`).
fn row_label(own: &str, fitted: Option<&str>) -> String {
    match fitted {
        Some(library) if library != own => format!("{library} (filed by the finder as {own})"),
        _ => own.to_string(),
    }
}

fn place_text(row: &HeldRow) -> String {
    if row.line == 0 {
        format!("{} (whole file)", row.path)
    } else {
        format!("{}:{}", row.path, row.line)
    }
}

/// The held tree: one Area node per area with held rows, in the review tree's order (a row with no
/// rule group last), each level counting the held rows under it.
pub fn held_tree(gate: &ExportGateView, tree: &TreeView) -> Vec<HeldNode> {
    let index: HashMap<&str, (usize, &camerata_api_types::review_view::TreeNodeView)> = tree
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id.as_str(), (i, n)))
        .collect();
    let mut root = HeldNode::branch(HeldLevel::Area, "", "");
    for (row, reasons, words) in gate_rows(gate) {
        let sub = index.get(row.node_id.as_str()).map(|(_, n)| *n);
        let rule = sub
            .and_then(|s| s.parent.as_deref())
            .and_then(|p| index.get(p))
            .map(|(_, n)| *n);
        let area = rule
            .and_then(|r| r.parent.as_deref())
            .and_then(|p| index.get(p))
            .map(|(_, n)| *n)
            .filter(|n| n.level == TreeLevel::Category);
        let (area_id, area_label) =
            area.map_or(("", NOT_PLACED), |n| (n.id.as_str(), n.label.as_str()));
        // The counted rule (#616, #696): the library rule the row was fitted to, else its own.
        let fitted = gate
            .fitted_rules
            .get(&row.key)
            .filter(|r| !r.trim().is_empty());
        let counted = fitted.map_or(row.rule_id.as_str(), String::as_str);
        let (rule_id, rule_label) = match rule {
            Some(n) => (n.id.clone(), n.label.clone()),
            None => (format!("rule:{counted}"), counted.to_string()),
        };
        let (sub_id, sub_label) =
            sub.map_or(("", NOT_PLACED), |n| (n.id.as_str(), n.label.as_str()));
        let (fix_id, fix_label) = match gate.fixes.get(&row.node_id) {
            Some(fix) => (
                fix.clone(),
                format!("Fix {}", fix.trim_start_matches("fix:")),
            ),
            None => (String::new(), NO_FIX.to_string()),
        };
        let place = place_text(&row);
        let leaf = HeldNode {
            level: HeldLevel::Row,
            id: row.key.clone(),
            label: row_label(&row.rule_id, fitted.map(String::as_str)),
            count: 1,
            children: Vec::new(),
            reason: words.join("; "),
            door: Some(door_of(&row, &reasons)),
        };
        let a = root.child(HeldLevel::Area, area_id, area_label);
        a.count += 1;
        let r = a.child(HeldLevel::Rule, &rule_id, &rule_label);
        r.count += 1;
        let g = r.child(HeldLevel::RuleGroup, sub_id, sub_label);
        g.count += 1;
        let f = g.child(HeldLevel::Fix, &fix_id, &fix_label);
        f.count += 1;
        let p = f.child(HeldLevel::Place, &place, &place);
        p.count += 1;
        p.children.push(leaf);
    }
    // The review tree's order; a branch the tree does not know goes last.
    let rank = |id: &str| index.get(id).map_or(usize::MAX, |(i, _)| *i);
    fn sort(nodes: &mut [HeldNode], rank: &dyn Fn(&str) -> usize) {
        nodes.sort_by(|a, b| match a.level {
            HeldLevel::Area | HeldLevel::Rule | HeldLevel::RuleGroup => rank(&a.id)
                .cmp(&rank(&b.id))
                .then_with(|| a.label.cmp(&b.label)),
            // The Fix with the most held rows first, so the reviewer starts where one ruling
            // clears the most.
            HeldLevel::Fix => b.count.cmp(&a.count).then_with(|| a.id.cmp(&b.id)),
            HeldLevel::Place | HeldLevel::Row => std::cmp::Ordering::Equal,
        });
        for n in nodes.iter_mut() {
            sort(&mut n.children, rank);
        }
    }
    sort(&mut root.children, &rank);
    root.children
}

#[cfg(test)]
mod tests;
