//! What the review table is made of, apart from how it is drawn (#1137).
//!
//! The Tree lane is one table: every sub-group's sites in one list, grouped category, rule and
//! sub-group, under one header. The table's grouping and the tree's open set must agree, and the
//! rows of every sub-group must be read before the table can show its group header at all (a
//! group with no rows has no header). This module holds the pure parts of that: the order of the
//! rows, the group a row sits in, which sub-groups still need their first page, and how the two
//! open sets are brought together when one of them changes.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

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

/// Every loaded site the view shows, in the table's order (the tree's, or the worst first), with
/// the sub-group it was read under. A sub-group counts whether or not it is open: the table holds the rows of closed groups too, so a jump to one
/// has a row to land on.
pub fn ordered_sites(index: &TreeIndex, state: &TreeState) -> Vec<(String, Arc<SiteRow>)> {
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
    state.order.sort_rows(&mut out, |(_, r)| &**r);
    out
}

/// Put in line the first page of every sub-group that has none yet, and the first page of one a
/// decision made stale, then say which reads to send now: at most `FEED_WIDTH` are
/// out at once (`Feed`). A first read that failed is put in line again only by `retry_failed`,
/// asked for by the reviewer, so a down server is not asked 2,300 times by itself.
pub fn first_pages_to_read(index: &TreeIndex, state: &mut TreeState) -> Vec<SitesRequest> {
    for root in index.roots().map(|n| n.id.clone()).collect::<Vec<_>>() {
        for sub in index.subgroups_under(&root) {
            let mut request = SitesRequest {
                node: sub.clone(),
                cursor: None,
                limit: SITES_PAGE_SIZE,
                epoch: state.loaded.get(&sub).map_or(0, |l| l.epoch),
            };
            match state.loaded.get_mut(&sub) {
                None => {
                    state.loaded.insert(
                        sub,
                        LoadedSites {
                            load: Load::Loading,
                            ..LoadedSites::default()
                        },
                    );
                    let _ = state.feed.enqueue(request);
                }
                // Read before a decision: read again in line, rows kept. (One the reviewer opened
                // while its read was out can be open by now.) Only when the feed has no read of
                // the group already: the entry changes for a read that is coming, and is asked
                // about again on the next call otherwise.
                Some(entry)
                    if entry.stale && entry.load == Load::Idle && !state.feed.holds(&sub) =>
                {
                    entry.begin_refresh();
                    request.epoch = entry.epoch;
                    let _ = state.feed.enqueue(request);
                }
                // The reviewer asked for every page: the next one of each, in line.
                Some(entry)
                    if (state.read_rest || entry.rereading())
                        && entry.load == Load::Idle
                        && entry.next_cursor.is_some()
                        && !state.feed.holds(&sub) =>
                {
                    entry.load = Load::Loading;
                    let _ = state.feed.enqueue(SitesRequest {
                        node: sub,
                        cursor: entry.next_cursor.clone(),
                        limit: SITES_PAGE_SIZE,
                        epoch: entry.epoch,
                    });
                }
                Some(_) => {}
            }
        }
    }
    state.feed.take_ready()
}

/// The reviewer pressed Retry on "N groups could not be read": each sub-group whose first read
/// failed goes back in line.
pub fn retry_failed(index: &TreeIndex, state: &mut TreeState) -> Vec<SitesRequest> {
    for root in index.roots().map(|n| n.id.clone()).collect::<Vec<_>>() {
        for sub in index.subgroups_under(&root) {
            if let Some(entry) = state.loaded.get_mut(&sub) {
                if matches!(entry.load, Load::Failed(_)) && !entry.first_page_in {
                    entry.load = Load::Loading;
                    let _ = state.feed.enqueue(SitesRequest {
                        node: sub,
                        cursor: None,
                        limit: SITES_PAGE_SIZE,
                        epoch: entry.epoch,
                    });
                }
            }
        }
    }
    state.feed.take_ready()
}

/// What the lane says about the reading: the sites read of the tree's own total, the groups
/// whose first read failed, and the reads still in line.
pub fn feed_status(index: &TreeIndex, state: &TreeState) -> super::feed::FeedStatus {
    let mut status = super::feed::FeedStatus {
        pending: state.feed.pending(),
        ..Default::default()
    };
    for root in index.roots().map(|n| n.id.clone()).collect::<Vec<_>>() {
        for sub in index.subgroups_under(&root) {
            status.sites_total += index.node(&sub).map_or(0, |n| n.counts.sites);
            if let Some(entry) = state.loaded.get(&sub) {
                status.sites_read += entry.rows.len();
                if matches!(entry.load, Load::Failed(_)) && !entry.first_page_in {
                    status.groups_failed += 1;
                }
            }
        }
    }
    status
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
    /// What both now say of every node, for the next call.
    pub agreed: BTreeMap<String, bool>,
}

/// Compare what the tree and the table say of each of `nodes` with what both last agreed on, one
/// node at a time. A node whose state changed on the table goes to the tree (it was the
/// reviewer's hand); of any other node the tree is right, and a node both never agreed on (its
/// first rows were just read) is one of those. Each node for itself: the rows of one group can
/// come in, or a key can open it, in the same moment as a click opens another, and neither may
/// take the other back.
pub fn open_sync(
    nodes: &BTreeSet<String>,
    tree: &BTreeSet<String>,
    table: &BTreeSet<String>,
    agreed: &BTreeMap<String, bool>,
) -> OpenSync {
    let mut sync = OpenSync::default();
    for node in nodes {
        let (in_tree, in_table) = (tree.contains(node), table.contains(node));
        let clicked = agreed.get(node).is_some_and(|was| *was != in_table);
        let open = if clicked { in_table } else { in_tree };
        if in_tree != open {
            sync.to_state.push((node.clone(), open));
        }
        if in_table != open {
            sync.to_table.push((node.clone(), open));
        }
        sync.agreed.insert(node.clone(), open);
    }
    sync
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
                    rows: rows.into_iter().map(Arc::new).collect(),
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
        let mut hiding = state.clone();
        hiding.set_view(super::super::views::ViewState {
            query: "no-row-contains-this-zzzz".to_string(),
            ..Default::default()
        });
        assert!(group_outliers(&index, &hiding, &sub).is_empty());
        // The same state with no view still lists them.
        assert!(!group_outliers(&index, &state, &sub).is_empty());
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
        let mut first = Vec::new();
        loop {
            let batch = first_pages_to_read(&index, &mut state);
            assert!(state.feed.in_flight() <= crate::tree::feed::FEED_WIDTH);
            if batch.is_empty() {
                break;
            }
            for r in &batch {
                state.feed.finished(&r.node);
            }
            first.extend(batch);
        }
        assert_eq!(first.len(), subs, "each sub-group once, three at a time");
        assert!(first
            .iter()
            .all(|r| r.cursor.is_none() && r.limit == SITES_PAGE_SIZE));
    }

    #[test]
    fn a_sub_group_whose_read_failed_is_asked_for_again_and_a_loaded_one_is_not() {
        let ds = dataset_base();
        let index = TreeIndex::new(&ds.tree);
        let mut state = loaded_state(&index);
        let failed = state.loaded.keys().next().unwrap().clone();
        state.loaded.get_mut(&failed).unwrap().load = Load::Failed("down".into());
        state.loaded.get_mut(&failed).unwrap().first_page_in = false;
        assert!(
            first_pages_to_read(&index, &mut state).is_empty(),
            "a failure is asked again only when the reviewer presses Retry"
        );
        assert_eq!(feed_status(&index, &state).groups_failed, 1);
        let again = retry_failed(&index, &mut state);
        assert_eq!(again.len(), 1);
        assert_eq!(again[0].node, failed);
    }

    /// [`open_sync`] over the nodes `a` and `b`, which both last agreed on as `agreed` says.
    fn sync(tree: &[&str], table: &[&str], agreed: &[&str]) -> OpenSync {
        let nodes = set(&["a", "b"]);
        let agreed = nodes
            .iter()
            .map(|n| (n.clone(), agreed.contains(&n.as_str())))
            .collect();
        open_sync(&nodes, &set(tree), &set(table), &agreed)
    }

    fn one(node: &str, open: bool) -> Vec<(String, bool)> {
        vec![(node.to_string(), open)]
    }

    #[test]
    fn a_click_on_the_table_is_followed_by_the_tree() {
        let sync = sync(&[], &["a"], &[]);
        assert_eq!(sync.to_state, one("a", true));
        assert!(sync.to_table.is_empty());
        assert!(sync.agreed["a"] && !sync.agreed["b"]);
    }

    #[test]
    fn a_key_in_the_tree_is_followed_by_the_table() {
        let opened = sync(&["a", "b"], &["a"], &["a"]);
        assert_eq!(opened.to_table, one("b", true));
        assert!(opened.to_state.is_empty());
        let closed = sync(&[], &["a"], &["a"]);
        assert_eq!(closed.to_table, one("a", false));
    }

    #[test]
    fn nothing_changed_means_nothing_to_do() {
        let sync = sync(&["a"], &["a"], &["a"]);
        assert!(sync.to_state.is_empty() && sync.to_table.is_empty());
    }

    /// A key opens one group while a click opens another: both stay open.
    #[test]
    fn a_click_takes_back_nothing_a_key_did_in_the_same_moment() {
        let sync = sync(&["a"], &["b"], &[]);
        assert_eq!(sync.to_state, one("b", true));
        assert_eq!(sync.to_table, one("a", true));
        assert!(sync.agreed["a"] && sync.agreed["b"]);
    }

    /// A node with its first rows is open in a new table and shut in the tree: it is shut, and a
    /// click on another group in the same moment stays.
    #[test]
    fn a_node_that_was_not_there_follows_the_tree_and_leaves_a_click_alone() {
        let (nodes, agreed) = (set(&["a", "new"]), [("a".to_string(), false)].into());
        let sync = open_sync(&nodes, &set(&[]), &set(&["a", "new"]), &agreed);
        assert_eq!(sync.to_state, one("a", true));
        assert_eq!(sync.to_table, one("new", false));
    }

    /// #1137 round 3: a decision marks stale only the closed sub-groups whose node the write
    /// changed, so it does not put every sub-group of the lane back in line (about 2,300 reads
    /// after one press on the 30k set).
    #[test]
    fn a_write_puts_only_the_changed_closed_sub_groups_back_in_line() {
        use crate::test_support::review_fixtures::{dataset_30k, read_first_pages};
        let ds = dataset_30k();
        let index = TreeIndex::new(&ds.tree);
        let mut state = TreeState::default();
        read_first_pages(&ds, &index, &mut state);
        let subs: Vec<String> = index
            .roots()
            .flat_map(|r| index.subgroups_under(&r.id))
            .collect();
        assert!(subs.len() > 10);
        // The reloaded tree: one sub-group has one more decided site.
        let mut tree = ds.tree.clone();
        let changed = subs[3].clone();
        let node = tree.nodes.iter_mut().find(|n| n.id == changed).unwrap();
        node.counts.outliers += 1;
        let after = TreeIndex::new(&tree);
        // The groups that may be read again: the changed one and those holding a row at a place
        // of one of its rows (the fixture shares places between groups).
        let places: std::collections::BTreeSet<_> = state.loaded[&changed]
            .rows
            .iter()
            .map(|r| (r.repo.clone(), r.path.clone(), r.line))
            .collect();
        let expected: Vec<String> = subs
            .iter()
            .filter(|s| {
                **s == changed
                    || state.loaded[*s]
                        .rows
                        .iter()
                        .any(|r| places.contains(&(r.repo.clone(), r.path.clone(), r.line)))
            })
            .cloned()
            .collect();
        assert!(expected.len() < 20, "a few groups, not all {}", subs.len());
        state.mark_changed_stale(&index, &after);
        let asked = first_pages_to_read(&after, &mut state);
        let mut all: Vec<String> = asked.iter().map(|r| r.node.clone()).collect();
        while state.feed.pending() > 0 {
            for r in &asked {
                state.feed.finished(&r.node);
            }
            let more = state.feed.take_ready();
            all.extend(more.iter().map(|r| r.node.clone()));
            for r in &more {
                state.feed.finished(&r.node);
            }
        }
        all.sort();
        let mut expected = expected;
        expected.sort();
        assert_eq!(
            all, expected,
            "only the node the write changed, and the groups at its places, are read again"
        );
    }

    /// The state with every sub-group read once, the index, and a helper that moves a row of
    /// one sub-group to the place of the first row of another (a place shared by two rules).
    fn shared_place_fixture() -> (
        TreeIndex,
        TreeState,
        Vec<String>,
        camerata_api_types::review_view::TreeView,
    ) {
        use crate::test_support::review_fixtures::{dataset_30k, read_first_pages};
        let ds = dataset_30k();
        let index = TreeIndex::new(&ds.tree);
        let mut state = TreeState::default();
        read_first_pages(&ds, &index, &mut state);
        let subs: Vec<String> = index
            .roots()
            .flat_map(|r| index.subgroups_under(&r.id))
            .collect();
        (index, state, subs, ds.tree.clone())
    }

    fn put_row_at_the_place_of(state: &mut TreeState, row_in: &str, place_of: &str) {
        let (repo, path, line) = {
            let r = &state.loaded[place_of].rows[0];
            (r.repo.clone(), r.path.clone(), r.line)
        };
        let row = std::sync::Arc::make_mut(&mut state.loaded.get_mut(row_in).unwrap().rows[0]);
        row.repo = repo;
        row.path = path;
        row.line = line;
    }

    /// #1137 round 4: a decision on a closed header changes a closed group (its node moved), and
    /// another closed group holds a row at the place of one of its rows (a carried row is
    /// promoted there): that one goes stale too.
    #[test]
    fn a_closed_group_at_the_place_of_a_changed_closed_group_goes_stale_too() {
        let (index, mut state, subs, mut tree) = shared_place_fixture();
        let (changed, same_place, other) = (subs[0].clone(), subs[1].clone(), subs[2].clone());
        put_row_at_the_place_of(&mut state, &same_place, &changed);
        tree.nodes
            .iter_mut()
            .find(|n| n.id == changed)
            .unwrap()
            .counts
            .outliers += 1;
        state.mark_changed_stale(&index, &TreeIndex::new(&tree));
        assert!(state.loaded[&changed].stale, "the changed group");
        assert!(state.loaded[&same_place].stale, "the group at its place");
        assert!(
            !state.loaded[&other].stale,
            "an unrelated group is left alone"
        );
    }

    /// #1137 round 4: the places come from the groups the decision changed, not from every open
    /// group: two open groups that only share a place with each other change nothing for a
    /// closed group at their place.
    #[test]
    fn a_place_shared_by_other_open_groups_does_not_mark_a_group_the_decision_did_not_touch() {
        let (index, mut state, subs, mut tree) = shared_place_fixture();
        let (changed, open_a, open_b, closed_w) = (
            subs[0].clone(),
            subs[1].clone(),
            subs[2].clone(),
            subs[3].clone(),
        );
        state.open.insert(open_a.clone());
        state.open.insert(open_b.clone());
        put_row_at_the_place_of(&mut state, &open_b, &open_a);
        put_row_at_the_place_of(&mut state, &closed_w, &open_a);
        tree.nodes
            .iter_mut()
            .find(|n| n.id == changed)
            .unwrap()
            .counts
            .outliers += 1;
        state.mark_changed_stale(&index, &TreeIndex::new(&tree));
        assert!(state.loaded[&changed].stale, "the changed group");
        assert!(
            !state.loaded[&closed_w].stale,
            "a place only other open groups share is not a reason"
        );
    }

    /// An edit of a text moves no count of its group but the mark of its edits, which is enough to
    /// read the group again: the table went on showing the text from before the edit.
    #[test]
    fn a_closed_group_with_an_edited_text_is_read_again() {
        let (index, mut state, subs, mut tree) = shared_place_fixture();
        let edited = &subs[0];
        let node = tree.nodes.iter_mut().find(|n| n.id == *edited);
        node.expect("the group").counts.shown_mark = 7;
        let after = TreeIndex::new(&tree);
        state.mark_changed_stale(&index, &after);
        let asked = first_pages_to_read(&after, &mut state);
        assert!(asked.iter().any(|r| r.node == *edited), "{asked:?}");
    }
}
