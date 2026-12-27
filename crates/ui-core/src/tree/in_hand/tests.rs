use std::collections::BTreeSet;
use std::sync::Arc;

use camerata_api_types::decisions::{Decision, DecisionState};
use camerata_api_types::review_view::{SiteRow, SitesPage};

use super::*;
use crate::tree::facets::{engine_check_rows, facets};
use crate::tree::keys::{tree_command, CursorKind, TreeCommand};
use crate::tree::order::ReviewOrder;
use crate::tree::state::LoadedSites;
use crate::tree::table::ordered_sites;
use crate::tree::tests::data;
use crate::tree::views::{area_choices, Chip, StateTab, ViewState};
use crate::triage::{FocusMove, KeyMods, KindSurface, PaneFocus};

/// Every row of the made-up inspection read, every group closed.
fn read_all() -> (TreeIndex, TreeState) {
    let index = TreeIndex::new(&data().tree);
    let mut state = TreeState::default();
    for sub in index.roots().flat_map(|r| index.subgroups_under(&r.id)) {
        let at = data().node_rows.get(&sub).cloned().unwrap_or_default();
        let rows: Vec<Arc<SiteRow>> = at
            .iter()
            .map(|&i| Arc::new(data().rows[i].clone()))
            .collect();
        state.loaded.insert(
            sub,
            LoadedSites {
                total: rows.len(),
                rows,
                first_page_in: true,
                ..LoadedSites::default()
            },
        );
    }
    (index, state)
}

fn open_all(index: &TreeIndex, state: &mut TreeState) {
    for sub in state.loaded.keys().cloned().collect::<Vec<_>>() {
        state.open.extend(index.path_to(&sub));
    }
}

/// What the table draws, from the rows it is given and the groups that are open: a group has a
/// line when it has a row, and what is under a closed group has none.
fn drawn(index: &TreeIndex, state: &TreeState) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for (node, row) in ordered_sites(index, state) {
        let path = index.path_to(&node);
        if state.order.grouped() {
            for (depth, group) in path.iter().enumerate() {
                if path[..depth].iter().all(|n| state.is_open(n)) {
                    out.insert(format!("{:?}", TreeRef::Node(group.clone())));
                }
            }
        }
        if !state.order.grouped() || path.iter().all(|n| state.is_open(n)) {
            let key = row.site_key.clone();
            out.insert(format!("{:?}", TreeRef::Site { node, key }));
        }
    }
    out
}

fn command(state: &TreeState, index: &TreeIndex, key: &str) -> Option<TreeCommand> {
    let at = state.cursor_kind(index);
    tree_command(PaneFocus::Cursor, key, KeyMods::none(), at)
}

/// A press of one button or a choice in one select, as what it does to the view.
type Press = (String, Box<dyn Fn(&mut ViewState)>);

/// Every filter of the toolbar with every value it can have.
fn presses(
    index: &TreeIndex,
    state: &TreeState,
    sample: &Arc<BTreeSet<String>>,
) -> Vec<Vec<Press>> {
    let f = facets(state);
    let some_rule = data().rows[0].rule_id.clone();
    let press = |name: String, change: Box<dyn Fn(&mut ViewState)>| (name, change);
    let sample = sample.clone();
    vec![
        StateTab::ALL
            .into_iter()
            .map(|t| press(format!("{t:?}"), Box::new(move |v| v.tab = t)))
            .collect(),
        index
            .roots()
            .map(|n| n.id.clone())
            .map(|a| press(a.clone(), Box::new(move |v| v.area = Some(a.clone()))))
            .collect(),
        Chip::ALL
            .into_iter()
            .map(|c| press(format!("{c:?}"), Box::new(move |v| _ = v.chips.insert(c))))
            .collect(),
        vec![press("Held".into(), Box::new(|v| v.held = true))],
        f.severities
            .into_iter()
            .map(|(s, _)| press(s.clone(), Box::new(move |v| v.severity = Some(s.clone()))))
            .collect(),
        f.kinds
            .into_iter()
            .map(|(k, _)| press(k.clone(), Box::new(move |v| v.kind = Some(k.clone()))))
            .collect(),
        vec![press(
            "Engine Check".into(),
            Box::new(move |v| v.engine_check = Some(sample.clone())),
        )],
        vec![
            press(
                "a rule".into(),
                Box::new(move |v| v.query = some_rule.clone()),
            ),
            press(
                "nothing".into(),
                Box::new(|v| v.query = "zzzz-nothing".into()),
            ),
        ],
    ]
}

/// Every view that one or two of the toolbar's filters make, over the Queue's rows and over all.
fn views(
    index: &TreeIndex,
    state: &TreeState,
    sample: &Arc<BTreeSet<String>>,
) -> Vec<(String, ViewState)> {
    let mut out = Vec::new();
    for base in [ViewState::default(), ViewState::over(KindSurface::Queue)] {
        out.push(("nothing on".to_string(), base.clone()));
        let filters = presses(index, state, sample);
        for (i, first) in filters.iter().enumerate() {
            for (name, press) in first {
                let mut one = base.clone();
                press(&mut one);
                out.push((name.clone(), one.clone()));
                for (other, and) in filters[i + 1..].iter().flatten() {
                    let mut two = one.clone();
                    and(&mut two);
                    out.push((format!("{name} and {other}"), two));
                }
            }
        }
    }
    out
}

fn sample() -> Arc<BTreeSet<String>> {
    let cards = data().engine.cards.iter();
    Arc::new(cards.map(|c| c.site.site_key.clone()).collect())
}

/// The tester's points 1 and 6: "Tests 0" with seven rows in it. The number on every button is the
/// number of rows a press on it brings up, whatever else is on.
#[test]
fn under_every_pair_of_filters_the_number_on_a_button_is_the_rows_it_brings_up() {
    let (index, mut state) = read_all();
    let sample = sample();
    let all = views(&index, &state, &sample);
    assert!(all.len() > 500, "{} views", all.len());
    for (name, view) in all {
        state.view = view.clone();
        let f = facets(&state);
        let brings_up = |change: &dyn Fn(&mut ViewState)| {
            let mut pressed = view.clone();
            change(&mut pressed);
            let rows = state.loaded.values().flat_map(|l| l.rows.iter());
            rows.filter(|r| visible_in(&pressed, r)).count()
        };
        assert_eq!(f.shown, ordered_sites(&index, &state).len(), "{name}");
        for area in area_choices(&index, &f) {
            let rows = brings_up(&|v| v.area = Some(area.node.clone()));
            assert_eq!(area.rows, rows, "{name}: the area {}", area.label);
        }
        let rows = brings_up(&|v| v.engine_check = Some(sample.clone()));
        assert_eq!(
            engine_check_rows(&state, &sample),
            rows,
            "{name}: Engine Check"
        );
        for tab in StateTab::ALL {
            assert_eq!(f.tab(tab), brings_up(&|v| v.tab = tab), "{name}: {tab:?}");
        }
        for chip in Chip::ALL {
            let rows = brings_up(&|v| _ = v.chips.insert(chip));
            assert_eq!(f.chip(chip), rows, "{name}: {chip:?}");
        }
        assert_eq!(f.held, brings_up(&|v| v.held = true), "{name}: Held");
        for (severity, n) in &f.severities {
            let rows = brings_up(&|v| v.severity = Some(severity.clone()));
            assert_eq!(*n, rows, "{name}: {severity}");
        }
        for (kind, n) in &f.kinds {
            let rows = brings_up(&|v| v.kind = Some(kind.clone()));
            assert_eq!(*n, rows, "{name}: {kind}");
        }
    }
}

/// The areas together are every row the other filters leave: none is in two, none in no area.
#[test]
fn the_areas_together_are_the_rows_without_an_area() {
    let (index, mut state) = read_all();
    for tab in StateTab::ALL {
        state.view = ViewState {
            tab,
            ..ViewState::default()
        };
        let f = facets(&state);
        let together: usize = area_choices(&index, &f).iter().map(|a| a.rows).sum();
        assert_eq!(together, f.shown, "{tab:?}");
    }
}

/// The tester's points 7 and 12: a row or a group is marked, a filter goes on, and a key hits what
/// is not on the table any more. Whatever is pressed, what is in hand is drawn, and with nothing
/// in hand no key has a target.
#[test]
fn under_every_pair_of_filters_what_is_in_hand_is_on_the_table() {
    let (index, all) = read_all();
    let views = views(&index, &all, &sample());
    let mut had_none = 0;
    let mut had_one = 0;
    for order in ReviewOrder::ALL {
        for closed in [false, true] {
            let mut start = all.clone();
            if !closed {
                open_all(&index, &mut start);
            }
            start.set_order(&index, order);
            let stops = start.visible(&index);
            // A few marks from top to bottom, and a different one for each view.
            for (n, (name, view)) in views.iter().enumerate() {
                let mut state = start.clone();
                state.cursor = Some(stops[(n * 7) % stops.len()].clone());
                let before = state.cursor.clone();
                assert_eq!(state.in_hand(&index), before.as_ref(), "marked at first");
                state.set_view(view.clone());
                let on_table = drawn(&index, &state);
                let say = format!("{order:?}, closed {closed}, {name}, from {before:?}");
                match state.in_hand(&index).cloned() {
                    Some(hand) => {
                        had_one += 1;
                        assert_eq!(Some(&hand), before.as_ref(), "{say}: the mark never jumps");
                        assert!(on_table.contains(&format!("{hand:?}")), "{say}: not drawn");
                    }
                    None => {
                        had_none += 1;
                        let was = format!("{:?}", before.expect("a mark"));
                        assert!(!on_table.contains(&was), "{say}: drawn and not in hand");
                        assert_eq!(state.cursor_kind(&index), CursorKind::None, "{say}");
                        for key in [
                            "c", "i", "f", "t", "e", "m", "a", "u", "o", "b", " ", "Enter",
                        ] {
                            assert_eq!(command(&state, &index, key), None, "{say}: {key}");
                        }
                    }
                }
                // The first arrow lands on the first line of the table, or nowhere.
                state.drop_undrawn(&index);
                if state.cursor.is_none() {
                    state.move_cursor(&index, FocusMove::Down);
                    match state.in_hand(&index) {
                        Some(hand) => {
                            assert_eq!(Some(hand), state.visible(&index).first(), "{say}")
                        }
                        None => assert!(on_table.is_empty(), "{say}: nothing after Down"),
                    }
                }
            }
        }
    }
    assert!(had_one > 100 && had_none > 100, "{had_one} and {had_none}");
}

/// Every stop of the arrows is a line of the table: a group whose rows a filter hides was one, and
/// C on it opened its form (tester's point 7, another way to the same fault).
#[test]
fn the_arrows_stop_only_at_what_is_drawn() {
    let (index, mut state) = read_all();
    for order in ReviewOrder::ALL {
        for open in [false, true] {
            state.open.clear();
            if open {
                open_all(&index, &mut state);
            }
            state.set_order(&index, order);
            for tab in StateTab::ALL {
                for area in index.roots().map(|n| n.id.clone()).map(Some).chain([None]) {
                    state.set_view(ViewState {
                        tab,
                        area: area.clone(),
                        ..ViewState::default()
                    });
                    let stops = state.visible(&index);
                    let on_table = drawn(&index, &state);
                    let say = format!("{order:?}, open {open}, {tab:?}, {area:?}");
                    assert_eq!(stops.len(), on_table.len(), "{say}");
                    for stop in stops {
                        assert!(on_table.contains(&format!("{stop:?}")), "{say}: {stop:?}");
                    }
                }
            }
        }
    }
}

/// Another order, and the mark is still on the row and drawn: the groups of the row open.
#[test]
fn a_row_in_hand_stays_in_hand_in_every_order() {
    let (index, mut state) = read_all();
    state.set_order(&index, ReviewOrder::CriticalFirst);
    for n in [0, 5, 40] {
        let row = state.visible(&index)[n].clone();
        state.open.clear();
        state.cursor = Some(row.clone());
        for order in [
            ReviewOrder::CategoryFirst,
            ReviewOrder::Flat,
            ReviewOrder::CategoryFirst,
            ReviewOrder::CriticalFirst,
        ] {
            state.set_order(&index, order);
            assert_eq!(state.in_hand(&index), Some(&row), "{order:?}");
            assert!(drawn(&index, &state).contains(&format!("{row:?}")));
        }
    }
}

/// Shift and Left in a list without groups: there is nothing to close, and the mark stays.
#[test]
fn closing_every_group_of_a_list_without_groups_leaves_the_mark() {
    let (index, mut state) = read_all();
    state.set_order(&index, ReviewOrder::Flat);
    state.move_cursor(&index, FocusMove::Down);
    let row = state.in_hand(&index).cloned();
    assert!(row.is_some());
    state.collapse_all(&index);
    assert_eq!(state.in_hand(&index).cloned(), row);
}

// ── The rows change under the mark ────────────────────────────────────────────────────────

fn saved(key: &str) -> Decision {
    serde_json::from_value(serde_json::json!({
        "id": "d-1", "key": key, "state": DecisionState::Confirmed, "reason": "", "scope": "site",
        "decided_by": "reviewer", "decided_at": "2026-11-04T09:00:00Z", "run_id": "run-1",
        "engine_version": "0.0.0-test",
    }))
    .expect("a decision")
}

fn unresolved(state: &mut TreeState) {
    state.set_view(ViewState {
        tab: StateTab::Unresolved,
        ..ViewState::default()
    });
}

fn rows_in_order(index: &TreeIndex, state: &TreeState) -> Vec<TreeRef> {
    ordered_sites(index, state)
        .into_iter()
        .map(|(node, r)| TreeRef::Site {
            node,
            key: r.site_key.clone(),
        })
        .collect()
}

/// The tester's point 10: under Unresolved the decided row goes, and the next one comes into hand
/// by itself, in every order, from the first row to the last. The last one has the one before it.
#[test]
fn a_row_that_a_decision_takes_away_hands_over_to_the_next_row() {
    for order in ReviewOrder::ALL {
        let (index, mut state) = read_all();
        state.set_order(&index, order);
        unresolved(&mut state);
        let rows = rows_in_order(&index, &state);
        let last = rows.len() - 1;
        for (at, expected) in [(0, 1), (3, 4), (last, last - 1)] {
            let mut state = state.clone();
            let TreeRef::Site { node, key } = rows[at].clone() else {
                unreachable!()
            };
            state.open.extend(index.path_to(&node));
            state.focus_site(&node, &key);
            state.row_decided(&key, &saved(&key));
            assert_eq!(state.in_hand(&index), None, "{order:?}: it has left");
            state.follow_the_rows(&index);
            assert_eq!(
                state.in_hand(&index),
                Some(&rows[expected]),
                "{order:?} {at}"
            );
        }
    }
}

/// Every row decided one after the other with nothing but the key: each comes into hand once, none
/// is skipped, and at the end nothing is in hand.
#[test]
fn one_key_a_row_decides_every_row_once() {
    for order in ReviewOrder::ALL {
        let (index, mut state) = read_all();
        state.set_order(&index, order);
        unresolved(&mut state);
        let mut left: Vec<String> = rows_in_order(&index, &state)
            .iter()
            .map(|r| format!("{r:?}"))
            .collect();
        let TreeRef::Site { node, key } = rows_in_order(&index, &state)[0].clone() else {
            unreachable!()
        };
        state.open.extend(index.path_to(&node));
        state.focus_site(&node, &key);
        while let Some((node, key)) = state.row_in_hand(&index) {
            let this = format!("{:?}", state.cursor.clone().expect("a row"));
            // The same finding can stand in two groups; both leave with one decision.
            left.retain(|r| !r.contains(&format!("{key:?}")));
            assert!(!left.contains(&this));
            state.row_decided(&key, &saved(&key));
            state.follow_the_rows(&index);
            assert_ne!(state.row_in_hand(&index), Some((node, key)));
        }
        assert!(
            left.is_empty(),
            "{order:?}: {} rows never came up",
            left.len()
        );
        assert_eq!(command(&state, &index, "c"), Some(TreeCommand::RowLeft));
    }
}

/// Under All the decided row is still there, so it stays in hand.
#[test]
fn a_decided_row_that_still_shows_stays_in_hand() {
    let (index, mut state) = read_all();
    state.set_order(&index, ReviewOrder::Flat);
    state.move_cursor(&index, FocusMove::Down);
    let (node, key) = state.row_in_hand(&index).expect("a row");
    state.row_decided(&key, &saved(&key));
    assert!(state.follow_the_rows(&index).is_empty());
    assert_eq!(state.row_in_hand(&index), Some((node, key)));
}

/// The tester's point 17: a row split out of its group is read again under another one. The mark
/// goes along, whichever of the two groups is read first, and never to the old group.
#[test]
fn a_row_that_moves_to_another_group_is_followed() {
    let (index, all) = read_all();
    let subs: Vec<String> = index
        .roots()
        .flat_map(|r| index.subgroups_under(&r.id))
        .filter(|s| all.loaded[s].rows.len() > 2)
        .collect();
    let (old, new) = (subs[0].clone(), subs[1].clone());
    let page = |sub: &str, rows: Vec<SiteRow>| SitesPage {
        total: rows.len(),
        rows,
        next_cursor: None,
        ..data().sites_page(sub, None, 500).expect("a page")
    };
    for order in [ReviewOrder::CategoryFirst, ReviewOrder::Flat] {
        for new_first in [true, false] {
            let mut state = all.clone();
            state.set_order(&index, order);
            state.open.extend(index.path_to(&old));
            let row = (*state.loaded[&old].rows[0]).clone();
            state.focus_site(&old, &row.site_key);
            let rows = |s: &TreeState, sub: &str| -> Vec<SiteRow> {
                s.loaded[sub].rows.iter().map(|r| (**r).clone()).collect()
            };
            let less: Vec<SiteRow> = rows(&state, &old).into_iter().skip(1).collect();
            let mut more = rows(&state, &new);
            more.push(row.clone());
            state.loaded.get_mut(&old).expect("read").begin_refresh();
            state.loaded.get_mut(&new).expect("read").begin_refresh();
            let answers = if new_first {
                [(new.clone(), more), (old.clone(), less)]
            } else {
                [(old.clone(), less), (new.clone(), more)]
            };
            for (sub, rows) in answers {
                state.apply_page(&page(&sub, rows));
                state.follow_the_rows(&index);
                let hand = state.in_hand(&index).cloned();
                assert!(
                    !matches!(hand, Some(TreeRef::Node(_))),
                    "{order:?}: a group came into hand by itself"
                );
            }
            assert_eq!(
                state.row_in_hand(&index),
                Some((new.clone(), row.site_key.clone())),
                "{order:?}, the new group first: {new_first}"
            );
        }
    }
}

/// A group decided as a whole leaves the table with its rows: nothing is in hand, and Down goes to
/// what stood after it.
#[test]
fn after_a_group_has_left_down_goes_to_what_stood_after_it() {
    let (index, mut state) = read_all();
    unresolved(&mut state);
    let stops = state.visible(&index);
    assert!(stops.len() > 2, "{} areas", stops.len());
    state.cursor = Some(stops[1].clone());
    let id = state.group_in_hand(&index).expect("a group");
    let keys: Vec<String> = index
        .subgroups_under(&id)
        .iter()
        .flat_map(|sub| state.loaded[sub].rows.iter())
        .map(|r| r.site_key.clone())
        .collect();
    for key in &keys {
        state.row_decided(key, &saved(key));
    }
    assert!(state.follow_the_rows(&index).is_empty());
    assert_eq!(state.in_hand(&index), None);
    assert_eq!(command(&state, &index, "c"), None);
    state.move_cursor(&index, FocusMove::Down);
    let next = stops[2..].iter().find(|s| state.draws(&index, s));
    assert!(next.is_some());
    assert_eq!(state.in_hand(&index), next);
}

/// A group is entered before its first page is in: the first row the filters show comes into hand,
/// not the first row of the page.
#[test]
fn entering_a_group_that_is_still_read_stops_at_its_first_shown_row() {
    let (index, all) = read_all();
    let sub = all
        .loaded
        .iter()
        .find(|(_, l)| {
            l.rows.len() > 1
                && l.rows[0].decision.is_some()
                && l.rows.iter().any(|r| r.decision.is_none())
        })
        .map(|(id, _)| id.clone());
    // The fixture may lead no group with a decided row: make one.
    let (sub, page) = {
        let sub = sub.unwrap_or_else(|| {
            let of_two = |l: &LoadedSites| l.rows.len() > 1;
            let found = all.loaded.iter().find(|(_, l)| of_two(l));
            found.expect("a group of two").0.clone()
        });
        let mut page = data().sites_page(&sub, None, 500).expect("a page");
        page.rows[0].decision = data().rows.iter().find_map(|r| r.decision.clone());
        for row in page.rows.iter_mut().skip(1) {
            row.decision = None;
        }
        (sub, page)
    };
    let mut state = TreeState::default();
    unresolved(&mut state);
    state.open.extend(index.path_to(&sub));
    state.open.remove(&sub);
    state.focus_node(&sub);
    state.press_enter(&index);
    state.apply_page(&page);
    assert_eq!(
        state.row_in_hand(&index),
        Some((sub, page.rows[1].site_key.clone()))
    );
}

#[test]
fn another_view_leaves_nothing_in_hand_but_keeps_a_group_that_is_still_read() {
    let (index, mut state) = read_all();
    open_all(&index, &mut state);
    let (node, row) = ordered_sites(&index, &state)
        .into_iter()
        .find(|(_, r)| r.decision.is_none())
        .expect("an undecided row");
    let key = row.site_key.clone();
    state.focus_site(&node, &key);
    state.drop_undrawn(&index);
    assert!(state.cursor.is_some(), "a row that shows stays in hand");
    state.set_view(ViewState {
        tab: StateTab::Confirmed,
        ..state.view.clone()
    });
    state.drop_undrawn(&index);
    assert_eq!(state.cursor, None, "a row the filter hides does not");

    // A group whose rows are not read may still get its line: the cursor waits on it.
    state.loaded.clear();
    state.focus_node(&index.path_to(&node)[0]);
    state.drop_undrawn(&index);
    assert!(state.cursor.is_some(), "read, the group may show");
    assert!(state.in_hand(&index).is_none(), "and no key acts on it yet");
}

#[test]
fn a_door_to_a_group_ends_with_that_group_in_hand_whatever_was_on() {
    let (index, full) = read_all();
    let mut queue = full.clone();
    queue.set_view(ViewState::over(KindSurface::Queue));
    let group = index.path_to(&ordered_sites(&index, &queue)[0].0)[0].clone();
    for order in [ReviewOrder::Flat, ReviewOrder::CategoryFirst] {
        for (what, view) in views(&index, &full, &sample()) {
            let mut state = full.clone();
            state.set_order(&index, order);
            state.set_view(ViewState {
                engine_check: Some(sample()),
                ..view
            });
            state.go_to_group(&index, &group);
            assert_eq!(
                state.group_in_hand(&index).as_ref(),
                Some(&group),
                "{order:?}, {what}"
            );
        }
    }
}
