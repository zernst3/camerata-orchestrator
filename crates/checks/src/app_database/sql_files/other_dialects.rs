//! What SQLite and MySQL read in another way than PostgreSQL does.
//!
//! A name without quotes keeps its letters there: `ALTER TABLE lineItems` is about the table that
//! was made as `` `lineItems` ``. And SQLite asks for no comma between two rules of a table.

use std::collections::BTreeSet;

use super::dialect::{shown, Dialect};
use super::File;

/// The files as PostgreSQL would have them, when they are written for one of the two. Each keeps
/// its lines.
pub(super) fn rewritten(files: &[&File]) -> Option<Vec<File>> {
    let is_sqlite = files
        .iter()
        .any(|(_, text)| shown(text).contains(&Dialect::Sqlite))
        || files
            .iter()
            .any(|(_, text)| is_other(text) && has_a_key_of_sqlite(text));
    if !is_sqlite && !files.iter().any(|(_, text)| is_other(text)) {
        return None;
    }
    let names: BTreeSet<&str> = files.iter().flat_map(|(_, text)| in_quotes(text)).collect();
    let known = |word: &str| names.get(word).copied();
    let one = |(path, text): &&File| {
        let text = with_commas(&quoted(text, known));
        let text = if is_sqlite { with_numbers(&text) } else { text };
        (path.clone(), text)
    };
    Some(files.iter().map(one).collect())
}

const KEY_OF_SQLITE: &str = "integer primary key";

/// MySQL calls the type `int`, and its tools write that.
fn has_a_key_of_sqlite(text: &str) -> bool {
    text.to_ascii_lowercase().contains(KEY_OF_SQLITE)
}

/// `id integer primary key` gets the next number by itself in SQLite.
fn with_numbers(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 64);
    let lower = text.to_ascii_lowercase();
    let mut from = 0;
    for (at, key) in lower.match_indices(KEY_OF_SQLITE) {
        let end = at + key.len();
        out.push_str(&text[from..end]);
        out.push_str(" default 0");
        from = end;
    }
    out.push_str(&text[from..]);
    out
}

/// Whether the file makes a table whose name stands in backticks.
pub(in crate::app_database) fn is_other(text: &str) -> bool {
    let mut lines = text.lines();
    lines.any(|line| {
        let line = line.trim_start().to_ascii_lowercase();
        line.starts_with("create table") && line.contains('`')
    })
}

/// The names between backticks that hold a capital letter.
pub(in crate::app_database) fn in_quotes(text: &str) -> impl Iterator<Item = &str> {
    let parts = text.lines().flat_map(|l| l.split('`').skip(1).step_by(2));
    parts.filter(|name| {
        name.contains(|c: char| c.is_ascii_uppercase())
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    })
}

/// The text with quotes around each bare word that is a known name, as `known` spells it.
pub(in crate::app_database) fn quoted<'n>(
    text: &str,
    known: impl Fn(&str) -> Option<&'n str>,
) -> String {
    let mut out = String::with_capacity(text.len() + 64);
    let is_part = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let len = match c {
            '\'' | '"' | '`' => rest[1..].find(c).map_or(rest.len(), |at| at + 2),
            '-' if rest.starts_with("--") => rest.find('\n').unwrap_or(rest.len()),
            _ if is_part(c) => rest.find(|c| !is_part(c)).unwrap_or(rest.len()),
            _ => c.len_utf8(),
        };
        let (one, after) = rest.split_at(len);
        match known(one) {
            Some(name) => out.extend(["\"", name, "\""]),
            None => out.push_str(one),
        }
        rest = after;
    }
    out
}

/// A comma after a rule that another one follows on the next line.
fn with_commas(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let starts_a_rule = |line: &str| {
        let line = line.trim_start().to_ascii_lowercase();
        [
            "foreign key",
            "constraint ",
            "unique(",
            "unique (",
            "primary key",
            "check",
        ]
        .iter()
        .any(|start| line.starts_with(start))
    };
    let mut out = String::with_capacity(text.len() + 8);
    for (at, line) in lines.iter().enumerate() {
        out.push_str(line);
        let next = lines.get(at + 1).is_some_and(|next| starts_a_rule(next));
        let is_rule = starts_a_rule(line) && line.contains(')');
        if is_rule && next && !line.trim_end().ends_with([',', '(', ';']) {
            out.push(',');
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(text: &str) -> Option<String> {
        let file = ("a.sql".to_string(), text.to_string());
        rewritten(&[&file]).map(|all| all[0].1.clone())
    }

    #[test]
    fn a_whole_number_as_the_key_of_sqlite_fills_itself() {
        let found =
            one("CREATE TABLE a (id INTEGER PRIMARY KEY, at text DEFAULT (strftime('%s')));");
        assert!(found.unwrap().contains("INTEGER PRIMARY KEY default 0,"));
        assert_eq!(one("CREATE TABLE a (id INTEGER PRIMARY KEY);"), None);
    }

    #[test]
    fn a_name_without_quotes_is_the_one_with_its_letters() {
        let made = "CREATE TABLE `lineItems` (`id` text);\n";
        let found = one(&format!(
            "{made}ALTER TABLE lineItems ADD `note` text; -- lineItems\nselect 'lineItems', id;"
        ));
        assert_eq!(
            found.unwrap(),
            format!("{made}ALTER TABLE \"lineItems\" ADD `note` text; -- lineItems\nselect 'lineItems', id;\n")
        );
        assert_eq!(one("CREATE TABLE \"lineItems\" (id int);"), None);
    }

    #[test]
    fn two_rules_need_no_comma() {
        let found = one("CREATE TABLE `a` (\n`b` int,\nFOREIGN KEY (`b`) REFERENCES `c`(`id`)\nFOREIGN KEY (`d`) REFERENCES `e`(`id`)\n);");
        assert_eq!(found.unwrap().matches("`(`id`),\nFOREIGN").count(), 1);
    }
}
