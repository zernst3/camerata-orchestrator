//! One Fix sits in one repository (#612): a Fix whose rows span several repositories is split into
//! one Fix per repository, deterministically, and the per-repository Fixes of one former Fix
//! name each other. Synthetic fixtures only.

use super::*;
use crate::onboard::Finding;

fn node(id: &str, members: Vec<String>) -> TreeNode {
    TreeNode {
        id: id.to_string(),
        level: NodeLevel::Subgroup,
        parent: None,
        label: id.to_string(),
        rule_ids: Vec::new(),
        kind: NodeKind::Bulk,
        cause: None,
        members,
        outliers: Vec::new(),
        summary: None,
        summary_source: TextSource::Model,
        why_business: None,
        why_technical: None,
        escalations: Vec::new(),
        flags: Vec::new(),
    }
}

fn row_in(repo: &str, sub: &str, rule: &str, path: &str, line: usize) -> Finding {
    Finding {
        repo: repo.to_string(),
        path: path.to_string(),
        line,
        rule_id: rule.to_string(),
        severity: "high".to_string(),
        snippet: format!("{rule} {repo} {path}:{line}"),
        site_key: format!("k-{repo}-{path}-{line}"),
        group_path: vec!["cat:x".to_string(), format!("rule:{rule}"), sub.to_string()],
        ..Finding::default()
    }
}

fn tree_of(rows: &[Finding]) -> ReviewTree {
    let mut subs: Vec<String> = rows
        .iter()
        .filter_map(|f| f.group_path.get(2).cloned())
        .collect();
    subs.sort();
    subs.dedup();
    let nodes = subs
        .iter()
        .map(|s| {
            let keys = rows
                .iter()
                .filter(|f| f.group_path.get(2) == Some(s))
                .map(|f| f.site_key.clone())
                .collect();
            node(s, keys)
        })
        .collect();
    let mut tree = ReviewTree {
        nodes,
        ..ReviewTree::default()
    };
    tree.fixes = merge_fixes(&tree, rows);
    tree
}

fn same_change_in_three_repos() -> Vec<Finding> {
    vec![
        row_in("acme/web", "sub:A/1", "A", "src/a.ts", 4),
        row_in("acme/web", "sub:A/1", "A", "src/b.ts", 9),
        row_in("acme/api", "sub:A/1", "A", "src/a.ts", 4),
        row_in("acme/jobs", "sub:A/1", "A", "src/c.ts", 2),
    ]
}

#[test]
fn a_fix_with_places_in_three_repos_is_three_fixes_each_in_one_repo() {
    let tree = tree_of(&same_change_in_three_repos());
    assert_eq!(tree.fixes.len(), 3, "{:?}", tree.fixes);
    for fx in &tree.fixes {
        let repos: std::collections::BTreeSet<_> =
            fx.places.iter().map(|p| p.repo.as_str()).collect();
        assert_eq!(repos.len(), 1, "no Fix lists two repos: {fx:?}");
        assert_eq!(repos.into_iter().next(), Some(fx.repo.as_str()));
    }
    let web = tree.fixes.iter().find(|f| f.repo == "acme/web").unwrap();
    assert_eq!(web.places.len(), 2);
    assert_eq!(web.site_keys.len(), 2);
}

#[test]
fn the_split_is_deterministic_and_each_fix_names_the_others() {
    let rows = same_change_in_three_repos();
    let first = tree_of(&rows).fixes;
    let mut reversed = rows;
    reversed.reverse();
    let second = tree_of(&reversed).fixes;
    assert_eq!(first, second, "same ids, order and text on every run");
    let ids: Vec<&str> = first.iter().map(|f| f.id.as_str()).collect();
    let mut unique = ids.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(unique.len(), 3, "the three ids differ");
    let origin = &first[0].split_from;
    assert!(!origin.is_empty());
    for fx in &first {
        assert_eq!(&fx.split_from, origin, "one former Fix");
        let mut want: Vec<String> = ids
            .iter()
            .filter(|i| **i != fx.id)
            .map(|i| i.to_string())
            .collect();
        want.sort();
        assert_eq!(fx.siblings, want, "{}", fx.id);
    }
}

#[test]
fn a_fix_in_one_repo_keeps_its_id_and_has_no_siblings() {
    let rows = vec![
        row_in("acme/web", "sub:A/1", "A", "src/a.ts", 4),
        row_in("acme/web", "sub:A/1", "A", "src/b.ts", 9),
    ];
    let tree = tree_of(&rows);
    assert_eq!(tree.fixes.len(), 1);
    let fx = &tree.fixes[0];
    assert_eq!(fx.id, fix_id_of(&["sub:A/1".to_string()]));
    assert!(fx.repo.is_empty() && fx.split_from.is_empty() && fx.siblings.is_empty());
    assert!(fx.site_keys.is_empty());
}

#[test]
fn a_contained_group_stays_with_the_repo_it_is_in() {
    // sub:A is in two repos; sub:B is inside it at one place of acme/web only.
    let rows = vec![
        row_in("acme/web", "sub:A/1", "A", "src/a.ts", 4),
        row_in("acme/api", "sub:A/1", "A", "src/a.ts", 4),
        row_in("acme/web", "sub:B/1", "B", "src/a.ts", 4),
    ];
    let tree = tree_of(&rows);
    assert_eq!(tree.fixes.len(), 2, "{:?}", tree.fixes);
    let web = tree.fixes.iter().find(|f| f.repo == "acme/web").unwrap();
    let api = tree.fixes.iter().find(|f| f.repo == "acme/api").unwrap();
    assert_eq!(
        web.members,
        vec!["sub:A/1".to_string(), "sub:B/1".to_string()]
    );
    assert_eq!(api.members, vec!["sub:A/1".to_string()]);
    assert_eq!(web.rules, vec!["A".to_string(), "B".to_string()]);
    assert_eq!(api.rules, vec!["A".to_string()]);
}

#[test]
fn the_merge_block_stays_integral_with_split_fixes() {
    let tree = tree_of(&same_change_in_three_repos());
    let block = tree.fix_merge_block();
    assert_eq!(block.sub_groups_in, 1);
    assert_eq!(block.fixes_out, 3);
    assert_eq!(block.split_extra, 2);
    assert!(block.is_integral(), "{block:?}");
}

#[test]
fn a_split_fix_covers_only_its_repos_rows_and_the_former_id_covers_all() {
    let rows = same_change_in_three_repos();
    let tree = tree_of(&rows);
    let api = tree.fixes.iter().find(|f| f.repo == "acme/api").unwrap();
    assert_eq!(
        tree.batch_members(&api.node_id()),
        vec!["k-acme/api-src/a.ts-4".to_string()]
    );
    let former = format!("{FIX_PREFIX}{}", api.split_from);
    assert!(tree.fix(&former).is_none(), "the former Fix is gone");
    assert!(tree.is_decidable(&former));
    assert_eq!(tree.batch_members(&former).len(), 4);
    assert_eq!(
        tree.decision_ids_of(&api.node_id()),
        vec![api.node_id(), former]
    );
}

#[test]
fn the_index_gives_each_row_the_fix_of_its_repo_and_splits_a_stored_unsplit_fix() {
    let rows = same_change_in_three_repos();
    let mut tree = tree_of(&rows);
    let split = FixIndex::new(Some(&tree), &rows);
    let ids: std::collections::BTreeSet<String> = rows.iter().map(|f| split.fix_id_of(f)).collect();
    assert_eq!(ids.len(), 3);
    assert!(!ids.contains(""));
    // A tree stored before the split holds one Fix over all four rows: the index works it out
    // again, so an export of a saved run that was not rechecked splits too.
    let old = FixNode {
        id: "0123456789ab".to_string(),
        members: vec!["sub:A/1".to_string()],
        places: rows
            .iter()
            .map(|f| FixPlace {
                repo: f.repo.clone(),
                path: f.path.clone(),
                line: f.line,
            })
            .collect(),
        ..FixNode::default()
    };
    tree.fixes = vec![old];
    let again = FixIndex::new(Some(&tree), &rows);
    assert_eq!(again.fixes().len(), 3);
}

// ── round 2 ───────────────────────────────────────────────────────────────────────────────

#[test]
fn a_contained_group_split_keeps_the_merge_block_integral_and_lists_the_folded_group() {
    // api [A], web [A, B]: two groups in, three Fixes out is wrong; two in, one extra, two out
    // and one folded (B, into the Fix it joined) is whole.
    let rows = vec![
        row_in("acme/web", "sub:A/1", "A", "src/a.ts", 4),
        row_in("acme/api", "sub:A/1", "A", "src/a.ts", 4),
        row_in("acme/web", "sub:B/1", "B", "src/a.ts", 4),
    ];
    let block = tree_of(&rows).fix_merge_block();
    assert!(block.is_integral(), "{block:?}");
    assert_eq!(block.sub_groups_in, 2);
    assert_eq!(block.fixes_out, 2);
    assert_eq!(block.split_extra, 1);
    assert_eq!(block.folded.len(), 1, "{block:?}");
    assert_eq!(block.folded[0].0, "sub:B/1");
    // B went into the Fix that holds it (the web Fix), not into the api Fix, which does not.
    let tree = tree_of(&rows);
    let web = tree.fixes.iter().find(|f| f.repo == "acme/web").unwrap();
    assert_eq!(block.folded[0].1, web.id, "{block:?}");
}

#[test]
fn a_split_of_several_groups_into_three_repos_stays_integral() {
    let mut rows = same_change_in_three_repos();
    rows.push(row_in("acme/web", "sub:B/1", "B", "src/a.ts", 4));
    rows.push(row_in("acme/api", "sub:B/1", "B", "src/a.ts", 4));
    rows.push(row_in("acme/web", "sub:C/1", "C", "src/a.ts", 4));
    let tree = tree_of(&rows);
    assert_eq!(tree.fixes.len(), 3, "{:?}", tree.fixes);
    let block = tree.fix_merge_block();
    assert_eq!(block.sub_groups_in, 3);
    assert_eq!(block.split_extra, 2);
    assert_eq!(block.folded.len(), 2, "{block:?}");
    assert!(block.is_integral(), "{block:?}");
}

#[test]
fn a_row_with_no_repo_beside_named_repos_is_in_exactly_one_fix() {
    let rows = vec![
        row_in("", "sub:A/1", "A", "src/a.ts", 4),
        row_in("acme/web", "sub:A/1", "A", "src/a.ts", 4),
        row_in("acme/api", "sub:A/1", "A", "src/a.ts", 4),
    ];
    let tree = tree_of(&rows);
    assert_eq!(tree.fixes.len(), 3, "{:?}", tree.fixes);
    let index = FixIndex::new(Some(&tree), &rows);
    let ids: std::collections::BTreeSet<String> = rows.iter().map(|f| index.fix_id_of(f)).collect();
    assert_eq!(ids.len(), 3, "each row in its own Fix: {ids:?}");
    for f in &rows {
        let fx = tree.fix_of_row("sub:A/1", &f.repo, &f.site_key).unwrap();
        assert_eq!(fx.repo, f.repo, "{f:?}");
        assert_eq!(fx.id, index.fix_id_of(f));
    }
}

#[test]
fn a_split_fix_that_lost_its_site_keys_covers_no_row_of_another_repo() {
    let mut tree = tree_of(&same_change_in_three_repos());
    for fx in &mut tree.fixes {
        fx.site_keys.clear();
    }
    let id = tree.fixes[0].node_id();
    assert!(
        tree.batch_members(&id).is_empty(),
        "fail closed: {:?}",
        tree.batch_members(&id)
    );
}
