//! The tables of a Prisma schema: each `model`, under the table name its `@@map` gives.

use std::collections::BTreeMap;

use camerata_api_types::system_map::{CodeSpot, PartKind};

use super::build::{Builder, Found};
use super::databases::Databases;
use super::sql::table_name;
use crate::model_calls::skipped;

/// Read the tables. Gives the table of each model by the name the client has for it: `prisma.order`
/// for `model Order`.
pub(super) fn read(
    files: &[(String, String)],
    databases: &Databases<'_>,
    map: &mut Builder,
) -> BTreeMap<String, String> {
    let mut tables = BTreeMap::new();
    for (path, text) in files {
        map.work.add(1);
        if !path.ends_with(".prisma") || skipped(path) {
            continue;
        }
        let database = databases.of(path, provider(text));
        for model in models(text) {
            map.part(Found {
                kind: PartKind::Store,
                name: &table_name(&model.schema, &model.table),
                home: &database.folder,
                system: database.system,
                apart: database.apart,
                at: CodeSpot::new(path, model.line),
                made: true,
                told_apart: None,
                seen_in: database.service.clone(),
            });
            let mut letters = model.name.chars();
            if let Some(first) = letters.next() {
                let client = first.to_lowercase().chain(letters).collect();
                tables.insert(client, table_name(&model.schema, &model.table));
            }
        }
    }
    tables
}

/// One `model` block.
struct Model {
    name: String,
    /// The table: the name in `@@map("orders")`, else the model's own.
    table: String,
    /// The one in `@@schema("billing")`, else empty.
    schema: String,
    line: u32,
}

fn models(text: &str) -> Vec<Model> {
    let mut out: Vec<Model> = Vec::new();
    let mut open = false;
    for (i, line) in without_comments(text).lines().enumerate() {
        let line = line.trim();
        if let Some(name) = line
            .strip_prefix("model ")
            .and_then(|rest| rest.split_whitespace().next())
        {
            open = true;
            let name = name.trim_end_matches('{').to_string();
            out.push(Model {
                table: name.clone(),
                name,
                schema: String::new(),
                line: u32::try_from(i + 1).unwrap_or(u32::MAX),
            });
        } else if line.starts_with('}') {
            open = false;
        } else if let (true, Some(name), Some(model)) =
            (open, quoted_after(line, "@@map("), out.last_mut())
        {
            model.table = name.to_string();
        }
        if let (true, Some(schema), Some(model)) =
            (open, quoted_after(line, "@@schema("), out.last_mut())
        {
            model.schema = schema.to_string();
        }
    }
    out
}

/// The schema with `// ...` and `/* ... */` blanked. An address in a text holds `//` as well.
fn without_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let (mut quoted, mut block, mut rest) = (false, false, false);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let next = chars.peek().copied();
        if c == '\n' {
            (quoted, rest) = (false, false);
            out.push(c);
        } else if block {
            if (c, next) == ('*', Some('/')) {
                block = false;
                chars.next();
            }
        } else if rest {
        } else if quoted {
            out.push(c);
            if c == '\\' {
                out.extend(chars.next());
            }
            quoted = c != '"';
        } else if c == '/' && next == Some('/') {
            rest = true;
        } else if c == '/' && next == Some('*') {
            block = true;
            chars.next();
        } else {
            quoted = c == '"';
            out.push(c);
        }
    }
    out
}

/// The database of the `datasource` block.
pub(super) fn provider(text: &str) -> Option<&'static str> {
    let mut open = false;
    for line in without_comments(text).lines().map(str::trim) {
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
