//! Dicts that only name a tool: `{"type": "function", "function": {"name": ..}}`. Mostly they say
//! which tool the model must use (`tool_choice`), and then they tell nothing of its fields. In a
//! list of tools one is a tool that takes no fields.

use std::collections::{BTreeMap, HashSet};

use super::dicts::{dict, is_dict, members};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{At, FileId};
use crate::extract::python_program::{PythonProgram, Value};

/// Steps followed from a use to a dict.
const MAX_STEPS: usize = 8;
/// The key that names several tools, of which the model may use any.
const ALLOWED: &str = "allowed_tools";

/// What a dict that only names a tool is.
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
    /// The lists of names in a choice: `"allowed_tools": {"mode": "auto", "tools": NAMES}`.
    pub(super) lists: HashSet<At>,
}

pub(super) fn read(program: &PythonProgram<'_>) -> Named {
    let mut found = Named::default();
    let dicts = program.all("dictionary");
    let named: Vec<At> = dicts.filter(|at| only_names_a_tool(program, *at)).collect();
    if named.is_empty() {
        return found;
    }
    let only_names: HashSet<At> = named.iter().copied().collect();
    let given = given(program);
    let chosen = chosen(program, &given);
    let is_list_of_names =
        |at: &At| is_list(program, *at) && has_only(program, *at, &only_names, MAX_STEPS);
    let mut lists: HashSet<At> = chosen.iter().copied().filter(is_list_of_names).collect();
    let mut listed = HashSet::new();
    let tools = given
        .iter()
        .filter(|one| one.key == Key::Tools && !chosen.contains(&one.on));
    for at in tools.map(|one| one.at).chain(added(program, &lists)) {
        follow(program, at, MAX_STEPS, &mut listed);
    }
    // One that is also given as the tools is a list of tools.
    lists.retain(|at| !listed.contains(at));
    for at in named {
        let up = program.tree(at.file).map(|tree| tree.parent(at.node));
        let around = up.map_or(at, |node| At { node, ..at });
        if program.kind(around) == "list" && !lists.contains(&around) {
            continue;
        }
        // `[{..} for name in names]`.
        let is_for_each = matches!(
            program.kind(around),
            "list_comprehension" | "generator_expression"
        );
        let is_listed = listed.contains(&at) || is_for_each;
        let is_chosen = chosen.contains(&at) || (is_for_each && chosen.contains(&around));
        let what = match (is_listed, is_chosen) {
            (true, false) => Use::Tool,
            (false, true) => Use::Choice,
            (true, true) if is_for_each && !listed.contains(&around) => Use::Choice,
            _ => Use::NotSeen,
        };
        found.uses.insert((at.file, at.node), what);
    }
    found.lists = lists;
    found
}

/// Whether a dict only says the name of a tool. A third key says more of it: `"strict": True`.
fn only_names_a_tool(program: &PythonProgram<'_>, code: At) -> bool {
    let tree = program.tree(code.file);
    if tree.is_none_or(|tree| tree.children(code.node).count() != 2) {
        return false;
    }
    let outer = members(program, code);
    let is_function = outer.get("type").and_then(|t| program.text(t));
    let inner = outer.get("function").and_then(|f| dict(program, f));
    let inner = inner.map(|inner| members(program, inner));
    is_function.as_deref() == Some("function")
        && inner.is_some_and(|i| i.whole && i.list.len() == 1 && i.get("name").is_some())
}

fn is_list(program: &PythonProgram<'_>, at: At) -> bool {
    matches!(program.kind(at), "list" | "tuple")
}

/// Whether every element of the list is one of `named`.
fn has_only(program: &PythonProgram<'_>, list: At, named: &HashSet<At>, left: usize) -> bool {
    let (Some(tree), Some(left)) = (program.tree(list.file), left.checked_sub(1)) else {
        return false;
    };
    tree.children(list.node).all(|node| {
        let is_splat = tree.is(node, "list_splat");
        let from = tree.children(node).next().filter(|_| is_splat);
        let node = from.unwrap_or(node);
        match program.value(At { node, ..list }) {
            Value::Code(code) if is_splat => {
                is_list(program, code) && has_only(program, code, named, left)
            }
            Value::Code(code) => named.contains(&code),
            _ => false,
        }
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Key {
    /// `tool_choice`, and `allowed_tools`, which names several.
    Choice,
    Tools,
}

struct Given {
    key: Key,
    at: At,
    /// The dict or the call that holds it.
    on: At,
}

/// What is given as the choice of a tool, and what stands in it: `{"type": "allowed_tools",
/// "allowed_tools": {"mode": "auto", "tools": [..]}}`.
fn chosen(program: &PythonProgram<'_>, given: &[Given]) -> HashSet<At> {
    let mut found = HashSet::new();
    for one in given.iter().filter(|one| one.key == Key::Choice) {
        follow(program, one.at, MAX_STEPS, &mut found);
    }
    let mut left: Vec<At> = found.iter().copied().collect();
    while let Some(at) = left.pop() {
        if !is_dict(program, at) {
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

/// What a request gets as its tools and as the choice of one.
fn given(program: &PythonProgram<'_>) -> Vec<Given> {
    let mut found = Vec::new();
    let mut add = |on: At, entries: Vec<(String, At)>| {
        for (key, at) in entries {
            let key = match key.as_str() {
                "tool_choice" | ALLOWED => Key::Choice,
                "tools" => Key::Tools,
                _ => continue,
            };
            found.push(Given { key, at, on });
        }
    };
    for dict in program.all("dictionary") {
        let Some(tree) = program.tree(dict.file) else {
            continue;
        };
        let here = |node| At { node, ..dict };
        let entry = |pair| {
            let key = program.text(here(tree.child(pair, "key")?))?;
            Some((key, here(tree.child(pair, "value")?)))
        };
        add(dict, tree.children(dict.node).filter_map(entry).collect());
    }
    for call in program.all("call") {
        let named = program.arguments(call).into_iter().filter_map(|argument| {
            let at = At {
                node: argument.value,
                ..call
            };
            Some((argument.name?.to_string(), at))
        });
        add(call, named.collect());
    }
    // `request["tool_choice"] = ..`, `request.tool_choice = ..`.
    for set in program.all("assignment") {
        let left = program.child(set, "left");
        let key = left.and_then(|left| match program.kind(left) {
            "subscript" => program.text(program.child(left, "subscript")?),
            "attribute" => Some(
                program
                    .source(program.child(left, "attribute")?)
                    .to_string(),
            ),
            _ => None,
        });
        add(
            set,
            key.zip(program.child(set, "right")).into_iter().collect(),
        );
    }
    found
}

/// What the code puts into a list. `names` are lists in a choice.
fn added(program: &PythonProgram<'_>, names: &HashSet<At>) -> Vec<At> {
    let mut found = Vec::new();
    for call in program.all("call") {
        let callee = program.child(call, "function");
        let method = callee.and_then(|callee| program.child(callee, "attribute"));
        if method.is_some_and(|m| matches!(program.source(m), "append" | "insert" | "extend")) {
            let values = program.arguments(call).into_iter().map(|a| a.value);
            found.extend(values.map(|node| At { node, ..call }));
        }
    }
    for list in program.all("list").filter(|list| !names.contains(list)) {
        if let Some(tree) = program.tree(list.file) {
            found.extend(tree.children(list.node).map(|node| At { node, ..list }));
        }
    }
    found
}

/// The code that an expression may stand for, over conditions, functions, tables and lists.
fn follow(program: &PythonProgram<'_>, at: At, left: usize, found: &mut HashSet<At>) {
    let (Some(left), Value::Code(code)) = (left.checked_sub(1), program.value(at)) else {
        return;
    };
    let Some(tree) = program.tree(code.file).filter(|_| found.insert(code)) else {
        return;
    };
    let children = || tree.children(code.node).map(|node| At { node, ..code });
    let next: Vec<At> = match tree.kind(code.node) {
        // `PING if on else OTHER`, `PING or OTHER`.
        "conditional_expression" | "boolean_operator" | "list" | "tuple" | "list_splat" => {
            children().collect()
        }
        "call" => {
            let callee = program.callee(code);
            callee.map_or_else(Vec::new, |callee| program.returns(callee))
        }
        // `CHOICES[mode]`: any of them.
        "subscript" => match program.child(code, "value").map(|on| program.value(on)) {
            Some(Value::Code(table)) if is_dict(program, table) => {
                let all = members(program, table).list;
                all.into_iter().map(|(_, at)| at).collect()
            }
            Some(Value::Code(table)) if is_list(program, table) => vec![table],
            _ => Vec::new(),
        },
        _ => Vec::new(),
    };
    for at in next {
        follow(program, at, left, found);
    }
}
