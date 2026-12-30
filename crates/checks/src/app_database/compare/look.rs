//! Looking a name up in the schemas of all repositories.

mod holders;
mod new_rows;
mod platform;
mod ways;

use std::collections::{BTreeMap, BTreeSet};

use camerata_api_types::app_database::{
    Function, Gives, Hides, LiveName, Name, Place, Removed, RepoDatabase, Schema, Table, Why,
    DEFAULT_SCHEMA,
};

use super::reasons;

/// The database a query goes to: the repository and [`Schema::database`]. `None` when nothing says
/// it, and a name is then looked for in all of them.
pub(super) type Database<'q> = Option<(&'q str, &'q str)>;

/// A schema with the repository it was read in.
type Of<'a> = (&'a str, &'a Schema);

pub(super) struct Look<'a> {
    schemas: Vec<Of<'a>>,
    /// The names in the generated types of each repository that has such types.
    types: BTreeMap<&'a str, BTreeSet<&'a LiveName>>,
    may_be_left_out: BTreeSet<&'a LiveName>,
    /// The columns of each table of the models that stand beside migrations.
    models: BTreeMap<&'a Name, BTreeSet<&'a str>>,
}

/// Where a name stood, and why it is not there.
#[derive(Debug, Clone)]
pub(super) struct Gone<'a> {
    pub(super) why: Why,
    pub(super) at: Option<(&'a str, &'a Place)>,
    pub(super) other_spelling: Option<String>,
}

impl Gone<'_> {
    pub(super) fn never() -> Self {
        Gone {
            why: Why::NeverMade,
            at: None,
            other_spelling: None,
        }
    }
}

/// What the schemas say of a table.
pub(super) enum Seen<'a> {
    /// The tables with this name, none when it is a view. `Some` reason: more columns may exist.
    Found {
        tables: Vec<(&'a str, &'a Table)>,
        open: Option<String>,
    },
    /// The files change it and none makes it.
    NotMade,
    Hidden(String),
    Gone(Gone<'a>),
    /// No file has ever made it. A table with the same letters may be there.
    Never(Option<String>),
}

pub(super) enum Found<'a> {
    There,
    Hidden(String),
    Gone(Gone<'a>),
}

/// One overload of a function.
pub(super) struct Overload<'a> {
    repo: &'a str,
    pub(super) function: &'a Function,
}

impl<'a> Overload<'a> {
    pub(super) fn at(&self) -> (&'a str, &'a Place) {
        (self.repo, &self.function.place)
    }
}

/// What a name is looked up as.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Table,
    Column,
    Function,
}

impl<'a> Look<'a> {
    pub(super) fn new(repos: &'a BTreeMap<String, RepoDatabase>) -> Self {
        let of = |(repo, found): (&'a String, &'a RepoDatabase)| {
            found.schemas.iter().map(move |s| (repo.as_str(), s))
        };
        let types = repos
            .iter()
            .filter(|(_, found)| !found.in_types.is_empty())
            .map(|(repo, found)| (repo.as_str(), found.in_types.iter().collect()));
        let mut models: BTreeMap<&Name, BTreeSet<&str>> = BTreeMap::new();
        for claim in repos.values().flat_map(|found| &found.claims) {
            let columns = models.entry(&claim.table).or_default();
            columns.insert(&claim.column);
        }
        Look {
            models,
            schemas: repos.iter().flat_map(of).collect(),
            types: types.collect(),
            may_be_left_out: repos.values().flat_map(|r| &r.may_be_left_out).collect(),
        }
    }

    fn of<'l>(&'l self, database: Database<'l>) -> impl Iterator<Item = Of<'a>> + 'l {
        let is_it =
            move |s: &&Of<'a>| database.is_none_or(|(repo, d)| s.0 == repo && s.1.database == d);
        self.schemas.iter().filter(is_it).copied()
    }

    pub(super) fn schemas(&self) -> impl Iterator<Item = Of<'a>> + '_ {
        self.schemas.iter().copied()
    }

    /// Why a rule on a column may be there although no list has it: something that names both was
    /// not read.
    pub(super) fn may_change(
        &self,
        database: Database<'_>,
        table: &Name,
        column: &str,
    ) -> Option<String> {
        let mut parts = self.of(database).flat_map(|(_, schema)| &schema.not_read);
        let part = parts.find(|part| match &part.hides {
            Hides::Everything => true,
            Hides::Names(names) => {
                names.contains(&table.name) && names.iter().any(|name| name == column)
            }
            Hides::Models(tables) => tables
                .get(&table.name)
                .is_some_and(|columns| columns.iter().any(|name| name == column)),
            Hides::Rules(names) => names.is_empty() || names.iter().any(|name| name == column),
            Hides::Nothing
            | Hides::Tables(_)
            | Hides::Functions(_)
            | Hides::AllFunctions
            | Hides::TablesAndFunctions
            | Hides::InSchema(_) => false,
        })?;
        let (at, why) = (&part.place, &part.reason);
        Some(format!(
            "the rule may be there: {why} ({} line {})",
            at.path, at.line
        ))
    }

    /// The database of a query, when its files are there.
    pub(super) fn database_of<'q>(&self, repo: &'q str, database: Option<&'q str>) -> Database<'q> {
        let database = database.map(|d| (repo, d));
        database.filter(|_| {
            let mut own = self.of(database);
            own.any(|(_, schema)| makes_something(schema))
        })
    }

    /// Why a name that the database of the query lacks is no difference: another one has it, and
    /// the query may go there after all.
    fn has_another(&self, database: Database<'_>, has: impl Fn(&Schema) -> bool) -> Option<String> {
        let (repo, own) = database?;
        let is_other = |of: &&Of<'a>| (of.0, of.1.database.as_str()) != (repo, own);
        let mut others = self.schemas.iter().filter(is_other);
        let (_, there) = others.find(|(_, schema)| has(schema))?;
        Some(format!(
            "the project of its client is the one in {own}, which lacks it, and {} has it",
            there.database
        ))
    }

    /// Why a name of this kind may exist although no list has it.
    fn hidden(
        &self,
        database: Database<'_>,
        (schema, name): (&str, &str),
        (kind, table): (Kind, Option<&str>),
    ) -> Option<String> {
        self.of(database)
            .flat_map(|(_, all)| &all.not_read)
            .find(|part| match &part.hides {
                Hides::Nothing | Hides::Rules(_) => false,
                Hides::Everything => true,
                Hides::TablesAndFunctions => kind != Kind::Column,
                Hides::AllFunctions => kind == Kind::Function,
                Hides::InSchema(only) => kind != Kind::Column && only == schema,
                Hides::Models(tables) => match (kind, table) {
                    (Kind::Table, _) => tables.keys().any(|one| may_be_the_same(name, one)),
                    (Kind::Column, Some(table)) => {
                        let mut same = tables.iter().filter(|(one, _)| *one == table);
                        same.any(|(_, all)| all.iter().any(|one| may_be_the_same(name, one)))
                    }
                    _ => false,
                },
                Hides::Tables(names) => kind == Kind::Table && names.iter().any(|one| one == name),
                Hides::Functions(names) => {
                    kind == Kind::Function && names.iter().any(|n| n == name)
                }
                // What is not read may well write a column `due_on` as `dueOn`.
                Hides::Names(names) => {
                    in_another_spelling(name, names.iter().map(String::as_str)).is_some()
                }
            })
            .map(|part| {
                let (at, why) = (&part.place, &part.reason);
                format!("it may exist: {why} ({} line {})", at.path, at.line)
            })
    }

    /// Why a name that is there may be gone: the files of one database take it away, and those of
    /// another one have it. Nothing says which one the query asks.
    fn only_elsewhere<'t>(
        &self,
        database: Database<'_>,
        (of, column): (&Name, Option<&str>),
        mut there: impl Iterator<Item = &'t Table>,
    ) -> Option<String> {
        if database.is_some() || self.schemas.len() < 2 {
            return None;
        }
        let gone = self.schemas.iter().find(|(_, schema)| {
            let mut removed = schema.removed.iter();
            removed.any(|r| r.of == *of && r.column.as_deref() == column)
        })?;
        let other = there.next()?;
        let folder = |path: &str| path.rsplit_once('/').map_or(".", |p| p.0).to_string();
        Some(format!(
            "the files in {} take it away, those in {} have it, and nothing says which database \
             the query asks",
            gone.1.database,
            folder(&other.place.path)
        ))
    }

    fn removed(&self, database: Database<'_>, of: &Name, column: Option<&str>) -> Option<Gone<'a>> {
        let is_it = |r: &&Removed| r.of == *of && r.column.as_deref() == column;
        let mut found = self
            .of(database)
            .flat_map(|(repo, schema)| schema.removed.iter().map(move |r| (repo, r)));
        let (repo, removed) = found.find(|(_, r)| is_it(r))?;
        Some(Gone {
            why: match &removed.renamed_to {
                Some(to) => Why::RenamedTo(to.clone()),
                None => Why::Removed,
            },
            at: Some((repo, &removed.place)),
            other_spelling: None,
        })
    }

    pub(super) fn is_removed(&self, database: Database<'_>, of: &Name, column: &str) -> bool {
        self.removed(database, of, Some(column)).is_some()
    }

    /// The name that a column of the table has now.
    pub(super) fn renamed_to(
        &self,
        database: Database<'_>,
        of: &Name,
        column: &str,
    ) -> Option<String> {
        match self.removed(database, of, Some(column))?.why {
            Why::RenamedTo(to) => Some(to),
            _ => None,
        }
    }

    /// Whether any file makes something in this schema of the database.
    fn has_schema(&self, schema: &str) -> bool {
        schema == DEFAULT_SCHEMA
            || self.schemas.iter().any(|(_, s)| {
                let tables = s.tables.iter().filter(|t| t.made);
                let tables = tables.map(|t| (&t.name, &t.place));
                let functions = s.functions.iter().map(|f| (&f.name, &f.place));
                let views = s.views.iter().map(|v| (&v.name, &v.place));
                let mut all = tables.chain(functions).chain(views);
                all.any(|(n, at)| n.schema == schema && platform::shows_the_schema(n, at))
            })
    }

    /// Why nothing can be said of a name that no list has.
    fn not_known(&self, database: Database<'_>, name: &Name, kind: Kind) -> Option<String> {
        if !self.has_schema(&name.schema) {
            let schema = &name.schema;
            return Some(format!("{} {schema}", reasons::NOTHING_IN_SCHEMA));
        }
        self.hidden(database, (&name.schema, &name.name), (kind, None))
    }

    /// Whether a model has the table and not the column.
    pub(super) fn no_model_has(&self, table: &Name, column: &str) -> bool {
        let columns = self.models.get(table);
        columns.is_some_and(|all| !all.contains(column) && !SYSTEM.contains(&column))
    }

    pub(super) fn table(&self, database: Database<'_>, name: &Name) -> Seen<'a> {
        let mut tables = Vec::new();
        let mut views = Vec::new();
        for (repo, schema) in self.of(database) {
            tables.extend(
                schema
                    .tables
                    .iter()
                    .filter(|t| t.name == *name)
                    .map(|t| (repo, t)),
            );
            let own = schema.views.iter().filter(|v| v.name == *name);
            views.extend(own.map(|v| v.rows.as_ref().map(|rows| (repo, rows))));
        }
        if views.is_empty() && platform::makes(name, &tables) {
            return Seen::Found {
                tables,
                open: Some(reasons::OF_THE_PLATFORM.to_string()),
            };
        }
        let is_made = tables.iter().any(|(_, t)| t.made);
        if !views.is_empty() {
            // Of two databases, one may have the view and the other one a table.
            let rows: Option<Vec<_>> = views.into_iter().collect();
            let open = rows.is_none().then(|| reasons::OF_A_VIEW.to_string());
            tables.retain(|(_, t)| t.made);
            tables.extend(rows.unwrap_or_default());
            return Seen::Found { tables, open };
        }
        if is_made {
            let open = tables.iter().find_map(|(_, t)| t.not_whole.as_ref());
            let open = open.map(|why| format!("not all columns of {name} are read: {why}"));
            let made = tables.iter().map(|(_, t)| *t).filter(|t| t.made);
            if let Some(why) = self.only_elsewhere(database, (name, None), made) {
                return Seen::Hidden(why);
            }
            return Seen::Found { tables, open };
        }
        if let Some(why) = self.not_known(database, name, Kind::Table) {
            return Seen::Hidden(why);
        }
        if !tables.is_empty() {
            return Seen::NotMade;
        }
        let has = |s: &Schema| {
            let mut tables = s.tables.iter().filter(|t| t.made);
            tables.any(|t| t.name == *name) || s.views.iter().any(|v| v.name == *name)
        };
        if let Some(why) = self.has_another(database, has) {
            return Seen::Hidden(why);
        }
        if let Some(gone) = self.removed(database, name, None) {
            return Seen::Gone(gone);
        }
        let elsewhere = self.schemas.iter().flat_map(|(_, s)| {
            let tables = s.tables.iter().map(|t| &t.name);
            tables.chain(s.views.iter().map(|v| &v.name))
        });
        let mut elsewhere = elsewhere.filter(|n| n.name == name.name);
        match elsewhere.next() {
            Some(other) => Seen::Hidden(format!("it stands in another schema: {other}")),
            None => Seen::Never(self.table_like(&name.name)),
        }
    }

    /// The table whose rows a function gives back, or one with the columns that it writes down
    /// itself. `None` when the files do not show it, or its overloads give different ones.
    pub(super) fn given_by(
        &self,
        database: Database<'_>,
        overloads: &[Overload<'a>],
    ) -> Option<(Name, Seen<'a>)> {
        let gives = overloads
            .iter()
            .map(|one| Some((one.repo, one.function.gives.as_ref()?)));
        let gives: Vec<(&'a str, &'a Gives)> = gives.collect::<Option<_>>()?;
        match gives.first()?.1 {
            Gives::Table(of) => {
                let is_same = |other: &Gives| matches!(other, Gives::Table(o) if o == of);
                let seen = self.table(database, of);
                let is_one = gives.iter().all(|(_, other)| is_same(other));
                (is_one && matches!(seen, Seen::Found { .. })).then(|| (of.clone(), seen))
            }
            Gives::Rows(first) => {
                let tables = gives.iter().map(|(repo, other)| match other {
                    Gives::Rows(table) => Some((*repo, &**table)),
                    Gives::Table(_) => None,
                });
                let tables = tables.collect::<Option<Vec<_>>>()?;
                let open = None;
                Some((first.name.clone(), Seen::Found { tables, open }))
            }
        }
    }

    fn table_like(&self, name: &str) -> Option<String> {
        let tables = self.schemas.iter().flat_map(|(_, s)| &s.tables);
        in_another_spelling(name, tables.map(|t| t.name.name.as_str()))
    }

    pub(super) fn column(
        &self,
        database: Database<'_>,
        seen: &Seen<'a>,
        table: &Name,
        name: &str,
    ) -> Found<'a> {
        let Seen::Found { tables, open } = seen else {
            return Found::There;
        };
        let has = |(_, t): &(&str, &Table)| t.columns.iter().any(|c| c.name == name);
        if tables.iter().any(has) || SYSTEM.contains(&name) {
            let there = tables.iter().filter(|one| has(one));
            return match self.only_elsewhere(database, (table, Some(name)), there.map(|t| t.1)) {
                Some(why) => Found::Hidden(why),
                None => Found::There,
            };
        }
        if open.is_some() && platform::has(table, name) {
            return Found::There;
        }
        // A function that takes a row of the table is a column of it for a query.
        let as_column = Name::new(&*table.schema, name);
        if self.takes_a_row(&as_column, table) {
            return Found::There;
        }
        if self.is_function(&as_column) {
            return Found::Hidden(format!("a function is called {name}, and it may give it"));
        }
        if let Some(why) = open {
            return Found::Hidden(why.clone());
        }
        if let Some(why) = self.hidden(
            database,
            (&table.schema, name),
            (Kind::Column, Some(&table.name)),
        ) {
            return Found::Hidden(why);
        }
        let other = |s: &Schema| {
            let mut same = s.tables.iter().filter(|t| t.name == *table);
            same.any(|t| t.columns.iter().any(|c| c.name == name))
        };
        if let Some(why) = self.has_another(database, other) {
            return Found::Hidden(why);
        }
        let known = tables.iter().flat_map(|(_, t)| &t.columns);
        let other_spelling = in_another_spelling(name, known.map(|c| c.name.as_str()));
        let gone = self.removed(database, table, Some(name)).unwrap_or(Gone {
            at: tables.first().map(|(repo, t)| (*repo, &t.place)),
            ..Gone::never()
        });
        Found::Gone(Gone {
            other_spelling,
            ..gone
        })
    }

    /// The table that a query reaches from `table` by this name: its own, or the one of a key or
    /// of a key's column. `Err`: why nobody knows.
    pub(super) fn reached(
        &self,
        database: Database<'_>,
        seen: &Seen<'a>,
        table: &Name,
        name: &str,
    ) -> Result<Name, String> {
        let itself = Name::new(&*table.schema, name);
        let own = self.table(database, &itself);
        let tables = match seen {
            Seen::Found { tables, .. } => tables.as_slice(),
            _ => &[],
        };
        let keys = tables.iter().flat_map(|(_, t)| &t.foreign_keys);
        let is_it =
            |c: &[String], n: Option<&str>| n == Some(name) || matches!(c, [only] if only == name);
        let mut to: BTreeSet<&Name> = keys
            .filter(|k| is_it(&k.columns, k.name.as_deref()))
            .map(|k| &k.to)
            .collect();
        if !to.is_empty() && matches!(own, Seen::Found { .. }) {
            to.insert(&itself);
        }
        match to.pop_first() {
            Some(only) if to.is_empty() => return Ok(only.clone()),
            Some(_) => return Err(reasons::TWO_WAYS.to_string()),
            None => {}
        }
        // A column with this name has a key that no file makes.
        let has_column = |(_, t): &(&str, &Table)| t.columns.iter().any(|c| c.name == name);
        let is_view = |(_, t): &(&str, &Table)| self.is_view(&t.name);
        let may_be_a_key = tables.is_empty() || tables.iter().any(|t| is_view(t) || has_column(t));
        match own {
            Seen::Found { .. } | Seen::NotMade => Ok(itself),
            _ if self.is_function(&itself) => {
                Err("a function gives it, and what that gives back is not read".to_string())
            }
            Seen::Gone(_) if !may_be_a_key => Ok(itself),
            Seen::Hidden(why) => Err(why),
            // Neither a table nor any key has the name, so the query asks for a table that is not
            // there.
            Seen::Never(_) if !may_be_a_key && !self.may_be_a_way(database, table, name) => {
                Ok(itself)
            }
            Seen::Gone(_) | Seen::Never(_) => Err(reasons::NO_KEY.to_string()),
        }
    }

    /// Whether some key has this name, or one may have it that was not read.
    fn may_be_a_way(&self, database: Database<'_>, table: &Name, name: &str) -> bool {
        let mut keys = self
            .of(database)
            .flat_map(|(_, schema)| &schema.tables)
            .flat_map(|t| t.foreign_keys.iter().chain(&t.keys_removed));
        name.ends_with("_fkey")
            || keys.any(|key| key.name.as_deref() == Some(name))
            || self.may_change(database, table, name).is_some()
    }

    /// Why a name that is listed may be gone, when every schema that lists it says so.
    pub(super) fn may_be_gone(
        &self,
        database: Database<'_>,
        of: &Name,
        column: Option<&str>,
    ) -> Option<String> {
        if self.schemas.iter().all(|(_, s)| s.may_be_gone.is_empty()) {
            return None;
        }
        let mut found = None;
        for (_, schema) in self.of(database) {
            let mut tables = schema.tables.iter().filter(|t| t.made && t.name == *of);
            let has = match column {
                Some(column) => tables.any(|t| t.columns.iter().any(|c| c.name == column)),
                None => {
                    tables.next().is_some()
                        || schema.views.iter().any(|v| v.name == *of)
                        || schema.functions.iter().any(|f| f.name == *of)
                }
            };
            if has {
                let mut all = schema.may_be_gone.iter();
                let one = all.find(|r| r.of == *of && r.column.as_deref() == column)?;
                found.get_or_insert(one);
            }
        }
        let found = found?;
        let Place { path, line, .. } = &found.place;
        if found.made_again {
            return Some(format!(
                "it may not be there: only a statement that makes the table once more names it \
                 ({path})"
            ));
        }
        Some(format!(
            "it may be gone: a statement takes it away, and nothing shows whether that ran last \
             ({path} line {line})"
        ))
    }

    pub(super) fn is_view(&self, name: &Name) -> bool {
        let mut all = self.schemas.iter().flat_map(|(_, s)| &s.views);
        all.any(|v| v.name == *name)
    }

    /// Whether a function of this name takes a row of the table and nothing else.
    fn takes_a_row(&self, name: &Name, table: &Name) -> bool {
        let mut all = self.schemas.iter().flat_map(|(_, s)| &s.functions);
        let is_row = |typed: &str| match typed.replace('"', "").split_once('.') {
            Some((schema, name)) => schema == table.schema && name == table.name,
            None => typed.trim_matches('"') == table.name,
        };
        all.any(|f| f.name == *name && f.only_type.as_deref().is_some_and(is_row))
    }

    pub(super) fn is_function(&self, name: &Name) -> bool {
        let mut all = self.schemas.iter().flat_map(|(_, s)| &s.functions);
        all.any(|f| f.name == *name)
    }

    /// Every overload of a function, or why there is none.
    pub(super) fn functions(
        &self,
        database: Database<'_>,
        name: &Name,
    ) -> Result<Vec<Overload<'a>>, Found<'a>> {
        let found: Vec<Overload<'a>> = self
            .of(database)
            .flat_map(|(repo, s)| s.functions.iter().map(move |function| (repo, function)))
            .filter(|(_, f)| f.name == *name)
            .map(|(repo, function)| Overload { repo, function })
            .collect();
        if !found.is_empty() {
            return Ok(found);
        }
        if let Some(why) = self.not_known(database, name, Kind::Function) {
            return Err(Found::Hidden(why));
        }
        if let Some(why) = self.other_function(database, name, |_| true) {
            return Err(Found::Hidden(why));
        }
        let all = self.schemas.iter().flat_map(|(_, s)| &s.functions);
        if let Some(other) = all.clone().find(|f| f.name.name == name.name) {
            let why = format!("it stands in another schema: {}", other.name);
            return Err(Found::Hidden(why));
        }
        let spelled = in_another_spelling(&name.name, all.map(|f| f.name.name.as_str()));
        let gone = self.removed(database, name, None);
        Err(Found::Gone(Gone {
            other_spelling: spelled,
            ..gone.unwrap_or(Gone::never())
        }))
    }

    /// Why a call that its own database can't answer is no difference: another one has a function
    /// of the name that `fits`.
    pub(super) fn other_function(
        &self,
        database: Database<'_>,
        name: &Name,
        fits: impl Fn(&Function) -> bool,
    ) -> Option<String> {
        self.has_another(database, |s| {
            s.functions.iter().any(|f| f.name == *name && fits(f))
        })
    }

    /// Why there may be another overload of a function that is listed.
    pub(super) fn hides_a_function(&self, database: Database<'_>, name: &Name) -> Option<String> {
        self.hidden(database, (&name.schema, &name.name), (Kind::Function, None))
    }

    /// Whether the types that a tool wrote from the live database have the name. `None` when the
    /// repository of the query has no such types.
    pub(super) fn in_types(&self, repo: &str, of: &Name, part: Option<&str>) -> Option<bool> {
        let types = self.types.get(repo)?;
        let name = LiveName {
            of: of.clone(),
            part: part.map(str::to_string),
        };
        Some(types.contains(&name))
    }

    /// Whether the types were written after the last table that the files make in the schema: they
    /// have every one of them.
    pub(super) fn types_are_current(&self, repo: &str, schema: &str) -> bool {
        let own = self.schemas.iter().filter(|(of, _)| *of == repo);
        let tables = own.flat_map(|(_, s)| &s.tables);
        let mut made = tables.filter(|t| t.made && t.name.schema == schema);
        let is_there = |t: &Table| self.in_types(repo, &t.name, None) == Some(true);
        made.clone().next().is_some() && made.all(is_there)
    }
}

/// Whether the schema holds anything that a query may ask for.
pub(super) fn makes_something(schema: &Schema) -> bool {
    !(schema.tables.is_empty() && schema.views.is_empty() && schema.functions.is_empty())
}

/// Columns that PostgreSQL gives every table.
const SYSTEM: &[&str] = &["ctid", "tableoid", "xmax", "xmin"];

/// The name among `known` that has the same letters and digits as `name`.
/// Whether a model may mean the name: `dueOn` for `due_on`, and never `UserNote` for `usernote`,
/// which are two names in the database.
fn may_be_the_same(name: &str, of_the_model: &str) -> bool {
    let is_by_letters = name.eq_ignore_ascii_case(of_the_model);
    name == of_the_model || (!is_by_letters && in_another_spelling(name, [of_the_model]).is_some())
}

pub(super) fn in_another_spelling<'n>(
    name: &str,
    known: impl IntoIterator<Item = &'n str>,
) -> Option<String> {
    let bare = |n: &str| -> String {
        let signs = n.chars().filter(|c| c.is_alphanumeric());
        signs.flat_map(char::to_lowercase).collect()
    };
    let wanted = bare(name);
    let mut known = known.into_iter();
    known.find(|k| bare(k) == wanted).map(str::to_string)
}
