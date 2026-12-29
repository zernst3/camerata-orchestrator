//! Objects that only name a tool: `{ type: "function", function: { name } }`. Mostly they say which
//! tool the model must use (`tool_choice`), and then they tell nothing of its fields. In a list of
//! tools one is a tool that takes no fields.

use std::collections::HashSet;

use super::dicts::{dict, is_dict, members};
use crate::client_server::syntax::At;
use crate::extract::python_program::{PythonProgram, Value};

/// Whether a dict that stands in no list only says the name of a tool: `{"type": "function",
/// "function": {"name": ..}}`.
pub(super) fn only_names_a_tool(program: &PythonProgram<'_>, code: At) -> bool {
    let Some(tree) = program.tree(code.file) else {
        return false;
    };
    let list = At {
        node: tree.parent(code.node),
        ..code
    };
    let is_in_a_list = program.kind(list) == "list" && !says_what_is_allowed(program, list);
    if tree.children(code.node).count() != 2 || is_in_a_list {
        return false;
    }
    let outer = members(program, code);
    let is_function = outer.get("type").and_then(|t| program.text(t));
    let inner = outer.get("function").and_then(|f| dict(program, f));
    let inner = inner.map(|inner| members(program, inner));
    is_function.as_deref() == Some("function")
        && inner.is_some_and(|i| i.whole && i.list.len() == 1 && i.get("name").is_some())
}

/// Whether the list only names the tools that the model may use, as a part of `tool_choice`:
/// `"allowed_tools": {"mode": "auto", "tools": [{"type": "function", "function": {"name": ..}}]}`.
pub(super) fn says_what_is_allowed(program: &PythonProgram<'_>, list: At) -> bool {
    let Some(tree) = program.tree(list.file) else {
        return false;
    };
    let pair = tree.parent(list.node);
    let key = tree.child(pair, "key").or_else(|| tree.child(pair, "name"));
    let is_tools = key.map(|k| tree.text(k).trim_matches(['"', '\'']));
    let mut around = At {
        node: tree.parent(pair),
        ..list
    };
    if tree.is(around.node, "argument_list") {
        // `dict(mode="auto", tools=[..])`.
        around.node = tree.parent(around.node);
    }
    is_tools == Some("tools")
        && is_dict(program, around)
        && members(program, around).get("mode").is_some()
}

/// Those of `named` that the code puts into a list: `tools.append(PING)`, `[{..} for name in names]`.
pub(super) fn put_into_a_list(program: &PythonProgram<'_>, named: &[At]) -> Vec<At> {
    let mut put = named.to_vec();
    if put.is_empty() {
        return put;
    }
    let added = added(program);
    put.retain(|at| {
        let tree = program.tree(at.file);
        let is_made_for_each = tree.is_some_and(|tree| {
            let up = tree.kind(tree.parent(at.node));
            matches!(up, "list_comprehension" | "generator_expression")
        });
        added.contains(at) || is_made_for_each
    });
    put
}

/// What `append` and `insert` get, and what functions give that are called in a list.
fn added(program: &PythonProgram<'_>) -> HashSet<At> {
    let mut found = HashSet::new();
    let mut given = Vec::new();
    for call in program.all("call") {
        let callee = program.child(call, "function");
        let method = callee.and_then(|callee| program.child(callee, "attribute"));
        if method.is_some_and(|m| matches!(program.source(m), "append" | "insert")) {
            let values = program.arguments(call).into_iter().map(|a| a.value);
            given.extend(values.map(|node| At { node, ..call }));
        }
    }
    for list in program.all("list") {
        if says_what_is_allowed(program, list) {
            continue;
        }
        if let Some(tree) = program.tree(list.file) {
            given.extend(tree.children(list.node).map(|node| At { node, ..list }));
        }
    }
    for at in given {
        let Value::Code(code) = program.value(at) else {
            continue;
        };
        found.insert(code);
        if program.kind(code) != "call" {
            continue;
        }
        let made = program.callee(code).map(|f| program.returns(f));
        for made in made.into_iter().flatten() {
            if let Value::Code(made) = program.value(made) {
                found.insert(made);
            }
        }
    }
    found
}
