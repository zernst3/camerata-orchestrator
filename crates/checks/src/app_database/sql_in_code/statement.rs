//! The tables and columns that one SQL statement in the code asks for.
//!
//! `scopes` tells which table a name belongs to. Where more than one may have it, or something that
//! the text does not show, the name stands apart from the tables.

use std::collections::{BTreeMap, BTreeSet};

use camerata_api_types::app_database::{Does, Name};

use super::scopes::{Ask, Asks, Reader};
use super::words::{ALWAYS_THERE, STARTS, WORDS};
use crate::app_database::sql_files::tokens::{tokens, Spanned, Token};

/// Stands for something that is put into the text while it runs.
pub(super) const HOLE: &str = "hole__";

/// Whether SQL gives the word a meaning of its own.
pub(super) fn has_a_meaning(small: &str) -> bool {
    WORDS.contains(&small) || STARTS.contains(&small)
}

/// What a statement asks of one table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Asked {
    pub(super) table: Name,
    pub(super) does: Does,
    pub(super) reads: BTreeSet<String>,
    pub(super) writes: BTreeSet<String>,
    /// It makes new rows, and `writes` are all that they get.
    pub(super) adds_rows: bool,
    /// The columns of `on conflict (...)`.
    pub(super) conflict: BTreeSet<String>,
}

/// The names that `with latest as (...)` gives its rows, anywhere in the text.
pub(super) fn named_rows(text: &str) -> BTreeSet<String> {
    let text = without_comments(text);
    let all = tokens(&text);
    let mut rows = BTreeSet::new();
    for i in 0..all.len() {
        let after_group = match is_sign(all.get(i + 1), '(') {
            true => close(&all, i + 1) + 1,
            false => i + 1,
        };
        if !is_word(all.get(after_group), "as") {
            continue;
        }
        let mut at = after_group + 1;
        while matches!(word(all.get(at)), Some("not" | "materialized")) {
            at += 1;
        }
        let before = i.checked_sub(1).and_then(|i| all.get(i));
        // A piece of the text may begin with the name: `filtered as (select`.
        let is_query = matches!(
            word(all.get(at + 1)),
            Some("select" | "with" | "values" | "insert" | "update" | "delete")
        );
        let is_first =
            matches!(word(before), Some("with" | "recursive")) || is_sign(before, ',') || is_query;
        if let (true, true, Some(name)) = (is_first, is_sign(all.get(at), '('), name(all.get(i))) {
            rows.insert(name.to_string());
        }
    }
    rows
}

/// Where the bracket that opens at `open` closes.
fn close(all: &[Spanned], open: usize) -> usize {
    let mut depth = 0usize;
    for (i, one) in all.iter().enumerate().skip(open) {
        match one.token {
            Token::Sign('(') => depth += 1,
            Token::Sign(')') => depth = depth.saturating_sub(1),
            _ => {}
        }
        if depth == 0 {
            return i;
        }
    }
    all.len()
}

/// How a text is read.
pub(super) struct How<'h> {
    /// Names that a statement around it gives to rows.
    pub(super) rows: &'h BTreeSet<String>,
    /// It goes into another statement, whose tables it does not show.
    pub(super) is_part: bool,
    /// `"open"` may be a text, as MySQL and SQLite read it.
    pub(super) quotes_texts: bool,
}

/// What the statements of `text` ask for.
pub(super) fn read(text: &str, how: &How<'_>) -> Read {
    let text = without_comments(text);
    let all = tokens(&text);
    let mut found = Read::default();
    for one in all.split(|s| s.token == Token::Sign(';')) {
        let first = one.iter().find(|s| s.token != Token::Sign('('));
        if !matches!(
            word(first),
            Some("select" | "insert" | "update" | "delete" | "with" | "replace" | "merge")
        ) {
            continue;
        }
        let reader = Reader {
            all: one,
            text: &text,
            rows: how.rows,
            is_part: how.is_part,
            quotes_texts: how.quotes_texts,
            found: Asks::default(),
        };
        found.add(reader.read());
    }
    found
}

/// What a text asks for: each table with its names, and the names that one of some tables has.
#[derive(Debug, Default)]
pub(super) struct Read {
    pub(super) asked: Vec<Asked>,
    pub(super) one_of: Vec<Ask>,
    /// Whether names in it are put in while the code runs.
    pub(super) has_open_parts: bool,
    /// Why something in it is not compared.
    pub(super) open: Vec<String>,
}

impl Read {
    fn add(&mut self, one: Asks) {
        self.has_open_parts |= one.has_open_parts;
        let not_given = one.not_given.iter();
        self.open.extend(not_given.map(|name| {
            format!("the query gives its rows their names itself, and none of them is `{name}`")
        }));
        self.open
            .extend(one.not_compared.iter().map(ToString::to_string));
        let mut by_table: BTreeMap<Name, Asked> = BTreeMap::new();
        for table in one.tables {
            let asked = Asked {
                table: table.clone(),
                does: Does::Read,
                reads: BTreeSet::new(),
                writes: BTreeSet::new(),
                adds_rows: false,
                conflict: BTreeSet::new(),
            };
            by_table.insert(table, asked);
        }
        let mut more = Vec::new();
        let mut written = BTreeSet::new();
        for one in one.written {
            let Some(asked) = by_table.get_mut(&one.table) else {
                continue;
            };
            let writes = one.columns.into_iter().filter(|c| is_asked(c));
            // A second statement on the table has names of its own.
            if written.insert(one.table.clone()) {
                asked.does = one.does;
                asked.writes = writes.collect();
                asked.adds_rows = one.adds_rows;
                asked.conflict = one.conflict;
            } else {
                more.push(Asked {
                    table: one.table,
                    does: one.does,
                    reads: BTreeSet::new(),
                    writes: writes.collect(),
                    adds_rows: one.adds_rows,
                    conflict: one.conflict,
                });
            }
        }
        for ask in one.asks {
            match (&ask.of[..], ask.is_open) {
                ([only], false) => {
                    if let Some(asked) = by_table.get_mut(only) {
                        asked.reads.insert(ask.name);
                    }
                }
                _ => self.one_of.push(ask),
            }
        }
        self.asked.extend(by_table.into_values());
        self.asked.extend(more);
    }
}

/// Whether the name of a table is put in while the code runs: `select id from ${table}`.
pub(super) fn has_open_table(text: &str) -> bool {
    let text = without_comments(text);
    let all = tokens(&text);
    all.windows(2).any(|two| {
        let before = matches!(word(two.first()), Some("from" | "join" | "into" | "update"));
        before && name(two.get(1)).is_some_and(|name| name.starts_with(HOLE))
    })
}

/// Whether nothing of the text is known.
pub(super) fn is_open(text: &str) -> bool {
    let is_part = |c: char| c.is_alphanumeric() || c == '_';
    let mut words = text.split(|c| !is_part(c)).filter(|word| !word.is_empty());
    words.next().is_none_or(|word| word.contains(HOLE))
}

/// Whether the text is a statement on tables, and no sentence: "Select a plan from the list".
pub(super) fn is_statement(text: &str) -> bool {
    let text = without_comments(text);
    let text = text.trim_start_matches(|c: char| c.is_whitespace() || c == '(');
    let first = text.split(|c: char| !c.is_ascii_alphabetic()).next();
    let first = first.unwrap_or_default();
    let is_one_case = first.chars().all(|c| c.is_ascii_uppercase())
        || first.chars().all(|c| c.is_ascii_lowercase());
    let all = text.to_ascii_lowercase();
    let has = |word: &str| {
        all.split(|c: char| !(c.is_alphanumeric() || c == '_'))
            .any(|w| w == word)
    };
    is_one_case
        && match first.to_ascii_lowercase().as_str() {
            "select" => has("from"),
            "insert" | "replace" | "merge" => has("into"),
            "update" => has("set"),
            "delete" => has("from"),
            "with" => has("as") && has("select"),
            _ => false,
        }
}

fn without_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    let mut is_text = false;
    while let Some(c) = rest.chars().next() {
        if !is_text && rest.starts_with("--") {
            rest = &rest[rest.find('\n').unwrap_or(rest.len())..];
            continue;
        }
        if !is_text && rest.starts_with("/*") {
            rest = rest.find("*/").map_or("", |at| &rest[at + 2..]);
            out.push(' ');
            continue;
        }
        is_text ^= c == '\'';
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    out
}

fn word(one: Option<&Spanned>) -> Option<&str> {
    match &one?.token {
        Token::Word(word) => Some(word),
        _ => None,
    }
}

fn is_word(one: Option<&Spanned>, is: &str) -> bool {
    word(one) == Some(is)
}

fn is_sign(one: Option<&Spanned>, is: char) -> bool {
    one.is_some_and(|s| s.token == Token::Sign(is))
}

/// A name that may be the one of a table or a column.
fn name(one: Option<&Spanned>) -> Option<&str> {
    match &one?.token {
        Token::Quoted(name) => Some(name),
        Token::Word(name) => {
            let starts = name.starts_with(|c: char| c.is_alphabetic() || c == '_');
            (starts && !WORDS.contains(&name.as_str())).then_some(name)
        }
        _ => None,
    }
}

fn is_asked(column: &str) -> bool {
    !column.contains(HOLE) && !ALWAYS_THERE.contains(&column)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `orders: id total | note`, what is written behind the line.
    fn asked(text: &str) -> Vec<String> {
        let one = |a: Asked| {
            let list = |of: BTreeSet<String>| of.into_iter().collect::<Vec<_>>().join(" ");
            let (reads, writes) = (list(a.reads), list(a.writes));
            match writes.is_empty() {
                true => format!("{}: {reads}", a.table),
                false => format!("{}: {reads} | {writes}", a.table),
            }
        };
        let read = read(text, &how(&BTreeSet::new()));
        let mut found: Vec<String> = read.asked.into_iter().map(one).collect();
        found.extend(read.one_of.iter().map(|ask| {
            let of: Vec<String> = ask.of.iter().map(ToString::to_string).collect();
            let mark = if ask.is_open { "?" } else { "" };
            format!("{}{mark} of {}", ask.name, of.join(", "))
        }));
        found
    }

    fn how(rows: &BTreeSet<String>) -> How<'_> {
        How {
            rows,
            is_part: false,
            quotes_texts: false,
        }
    }

    #[test]
    fn a_column_belongs_to_the_table_that_its_other_name_stands_for() {
        let text = "SELECT o.id, l.\"unitPrice\" AS p, count(*) FROM users, orders o
            LEFT JOIN shop.lines AS l ON l.order_id = o.id
            WHERE users.email = 'a.b' AND extract(year from o.made_at) = 1";
        assert_eq!(
            asked(text),
            [
                "orders: id made_at",
                "users: email",
                "shop.lines: order_id unitPrice"
            ]
        );
    }

    #[test]
    fn a_plain_name_counts_where_there_is_one_table() {
        assert_eq!(
            asked("select id, total as t, now() from orders where state = 'x' and (note is null or no > 1) group by day order by t, made_at desc limit 5"),
            ["orders: day id made_at no note state total"]
        );
        assert_eq!(
            asked("select id from orders, users where total > 1"),
            [
                "orders: ",
                "users: ",
                "id of orders, users",
                "total of orders, users"
            ]
        );
        assert_eq!(
            asked("select id from orders where hole__ and total > 1"),
            ["orders: id total"]
        );
        assert_eq!(
            asked("select id from orders where total > hole__"),
            ["orders: id total"]
        );
    }

    #[test]
    fn what_is_written_is_told_apart() {
        assert_eq!(
            asked("insert into orders (id, \"dueOn\") values (1, now()) on conflict (id) do update set total = excluded.total returning note"),
            ["orders: id note total | dueOn id", "orders:  | total"]
        );
        assert_eq!(
            asked("update orders o set total = (select max(l.no) from lines l), note = 'a' where o.id = 1"),
            ["lines: no", "orders: id | note total"]
        );
        assert_eq!(
            asked("delete from orders where id in (select id from orders where total < 1)"),
            ["orders: id total"]
        );
    }

    #[test]
    fn rows_that_are_no_table_are_left_alone() {
        for text in [
            "with latest as (select 1 as no) select latest.no, l.x from latest l",
            "select x.id from (select 1 as id) x",
            "select id from unnest(array[1]) as t(id)",
            "select a.attname from pg_attribute a",
            "select t.id from hole__ t",
            "Select a plan from the list",
        ] {
            assert!(asked(text).is_empty() || !is_statement(text), "{text}");
        }
        let both = "with new as (insert into orders (id) values (1) returning id) select new.nope from new";
        assert_eq!(asked(both), ["orders: id | id"]);
    }

    #[test]
    fn a_sentence_is_no_statement() {
        assert!(!is_statement("Select a plan from the list"));
        assert!(!is_statement("select a plan"));
        assert!(is_statement("\n -- all\n SELECT 1 FROM a"));
        assert!(is_statement("with a as (select 1) select 2"));
    }
}
