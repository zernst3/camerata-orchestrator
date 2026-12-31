//! `if (!order.id) return;` at the start of a function: without the field it does nothing.
//!
//! When nobody gives such a field, no message is ever handled. That is as sure as a field that
//! the code fails without, though the code asks for it.

use std::collections::HashSet;

use super::taken::{is_log, parameters};
use crate::client_server::syntax::module::{is_function, Module};
use crate::client_server::syntax::tree::NodeId;

/// Whether the function around `asked` ends without having done anything when `asked`, a part of
/// its message, isn't there.
pub(super) fn is_a_way_out(module: &Module<'_>, asked: NodeId) -> bool {
    ends_without(module, asked).unwrap_or(false)
}

fn ends_without(module: &Module<'_>, asked: NodeId) -> Option<bool> {
    let tree = &module.tree;
    let way_out = condition_around(module, asked)?;
    let body = tree.parent(way_out);
    let function = tree.parent(body);
    let is_whole_body = tree.is(body, "statement_block") && is_function(tree.kind(function));
    is_whole_body.then_some(())?;
    let mut names: HashSet<&str> = HashSet::new();
    for parameter in parameters(module, function) {
        names.extend(names_made(module, parameter));
    }
    let lines: Vec<NodeId> = tree
        .children(body)
        .filter(|line| !tree.is(*line, "comment"))
        .collect();
    let at = lines.iter().position(|line| *line == way_out)?;
    for line in &lines[..at] {
        does_nothing(module, *line, &names).then_some(())?;
        if matches!(
            tree.kind(*line),
            "lexical_declaration" | "variable_declaration"
        ) {
            let made = tree.children(*line);
            let made = made.filter_map(|made| tree.child(made, "name"));
            names.extend(made.flat_map(|name| names_made(module, name)));
        }
    }
    let root = tree
        .subtree(asked)
        .find(|node| tree.is(*node, "identifier"))?;
    // What is done with a message is worth nothing when it is only written down.
    let mut rest = lines[at + 1..].iter();
    let does_something = rest.any(|line| !does_nothing(module, *line, &names));
    Some(names.contains(tree.text(root)) && does_something)
}

/// The `if` whose condition is true when `asked` is missing, and which then only leaves.
fn condition_around(module: &Module<'_>, asked: NodeId) -> Option<NodeId> {
    let tree = &module.tree;
    let mut node = asked;
    let mut is_type = false;
    // Whether what stands at `node` is true without the field.
    let mut is_true = false;
    loop {
        let up = tree.parent(node);
        if up == node {
            return None;
        }
        let operator = tree.child(up, "operator").map_or("", |o| tree.text(o));
        match tree.kind(up) {
            "parenthesized_expression" => {}
            "unary_expression" if operator == "!" && !is_type => is_true = !is_true,
            "unary_expression" if operator == "typeof" && node == asked => is_type = true,
            "binary_expression" if operator == "||" && is_true => {}
            "binary_expression" if matches!(operator, "==" | "===") && !is_true => {
                let sides = [tree.child(up, "left"), tree.child(up, "right")];
                let other = sides.into_iter().flatten().find(|side| *side != node)?;
                is_true = match (is_type, operator, tree.text(other)) {
                    (true, _, text) => text.trim_matches(['"', '\'', '`']) == "undefined",
                    (false, _, "undefined") | (false, "==", "null") => true,
                    _ => false,
                };
                is_type = false;
                is_true.then_some(())?;
            }
            // `typeof order.id !== "string"`
            "binary_expression" if matches!(operator, "!=" | "!==") && is_type => {
                let other = tree.child(up, "right")?;
                let is_it = tree.text(other).contains("undefined");
                (tree.is(other, "string") && !is_it).then_some(())?;
                (is_true, is_type) = (true, false);
            }
            "if_statement" => {
                let is_condition = tree.child(up, "condition") == Some(node);
                let leaves = tree.child(up, "alternative").is_none()
                    && leaves(module, tree.child(up, "consequence")?);
                return (is_condition && is_true && leaves).then_some(up);
            }
            _ => return None,
        }
        node = up;
    }
}

/// `return;`, `{ log.warn("no id"); return callback({ error: "no id" }); }`
fn leaves(module: &Module<'_>, line: NodeId) -> bool {
    let tree = &module.tree;
    match tree.kind(line) {
        "return_statement" => {
            let mut given = tree
                .children(line)
                .filter(|node| !tree.is(*node, "comment"));
            given.all(|given| is_plain(module, given) || is_told(module, given))
        }
        "throw_statement" => true,
        "statement_block" => {
            let lines: Vec<NodeId> = tree
                .children(line)
                .filter(|line| !tree.is(*line, "comment"))
                .collect();
            let Some((last, before)) = lines.split_last() else {
                return false;
            };
            let is_quiet = |line: &NodeId| {
                tree.is(*line, "expression_statement")
                    && tree.children(*line).all(|what| is_told(module, what))
            };
            !tree.is(*last, "statement_block")
                && leaves(module, *last)
                && before.iter().all(is_quiet)
        }
        _ => false,
    }
}

fn is_plain(module: &Module<'_>, node: NodeId) -> bool {
    let kind = module.tree.kind(node);
    matches!(
        kind,
        "undefined" | "null" | "false" | "true" | "string" | "number"
    )
}

/// `console.log(...)`, `callback({ error: "no id" })`, `socket.emit("failed", "id is missing")`
fn is_told(module: &Module<'_>, node: NodeId) -> bool {
    let tree = &module.tree;
    if tree.is(node, "await_expression") {
        return tree.children(node).all(|inner| is_told(module, inner));
    }
    if !tree.is(node, "call_expression") {
        return false;
    }
    let called = tree.child(node, "function").map_or("", |f| tree.text(f));
    let given = tree.child(node, "arguments").map_or("", |a| tree.text(a));
    writes_down(called) || tells_what_is_wrong(given)
}

/// Whether what is answered says that something is wrong.
pub(in crate::message_ends) fn tells_what_is_wrong(given: &str) -> bool {
    const WORDS: &[&str] = &[
        "bad",
        "denied",
        "err",
        "fail",
        "forbidden",
        "invalid",
        "missing",
        "must",
        "required",
        "unauthor",
    ];
    let given = given.to_lowercase();
    WORDS.iter().any(|word| given.contains(word))
}

/// Whether a line does nothing with what stands in `names`, the parts of the message.
fn does_nothing(module: &Module<'_>, line: NodeId, names: &HashSet<&str>) -> bool {
    let tree = &module.tree;
    let gets_it = |call: NodeId| {
        let called = tree.child(call, "function").map_or("", |f| tree.text(f));
        !writes_down(called)
            && called != "JSON.parse"
            && names_in(module, call).any(|name| names.contains(name))
    };
    let changes = |node: NodeId| {
        matches!(
            tree.kind(node),
            "assignment_expression" | "augmented_assignment_expression" | "update_expression"
        )
    };
    match tree.kind(line) {
        "lexical_declaration" | "variable_declaration" => !tree.subtree(line).any(|node| {
            changes(node)
                || matches!(tree.kind(node), "call_expression" | "new_expression") && gets_it(node)
        }),
        "expression_statement" => tree.children(line).all(|what| {
            let called = tree.child(what, "function").map_or("", |f| tree.text(f));
            tree.is(what, "string") || writes_down(called)
        }),
        "if_statement" => {
            let is_quiet = tree.child(line, "condition").is_some_and(|condition| {
                !tree
                    .subtree(condition)
                    .any(|node| changes(node) || tree.is(node, "call_expression") && gets_it(node))
            });
            let ends = tree
                .child(line, "consequence")
                .is_some_and(|c| leaves(module, c));
            is_quiet && ends && tree.child(line, "alternative").is_none()
        }
        "return_statement" | "empty_statement" => {
            tree.children(line).all(|given| is_plain(module, given))
        }
        _ => false,
    }
}

/// `log.info(order)`, `console.table(order)`
fn writes_down(called: &str) -> bool {
    is_log(called) || called.starts_with("console.")
}

/// The names that a pattern makes, without those that have a value of their own when the message
/// has none: `{ id = 1 }`.
fn names_made<'m>(module: &'m Module<'_>, pattern: NodeId) -> impl Iterator<Item = &'m str> {
    let tree = &module.tree;
    let all = tree.subtree(pattern).filter(move |node| {
        let up = tree.parent(*node);
        let has_its_own = matches!(
            tree.kind(up),
            "assignment_pattern" | "object_assignment_pattern"
        );
        !(has_its_own && *node != pattern)
            && matches!(
                tree.kind(*node),
                "identifier" | "shorthand_property_identifier_pattern"
            )
    });
    all.map(move |node| tree.text(node))
}

fn names_in<'m>(module: &'m Module<'_>, node: NodeId) -> impl Iterator<Item = &'m str> {
    let tree = &module.tree;
    let is_name = move |node: &NodeId| {
        matches!(
            tree.kind(*node),
            "identifier"
                | "shorthand_property_identifier"
                | "shorthand_property_identifier_pattern"
        )
    };
    let all = tree.subtree(node).filter(is_name);
    all.map(move |node| tree.text(node))
}
