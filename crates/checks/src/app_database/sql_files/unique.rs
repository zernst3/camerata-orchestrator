//! The rules and indexes that keep a value from standing in two rows, by name: a later statement
//! drops or renames them by it.

use std::collections::BTreeMap;

use camerata_api_types::app_database::{Name, Table};

/// One rule: a primary key, a `UNIQUE` or a unique index.
struct Rule {
    name: Option<String>,
    table: Name,
    /// No two rows have the same values in all of these.
    columns: Vec<String>,
    /// A statement takes it away that may not have run.
    may_be_gone: bool,
}

#[derive(Default)]
pub(super) struct Unique {
    rules: Vec<Rule>,
}

impl Unique {
    pub(super) fn add(&mut self, table: &Name, name: Option<String>, columns: Vec<String>) {
        if !columns.is_empty() {
            let table = table.clone();
            self.rules.push(Rule {
                name,
                table,
                columns,
                may_be_gone: false,
            });
        }
    }

    /// A copy of a table with its indexes. PostgreSQL names the copies in its own way.
    pub(super) fn take_over(&mut self, table: &Name, from: &Name) {
        let of = self.rules.iter().filter(|r| r.table == *from);
        let copies: Vec<Rule> = of
            .map(|rule| Rule {
                name: Some(format!("{}_{}_key", table.name, rule.columns.join("_"))),
                table: table.clone(),
                columns: rule.columns.clone(),
                may_be_gone: rule.may_be_gone,
            })
            .collect();
        self.rules.extend(copies);
    }

    /// A rule of the table goes. PostgreSQL drops the index of a rule only with the rule.
    pub(super) fn drop_rule(&mut self, table: &Name, name: &str) {
        self.rules
            .retain(|r| !(r.table == *table && r.name.as_deref() == Some(name)));
    }

    pub(super) fn drop_index(&mut self, name: &str) {
        self.rules.retain(|r| r.name.as_deref() != Some(name));
    }

    /// The same by a statement that may not have run.
    pub(super) fn may_drop_rule(&mut self, table: &Name, name: &str) {
        let rules = self.rules.iter_mut().filter(|r| r.table == *table);
        rules
            .filter(|r| r.name.as_deref() == Some(name))
            .for_each(|r| r.may_be_gone = true);
    }

    pub(super) fn may_drop_index(&mut self, name: &str) {
        let rules = self.rules.iter_mut();
        rules
            .filter(|r| r.name.as_deref() == Some(name))
            .for_each(|r| r.may_be_gone = true);
    }

    pub(super) fn rename(&mut self, from: &str, to: &str) {
        for rule in &mut self.rules {
            if rule.name.as_deref() == Some(from) {
                rule.name = Some(to.to_string());
            }
        }
    }

    /// A rule goes with each of its columns.
    pub(super) fn drop_column(&mut self, table: &Name, column: &str) {
        self.rules
            .retain(|r| !(r.table == *table && r.columns.iter().any(|c| c == column)));
    }

    pub(super) fn rename_column(&mut self, table: &Name, from: &str, to: &str) {
        let own = self.rules.iter_mut().filter(|r| r.table == *table);
        let columns = own.flat_map(|r| &mut r.columns);
        for column in columns.filter(|c| *c == from) {
            to.clone_into(column);
        }
    }

    pub(super) fn drop_table(&mut self, table: &Name) {
        self.rules.retain(|r| r.table != *table);
    }

    pub(super) fn rename_table(&mut self, from: &Name, to: &Name) {
        let own = self.rules.iter_mut().filter(|r| r.table == *from);
        own.for_each(|r| r.table = to.clone());
    }

    /// Give each table its rules, and mark each column that has one of its own.
    pub(super) fn mark(&self, tables: &mut BTreeMap<Name, Table>) {
        for rule in &self.rules {
            let table = tables.get_mut(&rule.table);
            if let Some(table) = table.filter(|_| !rule.may_be_gone) {
                table.unique.push(rule.columns.clone());
            }
            let [only] = rule.columns.as_slice() else {
                continue;
            };
            let columns = tables.get_mut(&rule.table).map(|t| &mut t.columns);
            let mut columns = columns.into_iter().flatten();
            if let Some(column) = columns.find(|c| c.name == *only) {
                // One rule that surely stays is enough.
                let is_first = !column.unique;
                column.unique_may_be_gone =
                    rule.may_be_gone && (is_first || column.unique_may_be_gone);
                column.unique = true;
            }
        }
    }
}
