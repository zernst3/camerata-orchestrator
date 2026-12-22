//! The tables of a Prisma schema: each `model`, under the table name its `@@map` gives.

use camerata_api_types::system_map::{CodeSpot, PartKind};

use super::build::{Builder, Found};
use super::databases::Databases;
use crate::model_calls::skipped;

pub(super) fn read(files: &[(String, String)], databases: &Databases<'_>, map: &mut Builder) {
    for (path, text) in files {
        map.work.add(1);
        if !path.ends_with(".prisma") || skipped(path) {
            continue;
        }
        let database = databases.of(path, provider(text));
        for model in models(text) {
            map.part(Found {
                kind: PartKind::Store,
                name: &model.table,
                home: &database.folder,
                system: database.system,
                at: CodeSpot::new(path, model.line),
                made: true,
                seen_in: database.service.clone(),
            });
        }
    }
}

/// One `model` block.
struct Model {
    /// The table: the name in `@@map("orders")`, else the model's own.
    table: String,
    line: u32,
}

fn models(text: &str) -> Vec<Model> {
    let mut out: Vec<Model> = Vec::new();
    let mut open = false;
    for (i, line) in text.lines().enumerate() {
        let line = line.trim();
        if let Some(name) = line
            .strip_prefix("model ")
            .and_then(|rest| rest.split_whitespace().next())
        {
            open = true;
            out.push(Model {
                table: name.trim_end_matches('{').to_string(),
                line: u32::try_from(i + 1).unwrap_or(u32::MAX),
            });
        } else if line.starts_with('}') {
            open = false;
        } else if let (true, Some(name), Some(model)) =
            (open, quoted_after(line, "@@map("), out.last_mut())
        {
            model.table = name.to_string();
        }
    }
    out
}

/// The database of the `datasource` block.
pub(super) fn provider(text: &str) -> Option<&'static str> {
    let mut open = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with("datasource ") {
            open = true;
        } else if line.starts_with('}') {
            open = false;
        } else if open && line.starts_with("provider") {
            return match quoted_after(line, "=")? {
                "postgresql" | "postgres" => Some("Postgres"),
                "mysql" => Some("MySQL"),
                "sqlite" => Some("SQLite"),
                "sqlserver" => Some("SQL Server"),
                "mongodb" => Some("MongoDB"),
                "cockroachdb" => Some("CockroachDB"),
                _ => None,
            };
        }
    }
    None
}

fn quoted_after<'l>(line: &'l str, start: &str) -> Option<&'l str> {
    let (_, rest) = line.split_once(start)?;
    let (_, rest) = rest.split_once('"')?;
    rest.split_once('"').map(|(name, _)| name)
}
