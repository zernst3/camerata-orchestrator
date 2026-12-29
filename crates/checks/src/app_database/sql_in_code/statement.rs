//! The tables and columns that one SQL statement in the code asks for.
//!
//! Only names whose table is clear count: `o.total` with `orders o`, the columns of an `INSERT` and
//! of a `SET`, and a plain `total` where the statement is about one table alone.

use std::collections::{BTreeMap, BTreeSet};

use camerata_api_types::app_database::{Does, Name, DEFAULT_SCHEMA};

use crate::app_database::sql_files::tokens::{listed, tokens, Spanned, Token};

/// Stands for something that is put into the text while it runs.
pub(super) const HOLE: &str = "hole__";

/// Whether SQL gives the word a meaning of its own.
pub(super) fn has_a_meaning(small: &str) -> bool {
    WORDS.contains(&small) || STARTS.contains(&small)
}

/// Words that begin a statement or a part of one.
const STARTS: &[&str] = &["delete", "duplicate", "insert", "key"];

/// What a statement asks of one table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Asked {
    pub(super) table: Name,
    pub(super) does: Does,
    pub(super) reads: BTreeSet<String>,
    pub(super) writes: BTreeSet<String>,
}

/// Words that no table and no column has as its name without quotes, or that follow one.
const WORDS: &[&str] = &[
    "all",
    "and",
    "any",
    "as",
    "asc",
    "between",
    "by",
    "case",
    "cast",
    "collate",
    "conflict",
    "cross",
    "current_date",
    "current_time",
    "current_timestamp",
    "default",
    "desc",
    "distinct",
    "do",
    "else",
    "end",
    "except",
    "exists",
    "false",
    "fetch",
    "filter",
    "final",
    "first",
    "following",
    "for",
    "force",
    "from",
    "full",
    "group",
    "having",
    "ignore",
    "ilike",
    "in",
    "index",
    "inner",
    "intersect",
    "interval",
    "into",
    "is",
    "isnull",
    "join",
    "last",
    "lateral",
    "left",
    "like",
    "limit",
    "localtime",
    "localtimestamp",
    "natural",
    "not",
    "nothing",
    "notnull",
    "null",
    "nulls",
    "offset",
    "on",
    "only",
    "or",
    "order",
    "outer",
    "over",
    "overlaps",
    "partition",
    "preceding",
    "prewhere",
    "returning",
    "right",
    "row",
    "rows",
    "sample",
    "select",
    "set",
    "similar",
    "skip",
    "some",
    "straight_join",
    "table",
    "tablesample",
    "then",
    "to",
    "top",
    "true",
    "unbounded",
    "union",
    "update",
    "use",
    "using",
    "values",
    "when",
    "where",
    "window",
    "with",
    "within",
];

/// Columns that every table has.
const ALWAYS_THERE: &[&str] = &[
    "ctid", "oid", "rowid", "tableoid", "xmin", "xmax", "cmin", "cmax", "rank", "_rowid_",
];

/// Functions with a `from` of their own: `extract(epoch from created_at)`.
const WITH_FROM: &[&str] = &["extract", "substring", "trim", "overlay", "position"];

/// The names that `with latest as (...)` gives its rows, anywhere in the text.
pub(super) fn named_rows(text: &str) -> BTreeSet<String> {
    let text = without_comments(text);
    let mut statement = Statement {
        all: &tokens(&text),
        used: Vec::new(),
        rows: BTreeSet::new(),
        has_rows: false,
        is_clear: true,
    };
    statement.named_rows();
    statement.rows
}

/// What the statements of `text` ask for. `rows`: names that a statement around it gives to rows.
/// `is_part`: the text goes into another statement, whose tables it does not show.
pub(super) fn read(text: &str, rows: &BTreeSet<String>, is_part: bool) -> Vec<Asked> {
    let text = without_comments(text);
    let all = tokens(&text);
    let statements = all.split(|s| s.token == Token::Sign(';'));
    statements
        .flat_map(|s| Statement::read(s, rows, is_part))
        .collect()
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
            "insert" | "replace" => has("into"),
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

/// A table in the statement, with the name that its columns are asked for by.
struct Used {
    table: Name,
    by: String,
    does: Does,
    /// The first token behind it and its other name.
    end: usize,
}

struct Statement<'t> {
    all: &'t [Spanned],
    used: Vec<Used>,
    /// Names of rows that are no table: a `WITH` query, a query in brackets, a function.
    rows: BTreeSet<String>,
    /// Whether this statement gives such a name itself.
    has_rows: bool,
    /// Whether every source of rows is a table that the text shows.
    is_clear: bool,
}

impl<'t> Statement<'t> {
    fn read(all: &'t [Spanned], rows: &BTreeSet<String>, is_part: bool) -> Vec<Asked> {
        let first = all.iter().find(|s| s.token != Token::Sign('('));
        if !matches!(
            word(first),
            Some("select" | "insert" | "update" | "delete" | "with" | "replace")
        ) {
            return Vec::new();
        }
        let mut statement = Statement {
            all,
            used: Vec::new(),
            // A column of one table alone is one also when another text names rows.
            rows: rows.clone(),
            has_rows: false,
            is_clear: !is_part,
        };
        statement.named_rows();
        statement.tables();
        statement.asked()
    }

    fn add_rows(&mut self, name: String) {
        self.rows.insert(name);
        self.has_rows = true;
    }

    fn at(&self, i: usize) -> Option<&'t Spanned> {
        self.all.get(i)
    }

    fn before(&self, i: usize) -> Option<&'t Spanned> {
        self.all.get(i.checked_sub(1)?)
    }

    /// Where the bracket that opens at `open` closes.
    fn close(&self, open: usize) -> usize {
        let mut depth = 0usize;
        for (i, one) in self.all.iter().enumerate().skip(open) {
            match one.token {
                Token::Sign('(') => depth += 1,
                Token::Sign(')') => depth = depth.saturating_sub(1),
                _ => {}
            }
            if depth == 0 {
                return i;
            }
        }
        self.all.len()
    }

    /// `with latest as (`, `with latest (id) as materialized (`
    fn named_rows(&mut self) {
        for i in 0..self.all.len() {
            let after_group = match is_sign(self.at(i + 1), '(') {
                true => self.close(i + 1) + 1,
                false => i + 1,
            };
            if !is_word(self.at(after_group), "as") {
                continue;
            }
            let mut at = after_group + 1;
            while matches!(word(self.at(at)), Some("not" | "materialized")) {
                at += 1;
            }
            // A piece of the text may begin with the name: `filtered as (select`.
            let is_query = matches!(
                word(self.at(at + 1)),
                Some("select" | "with" | "values" | "insert" | "update" | "delete")
            );
            let is_first = matches!(word(self.before(i)), Some("with" | "recursive"))
                || is_sign(self.before(i), ',')
                || is_query;
            if let (true, true, Some(name)) =
                (is_first, is_sign(self.at(at), '('), name(self.at(i)))
            {
                self.add_rows(name.to_string());
            }
        }
    }

    fn tables(&mut self) {
        // For each open bracket, whether a `from` in it belongs to a function.
        let mut own_from = Vec::new();
        for i in 0..self.all.len() {
            let one = self.at(i);
            if is_sign(one, '(') {
                let of = word(self.before(i));
                own_from.push(of.is_some_and(|w| WITH_FROM.contains(&w)));
                continue;
            }
            if is_sign(one, ')') {
                own_from.pop();
                // `(select ...) as latest`
                let at = i + 1 + usize::from(is_word(self.at(i + 1), "as"));
                if let Some(name) = name(self.at(at)) {
                    self.add_rows(name.to_string());
                }
                continue;
            }
            let is_own = own_from.last() == Some(&true);
            let starts = i == 0 || is_sign(self.before(i), '(') || is_sign(self.before(i), ')');
            match word(one) {
                Some("from") if !is_own && !is_word(self.before(i), "distinct") => {
                    let does = match is_word(self.before(i), "delete") {
                        true => Does::Delete,
                        false => Does::Read,
                    };
                    self.sources(i + 1, does);
                }
                Some("join" | "straight_join") => self.sources(i + 1, Does::Read),
                Some("using") if !is_sign(self.at(i + 1), '(') => {
                    self.sources(i + 1, Does::Read);
                }
                Some("into") => self.sources(i + 1, Does::Insert),
                Some("update") if starts => self.sources(i + 1, Does::Update),
                _ => {}
            }
        }
    }

    /// The tables from `at` on, with commas between them.
    fn sources(&mut self, mut at: usize, does: Does) {
        loop {
            at = match self.source(at, does) {
                Some(end) => end,
                None => return,
            };
            if does != Does::Read || !is_sign(self.at(at), ',') {
                return;
            }
            at += 1;
        }
    }

    /// One table. Gives where it ends.
    fn source(&mut self, mut at: usize, does: Does) -> Option<usize> {
        while matches!(word(self.at(at)), Some("only" | "lateral" | "table")) {
            at += 1;
        }
        if is_sign(self.at(at), '(') {
            let inside = self.at(at + 1);
            let is_query = matches!(word(inside), Some("select" | "with" | "values"));
            // `from (orders join lines on ...)`
            if !is_query {
                self.source(at + 1, does);
            }
            self.is_clear &= !is_word(inside, "values");
            let end = self.close(at) + 1;
            let end = end + usize::from(is_word(self.at(end), "as"));
            return Some(end + usize::from(name(self.at(end)).is_some()));
        }
        let Some(first) = name(self.at(at)) else {
            self.is_clear = false;
            return None;
        };
        let (table, end) = match (is_sign(self.at(at + 1), '.'), self.at(at + 2)) {
            (true, second) => (Name::new(first, name(second)?), at + 3),
            (false, _) => (Name::new(DEFAULT_SCHEMA, first), at + 1),
        };
        let is_function = is_sign(self.at(end), '(') && does != Does::Insert;
        if is_function {
            self.is_clear = false;
            let end = self.close(end) + 1;
            let end = end + usize::from(is_word(self.at(end), "as"));
            if let Some(name) = name(self.at(end)) {
                self.add_rows(name.to_string());
                return Some(end + 1);
            }
            return Some(end);
        }
        let is_built = table.schema.contains(HOLE) || table.name.contains(HOLE);
        // `orders${more}` may be any table.
        let has_other = usize::from(is_word(self.at(end), "as"));
        let other = name(self.at(end + has_other)).filter(|n| !n.contains(HOLE));
        let end = match other {
            Some(_) => end + has_other + 1,
            None => end,
        };
        let is_row = table.schema == DEFAULT_SCHEMA && self.rows.contains(&table.name);
        let is_of_the_system = matches!(table.schema.as_str(), "information_schema" | "pg_catalog")
            || table.name.starts_with("pg_")
            || table.name.starts_with("sqlite_");
        if is_built || is_row || is_of_the_system {
            self.is_clear = false;
            self.add_rows(other.unwrap_or(&table.name).to_string());
            return Some(end);
        }
        self.used.push(Used {
            by: other.unwrap_or(&table.name).to_string(),
            table,
            does,
            end,
        });
        Some(end)
    }

    fn asked(self) -> Vec<Asked> {
        let mut by_table: BTreeMap<Name, Asked> = BTreeMap::new();
        for used in &self.used {
            let asked = by_table.entry(used.table.clone()).or_insert_with(|| Asked {
                table: used.table.clone(),
                does: used.does,
                reads: BTreeSet::new(),
                writes: BTreeSet::new(),
            });
            if used.does != Does::Read {
                asked.does = used.does;
            }
        }
        let mut read = |table: &Name, column: &str| {
            if let Some(asked) = by_table.get_mut(table).filter(|_| is_asked(column)) {
                asked.reads.insert(column.to_string());
            }
        };
        for (i, _) in self.all.iter().enumerate() {
            if let Some((table, column)) = self.with_its_table(i) {
                read(table, column);
            }
        }
        for column in self.alone() {
            let first = self.used.first();
            if let Some(first) = first {
                read(&first.table, column);
            }
        }
        for used in &self.used {
            let written = match used.does {
                Does::Insert => self.inserted(used.end),
                Does::Update => self.set(used.end),
                _ => continue,
            };
            if let Some(asked) = by_table.get_mut(&used.table) {
                let written = written.into_iter().filter(|c| is_asked(c));
                asked.writes.extend(written.map(str::to_string));
            }
        }
        by_table.into_values().collect()
    }

    /// `o.total`, where one table alone goes by `o`.
    fn with_its_table(&self, i: usize) -> Option<(&Name, &str)> {
        let by = name(self.at(i))?;
        if !is_sign(self.at(i + 1), '.') || is_sign(self.before(i), ':') {
            return None;
        }
        let second = name(self.at(i + 2))?;
        if is_sign(self.at(i + 3), '(') {
            return None;
        }
        // `shop.orders.total`
        if is_sign(self.at(i + 3), '.') {
            let column = name(self.at(i + 4)).filter(|_| !is_sign(self.at(i + 5), '('))?;
            let full = Name::new(by, second);
            let used = self.used.iter().find(|u| u.table == full)?;
            return Some((&used.table, column));
        }
        if is_sign(self.before(i), '.') || self.rows.contains(by) {
            return None;
        }
        // The table itself: `from shop.orders`.
        let is_table = |u: &Used| u.table.schema == by && u.table.name == second;
        if self.used.iter().any(is_table) {
            return None;
        }
        let of: BTreeSet<&Name> = match by {
            "excluded" => {
                let new = self.used.iter().filter(|u| u.does == Does::Insert);
                new.map(|u| &u.table).collect()
            }
            _ => {
                let own = self.used.iter().filter(|u| u.by == by);
                own.map(|u| &u.table).collect()
            }
        };
        let mut of = of.into_iter();
        of.next()
            .filter(|_| of.next().is_none())
            .map(|table| (table, second))
    }

    /// Names without a table, where the whole statement is about one.
    fn alone(&self) -> Vec<&str> {
        let tables: BTreeSet<&Name> = self.used.iter().map(|u| &u.table).collect();
        if !self.is_clear || tables.len() != 1 || self.has_rows || !self.only_values() {
            return Vec::new();
        }
        let mut given: BTreeSet<&str> = BTreeSet::new();
        for i in 0..self.all.len() {
            if is_word(self.before(i), "as") {
                given.extend(name(self.at(i)));
            }
        }
        let mut found = Vec::new();
        for i in 0..self.all.len() {
            let Some(column) = name(self.at(i)) else {
                continue;
            };
            let next = self.at(i + 1);
            let is_whole = !is_sign(next, '.') && !is_sign(next, '(');
            let is_named = self.used.iter().any(|u| u.by == column);
            if is_whole && !is_named && self.is_a_column(i) && !given.contains(column) {
                found.push(column);
            }
        }
        found
    }

    /// Whether the place of a plain name is one of a column: `where total >`, `order by total`, or
    /// an item of a `select` that is nothing but a name.
    fn is_a_column(&self, i: usize) -> bool {
        let next = self.at(i + 1);
        let is_compared = matches!(
            &next.map(|s| &s.token),
            Some(Token::Sign('=' | '<' | '>' | '!'))
        ) || matches!(
            word(next),
            Some("is" | "in" | "like" | "ilike" | "between" | "not" | "isnull" | "notnull")
        );
        let mut before = i;
        while is_sign(self.before(before), '(') {
            before -= 1;
        }
        let after_a_word = matches!(
            word(self.before(before)),
            Some("where" | "and" | "or" | "not")
        );
        // `any(` and `coalesce(` hold a name too, and what follows `(` there is a value.
        let opens_a_part = before == i || {
            let of = self.before(before);
            matches!(word(of), Some("where" | "and" | "or" | "not"))
        };
        if is_compared && after_a_word && opens_a_part {
            return true;
        }
        let ends = next.is_none()
            || is_sign(next, ',')
            || is_sign(next, ')')
            || is_sign(next, ':')
            || matches!(
                word(next),
                Some("as" | "from" | "asc" | "desc" | "limit" | "nulls" | "order" | "having")
            );
        let depth = |at: usize| {
            let signs = self.all[..at].iter().map(|s| &s.token);
            signs.fold(0i32, |n, t| match t {
                Token::Sign('(') => n + 1,
                Token::Sign(')') => n - 1,
                _ => n,
            })
        };
        // The word that starts the list that the name stands in.
        let own = depth(i);
        let list = (0..i).rev().find(|at| {
            let starts = matches!(
                word(self.at(*at)),
                Some(
                    "select"
                        | "by"
                        | "distinct"
                        | "from"
                        | "where"
                        | "set"
                        | "values"
                        | "on"
                        | "returning"
                        | "limit"
                        | "having"
                        | "over"
                        | "into"
                        | "using"
                        | "conflict"
                )
            );
            starts && depth(*at) == own
        });
        let list = list.filter(|at| {
            let of = word(self.at(*at));
            let is_by = of == Some("by")
                && matches!(
                    word(self.before(*at)),
                    Some("order" | "group" | "partition")
                );
            is_by || matches!(of, Some("select" | "distinct" | "returning"))
        });
        let Some(list) = list else { return false };
        // A bracket that opened between is one of a function.
        let is_first = i == list + 1 || is_sign(self.before(i), ',');
        is_first && ends && (list + 1..i).all(|at| depth(at) >= own)
    }

    /// Whether what is put in while it runs stands only where a value does.
    fn only_values(&self) -> bool {
        (0..self.all.len()).all(|i| {
            let is_hole = match self.at(i).map(|s| &s.token) {
                Some(Token::Word(w) | Token::Quoted(w)) => w.contains(HOLE),
                _ => false,
            };
            let before = self.before(i);
            let is_value = matches!(
                before.map(|s| &s.token),
                Some(Token::Sign(
                    '=' | '<' | '>' | ',' | '(' | '+' | '-' | '*' | '/'
                ))
            ) || matches!(
                word(before),
                Some("limit" | "offset" | "like" | "ilike" | "between" | "and" | "interval" | "in")
            );
            !is_hole || is_value
        })
    }

    /// `(a, b)` behind the table of an `INSERT`.
    fn inserted(&self, at: usize) -> Vec<&'t str> {
        if !is_sign(self.at(at), '(') || word(self.at(at + 1)) == Some("select") {
            return Vec::new();
        }
        let end = self.close(at).min(self.all.len());
        let names = listed(&self.all[at + 1..end]).into_iter();
        names
            .filter(|one| one.len() == 1)
            .filter_map(|one| name(one.first()))
            .collect()
    }

    /// `set a = 1, b = 2`
    fn set(&self, at: usize) -> Vec<&'t str> {
        if !is_word(self.at(at), "set") {
            return Vec::new();
        }
        let mut depth = 0i32;
        let rest = &self.all[at + 1..];
        let end = rest.iter().position(|one| {
            match one.token {
                Token::Sign('(') => depth += 1,
                Token::Sign(')') => depth -= 1,
                _ => {}
            }
            depth < 0
                || depth == 0 && matches!(word(Some(one)), Some("where" | "from" | "returning"))
        });
        let items = listed(&rest[..end.unwrap_or(rest.len())]).into_iter();
        items
            .filter(|one| is_sign(one.get(1), '='))
            .filter_map(|one| name(one.first()))
            .collect()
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
        read(text, &BTreeSet::new(), false)
            .into_iter()
            .map(one)
            .collect()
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
            ["orders: ", "users: "]
        );
        assert_eq!(
            asked("select id from orders where hole__ and total > 1"),
            ["orders: "]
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
            ["orders: note total | dueOn id"]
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
        assert_eq!(asked(both), ["orders:  | id"]);
    }

    #[test]
    fn a_sentence_is_no_statement() {
        assert!(!is_statement("Select a plan from the list"));
        assert!(!is_statement("select a plan"));
        assert!(is_statement("\n -- all\n SELECT 1 FROM a"));
        assert!(is_statement("with a as (select 1) select 2"));
    }
}
