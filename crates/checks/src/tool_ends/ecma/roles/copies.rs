//! A copy of all fields of an object under their own names, made field by field.

use super::parameter_name;
use crate::client_server::syntax::module::{is_function, Binding, Module, Scoped};
use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::client_server::syntax::At;

/// Calls followed in `Object.entries(args).filter(..).map(..)`.
const MAX_CALLS: usize = 6;

/// All fields of `from` stand in the copy.
#[derive(Clone, Copy)]
pub(in crate::tool_ends::ecma) struct Copy {
    pub(in crate::tool_ends::ecma) from: At,
    /// Each has the value it had.
    pub(super) is_same: bool,
}

/// What runs once for each field: `for (const [key, value] of Object.entries(from))`,
/// `for (const key in from)` and `Object.keys(from).forEach((key) => ..)`.
struct Pass<'s> {
    from: NodeId,
    value: Option<&'s str>,
}

/// The object whose keys the name at `key` goes through.
pub(in crate::tool_ends::ecma) fn goes_through(module: &Module<'_>, key: NodeId) -> Option<NodeId> {
    pass(module, key).map(|pass| pass.from)
}

fn pass<'s>(module: &Module<'s>, key: NodeId) -> Option<Pass<'s>> {
    let tree = &module.tree;
    if !tree.is(key, "identifier") {
        return None;
    }
    let (scope, name) = module.key_of(tree.text(key), key)?;
    let (pattern, over) = if tree.is(scope, "for_in_statement") {
        let right = module.bare(tree.child(scope, "right")?);
        let pattern = tree.child(scope, "left")?;
        let operator = tree.child(scope, "operator").map(|node| tree.text(node));
        if operator == Some("in") {
            let is_it = tree.text(pattern) == name;
            return is_it.then_some(Pass {
                from: right,
                value: None,
            });
        }
        (pattern, right)
    } else if is_function(tree.kind(scope)) {
        let call = tree.parent(tree.parent(scope));
        let (on, method) = method(module, call)?;
        let is_first = module.arguments(call).first() == Some(&scope);
        if method != "forEach" || !is_first {
            return None;
        }
        (parameter_name(module, scope, 0)?.1, on)
    } else {
        return None;
    };
    let (from, of) = all_of(module, over)?;
    match of {
        "keys" => (tree.text(pattern) == name).then_some(Pass { from, value: None }),
        "entries" => {
            let (key, value) = pair(tree, pattern)?;
            (key == Some(name)).then_some(Pass { from, value })
        }
        _ => None,
    }
}

/// The names in `[key, value]`. `[, value]` has no first one.
fn pair<'s>(tree: &Syntax<'s>, pattern: NodeId) -> Option<(Option<&'s str>, Option<&'s str>)> {
    if !tree.is(pattern, "array_pattern") {
        return None;
    }
    let mut names = tree.children(pattern).map(|node| tree.text(node));
    let is_left_out = tree.text(pattern)[1..].trim_start().starts_with(',');
    let key = if is_left_out { None } else { names.next() };
    Some((key, names.next()))
}

/// `from` and `entries` in `Object.entries(from)`.
fn all_of<'s>(module: &Module<'s>, call: NodeId) -> Option<(NodeId, &'s str)> {
    let (on, method) = method(module, call)?;
    let from = *module.arguments(call).first()?;
    (module.tree.text(on) == "Object").then_some((from, method))
}

/// `on` and `name` in `on.name(..)`.
fn method<'s>(module: &Module<'s>, call: NodeId) -> Option<(NodeId, &'s str)> {
    let tree = &module.tree;
    if !tree.is(call, "call_expression") {
        return None;
    }
    let callee = tree.child(call, "function")?;
    let name = tree.child(callee, "property")?;
    Some((module.bare(tree.child(callee, "object")?), tree.text(name)))
}

/// `copy[key] = value` with the name of the copy at `place`.
pub(in crate::tool_ends::ecma) fn written(module: &Module<'_>, place: At) -> Option<Copy> {
    let tree = &module.tree;
    let part = tree.parent(place.node);
    let set = tree.parent(part);
    let is_set = tree.is(part, "subscript_expression")
        && tree.field(place.node) == "object"
        && tree.is(set, "assignment_expression")
        && tree.field(part) == "left";
    if !is_set {
        return None;
    }
    let key = tree.child(part, "index")?;
    let pass = pass(module, key)?;
    let value = tree.text(module.bare(tree.child(set, "right")?));
    let is_same = match pass.value {
        Some(own) => own == value,
        None => value == format!("{}[{}]", tree.text(pass.from), tree.text(key)),
    };
    let from = At {
        node: pass.from,
        ..place
    };
    Some(Copy { from, is_same })
}

/// The object whose fields fill the one that `name` holds, which was made at `made`.
pub(super) fn filled<'s>(module: &Module<'s>, name: Scoped<'s>, made: At) -> Option<Copy> {
    let is_object = module.tree.is(module.bare(made.node), "object");
    let mut places = module.places_of(name).iter().filter(|_| is_object);
    places.find_map(|node| {
        written(
            module,
            At {
                node: *node,
                ..made
            },
        )
    })
}

/// Whether the object at `place` only gets there what fills it as a whole.
pub(super) fn is_filled_at(module: &Module<'_>, place: At) -> bool {
    let tree = &module.tree;
    let source = || {
        let copy = written(module, place).filter(|copy| copy.is_same)?;
        let name = module.key_of(tree.text(place.node), place.node)?;
        let Binding::Value(made) = module.binding_at(name)? else {
            return None;
        };
        let first = filled(
            module,
            name,
            At {
                node: *made,
                ..place
            },
        )?;
        Some(tree.text(first.from.node) == tree.text(copy.from.node))
    };
    source() == Some(true)
}

/// `Object.fromEntries(entries)`, with `entries` at `at`.
pub(super) fn put_together(module: &Module<'_>, at: At) -> Option<Copy> {
    let tree = &module.tree;
    let mut call = module.bare(at.node);
    let mut is_same = true;
    for _ in 0..MAX_CALLS {
        let (on, name) = method(module, call)?;
        if tree.text(on) == "Object" {
            let (from, of) = all_of(module, call)?;
            let from = At { node: from, ..at };
            return (of == "entries").then_some(Copy { from, is_same });
        }
        let each = *module.arguments(call).first()?;
        if tree.text(each) != "Boolean" {
            let pattern = parameter_name(module, each, 0)?.1;
            let (key, _) = pair(tree, pattern)?;
            let mut inner = tree.subtree(tree.child(each, "body")?);
            match name {
                // One that asks for a name may leave that field out.
                "filter" => {
                    let is_it = |node| tree.is(node, "identifier") && Some(tree.text(node)) == key;
                    if inner.any(is_it) {
                        return None;
                    }
                }
                "map" => {
                    let made = module.bare(tree.child(each, "body")?);
                    let first = tree.children(made).next().map(|node| tree.text(node));
                    if !tree.is(made, "array") || first != key {
                        return None;
                    }
                    is_same = false;
                }
                _ => return None,
            }
        }
        call = on;
    }
    None
}

/// The `Object.fromEntries(..)` that the entries which `call` gives end up in.
pub(in crate::tool_ends::ecma) fn end_of_chain(
    module: &Module<'_>,
    call: NodeId,
) -> Option<NodeId> {
    let tree = &module.tree;
    let mut call = call;
    for _ in 0..MAX_CALLS {
        let up = tree.parent(call);
        let around = tree.parent(up);
        if !tree.is(around, "call_expression") {
            return None;
        }
        if tree.is(up, "arguments") {
            return Some(around);
        }
        call = around;
    }
    None
}

/// The name of the keys in what runs once for each field that `call` gives.
pub(in crate::tool_ends::ecma) fn key_of_pass<'s>(
    module: &Module<'s>,
    call: NodeId,
) -> Option<Scoped<'s>> {
    let tree = &module.tree;
    let up = tree.parent(call);
    let (scope, pattern) = if tree.is(up, "for_in_statement") {
        (up, tree.child(up, "left")?)
    } else {
        let run = *module.arguments(tree.parent(up)).first()?;
        (run, parameter_name(module, run, 0)?.1)
    };
    let mut inner = tree.children(pattern);
    let key = if tree.is(pattern, "identifier") {
        pattern
    } else {
        inner.next()?
    };
    let named = (scope, tree.text(key));
    let is_known = module.binding_at(named).is_some();
    let one = module
        .places_of(named)
        .iter()
        .find(|place| **place != key)
        .copied();
    // No use at all is no copy either.
    (is_known && one.is_some_and(|one| pass(module, one).is_some())).then_some(named)
}
