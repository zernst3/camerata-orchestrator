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

fn press(st: &TreeState, key: &str) -> Option<TreeCommand> {
    tree_command(PaneFocus::Cursor, key, KeyMods::none(), st.cursor_kind())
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
            assert!(matches!(press(&st, "t"), Some(TreeCommand::Site(_))));

            st.row_decided(&key, &saved(&key, to));
            assert!(st.cursor_row_left(), "{tab:?}: the row has left");
            assert_eq!(st.why_no_key(), ROW_LEFT);
            for k in ["c", "i", "f", "t", "C", "e", "m", "a", "u"] {
                assert_eq!(press(&st, k), Some(TreeCommand::RowLeft), "{tab:?}: {k}");
            }
            for k in [" ", "o", "b", "Enter"] {
                assert_eq!(press(&st, k), None, "{tab:?}: {k}");
            }
            // Down goes to the next row, and a key decides that one.
            if let Some((next_node, next)) = shown.get(1) {
                st.move_cursor(&idx, FocusMove::Down);
                if matches!(st.cursor, Some(TreeRef::Node(_))) {
                    st.focus_site(next_node, next);
                }
                assert!(!st.cursor_row_left());
                assert_ne!(st.cursor_site().map(|r| r.site_key.clone()), Some(key));
                assert!(matches!(press(&st, "t"), Some(TreeCommand::Site(_))));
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
    assert!(matches!(press(&st, "t"), Some(TreeCommand::Site(_))));
}

/// Whether a decision releases a held row, or takes a mark off a row, is the server's to say: the
/// row stays on screen until its page is read again. No key decides it a second time meanwhile.
#[test]
fn under_held_and_under_a_chip_a_saved_row_takes_no_key_until_it_is_read_again() {
    for (tab, chips) in [
        (StateTab::Held, vec![]),
        (StateTab::All, vec![Chip::Outlier]),
    ] {
        let (idx, mut st) = table(StateTab::All, ReviewOrder::default());
        st.set_view(ViewState {
            tab,
            chips: chips.into_iter().collect(),
            ..ViewState::default()
        });
        let (node, key) = sites(&idx, &st).first().expect("a row").clone();
        let decidable = |st: &TreeState| matches!(press(st, "t"), Some(TreeCommand::Site(_)));
        st.focus_site(&node, &key);
        assert!(decidable(&st));
        st.row_decided(&key, &saved(&key, DecisionState::Confirmed));
        assert_eq!(press(&st, "t"), Some(TreeCommand::RowLeft), "{tab:?}");
        assert_eq!(st.why_no_key(), ROW_SAVED);

        // Another group's page says nothing about the row; its own page does, whatever it says.
        let (other, _) = sites(&idx, &st)
            .into_iter()
            .find(|(n, _)| *n != node)
            .expect("another group");
        st.apply_page(&data().sites_page(&other, None, 500).expect("a page"));
        assert_eq!(press(&st, "t"), Some(TreeCommand::RowLeft));
        let mut read_failed = st.clone();
        st.apply_page(&data().sites_page(&node, None, 500).expect("a page"));
        assert!(decidable(&st), "{tab:?}: read again and still here");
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
    assert_eq!(st.cursor_kind(), CursorKind::None);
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
