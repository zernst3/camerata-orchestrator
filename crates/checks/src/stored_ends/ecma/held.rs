//! The names of the code that hold a stored value: the state of a page that is filled from one key
//! and put under another one says that both keys mean the same thing.

use std::collections::BTreeSet;

use super::Finder;
use crate::client_server::syntax::module::{is_function, Module};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::At;
use crate::stored_ends::form::Act;

/// Names followed into one another.
const MAX_HOPS: usize = 4;
/// Steps up from a value to the name that gets it.
const MAX_UP: usize = 24;
/// Calls that hand back what they get, in another form.
const SAME_VALUE: &[&str] = &[
    "Array.from",
    "Boolean",
    "JSON.parse",
    "JSON.stringify",
    "Math.max",
    "Math.min",
    "Math.round",
    "Number",
    "Number.parseFloat",
    "Number.parseInt",
    "React.useRef",
    "React.useState",
    "String",
    "parseFloat",
    "parseInt",
    "reactive",
    "ref",
    "shallowRef",
    "signal",
    "useRef",
    "useSignal",
    "useState",
    "writable",
    "$state",
];

impl Finder<'_, '_, '_> {
    /// The names that hold what is read, or written, at `at`.
    pub(super) fn held(&self, act: Act, at: At) -> BTreeSet<String> {
        let Some(module) = self.program.module(at.file) else {
            return BTreeSet::new();
        };
        let mut found = BTreeSet::new();
        let first = match act {
            Act::Read => goes_to(module, at.node),
            Act::Write => name_of_value(module, at.node),
            Act::Remove => None,
        };
        let mut next: Vec<String> = first.into_iter().collect();
        let each: Vec<(String, String)> = match next.is_empty() {
            true => return found,
            false => handed_on(module),
        };
        for _ in 0..MAX_HOPS {
            let mut more = Vec::new();
            for name in next {
                let on = each.iter().filter(|(from, _)| *from == name);
                more.extend(on.map(|(_, to)| to.clone()));
                found.insert(name);
            }
            more.retain(|name| !found.contains(name));
            next = more;
        }
        let path = self.program.path(at.file);
        found.into_iter().map(|n| format!("{path} {n}")).collect()
    }
}

/// Each name whose value goes on into another name of the file.
fn handed_on(module: &Module<'_>) -> Vec<(String, String)> {
    let tree = &module.tree;
    let mut found = Vec::new();
    for node in tree.subtree(tree.root()) {
        if !matches!(tree.kind(node), "identifier" | "member_expression") {
            continue;
        }
        let Some(from) = name_of(module, node) else {
            continue;
        };
        if let Some(to) = goes_to(module, node).filter(|to| *to != from) {
            found.push((from, to));
        }
    }
    found
}

/// The name that gets the whole value at `node`, whatever form it takes on the way.
fn goes_to(module: &Module<'_>, node: NodeId) -> Option<String> {
    let tree = &module.tree;
    let mut node = node;
    for _ in 0..MAX_UP {
        let up = tree.parent(node);
        let is = |field: &str| tree.child(up, field) == Some(node);
        match tree.kind(up) {
            "parenthesized_expression"
            | "as_expression"
            | "satisfies_expression"
            | "non_null_expression"
            | "await_expression"
            | "return_statement" => {}
            "statement_block" if tree.is(node, "return_statement") => {}
            kind if is_function(kind) => {
                if !tree.is(tree.parent(up), "arguments") {
                    return None;
                }
            }
            "binary_expression" => {
                let operator = tree.child(up, "operator").map_or("", |o| tree.text(o));
                let is_value = matches!(operator, "??" | "||") || (operator == "&&" && is("right"));
                if !is_value {
                    return None;
                }
            }
            "ternary_expression" if !is("condition") => {}
            "arguments" => {
                let call = tree.parent(up);
                let callee = tree.child(call, "function")?;
                let called = tree.text(callee);
                let is_same = SAME_VALUE.contains(&called) || tree.is(node, "arrow_function");
                if !is_same {
                    return set_by(module, callee);
                }
                node = call;
                continue;
            }
            "variable_declarator" => {
                let name = tree.child(up, "name")?;
                let name = match tree.kind(name) {
                    "array_pattern" => tree.children(name).next()?,
                    _ => name,
                };
                return name_of(module, name);
            }
            "assignment_expression" if is("right") => {
                return name_of(module, tree.child(up, "left")?);
            }
            _ => return None,
        }
        node = up;
    }
    None
}

/// The state that `setWidth` of `const [width, setWidth] = useState()` sets.
fn set_by(module: &Module<'_>, callee: NodeId) -> Option<String> {
    let tree = &module.tree;
    let callee = module.bare(callee);
    if !tree.is(callee, "identifier") {
        return None;
    }
    let name = module.key_of(tree.text(callee), callee)?;
    let mut patterns = tree
        .subtree(tree.root())
        .filter(|node| tree.is(*node, "array_pattern"));
    patterns.find_map(|pattern| {
        let mut names = tree.children(pattern);
        let (state, setter) = (names.next()?, names.next()?);
        let is_it = module.key_of(tree.text(setter), setter) == Some(name);
        is_it.then(|| name_of(module, state)).flatten()
    })
}

/// The name whose whole value is written: `String(width)`, `width.toString()`.
fn name_of_value(module: &Module<'_>, value: NodeId) -> Option<String> {
    let tree = &module.tree;
    let mut node = module.bare(value);
    for _ in 0..MAX_UP {
        if !tree.is(node, "call_expression") {
            return name_of(module, node);
        }
        let callee = module.bare(tree.child(node, "function")?);
        let method = tree.child(callee, "property").map(|p| tree.text(p));
        node = match method {
            Some("toString" | "toFixed" | "toISOString") => {
                module.bare(tree.child(callee, "object")?)
            }
            _ if SAME_VALUE.contains(&tree.text(callee)) => {
                let given = tree.child(node, "arguments")?;
                module.bare(tree.children(given).next()?)
            }
            _ => return None,
        };
    }
    None
}

/// A name of the file, a member of its class, or what a box holds: `width.current`.
fn name_of(module: &Module<'_>, node: NodeId) -> Option<String> {
    let tree = &module.tree;
    match tree.kind(node) {
        "identifier" => {
            let name = module.key_of(tree.text(node), node)?;
            Some(format!("{name:?}"))
        }
        "member_expression" => {
            let object = tree.child(node, "object")?;
            let property = tree.text(tree.child(node, "property")?);
            match (tree.kind(object), property) {
                ("this", _) => Some(format!("this.{property}")),
                (_, "value" | "current") => name_of(module, object),
                _ => None,
            }
        }
        _ => None,
    }
}
