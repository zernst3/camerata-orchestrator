//! `const view = getView(message.viewId)` in front of the `switch`: it only prepares what the
//! branches need, and handles no message by itself.

use std::collections::HashSet;

use super::kinds::{is_at, is_on_the_way};
use super::taken::Look;
use super::Path;
use crate::client_server::syntax::module::{is_function, Module};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{At, FileId};

impl Look<'_, '_, '_> {
    /// The fields that are only read for a name that nothing but the branches use.
    pub(super) fn prepared(&self, key: &str) -> HashSet<&Path> {
        let of_message = || self.parts.iter().filter(|(_, path)| path.value == 0);
        let mut names: Vec<At> = of_message()
            .filter(|(_, path)| is_at(path, key))
            .map(|(at, _)| *at)
            .collect();
        names.sort();
        let function = |at: &At| {
            let module = self.code.program.module(at.file)?;
            Some((at.file, module.function_of(at.node)))
        };
        let own: HashSet<_> = names.iter().filter_map(function).collect();
        let is_here = |at: &At| function(at).is_some_and(|of| own.contains(&of));
        let mut found: HashSet<&Path> = HashSet::new();
        let mut not: HashSet<&Path> = HashSet::new();
        // `remember(message)` may read any field for every message.
        let mut whole: Vec<&Path> = Vec::new();
        for (at, path) in of_message().filter(|(at, _)| is_here(at)) {
            let Some(module) = self.code.program.module(at.file) else {
                continue;
            };
            if is_in_a_branch(module, at.file, at.node, &names) {
                continue;
            }
            if module.tree.is(module.tree.parent(at.node), "arguments") {
                whole.push(path);
            }
            if path.fields.is_empty() || is_on_the_way(path, key) {
                continue;
            }
            match is_prepared(module, at.file, at.node, &names) {
                true => found.insert(path),
                false => not.insert(path),
            };
        }
        found.retain(|path| {
            let holds = |of: &&Path| of != path && path.fields.starts_with(&of.fields);
            !not.contains(path) && !whole.iter().any(holds)
        });
        found
    }
}

/// `const view = getView(message.viewId)` with a `view` that only the branches use.
fn is_prepared(module: &Module<'_>, file: FileId, node: NodeId, names: &[At]) -> bool {
    let tree = &module.tree;
    let mut at = node;
    while !tree.is(at, "variable_declarator") {
        let up = tree.parent(at);
        if up == at || is_function(tree.kind(up)) || tree.kind(up).ends_with("statement") {
            return false;
        }
        at = up;
    }
    let name = tree.child(at, "name").filter(|n| tree.is(*n, "identifier"));
    let key = name.and_then(|name| module.key_of(tree.text(name), name));
    let places = key.map_or(&[][..], |key| module.places_of(key)).iter();
    let mut places = places.filter(|place| Some(**place) != name).peekable();
    places.peek().is_some()
        && places
            .all(|place| is_in_a_branch(module, file, *place, names) || is_guard(module, *place))
}

/// Whether the name of the message decides that this runs: a `case`, or `if (type === "paid")`.
fn is_in_a_branch(module: &Module<'_>, file: FileId, node: NodeId, names: &[At]) -> bool {
    let tree = &module.tree;
    let has_name = |part: Option<NodeId>| {
        part.is_some_and(|part| {
            let (from, to) = tree.span(part);
            names.iter().any(|name| {
                // A place of another file means nothing in this tree.
                name.file == file && {
                    let (start, end) = tree.span(name.node);
                    from <= start && end <= to
                }
            })
        })
    };
    let mut at = node;
    loop {
        let up = tree.parent(at);
        if up == at || is_function(tree.kind(at)) {
            return false;
        }
        match tree.kind(up) {
            "switch_case" if tree.child(up, "value") != Some(at) => {
                let whole = tree.parent(tree.parent(up));
                if has_name(tree.child(whole, "value")) {
                    return true;
                }
            }
            "if_statement" if tree.child(up, "consequence") == Some(at) => {
                let asks = tree.child(up, "condition");
                let is_not = asks.is_some_and(|asks| tree.text(asks).contains('!'));
                if !is_not && has_name(asks) {
                    return true;
                }
            }
            _ => {}
        }
        at = up;
    }
}

/// `if (!view) return;`
fn is_guard(module: &Module<'_>, node: NodeId) -> bool {
    let tree = &module.tree;
    let mut at = node;
    while matches!(
        tree.kind(tree.parent(at)),
        "unary_expression" | "parenthesized_expression" | "binary_expression"
    ) {
        at = tree.parent(at);
    }
    let up = tree.parent(at);
    let leaves = tree
        .child(up, "consequence")
        .filter(|_| tree.is(up, "if_statement") && tree.child(up, "condition") == Some(at));
    leaves.is_some_and(|leaves| {
        let text = tree
            .text(leaves)
            .trim_matches(|c: char| "{}; \n\t".contains(c));
        matches!(text, "return" | "continue" | "break")
    })
}
