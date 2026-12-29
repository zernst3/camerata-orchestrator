//! What a decision leaves behind in the table (review of PR 1683): a row that a decision takes
//! out of the view is never decided again by a key pressed for the next one, and a row whose
//! decision is still being saved takes no second one.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use camerata_api_types::decisions::{Decision, DecisionState};
use camerata_api_types::review_view::{DecisionView, SiteRow};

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
                let row = Arc::make_mut(row);
                row.decision = Some(view_of(decision));
                row.stopped_decision = None;
            }
        }
        self.settling.insert(key.to_string());
        self.untick_hidden();
    }

    /// Whether `waits` says something else of a held row than the row does.
    pub fn would_show_waiting(&self, waits: &Waits) -> bool {
        self.waiting.len() != waits.rows.len()
            || self.waiting.iter().any(|(k, refused)| {
                !waits.rows.contains_key(k) || waits.refused.get(k) != refused.as_ref()
            })
            || (!waits.rows.is_empty()
                && self.loaded.values().flat_map(|l| l.rows.iter()).any(|r| {
                    waits
                        .rows
                        .get(&r.site_key)
                        .is_some_and(|d| *d != r.decision)
                }))
    }

    /// The decisions the server has not taken yet: each is on its row, and the row says that it is
    /// not stored.
    ///
    /// The answer is whether a row waits no longer. It was stored, taken back, or gave way to a
    /// newer decision, and the tree cannot say so: for the server nothing may have changed. Its
    /// group is marked to be read again ([`super::table::first_pages_to_read`]); until then a row
    /// that `decided` does not name shows no decision.
    pub fn show_waiting(&mut self, waits: &Waits, decided: impl Fn(&str) -> bool) -> bool {
        let mut left = std::mem::take(&mut self.waiting);
        left.retain(|key, _| !waits.rows.contains_key(key));
        self.waiting = waits
            .rows
            .keys()
            .map(|k| (k.clone(), waits.refused.get(k).cloned()))
            .collect();
        if !left.is_empty() {
            for held in self.loaded.values_mut() {
                let mut any = false;
                let rows = held.rows.iter_mut();
                for row in rows.filter(|r| left.contains_key(&r.site_key)) {
                    any = true;
                    if row.decision.is_some() && !decided(&row.site_key) {
                        put_waiting(Arc::make_mut(row), &None);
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
                let Some(d) = waits.rows.get(&row.site_key) else {
                    continue;
                };
                if *d != row.decision {
                    put_waiting(Arc::make_mut(row), d);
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

/// The decisions that wait for the server.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Waits {
    /// The decision to show on each row; `None` for a row that was taken back.
    pub rows: HashMap<String, Option<DecisionView>>,
    /// The ones the server refused, with its reason: they are not sent again by themselves.
    pub refused: HashMap<String, String>,
}

/// Put the waiting decision `d` on `row`. When the reviewer decided it on the row itself, a group
/// decision must know that also while the server does not. A row points to the one it was merged into
/// only while the merge is what stands on it.
pub fn put_waiting(row: &mut SiteRow, d: &Option<DecisionView>) {
    let into = d.as_ref().and_then(|d| match &d.state {
        DecisionState::MergedInto(key) => Some(key),
        _ => None,
    });
    row.merged_into = row.merged_into.take().filter(|m| Some(&m.key) == into);
    row.decision.clone_from(d);
    if d.is_some() {
        row.stopped_decision = None;
    }
    if d.as_ref().is_some_and(|d| d.inherited_from.is_none()) {
        row.decided_alone = true;
        row.severity_set_on = None;
    }
}

/// What was sent for a group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GroupSent {
    /// A decision and its reason.
    Decision(TriageState, String),
    /// A text of the group: its summary, or why it matters.
    Text(String),
    /// One severity for its rows, and the reason.
    Severity(String, String),
    /// Its decision is taken back.
    TakenBack,
}

impl GroupSent {
    fn still(&self) -> String {
        let what = match self {
            Self::Decision(state, _) => {
                format!("This group is still being saved as {}.", state.label())
            }
            Self::Text(_) => "A text of this group is still being saved.".to_string(),
            Self::Severity(..) => "The severity of this group is still being saved.".to_string(),
            Self::TakenBack => "The group decision is still being taken back.".to_string(),
        };
        format!("{what} Nothing else was saved on it.")
    }
}

/// What the table has sent and has no answer to yet: the rows, each with the state sent, and the
/// groups.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Saving(BTreeMap<String, TriageState>, BTreeMap<String, GroupSent>);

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

    /// Send `what` for the group `node`. `Err` while its last write is on its way, with the
    /// sentence to show, or `None` when it is the same again: Enter pressed twice on a slow server
    /// would write two records, and one Undo takes back one.
    pub fn begin_group(&mut self, node: &str, what: GroupSent) -> Result<(), Option<String>> {
        match self.1.get(node) {
            None => {
                self.1.insert(node.to_string(), what);
                Ok(())
            }
            Some(sent) if *sent == what => Err(None),
            Some(sent) => Err(Some(sent.still())),
        }
    }

    /// The server answered, with a record or a refusal.
    pub fn done(&mut self, key: &str) {
        self.0.remove(key);
        self.1.remove(key);
    }
}

#[cfg(test)]
mod tests;
