//! Signs that the files are behind the database: SQL in them names a column that no file makes.
//!
//! An index on `orders (colour)` runs only where the column is. When no file makes it, somebody made
//! it by hand, and what else is missing on that table may be there too.

use std::collections::{BTreeMap, BTreeSet};

use camerata_api_types::app_database::{Asks, LiveName, Name, RepoDatabase, Shown};

use super::sql_files::counted;
use super::sql_files::dialect::without_comments;
use super::sql_files::tokens::{tokens, Token};

/// The columns that queries ask for, that no schema of the repository makes and that a statement of
/// its SQL files names beside the table.
pub(super) fn named_in_sql(files: &[(String, String)], found: &RepoDatabase) -> Vec<LiveName> {
    let asked = asked(found);
    if asked.is_empty() {
        return Vec::new();
    }
    let mut named = BTreeSet::new();
    for (_, text) in counted(files) {
        let lower = text.to_lowercase();
        let near = asked.iter().filter(|(name, tables)| {
            lower.contains(&name.to_lowercase())
                && tables
                    .iter()
                    .any(|t| lower.contains(&t.name.to_lowercase()))
        });
        let near: Vec<(&&str, &BTreeSet<&Name>)> = near.collect();
        if near.is_empty() {
            continue;
        }
        // The body of a function counts too, so what quotes it is taken away.
        let bare = without_comments(text).replace('$', " ");
        for statement in bare.split(';') {
            let names = names_of(statement);
            for (name, tables) in &near {
                let all = tables.iter().filter(|table| names.contains(&table.name));
                if names.contains(**name) {
                    named.extend(all.map(|table| ((*table).clone(), name.to_string())));
                }
            }
        }
    }
    let named = named.into_iter();
    let one = |(of, name)| LiveName {
        of,
        part: Some(name),
    };
    named.map(one).collect()
}

/// The columns that no schema makes, with the tables they are asked of.
fn asked(found: &RepoDatabase) -> BTreeMap<&str, BTreeSet<&Name>> {
    let mut all: BTreeMap<&str, BTreeSet<&Name>> = BTreeMap::new();
    // A view has the columns of its own text, and nobody adds one by hand.
    let made = found.schemas.iter().flat_map(|schema| &schema.tables);
    let made: BTreeSet<&Name> = made.map(|table| &table.name).collect();
    let views = found.schemas.iter().flat_map(|schema| &schema.views);
    let views: BTreeSet<&Name> = views.map(|view| &view.name).collect();
    for query in &found.queries {
        if let Asks::Table {
            table: Shown::Shown(table),
            reads,
            writes,
            ..
        } = &query.asks
        {
            for name in reads.names.iter().chain(&writes.names) {
                all.entry(name).or_default().insert(table);
            }
        }
        for one in &query.one_of {
            all.entry(&one.name).or_default().extend(&one.tables);
        }
    }
    for schema in &found.schemas {
        for table in &schema.tables {
            for column in &table.columns {
                if let Some(tables) = all.get_mut(column.name.as_str()) {
                    tables.remove(&table.name);
                }
            }
        }
        for gone in &schema.removed {
            if let Some(tables) = gone.column.as_deref().and_then(|name| all.get_mut(name)) {
                tables.remove(&gone.of);
            }
        }
    }
    all.retain(|_, tables| {
        tables.retain(|table| made.contains(table) && !views.contains(table));
        !tables.is_empty()
    });
    all
}

/// The names in a statement, without those that it gives itself: `total as sum`.
fn names_of(statement: &str) -> BTreeSet<String> {
    let all = tokens(statement);
    let mut found = BTreeSet::new();
    let mut is_given = false;
    for one in all {
        match one.token {
            Token::Word(word) | Token::Quoted(word) => {
                let is_as = word == "as";
                if !is_given {
                    found.insert(word);
                }
                is_given = is_as;
            }
            _ => is_given = false,
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_statement_gives_the_names_that_it_asks_for() {
        let names = names_of("create index a on \"Orders\" (colour, 'x'); -- b");
        assert!(names.contains("Orders") && names.contains("colour") && !names.contains("x"));
        assert!(!names_of("select total as colour from orders").contains("colour"));
    }
}
