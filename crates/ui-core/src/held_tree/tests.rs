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
        severity_together: None,
    }
}

fn tree() -> TreeView {
    TreeView {
        run_id: "run".to_string(),
        group_reviewed: true,
        // The second Fix has no name: an older server sends none.
        fix_names: [("fix:aaaaaaaaaaaa".to_string(), "Query helpers".to_string())].into(),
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
        stopped: None,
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
        // By site key (#612): k1 and k2 in rule group 0, k3 in rule group 1, all one Fix.
        fixes: [
            ("k1".to_string(), "fix:aaaaaaaaaaaa".to_string()),
            ("k2".to_string(), "fix:aaaaaaaaaaaa".to_string()),
            ("k3".to_string(), "fix:aaaaaaaaaaaa".to_string()),
        ]
        .into(),
        ..ExportGateView::default()
    }
}

#[test]
fn held_rows_are_one_tree_area_fix_rule_group_place_row_with_counts() {
    let t = held_tree(&gate(), &tree());
    let areas: Vec<(&str, usize)> = t.iter().map(|n| (n.label.as_str(), n.count)).collect();
    assert_eq!(areas, [("Security", 4), (NOT_PLACED, 1)]);
    let security = &t[0];
    assert_eq!(security.level, HeldLevel::Area);
    // Under the Area, the Fixes, most held first: the Fix of three rows, then "No Fix" (the .env
    // row, whose rule group is in no Fix).
    let fixes: Vec<(&str, usize)> = security
        .children
        .iter()
        .map(|n| (n.label.as_str(), n.count))
        .collect();
    assert_eq!(fixes, [("Query helpers (aaaaaaaaaaaa)", 3), (NO_FIX, 1)]);
    let fix = &security.children[0];
    assert_eq!(fix.level, HeldLevel::Fix);
    assert_eq!(
        fix.door,
        Some(Door::Node {
            id: "sub:SEC-1/0".to_string()
        }),
        "Open Fix lands on its first rule group in the review tree"
    );
    let groups: Vec<(&str, usize)> = fix
        .children
        .iter()
        .map(|n| (n.label.as_str(), n.count))
        .collect();
    assert_eq!(
        groups,
        [
            ("Query helpers (SEC-1: Raw SQL)", 2),
            ("Report builders (SEC-1: Raw SQL)", 1)
        ]
    );
    let place = &fix.children[0].children[0];
    assert_eq!(place.level, HeldLevel::Place);
    assert_eq!((place.label.as_str(), place.count), ("src/db.rs:10", 2));
    assert_eq!(place.children.len(), 2, "rows stay grouped by place");
    assert!(place
        .children
        .iter()
        .all(|r| r.level == HeldLevel::Row && r.count == 1));
    // The twice-refused row is one row naming both reasons.
    let report = &fix.children[1].children[0].children;
    assert_eq!(report.len(), 1);
    assert!(
        report[0].reason.contains("evidence unverified"),
        "{}",
        report[0].reason
    );
    // A whole file.
    let no_fix = &security.children[1];
    assert_eq!(no_fix.children[0].children[0].label, ".env (whole file)");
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
    fn walk<'a>(n: &'a HeldNode, path: &[&'a str], out: &mut Vec<(Vec<&'a str>, &'a HeldNode)>) {
        let mut here = path.to_vec();
        here.push(n.label.as_str());
        if n.level == HeldLevel::Row {
            out.push((here, n));
            return;
        }
        for c in &n.children {
            walk(c, &here, out);
        }
    }
    for n in &t {
        walk(n, &[], &mut rows);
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
    assert!(!path.contains(&"AI-0042"), "{path:?}");
    let (_, k1) = rows.iter().find(|(_, r)| r.id == "k1").unwrap();
    assert_eq!(k1.label, "SEC-1", "a row with no fit keeps its own rule");
}

// ── Round 2: the PO's order (Area, Fix, Rule group, place, rows), counts never partial ──────

/// Every node of `level` anywhere in `nodes`.
fn all_at<'a>(nodes: &'a [HeldNode], level: HeldLevel, out: &mut Vec<&'a HeldNode>) {
    for n in nodes {
        if n.level == level {
            out.push(n);
        }
        all_at(&n.children, level, out);
    }
}

fn two_area_tree() -> TreeView {
    let mut t = tree();
    t.nodes
        .push(node("cat:data", TreeLevel::Category, None, "Data"));
    t.nodes.push(node(
        "rule:DATA-1",
        TreeLevel::Rule,
        Some("cat:data"),
        "DATA-1: Unbounded query",
    ));
    t.nodes.push(node(
        "sub:DATA-1/0",
        TreeLevel::Subgroup,
        Some("rule:DATA-1"),
        "Report queries",
    ));
    t
}

/// A Fix that covers two rule groups is ONE node with the summed count, directly under its Area,
/// and its rule groups sit under it.
#[test]
fn a_fix_across_two_rule_groups_shows_once_with_the_summed_count() {
    let mut g = gate();
    g.fixes = [
        ("k1", "fix:aaaaaaaaaaaa"),
        ("k2", "fix:aaaaaaaaaaaa"),
        ("k3", "fix:aaaaaaaaaaaa"),
    ]
    .into_iter()
    .map(|(k, f)| (k.to_string(), f.to_string()))
    .collect();
    let t = held_tree(&g, &tree());
    let mut fixes = Vec::new();
    all_at(&t, HeldLevel::Fix, &mut fixes);
    let ours: Vec<&&HeldNode> = fixes
        .iter()
        .filter(|f| f.label == "Query helpers (aaaaaaaaaaaa)")
        .collect();
    assert_eq!(ours.len(), 1, "the Fix shows once: {t:#?}");
    assert_eq!(ours[0].count, 3, "with every held row of both rule groups");
    let security = t.iter().find(|a| a.label == "Security").unwrap();
    assert!(
        security
            .children
            .iter()
            .any(|c| c.level == HeldLevel::Fix && c.label == "Query helpers (aaaaaaaaaaaa)"),
        "the Fix sits right under its Area: {security:#?}"
    );
    let groups: Vec<&str> = ours[0].children.iter().map(|c| c.label.as_str()).collect();
    assert_eq!(groups.len(), 2, "its two rule groups under it: {groups:?}");
}

/// A Fix with places in two Areas shows ONCE, under the Area of its first place, and names the
/// other Area; its count is never split.
#[test]
fn a_fix_across_two_areas_shows_once_under_its_first_places_area() {
    let mut g = gate();
    g.held.push(held(
        "k8",
        "DATA-1",
        "sub:DATA-1/0",
        "src/report.rs",
        40,
        HoldReason::JunkContent,
    ));
    g.fixes = [("k3", "fix:bbbbbbbbbbbb"), ("k8", "fix:bbbbbbbbbbbb")]
        .into_iter()
        .map(|(k, f)| (k.to_string(), f.to_string()))
        .collect();
    let t = held_tree(&g, &two_area_tree());
    let mut fixes = Vec::new();
    all_at(&t, HeldLevel::Fix, &mut fixes);
    let ours: Vec<&&HeldNode> = fixes
        .iter()
        .filter(|f| f.label == "Fix bbbbbbbbbbbb")
        .collect();
    assert_eq!(ours.len(), 1, "the Fix shows once: {t:#?}");
    assert_eq!(ours[0].count, 2, "the count is never partial");
    // Its first place is src/report.rs:4 (Security), before src/report.rs:40 (Data).
    let security = t.iter().find(|a| a.label == "Security").unwrap();
    assert!(security
        .children
        .iter()
        .any(|c| c.label == "Fix bbbbbbbbbbbb"));
    // The Data row is counted with its Fix, under Security; no other Area lists the Fix, and the
    // Fix names the other Area it reaches.
    assert!(
        t.iter()
            .filter(|a| a.label != "Security")
            .all(|a| !a.children.iter().any(|c| c.label == "Fix bbbbbbbbbbbb")),
        "{t:#?}"
    );
    assert_eq!(
        ours[0].also_areas,
        ["Data"],
        "the other Area is named on the Fix"
    );
}

/// What else blocks the export is in the tree too: a group decision missing records, and a rule
/// split between options with no ruling.
#[test]
fn group_decisions_missing_records_and_split_rules_are_in_the_tree() {
    let mut g = gate();
    g.node_decisions_missing_members = vec![camerata_api_types::review_view::NodeDecisionGap {
        decision_id: "dec-000004".to_string(),
        node_id: "sub:SEC-1/0".to_string(),
        missing: vec!["k1".to_string(), "k2".to_string()],
    }];
    g.split_rules = vec![camerata_api_types::review_view::SplitRuleHold {
        repo: "acme/app".to_string(),
        rule_id: "API-VERSIONING-1".to_string(),
    }];
    let t = held_tree(&g, &tree());
    let text = format!("{t:?}");
    assert!(text.contains("no record for 2 places"), "{text}");
    assert!(text.contains("API-VERSIONING-1"), "{text}");
}

/// The gate with every one of `rows` held.
fn gate_of(rows: &[camerata_api_types::review_view::SiteRow]) -> ExportGateView {
    ExportGateView {
        held: rows
            .iter()
            .map(|r| HeldRow {
                key: r.site_key.clone(),
                path: r.path.clone(),
                line: r.line,
                rule_id: r.rule_id.clone(),
                reason: HoldReason::CriticalWithoutDecision,
                detail: String::new(),
                node_id: r.group_path.get(2).cloned().unwrap_or_default(),
                stopped: None,
            })
            .collect(),
        fixes: rows
            .iter()
            .filter(|r| !r.fix_id.is_empty())
            .map(|r| (r.site_key.clone(), r.fix_id.clone()))
            .collect(),
        ..ExportGateView::default()
    }
}

/// At the scale of a large run (the 30,000 site fixture, every row held), the tree is built in
/// time linear in the rows. The old builder scanned every row it had placed for each new one,
/// which is quadratic.
///
/// No wall time is asserted, because a loaded machine misses any. The rows are built once whole
/// and once in ten parts, one straight after the other. Linear work costs the same both ways;
/// quadratic work costs ten times as much in one piece. Both take about as long, so load slows
/// both alike, and the quickest of five rounds leaves out a pause that hits one of them.
#[test]
fn the_tree_of_thirty_thousand_held_rows_is_built_quickly() {
    const PARTS: usize = 10;
    const ROUNDS: usize = 5;
    let ds = crate::test_support::review_fixtures::dataset_30k();
    let whole = gate_of(&ds.rows);
    let parts: Vec<ExportGateView> = ds
        .rows
        .chunks(ds.rows.len().div_ceil(PARTS))
        .map(gate_of)
        .collect();
    assert!(whole.held.len() >= 30_000, "{}", whole.held.len());
    assert_eq!(parts.len(), PARTS);
    let time = |gates: &[ExportGateView]| {
        let start = std::time::Instant::now();
        let held: usize = gates
            .iter()
            .flat_map(|g| held_tree(g, &ds.tree))
            .map(|a| a.count)
            .sum();
        let took = start.elapsed();
        assert_eq!(held, whole.held.len(), "every row once");
        took
    };
    let rounds: Vec<_> = (0..ROUNDS)
        .map(|_| (time(std::slice::from_ref(&whole)), time(&parts)))
        .collect();
    let in_one = rounds.iter().map(|r| r.0).min().unwrap();
    let in_parts = rounds.iter().map(|r| r.1).min().unwrap();
    assert!(
        in_one < in_parts * 3,
        "30,000 held rows took {in_one:?} in one piece and {in_parts:?} in {PARTS}: {rounds:?}"
    );
}

// ── Round 3 ──────────────────────────────────────────────────────────────────────────────────

/// A Fix is listed under the Area of its first place among ALL its places (the server's
/// `fix_homes`), not its first held one: ruling the rows of one Area does not move it.
#[test]
fn a_fix_stays_under_the_area_of_its_first_place_whatever_is_still_held() {
    let mut g = ExportGateView {
        held: vec![held(
            "k8",
            "DATA-1",
            "sub:DATA-1/0",
            "src/report.rs",
            40,
            HoldReason::JunkContent,
        )],
        ..ExportGateView::default()
    };
    g.fixes
        .insert("k8".to_string(), "fix:bbbbbbbbbbbb".to_string());
    // Its first place is in Security (ruled already); only a Data row is still held.
    g.fix_homes
        .insert("fix:bbbbbbbbbbbb".to_string(), "cat:security".to_string());
    let t = held_tree(&g, &two_area_tree());
    let security = t
        .iter()
        .find(|a| a.id == "cat:security")
        .expect("its home Area");
    assert!(
        security
            .children
            .iter()
            .any(|c| c.label == "Fix bbbbbbbbbbbb"),
        "the Fix stays under the Area of its first place: {t:#?}"
    );
    let fix = &security.children[0];
    assert_eq!(
        fix.also_areas,
        ["Data"],
        "and names the Area its held row is in"
    );
}

/// Each node is named by what it is: the groups of rows with no Fix or no rule group, and the
/// other holds, carry no level name they are not; an entry under Other holds is named for what
/// its button does, and two group decisions on one node have ids of their own.
#[test]
fn every_node_is_named_by_what_it_is_and_entries_have_unique_ids() {
    let mut g = gate();
    let gap = |id: &str| camerata_api_types::review_view::NodeDecisionGap {
        decision_id: id.to_string(),
        node_id: "sub:SEC-1/0".to_string(),
        missing: vec!["k1".to_string()],
    };
    g.node_decisions_missing_members = vec![gap("dec-000004"), gap("dec-000009")];
    g.split_rules = vec![camerata_api_types::review_view::SplitRuleHold {
        repo: "acme/app".to_string(),
        rule_id: "API-VERSIONING-1".to_string(),
    }];
    let t = held_tree(&g, &tree());
    let mut all = Vec::new();
    fn walk<'a>(n: &'a [HeldNode], out: &mut Vec<&'a HeldNode>) {
        for x in n {
            out.push(x);
            walk(&x.children, out);
        }
    }
    walk(&t, &mut all);
    for n in &all {
        let named = format!("{}{}", n.level_label(), n.label);
        assert!(!named.starts_with("Area: Other holds"), "{named}");
        assert!(
            !named.starts_with("Fix: No Fix") && !named.starts_with(&format!("Fix: {NO_FIX}")),
            "{named}"
        );
        assert!(
            !named.starts_with(&format!("Area: {NOT_PLACED}")),
            "{named}"
        );
    }
    let other = t
        .iter()
        .find(|a| a.label == OTHER_HOLDS)
        .expect("other holds");
    assert_eq!(other.level_label(), "", "Other holds is not an Area");
    let gaps: Vec<&HeldNode> = other
        .children
        .iter()
        .filter(|c| c.label.starts_with("Group decision"))
        .collect();
    assert_eq!(gaps.len(), 2);
    assert_ne!(
        gaps[0].id, gaps[1].id,
        "two decisions on one node have ids of their own"
    );
    assert!(
        gaps.iter().all(|c| c.action == "Open in Review"),
        "{gaps:?}"
    );
    let split = other
        .children
        .iter()
        .find(|c| c.label.contains("API-VERSIONING-1"))
        .unwrap();
    assert_eq!(split.action, "Open the rule");
    // A held row's button goes to the row.
    assert!(all
        .iter()
        .filter(|n| n.level == HeldLevel::Row && !n.level_label().is_empty())
        .all(|n| n.action == "Go to row"));
}

/// A split rule's door opens its rule in the review tree when the tree has that rule; with no such
/// node it has no button, rather than one that opens nothing.
#[test]
fn a_split_rules_door_opens_a_rule_the_tree_has_or_there_is_none() {
    let mut g = gate();
    g.split_rules = vec![
        camerata_api_types::review_view::SplitRuleHold {
            repo: "acme/app".to_string(),
            rule_id: "SEC-2".to_string(),
        },
        camerata_api_types::review_view::SplitRuleHold {
            repo: "acme/app".to_string(),
            rule_id: "NOT-IN-THE-TREE-9".to_string(),
        },
    ];
    let t = held_tree(&g, &tree());
    let other = t.iter().find(|a| a.label == OTHER_HOLDS).unwrap();
    let known = other
        .children
        .iter()
        .find(|c| c.label.contains("SEC-2"))
        .unwrap();
    assert_eq!(
        known.door,
        Some(Door::Node {
            id: "rule:SEC-2".to_string()
        })
    );
    let unknown = other
        .children
        .iter()
        .find(|c| c.label.contains("NOT-IN-THE-TREE-9"))
        .unwrap();
    assert_eq!(unknown.door, None, "no button that opens nothing");
}
