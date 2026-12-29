//! The reported place itself. An answer clears it only when the value that is used there comes the
//! way the answer followed: a function beside the job, or one that reads the same table, has
//! callers of its own.

use super::answers::{Answer, By, Hop};
use super::columns::names_table;
use super::judge::{Judge, Row};
use super::made::As;
use super::origin::{follow, Ends, Open};
use super::suppliers::last_name;
use crate::two_ends::own_words;

impl Judge<'_> {
    /// Why the value at the reported line does not come the way the answer followed.
    pub(super) fn another_way(&self, answer: &Answer, row: &Row) -> Option<String> {
        let source = self.source(&row.path)?;
        let hops = &answer.reached_by;
        let functions = hops.iter().filter(|hop| hop.kind == By::Function);
        let ends = Ends {
            functions: functions.map(|hop| last_name(&hop.name)).collect(),
            through_calls: true,
            ..Ends::default()
        };
        let used = source.used_at(row.line);
        let found = follow(&source, &used, As::Use, &ends);
        let is_here = |hop: &Hop| {
            let regions = self.suppliers.regions(&row.path, hop).into_iter();
            let mut regions = regions.map(|(from, to)| from..=to);
            regions.any(|lines| lines.contains(&row.line))
        };
        // The code that answers the name gets the value handed.
        if hops.iter().any(is_here) {
            return None;
        }
        let at = format!("{} line {}", own_words(&row.path), row.line);
        if let Some(open) = found.open.first() {
            return Some(match &open.handed_to {
                Some(Some(name)) => format!(
                    "the value at {at} is only what `{0}` is handed, and `reached_by` does not have \
                     `{0}`; follow its callers, or give this place an entry of its own",
                    own_words(&crate::name_links::cut(name, 100))
                ),
                _ => format!(
                    "the value at {at} does not come through a name in `reached_by` ({}); give \
                     this place an entry of its own",
                    open.why
                ),
            });
        }
        let mut tables = hops.iter().filter(|hop| hop.kind == By::Table).peekable();
        let is_read = |hop: &Hop| {
            let mut lookups = found.lookups.iter();
            lookups.any(|lookup| names_table(&source.code[lookup.clone()], &hop.name))
        };
        let is_another =
            !found.lookups.is_empty() && tables.peek().is_some() && !tables.any(is_read);
        is_another.then(|| {
            format!(
                "the value at {at} is read from another table than the one in `reached_by`; give \
                 this place an entry of its own"
            )
        })
    }

    /// The first value of the reported line that comes in from outside its function. Then it
    /// matters who hands it in, whatever a function does with it.
    pub(super) fn comes_in(&self, row: &Row) -> Option<Open> {
        let source = self.source(&row.path)?;
        let used = source.used_at(row.line);
        let found = follow(&source, &used, As::Use, &Ends::default());
        found.open.into_iter().next()
    }
}
