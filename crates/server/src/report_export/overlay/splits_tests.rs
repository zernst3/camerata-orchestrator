//! A person knows a group by its name, so one rule never prints two groups of one name (#1839).

use camerata_api_types::decisions::{Decision, DecisionState, Scope};
use camerata_api_types::edits::{Edit, EditField};

use super::super::tests::{at, decision, edit, row, sealed};
use super::super::{apply_overlay, ReviewedReport};
use super::split_group_of;
use crate::onboard::SealedReport;
use crate::review_tree::{NodeLevel, TreeNode};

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
