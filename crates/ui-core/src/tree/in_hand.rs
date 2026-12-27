//! What the reviewer has in hand: the one row or group the table draws a mark on.
//!
//! The cursor alone cannot say it. A filter, another order, a page read again or a decision can
//! take the cursor's row or group off the table, and the cursor still names it. A key that asked
//! the cursor then opened the form of a group nobody saw, while another group looked marked
//! (tester, 26 December). So the mark on the table, the side pane, every key and the palette ask
//! [`TreeState::in_hand`], and nothing else does the judging: what is not drawn is not in hand.

use super::order::ReviewOrder;
use super::state::{Load, SitesRequest, TreeIndex, TreeRef, TreeState};
use super::views::{visible_in, ViewState};

impl TreeState {
    /// The row or group the table marks, and so the one a key or a button of the pane acts on.
    /// `None` when the cursor is on nothing the table draws now.
    pub fn in_hand(&self, index: &TreeIndex) -> Option<&TreeRef> {
        self.cursor.as_ref().filter(|c| self.draws(index, c))
    }

    /// The id of the group in hand, when it is one.
    pub fn group_in_hand(&self, index: &TreeIndex) -> Option<String> {
        match self.in_hand(index) {
            Some(TreeRef::Node(id)) => Some(id.clone()),
            _ => None,
        }
    }

    /// The group and the key of the row in hand, when it is one.
    pub fn row_in_hand(&self, index: &TreeIndex) -> Option<(String, String)> {
        match self.in_hand(index) {
            Some(TreeRef::Site { node, key }) => Some((node.clone(), key.clone())),
            _ => None,
        }
    }

    /// Whether the table draws `stop` now: a row that is read, that the view shows and whose
    /// groups are open; a group with such a row under it, read, whose own parents are open. A list
    /// without groups draws every row the view shows and no group.
    pub fn draws(&self, index: &TreeIndex, stop: &TreeRef) -> bool {
        match stop {
            TreeRef::Site { node, key } => {
                self.site(node, key)
                    .is_some_and(|r| visible_in(&self.view, r))
                    && (!self.order.grouped()
                        || index.path_to(node).iter().all(|n| self.is_open(n)))
            }
            TreeRef::Node(id) => {
                self.order.grouped()
                    && index.node(id).is_some()
                    && self.parents_open(index, id)
                    && index
                        .subgroups_under(id)
                        .iter()
                        .any(|sub| self.shows_a_row_of(sub))
            }
        }
    }

    /// Whether an arrow or Enter may start from `stop`: it is drawn, or it is a group whose rows
    /// are not read yet, which is drawn as soon as they are.
    pub(super) fn can_stand_on(&self, index: &TreeIndex, stop: &TreeRef) -> bool {
        self.draws(index, stop)
            || matches!(stop, TreeRef::Node(id) if self.order.grouped()
                && index.node(id).is_some()
                && self.parents_open(index, id)
                && index.subgroups_under(id).iter().any(|sub| self.is_unread(sub)))
    }

    fn parents_open(&self, index: &TreeIndex, id: &str) -> bool {
        let path = index.path_to(id);
        path.iter().filter(|n| *n != id).all(|n| self.is_open(n))
    }

    /// A row of the sub-group is on the table when its groups are open.
    pub(super) fn shows_a_row_of(&self, sub: &str) -> bool {
        self.loaded
            .get(sub)
            .is_some_and(|l| l.rows.iter().any(|r| visible_in(&self.view, r)))
    }

    /// The sub-group has never been read, so nobody knows whether the table will have it.
    pub(super) fn is_unread(&self, sub: &str) -> bool {
        self.loaded.get(sub).is_none_or(|l| {
            l.rows.is_empty() && !l.first_page_in && !matches!(l.load, Load::Failed(_))
        })
    }

    /// Another view is on: a cursor it does not draw is on nothing. The list begins again, so
    /// there is no place in it to go on from. A group whose rows are still being read keeps it.
    pub fn drop_undrawn(&mut self, index: &TreeIndex) {
        let stands = |c: &TreeRef| self.can_stand_on(index, c);
        if !self.cursor.as_ref().is_none_or(stands) {
            self.cursor = None;
        }
    }

    /// A door to the group `id`: the table goes to an order that draws groups, the filters that
    /// leave none of its rows go, its groups open, and it is in hand.
    pub fn go_to_group(&mut self, index: &TreeIndex, id: &str) -> Vec<SitesRequest> {
        // The Engine Check cards give the side pane back to the group.
        self.set_view(ViewState {
            engine_check: None,
            ..self.view.clone()
        });
        if !self.order.grouped() {
            self.set_order(index, ReviewOrder::CategoryFirst);
        }
        let subs = index.subgroups_under(id);
        let may_show = |sub: &String| self.shows_a_row_of(sub) || self.is_unread(sub);
        if !subs.iter().any(may_show) {
            self.set_view(self.view.cleared());
        }
        let requests = self.open_path(index, id);
        self.focus_node(id);
        requests
    }

    /// The rows changed under the cursor (a decision, a page read again). A row that went to
    /// another group is followed there. A row that left the view hands over to the next row the
    /// table has, or to the last one before it, and never to a group: what comes into hand by
    /// itself is one row. Returns the reads that opening its groups asks for.
    ///
    /// Nothing happens while the cursor is on something drawn, on nothing or on a group, and while
    /// its row is still being read again.
    pub fn follow_the_rows(&mut self, index: &TreeIndex) -> Vec<SitesRequest> {
        let Some(TreeRef::Site { node, key }) = self.cursor.clone() else {
            return Vec::new();
        };
        if self.in_hand(index).is_some() {
            return Vec::new();
        }
        let next = if self.site(&node, &key).is_none() {
            // Held nowhere: its new place may not be read yet, and the cursor waits for it.
            self.loaded
                .iter()
                .find(|(_, l)| {
                    l.rows
                        .iter()
                        .any(|r| r.site_key == key && visible_in(&self.view, r))
                })
                .map(|(sub, _)| TreeRef::Site {
                    node: sub.clone(),
                    key,
                })
        } else if self
            .site(&node, &key)
            .is_some_and(|r| visible_in(&self.view, r))
        {
            // Shown, in a group that is closed.
            Some(TreeRef::Site { node, key })
        } else {
            self.row_after_hidden(index)
        };
        let Some(TreeRef::Site { node, key }) = next else {
            return Vec::new();
        };
        let requests = if self.order.grouped() {
            self.open_path(index, &node)
        } else {
            Vec::new()
        };
        self.cursor = Some(TreeRef::Site { node, key });
        requests
    }

    /// The first row the view shows after the cursor's, which it hides, in the order of the table;
    /// the last one before it when there is none after. Rows of closed groups count.
    fn row_after_hidden(&self, index: &TreeIndex) -> Option<TreeRef> {
        let all = self.flat_stops(index, false);
        let was = all.iter().position(|s| Some(s) == self.cursor.as_ref())?;
        let shown = |s: &&TreeRef| {
            matches!(s, TreeRef::Site { node, key }
                if self.site(node, key).is_some_and(|r| visible_in(&self.view, r)))
        };
        all[was + 1..]
            .iter()
            .find(shown)
            .or_else(|| all[..was].iter().rev().find(shown))
            .cloned()
    }
}

#[cfg(test)]
mod tests;
