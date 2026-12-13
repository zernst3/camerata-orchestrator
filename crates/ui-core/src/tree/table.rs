//! What the review table is made of, apart from how it is drawn (#1137).
//!
//! The Tree lane is one table: every sub-group's sites in one list, grouped category, rule and
//! sub-group, under one header. The table's grouping and the tree's open set must agree, and the
//! rows of every sub-group must be read before the table can show its group header at all (a
//! group with no rows has no header). This module holds the pure parts of that: the order of the
//! rows, the group a row sits in, which sub-groups still need their first page, and how the two
//! open sets are brought together when one of them changes.

use std::collections::BTreeSet;

use camerata_api_types::review_view::{SiteRow, SITES_PAGE_SIZE};

use super::state::{Load, LoadedSites, SitesRequest, TreeIndex, TreeState};

/// The three groups a site sits in, outermost first, as node ids. A tree with fewer levels
/// repeats its topmost id in front, so every row has all three.
pub fn group_path(index: &TreeIndex, sub_group: &str) -> [String; 3] {
    let chain = index.path_to(sub_group);
    let first = chain.first().cloned().unwrap_or_default();
    let mut out = [first.clone(), first.clone(), first];
    let skip = 3usize.saturating_sub(chain.len());
    for (slot, id) in out.iter_mut().skip(skip).zip(chain.iter()) {
        slot.clone_from(id);
    }
    if let Some(last) = chain.last() {
        out[2].clone_from(last);
    }
    out
}

/// Every loaded site the view shows, in tree order, with the sub-group it was read under. A sub-group counts
/// whether or not it is open: the table holds the rows of closed groups too, so a jump to one
/// has a row to land on.
pub fn ordered_sites(index: &TreeIndex, state: &TreeState) -> Vec<(String, SiteRow)> {
    let mut out = Vec::new();
    let mut stack: Vec<String> = index.roots().map(|n| n.id.clone()).collect();
    stack.reverse();
    while let Some(id) = stack.pop() {
        if index.holds_sites(&id) {
            if let Some(loaded) = state.loaded.get(&id) {
                out.extend(
                    loaded
                        .rows
                        .iter()
                        .filter(|r| super::views::visible_in(&state.view, r))
                        .map(|r| (id.clone(), r.clone())),
                );
            }
        } else {
            let kids: Vec<String> = index.children(&id).map(|n| n.id.clone()).collect();
            stack.extend(kids.into_iter().rev());
        }
    }
    out
}

/// The first page of every sub-group that has none yet, and the one it asks again for after a
/// failed read. Each sub-group is marked as loading, so a second call asks for nothing.
pub fn first_pages_to_read(index: &TreeIndex, state: &mut TreeState) -> Vec<SitesRequest> {
    let mut requests = Vec::new();
    for root in index.roots().map(|n| n.id.clone()).collect::<Vec<_>>() {
        for sub in index.subgroups_under(&root) {
            match state.loaded.get_mut(&sub) {
                None => {
                    state.loaded.insert(
                        sub.clone(),
                        LoadedSites {
                            load: Load::Loading,
                            ..LoadedSites::default()
                        },
                    );
                    requests.push(SitesRequest {
                        node: sub,
                        cursor: None,
                        limit: SITES_PAGE_SIZE,
                    });
                }
                Some(entry) if matches!(entry.load, Load::Failed(_)) => {
                    entry.load = Load::Loading;
                    requests.push(SitesRequest {
                        node: sub,
                        cursor: entry.next_cursor.clone(),
                        limit: SITES_PAGE_SIZE,
                    });
                }
                Some(_) => {}
            }
        }
    }
    requests
}

/// One outlier of a group, as a jump to its row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutlierLink {
    pub key: String,
    pub rule_id: String,
    /// The sub-group the row was read under.
    pub node_id: String,
    /// `path:line`.
    pub label: String,
}

/// The outliers of `node` (a sub-group, or a rule or category above sub-groups) that are loaded
/// and that the view shows, in tree order: each a jump to its row (#1137).
pub fn group_outliers(index: &TreeIndex, state: &TreeState, node: &str) -> Vec<OutlierLink> {
    let mut out = Vec::new();
    for sub in index.subgroups_under(node) {
        let Some(loaded) = state.loaded.get(&sub) else {
            continue;
        };
        for row in &loaded.rows {
            if super::is_outlier(row) && super::views::visible_in(&state.view, row) {
                out.push(OutlierLink {
                    key: row.site_key.clone(),
                    rule_id: row.rule_id.clone(),
                    node_id: sub.clone(),
                    label: super::file_line(row),
                });
            }
        }
    }
    out
}

/// What to do to bring the tree's open set and the table's together.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OpenSync {
    /// Nodes the reviewer opened or closed on the table: the tree follows. `(node, open)`.
    pub to_state: Vec<(String, bool)>,
    /// Nodes the tree opened or closed (a key, a jump): the table follows. `(node, open)`.
    pub to_table: Vec<(String, bool)>,
    /// The open set both now agree on, for the next call.
    pub agreed: BTreeSet<String>,
}

/// Compare the tree's open set, the table's and the set both last agreed on. A change on the
/// table wins (it was the reviewer's hand); otherwise a change in the tree is pushed to the
/// table. Nothing changed, nothing to do.
pub fn open_sync(
    tree: &BTreeSet<String>,
    table: &BTreeSet<String>,
    agreed: &BTreeSet<String>,
) -> OpenSync {
    if table != agreed {
        let to_state = tree
            .symmetric_difference(table)
            .map(|n| (n.clone(), table.contains(n)))
            .collect();
        return OpenSync {
            to_state,
            to_table: Vec::new(),
            agreed: table.clone(),
        };
    }
    if tree != agreed {
        let to_table = tree
            .symmetric_difference(table)
            .map(|n| (n.clone(), tree.contains(n)))
            .collect();
        return OpenSync {
            to_state: Vec::new(),
            to_table,
            agreed: tree.clone(),
        };
    }
    OpenSync {
        agreed: agreed.clone(),
        ..OpenSync::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::review_fixtures::dataset_base;

    fn loaded_state(index: &TreeIndex) -> TreeState {
        let ds = dataset_base();
        let mut state = TreeState::default();
        for sub in index.roots().flat_map(|r| index.subgroups_under(&r.id)) {
            let rows: Vec<SiteRow> = ds
                .node_rows
                .get(&sub)
                .map(|ix| ix.iter().map(|&i| ds.rows[i].clone()).collect())
                .unwrap_or_default();
            state.loaded.insert(
                sub,
                LoadedSites {
                    total: rows.len(),
                    rows,
                    ..LoadedSites::default()
                },
            );
        }
        state
    }

    fn set(ids: &[&str]) -> BTreeSet<String> {
        ids.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn a_row_has_the_category_the_rule_and_the_sub_group_it_sits_in() {
        let ds = dataset_base();
        let index = TreeIndex::new(&ds.tree);
        let sub = index
            .roots()
            .flat_map(|r| index.subgroups_under(&r.id))
            .next()
            .unwrap();
        let path = group_path(&index, &sub);
        assert_eq!(path[2], sub);
        assert_eq!(index.parent_of(&sub), Some(path[1].as_str()));
        assert_eq!(index.parent_of(&path[1]), Some(path[0].as_str()));
    }

    #[test]
    fn every_loaded_sub_group_contributes_its_sites_open_or_not() {
        let ds = dataset_base();
        let index = TreeIndex::new(&ds.tree);
        let state = loaded_state(&index);
        assert!(state.open.is_empty(), "nothing is open");
        let total: usize = state.loaded.values().map(|l| l.rows.len()).sum();
        assert!(total > 0);
        assert_eq!(ordered_sites(&index, &state).len(), total);
    }

    #[test]
    fn the_table_holds_only_the_rows_the_view_shows() {
        use super::super::views::{StateTab, ViewState};
        let ds = dataset_base();
        let index = TreeIndex::new(&ds.tree);
        let mut state = loaded_state(&index);
        let all = ordered_sites(&index, &state);
        state.set_view(ViewState {
            tab: StateTab::Unresolved,
            ..ViewState::default()
        });
        let shown = ordered_sites(&index, &state);
        assert!(shown.len() < all.len());
        assert!(shown.iter().all(|(_, r)| r.decision.is_none()));
        state.set_view(ViewState {
            query: "zzzz-matches-nothing".into(),
            ..ViewState::default()
        });
        assert!(ordered_sites(&index, &state).is_empty());
    }

    #[test]
    fn a_group_lists_its_outliers_as_jumps_and_a_rule_lists_those_of_its_sub_groups() {
        let ds = dataset_base();
        let index = TreeIndex::new(&ds.tree);
        let state = loaded_state(&index);
        let (sub, outlier) = state
            .loaded
            .iter()
            .find_map(|(n, l)| {
                l.rows
                    .iter()
                    .find(|r| super::super::is_outlier(r))
                    .map(|r| (n.clone(), r.clone()))
            })
            .expect("a fixture outlier");
        let links = group_outliers(&index, &state, &sub);
        let link = links
            .iter()
            .find(|l| l.key == outlier.site_key)
            .expect("listed");
        assert_eq!(link.rule_id, outlier.rule_id);
        assert_eq!(link.node_id, sub);
        assert_eq!(link.label, format!("{}:{}", outlier.path, outlier.line));
        // Every link names an outlier, and the rule above lists the same one.
        assert!(links.iter().all(|l| state
            .site(&sub, &l.key)
            .is_some_and(super::super::is_outlier)));
        let rule = index.parent_of(&sub).unwrap().to_string();
        assert!(group_outliers(&index, &state, &rule)
            .iter()
            .any(|l| l.key == outlier.site_key));
        // A row the view hides is not listed: it is not in the table to jump to.
        assert!(group_outliers(&index, &TreeState::default(), &sub).is_empty());
    }

    #[test]
    fn the_first_page_of_every_sub_group_is_asked_for_once() {
        let ds = dataset_base();
        let index = TreeIndex::new(&ds.tree);
        let mut state = TreeState::default();
        let subs: usize = index
            .roots()
            .map(|r| index.subgroups_under(&r.id).len())
            .sum();
        let first = first_pages_to_read(&index, &mut state);
        assert_eq!(first.len(), subs);
        assert!(first
            .iter()
            .all(|r| r.cursor.is_none() && r.limit == SITES_PAGE_SIZE));
        assert!(
            first_pages_to_read(&index, &mut state).is_empty(),
            "asked once"
        );
    }

    #[test]
    fn a_sub_group_whose_read_failed_is_asked_for_again_and_a_loaded_one_is_not() {
        let ds = dataset_base();
        let index = TreeIndex::new(&ds.tree);
        let mut state = loaded_state(&index);
        let failed = state.loaded.keys().next().unwrap().clone();
        state.loaded.get_mut(&failed).unwrap().load = Load::Failed("down".into());
        let again = first_pages_to_read(&index, &mut state);
        assert_eq!(again.len(), 1);
        assert_eq!(again[0].node, failed);
    }

    #[test]
    fn a_click_on_the_table_is_followed_by_the_tree() {
        let sync = open_sync(&set(&[]), &set(&["r1"]), &set(&[]));
        assert_eq!(sync.to_state, vec![("r1".to_string(), true)]);
        assert!(sync.to_table.is_empty());
        assert_eq!(sync.agreed, set(&["r1"]));
    }

    #[test]
    fn a_key_in_the_tree_is_followed_by_the_table() {
        let sync = open_sync(&set(&["r1", "s1"]), &set(&["r1"]), &set(&["r1"]));
        assert_eq!(sync.to_table, vec![("s1".to_string(), true)]);
        assert!(sync.to_state.is_empty());
        let closed = open_sync(&set(&[]), &set(&["r1"]), &set(&["r1"]));
        assert_eq!(closed.to_table, vec![("r1".to_string(), false)]);
    }

    #[test]
    fn nothing_changed_means_nothing_to_do() {
        let sync = open_sync(&set(&["a"]), &set(&["a"]), &set(&["a"]));
        assert!(sync.to_state.is_empty() && sync.to_table.is_empty());
    }
}
