//! The tables, views and functions of one database while its files are read in order.

use std::collections::BTreeMap;

use camerata_api_types::app_database::{
    Column, ForeignKey, Function, Hides, Name, NotRead, Place, Removed, Schema, Table, View,
};

use super::statement::{NewColumn, NewFunction, NewKey, Part};

/// A function, with the types that tell it from the others of its name and what it does.
struct Made {
    function: Function,
    types: Vec<String>,
    text: String,
}

/// Whether what a statement takes away is surely gone. A script that nothing is known to run, or a
/// condition, may have left it where it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Sure {
    Yes,
    No,
}

#[derive(Default)]
pub(super) struct State {
    tables: BTreeMap<Name, Table>,
    views: BTreeMap<Name, View>,
    functions: Vec<Made>,
    removed: Vec<Removed>,
    not_read: Vec<NotRead>,
}

/// Finds the line on which a statement writes a name.
pub(super) type LineOf<'a> = dyn FnMut(&str) -> Place + 'a;

impl State {
    pub(super) fn into_schema(self, database: String) -> Schema {
        Schema {
            database,
            tables: self.tables.into_values().collect(),
            views: self.views.into_values().collect(),
            functions: self.functions.into_iter().map(|m| m.function).collect(),
            removed: self.removed,
            not_read: self.not_read,
        }
    }

    pub(super) fn not_read(&mut self, place: Place, reason: &str, hides: Hides) {
        if hides != Hides::Nothing {
            self.not_read.push(NotRead {
                place,
                reason: reason.to_string(),
                hides,
            });
        }
    }

    /// The table, as one that no file makes when it is not there.
    fn table(&mut self, name: &Name, place: &Place) -> &mut Table {
        self.tables.entry(name.clone()).or_insert_with(|| Table {
            name: name.clone(),
            place: place.clone(),
            made: false,
            columns: Vec::new(),
            foreign_keys: Vec::new(),
            not_whole: Some("no file makes it, the files only change it".to_string()),
        })
    }

    pub(super) fn make_table(&mut self, name: &Name, place: &Place, not_whole: Option<&str>) {
        self.removed.retain(|r| r.of != *name);
        let table = self.table(name, place);
        if !table.made {
            // What an earlier statement changed was in the table of somewhere else.
            table.made = true;
            table.place = place.clone();
            table.not_whole = None;
        }
        if let Some(why) = not_whole {
            table.not_whole = Some(why.to_string());
        }
    }

    pub(super) fn not_whole(&mut self, name: &Name, place: &Place, why: &str) {
        self.table(name, place).not_whole = Some(why.to_string());
    }

    pub(super) fn change(
        &mut self,
        name: &Name,
        parts: Vec<Part>,
        place: &Place,
        sure: Sure,
        line_of: &mut LineOf<'_>,
    ) {
        self.table(name, place);
        for part in parts {
            match part {
                Part::Column(new) => self.add_column(name, new, place, line_of),
                Part::DropColumn(column) => {
                    if sure == Sure::Yes {
                        self.drop_column(name, &column, None, line_of(&column));
                    }
                }
                Part::RenameColumn { from, to } => {
                    self.rename_column(name, &from, to, place, sure, line_of);
                }
                Part::Default { column, there } => {
                    self.on_column(name, &column, |c| c.default = there);
                }
                Part::Required { column, there } => {
                    self.on_column(name, &column, |c| c.required = there);
                }
                Part::Unique(columns) => {
                    if let [only] = columns.as_slice() {
                        self.on_column(name, only, |c| c.unique = true);
                    }
                }
                Part::Primary(columns) => {
                    for column in &columns {
                        self.on_column(name, column, |c| {
                            c.required = true;
                            c.unique |= columns.len() == 1;
                        });
                    }
                }
                Part::ForeignKey(key) => self.add_key(name, key, place),
                Part::NotWhole(why) => self.not_whole(name, place, why),
            }
        }
    }

    fn on_column(&mut self, table: &Name, column: &str, change: impl FnOnce(&mut Column)) {
        let table = self.tables.get_mut(table);
        if let Some(found) = table.and_then(|t| t.columns.iter_mut().find(|c| c.name == column)) {
            change(found);
        }
    }

    fn add_column(
        &mut self,
        table: &Name,
        new: NewColumn,
        place: &Place,
        line_of: &mut LineOf<'_>,
    ) {
        if let Some(key) = new.key {
            self.add_key(table, key, place);
        }
        let is_it = |r: &Removed| r.of == *table && r.column.as_deref() == Some(&*new.name);
        self.removed.retain(|r| !is_it(r));
        let at = line_of(&new.name);
        let columns = &mut self.table(table, place).columns;
        if columns.iter().all(|c| c.name != new.name) {
            columns.push(Column {
                name: new.name,
                place: at,
                required: new.required,
                default: new.default,
                unique: new.unique,
            });
        }
    }

    fn add_key(&mut self, table: &Name, key: NewKey, place: &Place) {
        // The name PostgreSQL gives a key without one.
        let name = key
            .name
            .or_else(|| Some(format!("{}_{}_fkey", table.name, key.columns.join("_"))));
        let keys = &mut self.table(table, place).foreign_keys;
        keys.push(ForeignKey {
            name,
            columns: key.columns,
            to: key.to,
        });
    }

    fn drop_column(&mut self, table: &Name, column: &str, to: Option<String>, place: Place) {
        let Some(found) = self.tables.get_mut(table) else {
            return;
        };
        found.columns.retain(|c| c.name != column);
        found
            .foreign_keys
            .retain(|k| !k.columns.iter().any(|c| c == column));
        self.removed.push(Removed {
            of: table.clone(),
            column: Some(column.to_string()),
            renamed_to: to,
            place,
        });
    }

    fn rename_column(
        &mut self,
        table: &Name,
        from: &str,
        to: String,
        place: &Place,
        sure: Sure,
        line_of: &mut LineOf<'_>,
    ) {
        let at = line_of(from);
        let found = self.table(table, place);
        let old = found.columns.iter().find(|c| c.name == from).cloned();
        let mut new = old.unwrap_or(Column {
            name: String::new(),
            place: at.clone(),
            required: false,
            default: false,
            unique: false,
        });
        new.name.clone_from(&to);
        new.place = at.clone();
        let keys: Vec<ForeignKey> = found
            .foreign_keys
            .iter()
            .filter(|k| k.columns.iter().any(|c| c == from))
            .cloned()
            .map(|mut key| {
                for column in key.columns.iter_mut().filter(|c| *c == from) {
                    column.clone_from(&to);
                }
                key
            })
            .collect();
        if sure == Sure::Yes {
            self.drop_column(table, from, Some(to.clone()), at);
        }
        let is_new = |r: &Removed| r.of == *table && r.column.as_deref() == Some(&*to);
        self.removed.retain(|r| !is_new(r));
        let found = self.table(table, place);
        if found.columns.iter().all(|c| c.name != to) {
            found.columns.push(new);
        }
        found.foreign_keys.extend(keys);
    }

    pub(super) fn make_view(&mut self, name: Name, place: Place) {
        self.removed.retain(|r| r.of != name);
        let view = View {
            name: name.clone(),
            place,
        };
        self.views.insert(name, view);
    }

    pub(super) fn make_function(&mut self, new: NewFunction, place: Place, text: &str) {
        self.removed.retain(|r| r.of != new.name);
        let function = Function {
            name: new.name,
            place,
            arguments: new.arguments,
            takes_any: new.takes_any,
        };
        let same = |m: &Made| m.function.name == function.name && m.types == new.types;
        self.functions.retain(|m| !same(m));
        self.functions.push(Made {
            function,
            types: new.types,
            text: text.to_string(),
        });
    }

    /// A function that may stand beside another one of the same types: a script may have made it
    /// with other names for its arguments.
    pub(super) fn may_make_function(&mut self, new: NewFunction, place: Place, text: &str) {
        self.removed.retain(|r| r.of != new.name);
        self.functions.push(Made {
            function: Function {
                name: new.name,
                place,
                arguments: new.arguments,
                takes_any: new.takes_any,
            },
            types: new.types,
            text: text.to_string(),
        });
    }

    pub(super) fn drop_function(&mut self, name: &Name, types: Option<&[String]>, place: &Place) {
        let goes =
            |m: &Made| m.function.name == *name && types.is_none_or(|t| m.types.as_slice() == t);
        let before = self.functions.len();
        self.functions.retain(|m| !goes(m));
        let is_left = self.functions.iter().any(|m| m.function.name == *name);
        if self.functions.len() < before && !is_left {
            self.gone(name.clone(), None, place.clone());
        }
    }

    fn gone(&mut self, of: Name, renamed_to: Option<String>, place: Place) {
        self.removed.push(Removed {
            of,
            column: None,
            renamed_to,
            place,
        });
    }

    /// Drop a table or a view.
    pub(super) fn drop(&mut self, name: &Name, place: &Place) {
        let table = self.tables.remove(name).is_some();
        let view = self.views.remove(name).is_some();
        if table || view {
            self.removed.retain(|r| r.of != *name);
            self.gone(name.clone(), None, place.clone());
        }
    }

    pub(super) fn drop_schema(&mut self, schema: &str, place: &Place) {
        let tables = self.tables.keys().chain(self.views.keys());
        let names: Vec<Name> = tables.filter(|n| n.schema == schema).cloned().collect();
        for name in names {
            self.drop(&name, place);
        }
        let functions = self.functions.iter().map(|m| m.function.name.clone());
        let names: Vec<Name> = functions.filter(|n| n.schema == schema).collect();
        for name in names {
            self.drop_function(&name, None, place);
        }
    }

    /// A table, a view or a function gets another name or another schema.
    pub(super) fn rename(&mut self, from: &Name, to: &Name, place: &Place, sure: Sure) {
        self.removed.retain(|r| r.of != *to);
        let mut moved = false;
        if let Some(mut table) = self.tables.get(from).cloned() {
            table.name = to.clone();
            table.place = place.clone();
            self.tables.insert(to.clone(), table);
            moved = true;
        } else if let Some(mut view) = self.views.get(from).cloned() {
            view.name = to.clone();
            view.place = place.clone();
            self.views.insert(to.clone(), view);
            moved = true;
        }
        let mut functions = Vec::new();
        for made in self.functions.iter().filter(|m| m.function.name == *from) {
            let mut function = made.function.clone();
            function.name = to.clone();
            function.place = place.clone();
            functions.push(Made {
                function,
                types: made.types.clone(),
                text: made.text.clone(),
            });
        }
        moved |= !functions.is_empty();
        self.functions.extend(functions);
        if !moved {
            // It was made somewhere else.
            self.table(to, place);
            return;
        }
        if sure == Sure::Yes {
            self.tables.remove(from);
            self.views.remove(from);
            self.functions.retain(|m| m.function.name != *from);
            self.gone(from.clone(), Some(to.to_string()), place.clone());
        }
        for table in self.tables.values_mut() {
            for key in table.foreign_keys.iter_mut().filter(|k| k.to == *from) {
                key.to = to.clone();
            }
        }
    }

    /// What the functions with one of these names do, as the files write them.
    pub(super) fn texts_of<'a>(&'a self, names: &'a [Name]) -> impl Iterator<Item = &'a str> {
        let of = |m: &&Made| names.iter().any(|n| n.name == m.function.name.name);
        self.functions.iter().filter(of).map(|m| &*m.text)
    }
}
