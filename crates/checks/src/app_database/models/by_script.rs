//! Indexes that a script of the app makes, outside of the migrations: a large table gets one
//! `concurrently`, which a tool for migrations can't run.

use camerata_api_types::app_database::{Hides, NotRead, Place, Schema};

use super::{Files, Model};
use crate::client_server::syntax::is_ecma;
use crate::model_calls::skipped;

const WHY: &str = "a script makes indexes, and it names this one";

/// What a script says while it makes an index.
const MAKES: &[&str] = &[
    "add constraint",
    "create index",
    "create unique index",
    "index concurrently",
];

/// The rules of the model whose usual name (`users_email_key`) stands in such a script.
pub(super) fn rules(model: &Model, files: &Files) -> Option<Schema> {
    let unique = model.tables.iter().flat_map(|t| {
        let columns = t.columns.iter().filter(|c| c.unique);
        columns.map(move |c| (&t.name.name, &c.name))
    });
    let unique: Vec<_> = unique.collect();
    if unique.is_empty() {
        return None;
    }
    let is_script = |(path, text): &&(String, String)| {
        is_ecma(path) && !skipped(path) && {
            let lower = text.to_ascii_lowercase();
            MAKES.iter().any(|sign| lower.contains(sign))
        }
    };
    let mut not_read = Vec::new();
    for (path, text) in files.iter().filter(is_script) {
        for (table, column) in &unique {
            let mut names = ["key", "unique"]
                .iter()
                .map(|end| format!("{table}_{column}_{end}"));
            let line = names.find_map(|name| text.lines().position(|l| l.contains(&name)));
            not_read.extend(line.map(|line| NotRead {
                more: 0,
                place: Place {
                    path: path.clone(),
                    line: line + 1,
                    end_line: line + 1,
                },
                reason: WHY.to_string(),
                hides: Hides::Rules(vec![column.to_string()]),
            }));
        }
    }
    (!not_read.is_empty()).then(|| Schema {
        database: model.folder.clone(),
        not_read,
        ..Schema::default()
    })
}
