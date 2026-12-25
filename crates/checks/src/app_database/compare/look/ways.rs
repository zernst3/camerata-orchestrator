//! The way from one table to another: the keys and the tables between.

use std::collections::BTreeSet;

use camerata_api_types::app_database::{ForeignKey, Name, Table};

use super::{Database, Look};
use crate::app_database::compare::reasons;

impl Look<'_> {
    /// Why nothing in the files shows how a query comes from `from` to `to`, where `through` is what
    /// it says of the way. `is_key`: the query names the table by a key, so that is the way.
    pub(in crate::app_database::compare) fn no_way(
        &self,
        database: Database<'_>,
        (from, to): (&Name, &Name),
        through: Option<&str>,
        is_key: bool,
    ) -> Option<String> {
        let schemas = || self.of(database).map(|(_, schema)| schema);
        let is_view = |name: &Name| schemas().any(|s| s.views.iter().any(|v| v.name == *name));
        if is_view(from) || is_view(to) {
            return Some(
                "one of the two is a view, and what a view is joined by is not read".into(),
            );
        }
        let tables = || schemas().flat_map(|s| &s.tables);
        let own = tables()
            .filter(|t| t.name == *from)
            .flat_map(|t| &t.foreign_keys);
        let there = own.filter(|k| k.to == *to);
        let others = tables()
            .filter(|t| t.name == *to)
            .flat_map(|t| &t.foreign_keys);
        let back = others.filter(|k| k.to == *from);
        let direct: Vec<&ForeignKey> = there.chain(back).collect();
        let leads = |t: &&Table, name: &Name| t.foreign_keys.iter().any(|k| k.to == *name);
        let between = || tables().filter(|t| leads(t, from) && leads(t, to));
        let Some(through) = through else {
            let ways: BTreeSet<&[String]> = direct.iter().map(|k| k.columns.as_slice()).collect();
            return match ways.len() {
                _ if is_key => None,
                0 if between().next().is_none() => Some(format!(
                    "no key between `{from}` and `{to}` was found in the files"
                )),
                0 | 1 => None,
                _ => Some(reasons::TWO_WAYS.to_string()),
            };
        };
        let is_it = |k: &&ForeignKey| {
            k.name.as_deref() == Some(through)
                || matches!(k.columns.as_slice(), [only] if only == through)
        };
        let is_known = direct.iter().any(is_it)
            || between().any(|t| t.name.name == through || t.foreign_keys.iter().any(|k| is_it(&k)))
            // A table that has a key to itself is told by its own name.
            || (from == to && from.name == through);
        (!is_known).then(|| {
            format!(
                "the query goes there through `{through}`, and no key, key column or table between \
                 `{from}` and `{to}` with this name was found in the files"
            )
        })
    }
}
