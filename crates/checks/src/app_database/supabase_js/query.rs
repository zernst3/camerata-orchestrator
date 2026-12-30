//! The columns and the related tables of one query, put together from its calls.

use std::collections::{BTreeMap, BTreeSet};

use camerata_api_types::app_database::{Fields, InSome, Related};

use super::select::{self, Reached, Selected};

/// Whether the first argument of a method names a column.
pub(super) fn takes_a_column(method: &str) -> bool {
    matches!(
        method,
        "eq" | "neq"
            | "gt"
            | "gte"
            | "lt"
            | "lte"
            | "like"
            | "likeAllOf"
            | "likeAnyOf"
            | "ilike"
            | "ilikeAllOf"
            | "ilikeAnyOf"
            | "regexMatch"
            | "regexIMatch"
            | "is"
            | "isDistinct"
            | "in"
            | "notIn"
            | "contains"
            | "containedBy"
            | "rangeGt"
            | "rangeGte"
            | "rangeLt"
            | "rangeLte"
            | "rangeAdjacent"
            | "overlaps"
            | "textSearch"
            | "not"
            | "filter"
    )
}

/// A table of a query while its calls are read.
#[derive(Debug, Default)]
struct Asked {
    alias: Option<String>,
    name: String,
    hint: Option<String>,
    columns: BTreeSet<String>,
    /// Some names are not in the code.
    open: bool,
    /// It asks for every column, so it names none.
    every: bool,
    tables: Vec<Asked>,
    /// It selects `count`.
    total: bool,
}

impl Asked {
    fn select(&mut self, selected: Selected) {
        self.columns.extend(selected.columns);
        self.every |= selected.every;
        self.total |= selected.total;
        for Reached {
            alias,
            name,
            hint,
            selected,
        } in selected.tables
        {
            let known = self
                .tables
                .iter()
                .position(|t| t.name == name && t.alias == alias && t.hint == hint);
            let at = known.unwrap_or_else(|| {
                self.tables.push(Asked {
                    alias,
                    name,
                    hint,
                    ..Asked::default()
                });
                self.tables.len() - 1
            });
            self.tables[at].select(selected);
        }
    }

    fn table(&mut self, name: &str) -> Option<&mut Asked> {
        self.tables
            .iter_mut()
            .find(|t| t.alias.as_deref() == Some(name) || t.name == name)
    }

    fn reads(&mut self) -> Fields {
        Fields {
            names: std::mem::take(&mut self.columns).into_iter().collect(),
            all: !self.open,
        }
    }

    fn asks_for_every(&self) -> bool {
        self.every || self.tables.iter().any(Asked::asks_for_every)
    }

    fn into_related(mut self) -> Related {
        Related {
            reads: self.reads(),
            name: self.name,
            through: self.hint,
            related: self.tables.into_iter().map(Asked::into_related).collect(),
        }
    }
}

#[derive(Debug, Default)]
pub(super) struct Reading {
    table: Asked,
    writes: BTreeSet<String>,
    writes_more: bool,
    sometimes: BTreeSet<String>,
    /// The names that some form of the row lacks, and whether that form is written out.
    in_some: BTreeMap<String, bool>,
    adds_rows: bool,
    may_hold_more: bool,
    /// The columns of each `onConflict`.
    conflicts: BTreeSet<Vec<String>>,
}

impl Reading {
    /// `onConflict: 'shop_id, sku'`
    pub(super) fn conflict(&mut self, columns: &str) {
        let columns = columns.split(',').map(|c| c.trim().to_string());
        self.conflicts.insert(columns.collect());
    }

    /// Empty when a condition decides between several.
    pub(super) fn conflict_columns(&self) -> Vec<String> {
        match self.conflicts.len() {
            1 => self.conflicts.first().cloned().unwrap_or_default(),
            _ => Vec::new(),
        }
    }

    /// The texts that `select()` may get, `None` for one that the code does not show.
    pub(super) fn select(&mut self, texts: Vec<Option<String>>) {
        for text in texts {
            match text.and_then(|t| select::read(&t)) {
                Some(selected) => self.table.select(selected),
                None => self.table.open = true,
            }
        }
    }

    pub(super) fn write(&mut self, names: impl IntoIterator<Item = String>, all: bool) {
        self.writes.extend(names);
        self.writes_more |= !all;
    }

    /// Names that only some forms of the row have.
    pub(super) fn sometimes(&mut self, names: impl IntoIterator<Item = String>) {
        self.sometimes.extend(names);
    }

    pub(super) fn in_some<'n>(&mut self, names: impl Iterator<Item = (&'n String, bool)>) {
        self.in_some
            .extend(names.map(|(name, is_shown)| (name.clone(), is_shown)));
    }

    pub(super) fn not_in_each(&self) -> Vec<InSome> {
        let all = self.in_some.iter();
        all.map(|(name, is_shown)| InSome {
            name: name.clone(),
            is_shown: *is_shown,
        })
        .collect()
    }

    /// Take the columns that a call under a condition names. `false` when it names more than that.
    pub(super) fn takes(&mut self, own: Reading) -> bool {
        let only_columns = own.writes.is_empty() && !own.writes_more && own.table.tables.is_empty();
        if !only_columns || own.table.open {
            return false;
        }
        for column in own.table.columns {
            if self.table.columns.insert(column.clone()) {
                self.sometimes.insert(column);
            }
        }
        true
    }

    pub(super) fn total(&self) -> Option<String> {
        self.table.total.then(|| select::TOTAL.to_string())
    }

    pub(super) fn only_sometimes(&self) -> Vec<String> {
        self.sometimes.iter().cloned().collect()
    }

    /// The names written are the ones of new rows.
    pub(super) fn adds_rows(&mut self) {
        self.adds_rows = true;
    }

    /// Whether what it writes makes new rows.
    pub(super) fn makes_rows(&self) -> bool {
        self.adds_rows
    }

    /// Some names of the new rows stand only in their type.
    pub(super) fn may_hold_more(&mut self) {
        self.may_hold_more = true;
    }

    pub(super) fn holds_more(&self) -> bool {
        self.may_hold_more
    }

    /// A column that a filter or an order names, of the table that `of` says. `None`: the code
    /// does not show it.
    pub(super) fn filter(&mut self, column: Option<String>, of: Option<String>) {
        let named = column.and_then(|written| path(&written, of.as_deref()));
        let Some((tables, column)) = named else {
            self.table.open = true;
            return;
        };
        let mut table = &mut self.table;
        for name in &tables {
            if table.table(name).is_none() {
                table.open = true;
                return;
            }
            let Some(next) = table.table(name) else {
                return;
            };
            table = next;
        }
        // `.not("payments", "is", null)`: a table that was selected, by its name.
        if table.table(&column).is_none() {
            table.columns.insert(column);
        }
    }

    /// Whether it asks for every column of one of its tables.
    pub(super) fn asks_for_every(&self) -> bool {
        self.table.asks_for_every()
    }

    pub(super) fn into_parts(mut self) -> (Fields, Fields, Vec<Related>) {
        let reads = self.table.reads();
        let writes = Fields {
            names: self.writes.into_iter().collect(),
            all: !self.writes_more,
        };
        let related = self.table.tables.into_iter().map(Asked::into_related);
        (reads, writes, related.collect())
    }
}

/// `customers.city.name` as the tables and the column, `meta->>tier` as the column `meta` and
/// `customers(name)` as a column of `customers`.
fn path(written: &str, of: Option<&str>) -> Option<(Vec<String>, String)> {
    let written = written.trim();
    let column = written.split("->").next()?.trim();
    let mut tables: Vec<String> = of.into_iter().flat_map(|t| t.split('.')).map(own).collect();
    let column = match column.strip_suffix(')').and_then(|c| c.split_once('(')) {
        Some((table, column)) => {
            tables.push(own(table));
            column
        }
        None => column,
    };
    let mut parts: Vec<String> = if column.starts_with('"') {
        vec![own(column)]
    } else {
        column.split('.').map(own).collect()
    };
    let column = parts.pop()?;
    tables.extend(parts);
    let is_name = |n: &String| {
        !n.is_empty()
            && n.chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '_' | '$' | ' ' | '-'))
    };
    (is_name(&column) && tables.iter().all(is_name)).then_some((tables, column))
}

fn own(name: &str) -> String {
    name.trim().trim_matches('"').to_string()
}
