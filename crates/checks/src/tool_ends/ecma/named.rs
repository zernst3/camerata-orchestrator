//! Objects that only name a tool: `{ type: "function", function: { name } }`. Mostly they say which
//! tool the model must use (`tool_choice`), and then they tell nothing of its fields. In a list of
//! tools one is a tool that takes no fields.

use std::collections::{BTreeMap, HashSet};

use super::objects::{constant, members, object};
use crate::client_server::syntax::module::is_function;
use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::client_server::syntax::{plain_key, At, FileId, Program, Value};

/// Steps followed from a use to an object.
const MAX_STEPS: usize = 8;
/// The keys of a request that say which tool the model must use.
const CHOICES: &[&str] = &["tool_choice", "toolChoice"];
/// The key that names several tools, of which the model may use any.
const ALLOWED: &str = "allowed_tools";

/// What an object that only names a tool is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Use {
    /// The code puts it into a list.
    Tool,
    /// It is given as the choice of a tool.
    Choice,
    /// Both, or neither is seen.
    NotSeen,
}

#[derive(Default)]
pub(super) struct Named {
    /// Those that stand in no list of tools, in the order they are written.
    pub(super) uses: BTreeMap<(FileId, NodeId), Use>,
    /// The lists of names in a choice: `allowed_tools: { mode: "auto", tools: names }`.
    pub(super) lists: HashSet<At>,
}

pub(super) fn read(program: &Program<'_>) -> Named {
    let mut found = Named::default();
    let mut named = Vec::new();
    for (file, module) in program.files() {
        for node in module.tree.subtree(module.tree.root()) {
            let at = At { file, node };
            if module.tree.is(node, "object") && only_names_a_tool(program, at) {
                named.push(at);
            }
        }
    }
    if named.is_empty() {
        return found;
    }
    let only_names: HashSet<At> = named.iter().copied().collect();
    let chosen = chosen(program);
    let is_list_of_names =
        |at: &At| program.kind(*at) == "array" && has_only(program, *at, &only_names, MAX_STEPS);
    let mut lists: HashSet<At> = chosen.iter().copied().filter(is_list_of_names).collect();
    let listed = listed(program, &chosen, &lists);
    // One that is also given as the tools is a list of tools.
    lists.retain(|at| !listed.contains(at));
    for at in named {
        let around = At {
            node: up(program, at),
            ..at
        };
        if program.kind(around) == "array" && !lists.contains(&around) {
            continue;
        }
        let from = made_for_each(program, at).unwrap_or(at);
        let is_listed = listed.contains(&at) || from != at;
        let is_chosen = chosen.contains(&at) || chosen.contains(&from);
        let what = match (is_listed, is_chosen) {
            (true, false) => Use::Tool,
            (false, true) => Use::Choice,
            // `tools: names.map(..)` inside of a choice.
            (true, true) if from != at && !listed.contains(&from) => Use::Choice,
            _ => Use::NotSeen,
        };
        found.uses.insert((at.file, at.node), what);
    }
    found.lists = lists;
    found
}

fn up(program: &Program<'_>, at: At) -> NodeId {
    let module = program.module(at.file);
    module.map_or(at.node, |module| module.tree.parent(at.node))
}

/// Whether an object only says the name of a tool: `{ type: "function", function: { name } }`. A
/// third key says more of the tool: `strict: true`.
fn only_names_a_tool(program: &Program<'_>, code: At) -> bool {
    let tree = program.module(code.file).map(|m| &m.tree);
    if tree.is_none_or(|tree| tree.children(code.node).count() != 2) {
        return false;
    }
    let outer = members(program, code);
    let is_function = outer.get("type").and_then(|t| constant(program, t));
    let inner = outer.get("function").and_then(|f| object(program, f));
    let inner = inner.map(|inner| members(program, inner));
    is_function.as_deref() == Some("function")
        && inner.is_some_and(|i| i.whole && i.list.len() == 1 && i.get("name").is_some())
}

/// Whether every element of the array is one of `named`.
fn has_only(program: &Program<'_>, array: At, named: &HashSet<At>, left: usize) -> bool {
    let (Some(module), Some(left)) = (program.module(array.file), left.checked_sub(1)) else {
        return false;
    };
    let tree = &module.tree;
    tree.children(array.node).all(|node| {
        let is_spread = tree.is(node, "spread_element");
        let from = tree.children(node).next().filter(|_| is_spread);
        let node = from.unwrap_or(node);
        match program.value(At { node, ..array }) {
            Value::Code(code) if is_spread => {
                program.kind(code) == "array" && has_only(program, code, named, left)
            }
            Value::Code(code) => named.contains(&code),
            _ => false,
        }
    })
}

/// What is given as the choice of a tool, and what stands in it: `{ type: "allowed_tools",
/// allowed_tools: { mode: "auto", tools: [..] } }`.
fn chosen(program: &Program<'_>) -> HashSet<At> {
    let mut found = HashSet::new();
    for (file, module) in program.files() {
        let tree = &module.tree;
        for node in tree.subtree(tree.root()) {
            for (key, node) in entries(tree, node) {
                if CHOICES.contains(&key) || key == ALLOWED {
                    follow(program, At { file, node }, MAX_STEPS, &mut found);
                }
            }
        }
    }
    let mut left: Vec<At> = found.iter().copied().collect();
    while let Some(at) = left.pop() {
        if program.kind(at) != "object" {
            continue;
        }
        let parts = members(program, at);
        let mut inside = HashSet::new();
        for at in [parts.get(ALLOWED), parts.get("tools")]
            .into_iter()
            .flatten()
        {
            follow(program, at, MAX_STEPS, &mut inside);
        }
        left.extend(inside.into_iter().filter(|at| found.insert(*at)));
    }
    found
}

/// What the code puts into a list, or gives as the tools. `names` are lists in a choice.
fn listed(program: &Program<'_>, chosen: &HashSet<At>, names: &HashSet<At>) -> HashSet<At> {
    let mut found = HashSet::new();
    for (file, module) in program.files() {
        let tree = &module.tree;
        for node in tree.subtree(tree.root()) {
            let given: Vec<NodeId> = match tree.kind(node) {
                "array" if !names.contains(&At { file, node }) => tree.children(node).collect(),
                "call_expression" => {
                    let callee = tree.child(node, "function");
                    let method = callee.and_then(|callee| tree.child(callee, "property"));
                    let is_added = |m| matches!(tree.text(m), "push" | "unshift" | "concat");
                    match method.is_some_and(is_added) {
                        true => module.arguments(node),
                        false => continue,
                    }
                }
                _ if chosen.contains(&At { file, node }) => continue,
                _ => {
                    let tools = entries(tree, node).into_iter();
                    let tools = tools.filter(|(key, _)| *key == "tools");
                    tools.map(|(_, at)| at).collect()
                }
            };
            for node in given {
                follow(program, At { file, node }, MAX_STEPS, &mut found);
            }
        }
    }
    found
}

/// The keys and values that an object writes out, and the key that `request.tool_choice = ..` sets.
fn entries<'t>(tree: &'t Syntax<'_>, node: NodeId) -> Vec<(&'t str, NodeId)> {
    match tree.kind(node) {
        "object" => {
            let entry = |member| match tree.kind(member) {
                "pair" => {
                    let key = tree.child(member, "key")?;
                    Some((plain_key(tree.text(key)), tree.child(member, "value")?))
                }
                "shorthand_property_identifier" => Some((tree.text(member), member)),
                _ => None,
            };
            tree.children(node).filter_map(entry).collect()
        }
        "assignment_expression" => {
            let left = tree.child(node, "left");
            let key = left.and_then(|left| {
                tree.child(left, "property")
                    .or_else(|| tree.child(left, "index"))
            });
            let key = key.map(|key| plain_key(tree.text(key)));
            key.zip(tree.child(node, "right")).into_iter().collect()
        }
        _ => Vec::new(),
    }
}

/// The code that an expression may stand for, over conditions, functions, tables and lists.
fn follow(program: &Program<'_>, at: At, left: usize, found: &mut HashSet<At>) {
    let (Some(left), Value::Code(code)) = (left.checked_sub(1), program.value(at)) else {
        return;
    };
    let Some(module) = program.module(code.file).filter(|_| found.insert(code)) else {
        return;
    };
    let tree = &module.tree;
    let here = |node| At { node, ..code };
    let child = |field| tree.child(code.node, field).map(here);
    let next: Vec<At> = match tree.kind(code.node) {
        "ternary_expression" => [child("consequence"), child("alternative")]
            .into_iter()
            .flatten()
            .collect(),
        "binary_expression" => [child("left"), child("right")]
            .into_iter()
            .flatten()
            .collect(),
        "call_expression" => {
            let callee = program.callee(code);
            callee.map_or_else(Vec::new, |callee| program.returns(callee))
        }
        "array" => tree.children(code.node).map(here).collect(),
        "spread_element" => tree.children(code.node).map(here).collect(),
        // `choices[mode]`: any of them.
        "subscript_expression" => match child("object").map(|table| program.value(table)) {
            Some(Value::Code(table)) if program.kind(table) == "object" => {
                let all = members(program, table).list;
                all.into_iter().map(|(_, at)| at).collect()
            }
            Some(Value::Code(table)) if program.kind(table) == "array" => vec![table],
            _ => Vec::new(),
        },
        _ => Vec::new(),
    };
    for at in next {
        follow(program, at, left, found);
    }
}

/// The call of `map` or `flatMap` that makes the object for each of a list.
fn made_for_each(program: &Program<'_>, at: At) -> Option<At> {
    let tree = &program.module(at.file)?.tree;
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
    let method = method.and_then(|callee| tree.child(callee, "property"))?;
    let is_made = is_function(tree.kind(up))
        && tree.is(call, "call_expression")
        && matches!(tree.text(method), "map" | "flatMap");
    is_made.then_some(At { node: call, ..at })
}
