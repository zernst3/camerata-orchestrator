//! Files that make tables and that no reader reads yet: a Prisma or Drizzle schema, models and
//! migrations in code. A name in one of them may well be in the database, so it is said and never
//! called missing.

use camerata_api_types::app_database::{Hides, NotRead, Place, RepoDatabase, Schema};

use super::{words, Reader};
use crate::model_calls::skipped;

pub(super) struct OtherSources;

/// What tells such a file, with what it is.
const SIGNS: &[(&str, &str)] = &[
    ("pgTable(", "a Drizzle schema"),
    ("pgSchema(", "a Drizzle schema"),
    ("createTable(", "a migration in code"),
    ("create_table(", "a migration in code"),
    ("alterTable(", "a migration in code"),
    ("add_column(", "a migration in code"),
    ("addColumn(", "a migration in code"),
    ("migrations.Migration", "a migration in code"),
    ("__tablename__", "a model in code"),
    ("models.Model", "a model in code"),
    ("create_table :", "a migration in code"),
];

impl Reader for OtherSources {
    fn read(&self, files: &[(String, String)]) -> RepoDatabase {
        let mut not_read = Vec::new();
        for (path, text) in files.iter().filter(|(path, _)| !skipped(path)) {
            let what = if path.ends_with(".prisma") {
                Some("a Prisma schema")
            } else if path.ends_with(".sql") || path.ends_with(".md") {
                None
            } else {
                SIGNS
                    .iter()
                    .find(|(sign, _)| text.contains(sign))
                    .map(|(_, what)| *what)
            };
            let Some(what) = what else { continue };
            not_read.push(NotRead {
                place: Place {
                    path: path.clone(),
                    line: 1,
                    end_line: 1,
                },
                reason: format!("{what} is not read"),
                hides: Hides::Names(words(text)),
            });
        }
        let schemas = not_read.first().map(|first| Schema {
            database: first.place.path.clone(),
            not_read: not_read.clone(),
            ..Schema::default()
        });
        RepoDatabase {
            schemas: schemas.into_iter().collect(),
            ..RepoDatabase::default()
        }
    }
}
