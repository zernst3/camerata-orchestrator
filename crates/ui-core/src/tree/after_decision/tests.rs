use super::*;
use crate::test_support::review_fixtures::dataset_base;
use crate::tree::keys::{tree_command, CursorKind, TreeCommand};
use crate::tree::order::ReviewOrder;
use crate::tree::state::TreeIndex;
use crate::tree::tests::data;
use crate::tree::views::{Chip, StateTab, ViewState};
use crate::triage::{FocusMove, KeyMods, PaneFocus};
use camerata_api_types::decisions::{DecisionState, Scope};
use camerata_api_types::review_view::Marker;

fn saved(key: &str, state: DecisionState) -> Decision {
    let mut json = serde_json::json!({
        "id": "d-1", "key": key, "state": "confirmed", "reason": "", "scope": "site",
        "decided_by": "reviewer", "decided_at": "2026-11-04T09:00:00Z", "run_id": "run-1",
        "engine_version": "0.0.0-test",
    });
    json["state"] = serde_json::to_value(state).unwrap();
    let d: Decision = serde_json::from_value(json).unwrap();
    assert_eq!(d.scope, Scope::Site);
    d
}

/// Every group of the made-up inspection read and open, under `tab`, in `order`.
fn table(tab: StateTab, order: ReviewOrder) -> (TreeIndex, TreeState) {
    let idx = TreeIndex::new(&data().tree);
    let mut st = TreeState::default();
    let subs: Vec<String> = idx
        .roots()
        .map(|n| n.id.clone())
        .collect::<Vec<_>>()
        .iter()
        .flat_map(|r| idx.subgroups_under(r))
        .collect();
    for sub in &subs {
        for req in st.open_path(&idx, sub) {
            st.apply_page(&data().sites_page(&req.node, None, 500).expect("a page"));
        }
    }
    st.set_view(ViewState {
        tab,
        ..ViewState::default()
    });
    st.set_order(&idx, order);
    (idx, st)
}

fn sites(idx: &TreeIndex, st: &TreeState) -> Vec<(String, String)> {
    st.visible(idx)
        .into_iter()
        .filter_map(|r| match r {
            TreeRef::Site { node, key } => Some((node, key)),
            TreeRef::Node(_) => None,
        })
        .collect()
}

fn press(idx: &TreeIndex, st: &TreeState, key: &str) -> Option<TreeCommand> {
    tree_command(PaneFocus::Cursor, key, KeyMods::none(), st.cursor_kind(idx))
}

/// A row whose group decision stopped counting, decided again: it says the new decision at once and
/// nothing of the earlier one, and the undo bar names the one it takes the place of.
#[test]
fn a_row_decided_again_loses_the_decision_that_stopped_counting() {
    use camerata_api_types::decisions::WhyStopped;
    use camerata_api_types::review_view::StoppedDecisionView;
    let (idx, mut st) = table(StateTab::Unresolved, ReviewOrder::default());
    let (node, key) = sites(&idx, &st).remove(0);
    let decision = view_of(&saved(&key, DecisionState::Confirmed));
    for held in st.loaded.values_mut() {
        for row in held.rows.iter_mut().filter(|r| r.site_key == key) {
            Arc::make_mut(row).stopped_decision = Some(StoppedDecisionView {
                decision: decision.clone(),
                why: WhyStopped::SeverityWentUp,
            });
        }
    }
    let before = st.site(&node, &key).cloned().expect("the row");
    let mut new = saved(&key, DecisionState::Confirmed);
    new.id = "d-2".to_string();
    new.replaces = Some("d-1".to_string());
    let note = |new| crate::edits::replaces::recorded_note(Some(&before), new);
    assert_eq!(
        note(&new).as_deref(),
        Some("It replaces the earlier Confirmed of 11-04.")
    );
    st.row_decided(&key, &new);
    let row = st.site(&node, &key).expect("the row");
    assert_eq!(row.decision.as_ref().unwrap().id, "d-2");
    assert!(row.stopped_decision.is_none());
}

#[test]
fn a_decision_key_after_the_row_left_decides_nothing_under_each_tab_in_both_orders() {
    for order in [ReviewOrder::default(), ReviewOrder::Flat] {
        let mut tabs_with_rows = 0;
        for (tab, to) in [
            (StateTab::Unresolved, DecisionState::Confirmed),
            (StateTab::Confirmed, DecisionState::TechDebtLater),
            (StateTab::Ignored, DecisionState::Confirmed),
            (StateTab::FalsePositive, DecisionState::Confirmed),
            (StateTab::TechDebt, DecisionState::Confirmed),
        ] {
            let (idx, mut st) = table(tab, order);
            let shown = sites(&idx, &st);
            let Some((node, key)) = shown.first().cloned() else {
                continue;
            };
            tabs_with_rows += 1;
            st.focus_site(&node, &key);
            assert!(!st.cursor_row_left());
            assert!(matches!(press(&idx, &st, "t"), Some(TreeCommand::Site(_))));

            st.row_decided(&key, &saved(&key, to));
            assert!(st.cursor_row_left(), "{tab:?}: the row has left");
            assert_eq!(st.why_no_key(), ROW_LEFT);
            for k in ["c", "i", "f", "t", "C", "e", "m", "a", "u"] {
                assert_eq!(
                    press(&idx, &st, k),
                    Some(TreeCommand::RowLeft),
                    "{tab:?}: {k}"
                );
            }
            for k in [" ", "o", "b", "Enter"] {
                assert_eq!(press(&idx, &st, k), None, "{tab:?}: {k}");
            }
            // Down goes to the next row, and a key decides that one.
            if let Some((next_node, next)) = shown.get(1) {
                st.move_cursor(&idx, FocusMove::Down);
                if matches!(st.cursor, Some(TreeRef::Node(_))) {
                    st.focus_site(next_node, next);
                }
                assert!(!st.cursor_row_left());
                assert_ne!(st.cursor_site().map(|r| r.site_key.clone()), Some(key));
                assert!(matches!(press(&idx, &st, "t"), Some(TreeCommand::Site(_))));
            }
        }
        assert!(tabs_with_rows >= 2, "{order:?}: {tabs_with_rows} tabs");
    }
}

/// The clean twin: where the decided row still shows, a second key is a change of mind.
#[test]
fn under_all_a_decided_row_can_be_decided_again() {
    let (idx, mut st) = table(StateTab::All, ReviewOrder::default());
    let (node, key) = sites(&idx, &st)[0].clone();
    st.focus_site(&node, &key);
    st.row_decided(&key, &saved(&key, DecisionState::Confirmed));
    assert!(!st.cursor_row_left());
    assert_eq!(
        st.cursor_site()
            .and_then(|r| r.decision.clone())
            .map(|d| d.state),
        Some(DecisionState::Confirmed),
        "the row says so before the next page lands"
    );
    assert!(matches!(press(&idx, &st, "t"), Some(TreeCommand::Site(_))));
}

/// Whether a decision releases a held row, or takes a mark off a row, is the server's to say: the
/// row stays on screen until its page is read again. No key decides it a second time meanwhile.
#[test]
fn under_held_and_under_a_chip_a_saved_row_takes_no_key_until_it_is_read_again() {
    for (held, chips) in [(true, vec![]), (false, vec![Chip::Outlier])] {
        let (idx, mut st) = table(StateTab::All, ReviewOrder::default());
        st.set_view(ViewState {
            held,
            chips: chips.into_iter().collect(),
            ..ViewState::default()
        });
        let (node, key) = sites(&idx, &st).first().expect("a row").clone();
        let decidable = |st: &TreeState| matches!(press(&idx, st, "t"), Some(TreeCommand::Site(_)));
        st.focus_site(&node, &key);
        assert!(decidable(&st));
        st.row_decided(&key, &saved(&key, DecisionState::Confirmed));
        assert_eq!(
            press(&idx, &st, "t"),
            Some(TreeCommand::RowLeft),
            "held {held}"
        );
        assert_eq!(st.why_no_key(), ROW_SAVED);

        // Another group's page says nothing about the row; its own page does, whatever it says.
        let (other, _) = sites(&idx, &st)
            .into_iter()
            .find(|(n, _)| *n != node)
            .expect("another group");
        st.apply_page(&data().sites_page(&other, None, 500).expect("a page"));
        assert_eq!(press(&idx, &st, "t"), Some(TreeCommand::RowLeft));
        let mut read_failed = st.clone();
        st.apply_page(&data().sites_page(&node, None, 500).expect("a page"));
        assert!(decidable(&st), "held {held}: read again and still here");
        // A read that failed leaves the row as it was: the reviewer is not locked out.
        read_failed.apply_failure(&node, "down");
        assert!(decidable(&read_failed));
    }
}

#[test]
fn a_ticked_outlier_a_decision_hides_is_unticked_and_one_still_shown_keeps_its_tick() {
    for tab in [StateTab::Unresolved, StateTab::All] {
        let (idx, mut st) = table(tab, ReviewOrder::default());
        let (node, key) = sites(&idx, &st)
            .into_iter()
            .find(|(n, k)| st.site(n, k).unwrap().markers.contains(&Marker::Outlier))
            .expect("an outlier shows");
        let row = st.site(&node, &key).unwrap().clone();
        assert!(st.toggle_tick(&key, &row));
        // The decision comes back with a page, as a group decision's does.
        let mut page = data().sites_page(&node, None, 500).expect("a page");
        page.rows
            .iter_mut()
            .find(|r| r.site_key == key)
            .unwrap()
            .decision = Some(view_of(&saved(&key, DecisionState::Confirmed)));
        st.apply_page(&page);
        assert_eq!(st.ticked.contains(&key), tab == StateTab::All, "{tab:?}");
    }
}

#[test]
fn a_cursor_on_nothing_or_on_a_group_has_not_left() {
    let mut st = TreeState::default();
    assert!(!st.cursor_row_left());
    assert_eq!(st.cursor_kind(&TreeIndex::default()), CursorKind::None);
    let key = dataset_base().rows[0].site_key.clone();
    st.row_decided(&key, &saved(&key, DecisionState::Confirmed));
    let (idx, mut st) = table(StateTab::Unresolved, ReviewOrder::default());
    st.focus_node(&idx.roots().next().unwrap().id.clone());
    assert!(!st.cursor_row_left());
}

#[test]
fn a_row_being_saved_takes_no_second_decision_until_the_answer() {
    let mut saving = Saving::default();
    assert_eq!(saving.begin("a", TriageState::Confirmed), Ok(()));
    assert_eq!(saving.begin("b", TriageState::TechDebt), Ok(()));
    assert_eq!(saving.begin("a", TriageState::Confirmed), Err(None));
    assert_eq!(
        saving.begin("a", TriageState::TechDebt),
        Err(Some(
            "This row is still being saved as Confirmed. Nothing else was saved on it.".into()
        ))
    );
    saving.done("a");
    assert_eq!(saving.begin("a", TriageState::TechDebt), Ok(()));
}

/// While a decision of a group is on its way a second Enter is silent, and anything else for the
/// group is told that the first one is not saved yet.
#[test]
fn a_group_being_saved_takes_nothing_else_until_the_answer() {
    let decision = |state| GroupSent::Decision(state, "one pattern".to_string());
    let mut saving = Saving::default();
    assert_eq!(
        saving.begin_group("g", decision(TriageState::Ignored)),
        Ok(())
    );
    assert_eq!(
        saving.begin_group("h", decision(TriageState::Ignored)),
        Ok(())
    );
    assert_eq!(
        saving.begin_group("g", decision(TriageState::Ignored)),
        Err(None)
    );
    let still = "This group is still being saved as Ignored. Nothing else was saved on it.";
    for other in [
        decision(TriageState::Confirmed),
        GroupSent::Text("a summary".into()),
        GroupSent::TakenBack,
    ] {
        assert_eq!(saving.begin_group("g", other), Err(Some(still.into())));
    }
    saving.done("g");
    assert_eq!(
        saving.begin_group("g", GroupSent::Text("a summary".into())),
        Ok(())
    );
    let said = saving.begin_group("g", decision(TriageState::Confirmed));
    let said = said.unwrap_err().expect("the words");
    assert!(said.starts_with("A text of this group is still being saved."));
}

// ── A read that a write overtook (last review of PR 1683) ─────────────────────────────────

/// Every group read and closed, one flat list of what is unresolved, and a group with two rows in it.
fn flat_and_closed() -> (TreeIndex, TreeState, String, String, String) {
    let (idx, mut st) = table(StateTab::Unresolved, ReviewOrder::Flat);
    st.open.clear();
    let mut by_group: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (node, key) in sites(&idx, &st) {
        by_group.entry(node).or_default().push(key);
    }
    let (group, keys) = by_group
        .into_iter()
        .find(|(_, keys)| keys.len() > 1)
        .expect("a group with two unresolved rows");
    (idx, st, group, keys[0].clone(), keys[1].clone())
}

/// The group's page as the server answers it with `decided` saved and nothing after them.
fn page_with(group: &str, decided: &[&str]) -> camerata_api_types::review_view::SitesPage {
    let mut page = data().sites_page(group, None, 500).expect("a page");
    for row in &mut page.rows {
        if decided.contains(&row.site_key.as_str()) {
            row.decision = Some(view_of(&saved(&row.site_key, DecisionState::Confirmed)));
        }
    }
    page
}

/// The tree read after a write that changed `group`: its counts moved, by `by`.
fn tree_after(group: &str, by: usize) -> TreeIndex {
    let mut tree = data().tree.clone();
    let node = tree.nodes.iter_mut().find(|n| n.id == group).unwrap();
    node.counts.outliers += by;
    TreeIndex::new(&tree)
}

/// What the lane does when a save is answered: the row, the open groups, then the tree's marks.
fn write_answered(st: &mut TreeState, old: &TreeIndex, new: &TreeIndex) {
    for root in old.roots().map(|n| n.id.clone()).collect::<Vec<_>>() {
        assert!(st.reload_under(old, &root).is_empty(), "no group is open");
    }
    st.mark_changed_stale(old, new);
}

/// Send every read there is and give back the one of `group`. The others are answered.
fn read_of(
    idx: &TreeIndex,
    st: &mut TreeState,
    group: &str,
) -> Option<crate::tree::state::SitesRequest> {
    let mut mine = None;
    loop {
        let sent = crate::tree::table::first_pages_to_read(idx, st);
        if sent.is_empty() {
            return mine;
        }
        for req in sent {
            st.feed.finished(&req.node);
            if req.node == group {
                assert!(mine.is_none(), "one read of the group at a time");
                mine = Some(req);
            } else {
                st.apply_page_for(&page_with(&req.node, &[]), req.epoch);
            }
        }
    }
}

#[test]
fn a_page_read_before_the_second_decision_does_not_take_it_off_the_screen() {
    let (idx0, mut st, group, a, b) = flat_and_closed();
    let (idx1, idx2) = (tree_after(&group, 1), tree_after(&group, 2));
    st.row_decided(&a, &saved(&a, DecisionState::Confirmed));
    write_answered(&mut st, &idx0, &idx1);
    // The server answers this read now, with the first decision only. It lands later.
    let late = read_of(&idx1, &mut st, &group).expect("the group is read again");

    st.focus_site(&group, &b);
    st.row_decided(&b, &saved(&b, DecisionState::Confirmed));
    write_answered(&mut st, &idx1, &idx2);
    assert_eq!(
        read_of(&idx2, &mut st, &group),
        None,
        "its read is still out"
    );
    st.apply_page_for(&page_with(&group, &[&a]), late.epoch);

    let decided = |st: &TreeState, key: &str| st.site(&group, key).unwrap().decision.is_some();
    assert!(decided(&st, &b), "the row keeps its saved decision");
    assert!(!sites(&idx2, &st).iter().any(|(_, k)| *k == b), "not back");
    assert_eq!(press(&idx2, &st, "t"), Some(TreeCommand::RowLeft));
    assert!(st.rereading(), "the lane asks for what is still to be read");

    // The group is read once more, and that page is the whole truth.
    let again = read_of(&idx2, &mut st, &group).expect("the group is read again");
    assert_eq!(again.cursor, None);
    st.apply_page_for(&page_with(&group, &[&a, &b]), again.epoch);
    assert!(decided(&st, &a) && decided(&st, &b));
    assert_eq!(read_of(&idx2, &mut st, &group), None, "and then no more");
    assert!(!st.rereading());
}

/// A decision on a whole closed group, or one made in another window, marks no row here: what
/// says so is the tree. Its mark must outlive the read that was out when it came.
#[test]
fn a_group_the_tree_says_changed_while_its_read_was_out_is_read_again() {
    for opened in [false, true] {
        let (idx0, mut st, group, a, b) = flat_and_closed();
        let (idx1, idx2) = (tree_after(&group, 1), tree_after(&group, 2));
        st.mark_changed_stale(&idx0, &idx1);
        let late = read_of(&idx1, &mut st, &group).expect("the group is read again");
        st.mark_changed_stale(&idx1, &idx2);
        if opened {
            assert!(st.open_path(&idx2, &group).is_empty(), "its read is out");
        }
        st.apply_page_for(&page_with(&group, &[&a]), late.epoch);
        assert!(st.rereading(), "the lane asks for what is still to be read");
        let again = read_of(&idx2, &mut st, &group);
        let again = again.unwrap_or_else(|| panic!("opened {opened}: never read again"));
        st.apply_page_for(&page_with(&group, &[&a, &b]), again.epoch);
        assert!(st.site(&group, &b).unwrap().decision.is_some());
        assert_eq!(read_of(&idx2, &mut st, &group), None);
    }
}

/// The later pages of a long closed group bring rows that are not held yet. A decision elsewhere
/// must not start them again from the first page, or quick decisions would keep them from ending.
#[test]
fn a_decision_elsewhere_does_not_start_a_groups_later_pages_again() {
    let (idx, mut st, group, _, _) = flat_and_closed();
    let whole = page_with(&group, &[]);
    let (mut first, mut second) = (whole.clone(), whole.clone());
    first.rows.truncate(1);
    first.next_cursor = Some("c1".into());
    second.rows.drain(..1);
    second.offset = 1;
    let entry = st.loaded.get_mut(&group).unwrap();
    *entry = crate::tree::state::LoadedSites::default();
    st.apply_page(&first);
    st.read_rest = true;
    let next = read_of(&idx, &mut st, &group).expect("the next page");
    assert_eq!(next.cursor.as_deref(), Some("c1"));

    write_answered(&mut st, &idx, &idx);
    st.apply_page_for(&second, next.epoch);
    assert_eq!(st.loaded[&group].rows.len(), whole.rows.len());
    assert!(!st.loaded[&group].overtaken, "the mark ends with its read");
    assert_eq!(
        read_of(&idx, &mut st, &group),
        None,
        "nothing is read twice"
    );
}

/// The mark is about one read. When that read fails, the next one is asked for after the write
/// and is taken as it is.
#[test]
fn a_read_that_fails_takes_the_overtaken_mark_with_it() {
    let (idx, mut st, group, a, _) = flat_and_closed();
    st.loaded.get_mut(&group).unwrap().stale = true;
    let out = read_of(&idx, &mut st, &group).expect("a read");
    write_answered(&mut st, &idx, &idx);
    assert!(st.loaded[&group].overtaken);
    st.apply_failure_for(&group, "down", out.epoch);
    st.apply_page_for(&page_with(&group, &[&a]), out.epoch);
    assert!(st.site(&group, &a).unwrap().decision.is_some());
}

/// The group's page with every row decided as `state`, as after a decision on its header.
fn page_all(group: &str, state: DecisionState) -> camerata_api_types::review_view::SitesPage {
    let mut page = data().sites_page(group, None, 500).expect("a page");
    for row in &mut page.rows {
        row.decision = Some(view_of(&saved(&row.site_key, state.clone())));
    }
    page
}

/// Two decisions on closed group headers shortly after each other, on one group and on two. The
/// read that follows the first is out when the second is saved.
#[test]
fn two_group_decisions_on_closed_headers_end_with_what_the_server_holds() {
    for order in [ReviewOrder::default(), ReviewOrder::Flat] {
        let (idx0, mut st) = table(StateTab::Unresolved, order);
        st.open.clear();
        let mut groups: Vec<String> = st.loaded.keys().cloned().collect();
        groups.sort();
        let (first, second) = (groups[0].clone(), groups[1].clone());
        // The first header is confirmed; then it is made tech debt and the second is confirmed.
        let idx1 = tree_after(&first, 1);
        write_answered(&mut st, &idx0, &idx1);
        let late = read_of(&idx1, &mut st, &first).expect("the first group is read again");
        let mut tree = data().tree.clone();
        for (id, by) in [(&first, 2), (&second, 1)] {
            let node = tree.nodes.iter_mut().find(|n| n.id == *id).unwrap();
            node.counts.outliers += by;
        }
        let idx2 = TreeIndex::new(&tree);
        write_answered(&mut st, &idx1, &idx2);

        let held = st.loaded[&first].rows.clone();
        st.apply_page_for(&page_all(&first, DecisionState::Confirmed), late.epoch);
        assert!(
            st.loaded[&first].rows == held,
            "{order:?}: a read sent before the save changes no row"
        );

        // What is stale is read again, once, and the server's answer stands.
        let mut asked: BTreeSet<String> = BTreeSet::new();
        loop {
            let sent = crate::tree::table::first_pages_to_read(&idx2, &mut st);
            if sent.is_empty() {
                break;
            }
            for req in sent {
                st.feed.finished(&req.node);
                assert!(asked.insert(req.node.clone()), "{} read twice", req.node);
                let page = if req.node == first {
                    page_all(&first, DecisionState::TechDebtLater)
                } else if req.node == second {
                    page_all(&second, DecisionState::Confirmed)
                } else {
                    page_with(&req.node, &[])
                };
                st.apply_page_for(&page, req.epoch);
            }
        }
        for (group, want) in [
            (&first, DecisionState::TechDebtLater),
            (&second, DecisionState::Confirmed),
        ] {
            assert!(
                st.loaded[group]
                    .rows
                    .iter()
                    .all(|r| r.decision.as_ref().is_some_and(|d| d.state == want)),
                "{order:?}: {group} does not show {want:?}"
            );
        }
        assert!(!st.rereading(), "{order:?}: nothing is left to read");
    }
}

/// Where the row `key` is held.
fn held<'a>(st: &'a TreeState, key: &str) -> (&'a crate::tree::state::LoadedSites, usize) {
    st.loaded
        .values()
        .find_map(|l| Some((l, l.rows.iter().position(|r| r.site_key == key)?)))
        .expect("the row")
}

/// A decision that waited was taken back in another window: for the server nothing changed, so the
/// tree names no group to read again and the row said Confirmed for good.
#[test]
fn a_row_that_waits_no_longer_is_read_again_and_shows_nothing_the_store_does_not_hold() {
    let (idx, mut st) = table(StateTab::All, ReviewOrder::CategoryFirst);
    let (node, key) = sites(&idx, &st)
        .into_iter()
        .find(|(node, key)| st.site(node, key).unwrap().decision.is_none())
        .expect("an undecided row");
    let shown = view_of(&saved(&key, DecisionState::Confirmed));
    let waits = Waits {
        rows: HashMap::from([(key.clone(), Some(shown.clone()))]),
        refused: HashMap::new(),
    };
    assert!(st.would_show_waiting(&waits));
    assert!(!st.show_waiting(&waits, |_| true), "none has left");
    assert!(!st.would_show_waiting(&waits));
    let row = st.site(&node, &key).unwrap();
    assert_eq!(row.decision, Some(shown.clone()));
    assert!(row.decided_alone, "a group decision leaves it alone");
    assert!(!st.rereading());

    // The server refuses it: the row has the reason, and waits on.
    let refused = Waits {
        refused: HashMap::from([(key.clone(), "The project is locked.".to_string())]),
        ..waits.clone()
    };
    assert!(st.would_show_waiting(&refused));
    assert!(!st.show_waiting(&refused, |_| true));
    assert!(!st.would_show_waiting(&refused));
    assert_eq!(st.waiting[&key].as_deref(), Some("The project is locked."));

    let mut stored = st.clone();
    assert!(stored.show_waiting(&Waits::default(), |_| true));
    let (group, at) = held(&stored, &key);
    assert_eq!(group.rows[at].decision, Some(shown), "stored: it stays");
    assert!(group.stale, "and is read again");
    assert_eq!(stored.loaded.values().filter(|l| l.stale).count(), 1);

    assert!(st.show_waiting(&Waits::default(), |_| false));
    let (group, at) = held(&st, &key);
    assert_eq!(group.rows[at].decision, None, "taken back: it goes at once");
    assert!(group.stale);
    assert!(st.waiting.is_empty());
}

/// #1805: a merged row names the row it went into only while the merge stands. A decision that
/// waits over the merge does not link there.
#[test]
fn a_decision_that_waits_over_a_merge_does_not_point_to_its_target() {
    let base = dataset_base();
    let is_merged = |r: &&SiteRow| r.merged_into.is_some() && r.decision.is_some();
    let mut row = base.rows.iter().find(is_merged).expect("one").clone();
    let merge = row.decision.clone();
    let into = row.merged_into.clone();
    put_waiting(&mut row, &merge);
    assert_eq!(row.merged_into, into, "the merge itself");

    let mut confirmed = merge;
    confirmed.as_mut().expect("it").state = DecisionState::Confirmed;
    put_waiting(&mut row, &confirmed);
    assert_eq!(crate::tree::decision_cell(&row).label, "Confirmed");
    assert_eq!(crate::edits::merged_into_jump(&row), None);
}

/// A row that waits with a group's decision is not decided on the row itself, so the next group
/// decision covers it; one that waits with its own is.
#[test]
fn a_row_a_group_decided_is_not_decided_alone() {
    let (idx, st) = table(StateTab::All, ReviewOrder::default());
    let first = &sites(&idx, &st)[0];
    let mut row = st.site(&first.0, &first.1).expect("a row").clone();
    row.decided_alone = false;
    row.severity_set_on = Some("area:auth".to_string());
    let mut waits = view_of(&saved(&row.site_key, DecisionState::Confirmed));
    waits.inherited_from = Some("waiting:area:auth".to_string());
    put_waiting(&mut row, &Some(waits.clone()));
    assert!(!row.decided_alone && row.severity_set_on.is_some());
    waits.inherited_from = None;
    put_waiting(&mut row, &Some(waits));
    assert!(row.decided_alone && row.severity_set_on.is_none());
}
