//! The columns by which a query tells that a new row is there already.

use std::collections::BTreeSet;

use camerata_api_types::app_database::Name;

use super::look::Seen;
use super::Pass;

/// The database refuses such a query, but a rule may also stand where no reader looks.
const NO_RULE: &str =
    "it needs a unique rule on exactly these columns, and the files that make the table show none";

impl Pass<'_> {
    pub(super) fn conflict(&mut self, seen: &Seen<'_>, table: &Name, columns: &[String]) {
        let Seen::Found { tables, open: None } = seen else {
            return;
        };
        let asked: BTreeSet<&str> = columns.iter().map(String::as_str).collect();
        let all_are_there = |table: &camerata_api_types::app_database::Table| {
            let has = |name: &&str| table.columns.iter().any(|c| c.name == **name);
            asked.iter().all(has)
        };
        // A column that is missing is said by itself.
        let mut own = tables.iter().map(|(_, t)| *t).filter(|t| all_are_there(t));
        let is_it =
            |rule: &Vec<String>| rule.iter().map(String::as_str).collect::<BTreeSet<_>>() == asked;
        let mut is_known = false;
        let has_rule = own.any(|table| {
            is_known = true;
            table.unique.iter().any(is_it)
        });
        if is_known && !has_rule {
            self.leave_open(Some(format!("{table}({})", columns.join(", "))), NO_RULE);
        }
    }
}
