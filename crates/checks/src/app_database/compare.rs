//! The queries of the app against the schema of its database. It knows the common form and no
//! client, no tool and no file format.
//!
//! # When a name is a difference
//!
//! Only when every schema that may hold it was read far enough to say that it is not there, and the
//! files describe the database at all ([`SEVERAL`]). Everything else is not compared, with its
//! reason.

mod look;

#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};

use camerata_api_types::app_database::{
    Argument, Asks, Comparison, Difference, Fields, InTypesOnly, Name, NotCompared, Place, Query,
    Related, RepoDatabase, SchemaPlace, SecondMeasure, Shown, TablesUsed, What, Why, FORMAT,
};

use self::look::{Found, Look, Seen};

/// So many used tables that no file makes mean that the database is changed outside the files. No
/// single name is then reported. The rule says "several".
pub const SEVERAL: usize = 2;

/// The second measure also asks that at least one in so many of the used tables is made by no file.
/// It decides nothing: it is counted for the operator.
pub const ONE_IN: usize = 4;

mod reasons {
    pub(super) const NO_SCHEMA: &str = "its repository holds no schema files";
    pub(super) const NOT_DESCRIBED: &str =
        "the schema files don't make several of the tables the app uses, so the database is \
         changed outside of them";
    pub(super) const NOT_ALL_NAMES: &str = "the code does not show all of its names";
}

/// Compare the queries of all repositories with the schemas of all of them.
pub fn compare(repos: &BTreeMap<String, RepoDatabase>) -> Comparison {
    let look = Look::new(repos);
    let mut done = Pass {
        look: &look,
        repo: "",
        place: None,
        whole: true,
        used: BTreeSet::new(),
        made_by_none: BTreeSet::new(),
        differences: Vec::new(),
        not_compared: BTreeSet::new(),
        in_types_only: BTreeSet::new(),
    };
    let mut queries = 0;
    let mut compared = 0;
    let mut outside = Vec::new();
    for (repo, found) in repos {
        queries += found.queries.len();
        for query in &found.queries {
            done.repo = repo;
            // Models in code alone say too little about what the database holds.
            let has_files = found.schemas.iter().any(look::makes_something);
            if !has_files {
                outside.push(done.open(&query.place, None, reasons::NO_SCHEMA));
                continue;
            }
            done.whole = true;
            done.query(query);
            compared += usize::from(done.whole);
        }
    }
    done.finish(queries, compared, outside)
}

/// One pass over the queries.
struct Pass<'a> {
    look: &'a Look<'a>,
    repo: &'a str,
    place: Option<&'a Place>,
    /// Whether every name of the query at hand was compared.
    whole: bool,
    used: BTreeSet<Name>,
    made_by_none: BTreeSet<Name>,
    differences: Vec<Difference>,
    not_compared: BTreeSet<NotCompared>,
    in_types_only: BTreeSet<InTypesOnly>,
}

impl<'a> Pass<'a> {
    fn finish(self, queries: usize, compared: usize, outside: Vec<NotCompared>) -> Comparison {
        let (used, none) = (self.used.len(), self.made_by_none.len());
        let described = none < SEVERAL;
        let second = none < SEVERAL || none * ONE_IN < used;
        let mut not_compared: Vec<NotCompared> = self.not_compared.into_iter().collect();
        if !described {
            not_compared.extend(self.differences.iter().map(|d| NotCompared {
                repo: d.repo.clone(),
                place: d.place.clone(),
                name: Some(d.name.clone().unwrap_or_else(|| d.of.to_string())),
                reason: reasons::NOT_DESCRIBED.to_string(),
            }));
        }
        not_compared.extend(outside);
        not_compared.sort();
        not_compared.dedup();
        Comparison {
            format: FORMAT,
            queries,
            compared,
            not_compared,
            in_types_only: self.in_types_only.into_iter().collect(),
            tables: TablesUsed {
                used,
                made_by_none: self.made_by_none.into_iter().collect(),
            },
            described,
            second_measure: SecondMeasure {
                described: second,
                differences: if second {
                    self.differences.clone()
                } else {
                    Vec::new()
                },
            },
            differences: if described {
                self.differences
            } else {
                Vec::new()
            },
        }
    }

    fn open(&self, place: &Place, name: Option<String>, reason: &str) -> NotCompared {
        NotCompared {
            repo: self.repo.to_string(),
            place: place.clone(),
            name,
            reason: reason.to_string(),
        }
    }

    fn leave_open(&mut self, name: Option<String>, reason: &str) {
        self.whole = false;
        if let Some(place) = self.place {
            let open = self.open(place, name, reason);
            self.not_compared.insert(open);
        }
    }

    fn query(&mut self, query: &'a Query) {
        self.place = Some(&query.place);
        let database = query.database.as_deref();
        match &query.asks {
            Asks::Table {
                table: Shown::NotShown { not_shown },
                ..
            }
            | Asks::Function {
                function: Shown::NotShown { not_shown },
                ..
            } => self.leave_open(None, not_shown),
            Asks::Table {
                table: Shown::Shown(table),
                reads,
                writes,
                related,
            } => {
                let seen = self.table(database, table);
                self.columns(&seen, table, [reads, writes]);
                self.related(database, &seen, table, related);
            }
            Asks::Function {
                function: Shown::Shown(function),
                arguments,
            } => self.function(database, function, arguments),
        }
    }

    /// Look the table up and say it when it is missing.
    fn table(&mut self, database: Option<&str>, table: &Name) -> Seen<'a> {
        let seen = self.look.table(database, table);
        self.used.insert(table.clone());
        match &seen {
            Seen::Found { .. } => {}
            Seen::NotMade => {
                self.made_by_none.insert(table.clone());
                let why = "the schema files change this table and none of them makes it";
                self.leave_open(Some(table.to_string()), why);
            }
            Seen::Hidden(why) => self.leave_open(Some(table.to_string()), why),
            Seen::Gone(gone) => self.missing(What::Table, table, None, gone.clone()),
            Seen::Never(other_spelling) => {
                self.made_by_none.insert(table.clone());
                let gone = look::Gone {
                    other_spelling: other_spelling.clone(),
                    ..look::Gone::never()
                };
                self.missing(What::Table, table, None, gone);
            }
        }
        seen
    }

    fn columns(&mut self, seen: &Seen<'a>, table: &Name, asked: [&Fields; 2]) {
        let Seen::Found { .. } = seen else {
            return;
        };
        if asked.iter().any(|fields| !fields.all) {
            self.leave_open(None, reasons::NOT_ALL_NAMES);
        }
        let names: BTreeSet<&String> = asked.iter().flat_map(|fields| &fields.names).collect();
        for name in names {
            self.column(seen, table, name);
        }
    }

    fn column(&mut self, seen: &Seen<'a>, table: &Name, name: &str) {
        match self.look.column(seen, table, name) {
            Found::There => {}
            Found::Hidden(why) => self.leave_open(Some(format!("{table}.{name}")), &why),
            Found::Gone(gone) => self.missing(What::Column, table, Some(name), gone),
        }
    }

    /// The tables a query reaches through `table`.
    fn related(
        &mut self,
        database: Option<&str>,
        seen: &Seen<'a>,
        table: &Name,
        related: &'a [Related],
    ) {
        for one in related {
            // The name of a key or of its column stands for the table the key leads to.
            let to = self.look.through_key(seen, &one.name);
            let to = to.unwrap_or_else(|| Name::new(&*table.schema, &*one.name));
            let is_function = !matches!(self.look.table(database, &to), Seen::Found { .. })
                && self.look.is_function(&to);
            if is_function {
                let why = "a function gives it, and what that gives back is not read";
                self.leave_open(Some(to.to_string()), why);
                continue;
            }
            let found = self.table(database, &to);
            self.columns(
                &found,
                &to,
                [
                    &one.reads,
                    &Fields {
                        names: Vec::new(),
                        all: true,
                    },
                ],
            );
            self.related(database, &found, &to, &one.related);
        }
    }

    fn function(&mut self, database: Option<&str>, function: &Name, given: &Fields) {
        let overloads = match self.look.functions(database, function) {
            Ok(found) => found,
            Err(Found::Hidden(why)) => return self.leave_open(Some(function.to_string()), &why),
            Err(Found::Gone(gone)) => return self.missing(What::Function, function, None, gone),
            Err(Found::There) => return,
        };
        if !given.all {
            self.leave_open(None, reasons::NOT_ALL_NAMES);
        }
        let names: BTreeSet<&str> = given.names.iter().map(String::as_str).collect();
        let misfits = overloads.iter().map(|one| {
            let (wrong, left_out) = misfit(&one.function.arguments, &names, given.all);
            (wrong, left_out, one)
        });
        // The overload that the call is closest to.
        let closest = misfits.min_by_key(|(wrong, left_out, _)| wrong.len() + left_out.len());
        let Some((wrong, left_out, closest)) = closest else {
            return;
        };
        if wrong.is_empty() && left_out.is_empty()
            || overloads.iter().any(|one| one.function.takes_any)
        {
            return;
        }
        let has_no_name = |one: &look::Overload<'_>| {
            let mut arguments = one.function.arguments.iter();
            arguments.any(|a| a.name.is_none())
        };
        if overloads.iter().any(has_no_name) {
            let why = "an argument of the function has a type and no name";
            return self.leave_open(Some(function.to_string()), why);
        }
        for (what, names) in [(What::Argument, wrong), (What::ArgumentLeftOut, left_out)] {
            for name in names {
                if let Some(why) = self.look.hides_a_function(database, &function.name) {
                    self.leave_open(Some(function.to_string()), &why);
                    continue;
                }
                let arguments = closest.function.arguments.iter();
                let known: Vec<&str> = arguments.filter_map(|a| a.name.as_deref()).collect();
                let gone = look::Gone {
                    why: if what == What::Argument {
                        Why::NeverMade
                    } else {
                        Why::Needed
                    },
                    at: Some(closest.at()),
                    other_spelling: look::in_another_spelling(&name, known),
                };
                self.missing(what, function, Some(&name), gone);
            }
        }
    }

    /// A name that no schema has: a difference, unless the live database is known to have it.
    fn missing(&mut self, what: What, of: &Name, name: Option<&str>, gone: look::Gone) {
        let Some(place) = self.place else {
            return;
        };
        let in_types = self.look.in_types(self.repo, of, name);
        if in_types == Some(true) && what != What::ArgumentLeftOut {
            self.whole = false;
            self.in_types_only.insert(InTypesOnly {
                repo: self.repo.to_string(),
                place: place.clone(),
                of: of.clone(),
                name: name.map(str::to_string),
            });
            return;
        }
        let difference = Difference {
            repo: self.repo.to_string(),
            place: place.clone(),
            what,
            of: of.clone(),
            name: name.map(str::to_string),
            why: gone.why,
            schema: gone.at.map(|(repo, place)| SchemaPlace {
                repo: repo.to_string(),
                place: place.clone(),
            }),
            other_spelling: gone.other_spelling,
            not_in_types: in_types == Some(false),
        };
        if !self.differences.contains(&difference) {
            self.differences.push(difference);
        }
    }
}

/// The given names that the function doesn't have, and the ones it needs and doesn't get.
fn misfit(arguments: &[Argument], given: &BTreeSet<&str>, all: bool) -> (Vec<String>, Vec<String>) {
    let has = |name: &str| arguments.iter().any(|a| a.name.as_deref() == Some(name));
    let wrong = given.iter().filter(|g| !has(g)).map(ToString::to_string);
    let needed = arguments.iter().filter(|a| all && !a.optional);
    let left_out = needed
        .filter_map(|a| a.name.clone())
        .filter(|name| !given.contains(name.as_str()));
    (wrong.collect(), left_out.collect())
}
