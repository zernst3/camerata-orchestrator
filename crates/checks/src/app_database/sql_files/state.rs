//! The tables, views and functions of one database while its files are read in order.

use std::collections::{BTreeMap, BTreeSet};

use camerata_api_types::app_database::{
    Column, ForeignKey, Function, Gives, Hides, Name, NotRead, Place, Removed, Schema, Table, View,
};

use super::fills::Filling;
use super::statement::{NewColumn, NewFunction, NewKey, NewRows, Part};
use super::triggers::{Take, Triggers};
use super::unique::Unique;

/// A function, with the types that tell it from the others of its name and what it does.
struct Made {
    function: Function,
    types: Vec<String>,
    text: String,
}

impl Made {
    /// Whether it is the function with this name and these types, `None` for any types.
    fn is(&self, name: &Name, types: Option<&[String]>) -> bool {
        self.function.name == *name && types.is_none_or(|t| self.types.as_slice() == t)
    }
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
    /// What a statement takes away that nothing shows to have run last.
    may_be_gone: Vec<Removed>,
    not_read: Vec<NotRead>,
    pub(super) triggers: Triggers,
    pub(super) unique: Unique,
    types_with_default: BTreeSet<String>,
    /// Whether the files run in the order they are read.
    pub(super) order_is_clear: bool,
    /// Whether the files that are read now are ones that nothing is known to run.
    pub(super) is_loose: bool,
    /// Where the extension comes that puts a view `decrypted_orders` beside a table.
    pub(super) decrypts: Option<Place>,
    /// Whether the statement that is read now makes a table once more.
    pub(super) makes_again: bool,
    /// The names of the files that are read, without their folders.
    pub(super) files: BTreeSet<String>,
}

/// Finds the line on which a statement writes a name.
pub(super) type LineOf<'a> = dyn FnMut(&str) -> Place + 'a;

impl State {
    pub(super) fn into_schema(mut self, database: String) -> Schema {
        self.fill_rows();
        self.unique.mark(&mut self.tables);
        Schema {
            database,
            tables: self.tables.into_values().collect(),
            views: self.views.into_values().collect(),
            functions: self.functions.into_iter().map(|m| m.function).collect(),
            removed: self.removed,
            may_be_gone: self.may_be_gone,
            not_read: self.not_read,
        }
    }

    pub(super) fn type_with_default(&mut self, name: String) {
        self.types_with_default.insert(name);
    }

    fn fill_rows(&mut self) {
        let runs: BTreeSet<&str> = self.triggers.functions().collect();
        let made = self.functions.iter();
        let made: Vec<(Name, Filling)> = made
            .filter(|m| runs.contains(m.function.name.name.as_str()))
            .map(|m| (m.function.name.clone(), Filling::read(&m.text)))
            .collect();
        self.triggers.fill(&mut self.tables, &made);
    }

    /// Triggers go, or are switched off.
    pub(super) fn take(&mut self, take: &Take, place: &Place, sure: Sure) {
        self.triggers.take(take, place, sure);
    }

    pub(super) fn not_read(&mut self, place: Place, reason: &str, hides: Hides) {
        if hides != Hides::Nothing {
            self.not_read.push(NotRead {
                more: 0,
                place,
                reason: reason.to_string(),
                hides,
            });
        }
    }

    /// The name is made here, so an earlier statement took it away for a while only.
    fn is_back(&mut self, of: &Name, column: Option<&str>, place: &Place) {
        let is_it =
            |r: &Removed| r.of == *of && (column.is_none() || r.column.as_deref() == column);
        let clear = self.order_is_clear && !self.is_loose;
        // An old copy of the migrations, or a script that ran last: nothing shows which.
        if self.is_loose {
            let open = self.removed.iter().filter(|r| is_it(r)).cloned();
            self.may_be_gone.extend(open.collect::<Vec<_>>());
        }
        self.removed.retain(|r| !is_it(r));
        self.may_be_gone
            .retain(|r| !(is_it(r) && (clear || r.place.path == place.path)));
    }

    /// The views that an extension may put beside the tables.
    pub(super) fn hide_decrypted(&mut self) {
        let Some(place) = self.decrypts.take() else {
            return;
        };
        let tables = self.tables.keys();
        let views = tables.map(|t| format!("decrypted_{}", t.name)).collect();
        let why = "the extension that encrypts columns may make it";
        self.not_read(place, why, Hides::Names(views));
    }

    pub(super) fn known(&self) -> BTreeSet<Name> {
        self.tables.keys().cloned().collect()
    }

    /// Drops the tables that only a file beside the migrations changes after these took them away.
    /// `known` are the ones that the migrations left.
    pub(super) fn without_leftovers(&mut self, known: &BTreeSet<Name>) {
        let removed = &self.removed;
        self.tables.retain(|name, table| {
            let is_gone = || removed.iter().any(|r| r.of == *name && r.column.is_none());
            table.made || known.contains(name) || !is_gone()
        });
    }

    /// The parts of a table that a file beside the migrations makes. Such a file is a copy or an
    /// older state of them, so it brings nothing back that they took away. `None` for a whole
    /// table that they dropped or renamed, or where they have a view.
    pub(super) fn without_removed(&self, name: &Name, parts: Vec<Part>) -> Option<Vec<Part>> {
        if !self.is_loose {
            return Some(parts);
        }
        let own: Vec<&Removed> = self.removed.iter().filter(|r| r.of == *name).collect();
        let is_a_view = self.views.contains_key(name);
        if is_a_view || own.iter().any(|r| r.column.is_none()) {
            return None;
        }
        let is_gone = |part: &Part| {
            matches!(part, Part::Column(new)
                if own.iter().any(|r| r.column.as_deref() == Some(new.name.as_str())))
        };
        Some(parts.into_iter().filter(|part| !is_gone(part)).collect())
    }

    /// The table, as one that no file makes when it is not there.
    fn table(&mut self, name: &Name, place: &Place) -> &mut Table {
        self.tables.entry(name.clone()).or_insert_with(|| Table {
            name: name.clone(),
            place: place.clone(),
            made: false,
            columns: Vec::new(),
            foreign_keys: Vec::new(),
            keys_removed: Vec::new(),
            unique: Vec::new(),
            not_whole: Some("no file makes it, the files only change it".to_string()),
        })
    }

    /// Which of two statements made the table is not known for sure, so a column that only the first
    /// one needs may not be needed.
    fn made_twice(&mut self, name: &Name, columns: &BTreeSet<String>) {
        if !self.makes_again || self.is_loose {
            return;
        }
        let known = self.tables.get_mut(name);
        let known = known.into_iter().flat_map(|table| &mut table.columns);
        for column in known.filter(|column| !columns.contains(&column.name)) {
            column.may_be_required |= column.required;
            column.required = false;
        }
    }

    pub(super) fn make_table(
        &mut self,
        name: &Name,
        place: &Place,
        not_whole: Option<&str>,
        columns: &BTreeSet<String>,
    ) {
        // A copy beside the migrations says nothing new of a table that they make.
        let is_there = self.tables.get(name).is_some_and(|t| t.made);
        let mut own = self.may_be_gone.iter();
        let took_it = own.any(|r| r.of == *name && r.place.path == place.path);
        let mut own = self.may_be_gone.iter();
        let dropped_it =
            own.any(|r| r.of == *name && r.column.is_none() && r.place.path == place.path);
        if !(self.is_loose && is_there) || took_it {
            self.is_back(name, None, place);
        }
        // `drop table if exists x; create table x (...)` makes it anew.
        self.makes_again = is_there && !dropped_it;
        self.made_twice(name, columns);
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
                    self.drop_column(name, &column, None, line_of(&column), sure);
                }
                Part::RenameColumn { from, to } => {
                    self.rename_column(name, &from, to, place, sure, line_of);
                }
                Part::Default { column, there } => {
                    // What may not have run makes no column a needed one.
                    let is_sure = sure == Sure::Yes;
                    self.on_column(name, &column, |c| {
                        c.default = there || (c.default && !is_sure)
                    });
                }
                Part::Required { column, there } => {
                    let is_sure = sure == Sure::Yes;
                    self.on_column(name, &column, |c| {
                        c.may_be_required |= !is_sure && (there || c.required);
                        c.required = there && (c.required || is_sure)
                    });
                }
                Part::Again(new) => {
                    self.on_column(name, &new.name, |c| {
                        c.required = new.required;
                        c.default = new.default;
                    });
                }
                // The names are the ones that PostgreSQL gives a rule without one.
                Part::Unique {
                    name: rule,
                    columns,
                } => {
                    let given = || format!("{}_{}_key", name.name, columns.join("_"));
                    let rule = rule.unwrap_or_else(given);
                    self.unique.add(name, Some(rule), columns);
                }
                Part::Primary {
                    name: rule,
                    columns,
                } => {
                    for column in &columns {
                        self.on_column(name, column, |c| c.required = true);
                    }
                    let rule = rule.unwrap_or_else(|| format!("{}_pkey", name.name));
                    self.unique.add(name, Some(rule), columns);
                }
                Part::ForeignKey(key) => self.add_key(name, key, place),
                Part::DropRule(rule) if sure == Sure::Yes => {
                    let table = self.table(name, place);
                    let is_it = |k: &ForeignKey| k.name.as_deref() == Some(&*rule);
                    let gone = table.foreign_keys.iter().filter(|k| is_it(k)).cloned();
                    let gone: Vec<ForeignKey> = gone.collect();
                    table.foreign_keys.retain(|k| !is_it(k));
                    table.keys_removed.extend(gone);
                    self.unique.drop_rule(name, &rule);
                }
                Part::DropRule(rule) => {
                    let keys = self.table(name, place).foreign_keys.iter_mut();
                    keys.filter(|k| k.name.as_deref() == Some(&*rule))
                        .for_each(|k| k.may_be_gone = true);
                    self.unique.may_drop_rule(name, &rule);
                }
                Part::RenameRule { from, to } => {
                    let keys = &mut self.table(name, place).foreign_keys;
                    let old = keys.iter().filter(|k| k.name.as_deref() == Some(&*from));
                    let new: Vec<ForeignKey> = old
                        .map(|key| ForeignKey {
                            name: Some(to.clone()),
                            ..key.clone()
                        })
                        .collect();
                    if sure == Sure::Yes {
                        keys.retain(|k| k.name.as_deref() != Some(&*from));
                    }
                    keys.extend(new);
                    self.unique.rename(&from, &to);
                }
                Part::Switched {
                    trigger,
                    runs: true,
                } => self
                    .triggers
                    .switch_on(trigger.as_deref(), name, place, sure),
                Part::Switched { trigger, .. } => {
                    let table = name.into();
                    let off = Take::Off {
                        name: trigger,
                        table,
                    };
                    self.take(&off, place, sure);
                }
                Part::NotWhole(why) => self.not_whole(name, place, why),
                Part::Like {
                    from,
                    defaults,
                    rules,
                } => self.take_over(name, &from, (defaults, rules), place),
            }
        }
    }

    /// The columns of `from` with what an empty copy of a table keeps of them.
    fn take_over(&mut self, name: &Name, from: &Name, with: (bool, bool), place: &Place) {
        let (defaults, rules) = with;
        let known = self.tables.get(from).filter(|t| t.made);
        let Some(known) = known.filter(|t| t.not_whole.is_none()).cloned() else {
            let why = "it takes columns over from another table or type";
            return self.not_whole(name, place, why);
        };
        for column in known.columns {
            // A column that needs a value goes on needing one, and has nothing that gives it.
            self.table(name, place).columns.push(Column {
                default: defaults && column.default,
                place: place.clone(),
                ..column
            });
        }
        if rules {
            self.unique.take_over(name, from);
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
        let at = line_of(&new.name);
        self.is_back(table, Some(&new.name), &at);
        if new.unique {
            let rule = match new.is_key {
                true => format!("{}_pkey", table.name),
                false => format!("{}_{}_key", table.name, new.name),
            };
            self.unique.add(table, Some(rule), vec![new.name.clone()]);
        }
        let of_type = new.of_type.as_ref();
        let default = new.default || of_type.is_some_and(|t| self.types_with_default.contains(t));
        // `create table if not exists` does nothing where the table is there already.
        let again = self.makes_again;
        let of = table;
        let mut only_here = None;
        let columns = &mut self.table(table, place).columns;
        if let Some(known) = columns.iter_mut().find(|c| c.name == new.name) {
            // Either of the two may be the one that ran.
            known.may_be_required |= known.required || new.required;
            known.required &= new.required;
            known.default |= default;
        } else {
            only_here = again.then(|| Removed {
                of: of.clone(),
                column: Some(new.name.clone()),
                renamed_to: None,
                made_again: true,
                place: at.clone(),
            });
            columns.push(Column {
                name: new.name,
                place: at,
                required: new.required && !again,
                default,
                may_be_filled: None,
                may_be_required: new.required && again,
                unique: false,
                unique_may_be_gone: false,
            });
        }
        // A file beside the migrations may be a newer copy of them.
        self.may_be_gone
            .extend(only_here.filter(|_| !self.is_loose));
    }

    fn add_key(&mut self, table: &Name, key: NewKey, place: &Place) {
        // The name PostgreSQL gives a key without one.
        let name = key
            .name
            .or_else(|| Some(format!("{}_{}_fkey", table.name, key.columns.join("_"))));
        let found = self.table(table, place);
        found.keys_removed.retain(|k| k.columns != key.columns);
        found.foreign_keys.push(ForeignKey {
            name,
            columns: key.columns,
            to: key.to,
            may_be_gone: false,
        });
    }

    fn drop_column(
        &mut self,
        table: &Name,
        column: &str,
        to: Option<String>,
        place: Place,
        sure: Sure,
    ) {
        if sure == Sure::No {
            return self.may_be_gone.push(Removed {
                of: table.clone(),
                column: Some(column.to_string()),
                renamed_to: to,
                made_again: false,
                place,
            });
        }
        if to.is_none() {
            self.unique.drop_column(table, column);
        }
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
            made_again: false,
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
            may_be_filled: None,
            may_be_required: false,
            unique: false,
            unique_may_be_gone: false,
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
        self.is_back(table, Some(&to), &at);
        self.unique.rename_column(table, from, &to);
        self.drop_column(table, from, Some(to.clone()), at, sure);
        let found = self.table(table, place);
        if found.columns.iter().all(|c| c.name != to) {
            found.columns.push(new);
        }
        found.foreign_keys.extend(keys);
    }

    /// `alter view a rename column b to c`. When that is not sure, both names may be there.
    pub(super) fn rename_in_view(&mut self, name: &Name, from: &str, to: String, sure: Sure) {
        let is_clear = sure == Sure::Yes && !self.is_loose;
        let rows = self.views.get_mut(name).and_then(|v| v.rows.as_mut());
        let columns = rows.map(|rows| &mut rows.columns);
        let Some((columns, at)) = columns.and_then(|all| {
            Some((all.iter().position(|c| c.name == from)?, all)).map(|(at, all)| (all, at))
        }) else {
            return;
        };
        let new = Column {
            name: to,
            ..columns[at].clone()
        };
        match is_clear {
            true => columns[at] = new,
            false => columns.push(new),
        }
    }

    /// The columns of a table or a view, when all of them are known.
    pub(super) fn columns_of(&self, name: &Name) -> Option<Vec<String>> {
        let view = self.views.get(name).and_then(|v| v.rows.as_ref());
        let table = self.tables.get(name).filter(|t| t.made).or(view)?;
        let names = table.columns.iter().map(|c| c.name.clone());
        table.not_whole.is_none().then(|| names.collect())
    }

    pub(super) fn make_view(
        &mut self,
        name: Name,
        place: Place,
        columns: Option<Vec<String>>,
        sure: Sure,
    ) {
        self.is_back(&name, None, &place);
        let column = |name: String| Column {
            name,
            place: place.clone(),
            required: false,
            default: false,
            may_be_filled: None,
            may_be_required: false,
            unique: false,
            unique_may_be_gone: false,
        };
        let mut rows = columns.map(|columns| Table {
            name: name.clone(),
            place: place.clone(),
            made: true,
            columns: columns.into_iter().map(column).collect(),
            foreign_keys: Vec::new(),
            keys_removed: Vec::new(),
            unique: Vec::new(),
            not_whole: None,
        });
        // Nothing shows which of the two is there, so a column of either one may be.
        let is_clear = sure == Sure::Yes && !self.is_loose;
        if let Some(old) = self.views.get(&name).filter(|_| !is_clear) {
            rows = rows.zip(old.rows.clone()).map(|(mut new, old)| {
                new.columns.extend(old.columns);
                new
            });
        }
        let view = View {
            name: name.clone(),
            place,
            rows,
        };
        if is_clear {
            // A view can't have the name of a table, so an older table is gone by now.
            self.tables.remove(&name);
        }
        self.views.insert(name, view);
    }

    pub(super) fn make_function(&mut self, new: NewFunction, place: Place, text: &str) {
        self.is_back(&new.name, None, &place);
        let gives = given_back(&new, &place);
        let function = Function {
            name: new.name,
            place,
            arguments: new.arguments,
            takes_any: new.takes_any,
            only_type: only(&new.types),
            gives,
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
        self.is_back(&new.name, None, &place);
        let gives = given_back(&new, &place);
        self.functions.push(Made {
            function: Function {
                name: new.name,
                place,
                arguments: new.arguments,
                takes_any: new.takes_any,
                only_type: only(&new.types),
                gives,
            },
            types: new.types,
            text: text.to_string(),
        });
    }

    pub(super) fn drop_function(
        &mut self,
        name: &Name,
        types: Option<&[String]>,
        cascade: bool,
        place: &Place,
        sure: Sure,
    ) {
        let goes = |m: &Made| m.is(name, types);
        // The function of a trigger takes no arguments.
        if types.is_none_or(<[_]>::is_empty) {
            // PostgreSQL drops it on its own only when no trigger runs it any more.
            let sure = if cascade { sure } else { Sure::No };
            self.take(&Take::Function(name.into()), place, sure);
        }
        if sure == Sure::No {
            if self.functions.iter().any(goes) {
                self.may_go(name.clone(), None, place.clone());
            }
            return;
        }
        let before = self.functions.len();
        self.functions.retain(|m| !goes(m));
        let is_left = self.functions.iter().any(|m| m.function.name == *name);
        if self.functions.len() < before && !is_left {
            self.gone(name.clone(), None, place.clone());
        }
    }

    fn may_go(&mut self, of: Name, renamed_to: Option<String>, place: Place) {
        self.may_be_gone.push(Removed {
            of,
            column: None,
            renamed_to,
            made_again: false,
            place,
        });
    }

    fn gone(&mut self, of: Name, renamed_to: Option<String>, place: Place) {
        self.removed.push(Removed {
            of,
            column: None,
            renamed_to,
            made_again: false,
            place,
        });
    }

    /// Drop a table or a view.
    pub(super) fn drop(&mut self, name: &Name, place: &Place, sure: Sure) {
        self.take(&Take::trigger(None, name), place, sure);
        if sure == Sure::No {
            return self.may_go(name.clone(), None, place.clone());
        }
        self.unique.drop_table(name);
        let table = self.tables.remove(name).is_some();
        let view = self.views.remove(name).is_some();
        if table || view {
            self.removed.retain(|r| r.of != *name);
            self.gone(name.clone(), None, place.clone());
        }
    }

    pub(super) fn drop_schema(&mut self, schema: &str, place: &Place, sure: Sure) {
        let tables = self.tables.keys().chain(self.views.keys());
        let names: Vec<Name> = tables.filter(|n| n.schema == schema).cloned().collect();
        for name in names {
            self.drop(&name, place, sure);
        }
        let functions = self.functions.iter().map(|m| m.function.name.clone());
        let names: Vec<Name> = functions.filter(|n| n.schema == schema).collect();
        for name in names {
            self.drop_function(&name, None, true, place, sure);
        }
    }

    /// A table or a view gets another name or another schema.
    pub(super) fn rename(&mut self, from: &Name, to: &Name, place: &Place, sure: Sure) {
        self.is_back(to, None, place);
        if let Some(mut table) = self.tables.get(from).cloned() {
            table.name = to.clone();
            table.place = place.clone();
            self.tables.insert(to.clone(), table);
        } else if let Some(mut view) = self.views.get(from).cloned() {
            view.name = to.clone();
            view.place = place.clone();
            if let Some(rows) = &mut view.rows {
                rows.name = to.clone();
            }
            self.views.insert(to.clone(), view);
        } else {
            // It was made somewhere else.
            self.table(to, place);
            return;
        }
        self.triggers.table_renamed(from, to, sure);
        self.unique.rename_table(from, to);
        if sure == Sure::Yes {
            self.tables.remove(from);
            self.views.remove(from);
            self.gone(from.clone(), Some(to.to_string()), place.clone());
        } else {
            self.may_go(from.clone(), Some(to.to_string()), place.clone());
        }
        for table in self.tables.values_mut() {
            let keys = table.foreign_keys.iter_mut();
            for key in keys
                .chain(&mut table.keys_removed)
                .filter(|k| k.to == *from)
            {
                key.to = to.clone();
            }
        }
    }

    /// One overload of a function gets another name or another schema, and the others stay.
    pub(super) fn rename_function(
        &mut self,
        from: &Name,
        types: Option<&[String]>,
        to: &Name,
        place: &Place,
        sure: Sure,
    ) {
        let is_it = |m: &Made, types| m.is(from, types);
        // Types in a spelling that is not known leave open which one it is, so none goes.
        let is_known = self.functions.iter().any(|m| is_it(m, types));
        let (types, sure) = match is_known {
            true => (types, sure),
            false => (None, Sure::No),
        };
        let renamed = self.functions.iter().filter(|m| is_it(m, types));
        let renamed: Vec<Made> = renamed
            .map(|made| Made {
                function: Function {
                    name: to.clone(),
                    place: place.clone(),
                    ..made.function.clone()
                },
                types: made.types.clone(),
                text: made.text.clone(),
            })
            .collect();
        if renamed.is_empty() {
            let why = "a function that no file makes gets this name";
            let hides = Hides::Functions(vec![to.name.clone()]);
            return self.not_read(place.clone(), why, hides);
        }
        self.is_back(to, None, place);
        if sure == Sure::Yes {
            self.functions.retain(|m| !m.is(from, types));
            if types.is_none_or(<[_]>::is_empty) {
                self.triggers.function_renamed(from, to);
            }
            if !self.functions.iter().any(|m| m.function.name == *from) {
                self.gone(from.clone(), Some(to.to_string()), place.clone());
            }
        } else {
            self.may_go(from.clone(), Some(to.to_string()), place.clone());
        }
        self.functions.extend(renamed);
    }

    /// What the functions with one of these names do, as the files write them.
    pub(super) fn texts_of<'a>(&'a self, names: &'a [Name]) -> impl Iterator<Item = &'a str> {
        let of = |m: &&Made| names.iter().any(|n| n.name == m.function.name.name);
        self.functions.iter().filter(of).map(|m| &*m.text)
    }
}

fn only(types: &[String]) -> Option<String> {
    match types {
        [only] => Some(only.clone()),
        _ => None,
    }
}

/// The rows of a new function, those of a list as a table with the name of the function.
fn given_back(new: &NewFunction, place: &Place) -> Option<Gives> {
    Some(match new.gives.as_ref()? {
        NewRows::Of(table) => Gives::Table(table.clone()),
        NewRows::With(names) => {
            let columns = names.iter().map(|name| Column {
                name: name.clone(),
                place: place.clone(),
                required: false,
                default: false,
                may_be_filled: None,
                may_be_required: false,
                unique: false,
                unique_may_be_gone: false,
            });
            Gives::Rows(Box::new(Table {
                name: new.name.clone(),
                place: place.clone(),
                made: true,
                columns: columns.collect(),
                foreign_keys: Vec::new(),
                keys_removed: Vec::new(),
                unique: Vec::new(),
                not_whole: None,
            }))
        }
    })
}
