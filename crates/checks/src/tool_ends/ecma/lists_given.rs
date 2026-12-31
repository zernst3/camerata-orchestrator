//! The names that callers give a function in a list, which it tries one after the other:
//! `text(args, "time_min", "timeMin")` for `(args, ...keys) => { for (const key of keys) .. }`.

use super::insists::insists;
use super::keys::{given_by_callers, goes_over, Loop};
use super::listed::names;
use super::objects::constant;
use super::roles::Roles;
use crate::client_server::syntax::module::{is_function, Binding, Module};
use crate::client_server::syntax::{At, Program, Value};

/// Functions that hand the list on.
const MAX_CALLS: usize = 5;

/// One list, with the call that writes it.
#[derive(Clone)]
pub(super) struct List {
    pub(super) names: Vec<String>,
    pub(super) by: At,
    /// The code stops at the first name that gives something, so any of them will do.
    pub(super) is_tried: bool,
    /// The code gives up when it finds nothing.
    pub(super) is_needed: bool,
    /// Not every name is shown at `by`.
    pub(super) is_lost: bool,
}

impl List {
    /// One that is written in `call`.
    pub(super) fn of(program: &Program<'_>, call: At, names: Vec<String>) -> Self {
        List {
            names,
            by: call,
            is_tried: true,
            is_needed: gives_up_without(program, call),
            is_lost: false,
        }
    }

    /// One in `call` that is not shown.
    pub(super) fn lost(call: At) -> Self {
        List {
            names: Vec::new(),
            by: call,
            is_tried: false,
            is_needed: false,
            is_lost: true,
        }
    }

    /// The same through one call more.
    pub(super) fn through(mut self, program: &Program<'_>, call: At) -> Self {
        self.is_needed |= gives_up_without(program, call);
        self
    }
}

/// `const value = text(args, ...keys); if (value === undefined) throw ..`.
fn gives_up_without(program: &Program<'_>, call: At) -> bool {
    let refuses =
        |at| insists(program, at).is_some_and(|(found, _)| found.missing && !found.at_times);
    if refuses(call) {
        return true;
    }
    let Some(module) = program.module(call.file) else {
        return false;
    };
    let tree = &module.tree;
    let up = tree.parent(call.node);
    let name = tree
        .child(up, "name")
        .filter(|name| tree.is(up, "variable_declarator") && tree.is(*name, "identifier"));
    let key = name.and_then(|name| module.key_of(tree.text(name), name));
    let mut places = key.map_or(&[][..], |key| module.places_of(key)).iter();
    places.any(|node| {
        refuses(At {
            node: *node,
            ..call
        })
    })
}

/// Every list that the expression at `at` may be. `None`: one of them is not shown.
pub(super) fn lists<'s>(program: &Program<'s>, roles: &Roles<'_, 's>, at: At) -> Option<Vec<List>> {
    lists_in(program, roles, at, MAX_CALLS)
}

fn lists_in<'s>(
    program: &Program<'s>,
    roles: &Roles<'_, 's>,
    at: At,
    left: usize,
) -> Option<Vec<List>> {
    let left = left.checked_sub(1)?;
    if let Some(names) = names(program, at) {
        return Some(vec![List {
            names,
            by: at,
            is_tried: true,
            is_needed: false,
            is_lost: false,
        }]);
    }
    let module = program.module(at.file)?;
    let tree = &module.tree;
    let here = |node| At { node, ..at };
    let node = module.bare(at.node);
    // `keys.length ? keys : ["id"]`: the others where no name is given.
    if tree.is(node, "ternary_expression") {
        let side = |field| tree.child(node, field).map(here);
        let given = side("consequence")?;
        let condition = tree.text(tree.child(node, "condition")?);
        let is_it = condition.trim_end_matches(" > 0")
            == format!("{}.length", tree.text(module.bare(given.node)));
        let given = lists_in(program, roles, given, left).filter(|_| is_it)?;
        let others = lists_in(program, roles, side("alternative")?, left)?;
        let filled = given.into_iter().flat_map(|list| {
            if list.is_lost || !list.names.is_empty() {
                return vec![list];
            }
            let by = list.by;
            let others = others.iter().cloned();
            let is_needed = list.is_needed;
            let others = others.map(|other| List {
                by,
                is_needed,
                ..other
            });
            others.collect()
        });
        return Some(filled.collect());
    }
    let name = tree.is(node, "identifier").then(|| tree.text(node))?;
    let (param, is_rest) = match module.binding_at(module.key_of(name, node)?)? {
        Binding::Param(param) if param.path.is_empty() => (param, false),
        Binding::Rest(param) => (param, true),
        _ => return None,
    };
    let function = here(param.function);
    let mut found = Vec::new();
    for call in roles.callers_of(function) {
        // A function that calls itself says nothing new.
        if program.module(call.file)?.function_of(call.node) == Some(function.node)
            && call.file == function.file
        {
            continue;
        }
        if is_rest {
            let rest = rest_of(program, roles, *call, param.index, left);
            found.extend(rest.unwrap_or_else(|| vec![List::lost(*call)]));
            continue;
        }
        let given = program.module(call.file)?.arguments(call.node);
        let given = given.get(param.index).map(|node| At {
            node: *node,
            ..*call
        });
        let given = given.or(param.default.map(here));
        let by = |list: List| {
            let by = if Some(list.by) == given {
                *call
            } else {
                list.by
            };
            List { by, ..list }.through(program, *call)
        };
        let lists = given.and_then(|given| lists_in(program, roles, given, left));
        let lists = lists.unwrap_or_else(|| vec![List::lost(*call)]);
        found.extend(lists.into_iter().map(by));
    }
    Some(found)
}

/// The names of `lists` in a loop that goes over them.
pub(super) fn each_of(module: &Module<'_>, each: Loop, lists: Vec<List>) -> Vec<List> {
    let tree = &module.tree;
    let stops = tree.child(each.around, "body").is_some_and(|body| {
        let mut inner = tree.subtree_without(body, is_function);
        inner.any(|node| matches!(tree.kind(node), "return_statement" | "break_statement"))
    });
    // `for (..) { .. return value; } throw ..`.
    let up = tree.parent(each.around);
    let mut after = tree.children(up).skip_while(|node| *node != each.around);
    let refuses = after.nth(1).is_some_and(|n| tree.is(n, "throw_statement"));
    let each = lists.into_iter().map(|list| List {
        is_tried: list.is_tried && stops,
        is_needed: list.is_needed || (stops && refuses),
        ..list
    });
    each.collect()
}

/// What `call` gives for `...keys`, which stands at `index`.
fn rest_of<'s>(
    program: &Program<'s>,
    roles: &Roles<'_, 's>,
    call: At,
    index: usize,
    left: usize,
) -> Option<Vec<List>> {
    let module = program.module(call.file)?;
    let mut found = vec![List::of(program, call, Vec::new())];
    for node in module.arguments(call.node).into_iter().skip(index) {
        let at = At { node, ..call };
        let is_spread = module.tree.is(node, "spread_element");
        if let Some(name) = constant(program, at).filter(|_| !is_spread) {
            for list in &mut found {
                list.names.push(name.clone());
            }
            continue;
        }
        let inner = if is_spread {
            let node = module.tree.children(node).next()?;
            lists_in(program, roles, At { node, ..call }, left)?
        } else if let Some(each) = goes_over(module, at) {
            // Each name of a loop, one after the other.
            each_of(module, each, lists_in(program, roles, each.over, left)?)
        } else {
            let Value::Param(file, param) = program.value(at) else {
                return None;
            };
            let function = At {
                file,
                node: param.function,
            };
            let is_plain = param.path.is_empty();
            is_plain.then(|| given_by_callers(program, roles, function, &param, left))??
        };
        let is_written_here = |by: At| {
            by.file == call.file && {
                let (start, end) = module.tree.span(call.node);
                let (from, to) = module.tree.span(by.node);
                start <= from && to <= end
            }
        };
        let longer = found.iter().flat_map(|list| {
            inner.iter().map(|more| List {
                is_tried: list.is_tried && more.is_tried,
                is_needed: list.is_needed || more.is_needed,
                is_lost: list.is_lost || more.is_lost,
                names: list.names.iter().chain(&more.names).cloned().collect(),
                by: if is_written_here(more.by) {
                    list.by
                } else {
                    more.by
                },
            })
        });
        found = longer.collect();
    }
    Some(found)
}
