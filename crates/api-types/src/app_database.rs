//! What an app asks its database for and what the database holds, as an inspection saves them
//! (#1776). The design is `docs/design/2026-12-23_compare-app-and-database.md`.
//!
//! # One form for every client
//!
//! A [`Query`] and a [`Schema`] say nothing of the client or the tool they were read from. Each
//! client and each schema source has a reader of its own that fills this form and says what it
//! could not read ([`NotRead`]). Every name in it is the name in the database: a name that a
//! client maps to another one is resolved by its reader. The comparison knows only this form.
//!
//! # Nothing is guessed
//!
//! What the code does not show is said: a [`Shown::NotShown`] with its reason, [`Fields::all`] set
//! to `false`, a [`Table::not_whole`], a [`NotRead`] with what it may hide.

mod comparison;
pub use comparison::{
    AlreadyReported, Comparison, DatabaseOf, Difference, InTypesOnly, NotCompared, NotConfirmed,
    Rule, SchemaPlace, SecondLook, SecondMeasure, TablesUsed, Used, What, Why,
};

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub use crate::app_server::{Fields, Place, Saved, Shown, FORMAT};

/// What an inspection saved about the queries and the schemas of its repositories.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct AppDatabase {
    /// What was read in each repository.
    #[serde(default)]
    pub repos: BTreeMap<String, Saved<RepoDatabase>>,
    /// What comparing them gave. `None` when they were not compared.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comparison: Option<Saved<Comparison>>,
}

/// What the readers found in one repository.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoDatabase {
    pub format: u32,
    pub queries: Vec<Query>,
    /// One for each database, and one for each folder of migrations that may be a database of its
    /// own.
    pub schemas: Vec<Schema>,
    /// Names from files that a tool wrote from the live database.
    #[serde(default)]
    pub in_types: Vec<LiveName>,
    /// Columns that the same files let a new row leave out: the live database fills them, or they
    /// may be empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub may_be_left_out: Vec<LiveName>,
    /// What models say about columns.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub claims: Vec<Claim>,
    /// Columns that queries ask for, that no file makes and that SQL in the files names: somebody
    /// made them outside of the files.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub named_in_sql: Vec<LiveName>,
    /// The code that may ask the database for something and was not read.
    #[serde(default)]
    pub queries_not_read: Vec<NotRead>,
    /// What asks a database for something in a way that no reader reads.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_covered: Vec<NotCovered>,
}

/// One way to ask a database that is not read, with how many places use it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct NotCovered {
    /// In words that go on with "are not compared": `queries in another language`.
    pub what: String,
    pub places: usize,
    pub first: Place,
}

impl Default for RepoDatabase {
    fn default() -> Self {
        RepoDatabase {
            format: FORMAT,
            queries: Vec::new(),
            schemas: Vec::new(),
            in_types: Vec::new(),
            may_be_left_out: Vec::new(),
            claims: Vec::new(),
            named_in_sql: Vec::new(),
            queries_not_read: Vec::new(),
            not_covered: Vec::new(),
        }
    }
}

impl RepoDatabase {
    /// Put what another reader found beside this.
    pub fn add(&mut self, other: RepoDatabase) {
        self.queries.extend(other.queries);
        self.schemas.extend(other.schemas);
        self.in_types.extend(other.in_types);
        self.may_be_left_out.extend(other.may_be_left_out);
        self.claims.extend(other.claims);
        self.named_in_sql.extend(other.named_in_sql);
        self.queries_not_read.extend(other.queries_not_read);
        for one in other.not_covered {
            self.add_not_covered(one);
        }
    }

    /// One more place that asks a database in a way that is not read.
    pub fn leave_out(&mut self, what: &str, first: &Place) {
        self.add_not_covered(NotCovered {
            what: what.to_string(),
            places: 1,
            first: first.clone(),
        });
    }

    fn add_not_covered(&mut self, one: NotCovered) {
        match self.not_covered.iter_mut().find(|n| n.what == one.what) {
            Some(known) => known.places += one.places,
            None => self.not_covered.push(one),
        }
    }
}

/// The name of a table, a view or a function, with the schema (namespace) it stands in.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Name {
    pub schema: String,
    pub name: String,
}

/// The schema a name stands in when nothing says another one.
pub const DEFAULT_SCHEMA: &str = "public";

impl Name {
    pub fn new(schema: impl Into<String>, name: impl Into<String>) -> Self {
        Name {
            schema: schema.into(),
            name: name.into(),
        }
    }

    /// A name in the [`DEFAULT_SCHEMA`].
    pub fn public(name: impl Into<String>) -> Self {
        Name::new(DEFAULT_SCHEMA, name)
    }
}

impl std::fmt::Display for Name {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.schema == DEFAULT_SCHEMA {
            f.write_str(&self.name)
        } else {
            write!(f, "{}.{}", self.schema, self.name)
        }
    }
}

/// One thing the app asks its database for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Query {
    /// Which database it goes to, as [`Schema::database`] names it. `None` when the code does not
    /// say: a name is then looked for in all of them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database: Option<String>,
    #[serde(flatten)]
    pub place: Place,
    /// More than one when a condition decides, none when the code does not show it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub does: Vec<Does>,
    pub asks: Asks,
    /// Names that a column of any of several tables may have.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub one_of: Vec<OneOf>,
    /// It asks for every column of a table and names none of them.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub all_columns: bool,
    /// Why it may ask for more names than `asks` holds, or for some of them of another table.
    /// Empty when the lists that say so ([`Fields::all`]) say it well enough.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub open: Vec<String>,
    /// The columns by which it tells that a new row is there already. The database needs a unique
    /// rule on exactly these.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conflict: Vec<String>,
    /// The other tables that the same place may ask instead, when a type or a map allows several
    /// and the code may look which one it is. With an address that may be the one of another
    /// database, the tables that it names.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub instead_of: Vec<Name>,
    /// Names it writes that only some forms of the row have, when the code does not show which form
    /// goes there, and names it asks for only under a condition of a function that serves other
    /// queries too.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sometimes: Vec<String>,
    /// Names it writes that not every form of the row has.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub in_some: Vec<InSome>,
    /// A name it selects that stands for the number of rows where no column has it, as `count`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<String>,
    /// An address of its client that may be the one of this database or of another one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub perhaps: Option<String>,
    /// Set when the code writes the query as SQL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sql: Option<SqlGoes>,
}

/// A name that some forms of a row have and others do not: `isNew ? { id, note } : { id }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InSome {
    pub name: String,
    /// A form that the code writes out goes to the database without it.
    pub is_shown: bool,
}

/// A name in a query that does not say of which of its tables it is a column.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OneOf {
    pub name: String,
    /// The closest one first.
    pub tables: Vec<Name>,
    /// It may also stand for something that the query itself makes and that was not read.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub may_be_another: bool,
}

/// Where SQL in the code goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SqlGoes {
    /// Through a package that asks the kind of database that migrations make.
    ToTheDatabase,
    /// The code does not show it, and every client of the repository is one for this database. A
    /// table that is missing may still be one of another store.
    ToTheOnlyOne,
    /// The code does not show it, or shows another address. What is missing may be somewhere else.
    NotShown,
    /// To a table that the code itself makes. The schema files need not have it.
    ToItsOwnTable,
    /// To a table that the same file looks for before it asks (`to_regclass('orders')`).
    ToATableItLooksFor,
    /// A piece of a statement, on rows that another piece gives their name (`with picked as (...)`).
    ToRowsOfAStatement,
}

/// What a query does with the rows of a table, or that it calls a function.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Does {
    Read,
    Insert,
    Update,
    /// It inserts a row, or updates the one that is there.
    Upsert,
    Delete,
    Call,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Asks {
    /// Rows of a table or a view.
    Table {
        table: Shown<Name>,
        /// The columns it selects, filters and sorts by.
        reads: Fields,
        writes: Fields,
        /// It makes new rows of `writes`, so they need every required column.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        adds_rows: bool,
        /// Some names of a new row stand only in its type, so the row may give more than `writes`.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        rows_may_hold_more: bool,
        /// The tables it reaches through this one.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        related: Vec<Related>,
    },
    Function {
        function: Shown<Name>,
        /// The names of the arguments it gives.
        arguments: Fields,
        /// What it asks of the rows that come back.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rows: Option<OfRows>,
    },
}

/// The columns that a query selects, filters and sorts by, and the tables it reaches from there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfRows {
    pub reads: Fields,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub related: Vec<Related>,
}

/// A table that a query reaches through another one. The name is what the query writes: a table, a
/// view, a foreign key or its column.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Related {
    pub name: String,
    /// What the query says of the way there: a foreign key, its column or the table between.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub through: Option<String>,
    pub reads: Fields,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub related: Vec<Related>,
}

/// One database at the end of its history.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Schema {
    /// The folder or file it was read from.
    pub database: String,
    pub tables: Vec<Table>,
    pub views: Vec<View>,
    /// One entry for each overload.
    pub functions: Vec<Function>,
    /// What an earlier file made and a later one took away or renamed.
    #[serde(default)]
    pub removed: Vec<Removed>,
    /// What is still listed and may be gone: a statement takes it away, and nothing shows whether
    /// that ran, or ran last.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub may_be_gone: Vec<Removed>,
    #[serde(default)]
    pub not_read: Vec<NotRead>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Table {
    pub name: Name,
    /// Where it is made, or first changed when nothing makes it.
    #[serde(flatten)]
    pub place: Place,
    /// Whether a file makes it. `false`: the files only change it, so it was made somewhere else.
    pub made: bool,
    pub columns: Vec<Column>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub foreign_keys: Vec<ForeignKey>,
    /// The keys that a statement takes away on its own, and nothing makes again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keys_removed: Vec<ForeignKey>,
    /// The columns of each rule that lets no two rows have the same values in all of them. A part
    /// that is no plain column has an empty name.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unique: Vec<Vec<String>>,
    /// Why it may have columns that are not listed. `None`: these are all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_whole: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Column {
    pub name: String,
    #[serde(flatten)]
    pub place: Place,
    /// It accepts no empty value.
    pub required: bool,
    /// It fills itself when a write leaves it out.
    pub default: bool,
    /// Why something in the database may fill it, when that was not read in full.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub may_be_filled: Option<String>,
    /// It accepts an empty value by the files that surely run, and by another one it may not.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub may_be_required: bool,
    /// Alone, not together with others.
    pub unique: bool,
    /// A statement takes away each rule that makes it unique, and nothing shows whether it ran.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unique_may_be_gone: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForeignKey {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub columns: Vec<String>,
    pub to: Name,
    /// A statement takes it away, and nothing shows whether it ran.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub may_be_gone: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct View {
    pub name: Name,
    #[serde(flatten)]
    pub place: Place,
    /// Its columns, as the table that a query takes it for. `None`: not all of them were read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rows: Option<Table>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Function {
    pub name: Name,
    #[serde(flatten)]
    pub place: Place,
    /// The arguments a caller gives.
    pub arguments: Vec<Argument>,
    /// It gets everything the caller sends as one value, so it fits any call.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub takes_any: bool,
    /// The type of its only argument. One that takes a row of a table is a column of it for a query.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub only_type: Option<String>,
    /// The rows that it gives back. `None` when it gives none, or the files do not show them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gives: Option<Gives>,
}

/// The rows that a function gives back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Gives {
    /// `returns setof orders`: rows of this table, or a value when the name is no table.
    Table(Name),
    /// `returns table (id uuid, total numeric)`, as a table with the name of the function.
    Rows(Box<Table>),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Argument {
    /// `None` for one that has only a type.
    pub name: Option<String>,
    /// A call may leave it out.
    pub optional: bool,
}

/// Something that was there and is not any more.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Removed {
    /// The table, the view or the function, or the one the column was in.
    pub of: Name,
    /// The column, when only that went.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub renamed_to: Option<String>,
    /// Nothing took it away: only a second statement that makes the table names it, and that one
    /// does nothing where the first ran.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub made_again: bool,
    #[serde(flatten)]
    pub place: Place,
}

/// A name in a file that a tool wrote from the live database.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct LiveName {
    /// A table, a view or a function.
    pub of: Name,
    /// A column of it, or an argument.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<String>,
}

/// What a model says about a column.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Claim {
    pub table: Name,
    pub column: String,
    pub says: Claimed,
    /// The folder of the model: the models of one folder describe one database.
    #[serde(default)]
    pub model: String,
    #[serde(flatten)]
    pub place: Place,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Claimed {
    Exists,
    Required,
    Unique,
    /// It leads to a row of this table.
    ForeignKey(Name),
}

/// Something a reader could not read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotRead {
    #[serde(flatten)]
    pub place: Place,
    pub reason: String,
    pub hides: Hides,
    /// How many other places have the same one cause.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub more: usize,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

/// What may exist although no list has it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Hides {
    /// Something, but nothing that the comparison asks for.
    Nothing,
    /// Any table, column or function with one of these names.
    Names(Vec<String>),
    /// These tables with these columns each, as models name them.
    Models(std::collections::BTreeMap<String, Vec<String>>),
    /// Tables with one of these names, and no column of another table.
    Tables(Vec<String>),
    /// Functions with one of these names.
    Functions(Vec<String>),
    /// Any function, and no table.
    AllFunctions,
    /// A rule on a column with one of these names, of any column when there is none.
    Rules(Vec<String>),
    /// Any table, view or function, and no column of a table that is listed.
    TablesAndFunctions,
    /// The same, in this schema alone.
    InSchema(String),
    Everything,
}

#[cfg(test)]
mod tests;
