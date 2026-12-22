//! What a decision leaves behind in the table (review of PR 1683): a row that a decision takes
//! out of the view is never decided again by a key pressed for the next one, and a row whose
//! decision is still being saved takes no second one.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use camerata_api_types::decisions::Decision;
use camerata_api_types::review_view::DecisionView;

use super::state::{TreeRef, TreeState};
use super::views::{visible_in, StateTab};
use crate::triage::TriageState;

/// What a decision key says when the row under the cursor has left the table.
pub const ROW_LEFT: &str =
    "That row has left this tab. Press Down for the next one, or click a row.";

/// What it says when the row's decision is saved and the row has not been read again yet.
pub const ROW_SAVED: &str =
    "That row's decision is saved and the row is being read again. Press Down for the next one.";

/// The decision as the row shows it until the page that carries the server's own view lands.
fn view_of(d: &Decision) -> DecisionView {
    DecisionView {
        id: d.id.clone(),
        state: d.state.clone(),
        reason: d.reason.clone(),
        scope: d.scope.clone(),
        inherited_from: d.inherited_from.clone(),
        decided_by: d.decided_by.clone(),
        decided_at: d.decided_at.clone(),
        needed_me: d.needed_me,
        confirmed_by_client: d.confirmed_by_client.clone(),
        replaces: None,
    }
}

impl TreeState {
    /// Whether the cursor is on a row the view no longer shows, or may stop showing as soon as
    /// the row is read again. The row stays in the side pane; no key decides it.
    pub fn cursor_row_left(&self) -> bool {
        self.cursor_row_hidden() || self.cursor_row_settling()
    }

    fn cursor_row_hidden(&self) -> bool {
        match &self.cursor {
            Some(TreeRef::Site { node, key }) => self
                .site(node, key)
                .is_some_and(|r| !visible_in(&self.view, r)),
            _ => false,
        }
    }

    /// The decision is on the row, but the hold and the marks that keep it under the Held tab or a
    /// chip are the server's to change. Under a state tab, or with nothing narrowed, the decision
    /// alone says whether the row stays.
    fn cursor_row_settling(&self) -> bool {
        (self.view.tab == StateTab::Held || !self.view.chips.is_empty())
            && matches!(&self.cursor, Some(TreeRef::Site { key, .. }) if self.settling.contains(key))
    }

    /// What to tell the reviewer when a key decides nothing because the row has left.
    pub fn why_no_key(&self) -> &'static str {
        if self.cursor_row_hidden() {
            ROW_LEFT
        } else {
            ROW_SAVED
        }
    }

    /// A page brought `rows`, or the read of their group failed: they are what they are now.
    pub(super) fn settled<'a>(&mut self, rows: impl IntoIterator<Item = &'a String>) {
        for key in rows {
            self.settling.remove(key);
        }
    }

    /// The rows of `node` that are waiting to be read again.
    pub(super) fn settle_group(&mut self, node: &str) {
        if self.settling.is_empty() {
            return;
        }
        let keys: Vec<String> = self
            .loaded
            .get(node)
            .into_iter()
            .flat_map(|l| l.rows.iter())
            .map(|r| r.site_key.clone())
            .collect();
        self.settled(&keys);
    }

    /// The server saved `decision` on the row `key`: the row says so at once, and leaves the view
    /// if it no longer belongs there. The pages read next bring everything else that changed.
    pub fn row_decided(&mut self, key: &str, decision: &Decision) {
        for held in self.loaded.values_mut() {
            for row in held.rows.iter_mut().filter(|r| r.site_key == key) {
                Arc::make_mut(row).decision = Some(view_of(decision));
            }
        }
        self.settling.insert(key.to_string());
        self.untick_hidden();
    }

    /// A tick on a row the view hides would go into the next batch unseen: untick it.
    pub(super) fn untick_hidden(&mut self) {
        if self.ticked.is_empty() {
            return;
        }
        let hidden: BTreeSet<String> = self
            .loaded
            .values()
            .flat_map(|l| l.rows.iter())
            .filter(|r| self.ticked.contains(&r.site_key) && !visible_in(&self.view, r))
            .map(|r| r.site_key.clone())
            .collect();
        self.ticked.retain(|k| !hidden.contains(k));
    }
}

/// The rows whose decision has been sent and not answered yet, with the state sent.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Saving(BTreeMap<String, TriageState>);

impl Saving {
    /// Send `state` for the row `key`. `Err` when the row's last decision is still on its way:
    /// with the sentence to show, or `None` when it is the same decision again (a double press).
    pub fn begin(&mut self, key: &str, state: TriageState) -> Result<(), Option<String>> {
        match self.0.get(key) {
            None => {
                self.0.insert(key.to_string(), state);
                Ok(())
            }
            Some(sent) if *sent == state => Err(None),
            Some(sent) => Err(Some(format!(
                "This row is still being saved as {}. Nothing else was saved on it.",
                sent.label()
            ))),
        }
    }

    /// The server answered, with a record or a refusal.
    pub fn done(&mut self, key: &str) {
        self.0.remove(key);
    }
}

#[cfg(test)]
mod tests;
