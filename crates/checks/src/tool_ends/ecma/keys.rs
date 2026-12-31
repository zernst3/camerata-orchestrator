//! Fields that are read by a name which stands elsewhere: `args[key]` in a function that is called
//! with the name, in a loop over some names, or with a constant for the name.

use super::insists::is_mended_later;
use super::left_out::left_out;
use super::listed::{names, names_of_entries};
use super::lists_given::{each_of, lists, List};
use super::needs::need;
use super::objects::constant;
use super::roles::{Role, Roles};
use crate::client_server::syntax::module::{Binding, Module, Param};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{At, Program, Value};
use crate::tool_ends::form::Need;
use crate::tool_ends::left_out::LeftOut;

/// One field that is read so.
pub(super) struct Named {
    pub(super) key: String,
    /// Where its name stands: the call, or the place that reads it in a loop.
    pub(super) by: At,
    pub(super) need: Need,
    /// All names of the list it stands in, when any of them will do.
    pub(super) any_of: Vec<String>,
    /// What the call at `by` gives when the model left the field out, where that is shown.
    pub(super) left_out: Option<LeftOut>,
}

/// The fields whose names stand elsewhere, and the calls that give a name which is not shown.
#[derive(Default)]
pub(super) struct Elsewhere {
    pub(super) named: Vec<Named>,
    pub(super) lost: Vec<At>,
}

/// The fields that `args[key]` at `at` reads, each with who names it. `None`: the key is not named
/// so, or no name is shown.
pub(super) fn named_elsewhere<'s>(
    program: &Program<'s>,
    roles: &Roles<'_, 's>,
    module: &Module<'s>,
    at: At,
) -> Option<Elsewhere> {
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
        let any_of = Vec::new();
        let one = Named {
            key,
            by: at,
            need,
            any_of,
            left_out: None,
        };
        return Some(Elsewhere {
            named: vec![one],
            lost: Vec::new(),
        });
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
        Named {
            key,
            by,
            need,
            any_of: Vec::new(),
            left_out: None,
        }
    };
    let around = module.function_of(at.node).map(here);
    let by_a_function = |by| {
        let around = around.filter(|around| program.callee(by) == Some(*around))?;
        left_out(program, by, around, at)
    };
    let mut lost = Vec::new();
    let mut listed = |lists: Vec<List>| {
        let mut all = Vec::new();
        for List {
            names,
            by,
            is_tried,
            is_needed,
            is_lost,
        } in lists
        {
            if is_lost {
                lost.push(by);
                continue;
            }
            for key in &names {
                let any_of = names.iter().filter(|_| is_tried && names.len() > 1);
                let any_of = any_of.cloned().collect();
                let mut one = named(key.clone(), by);
                if is_needed {
                    one.need = Need::Needed;
                }
                one.left_out = by_a_function(by);
                match one.left_out {
                    Some(LeftOut::Breaks | LeftOut::Refuses) => {
                        let caller = program.module(by.file);
                        let is_mended = caller.is_some_and(|m| is_mended_later(m, by.node));
                        one.need = if is_mended { Need::Copes } else { Need::Needed };
                    }
                    // The function copes, and the caller has nothing in its hands.
                    Some(LeftOut::Nothing) => {
                        let need = need_under_a_name(program, by, key);
                        one.need = need.unwrap_or(Need::Copes);
                    }
                    _ => {}
                }
                all.push(Named { any_of, ..one });
            }
        }
        all
    };
    let all: Vec<Named> = match module.binding_at(name)? {
        Binding::Param(param) if param.path.is_empty() => {
            let function = here(param.function);
            if let Some(keys) = of_a_callback(program, module, function, param.index) {
                keys.into_iter().map(|key| named(key, at)).collect()
            } else {
                listed(given_by_callers(
                    program, roles, function, param, MAX_CALLS,
                )?)
            }
        }
        Binding::Other => match of_a_loop(program, module, here(index)) {
            Some(keys) => keys.into_iter().map(|key| named(key, at)).collect(),
            None => {
                let each = goes_over(module, here(index))?;
                listed(each_of(module, each, lists(program, roles, each.over)?))
            }
        },
        _ => return None,
    };
    // Arguments that the function gets itself: what is no tool call hides nothing of one.
    let own = module.key_of(tree.text(on.node), on.node);
    let own = own.and_then(|own| module.binding_at(own));
    let is_given = matches!(own, Some(Binding::Param(param)) if Some(param.function) == module.function_of(at.node));
    lost.retain(|call| {
        if !is_given {
            return true;
        }
        let arguments = program.module(call.file).map(|m| m.arguments(call.node));
        let mut arguments = arguments.into_iter().flatten();
        arguments.any(|node| roles.of(At { node, ..*call }).is_some())
    });
    lost.sort_unstable();
    lost.dedup();
    (!all.is_empty()).then_some(Elsewhere { named: all, lost })
}

/// Functions that hand the name on: `maybe(args, "page")` calls `text(args, key)`.
const MAX_CALLS: usize = 3;

/// The texts that callers give the parameter `param` of `function`, each with the call that writes
/// it, and with those beside it when it comes out of a list. `None`: one of them is not shown.
pub(super) fn given_by_callers<'s>(
    program: &Program<'s>,
    roles: &Roles<'_, 's>,
    function: At,
    param: &Param<'s>,
    left: usize,
) -> Option<Vec<List>> {
    let left = left.checked_sub(1)?;
    let one = |key: String, call| List::of(program, call, vec![key]);
    let mut found = Vec::new();
    for call in roles.callers_of(function) {
        let module = program.module(call.file)?;
        let node = module.arguments(call.node).get(param.index).copied();
        let node = node.map(|node| At { node, ..*call });
        let default = param.default.map(|node| At { node, ..function });
        let Some(at) = node.or(default) else {
            found.push(List::lost(*call));
            continue;
        };
        if let Some(key) = constant(program, at) {
            found.push(one(key, *call));
            continue;
        }
        let at = At {
            node: module.bare(at.node),
            ..at
        };
        if let Some(keys) = of_a_loop(program, module, at) {
            found.extend(keys.into_iter().map(|key| one(key, *call)));
            continue;
        }
        if let Some(each) = goes_over(module, at) {
            let lists = lists(program, roles, each.over);
            let lists = lists.unwrap_or_else(|| vec![List::lost(*call)]);
            let each = each_of(module, each, lists);
            found.extend(each.into_iter().map(|list| list.through(program, *call)));
            continue;
        }
        let Value::Param(file, outer) = program.value(at) else {
            found.push(List::lost(*call));
            continue;
        };
        let around = At {
            file,
            node: outer.function,
        };
        // A function that calls itself says nothing new.
        if around == function && outer.index == param.index {
            continue;
        }
        let given = given_by_callers(program, roles, around, &outer, left);
        let given = given.filter(|_| outer.path.is_empty());
        let given = given.unwrap_or_else(|| vec![List::lost(*call)]);
        found.extend(given.into_iter().map(|list| list.through(program, *call)));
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
    let (around, over) = loop_of(module, at)?;
    let is_pair = tree
        .child(around, "left")
        .is_some_and(|left| tree.is(left, "array_pattern"));
    match is_pair {
        true => names_of_entries(program, over),
        false => names(program, over),
    }
}

/// A loop over names, and what it goes over.
#[derive(Clone, Copy)]
pub(super) struct Loop {
    pub(super) around: NodeId,
    pub(super) over: At,
}

/// The loop that gives the name at `at` its values, when it does not go over pairs.
pub(super) fn goes_over(module: &Module<'_>, at: At) -> Option<Loop> {
    let tree = &module.tree;
    let name = module.key_of(tree.text(at.node), at.node)?;
    if !matches!(module.binding_at(name)?, Binding::Other) {
        return None;
    }
    let (around, over) = loop_of(module, at)?;
    let left = tree.child(around, "left")?;
    (!tree.is(left, "array_pattern")).then_some(Loop { around, over })
}

/// The loop `for (const key of names)` around the name at `at`, and what it goes over.
fn loop_of(module: &Module<'_>, at: At) -> Option<(NodeId, At)> {
    let tree = &module.tree;
    let name = module.key_of(tree.text(at.node), at.node)?;
    let mut around = at.node;
    while !tree.is(around, "for_in_statement") || !is_loop_of(module, around, name.1) {
        let up = tree.parent(around);
        if up == around {
            return None;
        }
        around = up;
    }
    let is_of = tree.child(around, "operator").map(|o| tree.text(o)) == Some("of");
    let node = tree.child(around, "right").filter(|_| is_of)?;
    Some((around, At { node, ..at }))
}

/// How much the value at `at` is needed, there or under the name it gets.
fn need_under_a_name(program: &Program<'_>, at: At, key: &str) -> Option<Need> {
    if let Some(need) = need(program, at, key) {
        return Some(need);
    }
    let places = under_a_name(program.module(at.file)?, at)?.iter();
    let needs = places.filter_map(|node| need(program, At { node: *node, ..at }, key));
    // Code that checks it once can do without it.
    needs.reduce(
        |one, other| match one == Need::Copes || other == Need::Copes {
            true => Need::Copes,
            false => one.max(other),
        },
    )
}

/// Where the name stands that the value at `at` gets.
pub(super) fn under_a_name<'m>(module: &'m Module<'_>, at: At) -> Option<&'m [NodeId]> {
    let tree = &module.tree;
    let mut up = tree.parent(at.node);
    while matches!(
        tree.kind(up),
        "as_expression" | "parenthesized_expression" | "non_null_expression" | "await_expression"
    ) {
        up = tree.parent(up);
    }
    let name = tree
        .child(up, "name")
        .filter(|_| tree.is(up, "variable_declarator"))?;
    let name = Some(name).filter(|name| tree.is(*name, "identifier"))?;
    Some(module.places_of(module.key_of(tree.text(name), name)?))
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
