//! Fields that are read by a name which stands elsewhere: `args[key]` in a function that is called
//! with the name, in a loop over some names, or with a constant for the name.

use super::listed::{names, names_of_entries};
use super::needs::need;
use super::objects::constant;
use super::roles::{Role, Roles};
use crate::client_server::syntax::module::{Binding, Module, Param};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{At, Program, Value};
use crate::tool_ends::form::Need;

/// One field that is read so.
pub(super) struct Named {
    pub(super) key: String,
    /// Where its name stands: the call, or the place that reads it in a loop.
    pub(super) by: At,
    pub(super) need: Need,
}

/// The fields that `args[key]` at `at` reads, each with who names it. `None`: the key is not named
/// so, or not every name is shown.
pub(super) fn named_elsewhere<'s>(
    program: &Program<'s>,
    roles: &Roles<'_, 's>,
    module: &Module<'s>,
    at: At,
) -> Option<Vec<Named>> {
    let tree = &module.tree;
    if !tree.is(at.node, "subscript_expression") {
        return None;
    }
    let here = |node| At { node, ..at };
    let index = module.bare(tree.child(at.node, "index")?);
    let on = here(tree.child(at.node, "object")?);
    if tree.is(index, "string") || !matches!(roles.of(on), Some(Role::Args(_))) {
        return None;
    }
    // `args[ID_FIELD]`.
    if let Some(key) = constant(program, here(index)) {
        let need = need_under_a_name(program, at, &key).unwrap_or(Need::Copes);
        return Some(vec![Named { key, by: at, need }]);
    }
    if !tree.is(index, "identifier") {
        return None;
    }
    let here_needs = need_under_a_name(program, at, tree.text(index));
    let name = module.key_of(tree.text(index), index)?;
    let named = |key: String, by| {
        // The function gives the value back, and its caller says how much it is needed. What
        // nobody uses is only looked at.
        let need = here_needs.or_else(|| need_under_a_name(program, by, &key));
        let need = need.unwrap_or(Need::Copes);
        Named { key, by, need }
    };
    let all: Vec<Named> = match module.binding_at(name)? {
        Binding::Param(param) if param.path.is_empty() => {
            let function = here(param.function);
            if let Some(keys) = of_a_callback(program, module, function, param.index) {
                keys.into_iter().map(|key| named(key, at)).collect()
            } else {
                let given = given_by_callers(program, roles, function, param, MAX_CALLS)?;
                given.into_iter().map(|(key, by)| named(key, by)).collect()
            }
        }
        Binding::Other => {
            let keys = of_a_loop(program, module, here(index))?.into_iter();
            keys.map(|key| named(key, at)).collect()
        }
        _ => return None,
    };
    (!all.is_empty()).then_some(all)
}

/// Functions that hand the name on: `maybe(args, "page")` calls `text(args, key)`.
const MAX_CALLS: usize = 3;

/// The texts that callers give the parameter `param` of `function`, each with the call that writes
/// it. `None`: one of them is not shown.
fn given_by_callers<'s>(
    program: &Program<'s>,
    roles: &Roles<'_, 's>,
    function: At,
    param: &Param<'s>,
    left: usize,
) -> Option<Vec<(String, At)>> {
    let left = left.checked_sub(1)?;
    let mut found = Vec::new();
    for call in roles.callers_of(function) {
        let module = program.module(call.file)?;
        let node = module.arguments(call.node).get(param.index).copied();
        let node = node.map(|node| At { node, ..*call });
        let default = param.default.map(|node| At { node, ..function });
        let at = node.or(default)?;
        if let Some(key) = constant(program, at) {
            found.push((key, *call));
            continue;
        }
        let at = At {
            node: module.bare(at.node),
            ..at
        };
        if let Some(keys) = of_a_loop(program, module, at) {
            found.extend(keys.into_iter().map(|key| (key, *call)));
            continue;
        }
        let Value::Param(file, outer) = program.value(at) else {
            return None;
        };
        let around = At {
            file,
            node: outer.function,
        };
        // A function that calls itself says nothing new.
        if around == function && outer.index == param.index {
            continue;
        }
        if !outer.path.is_empty() {
            return None;
        }
        found.extend(given_by_callers(program, roles, around, &outer, left)?);
    }
    Some(found)
}

/// The texts that a loop gives the name at `at` one by one: `for (const key of ["page", "size"])`,
/// `["page", "size"].forEach((key) => ..)`.
pub(super) fn of_a_loop(program: &Program<'_>, module: &Module<'_>, at: At) -> Option<Vec<String>> {
    let tree = &module.tree;
    let here = |node| At { node, ..at };
    let name = module.key_of(tree.text(at.node), at.node)?;
    match module.binding_at(name)? {
        Binding::Param(param) if param.path.is_empty() => {
            return of_a_callback(program, module, here(param.function), param.index);
        }
        Binding::Other => {}
        _ => return None,
    }
    let mut around = at.node;
    while !tree.is(around, "for_in_statement") || !is_loop_of(module, around, name.1) {
        let up = tree.parent(around);
        if up == around {
            return None;
        }
        around = up;
    }
    let is_of = tree.child(around, "operator").map(|o| tree.text(o)) == Some("of");
    let over = here(tree.child(around, "right").filter(|_| is_of)?);
    let is_pair = tree
        .child(around, "left")
        .is_some_and(|left| tree.is(left, "array_pattern"));
    match is_pair {
        true => names_of_entries(program, over),
        false => names(program, over),
    }
}

/// How much the value at `at` is needed, there or under the name it gets.
fn need_under_a_name(program: &Program<'_>, at: At, key: &str) -> Option<Need> {
    if let Some(need) = need(program, at, key) {
        return Some(need);
    }
    let module = program.module(at.file)?;
    let tree = &module.tree;
    let mut up = tree.parent(at.node);
    while matches!(
        tree.kind(up),
        "as_expression" | "parenthesized_expression" | "non_null_expression"
    ) {
        up = tree.parent(up);
    }
    let name = tree
        .child(up, "name")
        .filter(|_| tree.is(up, "variable_declarator"))?;
    let name = Some(name).filter(|name| tree.is(*name, "identifier"))?;
    let places = module
        .places_of(module.key_of(tree.text(name), name)?)
        .iter();
    let needs = places.filter_map(|node| need(program, At { node: *node, ..at }, key));
    // Code that checks it once can do without it.
    needs.reduce(
        |one, other| match one == Need::Copes || other == Need::Copes {
            true => Need::Copes,
            false => one.max(other),
        },
    )
}

fn is_loop_of(module: &Module<'_>, each: NodeId, name: &str) -> bool {
    let tree = &module.tree;
    let left = tree.child(each, "left");
    // The first one of `[key, column]`.
    let left = left.and_then(|left| match tree.is(left, "array_pattern") {
        true => tree.children(left).next(),
        false => Some(left),
    });
    left.is_some_and(|left| tree.text(left) == name)
}

/// The names in `["page", "size"].forEach((key) => ..)`.
fn of_a_callback(
    program: &Program<'_>,
    module: &Module<'_>,
    function: At,
    index: usize,
) -> Option<Vec<String>> {
    let tree = &module.tree;
    let arguments = tree.parent(function.node);
    if index != 0 || !tree.is(arguments, "arguments") {
        return None;
    }
    let callee = tree.child(tree.parent(arguments), "function")?;
    let method = tree.text(tree.child(callee, "property")?);
    let goes_through = [
        "forEach", "map", "filter", "some", "every", "find", "flatMap",
    ];
    let list = tree
        .child(callee, "object")
        .filter(|_| goes_through.contains(&method))?;
    names(
        program,
        At {
            node: list,
            ..function
        },
    )
}
