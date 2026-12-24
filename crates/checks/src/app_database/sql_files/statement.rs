//! What one SQL statement changes about the tables, views and functions of a database.

use camerata_api_types::app_database::{Argument, Name};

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
    ChangeTable {
        name: Name,
        parts: Vec<Part>,
    },
    /// Tables or views.
    Drop(Vec<Name>),
    MakeView(Name),
    MakeFunction(NewFunction),
    /// Each with its types, `None` for every overload.
    DropFunctions(Vec<(Name, Option<Vec<String>>)>),
    /// A table, a view or a function gets another name or another schema.
    Rename {
        from: Name,
        to: Name,
    },
    DropSchemas(Vec<String>),
    Extension(String),
    /// Names without a schema stand in this one from here on.
    SearchPath(String),
    /// Functions the statement runs, which may change tables themselves.
    Runs(Vec<Name>),
    /// It runs code that is told apart from the statement: a `DO` block.
    Block,
    /// The function runs at each change of a table.
    OnEachChange(Name),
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
    RenameColumn { from: String, to: String },
    Default { column: String, there: bool },
    Required { column: String, there: bool },
    Unique(Vec<String>),
    Primary(Vec<String>),
    ForeignKey(NewKey),
    NotWhole(&'static str),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct NewColumn {
    pub(super) name: String,
    pub(super) required: bool,
    pub(super) default: bool,
    pub(super) unique: bool,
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
}

/// Statements that change rows, rights, rules or settings and no name that a query asks for.
const HARMLESS: &[&str] = &[
    "abort",
    "analyze",
    "begin",
    "checkpoint",
    "close",
    "cluster",
    "comment",
    "commit",
    "copy",
    "deallocate",
    "declare",
    "delete",
    "discard",
    "end",
    "explain",
    "fetch",
    "grant",
    "insert",
    "listen",
    "load",
    "lock",
    "merge",
    "move",
    "notify",
    "prepare",
    "reassign",
    "refresh",
    "reindex",
    "release",
    "reset",
    "revoke",
    "rollback",
    "savepoint",
    "security",
    "show",
    "start",
    "table",
    "truncate",
    "unlisten",
    "update",
    "vacuum",
    "values",
];

/// What `CREATE`, `ALTER` and `DROP` also work on without a new name for a query.
const HARMLESS_KINDS: &[&str] = &[
    "access",
    "cast",
    "collation",
    "conversion",
    "database",
    "default",
    "domain",
    "event",
    "group",
    "index",
    "language",
    "large",
    "operator",
    "policy",
    "publication",
    "role",
    "rule",
    "sequence",
    "server",
    "statistics",
    "subscription",
    "system",
    "tablespace",
    "temp",
    "temporary",
    "text",
    "transform",
    "trigger",
    "type",
    "user",
];

/// Read one statement without comments. A name without a schema stands in `schema`.
pub(super) fn read(text: &str, schema: &str) -> Change {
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
        Some(statement.runs(&all))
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
    } else {
        None
    };
    change.unwrap_or(Change::Unread(None))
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
            return Some(Change::MakeFunction(new_function(name, self.text, list?)));
        }
        if at.take(&["extension"]) {
            at.take(&["if", "not", "exists"]);
            return Some(Change::Extension(at.name()?));
        }
        if at.take(&["event", "trigger"]) {
            let mut runs = at;
            while !runs.is_done() {
                if runs.take(&["execute"]) && runs.take_one_of(&["function", "procedure"]) {
                    return Some(Change::OnEachChange(runs.qualified(self.schema)?));
                }
                step(&mut runs);
            }
            return None;
        }
        if at.take(&["schema"]) {
            // `create schema shop create table orders (...)`
            let makes = at.rest().iter().any(|s| is_word(s, "create"));
            return (!makes).then_some(Change::Nothing);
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
            let why = "it takes columns over from another table or type";
            return Some(vec![Part::NotWhole(why)]);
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
            return Some(Some(vec![Part::Primary(of(&mut at))]));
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
            return Some(Some(vec![Part::Unique(of(&mut at))]));
        }
        if at.take_one_of(&["check", "exclude", "not"]) {
            return Some(Some(Vec::new()));
        }
        (!named).then_some(None)
    }

    fn column(&self, mut at: Cursor<'_>) -> Option<NewColumn> {
        let name = at.name()?;
        let mut column = NewColumn {
            name,
            required: false,
            default: false,
            unique: false,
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
            } else if at.take_one_of(&["default", "generated"]) {
                column.default = true;
            } else if at.take(&["primary", "key"]) {
                column.required = true;
                column.unique = true;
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
            return Some(
                moved(&from, at).map_or(Change::Nothing, |to| Change::Rename { from, to }),
            );
        }
        if at.take_one_of(&["function", "procedure"]) {
            let (from, _) = self.function(&mut at)?;
            return Some(
                moved(&from, at).map_or(Change::Nothing, |to| Change::Rename { from, to }),
            );
        }
        if at.take(&["schema"]) {
            let renames = at.rest().iter().any(|s| is_word(s, "rename"));
            return (!renames).then_some(Change::Nothing);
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
        Change::ChangeTable { name, parts }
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
            if at.take(&["constraint"]) {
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
        if at.take(&["rename"]) {
            if at.take(&["constraint"]) {
                return none;
            }
            at.take(&["column"]);
            let from = at.name()?;
            if !at.take(&["to"]) {
                return None;
            }
            let to = at.name()?;
            return Some(vec![Part::RenameColumn { from, to }]);
        }
        if at.take(&["inherit"]) || at.take(&["of"]) {
            let why = "it takes columns over from another table or type";
            return Some(vec![Part::NotWhole(why)]);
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
            return Some(Change::DropFunctions(functions.collect::<Option<_>>()?));
        }
        if at.take(&["schema"]) {
            let names = names(&mut at)?.into_iter().map(|n| n.name);
            return Some(Change::DropSchemas(names.collect()));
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
    fn runs(&self, all: &[Spanned]) -> Change {
        if self.text.to_lowercase().contains("set_config") && self.text.contains("search_path") {
            return search_path(self.text);
        }
        // `select ... into copies from orders` makes a table.
        if all.iter().any(|s| is_word(s, "into")) && !all.iter().any(|s| is_word(s, "insert")) {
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

fn new_function(name: Name, text: &str, list: &[Spanned]) -> NewFunction {
    let inside = match list {
        [first, .., last] => &text[first.span.start..last.span.end],
        [only] => &text[only.span.clone()],
        [] => "",
    };
    let arguments: Vec<Argument> = listed(list).into_iter().filter_map(argument).collect();
    let types = input_types(inside);
    let whole_body = ["json", "jsonb", "text", "bytea", "xml"];
    let takes_any = matches!(arguments.as_slice(), [only] if only.name.is_none())
        && types
            .first()
            .is_some_and(|t| whole_body.contains(&t.as_str()));
    NewFunction {
        name,
        arguments,
        takes_any,
        types,
    }
}

/// `None` for an argument that a caller gives no value for.
fn argument(list: &[Spanned]) -> Option<Argument> {
    let mut at = Cursor::new(list);
    if at.take(&["out"]) {
        return None;
    }
    let mut optional = list
        .iter()
        .any(|s| is_word(s, "default") || s.token == Token::Sign('='));
    // `in`, `inout` and `variadic` are words that no argument may be called without quotes.
    if at.take(&["variadic"]) {
        optional = true;
    }
    at.take_one_of(&["in", "inout"]);
    let mut after = at;
    let name = after.name();
    // A name is followed by its type. A type alone is followed by nothing, its length, a default,
    // the mark of a list, or the rest of its own name.
    let followed = match after.rest().first().map(|s| &s.token) {
        Some(Token::Quoted(_)) => true,
        Some(Token::Word(word)) => word != "default" && word != "array",
        Some(Token::Sign(_) | Token::Text) | None => false,
    };
    let two_words = [
        ["double", "precision"],
        ["character", "varying"],
        ["bit", "varying"],
        ["national", "character"],
        ["timestamp", "with"],
        ["timestamp", "without"],
        ["time", "with"],
        ["time", "without"],
        ["interval", "year"],
        ["interval", "day"],
    ];
    let is_type = two_words.iter().any(|pair| at.clone().take(pair));
    Some(Argument {
        name: name.filter(|_| followed && !is_type),
        optional,
    })
}
