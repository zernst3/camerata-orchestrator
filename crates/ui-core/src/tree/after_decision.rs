//! What a decision leaves behind in the table (review of PR 1683): a row that a decision takes
//! out of the view is never decided again by a key pressed for the next one, and a row whose
//! decision is still being saved takes no second one.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use camerata_api_types::decisions::Decision;
use camerata_api_types::review_view::DecisionView;

use super::state::{Load, TreeRef, TreeState};
use super::views::visible_in;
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

    /// The decision is on the row, but the hold and the marks that keep it under the Held filter or
    /// a chip are the server's to change. Under a state tab, or with nothing narrowed, the decision
    /// alone says whether the row stays.
    fn cursor_row_settling(&self) -> bool {
        self.view.follows_the_server()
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

    /// Whether `waiting` says something else of a held row than the row does.
    pub fn would_show_waiting(&self, waiting: &HashMap<String, Option<DecisionView>>) -> bool {
        self.waiting.len() != waiting.len()
            || self.waiting.iter().any(|k| !waiting.contains_key(k))
            || (!waiting.is_empty()
                && self
                    .loaded
                    .values()
                    .flat_map(|l| l.rows.iter())
                    .any(|r| waiting.get(&r.site_key).is_some_and(|d| *d != r.decision)))
    }

    /// The decisions the server has not taken yet: each is on its row, and the row says that it is
    /// not stored.
    ///
    /// The answer is whether a row waits no longer. It was stored, taken back, or gave way to a
    /// newer decision, and the tree cannot say so: for the server nothing may have changed. Its
    /// group is marked to be read again ([`super::table::first_pages_to_read`]); until then a row
    /// that `decided` does not name shows no decision.
    pub fn show_waiting(
        &mut self,
        waiting: &HashMap<String, Option<DecisionView>>,
        decided: impl Fn(&str) -> bool,
    ) -> bool {
        let mut left = std::mem::take(&mut self.waiting);
        left.retain(|key| !waiting.contains_key(key));
        self.waiting = waiting.keys().cloned().collect();
        if !left.is_empty() {
            for held in self.loaded.values_mut() {
                let mut any = false;
                for row in held.rows.iter_mut().filter(|r| left.contains(&r.site_key)) {
                    any = true;
                    if row.decision.is_some() && !decided(&row.site_key) {
                        Arc::make_mut(row).decision = None;
                    }
                }
                if any {
                    // A read that is out may be from before the decision was stored.
                    held.overtaken |= held.load == Load::Loading;
                    held.stale = true;
                }
            }
        }
        for held in self.loaded.values_mut() {
            for row in &mut held.rows {
                if let Some(d) = waiting.get(&row.site_key).filter(|d| **d != row.decision) {
                    Arc::make_mut(row).decision.clone_from(d);
                }
            }
        }
        self.untick_hidden();
        !left.is_empty()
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

/// What the table has sent and has no answer to yet: the rows, each with the state sent, and the
/// groups.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Saving(BTreeMap<String, TriageState>, BTreeSet<String>);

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

    /// Send the group `node` a decision or a text. `false` when its last one is still on its way:
    /// Enter pressed twice on a slow server would write two records, and one Undo takes back one.
    pub fn begin_once(&mut self, node: &str) -> bool {
        self.1.insert(node.to_string())
    }

    /// The server answered, with a record or a refusal.
    pub fn done(&mut self, key: &str) {
        self.0.remove(key);
        self.1.remove(key);
    }
}

#[cfg(test)]
mod tests;
