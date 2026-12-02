//! #613: the held work as one tree, Fix by Fix.

use camerata_api_types::review_view::{
    ExportGateView, HeldRow, HoldReason, NodeCountsView, SummarySource, TreeLevel, TreeNodeKind,
    TreeNodeView, TreeView,
};

use super::*;

fn node(id: &str, level: TreeLevel, parent: Option<&str>, label: &str) -> TreeNodeView {
    TreeNodeView {
        id: id.to_string(),
        level,
        parent: parent.map(str::to_string),
        label: label.to_string(),
        kind: TreeNodeKind::Bulk,
        cause: None,
        summary: None,
        summary_source: SummarySource::Model,
        why_business: None,
        why_technical: None,
        flags: Vec::new(),
        thrown_out: false,
        counts: NodeCountsView::default(),
        decision: None,
        summary_edit: None,
        why_business_edit: None,
        why_technical_edit: None,
    }
}

fn tree() -> TreeView {
    TreeView {
        run_id: "run".to_string(),
        group_reviewed: true,
        nodes: vec![
            node("cat:security", TreeLevel::Category, None, "Security"),
            node(
                "rule:SEC-1",
                TreeLevel::Rule,
                Some("cat:security"),
                "SEC-1: Raw SQL",
            ),
            node(
                "sub:SEC-1/0",
                TreeLevel::Subgroup,
                Some("rule:SEC-1"),
                "Query helpers",
            ),
            node(
                "sub:SEC-1/1",
                TreeLevel::Subgroup,
                Some("rule:SEC-1"),
                "Report builders",
            ),
            node(
                "rule:SEC-2",
                TreeLevel::Rule,
                Some("cat:security"),
                "SEC-2: Secrets",
            ),
            node(
                "sub:SEC-2/0",
                TreeLevel::Subgroup,
                Some("rule:SEC-2"),
                "Config files",
            ),
        ],
    }
}

fn held(key: &str, rule: &str, node: &str, path: &str, line: usize, reason: HoldReason) -> HeldRow {
    HeldRow {
        key: key.to_string(),
        path: path.to_string(),
        line,
        rule_id: rule.to_string(),
        reason,
        detail: String::new(),
        node_id: node.to_string(),
    }
}

fn gate() -> ExportGateView {
    ExportGateView {
        held: vec![
            held(
                "k1",
                "SEC-1",
                "sub:SEC-1/0",
                "src/db.rs",
                10,
                HoldReason::EvidenceUnverified,
            ),
            held(
                "k2",
                "SEC-1",
                "sub:SEC-1/0",
                "src/db.rs",
                10,
                HoldReason::JunkContent,
            ),
            held(
                "k3",
                "SEC-1",
                "sub:SEC-1/1",
                "src/report.rs",
                4,
                HoldReason::CriticalWithoutDecision,
            ),
            held(
                "k4",
                "SEC-2",
                "sub:SEC-2/0",
                ".env",
                0,
                HoldReason::CriticalWithoutDecision,
            ),
            held("k5", "AI-NOTE", "", "src/x.rs", 1, HoldReason::JunkContent),
            // A row two checks refuse is one row.
            held(
                "k3",
                "SEC-1",
                "sub:SEC-1/1",
                "src/report.rs",
                4,
                HoldReason::EvidenceUnverified,
            ),
        ],
        fixes: [
            ("sub:SEC-1/0".to_string(), "fix:aaaaaaaaaaaa".to_string()),
            ("sub:SEC-1/1".to_string(), "fix:aaaaaaaaaaaa".to_string()),
        ]
        .into(),
        ..ExportGateView::default()
    }
}

#[test]
fn held_rows_are_one_tree_area_rule_rule_group_fix_place_row_with_counts() {
    let t = held_tree(&gate(), &tree());
    let areas: Vec<(&str, usize)> = t.iter().map(|n| (n.label.as_str(), n.count)).collect();
    assert_eq!(areas, [("Security", 4), (NOT_PLACED, 1)]);
    let security = &t[0];
    assert_eq!(security.level, HeldLevel::Area);
    let rules: Vec<(&str, usize)> = security
        .children
        .iter()
        .map(|n| (n.label.as_str(), n.count))
        .collect();
    assert_eq!(rules, [("SEC-1: Raw SQL", 3), ("SEC-2: Secrets", 1)]);
    let groups = &security.children[0].children;
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0].level, HeldLevel::RuleGroup);
    assert_eq!(
        (groups[0].label.as_str(), groups[0].count),
        ("Query helpers", 2)
    );
    let fix = &groups[0].children[0];
    assert_eq!(fix.level, HeldLevel::Fix);
    assert_eq!((fix.label.as_str(), fix.count), ("Fix aaaaaaaaaaaa", 2));
    let place = &fix.children[0];
    assert_eq!(place.level, HeldLevel::Place);
    assert_eq!((place.label.as_str(), place.count), ("src/db.rs:10", 2));
    assert_eq!(place.children.len(), 2, "two rows at the place");
    assert!(place
        .children
        .iter()
        .all(|r| r.level == HeldLevel::Row && r.count == 1));
    // The twice-refused row is one row naming both reasons.
    let report = &groups[1].children[0].children[0].children;
    assert_eq!(report.len(), 1);
    assert!(
        report[0].reason.contains("evidence unverified"),
        "{}",
        report[0].reason
    );
    // A rule group in no Fix, and a whole file.
    let secrets = &security.children[1].children[0].children[0];
    assert_eq!(secrets.label, NO_FIX);
    assert_eq!(secrets.children[0].label, ".env (whole file)");
    // The count at the top is every held row once.
    assert_eq!(t.iter().map(|n| n.count).sum::<usize>(), 5);
    assert_eq!(security.count_text(), "4 held");
}

#[test]
fn a_rows_button_opens_the_row_and_an_engine_check_hold_opens_its_card() {
    let mut g = gate();
    g.held.push(held(
        "k6",
        "SEC-2",
        "sub:SEC-2/0",
        ".env",
        0,
        HoldReason::EngineCheckNoWithoutCorrection,
    ));
    let t = held_tree(&g, &tree());
    fn rows(n: &HeldNode, out: &mut Vec<HeldNode>) {
        if n.level == HeldLevel::Row {
            out.push(n.clone());
        }
        for c in &n.children {
            rows(c, out);
        }
    }
    let mut all = Vec::new();
    for n in &t {
        rows(n, &mut all);
    }
    let k1 = all.iter().find(|r| r.id == "k1").unwrap();
    assert_eq!(
        k1.door,
        Some(Door::Site {
            key: "k1".to_string(),
            rule_id: "SEC-1".to_string(),
            node_id: "sub:SEC-1/0".to_string()
        })
    );
    let k6 = all.iter().find(|r| r.id == "k6").unwrap();
    assert_eq!(
        k6.door,
        Some(Door::EngineCard {
            key: "k6".to_string()
        })
    );
}

/// #696 / #616: a row the finder filed under a name of its own that was fitted to a library rule
/// is named, and grouped when it has no rule group, by the library rule: the counted rule every
/// other surface names it by. The finder's own name stays as detail.
#[test]
fn a_fitted_row_is_named_by_its_counted_rule() {
    let mut g = ExportGateView {
        held: vec![
            held(
                "k7",
                "AI-0042",
                "",
                "src/sql.rs",
                3,
                HoldReason::JunkContent,
            ),
            held(
                "k1",
                "SEC-1",
                "sub:SEC-1/0",
                "src/db.rs",
                10,
                HoldReason::EvidenceUnverified,
            ),
        ],
        ..ExportGateView::default()
    };
    g.fitted_rules.insert("k7".to_string(), "SEC-1".to_string());
    let t = held_tree(&g, &tree());
    let mut rows = Vec::new();
    fn walk<'a>(n: &'a HeldNode, path: Vec<&'a str>, out: &mut Vec<(Vec<&'a str>, &'a HeldNode)>) {
        let mut here = path.clone();
        here.push(n.label.as_str());
        if n.level == HeldLevel::Row {
            out.push((here, n));
            return;
        }
        for c in &n.children {
            walk(c, here.clone(), out);
        }
    }
    for n in &t {
        walk(n, Vec::new(), &mut rows);
    }
    let (path, k7) = rows
        .iter()
        .find(|(_, r)| r.id == "k7")
        .expect("the fitted row");
    assert_eq!(k7.label, "SEC-1 (filed by the finder as AI-0042)");
    assert!(
        path.contains(&"SEC-1"),
        "with no rule group it sits under its counted rule, not its own name: {path:?}"
    );
    assert!(!path.iter().any(|p| *p == "AI-0042"), "{path:?}");
    let (_, k1) = rows.iter().find(|(_, r)| r.id == "k1").unwrap();
    assert_eq!(k1.label, "SEC-1", "a row with no fit keeps its own rule");
}
