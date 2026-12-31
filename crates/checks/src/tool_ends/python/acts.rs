//! One tool for several actions: a field of the arguments picks the function out of a table that is
//! shown, `ACTIONS[args["action"]](args)`. Which one runs is open, so each of them counts.

use std::collections::{BTreeSet, HashMap};

use super::dicts::{dict, function, members};
use super::flow::Flow;
use super::roles::Role;
use crate::client_server::syntax::{At, FileId};
use crate::extract::python_program::{Bound, Value};

/// Names and tables followed from one call.
const MAX_STEPS: usize = 8;
/// Functions that call one another through such tables.
const MAX_ROUNDS: usize = 4;

/// Calls, each with the functions that it may run.
pub(super) type Acts = HashMap<At, Vec<At>>;

/// Find them, and tell the functions what they are given. Files with such functions join `files`.
pub(super) fn read(flow: &Flow<'_, '_, '_>, files: &mut BTreeSet<FileId>) -> Acts {
    let program = flow.program;
    let mut found = Acts::new();
    for _ in 0..MAX_ROUNDS {
        let mut runs = Vec::new();
        for file in files.clone() {
            let Some(tree) = program.tree(file) else {
                continue;
            };
            for node in tree.subtree(tree.root()).filter(|n| tree.is(*n, "call")) {
                let call = At { file, node };
                if found.contains_key(&call) || !is_given_the_arguments(flow, call) {
                    continue;
                }
                let Some(functions) = functions(flow, call) else {
                    continue;
                };
                // Code for every tool picks by something else than an action.
                let names = flow.names(call);
                if names.listed().is_none() {
                    continue;
                }
                for function in &functions {
                    flow.hand(*function, &names);
                    runs.push((call, *function));
                    files.insert(function.file);
                }
                found.insert(call, functions);
            }
        }
        if runs.is_empty() {
            break;
        }
        flow.roles.hand(&runs);
    }
    found
}

fn is_given_the_arguments(flow: &Flow<'_, '_, '_>, call: At) -> bool {
    let arguments = flow.program.arguments(call);
    arguments.iter().any(|a| {
        let node = a.value;
        matches!(flow.roles.of(At { node, ..call }), Some(Role::Args(_)))
    })
}

/// What a call may run, when all of it stands in one table.
fn functions(flow: &Flow<'_, '_, '_>, call: At) -> Option<Vec<At>> {
    let program = flow.program;
    if program.callee(call).is_some() {
        return None;
    }
    let held = items(flow, program.child(call, "function")?, MAX_STEPS)?;
    let functions = held.into_iter().map(|at| function(program, at));
    functions
        .collect::<Option<Vec<At>>>()
        .filter(|all| !all.is_empty())
}

/// Everything that `at` may be, taken from a table by a key that is not written out.
fn items(flow: &Flow<'_, '_, '_>, at: At, left: usize) -> Option<Vec<At>> {
    let program = flow.program;
    let left = left.checked_sub(1)?;
    let of_table = |table: At| {
        let held = members(program, dict(program, table)?);
        held.whole
            .then(|| held.list.into_iter().map(|(_, at)| at).collect::<Vec<_>>())
    };
    match program.kind(at) {
        "parenthesized_expression" => {
            let inner = program.tree(at.file)?.children(at.node).next()?;
            items(flow, At { node: inner, ..at }, left)
        }
        "subscript" => {
            let is_field = is_of_a_field(flow, program.child(at, "subscript")?, left);
            of_table(program.child(at, "value").filter(|_| is_field)?)
        }
        "call" => {
            let callee = program.child(at, "function")?;
            if program.source(program.child(callee, "attribute")?) != "get" {
                return None;
            }
            let arguments = program.arguments(at);
            let mut given = arguments.iter().map(|a| At {
                node: a.value,
                ..at
            });
            let is_field = given
                .next()
                .is_some_and(|key| is_of_a_field(flow, key, left));
            let other = given.next();
            let mut found = of_table(program.child(callee, "object").filter(|_| is_field)?)?;
            found.extend(other.filter(|other| program.source(*other) != "None"));
            Some(found)
        }
        "attribute" => {
            let key = program.source(program.child(at, "attribute")?);
            let held = items(flow, program.child(at, "object")?, left)?;
            let under = held
                .into_iter()
                .map(|one| match program.attribute(one, key) {
                    Value::Code(code) => Some(code),
                    _ => None,
                });
            under.collect()
        }
        "identifier" => {
            let bound = program.bound(at.file, program.name_at(at)?);
            match bound {
                [Bound::Value(value)] => items(flow, At { node: *value, ..at }, left),
                [Bound::Other(name)] => {
                    // `run, is_quiet = ACTIONS[action]`.
                    let tree = program.tree(at.file)?;
                    let pattern = tree.parent(*name);
                    let around = tree.parent(pattern);
                    let is_pattern = matches!(tree.kind(pattern), "pattern_list" | "tuple_pattern")
                        && tree.is(around, "assignment");
                    let value = tree.child(around, "right").filter(|_| is_pattern)?;
                    let index = tree.children(pattern).position(|n| n == *name)?;
                    let held = items(flow, At { node: value, ..at }, left)?.into_iter();
                    let parts = held.map(|one| {
                        let tree = program.tree(one.file)?;
                        let node = tree.children(one.node).nth(index)?;
                        tree.is(one.node, "tuple").then_some(At { node, ..one })
                    });
                    parts.collect()
                }
                _ => None,
            }
        }
        _ => None,
    }
}

/// Whether a key comes from a field of the arguments, and not from the name of the tool.
fn is_of_a_field(flow: &Flow<'_, '_, '_>, key: At, left: usize) -> bool {
    let Some((left, tree)) = left.checked_sub(1).zip(flow.program.tree(key.file)) else {
        return false;
    };
    let places = || tree.subtree(key.node).map(|node| At { node, ..key });
    let is = |at: At, wanted: fn(&Role) -> bool| flow.roles.of(at).is_some_and(|r| wanted(&r));
    if places().any(|at| is(at, |role| matches!(role, Role::Name))) {
        return false;
    }
    places().any(|at| {
        is(at, |role| matches!(role, Role::Field(..)))
            || flow.program.name_at(at).is_some_and(|name| {
                matches!(flow.program.bound(at.file, name), [Bound::Value(value)]
                    if is_of_a_field(flow, At { node: *value, ..at }, left))
            })
    })
}
