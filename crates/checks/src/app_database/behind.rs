//! Signs that the files are behind the database: SQL in them names a column that no file makes.
//!
//! An index on `orders (colour)` runs only where the column is. When no file makes it, somebody made
//! it by hand, and what else is missing on that table may be there too.

use std::collections::{BTreeMap, BTreeSet};

use camerata_api_types::app_database::{Asks, LiveName, Name, RepoDatabase, Shown};

use super::sql_files::counted;
use super::sql_files::dialect::without_comments;
use super::sql_files::tokens::{tokens, Spanned, Token};
use super::sql_in_code::asked_in;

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
            for (of, names) in columns_in(statement) {
                for (name, tables) in &near {
                    let all = tables.iter().filter(|table| table.name == of);
                    if names.contains(**name) {
                        named.extend(all.map(|table| ((*table).clone(), name.to_string())));
                    }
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

/// The tables of a statement, each with the names that stand where one of its columns stands: in the
/// list of an index, in the condition of a rule, in a query. A type, the name of a rule and a column
/// of another table are none.
fn columns_in(statement: &str) -> Vec<(String, BTreeSet<String>)> {
    let all = tokens(statement);
    let is = |at: usize, words: &[&str]| {
        let mut own = words.iter().enumerate();
        own.all(|(i, word)| all.get(at + i).is_some_and(|one| is_word(one, word)))
    };
    let begins = |at: usize| {
        ["select", "with", "insert", "update", "delete"]
            .iter()
            .any(|w| is(at, &[w]))
    };
    let text = |from: usize, to: usize| match (all.get(from), all.get(to)) {
        (Some(from), Some(to)) => statement.get(from.span.start..to.span.start).unwrap_or(""),
        (Some(from), None) => &statement[from.span.start..],
        _ => "",
    };
    let first = (0..all.len()).find(|at| !is(*at, &["create"]) && !is(*at, &["unique"]));
    let first = first.unwrap_or(0);
    let after = |word: &str| (0..all.len()).find(|at| is(*at, &[word])).map(|at| at + 1);
    if is(0, &["create"]) && is(first, &["index"]) {
        // `create index i on orders using gin (colour, lower(title)) where note is null`
        let Some(table) = after("on") else {
            return Vec::new();
        };
        let open = (table..all.len()).find(|at| all[*at].token == Token::Sign('('));
        let (Some(open), at) = (open, whole_name(&all, table)) else {
            return Vec::new();
        };
        let end = closes(&all, open);
        let list = text(open + 1, end);
        let rest = (end..all.len()).find(|at| is(*at, &["where"]));
        let rest = rest.map_or("", |at| text(at, all.len()));
        return asked_in(&format!("select {list} from {} {rest}", text(table, at)));
    }
    if is(0, &["create", "policy"]) || is(0, &["alter", "policy"]) {
        let Some(table) = after("on") else {
            return Vec::new();
        };
        let of = text(table, whole_name(&all, table));
        let opens = (table..all.len()).filter(|at| {
            all[*at].token == Token::Sign('(')
                && (is(*at - 1, &["using"]) || is(*at - 1, &["check"]))
        });
        let rules = opens.map(|at| format!("{})", text(at, closes(&all, at))));
        return asked_in(&format!(
            "select 1 from {of} where {}",
            rules.collect::<Vec<_>>().join(" and ")
        ));
    }
    if is(0, &["comment", "on", "column"]) {
        let end = whole_name(&all, 3);
        let names = all[3..end].iter().filter_map(|one| name_of(one));
        let names: Vec<&str> = names.collect();
        return match names.as_slice() {
            [.., table, column] => vec![(table.to_string(), BTreeSet::from([column.to_string()]))],
            _ => Vec::new(),
        };
    }
    if is(0, &["create", "table"]) || is(0, &["alter"]) || is(0, &["drop"]) {
        return Vec::new();
    }
    // A query, also behind the head of a view, or a part of a function.
    let query = (0..all.len()).find(|at| begins(*at) && !is(at.saturating_sub(1), &["for"]));
    if let Some(at) = query {
        return asked_in(text(at, all.len()));
    }
    // `perform colour from orders`, a query of a function that keeps no answer
    let runs = after("perform");
    runs.map_or_else(Vec::new, |at| {
        asked_in(&format!("select {}", text(at, all.len())))
    })
}

fn is_word(one: &Spanned, word: &str) -> bool {
    matches!(&one.token, Token::Word(own) if own == word)
}

fn name_of(one: &Spanned) -> Option<&str> {
    match &one.token {
        Token::Word(name) | Token::Quoted(name) => Some(name),
        _ => None,
    }
}

/// Where a name with its schema ends: `public.orders`.
fn whole_name(all: &[Spanned], from: usize) -> usize {
    let mut at = from + 1;
    while all.get(at).is_some_and(|one| one.token == Token::Sign('.')) {
        at += 2;
    }
    at.min(all.len())
}

/// Where the bracket that opens at `open` closes.
fn closes(all: &[Spanned], open: usize) -> usize {
    let mut depth = 0usize;
    for (at, one) in all.iter().enumerate().skip(open) {
        match one.token {
            Token::Sign('(') => depth += 1,
            Token::Sign(')') => depth = depth.saturating_sub(1),
            _ => {}
        }
        if depth == 0 {
            return at;
        }
    }
    all.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(statement: &str) -> Vec<String> {
        let all = columns_in(statement).into_iter();
        let one = |(of, names): (String, BTreeSet<String>)| {
            format!("{of}: {}", names.into_iter().collect::<Vec<_>>().join(" "))
        };
        all.map(one).collect()
    }

    #[test]
    fn only_a_name_that_stands_for_a_column_of_the_table_counts() {
        for (statement, expected) in [
            (
                "create index a on public.\"Orders\" using btree (colour, lower(title)) where note is null",
                "Orders: colour note title",
            ),
            ("create index a on orders (made_on)", "orders: made_on"),
            ("update orders set colour = 'x' where id = 1", "orders: colour id"),
            ("comment on column orders.colour is 'text'", "orders: colour"),
            ("select total as sum from orders", "orders: total"),
        ] {
            assert_eq!(named(statement), [expected], "{statement}");
        }
        assert!(named("create table orders (id int, made_on date, check (total > 0))").is_empty());
        let policy = "create policy see on orders for select to authenticated using (exists (
            select 1 from shops where shops.id = orders.shop_id and shops.owner = auth.uid()))";
        let all = named(policy);
        assert!(all.contains(&"orders: shop_id".to_string()), "{all:?}");
        assert!(all.contains(&"shops: id owner".to_string()), "{all:?}");
    }
}
