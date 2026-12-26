//! The order of the one table (#1588): the rows under their category, rule and group, or one flat
//! list with no group rows.
//!
//! The old Queue had four order presets ([`OrderPreset`]). The one table keeps three ways to read
//! it: grouped under the category (`Area first`, the default), one flat list in the same order
//! (`Flat`), and one flat list with the worst severity first (`Critical first`, #1624). The arrow
//! keys walk the rows in the order they are drawn, whichever it is: the table and the cursor ask
//! the one [`ReviewOrder::sort_rows`].
//!
//! The choice is saved where the old Queue saved its preset: the draft's `order_preset`. The
//! orders are read from and written to that one field ([`ReviewOrder::from_preset`],
//! [`ReviewOrder::saved_as`]), so the draft's shape does not change.

use camerata_api_types::review_view::SiteRow;

use crate::order_preset::OrderPreset;
use crate::triage::severity_rank;

/// How the one table lays out its rows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ReviewOrder {
    /// Rows under their category, rule and group rows.
    #[default]
    CategoryFirst,
    /// One list of rows, no group rows, in the same order.
    Flat,
    /// One list of rows, no group rows, the worst severity first. Rows of one severity keep the
    /// tree's order.
    CriticalFirst,
}

impl ReviewOrder {
    /// Every order, in the order the select lists them.
    pub const ALL: [ReviewOrder; 3] = [
        ReviewOrder::CategoryFirst,
        ReviewOrder::Flat,
        ReviewOrder::CriticalFirst,
    ];

    /// The words the select shows.
    pub fn label(self) -> &'static str {
        match self {
            ReviewOrder::CategoryFirst => "Area first",
            ReviewOrder::Flat => "Flat",
            ReviewOrder::CriticalFirst => "Critical first",
        }
    }

    /// The value of the select's option.
    pub fn slug(self) -> &'static str {
        match self {
            ReviewOrder::CategoryFirst => "category-first",
            ReviewOrder::Flat => "flat",
            ReviewOrder::CriticalFirst => "critical-first",
        }
    }

    /// The order an option's value names.
    pub fn from_slug(slug: &str) -> Option<ReviewOrder> {
        Self::ALL.into_iter().find(|o| o.slug() == slug)
    }

    /// What the order does, for the select's tooltip.
    pub fn tip(self) -> &'static str {
        match self {
            ReviewOrder::CategoryFirst => {
                "Rows under their category, rule and group, in the order the review reads them"
            }
            ReviewOrder::Flat => {
                "Every row read in one list, no group rows, in the same order; the arrow keys walk the rows"
            }
            ReviewOrder::CriticalFirst => {
                "Every row read in one list, no group rows, critical first, then high, medium and low"
            }
        }
    }

    /// The order a saved preset means here: `Critical first` is the same in both, the grouped ones
    /// are `Area first`.
    pub fn from_preset(preset: OrderPreset) -> ReviewOrder {
        match preset {
            OrderPreset::CriticalFirst => ReviewOrder::CriticalFirst,
            OrderPreset::Flat => ReviewOrder::Flat,
            OrderPreset::Curated | OrderPreset::ByFile | OrderPreset::ByRule => {
                ReviewOrder::CategoryFirst
            }
        }
    }

    /// The preset to save for this order, given the one saved now. A saved preset that already
    /// means this order is kept, so picking the order the table shows does not overwrite a
    /// preset the old Queue chose (`By file` stays `By file`).
    pub fn saved_as(self, saved: OrderPreset) -> OrderPreset {
        if ReviewOrder::from_preset(saved) == self {
            return saved;
        }
        match self {
            ReviewOrder::CategoryFirst => OrderPreset::Curated,
            ReviewOrder::Flat => OrderPreset::Flat,
            ReviewOrder::CriticalFirst => OrderPreset::CriticalFirst,
        }
    }

    /// Put `rows`, given in the tree's order, in this order. The table's rows and the cursor's
    /// stops both come through here, so the keys never walk another order than the one drawn.
    pub fn sort_rows<T>(self, rows: &mut [T], row: impl Fn(&T) -> &SiteRow) {
        if self == ReviewOrder::CriticalFirst {
            // Stable: rows of one severity stay as the tree has them.
            rows.sort_by_key(|r| severity_rank(&row(r).severity));
        }
    }

    /// The table draws group rows.
    pub fn grouped(self) -> bool {
        self == ReviewOrder::CategoryFirst
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_select_offers_category_first_then_the_two_flat_lists() {
        let labels: Vec<_> = ReviewOrder::ALL.iter().map(|o| o.label()).collect();
        assert_eq!(labels, ["Area first", "Flat", "Critical first"]);
        assert_eq!(ReviewOrder::default(), ReviewOrder::CategoryFirst);
        for order in ReviewOrder::ALL {
            assert_eq!(ReviewOrder::from_slug(order.slug()), Some(order));
            assert!(!order.tip().is_empty());
        }
        assert_eq!(ReviewOrder::from_slug("critical_first"), None);
        assert!(ReviewOrder::CategoryFirst.grouped());
        assert!(!ReviewOrder::Flat.grouped());
        assert!(!ReviewOrder::CriticalFirst.grouped());
    }

    #[test]
    fn a_preset_the_old_queue_saved_reads_as_the_order_it_means() {
        assert_eq!(
            ReviewOrder::from_preset(OrderPreset::CriticalFirst),
            ReviewOrder::CriticalFirst
        );
        assert_eq!(
            ReviewOrder::from_preset(OrderPreset::Flat),
            ReviewOrder::Flat
        );
        for grouped in [
            OrderPreset::Curated,
            OrderPreset::ByFile,
            OrderPreset::ByRule,
        ] {
            assert_eq!(
                ReviewOrder::from_preset(grouped),
                ReviewOrder::CategoryFirst,
                "{grouped:?}"
            );
        }
    }

    #[test]
    fn saving_an_order_keeps_a_preset_that_already_means_it() {
        // Picking the order already on screen changes nothing saved.
        assert_eq!(
            ReviewOrder::CategoryFirst.saved_as(OrderPreset::ByFile),
            OrderPreset::ByFile
        );
        assert_eq!(
            ReviewOrder::CriticalFirst.saved_as(OrderPreset::CriticalFirst),
            OrderPreset::CriticalFirst
        );
        // A change is saved as the preset that reads back as the new order.
        assert_eq!(
            ReviewOrder::Flat.saved_as(OrderPreset::ByRule),
            OrderPreset::Flat
        );
        assert_eq!(
            ReviewOrder::CategoryFirst.saved_as(OrderPreset::CriticalFirst),
            OrderPreset::Curated
        );
        for order in ReviewOrder::ALL {
            for saved in [
                OrderPreset::Curated,
                OrderPreset::ByFile,
                OrderPreset::ByRule,
                OrderPreset::CriticalFirst,
                OrderPreset::Flat,
            ] {
                assert_eq!(ReviewOrder::from_preset(order.saved_as(saved)), order);
            }
        }
    }
}

/// The keyboard cursor in the flat order walks the rows the table draws, and never a group row
/// (the flat table draws none).
#[cfg(test)]
mod flat_cursor_tests {
    use std::sync::Arc;

    use super::ReviewOrder;
    use crate::test_support::review_fixtures::dataset_base;
    use crate::tree::state::{LoadedSites, TreeIndex, TreeRef, TreeState};
    use crate::tree::table::ordered_sites;
    use crate::tree::views::{StateTab, ViewState};
    use crate::triage::FocusMove;
    use camerata_api_types::review_view::SiteRow;

    /// Every sub-group's rows read, every group closed: what the feed leaves behind.
    fn loaded() -> (TreeIndex, TreeState) {
        let ds = dataset_base();
        let index = TreeIndex::new(&ds.tree);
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
        (index, state)
    }

    fn drawn(index: &TreeIndex, state: &TreeState) -> Vec<TreeRef> {
        ordered_sites(index, state)
            .into_iter()
            .map(|(node, row)| TreeRef::Site {
                node,
                key: row.site_key.clone(),
            })
            .collect()
    }

    #[test]
    fn in_the_flat_order_the_stops_are_the_rows_drawn_closed_groups_included() {
        let (index, mut state) = loaded();
        assert!(state.open.is_empty(), "every group closed");
        state.set_order(&index, ReviewOrder::Flat);
        let stops = state.visible(&index);
        assert!(stops.len() > 100, "the rows of closed groups count");
        assert!(stops.iter().all(|s| matches!(s, TreeRef::Site { .. })));
        assert_eq!(stops, drawn(&index, &state));

        // A view narrows both alike.
        state.set_view(ViewState {
            tab: StateTab::Unresolved,
            ..ViewState::default()
        });
        assert_eq!(state.visible(&index), drawn(&index, &state));
    }

    /// Critical first: the worst rows lead, rows of one severity stay in the tree's order, and
    /// the cursor walks what is drawn.
    #[test]
    fn critical_first_leads_with_the_worst_and_the_cursor_walks_what_is_drawn() {
        let (index, mut state) = loaded();
        state.set_order(&index, ReviewOrder::Flat);
        let flat = ordered_sites(&index, &state);
        state.set_order(&index, ReviewOrder::CriticalFirst);
        let worst = ordered_sites(&index, &state);
        let ranks: Vec<u8> = worst
            .iter()
            .map(|(_, r)| crate::triage::severity_rank(&r.severity))
            .collect();
        assert!(ranks.windows(2).all(|w| w[0] <= w[1]));
        assert!(ranks.first() < ranks.last(), "more than one severity");
        for severity in crate::triage::CALIBRATED_SEVERITIES {
            let of = |rows: &[(String, Arc<SiteRow>)]| -> Vec<String> {
                let hits = rows.iter().filter(|(_, r)| r.severity == severity);
                hits.map(|(n, r)| format!("{n} {}", r.site_key)).collect()
            };
            assert_eq!(of(&worst), of(&flat), "{severity}");
        }
        assert_eq!(state.visible(&index), drawn(&index, &state));
    }

    #[test]
    fn the_flat_cursor_walks_every_row_top_to_bottom_and_never_a_group() {
        let (index, mut state) = loaded();
        state.set_order(&index, ReviewOrder::Flat);
        let rows = drawn(&index, &state);
        let mut walked = Vec::new();
        for _ in 0..rows.len() {
            state.move_cursor(&index, FocusMove::Down);
            walked.push(state.cursor.clone().expect("a cursor"));
        }
        assert_eq!(walked, rows);
        state.move_cursor(&index, FocusMove::Down);
        assert_eq!(
            state.cursor.as_ref(),
            rows.last(),
            "no wrap past the bottom"
        );
    }

    #[test]
    fn left_in_the_flat_order_keeps_the_row() {
        let (index, mut state) = loaded();
        state.set_order(&index, ReviewOrder::Flat);
        state.move_cursor(&index, FocusMove::Down);
        state.move_cursor(&index, FocusMove::Down);
        let at = state.cursor.clone();
        state.press_left(&index);
        assert_eq!(state.cursor, at, "Left has no group to go to");
        assert!(matches!(state.cursor, Some(TreeRef::Site { .. })));
    }

    #[test]
    fn switching_to_flat_moves_a_cursor_on_a_group_to_its_first_row() {
        let (index, mut state) = loaded();
        let rows = drawn(&index, &state);
        let TreeRef::Site {
            node: first_sub, ..
        } = rows[0].clone()
        else {
            unreachable!()
        };
        let rule = index.parent_of(&first_sub).expect("a rule").to_string();
        // The second rule's first row, so the move is not just "the top".
        let later = rows
            .iter()
            .find(|r| matches!(r, TreeRef::Site { node, .. } if !index.is_under(node, &rule)))
            .cloned()
            .expect("a row under another rule");
        let TreeRef::Site {
            node: later_sub, ..
        } = later.clone()
        else {
            unreachable!()
        };
        let later_rule = index.parent_of(&later_sub).expect("a rule").to_string();
        state.focus_node(&later_rule);
        state.set_order(&index, ReviewOrder::Flat);
        assert_eq!(state.cursor, Some(later));

        // A cursor already on a row stays on it, both ways.
        state.set_order(&index, ReviewOrder::CategoryFirst);
        let row = state.cursor.clone();
        state.set_order(&index, ReviewOrder::Flat);
        assert_eq!(state.cursor, row);
    }

    #[test]
    fn a_group_cursor_in_the_flat_order_goes_down_into_its_rows_not_to_the_top() {
        let (index, mut state) = loaded();
        state.set_order(&index, ReviewOrder::Flat);
        let rows = drawn(&index, &state);
        let TreeRef::Site { node: last_sub, .. } = rows.last().cloned().unwrap() else {
            unreachable!()
        };
        // Shift+Left (collapse all) and a hidden row both leave the cursor on a group.
        state.focus_node(&last_sub);
        state.move_cursor(&index, FocusMove::Down);
        let Some(TreeRef::Site { node, .. }) = state.cursor.clone() else {
            panic!("the cursor is on a row");
        };
        assert_eq!(
            node, last_sub,
            "a row of that group, not the first row of the table"
        );
    }

    #[test]
    fn in_the_category_first_order_the_stops_are_unchanged() {
        let (index, mut state) = loaded();
        let before = state.visible(&index);
        state.set_order(&index, ReviewOrder::CategoryFirst);
        assert_eq!(state.visible(&index), before);
        assert!(before.iter().all(|s| matches!(s, TreeRef::Node(_))));
    }
}
