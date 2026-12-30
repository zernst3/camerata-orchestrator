//! `insert`, `update` and `delete`.

use std::ops::Range;

use super::*;

/// Why an `insert` is not whole, and what of a `merge` is not read.
const OTHER_NUMBER: &str = "a new row has another number of values than of columns";
const OF_A_MERGE: &str = "the names of a `merge` are not read";

impl<'t> Reader<'t> {
    /// `merge into orders o using lines l on ...`: only its tables are read.
    pub(super) fn merge(&mut self, range: Range<usize>) -> Columns {
        self.found.not_compared.insert(OF_A_MERGE);
        let end = range.end;
        for i in range {
            if self.is(i, &["into", "using"]) && !self.is_sign(i + 1, '(') {
                self.target(i + 1, end);
            }
        }
        Columns::open()
    }

    pub(super) fn insert(
        &mut self,
        range: Range<usize>,
        named: &Named,
        up: Option<&Scope<'_>>,
    ) -> Columns {
        let end = range.end;
        let Some(into) = self.next(range, |i| self.is(i, &["into"])) else {
            return Columns::open();
        };
        let Some((table, source, mut at)) = self.target(into + 1, end) else {
            self.found.has_open_parts = true;
            // `insert into ${table} (id) select a from b`
            let query = self.next(into + 1..end, |i| self.is(i, &["select", "with"]));
            if let Some(query) = query {
                self.query(query..end, named, up);
            }
            return Columns::open();
        };
        let mut scope = scope_in(up);
        let (mut columns, mut changed) = (BTreeSet::new(), BTreeSet::new());
        // Without a list the values stand in the order of the columns, which nothing compares.
        let mut is_whole = false;
        if self.is_sign(at, '(') && at < end && !self.is_query(at + 1) {
            let close = self.close(at, end);
            is_whole = true;
            for part in self.listed(at + 1..close) {
                match self.any_name(part.start) {
                    Some(name) if part.len() == 1 && !name.contains(HOLE) => {
                        columns.insert(name.to_string());
                    }
                    _ => is_whole = false,
                }
            }
            at = close + 1;
        } else if self.is(at, &["default"]) && self.is(at + 1, &["values"]) {
            is_whole = true;
        }
        let tail = self.next(at..end, |i| {
            self.is(i, &["returning"])
                || (self.is(i, &["on"]) && self.is(i + 1, &["conflict", "duplicate"]))
        });
        let tail = tail.unwrap_or(end);
        if self.is(at, &["set"]) {
            // `insert into orders set id = 1` in MySQL
            is_whole = self.set(at + 1..tail, &table, &scope, named, &mut columns);
        } else if self.is(at, &["values"]) {
            if is_whole && self.has_another_number(at + 1..tail, columns.len()) {
                self.found.not_compared.insert(OTHER_NUMBER);
            }
            self.expression(at + 1..tail, &scope, named, Given::No);
        } else if at < tail && !self.is(at, &["default"]) {
            let query = self.next(at..tail, |i| self.is_query(i));
            if let Some(query) = query {
                self.query(query..tail, named, up);
            }
        }
        self.found.has_open_parts |= !is_whole;
        let is_known = !source.columns.of.is_empty();
        let new = Source {
            by: "excluded".to_string(),
            columns: source.columns.clone(),
        };
        scope.sources.push(source);
        let returning = self.next(tail..end, |i| self.is(i, &["returning"]));
        let returning = returning.unwrap_or(end);
        let mut conflict = BTreeSet::new();
        if tail < returning {
            let mut on = tail + 2;
            if self.is_sign(on, '(') {
                let close = self.close(on, end);
                self.expression(on + 1..close, &scope, named, Given::No);
                // A rule on a part of the rows says which: `on conflict (id) where is_open`.
                if !self.is(close + 1, &["where"]) {
                    conflict = self.plain_names(on + 1..close).unwrap_or_default();
                }
                on = close + 1;
            }
            let mut all = scope_in(up);
            all.sources.clone_from(&scope.sources);
            // Not by its bare columns: `total` alone is the one of the row that is there.
            all.sources.push(new);
            let change = self.next(on..returning, |i| self.is(i, &["set"]));
            let change = change.or_else(|| {
                let is_mysql = self.is(tail + 1, &["duplicate"]);
                is_mysql.then_some(tail + 3)
            });
            let filter = change.unwrap_or(returning).min(returning);
            if self.is(on, &["where"]) {
                self.expression(on + 1..filter, &scope, named, Given::No);
            }
            if let Some(change) = change.filter(|c| *c < returning) {
                self.set(change + 1..returning, &table, &all, named, &mut changed);
            }
        }
        if is_known {
            self.found.written.push(Written {
                table: table.clone(),
                does: Does::Insert,
                columns,
                adds_rows: is_whole,
                conflict,
            });
        }
        if is_known && !changed.is_empty() {
            self.found.written.push(Written {
                table,
                does: Does::Update,
                columns: changed,
                adds_rows: false,
                conflict: BTreeSet::new(),
            });
        }
        self.returned(returning..end, &mut scope, named)
    }

    /// Whether a row of `values (1, 2), (3, 4)` has more or fewer values than the list has names.
    fn has_another_number(&self, rows: Range<usize>, wanted: usize) -> bool {
        self.listed(rows).into_iter().any(|row| {
            let is_a_row =
                self.is_sign(row.start, '(') && self.close(row.start, row.end) + 1 == row.end;
            let mut inside = row.start + 1..row.end.saturating_sub(1);
            // What is put in may be more than one value.
            is_a_row
                && !inside.clone().any(|i| self.is_hole(i))
                && !inside.any(|i| self.is_sign(i, '?'))
                && self.listed(row.start + 1..row.end - 1).len() != wanted
        })
    }

    /// The names of a list that holds nothing else.
    fn plain_names(&self, range: Range<usize>) -> Option<BTreeSet<String>> {
        let one = |part: Range<usize>| {
            let name = self.any_name(part.start).filter(|_| part.len() == 1);
            name.filter(|name| !name.contains(HOLE)).map(str::to_string)
        };
        self.listed(range).into_iter().map(one).collect()
    }

    pub(super) fn update(
        &mut self,
        range: Range<usize>,
        named: &Named,
        up: Option<&Scope<'_>>,
    ) -> Columns {
        let Range { start, end } = range;
        let mut scope = scope_in(up);
        let Some(set) = self.next(start..end, |i| self.is(i, &["set"])) else {
            return Columns::open();
        };
        let Some((table, source, next)) = self.target(start, set) else {
            self.found.has_open_parts = true;
            return Columns::open();
        };
        let is_known = !source.columns.of.is_empty();
        scope.sources.push(source);
        // `update orders o join lines l on ... set` in MySQL
        if next < set {
            self.sources(next..set, &mut scope, named);
        }
        let after = |i: usize| {
            self.is(i, &["where", "returning", "limit"])
                || (self.is(i, &["from"]) && !self.before(i, &["distinct"]))
                || (self.is(i, &["order"]) && self.is(i + 1, &["by"]))
        };
        let items = self.next(set + 1..end, after).unwrap_or(end);
        let mut at = items;
        if self.is(at, &["from"]) {
            let next = |i: usize| i > items && after(i);
            let next = self.next(at..end, next).unwrap_or(end);
            self.sources(at + 1..next, &mut scope, named);
            at = next;
        }
        let mut columns = BTreeSet::new();
        self.set(set + 1..items, &table, &scope, named, &mut columns);
        let returning = self.next(at..end, |i| self.is(i, &["returning"]));
        let returning = returning.unwrap_or(end);
        if at < returning {
            self.expression(at + 1..returning, &scope, named, Given::No);
        }
        if is_known {
            self.found.written.push(Written {
                table,
                does: Does::Update,
                columns,
                adds_rows: false,
                conflict: BTreeSet::new(),
            });
        }
        self.returned(returning..end, &mut scope, named)
    }

    pub(super) fn delete(
        &mut self,
        range: Range<usize>,
        named: &Named,
        up: Option<&Scope<'_>>,
    ) -> Columns {
        let Range { start, end } = range;
        let mut scope = scope_in(up);
        let Some(from) = self.next(start..end, |i| self.is(i, &["from"])) else {
            return Columns::open();
        };
        let Some((table, source, next)) = self.target(from + 1, end) else {
            self.found.has_open_parts = true;
            return Columns::open();
        };
        let is_known = !source.columns.of.is_empty();
        scope.sources.push(source);
        let after = |i: usize| self.is(i, &["where", "returning", "limit", "order"]);
        let rest = self.next(next..end, after).unwrap_or(end);
        if next < rest {
            // `using lines l`, and a join in MySQL
            let next = next + usize::from(self.is(next, &["using"]));
            self.more_sources(next..rest, &mut scope, named);
        }
        let returning = self.next(rest..end, |i| self.is(i, &["returning"]));
        let returning = returning.unwrap_or(end);
        if rest < returning {
            self.expression(rest + 1..returning, &scope, named, Given::No);
        }
        if is_known {
            self.found.written.push(Written {
                table,
                does: Does::Delete,
                columns: BTreeSet::new(),
                adds_rows: false,
                conflict: BTreeSet::new(),
            });
        }
        self.returned(returning..end, &mut scope, named)
    }

    /// Sources beside one that is there already.
    pub(super) fn more_sources(
        &mut self,
        range: Range<usize>,
        scope: &mut Scope<'_>,
        named: &Named,
    ) {
        let own = std::mem::take(&mut scope.sources);
        self.sources(range, scope, named);
        scope.sources.splice(0..0, own);
    }

    /// `returning id, total as sum`
    pub(super) fn returned(
        &mut self,
        range: Range<usize>,
        scope: &mut Scope<'_>,
        named: &Named,
    ) -> Columns {
        let mut columns = Columns::default();
        if range.is_empty() {
            return columns;
        }
        for item in self.listed(range.start + 1..range.end) {
            let (value, name) = self.item(item);
            self.item_columns(value.clone(), name, scope, &mut columns);
            self.expression(value, scope, named, Given::No);
        }
        columns
    }

    /// `a = 1, (b, c) = (2, 3), o.d = 4`. Gives whether all names are clear.
    pub(super) fn set(
        &mut self,
        range: Range<usize>,
        table: &Name,
        scope: &Scope<'_>,
        named: &Named,
        columns: &mut BTreeSet<String>,
    ) -> bool {
        let mut is_whole = true;
        for item in self.listed(range) {
            let is = |i: usize| self.is_sign(i, '=');
            let Some(equals) = self.next(item.clone(), is) else {
                // `set ${changes}`
                is_whole = false;
                continue;
            };
            let names: Vec<usize> = match self.is_sign(item.start, '(') {
                true => (item.start + 1..equals - 1).step_by(2).collect(),
                false => vec![equals - 1],
            };
            for i in names {
                match self.any_name(i) {
                    Some(name) if !name.contains(HOLE) => {
                        // `lines.note = 1` in a statement of MySQL about two tables
                        let by = (self.is_sign(i.wrapping_sub(1), '.') && i >= item.start + 2)
                            .then(|| self.any_name(i - 2))
                            .flatten();
                        let is_own = by.is_none_or(|by| {
                            let mut all = scope.sources.iter();
                            let own = all.find(|s| s.by == by);
                            own.is_some_and(|s| s.columns.of.first() == Some(table))
                        });
                        match (is_own, by) {
                            (false, Some(by)) => self.ask_of(scope, by, name),
                            _ => {
                                columns.insert(name.to_string());
                            }
                        }
                    }
                    _ => is_whole = false,
                }
            }
            // `on conflict do update set a = 1 where orders.b = 2`
            let filter = self.next(equals + 1..item.end, |i| self.is(i, &["where"]));
            let filter = filter.unwrap_or(item.end);
            self.expression(equals + 1..filter, scope, named, Given::No);
            if filter < item.end {
                self.expression(filter + 1..item.end, scope, named, Given::No);
            }
        }
        self.found.has_open_parts |= !is_whole;
        is_whole
    }
}
