//! A stored value: whether the type or a constraint of a column keeps a wrong one out. The
//! migrations are code like any other, so a line of them is proof when it stands there and no later
//! statement takes it back.

use std::sync::OnceLock;

use regex::Regex;

use super::answers::{Answer, BarrierKind, By, Hop, Quoted};
use super::quoted::without_comments;
use super::suppliers::Suppliers;
use crate::two_ends::{out_of_room, own_words, RepoCode};

fn regex(cell: &'static OnceLock<Option<Regex>>, text: &str) -> Option<&'static Regex> {
    cell.get_or_init(|| Regex::new(text).ok()).as_ref()
}

/// A line of SQL without its comment and its texts: `text default 'uuid' -- a uuid` limits nothing.
fn bare(quote: &str) -> String {
    let mut out = String::new();
    for line in quote.lines() {
        let line = line.split("--").next().unwrap_or_default();
        out.extend(line.split('\'').step_by(2));
        out.push('\n');
    }
    out
}

/// The column a quote is about, without case and `_`, and its definition. Of several columns it is
/// the last one: the type of a column beside it says nothing about it.
fn column_of(quote: &str) -> Option<(String, String)> {
    static TABLE: OnceLock<Option<Regex>> = OnceLock::new();
    static NAME: OnceLock<Option<Regex>> = OnceLock::new();
    let table = regex(
        &TABLE,
        r#"(?is)^\s*(?:create\s+table\s[^(]*\(|alter\s+table\s+(?:if\s+exists\s+)?(?:only\s+)?[\w."`]+)"#,
    )?;
    let name = regex(
        &NAME,
        r#"(?i)^\W*(?:add\s+(?:column\s+)?(?:if\s+not\s+exists\s+)?|alter\s+(?:column\s+)?)?["`]?(\w+)"#,
    )?;
    let quote = bare(quote);
    let columns = table.replace(&quote, "");
    let mut parts = vec![String::new()];
    let mut depth = 0i32;
    for c in columns.chars() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        if c == '\n' || (c == ',' && depth <= 0) {
            // A constraint may go on in the next line.
            if depth <= 0 {
                parts.push(String::new());
                continue;
            }
        }
        if let Some(part) = parts.last_mut() {
            part.push(c);
        }
    }
    let last = parts
        .into_iter()
        .rev()
        .find(|part| part.chars().any(char::is_alphanumeric))?;
    let column = plain(name.captures(&last)?.get(1)?.as_str());
    Some((column, last))
}

/// `orderNumber` in a schema file is the column `order_number`.
fn plain(name: &str) -> String {
    name.replace('_', "").to_lowercase()
}

/// Whether the quoted column has a type or a constraint that refuses free text.
fn limits(quote: &str) -> bool {
    static LIMITS: OnceLock<Option<Regex>> = OnceLock::new();
    let limits = regex(
        &LIMITS,
        r"(?i)\b(?:uuid|(?:small|big)?int(?:eger)?[248]?|(?:small|big)?serial|bool(?:ean)?|date(?:time)?|time|timestamp(?:tz)?|numeric|decimal|real|double|float[48]?|\w*enum|references)\b|\bcheck\s*\(",
    );
    let column = column_of(quote);
    limits
        .zip(column)
        .is_some_and(|(limits, (_, column))| limits.is_match(&column))
}

/// The statement for a table that the quoted lines of a `.sql` file stand in. `None` when there is
/// none, or when it is another kind of file.
fn statement_of<'t>(code: &'t [RepoCode], at: &Quoted) -> Option<&'t str> {
    let (repo, path) = out_of_room(code, &at.path)?;
    if !path.ends_with(".sql") {
        return None;
    }
    let lines = without_comments(repo.text_of(path)?);
    let column = column_of(&at.quote)?.0;
    let has = |n: &usize| {
        let words = lines[*n].split(|c: char| !c.is_alphanumeric() && c != '_');
        words.map(plain).any(|word| word == column)
    };
    // An agent may count a few lines off.
    let there = (0..lines.len()).filter(has);
    let line = there.min_by_key(|n| (n + 1).abs_diff(*at.lines().end()))?;
    let is_start = |line: &&str| {
        let line = line.to_ascii_lowercase();
        line.contains("create table") || line.contains("alter table")
    };
    lines[..=line].iter().rev().copied().find(is_start)
}

/// Whether the quoted column belongs to `table`. In a schema that is no SQL the name has to stand in
/// the file.
fn is_of(code: &[RepoCode], suppliers: &Suppliers<'_>, table: &Hop, at: &Quoted) -> bool {
    if !at.path.ends_with(".sql") {
        return suppliers.has_name(&at.path, table);
    }
    let name = table.name.trim().to_ascii_lowercase();
    statement_of(code, at)
        .is_some_and(|statement| super::suppliers::has_word(&statement.to_ascii_lowercase(), &name))
}

/// The table on the way whose column `at` is quoted from.
fn table_of<'h>(
    code: &[RepoCode],
    suppliers: &Suppliers<'_>,
    hops: &'h [Hop],
    at: &Quoted,
) -> Option<&'h Hop> {
    hops.iter()
        .find(|hop| hop.kind == By::Table && is_of(code, suppliers, hop, at))
}

/// The places of an answer that are said to be such a column.
fn quoted(answer: &Answer) -> impl Iterator<Item = &Quoted> {
    let between = answer.suppliers.iter().flat_map(|s| &s.between);
    between
        .filter(|b| b.kind == BarrierKind::Column)
        .map(|b| &b.at)
}

/// Whether a column of the table `hop` keeps wrong values out for every supplier of the answer. Who
/// writes to it doesn't matter then.
pub(super) fn holds_for_all(
    code: &[RepoCode],
    suppliers: &Suppliers<'_>,
    answer: &Answer,
    hop: &Hop,
) -> bool {
    !answer.suppliers.is_empty()
        && answer.suppliers.iter().all(|s| {
            s.between.iter().any(|b| {
                b.kind == BarrierKind::Column
                    && limits(&b.at.quote)
                    && table_of(code, suppliers, std::slice::from_ref(hop), &b.at).is_some()
            })
        })
}

/// What the columns an answer names still lack.
pub(super) fn lacking(
    code: &[RepoCode],
    suppliers: &Suppliers<'_>,
    answer: &Answer,
) -> Vec<String> {
    let mut lacks = Vec::new();
    for at in quoted(answer) {
        let shown = format!("{} line {}", own_words(&at.path), at.line);
        if !limits(&at.quote) {
            lacks.push(format!(
                "{shown} is said to be a column that keeps wrong values out, and the quoted code has \
                 no type or constraint that does; a text column takes anything"
            ));
            continue;
        }
        let Some(table) = table_of(code, suppliers, &answer.reached_by, at) else {
            lacks.push(format!(
                "{shown} is a column, and `reached_by` names no table it belongs to"
            ));
            continue;
        };
        for change in changes(code, table.name.trim(), at) {
            let is_named = answer.not_suppliers.iter().any(|n| {
                n.path == change.path
                    && n.line.abs_diff(change.line) <= 3
                    && !n.why.trim().is_empty()
            }) || quoted(answer)
                .any(|q| q.path == change.path && q.lines().contains(&change.line));
            if !is_named {
                lacks.push(format!(
                    "{} line {} changes the table `{}` and may take back what {shown} says; read it, \
                     and quote it as the column when it counts, or name it in `not_suppliers` with \
                     the reason when the limit stays",
                    own_words(&change.path),
                    change.line,
                    own_words(&table.name)
                ));
            }
        }
    }
    lacks
}

struct Change {
    path: String,
    line: usize,
}

/// The statements that may loosen the column quoted at `at`: another type for it, the column dropped
/// or renamed, or a constraint of the table dropped.
fn changes(code: &[RepoCode], table: &str, at: &Quoted) -> Vec<Change> {
    static LOOSENS: OnceLock<Option<Regex>> = OnceLock::new();
    let loosens = regex(
        &LOOSENS,
        r#"(?i)\b(?:alter\s+(?:column\s+)?["`]?(?P<typed>\w+)["`]?\s+(?:set\s+data\s+)?type|(?:drop|rename)\s+column\s+(?:if\s+exists\s+)?["`]?(?P<gone>\w+)|drop\s+(?P<constraint>constraint))\b"#,
    );
    let Some(loosens) = loosens else {
        return Vec::new();
    };
    let column = column_of(&at.quote).map(|(column, _)| column);
    let own = out_of_room(code, &at.path);
    let mut found = Vec::new();
    for repo in code {
        for (path, text) in repo.files.iter().filter(|(path, _)| path.ends_with(".sql")) {
            let is_own = own.is_some_and(|(of, own)| of.repo == repo.repo && own == path);
            let lines: Vec<&str> = without_comments(text)
                .into_iter()
                .map(|line| line.split("--").next().unwrap_or_default())
                .collect();
            let mut in_table = false;
            for (n, line) in lines.iter().enumerate() {
                let lower = line.to_ascii_lowercase();
                if lower.contains("alter table") {
                    in_table = super::suppliers::has_word(&lower, &table.to_ascii_lowercase());
                }
                let hit = in_table.then(|| loosens.captures(line)).flatten();
                if let Some(hit) = hit {
                    let of = hit.name("typed").or_else(|| hit.name("gone"));
                    let is_this = of.is_none_or(|of| {
                        let of = plain(of.as_str());
                        column.as_ref().is_none_or(|column| *column == of)
                    });
                    if is_this && !(is_own && at.lines().contains(&(n + 1))) {
                        found.push(Change {
                            path: repo.in_room(path),
                            line: n + 1,
                        });
                    }
                }
                if line.contains(';') {
                    in_table = false;
                }
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::{column_of, limits};

    #[test]
    fn only_a_type_or_a_constraint_keeps_a_wrong_value_out() {
        for quote in [
            "id uuid not null",
            "\"order_id\" UUID references orders (id)",
            "alter column id type bigint",
            "check (kind in ('a', 'b'))",
            "id String @id @db.Uuid",
            "status order_status_enum",
            "create table orders (id text, kind uuid not null);",
            "alter table orders add column kind uuid",
            "kind text check (\n  kind in ('a', 'b')\n)",
        ] {
            assert!(limits(quote), "{quote}");
        }
        for quote in [
            "id text not null",
            "id text default 'uuid'",
            "id text -- a uuid",
            "name varchar(200)",
            "checked_by text",
            // The type of the column beside it.
            "id uuid primary key,\n  order_number text not null",
            "create table orders (id uuid primary key, order_number text);",
        ] {
            assert!(!limits(quote), "{quote}");
        }
    }

    #[test]
    fn a_quote_names_its_column_in_every_form() {
        for quote in [
            "order_number uuid not null,",
            "orderNumber: uuid('order_number')",
            "alter table orders add column if not exists order_number uuid;",
            "alter table public.orders\n  alter column order_number type uuid;",
            "create table orders (\n  id bigint,\n  \"order_number\" uuid\n);",
        ] {
            let column = column_of(quote).map(|(column, _)| column);
            assert_eq!(column.as_deref(), Some("ordernumber"), "{quote}");
        }
    }
}
