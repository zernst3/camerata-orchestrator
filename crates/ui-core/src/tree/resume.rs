//! The table comes back after the reviewer looked at another button (#1624): the same search,
//! filters, open groups, ticks and cursor, on the rows it had.
//!
//! The reads that were out when the table left are gone with it, so the state must not wait for
//! them: a group whose read never came back is read again.

use std::collections::BTreeSet;

use super::feed::SharedFeed;
use super::state::{Load, TreeState};

impl TreeState {
    /// Take the table up again: what was read stays on screen, and what was being read is asked
    /// for again.
    pub fn resume(&mut self) {
        self.feed = SharedFeed::default();
        self.settling = BTreeSet::new();
        self.enter_when_loaded = None;
        self.loaded
            .retain(|_, l| l.load == Load::Idle || !l.rows.is_empty());
        for held in self.loaded.values_mut() {
            // A read of rows that are held was out: they may be from before a decision, so the
            // group is read again. The rows stay until the page lands. (What was written while
            // the table was away it learns from the page's count of writes, as it always does.)
            let was_out = held.load != Load::Idle || held.rereading() || held.overtaken;
            held.load = Load::Idle;
            held.refreshing = false;
            held.overtaken = false;
            held.reread_left = 0;
            held.unnamed = BTreeSet::new();
            held.stale |= was_out;
        }
    }

    /// Another run of the same project: its rows are other rows, the way the reviewer looks at
    /// them is the same.
    pub fn for_another_run(&self) -> Self {
        Self {
            view: self.view.clone(),
            order: self.order,
            ..Self::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::order::ReviewOrder;
    use crate::tree::state::TreeIndex;
    use crate::tree::table::first_pages_to_read;
    use crate::tree::tests::data;
    use crate::tree::views::{StateTab, ViewState};

    #[test]
    fn what_was_read_stays_and_what_was_being_read_is_asked_for_again() {
        let index = TreeIndex::new(&data().tree);
        let mut state = TreeState::default();
        let out = first_pages_to_read(&index, &mut state);
        let read = out[0].node.clone();
        state.apply_page(&data().sites_page(&read, None, 500).expect("a page"));
        let row = state.loaded[&read].rows[0].clone();
        state.focus_site(&read, &row.site_key);
        state.view = ViewState {
            tab: StateTab::Unresolved,
            query: "words".into(),
            ..ViewState::default()
        };
        let before = (state.view.clone(), state.cursor.clone(), state.open.clone());

        // A second group was being read again after a decision when the table left; the others
        // were in line.
        let again = out[1].node.clone();
        state.apply_page(&data().sites_page(&again, None, 500).expect("a page"));
        let held = state.loaded.get_mut(&again).expect("read");
        held.begin_refresh();
        assert!(state.feed.pending() > 0);
        state.resume();
        assert_eq!(
            before,
            (state.view.clone(), state.cursor.clone(), state.open.clone())
        );
        assert_eq!(state.feed.pending(), 0);
        assert_eq!(
            state.loaded[&read].rows[0].site_key, row.site_key,
            "the rows stay on screen"
        );

        // Every group but the one that was in is asked for once.
        let mut asked: Vec<String> = Vec::new();
        loop {
            let next = first_pages_to_read(&index, &mut state);
            if next.is_empty() {
                break;
            }
            for request in next {
                state.feed.finished(&request.node);
                let page = data().sites_page(&request.node, None, 500).expect("a page");
                state.apply_page_for(&page, request.epoch);
                asked.push(request.node);
            }
        }
        let groups: usize = index
            .roots()
            .map(|r| index.subgroups_under(&r.id).len())
            .sum();
        assert_eq!(asked.len(), groups - 1);
        assert!(asked.contains(&again) && !asked.contains(&read));
        assert!(!state.rereading());
    }

    #[test]
    fn another_run_keeps_the_view_and_the_order_and_none_of_the_rows() {
        let mut state = TreeState {
            order: ReviewOrder::CriticalFirst,
            ..TreeState::default()
        };
        state.view.query = "words".into();
        state.ticked.insert("a row".into());
        state.open.insert("cat:x".into());
        let next = state.for_another_run();
        assert_eq!(next.view, state.view);
        assert_eq!(next.order, state.order);
        assert!(next.ticked.is_empty() && next.open.is_empty() && next.loaded.is_empty());
    }
}
