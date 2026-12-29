//! A person knows a group by its name, so one rule never prints two groups of one name (#1839).

use camerata_api_types::decisions::{Decision, DecisionState, Scope};
use camerata_api_types::edits::{Edit, EditField};

use super::super::tests::{at, decision, edit, row, sealed};
use super::super::{apply_overlay, ReviewedReport};
use super::split_group_of;
use crate::onboard::SealedReport;
use crate::review_tree::{NodeLevel, Outlier, OutlierBy, OutlierReason, TreeNode};

fn three_places() -> SealedReport {
    sealed(vec![
        row("SEC-1", "src/a.rs", 10, "let a = secret_a();"),
        row("SEC-1", "src/b.rs", 20, "let b = secret_b();"),
        row("SEC-1", "src/c.rs", 30, "let c = secret_c();"),
    ])
}

fn moved(n: usize, sealed: &SealedReport, path: &str, name: &str) -> Edit {
    edit(n, &at(sealed, path), EditField::Subgroup, "", name)
}

fn on_node(id: &str) -> Decision {
    Decision {
        scope: Scope::Node(id.to_string()),
        ..decision("dec-1", "", DecisionState::Confirmed, "")
    }
}

/// The groups of the reviewed tree: printed name and how many places.
fn groups(r: &ReviewedReport) -> Vec<(String, usize)> {
    let nodes = r.report().tree.as_ref().unwrap().nodes.iter();
    let mut all: Vec<_> = nodes
        .filter(|n| n.level == NodeLevel::Subgroup)
        .map(|n| (super::printed_label(&n.label), n.members.len()))
        .collect();
    all.sort();
    all
}

fn group_of(r: &ReviewedReport, path: &str) -> TreeNode {
    let key = at(r.report(), path).site_key;
    let nodes = r.report().tree.as_ref().unwrap().nodes.iter();
    let holds = |n: &&TreeNode| n.level == NodeLevel::Subgroup && n.members.contains(&key);
    nodes.clone().find(holds).unwrap().clone()
}

#[test]
fn a_name_chosen_from_the_list_joins_the_group_that_prints_it() {
    let sealed = three_places();
    let named = moved(1, &sealed, "src/c.rs", "3 \u{d7} 4");
    let first = apply_overlay(&sealed, &[], std::slice::from_ref(&named), &[]);
    let printed = super::printed_label(&group_of(&first, "src/c.rs").label);
    assert_ne!(
        printed, "3 \u{d7} 4",
        "the file prints another name than the typed one"
    );

    // The form offers the printed name, and the place chosen for it has the lower key too.
    for path in ["src/a.rs", "src/b.rs"] {
        let chosen = moved(2, &sealed, path, &printed);
        let both = apply_overlay(&sealed, &[], &[named.clone(), chosen], &[]);
        let of_the_name: Vec<_> = groups(&both)
            .into_iter()
            .filter(|(name, _)| *name == printed)
            .collect();
        assert_eq!(of_the_name, [(printed.clone(), 2)], "{path}");
        let group = group_of(&both, path);
        assert_eq!(group.id, group_of(&first, "src/c.rs").id);
        assert_eq!(at(both.report(), path).group_path[2], group.id);
    }
}

#[test]
fn a_place_moved_to_a_name_the_engine_gave_joins_that_group() {
    let sealed = three_places();
    let plain = apply_overlay(&sealed, &[], &[], &[]);
    let engines = group_of(&plain, "src/a.rs");
    let others = [
        moved(1, &sealed, "src/b.rs", "Test code"),
        moved(2, &sealed, "src/c.rs", "Test code"),
    ];
    let back = moved(
        3,
        &sealed,
        "src/c.rs",
        &super::printed_label(&engines.label),
    );
    let edits = [others[0].clone(), others[1].clone(), back.clone()];
    let reviewed = apply_overlay(&sealed, &[], &edits, &[]);
    let names: Vec<_> = groups(&reviewed)
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    let mut once = names.clone();
    once.dedup();
    assert_eq!(names, once, "a name twice");
    assert_eq!(group_of(&reviewed, "src/c.rs").id, engines.id);
    let tree = reviewed.report().tree.as_ref().unwrap();
    assert_eq!(
        split_group_of(tree, &back.key, &back.new).as_deref(),
        Some(engines.id.as_str()),
        "the group whose decision is undone first is the one that holds the place"
    );
}

/// A decision saved on a group before is about that group: it keeps its places.
#[test]
fn a_group_with_a_decision_of_its_own_stays() {
    let sealed = three_places();
    let plain = apply_overlay(&sealed, &[], &[], &[]);
    let name = super::printed_label(&group_of(&plain, "src/a.rs").label);
    let split = moved(1, &sealed, "src/c.rs", &name);
    let rule_node = group_of(&plain, "src/a.rs").parent.unwrap();
    let own = super::split_subgroup_id(&rule_node, &name);
    let fix = format!(
        "{}{}",
        crate::review_tree::FIX_PREFIX,
        crate::review_tree::fix_id_of(std::slice::from_ref(&own))
    );
    for node in [own.clone(), fix] {
        let reviewed = apply_overlay(
            &sealed,
            &[on_node(&node)],
            std::slice::from_ref(&split),
            &[],
        );
        assert_eq!(group_of(&reviewed, "src/c.rs").id, own, "{node}");
    }
}

/// The note of the engine or the group reviewer on the site `key`.
fn note(key: &str) -> Outlier {
    Outlier {
        key: key.to_string(),
        reason: OutlierReason::DifferentObject,
        by: OutlierBy::Model,
        why: format!("about {key}"),
    }
}

/// The keys the notes of `node` are about.
fn noted(node: &TreeNode) -> Vec<&str> {
    let mut keys: Vec<&str> = node.outliers.iter().map(|o| o.key.as_str()).collect();
    keys.sort_unstable();
    keys
}

/// What is known about a site goes with it to the group it is moved to, new or not, and what is
/// known about the others stays with them.
#[test]
fn the_notes_on_a_site_go_with_it() {
    let sealed = three_places();
    let keys = ["src/a.rs", "src/b.rs", "src/c.rs"].map(|path| at(&sealed, path).site_key);
    let mut tree = sealed.tree.clone().unwrap();
    let from = group_of(&apply_overlay(&sealed, &[], &[], &[]), "src/a.rs").id;
    let node = tree.nodes.iter_mut().find(|n| n.id == from).unwrap();
    node.outliers = keys.iter().map(|key| note(key)).collect();
    let mut rows = sealed.findings.clone();
    let to = |key: &String| super::SplitMove {
        key: key.clone(),
        typed: "Test code".to_string(),
        label: "Test code".to_string(),
    };
    let moves = [to(&keys[2]), to(&keys[1])];
    super::apply_splits(&mut tree, &mut rows, &moves, &Default::default());
    let of = |id: &str| tree.nodes.iter().find(|n| n.id == id).unwrap();
    assert_eq!(noted(of(&from)), [&keys[0]]);
    let rule_node = of(&from).parent.clone().unwrap();
    let new = of(&super::split_subgroup_id(&rule_node, "Test code"));
    let mut both = vec![keys[1].as_str(), keys[2].as_str()];
    both.sort_unstable();
    assert_eq!(noted(new), both);
    assert_eq!(new.members, both, "in the order of the keys");
    // The new group stands with the groups of its rule.
    let at = |id: &str| tree.nodes.iter().position(|n| n.id == id).unwrap();
    assert_eq!(at(&new.id), at(&from) + 1);
}

/// Sites put into another group take their notes along. A group left with none goes, and nothing
/// else does.
#[test]
fn sites_put_into_another_group_leave_nothing_behind() {
    let sealed = three_places();
    let keys = ["src/a.rs", "src/b.rs", "src/c.rs"].map(|path| at(&sealed, path).site_key);
    let start = |alone: &str, home: &str| {
        let mut tree = sealed.tree.clone().unwrap();
        let mut node = group_of(&apply_overlay(&sealed, &[], &[], &[]), "src/a.rs");
        tree.nodes.retain(|n| n.id != node.id);
        let group = |id: &str, members: &[&String]| TreeNode {
            id: id.to_string(),
            members: members.iter().map(|key| key.to_string()).collect(),
            outliers: members.iter().map(|key| note(key)).collect(),
            ..node.clone()
        };
        let (first, second) = (
            group(alone, &[&keys[2], &keys[0]]),
            group(home, &[&keys[1]]),
        );
        tree.nodes.extend([first, second]);
        node.members.clear();
        tree
    };
    let put = |which: &[usize]| {
        let mut tree = start("sub:x/alone", "sub:x/home");
        let mut rows = sealed.findings.clone();
        for f in &mut rows {
            f.group_path = vec!["cat:x".into(), "rule:x".into(), "sub:x/alone".into()];
        }
        let home = |i: &usize| (keys[*i].clone(), "sub:x/home".to_string());
        let joins = which.iter().map(home).collect();
        super::put_into(&mut tree, &mut rows, &joins);
        (tree, rows)
    };

    let (tree, rows) = put(&[2]);
    let of = |id: &str| tree.nodes.iter().find(|n| n.id == id);
    let alone = of("sub:x/alone").expect("one site is left");
    assert_eq!(alone.members, [keys[0].clone()]);
    assert_eq!(noted(alone), [&keys[0]]);
    let mut both = [keys[1].as_str(), keys[2].as_str()];
    both.sort_unstable();
    let home = of("sub:x/home").unwrap();
    assert_eq!(home.members, both);
    assert_eq!(noted(home), both);
    let group = |path: &str| {
        let row = rows.iter().find(|f| f.path == path).unwrap();
        row.group_path[2].clone()
    };
    assert_eq!(group("src/c.rs"), "sub:x/home");
    assert_eq!(group("src/a.rs"), "sub:x/alone");

    let (tree, _) = put(&[0, 2]);
    assert!(tree.nodes.iter().all(|n| n.id != "sub:x/alone"));
    let home = tree.nodes.iter().find(|n| n.id == "sub:x/home").unwrap();
    assert_eq!((home.members.len(), home.outliers.len()), (3, 3));
    // The nodes above the groups hold no sites of their own and stay.
    let above = |t: &crate::review_tree::ReviewTree| {
        let not_a_group = |n: &&TreeNode| n.level != NodeLevel::Subgroup;
        t.nodes.iter().filter(not_a_group).count()
    };
    assert_eq!(above(&tree), above(sealed.tree.as_ref().unwrap()));
}

/// A decision on a group a person made is saved under its id, so the id of a name never changes.
#[test]
fn the_id_of_a_group_a_person_named_is_made_of_the_name() {
    let id = |name: &str| super::split_subgroup_id("rule:SEC-1", name);
    for (name, id_of_it) in [
        ("Test code", "sub:SEC-1/split:test-code"),
        ("  Old: API (v2)! ", "sub:SEC-1/split:old-api-v2"),
        ("\u{c4}rger", "sub:SEC-1/split:\u{e4}rger"),
        ("...", "sub:SEC-1/split:group"),
    ] {
        assert_eq!(id(name), id_of_it, "{name}");
    }
    assert!(super::is_named_by_a_split(&id("Test code")));
}

/// Two rules can each have a group of one name. A site goes to the one of its own rule.
#[test]
fn a_name_is_looked_up_under_the_rule_of_the_site() {
    let sealed = sealed(vec![
        row("SEC-1", "src/a.rs", 10, "let a = secret_a();"),
        row("SEC-1", "src/b.rs", 20, "let b = secret_b();"),
        row("SEC-2", "src/c.rs", 30, "let c = secret_c();"),
        row("SEC-2", "src/d.rs", 40, "let d = secret_d();"),
    ]);
    let edits = [
        moved(1, &sealed, "src/a.rs", "Test code"),
        moved(2, &sealed, "src/c.rs", "Test code"),
    ];
    let reviewed = apply_overlay(&sealed, &[], &edits, &[]);
    let (first, second) = (
        group_of(&reviewed, "src/a.rs"),
        group_of(&reviewed, "src/c.rs"),
    );
    assert_eq!(first.id, "sub:SEC-1/split:test-code");
    assert_eq!(second.id, "sub:SEC-2/split:test-code");
    let tree = reviewed.report().tree.as_ref().unwrap();
    for (edit, group) in edits.iter().zip([first, second]) {
        let of_the_form = split_group_of(tree, &edit.key, &edit.new);
        assert_eq!(of_the_form, Some(group.id));
    }
}
