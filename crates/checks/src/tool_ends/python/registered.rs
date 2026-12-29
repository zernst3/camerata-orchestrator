//! Tools that one function of the repository takes in, one call for each:
//! `register("search", description, schema, search)`, or the same above the function as a
//! decorator.

use std::collections::BTreeSet;

use super::dicts::{dict, Members};
use super::makers::{by_name, fields_in_order, run_of, schema_key};
use super::schema::is_schema;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::At;
use crate::extract::python_program::{is_function, PythonProgram, Value};

/// Functions followed into one another for where the code of a tool is kept.
const MAX_KEPT: usize = 4;

/// One call that takes in a tool.
pub(super) struct Registered {
    /// The function that is called, when it is shown.
    pub(super) by: Option<At>,
    pub(super) name: At,
    pub(super) schema: At,
    pub(super) code: At,
    /// The keys and names that the code stands under from then on.
    pub(super) keys: BTreeSet<String>,
}

/// The tool that the call at `call` takes in.
pub(super) fn called(program: &PythonProgram<'_>, call: At) -> Option<Registered> {
    let by = program.callee(call);
    let given = match by {
        Some(by) => arguments(program, call, by)?,
        // `ctx.register_tool(name="search", schema=SCHEMA, handler=search)` of an object that is
        // not shown says it with the names of its arguments.
        None => by_name(program, call, &[]),
    };
    let (name, schema) = parts(program, &given)?;
    let held = given.list.iter();
    let held = held.filter(|(_, at)| *at != name && *at != schema);
    let (key, code) = run_of(program, held)?;
    let mut keys = BTreeSet::from([key.clone()]);
    if let Some(by) = by {
        kept(program, by, &key, MAX_KEPT, &mut keys);
    }
    Some(Registered {
        by,
        name,
        schema,
        code,
        keys,
    })
}

/// The tool that a decorator above the function at `code` takes in.
pub(super) fn above(program: &PythonProgram<'_>, code: At) -> Option<Registered> {
    let decorators = program.decorators(code).into_iter();
    let mut calls = decorators.filter(|one| program.kind(*one) == "call");
    calls.find_map(|call| {
        let by = program.callee(call)?;
        let given = arguments(program, call, by)?;
        let (name, schema) = parts(program, &given)?;
        let mut keys = BTreeSet::new();
        // The decorator is a function inside, and its parameter is the code.
        let tree = program.tree(by.file)?;
        let inside = tree.subtree(by.node).filter(|n| *n != by.node);
        for node in inside.filter(|n| tree.is(*n, "function_definition")) {
            let inner = At { node, ..by };
            if let [first, ..] = program.parameters(inner).as_slice() {
                kept(program, inner, first.name, MAX_KEPT, &mut keys);
            }
        }
        Some(Registered {
            by: Some(by),
            name,
            schema,
            code,
            keys,
        })
    })
}

/// What a call gives the function `by`, each by the name of its parameter.
fn arguments(program: &PythonProgram<'_>, call: At, by: At) -> Option<Members> {
    if !is_function(program.kind(by)) {
        return None;
    }
    let is_method = program.class_of_method(by).is_some();
    let names: Vec<&str> = program
        .parameters(by)
        .into_iter()
        .skip(usize::from(is_method))
        .map(|p| p.name)
        .collect();
    // An `__init__` belongs to an object, which is looked at by itself.
    let own = program.child(by, "name").map(|n| program.source(n));
    (own != Some("__init__")).then(|| by_name(program, call, &names))
}

/// The name and the schema among what is given. The schema has to be written out: many functions
/// take a name and some other dict.
fn parts(program: &PythonProgram<'_>, given: &Members) -> Option<(At, At)> {
    let is_shown = |at: &At| dict(program, *at).is_some() && is_schema(program, *at);
    let schema = schema_key(given)
        .and_then(|key| given.get(key))
        .filter(|at| is_shown(at) || describes(program, *at))
        .or_else(|| {
            let mut all = given.list.iter().map(|(_, at)| *at);
            all.find(is_shown)
        })?;
    let is_text = |at: &At| program.text(*at).is_some();
    let name = ["name", "tool_name", "toolName"]
        .iter()
        .find_map(|key| given.get(key));
    Some((name.filter(is_text)?, schema))
}

/// Whether the dict at `at` describes a whole tool with its name, and not its fields alone.
pub(super) fn describes(program: &PythonProgram<'_>, at: At) -> bool {
    dict(program, at).is_some_and(|at| {
        let members = super::dicts::members(program, at);
        members.get("function").is_some()
            || (members.get("name").is_some() && schema_key(&members).is_some())
    })
}

/// The keys under which the function `by` keeps what its parameter `name` gets.
fn kept(program: &PythonProgram<'_>, by: At, name: &str, left: usize, keys: &mut BTreeSet<String>) {
    let (Some(tree), Some(left)) = (program.tree(by.file), left.checked_sub(1)) else {
        return;
    };
    let here = |node| At { node, ..by };
    for node in tree.subtree(by.node) {
        if !tree.is(node, "identifier") || tree.text(node) != name {
            continue;
        }
        let up = tree.parent(node);
        match tree.kind(up) {
            "keyword_argument" if tree.field(node) == "value" => {
                let key = tree.child(up, "name").map(|n| tree.text(n));
                keys.extend(key.map(str::to_string));
                let call = here(tree.parent(tree.parent(up)));
                if let (Some(into), Some(key)) = (program.callee(call), key) {
                    kept(program, into, key, left, keys);
                }
            }
            "argument_list" => {
                let call = here(tree.parent(up));
                if let Some(into) = program.callee(call) {
                    let given = program.given(call, into);
                    let index = given.into_iter().find(|(_, at)| at.node == node);
                    let parameters = program.parameters(into);
                    if let Some(to) = index.and_then(|(index, _)| parameters.get(index)) {
                        kept(program, into, to.name, left, keys);
                    }
                    continue;
                }
                let class = program.child(call, "function").map(|c| program.value(c));
                let Some(Value::Code(class)) = class else {
                    continue;
                };
                let index = tree.children(up).position(|n| n == node);
                let fields = match program.kind(class) {
                    "class_definition" => fields_in_order(program, class),
                    _ => Vec::new(),
                };
                keys.extend(index.and_then(|i| Some(fields.get(i)?.0.to_string())));
            }
            "pair" if tree.field(node) == "value" => {
                let key = tree
                    .child(up, "key")
                    .and_then(|key| program.text(here(key)));
                keys.extend(key);
            }
            "assignment" if tree.field(node) == "right" => {
                let to = tree.child(up, "left").map(here);
                keys.extend(to.and_then(|to| held_as(program, to)));
            }
            _ => {}
        }
    }
}

/// The last word of what is taken or called: `run` in `tool["run"]` and in `tool.run`, and
/// `handlers[]` for one of many in `self.handlers[name]` and `self.handlers.get(name)`.
pub(super) fn held_as(program: &PythonProgram<'_>, at: At) -> Option<String> {
    held_as_in(program, at, MAX_KEPT)
}

fn held_as_in(program: &PythonProgram<'_>, at: At, left: usize) -> Option<String> {
    let left = left.checked_sub(1)?;
    match program.kind(at) {
        "attribute" => {
            let last = program.child(at, "attribute")?;
            Some(program.source(last).to_string())
        }
        "subscript" => {
            let key = program.text(program.child(at, "subscript")?);
            key.or_else(|| one_of(program, program.child(at, "value")?))
        }
        "call" => {
            let callee = program.child(at, "function")?;
            let method = program.source(program.child(callee, "attribute")?);
            one_of(program, program.child(callee, "object")?).filter(|_| method == "get")
        }
        "identifier" => match program.value(at) {
            Value::Code(code) if code != at && !is_function(program.kind(code)) => {
                held_as_in(program, code, left)
            }
            _ => None,
        },
        _ => None,
    }
}

fn one_of(program: &PythonProgram<'_>, store: At) -> Option<String> {
    store_of(program, store).map(|name| format!("{name}[]"))
}

/// The name of the table at `at`: `_tools` in `self._tools`.
pub(super) fn store_of(program: &PythonProgram<'_>, at: At) -> Option<String> {
    match program.kind(at) {
        "identifier" => Some(program.source(at).to_string()),
        "attribute" => Some(program.source(program.child(at, "attribute")?).to_string()),
        _ => None,
    }
}

/// The tables that the function at `by` puts something into: `self._tools[name] = ..`.
pub(super) fn stores(program: &PythonProgram<'_>, by: At) -> BTreeSet<String> {
    let Some(tree) = program.tree(by.file) else {
        return BTreeSet::new();
    };
    let left = |node: NodeId| {
        let left = tree.child(node, "left")?;
        let store = tree.child(left, "value")?;
        store_of(program, At { node: store, ..by }).filter(|_| tree.is(left, "subscript"))
    };
    let all = tree.subtree(by.node).filter(|n| tree.is(*n, "assignment"));
    all.filter_map(left).collect()
}
