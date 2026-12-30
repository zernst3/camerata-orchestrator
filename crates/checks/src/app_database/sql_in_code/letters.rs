//! The letters of a name in SQL for SQLite or MySQL.
//!
//! PostgreSQL reads a name without quotes in small letters. Those two keep its letters: `from Link`
//! is about the table `Link`. A column fits in any letters there, and so does a table in SQLite. For
//! a table the server of MySQL decides, by the system it runs on.

use std::collections::{BTreeMap, BTreeSet};

use camerata_api_types::app_database::{Hides, RepoDatabase};

use super::statement;
use crate::app_database::models::{Drizzle, Prisma};
use crate::app_database::sql_files::other_dialects::{in_quotes, is_other, quoted};
use crate::app_database::Reader;
use crate::client_server::syntax::is_ecma;
use crate::model_calls::skipped;

pub(super) const OTHER_LETTERS: &str =
    "the SQL writes the table in other letters than the files do, and nothing shows whether the \
     server takes both";

type Files = [(String, String)];

/// The names with capital letters that the files of such a database have.
pub(super) struct Letters {
    all: BTreeSet<String>,
    /// Those by their small letters that no other name has. The table `Domain` and the column
    /// `domain` are two.
    only: BTreeMap<String, String>,
    /// The tables of MySQL.
    tables: BTreeSet<String>,
}

#[derive(Default)]
struct Signs {
    postgres: bool,
    prisma: bool,
    drizzle: bool,
    files: bool,
    mysql: bool,
}

impl Letters {
    /// `None` when a file shows PostgreSQL, or none shows one of the two.
    pub(super) fn of(files: &Files) -> Option<Self> {
        let own = files.iter().filter(|(path, _)| !skipped(path));
        let mut signs = Signs::default();
        own.for_each(|(path, text)| signs.add(path, text));
        if signs.postgres || !(signs.prisma || signs.drizzle || signs.files) {
            return None;
        }
        let mut names: BTreeSet<String> = BTreeSet::new();
        let mut tables: BTreeSet<String> = BTreeSet::new();
        let mut add = |found: RepoDatabase| {
            for schema in found.schemas {
                for table in schema.tables {
                    names.extend(table.columns.into_iter().map(|c| c.name));
                    tables.insert(table.name.name);
                }
                for part in schema.not_read {
                    match part.hides {
                        Hides::Names(hidden) => names.extend(hidden),
                        Hides::Models(all) => names.extend(
                            all.into_iter()
                                .flat_map(|(table, columns)| columns.into_iter().chain([table])),
                        ),
                        _ => {}
                    }
                }
            }
            tables.extend(found.claims.into_iter().map(|c| c.table.name));
        };
        if signs.prisma {
            add(Prisma.read(files));
        }
        if signs.drizzle {
            add(Drizzle.read(files));
        }
        for (_, text) in files.iter().filter(|(path, _)| path.ends_with(".sql")) {
            names.extend(in_quotes(text).map(str::to_string));
        }
        names.extend(tables.iter().cloned());
        let mut by_small: BTreeMap<String, Vec<&String>> = BTreeMap::new();
        for name in &names {
            by_small.entry(name.to_lowercase()).or_default().push(name);
        }
        by_small.retain(|small, _| !statement::has_a_meaning(small));
        let only = by_small.iter().filter_map(|(small, all)| match all[..] {
            [name] if name != small => Some((small.clone(), name.clone())),
            _ => None,
        });
        let all = by_small.iter().flat_map(|(small, all)| {
            let other = all.iter().filter(move |name| **name != small);
            other.map(|name| (*name).clone())
        });
        Some(Letters {
            only: only.collect(),
            all: all.collect(),
            tables: if signs.mysql { tables } else { BTreeSet::new() },
        })
    }

    /// The statement with those names in quotes, each with the letters of the files.
    pub(super) fn kept(&self, sql: &str) -> String {
        let known = |word: &str| {
            let same = self.all.get(word);
            let same = same.or_else(|| self.only.get(&word.to_lowercase()));
            same.map(String::as_str)
        };
        quoted(sql, known)
    }

    /// Whether the statement writes the table in other letters than the files, which not every
    /// server takes.
    pub(super) fn differ(&self, sql: &str, table: &str) -> bool {
        let is_part = |c: char| c.is_alphanumeric() || c == '_';
        self.tables.contains(table) && !sql.split(|c| !is_part(c)).any(|word| word == table)
    }
}

impl Signs {
    fn add(&mut self, path: &str, text: &str) {
        if path.ends_with(".prisma") {
            let provider = |name: &str| {
                let mut lines = text.lines().map(str::trim_start);
                lines.any(|l| l.starts_with("provider") && l.contains(&format!("\"{name}\"")))
            };
            self.postgres |= ["postgresql", "postgres", "cockroachdb"]
                .iter()
                .any(|p| provider(p));
            self.mysql |= provider("mysql");
            self.prisma |= provider("mysql") || provider("sqlite");
        } else if path.ends_with(".sql") {
            self.files |= is_other(text);
        } else if is_ecma(path) {
            self.postgres |= text.contains("pgTable(");
            let mysql = text.contains("mysqlTable(") || text.contains("mysqlTableCreator(");
            self.mysql |= mysql;
            self.drizzle |=
                mysql || text.contains("sqliteTable(") || text.contains("sqliteTableCreator(");
        }
    }
}
