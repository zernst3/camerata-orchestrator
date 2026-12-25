//! The triggers that fill a new row, as they stand after the last migration: made, dropped, switched
//! off and made again.

use std::collections::BTreeMap;

use camerata_api_types::app_database::{Name, Place, Table};

use super::fills::{self, Fills};
use super::state::Sure;

/// A table or a function, as far as the text shows its name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Called {
    schema: Option<String>,
    name: Option<String>,
}

impl Called {
    /// By its last name alone, or not at all.
    pub(super) fn part(name: Option<String>) -> Self {
        Called { schema: None, name }
    }

    pub(super) fn of(schema: Option<String>, name: String) -> Self {
        let name = Some(name);
        Called { schema, name }
    }

    fn may_be(&self, other: &Called) -> bool {
        let fits = |a: &Option<String>, b: &Option<String>| a.is_none() || b.is_none() || a == b;
        fits(&self.name, &other.name) && fits(&self.schema, &other.schema)
    }

    /// Whether it says the schema too, and so names one thing only.
    fn is_whole(&self) -> bool {
        self.schema.is_some() && self.name.is_some()
    }
}

impl From<&Name> for Called {
    fn from(name: &Name) -> Self {
        Called {
            schema: Some(name.schema.clone()),
            name: Some(name.name.clone()),
        }
    }
}

/// What a statement takes away or switches off. A trigger without a name: every one of the table, or
/// one whose name the text does not show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Take {
    Trigger {
        name: Option<String>,
        table: Called,
    },
    /// The triggers that run the function go with it.
    Function(Called),
    Off {
        name: Option<String>,
        table: Called,
    },
}

impl Take {
    pub(super) fn trigger(name: Option<String>, table: &Name) -> Self {
        let table = table.into();
        Take::Trigger { name, table }
    }

    fn may_hit(&self, one: &Trigger) -> bool {
        match self {
            Take::Trigger { name, table } | Take::Off { name, table } => {
                one.may_be_called(name.as_deref()) && table.may_be(&one.table)
            }
            Take::Function(function) => function.may_be(&one.function),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Runs {
    Yes,
    /// A statement that may not have run switches it off or on.
    Maybe(Place),
    No,
}

#[derive(Debug, Clone)]
struct Trigger {
    /// More than one after a change of the name that may not have run, none when it is not shown.
    names: Vec<String>,
    /// Not whole for a trigger that a script puts on tables it names while it runs.
    table: Called,
    /// The tables that such a trigger was taken from.
    not_on: Vec<Called>,
    function: Called,
    /// Whether it acts before a new row is written.
    on_new_rows: bool,
    place: Place,
    runs: Runs,
    /// The statement that may have taken it away.
    may_be_gone: Option<Place>,
}

impl Trigger {
    fn may_be_called(&self, name: Option<&str>) -> bool {
        let is_it = |name| self.names.iter().any(|n| n == name);
        self.names.is_empty() || name.is_none_or(is_it)
    }

    /// Whether a statement about this name is about this trigger for sure.
    fn is_called(&self, name: Option<&str>) -> bool {
        name.is_none_or(|name| self.names == [name])
    }

    /// Whether a script that takes it away makes it again.
    fn is_made_by(&self, script: &[fills::ByScript]) -> bool {
        script.iter().any(|new| {
            new.function.name.is_some()
                && new.function.may_be(&self.function)
                && self.is_called(new.name.as_deref())
        })
    }

    /// What leaves open whether it still acts.
    fn doubt(&self) -> Option<&Place> {
        self.may_be_gone.as_ref().or(match &self.runs {
            Runs::Maybe(place) => Some(place),
            Runs::Yes | Runs::No => None,
        })
    }
}

/// What was taken away. A file that is read later may have run before.
struct Taken {
    take: Take,
    place: Place,
    /// The triggers that were there again after it, by their name and their table.
    but: Vec<(String, Called)>,
    /// The ones that the same script makes again.
    made: Vec<fills::ByScript>,
}

impl Taken {
    fn may_hit(&self, one: &Trigger) -> bool {
        let is_back =
            |(name, table): &(String, Called)| one.names == [&**name] && one.table == *table;
        self.take.may_hit(one) && !self.but.iter().any(is_back) && !one.is_made_by(&self.made)
    }
}

#[derive(Default)]
pub(super) struct Triggers {
    all: Vec<Trigger>,
    taken: Vec<Taken>,
    /// Whether what runs later is also read later. Not so for files outside the folder of the
    /// migrations.
    pub(super) order_is_clear: bool,
}

impl Triggers {
    pub(super) fn make(
        &mut self,
        name: String,
        (table, function): (&Name, &Name),
        on_new_rows: bool,
        place: Place,
        sure: Sure,
    ) {
        let mut new = Trigger {
            names: vec![name],
            table: table.into(),
            not_on: Vec::new(),
            function: function.into(),
            on_new_rows,
            place,
            runs: Runs::Yes,
            may_be_gone: None,
        };
        for taken in &mut self.taken {
            let is_before = self.order_is_clear || taken.place.path == new.place.path;
            if is_before && taken.may_hit(&new) {
                taken.but.push((new.names[0].clone(), new.table.clone()));
            }
        }
        let mut last = self.taken.iter().filter(|taken| taken.may_hit(&new));
        new.may_be_gone = last.next().map(|taken| taken.place.clone());
        self.all.retain_mut(|old| {
            if old.table != new.table || !old.may_be_called(new.names.first().map(|n| &**n)) {
                return true;
            }
            let is_same = old.function == new.function && old.on_new_rows == new.on_new_rows;
            if old.names == new.names && (sure == Sure::Yes || is_same) {
                return false;
            }
            old.may_be_gone.get_or_insert_with(|| new.place.clone());
            true
        });
        self.all.push(new);
    }

    pub(super) fn take(&mut self, take: &Take, place: &Place, sure: Sure) {
        self.taken.push(Taken {
            take: take.clone(),
            place: place.clone(),
            but: Vec::new(),
            made: Vec::new(),
        });
        self.all.retain_mut(|one| {
            if !take.may_hit(one) {
                return true;
            }
            let is_sure = sure == Sure::Yes;
            match take {
                // A script may put the trigger on a function that its text does not name.
                Take::Function(gone) if is_sure && gone.is_whole() && one.function == *gone => {
                    return false;
                }
                Take::Trigger { name, table } | Take::Off { name, table }
                    if !one.table.is_whole() =>
                {
                    if is_sure && one.is_called(name.as_deref()) {
                        one.not_on.push(table.clone());
                    }
                }
                Take::Trigger { name, .. } if is_sure && one.is_called(name.as_deref()) => {
                    return false;
                }
                Take::Off { name, .. } if is_sure && one.is_called(name.as_deref()) => {
                    one.runs = Runs::No;
                }
                Take::Off { .. } if one.runs == Runs::Yes => one.runs = Runs::Maybe(place.clone()),
                Take::Off { .. } => {}
                Take::Trigger { .. } | Take::Function(_) => {
                    one.may_be_gone.get_or_insert_with(|| place.clone());
                }
            }
            true
        });
    }

    /// Triggers are switched on again: all of the table without a `name`.
    pub(super) fn switch_on(
        &mut self,
        name: Option<&str>,
        table: &Name,
        place: &Place,
        sure: Sure,
    ) {
        let table = Called::from(table);
        let off = Take::Off {
            name: name.map(str::to_string),
            table: table.clone(),
        };
        let is_last = self.order_is_clear && sure == Sure::Yes;
        self.taken.retain_mut(|taken| {
            let Take::Off {
                name: was,
                table: of,
            } = &taken.take
            else {
                return true;
            };
            if *of != table || !(is_last || taken.place.path == place.path) {
                return true;
            }
            match name {
                Some(name) if was.is_none() => {
                    taken.but.push((name.to_string(), table.clone()));
                    true
                }
                Some(_) => was.as_deref() != name,
                None => false,
            }
        });
        for one in self.all.iter_mut().filter(|one| off.may_hit(one)) {
            one.not_on.retain(|t| *t != table);
            one.runs = match &one.runs {
                _ if sure == Sure::Yes => Runs::Yes,
                Runs::No => Runs::Maybe(place.clone()),
                // A file that switches it off and on again leaves it as it was.
                Runs::Maybe(at) if at.path == place.path => Runs::Yes,
                known => known.clone(),
            };
        }
    }

    pub(super) fn rename(
        &mut self,
        table: &Name,
        (from, to): (&str, String),
        place: &Place,
        sure: Sure,
    ) {
        let table = Called::from(table);
        let own = |one: &&mut Trigger| one.table == table && one.names.iter().any(|n| n == from);
        for one in self.all.iter_mut().filter(own) {
            if sure == Sure::Yes {
                one.names.retain(|n| n != from);
            }
            one.names.push(to.clone());
            // Another file may take it away by its new name, and that one may run last.
            let others = self.taken.iter().filter(|taken| {
                !self.order_is_clear && taken.place.path != place.path && taken.may_hit(one)
            });
            if one.may_be_gone.is_none() {
                one.may_be_gone = others.map(|taken| taken.place.clone()).next();
            }
        }
    }

    pub(super) fn table_renamed(&mut self, from: &Name, to: &Name, sure: Sure) {
        let from = Called::from(from);
        let moved = self.all.iter().filter(|one| one.table == from);
        let moved: Vec<Trigger> = moved
            .map(|one| Trigger {
                table: to.into(),
                ..one.clone()
            })
            .collect();
        if sure == Sure::Yes {
            self.all.retain(|one| one.table != from);
        }
        self.all.extend(moved);
    }

    pub(super) fn function_renamed(&mut self, from: &Name, to: &Name) {
        let from = Called::from(from);
        for one in self.all.iter_mut().filter(|one| one.function == from) {
            one.function = to.into();
        }
    }

    /// Code that a migration runs, and that may make triggers and take them away. `schema`: the one
    /// of a name that says none, `None` when that is not known.
    pub(super) fn script(&mut self, code: &str, place: &Place, schema: Option<&str>) {
        let made = fills::triggers_in(code, schema);
        for take in fills::taken_in(code) {
            self.taken.push(Taken {
                take: take.clone(),
                place: place.clone(),
                but: Vec::new(),
                made: made.clone(),
            });
            for one in &mut self.all {
                if one.is_made_by(&made) || !one.table.is_whole() || !take.may_hit(one) {
                    continue;
                }
                match take {
                    Take::Off { .. } if one.runs == Runs::Yes => {
                        one.runs = Runs::Maybe(place.clone());
                    }
                    Take::Off { .. } => {}
                    Take::Trigger { .. } | Take::Function(_) => {
                        one.may_be_gone.get_or_insert_with(|| place.clone());
                    }
                }
            }
        }
        for new in made {
            self.all.push(Trigger {
                names: new.name.into_iter().collect(),
                table: Called::part(None),
                not_on: Vec::new(),
                function: new.function,
                on_new_rows: true,
                place: place.clone(),
                runs: Runs::Yes,
                may_be_gone: None,
            });
        }
    }

    /// The functions that fill new rows, by their last name.
    pub(super) fn functions(&self) -> impl Iterator<Item = &str> {
        let fills = self.all.iter().filter(|one| one.on_new_rows);
        fills.filter_map(|one| one.function.name.as_deref())
    }

    /// A column that a function before the write fills needs no value from the app. One that it may
    /// fill stays open. `made`: what each function with one of these names does to a column.
    pub(super) fn fill(&self, tables: &mut BTreeMap<Name, Table>, made: &[(Name, fills::Filling)]) {
        let (of_one, of_some): (Vec<&Trigger>, Vec<&Trigger>) = self
            .all
            .iter()
            .filter(|one| one.on_new_rows && one.runs != Runs::No)
            .partition(|one| one.table.is_whole());
        for one in of_one.into_iter().chain(of_some) {
            // What a function that no file makes does is not known.
            let own: Vec<&fills::Filling> = made
                .iter()
                .filter(|(name, _)| {
                    one.function.name.is_some() && one.function.may_be(&name.into())
                })
                .map(|(_, filling)| filling)
                .collect();
            for (name, table) in tables.iter_mut() {
                let called = Called::from(name);
                if !one.table.may_be(&called) || one.not_on.contains(&called) {
                    continue;
                }
                for column in &mut table.columns {
                    let does = own.iter().map(|f| f.of(&column.name)).max();
                    let does = does.unwrap_or(Fills::MayFill);
                    if does == Fills::Yes && one.table.is_whole() && one.doubt().is_none() {
                        column.default = true;
                    } else if does != Fills::No {
                        column.may_be_filled = Some(one.why_open());
                    }
                }
            }
        }
    }
}

impl Trigger {
    fn why_open(&self) -> String {
        let at = |place: &Place| format!("({} line {})", place.path, place.line);
        if !self.table.is_whole() {
            return format!(
                "a script puts a trigger on tables that it names while it runs, and that may fill \
                 the column {}",
                at(&self.place)
            );
        }
        let schema = self.function.schema.iter().filter(|s| *s != "public");
        let function: Vec<&str> = schema
            .chain(&self.function.name)
            .map(String::as_str)
            .collect();
        let function = function.join(".");
        match self.doubt() {
            Some(place) => format!(
                "a trigger that runs `{function}` may fill the column, and the files do not show \
                 whether it is still there and switched on after the last migration {}",
                at(place)
            ),
            None => format!(
                "a trigger runs `{function}` before the row is written, and the files do not show \
                 that it leaves the column alone {}",
                at(&self.place)
            ),
        }
    }
}
