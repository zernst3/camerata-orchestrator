//! Rows that a function of the app makes: `insert(toRow(body))`, `insert(result.row)`.
//!
//! Every place where the function gives something back counts. One that is not read makes the whole
//! row one that is not shown.

use super::changes;
use crate::client_server::syntax::module::{is_function, Binding, Module};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, Program, Value};

/// Steps on a list that keep its rows as they are.
const SAME_ROWS: &[&str] = &[
    "filter",
    "slice",
    "sort",
    "reverse",
    "toSorted",
    "toReversed",
];

/// The values that a call gives.
pub(super) fn by_call(program: &Program<'_>, call: At) -> Option<Vec<At>> {
    let module = program.module(call.file)?;
    let tree = &module.tree;
    let function = tree.child(call.node, "function")?;
    let here = |node| At { node, ..call };
    let method = tree.child(function, "property").map(|p| tree.text(p));
    // `lines.map((line) => ({ sku: line.sku }))`, `lines.map(toRow)`
    if let Some("map" | "flatMap") = method {
        let each = program.value(here(*module.arguments(call.node).first()?));
        let Value::Code(each) = each else {
            return None;
        };
        return given_back(program, each);
    }
    if method.is_some_and(|method| SAME_ROWS.contains(&method)) {
        // `rows.filter((row) => { delete row.keep; ... })`
        let each = module.arguments(call.node).into_iter().next();
        let each = each.filter(|each| method == Some("filter") && is_function(tree.kind(*each)));
        if each.is_some_and(|each| !changes::leaves_each(module, each)) {
            return None;
        }
        return Some(vec![here(tree.child(function, "object")?)]);
    }
    given_back(program, program.callee(call)?)
}

fn given_back(program: &Program<'_>, function: At) -> Option<Vec<At>> {
    let all = program.returns(function);
    (!all.is_empty()).then_some(all)
}

/// `result.row`: the field in every object that the call behind `result` gives.
pub(super) fn field(program: &Program<'_>, at: At) -> Option<Vec<At>> {
    let tree = &program.module(at.file)?.tree;
    let object = tree.child(at.node, "object")?;
    let key = tree.text(tree.child(at.node, "property")?);
    in_each(program, At { node: object, ..at }, key)
}

/// `const { row } = toRow(body)`: the same for a name that is taken out of it.
pub(super) fn taken_out(program: &Program<'_>, name: At) -> Option<Vec<At>> {
    let module = program.module(name.file)?;
    let binding = module.binding(module.tree.text(name.node), name.node)?;
    let Binding::Taken { from, path } = binding else {
        return None;
    };
    let [key] = path.as_slice() else {
        return None;
    };
    in_each(
        program,
        At {
            node: *from,
            ..name
        },
        key,
    )
}

/// The field `key` of each object that the expression at `at` may be.
fn in_each(program: &Program<'_>, at: At, key: &str) -> Option<Vec<At>> {
    let module = program.module(at.file)?;
    let call = match program.value(At {
        node: module.bare(at.node),
        ..at
    }) {
        Value::Code(call) => call,
        _ => at,
    };
    let call = At {
        node: program.module(call.file)?.bare(call.node),
        ..call
    };
    if program.kind(call) != "call_expression" {
        return None;
    }
    let mut found = Vec::new();
    for one in given_back(program, program.callee(call)?)? {
        let Value::Code(object) = program.value(one) else {
            return None;
        };
        let tree = &program.module(object.file)?.tree;
        if !tree.is(object.node, "object") {
            return None;
        }
        let here = |node: NodeId| At { node, ..object };
        for member in tree.children(object.node) {
            match tree.kind(member) {
                "pair" if plain_key(tree.text(tree.child(member, "key")?)) == key => {
                    found.push(here(tree.child(member, "value")?));
                }
                "shorthand_property_identifier" if tree.text(member) == key => {
                    found.push(here(member));
                }
                // `...rest` may hold it.
                "spread_element" => return None,
                _ => {}
            }
        }
    }
    (!found.is_empty()).then_some(found)
}

/// What a copy is made from.
pub(super) struct Copied {
    pub(super) of: Vec<At>,
    /// Whether the code leaves out some of the names, and does not show which.
    pub(super) by_name: bool,
}

impl Copied {
    fn whole(of: Vec<At>) -> Self {
        Copied { of, by_name: false }
    }
}

/// What a call copies the names of: `structuredClone(row)`, `Object.assign({}, row, more)`,
/// `Object.fromEntries(Object.entries(row).filter(...))`.
pub(super) fn copied(program: &Program<'_>, call: At) -> Option<Copied> {
    let module = program.module(call.file)?;
    let tree = &module.tree;
    let here = |node| At { node, ..call };
    let arguments = module.arguments(call.node);
    match tree.text(tree.child(call.node, "function")?) {
        "structuredClone" => Some(Copied::whole(vec![here(*arguments.first()?)])),
        "Object.assign" => Some(Copied::whole(arguments.into_iter().map(here).collect())),
        "Object.fromEntries" => {
            let mut at = module.bare(*arguments.first()?);
            let mut by_name = false;
            loop {
                let function = tree.child(at, "function")?;
                if tree.text(function) == "Object.entries" {
                    let of = vec![here(*module.arguments(at).first()?)];
                    return Some(Copied { of, by_name });
                }
                let method = tree.text(tree.child(function, "property")?);
                let keeps = match method {
                    "filter" => {
                        by_name |= asks_for_keys(module, *module.arguments(at).first()?);
                        true
                    }
                    // `.map(([key, value]) => [key, value ?? null])`
                    "map" => {
                        let each = tree.text(*module.arguments(at).first()?);
                        let key = each.strip_prefix("([").and_then(|e| e.split(',').next());
                        key.is_some_and(|key| each.contains(&format!("=> [{key},")))
                    }
                    _ => false,
                };
                if !keeps {
                    return None;
                }
                at = module.bare(tree.child(function, "object")?);
            }
        }
        _ => None,
    }
}

/// Whether a filter of `[key, value]` pairs may look at the key.
fn asks_for_keys(module: &Module<'_>, function: NodeId) -> bool {
    let tree = &module.tree;
    if !is_function(tree.kind(function)) {
        return true;
    }
    let single = tree.child(function, "parameter");
    let list = || tree.children(tree.child(function, "parameters")?).next();
    let Some(first) = single.or_else(list) else {
        return false;
    };
    let pair = tree.child(first, "pattern").unwrap_or(first);
    if !tree.is(pair, "array_pattern") {
        return !tree.is(pair, "identifier") || tree.text(function).contains("[0]");
    }
    // `([, value]) => value`
    let is_left_out = tree
        .text(pair)
        .trim_start_matches('[')
        .trim_start()
        .starts_with(',');
    let key = tree.children(pair).next().filter(|_| !is_left_out);
    let Some(key) = key else { return false };
    let (uses, _) = module.uses_of(tree.text(key), key, 1_000);
    !tree.is(key, "identifier") || !uses.is_empty()
}
