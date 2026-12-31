//! Names that are asked one by one or all at once, and what the code does with those that are
//! missing: `missing = [key for key in REQUIRED if key not in args]`, `REQUIRED - args.keys()`.

use super::dicts::bare;
use super::flow::operator;
use super::listed::names;
use super::roles::{operands, Role, Roles};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::At;
use crate::extract::python_program::{Bound, PythonProgram};

/// A condition that says whether one of the names is missing, and whether it holds then.
pub(super) type Said = (NodeId, bool);

/// The conditions that say for all names what the one at `at` says for each, inside a list or a
/// generator. `truth`: whether it holds for a missing name.
pub(super) fn said_for_all(program: &PythonProgram<'_>, at: At, truth: bool) -> Vec<Said> {
    said(program, at, truth).unwrap_or_default()
}

fn said(program: &PythonProgram<'_>, at: At, truth: bool) -> Option<Vec<Said>> {
    let tree = program.tree(at.file)?;
    let up = tree.parent(at.node);
    let is_filter = tree.is(up, "if_clause");
    let around = if is_filter { tree.parent(up) } else { up };
    let is_known = match tree.kind(around) {
        "list_comprehension" | "set_comprehension" | "generator_expression" => {
            is_filter || tree.field(at.node) == "body"
        }
        _ => false,
    };
    // A second loop or a second condition says something else as well.
    let clauses = tree
        .children(around)
        .filter(|n| matches!(tree.kind(*n), "for_in_clause" | "if_clause"));
    if !is_known || clauses.count() != 1 + usize::from(is_filter) {
        return None;
    }
    // `any(..)` and `next(..)` have the generator, or a list in brackets of their own.
    let list = tree.parent(around);
    let call = if tree.is(list, "argument_list") {
        tree.parent(list)
    } else {
        list
    };
    let called = tree
        .child(call, "function")
        .filter(|_| tree.is(call, "call"))
        .map(|f| tree.text(f));
    let here = |node| At { node, ..at };
    match (called, is_filter) {
        (Some("any"), false) => truth.then(|| places(program, here(call), true)),
        (Some("all"), false) => (!truth).then(|| places(program, here(call), false)),
        (Some("next" | "any"), true) => truth.then(|| places(program, here(call), true)),
        (Some("list" | "set" | "tuple" | "sorted"), true) => {
            truth.then(|| places(program, here(call), true))
        }
        (_, true) if !tree.is(around, "generator_expression") => {
            truth.then(|| places(program, here(around), true))
        }
        _ => None,
    }
}

/// Where the value at `at` is asked, by itself or under the name it gets.
fn places(program: &PythonProgram<'_>, at: At, truth: bool) -> Vec<Said> {
    let Some(tree) = program.tree(at.file) else {
        return Vec::new();
    };
    let up = tree.parent(at.node);
    let mut found = vec![at.node];
    let is_named = tree.is(up, "assignment") && tree.field(at.node) == "right";
    if let Some(left) = tree.child(up, "left").filter(|_| is_named) {
        let name = program.name_at(At { node: left, ..at });
        let is_only =
            |name| matches!(program.bound(at.file, name), [Bound::Value(node)] if *node == at.node);
        let Some(name) = name.filter(|name| is_only(*name)) else {
            return Vec::new();
        };
        found = program
            .places(at.file, name)
            .filter(|n| *n != left)
            .collect();
    }
    let said = found.into_iter().filter_map(|node| {
        // `len(missing) > 0`.
        let list = tree.parent(node);
        let call = tree.parent(list);
        let is_length = tree.is(list, "argument_list")
            && tree.child(call, "function").map(|f| tree.text(f)) == Some("len");
        if !is_length {
            return Some((node, truth));
        }
        let up = tree.parent(call);
        if !tree.is(up, "comparison_operator") {
            return Some((call, truth));
        }
        let sides = operands(tree, up);
        let last = sides.last().map_or("", |side| tree.text(*side));
        match (operator(tree, up).as_str(), last) {
            (">" | "!=", "0") | (">=", "1") => Some((up, truth)),
            ("==", "0") | ("<", "1") => Some((up, !truth)),
            _ => None,
        }
    });
    said.collect()
}

/// The names that are asked all at once where the arguments of a tool stand at `at`, and the
/// conditions that say whether one is missing: `REQUIRED - args.keys()`,
/// `REQUIRED.issubset(args)`, `REQUIRED <= set(args)`.
pub(super) fn all_at_once(
    program: &PythonProgram<'_>,
    roles: &Roles<'_, '_>,
    at: At,
) -> Option<(Vec<String>, Vec<Said>)> {
    if !matches!(roles.of(at)?, Role::Args(_)) {
        return None;
    }
    let tree = program.tree(at.file)?;
    let here = |node| At { node, ..at };
    let mut keys = at.node;
    // `args.keys()`, `set(args)`, `set(args.keys())`.
    for _ in 0..2 {
        let up = tree.parent(keys);
        let call = tree.parent(up);
        if !tree.is(call, "call") {
            break;
        }
        let callee = tree.child(call, "function").map_or("", |f| tree.text(f));
        let is_keys = tree.is(up, "attribute")
            && tree.child(up, "attribute").map(|a| tree.text(a)) == Some("keys");
        let is_set = tree.is(up, "argument_list") && matches!(callee, "set" | "frozenset");
        if !is_keys && !is_set {
            break;
        }
        keys = call;
    }
    let up = tree.parent(keys);
    let listed = |node| names(program, bare(program, here(node)));
    match tree.kind(up) {
        "binary_operator" if tree.field(keys) == "right" => {
            let is_less = tree.child(up, "operator").map(|o| tree.text(o)) == Some("-");
            let names = listed(tree.child(up, "left").filter(|_| is_less)?)?;
            Some((names, places(program, here(up), true)))
        }
        "comparison_operator" => {
            let sides = operands(tree, up);
            let [left, right] = sides.as_slice() else {
                return None;
            };
            let names = match operator(tree, up).as_str() {
                "<=" if *right == keys => listed(*left)?,
                ">=" if *left == keys => listed(*right)?,
                _ => return None,
            };
            Some((names, vec![(up, false)]))
        }
        "argument_list" => {
            let call = tree.parent(up);
            let method = tree.child(call, "function")?;
            let names = listed(tree.child(method, "object")?)?;
            match tree.text(tree.child(method, "attribute")?) {
                "difference" => Some((names, places(program, here(call), true))),
                "issubset" => Some((names, places(program, here(call), false))),
                _ => None,
            }
        }
        _ => None,
    }
}
