//! Which table each name of a statement belongs to.
//!
//! Every `select` has the rows of its own `from`, and those of the statements around it. A name
//! without a table is one of theirs: a column of a table, a name that a `with` or a query in
//! brackets gives, or another name from the list of the `select`.

mod changes;
mod names;
mod signs;
mod sources;

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use camerata_api_types::app_database::{Does, Name, DEFAULT_SCHEMA};

use super::statement::HOLE;
use super::words::{ALWAYS_THERE, BEHIND_A_SOURCE, JOINS, OF_A_TYPE, UNITS, WITH_A_UNIT, WORDS};
use crate::app_database::sql_files::tokens::{Spanned, Token};

/// A name that a statement asks one of some tables for.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Ask {
    pub(super) name: String,
    /// The closest one first.
    pub(super) of: Vec<Name>,
    /// Whether it may also be something that the text does not show.
    pub(super) is_open: bool,
}

/// What a statement writes into one table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Written {
    pub(super) table: Name,
    pub(super) does: Does,
    pub(super) columns: BTreeSet<String>,
    /// It makes new rows, and `columns` are all that they get.
    pub(super) adds_rows: bool,
    /// The columns of `on conflict (...)`.
    pub(super) conflict: BTreeSet<String>,
}

/// What stands in a statement.
#[derive(Debug, Default)]
pub(super) struct Asks {
    pub(super) tables: BTreeSet<Name>,
    pub(super) asks: BTreeSet<Ask>,
    pub(super) written: Vec<Written>,
    /// Whether names in it are put in while the code runs, so that nobody sees them here.
    pub(super) has_open_parts: bool,
    /// Names of rows that the statement itself gives, and that those rows don't have.
    pub(super) not_given: BTreeSet<String>,
    /// What else of it nobody compared, in words.
    pub(super) not_compared: BTreeSet<&'static str>,
}

/// The columns that some rows have.
#[derive(Debug, Clone, Default)]
struct Columns {
    names: BTreeSet<String>,
    /// All columns of these tables.
    of: Vec<Name>,
    /// Whether there may be more.
    is_open: bool,
}

impl Columns {
    fn open() -> Self {
        Columns {
            is_open: true,
            ..Columns::default()
        }
    }

    fn table(name: Name) -> Self {
        Columns {
            of: vec![name],
            ..Columns::default()
        }
    }

    fn add(&mut self, other: &Columns) {
        self.names.extend(other.names.iter().cloned());
        self.of.extend(other.of.iter().cloned());
        self.is_open |= other.is_open;
    }
}

/// The rows that one part of a `from` gives, and the name they go by.
#[derive(Debug, Clone)]
struct Source {
    by: String,
    columns: Columns,
}

/// What the names in one part of a statement may stand for.
#[derive(Default)]
struct Scope<'p> {
    up: Option<&'p Scope<'p>>,
    sources: Vec<Source>,
    /// Names that the list of the `select` gives.
    given: BTreeSet<String>,
    /// Whether more sources may be put in while the code runs.
    is_open: bool,
}

/// The rows that a `with` names.
type Named = BTreeMap<String, Columns>;

/// How names from the list of the `select` count in a part of it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Given {
    No,
    /// PostgreSQL doesn't take them there, and SQLite does.
    Perhaps,
    Yes,
}

pub(super) struct Reader<'t> {
    pub(super) all: &'t [Spanned],
    /// The text that the tokens are of.
    pub(super) text: &'t str,
    /// Names that other texts of the file give to rows.
    pub(super) rows: &'t BTreeSet<String>,
    /// The text goes into another statement, whose tables it does not show.
    pub(super) is_part: bool,
    /// Whether `"open"` may be a text, as MySQL and SQLite read it.
    pub(super) quotes_texts: bool,
    pub(super) found: Asks,
}

impl<'t> Reader<'t> {
    pub(super) fn read(mut self) -> Asks {
        self.query(0..self.all.len(), &Named::new(), None);
        if self.found.has_open_parts || self.is_part {
            // The part that is put in may give them.
            self.found.not_given.clear();
        }
        self.found
    }

    /// One query or statement. Gives the columns of its rows.
    fn query(&mut self, range: Range<usize>, named: &Named, up: Option<&Scope<'_>>) -> Columns {
        let Range { start, end } = range;
        if start >= end {
            return Columns::open();
        }
        let is_set = |i: usize| self.is(i, &["union", "intersect", "except"]);
        // `with ... select ... union ...`: the names count for all parts. An `insert` has its query
        // inside.
        if !self.is(start, &["with", "insert", "replace"]) {
            if let Some(at) = self.next(start..end, is_set) {
                let first = self.query(start..at, named, up);
                let mut next = at + 1;
                next += usize::from(self.is(next, &["all", "distinct"]));
                return self.united(first, next..end, named, up);
            }
        }
        if self.is_sign(start, '(') {
            let close = self.close(start, end);
            return self.query(start + 1..close, named, up);
        }
        match self.word(start) {
            Some("with") => self.with(start + 1..end, named, up),
            Some("select") => self.select(start + 1..end, named, up, &BTreeSet::new()),
            Some("values") => {
                self.expression(start + 1..end, &scope_in(up), named, Given::No);
                Columns::open()
            }
            Some("insert" | "replace") => self.insert(start + 1..end, named, up),
            Some("update") => self.update(start + 1..end, named, up),
            Some("delete") => self.delete(start + 1..end, named, up),
            Some("merge") => self.merge(start + 1..end),
            _ => Columns::open(),
        }
    }

    /// The part behind a `union`. What the last one sorts by are names of the first one.
    fn united(
        &mut self,
        first: Columns,
        range: Range<usize>,
        named: &Named,
        up: Option<&Scope<'_>>,
    ) -> Columns {
        let is_set = |i: usize| self.is(i, &["union", "intersect", "except"]);
        let is_last = self.next(range.clone(), is_set).is_none();
        if is_last && self.is(range.start, &["select"]) {
            self.select(range.start + 1..range.end, named, up, &first.names);
        } else {
            let end = self.next(range.clone(), is_set).unwrap_or(range.end);
            self.query(range.start..end, named, up);
            if end < range.end {
                let mut next = end + 1;
                next += usize::from(self.is(next, &["all", "distinct"]));
                return self.united(first, next..range.end, named, up);
            }
        }
        first
    }

    /// `latest (id) as materialized (select ...), more as (...) select ...`
    fn with(&mut self, range: Range<usize>, named: &Named, up: Option<&Scope<'_>>) -> Columns {
        let mut named = named.clone();
        let Range { start, end } = range;
        let mut at = start + usize::from(self.is(start, &["recursive"]));
        let is_recursive = at > start;
        while at < end {
            if self.is_hole(at) {
                // `with ${rows} select`: which names it gives is not known.
                self.found.has_open_parts = true;
                at += 1;
            } else if let Some(name) = self.any_name(at) {
                let mut own = None;
                at += 1;
                if self.is_sign(at, '(') {
                    let close = self.close(at, end);
                    own = Some(self.names_in(at + 1..close));
                    at = close + 1;
                }
                at += usize::from(self.is(at, &["as"]));
                while self.is(at, &["not", "materialized"]) {
                    at += 1;
                }
                if !self.is_sign(at, '(') {
                    return self.query(at..end, &named, up);
                }
                let close = self.close(at, end);
                if is_recursive {
                    let before = own.clone().unwrap_or_else(Columns::open);
                    named.insert(name.to_string(), before);
                }
                let columns = self.query(at + 1..close, &named, up);
                named.insert(name.to_string(), own.unwrap_or(columns));
                at = close + 1;
            } else {
                return Columns::open();
            }
            if !self.is_sign(at, ',') {
                break;
            }
            at += 1;
        }
        self.query(at..end, &named, up)
    }

    /// `a, b` or `a int, b text`, the names that rows get.
    fn names_in(&self, range: Range<usize>) -> Columns {
        let parts = self.listed(range);
        let names = parts.iter().filter_map(|part| self.any_name(part.start));
        let names: BTreeSet<String> = names.map(str::to_string).collect();
        Columns {
            is_open: names.iter().any(|name| name.contains(HOLE)),
            names,
            of: Vec::new(),
        }
    }

    fn select(
        &mut self,
        range: Range<usize>,
        named: &Named,
        up: Option<&Scope<'_>>,
        given: &BTreeSet<String>,
    ) -> Columns {
        let end = range.end;
        let mut start = range.start;
        let mut scope = scope_in(up);
        scope.given.clone_from(given);
        let mut on = None;
        start += usize::from(self.is(start, &["all"]));
        if self.is(start, &["distinct"]) {
            start += 1;
            if self.is(start, &["on"]) && self.is_sign(start + 1, '(') {
                let close = self.close(start + 1, end);
                on = Some(start + 2..close);
                start = close + 1;
            }
        }
        if self.is(start, &["top"]) {
            start += 2;
        }
        let list_end = self.clause(start..end).unwrap_or(end);
        let items = self.listed(start..list_end);
        // The parts behind the list, each up to the next one.
        let mut parts = Vec::new();
        let mut at = list_end;
        while at < end {
            let next = self.clause(at + 1..end).unwrap_or(end);
            parts.push(at..next);
            at = next;
        }
        for part in &parts {
            if self.is(part.start, &["from"]) {
                self.sources(part.start + 1..part.end, &mut scope, named);
            }
        }
        let mut columns = Columns::default();
        for item in items {
            let (value, name) = self.item(item);
            if let Some(name) = &name {
                scope.given.insert(name.to_string());
            }
            self.item_columns(value.clone(), name, &scope, &mut columns);
            self.expression(value, &scope, named, Given::No);
        }
        if let Some(on) = on {
            self.expression(on, &scope, named, Given::Yes);
        }
        for part in parts {
            let inside = part.start + 1..part.end;
            match self.word(part.start) {
                Some("where") => self.expression(inside, &scope, named, Given::Perhaps),
                Some("group" | "order" | "having" | "limit" | "offset" | "window") => {
                    self.expression(inside, &scope, named, Given::Yes);
                }
                _ => {}
            }
        }
        columns
    }

    /// Where the next part of a `select` begins.
    fn clause(&self, range: Range<usize>) -> Option<usize> {
        self.next(range, |i| match self.word(i) {
            // `a is distinct from b`
            Some("from") => !self.before(i, &["distinct"]),
            Some("where" | "having" | "limit" | "offset" | "fetch" | "returning") => true,
            // `within group (order by a)`
            Some("group") => !self.before(i, &["within"]),
            Some("order") => self.is(i + 1, &["by"]) || self.is_hole(i + 1),
            Some("into") => true,
            Some("window") => self.is(i + 2, &["as"]),
            Some("for") => self.is(i + 1, &["update", "share", "no", "key"]),
            _ => false,
        })
    }

    /// One part of a list: its value, and the other name that it gives, with or without `as`.
    fn item(&self, item: Range<usize>) -> (Range<usize>, Option<&'t str>) {
        let Range { start, end } = item;
        let last = end - 1;
        if end - start < 2 {
            return (item, None);
        }
        if self.is(last - 1, &["as"]) {
            return (start..last - 1, self.any_name(last));
        }
        let Some(name) = self.name(last).filter(|_| !self.is_hole(last)) else {
            return (item, None);
        };
        // Where a value ends, another name may follow.
        let ends = match &self.all[last - 1].token {
            Token::Quoted(_) | Token::Text => true,
            Token::Sign(sign) => matches!(sign, ')' | ']' | '?'),
            Token::Word(word) => {
                let is_value = ["end", "null", "true", "false"].contains(&word.as_str());
                // `now() at time zone tz`
                let is_a_word = last - 1 > start && self.is_a_word(last - 1);
                let is_name = !WORDS.contains(&word.as_str()) && !is_a_word;
                is_value || is_name || word.starts_with("current_")
            }
        };
        // `interval 1 day`, and the words of a type.
        let is_unit = self.before(last - 1, &["interval"]);
        let mut casts = (start..last).filter(|i| self.is_cast(*i));
        let is_type = casts.any(|i| self.type_end(i + 2, end) > last);
        match ends && !is_unit && !is_type {
            true => (start..last, Some(name)),
            false => (item, None),
        }
    }

    /// What one part of the list adds to the columns of the rows.
    fn item_columns(
        &self,
        value: Range<usize>,
        name: Option<&str>,
        scope: &Scope<'_>,
        columns: &mut Columns,
    ) {
        if let Some(name) = name {
            columns.names.insert(name.to_string());
            return;
        }
        let Range { start, end } = value;
        if self.is_sign(end - 1, '*') && end - start != 2 {
            let by = (end - start > 2).then(|| self.any_name(end - 3)).flatten();
            let own = scope
                .sources
                .iter()
                .filter(|s| by.is_none_or(|by| by == s.by));
            let mut is_known = false;
            for source in own {
                columns.add(&source.columns);
                is_known = true;
            }
            columns.is_open |= scope.is_open || !is_known;
            return;
        }
        let mut last = start;
        while self.is_sign(last + 1, '.') && last + 2 < end {
            last += 2;
        }
        let is_whole = last + 1 == end || self.is_sign(last + 1, '(') || self.is_cast(last + 1);
        match self.any_name(last).filter(|_| is_whole) {
            Some(name) if !name.contains(HOLE) => {
                columns.names.insert(name.to_string());
            }
            _ => columns.is_open = true,
        }
    }
}

fn scope_in<'p>(up: Option<&'p Scope<'p>>) -> Scope<'p> {
    Scope {
        up,
        ..Scope::default()
    }
}

/// Whether the name of what is put in behind the sources says that it brings none: `${where}`.
fn is_behind_the_sources(hole: &str) -> bool {
    let rest = hole.replace(HOLE, "");
    ["where", "cond", "filter", "order", "sort", "limit", "group"]
        .iter()
        .any(|word| rest.contains(word))
}
