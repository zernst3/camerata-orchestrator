//! The export-blocked panel's held work as ONE tree (#613). Order, as the PO ruled it on #613:
//! Area, then Fix, then Rule group, then place and rows, with the count of held rows at each level,
//! so the reviewer works Fix by Fix.
//!
//! * Counts are never partial: a Fix shows ONCE, under the Area of its first place (by repository,
//!   file and line), and lists the other Areas it reaches on its node.
//! * Rows stay grouped by place.
//! * A row is named by its counted rule (#616, #696): the library rule it was fitted to
//!   (`ExportGateView::fitted_rules`), else its own.
//! * What else blocks the export sits in the tree too, under "Other holds": a group decision missing
//!   records for some of its rows, and a rule split between options with no ruling.
//!
//! Pure, and linear in the held rows: every lookup is a map. The rows, their reasons and their
//! doors are the panel's own ([`crate::tree::export::gate_rows`]), so the tree cannot drift from
//! the line or the table. A row with no place in the review tree sits under "Not in a rule group".

use std::collections::HashMap;

use camerata_api_types::review_view::{ExportGateView, HeldRow, TreeLevel, TreeNodeView, TreeView};

use crate::tree::export::{gate_rows, Door, GateRowKind};

/// The label of the Area of a row with no rule group.
pub const NOT_PLACED: &str = "Not in a rule group";
/// The label of the Fix level for rows in no Fix.
pub const NO_FIX: &str = "No Fix";
/// The label of the top node that lists what blocks the export besides rows.
pub const OTHER_HOLDS: &str = "Other holds";

/// The level of a node of the held tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum HeldLevel {
    Area,
    Fix,
    RuleGroup,
    Place,
    Row,
}

impl HeldLevel {
    /// The level's name as the panel shows it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Area => "Area",
            Self::Fix => "Fix",
            Self::RuleGroup => "Rule group",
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
    /// A row: why it is held, in words. A Fix: where its door leads.
    pub reason: String,
    /// A row: where its button goes. A Fix: the first of its rule groups in the review tree.
    pub door: Option<Door>,
    /// A Fix: the other Areas it reaches (it is listed once, under the Area of its first place).
    pub also_areas: Vec<String>,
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
            also_areas: Vec::new(),
        }
    }

    /// The `count` the panel shows beside the label: "3 held".
    pub fn count_text(&self) -> String {
        format!("{} held", crate::tree::thousands(self.count))
    }
}

/// A node under construction: its children by id, so finding one is a map lookup.
struct Building {
    node: HeldNode,
    at: HashMap<String, usize>,
    kids: Vec<Building>,
}

impl Building {
    fn new(level: HeldLevel, id: &str, label: &str) -> Self {
        Self {
            node: HeldNode::branch(level, id, label),
            at: HashMap::new(),
            kids: Vec::new(),
        }
    }

    fn child(&mut self, level: HeldLevel, id: &str, label: &str) -> &mut Building {
        let i = match self.at.get(id) {
            Some(i) => *i,
            None => {
                self.kids.push(Building::new(level, id, label));
                self.at.insert(id.to_string(), self.kids.len() - 1);
                self.kids.len() - 1
            }
        };
        &mut self.kids[i]
    }

    fn finish(self) -> HeldNode {
        let mut node = self.node;
        node.children = self.kids.into_iter().map(Building::finish).collect();
        node
    }
}

fn place_text(row: &HeldRow) -> String {
    if row.line == 0 {
        format!("{} (whole file)", row.path)
    } else {
        format!("{}:{}", row.path, row.line)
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

/// A row's place in a Fix's order: file, then line.
type PlaceOrder = (String, usize);
/// An Area as (review tree node id, label).
type AreaRef = (String, String);

/// One held row, placed.
struct Placed<'a> {
    row: &'a HeldRow,
    area: AreaRef,
    group: (String, String),
    fix: String,
    reason: String,
    door: Door,
    label: String,
    /// Sorts the Fix's places: repository is not on the row, so file and line.
    order: PlaceOrder,
}

/// The held tree: one node per Area with held rows, in the review tree's order (rows with no rule
/// group, then "Other holds", last).
pub fn held_tree(gate: &ExportGateView, tree: &TreeView) -> Vec<HeldNode> {
    let index: HashMap<&str, (usize, &TreeNodeView)> = tree
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id.as_str(), (i, n)))
        .collect();
    let rank = |id: &str| index.get(id).map_or(usize::MAX, |(i, _)| *i);
    let held_by_key: HashMap<&str, &HeldRow> = gate
        .held
        .iter()
        .chain(&gate.merged_without_decision)
        .rev()
        .map(|r| (r.key.as_str(), r))
        .collect();

    let mut placed: Vec<Placed> = Vec::new();
    let mut gaps = Vec::new();
    for g in gate_rows(gate) {
        if g.kind == GateRowKind::Gap {
            gaps.push(g);
            continue;
        }
        let Some(row) = held_by_key.get(g.key.as_str()).copied() else {
            continue;
        };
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
        let fitted = gate
            .fitted_rules
            .get(&row.key)
            .map(String::as_str)
            .filter(|r| !r.trim().is_empty());
        let counted = fitted.unwrap_or(row.rule_id.as_str());
        let group = match (sub, rule) {
            (Some(s), Some(r)) => (s.id.clone(), format!("{} ({})", s.label, r.label)),
            (Some(s), None) => (s.id.clone(), s.label.clone()),
            _ => (format!("rule:{counted}"), counted.to_string()),
        };
        placed.push(Placed {
            row,
            area: area.map_or_else(
                || (String::new(), NOT_PLACED.to_string()),
                |a| (a.id.clone(), a.label.clone()),
            ),
            group,
            fix: gate.fixes.get(&row.key).cloned().unwrap_or_default(),
            reason: g.reason,
            door: g.door,
            label: row_label(&row.rule_id, fitted),
            order: (row.path.clone(), row.line),
        });
    }

    // Each Fix goes under the Area of its first place, and names the others.
    let mut fix_home: HashMap<&str, (&PlaceOrder, &AreaRef)> = HashMap::new();
    let mut fix_areas: HashMap<&str, Vec<&AreaRef>> = HashMap::new();
    for p in placed.iter().filter(|p| !p.fix.is_empty()) {
        let home = fix_home
            .entry(p.fix.as_str())
            .or_insert((&p.order, &p.area));
        if p.order < *home.0 {
            *home = (&p.order, &p.area);
        }
        let areas = fix_areas.entry(p.fix.as_str()).or_default();
        if !areas.contains(&&p.area) {
            areas.push(&p.area);
        }
    }

    let mut root = Building::new(HeldLevel::Area, "", "");
    for p in &placed {
        let (area, fix_id, fix_label) = if p.fix.is_empty() {
            (&p.area, String::from("nofix"), NO_FIX.to_string())
        } else {
            let home = fix_home[p.fix.as_str()].1;
            (
                home,
                p.fix.clone(),
                format!("Fix {}", p.fix.trim_start_matches("fix:")),
            )
        };
        let a = root.child(HeldLevel::Area, &area.0, &area.1);
        a.node.count += 1;
        let f = a.child(HeldLevel::Fix, &fix_id, &fix_label);
        f.node.count += 1;
        let g = f.child(HeldLevel::RuleGroup, &p.group.0, &p.group.1);
        g.node.count += 1;
        let place = place_text(p.row);
        let pl = g.child(HeldLevel::Place, &place, &place);
        pl.node.count += 1;
        let r = pl.child(HeldLevel::Row, &p.row.key, &p.label);
        r.node.count = 1;
        r.node.reason = p.reason.clone();
        r.node.door = Some(p.door.clone());
    }
    let mut areas: Vec<HeldNode> = root.kids.into_iter().map(Building::finish).collect();

    // Order: the review tree's for Areas and rule groups; the Fix with the most held rows first.
    fn sort(nodes: &mut [HeldNode], rank: &dyn Fn(&str) -> usize) {
        nodes.sort_by(|a, b| match a.level {
            HeldLevel::Area | HeldLevel::RuleGroup => rank(&a.id)
                .cmp(&rank(&b.id))
                .then_with(|| a.label.cmp(&b.label)),
            HeldLevel::Fix => b.count.cmp(&a.count).then_with(|| a.id.cmp(&b.id)),
            HeldLevel::Place | HeldLevel::Row => std::cmp::Ordering::Equal,
        });
        for n in nodes.iter_mut() {
            sort(&mut n.children, rank);
        }
    }
    sort(&mut areas, &rank);

    // A Fix's door is the first of its rule groups in the review tree; it names the other Areas.
    for area in &mut areas {
        for fix in area.children.iter_mut().filter(|f| f.id != "nofix") {
            if let Some(first) = fix.children.iter().find(|g| g.id.starts_with("sub:")) {
                fix.reason = format!("Opens its rule group {} in Review", first.label);
                fix.door = Some(Door::Node {
                    id: first.id.clone(),
                });
            }
            if let Some(list) = fix_areas.get(fix.id.as_str()) {
                fix.also_areas = list
                    .iter()
                    .filter(|a| a.0 != area.id)
                    .map(|a| a.1.clone())
                    .collect();
            }
        }
    }

    // What blocks the export besides rows.
    let mut other = HeldNode::branch(HeldLevel::Area, "other", OTHER_HOLDS);
    for g in gaps {
        other.children.push(HeldNode {
            level: HeldLevel::Row,
            id: g.place.clone(),
            label: format!("Group decision on {}", g.place),
            count: 1,
            children: Vec::new(),
            reason: g.reason,
            door: Some(g.door),
            also_areas: Vec::new(),
        });
    }
    for s in &gate.split_rules {
        other.children.push(HeldNode {
            level: HeldLevel::Row,
            id: format!("split:{}:{}", s.repo, s.rule_id),
            label: format!("{} in {}", s.rule_id, s.repo),
            count: 1,
            children: Vec::new(),
            reason: "split between options with no ruling: accept one or leave it to the client"
                .to_string(),
            door: Some(Door::Node {
                id: format!("rule:{}", s.rule_id),
            }),
            also_areas: Vec::new(),
        });
    }
    other.count = other.children.len();
    if other.count > 0 {
        areas.push(other);
    }
    areas
}

#[cfg(test)]
mod tests;
