//! Texts that stand in a list or a map of the code: `for (const table of TABLES)`,
//! `TABLES.map(({ table }) => ...)`, `TABLE_OF[kind]`.

use std::collections::BTreeSet;

use super::client::text;
use super::clients::Clients;
use crate::client_server::syntax::module::{Binding, Module};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, Value};

/// What runs a function on each item of a list.
const EACH: &[&str] = &[
    "map", "forEach", "flatMap", "filter", "some", "every", "find",
];

/// Every text that the expression at `at` may be, when it is an item of a list or a value of a map
/// that stands in the code.
pub(super) fn texts(program: &Clients<'_, '_>, at: At) -> Option<Vec<String>> {
    let module = program.module(at.file)?;
    let node = module.bare(at.node);
    let at = At { node, ..at };
    if module.tree.is(node, "subscript_expression") {
        let map = module.tree.child(node, "object")?;
        return all(program, items(program, At { node: map, ..at })?, &[]);
    }
    let (list, path) = in_a_loop(module, at).or_else(|| in_a_function(program, at))?;
    all(program, items(program, list)?, &path)
}

fn all<'s>(program: &Clients<'_, 's>, items: Vec<At>, path: &[&'s str]) -> Option<Vec<String>> {
    let of = |item: At| {
        let value = path
            .iter()
            .fold(program.value(item), |v, key| program.member_of(v, key));
        match value {
            Value::Code(at) => text(program, at),
            _ => None,
        }
    };
    let texts: Option<BTreeSet<String>> = items.into_iter().map(of).collect();
    texts
        .filter(|t| !t.is_empty())
        .map(|t| t.into_iter().collect())
}

/// The texts of a type that is made of a value: `(typeof TABLES)[number]`, `keyof typeof MAP`.
pub(super) fn of_type(program: &Clients<'_, '_>, at: At) -> Option<BTreeSet<String>> {
    let tree = &program.module(at.file)?.tree;
    let here = |node| At { node, ..at };
    let is_of_keys = tree.is(at.node, "index_type_query");
    if !is_of_keys && !tree.is(at.node, "lookup_type") {
        return None;
    }
    let mut node = tree.children(at.node).next()?;
    if tree.is(node, "parenthesized_type") {
        node = tree.children(node).next()?;
    }
    let value = tree.is(node, "type_query").then(|| tree.children(node))?;
    let value = here(value.into_iter().next()?);
    if !is_of_keys {
        let texts = all(program, items(program, value)?, &[])?;
        return Some(texts.into_iter().collect());
    }
    let Value::Code(map) = program.value(value) else {
        return None;
    };
    let module = program.module(map.file)?;
    let mut node = module.bare(map.node);
    if module.tree.is(node, "as_expression") {
        node = module.bare(module.tree.children(node).next()?);
    }
    let of = |member| {
        let key = module.tree.child(member, "key")?;
        let is_plain = !module.tree.is(key, "computed_property_name");
        is_plain.then(|| plain_key(module.tree.text(key)).to_string())
    };
    let is_map = module.tree.is(node, "object");
    is_map.then(|| module.tree.children(node).map(of).collect())?
}

/// The items of a list, or the values of an object.
fn items(program: &Clients<'_, '_>, at: At) -> Option<Vec<At>> {
    let module = program.module(at.file)?;
    let node = module.bare(at.node);
    if let Some(function) = module.tree.child(node, "function") {
        let of = *module.arguments(node).first()?;
        return match module.tree.text(function) {
            "Object.values" => items(program, At { node: of, ..at }),
            _ => None,
        };
    }
    let Value::Code(list) = program.value(At { node, ..at }) else {
        return None;
    };
    let module = program.module(list.file)?;
    let tree = &module.tree;
    let mut node = module.bare(list.node);
    while matches!(tree.kind(node), "as_expression" | "satisfies_expression") {
        node = module.bare(tree.children(node).next()?);
    }
    let here = |node| At { node, ..list };
    match tree.kind(node) {
        "array" => {
            let mut items = tree.children(node);
            let is_open = items.any(|item| tree.is(item, "spread_element"));
            (!is_open).then(|| tree.children(node).map(here).collect())
        }
        "object" => {
            let of = |member| tree.is(member, "pair").then(|| tree.child(member, "value"));
            let values = tree.children(node).map(|member| Some(here(of(member)??)));
            values.collect()
        }
        _ => None,
    }
}

/// `for (const table of TABLES)`, `for (const { table } of ORDERS)`, `one.table`
fn in_a_loop<'s>(module: &Module<'s>, at: At) -> Option<(At, Vec<&'s str>)> {
    let tree = &module.tree;
    let mut path: Vec<&'s str> = Vec::new();
    let mut node = at.node;
    while tree.is(node, "member_expression") {
        path.insert(0, tree.text(tree.child(node, "property")?));
        node = module.bare(tree.child(node, "object")?);
    }
    let name = tree.is(node, "identifier").then(|| tree.text(node))?;
    // A name of the same letters inside the loop is another one.
    if !matches!(module.binding(name, node), Some(Binding::Other)) {
        return None;
    }
    let mut inside = node;
    while tree.parent(inside) != inside {
        inside = tree.parent(inside);
        if !tree.is(inside, "for_in_statement") {
            continue;
        }
        let Some(own) = tree
            .child(inside, "left")
            .and_then(|l| key(module, l, name))
        else {
            continue;
        };
        let operator = tree.child(inside, "operator").map(|o| tree.text(o));
        let list = tree
            .child(inside, "right")
            .filter(|_| operator == Some("of"))?;
        path.splice(0..0, own);
        return Some((At { node: list, ..at }, path));
    }
    None
}

/// The key that a pattern takes the name from. `None` when it does not hold the name.
fn key<'s>(module: &Module<'s>, pattern: NodeId, name: &str) -> Option<Option<&'s str>> {
    let tree = &module.tree;
    if tree.text(pattern) == name {
        return Some(None);
    }
    let mut members = tree
        .is(pattern, "object_pattern")
        .then(|| tree.children(pattern))?;
    members.find_map(|member| {
        if tree.text(member) == name {
            return Some(Some(tree.text(member)));
        }
        let value = tree.child(member, "value").map(|v| tree.text(v));
        let key = tree.child(member, "key")?;
        (value == Some(name)).then(|| Some(plain_key(tree.text(key))))
    })
}

/// `TABLES.map((table) => ...)`, `ORDERS.forEach(({ table }) => ...)`
fn in_a_function<'s>(program: &Clients<'_, 's>, at: At) -> Option<(At, Vec<&'s str>)> {
    let Value::Param(file, param) = program.value(at) else {
        return None;
    };
    let tree = &program.module(file)?.tree;
    let list = tree.parent(param.function);
    let call = tree.is(list, "arguments").then(|| tree.parent(list))?;
    let function = tree.child(call, "function")?;
    let is_each = EACH.contains(&tree.text(tree.child(function, "property")?));
    let node = tree.child(function, "object")?;
    (is_each && param.index == 0).then(|| (At { file, node }, param.path.clone()))
}
