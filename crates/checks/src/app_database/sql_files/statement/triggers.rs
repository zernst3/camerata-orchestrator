//! What a statement says of a trigger: that it is made, which one is meant, and that it is switched.

use camerata_api_types::app_database::Name;

use super::super::tokens::Cursor;
use super::{step, Change, Part, Statement};

impl Statement<'_> {
    /// `create trigger fill before insert or update on orders for each row execute function f()`.
    pub(super) fn trigger(&self, mut at: Cursor<'_>) -> Option<Change> {
        let name = at.name()?;
        let is_before = at.take(&["before"]);
        let mut on_insert = false;
        while !at.take(&["on"]) {
            if at.is_done() {
                return None;
            }
            on_insert |= at.clone().take(&["insert"]);
            step(&mut at);
        }
        let table = at.qualified(self.schema)?;
        while !(at.take(&["execute"]) && at.take_one_of(&["function", "procedure"])) {
            if at.is_done() {
                return None;
            }
            step(&mut at);
        }
        Some(Change::MakeTrigger {
            name,
            table,
            function: at.qualified(self.schema)?,
            on_new_rows: is_before && on_insert,
        })
    }

    /// `trigger fill on orders`, after its first word.
    pub(super) fn trigger_of(&self, at: &mut Cursor<'_>) -> Option<(String, Name)> {
        at.take(&["if", "exists"]);
        let name = at.name()?;
        let is_on = at.take(&["on"]);
        is_on.then(|| at.qualified(self.schema))?.map(|t| (name, t))
    }
}

/// `disable trigger fill`, `enable always trigger all`.
pub(super) fn switched(mut at: Cursor<'_>) -> Option<Part> {
    let is_on = at.take(&["enable"]);
    if !is_on && !at.take(&["disable"]) {
        return None;
    }
    // This one runs for a copy of the database only.
    let runs = is_on && !at.take(&["replica"]);
    at.take(&["always"]);
    if !at.take(&["trigger"]) {
        return None;
    }
    let trigger = match at.take_one_of(&["all", "user"]) {
        true => None,
        false => Some(at.name()?),
    };
    Some(Part::Switched { trigger, runs })
}
