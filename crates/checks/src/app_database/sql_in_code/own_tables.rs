//! Tables that the code makes itself while it runs: `create table if not exists cache (...)`. No
//! schema file needs to have them.

use std::collections::BTreeSet;

/// What the code of the repository makes itself.
#[derive(Default)]
pub(super) struct Own {
    /// The tables with the schemas that stand before their names, in lower case.
    tables: BTreeSet<(Option<String>, String)>,
    /// The names of rows, `picked` in `with picked as (select ...)`.
    rows: BTreeSet<String>,
}

impl Own {
    /// The tables that a file of SQL makes.
    pub(super) fn add_tables(&mut self, text: &str) {
        made(text, &mut self.tables);
    }

    pub(super) fn add(&mut self, text: &str) {
        made(text, &mut self.tables);
        named(text, &mut self.rows);
    }

    /// Whether some code makes the table. `schema` is `None` when the query names none.
    pub(super) fn makes(&self, schema: Option<&str>, table: &str) -> bool {
        let table = table.to_lowercase();
        let own = |schema: Option<&str>| {
            let schema = schema.map(str::to_lowercase);
            self.tables.contains(&(schema, table.clone()))
        };
        own(schema)
            || (matches!(schema, None | Some("public")) && (own(None) || own(Some("public"))))
    }

    /// Whether a statement somewhere gives this name to rows.
    pub(super) fn names_rows(&self, name: &str) -> bool {
        self.rows.contains(&name.to_lowercase())
    }
}

/// `picked as (select`, `picked as materialized (` and `picked as (${rows}`.
fn named(text: &str, found: &mut BTreeSet<String>) {
    let lower = text.to_ascii_lowercase();
    for (at, _) in lower.match_indices(" as ") {
        let after = lower[at + 4..].trim_start();
        let after = after.strip_prefix("not ").unwrap_or(after);
        let after = after
            .strip_prefix("materialized")
            .unwrap_or(after)
            .trim_start();
        let inside = after.strip_prefix('(').map(str::trim_start);
        let is_rows = inside.is_some_and(|i| {
            let words = [
                "select", "insert", "update", "delete", "with", "values", "${",
            ];
            words.iter().any(|w| i.starts_with(w))
        });
        let is_part = |c: char| c.is_alphanumeric() || c == '_';
        // `picked(id, name) as (select`
        let mut name = lower[..at].trim_end();
        if let Some(start) = name.strip_suffix(')').and_then(|n| n.rfind('(')) {
            name = name[..start].trim_end();
        }
        let start = name.trim_end_matches(is_part).len();
        if is_rows && start < name.len() {
            found.insert(name[start..].to_string());
        }
    }
}

/// The columns that a file gives a table which it makes itself, as a test does for an older state of
/// it. Each word of the statement counts.
pub(super) fn columns_made(text: &str, table: &str) -> BTreeSet<String> {
    let lower = text.to_ascii_lowercase();
    let is_part = |c: char| c.is_alphanumeric() || c == '_';
    let mut found = BTreeSet::new();
    for (at, call) in lower.match_indices("create ") {
        let after = &lower[at + call.len()..];
        let Some((head, rest)) = after.split_once('(') else {
            continue;
        };
        let mut words = head.split(|c| !is_part(c)).filter(|word| !word.is_empty());
        if !words.any(|word| word == "table") || words.next_back() != Some(table) {
            continue;
        }
        let mut deep = 1;
        let end = rest.find(|c| {
            deep += i32::from(c == '(') - i32::from(c == ')');
            deep == 0
        });
        let inside = &rest[..end.unwrap_or(rest.len())];
        let names = inside
            .split(|c| !is_part(c))
            .filter(|word| !word.is_empty());
        found.extend(names.map(str::to_string));
    }
    found
}

/// The tables that a file looks for before it asks them for something: `to_regclass('shop.orders')`.
pub(super) fn looked_for(text: &str) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    for (at, call) in text.match_indices("to_regclass(") {
        let rest = text[at + call.len()..].trim_start();
        let Some(rest) = rest.strip_prefix('\'') else {
            continue;
        };
        let name = rest.split('\'').next().unwrap_or_default();
        let name = name.replace('"', "");
        let bare = name.strip_prefix("public.").unwrap_or(&name);
        found.insert(bare.to_string());
    }
    found
}

fn made(text: &str, found: &mut BTreeSet<(Option<String>, String)>) {
    let lower = text.to_ascii_lowercase();
    for (at, _) in lower.match_indices("create ") {
        let is_part = |c: char| c.is_alphanumeric() || c == '_';
        let is_between = |c: char| !(is_part(c) || matches!(c, '.' | '"'));
        let mut words = lower[at + "create ".len()..].splitn(9, is_between);
        let mut next = || words.find(|word| !word.is_empty());
        let mut word = next();
        while matches!(
            word,
            Some(
                "temp"
                    | "temporary"
                    | "unlogged"
                    | "virtual"
                    | "global"
                    | "local"
                    | "or"
                    | "replace"
                    | "materialized"
                    | "recursive"
            )
        ) {
            word = next();
        }
        if !matches!(word, Some("table" | "view")) {
            continue;
        }
        let mut name = next();
        while matches!(name, Some("if" | "not" | "exists")) {
            name = next();
        }
        let name = name.unwrap_or_default().replace('"', "");
        let (schema, name) = match name.rsplit_once('.') {
            Some((schema, name)) => (Some(schema.to_string()), name),
            None => (None, name.as_str()),
        };
        if !name.is_empty() {
            found.insert((schema, name.to_string()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_columns_of_a_table_that_the_file_makes() {
        let text =
            "db`CREATE TABLE IF NOT EXISTS shop.orders (id int, Total numeric(8, 2), note text)`;
             db`create table notes (id int, old text)`";
        let found = columns_made(text, "orders");
        assert!(found.contains("total") && found.contains("note") && !found.contains("old"));
        assert!(columns_made(text, "shop").is_empty());
    }

    #[test]
    fn a_table_that_the_code_makes_is_known_by_its_name() {
        let mut own = Own::default();
        own.add(
            "db.exec(`CREATE TABLE IF NOT EXISTS cache (id int)`); x('create temp table work.\"rows\" as select 1');
             // create a table for this
             y(`create index a on b (c)`);",
        );
        assert!(own.makes(None, "Cache") && own.makes(Some("public"), "cache"));
        assert!(own.makes(Some("work"), "rows"));
        own.add("db`create or replace view latest as select 1`; db`CREATE VIEW kept AS SELECT 1`");
        assert!(own.makes(None, "latest") && own.makes(None, "kept"));
        // The same name in another schema is another table.
        assert!(!own.makes(None, "rows") && !own.makes(Some("shop"), "cache"));
        assert!(!own.makes(None, "for") && !own.makes(None, "b"));
    }

    #[test]
    fn rows_with_a_name_are_known() {
        let mut own = Own::default();
        own.add(
            "`with picked as (select 1), old as materialized (${rows}) select a as (b) from c`",
        );
        own.add("`with recursive reached(id, depth) as (select 1)`");
        assert!(own.names_rows("reached") && !own.names_rows("depth"));
        assert!(own.names_rows("picked") && own.names_rows("OLD"));
        assert!(!own.names_rows("a") && !own.names_rows("c"));
    }
}
