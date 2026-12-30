//! Texts in code and in SQL that only look like the name of a message: a table of the database, the
//! label of a log and what is written to it.

use std::collections::{HashMap, HashSet};

use super::{runs, Kind, Other};
use crate::client_server::app::flow::{Act, Start};
use crate::client_server::syntax::module::Module;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, Value};
use crate::message_ends::branches::LOGS;
use crate::message_ends::code::Code;
use crate::message_ends::constants::Climbed;

/// What a statement of SQL begins with.
const SQL: &[&str] = &[
    "select", "insert", "update", "delete", "create", "alter", "with",
];

/// Whether a table of a database has its name here: `from "orders"`, `create table orders`. A
/// table is no other end of a queue or channel that is named like it.
pub(super) fn is_table_in_sql(other: &Other<'_>, at: usize) -> bool {
    let first = runs(other.text).next().map(|(_, run)| run.to_lowercase());
    let is_sql = match other.kind {
        Kind::File => other.path.ends_with(".sql"),
        Kind::Literal => first.is_some_and(|first| SQL.contains(&first.as_str())),
        Kind::Key | Kind::Prose => false,
    };
    if !is_sql {
        return false;
    }
    let mut before = other.text[..at].trim_end_matches('"');
    // `public.orders`
    if let Some(schema) = before.strip_suffix('.') {
        let is_name = |c: char| c.is_alphanumeric() || matches!(c, '_' | '"');
        before = schema.trim_end_matches(is_name);
    }
    let has_space = before.ends_with(char::is_whitespace);
    let before = before.trim_end();
    let start = before.rfind(|c: char| !c.is_alphanumeric());
    let word = &before[start.map_or(0, |start| start + 1)..];
    let names = [
        "from",
        "into",
        "update",
        "table",
        "join",
        "exists",
        "only",
        "on",
        "references",
    ];
    has_space && names.iter().any(|name| word.eq_ignore_ascii_case(name))
}

/// `db.from("orders").select()`, `pgTable("orders", ...)`, `{ schema: "public", table: "orders" }`.
pub(super) fn is_a_table(code: &Code<'_, '_>, module: &Module<'_>, at: At) -> bool {
    let tree = &module.tree;
    let up = tree.parent(at.node);
    if tree.is(up, "pair") {
        let key = |pair: NodeId| tree.child(pair, "key").map(|k| plain_key(tree.text(k)));
        let mut others = tree.children(tree.parent(up));
        return key(up) == Some("table") && others.any(|pair| key(pair) == Some("schema"));
    }
    let call = At {
        node: tree.parent(up),
        ..at
    };
    if !tree.is(up, "arguments") || code.argument(call, 0) != Some(at) {
        return false;
    }
    if let Some((_, "from")) = code.method(call) {
        let next = tree.parent(call.node);
        let key = tree.child(next, "property").map(|k| tree.text(k));
        let asks = ["select", "insert", "update", "upsert", "delete"];
        return tree.child(next, "object") == Some(call.node)
            && key.is_some_and(|key| asks.contains(&key));
    }
    code.called_from(call).is_some_and(|(package, path)| {
        package.starts_with("drizzle-orm/") && path.last().is_some_and(|f| f.ends_with("Table"))
    })
}

/// What a line in a log is written with.
fn is_logging(method: &str) -> bool {
    LOGS.contains(&method) || matches!(method, "fatal" | "verbose" | "child" | "isLevelEnabled")
}

/// The calls that make something that only writes a log.
pub(super) fn logs(code: &Code<'_, '_>) -> HashSet<At> {
    // The names that lines are logged with, to look only at what gets such a name.
    let last = |at: At| code.program.text(at).rsplit(['.', '#']).next();
    let names: HashSet<&str> = code
        .calls()
        .filter_map(|call| code.method(call))
        .filter(|(_, method)| is_logging(method))
        .filter_map(|(object, _)| last(object))
        .collect();
    let is_log = |call: &At| {
        let Some(module) = code.program.module(call.file) else {
            return false;
        };
        let tree = &module.tree;
        let up = tree.parent(call.node);
        let name = tree
            .child(up, "name")
            .or_else(|| tree.child(up, "property"));
        let name = name.filter(|name| *name != call.node);
        let is_known = |name: NodeId| names.contains(tree.text(name).trim_start_matches('#'));
        if !name.is_some_and(is_known) || name.is_some_and(|name| does_more(module, name)) {
            return false;
        }
        let logs = |(path, act): &(Vec<&str>, Act)| match (path.as_slice(), act) {
            ([method], Act::Called(_)) => is_logging(method),
            _ => false,
        };
        code.is_only_used(Start::Made(*call), logs) && !code.is_named_elsewhere(*call)
    };
    code.calls().filter(is_log).collect()
}

/// Whether something else than logging is done with a name in its own file. It saves following a
/// name that a bundle uses for everything.
fn does_more(module: &Module<'_>, name: NodeId) -> bool {
    let tree = &module.tree;
    let key = Some(name).filter(|name| tree.is(*name, "identifier"));
    let key = key.and_then(|name| module.key_of(tree.text(name), name));
    let places = key.map(|key| module.places_of(key)).unwrap_or_default();
    places.iter().any(|place| {
        let up = tree.parent(*place);
        let is_object = tree.child(up, "object") == Some(*place);
        let method = tree.child(up, "property").filter(|_| is_object);
        method.is_some_and(|method| !is_logging(tree.text(method)))
    })
}

/// Whether a text is the label of a log (`createLogger("mail")`, `pino({ name: "mail" })`) or a
/// line in it.
pub(super) fn is_log(code: &Code<'_, '_>, logs: &HashSet<At>, known: &Climbed, at: At) -> bool {
    if logs.is_empty() {
        return false;
    }
    code.up_to_its_call(at, known, |at| {
        let Some(call) = code.handed_to(at) else {
            return false;
        };
        let writes = || {
            let (object, method) = code.method(call)?;
            match code.program.value(object) {
                Value::Code(made) => Some(is_logging(method) && logs.contains(&made)),
                _ => None,
            }
        };
        logs.contains(&call) || writes() == Some(true)
    })
}

/// Whether a text is the argument of a function of the app that only writes it to the console.
/// `known` keeps what is found out about each parameter.
pub(super) fn is_given_to_a_log(
    code: &Code<'_, '_>,
    known: &mut HashMap<(At, usize), bool>,
    at: At,
) -> bool {
    let Some(call) = code.handed_to(at) else {
        return false;
    };
    let Some(function) = code.program.callee(call) else {
        return false;
    };
    let index = code.arguments(call).iter().position(|a| *a == at);
    let Some(index) = index.filter(|index| code.argument(call, *index).is_some()) else {
        return false;
    };
    *known.entry((function, index)).or_insert_with(|| {
        let Some(tree) = code.program.module(function.file).map(|m| &m.tree) else {
            return false;
        };
        let all = tree.child(function.node, "parameters");
        let parameter = match all {
            Some(all) => tree.children(all).nth(index),
            None => tree
                .child(function.node, "parameter")
                .filter(|_| index == 0),
        };
        let name = parameter.map(|p| tree.child(p, "pattern").unwrap_or(p));
        let Some(name) = name.filter(|name| tree.is(*name, "identifier")) else {
            return false;
        };
        let is_name = |node: &NodeId| {
            let kinds = ["identifier", "shorthand_property_identifier"];
            *node != name
                && kinds.contains(&tree.kind(*node))
                && tree.text(*node) == tree.text(name)
        };
        let mut uses = tree.subtree(function.node).filter(is_name);
        uses.all(|node| code.is_only_logged(At { node, ..function }))
    })
}
