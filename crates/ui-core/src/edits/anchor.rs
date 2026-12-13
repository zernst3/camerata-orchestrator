//! What left the detail since it opened on a site (#799).
//!
//! Some lines of the detail go away on the reload that follows the reviewer's own write: the held
//! line after a decision, a stale edit's line after its Reapply or Discard, the stale decision's
//! words and buttons after a decision or Reapply, a chip of the head. When one went, everything
//! under it moved up under the pointer, and a quick second press landed on another control (the
//! same class as #779). The pane keeps each such line's room, drawn invisible and inert, until it
//! moves to another site. This module says which lines left; the view draws their room.

use camerata_api_types::edits::EditField;
use camerata_api_types::review_view::SiteRow;

use super::{decision_line, field_state, head_chips, held_line, stale_edit_line, DetailContext};
use crate::tree::Chip;

/// The lines of one site that can leave on a reload, as they were drawn.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Leaving {
    /// The held line's words.
    pub held: Option<String>,
    /// Each stale edit's line, by field.
    pub stale_edits: Vec<(EditField, String)>,
    /// The decision line's words while it offered Reapply and Discard (a stale decision).
    pub stale_decision: Option<String>,
    /// The head's chips.
    pub chips: Vec<Chip>,
}

impl Leaving {
    /// The stale edit line `field` had, if it left.
    pub fn stale_edit(&self, field: EditField) -> Option<String> {
        self.stale_edits
            .iter()
            .find(|(f, _)| *f == field)
            .map(|(_, t)| t.clone())
    }

    /// What `row` draws now.
    pub fn of(row: &SiteRow, ctx: &DetailContext) -> Self {
        let line = decision_line(row, ctx);
        Self {
            held: held_line(row),
            stale_edits: EditField::ALL
                .iter()
                .filter_map(|f| {
                    let state = field_state(row, *f, ctx);
                    state.stale.map(|e| (*f, stale_edit_line(&e)))
                })
                .collect(),
            stale_decision: (!line.actions.is_empty()).then_some(line.text),
            chips: head_chips(row),
        }
    }
}

/// The memory of one pane: the site it shows and every leaving line it has drawn for it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PaneMemory {
    key: String,
    seen: Leaving,
}

impl PaneMemory {
    /// Note what `row` draws now and answer what the pane drew for this same site before and no
    /// longer does: the lines whose room it keeps. Another site starts the memory again.
    pub fn observe(&mut self, row: &SiteRow, ctx: &DetailContext) -> Leaving {
        let now = Leaving::of(row, ctx);
        if self.key != row.site_key {
            self.key = row.site_key.clone();
            self.seen = now;
            return Leaving::default();
        }
        let gone = Leaving {
            held: match (&self.seen.held, &now.held) {
                (Some(was), None) => Some(was.clone()),
                _ => None,
            },
            stale_edits: self
                .seen
                .stale_edits
                .iter()
                .filter(|(f, _)| !now.stale_edits.iter().any(|(g, _)| g == f))
                .map(|(f, t)| (*f, t.clone()))
                .collect(),
            stale_decision: match (&self.seen.stale_decision, &now.stale_decision) {
                (Some(was), None) => Some(was.clone()),
                _ => None,
            },
            chips: self
                .seen
                .chips
                .iter()
                .filter(|c| !now.chips.contains(c))
                .cloned()
                .collect(),
        };
        // Keep what was seen, and add what is new, so a line that comes back and goes again
        // still has its room.
        if now.held.is_some() {
            self.seen.held = now.held.clone();
        }
        for (f, t) in &now.stale_edits {
            self.seen.stale_edits.retain(|(g, _)| g != f);
            self.seen.stale_edits.push((*f, t.clone()));
        }
        if now.stale_decision.is_some() {
            self.seen.stale_decision = now.stale_decision.clone();
        }
        for c in &now.chips {
            if !self.seen.chips.contains(c) {
                self.seen.chips.push(c.clone());
            }
        }
        gone
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::review_fixtures::dataset_base;

    /// A row of the base data set that draws all three leaving lines at once: held, a stale edit
    /// and a stale decision. The data set has each on some row; this one gets all three.
    fn row_with_every_leaving_line() -> SiteRow {
        let data = dataset_base();
        let mut row = data
            .rows
            .iter()
            .find(|r| r.held.is_some())
            .cloned()
            .expect("a held row");
        let stale_decision = data
            .rows
            .iter()
            .find_map(|r| r.stale_decision.clone())
            .expect("a row with a stale decision");
        let stale_edit = data
            .rows
            .iter()
            .flat_map(|r| r.edits.iter())
            .find(|e| e.stale)
            .cloned()
            .expect("a stale edit");
        row.decision = None;
        row.stale_decision = Some(stale_decision);
        row.edits = vec![stale_edit];
        row
    }

    #[test]
    fn a_pane_that_just_opened_on_a_site_keeps_no_room() {
        let ctx = DetailContext::default();
        let row = row_with_every_leaving_line();
        let mut memory = PaneMemory::default();
        assert_eq!(memory.observe(&row, &ctx), Leaving::default());
        // The same read again: nothing left.
        assert_eq!(memory.observe(&row, &ctx), Leaving::default());
    }

    #[test]
    fn the_lines_that_left_on_a_reload_keep_their_room_until_another_site() {
        let ctx = DetailContext::default();
        let row = row_with_every_leaving_line();
        let drawn = Leaving::of(&row, &ctx);
        assert!(drawn.held.is_some(), "{drawn:?}");
        assert_eq!(drawn.stale_edits.len(), 1, "{drawn:?}");
        assert!(drawn.stale_decision.is_some(), "{drawn:?}");
        let field = drawn.stale_edits[0].0;

        let mut memory = PaneMemory::default();
        memory.observe(&row, &ctx);

        // The reload after a decision: held, stale edit and stale decision are gone.
        let mut after = row.clone();
        after.held = None;
        after.edits.clear();
        after.stale_decision = None;
        let gone = memory.observe(&after, &ctx);
        assert_eq!(gone.held, drawn.held);
        assert_eq!(gone.stale_edit(field), drawn.stale_edit(field));
        assert_eq!(gone.stale_decision, drawn.stale_decision);
        // Every chip that was drawn and is not drawn now keeps its room.
        let now = head_chips(&after);
        for chip in &drawn.chips {
            assert_eq!(
                gone.chips.contains(chip),
                !now.contains(chip),
                "{chip:?}: {gone:?}"
            );
        }

        // The next read of the same site: the room is still kept.
        assert_eq!(memory.observe(&after, &ctx), gone);

        // A line that comes back is drawn, so it keeps no room of its own.
        let mut back = after.clone();
        back.held = row.held;
        assert_eq!(memory.observe(&back, &ctx).held, None);

        // Another site starts again.
        let mut other = after.clone();
        other.site_key = format!("{}-other", other.site_key);
        assert_eq!(memory.observe(&other, &ctx), Leaving::default());
    }
}
