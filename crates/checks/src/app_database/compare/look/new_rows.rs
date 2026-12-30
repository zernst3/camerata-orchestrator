//! What a new row of a table can't do without.

use std::collections::BTreeSet;

use camerata_api_types::app_database::{LiveName, Name, Place, Table};

use super::{reasons, Database, Kind, Look, Of};

/// A column that a new row can't do without.
pub(in crate::app_database::compare) struct Needed<'a> {
    pub(in crate::app_database::compare) name: &'a str,
    pub(in crate::app_database::compare) at: (&'a str, &'a Place),
    /// Why it may be left out after all.
    pub(in crate::app_database::compare) open: Option<String>,
}

impl<'a> Look<'a> {
    /// The columns that a new row of the table needs and that are not `given`.
    pub(in crate::app_database::compare) fn needed(
        &self,
        database: Database<'_>,
        table: &Name,
        given: &BTreeSet<String>,
    ) -> Vec<Needed<'a>> {
        let of = |(repo, schema): Of<'a>| schema.tables.iter().map(move |t| (repo, t));
        let is_it = |(_, t): &(&str, &Table)| t.made && t.name == *table;
        let tables: Vec<(&'a str, &'a Table)> =
            self.of(database).flat_map(of).filter(is_it).collect();
        let Some((repo, first)) = tables.first() else {
            return Vec::new();
        };
        let is_needed = |t: &Table, name: &str| {
            let mut columns = t.columns.iter();
            columns.any(|c| c.name == name && (c.required || c.may_be_required) && !c.default)
        };
        let names = first.columns.iter().filter(|c| !given.contains(&c.name));
        names
            .filter(|c| tables.iter().all(|(_, t)| is_needed(t, &c.name)))
            .map(|c| Needed {
                name: &c.name,
                at: (*repo, &c.place),
                open: tables
                    .iter()
                    .find_map(|(_, t)| t.not_whole.clone())
                    .map(|why| format!("a change to `{table}` may be missing here: {why}"))
                    .or_else(|| {
                        let mut own = tables.iter().flat_map(|(_, t)| &t.columns);
                        let is_open = own.any(|own| own.name == c.name && !own.required);
                        is_open.then(|| reasons::MAY_BE_REQUIRED.to_string())
                    })
                    .or_else(|| {
                        let filled = tables.iter().flat_map(|(_, t)| &t.columns);
                        let mut own = filled.filter(|f| f.name == c.name);
                        own.find_map(|f| f.may_be_filled.clone())
                    })
                    .or_else(|| {
                        self.has_another(database, |s| {
                            let mut same = s.tables.iter().filter(|t| t.made && t.name == *table);
                            same.any(|t| !is_needed(t, &c.name))
                        })
                    })
                    .or_else(|| {
                        self.hidden(
                            database,
                            (&table.schema, &c.name),
                            (Kind::Column, Some(&table.name)),
                        )
                    })
                    .or_else(|| self.may_be_gone(database, table, Some(&c.name)))
                    .or_else(|| self.is_filled(table, &c.name)),
            })
            .collect()
    }

    /// Why the live database may take a row without the column, by the types written from it.
    fn is_filled(&self, table: &Name, column: &str) -> Option<String> {
        let name = LiveName {
            of: table.clone(),
            part: Some(column.to_string()),
        };
        let has_table = self
            .types
            .values()
            .any(|t| t.iter().any(|n| n.of == *table));
        let is_there = self.types.values().any(|t| t.contains(&name));
        let is_filled = self.may_be_left_out.contains(&name) || (has_table && !is_there);
        is_filled.then(|| {
            "the types of the live database let a new row leave it out, and the files say that it \
             is needed"
                .to_string()
        })
    }
}
