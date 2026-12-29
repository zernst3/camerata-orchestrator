//! Objects that only name a tool: `{ type: "function", function: { name } }`. Mostly they say which
//! tool the model must use (`tool_choice`), and then they tell nothing of its fields. In a list of
//! tools one is a tool that takes no fields.

use std::collections::HashSet;

use super::objects::{constant, members, object};
use crate::client_server::syntax::module::is_function;
use crate::client_server::syntax::{At, Program, Value};

/// Whether an object that stands in no list only says the name of a tool: `{ type: "function",
/// function: { name } }`.
pub(super) fn only_names_a_tool(program: &Program<'_>, code: At) -> bool {
    let Some(tree) = program.module(code.file).map(|m| &m.tree) else {
        return false;
    };
    let list = At {
        node: tree.parent(code.node),
        ..code
    };
    let is_in_a_list = program.kind(list) == "array" && !says_what_is_allowed(program, list);
    if tree.children(code.node).count() != 2 || is_in_a_list {
        return false;
    }
    let outer = members(program, code);
    let is_function = outer.get("type").and_then(|t| constant(program, t));
    let inner = outer.get("function").and_then(|f| object(program, f));
    let inner = inner.map(|inner| members(program, inner));
    is_function.as_deref() == Some("function")
        && inner.is_some_and(|i| i.whole && i.list.len() == 1 && i.get("name").is_some())
}

/// Whether the array only names the tools that the model may use, as a part of `tool_choice`:
/// `allowed_tools: { mode: "auto", tools: [{ type: "function", function: { name } }] }`.
pub(super) fn says_what_is_allowed(program: &Program<'_>, array: At) -> bool {
    let Some(tree) = program.module(array.file).map(|m| &m.tree) else {
        return false;
    };
    let pair = tree.parent(array.node);
    let is_tools = tree
        .child(pair, "key")
        .map(|k| tree.text(k).trim_matches(['"', '\'']));
    let around = At {
        node: tree.parent(pair),
        ..array
    };
    is_tools == Some("tools")
        && program.kind(around) == "object"
        && members(program, around).get("mode").is_some()
}

/// Those of `named` that the code puts into a list: `tools.push(ping)`, `names.map((name) => ({ .. }))`.
pub(super) fn put_into_a_list(program: &Program<'_>, named: &[At]) -> Vec<At> {
    let mut put = named.to_vec();
    if put.is_empty() {
        return put;
    }
    let added = added(program);
    put.retain(|at| added.contains(at) || is_made_for_each(program, *at));
    put
}

/// What `push`, `unshift` and `concat` get, and what functions give that are called in a list.
fn added(program: &Program<'_>) -> HashSet<At> {
    let mut found = HashSet::new();
    for (file, module) in program.files() {
        let tree = &module.tree;
        for node in tree.subtree(tree.root()) {
            let method = tree.child(node, "function");
            let method = method.and_then(|callee| tree.child(callee, "property"));
            let is_added = |m| matches!(tree.text(m), "push" | "unshift" | "concat");
            let given = match tree.kind(node) {
                "array" if !says_what_is_allowed(program, At { file, node }) => {
                    tree.children(node).collect()
                }
                "call_expression" if method.is_some_and(is_added) => module.arguments(node),
                _ => continue,
            };
            for node in given {
                let Value::Code(code) = program.value(At { file, node }) else {
                    continue;
                };
                found.insert(code);
                if program.kind(code) != "call_expression" {
                    continue;
                }
                let made = program.callee(code).map(|f| program.returns(f));
                for made in made.into_iter().flatten() {
                    if let Value::Code(made) = program.value(made) {
                        found.insert(made);
                    }
                }
            }
        }
    }
    found
}

/// Whether the object is what a function gives back to `map` or `flatMap`.
fn is_made_for_each(program: &Program<'_>, at: At) -> bool {
    let Some(tree) = program.module(at.file).map(|m| &m.tree) else {
        return false;
    };
    let mut up = tree.parent(at.node);
    while matches!(
        tree.kind(up),
        "parenthesized_expression"
            | "as_expression"
            | "satisfies_expression"
            | "return_statement"
            | "statement_block"
    ) {
        up = tree.parent(up);
    }
    let call = tree.parent(tree.parent(up));
    let method = tree.child(call, "function");
    let method = method.and_then(|callee| tree.child(callee, "property"));
    is_function(tree.kind(up))
        && tree.is(call, "call_expression")
        && method.is_some_and(|m| matches!(tree.text(m), "map" | "flatMap"))
}
