//! What of a SQL file is run when the tables are built up from the history of a database.
//!
//! A migration is run whole, but for the half that takes it back (`-- migrate:down`). Any other
//! script may make a table and removes none, because nothing says that it was run: what it would
//! remove is said.

use std::collections::BTreeSet;

use crate::supabase::splitter::split_statements;
use crate::supabase::sql_parse::{classify_statement, ParsedStmt};

/// Something a file does to the tables that the history can't follow.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Unclear {
    /// A script beside the migrations removes or renames this table.
    Removed {
        schema: String,
        table: String,
        line: usize,
    },
    /// Every table of this schema is removed, or a table goes to it.
    Schema { name: String, line: usize },
    /// It makes a table in a form that is not read.
    Form { line: usize },
}

/// A file as the history runs it: the text with each statement at its line and what is unclear.
pub(super) fn replayed(path: &str, text: &str) -> (String, Vec<Unclear>) {
    let is_history = is_history(path);
    let mut out = String::with_capacity(text.len());
    let mut at = 1usize;
    let mut unclear = Vec::new();
    let mut made: BTreeSet<(String, String)> = BTreeSet::new();
    let mut removed = Vec::new();
    for (line, statement) in split_statements(&plain(text))
        .iter()
        .flat_map(|s| renamed(&s.text).into_iter().map(move |text| (s.line, text)))
    {
        let mut keep = |text: &str| {
            while at < line {
                out.push('\n');
                at += 1;
            }
            out.push_str(text);
            out.push(';');
            at += text.matches('\n').count();
        };
        match classify_statement(&statement) {
            Some(ParsedStmt::CreateTable { schema, table, .. }) => {
                made.insert((schema, table));
                keep(&statement);
            }
            Some(ParsedStmt::DropTable { .. }) if is_history => {
                dropped(&statement).iter().for_each(|one| keep(one));
            }
            Some(ParsedStmt::DropTable { .. }) => {
                for one in dropped(&statement) {
                    if let Some(ParsedStmt::DropTable { schema, table }) = classify_statement(&one)
                    {
                        removed.push((schema, table, line));
                    }
                }
            }
            Some(ParsedStmt::RenameTable { schema, from, .. }) if !is_history => {
                removed.push((schema, from, line));
            }
            Some(_) => keep(&statement),
            None => {
                let words = words(&statement);
                match words.iter().map(String::as_str).collect::<Vec<_>>()[..] {
                    ["create", "unlogged" | "foreign" | "external" | "virtual", "table", ..]
                    | ["create", "or", "replace", "table", ..] => {
                        let rest = after_word(&statement, "table");
                        let as_table = format!("create table {rest}");
                        let read = classify_statement(&as_table);
                        if matches!(read, Some(ParsedStmt::CreateTable { .. })) {
                            keep(&as_table);
                        } else {
                            unclear.push(Unclear::Form { line });
                        }
                    }
                    ["create", "table", ..] => unclear.push(Unclear::Form { line }),
                    ["drop", "schema", "if", "exists", name, ..] | ["drop", "schema", name, ..] => {
                        let name = name.to_string();
                        unclear.push(Unclear::Schema { name, line });
                    }
                    ["alter", "table", .., "set", "schema", name] => {
                        let name = name.to_string();
                        unclear.push(Unclear::Schema { name, line });
                    }
                    ["exec" | "execute", "sp_rename" | "sys.sp_rename", ..] => {
                        unclear.push(Unclear::Form { line });
                    }
                    ["select", ..] if into_table(&statement) => {
                        unclear.push(Unclear::Form { line });
                    }
                    // A block, a job or a bucket: others read these.
                    _ => keep(&statement),
                }
            }
        }
    }
    // `drop table if exists tmp; create table tmp (...)` leaves the table where it is.
    for (schema, table, line) in removed {
        if !made.contains(&(schema.clone(), table.clone())) {
            unclear.push(Unclear::Removed {
                schema,
                table,
                line,
            });
        }
    }
    (out, unclear)
}

/// The statement as it is, or MySQL's `rename table a to b, c to d` and `alter table a rename b` as
/// one `alter table a rename to b` for each.
fn renamed(text: &str) -> Vec<String> {
    let words = words(text);
    let one = |from: &str, to: &str| {
        let to = to.trim();
        // The new name may repeat the database: `shop.b`.
        let to = to.rsplit_once('.').map_or(to, |(_, name)| name);
        format!("alter table {} rename to {to}", from.trim())
    };
    match words.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["rename", "table", ..] => listed(after_word(text, "table"))
            .iter()
            .filter_map(|pair| {
                let at = pair.to_ascii_lowercase().find(" to ")?;
                Some(one(&pair[..at], &pair[at + 4..]))
            })
            .collect(),
        ["alter", "table", _, "rename", "as", _] => {
            let rest = after_word(text, "rename").trim_start();
            vec![one(&words[2], rest.get(2..).unwrap_or_default())]
        }
        ["alter", "table", _, "rename", _] => vec![one(&words[2], after_word(text, "rename"))],
        _ => vec![text.to_string()],
    }
}

/// One statement for each table of `drop table a, b cascade`.
fn dropped(text: &str) -> Vec<String> {
    let one = |name: &String| format!("drop table {}", name.trim());
    listed(after_word(text, "table")).iter().map(one).collect()
}

/// What stands between the commas, but for the ones in a quoted name.
fn listed(rest: &str) -> Vec<String> {
    let mut names: Vec<String> = vec![String::new()];
    let mut quoted = false;
    for c in rest.chars() {
        match c {
            '"' => quoted = !quoted,
            ',' if !quoted => {
                names.push(String::new());
                continue;
            }
            _ => {}
        }
        if let Some(name) = names.last_mut() {
            name.push(c);
        }
    }
    names
}

/// What follows the first `word`, which stands among the first words of a statement.
fn after_word<'t>(text: &'t str, word: &str) -> &'t str {
    let lower = text.to_ascii_lowercase();
    lower.find(word).map_or("", |at| &text[at + word.len()..])
}

/// `select ... into copies from orders` makes a table of its own.
fn into_table(text: &str) -> bool {
    let outside = text.split('\'').step_by(2);
    outside
        .into_iter()
        .any(|t| t.to_ascii_lowercase().contains(" into "))
}

/// The first eight words in lower case, without quotes and brackets.
fn words(text: &str) -> Vec<String> {
    let split = text.split(|c: char| c.is_whitespace() || c == '(' || c == ';');
    split
        .filter(|w| !w.is_empty())
        .take(8)
        .map(|w| w.trim_matches('"').to_lowercase())
        .collect()
}

/// Whether the file is part of the history of a database or describes it whole.
pub(super) fn is_history(path: &str) -> bool {
    const FOLDERS: &[&str] = &[
        "changelog",
        "changelogs",
        "drizzle",
        "migrate",
        "migration",
        "migrations",
        "schema",
        "schemas",
        "versions",
    ];
    let folders = path.rsplit_once('/').map_or("", |(folders, _)| folders);
    folders
        .split('/')
        .any(|f| FOLDERS.contains(&f.to_lowercase().as_str()))
}

/// The text without the half that takes a migration back, with the quotes of MySQL and SQL Server
/// as the ones of the standard and with `GO` as the end of a statement. Every line stays in place.
pub(super) fn plain(text: &str) -> String {
    const DOWN: &[&str] = &["migrate:down", "+goose down", "+migrate down", "!downs"];
    const UP: &[&str] = &["migrate:up", "+goose up", "+migrate up", "!ups"];
    let mut out = String::with_capacity(text.len());
    let mut down = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("--") || trimmed.starts_with('#') {
            let mark = trimmed.trim_start_matches(['-', '#', ' ']).to_lowercase();
            if DOWN.iter().any(|m| mark.starts_with(m)) {
                down = true;
            } else if UP.iter().any(|m| mark.starts_with(m)) {
                down = false;
            }
        }
        if !down {
            if trimmed.eq_ignore_ascii_case("go") {
                out.push(';');
            } else if trimmed.starts_with('#') {
                // A comment of MySQL.
            } else {
                standard_quotes(line, &mut out);
            }
        }
        out.push('\n');
    }
    out
}

/// `` `orders` `` and `[orders]` as `"orders"`. A text in single quotes is left as it is.
fn standard_quotes(line: &str, out: &mut String) {
    if !line.contains(['`', '[']) {
        out.push_str(line);
        return;
    }
    let mut in_text = false;
    let mut before = ' ';
    let mut rest = line;
    while let Some(c) = rest.chars().next() {
        rest = &rest[c.len_utf8()..];
        let mut name = None;
        if c == '\'' {
            in_text = !in_text;
        } else if !in_text && c == '`' {
            name = closed(rest, '`');
        } else if !in_text && c == '[' && (before.is_whitespace() || "(,.".contains(before)) {
            name = closed(rest, ']').filter(|(name, _)| {
                name.starts_with(|c: char| c.is_alphabetic() || c == '_') && !name.contains(',')
            });
        }
        before = c;
        if let Some((name, after)) = name {
            out.push('"');
            out.push_str(name);
            out.push('"');
            before = '"';
            rest = after;
        } else {
            out.push(c);
        }
    }
}

/// The name before `end`, and what follows. The longest name of any of these databases has 128
/// signs, so a quote that nothing closes costs no search to the end of the line.
fn closed(rest: &str, end: char) -> Option<(&str, &str)> {
    let near = rest.char_indices().take(129);
    let (at, _) = near.into_iter().find(|(_, c)| *c == end)?;
    Some((&rest[..at], &rest[at + end.len_utf8()..]))
}
