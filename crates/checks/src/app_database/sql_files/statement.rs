//! What one SQL statement changes about the tables, views and functions of a database.

mod function;
mod harmless;
mod indexes;
mod triggers;

use camerata_api_types::app_database::{Argument, Name};

use self::function::{gives, new_function};
use self::harmless::{HARMLESS, HARMLESS_KINDS};
use self::triggers::switched;
use super::tokens::{listed, tokens, Cursor, Spanned, Token};
use crate::supabase::parameter_types::input_types;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Change {
    MakeTable {
        name: Name,
        parts: Vec<Part>,
        /// Why it may have more columns than `parts`.
        not_whole: Option<&'static str>,
    },
    AlterTable {
        name: Name,
        parts: Vec<Part>,
    },
    /// Tables or views.
    Drop(Vec<Name>),
    MakeView(Name),
    /// A column of the view has another name now.
    RenameInView {
        view: Name,
        from: String,
        to: String,
    },
    MakeFunction(NewFunction),
    /// Each with its types, `None` for every overload.
    DropFunctions {
        all: Vec<(Name, Option<Vec<String>>)>,
        /// What needs them goes too.
        cascade: bool,
    },
    /// A table or a view gets another name or another schema.
    Rename {
        from: Name,
        to: Name,
    },
    /// The same for a function: the overload with these types, `None` when it says none.
    RenameFunction {
        from: Name,
        types: Option<Vec<String>>,
        to: Name,
    },
    DropSchemas(Vec<String>),
    Extension {
        name: String,
        schema: Option<String>,
    },
    /// Names without a schema stand in this one from here on.
    SearchPath(String),
    /// Functions the statement runs, which may change tables themselves.
    Runs(Vec<Name>),
    /// It runs code that is told apart from the statement: a `DO` block.
    Block,
    /// The function runs at each change of a table.
    RunsOnEach(Name),
    MakeTrigger {
        name: String,
        table: Name,
        function: Name,
        /// Whether it runs before a new row is written, and so may fill its columns.
        on_new_rows: bool,
    },
    DropTrigger {
        name: String,
        table: Name,
    },
    RenameTrigger {
        table: Name,
        from: String,
        to: String,
    },
    /// An index that keeps values from standing twice, with the columns of each rule it stands for.
    UniqueIndex {
        name: Option<String>,
        table: Name,
        rules: Vec<Vec<String>>,
    },
    DropIndexes(Vec<String>),
    RenameIndex {
        from: String,
        to: String,
    },
    /// A type with a value of its own for a column that gets none.
    TypeWithDefault(String),
    /// Nothing that a query asks for.
    Nothing,
    /// Tables of another database appear here, whichever that one has.
    ManyTables,
    /// It can't be read. Names in it may exist, and the table it is about may have more columns.
    Unread(Option<Name>),
}

/// One part of a `CREATE TABLE` or an `ALTER TABLE`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Part {
    Column(NewColumn),
    DropColumn(String),
    RenameColumn {
        from: String,
        to: String,
    },
    Default {
        column: String,
        there: bool,
    },
    Required {
        column: String,
        there: bool,
    },
    Unique {
        name: Option<String>,
        columns: Vec<String>,
    },
    Primary {
        name: Option<String>,
        columns: Vec<String>,
    },
    /// The column gets this type and these rules, and loses the ones it had (MySQL).
    Again(NewColumn),
    ForeignKey(NewKey),
    /// A rule with this name goes. It may be a foreign key.
    DropRule(String),
    RenameRule {
        from: String,
        to: String,
    },
    /// A trigger is switched on or off, or every one of the table when none is named.
    Switched {
        trigger: Option<String>,
        runs: bool,
    },
    NotWhole(&'static str),
    /// Every column of the other table, as it is at this moment.
    Like {
        from: Name,
        /// With the values that a column gets by itself.
        defaults: bool,
        /// With its unique rules.
        rules: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct NewColumn {
    pub(super) name: String,
    /// The last part of the name of its type.
    pub(super) of_type: Option<String>,
    pub(super) required: bool,
    pub(super) default: bool,
    pub(super) unique: bool,
    /// It is the primary key.
    pub(super) is_key: bool,
    pub(super) key: Option<NewKey>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct NewKey {
    pub(super) name: Option<String>,
    pub(super) columns: Vec<String>,
    pub(super) to: Name,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct NewFunction {
    pub(super) name: Name,
    pub(super) arguments: Vec<Argument>,
    pub(super) takes_any: bool,
    /// The types that tell the overloads apart.
    pub(super) types: Vec<String>,
    pub(super) gives: Option<NewRows>,
}

/// The rows that a new function gives back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum NewRows {
    Of(Name),
    With(Vec<String>),
}

/// Read one statement without comments. A name without a schema stands in `schema`. `in_block`: it
/// is a statement of a `DO` block.
pub(super) fn read(text: &str, schema: &str, in_block: bool) -> Change {
    let text = without_orders_of_psql(text);
    let all = tokens(text);
    let mut at = Cursor::new(&all);
    if at.is_done() || at.take_one_of(HARMLESS) {
        return Change::Nothing;
    }
    let statement = Statement { text, schema };
    let change = if at.take(&["create"]) {
        statement.create(at)
    } else if at.take(&["alter"]) {
        statement.alter(at)
    } else if at.take(&["drop"]) {
        statement.drop(at)
    } else if at.take_one_of(&["select", "with", "call", "perform"]) {
        Some(statement.runs(&all, in_block))
    } else if at.take(&["set"]) {
        at.take_one_of(&["session", "local"]);
        Some(match at.take(&["search_path"]) {
            true => search_path(text),
            false => Change::Nothing,
        })
    } else if at.take(&["do"]) {
        Some(Change::Block)
    } else if at.take(&["import", "foreign", "schema"]) {
        Some(Change::ManyTables)
    } else if (0..all.len()).any(|from| makes_a_name(&all[from..])) {
        None
    } else {
        // Notes below a dump, or the output of a program: nothing that the database could run.
        Some(Change::Nothing)
    };
    change.unwrap_or(Change::Unread(None))
}

/// `create or replace view`, `drop table`: words that make, change or take away what a query asks.
fn makes_a_name(all: &[Spanned]) -> bool {
    let mut at = Cursor::new(all);
    if !at.take_one_of(&["alter", "create", "drop"]) {
        return false;
    }
    while at.take_one_of(&[
        "foreign",
        "materialized",
        "or",
        "recursive",
        "replace",
        "unlogged",
    ]) {}
    at.take_one_of(&[
        "extension",
        "function",
        "procedure",
        "schema",
        "table",
        "view",
    ])
}

/// A line of `psql` itself in front of a statement, as `\echo 'step 2'`, ends with the line.
fn without_orders_of_psql(mut text: &str) -> &str {
    while let Some(order) = text.trim_start().strip_prefix('\\') {
        text = order.split_once('\n').map_or("", |(_, rest)| rest);
    }
    text
}

/// The first schema that a `SET search_path` or a `set_config` names. An empty path means that
/// every name says its schema.
fn search_path(text: &str) -> Change {
    let lower = text.to_lowercase();
    let value = lower.split("search_path").nth(1).unwrap_or_default();
    let mut names = value.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$'));
    let first = names.find(|w| !matches!(*w, "" | "to" | "$user" | "user"));
    Change::SearchPath(match first {
        None | Some("false" | "true" | "default" | "pg_catalog") => "public".to_string(),
        Some(name) => name.to_string(),
    })
}

struct Statement<'t> {
    text: &'t str,
    schema: &'t str,
}

impl Statement<'_> {
    fn create(&self, mut at: Cursor<'_>) -> Option<Change> {
        at.take(&["or", "replace"]);
        let is_foreign = at.take(&["foreign"]);
        at.take(&["unlogged"]);
        if at.take(&["table"]) {
            return self.table(at);
        }
        if is_foreign {
            // `create foreign data wrapper`
            return Some(Change::Nothing);
        }
        at.take(&["materialized"]);
        if at.take(&["view"]) || at.take(&["recursive", "view"]) {
            at.take(&["if", "not", "exists"]);
            return Some(Change::MakeView(at.qualified(self.schema)?));
        }
        if at.take_one_of(&["function", "procedure"]) {
            let (name, list) = self.function(&mut at)?;
            let mut new = new_function(name, self.text, list?);
            new.gives = gives(&mut at, self.schema);
            return Some(Change::MakeFunction(new));
        }
        if at.take(&["extension"]) {
            at.take(&["if", "not", "exists"]);
            let name = at.name()?;
            at.take(&["with"]);
            let schema = at.take(&["schema"]).then(|| at.name()).flatten();
            return Some(Change::Extension { name, schema });
        }
        if at.take(&["event", "trigger"]) {
            let mut runs = at;
            while !runs.is_done() {
                if runs.take(&["execute"]) && runs.take_one_of(&["function", "procedure"]) {
                    return Some(Change::RunsOnEach(runs.qualified(self.schema)?));
                }
                step(&mut runs);
            }
            return None;
        }
        if at.take(&["trigger"]) {
            return Some(self.trigger(at).unwrap_or(Change::Nothing));
        }
        if at.take(&["domain"]) {
            let name = at.qualified("")?.name;
            let has_default = at.rest().iter().any(|s| is_word(s, "default"));
            return Some(match has_default {
                true => Change::TypeWithDefault(name),
                false => Change::Nothing,
            });
        }
        if at.take(&["schema"]) {
            // `create schema shop create table orders (...)`
            let makes = at.rest().iter().any(|s| is_word(s, "create"));
            return (!makes).then_some(Change::Nothing);
        }
        if let Some(index) = self.unique_index(at) {
            return Some(index);
        }
        let is_harmless = at.take_one_of(&["unique", "constraint"]) || {
            at.take(&["local"]);
            at.take_one_of(HARMLESS_KINDS)
        };
        is_harmless.then_some(Change::Nothing)
    }

    fn table(&self, mut at: Cursor<'_>) -> Option<Change> {
        at.take(&["if", "not", "exists"]);
        let name = at.qualified(self.schema)?;
        if at.take(&["partition", "of"]) {
            let from = at.qualified(self.schema)?;
            let all = Part::Like {
                from,
                defaults: true,
                rules: true,
            };
            return Some(Change::MakeTable {
                name,
                parts: vec![all],
                not_whole: None,
            });
        }
        let group = at.group();
        let rest = at.rest();
        let has = |word: &str| rest.iter().any(|s| is_word(s, word));
        let mut not_whole = if has("inherits") || (group.is_none() && has("of")) {
            Some("it takes columns over from another table or type")
        } else if has("as") || group.is_none() {
            Some("its columns come from a query")
        } else {
            None
        };
        let mut parts = Vec::new();
        for item in listed(group.unwrap_or_default()) {
            match self.table_item(item) {
                Some(found) => parts.extend(found),
                None => not_whole = Some("a part of it could not be read"),
            }
        }
        Some(Change::MakeTable {
            name,
            parts,
            not_whole,
        })
    }

    /// One line of a table: a column or a rule. `None` for one that can't be read.
    fn table_item(&self, item: &[Spanned]) -> Option<Vec<Part>> {
        let mut at = Cursor::new(item);
        if at.take(&["like"]) {
            let from = at.qualified(self.schema)?;
            let takes = |what: &str| {
                let rest: Vec<&Spanned> = at.rest().iter().collect();
                rest.windows(2)
                    .any(|two| is_word(two[0], "including") && is_word(two[1], what))
            };
            return Some(vec![Part::Like {
                from,
                defaults: takes("defaults") || takes("all"),
                rules: takes("indexes") || takes("all"),
            }]);
        }
        if let Some(rule) = self.rule(at)? {
            return Some(rule);
        }
        Some(vec![Part::Column(self.column(at)?)])
    }

    /// A rule of a table. `Some(None)` when it is a column.
    fn rule(&self, mut at: Cursor<'_>) -> Option<Option<Vec<Part>>> {
        let named = at.take(&["constraint"]);
        let name = if named { Some(at.name()?) } else { None };
        let columns = |at: &mut Cursor<'_>| -> Option<Vec<String>> {
            let names = listed(at.group()?).into_iter();
            names.map(|one| Cursor::new(one).name()).collect()
        };
        // `UNIQUE USING INDEX x` names no column, and nothing is lost with it.
        let of = |at: &mut Cursor<'_>| columns(at).unwrap_or_default();
        if at.take(&["primary", "key"]) {
            let columns = of(&mut at);
            return Some(Some(vec![Part::Primary { name, columns }]));
        }
        if at.take(&["foreign", "key"]) {
            let columns = columns(&mut at)?;
            if !at.take(&["references"]) {
                return None;
            }
            let to = at.qualified(self.schema)?;
            let key = NewKey { name, columns, to };
            return Some(Some(vec![Part::ForeignKey(key)]));
        }
        // A column may be called `check` or `unique` only in quotes, so these words are rules.
        if at.take(&["unique"]) {
            at.take(&["nulls", "not", "distinct"]);
            at.take(&["nulls", "distinct"]);
            // `UNIQUE INDEX orders_no (no)` in MySQL.
            let name = indexes::name_before_columns(&mut at).or(name);
            let columns = of(&mut at);
            return Some(Some(vec![Part::Unique { name, columns }]));
        }
        if indexes::is_plain_index(at) {
            return Some(Some(Vec::new()));
        }
        // `exclude` is also a name: `exclude boolean`.
        let mut ahead = at;
        let excludes =
            ahead.take(&["exclude"]) && (ahead.take(&["using"]) || ahead.group().is_some());
        if excludes || at.take_one_of(&["check", "not"]) {
            return Some(Some(Vec::new()));
        }
        (!named).then_some(None)
    }

    fn column(&self, mut at: Cursor<'_>) -> Option<NewColumn> {
        let name = at.name()?;
        let of_type = at.clone().qualified("").map(|t| t.name);
        let mut column = NewColumn {
            name,
            of_type,
            required: false,
            default: false,
            unique: false,
            is_key: false,
            key: None,
        };
        // A table made of a type or a query may list names alone. Any other column has a type.
        let mut rule_name = None;
        while !at.is_done() {
            if at.take_one_of(&["serial", "bigserial", "smallserial", "serial4", "serial8"]) {
                column.required = true;
                column.default = true;
            } else if at.take(&["not", "null"]) {
                column.required = true;
            } else if at.take(&["set", "default"]) {
                // `references orders on delete set default`
            } else if at.take_one_of(&["default", "generated", "auto_increment", "autoincrement"]) {
                column.default = true;
            } else if at.take(&["primary", "key"]) {
                column.required = true;
                column.unique = true;
                column.is_key = true;
            } else if at.take(&["unique"]) {
                column.unique = true;
            } else if at.take(&["constraint"]) {
                rule_name = Some(at.name()?);
            } else if at.take(&["references"]) {
                column.key = Some(NewKey {
                    name: rule_name.take(),
                    columns: vec![column.name.clone()],
                    to: at.qualified(self.schema)?,
                });
            } else {
                step(&mut at);
            }
        }
        Some(column)
    }

    fn alter(&self, mut at: Cursor<'_>) -> Option<Change> {
        at.take_one_of(&["foreign"]);
        if at.take(&["table"]) {
            at.take(&["if", "exists"]);
            at.take(&["only"]);
            let name = at.qualified(self.schema)?;
            at.take_sign('*');
            return Some(self.alter_table(name, at));
        }
        at.take(&["materialized"]);
        if at.take(&["view"]) {
            at.take(&["if", "exists"]);
            let from = at.qualified(self.schema)?;
            if let Some(to) = moved(&from, at) {
                return Some(Change::Rename { from, to });
            }
            if !at.take(&["rename"]) {
                return Some(Change::Nothing);
            }
            at.take(&["column"]);
            let old = at.name()?;
            let to = at.take(&["to"]).then(|| at.name()).flatten()?;
            return Some(Change::RenameInView {
                view: from,
                from: old,
                to,
            });
        }
        if at.take_one_of(&["function", "procedure", "routine"]) {
            let (from, list) = self.function(&mut at)?;
            let types = list.map(|l| input_types(self.inside(l)));
            return Some(match moved(&from, at) {
                Some(to) => Change::RenameFunction { from, types, to },
                None => Change::Nothing,
            });
        }
        if at.take(&["schema"]) {
            let renames = at.rest().iter().any(|s| is_word(s, "rename"));
            return (!renames).then_some(Change::Nothing);
        }
        if at.take(&["trigger"]) {
            let (from, table) = self.trigger_of(&mut at)?;
            let to = at.take(&["rename", "to"]).then(|| at.name()).flatten();
            return Some(to.map_or(Change::Nothing, |to| Change::RenameTrigger {
                table,
                from,
                to,
            }));
        }
        if let Some(change) = indexes::renamed(at) {
            return Some(change);
        }
        let is_harmless = at.take(&["extension"]) || at.take_one_of(HARMLESS_KINDS);
        is_harmless.then_some(Change::Nothing)
    }

    fn alter_table(&self, name: Name, at: Cursor<'_>) -> Change {
        if let Some(to) = moved(&name, at) {
            return Change::Rename { from: name, to };
        }
        let mut parts = Vec::new();
        for action in listed(at.rest()) {
            match self.action(Cursor::new(action)) {
                Some(found) => parts.extend(found),
                None => return Change::Unread(Some(name)),
            }
        }
        Change::AlterTable { name, parts }
    }

    fn action(&self, mut at: Cursor<'_>) -> Option<Vec<Part>> {
        let none = Some(Vec::new());
        if at.take(&["add"]) {
            if at.take(&["column"]) {
                at.take(&["if", "not", "exists"]);
                return Some(vec![Part::Column(self.column(at)?)]);
            }
            if let Some(rule) = self.rule(at)? {
                return Some(rule);
            }
            at.take(&["if", "not", "exists"]);
            return Some(vec![Part::Column(self.column(at)?)]);
        }
        if at.take(&["drop"]) {
            let is_rule = at.take(&["constraint"]) || indexes::drops_a_rule(&mut at);
            if is_rule {
                at.take(&["if", "exists"]);
                return Some(vec![Part::DropRule(at.name()?)]);
            }
            if at.take(&["primary", "key"]) {
                return none;
            }
            at.take(&["column"]);
            at.take(&["if", "exists"]);
            return Some(vec![Part::DropColumn(at.name()?)]);
        }
        if at.take(&["alter"]) {
            if at.take(&["constraint"]) {
                return none;
            }
            at.take(&["column"]);
            let column = at.name()?;
            return Some(
                if at.take(&["set", "default"]) || at.take(&["add", "generated"]) {
                    let there = true;
                    vec![Part::Default { column, there }]
                } else if at.take(&["drop", "default"]) || at.take(&["drop", "identity"]) {
                    let there = false;
                    vec![Part::Default { column, there }]
                } else if at.take(&["set", "not", "null"]) {
                    let there = true;
                    vec![Part::Required { column, there }]
                } else if at.take(&["drop", "not", "null"]) {
                    let there = false;
                    vec![Part::Required { column, there }]
                } else {
                    Vec::new()
                },
            );
        }
        if at.take(&["modify"]) {
            at.take(&["column"]);
            return Some(vec![Part::Again(self.column(at)?)]);
        }
        if at.take(&["change"]) {
            at.take(&["column"]);
            let from = at.name()?;
            let new = self.column(at)?;
            let to = new.name.clone();
            let again = Part::Again(new);
            return Some(match from == to {
                true => vec![again],
                false => vec![Part::RenameColumn { from, to }, again],
            });
        }
        if at.take(&["rename"]) {
            let is_rule = at.take_one_of(&["constraint", "index", "key"]);
            at.take(&["column"]);
            let from = at.name()?;
            if !at.take(&["to"]) {
                return None;
            }
            let to = at.name()?;
            return Some(vec![match is_rule {
                true => Part::RenameRule { from, to },
                false => Part::RenameColumn { from, to },
            }]);
        }
        if at.take(&["inherit"]) || at.take(&["of"]) {
            let why = "it takes columns over from another table or type";
            return Some(vec![Part::NotWhole(why)]);
        }
        if let Some(switched) = switched(at) {
            return Some(vec![switched]);
        }
        let harmless = [
            "enable", "disable", "force", "no", "not", "owner", "replica", "set", "reset",
            "cluster", "validate", "attach", "detach", "options",
        ];
        at.take_one_of(&harmless).then(Vec::new)
    }

    fn drop(&self, mut at: Cursor<'_>) -> Option<Change> {
        let names = |at: &mut Cursor<'_>| -> Option<Vec<Name>> {
            at.take(&["if", "exists"]);
            let listed = listed(at.rest()).into_iter();
            listed
                .map(|one| Cursor::new(one).qualified(self.schema))
                .collect()
        };
        at.take_one_of(&["foreign", "materialized"]);
        if at.take_one_of(&["table", "view"]) {
            return Some(Change::Drop(names(&mut at)?));
        }
        if at.take_one_of(&["function", "procedure", "routine"]) {
            at.take(&["if", "exists"]);
            let functions = listed(at.rest()).into_iter().map(|one| {
                let (name, list) = self.function(&mut Cursor::new(one))?;
                Some((name, list.map(|l| input_types(self.inside(l)))))
            });
            return Some(Change::DropFunctions {
                all: functions.collect::<Option<_>>()?,
                cascade: at.rest().iter().any(|s| is_word(s, "cascade")),
            });
        }
        if at.take(&["schema"]) {
            let names = names(&mut at)?.into_iter().map(|n| n.name);
            return Some(Change::DropSchemas(names.collect()));
        }
        if at.take(&["trigger"]) {
            let (name, table) = self.trigger_of(&mut at)?;
            return Some(Change::DropTrigger { name, table });
        }
        if at.take(&["index"]) {
            return Some(indexes::dropped(at));
        }
        // What an extension or a type made may go with it, and nothing new comes.
        Some(Change::Nothing)
    }

    /// The name of a function, and what stands in its brackets when it has them.
    fn function<'t>(&self, at: &mut Cursor<'t>) -> Option<(Name, Option<&'t [Spanned]>)> {
        let name = at.qualified(self.schema)?;
        Some((name, at.group()))
    }

    /// The text of the tokens.
    fn inside(&self, tokens: &[Spanned]) -> &str {
        match tokens {
            [first, .., last] => &self.text[first.span.start..last.span.end],
            [only] => &self.text[only.span.clone()],
            [] => "",
        }
    }

    /// `select add_tenant('orders')`: the functions that the statement calls.
    fn runs(&self, all: &[Spanned], in_block: bool) -> Change {
        if self.text.to_lowercase().contains("set_config") && self.text.contains("search_path") {
            return search_path(self.text);
        }
        // `select ... into copies from orders` makes a table.
        // `:into` is a parameter.
        let is_into = |s: &Spanned| {
            is_word(s, "into") && !self.text[..s.span.start].ends_with([':', '@', '$'])
        };
        let has_into = !in_block && all.iter().any(is_into);
        if has_into && !all.iter().any(|s| is_word(s, "insert")) {
            return Change::Unread(None);
        }
        let mut names = Vec::new();
        let mut at = Cursor::new(all);
        while !at.is_done() {
            let mut here = at;
            match here.qualified(self.schema) {
                Some(name) if here.group().is_some() => names.push(name),
                _ => {}
            }
            step(&mut at);
        }
        Change::Runs(names)
    }
}

fn is_word(spanned: &Spanned, word: &str) -> bool {
    matches!(&spanned.token, Token::Word(w) if w == word)
}

fn step(at: &mut Cursor<'_>) {
    let ahead = at.rest();
    if at.group().is_none() {
        *at = Cursor::new(ahead.get(1..).unwrap_or_default());
    }
}

/// The new name after `RENAME TO` or `SET SCHEMA`.
fn moved(from: &Name, mut at: Cursor<'_>) -> Option<Name> {
    if at.take(&["rename", "to"]) {
        return Some(Name::new(&*from.schema, at.name()?));
    }
    let moves = at.take(&["set", "schema"]);
    let schema = moves.then(|| at.name()).flatten()?;
    Some(Name::new(schema, &*from.name))
}
