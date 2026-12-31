//! Whose field is read in a function that many call: `format(args)` in one tool and
//! `format(args.place)` in another.

use std::cell::Cell;

use super::flow::Flow;
use super::roles::{Role, MAX_HELPER_STEPS};
use crate::client_server::syntax::module::{Binding, Module};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::At;
use crate::tool_ends::added::By;

/// Functions followed from the one that reads the field to the code of the tool.
const MAX_CALLERS: usize = 6;
/// Calls looked at for one question. Functions that call one another have endless ways back.
const MAX_CALLS: usize = 500;

/// What is asked, and how much may still be done for it.
struct Question<'a> {
    key: &'a str,
    name: &'a str,
    calls: Cell<usize>,
}

/// Who gives the field `key` that is read at `at` when the code of the tool `name` runs. `None`:
/// nobody gives that tool's own field, since its code hands in something else.
pub(super) fn whose(flow: &Flow<'_, '_, '_>, at: At, key: &str, name: &str) -> Option<By> {
    let question = Question {
        key,
        name,
        calls: Cell::new(MAX_CALLS),
    };
    in_function(flow, at, &question, MAX_CALLERS)
}

fn in_function(
    flow: &Flow<'_, '_, '_>,
    at: At,
    question: &Question<'_>,
    left: usize,
) -> Option<By> {
    let Some(module) = flow.program.module(at.file) else {
        return Some(By::Others);
    };
    let tree = &module.tree;
    let here = |node| At { node, ..at };
    let mut node = module.bare(at.node);
    for _ in 0..MAX_CALLERS {
        // `args.place`, or `place` out of a pattern.
        if let Some(on) = tree.child(node, "object") {
            return at_object(flow, module, here(on), question, left);
        }
        // `args.place ?? {}`.
        let sides = ["left", "right", "consequence", "alternative"];
        let mut sides = sides.iter().filter_map(|side| tree.child(node, side));
        let is_field = |node: &NodeId| matches!(flow.roles.of(here(*node)), Some(Role::Field(..)));
        if let Some(side) = sides.find(is_field) {
            node = module.bare(side);
            continue;
        }
        let named = module.key_of(tree.text(node), node);
        match named.and_then(|named| module.binding_at(named)) {
            // `const place = args.place`.
            Some(Binding::Value(value)) => node = module.bare(*value),
            Some(Binding::Taken { from, .. }) => {
                return at_object(flow, module, here(*from), question, left);
            }
            Some(Binding::Param(param)) => {
                let function = here(param.function);
                return by_callers(flow, function, param.index, question, left);
            }
            _ => break,
        }
    }
    Some(By::Others)
}

/// Who gives the field of the object at `on`.
fn at_object(
    flow: &Flow<'_, '_, '_>,
    module: &Module<'_>,
    on: At,
    question: &Question<'_>,
    left: usize,
) -> Option<By> {
    let around = |node: NodeId| module.function_of(module.tree.parent(node));
    let mut function = module.function_of(on.node);
    while let Some(node) = function {
        let to = At { node, ..on };
        if let Some((index, keys)) = flow.roles.parameter_at(on, to, MAX_HELPER_STEPS) {
            return match keys.by(question.key)? {
                By::Model => by_callers(flow, to, index, question, left),
                by => Some(by),
            };
        }
        function = around(node);
    }
    Some(By::Others)
}

fn by_callers(
    flow: &Flow<'_, '_, '_>,
    function: At,
    index: usize,
    question: &Question<'_>,
    left: usize,
) -> Option<By> {
    let Some(left) = left.checked_sub(1) else {
        return Some(By::Others);
    };
    let mut all = None;
    let calls = flow.roles.callers_of(function).iter();
    for call in calls.filter(|call| flow.names(**call).has(question.name)) {
        let Some(calls) = question.calls.get().checked_sub(1) else {
            return Some(By::Others);
        };
        question.calls.set(calls);
        let Some(module) = flow.program.module(call.file) else {
            continue;
        };
        let argument = module.arguments(call.node).get(index).copied();
        let argument = argument.map(|node| At { node, ..*call });
        let own = argument.and_then(|argument| match flow.roles.of(argument)? {
            // `trimmed(args.place)` for `text` of that function.
            Role::Field(own, by) if own == question.key => match by {
                By::Others => in_function(flow, argument, question, left),
                by => Some(by),
            },
            Role::Args(added) => match added.by(question.key)? {
                By::Others => at_object(flow, module, argument, question, left),
                by => Some(by),
            },
            role if role.is_sifted() => Some(By::Model),
            _ => None,
        });
        if all.is_some() && all != Some(own) {
            return Some(By::Others);
        }
        all.get_or_insert(own);
    }
    // What a tool holds is called by way of the tool, and no call names it.
    if all.is_none() && flow.roles.is_handed(function) {
        return Some(By::Others);
    }
    all.flatten()
}
