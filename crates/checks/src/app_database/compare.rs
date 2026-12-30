//! The queries of the app against the schema of its database. It knows the common form and no
//! client, no tool and no file format.
//!
//! # When a name is a difference
//!
//! Only when every schema that may hold it was read far enough to say that it is not there, and the
//! files describe the database at all ([`SEVERAL`]). A name that the files themselves take away or
//! rename, and one on a table that they make, needs no such measure. Everything else is not compared, with its reason.

mod behind;
mod claims;
mod conflict;
mod look;

#[cfg(test)]
mod tests;

use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use camerata_api_types::app_database::{
    Argument, Asks, Comparison, Difference, Does, Fields, Function, InSome, InTypesOnly, LiveName,
    Name, NotCompared, NotCovered, OfRows, OneOf, Place, Query, Related, RepoDatabase, SchemaPlace,
    SecondMeasure, Shown, SqlGoes, TablesUsed, Used, What, Why, FORMAT,
};

use self::look::{Database, Found, Look, Seen};
use super::sql_files::migration_in_code;

/// So many used tables that no file makes mean that the database is changed outside the files. A
/// table or a function that they never had is then not reported, and everything on the tables that
/// they do make still is. The rule says "several". A name that may be the one of a key is no table
/// and does not count.
pub const SEVERAL: usize = 2;

/// The second measure also asks that at least one in so many of the used tables is made by no file.
/// It decides nothing: it is counted for the operator.
pub const ONE_IN: usize = 4;

pub(in crate::app_database) mod reasons {
    pub(super) const NO_SCHEMA: &str = "its repo holds no schema files";
    pub(super) const OF_A_FUNCTION: &str =
        "the columns of what a function gives back are not compared";
    pub(super) const OF_A_VIEW: &str = "it is a view, and not all of its columns can be told";
    pub(super) const NOT_DESCRIBED: &str =
        "the schema files don't make several of the tables the app uses, so the database is \
         changed outside of them";
    pub(super) const OF_THE_PLATFORM: &str =
        "the platform makes this table, and the column is none of the known ones";
    /// How the coverage line calls what is outside of the schema files.
    pub(super) const OF_ITS_OWN: &str = "queries on tables that the code itself makes";
    pub(in crate::app_database) const PUT_TOGETHER: &str =
        "SQL queries that are put together while the app runs";
    pub(super) const IN_A_MIGRATION: &str =
        "queries in migrations, which ran on the tables of their time,";
    pub(super) const IN_A_SCRIPT: &str =
        "queries of scripts that move rows, for a name that a later migration takes away,";
    pub(super) const LOOKED_FOR: &str = "queries on tables that the code looks for first";
    pub(super) const NOT_IN_MODEL: &str =
        "no migration makes the table, and its model does not have the column";
    /// A model needs the key to join two tables, whether the database has it or not.
    pub(super) const KEY_REMOVED: &str =
        "a migration removes this key, and nothing shows whether the model keeps it only to join \
         the tables";
    pub(super) const NOTHING_IN_SCHEMA: &str = "no file makes anything in the schema";
    pub(super) const MAY_BE_REQUIRED: &str =
        "a statement that may not have run makes the column required, and nothing shows whether \
         it did";
    pub(super) const UNIQUE_MAY_BE_GONE: &str =
        "a statement that may not have run takes away the rule that keeps the values apart, and \
         nothing shows whether it did";
    pub(super) const KEY_MAY_BE_GONE: &str =
        "a statement that may not have run takes this key away, and nothing shows whether it did";
    pub(super) const NOT_ALL_NAMES: &str = "the code does not show all of its names";
    pub(super) const MAY_HOLD_MORE: &str =
        "the type of the new row does not name it, and the row may hold more than its type says";
    pub(super) const SOMETIMES: &str =
        "only some forms of the row have it, and the code does not show which form goes here";
    pub(super) const UNDER_A_CONDITION: &str =
        "a condition in a function that serves several queries decides whether this one asks for \
         it";
    pub(super) const TYPES_KEEP_IT: &str =
        "a file takes it away and the types of the live database still have it, so either the \
         types are old or somebody put it back by hand";
    pub(super) const OF_ANOTHER: &str =
        "the code may ask several tables here, one of the others has the column, and nothing \
         shows which one it is";
    pub(super) const MAY_BE_ANOTHER: &str =
        "no table of the query has it, and it may be a name that the query itself gives";
    pub(super) const NO_KEY: &str =
        "no table has this name, and no key or key column with it was found in the files";
    pub(super) const ANOTHER_STORE: &str =
        "nothing shows which database this SQL goes to, and no file makes the table";
    pub(super) const ANOTHER_ADDRESS: &str =
        "this SQL may go to another database than the one the files describe";
    pub(super) const GIVEN_UNDER_A_CONDITION: &str =
        "the function needs it, and a condition in the code decides whether it is given";
    pub(super) const TWO_WAYS: &str = "more than one key or table fits the name";
}

/// Compare the queries of all repositories with the schemas of all of them.
pub fn compare(repos: &BTreeMap<String, RepoDatabase>) -> Comparison {
    let look = Look::new(repos);
    let mut done = Pass::new(&look);
    let mut queries = 0;
    let mut compared = 0;
    let mut all_columns = 0;
    let mut rest_on_measure = 0;
    let mut outside = Vec::new();
    let mut whole = Vec::new();
    for (repo, found) in repos {
        done.in_sql.extend(&found.named_in_sql);
        queries += found.queries.len();
        all_columns += found.queries.iter().filter(|q| q.all_columns).count();
        for query in &found.queries {
            done.repo = repo;
            // It ran once, on the tables of its time.
            if migration_in_code(&query.place.path).is_some() {
                (done.elsewhere).insert((repo, reasons::IN_A_MIGRATION, &query.place));
                continue;
            }
            // Models in code alone say too little about what the database holds.
            let has_files = found.schemas.iter().any(look::makes_something);
            if !has_files && query.sql.is_some() {
                // SQL in the code says it once: nothing of it can be compared.
                let is_said = outside.iter().any(|n: &NotCompared| n.repo == *repo);
                if !is_said {
                    outside.push(done.open(&query.place, None, reasons::NO_SCHEMA));
                }
                continue;
            }
            if !has_files {
                outside.push(done.open(&query.place, None, reasons::NO_SCHEMA));
                continue;
            }
            done.whole = true;
            done.rests_on_measure = false;
            let before = done.differences.len();
            done.query(query);
            if moves_rows(&query.place.path) {
                let mut own = done.differences.split_off(before);
                let all = own.len();
                own.retain(|one| !one.why.is_proven());
                if own.len() < all {
                    (done.elsewhere).insert((repo, reasons::IN_A_SCRIPT, &query.place));
                }
                done.differences.append(&mut own);
            }
            compared += usize::from(done.whole);
            rest_on_measure += usize::from(done.whole && done.rests_on_measure);
            if done.whole && !done.rests_on_measure && done.differences.len() > before {
                whole.push(before..done.differences.len());
            }
        }
    }
    let counted = Counted {
        queries,
        compared,
        all_columns,
        rest_on_measure,
        whole,
    };
    let elsewhere = std::mem::take(&mut done.elsewhere);
    let mut comparison = done.finish(counted, outside);
    comparison.not_covered = not_covered(repos, elsewhere);
    claims::add(&mut comparison, repos);
    comparison
}

/// Whether the file is a script that moves the rows for a migration, `scripts/migrate-users.ts`. It
/// may ask for what the migration takes away afterwards.
fn moves_rows(path: &str) -> bool {
    let mut parts = path.rsplit('/');
    let name = parts.next().unwrap_or_default();
    let is_a_move = ["migrate-", "migrate_", "backfill-", "backfill_"];
    is_a_move.iter().any(|start| name.starts_with(start)) && parts.any(|part| part == "scripts")
}

/// What was not read at all, for each repository.
fn not_covered(
    repos: &BTreeMap<String, RepoDatabase>,
    elsewhere: BTreeSet<(&str, &str, &Place)>,
) -> BTreeMap<String, Vec<NotCovered>> {
    let mut all: BTreeMap<String, Vec<NotCovered>> = BTreeMap::new();
    for (repo, found) in repos {
        let mut own = RepoDatabase {
            not_covered: found.not_covered.clone(),
            ..RepoDatabase::default()
        };
        for (_, what, place) in elsewhere.iter().filter(|(of, _, _)| of == repo) {
            own.leave_out(what, place);
        }
        if !own.not_covered.is_empty() {
            all.insert(repo.clone(), own.not_covered);
        }
    }
    all
}

/// The same name that stays open for the same reason stands here once, at its first place, with
/// how many other places have it.
fn each_once(mut all: Vec<NotCompared>) -> Vec<NotCompared> {
    all.sort();
    all.dedup();
    let mut found: Vec<NotCompared> = Vec::with_capacity(all.len());
    let mut known: HashMap<(String, String, String), usize> = HashMap::new();
    for one in all {
        let is_one_cause = one.reason == reasons::KEY_REMOVED
            || one.reason.starts_with(reasons::NOTHING_IN_SCHEMA);
        let name = match &one.name {
            Some(_) if is_one_cause => String::new(),
            Some(name) => name.clone(),
            // A repository without schema files is one open question too.
            None if one.reason == reasons::NO_SCHEMA => String::new(),
            // So is one function that many queries go through.
            None if one.reason.starts_with("it is handed to `") => String::new(),
            None => {
                found.push(one);
                continue;
            }
        };
        match known.entry((one.repo.clone(), name, one.reason.clone())) {
            Entry::Occupied(at) => found[*at.get()].more += 1 + one.more,
            Entry::Vacant(at) => {
                at.insert(found.len());
                found.push(one);
            }
        }
    }
    found
}

struct Counted {
    queries: usize,
    compared: usize,
    all_columns: usize,
    /// How many of the compared ones have a difference that counts only when the files describe the
    /// database.
    rest_on_measure: usize,
    /// The differences of each of the others that has some.
    whole: Vec<std::ops::Range<usize>>,
}

/// One pass over the queries.
struct Pass<'a> {
    look: &'a Look<'a>,
    repo: &'a str,
    place: Option<&'a Place>,
    /// What the query at hand does, and the database it goes to.
    does: &'a [Does],
    /// Set when the query at hand is SQL in the code.
    sql: Option<SqlGoes>,
    database: Database<'a>,
    /// Whether every name of the query at hand was compared.
    whole: bool,
    /// Whether the query itself said why names are missing.
    is_said: bool,
    /// Whether the query at hand has a difference that the files alone don't prove.
    rests_on_measure: bool,
    /// The names that only some forms of the row of the query have.
    sometimes: &'a [String],
    /// The names that some forms of the row of the query do not have.
    in_some: &'a [InSome],
    /// The other tables that the query may ask instead.
    instead_of: &'a [Name],
    /// Whether a model asks, and not a query.
    by_model: bool,
    used: BTreeSet<Name>,
    made_by_none: BTreeSet<Name>,
    /// The columns that queries ask for and that are there.
    there: BTreeSet<(Name, String)>,
    /// The columns that no file makes and that SQL in the files names.
    in_sql: BTreeSet<&'a LiveName>,
    differences: Vec<Difference>,
    not_compared: BTreeSet<NotCompared>,
    in_types_only: BTreeSet<InTypesOnly>,
    /// SQL on what no schema file has to make, with what the coverage line calls it.
    elsewhere: BTreeSet<(&'a str, &'static str, &'a Place)>,
}

impl<'a> Pass<'a> {
    fn new(look: &'a Look<'a>) -> Self {
        Pass {
            look,
            repo: "",
            place: None,
            does: &[],
            sql: None,
            database: None,
            whole: true,
            is_said: false,
            rests_on_measure: false,
            sometimes: &[],
            in_some: &[],
            instead_of: &[],
            by_model: false,
            used: BTreeSet::new(),
            made_by_none: BTreeSet::new(),
            there: BTreeSet::new(),
            in_sql: BTreeSet::new(),
            differences: Vec::new(),
            not_compared: BTreeSet::new(),
            in_types_only: BTreeSet::new(),
            elsewhere: BTreeSet::new(),
        }
    }

    fn finish(self, counted: Counted, outside: Vec<NotCompared>) -> Comparison {
        let (used, none) = (self.used.len(), self.made_by_none.len());
        let described = none < SEVERAL;
        let second = none < SEVERAL || none * ONE_IN < used;
        let mut not_compared: Vec<NotCompared> = self.not_compared.into_iter().collect();
        let known = |is_described| behind::Known {
            is_described,
            in_sql: self.in_sql.clone(),
            there: &self.there,
        };
        let given = |described: bool| -> Vec<Difference> {
            let behind = behind::tables(&self.differences, &known(described));
            let all = self.differences.iter();
            let stays = all.filter(|d| described || !rests_on_measure(d));
            let stays = stays.filter(|d| !behind::explains(&behind, d));
            stays.cloned().collect()
        };
        let behind = behind::tables(&self.differences, &known(described));
        not_compared.extend(behind::said(&behind, &self.differences));
        let is_open = |all: &&std::ops::Range<usize>| {
            let mut all = self.differences[(*all).clone()].iter();
            all.any(|d| behind::explains(&behind, d))
        };
        let open = counted.whole.iter().filter(is_open).count();
        if !described {
            let held_back = self.differences.iter().filter(|d| rests_on_measure(d));
            not_compared.extend(held_back.map(|d| NotCompared {
                repo: d.repo.clone(),
                place: d.place.clone(),
                name: Some(match &d.name {
                    Some(name) => format!("{}.{name}", d.of),
                    None => d.of.to_string(),
                }),
                reason: reasons::NOT_DESCRIBED.to_string(),
                more: 0,
            }));
        }
        not_compared.extend(outside);
        Comparison {
            format: FORMAT,
            queries: counted.queries,
            compared: match described {
                true => counted.compared - open,
                false => counted.compared - counted.rest_on_measure - open,
            },
            all_columns: counted.all_columns,
            models: 0,
            not_compared: each_once(not_compared),
            not_covered: BTreeMap::new(),
            in_types_only: self.in_types_only.into_iter().collect(),
            tables: TablesUsed {
                used,
                made_by_none: self.made_by_none.into_iter().collect(),
            },
            described,
            second_look: None,
            second_measure: SecondMeasure {
                described: second,
                differences: given(second),
            },
            differences: given(described),
        }
    }

    fn open(&self, place: &Place, name: Option<String>, reason: &str) -> NotCompared {
        NotCompared {
            repo: self.repo.to_string(),
            place: place.clone(),
            name,
            reason: reason.to_string(),
            more: 0,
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
        self.does = &query.does;
        self.sql = query.sql;
        self.sometimes = &query.sometimes;
        self.in_some = &query.in_some;
        self.instead_of = &query.instead_of;
        let database = (self.look).database_of(self.repo, query.database.as_deref());
        self.database = database;
        for why in &query.open {
            self.leave_open(None, why);
        }
        self.is_said = !query.open.is_empty();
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
                adds_rows,
                rows_may_hold_more,
                related,
            } => {
                let seen = self.table(database, table, None);
                self.columns(database, &seen, table, [reads, writes]);
                let old = query.total.as_deref();
                let old = old.filter(|n| self.look.is_removed(database, table, n));
                if let Some(name) = old {
                    self.column(database, &seen, table, (name, Used::Read));
                }
                if !query.conflict.is_empty() {
                    self.conflict(&seen, table, &query.conflict);
                }
                if *adds_rows && writes.all {
                    self.new_rows(database, table, &writes.names, *rows_may_hold_more);
                }
                self.related(database, &seen, table, related);
            }
            Asks::Function {
                function: Shown::Shown(function),
                arguments,
                rows,
            } => {
                self.function(database, function, arguments);
                if let Some(rows) = rows {
                    self.rows_of_a_function(database, function, rows);
                }
            }
        }
        for one in &query.one_of {
            self.one_of(database, one);
        }
    }

    /// Look the table up and say it when it is missing.
    fn table(&mut self, database: Database<'_>, table: &Name, used: Option<Used>) -> Seen<'a> {
        let seen = self.look.table(database, table);
        let outside = match (self.sql, &seen) {
            (_, Seen::Found { .. } | Seen::NotMade | Seen::Gone(_)) => None,
            (Some(SqlGoes::ToATableItLooksFor), _) => Some(reasons::LOOKED_FOR),
            (Some(SqlGoes::ToItsOwnTable), _) => Some(reasons::OF_ITS_OWN),
            (Some(SqlGoes::ToRowsOfAStatement), _) => Some(reasons::PUT_TOGETHER),
            (Some(SqlGoes::NotShown | SqlGoes::ToTheOnlyOne), Seen::Never(_)) => {
                self.leave_open(Some(table.to_string()), reasons::ANOTHER_STORE);
                return seen;
            }
            _ => None,
        };
        if let Some(what) = outside {
            // The coverage line says it.
            self.whole = false;
            let place = self.place.map(|place| (self.repo, what, place));
            self.elsewhere.extend(place);
            return seen;
        }
        self.used.insert(table.clone());
        match &seen {
            Seen::Found { .. } => {
                if let Some(why) = self.look.may_be_gone(database, table, None) {
                    self.leave_open(Some(table.to_string()), &why);
                }
            }
            Seen::NotMade => {
                self.made_by_none.insert(table.clone());
                let why = "the schema files change this table and none of them makes it";
                self.leave_open(Some(table.to_string()), why);
            }
            Seen::Hidden(why) => self.leave_open(Some(table.to_string()), why),
            Seen::Gone(gone) => self.missing(What::Table, table, (None, used), gone.clone()),
            Seen::Never(other_spelling) => {
                self.made_by_none.insert(table.clone());
                let gone = look::Gone {
                    other_spelling: other_spelling.clone(),
                    ..look::Gone::never()
                };
                self.missing(What::Table, table, (None, used), gone);
            }
        }
        seen
    }

    /// A name that a column of any of the tables may have. When none of them has it, that is said
    /// of the table with the closest name, or else of the closest table.
    fn one_of(&mut self, database: Database<'_>, one: &OneOf) {
        let mut gone: Vec<(&Name, look::Gone<'a>)> = Vec::new();
        let mut hidden = None;
        for table in &one.tables {
            let seen = self.look.table(database, table);
            // What is unclear about the table itself is said already.
            if !matches!(seen, Seen::Found { .. }) {
                return;
            }
            match self.look.column(database, &seen, table, &one.name) {
                Found::There => return,
                Found::Hidden(why) => {
                    hidden.get_or_insert((table, why));
                }
                Found::Gone(why) => gone.push((table, why)),
            }
        }
        if let Some((table, why)) = hidden {
            return self.leave_open(Some(format!("{table}.{}", one.name)), &why);
        }
        let by_name = gone.iter().position(|(_, gone)| {
            gone.other_spelling.is_some() || !matches!(gone.why, Why::NeverMade)
        });
        let Some((table, why)) = gone.into_iter().nth(by_name.unwrap_or_default()) else {
            return;
        };
        if one.may_be_another {
            let name = format!("{table}.{}", one.name);
            return self.leave_open(Some(name), reasons::MAY_BE_ANOTHER);
        }
        self.missing(
            What::Column,
            table,
            (Some(&one.name), Some(Used::Read)),
            why,
        );
    }

    /// Whether neither a model of the table nor the types of the live database have the column.
    fn is_new_to_models(&self, table: &Name, column: &str) -> bool {
        self.look.no_model_has(table, column)
            && self.look.in_types(self.repo, table, Some(column)) != Some(true)
    }

    fn columns(
        &mut self,
        database: Database<'_>,
        seen: &Seen<'a>,
        table: &Name,
        asked: [&Fields; 2],
    ) {
        if let Seen::Hidden(_) = seen {
            let names = asked.into_iter().flat_map(|fields| &fields.names);
            let names: BTreeSet<&String> = names.collect();
            let is_new = |n: &&String| self.is_new_to_models(table, n);
            let new: Vec<&String> = names.into_iter().filter(is_new).collect();
            for name in new {
                self.leave_open(Some(format!("{table}.{name}")), reasons::NOT_IN_MODEL);
            }
        }
        let Seen::Found { .. } = seen else {
            return;
        };
        if !self.is_said && asked.iter().any(|fields| !fields.all) {
            self.leave_open(None, reasons::NOT_ALL_NAMES);
        }
        let [reads, writes] = asked.map(|fields| &fields.names);
        let names: BTreeSet<&String> = reads.iter().chain(writes).collect();
        for name in names {
            let used = match (reads.contains(name), writes.contains(name)) {
                (true, true) => Used::Both,
                (false, true) => Used::Written,
                _ => Used::Read,
            };
            self.column(database, seen, table, (name, used));
        }
    }

    fn column(
        &mut self,
        database: Database<'_>,
        seen: &Seen<'a>,
        table: &Name,
        (name, used): (&str, Used),
    ) {
        match self.look.column(database, seen, table, name) {
            Found::There => {
                self.there.insert((table.clone(), name.to_string()));
                if let Some(why) = self.look.may_be_gone(database, table, Some(name)) {
                    self.leave_open(Some(format!("{table}.{name}")), &why);
                }
            }
            Found::Hidden(why) => self.leave_open(Some(format!("{table}.{name}")), &why),
            Found::Gone(_) if self.sometimes.iter().any(|one| one == name) => {
                let why = match used {
                    Used::Written => reasons::SOMETIMES,
                    _ => reasons::UNDER_A_CONDITION,
                };
                self.leave_open(Some(format!("{table}.{name}")), why);
            }
            Found::Gone(_) if self.is_of_another(database, name) => {
                self.leave_open(Some(format!("{table}.{name}")), reasons::OF_ANOTHER);
            }
            Found::Gone(gone) => {
                self.missing(What::Column, table, (Some(name), Some(used)), gone);
            }
        }
    }

    /// Whether another table that the same place may ask has the column.
    fn is_of_another(&self, database: Database<'_>, name: &str) -> bool {
        self.instead_of.iter().any(|table| {
            let seen = self.look.table(database, table);
            matches!(seen, Seen::Found { .. })
                && !matches!(
                    self.look.column(database, &seen, table, name),
                    Found::Gone(_)
                )
        })
    }

    /// A new row that leaves out a column it needs is refused.
    fn new_rows(
        &mut self,
        database: Database<'_>,
        table: &Name,
        given: &[String],
        may_hold_more: bool,
    ) {
        let given: BTreeSet<String> = given.iter().cloned().collect();
        let in_some = |name: &str| self.in_some.iter().find(|one| one.name == name);
        let in_each: BTreeSet<String> = given
            .iter()
            .filter(|n| in_some(n).is_none())
            .cloned()
            .collect();
        for needed in self.look.needed(database, table, &in_each) {
            // It is given under an old or a wrong name, and that is said already.
            let is_meant = |name: &&String| {
                let old = self.look.renamed_to(database, table, name);
                old.as_deref() == Some(needed.name)
                    || look::in_another_spelling(needed.name, [name.as_str()]).is_some()
            };
            let mut others = given.iter().filter(|name| *name != needed.name);
            if others.any(|name| is_meant(&name)) {
                continue;
            }
            let is_open = in_some(needed.name).is_some_and(|one| !one.is_shown);
            let more = may_hold_more.then(|| reasons::MAY_HOLD_MORE.to_string());
            let more = more.or_else(|| is_open.then(|| reasons::SOMETIMES.to_string()));
            if let Some(why) = needed.open.or(more) {
                self.leave_open(Some(format!("{table}.{}", needed.name)), &why);
                continue;
            }
            let gone = look::Gone {
                why: Why::Needed,
                at: Some(needed.at),
                other_spelling: None,
            };
            self.missing(What::ColumnLeftOut, table, (Some(needed.name), None), gone);
        }
    }

    /// The tables a query reaches through `table`.
    fn related(
        &mut self,
        database: Database<'_>,
        seen: &Seen<'a>,
        table: &Name,
        related: &'a [Related],
    ) {
        for one in related {
            let to = match self.look.reached(database, seen, table, &one.name) {
                Ok(to) => to,
                Err(why) => {
                    self.leave_open(Some(format!("{table}.{}", one.name)), &why);
                    continue;
                }
            };
            let is_key = to.name != one.name;
            let way = self
                .look
                .no_way(database, (table, &to), one.through.as_deref(), is_key);
            let is_there = |s: &Seen<'_>| matches!(s, Seen::Found { .. });
            let found = self.table(database, &to, Some(Used::Read));
            if let Some(why) = way.filter(|_| is_there(seen) && is_there(&found)) {
                self.leave_open(Some(format!("{table}.{}", one.name)), &why);
            }
            self.columns(
                database,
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

    /// The columns of the rows that a function gives back.
    fn rows_of_a_function(&mut self, database: Database<'_>, function: &Name, rows: &'a OfRows) {
        // What is unclear about the function itself is said already.
        let Ok(overloads) = self.look.functions(database, function) else {
            return;
        };
        match self.look.given_by(database, &overloads) {
            Some((of, seen)) => {
                let nothing = Fields {
                    names: Vec::new(),
                    all: true,
                };
                self.columns(database, &seen, &of, [&rows.reads, &nothing]);
                self.related(database, &seen, &of, &rows.related);
            }
            None => self.leave_open(Some(function.to_string()), reasons::OF_A_FUNCTION),
        }
    }

    fn function(&mut self, database: Database<'_>, function: &Name, given: &Fields) {
        let overloads = match self.look.functions(database, function) {
            Ok(found) => found,
            Err(Found::Hidden(why)) => return self.leave_open(Some(function.to_string()), &why),
            Err(Found::Gone(gone)) => {
                return self.missing(What::Function, function, (None, None), gone)
            }
            Err(Found::There) => return,
        };
        if let Some(why) = self.look.may_be_gone(database, function, None) {
            self.leave_open(Some(function.to_string()), &why);
        }
        if !self.is_said && !given.all {
            self.leave_open(None, reasons::NOT_ALL_NAMES);
        }
        let names: BTreeSet<&str> = given.names.iter().map(String::as_str).collect();
        let misfits = overloads.iter().map(|one| {
            let (mut wrong, mut left_out) = misfit(&one.function.arguments, &names, given.all);
            // One that is given in another spelling is a wrong argument, and that is said once.
            let spelled = |name: &str| look::in_another_spelling(name, names.iter().copied());
            left_out.retain(|name| spelled(name).is_none());
            if !given.all || !self.sometimes.is_empty() {
                // The names may belong to calls of more than one overload.
                let has = |name: &str| {
                    let mut all = overloads.iter().flat_map(|o| &o.function.arguments);
                    all.any(|a| a.name.as_deref() == Some(name))
                };
                wrong.retain(|name| !has(name));
            }
            (wrong, left_out, one)
        });
        // The overload that the call is closest to.
        let closest = misfits.min_by_key(|(wrong, left_out, _)| wrong.len() + left_out.len());
        let Some((wrong, left_out, closest)) = closest else {
            return;
        };
        // It has to be given, and only a condition gives it.
        let needed = closest.function.arguments.iter().filter(|a| !a.optional);
        let mut needed = needed.filter_map(|a| a.name.as_ref());
        if let Some(name) = needed.find(|name| self.sometimes.contains(name)) {
            let name = Some(format!("{function}.{name}"));
            self.leave_open(name, reasons::GIVEN_UNDER_A_CONDITION);
        }
        if wrong.is_empty() && left_out.is_empty()
            || overloads.iter().any(|one| one.function.takes_any)
        {
            return;
        }
        let fits = |f: &Function| {
            let (wrong, left_out) = misfit(&f.arguments, &names, given.all);
            f.takes_any || (wrong.is_empty() && left_out.is_empty())
        };
        if let Some(why) = self.look.other_function(database, function, fits) {
            return self.leave_open(Some(function.to_string()), &why);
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
                if let Some(why) = self.look.hides_a_function(database, function) {
                    self.leave_open(Some(function.to_string()), &why);
                    continue;
                }
                let arguments = closest.function.arguments.iter();
                let known = arguments.filter_map(|a| a.name.as_deref());
                let (why, other_spelling) = match what {
                    What::Argument => (Why::NeverMade, look::in_another_spelling(&name, known)),
                    _ => (Why::Needed, None),
                };
                let gone = look::Gone {
                    why,
                    at: Some(closest.at()),
                    other_spelling,
                };
                self.missing(what, function, (Some(&name), None), gone);
            }
        }
    }

    /// A name that no schema has: a difference, unless the live database is known to have it.
    fn missing(
        &mut self,
        what: What,
        of: &Name,
        (name, used): (Option<&str>, Option<Used>),
        gone: look::Gone<'_>,
    ) {
        let Some(place) = self.place else {
            return;
        };
        if self.sql == Some(SqlGoes::NotShown) {
            let name = name.map(|name| format!(".{name}")).unwrap_or_default();
            return self.leave_open(Some(format!("{of}{name}")), reasons::ANOTHER_ADDRESS);
        }
        let in_types = match gone.why {
            // The types say nothing of a rule.
            Why::OnlyInModel(_) => None,
            _ => self.look.in_types(self.repo, of, name),
        };
        if in_types == Some(true) && !matches!(what, What::ArgumentLeftOut | What::ColumnLeftOut) {
            // The types may be older than the file that takes the name away, or somebody put it back.
            if gone.why.is_proven() {
                let name = name.map(|name| format!(".{name}")).unwrap_or_default();
                return self.leave_open(Some(format!("{of}{name}")), reasons::TYPES_KEEP_IT);
            }
            self.whole = false;
            self.in_types_only.insert(InTypesOnly {
                repo: self.repo.to_string(),
                place: place.clone(),
                of: of.clone(),
                name: name.map(str::to_string),
            });
            return;
        }
        // What older types lack says nothing of a table that somebody made by hand since.
        let is_whole = matches!(what, What::Table | What::Function);
        let is_of_old_types = is_whole && !self.look.types_are_current(self.repo, &of.schema);
        let spelled = gone.other_spelling.as_deref();
        let databases = spelled.map(|name| self.look.holders(self.database, (what, of), name));
        let difference = Difference {
            does: self.does.to_vec(),
            used,
            databases: databases.unwrap_or_default(),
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
            not_in_types: in_types == Some(false) && !is_of_old_types,
            by_model: self.by_model,
            in_sql: self.sql.is_some(),
        };
        self.rests_on_measure |= rests_on_measure(&difference);
        // Only a query at the same place can give the same one, and it comes right after.
        let last = self.differences.iter().rev();
        let mut same_place =
            last.take_while(|d| d.place == difference.place && d.repo == difference.repo);
        if !same_place.any(|d| *d == difference) {
            self.differences.push(difference);
        }
    }
}

/// Whether the difference counts only while the files describe the database: a whole table or a
/// function that they never had. Somebody may have made it by hand, as other tables of the app. What
/// is wrong with a table that the files do make says so whatever else is missing. Types written from
/// the live database would list one that was made by hand.
fn rests_on_measure(one: &Difference) -> bool {
    !one.why.is_proven() && !one.not_in_types && matches!(one.what, What::Table | What::Function)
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
