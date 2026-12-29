//! What comparing the queries with the schema gave. It is for the operator until a reviewer has
//! looked at every difference.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{Does, Name, NotCovered, Place};
use crate::app_server::ReportRow;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Comparison {
    pub format: u32,
    /// How many queries the readers found.
    pub queries: usize,
    /// How many of them were compared in every name they show.
    pub compared: usize,
    /// How many ask for every column of a table. Such a query names no column, so only its table
    /// and the names it does write are compared.
    #[serde(default)]
    pub all_columns: usize,
    /// How many tables of models were compared with the files that make the database.
    #[serde(default)]
    pub models: usize,
    /// The names that the app uses and no schema has.
    pub differences: Vec<Difference>,
    pub not_compared: Vec<NotCompared>,
    /// What asks a database and was not read at all, for each repository that has something.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub not_covered: BTreeMap<String, Vec<NotCovered>>,
    /// Names that stand in the types a tool wrote from the live database and in no schema file.
    #[serde(default)]
    pub in_types_only: Vec<InTypesOnly>,
    pub tables: TablesUsed,
    /// Whether the files describe the database. When they don't, a name that they never had is no
    /// difference and stands in `not_compared`. One that they take away or rename still is.
    pub described: bool,
    pub second_measure: SecondMeasure,
    /// What a reviewer found out about the differences. `None` when nobody looked at them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub second_look: Option<SecondLook>,
}

/// What came of the differences when a reviewer read the code at both places again. `differences`
/// then holds the confirmed ones, and `not_confirmed` the ones that stay open.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SecondLook {
    /// The differences that the comparison showed.
    pub asked: usize,
    /// How many stay open. A report from before `not_confirmed` has only this number.
    pub left_open: usize,
    /// The ones that stay open, with all that the comparison found out. Both sides were compared,
    /// so they are never among what could not be.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_confirmed: Vec<NotConfirmed>,
    /// The ones that the files prove and that the reviewer reads the other way, with its words. They
    /// stay in `differences`, and their rows are held for a person.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub disagreed: Vec<NotConfirmed>,
    /// The confirmed ones whose row stands on the same line for the same problem.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub already_reported: Vec<AlreadyReported>,
}

/// A difference that the comparison shows and no reviewer confirmed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotConfirmed {
    pub difference: Difference,
    /// Why nobody confirmed it.
    pub why: String,
}

/// A confirmed difference and the row of the report that stands for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlreadyReported {
    pub difference: Difference,
    pub row: ReportRow,
}

/// The tables and views the app uses, each counted once.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TablesUsed {
    pub used: usize,
    /// The ones that no file makes.
    pub made_by_none: Vec<Name>,
}

/// What another measure for "the files describe the database" would give: it also asks how large a
/// part of the used tables no file makes. Counted for the operator, so that the measure can be
/// chosen with numbers. It decides nothing.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SecondMeasure {
    pub described: bool,
    /// The differences it would give.
    pub differences: Vec<Difference>,
}

/// One name that the app asks for and that no schema has.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Difference {
    pub repo: String,
    #[serde(flatten)]
    pub place: Place,
    pub what: What,
    /// The table or the function.
    pub of: Name,
    /// The column or the argument.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub why: Why,
    /// Where the schema makes the table or the function, or takes the name away. `None` when no
    /// file has it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema: Option<SchemaPlace>,
    /// The same name in another spelling that the schema does have.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub other_spelling: Option<String>,
    /// The repository holds types that a tool wrote from the live database, and they don't have the
    /// name either.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub not_in_types: bool,
    /// What the query does ([`super::Query::does`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub does: Vec<Does>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub used: Option<Used>,
    /// For a name that the schema has in another spelling: the database that the query goes to. When
    /// the code does not show it, each one that has the name so.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub databases: Vec<DatabaseOf>,
    /// A model of the app says it at `place`, and no query was read there.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub by_model: bool,
    /// The query is written as SQL, so its client throws the error of the database.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub in_sql: bool,
}

/// How a query uses a column. An insert may write one name and ask for another one back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Used {
    Read,
    Written,
    Both,
}

/// A database by its repository and [`super::Schema::database`].
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct DatabaseOf {
    pub repo: String,
    pub database: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
    Table,
    Column,
    Function,
    /// An argument the function doesn't have.
    Argument,
    /// An argument the call leaves out and that has no default.
    ArgumentLeftOut,
    /// A column that a new row leaves out, that accepts no empty value and doesn't fill itself.
    ColumnLeftOut,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    /// No file makes it.
    NeverMade,
    Removed,
    RenamedTo(String),
    /// The function or the new row can't do without it.
    Needed,
    /// A model claims the rule for a column that is there, and no file makes the rule.
    OnlyInModel(Rule),
}

/// A rule on a column that a model may claim and a database keeps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Rule {
    /// It accepts no empty value.
    Required,
    /// No two rows hold the same value.
    Unique,
    /// Each value is the one of a row in this table.
    ForeignKey(Name),
}

impl Why {
    /// Whether the files themselves show it: they had the name and took it away.
    pub fn is_proven(&self) -> bool {
        matches!(self, Why::Removed | Why::RenamedTo(_))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SchemaPlace {
    pub repo: String,
    #[serde(flatten)]
    pub place: Place,
}

/// A query, or a part of one, that was not compared.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct NotCompared {
    pub repo: String,
    #[serde(flatten)]
    pub place: Place,
    /// The name it is about. `None` for the whole query.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub reason: String,
    /// How many other places leave the same name open for the same reason.
    #[serde(default, skip_serializing_if = "is_none")]
    pub more: usize,
}

fn is_none(n: &usize) -> bool {
    *n == 0
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct InTypesOnly {
    pub repo: String,
    #[serde(flatten)]
    pub place: Place,
    pub of: Name,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}
