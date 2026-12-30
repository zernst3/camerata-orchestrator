//! The rows that a query takes: tables, joins and queries in brackets.

use std::ops::Range;

use super::*;

impl<'t> Reader<'t> {
    /// The sources of a `from`, with the conditions between them.
    pub(super) fn sources(&mut self, range: Range<usize>, scope: &mut Scope<'_>, named: &Named) {
        let end = range.end;
        let mut at = range.start;
        let mut conditions = Vec::new();
        while at < end {
            let is_between = self.is_sign(at, ',')
                || self.is(at, &["lateral", "only", "table", "apply"])
                || self.is_join(at);
            if is_between {
                at += 1;
                continue;
            }
            let next = |from: usize| {
                let is_next = |i: usize| self.is_sign(i, ',') || self.is_join(i);
                self.next(from..end, is_next).unwrap_or(end)
            };
            if self.is(at, &["on"]) {
                let next = next(at + 1);
                conditions.push(at + 1..next);
                at = next;
                continue;
            }
            if self.is(at, &["using"]) && self.is_sign(at + 1, '(') {
                let close = self.close(at + 1, end);
                for i in at + 2..close {
                    if let Some(name) = self.name(i) {
                        self.ask(scope, name, false);
                    }
                }
                at = close + 1;
                continue;
            }
            let is_first = at == range.start;
            let after_a_join = at > range.start
                && (self.is_sign(at - 1, ',')
                    || self.is(at - 1, JOINS)
                    || self.is(at - 1, &["lateral", "only", "table", "apply"]));
            if !is_first && !after_a_join {
                // Something behind a source: `tablesample`, `force index (a)`, a part that is put in.
                if self.is_hole(at) {
                    self.found.has_open_parts = true;
                    scope.is_open |= !is_behind_the_sources(self.any_name(at).unwrap_or_default());
                }
                at = match self.is_sign(at, '(') {
                    true => self.close(at, end) + 1,
                    false => at + 1,
                };
                continue;
            }
            at = self.source(at..end, scope, named);
        }
        for condition in conditions {
            self.expression(condition, scope, named, Given::No);
        }
    }

    /// `left(name, 3)` is a function.
    pub(super) fn is_join(&self, i: usize) -> bool {
        let is_function = self.is(i, &["left", "right"]) && self.is_sign(i + 1, '(');
        self.is(i, JOINS) && !is_function
    }

    /// One source of rows. Gives where it ends.
    pub(super) fn source(
        &mut self,
        range: Range<usize>,
        scope: &mut Scope<'_>,
        named: &Named,
    ) -> usize {
        let Range { start: at, end } = range;
        let (mut own, mut columns, mut next) = (None, Columns::open(), at + 1);
        if self.is_sign(at, '(') {
            let close = self.close(at, end);
            next = close + 1;
            if self.is_query(at + 1) {
                columns = self.query(at + 1..close, named, Some(scope));
            } else {
                // `from (orders join lines on ...)`
                self.sources(at + 1..close, scope, named);
                return next;
            }
        } else if let Some(first) = self.name(at) {
            let (table, after) = match (self.is_sign(at + 1, '.'), self.any_name(at + 2)) {
                (true, Some(second)) => (Name::new(first, second), at + 3),
                _ => (Name::new(DEFAULT_SCHEMA, first), at + 1),
            };
            own = Some(table.name.clone());
            next = after;
            if self.is_sign(after, '(') && after < end {
                let close = self.close(after, end);
                // `json_table(extra, '$[*]' columns (a int path '$.a'))` has words of its own.
                let is_with_columns = matches!(first, "json_table" | "xmltable" | "openjson");
                let value = self.next(after + 1..close, |i| self.is_sign(i, ','));
                let value = value.filter(|_| is_with_columns).unwrap_or(close);
                self.expression(after + 1..value, scope, named, Given::No);
                next = close + 1;
                if self.is(next, &["with"]) && self.is(next + 1, &["ordinality"]) {
                    next += 2;
                }
            } else {
                columns = self.rows_of(table, named);
            }
        }
        next += usize::from(self.is(next, &["as"]));
        let other = self
            .name(next)
            .filter(|_| next < end && !self.is_hole(next) && !self.is(next, BEHIND_A_SOURCE));
        if let Some(other) = other {
            own = Some(other.to_string());
            next += 1;
        }
        // `made(day, no)`, `x(id int, note text)`
        if self.is_sign(next, '(') && next < end && (other.is_some() || self.before(next, &["as"]))
        {
            let close = self.close(next, end);
            columns = self.names_in(next + 1..close);
            next = close + 1;
        }
        scope.sources.push(Source {
            by: own.unwrap_or_default(),
            columns,
        });
        next
    }

    /// The columns of what a `from` names.
    pub(super) fn rows_of(&mut self, table: Name, named: &Named) -> Columns {
        if table.schema.contains(HOLE) || table.name.contains(HOLE) {
            self.found.has_open_parts = true;
            return Columns::open();
        }
        let is_plain = table.schema == DEFAULT_SCHEMA;
        if let Some(columns) = named.get(&table.name).filter(|_| is_plain) {
            return columns.clone();
        }
        let is_of_the_system = matches!(table.schema.as_str(), "information_schema" | "pg_catalog")
            || table.name.starts_with("pg_")
            || table.name.starts_with("sqlite_")
            || table.name.starts_with("pragma_");
        if is_of_the_system || (is_plain && self.rows.contains(&table.name)) {
            return Columns::open();
        }
        self.found.tables.insert(table.clone());
        Columns::table(table)
    }

    /// The table that a statement writes to, with its other name. Gives where they end.
    pub(super) fn target(&mut self, at: usize, end: usize) -> Option<(Name, Source, usize)> {
        let at = at + usize::from(self.is(at, &["only"]));
        let first = self.name(at)?;
        let (table, mut next) = match self.is_sign(at + 1, '.') {
            true => (Name::new(first, self.any_name(at + 2)?), at + 3),
            false => (Name::new(DEFAULT_SCHEMA, first), at + 1),
        };
        let columns = self.rows_of(table.clone(), &Named::new());
        let has_as = self.is(next, &["as"]);
        next += usize::from(has_as);
        let mut by = table.name.clone();
        let other = self
            .name(next)
            .filter(|_| next < end && !self.is_hole(next));
        if let Some(other) = other {
            by = other.to_string();
            next += 1;
        }
        Some((table, Source { by, columns }, next))
    }
}
